//! What an index run tells while it works: a small file the server reads every few seconds, and a record of counts and
//! times at the end. Neither ever holds a path or a name.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kopialens_index::grow::Grown;
use kopialens_state::now;
use serde_json::{Value, json};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::estimates;
use crate::listing::Listing;

const EVERY: Duration = Duration::from_secs(2);
/// Runs a repository's record keeps.
const RECORDS: usize = 30;

pub struct Reporter {
    file: PathBuf,
    repo: String,
    trigger: String,
    is_full: bool,
    live: Mutex<Live>,
    is_over: AtomicBool,
    thread: Mutex<Option<JoinHandle<()>>>,
}

struct Live {
    began: f64,
    phase: &'static str,
    phase_began: Instant,
    /// Phases that are over, with their seconds.
    past: Vec<(&'static str, f64)>,
    snapshots: usize,
    known: usize,
    estimate: Value,
    inputs: Value,
    counts: Value,
    folders: Option<Folders>,
    waits_since: Option<f64>,
    unread: Option<Value>,
    peak: u64,
}

#[derive(Clone, Copy)]
struct Folders {
    since: f64,
    /// When kopia answered last.
    at: f64,
    level: usize,
    of: usize,
    level_read: usize,
    read: usize,
    pieces: Option<(usize, usize)>,
}

pub fn file(data: &Path, repo: &str) -> PathBuf {
    data.join(format!("index_progress_repo{repo}.json"))
}

fn rounded(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

impl Reporter {
    /// Begins to tell, and goes on by itself until [`Reporter::end`].
    pub fn begin(data: &Path, repo: &str, trigger: &str, is_full: bool) -> Arc<Self> {
        let live = Live {
            began: now(),
            phase: "",
            phase_began: Instant::now(),
            past: vec![],
            snapshots: 0,
            known: 0,
            estimate: Value::Null,
            inputs: Value::Null,
            counts: json!({}),
            folders: None,
            waits_since: None,
            unread: None,
            peak: 0,
        };
        let me = Arc::new(Reporter {
            file: file(data, repo),
            repo: repo.to_owned(),
            trigger: trigger.to_owned(),
            is_full,
            live: Mutex::new(live),
            is_over: AtomicBool::new(false),
            thread: Mutex::default(),
        });
        let teller = me.clone();
        let thread = std::thread::spawn(move || {
            let (mut system, id) = (System::new(), Pid::from_u32(std::process::id()));
            while !teller.is_over.load(Ordering::Acquire) {
                system.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), false, ProcessRefreshKind::nothing().with_memory());
                let taken = system.process(id).map_or(0, sysinfo::Process::memory);
                {
                    let mut live = teller.live();
                    live.peak = live.peak.max(taken);
                }
                teller.tell();
                std::thread::park_timeout(EVERY);
            }
        });
        *me.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
        me
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self) {
        let said = {
            let l = self.live();
            let sync = l.folders.map(|f| {
                json!({
                    "level": f.level, "level_folders": f.of, "level_read": f.level_read, "read": f.read, "read0": 0, "since": f.since, "at": f.at, "waiting_since": l.waits_since,
                    "pieces": f.pieces.map(|p| p.0), "pieces_read": f.pieces.map(|p| p.1),
                })
            });
            json!({
                "repo": self.repo, "stage": "index", "started": l.began, "stage_started": l.began, "updated": now(), "pid": std::process::id(), "trigger": self.trigger, "full": self.is_full,
                "indexed": l.known, "total": l.snapshots, "phase": l.phase, "sync": sync, "seed": null, "pct": null, "estimate": l.estimate,
            })
        };
        // Nothing depends on it, so a failure isn't worth a word every two seconds
        let _ = kopialens_state::files::save(&self.file, said.to_string().as_bytes());
    }

    pub fn phase(&self, name: &'static str) {
        {
            let mut l = self.live();
            let seconds = l.phase_began.elapsed().as_secs_f64();
            if !l.phase.is_empty() {
                let before = l.phase;
                l.past.push((before, rounded(seconds)));
                match l.folders.filter(|_| before == "tree sync") {
                    Some(f) => tracing::info!("read {} new folders in {seconds:.1} s", f.read),
                    None => tracing::info!("{before}: {seconds:.1} s"),
                }
            }
            (l.phase, l.phase_began) = (name, Instant::now());
            if name != "tree sync" {
                l.folders = None;
            }
        }
        self.tell();
    }

    /// `known`: the snapshots the current index holds. None at all means that this is a first index, whose size and
    /// time can be estimated.
    pub fn listing(&self, listing: &Listing, known: Vec<String>) {
        let known: HashSet<String> = known.into_iter().collect();
        let mut l = self.live();
        l.snapshots = listing.sources.iter().map(|(_, s)| s.len()).sum();
        l.known = listing.sources.iter().flat_map(|(_, s)| s).filter(|s| known.contains(&s.id)).count();
        if known.is_empty() {
            l.estimate = estimates::of(listing);
        }
        let newest: Vec<_> = estimates::newest(listing).collect();
        l.inputs = json!({
            "sources": listing.sources.len(), "snapshots": l.snapshots, "new_snapshots": l.snapshots - l.known,
            "latest_files": newest.iter().map(|s| s.files).sum::<u64>(), "latest_dirs": newest.iter().map(|s| s.dirs).sum::<u64>(),
        });
        tracing::info!("{} snapshots of {} sources, {} of them new", l.snapshots, listing.sources.len(), l.snapshots - l.known);
    }

    pub fn folders(&self, level: usize, of: usize, level_read: usize, more: usize) {
        let mut l = self.live();
        let at = now();
        let before = l.folders.unwrap_or(Folders { since: at, at, level, of, level_read: 0, read: 0, pieces: None });
        // Several threads tell; the one that was overtaken must not turn the count back
        let level_read = if before.level == level { before.level_read.max(level_read) } else { level_read };
        l.folders = Some(Folders { at, level, of, level_read, read: before.read + more, ..before });
    }

    pub fn pieces(&self, of: usize, read: usize) {
        let mut l = self.live();
        let at = now();
        let before = l.folders.unwrap_or(Folders { since: at, at, level: 0, of: 0, level_read: 0, read: 0, pieces: None });
        let read = before.pieces.map_or(read, |(_, r)| r.max(read));
        l.folders = Some(Folders { at, pieces: Some((of, read)), ..before });
    }

    pub fn waits(&self, since: Option<f64>) {
        self.live().waits_since = since;
        self.tell();
    }

    /// Folder objects kopia couldn't give, with a few of their ids.
    pub fn unread(&self, count: usize, some: Vec<String>) {
        self.live().unread = Some(json!({"count": count, "sample": some}));
    }

    pub fn outcome(&self, grown: &Grown) {
        let mut l = self.live();
        l.counts = json!({
            "folders": grown.folders, "entries": grown.entries, "pieces": grown.pieces, "dropped": grown.dropped, "files": grown.rows, "earlier": grown.earlier,
            "folders_read": l.folders.map_or(0, |f| f.read),
        });
    }

    /// Stops telling and takes the file away. Returns the seconds it took and what the record needs.
    pub fn end(&self, summary: &mut Value) -> (f64, Value) {
        self.is_over.store(true, Ordering::Release);
        if let Some(thread) = self.thread.lock().unwrap_or_else(PoisonError::into_inner).take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.file);
        let mut l = self.live();
        let last = (l.phase, rounded(l.phase_began.elapsed().as_secs_f64()));
        if !last.0.is_empty() {
            l.past.push(last);
        }
        if let Some(unread) = l.unread.take() {
            summary["unreadable_dirs"] = unread;
        }
        let (count, first) = crate::logging::warned();
        if count > 0 {
            summary["warnings"] = json!({"count": count, "first": first});
        }
        let phases: Vec<Value> = l.past.iter().map(|(name, seconds)| json!({"name": name, "secs": seconds})).collect();
        let more = json!({"inputs": l.inputs, "counts": l.counts, "phases": phases, "peak_rss_mb": l.peak >> 20, "started": l.began});
        (rounded(now() - l.began), more)
    }

    /// Adds this run to the record of times and counts that estimates can be made from.
    pub fn record(&self, data: &Path, summary: &Value, more: &Value) {
        let folder = data.join("runs");
        let file = folder.join(format!("perf_repo{}.jsonl", self.repo));
        let mut one = json!({
            "ts": started(more["started"].as_f64().unwrap_or(0.0)), "repo": self.repo, "full": self.is_full, "ok": summary["ok"], "trigger": self.trigger, "elapsed": summary["elapsed"], "by": 2,
            "machine": {"cpus": std::thread::available_parallelism().map_or(1, |n| n.get()), "ram_gb": rounded(crate::host::memory() as f64 / f64::from(1 << 30))},
        });
        for name in ["inputs", "counts", "phases", "peak_rss_mb"] {
            one[name] = more[name].clone();
        }
        let before = fs::read_to_string(&file).unwrap_or_default();
        let mut lines: Vec<&str> = before.lines().filter(|l| !l.trim().is_empty()).collect();
        let one = one.to_string();
        lines.push(&one);
        let text = lines[lines.len().saturating_sub(RECORDS)..].join("\n") + "\n";
        if let Err(e) = fs::create_dir_all(&folder).and_then(|()| kopialens_state::files::save(&file, text.as_bytes())) {
            tracing::warn!("the record of this run couldn't be saved: {e}");
        }
    }
}

fn started(at: f64) -> String {
    let time = jiff::Timestamp::from_second(at as i64).unwrap_or_default();
    jiff::tz::TimeZone::system().to_datetime(time).strftime("%Y-%m-%dT%H:%M:%S").to_string()
}
