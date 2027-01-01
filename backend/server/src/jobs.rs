//! Everything long that somebody starts: deletes, restores, maintenance, snapshots, changed policies, and the dry
//! runs of them. Each job runs on a thread of its own, keeps its newest lines in memory and all of them in a file,
//! can be followed from any browser, and can be stopped.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use kopialens_state::audit::Entry;
use kopialens_state::permissions::needed;
use kopialens_state::random;
use kopialens_state::vault::{Level, Lines};
use regex_lite::Regex;
use serde_json::{Map, Value, json};

use crate::listing::{Listing, Moment, Snapshot};
use crate::not_restored::{End, IN_HISTORY, NotRestored, Restore};
use crate::policies::Write;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::returned::{Gone, last_ones};
use crate::run::{self, From, Running};
use crate::silence::Watch;
use crate::storage_file::{self, Storage};
use crate::temporary::Uncached;
use crate::unfinished::{self, Begun};
use crate::{App, Shared, cut_off, fresh, kopia, playback};

/// How long kopia gets to save what it has when the server ends. A container gives everything ten seconds.
const FAREWELL: Duration = Duration::from_secs(8);
/// Lines kept in memory for each job. The file has them all.
const IN_MEMORY: usize = 2000;
/// Finished jobs kept in memory, and on disk.
const FINISHED: usize = 50;
const HISTORY: usize = 1000;
/// Lines shown of a job from before the last start.
const TAIL: usize = 400;
/// How long kopia's server gets to notice a new folder, and to start one by itself that it has no plan for.
const NOTICES: Duration = Duration::from_secs(15);
const OWN_START: Duration = Duration::from_secs(2);
/// Seconds before kopia's own log of a job is encrypted, for whoever is still reading it.
const SETTLE: Duration = Duration::from_secs(15);
/// How often a job that waits looks whether its turn has come.
const TURN: Duration = Duration::from_millis(200);

pub struct Kind {
    pub name: &'static str,
    pub label: &'static str,
    /// It changes the repository's data. Only one such job runs at a time per repository.
    changes: bool,
    audit: &'static str,
    /// The word for it in the list of tasks.
    pub task: &'static str,
}

const fn kind(name: &'static str, label: &'static str, changes: bool, audit: &'static str, task: &'static str) -> Kind {
    Kind { name, label, changes, audit, task }
}

pub static KINDS: [Kind; 14] = [
    kind("remove_files", "Removing files", true, "remove-files", "Remove files"),
    kind("prune_versions", "Pruning versions", true, "prune-versions", "Prune versions"),
    kind("snapshot_delete", "Deleting snapshots", true, "snapshot-delete", "Delete snapshots"),
    kind("maintenance", "Running maintenance", true, "maintenance", "Maintenance"),
    kind("restore", "Restoring", false, "restore", "Restore"),
    kind("policy_write", "Saving policies", false, "policy-write", "Policies"),
    kind("snapshot_create", "Taking a snapshot", false, "snapshot-create", "Snapshot"),
    kind("snapshot_pin", "Changing pins", false, "snapshot-pin", "Pins"),
    kind("snapshot_estimate", "Estimating a snapshot", false, "snapshot-estimate", "Estimate"),
    kind("source_delete", "Deleting a source", true, "source-delete", "Delete source"),
    kind("move_history", "Merging snapshot histories", true, "move-history", "Merge histories"),
    kind("snapshot_verify", "Verifying backups", false, "snapshot-verify", "Verify"),
    kind("encryption_level", "Changing encryption level", true, "encryption-level", "Encryption"),
    kind("blob_stats", "Reading blob stats", false, "blob-stats", "Blob stats"),
];

impl Kind {
    pub fn named(name: &str) -> Option<&'static Kind> {
        KINDS.iter().find(|k| k.name == name)
    }

    /// Whether a failed command is a failure of the whole job. For the others some items may fail and the rest be done.
    fn fails_as_a_whole(&self) -> bool {
        matches!(self.name, "restore" | "maintenance" | "policy_write" | "encryption_level")
    }

    fn is_delete(&self) -> bool {
        matches!(self.name, "remove_files" | "prune_versions" | "snapshot_delete" | "source_delete")
    }

    /// What another change of the same repository says it waits for.
    fn waited_for(&self, by_a_delete: bool) -> &'static str {
        match self.name {
            "maintenance" => "maintenance",
            "move_history" => "the merge",
            "encryption_level" => "the encryption change",
            "snapshot_pin" => "the pin",
            "snapshot_create" => "the backup",
            _ if by_a_delete => "the other delete",
            _ => "the delete",
        }
    }
}

/// One thing a job does.
pub enum Step {
    /// A kopia command, without the program and the connection it begins with.
    Kopia(Vec<String>),
    SavePolicy(Write),
    /// Makes KopiaLens's own data stand as an encryption level asks.
    Encrypt(Level),
    /// Something KopiaLens's own kopia server does, with the command that does the same if the server can't.
    Server(OnServer, Vec<String>),
    /// What a command named isn't there any more.
    Gone,
}

pub enum OnServer {
    /// What a snapshot of a folder would hold.
    Estimate(String),
    /// A snapshot of a source. `is_first`: it has none yet.
    Snapshot { source: String, is_first: bool },
}

/// A job as it is asked for.
pub struct Order {
    pub kind: &'static Kind,
    pub repo: Repo,
    pub steps: Vec<Step>,
    pub label: String,
    pub dry: bool,
    /// The delete that follows once the policies are saved.
    pub also_deletes: bool,
    pub detail: Value,
    pub actor: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Running,
    Done,
    Failed,
    Stopped,
    /// KopiaLens ended before it did, so nobody knows how it went.
    Interrupted,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Done => "done",
            State::Failed => "failed",
            State::Stopped => "stopped",
            State::Interrupted => "interrupted",
        }
    }
}

/// What changes while a job runs.
struct Now {
    state: State,
    code: Option<i32>,
    error: Option<String>,
    started: Option<f64>,
    finished: Option<f64>,
    done: usize,
    errors: usize,
    lines: VecDeque<String>,
    line_count: usize,
    results: Vec<Value>,
    held: bool,
    percent: Option<f64>,
    progress: String,
    counters: Option<Value>,
    /// What a dry run found, put together from its lines.
    summary: Map<String, Value>,
    snapshot: Option<Value>,
    freed: Option<Value>,
    folders: usize,
    last_progress: Option<String>,
    /// The server's task this job follows. The list of tasks shows that one.
    server_task: Option<String>,
    not_restored: NotRestored,
    /// The command of a restore that runs.
    restoring: Option<Begun>,
    /// Files its commands left unfinished, which are gone again.
    removed_unfinished: usize,
    /// Files they were replacing, which may be neither the old nor the new ones now.
    maybe_incomplete: Vec<String>,
    /// Why a restore was ended before it was through.
    broke_off: Option<End>,
    /// Commands of a restore that came to their end without everything, and how many things each left out.
    lacking: Vec<(usize, usize)>,
    /// What kopia said about the command that runs: that it changed nothing, or that it did.
    says_unchanged: bool,
    says_changed: bool,
    /// It was to remove something, and nothing it named was there.
    removed_nothing: bool,
    /// Snapshots it named that weren't there any more.
    already_gone: usize,
    /// Snapshots it left alone, since no newer copy of them is there.
    kept_last: usize,
    /// Its place among the jobs that wait, while it does.
    in_line: Option<usize>,
    /// What it replaced or took away.
    took_away: Gone,
}

impl Default for Now {
    fn default() -> Self {
        Now {
            state: State::Running,
            code: None,
            error: None,
            started: None,
            finished: None,
            done: 0,
            errors: 0,
            lines: VecDeque::new(),
            line_count: 0,
            results: vec![],
            held: false,
            percent: None,
            progress: String::new(),
            counters: None,
            summary: Map::new(),
            snapshot: None,
            freed: None,
            folders: 0,
            last_progress: None,
            server_task: None,
            not_restored: NotRestored::default(),
            restoring: None,
            removed_unfinished: 0,
            maybe_incomplete: vec![],
            broke_off: None,
            lacking: vec![],
            says_unchanged: false,
            says_changed: false,
            removed_nothing: false,
            already_gone: 0,
            kept_last: 0,
            in_line: None,
            took_away: vec![],
        }
    }
}

impl Now {
    /// What stands with a job only where it happened.
    fn outcome(&self) -> impl Iterator<Item = (&'static str, Value)> {
        let removed_nothing = self.removed_nothing.then(|| ("removed_nothing", json!(true)));
        let already_gone = (self.already_gone > 0).then(|| ("already_gone", json!(self.already_gone)));
        let kept_last = (self.kept_last > 0).then(|| ("kept_last", json!(self.kept_last)));
        let kept = (self.not_restored.kept > 0).then(|| ("kept_existing", json!(self.not_restored.kept)));
        let unfinished = (self.removed_unfinished > 0).then(|| ("removed_unfinished", json!(self.removed_unfinished)));
        let incomplete = (!self.maybe_incomplete.is_empty()).then(|| ("maybe_incomplete", json!(self.maybe_incomplete)));
        [removed_nothing, already_gone, kept_last, kept, unfinished, incomplete].into_iter().flatten()
    }
}

pub struct Job {
    pub id: String,
    /// Grows with each job, so that changes of a repository get their turns in the order they were asked for.
    number: AtomicU64,
    /// It waits for nothing any more. Taken while the list of jobs is held, so that no two that exclude each other have it.
    has_turn: AtomicBool,
    pub kind: &'static Kind,
    pub repo: Repo,
    label: String,
    dry: bool,
    changes: bool,
    also_deletes: bool,
    detail: Value,
    created: f64,
    steps: AtomicUsize,
    log: PathBuf,
    commands: String,
    actor: String,
    now: Mutex<Now>,
    is_stopping: AtomicBool,
    /// It stands in the history.
    is_recorded: AtomicBool,
    /// What it changed elsewhere is up to date. Until then others see it as running, or a page that asks at once for the
    /// list of snapshots would get the old one.
    is_settled: AtomicBool,
    program: Mutex<Option<Running>>,
}

fn rounded(seconds: f64) -> f64 {
    (seconds.max(0.0) * 10.0).round() / 10.0
}

pub fn clock() -> String {
    TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%H:%M:%S").to_string()
}

impl Job {
    /// A job of an earlier server, from what was noted while it went on.
    pub fn left(app: &App, entry: &Value) -> Option<Arc<Job>> {
        let record = &entry["record"];
        let word = |name: &str| record[name].as_str().unwrap_or_default().to_owned();
        let log = PathBuf::from(word("log_path"));
        let lines = app.own.vault.all_lines(&log);
        let shown = lines[lines.len().saturating_sub(IN_MEMORY)..].iter().map(|l| if TIMED.is_match(l) { l.clone() } else { format!("--:--:-- {l}") }).collect();
        Some(Arc::new(Job {
            id: word("job_id"),
            number: AtomicU64::new(0),
            has_turn: AtomicBool::new(true),
            kind: Kind::named(&word("kind"))?,
            repo: if word("kind") == "encryption_level" { Repo::everything() } else { app.repo(&word("repo")).ok()? },
            label: word("label"),
            dry: record["dry"] == true,
            changes: record["mutating"] == true,
            also_deletes: record["also_deletes"] == true,
            detail: record["detail"].clone(),
            created: record["created"].as_f64()?,
            steps: AtomicUsize::new(record["total"].as_u64().unwrap_or(1) as usize),
            log,
            commands: String::new(),
            actor: entry["actor"].as_str().unwrap_or_default().to_owned(),
            now: Mutex::new(Now {
                started: record["started"].as_f64(),
                done: record["done"].as_u64().unwrap_or(0) as usize,
                errors: record["errors"].as_u64().unwrap_or(0) as usize,
                line_count: lines.len().min(IN_MEMORY),
                lines: shown,
                progress: "Kopia is still working on this".into(),
                ..Now::default()
            }),
            is_stopping: AtomicBool::new(false),
            is_recorded: AtomicBool::new(false),
            is_settled: AtomicBool::new(false),
            program: Mutex::default(),
        }))
    }

    /// Ends a job of an earlier server. One that still waited for its turn never began.
    pub fn cut_off(&self, end: f64) {
        let mut now = self.now();
        now.progress.clear();
        now.state = if now.started.is_some() { State::Interrupted } else { State::Stopped };
        now.finished = Some(end.max(now.started.unwrap_or(self.created)));
    }

    pub fn actor(&self) -> &str {
        &self.actor
    }

    fn steps(&self) -> usize {
        self.steps.load(Ordering::Relaxed)
    }

    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_running(&self) -> bool {
        self.now().state == State::Running
    }

    /// The program it started last.
    fn program(&self) -> Option<Running> {
        self.program.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn number(&self) -> u64 {
        self.number.load(Ordering::Relaxed)
    }

    fn has_turn(&self) -> bool {
        self.has_turn.load(Ordering::Acquire)
    }

    /// Whether it changes only what kopia notes about a snapshot, which takes a moment.
    fn is_quick(&self) -> bool {
        self.kind.name == "snapshot_pin" && !self.dry
    }

    /// Whether kopia writes snapshots anew for it. Two such at a time don't see each other: both would leave theirs.
    fn rewrites(&self) -> bool {
        self.is_quick() || self.changes && !matches!(self.kind.name, "maintenance" | "encryption_level")
    }

    /// Whether nothing else may write to the repository meanwhile. Kopia's own rules let its usual maintenance run beside
    /// everything; without its safety times it deletes files that somebody else has just written.
    fn needs_repo_alone(&self) -> bool {
        self.kind.name == "maintenance" && self.detail["safety"] == "none"
    }

    fn is_backup(&self) -> bool {
        self.kind.name == "snapshot_create"
    }

    /// Whether it waits for others of its repository, and they for it.
    fn takes_turns(&self) -> bool {
        self.rewrites() || self.kind.name == "maintenance" || self.is_backup()
    }

    /// Whether it can wait for a storage that is gone for a long time, without a word from kopia.
    fn needs_storage(&self) -> bool {
        self.is_backup() || self.kind.name == "restore"
    }

    /// Whether it excludes a pin or a new description.
    fn excludes_quick(&self) -> bool {
        self.rewrites() || self.needs_repo_alone()
    }

    /// Whether it goes before a pin or a description with this number. Those take a moment, so they wait only for what has
    /// already begun, and for each other.
    fn is_before_quick(&self, number: u64) -> bool {
        if self.is_quick() { self.number() < number } else { self.excludes_quick() && self.has_turn() }
    }

    /// Whether it goes before another one of the same repository.
    fn is_before(&self, other: &Job) -> bool {
        // Kopia notes a backup only at its end. Until then its files look unused, and maintenance without safety would
        // delete them. Neither waits for one that hasn't begun, and nothing else minds a backup.
        if self.is_backup() || other.is_backup() {
            return self.has_turn() && (self.needs_repo_alone() || other.needs_repo_alone());
        }
        if other.is_quick() {
            return self.is_before_quick(other.number());
        }
        // Whatever takes longer lets pins go first, also those that were asked for later
        if self.is_quick() {
            return other.excludes_quick();
        }
        let is_maintenance = |j: &Job| j.kind.name == "maintenance";
        let exclude_each_other = is_maintenance(self) == is_maintenance(other) || self.needs_repo_alone() || other.needs_repo_alone();
        self.changes && self.number() < other.number() && exclude_each_other
    }

    pub fn state(&self) -> State {
        self.now().state
    }

    /// Its output without the time of each line.
    pub fn output(&self) -> Vec<String> {
        self.now().lines.iter().map(|l| l.get(9..).unwrap_or_default().to_owned()).collect()
    }

    pub fn log(&self) -> &Path {
        &self.log
    }

    /// Why a restore was ended before it was through: the disk is full, or one of its two ends is gone.
    pub fn broke_off(&self) -> Option<&'static str> {
        self.now().broke_off.as_ref().map(End::sentence)
    }

    /// Its commands that ended without everything, by their number from 0, and how many things each left out.
    pub fn lacking(&self) -> Vec<(usize, usize)> {
        self.now().lacking.clone()
    }

    /// What kopia said about something a restore left out.
    pub fn said_of(&self, path: &str) -> Option<String> {
        self.now().not_restored.said_of(path).map(str::to_owned)
    }

    /// Whether it runs, or ended so short a while ago that whoever waits for its end may not have heard of it.
    pub fn is_near(&self) -> bool {
        const HEARD: f64 = 60.0;
        let now = self.now();
        now.state == State::Running || now.state != State::Interrupted && now.finished.is_none_or(|t| kopialens_state::now() - t < HEARD)
    }

    /// What it replaced or took away, once.
    pub fn took_away(&self) -> Gone {
        std::mem::take(&mut self.now().took_away)
    }

    /// The kind of the delete after the policies, or nothing.
    pub fn then(&self) -> String {
        self.detail["then"].as_str().unwrap_or_default().to_owned()
    }

    pub fn is_stopping(&self) -> bool {
        self.is_stopping.load(Ordering::Acquire)
    }

    fn say(&self, log: &mut Option<Lines>, text: &str) {
        let line = format!("{} {text}", clock());
        if let Some(log) = log {
            log.line(&line);
        }
        let mut now = self.now();
        if now.lines.len() == IN_MEMORY {
            now.lines.pop_front();
        }
        now.lines.push_back(line);
        now.line_count += 1;
    }

    /// kopia's own logs of a job's commands, in the order they ran. kopia adds a number to the name it is given.
    fn kopia_log(&self, command: usize) -> String {
        format!("{}-kopia-{command}.log", self.log.with_extension("").display())
    }

    /// Lets others see that it is over.
    pub fn settle(&self) {
        self.is_settled.store(true, Ordering::Release);
    }

    pub fn shown(&self, app: &App) -> Value {
        let now = self.now();
        let is_settled = self.is_settled.load(Ordering::Acquire);
        let mut out = json!({
            "job_id": self.id, "kind": self.kind.name, "repo": self.repo.id, "kind_label": self.label_of_kind(), "also_deletes": self.also_deletes, "label": self.label,
            "mutating": self.changes, "dry": self.dry, "results": now.results, "held": now.held,
            "target": if self.kind.name == "restore" { self.detail["target"].clone() } else { Value::Null }, "state": if is_settled { now.state } else { State::Running }.name(), "rc": now.code, "error": now.error,
            "created": self.created, "started": now.started, "finished": now.finished.filter(|_| is_settled), "total": self.steps(), "done": now.done, "errors": now.errors, "line_count": now.line_count,
            "log_path": app.shown_path(&self.log), "commands_text": self.commands, "dry_summary": now.summary, "progress_pct": now.percent, "progress_text": now.progress,
            "stop_requested": self.is_stopping(), "actor": self.actor, "elapsed": rounded(now.finished.unwrap_or_else(kopialens_state::now) - now.started.unwrap_or(self.created)),
        });
        let mut add = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                out[name] = value;
            }
        };
        add("counters", now.counters.clone());
        add("snapshot_id", now.snapshot.clone());
        add("freed", now.freed.clone());
        add("in_line", now.in_line.map(Value::from));
        add("server_task", now.server_task.clone().map(Value::from));
        // Unless it is told otherwise, kopia replaces files that differ
        add("replaces_files", (self.kind.name == "restore" && !self.commands.contains("--no-overwrite-files")).then_some(Value::from(true)));
        add("storage_silent_since", app.silences.since(&self.repo.id).filter(|_| self.needs_storage() && now.state == State::Running).map(Value::from));
        add("not_restored", (now.not_restored.count > 0).then(|| now.not_restored.shown(None)));
        now.outcome().for_each(|(name, value)| add(name, Some(value)));
        add("summary", (!now.summary.is_empty()).then(|| Value::Object(now.summary.clone())));
        add("note", self.detail["note"].as_str().filter(|n| !n.is_empty()).map(Value::from));
        out
    }

    pub fn restoring(&self) -> Option<Begun> {
        self.now().restoring.clone()
    }

    /// Takes away the files a restore had begun when it ended early, and says so. Names those it was replacing.
    pub fn clear_unfinished(&self, app: &Shared, begun: &Begun, is_through: bool, mut say: impl FnMut(&str)) {
        let kept = self.now().not_restored.kept_paths.clone();
        match unfinished::remove(app, &self.repo.id, begun, is_through, &kept) {
            Ok(done) => {
                let (count, replaced) = (done.removed, done.replaced);
                if count > 0 {
                    self.now().removed_unfinished += count;
                    say(&format!("{} removed. Restore again to get {} back.", crate::starting::counted(count, "unfinished file"), if count == 1 { "it" } else { "them" }));
                }
                if !replaced.is_empty() {
                    let (what, them) =
                        if replaced.len() == 1 { ("file that was being replaced may be incomplete", "it") } else { ("files that were being replaced may be incomplete", "them") };
                    let names: Vec<String> = replaced.iter().map(|p| p.display().to_string()).collect();
                    say(&format!("{} {what}: {}. Restore {them} again with Replace different.", replaced.len(), names.join(", ")));
                    self.now().maybe_incomplete.extend(names);
                }
            }
            Err(which) => say(&format!("Files that were being written may be incomplete: {which}")),
        }
    }

    fn label_of_kind(&self) -> &'static str {
        match self.also_deletes {
            true if self.detail["then"] == "snapshot_delete" => "Changing a policy and deleting",
            true => "Excluding and deleting",
            false => self.kind.label,
        }
    }

    /// The same with the lines after a place somebody has read up to.
    fn followed(&self, app: &App, after: usize) -> Value {
        let mut out = self.shown(app);
        let now = self.now();
        let gone = now.line_count - now.lines.len();
        out["lines"] = now.lines.iter().skip(after.max(gone) - gone).cloned().collect();
        out["cursor"] = json!(now.line_count);
        out["line_count"] = json!(now.line_count);
        out["skipped"] = json!(gone.saturating_sub(after));
        if now.not_restored.count > 0 {
            out["not_restored"] = now.not_restored.shown(Some(usize::MAX));
        }
        out
    }

    /// The line of a finished job in the history.
    pub fn record(&self) -> Value {
        let now = self.now();
        let end = now.finished.unwrap_or(self.created);
        let mut detail = self.detail.clone();
        if let Some(task) = &now.server_task {
            detail["server_task"] = json!(task);
        }
        let mut out = json!({
            "job_id": self.id, "kind": self.kind.name, "kind_label": self.label_of_kind(), "also_deletes": self.also_deletes, "repo": self.repo.id, "label": self.label, "dry": self.dry,
            "mutating": self.changes, "state": now.state.name(), "rc": now.code, "error": now.error, "detail": detail, "created": self.created, "started": now.started,
            "finished": now.finished, "elapsed": rounded(end - now.started.unwrap_or(self.created)), "total": self.steps(), "done": now.done, "errors": now.errors,
            "log_path": self.log.display().to_string(), "counters": now.counters.clone().unwrap_or(json!({})),
        });
        now.outcome().for_each(|(name, value)| out[name] = value);
        if now.not_restored.count > 0 {
            out["not_restored"] = now.not_restored.shown(Some(IN_HISTORY));
        }
        out
    }
}

/// Why a job didn't start. The words are for the person.
pub type Refused = String;

#[derive(Default)]
pub struct Jobs {
    all: Mutex<Vec<Arc<Job>>>,
    /// How many places in the queue were given out. The next one is taken while `all` is held.
    numbers: AtomicU64,
    /// Changes that aren't jobs, each with its place and its repository.
    tickets: Mutex<Vec<(u64, String)>>,
    /// Repositories something works on that nothing may run beside.
    alone: Mutex<HashSet<String>>,
    /// One writer of the history at a time.
    history: Mutex<()>,
    /// When the server began to end.
    closing: OnceLock<Instant>,
}

/// What a job's last lines tell about it once it is over, for those that act on it.
pub type Afterwards = fn(&Shared, &Arc<Job>);

/// The turn of a change that isn't a job, such as a new description. Deletes don't begin until it is dropped.
pub struct Ticket {
    app: Shared,
    number: u64,
}

impl Ticket {
    /// Waits for what goes before it, or gives up after a while and says why.
    pub fn take(app: &Shared, repo: &str) -> Result<Ticket, String> {
        const PATIENCE: Duration = Duration::from_secs(60);
        let ticket = {
            let _all = app.jobs.all();
            let number = app.jobs.next_number();
            app.jobs.tickets().push((number, repo.to_owned()));
            Ticket { app: app.clone(), number }
        };
        let until = Instant::now() + PATIENCE;
        while let Some(what) = app.jobs.before_ticket(repo, ticket.number) {
            if Instant::now() > until {
                return Err(format!("{what} is still running. Try again when it's done."));
            }
            std::thread::sleep(TURN);
        }
        Ok(ticket)
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.app.jobs.tickets().retain(|(number, _)| *number != self.number);
    }
}

/// A repository for something that takes a moment and that nothing may run beside. Until it is dropped, no job begins
/// there and KopiaLens's own kopia server stays away.
pub struct Alone {
    app: Shared,
    repo: String,
}

impl Alone {
    /// Or what is in the way.
    pub fn take(app: &Shared, repo: &str) -> Result<Alone, String> {
        let all = app.jobs.all();
        if let Some(job) = all.iter().find(|j| j.repo.id == repo && j.is_running()) {
            return Err(format!("{} is still running on this repository. Try again when it's done.", job.label_of_kind()));
        }
        if app.jobs.tickets().iter().any(|(_, r)| r == repo) || !app.jobs.alone().insert(repo.to_owned()) {
            return Err("Something else is being changed in this repository. Try again in a moment.".into());
        }
        Ok(Alone { app: app.clone(), repo: repo.to_owned() })
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        self.app.jobs.alone().remove(&self.repo);
        self.app.engine.wake();
    }
}

impl Jobs {
    fn alone(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.alone.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Maintenance that runs as a job now: whether it is a full one, and since when.
    pub fn maintenance(&self, repo: &str) -> Option<(bool, f64)> {
        let all = self.all();
        let job = all.iter().find(|j| j.repo.id == repo && j.kind.name == "maintenance" && j.has_turn() && j.is_running())?;
        Some((job.detail["full"] == true, job.now().started.unwrap_or(job.created)))
    }

    fn next_number(&self) -> u64 {
        self.numbers.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn tickets(&self) -> std::sync::MutexGuard<'_, Vec<(u64, String)>> {
        self.tickets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a description has to wait for.
    fn before_ticket(&self, repo: &str, number: u64) -> Option<&'static str> {
        let all = self.all();
        if self.alone().contains(repo) {
            return Some("Another change");
        }
        let job = all.iter().find(|j| j.repo.id == repo && j.is_before_quick(number) && j.is_running());
        let job = job.map(|j| {
            if j.is_quick() {
                "A pin"
            } else if j.kind.name == "maintenance" {
                "Maintenance"
            } else {
                "A delete"
            }
        });
        job.or_else(|| self.tickets().iter().any(|(n, r)| *n < number && r == repo).then_some("Another change"))
    }

    /// Whether a job has its turn now, which it then keeps. Until then it says what it waits for, and its place in line.
    fn has_its_turn(&self, app: &App, job: &Job) -> bool {
        if job.has_turn() {
            return true;
        }
        let is_backed_up = job.needs_repo_alone() && app.engine.is_backing_up(&job.repo.id);
        let waits = {
            let all = self.all();
            let before: Vec<&Arc<Job>> = all.iter().filter(|j| j.id != job.id && j.repo.id == job.repo.id && j.is_before(job) && j.is_running()).collect();
            let has_ticket_before = || job.excludes_quick() && self.tickets().iter().any(|(n, r)| *r == job.repo.id && (!job.is_quick() || *n < job.number()));
            // An index run reads what is there, which a pin doesn't disturb
            let is_indexed = || !job.is_quick() && job.excludes_quick() && app.passes.is_running(&job.repo.id);
            let what = before.first().map(|j| j.kind.waited_for(job.kind.is_delete()));
            let what = what.or_else(|| has_ticket_before().then_some("the new description")).or_else(|| is_indexed().then_some("indexing"));
            let what = what.or_else(|| is_backed_up.then_some("the backup"));
            if what.is_none() {
                job.has_turn.store(true, Ordering::Release);
            }
            what.map(|what| (what, before.iter().filter(|j| !j.has_turn()).count() + 1))
        };
        let mut now = job.now();
        (now.progress, now.in_line) = waits.map_or_else(Default::default, |(what, place)| (format!("Waiting for {what} to finish"), Some(place)));
        now.in_line.is_none()
    }

    /// What keeps an index run of a repository from beginning by itself, in words. A delete is followed by a run anyway.
    pub fn holds_index(&self, repo: &str) -> Option<&'static str> {
        let all = self.all();
        let has = |is_one: fn(&Job) -> bool| all.iter().any(|j| j.repo.id == repo && is_one(j) && j.is_running());
        if has(|j| j.changes && j.rewrites()) { Some("a delete is still running") } else { has(|j| j.needs_repo_alone() && j.has_turn()).then_some("maintenance is still running") }
    }

    /// Whether KopiaLens's own kopia server has to stay away from a repository for now.
    pub fn keeps_backups_away(&self, repo: &str) -> bool {
        self.alone().contains(repo) || self.all().iter().any(|j| j.repo.id == repo && j.needs_repo_alone() && j.has_turn() && j.is_running())
    }

    /// The logs that are being written now.
    pub fn open_logs(&self) -> Vec<PathBuf> {
        self.all().iter().filter(|j| j.is_running()).map(|j| j.log.clone()).collect()
    }

    fn all(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Job>>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, id: &str) -> Option<Arc<Job>> {
        self.all().iter().find(|j| j.id == id).cloned()
    }

    pub fn add(&self, job: Arc<Job>) {
        self.all().push(job);
    }

    /// The newest first.
    pub fn list(&self) -> Vec<Arc<Job>> {
        self.all().iter().rev().cloned().collect()
    }

    /// Whether a job of this kind runs, on one repository or any.
    pub fn runs(&self, kind: &str, repo: Option<&str>) -> bool {
        self.all().iter().any(|j| j.kind.name == kind && repo.is_none_or(|r| r == j.repo.id) && j.is_running())
    }

    fn history_file(app: &App) -> PathBuf {
        app.own.data.join("jobs_history.jsonl")
    }

    /// Finished jobs from the file, the newest first.
    pub fn past(&self, app: &App, limit: usize) -> Vec<Value> {
        let lines = app.own.vault.all_lines(&Self::history_file(app));
        let mut out: Vec<Value> = lines[lines.len().saturating_sub(limit.max(1))..].iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
        out.sort_by(|a: &Value, b| b["created"].as_f64().unwrap_or(0.0).total_cmp(&a["created"].as_f64().unwrap_or(0.0)));
        out
    }

    fn remember(&self, app: &App, job: &Job) {
        let _turn = self.history.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(check) = check_of(&job.record()) {
            app.saved.put(&check_name(&job.repo.id), &check);
        }
        let file = Self::history_file(app);
        app.own.vault.append(&file, &job.record().to_string());
        // Counting lines means reading the file, so its size decides when that is worth it
        if fs::metadata(&file).is_ok_and(|m| m.len() > HISTORY as u64 * 140) {
            app.own.vault.keep_newest(&file, HISTORY);
        }
        let mut all = self.all();
        let over: Vec<String> = all.iter().filter(|j| !j.is_running()).map(|j| j.id.clone()).collect();
        let gone = over.len().saturating_sub(FINISHED);
        all.retain(|j| !over[..gone].contains(&j.id));
    }

    /// Starts a job. One that changes a repository may have to wait for its turn, which it then does by itself.
    pub fn start(&self, app: &Shared, order: Order, afterwards: Afterwards) -> Result<Arc<Job>, Refused> {
        if order.steps.is_empty() {
            return Err("nothing to run for this job".into());
        }
        let changes = (order.kind.changes || order.also_deletes) && !order.dry;
        let named = if order.dry { HashMap::new() } else { named_snapshots(app, &order) };
        let folder = app.own.data.join("logs").join("jobs");
        let id = random::hex(6);
        let time = TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y%m%d_%H%M%S").to_string();
        let commands: Vec<Vec<String>> = order
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Kopia(c) | Step::Server(_, c) => Some([order.repo.start.as_slice(), c].concat()),
                Step::SavePolicy(_) | Step::Encrypt(_) | Step::Gone => None,
            })
            .collect();
        let job = Arc::new(Job {
            log: folder.join(format!("job_{}_repo{}_{time}_{id}.log", order.kind.name, order.repo.id)),
            id,
            number: AtomicU64::new(0),
            has_turn: AtomicBool::new(false),
            changes,
            kind: order.kind,
            repo: order.repo,
            label: order.label,
            dry: order.dry,
            also_deletes: order.also_deletes,
            detail: order.detail,
            created: kopialens_state::now(),
            steps: AtomicUsize::new(order.steps.len()),
            commands: kopia::as_run(&commands),
            actor: order.actor,
            now: Mutex::default(),
            is_stopping: AtomicBool::new(false),
            is_recorded: AtomicBool::new(false),
            is_settled: AtomicBool::new(false),
            program: Mutex::default(),
        });
        {
            // Looking for another one and adding this one are one step, or two quick starts could both pass
            let mut all = self.all();
            if self.alone().contains(&job.repo.id) {
                return Err("The password of this repository is being changed. Try again in a moment.".into());
            }
            if job.kind.name == "encryption_level"
                && let Some(other) = all.iter().find(|j| j.changes && j.repo.id == job.repo.id && j.is_running())
            {
                return Err(format!("{} is already running.", other.label_of_kind()));
            }
            job.number.store(self.next_number(), Ordering::Relaxed);
            all.push(job.clone());
        }
        if job.takes_turns() {
            // So that the first answer already tells when it has to wait
            self.has_its_turn(app, &job);
        }
        if !job.dry {
            cut_off::note(app, &job);
        }
        if job.changes && job.kind.name != "encryption_level" && !job.repo.demo {
            crate::scheduler::put_off(app, &job.repo.id);
        }
        tracing::info!("JOB START {} repo={} {}", job.kind.name, job.repo.id, job.label);
        // The server's own: whoever starts a job may be the thread of the job before it, which has none
        let (app, started, handle) = (app.clone(), job.clone(), app.handle.clone());
        let begun = std::thread::Builder::new().name("job".into()).spawn(move || {
            // A job that never ends would keep every later one off its repository
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match in_turn(&app, &started, order.steps, &named, &handle) {
                Ok(Some((steps, note))) => {
                    started.steps.store(steps.len(), Ordering::Relaxed);
                    run_all(&app, &started, steps, &note, &handle);
                }
                Ok(None) => started.now().state = State::Stopped,
                Err(why) => {
                    let mut now = started.now();
                    now.errors += 1;
                    (now.state, now.code, now.error) = (State::Failed, Some(1), Some(why));
                }
            }));
            if run.is_err() {
                tracing::error!("job {} broke off because of a fault in KopiaLens", started.id);
                let mut now = started.now();
                now.errors += 1;
                (now.state, now.error) = (State::Failed, Some("A fault in KopiaLens broke this off. The app's log says more.".into()));
            }
            finish(&app, &started, afterwards);
        });
        if let Err(e) = begun {
            let mut now = job.now();
            (now.state, now.error, now.finished) = (State::Failed, Some(e.to_string()), Some(kopialens_state::now()));
        }
        Ok(job)
    }

    /// Asks a job to stop: its kopia is ended, and no further command starts.
    pub fn stop(&self, id: &str) -> Option<Value> {
        let job = self.get(id)?;
        let state = job.state();
        if state != State::Running {
            return Some(json!({"ok": false, "state": state.name()}));
        }
        job.is_stopping.store(true, Ordering::Release);
        let how = match job.program().filter(|p| !p.is_over()) {
            None => "flagged",
            Some(program) if program.stop() => "event",
            Some(_) => "terminated",
        };
        tracing::info!("JOB STOP {id} {} how={how}", job.kind.name);
        Some(json!({"ok": true, "how": how, "state": job.state().name()}))
    }

    /// Asks everything that runs to stop, since the server ends. A snapshot keeps what it has uploaded.
    pub fn stop_all(&self) {
        self.closing.get_or_init(Instant::now);
        let running: Vec<Arc<Job>> = self.all().iter().filter(|j| j.is_running()).cloned().collect();
        for job in running {
            if !job.is_stopping.swap(true, Ordering::AcqRel) {
                if let Some(program) = job.program().filter(|p| !p.is_over()) {
                    program.stop();
                }
                tracing::warn!("JOB SHUTDOWN {} {} repo={} asked to stop", job.id, job.kind.name, job.repo.id);
            }
        }
    }

    /// Waits for what was asked to stop, and ends what goes on regardless, or kopia would run with nobody watching.
    pub fn end_all(&self) {
        const WRITTEN_DOWN: Duration = Duration::from_secs(1);
        const PAUSE: Duration = Duration::from_millis(20);
        self.stop_all();
        let open: Vec<Arc<Job>> = self.all().iter().filter(|j| !j.is_recorded.load(Ordering::Acquire)).cloned().collect();
        let programs: Vec<Running> = open.iter().filter_map(|j| j.program()).collect();
        let until = *self.closing.get_or_init(Instant::now) + FAREWELL;
        while programs.iter().any(|p| !p.is_over()) && Instant::now() < until {
            std::thread::sleep(PAUSE);
        }
        programs.iter().filter(|p| !p.is_over()).for_each(Running::kill);
        let until = Instant::now() + WRITTEN_DOWN;
        while open.iter().any(|j| !j.is_recorded.load(Ordering::Acquire)) && Instant::now() < until {
            std::thread::sleep(PAUSE);
        }
    }

    /// One job with its lines after a place, or what the history knows of it.
    pub fn followed(&self, app: &App, id: &str, after: usize) -> Option<Value> {
        self.get(id).map(|j| j.followed(app, after)).or_else(|| self.remembered(app, id, after))
    }

    fn remembered(&self, app: &App, id: &str, after: usize) -> Option<Value> {
        let mut record = self.past(app, HISTORY).into_iter().find(|r| r["job_id"] == id)?;
        let path = log_of(app, record["log_path"].as_str().unwrap_or_default(), "jobs");
        let lines = path.as_deref().map(|p| app.own.vault.all_lines(p)).unwrap_or_default();
        let is_timed = |l: &str| TIMED.is_match(l);
        let lines: Vec<String> = lines[lines.len().saturating_sub(TAIL)..].iter().map(|l| if is_timed(l) { l.clone() } else { format!("--:--:-- {l}") }).collect();
        for (name, value) in [
            ("log_path", json!(path.as_deref().map(|p| app.shown_path(p)).unwrap_or_default())),
            ("results", json!([])),
            ("held", json!(false)),
            ("freed", Value::Null),
            ("target", Value::Null),
            ("commands_text", json!("")),
            ("from_history", json!(true)),
            ("line_count", json!(lines.len())),
            ("cursor", json!(lines.len())),
            ("skipped", json!(0)),
            ("lines", json!(lines.get(after..).unwrap_or_default())),
        ] {
            record[name] = value;
        }
        Some(record)
    }
}

/// A log a record names. In a data folder that was moved, the file of that name is taken from here.
pub fn log_of(app: &App, path: &str, folder: &str) -> Option<PathBuf> {
    let path = Some(path).filter(|p| !p.is_empty()).map(PathBuf::from)?;
    if path.is_file() {
        return Some(path);
    }
    let name = path.to_str()?.rsplit(['\\', '/']).next()?.to_owned();
    Some(app.own.data.join("logs").join(folder).join(name))
}

/// kopia's own logs beside the log of a job, in the order they were written.
pub fn kopia_logs(log: &Path) -> Vec<PathBuf> {
    let Some(start) = log.file_stem().and_then(|s| s.to_str()).map(|s| format!("{s}-kopia-")) else { return vec![] };
    let names = fs::read_dir(log.parent().unwrap_or(Path::new("."))).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    let mut found: Vec<(Vec<u64>, String)> = names
        .filter_map(|n| {
            let numbers = n.strip_prefix(&start)?.strip_suffix(".log")?.split('.').map(|n| n.parse().unwrap_or(u64::MAX)).collect();
            Some((numbers, n))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, n)| log.with_file_name(n)).collect()
}

// ---- waiting for its turn

/// The snapshots a kopia command changes or deletes, by their ids.
fn snapshot_ids(args: &[String]) -> Vec<&String> {
    let Some(at) = args.windows(2).position(|w| w[0] == "snapshot" && matches!(&*w[1], "delete" | "pin")) else {
        return args.windows(2).filter(|w| w[0] == "--manifest-id").map(|w| &w[1]).collect();
    };
    // The name of a pin can look like an id
    let is_name = |before: &String| matches!(before.as_str(), "--add" | "--remove");
    args[at + 1..].windows(2).filter(|w| !is_name(&w[0]) && w[1].bytes().all(|b| b.is_ascii_alphanumeric())).map(|w| &w[1]).collect()
}

fn all_snapshot_ids(steps: &[Step]) -> HashSet<String> {
    steps.iter().filter_map(|s| if let Step::Kopia(args) = s { Some(snapshot_ids(args)) } else { None }).flatten().cloned().collect()
}

/// The snapshots a job names, as far as the lists read so far know them.
fn named_snapshots(app: &App, order: &Order) -> HashMap<String, Moment> {
    let ids = all_snapshot_ids(&order.steps);
    if ids.is_empty() { HashMap::new() } else { app.listings.moments(&order.repo.id, &ids) }
}

/// The same for ids that only the index still knows.
fn indexed_snapshots(app: &App, repo: &str, ids: HashSet<String>, handle: &tokio::runtime::Handle) -> HashMap<String, Moment> {
    let find = move |index: &kopialens_index::index::Index, _: &AtomicBool| {
        let all = index.sources.iter().enumerate().flat_map(|(i, s)| index.snapshots.of(i).map(move |at| (s, at)));
        let its = all.filter(|(_, at)| ids.contains(&index.snapshots.id[*at]));
        Ok(its.map(|(s, at)| (index.snapshots.id[at].clone(), Moment { source: s.key.clone(), started: index.snapshots.start[at], end: None })).collect())
    };
    handle.block_on(app.ask(repo, find)).unwrap_or_default()
}

/// Waits until a job may begin. Its steps, with a line about what changed since the preview; `None` when it was stopped
/// first.
fn in_turn(app: &Shared, job: &Arc<Job>, steps: Vec<Step>, named: &HashMap<String, Moment>, handle: &tokio::runtime::Handle) -> Result<Option<(Vec<Step>, String)>, String> {
    let mut has_waited = false;
    if job.takes_turns() {
        while !app.jobs.has_its_turn(app, job) {
            has_waited = true;
            if job.is_stopping() {
                let mut now = job.now();
                (now.progress, now.in_line) = Default::default();
                break;
            }
            std::thread::sleep(TURN);
        }
    }
    if job.is_stopping() {
        return Ok(None);
    }
    if job.needs_repo_alone() {
        app.engine.stand_aside(&job.repo.id);
    }
    if has_waited {
        // What was allowed when it was confirmed may not be any more
        let need = needed("POST", "/api/jobs/start", &json!({"kind": job.kind.name, "params": {"then": job.also_deletes}}));
        if app.repo(&job.repo.id).is_err() {
            return Err("Nothing was changed: the repository was removed while this waited.".into());
        }
        let mode = app.mode(Some(&job.repo.id));
        if need.is_some_and(|need| mode < need) {
            return Err(format!("Nothing was changed: this repository's permissions are \"{}\" now.", mode.label()));
        }
    }
    if (job.changes || job.rewrites()) && !job.repo.demo { with_new_ids(app, job, steps, named, handle).map(Some) } else { Ok(Some((steps, String::new()))) }
}

/// The id each snapshot has now, by the one it had.
type NewIds = HashMap<String, Option<String>>;

/// The ids snapshots have now, by the ones they had; `None` for those that aren't there any more. kopia is asked for its
/// list, which comes with them.
fn ids_now(app: &App, repo: &Repo, wanted: HashSet<String>, named: &HashMap<String, Moment>, handle: &tokio::runtime::Handle) -> Result<(NewIds, Arc<Listing>), Refusal> {
    let listing = app.listings.read(&app.kopia, repo)?;
    let known: HashSet<&str> = listing.sources.iter().flat_map(|(_, all)| all).map(|s| s.id.as_str()).collect();
    let lost: HashSet<String> = wanted.iter().filter(|id| !known.contains(id.as_str()) && !named.contains_key(*id)).cloned().collect();
    let indexed = if lost.is_empty() { HashMap::new() } else { indexed_snapshots(app, &repo.id, lost, handle) };
    let of_moment = |m: &Moment| {
        let all = listing.get(&m.source).unwrap_or_default().iter().filter(|s| s.started == Some(m.started) && m.end.as_ref().is_none_or(|end| *end == s.end));
        if let [one] = all.collect::<Vec<_>>()[..] { Some(one.id.clone()) } else { None }
    };
    let now = wanted.into_iter().map(|id| {
        let new = if known.contains(id.as_str()) { Some(id.clone()) } else { named.get(&id).or_else(|| indexed.get(&id)).and_then(of_moment) };
        (id, new)
    });
    Ok((now.collect(), listing.clone()))
}

/// The id a snapshot has now, if it is still there. A page can show a list from before a delete.
pub fn id_now(app: &App, repo: &Repo, id: &str, handle: &tokio::runtime::Handle) -> Result<Option<String>, Refusal> {
    let wanted = HashSet::from([id.to_owned()]);
    let named = app.listings.moments(&repo.id, &wanted);
    Ok(ids_now(app, repo, wanted, &named, handle)?.0.remove(id).flatten())
}

/// Whether kopia's id of an object is a folder's.
fn is_folder(object: &str) -> bool {
    object.trim_start_matches('I').starts_with('k')
}

/// The names on the way from a source's folder to a path in it, and whether they are compared in either case.
fn names_below<'a>(source: &str, path: &'a str) -> Option<(Vec<&'a str>, bool)> {
    let root = source.split_once(':')?.1;
    let is_windows = !root.starts_with('/');
    let start = path.get(..root.len())?;
    let rest = &path[root.len()..];
    let is_below = if is_windows { start.to_lowercase() == root.to_lowercase() } else { start == root };
    is_below.then(|| (rest.split(if is_windows { '\\' } else { '/' }).filter(|n| !n.is_empty()).collect(), is_windows))
}

/// The same steps with the ids the snapshots have now. The ones that are gone are left out, and a command never runs
/// without any: kopia would take the files out of every snapshot.
fn with_new_ids(app: &App, job: &Job, steps: Vec<Step>, named: &HashMap<String, Moment>, handle: &tokio::runtime::Handle) -> Result<(Vec<Step>, String), String> {
    let wanted = all_snapshot_ids(&steps);
    if wanted.is_empty() {
        return Ok((steps, String::new()));
    }
    let failed = |e: Refusal| format!("Nothing was changed: kopia couldn't read the snapshots again. {}", e.sentence());
    let (mut now, listing) = ids_now(app, &job.repo, wanted, named, handle).map_err(failed)?;
    let known: HashMap<&str, (&str, &Snapshot)> = listing.sources.iter().flat_map(|(source, all)| all.iter().map(move |s| (s.id.as_str(), (source.as_str(), s)))).collect();
    // These were picked because a newer copy stands beside each. That one is never what was meant.
    let has_newer_beside = job.detail["beside_newer"] == true;
    if has_newer_beside {
        now.iter_mut().filter(|(id, new)| new.as_ref().is_some_and(|n| n != *id)).for_each(|(_, new)| *new = None);
    }
    // One id kopia doesn't know would keep it from changing any of the others
    let gone = now.values().filter(|n| n.is_none()).count();
    let last = if has_newer_beside { last_ones(app, &job.repo.id, &listing, &now.values().flatten().cloned().collect()) } else { vec![] };
    let kept = last.len();
    now.extend(last.into_iter().map(|id| (id, None)));
    if !job.changes && gone == now.len() {
        return Err(format!("Nothing was changed: the {} there any more.", if gone == 1 { "snapshot isn't" } else { "snapshots aren't" }));
    }
    {
        let mut now = job.now();
        (now.already_gone, now.kept_last) = (gone, kept);
    }
    let mut out = vec![];
    for step in steps {
        match step {
            Step::Kopia(args) if !snapshot_ids(&args).is_empty() => out.extend(renewed(app, job, args, &now, &known).map_err(failed)?),
            other => out.push(other),
        }
    }
    let renamed = now.iter().filter(|(id, new)| new.as_ref().is_some_and(|n| n != *id)).count();
    let notes = [
        (renamed, "got a new id since the preview"),
        (gone, if gone == 1 { "was already gone" } else { "were already gone" }),
        (kept, if kept == 1 { "was kept: no newer copy of it is left" } else { "were kept: no newer copies of them are left" }),
    ];
    let notes = notes.iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{} {what}.", crate::starting::counted(*n, "snapshot")));
    Ok((out, notes.collect::<Vec<_>>().join(" ")))
}

/// One command with the ids of now. A folder has another content once a file in it is gone, so it is looked up again in
/// the snapshots that changed, and then there can be several commands.
fn renewed(app: &App, job: &Job, args: Vec<String>, now: &NewIds, known: &HashMap<&str, (&str, &Snapshot)>) -> Result<Vec<Step>, Refusal> {
    let ids: Vec<(String, String)> = snapshot_ids(&args).into_iter().filter_map(|id| Some((id.clone(), now.get(id)?.clone()?))).collect();
    if ids.is_empty() {
        return Ok(vec![Step::Gone]);
    }
    let Some(at) = args.iter().position(|a| a == "--object-id") else {
        let is_id: HashSet<&String> = snapshot_ids(&args).into_iter().collect();
        let first = args.iter().position(|a| is_id.contains(a)).unwrap_or(args.len());
        let rest = args.iter().skip(first).filter(|a| !is_id.contains(a)).cloned();
        return Ok(vec![Step::Kopia(args[..first].iter().cloned().chain(ids.into_iter().map(|(_, new)| new)).chain(rest).collect())]);
    };
    let object = &args[at + 1];
    let mut by_object: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (moved, same): (Vec<_>, Vec<_>) = ids.into_iter().partition(|(old, new)| old != new && is_folder(object));
    if !same.is_empty() {
        by_object.insert(object.clone(), same.into_iter().map(|(_, new)| new).collect());
    }
    for (_, new) in moved {
        let place = known.get(new.as_str()).and_then(|(source, s)| Some((names_below(source, job.detail["path"].as_str()?)?, s.root.clone()?)));
        let Some(((names, any_case), root)) = place.filter(|((names, _), _)| !names.is_empty()) else {
            return Err(Refusal::failed("The folder changed since the preview. Preview it again."));
        };
        if let Some(folder) = fresh::folders_at(app, &job.repo.id, &[root], &names, any_case)?.pop().flatten() {
            by_object.entry(folder).or_default().push(new);
        }
    }
    if by_object.is_empty() {
        return Ok(vec![Step::Gone]);
    }
    let end: Vec<String> = args.iter().filter(|a| *a == "--commit").cloned().collect();
    let command = |(object, ids): (String, Vec<String>)| {
        let ids = ids.into_iter().flat_map(|id| ["--manifest-id".to_owned(), id]);
        Step::Kopia(args[..=at].iter().cloned().chain([object]).chain(ids).chain(end.iter().cloned()).collect())
    };
    Ok(by_object.into_iter().map(command).collect())
}

fn run_all(app: &Shared, job: &Arc<Job>, steps: Vec<Step>, note: &str, handle: &tokio::runtime::Handle) {
    job.now().started = Some(kopialens_state::now());
    let mut log = app.own.vault.lines(&job.log).inspect_err(|e| tracing::warn!("the log of job {} couldn't be made: {e}", job.id)).ok();
    let mut write = |text: String| {
        if let Some(log) = &mut log {
            log.line(&text);
        }
    };
    write(format!("=== job {} {} repo={} {} {} command(s) ===", job.id, job.kind.name, job.repo.id, if job.dry { "dry-run" } else { "execute" }, steps.len()));
    if !note.is_empty() {
        job.say(&mut log, note);
    }
    let count = steps.len();
    let mut noted: Option<Instant> = None;
    // Commands that were to remove something, those that found nothing of it, and those that failed
    let (mut removals, mut in_vain, mut failed) = (0, 0, 0);
    for (i, step) in steps.into_iter().enumerate() {
        if job.is_stopping() || job.now().broke_off.is_some() {
            break;
        }
        let begun = match &step {
            Step::Kopia(args) if job.kind.name == "restore" && !job.repo.demo => Begun::now(args),
            _ => None,
        };
        let missing = {
            let mut now = job.now();
            now.restoring = begun.clone();
            now.not_restored.count
        };
        if !job.dry && (begun.is_some() || noted.is_none_or(|at| at.elapsed() > Duration::from_secs(1))) {
            cut_off::note(app, job);
            noted = Some(Instant::now());
        }
        if !matches!(step, Step::SavePolicy(_)) && job.kind.name == "policy_write" && job.now().errors > 0 {
            // Somebody has to decide whether to delete without the rule
            job.now().held = true;
            job.say(&mut log, "A rule was not added. The delete did not run.");
            break;
        }
        if let Some(log) = &mut log {
            log.line(&format!("--- command {}/{count} ---", i + 1));
        }
        let is_removal = matches!(step, Step::Kopia(_) | Step::Gone) && job.changes;
        let before = {
            let mut now = job.now();
            (now.says_unchanged, now.says_changed) = (matches!(step, Step::Gone), false);
            now.took_away.len()
        };
        let (code, complaint) = match step {
            Step::Kopia(args) => run_kopia(app, job, &args, i + 1, &mut log, handle),
            Step::SavePolicy(write) => save_policy(app, job, write, &mut log, handle),
            Step::Encrypt(level) => match crate::encrypting::apply(app, level, &mut |line| job.say(&mut log, line)) {
                Ok(()) => (0, String::new()),
                Err(why) => {
                    job.say(&mut log, &format!("failed: {why}"));
                    (1, why)
                }
            },
            Step::Gone => {
                let has_kept = job.now().kept_last > 0;
                job.say(&mut log, if has_kept { "Nothing is left to remove." } else { "What this names is gone already." });
                (0, String::new())
            }
            Step::Server(what, otherwise) => match on_server(app, job, &what, &mut log) {
                Some(done) => done,
                None => run_kopia(app, job, &otherwise, i + 1, &mut log, handle),
            },
        };
        if let Some(begun) = begun {
            let (is_through, lacks_some) = {
                let mut now = job.now();
                let is_through = code == 0 && !job.is_stopping() && now.broke_off.is_none();
                let lacks = now.not_restored.count - missing;
                if is_through && lacks > 0 {
                    now.lacking.push((i, lacks));
                }
                (is_through, lacks > 0)
            };
            if !is_through || lacks_some {
                job.clear_unfinished(app, &begun, is_through, |line| job.say(&mut log, line));
            }
        }
        let mut now = job.now();
        now.restoring = None;
        now.done = i + 1;
        removals += usize::from(is_removal);
        in_vain += usize::from(is_removal && now.says_unchanged && !now.says_changed);
        if code != 0 {
            // kopia saves what a command did only when all of it went well
            now.took_away.truncate(before);
            failed += usize::from(is_removal);
            now.errors += 1;
            now.code = Some(code);
            now.error = Some(if complaint.is_empty() { format!("exit {code}") } else { format!("exit {code}: {}", complaint.chars().take(280).collect::<String>()) });
            // A recovery goes on from the first restore that failed, so none after it may run
            if job.detail["recovery"].is_string() {
                break;
            }
        }
    }
    let mut now = job.now();
    let why = match &now.broke_off {
        Some(end) => Some(end.sentence()),
        // kopia says all went well, also when nothing did
        None => (now.errors == 0 && now.not_restored.count > 0 && now.not_restored.written == 0).then_some("Nothing could be restored."),
    };
    if let Some(why) = why {
        now.errors = now.errors.max(1);
        now.code = now.code.filter(|c| *c != 0).or(Some(1));
        now.error = Some(why.to_owned());
    }
    if now.errors == 0 {
        now.code = Some(0);
        now.removed_nothing = removals > 0 && in_vain == removals && !job.is_stopping();
    }
    drop(now);
    if job.kind.name == "maintenance" && !job.is_stopping() {
        note_freed(app, job, &mut log);
    }
    let mut now = job.now();
    let has_deleted_nothing = job.kind.is_delete() && failed > 0 && failed == removals;
    now.state = if job.is_stopping() {
        State::Stopped
    } else if has_deleted_nothing {
        let said = now.error.take().unwrap_or_default();
        let reason = said.split_once(": ").map_or(said.as_str(), |(_, reason)| reason.trim_start_matches("ERROR "));
        now.error = Some(format!("Nothing was removed. Kopia says: {reason}"));
        State::Failed
    } else if job.kind.fails_as_a_whole() && now.code != Some(0) {
        State::Failed
    } else {
        State::Done
    };
    if now.state != State::Failed {
        now.errors += now.not_restored.count;
    }
}

/// Puts a job that is over on record, and lets everything else know.
pub fn finish(app: &Shared, job: &Arc<Job>, afterwards: Afterwards) {
    *job.program.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let (state, code, done, errors, started, end) = {
        let mut now = job.now();
        let end = *now.finished.get_or_insert_with(kopialens_state::now);
        (now.state, now.code, now.done, now.errors, now.started, end)
    };
    app.jobs.remember(app, job);
    if job.needs_repo_alone() {
        app.engine.wake();
    }
    let is_unknown = state == State::Interrupted;
    let never_began = state == State::Stopped && started.is_none();
    // Saving a policy writes a line of its own
    if job.kind.name != "policy_write" || job.also_deletes || is_unknown {
        let mut summary = job.detail.clone();
        for (name, value) in [("batches", json!(job.steps())), ("errors", json!(errors)), ("stopped", json!(job.is_stopping()))] {
            summary[name] = value;
        }
        job.now().outcome().for_each(|(name, value)| summary[name] = value);
        if is_unknown || never_began {
            (summary["label"], summary["started"]) = (json!(job.label), json!(started.unwrap_or(job.created)));
        }
        let event = match () {
            () if is_unknown => "interrupted",
            () if never_began => "canceled",
            () if job.dry => "generated",
            () => "executed",
        };
        app.own.audit.write(
            &job.actor,
            Entry {
                event,
                action: job.kind.audit,
                repo: Some(&job.repo.id),
                summary,
                code: (!is_unknown && !never_began).then(|| i64::from(code.unwrap_or(0))),
                seconds: Some(end - started.unwrap_or(end)),
                log_file: job.log.to_str(),
            },
        );
    }
    if !job.dry {
        cut_off::strike(app, &job.id);
    }
    job.is_recorded.store(true, Ordering::Release);
    let line = format!("JOB {} {} repo={} done={done}/{} errors={errors}", state.name(), job.kind.name, job.repo.id, job.steps());
    if errors > 0 || matches!(state, State::Failed | State::Interrupted) {
        tracing::warn!("{line}")
    } else {
        tracing::info!("{line}")
    }
    if !job.repo.demo && app.own.vault.covers_files() {
        let (app, log) = (app.clone(), job.log.clone());
        std::thread::spawn(move || {
            std::thread::sleep(SETTLE);
            kopia_logs(&log).iter().for_each(|f| app.own.vault.seal_lines(f));
        });
    }
    afterwards(app, job);
    job.settle();
}

fn save_policy(app: &Shared, job: &Arc<Job>, write: Write, log: &mut Option<Lines>, handle: &tokio::runtime::Handle) -> (i32, String) {
    let target = write.target.clone();
    let label = if target == "global" { "Global" } else { &target };
    let done = {
        let log = Mutex::new(&mut *log);
        handle.block_on(crate::policies::save(app, &job.repo.id, &write, &job.actor, &|line| job.say(&mut log.lock().unwrap_or_else(PoisonError::into_inner), line)))
    };
    match done {
        Err(e) => {
            let why = e.sentence();
            job.say(log, &format!("Not added to {label}: {why}"));
            job.now().results.push(json!({"target": target, "ok": false, "error": why}));
            (1, why)
        }
        Ok(saved) => {
            let end = |n: usize| {
                let text = saved.output.chars().rev().take(n).collect::<Vec<_>>();
                text.into_iter().rev().collect::<String>()
            };
            job.now().results.push(json!({
                "target": target, "ok": saved.is_ok(), "before": saved.difference["current_rules"], "after": saved.difference["resulting_rules"], "stored": saved.stored,
                "fields": saved.difference["field_changes"], "matches": saved.matches, "backup": saved.copy["name"], "error": if saved.is_ok() { String::new() } else { end(300) },
            }));
            if !saved.is_ok() {
                job.say(log, &format!("kopia exited {}: {}", saved.code, end(300)));
                return (if saved.code == 0 { 1 } else { saved.code }, end(280));
            }
            job.say(log, &if saved.matches { format!("Saved to {label}") } else { format!("Kopia stored a different list for {label} than expected") });
            (0, String::new())
        }
    }
}

/// How far a backup of kopia's server is. The server only counts, so the share and the time left come from its own
/// estimate, which it makes while it works: never quite all of it.
fn share(counters: &Value, seconds: f64) -> (Option<f64>, String) {
    /// Before that the pace says nothing yet.
    const SETTLING: f64 = 5.0;
    let of = |name: &str| counters[name]["value"].as_f64().unwrap_or(0.0);
    let done = if of("Processed Bytes") > 0.0 { of("Processed Bytes") } else { of("Hashed Bytes") + of("Cached Bytes") };
    let all = of("Estimated Bytes");
    if all == 0.0 || done == 0.0 {
        return (None, String::new());
    }
    let share = (done / all).min(1.0);
    let percent = (share * 100.0).floor().min(99.0);
    if seconds <= SETTLING || share >= 1.0 {
        return (Some(percent), format!("{percent}%"));
    }
    let left = (seconds * (1.0 - share) / share) as u64;
    let (hours, minutes, rest) = (left / 3600, left / 60 % 60, left % 60);
    let left = match (hours, minutes) {
        (0, 0) => format!("{rest}s"),
        (0, _) => format!("{minutes}m {rest}s"),
        _ => format!("{hours}h {minutes}m"),
    };
    (Some(percent), format!("{percent}% · {left} left"))
}

/// Has KopiaLens's own kopia server do it, and follows its task to the end. `None`: the server can't, and the command
/// line has to.
fn on_server(app: &Shared, job: &Arc<Job>, what: &OnServer, log: &mut Option<Lines>) -> Option<(i32, String)> {
    /// How long the server may take to begin a folder that isn't waiting for another one.
    const BEGINS: Duration = Duration::from_secs(30);
    let server = app.engine.running_soon(app, &job.repo)?;
    // Whether the source has its turn or waits for it, which the job then says
    let has_turn = |source: &str| -> Result<bool, crate::web::Error> {
        let (is_on, other) = server.turn(source)?;
        let name = other.filter(|_| is_on).map(|o| o.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default().to_owned());
        job.now().progress = name.map(|n| format!("Waiting for {n}")).unwrap_or_default();
        Ok(is_on)
    };
    let begun = || -> Result<Option<String>, crate::web::Error> {
        let id = |t: &Value| t["id"].as_str().map(str::to_owned);
        match what {
            OnServer::Estimate(path) => Ok(id(&server.screens.post("/api/v1/estimate", &json!({"root": path, "maxExamplesPerBucket": 3}))?)),
            OnServer::Snapshot { source, is_first } => {
                let mut before = server.backups_of(source)?;
                if *is_first {
                    // The server starts a new folder that has a schedule by itself, and is done with a small one at once.
                    // Asking as well would make a second one.
                    let asked = Instant::now();
                    while before.is_empty() && !has_turn(source)? {
                        let patience = match server.starts_by_itself(source)? {
                            Some(true) => BEGINS,
                            Some(false) => OWN_START,
                            None => NOTICES,
                        };
                        if asked.elapsed() > patience {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                        before = server.backups_of(source)?;
                    }
                }
                let has_status = |t: &Value, status: &str| t["status"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(status));
                let is_live = |t: &Value| t["endTime"].as_str().is_none() && !has_status(t, "canceling");
                let is_ending = |t: &Value| t["endTime"].as_str().is_none() && has_status(t, "canceling");
                // One that was just stopped still has to end, and the server is free for the next a moment later
                let mut was_ending = false;
                while !job.is_stopping() && !before.iter().any(is_live) && (before.iter().any(is_ending) || was_ending && has_turn(source)?) {
                    was_ending = true;
                    std::thread::sleep(Duration::from_millis(300));
                    before = server.backups_of(source)?;
                }
                // One that failed or was stopped before is no backup yet
                if let Some(live) = before.iter().find(|t| is_live(t) || *is_first && has_status(t, "success")) {
                    return Ok(id(live));
                }
                if !has_turn(source)? {
                    server.trigger(source)?;
                }
                // The server doesn't say which task it made, nor that a folder waits until the ones before it are through
                let mut until = Instant::now() + BEGINS;
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    if let Some(new) = server.backups_of(source)?.iter().find(|t| !before.iter().any(|b| b["id"] == t["id"])) {
                        return Ok(id(new));
                    }
                    let is_waiting = has_turn(source)?;
                    if job.is_stopping() {
                        let (app, server, job, source) = (app.clone(), server.clone(), job.clone(), source.clone());
                        let is_wanted =
                            move || app.jobs.list().iter().any(|j| j.id != job.id && j.repo.id == job.repo.id && j.is_running() && j.detail["path"] == job.detail["path"]);
                        std::thread::spawn(move || server.end_when_it_begins(&source, &before, is_wanted));
                        return Ok(None);
                    }
                    if is_waiting {
                        until = Instant::now() + BEGINS;
                    } else if Instant::now() > until {
                        return Ok(None);
                    }
                }
            }
        }
    };
    let task = match begun() {
        Ok(Some(task)) => task,
        Ok(None) => return Some((1, if job.is_stopping() { "The snapshot was cancelled." } else { "KopiaLens's kopia server didn't start the snapshot." }.into())),
        Err(e) => {
            tracing::warn!("kopia's server couldn't do it: {e} - using the command line");
            return None;
        }
    };
    let (name, is_estimate) = (format!("engine:{}:{}.{task}", job.repo.id, server.tag), matches!(what, OnServer::Estimate(_)));
    if is_estimate {
        // The job is the task; it isn't listed twice
        app.engine.hide(name);
    } else {
        job.now().server_task = Some(name);
    }
    let (began, mut seen, mut is_cancelled) = (std::time::Instant::now(), vec![], false);
    let state = loop {
        if job.is_stopping() && !std::mem::replace(&mut is_cancelled, true) && server.screens.post(&format!("/api/v1/tasks/{task}/cancel"), &json!({})).is_err() {
            return Some((1, "The task was cancelled.".into()));
        }
        let read = || Ok::<_, crate::web::Error>((server.screens.get(&format!("/api/v1/tasks/{task}"))?, server.screens.get(&format!("/api/v1/tasks/{task}/logs"))?));
        let (state, lines) = match read() {
            Ok(both) => both,
            Err(e) => return Some((1, format!("KopiaLens's kopia server stopped answering: {e}"))),
        };
        let counters: Map<String, Value> = state["counters"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, c)| (k.clone(), counter(c["value"].as_u64().unwrap_or(0), c["units"].as_str().unwrap_or_default(), c["level"].as_str().unwrap_or_default())))
            .collect();
        let counters = Value::Object(counters);
        {
            let mut now = job.now();
            if !is_estimate {
                (now.percent, now.progress) = share(&counters, began.elapsed().as_secs_f64());
            }
            now.counters = Some(counters);
        }
        let is_over = state["endTime"].as_str().is_some();
        // An estimate's lines come at once at its end, like the command line's
        if !is_estimate || is_over {
            let lines = lines["logs"].as_array().cloned().unwrap_or_default();
            let (new, has_gap) = crate::engine::new_lines(&seen, &lines);
            if has_gap {
                job.say(log, "… kopia dropped some log lines before KopiaLens could read them");
            }
            for line in new {
                let text = crate::engine::log_line(line);
                job.say(log, text.split_once(' ').map_or(text.as_str(), |(_, rest)| rest));
            }
            seen = lines;
        }
        if is_over {
            break state;
        }
        std::thread::sleep(Duration::from_millis(if is_estimate { 500 } else { 1000 }));
    };
    let is_done = state["status"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("success"));
    if is_estimate && is_done {
        let counters = job.now().counters.clone().unwrap_or_default();
        let of = |name: &str| counters[name]["value"].as_u64().unwrap_or(0);
        let size = |name: &str| playback::bytes(of(name) as f64);
        job.say(log, &format!("Snapshot includes {} file(s), total size {}", of("Files"), size("Bytes")));
        job.say(
            log,
            &if of("Excluded Files") > 0 {
                format!("Snapshot excludes {} file(s), total size {}", of("Excluded Files"), size("Excluded Bytes"))
            } else {
                "Snapshot excludes no files.".into()
            },
        );
        job.say(
            log,
            &if of("Excluded Directories") > 0 { format!("Snapshot excludes {} directories.", of("Excluded Directories")) } else { "Snapshot excludes no directories.".into() },
        );
        if of("Errors") > 0 {
            job.say(log, &format!("Encountered {} error(s).", of("Errors")));
        }
    }
    if !is_estimate {
        let mut now = job.now();
        now.progress.clear();
        if is_done {
            now.percent = Some(100.0);
        }
    }
    let why = state["errorMessage"].as_str().filter(|e| !e.is_empty()).unwrap_or(if is_estimate { "The estimate was cancelled." } else { "The snapshot was cancelled." });
    Some(if is_done { (0, String::new()) } else { (1, why.to_owned()) })
}

/// Free bytes a check without files needs: it keeps the lists of all folders for as long as it runs.
const ROOM_FOR_LISTS: u64 = 10_000_000_000;

/// Runs one command and hands each of its lines to the job. The last complaint becomes the error's text.
fn run_kopia(app: &Shared, job: &Arc<Job>, args: &[String], number: usize, log: &mut Option<Lines>, handle: &tokio::runtime::Handle) -> (i32, String) {
    let mut complaint = String::new();
    let is_verify = job.kind.name == "snapshot_verify" && !job.repo.demo;
    let reads_files = args.iter().filter_map(|a| a.strip_prefix("--verify-files-percent=")?.parse::<f64>().ok()).any(|percent| percent > 0.0);
    // From a cloud storage it would download all lists of folders each time, which can be gigabytes
    let reads_folders = is_verify && !reads_files && storage_file::of(&job.repo) == Storage::Folder;
    let has_room = !reads_folders || crate::host::space(&std::env::temp_dir()).is_none_or(|(_, free)| free > ROOM_FOR_LISTS);
    if is_verify && !reads_files && !(reads_folders && has_room) {
        let why = if has_room { "" } else { " There is too little room in the temporary folder to leave it out." };
        job.say(log, &format!("Quick check: kopia can read from its cache on this computer, so damage in the repository itself can go unnoticed.{why}"));
    }
    let from_storage = match () {
        () if is_verify && reads_files => Some(Uncached::of(&job.repo)),
        () if reads_folders && has_room => Some(Uncached::from_empty(&job.repo)),
        () => None,
    };
    let uncached = match from_storage {
        Some(Ok(uncached)) => {
            job.say(log, "Reading everything from the repository itself, not from kopia's cache.");
            Some(uncached)
        }
        Some(Err(e)) => {
            job.say(log, &format!("Kopia's cache couldn't be left out ({e}). Damage to data that is in it can go unnoticed."));
            None
        }
        None => None,
    };
    // `restore <from> <to>`
    let restore = args.get(1).zip(args.get(2)).filter(|_| job.kind.name == "restore");
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let restore = restore.map(|(from, to)| Restore {
        from,
        to,
        is_archive: crate::restoring::is_archive(to),
        keeps: has("--skip-existing") && has("--no-overwrite-files"),
        stops_at_errors: job.detail["stops_at_errors"] == true,
    });
    let storage = || job.repo.record["storage"]["config"]["path"].as_str().filter(|_| job.repo.record["storage"]["type"] == "filesystem").map(PathBuf::from);
    let mut each = |from: From, line: &str| {
        if from == From::Errors && !line.trim().is_empty() {
            complaint = line.to_owned();
            if let Some(restore) = &restore {
                let end = job.now().not_restored.take(line, restore, storage);
                if let Some(end) = end {
                    job.now().broke_off = Some(end);
                    job.program().inspect(|p| {
                        p.stop();
                    });
                }
            }
        }
        if !line.is_empty() {
            take_line(app, job, from, line, log);
        }
    };
    let code = if job.repo.demo {
        let with_note = app.sample_shows("job_note");
        let args = args.to_vec();
        match handle.block_on(app.ask(&job.repo.id, move |index, _| playback::lines(index, &args, with_note))) {
            Err(e) => return (1, e.sentence()),
            Ok(lines) => {
                let pause = playback::pace(lines.len());
                for (from, line) in lines.iter().take_while(|_| !job.is_stopping()) {
                    each(*from, line);
                    std::thread::sleep(pause);
                }
                Ok(Some(0))
            }
        }
    } else {
        let _watch = job.needs_storage().then(|| {
            let watched = job.clone();
            Watch::begin(app, &job.repo, &job.id, move || {
                let now = watched.now();
                format!("{} {}", now.counters.as_ref().map(Value::to_string).unwrap_or_default(), now.progress)
            })
        });
        let start = uncached.as_ref().map_or(&job.repo.start, |u| &u.start);
        let whole: Vec<String> = [start.as_slice(), args, &flags(job, number)].concat();
        let mut command = run::command(&whole[0], &whole[1..]);
        if let Some(uncached) = &uncached {
            uncached.prepare(&mut command);
        }
        let started = |running: Running| {
            *job.program.lock().unwrap_or_else(PoisonError::into_inner) = Some(running.clone());
            // Whoever stopped the job just before found no program to end
            if job.is_stopping() {
                running.kill();
            }
        };
        run::stream(command, started, each)
    };
    if let Some(last) = job.now().last_progress.take()
        && let Some(log) = log
    {
        log.line(&last);
    }
    match code {
        Ok(code) => (code.unwrap_or(1), complaint),
        Err(e) => (1, format!("kopia could not be started: {e}")),
    }
}

/// What is added to a command only while it runs: kopia's full log beside the job's own, and for a snapshot its
/// result as JSON with a progress line each second, which kopia otherwise prints to a terminal only.
fn flags(job: &Job, number: usize) -> Vec<String> {
    let mut out = vec!["--log-file".to_owned(), job.kopia_log(number), "--file-log-level=info".into()];
    if job.kind.name == "snapshot_create" {
        out.extend(["--json", "--progress", "--progress-update-interval=1s"].map(String::from));
    }
    out
}

#[allow(clippy::unwrap_used)]
static TIMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d\d:\d\d:\d\d ").unwrap());

/// kopia's progress line while it takes a snapshot.
#[allow(clippy::unwrap_used)]
static PROGRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*\S?\s*(\d+) hashing, (\d+) hashed \(([^)]*)\), (\d+) cached \(([^)]*)\), uploaded ([^,(]+?)(?: \((\d+) fatal errors\))?(?: \((\d+) errors ignored\))?(?:, estimated ([^(]+?) \(([\d.]+)%\) (.+?) left)?(?:, estimating\.\.\.)?\s*$",
    )
    .unwrap()
});

/// A size as kopia writes it (`9.2 MB`, `1.5 GiB`) in bytes.
fn bytes(text: &str) -> u64 {
    let text = text.trim();
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let (number, unit) = (text[..end].parse::<f64>().unwrap_or(0.0), text[end..].trim_start());
    let power = unit.chars().next().and_then(|u| "KMGTPE".find(u)).map_or(0, |p| p as i32 + 1);
    let base: f64 = if unit.get(1..2) == Some("i") { 1024.0 } else { 1000.0 };
    (number * base.powi(power)) as u64
}

fn counter(value: u64, unit: &str, level: &str) -> Value {
    json!({"value": value, "units": unit, "level": level})
}

/// Reads a progress line into the job's counters. Whether it was one.
fn progress(job: &Job, line: &str) -> bool {
    let Some(found) = PROGRESS.captures(line) else { return false };
    let text = |i: usize| found.get(i).map_or("", |m| m.as_str());
    let number = |i: usize| text(i).parse::<u64>().unwrap_or(0);
    let (hashed, cached) = (bytes(text(3)), bytes(text(5)));
    let mut counters = json!({
        "Hashing Files": counter(number(1), "", ""), "Hashed Files": counter(number(2), "", ""), "Hashed Bytes": counter(hashed, "bytes", ""),
        "Cached Files": counter(number(4), "", ""), "Cached Bytes": counter(cached, "bytes", ""), "Processed Files": counter(number(2) + number(4), "", ""),
        "Processed Bytes": counter(hashed + cached, "bytes", ""), "Uploaded Bytes": counter(bytes(text(6)), "bytes", ""), "Errors": counter(number(7), "", "error"),
        "Ignored Errors": counter(number(8), "", "warning"),
    });
    let mut now = job.now();
    if found.get(9).is_some() {
        counters["Estimated Bytes"] = counter(bytes(text(9)), "bytes", "");
        now.percent = Some(text(10).parse::<f64>().unwrap_or(0.0).min(100.0));
        now.progress = format!("{}% · {} left", text(10), text(11));
    }
    now.counters = Some(counters);
    now.last_progress = Some(line.trim().to_owned());
    true
}

/// The totals of a saved snapshot, with kopia's statistics of the run, which only its list has.
fn totals(app: &App, job: &Job, manifest: &Value) -> Value {
    let (sum, id) = (&manifest["rootEntry"]["summ"], &manifest["id"]);
    let listed = manifest["source"]["path"].as_str().and_then(|path| app.kopia.read(&job.repo, &["snapshot", "list", path, "--json"]).ok()).filter(|r| r.rc == 0);
    let listed: Vec<Value> = listed.and_then(|r| serde_json::from_str(&r.out).ok()).unwrap_or_default();
    let stats = listed.into_iter().find(|s| s["id"] == *id).map(|s| s["stats"].clone()).filter(|s| s.as_object().is_some_and(|s| !s.is_empty()));
    let of = |from: &Value, name: &str| from[name].as_u64().unwrap_or(0);
    let mut out = json!({"Size": counter(of(sum, "size"), "bytes", ""), "Files": counter(of(sum, "files"), "", ""), "Folders": counter(of(sum, "dirs"), "", "")});
    if let Some(stats) = &stats {
        for (name, field, unit, level) in [
            ("Hashed Files", "nonCachedFiles", "", ""),
            ("Cached Files", "cachedFiles", "", ""),
            ("Excluded Files", "excludedFileCount", "", ""),
            ("Excluded Directories", "excludedDirCount", "", ""),
            ("Excluded Bytes", "excludedTotalSize", "bytes", ""),
            ("Ignored Errors", "ignoredErrorCount", "", "warning"),
        ] {
            out[name] = counter(of(stats, field), unit, level);
        }
    }
    let failed = [of(sum, "numFailed"), stats.as_ref().map_or(0, |s| of(s, "errorCount"))].into_iter().find(|n| *n > 0).unwrap_or(0);
    out["Errors"] = counter(failed, "", "error");
    out
}

fn add_to(summary: &mut Map<String, Value>, name: &str, more: u64) -> u64 {
    let sum = summary.get(name).and_then(Value::as_u64).unwrap_or(0) + more;
    summary.insert(name.into(), json!(sum));
    sum
}

/// Counts what a dry run says it would do.
fn sum_up(job: &Job, line: &str) {
    let summary = &mut job.now().summary;
    match job.kind.name {
        "remove_files" | "prune_versions" => {
            if line.contains("will remove file") {
                add_to(summary, "entries", 1);
            }
            if line.contains("snapshot manifests were not updated") || line.contains("Fixed and committed") {
                summary.insert("final_line".into(), json!(line.trim()));
            }
            // kopia says so once per command
            if let Some(count) = line.split_once("Fixed ").and_then(|(_, rest)| rest.split_once(" snapshots")).and_then(|(n, _)| n.parse().ok()) {
                add_to(summary, "snapshots", count);
            }
        }
        "snapshot_delete" | "source_delete" if line.contains("Would delete") => {
            let n = add_to(summary, "snapshots", 1);
            summary.insert("final_line".into(), json!(format!("Would delete {n} snapshot{}", if n == 1 { "" } else { "s" })));
        }
        _ => {}
    }
}

fn take_line(app: &App, job: &Job, from: From, line: &str, log: &mut Option<Lines>) {
    let mut line = line.to_owned();
    if job.kind.name == "snapshot_create" {
        if from == From::Output
            && line.starts_with('{')
            && let Ok(manifest) = serde_json::from_str::<Value>(&line)
        {
            let mut counters = Map::new();
            if let Some(Value::Object(live)) = &job.now().counters {
                counters.extend(live.iter().filter(|(k, _)| matches!(k.as_str(), "Hashed Bytes" | "Cached Bytes" | "Uploaded Bytes")).map(|(k, v)| (k.clone(), v.clone())));
            }
            if let Value::Object(all) = totals(app, job, &manifest) {
                counters.extend(all);
            }
            let mut now = job.now();
            (now.counters, now.snapshot, now.percent, now.progress) = (Some(Value::Object(counters)), Some(manifest["id"].clone()), Some(100.0), String::new());
            line = format!("Saved snapshot {}", manifest["id"].as_str().unwrap_or_default());
        }
        // One of these comes each second: numbers, not lines
        if from == From::Errors && progress(job, &line) {
            return;
        }
    }
    if job.kind.name == "snapshot_estimate"
        && from == From::Errors
        && let Some(folder) = line.strip_prefix("Analyzing ").and_then(|l| l.strip_suffix("..."))
    {
        let mut now = job.now();
        now.folders += 1;
        let folder = if matches!(folder, "" | ".") { job.detail["path"].as_str().unwrap_or("the folder") } else { folder };
        now.progress = format!("Scanning {folder} · {} folders", crate::deletes::with_commas(now.folders));
        return;
    }
    job.say(log, &line);
    if job.dry {
        sum_up(job, &line);
    } else if job.changes {
        // kopia ends well also when nothing was there to remove
        let mut now = job.now();
        now.says_unchanged |= line.trim() == "No changes.";
        now.says_changed |= line.contains("Fixed and committed ") && !line.contains("committed 0 ");
        now.took_away.extend(crate::returned::in_line(&line));
    }
}

/// How big the repository's folder is after maintenance, when it is on this computer and its size was known before.
fn note_freed(app: &App, job: &Job, log: &mut Option<Lines>) {
    let (Some(path), Some(before)) = (job.detail["measure_path"].as_str(), job.detail["size_before"].as_u64()) else { return };
    // Everything takes a moment to notice what was deleted
    std::thread::sleep(Duration::from_secs(3));
    let Some(after) = app.folder_size(path) else { return };
    job.now().freed = Some(json!({"before": before, "after": after, "freed": before.saturating_sub(after)}));
    let shown = |n: u64| crate::deletes::with_commas(n as usize);
    job.say(log, &format!("Repository folder: {} -> {} bytes", shown(before), shown(after)));
}

fn check_name(repo: &str) -> String {
    format!("check_repo{repo}")
}

/// What a finished check of a whole repository says. `None`: the job is none, or it was stopped.
fn check_of(job: &Value) -> Option<Value> {
    let is_it = job["kind"] == "snapshot_verify" && job["dry"] != true && job["detail"]["sources"] == 0 && matches!(job["state"].as_str(), Some("done" | "failed"));
    is_it.then(
        || json!({"at": job["finished"], "percent": job["detail"]["percent"], "is_good": job["state"] == "done" && job["errors"].as_u64().unwrap_or(0) == 0, "job": job["job_id"]}),
    )
}

/// The last time a whole repository was checked from here. `None`: never, as far as anybody remembers.
pub fn last_check(app: &App, repo: &str) -> Option<Value> {
    if let Some((_, known)) = app.saved.get(&check_name(repo)) {
        return known.is_object().then_some(known);
    }
    // Checks from before this was kept stand in the history only
    let found = app.jobs.past(app, usize::MAX).iter().filter(|j| j["repo"] == repo).find_map(check_of);
    app.saved.put(&check_name(repo), &json!(found));
    found
}

/// Memory and history together, each job once, the newest first.
pub fn merged(app: &App) -> Vec<Value> {
    let live: Vec<Value> = app.jobs.list().iter().map(|j| j.shown(app)).collect();
    let known: HashMap<String, ()> = live.iter().map(|j| (j["job_id"].as_str().unwrap_or_default().to_owned(), ())).collect();
    let mut out: Vec<Value> = live
        .into_iter()
        .chain(app.jobs.past(app, 300).into_iter().filter(|r| !known.contains_key(r["job_id"].as_str().unwrap_or_default())).map(|mut r| {
            r["log_path"] = json!(app.shown_text(r["log_path"].as_str().unwrap_or_default()));
            // Whoever opens the job gets the whole list
            if let Some(few) = r.get_mut("not_restored").and_then(Value::as_object_mut) {
                few.remove("items");
            }
            r
        }))
        .collect();
    out.sort_by(|a, b| b["created"].as_f64().unwrap_or(0.0).total_cmp(&a["created"].as_f64().unwrap_or(0.0)));
    out.truncate(300);
    out
}
