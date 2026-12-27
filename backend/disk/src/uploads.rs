//! Fingerprints that Backblaze has worked out already. Its records of finished uploads hold the SHA-1 of every file, and of
//! a large one that of each piece. What the fields of a line mean stands at `read_record` in the `backblaze` crate.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use ahash::{AHashMap, AHashSet};
use serde::{Deserialize, Serialize};

use crate::hashes::{Kind, PIECE, Print, of_pieces, of_sha1, version};

const FIELDS: usize = 14;
/// A record that was added to in the last days is read again: a file can have been backed up before the list saw it.
const DAYS_BACK: f64 = 7.0 * 86_400.0;

type Sha1 = [u8; 20];

/// The records that were read, each with its date and size.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Read {
    records: BTreeMap<String, (f64, u64)>,
    /// When all of them were read last, in seconds since 1970, and for which choice of folders.
    pub whole: i64,
    pub settings: serde_json::Value,
}

/// The records in Backblaze's data folder, the oldest first.
fn records(data: &Path) -> io::Result<Vec<(String, f64, u64)>> {
    let mut out = vec![];
    for entry in std::fs::read_dir(data.join("bzbackup").join("bzdatacenter"))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let (true, Ok(about)) = (name.starts_with("bz_done_") && name.ends_with(".dat"), entry.metadata()) {
            let changed = about.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64());
            out.push((name, changed, about.len()));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

impl Read {
    /// Nothing was read yet.
    pub fn none(at: i64, settings: serde_json::Value) -> Read {
        Read { records: BTreeMap::new(), whole: at, settings }
    }

    /// The records that can tell something new, and their bytes together.
    pub fn open(&self, data: &Path) -> io::Result<(Vec<PathBuf>, u64)> {
        let newest = self.records.values().map(|r| r.0).fold(0.0, f64::max);
        let is_new = |r: &(String, f64, u64)| self.records.get(&r.0) != Some(&(r.1, r.2)) || r.1 > newest - DAYS_BACK;
        let all: Vec<_> = records(data)?.into_iter().filter(is_new).collect();
        let bytes = all.iter().map(|r| r.2).sum();
        Ok((all.into_iter().map(|r| data.join("bzbackup").join("bzdatacenter").join(r.0)).collect(), bytes))
    }

    pub fn note(&mut self, data: &Path) -> io::Result<()> {
        self.records = records(data)?.into_iter().map(|(name, changed, size)| (name, (changed, size))).collect();
        Ok(())
    }
}

/// The versions of files somebody wants fingerprints of.
#[derive(Default)]
pub struct Wanted {
    versions: AHashSet<u64>,
    /// Files that can be large enough for pieces, without their size: only the last line of such a file tells that.
    large: AHashSet<u64>,
}

impl Wanted {
    pub fn add<'a>(&mut self, way: impl Iterator<Item = &'a str> + Clone, size: u64, changed: i64) {
        self.versions.insert(version(way.clone(), size, changed));
        if size > PIECE as u64 {
            self.large.insert(version(way, 0, changed));
        }
    }

    pub fn len(&self) -> usize {
        self.versions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }
}

pub struct Taker<'a> {
    pub wanted: &'a Wanted,
    /// The top of the list, with a separator at its end.
    root: String,
    separator: char,
    pieces: AHashMap<u64, BTreeMap<u32, Sha1>>,
    pub found: Vec<Print>,
}

fn from_hex(text: &str) -> Option<Sha1> {
    let mut out = [0; 20];
    if text.len() != 40 || !text.is_ascii() {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// `20261227183000`, in seconds since 1970.
fn moment(text: &str) -> Option<u32> {
    let at = jiff::civil::DateTime::strptime("%Y%m%d%H%M%S", text).ok()?;
    jiff::tz::TimeZone::UTC.to_timestamp(at).ok()?.as_second().try_into().ok()
}

impl<'a> Taker<'a> {
    pub fn new(top: &Path, wanted: &'a Wanted) -> Self {
        let (text, separator) = (top.display().to_string(), if cfg!(windows) { '\\' } else { '/' });
        let root = if text.ends_with(separator) { text } else { format!("{text}{separator}") };
        Taker { wanted, root, separator, pieces: AHashMap::new(), found: vec![] }
    }

    /// Goes through one record. `seen` hears of the bytes of each line.
    pub fn read(&mut self, record: &Path, mut seen: impl FnMut(u64)) -> io::Result<()> {
        let (mut file, mut line) = (BufReader::with_capacity(1 << 20, File::open(record)?), vec![]);
        loop {
            line.clear();
            let got = file.read_until(b'\n', &mut line)?;
            if got == 0 {
                return Ok(());
            }
            seen(got as u64);
            if let Some(text) = std::str::from_utf8(&line).ok().filter(|t| t.starts_with("5\t")) {
                self.line(text.trim_end_matches(['\n', '\r']));
            }
        }
    }

    fn line(&mut self, line: &str) -> Option<()> {
        let mut fields = [""; FIELDS];
        let mut all = line.splitn(FIELDS, '\t');
        for field in &mut fields {
            *field = all.next()?;
        }
        let (what, piece, path) = (fields[1], fields[7], fields[13]);
        if !matches!(what, "+" | "=" | "!") || !path.get(..self.root.len())?.eq_ignore_ascii_case(&self.root) {
            return None;
        }
        let way = path[self.root.len()..].split(self.separator);
        let changed = i64::from_str_radix(fields[10], 16).ok()?.div_euclid(1000);
        let size: u64 = fields[12].parse().ok()?;
        if what != "!" && piece.starts_with("k0") {
            let version = version(way, size, changed);
            if self.wanted.versions.contains(&version) {
                self.found.push(Print { version, kind: Kind::Sha1, value: of_sha1(&from_hex(fields[8])?), at: moment(fields[3])? });
            }
            return Some(());
        }
        let key = version(way.clone(), 0, changed);
        if !self.wanted.large.contains(&key) {
            return None;
        }
        if what != "!" {
            let number = piece.split_once("_n")?.1.parse().ok()?;
            self.pieces.entry(key).or_default().insert(number, from_hex(fields[8])?);
            return Some(());
        }
        // The last line of a large file. It only counts with each of its pieces, one after another.
        let pieces = self.pieces.remove(&key)?;
        let version = version(way, size, changed);
        let is_whole = pieces.len() as u64 == size.div_ceil(PIECE as u64) && pieces.keys().copied().eq(0..pieces.len() as u32);
        if is_whole && self.wanted.versions.contains(&version) {
            self.found.push(Print { version, kind: Kind::Sha1OfPieces, value: of_pieces(pieces.values().map(|p| p.as_slice())), at: moment(fields[3])? });
        }
        Some(())
    }
}
