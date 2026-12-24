//! Log files: lines are added, and a file that got too long makes room for a new one.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::files::replace;
use crate::vault::Vault;

pub struct LogFile {
    path: PathBuf,
    vault: Arc<Vault>,
    largest: u64,
    /// How many older files are kept beside it, as `.1`, `.2`, and so on.
    older: usize,
    turn: Mutex<()>,
}

impl LogFile {
    pub fn new(path: PathBuf, vault: Arc<Vault>, largest: u64, older: usize) -> Self {
        LogFile { path, vault, largest, older, turn: Mutex::default() }
    }

    /// Adds a text, which may have several lines. Nothing here may log, or it would never end.
    pub fn write(&self, text: &str) {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if fs::metadata(&self.path).is_ok_and(|m| m.len() + text.len() as u64 > self.largest) {
            self.make_room();
        }
        for line in text.lines() {
            self.vault.append_quietly(&self.path, line);
        }
    }

    fn numbered(&self, n: usize) -> PathBuf {
        let mut name = self.path.as_os_str().to_owned();
        name.push(format!(".{n}"));
        name.into()
    }

    fn make_room(&self) {
        for n in (1..self.older).rev() {
            let _ = replace(&self.numbered(n), &self.numbered(n + 1));
        }
        let _ = replace(&self.path, &self.numbered(1));
    }
}

/// The end of a log as text, decrypted line by line. Lines that can't be read are left out.
pub fn end_of(vault: &Vault, path: &Path, most: u64) -> std::io::Result<(String, u64)> {
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(most)))?;
    let mut content = vec![];
    file.read_to_end(&mut content)?;
    let text = String::from_utf8_lossy(&content);
    // The first line was probably met in its middle
    let whole = if size > most { text.split_once('\n').map_or("", |(_, rest)| rest) } else { &text };
    let lines: Vec<String> = whole.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| vault.line(l)).collect();
    Ok((lines.join("\n"), size))
}
