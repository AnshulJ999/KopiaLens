//! A JSON file that several processes read and change. It is read again whenever it changed on disk, and
//! changed only as a whole, under a lock.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::backups::Backups;
use crate::files::{Lock, save};
use crate::{Error, Result};

type Stamp = (SystemTime, u64);

pub struct Document {
    file: PathBuf,
    /// The configuration backups that keep copies of this file, under its name.
    kept: Option<Arc<Backups>>,
    /// Whether a value read from disk is one of ours. Anything else counts as damaged.
    valid: fn(&Value) -> bool,
    seen: RwLock<Option<(Stamp, Arc<Value>)>>,
    changing: Mutex<()>,
}

enum Read {
    Missing,
    Damaged,
    Good(Option<Stamp>, Value),
}

impl Document {
    pub fn new(file: PathBuf, kept: Option<Arc<Backups>>, valid: fn(&Value) -> bool) -> Self {
        Document { file, kept, valid, seen: RwLock::default(), changing: Mutex::default() }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn exists(&self) -> bool {
        self.file.exists()
    }

    fn stamp(&self) -> io::Result<Stamp> {
        let found = fs::metadata(&self.file)?;
        Ok((found.modified()?, found.len()))
    }

    fn name(&self) -> &str {
        self.file.file_name().and_then(|n| n.to_str()).unwrap_or_default()
    }

    fn read_file(&self) -> io::Result<Read> {
        let stamp = match self.stamp() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Read::Missing),
            other => other.ok(),
        };
        let mut tries = 0;
        let text = loop {
            match fs::read(&self.file) {
                Ok(text) => break text,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Read::Missing),
                Err(e) if tries == 2 => return Err(e),
                Err(_) => sleep(Duration::from_millis(100)),
            }
            tries += 1;
        };
        Ok(match read_json(&text) {
            Some(value) if (self.valid)(&value) => Read::Good(stamp, value),
            _ => Read::Damaged,
        })
    }

    /// The content, or an empty object when there is no file. A damaged file is set aside and the newest good
    /// copy put back. One that can't be opened right now is an error, never an empty answer.
    fn load(&self) -> Result<Arc<Value>> {
        for second in [false, true] {
            match self.read_file().map_err(|e| Error::Unreadable(self.name().to_owned(), e))? {
                Read::Good(stamp, value) => {
                    let value = Arc::new(value);
                    if let Some(stamp) = stamp {
                        *self.seen.write().unwrap_or_else(PoisonError::into_inner) = Some((stamp, value.clone()));
                    }
                    return Ok(value);
                }
                Read::Missing => break,
                Read::Damaged if !second && self.kept.as_ref().is_some_and(|k| k.recover(self.name())) => {}
                Read::Damaged => break,
            }
        }
        Ok(Arc::new(json!({})))
    }

    /// The content as it stands in the file. While another program keeps the file to itself, the last content read.
    pub fn read(&self) -> Arc<Value> {
        let now = self.stamp();
        let last = self.seen.read().unwrap_or_else(PoisonError::into_inner).clone();
        if let (Ok(now), Some((then, value))) = (&now, &last)
            && now == then
        {
            return value.clone();
        }
        self.load().unwrap_or_else(|e| {
            tracing::warn!("{e}; using the last content read");
            last.map(|l| l.1).unwrap_or_else(|| Arc::new(json!({})))
        })
    }

    /// Changes the content: `change` gets what is on disk now, and nobody else can write until it is saved.
    /// When it refuses, nothing is written.
    pub fn change<T, E: From<Error>>(&self, change: impl FnOnce(&mut Value) -> std::result::Result<T, E>) -> std::result::Result<T, E> {
        let _here = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let _everywhere = Lock::of(&self.file);
        let mut value = (*self.load()?).clone();
        let out = change(&mut value)?;
        if let Some(kept) = &self.kept {
            kept.before_change();
        }
        self.write(value)?;
        Ok(out)
    }

    fn write(&self, value: Value) -> Result<()> {
        let text = serde_json::to_vec_pretty(&value).map_err(io::Error::from).map_err(|e| Error::Unsaved(self.name().to_owned(), e))?;
        save(&self.file, &text).map_err(|e| Error::Unsaved(self.name().to_owned(), e))?;
        *self.seen.write().unwrap_or_else(PoisonError::into_inner) = self.stamp().ok().map(|s| (s, Arc::new(value)));
        if let Some(kept) = &self.kept {
            kept.remember(self.name(), &text);
        }
        Ok(())
    }
}

/// Reads JSON the way it may have been written by earlier versions, which could store half of a surrogate pair
/// (from a file name that isn't valid text). Those halves become the replacement character.
pub fn read_json(text: &[u8]) -> Option<Value> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    serde_json::from_slice(text).ok().or_else(|| serde_json::from_str(&without_halves(std::str::from_utf8(text).ok()?)).ok())
}

fn without_halves(text: &str) -> String {
    let unit = |at: usize| text.get(at..at + 6).filter(|t| t.starts_with("\\u")).and_then(|t| u16::from_str_radix(&t[2..], 16).ok());
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    while let Some(next) = text[at..].find('\\').map(|i| at + i) {
        out.push_str(&text[at..next]);
        let (taken, kept) = match unit(next) {
            Some(0xD800..=0xDBFF) if matches!(unit(next + 6), Some(0xDC00..=0xDFFF)) => (12, true),
            Some(0xD800..=0xDFFF) => (6, false),
            _ => (1 + text[next + 1..].chars().next().map_or(0, char::len_utf8), true),
        };
        out.push_str(if kept { &text[next..next + taken] } else { "\\ufffd" });
        at = next + taken;
    }
    out.push_str(&text[at..]);
    out
}
