//! What Backblaze itself forgets: how much each folder held on earlier days, backup runs, uploads per day, and signs of
//! trouble. It is kept for each computer whose data was ever read.

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Files and bytes that were backed up in each folder, on every day the files were read.
#[derive(Default, Clone)]
pub struct Days {
    pub folders: Vec<String>,
    /// Days since 1970, oldest first.
    pub day: Vec<u32>,
    pub folder: Vec<u32>,
    pub files: Vec<u32>,
    pub bytes: Vec<u64>,
}

const FIRST: Date = Date::constant(1970, 1, 1);

pub fn day_number(day: &str) -> Option<u32> {
    let day: Date = day.parse().ok()?;
    u32::try_from(day.since(FIRST).ok()?.get_days()).ok()
}

impl Days {
    pub fn has(&self, day: u32) -> bool {
        self.day.contains(&day)
    }

    /// How many different days are known, as far as that matters.
    pub fn is_more_than_one(&self) -> bool {
        self.day.first() != self.day.last()
    }

    /// Adds rows of one or many days and lets go of those before `oldest`.
    pub fn add(&mut self, rows: impl IntoIterator<Item = (u32, String, u64, u64)>, oldest: u32) {
        let mut known: HashMap<String, u32> = std::mem::take(&mut self.folders).into_iter().enumerate().map(|(i, f)| (f, i as u32)).collect();
        let mut all: Vec<(u32, u32, u32, u64)> = (0..self.day.len()).map(|i| (self.day[i], self.folder[i], self.files[i], self.bytes[i])).collect();
        for (day, folder, files, bytes) in rows {
            let next = known.len() as u32;
            all.push((day, *known.entry(folder).or_insert(next), u32::try_from(files).unwrap_or(u32::MAX), bytes));
        }
        all.retain(|r| r.0 >= oldest);
        all.sort_unstable();
        // Only folders some day still names, in the order of their names
        let mut names: Vec<(String, u32)> = known.into_iter().collect();
        names.sort_unstable();
        let mut is_used = vec![false; names.len()];
        all.iter().for_each(|r| is_used[r.1 as usize] = true);
        let mut number = vec![0; names.len()];
        for (name, old) in names.into_iter().filter(|(_, old)| is_used[*old as usize]) {
            number[old as usize] = self.folders.len() as u32;
            self.folders.push(name);
        }
        self.day = all.iter().map(|r| r.0).collect();
        self.folder = all.iter().map(|r| number[r.1 as usize]).collect();
        self.files = all.iter().map(|r| r.2).collect();
        self.bytes = all.iter().map(|r| r.3).collect();
    }

    /// How many files a folder had on the first day it is known from.
    pub fn first_files(&self, folder: &str) -> Option<u32> {
        let folder = self.folders.binary_search_by(|f| f.as_str().cmp(folder)).ok()? as u32;
        self.folder.iter().position(|f| *f == folder).map(|at| self.files[at])
    }
}

/// How a drive's list was when its files were read last.
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct Seen {
    pub changed: f64,
    pub size: u64,
    pub mark: String,
    /// What Backblaze leaves out was added from KopiaLens's own list of the drive.
    #[serde(default)]
    pub has_left_out: bool,
}

/// One of Backblaze's records of finished uploads.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub changed: f64,
    pub size: u64,
    /// What it listed when it was read last.
    pub files: u64,
    pub bytes: u64,
    /// Files Backblaze's server wanted once more.
    pub purged: u64,
    /// Files that were backed up on each day, and their size.
    pub days: BTreeMap<String, (u64, u64)>,
    /// How much of a day's size was uploaded: Backblaze doesn't upload what it already has.
    pub uploaded: BTreeMap<String, u64>,
    /// Its sizes are the files'. Earlier versions took their numbers for them, so such a record is read once more.
    pub is_sized: bool,
    /// Files that left the backup on each day, and files that came without an upload because Backblaze had them already.
    pub gone: BTreeMap<String, u64>,
    pub known: BTreeMap<String, u64>,
    /// Those two were counted. Earlier versions didn't, so such a record is read once more.
    pub is_counted: bool,
}

/// Everything about one computer's Backblaze that isn't in its list of files.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub lists: BTreeMap<String, Seen>,
    /// The rules the files were sorted with.
    pub rules: String,
    pub last_look: Option<f64>,
    pub last_build: Option<f64>,
    /// Something changed that the index doesn't have yet.
    pub is_changed: bool,
    /// There is no finished scan to read yet.
    pub waits_for_scan: bool,
    pub ids: Option<u64>,
    /// `2026-01-02 03:04:05|session_end` -> files and bytes.
    pub sessions: BTreeMap<String, (u64, u64)>,
    /// Day -> uploads that went well, and those that failed.
    pub uploads: BTreeMap<String, (u64, u64)>,
    pub records: BTreeMap<String, Record>,
    /// How far each of Backblaze's logs has been read.
    pub logs: BTreeMap<String, u64>,
    pub self_heals: Vec<Value>,
    pub repairs: Vec<Value>,
    pub failed_checks: Vec<Value>,
    pub rollbacks: Vec<Value>,
    /// The bytes in `rollbacks` are right, as with a record's.
    pub is_sized: bool,
}
