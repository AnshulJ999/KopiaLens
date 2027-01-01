//! What is on this computer's disk right now. Everything answers at once on Windows; elsewhere, or when somebody
//! chooses it, KopiaLens counts for itself, which reads the disk. So nothing is counted unless it was switched on, and
//! then only what a screen asks for.
//!
//! Counting runs in a process of its own (this very program, started with `--scan`): a share that stops answering
//! can hang a thread for ever, but a process can always be ended. At most one runs per disk and lane, a few in all.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kopialens_index::source::separator_of;
use kopialens_state::now;
use serde_json::{Value, json};

use crate::scanner::Patterns;
use crate::{App, everything, run};

/// An explicit count or one in the background may take this long.
const LONG: Duration = Duration::from_secs(1800);
/// How long opening a folder waits for its count before it answers with what is known.
const FIRST_WAIT: Duration = Duration::from_secs(2);
/// A count a screen asked for ends when the screen hasn't asked again for this long.
const LEASE: Duration = Duration::from_secs(30);
/// One whose numbers stand still for this long is ended.
const STALL: Duration = Duration::from_secs(60);
const AT_ONCE: usize = 3;
/// Seconds before a folder that ran out of time is counted again by itself.
const UNFINISHED: f64 = 600.0;
const REMEMBERED: usize = 50_000;
/// How long the state of Everything is good for: finding it out starts a program.
const STATE: Duration = Duration::from_secs(30);
/// Folders of the system itself, which are never entered.
const SYSTEM: [&str; 9] = ["/proc", "/sys", "/dev", "/run", "/etc", "/boot", "/snap", "/var/lib/docker", "/System/Volumes"];

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who answers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Provider {
    Everything,
    Scan,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Lane {
    /// A screen waits for it.
    Short,
    /// Somebody asked for it, or it runs in the background. It is shown with a way to stop it.
    Long,
}

/// One count or search.
pub struct Scan {
    id: u64,
    kind: &'static str,
    path: String,
    args: Vec<String>,
    lane: Lane,
    limit: Duration,
    /// Levels below the folder that are counted on their own.
    depth: usize,
    why: &'static str,
    disk: String,
    now: Mutex<Running>,
    changed: Condvar,
    files: AtomicU64,
    folders: AtomicU64,
    bytes: AtomicU64,
    is_unwanted: AtomicBool,
}

struct Running {
    state: &'static str,
    /// Why it ended early.
    reason: &'static str,
    started: Option<(Instant, f64)>,
    /// When it ends unless a screen asks again. `None`: it goes on by itself.
    lease: Option<Instant>,
    rows: Vec<Value>,
    end: Value,
}

impl Scan {
    fn is_over(&self) -> bool {
        matches!(held(&self.now).state, "done" | "stopped")
    }

    fn finish(&self, state: &'static str, reason: &'static str) {
        let mut now = held(&self.now);
        if !matches!(now.state, "done" | "stopped") {
            (now.state, now.reason) = (state, reason);
        }
        self.changed.notify_all();
    }

    fn wait(&self, time: Duration) {
        let now = held(&self.now);
        let _ = self.changed.wait_timeout_while(now, time, |n| !matches!(n.state, "done" | "stopped"));
    }

    fn renew(&self) {
        let mut now = held(&self.now);
        if now.lease.is_some() {
            now.lease = Some(Instant::now() + LEASE);
        }
    }

    fn shown(&self) -> Value {
        let now = held(&self.now);
        json!({
            "id": self.id, "path": self.path, "kind": self.kind, "state": now.state, "lane": if self.lane == Lane::Short { "short" } else { "long" }, "why": self.why,
            "files": self.files.load(Ordering::Relaxed), "folders": self.folders.load(Ordering::Relaxed), "bytes": self.bytes.load(Ordering::Relaxed),
            "seconds": now.started.map_or(0.0, |s| (s.0.elapsed().as_secs_f64() * 10.0).round() / 10.0),
        })
    }
}

#[derive(Clone, Copy)]
pub struct Counted {
    pub size: u64,
    pub files: u64,
    /// Seconds since 1970.
    pub at: f64,
}

/// What the last count of a folder couldn't look into.
#[derive(Clone, Default)]
struct Notes {
    unreadable: Vec<String>,
    other_disks: Vec<String>,
}

#[derive(Default)]
struct Known {
    counted: HashMap<String, Counted>,
    unfinished: HashMap<String, f64>,
    notes: HashMap<String, Notes>,
}

/// Scans that wait for their turn, by disk and lane.
type Lines = HashMap<(String, Lane), VecDeque<Arc<Scan>>>;

#[derive(Default)]
pub struct Disk {
    known: Mutex<Known>,
    scans: Mutex<Vec<Arc<Scan>>>,
    waiting: Mutex<Lines>,
    /// Lanes somebody works on.
    busy: Mutex<Vec<(String, Lane)>>,
    running: (Mutex<usize>, Condvar),
    ids: AtomicU64,
    state: Mutex<Option<(Instant, String, Value)>>,
    kinds: Mutex<HashMap<String, &'static str>>,
}

/// A folder as it is remembered: without a separator at its end, and in small letters on Windows.
fn key(path: &str) -> String {
    let short = path.trim_end_matches(['\\', '/']);
    let short = if short.is_empty() { path } else { short };
    if cfg!(windows) { short.to_lowercase() } else { short.to_owned() }
}

fn is_within(inner: &str, outer: &str) -> bool {
    outer == "/" || inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
}

/// The disk a path is on: a drive letter or a share on Windows, a device elsewhere.
fn disk_of(path: &str) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path).map_or_else(|_| path.to_owned(), |m| format!("dev:{}", m.dev()))
    }
    #[cfg(not(unix))]
    match path.strip_prefix(r"\\") {
        Some(share) => format!(r"\\{}", share.split(['\\', '/']).take(2).collect::<Vec<_>>().join(r"\")).to_lowercase(),
        None => path.chars().take(2).collect::<String>().to_lowercase(),
    }
}

/// Whether a disk is quick with many readers at once: `ssd`, `hdd`, `network`, or `unknown`.
fn kind_of(path: &str) -> &'static str {
    use sysinfo::DiskKind;
    if path.starts_with(r"\\") || path.starts_with("//") {
        return "network";
    }
    let disks = crate::host::disks();
    let path = key(path);
    let best = disks.iter().filter(|d| is_within(&path, &key(&d.mount_point().to_string_lossy()))).max_by_key(|d| d.mount_point().as_os_str().len());
    const NETWORK: [&str; 12] = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "fuse.sshfs", "sshfs", "9p", "afpfs", "webdav", "fuse.rclone", "virtiofs"];
    match best {
        Some(d) if NETWORK.contains(&d.file_system().to_string_lossy().to_lowercase().as_str()) => "network",
        Some(d) if d.kind() == DiskKind::SSD => "ssd",
        Some(d) if d.kind() == DiskKind::HDD => "hdd",
        _ => "unknown",
    }
}

/// Folders the system keeps for itself. Nobody can read them, so nobody is told about them.
fn is_of_system(path: &str) -> bool {
    const NAMES: [&str; 5] = ["system volume information", "$recycle.bin", "windowsapps", "config.msi", "lost+found"];
    path.split(['\\', '/']).any(|part| NAMES.contains(&part.to_lowercase().as_str()))
}

fn setting(app: &App, name: &str) -> Value {
    app.own.settings.get(name)
}

fn is_on(app: &App, name: &str) -> bool {
    setting(app, name) == true
}

fn number(app: &App, name: &str, usual: f64) -> f64 {
    let value = setting(app, name);
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).unwrap_or(usual)
}

/// How long a screen's count may take.
fn short_limit(app: &App) -> Duration {
    Duration::from_secs_f64(number(app, "disk_scan_budget", 15.0).max(1.0))
}

fn mode(app: &App) -> &'static str {
    if app.is_demo {
        return "off";
    }
    match app.own.settings.text("disk_lookup").to_lowercase().as_str() {
        "auto" => "auto",
        "scan" => "scan",
        "off" => "off",
        _ => "everything",
    }
}

impl Disk {
    fn active(&self) -> Vec<Arc<Scan>> {
        held(&self.scans).iter().filter(|s| !s.is_over()).cloned().collect()
    }

    /// Counts and searches that wait or run.
    pub fn shown(&self) -> Vec<Value> {
        self.active().iter().map(|s| s.shown()).collect()
    }

    pub fn counted(&self, app: &App, path: &str) -> Option<Counted> {
        let good_for = number(app, "disk_sizes_minutes", 0.0);
        let found = held(&self.known).counted.get(&key(path)).copied()?;
        (good_for <= 0.0 || now() - found.at <= good_for.max(1.0) * 60.0).then_some(found)
    }

    fn is_unfinished(&self, path: &str) -> bool {
        held(&self.known).unfinished.get(&key(path)).is_some_and(|at| now() - at < UNFINISHED)
    }

    /// Lets go of what is known about a folder and everything in it.
    fn forget(&self, path: &str) {
        let (base, mut known) = (key(path), held(&self.known));
        known.counted.retain(|k, _| !is_within(k, &base));
        known.unfinished.retain(|k, _| !is_within(k, &base));
        known.notes.retain(|k, _| !is_within(k, &base));
    }

    /// What the last count of a folder, or of one above it, couldn't look into below it.
    pub fn notes(&self, folder: &str) -> Value {
        let base = key(folder);
        let (mut unreadable, mut other): (Vec<String>, Vec<String>) = (vec![], vec![]);
        for (_, n) in held(&self.known).notes.iter().filter(|(k, _)| is_within(&base, k)) {
            unreadable.extend(n.unreadable.iter().filter(|p| is_within(&key(p), &base)).cloned());
            other.extend(n.other_disks.iter().filter(|p| is_within(&key(p), &base)).cloned());
        }
        for list in [&mut unreadable, &mut other] {
            list.sort_unstable();
            list.dedup();
        }
        json!({"unreadable": unreadable, "other_fs": other})
    }

    /// Stops a count or a search. Whether it still went on.
    pub fn stop(&self, id: u64) -> bool {
        let Some(scan) = held(&self.scans).iter().find(|s| s.id == id && !s.is_over()).cloned() else { return false };
        end(&scan, "stop");
        true
    }

    /// Stops what screens asked for, when somebody leaves them.
    pub fn left(&self) {
        self.active().iter().filter(|s| held(&s.now).lease.is_some()).for_each(|s| end(s, "left"));
    }
}

/// Ends one that waits at once; one that runs is ended by whoever watches it.
fn end(scan: &Scan, reason: &'static str) {
    let is_waiting = {
        let mut now = held(&scan.now);
        now.reason = reason;
        now.state == "queued"
    };
    scan.is_unwanted.store(true, Ordering::Release);
    if is_waiting {
        scan.finish("stopped", reason);
    }
}

#[allow(clippy::too_many_arguments)]
fn submit(app: &App, kind: &'static str, path: &str, args: Vec<String>, lane: Lane, limit: Duration, depth: usize, is_leased: bool, why: &'static str) -> Arc<Scan> {
    let scan = Arc::new(Scan {
        id: app.disk.ids.fetch_add(1, Ordering::Relaxed) + 1,
        kind,
        path: path.to_owned(),
        args,
        lane,
        limit,
        depth,
        why,
        disk: disk_of(path),
        now: Mutex::new(Running { state: "queued", reason: "", started: None, lease: is_leased.then(|| Instant::now() + LEASE), rows: vec![], end: Value::Null }),
        changed: Condvar::new(),
        files: AtomicU64::new(0),
        folders: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        is_unwanted: AtomicBool::new(false),
    });
    {
        let mut scans = held(&app.disk.scans);
        scans.retain(|s| !s.is_over());
        scans.push(scan.clone());
    }
    let place = (scan.disk.clone(), lane);
    held(&app.disk.waiting).entry(place.clone()).or_default().push_back(scan.clone());
    let mut busy = held(&app.disk.busy);
    if !busy.contains(&place)
        && let Some(app) = app.me()
    {
        busy.push(place.clone());
        std::thread::spawn(move || work(&app, &place));
    }
    scan
}

/// Works through one lane of one disk until nothing waits there.
fn work(app: &App, place: &(String, Lane)) {
    loop {
        let next = {
            let mut busy = held(&app.disk.busy);
            let next = held(&app.disk.waiting).get_mut(place).and_then(VecDeque::pop_front);
            if next.is_none() {
                busy.retain(|b| b != place);
            }
            next
        };
        let Some(scan) = next else { return };
        let (count, freed) = &app.disk.running;
        {
            let mut n = freed.wait_while(held(count), |n| *n >= AT_ONCE).unwrap_or_else(PoisonError::into_inner);
            *n += 1;
        }
        let is_left = held(&scan.now).lease.is_some_and(|l| Instant::now() > l);
        if is_left {
            scan.finish("stopped", "left");
        } else if !scan.is_over() {
            execute(app, &scan);
        }
        *held(count) -= 1;
        freed.notify_one();
    }
}

fn threads(app: &App, scan: &Scan) -> usize {
    let chosen = number(app, "disk_scan_threads", 0.0) as usize;
    if chosen > 0 {
        return chosen.min(64);
    }
    let kind = *held(&app.disk.kinds).entry(scan.disk.clone()).or_insert_with(|| kind_of(&scan.path));
    // Many readers only slow down a disk with a moving head, a share, and most USB disks
    if kind == "ssd" { std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) } else { 2 }
}

fn execute(app: &App, scan: &Arc<Scan>) {
    let Ok(program) = std::env::current_exe() else { return scan.finish("stopped", "no scanner") };
    let mut args = vec!["--scan".to_owned()];
    args.extend(scan.args.iter().cloned());
    args.extend([
        "--time-ms".into(),
        scan.limit.as_millis().to_string(),
        "--threads".into(),
        threads(app, scan).to_string(),
        "--progress-ms".into(),
        "1000".into(),
        "--watch-stdin".into(),
    ]);
    let mut skipped = vec![app.own.data.display().to_string()];
    if cfg!(not(windows)) {
        skipped.extend(SYSTEM.map(String::from));
        args.push("--one-fs".into());
    }
    args.extend(skipped.into_iter().flat_map(|s| ["--skip".to_owned(), s]));
    if is_on(app, "disk_follow_links") {
        args.push("--follow-links".into());
    }
    let mut command = run::command(&program.display().to_string(), &args);
    let mut child = match command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(child) => child,
        Err(e) => {
            tracing::warn!("disk scanner failed to start ({}): {e}", scan.path);
            return scan.finish("stopped", "failed");
        }
    };
    let started = (Instant::now(), now());
    {
        let mut n = held(&scan.now);
        (n.state, n.started) = ("running", Some(started));
    }
    let (output, stdin) = (child.stdout.take(), child.stdin.take());
    let child = Mutex::new(child);
    let is_read = AtomicBool::new(false);
    let mut rows: Vec<Value> = vec![];
    std::thread::scope(|threads| {
        threads.spawn(|| {
            if let Some(reason) = watch(scan, started.0, &is_read) {
                held(&scan.now).reason = reason;
                if reason == "stalled" {
                    tracing::warn!("disk scan of {} stopped: no progress for {} s", scan.path, STALL.as_secs());
                }
                let _ = held(&child).kill();
            }
        });
        for line in output.map(BufReader::new).into_iter().flat_map(BufRead::lines).map_while(Result::ok) {
            let Ok(row) = serde_json::from_str::<Value>(&line) else { continue };
            if row["progress"] == true {
                for (to, name) in [(&scan.files, "files"), (&scan.folders, "dirs"), (&scan.bytes, "bytes")] {
                    to.store(row[name].as_u64().unwrap_or(0), Ordering::Relaxed);
                }
            } else {
                rows.push(row);
            }
        }
        is_read.store(true, Ordering::Release);
    });
    drop(stdin);
    let _ = held(&child).wait();
    let seconds = started.0.elapsed().as_secs_f64();
    if rows.last().is_some_and(|r| r["end"] == true) {
        let end = rows.pop().unwrap_or_default();
        tracing::info!("disk scan {} {}: {} in {seconds:.1} s", scan.kind, scan.path, if end["complete"] == true { "complete" } else { "stopped at the time limit" });
        if scan.kind == "totals" {
            keep(app, scan, &rows, &end, started.1);
        }
        {
            let mut now = held(&scan.now);
            (now.rows, now.end) = (rows, end);
        }
        return scan.finish("done", "");
    }
    let reason = held(&scan.now).reason;
    if matches!(reason, "stop" | "stalled") && scan.kind == "totals" {
        held(&app.disk.known).unfinished.insert(key(&scan.path), now());
    }
    let reason = if reason.is_empty() { "failed" } else { reason };
    tracing::info!("disk scan {} {} ended: {reason}", scan.kind, scan.path);
    scan.finish("stopped", reason);
}

/// Looks after a running scan: why it has to end, or `None` when it ended by itself.
fn watch(scan: &Scan, started: Instant, is_read: &AtomicBool) -> Option<&'static str> {
    let (mut last, mut moved) = ((0, 0), Instant::now());
    while !is_read.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(100));
        if scan.is_unwanted.load(Ordering::Acquire) {
            return Some(held(&scan.now).reason);
        }
        if held(&scan.now).lease.is_some_and(|l| Instant::now() > l) {
            return Some("left");
        }
        if started.elapsed() > scan.limit + Duration::from_secs(30) {
            return Some("limit");
        }
        let counts = (scan.files.load(Ordering::Relaxed), scan.folders.load(Ordering::Relaxed));
        if counts != last {
            (last, moved) = (counts, Instant::now());
        } else if moved.elapsed() > STALL {
            return Some("stalled");
        }
    }
    None
}

fn keep(app: &App, scan: &Scan, rows: &[Value], end: &Value, at: f64) {
    let texts = |name: &str| end[name].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
    let unreadable = texts("unreadable");
    // A place that couldn't be read at all, such as a share that is away, isn't counted: it isn't empty
    let is_away = unreadable.iter().any(|p| key(p) == key(&scan.path));
    let mut known = held(&app.disk.known);
    for row in rows {
        let below: Vec<&str> = row["rel"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let path = below.iter().fold(PathBuf::from(&scan.path), |p, name| p.join(name)).display().to_string();
        if row["complete"] == true && !(is_away && below.is_empty()) {
            let new = Counted { size: row["size"].as_u64().unwrap_or(0), files: row["files"].as_u64().unwrap_or(0), at };
            // A count that began later has already answered
            if known.counted.get(&key(&path)).is_none_or(|old| old.at <= at) {
                known.unfinished.remove(&key(&path));
                known.counted.insert(key(&path), new);
            }
        } else {
            known.unfinished.insert(key(&path), now());
        }
    }
    if known.counted.len() > REMEMBERED {
        let mut times: Vec<f64> = known.counted.values().map(|c| c.at).collect();
        times.sort_by(f64::total_cmp);
        let cut = times[times.len() - REMEMBERED];
        known.counted.retain(|_, c| c.at >= cut);
    }
    let unreadable = unreadable.into_iter().filter(|p| !is_of_system(p)).collect();
    known.notes.insert(key(&scan.path), Notes { unreadable, other_disks: texts("other_fs") });
}

/// The count of a folder that already waits or runs, else a new one. An explicit count takes the place of a screen's.
fn count_of(app: &App, path: &str, lane: Lane, limit: Duration, depth: usize, is_leased: bool, why: &'static str) -> Arc<Scan> {
    for scan in app.disk.active().iter().filter(|s| s.kind == "totals" && key(&s.path) == key(path)) {
        if lane == Lane::Long && scan.lane == Lane::Short {
            end(scan, "superseded");
            continue;
        }
        scan.renew();
        if !is_leased {
            held(&scan.now).lease = None;
        }
        return scan.clone();
    }
    submit(app, "totals", path, vec!["totals".into(), path.into(), "--depth".into(), depth.to_string()], lane, limit, depth, is_leased, why)
}

/// Counts a folder because somebody asked for it, from the beginning.
pub fn count(app: &App, path: &str) -> Value {
    app.disk.forget(path);
    count_of(app, path, Lane::Long, LONG, 2, false, "count").shown()
}

// ---- who answers

/// Who answers, and why nobody does.
pub fn status(app: &App, is_new: bool) -> Value {
    if app.is_demo { status_for(app, true) } else { status_now(app, is_new) }
}

/// The same for a question about sample data, which is never looked for on the disk.
pub fn status_for(app: &App, is_sample: bool) -> Value {
    let limit = short_limit(app).as_secs_f64();
    if app.is_demo || is_sample {
        return json!({
            "mode": "off", "provider": null, "available": false, "everything": {"supported": cfg!(windows), "installed": null, "running": null},
            "note": "Sample data isn't on this computer's disk.", "scan_budget": limit, "scans": [],
        });
    }
    status_now(app, false)
}

fn status_now(app: &App, is_new: bool) -> Value {
    let limit = short_limit(app).as_secs_f64();
    let mode = mode(app);
    // Another choice counts at once
    let choice = format!("{mode} {}", app.own.settings.text("es_path"));
    let kept = held(&app.disk.state).clone().filter(|(at, of, _)| !is_new && at.elapsed() < STATE && *of == choice);
    let mut out = kept.map_or_else(
        || {
            let theirs = if matches!(mode, "auto" | "everything") { everything::state(app) } else { json!({"supported": cfg!(windows), "installed": null, "running": null}) };
            let is_up = theirs["running"] == true;
            let (provider, note) = match mode {
                "off" => (None, "Disk scanning is off."),
                "everything" if is_up => (Some("everything"), ""),
                "everything" if theirs["supported"] != true => (None, "Disk scanning is off."),
                "everything" if theirs["installed"] == true => (None, "Everything is not running."),
                "everything" => (None, "Everything is not installed."),
                "auto" if is_up => (Some("everything"), ""),
                _ => (Some("scan"), ""),
            };
            let out =
                json!({"mode": mode, "provider": provider, "available": provider.is_some(), "everything": theirs, "scanner": {"found": true}, "note": note, "scan_budget": limit});
            // While it helps with a first list, it is only taken for running
            if !everything::is_helping() {
                *held(&app.disk.state) = Some((Instant::now(), choice, out.clone()));
            }
            out
        },
        |(.., kept)| kept,
    );
    out["scans"] = json!(app.disk.shown());
    out
}

pub fn provider(app: &App) -> Option<Provider> {
    match status(app, false)["provider"].as_str() {
        Some("everything") => Some(Provider::Everything),
        Some("scan") => Some(Provider::Scan),
        _ => None,
    }
}

// ---- the questions

/// Something directly in a folder.
pub struct Entry {
    pub name: String,
    pub is_folder: bool,
    /// `2026-01-02T03:04:05` on this computer's clock.
    pub changed: String,
    /// With everything in it. `None`: not known.
    pub size: Option<u64>,
    pub files: Option<u64>,
    /// For a folder that KopiaLens counts itself: `counted`, `counting`, `not_counted`, or `other_disk`.
    pub state: Option<&'static str>,
    pub counted_at: Option<f64>,
}

pub fn shown_time(time: std::time::SystemTime) -> String {
    jiff::Timestamp::try_from(time).map(|t| jiff::tz::TimeZone::system().to_datetime(t).strftime("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default()
}

/// What is directly in a folder. Opening one that KopiaLens counts itself starts one count of it, two levels deep so
/// that the next one opens at once, and waits a moment for it. What isn't ready then fills in when it is asked again.
pub fn children(app: &App, folder: &str) -> Vec<Entry> {
    match provider(app) {
        None => return vec![],
        Some(Provider::Everything) => return everything::children(app, folder),
        Some(Provider::Scan) => {}
    }
    let Ok(entries) = fs::read_dir(folder) else { return vec![] };
    let follows = is_on(app, "disk_follow_links");
    let here = disk_of(folder);
    let mut found: Vec<(PathBuf, Entry)> = vec![];
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(about) = fs::symlink_metadata(&path) else { continue };
        // kopia stores a link itself, not what it points at
        let about = if about.is_symlink() { if follows { fs::metadata(&path).ok() } else { None } } else { Some(about) };
        let Some(about) = about else { continue };
        let is_folder = about.is_dir();
        let is_other = is_folder && cfg!(unix) && disk_of(&path.display().to_string()) != here;
        let new = Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            is_folder,
            changed: about.modified().map(shown_time).unwrap_or_default(),
            size: (!is_folder).then_some(about.len()),
            files: (!is_folder).then_some(1),
            state: is_other.then_some("other_disk"),
            counted_at: None,
        };
        found.push((path, new));
    }
    let text = |p: &Path| p.display().to_string();
    let is_open = |(path, e): &&(PathBuf, Entry)| e.is_folder && e.state.is_none() && app.disk.counted(app, &text(path)).is_none() && !app.disk.is_unfinished(&text(path));
    let is_wanted = found.iter().any(|f| is_open(&f));
    // One that counts this folder, or the one above it two levels deep, will do
    let above = key(Path::new(folder.trim_end_matches(['\\', '/'])).parent().map(text).as_deref().unwrap_or(folder));
    let covers = |s: &&Arc<Scan>| s.kind == "totals" && (key(&s.path) == key(folder) || s.depth >= 2 && key(&s.path) == above && above != key(folder));
    let mut scan = app.disk.active().iter().find(covers).cloned();
    if let Some(scan) = &scan {
        scan.renew();
    } else if is_wanted {
        let in_background = is_on(app, "disk_scan_background");
        let new =
            if in_background { count_of(app, folder, Lane::Long, LONG, 2, false, "background") } else { count_of(app, folder, Lane::Short, short_limit(app), 2, true, "open") };
        new.wait(FIRST_WAIT);
        scan = Some(new);
    }
    let is_running = scan.is_some_and(|s| !s.is_over());
    for (path, entry) in found.iter_mut().filter(|(_, e)| e.is_folder && e.state.is_none()) {
        match app.disk.counted(app, &text(path)) {
            Some(c) => (entry.size, entry.files, entry.counted_at, entry.state) = (Some(c.size), Some(c.files), Some(c.at), Some("counted")),
            None => entry.state = Some(if is_running { "counting" } else { "not_counted" }),
        }
    }
    found.into_iter().map(|(_, e)| e).collect()
}

/// Whether a folder holds something although Everything says it is empty: then Everything doesn't index it.
pub fn is_not_indexed(path: &str) -> bool {
    fs::read_dir(path).is_ok_and(|mut e| e.next().is_some())
}

/// The size of a whole drive or place: size, files, state, and when it was counted. Looking never starts a count,
/// unless somebody chose that.
pub fn drive(app: &App, path: &str) -> (Option<u64>, Option<u64>, &'static str, Option<f64>) {
    match provider(app) {
        None => (None, None, "not_counted", None),
        Some(Provider::Everything) => {
            let (size, files) = (everything::size(app, path), everything::count(app, path));
            if size.unwrap_or(0) == 0 && files.unwrap_or(0) == 0 && is_not_indexed(path) { (None, None, "not_indexed", None) } else { (size, files, "counted", None) }
        }
        Some(Provider::Scan) => {
            if let Some(c) = app.disk.counted(app, path) {
                return (Some(c.size), Some(c.files), "counted", Some(c.at));
            }
            if app.disk.active().iter().any(|s| s.kind == "totals" && key(&s.path) == key(path)) {
                return (None, None, "counting", None);
            }
            if is_on(app, "disk_count_drives") && !app.disk.is_unfinished(path) {
                count_of(app, path, Lane::Long, LONG, 2, false, "drive");
                return (None, None, "counting", None);
            }
            (None, None, "not_counted", None)
        }
    }
}

/// What a folder takes, counted now, for a job that measures it. `None`: nobody can tell in time.
pub fn size_now(app: &App, path: &str) -> Option<u64> {
    match provider(app)? {
        Provider::Everything => everything::size(app, path),
        Provider::Scan => {
            app.disk.forget(path);
            let limit = short_limit(app);
            count_of(app, path, Lane::Short, limit, 0, false, "measure").wait(limit + Duration::from_secs(35));
            app.disk.counted(app, path).map(|c| c.size)
        }
    }
}

/// The size and the files of a whole folder, counted now unless that is known.
pub fn whole(app: &App, path: &str) -> (Option<u64>, Option<u64>) {
    if let Some((size, files)) = crate::drive_lists::size(app, path) {
        return (Some(size), Some(files));
    }
    match provider(app) {
        None => (None, None),
        Some(Provider::Everything) => (everything::size(app, path), everything::count(app, path)),
        Some(Provider::Scan) => {
            if app.disk.counted(app, path).is_none() {
                let limit = short_limit(app);
                count_of(app, path, Lane::Short, limit, 0, false, "measure").wait(limit + Duration::from_secs(35));
            }
            app.disk.counted(app, path).map_or((None, None), |c| (Some(c.size), Some(c.files)))
        }
    }
}

/// Something a search found.
pub struct Hit {
    pub path: String,
    pub is_folder: bool,
    pub size: Option<u64>,
}

/// Everything below a folder whose name fits one of some patterns, and whether that is all of it.
pub fn find(app: &App, root: &str, names: &[&str], only_folders: bool, most: usize) -> (Vec<Hit>, bool) {
    let Some((first, more)) = names.split_first() else { return (vec![], true) };
    let patterns = Patterns::new(names, cfg!(windows));
    if let Some(found) = crate::drive_lists::find(app, root, &|name| patterns.fit(name), only_folders, most) {
        return found;
    }
    match provider(app) {
        None => (vec![], false),
        Some(Provider::Everything) => {
            let found: Vec<Vec<Hit>> = names.iter().map(|n| everything::find(app, root, n, only_folders, most)).collect();
            let is_all = found.iter().all(|f| f.len() < most);
            (found.into_iter().flatten().collect(), is_all)
        }
        Some(Provider::Scan) => {
            let mut args = vec!["find".to_owned(), root.to_owned(), (*first).to_owned()];
            args.extend(more.iter().flat_map(|n| ["--or".to_owned(), (*n).to_owned()]));
            args.extend(["--limit".to_owned(), most.max(1).to_string()]);
            args.extend(only_folders.then(|| "--dirs".to_owned()));
            args.extend(cfg!(windows).then(|| "--fold".to_owned()));
            let limit = short_limit(app);
            let scan = submit(app, "find", root, args, Lane::Short, limit, 0, false, "find");
            scan.wait(limit + Duration::from_secs(35));
            let now = held(&scan.now);
            if now.state != "done" {
                return (vec![], false);
            }
            let hit = |r: &Value| Some(Hit { path: r["path"].as_str()?.to_owned(), is_folder: r["dir"] == true, size: r["size"].as_u64() });
            (now.rows.iter().filter_map(hit).collect(), now.end["complete"] == true)
        }
    }
}

// ---- drives, and other places somebody added

/// A folder to look at besides the drives. It may be backed up under another path, on another computer.
#[derive(Clone)]
pub struct Place {
    pub path: String,
    pub backup_path: String,
    pub computer: String,
}

pub fn places(app: &App) -> Vec<Place> {
    let all = setting(app, "disk_paths");
    let word = |v: &Value, name: &str| v[name].as_str().unwrap_or_default().trim().to_owned();
    let place = |v: &Value| Place { path: word(v, "path"), backup_path: word(v, "backup_path"), computer: word(v, "computer").to_lowercase() };
    all.as_array().into_iter().flatten().filter(|v| v.is_object()).map(place).filter(|p| !p.path.is_empty()).collect()
}

/// The part of a path below another one, by that one's own rules. Empty for the same path.
fn below<'a>(path: &'a str, base: &str) -> Option<&'a str> {
    let separator = separator_of(base);
    let cut = |p: &'a str| p.trim_end_matches(['\\', '/']);
    let (short, base) = (cut(path), base.trim_end_matches(['\\', '/']));
    let short = if short.is_empty() { path } else { short };
    let start = short.get(..base.len())?;
    let is_same = if separator == '\\' { start.to_lowercase() == base.to_lowercase() } else { start == base };
    let rest = &short[base.len()..];
    if !is_same {
        None
    } else if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix(separator)
    }
}

/// Where a folder in one of the added places stands in the backups, and on which computer.
pub fn backed_up_as(app: &App, folder: &str) -> Option<(String, String)> {
    let found = places(app).into_iter().filter(|p| !p.backup_path.is_empty()).filter_map(|p| Some((below(folder, &p.path)?.to_owned(), p))).max_by_key(|(_, p)| p.path.len());
    let (rest, place) = found?;
    let (from, to) = (separator_of(&place.path), separator_of(&place.backup_path));
    let parts: Vec<&str> = rest.split(from).filter(|s| !s.is_empty()).collect();
    let root = place.backup_path.trim_end_matches(['\\', '/']);
    let path = if parts.is_empty() { place.backup_path.clone() } else { format!("{root}{to}{}", parts.join(&to.to_string())) };
    Some((path, place.computer))
}

pub struct Drive {
    pub path: String,
    pub used: u64,
    pub total: u64,
    pub place: Option<Place>,
}

/// A made-up drive of a demo, whose list stands in the data folder as a real drive's does.
#[derive(serde::Deserialize)]
pub struct SampleDrive {
    pub id: String,
    pub path: String,
    pub used: u64,
    pub total: u64,
    #[serde(default)]
    kind: String,
}

/// The drives a demo shows instead of this computer's. Empty for one that has none, and for a real install.
pub fn sample_drives(app: &App) -> Vec<SampleDrive> {
    let about = crate::overview::sample(app).map(|mut s| s["drives"].take());
    about.and_then(|d| serde_json::from_value(d).ok()).unwrap_or_default()
}

/// Whether a disk is quick with many readers at once, as far as that is known.
pub fn kind(app: &App, path: &str) -> &'static str {
    if app.is_demo {
        let all = sample_drives(app);
        let of = all.iter().filter(|d| below(path, &d.path).is_some()).max_by_key(|d| d.path.len());
        return ["ssd", "hdd", "network"].into_iter().find(|k| of.is_some_and(|d| d.kind == *k)).unwrap_or("unknown");
    }
    held(&app.disk.kinds).entry(disk_of(path)).or_insert_with(|| kind_of(path))
}

fn used(disk: &sysinfo::Disk) -> u64 {
    disk.total_space().saturating_sub(disk.available_space())
}

/// This computer's fixed drives or mounted folders: the path, and bytes used and in all.
fn own_drives(app: &App, disks: &[sysinfo::Disk]) -> Vec<(String, u64, u64)> {
    let is_a_users = |path: &Path| {
        let text = path.to_string_lossy();
        // Not a single file a container has mounted, nothing of the system's, and not KopiaLens's own folder
        cfg!(windows) || path.is_dir() && !SYSTEM.iter().any(|s| is_within(&text, s)) && !is_within(&text, &app.own.data.to_string_lossy())
    };
    let own = disks.iter().filter(|d| !(cfg!(windows) && d.is_removable()) && is_a_users(d.mount_point()));
    let mut out: Vec<(String, u64, u64)> = own.map(|d| (d.mount_point().display().to_string(), used(d), d.total_space())).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// The same for somebody who picks what to back up, whatever the settings show.
pub fn all_own_drives(app: &App) -> Vec<Value> {
    let disks = crate::host::disks();
    own_drives(app, &disks).into_iter().map(|(path, used, total)| json!({"path": path, "used": used, "total": total})).collect()
}

/// This computer's own drives, then the places somebody added.
pub fn drives(app: &App) -> Vec<Drive> {
    if app.is_demo {
        return sample_drives(app).into_iter().map(|d| Drive { path: d.path, used: d.used, total: d.total, place: None }).collect();
    }
    let disks = crate::host::disks();
    let mut out: Vec<Drive> = vec![];
    if setting(app, "disk_show_local") != false {
        out.extend(own_drives(app, &disks).into_iter().map(|(path, used, total)| Drive { path, used, total, place: None }));
    }
    for place in places(app) {
        if !out.iter().any(|d| key(&d.path) == key(&place.path)) {
            let (total, free) = crate::host::space_soon(Path::new(&place.path)).unwrap_or_default();
            out.push(Drive { path: place.path.clone(), used: total.saturating_sub(free), total, place: Some(place) });
        }
    }
    out
}
