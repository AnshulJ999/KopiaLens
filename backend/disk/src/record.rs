//! What is kept of a drive on disk: its newest list, what changed since that was written, and the past.
//!
//! Nothing is ever changed in place. Every tree is a folder of tables with a number of its own, and the manifest, which
//! is put in its place in one step, says which of them count.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use kopialens_index::table::{Key, Table, copy};
use kopialens_index::{Error, Result};
use serde::{Deserialize, Serialize};

use crate::hashes;
use crate::history::{Stays, after, at, forgotten, pruned, thinned, tidied, with_ended};
use crate::list::{List, UNREADABLE};
use crate::store::{TABLES, load, save};
use crate::sums::{Held, Sums};

pub const FORMAT: u32 = 1;
pub(crate) const MANIFEST: &str = "manifest.json";
const TREES: &str = "trees";
const SUMS: &str = "sums";
const HASHES: &str = "hashes";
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
#[serde(default)]
pub struct Keep {
    pub hourly: u32,
    pub daily: u32,
    pub weekly: u32,
    pub monthly: u32,
    pub yearly: u32,
}

impl Default for Keep {
    fn default() -> Self {
        Keep { hourly: 48, daily: 7, weekly: 4, monthly: 12, yearly: 3 }
    }
}

impl Keep {
    /// The numbers of the snapshots that stay: as in kopia, the newest of each of the last hours, days, weeks, months, and
    /// years that have one. Hours count back from the newest snapshot, so that a scan a day doesn't stay for as many days.
    pub fn choose(&self, all: &[Snapshot]) -> Vec<u32> {
        let zone = jiff::tz::TimeZone::system();
        let Some(newest) = all.last() else { return vec![] };
        let mut out = vec![newest.number];
        let time = |s: &Snapshot| zone.to_datetime(jiff::Timestamp::from_second(s.at).unwrap_or_default());
        let day = |s: &Snapshot| time(s).date();
        let week = |s: &Snapshot| {
            let week = day(s).iso_week_date();
            (week.year(), week.week())
        };
        let mut keep = |count: u32, since: i64, period: &dyn Fn(&Snapshot) -> (i16, i8, i8, i8)| {
            let mut seen = vec![];
            for s in all.iter().rev().filter(|s| !s.is_doubted && s.at >= since) {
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
        let last = all.iter().rfind(|s| !s.is_doubted).map_or(newest.at, |s| s.at);
        keep(self.hourly, last - i64::from(self.hourly) * 3600, &|s| (day(s).year(), day(s).month(), day(s).day(), time(s).hour()));
        keep(self.daily, i64::MIN, &|s| (day(s).year(), day(s).month(), day(s).day(), 0));
        keep(self.weekly, i64::MIN, &|s| (week(s).0, week(s).1, 0, 0));
        keep(self.monthly, i64::MIN, &|s| (day(s).year(), day(s).month(), 0, 0));
        keep(self.yearly, i64::MIN, &|s| (day(s).year(), 0, 0, 0));
        // Of those that are doubted, the newest of each day stays as long as nothing newer is sure
        let sure = all.iter().rposition(|s| !s.is_doubted);
        let mut doubted: Vec<&Snapshot> = all.iter().skip(sure.map_or(0, |i| i + 1)).rev().collect();
        doubted.dedup_by_key(|s| day(s));
        out.extend(doubted.iter().map(|s| s.number));
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Made up when the record began, so that a copy of it is told from one of another record for the same drive.
    #[serde(default)]
    origin: String,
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
    /// When all of the drive was last read, not only what changed.
    pub read_whole: i64,
    /// What somebody chose when the list was made: another choice needs a new look at all of it.
    pub settings: serde_json::Value,
    /// Files and bytes of the kopia repositories that weren't gone into, as far as something else knew them.
    #[serde(default)]
    pub repositories: Vec<Held>,
    /// The oldest first.
    pub snapshots: Vec<Snapshot>,
    /// Counts on when snapshots go, so that a number never stands for two.
    pub last: u32,
    list: u64,
    changes: Vec<u64>,
    past: Option<u64>,
    /// The table of what the folders without history held.
    sums: Option<u64>,
    /// Rows in the list, and in all changes since.
    rows: usize,
    changed_rows: usize,
    pub bytes: u64,
}

impl Manifest {
    pub(crate) fn read(folder: &Path) -> Result<Option<Manifest>> {
        let path = folder.join(MANIFEST);
        match std::fs::read(&path) {
            Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::file(&path, e)),
        }
    }

    fn trees(&self) -> Vec<u64> {
        std::iter::once(self.list).chain(self.changes.iter().copied()).chain(self.past).collect()
    }

    /// What tells this record from another one of the same drive.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The tables this manifest names, below the record's folder.
    pub(crate) fn tables(&self) -> Vec<PathBuf> {
        let trees = self.trees();
        let of_trees = trees.iter().flat_map(|t| TABLES.map(|table| Path::new(TREES).join(t.to_string()).join(format!("{table}.parquet"))));
        of_trees.chain(self.sums.map(|n| Path::new(SUMS).join(format!("{n}.parquet")))).collect()
    }

    /// Everything that belongs to the record: its tables, and the fingerprints there are.
    pub(crate) fn files(&self, folder: &Path) -> Vec<PathBuf> {
        let hashes = Path::new(HASHES);
        let of_hashes = std::fs::read_dir(folder.join(hashes)).into_iter().flatten().flatten().map(|e| hashes.join(e.file_name()));
        self.tables().into_iter().chain(of_hashes.filter(|f| f.extension().is_some_and(|e| e == "parquet"))).collect()
    }
}

/// What copying a record to another folder came to.
#[derive(Clone, Copy, Default, Debug)]
pub struct Copied {
    pub files: usize,
    pub new_files: usize,
    pub bytes: u64,
}

/// Brings the copy of a record in another folder up to date. No key is needed, and only files that aren't there yet are
/// written.
pub fn copy_record(from: &Path, to: &Path) -> Result<Copied> {
    let manifest = Manifest::read(from)?.ok_or(Error::NoIndex)?;
    let before = Manifest::read(to).ok().flatten();
    let is_same = before.is_some_and(|b| b.origin == manifest.origin && b.encrypted == manifest.encrypted);
    let files = manifest.files(from);
    let mut out = Copied::default();
    for file in &files {
        let (from, there) = (from.join(file), to.join(file));
        let size = std::fs::metadata(&from).map_err(|e| Error::file(&from, e))?.len();
        (out.files, out.bytes) = (out.files + 1, out.bytes + size);
        // Fingerprints are written anew under the same number when their encryption changes, but then it isn't the same
        if is_same && std::fs::metadata(&there).is_ok_and(|m| m.len() == size) {
            continue;
        }
        let part = there.with_extension("part");
        let done = std::fs::create_dir_all(there.parent().unwrap_or(to)).and_then(|()| std::fs::copy(&from, &part)).and_then(|_| std::fs::rename(&part, &there));
        done.map_err(|e| Error::file(&there, e))?;
        out.new_files += 1;
    }
    kopialens_index::versions::write(&to.join(MANIFEST), &serde_json::to_vec_pretty(&manifest)?)?;
    let wanted: HashSet<PathBuf> = files.iter().map(|f| to.join(f)).collect();
    let trees = std::fs::read_dir(to.join(TREES)).into_iter().flatten().flatten().map(|e| e.path());
    for folder in trees.chain([to.join(SUMS), to.join(HASHES)]) {
        let old = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path());
        for file in old.filter(|f| f.extension().is_some_and(|e| e == "parquet" || e == "part") && !wanted.contains(f)) {
            let _ = std::fs::remove_file(file);
        }
        // Only an empty one goes
        let _ = std::fs::remove_dir(&folder);
    }
    Ok(out)
}

/// Says of each folder of a list whether its earlier files are to go, and what the topmost of these folders hold.
pub type Forget<'a> = &'a dyn Fn(&List) -> (Vec<bool>, Vec<Held>);

/// What is known when a new list is there.
pub struct Update<'a> {
    pub list: &'a mut List,
    /// The list before it. `None` for the first.
    pub before: Option<&'a List>,
    /// Folders, of the list before and of the new one, whose earlier files aren't kept.
    pub forgets: (&'a [bool], &'a [bool]),
    /// What these folders hold now, for the snapshot.
    pub held: Vec<Held>,
    /// Which folders of the past nobody wants any more, when another choice was made for some.
    pub forget: Option<Forget<'a>>,
    pub settings: serde_json::Value,
    /// See [`Manifest::repositories`].
    pub repositories: Vec<Held>,
    pub mark: serde_json::Value,
    pub at: i64,
    /// All of the drive was read.
    pub is_whole: bool,
    /// Makes a snapshot of it. Otherwise it only counts as fresher.
    pub snapshot: Option<Way>,
    /// Numbers of snapshots that stay, whatever the schedule says.
    pub needed: &'a [u32],
}

/// What a drive held at the time of a snapshot.
pub struct AsOf {
    pub list: List,
    /// Folders whose files weren't kept: each with how many there were, and their bytes.
    pub held: Vec<(u32, u64, u64)>,
}

pub struct Record {
    pub folder: PathBuf,
    pub manifest: Manifest,
    key: Option<Key>,
}

fn weighed(list: &List) -> (u64, u64) {
    ((0..list.files()).map(|f| list.size.get(f)).sum(), list.folders.state.iter().filter(|s| **s == UNREADABLE).count() as u64)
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
        let key = key.filter(|_| manifest.encrypted);
        Ok(Some(Record { folder: folder.to_path_buf(), manifest, key }))
    }

    /// A record of a drive that has none. Nothing is written before its first list.
    pub fn new(folder: &Path, volume: String, top: String, separator: char, fold: bool, key: Option<Key>) -> Record {
        let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let manifest = Manifest {
            format: FORMAT,
            origin: blake3::hash(format!("{start} {} {volume}", std::process::id()).as_bytes()).to_hex()[..16].to_owned(),
            generation: 0,
            encrypted: key.is_some(),
            volume,
            top,
            separator,
            fold,
            mark: serde_json::Value::Null,
            fresh: 0,
            read_whole: 0,
            settings: serde_json::Value::Null,
            repositories: vec![],
            snapshots: vec![],
            last: 0,
            list: 0,
            changes: vec![],
            past: None,
            sums: None,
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

    fn sums_file(&self, number: u64) -> PathBuf {
        self.folder.join(SUMS).join(format!("{number}.parquet"))
    }

    fn sums(&self) -> Result<Sums> {
        self.manifest.sums.map(|n| Sums::load(&self.sums_file(n), self.key.as_ref())).transpose().map(Option::unwrap_or_default)
    }

    pub fn hashes(&self) -> hashes::Store {
        hashes::Store::new(&self.folder, self.key.clone())
    }

    /// Reads everything there is. For telling whether a copy can take the place of a damaged record.
    pub fn is_readable(&self) -> bool {
        self.list().is_ok() && self.past().is_ok() && self.sums().is_ok()
    }

    /// Every row that is over, for whoever needs to know which files there ever were.
    pub fn ended(&self) -> Result<List> {
        self.past()
    }

    /// What a snapshot held. `list`: the newest list.
    pub fn snapshot(&self, number: u32, list: &List) -> Result<AsOf> {
        // The newest one is the list itself, as long as nothing was looked up since
        let is_newest = self.manifest.snapshots.last().is_some_and(|s| s.number == number && s.at == self.manifest.fresh);
        let sums = if is_newest { Sums::default() } else { self.sums()? };
        Self::view(number, list, &self.past()?, &sums)
    }

    fn view(number: u32, list: &List, past: &List, sums: &Sums) -> Result<AsOf> {
        let whole = at(list, past, number);
        let find = |list: &List, path: &str| list.find(path.split('/'), false);
        let held: Vec<&Held> = sums.at(number).collect();
        let mut out = AsOf { list: whole, held: vec![] };
        if !held.is_empty() {
            let folders: HashSet<u32> = held.iter().filter_map(|h| find(&out.list, &h.0)).collect();
            out.list = pruned(&out.list, |f| if folders.contains(&f) { Stays::Empty } else { Stays::Whole });
            out.held = held.iter().filter_map(|h| Some((find(&out.list, &h.0)?, h.1, h.2))).collect();
            out.held.sort_unstable();
        }
        out.list.check()?;
        Ok(out)
    }

    /// The sums of all snapshots, when some folders lose their history: these get one for each time as well.
    fn sums_without(&self, before: &List, sums: &Sums, forget: Forget) -> Result<Sums> {
        let (past, mut out, mut last) = (self.past()?, Sums::default(), 0);
        let is_in = |inner: &str, outer: &str| inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        for number in self.manifest.snapshots.iter().map(|s| s.number) {
            let known: Vec<&Held> = sums.at(number).collect();
            let mut held = forget(&Self::view(number, before, &past, sums)?.list).1;
            held.retain(|h| !known.iter().any(|k| is_in(&h.0, &k.0)));
            for k in known {
                match held.iter_mut().find(|h| is_in(&k.0, &h.0)) {
                    // Its files weren't in sight any more, so they aren't counted yet
                    Some(outer) => (outer.1, outer.2) = (outer.1 + k.1, outer.2 + k.2),
                    None => held.push(k.clone()),
                }
            }
            out = out.after(held, last, number);
            last = number;
        }
        Ok(out)
    }

    /// Takes a new list over and writes what changed. Older lists that nobody needs any more stay until [`Record::tidy`].
    pub fn update(&mut self, update: Update, keep: Keep) -> Result<()> {
        let Update { list, before, forgets, held, forget, settings, repositories, mark, at, is_whole: all_was_read, snapshot, needed } = update;
        let mut next = self.manifest.clone();
        next.generation += 1;
        // Who leaves a large folder out has fewer files on purpose
        let is_same_choice = next.settings == settings;
        (next.settings, next.repositories) = (settings, repositories);
        if all_was_read {
            next.read_whole = at;
        }
        let was = self.sums()?;
        let mut sums = match (forget, before) {
            (Some(forget), Some(before)) => self.sums_without(before, &was, forget)?,
            _ => was.clone(),
        };
        let changed = before.map(|b| crate::history::changes(b, list, next.last, forgets));
        if let Some(way) = snapshot {
            let (bytes, unreadable) = weighed(list);
            let sure = next.snapshots.iter().rfind(|s| !s.is_doubted);
            // Files of a repository that was gone into before aren't gone
            let of_repository = |f: u32| before.and_then(|b| Some(b.files_below(b.find(list.way(f), false)?).len())).unwrap_or(0);
            let files = (list.files() + list.closed_repositories().map(of_repository).sum::<usize>()) as u64;
            let is_doubted = is_same_choice && sure.is_some_and(|s| s.files >= FEW && (files as f64) < s.files as f64 * MUCH_LESS);
            sums = sums.after(held, next.last, next.last + 1);
            next.last += 1;
            next.snapshots.push(Snapshot { number: next.last, at, way, files: list.files() as u64, folders: list.folders.parent.len() as u64, bytes, unreadable, is_doubted });
        }
        // Rows only snapshots needed that went stay in the past until it is written whole. Nobody sees them
        let mut kept = keep.choose(&next.snapshots);
        kept.extend(next.snapshots.iter().map(|s| s.number).filter(|n| needed.contains(n)));
        kept.sort_unstable();
        kept.dedup();
        next.snapshots.retain(|s| kept.contains(&s.number));
        sums = sums.thinned(&kept);
        if sums != was {
            next.sums = (!sums.is_empty()).then_some(next.generation);
            if let Some(number) = next.sums {
                let file = self.sums_file(number);
                std::fs::create_dir_all(self.folder.join(SUMS)).map_err(|e| Error::file(&file, e))?;
                sums.save(&file, self.key.as_ref())?;
            }
        }

        let rows = changed.as_ref().map_or(0, List::files);
        let is_large = next.changed_rows + rows > next.rows / SHARE + 1000;
        let is_whole = changed.is_none() || next.changes.len() >= MOST_CHANGES || is_large || forget.is_some();
        if is_whole {
            let mut past = self.past()?;
            if let Some(changed) = &changed {
                past = with_ended(&past, changed);
            }
            past = thinned(&past, &kept);
            if let Some(forget) = forget.filter(|_| past.files() > 0) {
                past = forgotten(&past, &forget(&past).0);
            }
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
        next.bytes = next.trees().iter().map(|t| size_of(&self.tree(*t))).sum::<u64>() + next.sums.and_then(|n| std::fs::metadata(self.sums_file(n)).ok()).map_or(0, |m| m.len());
        self.publish(next)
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
        let named: HashSet<String> = self.manifest.trees().iter().map(u64::to_string).collect();
        for old in std::fs::read_dir(self.folder.join(TREES)).into_iter().flatten().flatten() {
            if !named.contains(old.file_name().to_string_lossy().as_ref()) {
                for table in TABLES {
                    let _ = std::fs::remove_file(old.path().join(format!("{table}.parquet")));
                }
                let _ = std::fs::remove_dir(old.path());
            }
        }
        let own = self.manifest.sums.map(|n| self.sums_file(n));
        for old in std::fs::read_dir(self.folder.join(SUMS)).into_iter().flatten().flatten().filter(|e| Some(e.path()) != own) {
            let _ = std::fs::remove_file(old.path());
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
        std::fs::create_dir_all(self.folder.join(SUMS)).map_err(|e| Error::file(&self.folder, e))?;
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
        if let Some(old) = next.sums {
            copy(&Table::open(&self.sums_file(old), Some(key))?, &self.sums_file(base), encrypted.then_some(key))?;
            next.sums = Some(base);
        }
        self.hashes().reseal(key, encrypted)?;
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
