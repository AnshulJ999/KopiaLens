//! Work on a drive as a process of its own, since a disk that stops answering can hang a thread for ever, but a process can
//! always be ended.
//!
//! The first line on stdin says what to do, as JSON. While the work goes on, lines with `"progress": true` come out, and at
//! the end one with `"end": true`, and `"error"` when it failed. When stdin closes, the process ends at once.

use std::collections::HashSet;
use std::error::Error;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ahash::{AHashMap, AHashSet};
use kopialens_index::table::Key;
use kopialens_index::text::lower;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::groups::{Kept, Setting, kept, repositories};
use crate::hashes::{self, Kind, Print, version};
use crate::list::{List, REPOSITORY};
use crate::read::{ONLY_IN_CLOUD, id_of, seconds};
use crate::record::{Keep, Record, Update, Way};
use crate::sums::Held;
use crate::uploads::{Read as Records, Taker, Wanted as Missing};
use crate::walk::{Seen, Walk, way_below, whole};

type Any<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// What all kinds of work need to know.
#[derive(Clone, Serialize, Deserialize)]
pub struct Drive {
    /// The folder of its record.
    pub record: PathBuf,
    /// 64 hexadecimal digits, where records are encrypted.
    pub key: Option<String>,
    pub top: PathBuf,
    /// The top of the list is the top of a drive.
    pub is_drive: bool,
    pub threads: usize,
    /// Its disk has to move for each folder.
    #[serde(default)]
    pub is_slow: bool,
    pub settings: Settings,
}

/// What somebody chose for a drive.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Groups of folders that keep only their newest files.
    pub groups: Vec<String>,
    /// Folders with a choice of their own: the names that lead to each, with `/` between them.
    pub folders: Vec<(String, Setting)>,
}

#[derive(Serialize, Deserialize)]
pub struct ListJob {
    #[serde(flatten)]
    pub drive: Drive,
    pub volume: String,
    pub keep: Keep,
    /// Snapshots something still needs.
    #[serde(default)]
    pub needed: Vec<u32>,
    pub snapshot: bool,
    /// All of it is to be read, even if the system could tell what changed.
    pub whole: bool,
    /// Only what the system tells of is read. Where it can't tell, nothing happens.
    #[serde(default)]
    pub only_refresh: bool,
    /// The program that asks Everything, for a list that stands until the first one is made. Only on Windows.
    #[serde(default)]
    pub everything: Option<PathBuf>,
    /// The same program, for the size of kopia repositories.
    #[serde(default)]
    pub weighs: Option<PathBuf>,
    /// Bytes of repositories that somebody else knows, by the names that lead to each.
    #[serde(default)]
    pub sizes: Vec<(String, u64)>,
    /// The time to give the list, in seconds since 1970, instead of now.
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Serialize, Deserialize)]
pub struct HashJob {
    #[serde(flatten)]
    pub drive: Drive,
    /// Also files that have a fingerprint from a backup.
    pub all: bool,
}

/// Takes over the fingerprints that Backblaze has.
#[derive(Serialize, Deserialize)]
pub struct TakeJob {
    #[serde(flatten)]
    pub drive: Drive,
    /// Backblaze's data folder.
    pub backblaze: PathBuf,
}

#[derive(Serialize, Deserialize)]
pub struct CheckJob {
    #[serde(flatten)]
    pub drive: Drive,
    /// The newest list without one.
    pub snapshot: Option<u32>,
    /// The folder that was restored, as the names that lead to it, and where it is now.
    pub from: String,
    pub restored: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Job {
    List(ListJob),
    Hash(HashJob),
    Take(TakeJob),
    Check(CheckJob),
}

impl Job {
    pub fn drive_mut(&mut self) -> &mut Drive {
        match self {
            Job::List(job) => &mut job.drive,
            Job::Hash(job) => &mut job.drive,
            Job::Take(job) => &mut job.drive,
            Job::Check(job) => &mut job.drive,
        }
    }
}

/// How often all is read although the system tells what changed.
const WHOLE_AFTER_DAYS: i64 = if cfg!(target_os = "macos") { 7 } else { 30 };
const EVERY: Duration = Duration::from_millis(500);
/// How often fingerprints are put on disk while more are made.
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// Files that are opened together and then read in the order they lie on the disk, and how many this process needs for itself.
const TOGETHER: usize = 1000;
const SPARE: usize = 64;
/// Tries, a tenth of a second apart, to open a file while the system has no room for one more.
const PATIENCE: usize = 300;
/// How long a drive waits for its turn with Everything before it goes on without it.
#[cfg(windows)]
const TURN: Duration = Duration::from_secs(60);
/// Examples of each kind in the answer about a restored folder.
const MOST_NAMED: usize = 1000;

fn now() -> i64 {
    seconds(Ok(std::time::SystemTime::now()))
}

fn say(line: &Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub fn main() -> i32 {
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).is_err() || line.trim().is_empty() {
        return 2;
    }
    std::thread::spawn(|| {
        let mut rest = [0u8; 64];
        while io::stdin().read(&mut rest).is_ok_and(|n| n > 0) {}
        std::process::exit(3);
    });
    #[cfg(target_os = "macos")]
    crate::mac::leave_all_as_it_is();
    let done = serde_json::from_str::<Job>(&line).map_err(Into::into).and_then(|job| run(&job, &say));
    match done {
        Ok(mut end) => {
            end["end"] = json!(true);
            say(&end);
            0
        }
        Err(e) => {
            let is_damaged = e.downcast_ref::<kopialens_index::Error>().is_some_and(kopialens_index::Error::is_damage);
            say(&json!({"end": true, "error": e.to_string(), "is_damaged": is_damaged}));
            1
        }
    }
}

pub fn run(job: &Job, say: &(dyn Fn(&Value) + Sync)) -> Any<Value> {
    match job {
        Job::List(job) => list(job, say),
        Job::Hash(job) => hash(job, say),
        Job::Take(job) => take(job, say),
        Job::Check(job) => check(job, say),
    }
}

/// Does something while another thread tells how far it is.
fn watched<T>(say: &(dyn Fn(&Value) + Sync), about: impl Fn() -> Value + Sync, work: impl FnOnce() -> T) -> T {
    let is_done = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let teller = threads.spawn(|| {
            while !is_done.load(Ordering::Acquire) {
                std::thread::park_timeout(EVERY);
                if !is_done.load(Ordering::Acquire) {
                    let mut line = about();
                    line["progress"] = json!(true);
                    say(&line);
                }
            }
        });
        let out = work();
        is_done.store(true, Ordering::Release);
        teller.thread().unpark();
        out
    })
}

impl Drive {
    fn key(&self) -> Any<Option<Key>> {
        let Some(text) = &self.key else { return Ok(None) };
        let digits: Option<Vec<u8>> = (0..32).map(|i| u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
        let key: [u8; 32] = digits.and_then(|d| d.try_into().ok()).ok_or("the key isn't one")?;
        Ok(Some(Key(key)))
    }

    fn open(&self) -> Any<Record> {
        Ok(Record::open(&self.record, self.key()?)?.ok_or("this drive has no list yet")?)
    }

    fn kept(&self, list: &List) -> Kept {
        let own: Vec<(Vec<String>, Setting)> =
            self.settings.folders.iter().filter(|f| f.1 != Setting::Skip).map(|(way, s)| (way.split('/').map(str::to_owned).collect(), *s)).collect();
        kept(list, &self.settings.groups, &own, cfg!(windows), self.is_drive)
    }

    /// Which folders keep only their newest files, and what the topmost of them hold.
    fn latest(&self, list: &List) -> (Vec<bool>, Vec<Held>) {
        let kept = self.kept(list);
        let held = |f: u32| (list.way(f).join("/"), list.files_below(f).len() as u64, list.files_below(f).map(|i| list.size.get(i)).sum());
        (kept.is_latest, kept.tops.iter().map(|t| held(t.0)).collect())
    }

    fn skipped(&self) -> impl Iterator<Item = &str> {
        self.settings.folders.iter().filter(|f| f.1 == Setting::Skip).map(|f| f.0.as_str())
    }
}

fn folded(way: &str) -> String {
    if cfg!(windows) { lower(way) } else { way.to_owned() }
}

// ---- the list

/// A new list, how it was made, and where the system's history of changes was before that.
struct Made {
    list: List,
    way: Way,
    mark: Value,
}

fn list(job: &ListJob, say: &(dyn Fn(&Value) + Sync)) -> Any<Value> {
    let (drive, start, at) = (&job.drive, Instant::now(), job.at.unwrap_or_else(now));
    let key = drive.key()?;
    let mut record = match Record::open(&drive.record, key.clone())? {
        Some(record) if record.manifest.volume != job.volume => return Err("this record belongs to another drive".into()),
        Some(record) => record,
        None => Record::new(&drive.record, job.volume.clone(), String::new(), std::path::MAIN_SEPARATOR, cfg!(windows), key),
    };
    record.manifest.top = drive.top.display().to_string();
    let settings = json!(drive.settings);
    if record.manifest.generation == 0 {
        for_now(job, &mut record, &settings, at, say);
    }
    let before = if record.manifest.generation > 0 { Some(record.list()?) } else { None };
    let is_same_choice = record.manifest.settings == settings;
    // Who chose something for a repository's own folder wants to see into it
    let wanted: HashSet<String> = drive.settings.folders.iter().filter(|f| f.1 != Setting::Skip).map(|f| folded(&f.0)).collect();
    let is_closed = |path: &Path| way_below(path, &drive.top).is_none_or(|way| !wanted.contains(&folded(&way.join("/"))));
    // An earlier version went into all of them
    let is_open = |list: &List| repositories(list).iter().any(|f| list.folders.state[*f as usize] == 0 && !wanted.contains(&folded(&list.way(*f).join("/"))));
    let may_refresh = !job.whole && is_same_choice && at - record.manifest.read_whole < WHOLE_AFTER_DAYS * 86_400 && !before.as_ref().is_some_and(is_open);

    let skipped: HashSet<String> = drive.skipped().map(folded).collect();
    let is_skipped = |path: &Path| !skipped.is_empty() && way_below(path, &drive.top).is_some_and(|way| skipped.contains(&folded(&way.join("/"))));
    let (seen, stop) = (Seen::default(), AtomicBool::new(false));
    let walk = Walk {
        threads: drive.threads,
        in_order: drive.is_slow,
        is_calm: drive.is_slow,
        skip: &is_skipped,
        closes: &is_closed,
        stop: &stop,
        seen: &seen,
        knows_moved: cfg!(windows),
    };
    let known = before.as_ref().map_or(0, List::files);
    let about = || {
        let of = |n: &AtomicU64| n.load(Ordering::Relaxed);
        json!({"files": of(&seen.files), "folders": of(&seen.folders), "bytes": of(&seen.bytes), "before": known})
    };
    let made = watched(say, about, || make(job, before.as_ref(), &record.manifest.mark, may_refresh, &walk))?;
    let Some(Made { mut list, way, mark }) = made else { return Ok(json!({"way": null})) };
    list.check()?;

    let was = before.as_ref().map(|b| drive.kept(b).is_latest).unwrap_or_default();
    let (is, mut held) = drive.latest(&list);
    let weights = weights(job, &record.manifest.repositories, &list);
    for (way, files, bytes) in &weights {
        for h in &mut held {
            if h.0 == *way {
                (h.1, h.2) = (*files, *bytes);
            } else if way.strip_prefix(h.0.as_str()).is_some_and(|rest| rest.starts_with('/')) {
                (h.1, h.2) = (h.1 + files, h.2 + bytes);
            }
        }
    }
    let forget = |past: &List| drive.latest(past);
    record.update(
        Update {
            before: before.as_ref(),
            forgets: (&was, &is),
            held,
            forget: (!is_same_choice && before.is_some()).then_some(&forget),
            settings,
            repositories: weights,
            mark,
            at,
            is_whole: way != Way::Journal,
            needed: &job.needed,
            snapshot: job.snapshot.then_some(way),
            list: &mut list,
        },
        job.keep,
    )?;
    let of = |n: &AtomicU64| n.load(Ordering::Relaxed);
    Ok(json!({
        "way": way, "files": list.files(), "folders": list.folders.parent.len(), "generation": record.manifest.generation, "bytes": record.manifest.bytes,
        "read": of(&seen.folders), "unreadable": of(&seen.unreadable), "failed": of(&seen.failed), "seconds": start.elapsed().as_secs_f64(),
    }))
}

/// Files and bytes of the repositories the list doesn't go into: what Everything says now, else what somebody else knows, else
/// what was known before.
fn weights(job: &ListJob, before: &[Held], list: &List) -> Vec<Held> {
    let one = |folder: u32| {
        let names = list.way(folder);
        let way = names.join("/");
        let old = before.iter().find(|h| h.0 == way);
        // Looking behind an open page asks nobody
        if let Some(old) = old.filter(|_| !job.snapshot) {
            return Some(old.clone());
        }
        #[cfg(windows)]
        if let Some((files, bytes)) = job.weighs.as_ref().and_then(|es| crate::everything::weigh(es, &names.iter().fold(job.drive.top.clone(), |p, n| p.join(n)))) {
            return Some((way, files, bytes));
        }
        let known = job.sizes.iter().find(|s| folded(&s.0) == folded(&way));
        known.map(|s| (way, old.map_or(0, |o| o.1), s.1)).or_else(|| old.cloned())
    };
    list.closed_repositories().filter_map(one).collect()
}

/// Everything answers one question after another, so the drives take turns, and patience with it begins with each one's own.
/// `None`: the others took too long.
#[cfg(windows)]
fn turn(record: &Path) -> io::Result<Option<std::fs::File>> {
    let folder = record.parent().unwrap_or(record);
    std::fs::create_dir_all(folder)?;
    let (lock, begun) = (std::fs::File::create(folder.join("everything.lock"))?, Instant::now());
    while begun.elapsed() < TURN {
        if lock.try_lock().is_ok() {
            return Ok(Some(lock));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(None)
}

/// Writes what Everything knows of the drive, and tells of it with a line `"first": true`. No snapshot is made of it, and the
/// list that is read from the drive takes its place.
#[cfg(windows)]
fn for_now(job: &ListJob, record: &mut Record, settings: &Value, at: i64, say: &(dyn Fn(&Value) + Sync)) {
    let drive = &job.drive;
    let Some(es) = job.everything.as_ref().filter(|_| drive.is_drive && !job.only_refresh) else { return };
    let skipped: HashSet<String> = drive.skipped().map(folded).collect();
    let turn = turn(&drive.record);
    if matches!(turn, Ok(None)) {
        return tracing::debug!("no first list from Everything: it is busy with other drives");
    }
    let read = crate::everything::read(es, &drive.top.to_string_lossy(), &skipped);
    drop(turn);
    let made = read.map_err(|e| e.to_string()).and_then(|mut list| {
        let forgets: (&[bool], &[bool]) = (&[], &[]);
        let files = list.files();
        let update = Update {
            list: &mut list,
            before: None,
            forgets,
            held: vec![],
            forget: None,
            settings: settings.clone(),
            repositories: vec![],
            mark: Value::Null,
            at,
            is_whole: false,
            snapshot: None,
            needed: &[],
        };
        record.update(update, job.keep).map_err(|e| e.to_string())?;
        Ok(files)
    });
    match made {
        Ok(files) => say(&json!({"progress": true, "first": true, "files": 0, "before": files})),
        Err(e) => tracing::debug!("no first list from Everything: {e}"),
    }
}

#[cfg(not(windows))]
fn for_now(_job: &ListJob, _record: &mut Record, _settings: &Value, _at: i64, _say: &(dyn Fn(&Value) + Sync)) {}

/// `None`: only a refresh was wanted, and the system can't tell what changed.
#[cfg(windows)]
fn make(job: &ListJob, before: Option<&List>, mark: &Value, may_refresh: bool, walk: &Walk) -> Any<Option<Made>> {
    use crate::walk::refresh;
    use crate::windows::{Journal, Mark};
    let top = &job.drive.top;
    let text = top.to_string_lossy();
    // A share has no journal
    let volume = text.get(..2).filter(|t| t.ends_with(':')).map(|letter| std::ffi::OsString::from(format!(r"\\.\{letter}")));
    let journal = volume.as_ref().and_then(|v| Journal::open(v).ok());
    if let (Some(journal), Some(before), true) = (&journal, before, may_refresh)
        && let Ok(mark) = serde_json::from_value::<Mark>(mark.clone())
        && let Ok(Some((changed, next))) = journal.since(&mark)
    {
        return Ok(Some(Made { list: refresh(top, before, &changed, walk)?, way: Way::Journal, mark: json!(next) }));
    }
    if job.only_refresh {
        return Ok(None);
    }
    let mark = journal.and_then(|j| j.now().ok()).map_or(Value::Null, |m| json!(m));
    Ok(Some(Made { list: whole(top, id_of(top)?, before, walk)?, way: Way::Folders, mark }))
}

#[cfg(target_os = "macos")]
fn make(job: &ListJob, before: Option<&List>, mark: &Value, may_refresh: bool, walk: &Walk) -> Any<Option<Made>> {
    use crate::mac::{Journal, Mark};
    use crate::walk::{numbers_of, refresh, silent};
    const A_DAY: i64 = 86_400;
    let top = &job.drive.top;
    let journal = Journal::open(top).ok();
    if let (Some(journal), Some(before), true) = (&journal, before, may_refresh)
        && let Ok(mark) = serde_json::from_value::<Mark>(mark.clone())
        && let Ok(Some((changed, next))) = journal.since(&mark)
    {
        let mut numbers = numbers_of(before, top, changed.iter().map(|c| (c.0.as_path(), c.1)));
        numbers.extend(silent(before, mark.at - A_DAY));
        return Ok(Some(Made { list: refresh(top, before, &numbers, walk)?, way: Way::Journal, mark: json!(next) }));
    }
    if job.only_refresh {
        return Ok(None);
    }
    let mark = journal.map_or(Value::Null, |j| json!(j.now()));
    Ok(Some(Made { list: whole(top, id_of(top)?, before, walk)?, way: Way::Folders, mark }))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn make(job: &ListJob, before: Option<&List>, _mark: &Value, _may_refresh: bool, walk: &Walk) -> Any<Option<Made>> {
    if job.only_refresh {
        return Ok(None);
    }
    let top = &job.drive.top;
    Ok(Some(Made { list: whole(top, id_of(top)?, before, walk)?, way: Way::Folders, mark: Value::Null }))
}

// ---- fingerprints

/// A file to read, and what is expected of it.
struct Wanted {
    path: PathBuf,
    kind: Kind,
    size: u64,
    changed: Option<i64>,
}

#[derive(Default)]
struct Reading {
    files: AtomicU64,
    bytes: AtomicU64,
}

pub(crate) fn stand_back() {
    #[cfg(windows)]
    crate::windows::stand_back();
    #[cfg(target_os = "macos")]
    crate::mac::stand_back();
    #[cfg(target_os = "linux")]
    crate::linux::stand_back();
}

fn place_of(file: &std::fs::File) -> u64 {
    #[cfg(windows)]
    return crate::windows::place_of(file);
    #[cfg(unix)]
    file.metadata().map_or(0, |m| std::os::unix::fs::MetadataExt::ino(&m))
}

/// How many files may be open at once, after asking the system for as many as it gives. Macs begin with 256.
#[cfg(unix)]
fn most_open() -> usize {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    /// macOS refuses more, whatever it says the limit is.
    const MOST: u64 = if cfg!(target_os = "macos") { 10_240 } else { 65_536 };
    let now = getrlimit(Resource::Nofile);
    let wanted = now.maximum.map_or(MOST, |m| m.min(MOST));
    if now.current.is_some_and(|c| c < wanted) {
        let _ = setrlimit(Resource::Nofile, Rlimit { current: Some(wanted), maximum: now.maximum });
    }
    getrlimit(Resource::Nofile).current.map_or(MOST, |c| c.min(MOST)) as usize
}

#[cfg(not(unix))]
fn most_open() -> usize {
    usize::MAX
}

/// Whether the system had no room for one more open file, which says nothing about the file.
fn is_too_many(e: &io::Error) -> bool {
    e.raw_os_error().is_some_and(|n| if cfg!(windows) { n == 4 } else { n == 23 || n == 24 })
}

/// Reads files on some threads, each time a number of them in the order they have on the disk. One that isn't as expected,
/// or changes while it is read, comes out as an error.
fn read_all(all: &[Wanted], threads: usize, is_calm: bool, seen: &Reading, each: &(dyn Fn(usize, io::Result<hashes::Value>) + Sync)) {
    let next = AtomicUsize::new(0);
    let together = (most_open().saturating_sub(SPARE) / threads.max(1)).clamp(1, TOGETHER);
    let is_as = |file: &std::fs::File, w: &Wanted| file.metadata().is_ok_and(|m| m.len() == w.size && w.changed.is_none_or(|c| seconds(m.modified()) == c));
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                if is_calm {
                    stand_back();
                }
                let mut room = vec![];
                loop {
                    let mut at = next.fetch_add(together, Ordering::Relaxed);
                    if at >= all.len() {
                        return;
                    }
                    let (to, mut tries) = (all.len().min(at + together), 0);
                    while at < to {
                        let mut some: Vec<(u64, usize, std::fs::File)> = vec![];
                        while at < to {
                            match hashes::open(&all[at].path) {
                                Ok(file) => some.push((place_of(&file), at, file)),
                                // What is open is read and closed first
                                Err(e) if is_too_many(&e) && (!some.is_empty() || tries < PATIENCE) => break,
                                Err(e) => each(at, Err(e)),
                            }
                            at += 1;
                        }
                        if some.is_empty() && at < to {
                            tries += 1;
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        some.sort_unstable_by_key(|f| (f.0, f.1));
                        for (_, i, mut file) in some {
                            let w = &all[i];
                            let print = if is_as(&file, w) {
                                hashes::of_file(&mut file, w.kind, &mut room, |n| {
                                    seen.bytes.fetch_add(n, Ordering::Relaxed);
                                })
                            } else {
                                Err(io::ErrorKind::InvalidData.into())
                            };
                            let print = print.and_then(|p| if is_as(&file, w) { Ok(p) } else { Err(io::ErrorKind::InvalidData.into()) });
                            seen.files.fetch_add(1, Ordering::Relaxed);
                            each(i, print);
                        }
                    }
                }
            });
        }
    });
}

/// The version of every file of a list, by its number.
pub fn versions(list: &List) -> Vec<u64> {
    let of_folder = |folder: u32| {
        let way = list.way(folder);
        list.files_in(folder).map(|f| version(way.iter().copied().chain([list.names.get(list.name[f])]), list.size.get(f), list.changed.get(f))).collect::<Vec<_>>()
    };
    (0..list.folders.parent.len() as u32).into_par_iter().flat_map_iter(of_folder).collect()
}

fn is_in_cloud(attributes: u32) -> bool {
    const OFFLINE: u32 = 0x1000;
    attributes & ONLY_IN_CLOUD != 0 || cfg!(windows) && attributes & OFFLINE != 0
}

fn hash(job: &HashJob, say: &(dyn Fn(&Value) + Sync)) -> Any<Value> {
    let (drive, start) = (&job.drive, Instant::now());
    let record = drive.open()?;
    let list = record.list()?;
    let (is_latest, all, store) = (drive.kept(&list).is_latest, versions(&list), record.hashes());
    let known = store.load()?;
    let (mut wanted, mut numbers) = (vec![], vec![]);
    for folder in (0..list.folders.parent.len() as u32).filter(|f| !is_latest[*f as usize]) {
        let mut path = None;
        for file in list.files_in(folder).filter(|f| !is_in_cloud(list.attributes.get(*f))) {
            if known.get(all[file]).is_some_and(|p| !job.all || p.kind == Kind::Blake3) {
                continue;
            }
            let path = path.get_or_insert_with(|| list.way(folder).into_iter().fold(drive.top.clone(), |p, n| p.join(n)));
            wanted.push(Wanted { path: path.join(list.names.get(list.name[file])), kind: Kind::Blake3, size: list.size.get(file), changed: Some(list.changed.get(file)) });
            numbers.push(all[file]);
        }
    }
    let of_all: u64 = wanted.iter().map(|w| w.size).sum();
    let (seen, failed, made) = (Reading::default(), AtomicU64::new(0), Mutex::new((Instant::now(), Vec::<Print>::new())));
    let trouble = Mutex::new(None::<kopialens_index::Error>);
    let about = || json!({"files": seen.files.load(Ordering::Relaxed), "bytes": seen.bytes.load(Ordering::Relaxed), "of_files": wanted.len(), "of_bytes": of_all});
    let each = |i: usize, print: io::Result<hashes::Value>| {
        let Ok(value) = print else {
            failed.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let ready = {
            let mut made = made.lock().unwrap_or_else(PoisonError::into_inner);
            made.1.push(Print { version: numbers[i], kind: Kind::Blake3, value, at: now() as u32 });
            if made.0.elapsed() < SAVE_EVERY {
                return;
            }
            made.0 = Instant::now();
            // Held on to, so that two threads never write the same file
            store.add(std::mem::take(&mut made.1))
        };
        if let Err(e) = ready {
            trouble.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(e);
        }
    };
    watched(say, about, || read_all(&wanted, drive.threads, true, &seen, &each));
    store.add(std::mem::take(&mut made.lock().unwrap_or_else(PoisonError::into_inner).1))?;
    if let Some(e) = trouble.into_inner().unwrap_or_else(PoisonError::into_inner) {
        return Err(e.into());
    }
    tidy(drive, &record, &all);
    Ok(
        json!({"files": seen.files.load(Ordering::Relaxed), "bytes": seen.bytes.load(Ordering::Relaxed), "failed": failed.load(Ordering::Relaxed), "seconds": start.elapsed().as_secs_f64()}),
    )
}

/// Lets go of fingerprints whose versions of files are in no list any more.
fn tidy(drive: &Drive, record: &Record, all: &[u64]) {
    let tidied = record.hashes().tidy(|| {
        // A new list can have been made while the files were read
        let now = Record::open(&record.folder, drive.key().ok().flatten())?.ok_or(kopialens_index::Error::NoIndex)?;
        let mut needed: AHashSet<u64> = all.iter().copied().collect();
        needed.extend(versions(&now.list()?));
        needed.extend(versions(&now.ended()?));
        Ok(needed)
    });
    if let Err(e) = tidied {
        tracing::debug!("the fingerprints weren't put together: {e}");
    }
}

/// Goes through Backblaze's records for the files of a list that have no fingerprint yet.
fn take(job: &TakeJob, say: &(dyn Fn(&Value) + Sync)) -> Any<Value> {
    const WHOLE_AFTER_DAYS: i64 = 30;
    let (drive, start) = (&job.drive, Instant::now());
    let record = drive.open()?;
    let list = record.list()?;
    let (is_latest, all, store) = (drive.kept(&list).is_latest, versions(&list), record.hashes());
    let known = store.load()?;
    let mut wanted = Missing::default();
    for folder in (0..list.folders.parent.len() as u32).filter(|f| !is_latest[*f as usize]) {
        let way = list.way(folder);
        for file in list.files_in(folder).filter(|f| known.get(all[*f]).is_none()) {
            wanted.add(way.iter().copied().chain([list.names.get(list.name[file])]), list.size.get(file), list.changed.get(file));
        }
    }
    let state = record.folder.join("hashes").join("backblaze.json");
    let read: Option<Records> = std::fs::read(&state).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let settings = json!(drive.settings);
    let mut read = read.filter(|r| r.settings == settings && now() - r.whole < WHOLE_AFTER_DAYS * 86_400).unwrap_or_else(|| Records::none(now(), settings));
    let (records, of_all) = read.open(&job.backblaze)?;
    read.note(&job.backblaze)?;
    let (mut taker, seen) = (Taker::new(&drive.top, &wanted), AtomicU64::new(0));
    let about = || json!({"bytes": seen.load(Ordering::Relaxed), "of_bytes": of_all});
    watched(say, about, || {
        records.iter().try_for_each(|record| {
            taker.read(record, |bytes| {
                seen.fetch_add(bytes, Ordering::Relaxed);
            })
        })
    })?;
    let found = std::mem::take(&mut taker.found);
    let files = found.iter().map(|p| p.version).collect::<AHashSet<_>>().len();
    store.add(found)?;
    tidy(drive, &record, &all);
    // What was read counts only once it is on disk
    if let Some(folder) = state.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&state, serde_json::to_vec(&read)?)?;
    Ok(json!({"files": files, "of_files": wanted.len(), "read": records.len(), "bytes": of_all, "seconds": start.elapsed().as_secs_f64()}))
}

// ---- a restored folder against the list

/// What came out for the files of a kind: how many, and some of them.
#[derive(Default)]
struct Named {
    count: u64,
    some: Vec<String>,
}

impl Named {
    fn add(&mut self, path: String) {
        self.count += 1;
        if self.some.len() < MOST_NAMED {
            self.some.push(path);
        }
    }
}

fn check(job: &CheckJob, say: &(dyn Fn(&Value) + Sync)) -> Any<Value> {
    let (drive, start) = (&job.drive, Instant::now());
    let record = drive.open()?;
    let newest = record.list()?;
    let (list, held) = match job.snapshot {
        Some(number) => record.snapshot(number, &newest).map(|s| (s.list, s.held))?,
        None => (newest, vec![]),
    };
    let top = list.find(job.from.split('/'), cfg!(windows)).ok_or("the list doesn't have this folder")?;
    let (walked, stop) = (Seen::default(), AtomicBool::new(false));
    let walk = Walk { threads: drive.threads, in_order: drive.is_slow, is_calm: false, skip: &|_| false, closes: &|_| false, stop: &stop, seen: &walked, knows_moved: false };
    let about = || json!({"looked": walked.files.load(Ordering::Relaxed)});
    let there = watched(say, about, || whole(&job.restored, id_of(&job.restored)?, None, &walk))?;

    // Each expected folder beside the restored one with its name
    let way = |folder: u32| list.way(folder)[list.way(top).len()..].join("/");
    let named = |folder: u32, file: usize| [way(folder).as_str(), list.names.get(list.name[file])].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/");
    let (mut beside, mut matched, mut unknown) = (AHashMap::from([(top, 0u32)]), 0u64, 0u64);
    let (mut missing, mut different, mut unproven) = (Named::default(), Named::default(), Named::default());
    let (prints, all) = (record.hashes().load()?, versions(&list));
    let (mut wanted, mut expected) = (vec![], vec![]);

    for folder in top..list.folders.end[top as usize] {
        let Some(other) = beside.get(&folder).copied() else {
            list.files_in(folder).for_each(|f| missing.add(named(folder, f)));
            continue;
        };
        if list.folders.state[folder as usize] == REPOSITORY || held.binary_search_by_key(&folder, |h| h.0).is_ok() {
            unknown += there.files_below(other).len() as u64;
            continue;
        }
        let by_name: AHashMap<String, usize> = there.files_in(other).map(|f| (folded(there.names.get(there.name[f])), f)).collect();
        let folders: AHashMap<String, u32> = there.subfolders(other).map(|f| (folded(there.folder_name(f)), f)).collect();
        beside.extend(list.subfolders(folder).filter_map(|f| Some((f, *folders.get(&folded(list.folder_name(f)))?))));
        for file in list.files_in(folder) {
            let Some(found) = by_name.get(&folded(list.names.get(list.name[file]))).copied() else {
                missing.add(named(folder, file));
                continue;
            };
            matched += 1;
            if there.size.get(found) != list.size.get(file) {
                different.add(named(folder, file));
                continue;
            }
            match prints.get(all[file]) {
                Some(print) => {
                    let path = there.way(other).into_iter().fold(job.restored.clone(), |p, n| p.join(n)).join(there.names.get(there.name[found]));
                    wanted.push(Wanted { path, kind: print.kind, size: list.size.get(file), changed: None });
                    expected.push((folder, file, print.value));
                }
                None => unproven.add(named(folder, file)),
            }
        }
    }
    let extra = there.files() as u64 - matched - unknown;

    let (seen, of_all) = (Reading::default(), wanted.iter().map(|w| w.size).sum::<u64>());
    let (same, results) = (AtomicU64::new(0), Mutex::new((different, Named::default())));
    let about = || json!({"files": seen.files.load(Ordering::Relaxed), "bytes": seen.bytes.load(Ordering::Relaxed), "of_files": wanted.len(), "of_bytes": of_all});
    let each = |i: usize, print: io::Result<hashes::Value>| {
        let (folder, file, value) = &expected[i];
        let mut results = results.lock().unwrap_or_else(PoisonError::into_inner);
        match print {
            Ok(found) if found == *value => {
                same.fetch_add(1, Ordering::Relaxed);
            }
            Ok(_) => results.0.add(named(*folder, *file)),
            Err(_) => results.1.add(named(*folder, *file)),
        }
    };
    watched(say, about, || read_all(&wanted, drive.threads, false, &seen, &each));
    let (different, unreadable) = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    let shown = |n: Named| json!({"files": n.count, "some": n.some});
    Ok(json!({
        "same": same.load(Ordering::Relaxed), "different": shown(different), "missing": shown(missing), "unproven": shown(unproven), "unreadable": shown(unreadable),
        "extra": extra, "not_kept": held.iter().filter(|h| (top..list.folders.end[top as usize]).contains(&h.0)).map(|h| h.1).sum::<u64>(), "seconds": start.elapsed().as_secs_f64(),
    }))
}
