//! The lists of this computer's drives: what somebody chose for them, when they are made, and the processes that make them.
//!
//! Nothing is read before somebody has set them up. Each list is made by this very program, started with `--drive`
//! (`kopialens_disk::job`), so that a disk that stops answering never holds up the server.
//!
//! Drives of other computers stand among them. Their lists are made there and come in ready ([`crate::computers`]).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use axum::http::StatusCode;
use kopialens_disk::groups::{GROUPS, Setting};
use kopialens_disk::job::{CheckJob, Drive, HashJob, Job, ListJob, Settings, TakeJob};
use kopialens_disk::record::{Keep, Manifest, Record};
use kopialens_disk::{sent as from_elsewhere, volume};
use kopialens_index::source::separator_of;
use kopialens_index::table::Key;
use kopialens_index::text::lower;
use kopialens_state::now;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::disk::{self, Place};
use crate::help::apart;
use crate::refusal::Refusal;
use crate::run::{self, Running};
use crate::{Answer, App, Shared, backblaze, computers, drive_lists, everything, helper, index_copies, sent};

/// Hours between two lists somebody can choose. 0: only when somebody starts one.
const EVERY: [f64; 7] = [1.0, 6.0, 12.0, 24.0, 72.0, 168.0, 0.0];
const HOUR: f64 = 3600.0;
/// Drives that are read at the same time.
const AT_ONCE: usize = 3;
/// A process whose numbers stand still for this long is ended.
const STALL: Duration = Duration::from_secs(300);
/// Seconds before a drive whose list couldn't be made is tried again by itself.
const AGAIN: f64 = HOUR;
/// Seconds after an index run in which a daily list may come early, so that the disks are awake once and not twice.
const BESIDE_INDEX: f64 = 1800.0;
/// Checks of restored folders that are remembered.
const CHECKS: usize = 10;

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- what somebody chose

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// When this was set up. `None`: not yet, and then nothing is read.
    pub set_up: Option<f64>,
    pub every_hours: f64,
    pub keep: Keep,
    /// Groups of folders that keep only their newest files.
    pub groups: Vec<String>,
    /// Take over the fingerprints that backups have of files.
    pub prints: bool,
    /// Read every file for a fingerprint of its own.
    pub read_files: bool,
    /// Let Everything make the first list, until KopiaLens's own is there.
    pub everything: bool,
    pub drives: Vec<Chosen>,
    /// Other computers that send the lists of their drives.
    pub computers: Vec<computers::Computer>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chosen {
    pub id: String,
    /// The id of the computer it belongs to. Empty: this one.
    pub computer: String,
    pub path: String,
    pub on: bool,
    /// Folders with a choice of their own, as the names that lead to them.
    pub folders: Vec<(String, Setting)>,
    /// Reading its files for fingerprints was put off.
    pub is_paused: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            set_up: None,
            every_hours: 24.0,
            keep: Keep::default(),
            groups: GROUPS.map(str::to_owned).to_vec(),
            prints: true,
            read_files: false,
            everything: true,
            drives: vec![],
            computers: vec![],
        }
    }
}

impl Choice {
    pub fn drive(&self, id: &str) -> Option<&Chosen> {
        self.drives.iter().find(|d| d.id == id)
    }

    /// The drives of this computer whose lists are wanted.
    pub fn ours(&self) -> impl Iterator<Item = &Chosen> {
        self.drives.iter().filter(|d| d.on && d.computer.is_empty())
    }

    /// The computer a drive belongs to, when that isn't this one.
    pub fn computer(&self, id: &str) -> Option<&computers::Computer> {
        let of = self.drive(id).filter(|d| !d.computer.is_empty())?;
        self.computers.iter().find(|c| c.id == of.computer)
    }

    fn options(&self) -> Value {
        json!({"every_hours": self.every_hours, "keep": self.keep, "groups": self.groups, "prints": self.prints, "read_files": self.read_files, "everything": self.everything})
    }
}

/// A drive that is there now, or a place somebody added.
pub struct Found {
    pub id: String,
    pub path: String,
    pub used: u64,
    pub total: u64,
    pub kind: &'static str,
    pub place: Option<Place>,
}

pub fn found(app: &App) -> Vec<Found> {
    let one = |d: disk::Drive| {
        let id = volume::number_of(Path::new(&d.path), d.place.is_none());
        Found { id, kind: disk::kind(app, &d.path), path: d.path, used: d.used, total: d.total, place: d.place }
    };
    disk::drives(app).into_iter().map(one).collect()
}

/// The names that lead from a folder to a path in it, by the rules of the folder's own system. Empty for the folder itself.
pub fn way_below<'a>(path: &'a str, folder: &str) -> Option<Vec<&'a str>> {
    let fold = separator_of(folder) == '\\';
    let parts = |text: &'a str| text.split(if fold { ['\\', '/'].as_slice() } else { ['/'].as_slice() }).filter(|p| !p.is_empty()).collect::<Vec<_>>();
    let (path, folder) = (parts(path), folder.split(if fold { ['\\', '/'].as_slice() } else { ['/'].as_slice() }).filter(|p| !p.is_empty()).collect::<Vec<_>>());
    let is_same = |(a, b): (&&str, &&str)| if fold { lower(a) == lower(b) } else { a == b };
    (path.len() >= folder.len() && folder.iter().zip(&path).all(is_same)).then(|| path[folder.len()..].to_vec())
}

// ---- the state of everything

#[derive(Default)]
pub struct Drives {
    /// How the last try went, by drive.
    results: Mutex<Option<Value>>,
    manifests: Mutex<HashMap<String, (SystemTime, Arc<Manifest>)>>,
    work: Mutex<Vec<Arc<Work>>>,
    busy: (Mutex<Vec<(String, What)>>, Condvar),
    ids: AtomicU64,
    pub lists: drive_lists::Lists,
}

impl Drives {
    pub fn new_id(&self) -> u64 {
        self.ids.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// A comparison that another computer makes.
    pub fn elsewhere(&self, drive: &str) -> Arc<Work> {
        let work = Arc::new(Work::new(self.new_id(), drive, What::Check));
        held(&self.work).push(work.clone());
        work
    }

    /// That computer says how far it is.
    pub fn report(&self, id: u64, said: &Value) {
        let Some(work) = held(&self.work).iter().find(|w| w.id == id && w.what == What::Check).cloned() else { return };
        let mut now = held(&work.now);
        if matches!(now.state, "waiting" | "running") {
            now.state = ["waiting", "done", "failed", "stopped"].into_iter().find(|s| said["state"] == *s).unwrap_or("running");
            now.since.get_or_insert_with(Instant::now);
            (now.line, now.end) = (said["line"].clone(), said["end"].clone());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    List,
    /// Taking over fingerprints that backups have.
    Take,
    /// Reading files for fingerprints.
    Read,
    /// Comparing a restored folder with a list.
    Check,
}

impl What {
    fn name(self) -> &'static str {
        match self {
            What::List => "list",
            What::Take => "take",
            What::Read => "read",
            What::Check => "check",
        }
    }
}

/// One process, before, while, and after it runs.
pub struct Work {
    id: u64,
    pub drive: String,
    pub what: What,
    now: Mutex<Doing>,
    is_unwanted: AtomicBool,
}

struct Doing {
    /// `waiting`, `running`, `done`, `failed`, or `stopped`.
    state: &'static str,
    since: Option<Instant>,
    /// What the process said last on its way.
    line: Value,
    end: Value,
}

impl Work {
    fn new(id: u64, drive: &str, what: What) -> Work {
        let now = Mutex::new(Doing { state: "waiting", since: None, line: json!({}), end: Value::Null });
        Work { id, drive: drive.to_owned(), what, now, is_unwanted: AtomicBool::new(false) }
    }

    /// A comparison that couldn't even begin.
    pub fn failed(drive: &str, why: &str) -> Arc<Work> {
        let work = Work::new(0, drive, What::Check);
        {
            let mut now = held(&work.now);
            (now.state, now.end) = ("failed", json!({"error": why}));
        }
        Arc::new(work)
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn is_over(&self) -> bool {
        !matches!(held(&self.now).state, "waiting" | "running")
    }

    pub fn stop(&self) {
        self.is_unwanted.store(true, Ordering::Release);
    }

    /// For the KopiaLens that wanted it, under the number it has there.
    pub fn told(&self, id: u64) -> Value {
        let now = held(&self.now);
        json!({"id": id, "state": now.state, "line": now.line, "end": now.end})
    }

    pub fn shown(&self) -> Value {
        let now = held(&self.now);
        let mut out =
            json!({"id": self.id, "drive": self.drive, "what": self.what.name(), "state": now.state, "seconds": now.since.map_or(0.0, |s| s.elapsed().as_secs_f64().round())});
        for name in ["files", "folders", "bytes", "before", "of_files", "of_bytes"] {
            out[name] = now.line.get(name).cloned().unwrap_or(json!(0));
        }
        out
    }
}

fn results_file(app: &App) -> PathBuf {
    app.own.data.join("drives_state.json")
}

/// The folder a drive's list and its earlier states stand in.
pub fn folder(app: &App, id: &str) -> PathBuf {
    app.own.data.join("drives").join(id)
}

pub fn choice(app: &App) -> Arc<Choice> {
    Arc::new(serde_json::from_value(app.own.drives.read().as_ref().clone()).unwrap_or_default())
}

pub fn choose(app: &App, change: impl FnOnce(&mut Choice)) -> Result<(), Refusal> {
    let saved = app.own.drives.change(|file| {
        let mut new: Choice = serde_json::from_value(std::mem::take(file)).unwrap_or_default();
        change(&mut new);
        *file = json!(new);
        Ok::<_, kopialens_state::Error>(())
    });
    saved.map_err(|e| Refusal::failed(e.to_string()))?;
    app.excluded.forget();
    app.computers.bell.notify_waiters();
    Ok(())
}

fn results(app: &App) -> Value {
    let read = || app.own.vault.read_json(&results_file(app)).filter(Value::is_object).unwrap_or_else(|| json!({}));
    // What can't be read before somebody gives the password isn't taken for nothing
    if app.own.vault.is_shut() { read() } else { held(&app.drives.results).get_or_insert_with(read).clone() }
}

fn note(app: &App, id: &str, result: Value) {
    let mut all = results(app);
    if !all[id].is_object() {
        all[id] = json!({});
    }
    for (name, value) in result.as_object().into_iter().flatten() {
        all[id][name] = value.clone();
    }
    app.own.vault.write_json(&results_file(app), &all);
    *held(&app.drives.results) = Some(all);
}

/// What a drive's record says of itself. `None`: it has none yet.
pub fn manifest(app: &App, id: &str) -> Option<Arc<Manifest>> {
    let file = folder(app, id).join("manifest.json");
    let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
    if let Some((_, known)) = held(&app.drives.manifests).get(id).filter(|k| k.0 == written) {
        return Some(known.clone());
    }
    let read: Arc<Manifest> = Arc::new(serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?);
    held(&app.drives.manifests).insert(id.to_owned(), (written, read.clone()));
    Some(read)
}

/// The key for a drive's record, where it has one or a new one is to have one.
pub fn key(app: &App, id: &str) -> Result<Option<Key>, Refusal> {
    let is_needed = manifest(app, id).map_or_else(|| app.own.vault.covers_index(), |m| m.encrypted);
    match app.own.vault.key() {
        Some(key) if is_needed => Ok(Some(Key(key))),
        None if is_needed => Err(Refusal::Index(kopialens_index::Error::Locked)),
        _ => Ok(None),
    }
}

// ---- encryption

/// Every drive that has a record here.
pub fn folders(app: &App) -> Vec<String> {
    let all = std::fs::read_dir(app.own.data.join("drives")).into_iter().flatten().flatten();
    all.filter(|e| e.path().join("manifest.json").is_file()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| !from_elsewhere::is_passing(n)).collect()
}

/// The drives whose records stand otherwise than wanted.
pub fn unlike(app: &App, encrypted: bool) -> Vec<String> {
    folders(app).into_iter().filter(|id| manifest(app, id).is_some_and(|m| m.encrypted != encrypted)).collect()
}

/// Keeps every process away from a drive's record while this value lives.
pub struct KeptOut<'a>(&'a App, String);

impl Drop for KeptOut<'_> {
    fn drop(&mut self) {
        let (busy, freed) = &self.0.drives.busy;
        held(busy).retain(|b| b.0 != self.1);
        freed.notify_all();
    }
}

/// `None`: something is on for this drive.
pub fn keep_out<'a>(app: &'a App, id: &str) -> Option<KeptOut<'a>> {
    let mut busy = held(&app.drives.busy.0);
    if busy.iter().any(|b| b.0 == id) {
        return None;
    }
    busy.extend([What::List, What::Take, What::Read, What::Check].map(|what| (id.to_owned(), what)));
    Some(KeptOut(app, id.to_owned()))
}

/// Writes the records anew that stand otherwise than wanted: how many were, and how many are in use and come later.
pub fn seal(app: &App, key: &[u8; 32], encrypted: bool) -> Result<(usize, usize), String> {
    let (mut done, mut waiting) = (0, 0);
    for id in unlike(app, encrypted) {
        let Some(_alone) = keep_out(app, &id) else {
            waiting += 1;
            continue;
        };
        let _turn = app.drives.lists.hold();
        let place = folder(app, &id);
        let sealed = if from_elsewhere::is_from_elsewhere(&place) {
            from_elsewhere::reseal(&place, &Key(*key), encrypted)
        } else {
            Record::open(&place, Some(Key(*key))).and_then(|r| {
                let mut record = r.ok_or(kopialens_index::Error::NoIndex)?;
                record.reseal(&Key(*key), encrypted)?;
                record.tidy();
                Ok(())
            })
        };
        sealed.map_err(|e| format!("{id}: {e}"))?;
        drive_lists::forget(app, &id);
        done += 1;
    }
    Ok((done, waiting))
}

// ---- work

/// Starts something for a drive, or says what of that kind is on for it already. `then` hears how it ended.
fn submit(app: &App, drive: &str, what: What, job: Job, then: impl FnOnce(&Shared, &Value) + Send + 'static) -> Option<Arc<Work>> {
    let app = app.me()?;
    let mut all = held(&app.drives.work);
    if let Some(same) = all.iter().find(|w| w.drive == drive && w.what == what && what != What::Check && !w.is_over()) {
        return Some(same.clone());
    }
    let mut checks = all.iter().filter(|w| w.what == What::Check).count();
    all.retain(|w| {
        let is_old = w.is_over() && (w.what != What::Check || checks >= CHECKS);
        checks -= usize::from(is_old && w.what == What::Check);
        !is_old
    });
    let work = Arc::new(Work::new(app.drives.new_id(), drive, what));
    all.push(work.clone());
    drop(all);
    let out = work.clone();
    std::thread::spawn(move || {
        let end = if wait_for_turn(&app, &work) {
            held(&work.now).state = "running";
            held(&work.now).since = Some(Instant::now());
            let end = execute(&app, &work, &job);
            let (busy, freed) = &app.drives.busy;
            held(busy).retain(|b| *b != (work.drive.clone(), work.what));
            freed.notify_all();
            end
        } else {
            json!({"stopped": true})
        };
        // The level can have changed while it was on
        if let Some(key) = app.own.vault.key().filter(|_| work.what != What::Check)
            && let Err(e) = seal(&app, &key, app.own.vault.covers_index())
        {
            tracing::error!("the lists of the drives don't stand as the encryption level asks: {e}");
        }
        then(&app, &end);
        let mut now = held(&work.now);
        now.state = match () {
            () if end["stopped"] == true => "stopped",
            () if end["error"].is_string() => "failed",
            () => "done",
        };
        now.end = end;
    });
    Some(out)
}

/// One of each kind for a drive, and only some drives at once. `false`: nobody wants it any more.
fn wait_for_turn(app: &App, work: &Work) -> bool {
    let (busy, freed) = &app.drives.busy;
    let mut now = held(busy);
    loop {
        if work.is_unwanted.load(Ordering::Acquire) {
            return false;
        }
        let is_free = !now.contains(&(work.drive.clone(), work.what)) && (work.what != What::List || now.iter().filter(|b| b.1 == What::List).count() < AT_ONCE);
        if is_free {
            now.push((work.drive.clone(), work.what));
            return true;
        }
        now = freed.wait_timeout(now, Duration::from_secs(1)).unwrap_or_else(PoisonError::into_inner).0;
    }
}

/// Runs the process to its end. The answer is the last line it said, or why there is none.
fn execute(app: &App, work: &Work, job: &Job) -> Value {
    let failed = |why: String| json!({"error": why});
    let program = match std::env::current_exe() {
        Ok(program) => program.display().to_string(),
        Err(e) => return failed(e.to_string()),
    };
    let mut command = run::command_behind(&program, &["--drive".to_owned()]);
    command.env("KOPIALENS_DATA_DIR", &app.own.data).env("MIMALLOC_PURGE_DELAY", "0").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => return failed(e.to_string()),
    };
    // It ends by itself as soon as this side is closed, so that it never outlives the server
    let mut input = child.stdin.take();
    if let Some(to) = &mut input {
        let _ = to.write_all(format!("{}\n", json!(job)).as_bytes());
    }
    let (output, child) = (child.stdout.take(), Running::of(child));
    let (is_read, is_stuck, moved) = (AtomicBool::new(false), AtomicBool::new(false), Mutex::new(Instant::now()));
    let mut last = None;
    std::thread::scope(|threads| {
        threads.spawn(|| {
            while !is_read.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(100));
                let is_silent = held(&moved).elapsed() > STALL;
                if is_silent || work.is_unwanted.load(Ordering::Acquire) {
                    is_stuck.store(is_silent, Ordering::Release);
                    return child.kill();
                }
            }
        });
        for line in output.map(BufReader::new).into_iter().flat_map(BufRead::lines).map_while(Result::ok) {
            let Ok(row) = serde_json::from_str::<Value>(&line) else { continue };
            if row["end"] == true {
                last = Some(row);
            } else {
                if row["first"] == true {
                    tracing::info!("drive {} has a first list by Everything: {} files", work.drive, row["before"]);
                    drive_lists::forget(app, &work.drive);
                }
                let mut now = held(&work.now);
                if now.line != row {
                    *held(&moved) = Instant::now();
                }
                now.line = row;
            }
        }
        is_read.store(true, Ordering::Release);
    });
    drop(input);
    match last {
        Some(end) => end,
        None if is_stuck.load(Ordering::Acquire) => failed("The drive stopped answering.".into()),
        None if work.is_unwanted.load(Ordering::Acquire) => json!({"stopped": true}),
        None => failed("Reading the drive broke off.".into()),
    }
}

/// What every process needs to know of a drive.
fn job_of(app: &App, choice: &Choice, chosen: &Chosen, kind: &str, is_drive: bool) -> Result<Drive, Refusal> {
    let mut folders = chosen.folders.clone();
    // KopiaLens's own data changes with every list
    if let Some(own) = way_below(&app.own.all_data.display().to_string(), &chosen.path).filter(|w| !w.is_empty()).map(|w| w.join("/"))
        && !folders.iter().any(|f| f.0 == own)
    {
        folders.push((own, Setting::Latest));
    }
    let threads = if kind == "ssd" { std::thread::available_parallelism().map_or(4, |n| n.get().min(16)) } else { 2 };
    Ok(Drive {
        record: folder(app, &chosen.id),
        key: key(app, &chosen.id)?.map(|k| k.0.iter().map(|b| format!("{b:02x}")).collect()),
        top: PathBuf::from(&chosen.path),
        is_drive,
        threads,
        settings: Settings { groups: choice.groups.clone(), folders },
    })
}

/// How a drive's list is to be made.
#[derive(Clone, Copy, PartialEq)]
pub enum Wish {
    /// By the schedule, or because somebody asked.
    Snapshot,
    /// All of it is read again.
    Whole,
    /// Only what the system says has changed, without a snapshot.
    Refresh,
}

/// Makes the list of a drive. `None`: it isn't there now, nobody chose it, or another computer was told to make it.
pub fn make_list(app: &App, id: &str, wish: Wish) -> Result<Option<Arc<Work>>, Refusal> {
    let choice = choice(app);
    if let Some(chosen) = choice.drive(id).filter(|d| d.on && !d.computer.is_empty()) {
        let what = if wish == Wish::Refresh { json!({"do": "refresh"}) } else { json!({"do": "list", "whole": wish == Wish::Whole}) };
        // Nothing waits for one that is away: it makes its lists by itself
        if wish != Wish::Refresh || app.computers.is_here(&chosen.computer) {
            computers::order(app, &chosen.computer, id, what);
        }
        return Ok(None);
    }
    let Some(chosen) = choice.drive(id).filter(|d| d.on) else { return Ok(None) };
    let Some(there) = found(app).into_iter().find(|f| f.id == id) else { return Ok(None) };
    // The drive can have got another letter
    let mut chosen = chosen.clone();
    if chosen.path != there.path {
        chosen.path = there.path.clone();
        let (id, path) = (id.to_owned(), there.path.clone());
        choose(app, |c| c.drives.iter_mut().filter(|d| d.id == id).for_each(|d| d.path = path.clone()))?;
    }
    let job = ListJob {
        drive: job_of(app, &choice, &chosen, there.kind, there.place.is_none())?,
        volume: id.to_owned(),
        is_slow: there.kind != "ssd",
        keep: choice.keep,
        snapshot: wish != Wish::Refresh,
        whole: wish == Wish::Whole,
        only_refresh: wish == Wish::Refresh,
        everything: if choice.everything && manifest(app, id).is_none() { everything::asker(app) } else { None },
        at: app.has_own_clock().then(|| app.now() as i64),
    };
    let id = id.to_owned();
    let began = now();
    Ok(submit(app, &id.clone(), What::List, Job::List(job), move |app, end| {
        let is_refresh = wish == Wish::Refresh;
        if let Some(why) = end["error"].as_str() {
            tracing::warn!("the list of drive {id}: {why}");
        } else if end["stopped"] != true && end["way"].is_string() {
            tracing::info!("the list of drive {id} was made in {:.1} s by {}: {} files", end["seconds"].as_f64().unwrap_or(0.0), end["way"], end["files"]);
            drive_lists::is_new(app, &id);
        }
        if !is_refresh {
            let last = json!({"tried": began, "error": end["error"], "stopped": end["stopped"] == true, "seconds": end["seconds"], "way": end["way"], "failed": end["failed"]});
            note(app, &id, last);
            if end["way"].is_string() {
                take_prints(app, &id);
            }
        }
    }))
}

/// Takes over the fingerprints Backblaze has of a drive's files, and has the rest read, each if somebody wants that.
fn take_prints(app: &App, id: &str) {
    let choice = choice(app);
    let chosen = choice.drive(id).filter(|d| d.on && choice.prints);
    let there = chosen.and_then(|_| found(app).into_iter().find(|f| f.id == id));
    let (Some(chosen), Some(there), Some(backblaze)) = (chosen, there, backblaze::of_this_drive(app)) else { return read_files(app, id) };
    let drive = match job_of(app, &choice, chosen, there.kind, there.place.is_none()) {
        Ok(drive) => drive,
        Err(e) => return tracing::warn!("the fingerprints of drive {id} aren't taken over: {}", e.sentence()),
    };
    let id = id.to_owned();
    submit(app, &id.clone(), What::Take, Job::Take(TakeJob { drive, backblaze }), move |app, end| {
        if let Some(why) = end["error"].as_str() {
            tracing::warn!("Backblaze's fingerprints for drive {id}: {why}");
        }
        note(app, &id, json!({"taken": {"at": now(), "files": end["files"], "of_files": end["of_files"], "error": end["error"]}}));
        read_files(app, &id);
    });
}

/// Reads the files of a drive that have no fingerprint yet, if somebody wants that.
fn read_files(app: &App, id: &str) {
    let choice = choice(app);
    let Some(chosen) = choice.drive(id).filter(|d| d.on && choice.read_files && !d.is_paused) else { return };
    let Some(there) = found(app).into_iter().find(|f| f.id == id) else { return };
    let mut drive = match job_of(app, &choice, chosen, there.kind, there.place.is_none()) {
        Ok(drive) => drive,
        Err(e) => return tracing::warn!("the files of drive {id} aren't read: {}", e.sentence()),
    };
    drive.threads = if there.kind == "ssd" { 4 } else { 1 };
    let id = id.to_owned();
    submit(app, &id.clone(), What::Read, Job::Hash(HashJob { drive, all: false }), move |app, end| {
        let done = json!({"at": now(), "files": end["files"], "bytes": end["bytes"], "failed": end["failed"], "error": end["error"], "stopped": end["stopped"] == true});
        note(app, &id, json!({"read": done}));
    });
}

// ---- the schedule

/// When a drive's next list is due, in seconds since 1970. `None`: only when somebody starts it.
fn next(app: &App, choice: &Choice, id: &str) -> Option<f64> {
    if choice.every_hours <= 0.0 {
        return None;
    }
    let last = manifest(app, id).and_then(|m| m.snapshots.last().map(|s| s.at as f64)).unwrap_or(0.0);
    let results = results(app);
    let tried = results[id]["tried"].as_f64().filter(|t| *t > last).map_or(0.0, |t| t + AGAIN);
    Some((last + choice.every_hours * HOUR).max(tried))
}

/// Makes the lists that are due. Called once a minute.
pub fn tick(app: &Shared) {
    drive_lists::rest(app);
    index_copies::tick(app);
    helper::look_after(app);
    let choice = choice(app);
    if app.is_demo || choice.set_up.is_none() || app.own.vault.is_shut() {
        return;
    }
    let at = now();
    let is_beside = choice.every_hours >= 24.0 && app.passes.running().is_none() && app.passes.ended_since(at - BESIDE_INDEX);
    let early = if is_beside { choice.every_hours * HOUR / 4.0 } else { 0.0 };
    let is_due = |id: &str| next(app, &choice, id).is_some_and(|t| t - early <= at);
    for chosen in choice.ours().filter(|d| is_due(&d.id)) {
        if held(&app.drives.work).iter().any(|w| w.drive == chosen.id && w.what == What::List && !w.is_over()) {
            continue;
        }
        match make_list(app, &chosen.id, Wish::Snapshot) {
            Ok(Some(_)) => {}
            // One that is away is looked for again later, and the lists it has stay
            Ok(None) => note(app, &chosen.id, json!({"tried": at, "is_away": true})),
            Err(e) => tracing::debug!("the list of drive {}: {}", chosen.id, e.sentence()),
        }
    }
}

/// Brings a list up to date behind an answer, where the system can say what changed since.
pub fn freshen(app: &App, id: &str) {
    const FRESH: f64 = 600.0;
    let is_old = manifest(app, id).is_some_and(|m| now() - m.fresh as f64 > FRESH && !m.mark.is_null());
    if !is_old || app.has_own_clock() || !app.drives.lists.may_freshen(id) {
        return;
    }
    if let Err(e) = make_list(app, id, Wish::Refresh) {
        tracing::debug!("the list of drive {id} isn't brought up to date: {}", e.sentence());
    }
}

/// Whether something of a kind goes on for a drive.
pub fn is_at_work(app: &App, id: &str, what: What) -> bool {
    held(&app.drives.work).iter().any(|w| w.drive == id && w.what == what && !w.is_over())
}

/// Everything that waits or runs.
pub fn at_work(app: &App) -> Vec<Value> {
    held(&app.drives.work).iter().filter(|w| !w.is_over()).map(|w| w.shown()).collect()
}

// ---- the routes

fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

fn list_of(m: &Manifest) -> Value {
    let last = m.snapshots.last();
    json!({
        // Until the drive itself was read once, what Everything knows stands in for it
        "for_now": last.is_none(),
        "at": last.map(|s| s.at), "fresh": m.fresh, "files": last.map_or(0, |s| s.files), "folders": last.map_or(0, |s| s.folders), "bytes": last.map_or(0, |s| s.bytes),
        "unreadable": last.map_or(0, |s| s.unreadable), "way": last.map(|s| s.way), "snapshots": m.snapshots.len(), "first": m.snapshots.first().map(|s| s.at), "record_bytes": m.bytes,
        "doubted": last.filter(|s| s.is_doubted).map(|s| s.number),
    })
}

/// A drive with what somebody chose for it and the list there is. `about`: the rest, as its own computer knows it.
pub fn shown(app: &App, choice: &Choice, id: &str, path: &str, about: &Value) -> Value {
    let chosen = choice.drive(id);
    let is_ours = choice.computer(id).is_none() && chosen.is_none_or(|c| c.computer.is_empty()) && !about["is_far"].as_bool().unwrap_or(false);
    let separator = separator_of(path);
    let whole = |way: &str| format!("{}{separator}{}", path.trim_end_matches(separator), way.replace('/', &separator.to_string()));
    let folders: Vec<Value> = chosen.into_iter().flat_map(|c| &c.folders).map(|(way, keep)| json!({"path": whole(way), "keep": keep})).collect();
    let mut out = json!({
        // The drives of a computer that was just added are ticked, as all are at the first time
        "id": id, "path": path, "on": chosen.map_or(choice.set_up.is_none() || !is_ours, |c| c.on), "is_new": choice.set_up.is_some() && chosen.is_none(), "folders": folders,
        "paused": chosen.is_some_and(|c| c.is_paused), "list": manifest(app, id).map(|m| list_of(&m)),
    });
    for name in ["kind", "used", "total", "here", "place", "holds_data", "error", "tried", "read", "taken", "next"] {
        out[name] = about[name].clone();
    }
    out
}

/// Where the copy of KopiaLens's data goes, and a place for it on another disk. That is the drive with the most room: this
/// disk's own failure is what the copy is for.
fn copy_of(app: &App, there: &[Found]) -> Value {
    /// Less room than this isn't worth suggesting.
    const ROOM: u64 = 2 << 30;
    let dir = app.own.settings.text("index_backup_dir");
    let ours = volume::disk_of(&app.own.data);
    let disk = |path: &str| volume::disk_of(Path::new(path));
    let is_other = |f: &&Found| f.place.is_none() && f.kind != "network" && f.total.saturating_sub(f.used) >= ROOM && disk(&f.path).is_some_and(|d| Some(&d) != ours.as_ref());
    let best = there.iter().filter(is_other).max_by_key(|f| f.total - f.used).filter(|_| ours.is_some());
    let suggested = best.map(|f| Path::new(&f.path).join("KopiaLens copy"));
    // The folder may not exist yet, but what it lies in does
    let of_dir = Path::new(&dir).ancestors().filter(|a| a.is_dir()).find_map(volume::disk_of);
    json!({"dir": dir, "suggested": suggested, "same_disk": !dir.is_empty() && of_dir.is_some() && of_dir == ours, "locked": app.own.vault.covers_index()})
}

/// All that is known of the drives: those that are there, those that have a list but are away, and those of other computers.
pub fn state(app: &App) -> Value {
    let (choice, results) = (choice(app), results(app));
    let is_shut = app.own.vault.is_shut();
    let there = if app.is_demo { vec![] } else { found(app) };
    let data = app.own.data.display().to_string();
    let one = |id: &str, path: &str, f: Option<&Found>| {
        let result = &results[id];
        let about = json!({
            "kind": f.map(|f| f.kind), "used": f.map(|f| f.used), "total": f.map(|f| f.total), "here": f.is_some(), "place": f.is_some_and(|f| f.place.is_some()),
            "holds_data": way_below(&data, path).is_some(), "error": result["error"], "tried": result["tried"], "read": result["read"], "taken": result["taken"],
            "next": choice.drive(id).filter(|c| c.on && choice.set_up.is_some()).and_then(|_| next(app, &choice, id)),
        });
        shown(app, &choice, id, path, &about)
    };
    let mut drives: Vec<Value> = there.iter().map(|f| one(&f.id, &f.path, Some(f))).collect();
    let is_away = |d: &&Chosen| d.computer.is_empty() && !there.iter().any(|f| f.id == d.id) && manifest(app, &d.id).is_some();
    drives.extend(choice.drives.iter().filter(is_away).map(|d| one(&d.id, &d.path, None)));
    json!({
        "set_up": choice.set_up.is_some(), "available": !app.is_demo, "locked": is_shut, "options": choice.options(), "defaults": Choice::default().options(), "drives": drives,
        "computers": computers::shown(app, &choice), "work": at_work(app), "now": now(), "copy": copy_of(app, &there), "has_everything": everything::asker(app).is_some(),
    })
}

pub async fn show(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    sent(apart(move || state(&app)).await?)
}

/// Saves what somebody chose, and makes the lists that are missing.
pub async fn set_up(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    if app.is_demo {
        return Err(Refusal::bad("Sample data isn't on this computer's disk."));
    }
    let mut b = asked.body()?;
    let has = |b: &crate::asked::Body, name: &str| b.value.get(name).is_some_and(|v| !v.is_null());
    let old = choice(&app);
    let every = if has(&b, "every_hours") { b.number("every_hours", 24.0) } else { old.every_hours };
    let groups = if has(&b, "groups") { b.texts("groups") } else { old.groups.clone() };
    let yes = |b: &mut crate::asked::Body, name: &str, before: bool| if has(b, name) { b.yes(name) } else { before };
    let (prints, read, everything) = (yes(&mut b, "prints", old.prints), yes(&mut b, "read_files", old.read_files), yes(&mut b, "everything", old.everything));
    let mut keep = old.keep;
    if has(&b, "keep") {
        keep = b.part("keep", false, |k| {
            let mut of = |name: &str, usual: u32| u32::try_from(k.count(name, usual as usize)).unwrap_or(usual).min(1000);
            Keep { daily: of("daily", keep.daily), weekly: of("weekly", keep.weekly), monthly: of("monthly", keep.monthly), yearly: of("yearly", keep.yearly) }
        });
    }
    type Folders = Vec<(String, String)>;
    let drives: Vec<(String, bool, Option<Folders>)> = if has(&b, "drives") {
        b.objects("drives", |d| {
            let folders = has(d, "folders").then(|| d.objects("folders", |f| (f.needed("path"), f.needed("keep"))));
            (d.needed("id"), d.yes("on"), folders)
        })
    } else {
        vec![]
    };
    b.checked()?;
    if !EVERY.contains(&every) {
        return Err(Refusal::bad("Choose one of the times that are offered."));
    }
    if let Some(unknown) = groups.iter().find(|g| !GROUPS.contains(&g.as_str())) {
        return Err(Refusal::bad(format!("There is no group called {unknown}.")));
    }
    let work = move || {
        let there = found(&app);
        let mut chosen = old.drives.clone();
        for (id, on, folders) in drives {
            let computer = old.computers.iter().find(|c| id.strip_prefix(&c.id).is_some_and(|rest| rest.starts_with('-'))).map(|c| c.id.clone()).unwrap_or_default();
            let now = if computer.is_empty() { there.iter().find(|f| f.id == id).map(|f| f.path.clone()) } else { computers::path_of(&app, &computer, &id) };
            let before = || chosen.iter().find(|d| d.id == id).map(|d| d.path.clone());
            let path = now.or_else(before).ok_or_else(|| Refusal::bad("This drive isn't there any more."))?;
            let folders = folders.map(|all| all.into_iter().map(|(folder, keep)| folder_choice(&path, &folder, &keep)).collect::<Result<Vec<_>, _>>()).transpose()?;
            match chosen.iter_mut().find(|d| d.id == id) {
                Some(d) => {
                    (d.on, d.path) = (on, path);
                    d.folders = folders.unwrap_or(std::mem::take(&mut d.folders));
                }
                None => chosen.push(Chosen { id, computer, path, on, folders: folders.unwrap_or_default(), is_paused: false }),
            }
        }
        choose(&app, |c| {
            *c = Choice {
                set_up: c.set_up.or(Some(now())),
                every_hours: every,
                keep,
                groups,
                prints,
                read_files: read,
                everything,
                drives: chosen,
                computers: std::mem::take(&mut c.computers),
            }
        })?;
        put_to_work(&app, &old)?;
        Ok::<_, Refusal>(state(&app))
    };
    sent(apart(work).await??)
}

/// Begins what a new choice asks for, and ends what it doesn't want any more. Other computers hear of it themselves.
fn put_to_work(app: &App, old: &Choice) -> Result<(), Refusal> {
    let new = choice(app);
    if new.set_up.is_none() {
        return Ok(());
    }
    for d in new.ours() {
        let before = old.drive(&d.id);
        let is_changed = manifest(app, &d.id).is_none_or(|m| m.snapshots.is_empty() || before.is_none_or(|b| b.folders != d.folders) || old.groups != new.groups);
        if is_changed {
            make_list(app, &d.id, Wish::Snapshot)?;
        } else if new.prints && !old.prints {
            take_prints(app, &d.id);
        } else {
            read_files(app, &d.id);
        }
    }
    for d in new.drives.iter().filter(|d| !d.on || !new.read_files || d.is_paused) {
        stop_all(app, &d.id, if d.on { &[What::Read] } else { &[What::Read, What::Take, What::List] });
    }
    Ok(())
}

/// Follows what somebody chose for this computer on the KopiaLens it helps.
pub fn adopt(app: &App, new: Choice) -> Result<(), Refusal> {
    let old = choice(app);
    choose(app, |c| *c = new)?;
    put_to_work(app, &old)
}

fn folder_choice(drive: &str, folder: &str, keep: &str) -> Result<(String, Setting), Refusal> {
    let way = way_below(folder, drive).filter(|w| !w.is_empty()).ok_or_else(|| Refusal::bad(format!("{folder} isn't a folder on {drive}.")))?;
    let keep = serde_json::from_value(json!(keep)).map_err(|_| Refusal::bad("Choose full, latest, or skip for a folder."))?;
    Ok((way.join("/"), keep))
}

fn stop_all(app: &App, id: &str, what: &[What]) {
    held(&app.drives.work).iter().filter(|w| w.drive == id && what.contains(&w.what)).for_each(|w| w.is_unwanted.store(true, Ordering::Release));
}

/// Makes the lists of some drives now, or of all that were chosen.
pub async fn scan(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (wanted, whole) = (b.texts_or_none("drives"), b.yes("whole"));
    b.checked()?;
    let work = move || {
        let choice = choice(&app);
        if choice.set_up.is_none() {
            return Err(Refusal::bad("Set up the drives first."));
        }
        for d in choice.drives.iter().filter(|d| d.on && (wanted.is_empty() || wanted.contains(&d.id))) {
            make_list(&app, &d.id, if whole { Wish::Whole } else { Wish::Snapshot })?;
        }
        Ok(json!({"work": at_work(&app)}))
    };
    sent(apart(work).await??)
}

pub fn stop_one(app: &App, id: u64) -> bool {
    let found = held(&app.drives.work).iter().find(|w| w.id == id && !w.is_over()).cloned();
    if let Some(work) = &found {
        work.stop();
        if let Some(computer) = choice(app).computer(&work.drive) {
            // It ends there. Here nobody waits for it any more
            computers::stop(app, &computer.id, id, true);
            held(&work.now).state = "stopped";
        }
    }
    found.is_some()
}

/// `computer`: the work goes on there, and the number is one of its own.
pub async fn stop(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (id, computer) = (b.whole("id") as u64, b.text("computer").filter(|c| !c.is_empty()));
    b.checked()?;
    let is_stopped = match &computer {
        Some(computer) => {
            computers::stop(&app, computer, id, false);
            true
        }
        None => stop_one(&app, id),
    };
    sent(json!({"stopped": is_stopped}))
}

/// Puts off reading a drive's files, or goes on with it.
pub async fn pause(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (id, is_paused) = (b.needed("drive"), b.yes("paused"));
    b.checked()?;
    let work = move || {
        choose(&app, |c| c.drives.iter_mut().filter(|d| d.id == id).for_each(|d| d.is_paused = is_paused))?;
        if is_paused {
            stop_all(&app, &id, &[What::Read])
        } else {
            read_files(&app, &id)
        }
        Ok::<_, Refusal>(state(&app))
    };
    sent(apart(work).await??)
}

/// Somebody says that a drive really holds so much less than before.
pub async fn trust(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (id, number) = (b.needed("drive"), b.whole("snapshot") as u32);
    b.checked()?;
    let work = move || {
        match choice(&app).computer(&id) {
            Some(computer) => computers::order(&app, &computer.id, &id, json!({"do": "trust", "snapshot": number})),
            None => trust_in(&app, &id, number)?,
        }
        Ok::<_, Refusal>(state(&app))
    };
    sent(apart(work).await??)
}

pub fn trust_in(app: &App, id: &str, number: u32) -> Result<(), Refusal> {
    if is_at_work(app, id, What::List) {
        return Err(Refusal::Said(StatusCode::CONFLICT, "This drive is being read right now. Try again when that is done.".into()));
    }
    let record = Record::open(&folder(app, id), key(app, id)?)?;
    record.ok_or_else(|| Refusal::missing("This drive has no list."))?.trust(number)?;
    app.excluded.forget();
    Ok(())
}

/// Begins to compare a restored folder with what a list says of it. `drive`: the one the folder was on, when that is of another
/// computer. The restored folder then lies there too.
pub async fn check(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (path, restored, drive) = (b.needed("path"), b.needed("restored"), b.text("drive").filter(|d| !d.is_empty()));
    let snapshot = b.value.get("snapshot").filter(|v| !v.is_null()).is_some().then(|| b.whole("snapshot") as u32);
    b.checked()?;
    let work = move || {
        let choice = choice(&app);
        let is_it = |d: &&Chosen| drive.as_ref().map_or(d.computer.is_empty(), |id| d.id == *id);
        let of = |d: &Chosen| way_below(&path, &d.path).map(|w| (d.path.len(), d.clone(), w.join("/")));
        let found = choice.drives.iter().filter(is_it).filter_map(of).max_by_key(|f| f.0);
        let (_, chosen, from) = found.ok_or_else(|| Refusal::bad("This folder isn't on a drive that has a list."))?;
        if !chosen.computer.is_empty() {
            if !app.computers.is_here(&chosen.computer) {
                return Err(Refusal::bad("This computer isn't connected right now."));
            }
            return computers::check(&app, &chosen.computer, &chosen.id, json!({"snapshot": snapshot, "from": from, "restored": restored}));
        }
        Ok(json!({"id": check_folder(&app, &chosen.id, snapshot, &from, &restored)?.id}))
    };
    sent(apart(work).await??)
}

/// `from`: the names that lead to the folder on its drive.
pub fn check_folder(app: &App, id: &str, snapshot: Option<u32>, from: &str, restored: &str) -> Result<Arc<Work>, Refusal> {
    if !Path::new(restored).is_dir() {
        return Err(Refusal::bad("The restored folder isn't there."));
    }
    let choice = choice(app);
    let chosen = choice.drive(id).ok_or_else(|| Refusal::bad("This drive has no list."))?;
    let mut drive = job_of(app, &choice, chosen, disk::kind(app, restored), true)?;
    drive.threads = drive.threads.min(4);
    let job = CheckJob { drive, snapshot, from: from.to_owned(), restored: PathBuf::from(restored) };
    submit(app, id, What::Check, Job::Check(job), |_, _| {}).ok_or(Refusal::NotOurs)
}

/// How far such a comparison is, and what came out.
pub async fn check_state(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut q = asked.query();
    let id = q.whole("id", 0) as u64;
    q.checked()?;
    let work =
        held(&app.drives.work).iter().find(|w| w.id == id && w.what == What::Check).cloned().ok_or_else(|| Refusal::missing("KopiaLens doesn't know this check any more."))?;
    let mut out = work.shown();
    out["result"] = held(&work.now).end.clone();
    sent(out)
}
