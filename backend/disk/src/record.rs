//! What is kept of a drive on disk: its newest list, what changed since that was written, and the past.
//!
//! Nothing is ever changed in place. Every tree is a folder of tables with a number of its own, and the manifest, which
//! is put in its place in one step, says which of them count.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use kopialens_index::table::{Key, Table, copy};
use kopialens_index::{Error, Result};
use serde::{Deserialize, Serialize};

use crate::history::{after, at, thinned, tidied, with_ended};
use crate::list::List;
use crate::store::{TABLES, load, save};

pub const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";
const TREES: &str = "trees";
/// The newest list is written whole again once this many changes wait, or more rows than this share of it.
const MOST_CHANGES: usize = 24;
const SHARE: usize = 10;
/// A drive with fewer files than this share of what it had is doubted.
const MUCH_LESS: f64 = 0.5;
/// Below this many files nothing is doubted.
const FEW: u64 = 200;

/// How a list was made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Everything,
    FileTable,
    Folders,
    Journal,
    /// Another computer sent it.
    Sent,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub number: u32,
    /// Seconds since 1970.
    pub at: i64,
    pub way: Way,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub unreadable: u64,
    /// The drive held so much less than before that something may be wrong with it. Such a snapshot never takes an
    /// earlier one's place, until somebody says that it is right.
    #[serde(default)]
    pub is_doubted: bool,
}

/// How many snapshots stay. The newest always does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Keep {
    pub daily: u32,
    pub weekly: u32,
    pub monthly: u32,
    pub yearly: u32,
}

impl Default for Keep {
    fn default() -> Self {
        Keep { daily: 7, weekly: 4, monthly: 12, yearly: 3 }
    }
}

impl Keep {
    /// The numbers of the snapshots that stay: as in kopia, the newest of each of the last days, weeks, months, and years
    /// that have one.
    pub fn choose(&self, all: &[Snapshot]) -> Vec<u32> {
        let zone = jiff::tz::TimeZone::system();
        let Some(newest) = all.last() else { return vec![] };
        let mut out = vec![newest.number];
        let day = |s: &Snapshot| zone.to_datetime(jiff::Timestamp::from_second(s.at).unwrap_or_default()).date();
        let week = |s: &Snapshot| {
            let week = day(s).iso_week_date();
            (week.year(), week.week())
        };
        let mut keep = |count: u32, period: &dyn Fn(&Snapshot) -> (i16, i8, i8)| {
            let mut seen = vec![];
            for s in all.iter().rev().filter(|s| !s.is_doubted) {
                if seen.last() == Some(&period(s)) {
                    continue;
                }
                if seen.len() as u32 >= count {
                    break;
                }
                seen.push(period(s));
                out.push(s.number);
            }
        };
        keep(self.daily, &|s| (day(s).year(), day(s).month(), day(s).day()));
        keep(self.weekly, &|s| (week(s).0, week(s).1, 0));
        keep(self.monthly, &|s| (day(s).year(), day(s).month(), 0));
        keep(self.yearly, &|s| (day(s).year(), 0, 0));
        // One that is doubted stays as long as nothing newer is sure
        let sure = all.iter().rposition(|s| !s.is_doubted);
        out.extend(all.iter().skip(sure.map_or(0, |i| i + 1)).map(|s| s.number));
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Grows with every change.
    pub generation: u64,
    pub encrypted: bool,
    /// The drive's own number, which stays when its letter changes.
    pub volume: String,
    /// The folder at the top of the list, as it was last.
    pub top: String,
    pub separator: char,
    /// Names differ only by their letters, not by their case.
    pub fold: bool,
    /// Where the system's journal of changes was, in the system's own words.
    pub mark: serde_json::Value,
    /// When the list was last brought up to date, in seconds since 1970.
    pub fresh: i64,
    /// The oldest first.
    pub snapshots: Vec<Snapshot>,
    /// Counts on when snapshots go, so that a number never stands for two.
    pub last: u32,
    list: u64,
    changes: Vec<u64>,
    past: Option<u64>,
    /// Rows in the list, and in all changes since.
    rows: usize,
    changed_rows: usize,
    pub bytes: u64,
}

/// What is known when a new list is there.
pub struct Update<'a> {
    pub list: &'a mut List,
    /// The list before it. `None` for the first.
    pub before: Option<&'a List>,
    /// Folders, of the list before and of the new one, whose earlier files aren't kept.
    pub forgets: (&'a [bool], &'a [bool]),
    pub mark: serde_json::Value,
    pub at: i64,
    /// Makes a snapshot of it. Otherwise it only counts as fresher.
    pub snapshot: Option<Way>,
}

pub struct Record {
    pub folder: PathBuf,
    pub manifest: Manifest,
    key: Option<Key>,
}

fn sums(list: &List) -> (u64, u64) {
    ((0..list.files()).map(|f| list.size.get(f)).sum(), list.folders.state.iter().filter(|s| **s != 0).count() as u64)
}

impl Record {
    /// `None`: nothing is there yet.
    pub fn open(folder: &Path, key: Option<Key>) -> Result<Option<Record>> {
        let path = folder.join(MANIFEST);
        let text = match std::fs::read(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::file(&path, e)),
        };
        let manifest: Manifest = serde_json::from_slice(&text)?;
        if manifest.format != FORMAT {
            return Err(Error::Format { found: manifest.format, expected: FORMAT });
        }
        if manifest.encrypted && key.is_none() {
            return Err(Error::Locked);
        }
        Ok(Some(Record { folder: folder.to_path_buf(), manifest, key }))
    }

    /// A record of a drive that has none. Nothing is written before its first list.
    pub fn new(folder: &Path, volume: String, top: String, separator: char, fold: bool, key: Option<Key>) -> Record {
        let manifest = Manifest {
            format: FORMAT,
            generation: 0,
            encrypted: key.is_some(),
            volume,
            top,
            separator,
            fold,
            mark: serde_json::Value::Null,
            fresh: 0,
            snapshots: vec![],
            last: 0,
            list: 0,
            changes: vec![],
            past: None,
            rows: 0,
            changed_rows: 0,
            bytes: 0,
        };
        Record { folder: folder.to_path_buf(), manifest, key }
    }

    fn tree(&self, number: u64) -> PathBuf {
        self.folder.join(TREES).join(number.to_string())
    }

    fn load(&self, number: u64) -> Result<List> {
        load(&self.tree(number), self.key.as_ref())
    }

    /// The newest list, as it was last brought up to date.
    pub fn list(&self) -> Result<List> {
        let mut list = self.load(self.manifest.list)?;
        for number in &self.manifest.changes {
            list = after(&list, &self.load(*number)?);
        }
        list.check()?;
        Ok(list)
    }

    fn past(&self) -> Result<List> {
        let past = self.manifest.past.map(|n| self.load(n)).transpose()?.unwrap_or_default();
        self.manifest.changes.iter().try_fold(past, |past, number| Ok(with_ended(&past, &self.load(*number)?)))
    }

    /// What a snapshot held.
    pub fn snapshot(&self, number: u32, list: &List) -> Result<List> {
        let out = at(list, &self.past()?, number);
        out.check()?;
        Ok(out)
    }

    /// Takes a new list over and writes what changed. Older lists that nobody needs any more stay until [`Record::tidy`].
    pub fn update(&mut self, update: Update, keep: Keep) -> Result<()> {
        let Update { list, before, forgets, mark, at, snapshot } = update;
        let mut next = self.manifest.clone();
        next.generation += 1;
        let changed = before.map(|b| crate::history::changes(b, list, next.last, forgets));
        if let Some(way) = snapshot {
            let (bytes, unreadable) = sums(list);
            let sure = next.snapshots.iter().rfind(|s| !s.is_doubted);
            let files = list.files() as u64;
            let is_doubted = sure.is_some_and(|s| s.files >= FEW && (files as f64) < s.files as f64 * MUCH_LESS);
            next.last += 1;
            next.snapshots.push(Snapshot { number: next.last, at, way, files, folders: list.folders.parent.len() as u64, bytes, unreadable, is_doubted });
        }
        // Rows only snapshots needed that went stay in the past until it is written whole. Nobody sees them
        let kept = keep.choose(&next.snapshots);
        next.snapshots.retain(|s| kept.contains(&s.number));

        let rows = changed.as_ref().map_or(0, List::files);
        let is_large = next.changed_rows + rows > next.rows / SHARE + 1000;
        let is_whole = changed.is_none() || next.changes.len() >= MOST_CHANGES || is_large;
        if is_whole {
            let mut past = self.past()?;
            if let Some(changed) = &changed {
                past = with_ended(&past, changed);
            }
            past = thinned(&past, &kept);
            next.list = next.generation * 2;
            next.past = (past.files() > 0).then_some(next.generation * 2 + 1);
            next.changes.clear();
            (next.rows, next.changed_rows) = (list.files(), 0);
            let own = std::mem::take(list);
            *list = tidied(own);
            save(list, &self.tree(next.list), self.key.as_ref())?;
            if let Some(number) = next.past {
                save(&past, &self.tree(number), self.key.as_ref())?;
            }
        } else if let Some(changed) = changed.filter(|c| c.files() > 0) {
            next.changes.push(next.generation * 2);
            next.changed_rows += rows;
            save(&changed, &self.tree(next.generation * 2), self.key.as_ref())?;
        }

        (next.mark, next.fresh) = (mark, at);
        next.bytes = self.trees(&next).iter().map(|t| size_of(&self.tree(*t))).sum();
        self.publish(next)
    }

    fn trees(&self, manifest: &Manifest) -> Vec<u64> {
        std::iter::once(manifest.list).chain(manifest.changes.iter().copied()).chain(manifest.past).collect()
    }

    fn publish(&mut self, manifest: Manifest) -> Result<()> {
        kopialens_index::versions::write(&self.folder.join(MANIFEST), &serde_json::to_vec_pretty(&manifest)?)?;
        self.manifest = manifest;
        Ok(())
    }

    /// Somebody says that a snapshot with much less in it is right.
    pub fn trust(&mut self, number: u32) -> Result<()> {
        let mut next = self.manifest.clone();
        next.generation += 1;
        next.snapshots.iter_mut().filter(|s| s.number == number).for_each(|s| s.is_doubted = false);
        self.publish(next)
    }

    /// Removes the trees the manifest doesn't name. Only for when nobody reads an older list any more.
    pub fn tidy(&self) {
        let named: HashSet<String> = self.trees(&self.manifest).iter().map(u64::to_string).collect();
        for old in std::fs::read_dir(self.folder.join(TREES)).into_iter().flatten().flatten() {
            if !named.contains(old.file_name().to_string_lossy().as_ref()) {
                for table in TABLES {
                    let _ = std::fs::remove_file(old.path().join(format!("{table}.parquet")));
                }
                let _ = std::fs::remove_dir(old.path());
            }
        }
    }

    /// Writes everything once more, encrypted or not. Whether there was anything to do.
    pub fn reseal(&mut self, key: &Key, encrypted: bool) -> Result<bool> {
        if self.manifest.encrypted == encrypted {
            return Ok(false);
        }
        let mut next = self.manifest.clone();
        next.generation += 1;
        next.encrypted = encrypted;
        let base = next.generation * 2 + 2;
        let again = |old: u64, place: u64| -> Result<u64> {
            let new = base + place;
            std::fs::create_dir_all(self.tree(new)).map_err(|e| Error::file(&self.tree(new), e))?;
            for table in TABLES {
                let file = format!("{table}.parquet");
                copy(&Table::open(&self.tree(old).join(&file), Some(key))?, &self.tree(new).join(&file), encrypted.then_some(key))?;
            }
            Ok(new)
        };
        next.list = again(next.list, 0)?;
        next.past = next.past.map(|p| again(p, 1)).transpose()?;
        next.changes = next.changes.iter().enumerate().map(|(i, c)| again(*c, 2 + i as u64)).collect::<Result<_>>()?;
        // Later trees get higher numbers than these
        next.generation += next.changes.len() as u64 + 3;
        self.publish(next)?;
        self.key = encrypted.then(|| key.clone());
        Ok(true)
    }
}

fn size_of(folder: &Path) -> u64 {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}
