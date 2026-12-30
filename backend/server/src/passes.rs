//! Index runs as the server sees them: one at a time over all repositories, each a process of its own. The server
//! starts it, watches it, can stop it, and takes over one that was left running by the server before.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kopialens_index::store::tidy;
use kopialens_state::audit::Entry;
use kopialens_state::now;
use kopialens_state::schedule::number;
use kopialens_state::settings::truth;
use serde_json::{Map, Value, json};
use sysinfo::{Pid, ProcessesToUpdate, UpdateKind};

use crate::asked::Asked;
use crate::help::apart;
use crate::indexing::{LOCKED, log_file, result_file, stop_file};
use crate::refusal::Refusal;
use crate::reporting;
use crate::repos::Repo;
use crate::run::{self, Running, programs, whole_programs};
use crate::{Answer, App, Shared, index_copies, policies, policy_copies, sent};

/// Seconds between two looks at a run's progress.
const POLL: f64 = 5.0;
/// A gap between two looks that is longer than this means that the computer was asleep.
const ASLEEP: f64 = 60.0;
/// Seconds a run gets to save what it has after it was asked to stop.
const GRACE: f64 = 120.0;
/// Seconds a sample copy's pretended run takes.
const PRETENDED: Duration = Duration::from_secs(6);
/// The steps of a run, in their order.
pub const STEPS: [&str; 2] = ["index", "policies"];
const INTERRUPTED: &str = "Indexing stopped before it finished (KopiaLens was closed or restarted)";

#[derive(Default)]
pub struct Passes {
    /// The run that is on. There is never more than one: two would need twice the memory and get in each other's way.
    now: Mutex<Option<Now>>,
    /// How each repository's last run of this server went.
    past: Mutex<HashMap<String, Past>>,
    /// One writer of the scheduler's file at a time.
    keeping: Mutex<()>,
    pub waiting: crate::scheduler::Waiting,
    /// Repositories no run may begin for right now. An empty name: none at all.
    closed: Mutex<HashSet<String>>,
    pub is_copying: AtomicBool,
    pub bell: Bell,
}

/// Wakes the scheduler before its time.
#[derive(Default)]
pub struct Bell {
    has_rung: Mutex<bool>,
    heard: Condvar,
}

impl Bell {
    pub fn ring(&self) {
        *held(&self.has_rung) = true;
        self.heard.notify_all();
    }

    pub fn wait(&self, longest: Duration) {
        let rung = held(&self.has_rung);
        let (mut rung, _) = self.heard.wait_timeout_while(rung, longest, |r| !*r).unwrap_or_else(PoisonError::into_inner);
        *rung = false;
    }
}

#[derive(Clone)]
struct Now {
    repo: String,
    started: f64,
    step: &'static str,
    is_full: bool,
}

#[derive(Clone)]
struct Past {
    started: f64,
    elapsed: f64,
    error: Option<String>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What starts a run.
#[derive(Clone, Copy)]
pub enum Trigger<'a> {
    /// The schedule, for this slot.
    Nightly(f64),
    /// New backups that were found at this time, while somebody uses KopiaLens.
    New(f64),
    Deletes,
    /// The first run of a new repository.
    First,
    /// A person or a token, by name.
    Somebody(&'a str),
}

impl Trigger<'_> {
    fn name(self) -> &'static str {
        match self {
            Trigger::Nightly(_) => "nightly",
            Trigger::New(_) => "new",
            Trigger::Deletes => "delete",
            Trigger::First => "first",
            Trigger::Somebody(_) => "manual",
        }
    }
}

pub struct KeptOut(Arc<Passes>, String);

impl Drop for KeptOut {
    fn drop(&mut self) {
        held(&self.0.closed).remove(&self.1);
    }
}

impl Passes {
    /// The repository that is being indexed now.
    pub fn running(&self) -> Option<String> {
        held(&self.now).as_ref().map(|n| n.repo.clone())
    }

    pub fn is_running(&self, repo: &str) -> bool {
        held(&self.now).as_ref().is_some_and(|n| n.repo == repo)
    }

    /// Keeps runs of a repository, or of all of them, from beginning for as long as the answer lives. `None`: one is
    /// on, or somebody else keeps them out, of all or, when it is about all, of any.
    pub fn keep_out(self: &Arc<Self>, repo: Option<&str>) -> Option<KeptOut> {
        let now = held(&self.now);
        if now.as_ref().is_some_and(|n| repo.is_none_or(|r| r == n.repo)) {
            return None;
        }
        let mut closed = held(&self.closed);
        if repo.is_none_or(|r| closed.contains(r) || closed.contains("")) && !closed.is_empty() {
            return None;
        }
        let name = repo.unwrap_or_default().to_owned();
        closed.insert(name.clone());
        Some(KeptOut(self.clone(), name))
    }

    fn reserve(&self, repo: &str, started: f64, is_full: bool) -> Result<(), String> {
        let mut slot = held(&self.now);
        if [repo, ""].iter().any(|r| held(&self.closed).contains(*r)) {
            return Err("the encryption is being changed".into());
        }
        match slot.as_ref() {
            Some(n) if n.repo == repo => Err("already indexing".into()),
            Some(n) => Err(format!("repo {} is indexing", n.repo)),
            None => {
                *slot = Some(Now { repo: repo.to_owned(), started, step: STEPS[0], is_full });
                Ok(())
            }
        }
    }

    /// Whether a run of this server ended since then.
    pub fn ended_since(&self, at: f64) -> bool {
        held(&self.past).values().any(|p| p.started + p.elapsed >= at)
    }

    /// When the last run of this server for a repository began.
    pub fn last_start(&self, repo: &str) -> Option<f64> {
        held(&self.past).get(repo).map(|p| p.started)
    }
}

// ---- the scheduler's memory

fn state_file(app: &App) -> PathBuf {
    app.own.data.join("bg_worker_state.json")
}

pub fn kept(app: &App) -> Value {
    app.own.vault.read_json(&state_file(app)).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn change(app: &App, change: impl FnOnce(&mut Value)) {
    let _turn = held(&app.passes.keeping);
    let mut all = kept(app);
    change(&mut all);
    if !app.own.vault.write_json(&state_file(app), &all) {
        tracing::warn!("how the index runs stand couldn't be saved");
    }
}

/// Notes the beginning rather than the success, so that a run that fails isn't started again every minute.
fn note_attempt(app: &App, repo: &str, slot: f64) {
    change(app, |all| {
        let before = &all["attempts"][repo];
        let retries = if before["slot"].as_f64() == Some(slot) { number(&before["retries"]).unwrap_or(0.0) as i64 + 1 } else { 0 };
        all["attempts"][repo] = json!({"slot": slot, "at": now(), "retries": retries, "ok": null});
        all["nightly"][repo] = json!(now());
    });
}

/// Notes how a run ended. Only a success makes an index newer than it was.
fn note_result(app: &Shared, repo: &Repo, ok: bool, reason: Option<&str>) {
    change(app, |all| {
        if !all["attempts"][&repo.id].is_object() {
            all["attempts"][&repo.id] = json!({});
        }
        all["attempts"][&repo.id]["ok"] = json!(ok);
        all["attempts"][&repo.id]["finished"] = json!(now());
        if ok {
            all["success"][&repo.id] = json!(now());
            if let Some(errors) = all["errors"].as_object_mut() {
                errors.shift_remove(&repo.id);
            }
        } else {
            all["errors"][&repo.id] = json!({"at": now(), "reason": reason.unwrap_or("index pass failed").chars().take(500).collect::<String>()});
        }
    });
    if ok && !repo.demo {
        // Once a day, right behind the index
        crate::stats::refresh(app, repo);
    }
    index_copies::tell_pending(app);
}

fn note_stop(app: &App, repo: &str) {
    change(app, |all| {
        if !all["attempts"][repo].is_object() {
            all["attempts"][repo] = json!({});
        }
        all["attempts"][repo]["stopped"] = json!(true);
        all["errors"][repo] = json!({"at": now(), "reason": "Stopped by you. It will not restart on its own."});
    });
}

// ---- starting

/// Starts a run behind the answer. The answer says at once whether it began, and if not, why.
pub fn start(app: &Shared, repo: &str, is_full: bool, trigger: Trigger) -> Value {
    let refused = |why: String| json!({"started": false, "repo": repo, "reason": why});
    let Some(record) = app.repos.list().get(repo).cloned() else { return refused(format!("unknown repo {repo}")) };
    if app.kopia.connection(&record).is_through_server {
        return refused("reached through a kopia server, which cannot be indexed".into());
    }
    if record.demo && !app.is_showcase() {
        return refused("a demo copy is not indexed".into());
    }
    if app.indexes.waiting(repo) == Some(crate::indexes::Waiting::Turn) {
        return refused("the index of the earlier version is being taken over".into());
    }
    let started = now();
    if let Err(why) = app.passes.reserve(repo, started, is_full) {
        return refused(why);
    }
    if let Trigger::Nightly(slot) | Trigger::New(slot) = trigger {
        note_attempt(app, repo, slot);
    }
    let actor = if let Trigger::Somebody(name) = trigger { name.to_owned() } else { String::new() };
    let trigger = trigger.name();
    let app = app.clone();
    std::thread::spawn(move || {
        let number = app.listings.number();
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if record.demo {
                std::thread::sleep(PRETENDED);
                return (json!({"ok": true, "simulated": true}), None);
            }
            // Asked before the run lists them itself: what comes in between is found by the next look
            let seen = crate::scheduler::names_to_follow(&app, &record);
            (launch(&app, &record, is_full, trigger), seen)
        }));
        let (mut summary, seen) = run.unwrap_or_else(|_| (json!({"ok": false, "reason": "a fault in KopiaLens broke this off"}), None));
        if !actor.is_empty() {
            summary["actor"] = json!(actor);
        }
        // After one that failed the same backups stay due. One that somebody stopped waits for new ones.
        if let Some(names) = seen.filter(|_| summary["ok"] == true || summary["stopped"] == true) {
            change(&app, |all| all["followed"][&record.id] = json!(names));
        }
        complete(&app, &record, summary, trigger, is_full, started, Some(number));
    });
    json!({"started": true, "repo": repo, "full": is_full})
}

fn time_limit(app: &App, repo: &str) -> f64 {
    let is_first = !app.indexes.folder(repo).join("manifest.json").is_file();
    let (name, usual) = if is_first { ("index_first_timeout", 86_400.0) } else { ("index_worker_timeout", 14_400.0) };
    number(&app.own.settings.get(name)).unwrap_or(usual)
}

fn launch(app: &Shared, repo: &Repo, is_full: bool, trigger: &str) -> Value {
    let failed = |why: String| json!({"ok": false, "reason": why});
    let vault = &app.own.vault;
    if !vault.is_open() && crate::encrypting::needs_key(app, &repo.id) {
        tracing::error!("repository {} isn't indexed: the index is encrypted and locked", repo.id);
        return json!({"ok": false, "skipped": true, "reason": LOCKED});
    }
    let limit = time_limit(app, &repo.id);
    let _ = fs::remove_file(stop_file(&app.own.data, &repo.id));
    let program = match std::env::current_exe() {
        Ok(p) => p.display().to_string(),
        Err(e) => return failed(format!("launch failed: {e}")),
    };
    let mut args = vec!["--index".to_owned(), repo.id.clone()];
    if is_full {
        args.push("--full".into());
    }
    let mut command = run::command_behind(&program, &args);
    command.env("KOPIALENS_DATA_DIR", &app.own.data).env("KOPIALENS_CONFIG_DIR", &app.own.config).env("KOPIALENS_INDEX_TRIGGER", trigger);
    // A run lives for seconds and needs more memory than anything else here, so what it frees goes back at once
    command.env("MIMALLOC_PURGE_DELAY", "0");
    command.env_remove("KOPIALENS_STAND_IN").stdout(Stdio::piped()).stderr(Stdio::null());
    // The key goes in where no other program can see it
    let key = vault.as_text();
    if key.is_some() {
        command.env("KOPIALENS_KEY_STDIN", "1").stdin(Stdio::piped());
    }
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => return failed(format!("launch failed: {e}")),
    };
    if let (Some(key), Some(mut input)) = (key, child.stdin.take()) {
        let _ = input.write_all(format!("{key}\n").as_bytes());
    }
    let mut out = child.stdout.take();
    let said = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = out.as_mut().map(|o| o.read_to_string(&mut text));
        text
    });
    let (id, child) = (child.id(), Running::of(child));
    let ended = watch(app, &repo.id, limit, Duration::from_millis(100), || child.is_over(), || child.kill());
    let text = said.join().unwrap_or_default();
    let _ = fs::remove_file(result_file(&app.own.data, &repo.id));
    let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
    explained(app, &repo.id, serde_json::from_str(last).ok(), ended, id)
}

/// Why the server itself ended a run.
#[derive(Clone, Copy, PartialEq)]
enum Cause {
    TooLong,
    Stuck,
}

struct Ended {
    /// It was asked to stop because of this.
    asked: Option<Cause>,
    is_killed: bool,
}

/// Turns what a run said, or didn't, into the summary the rest works with.
fn explained(app: &App, repo: &str, said: Option<Value>, ended: Ended, id: u32) -> Value {
    if ended.is_killed {
        tracing::error!("repository {repo}: the index run (process {id}) didn't stop when it was asked to, so it was ended");
        let _ = fs::remove_file(reporting::file(&app.own.data, repo));
        return json!({"ok": false, "reason": if ended.asked == Some(Cause::Stuck) { "stuck - no progress" } else { "timeout" }});
    }
    let log = log_file(&app.own.data, repo).display().to_string();
    let Some(mut summary) = said.filter(Value::is_object) else {
        return json!({"ok": false, "reason": "the index run ended without a word", "log": log});
    };
    if summary["ok"] == true {
        return summary;
    }
    if summary["stopped"] == true
        && let Some(cause) = ended.asked
    {
        // Not somebody's wish, so it is tried again as usual
        summary["stopped"] = json!(false);
        let why = if cause == Cause::Stuck { "no progress for a long time (stuck)" } else { "time limit reached" };
        summary["reason"] = json!(format!("{why} - the next run continues from where it stopped"));
    }
    if !truth(&summary["reason"]) {
        let errors: Vec<String> = summary["errors"].as_object().into_iter().flatten().map(|(step, why)| format!("{step}: {}", why.as_str().unwrap_or_default())).collect();
        summary["reason"] = json!(if errors.is_empty() { "index pass failed".into() } else { errors.join("; ").chars().take(500).collect::<String>() });
    }
    summary["log"] = json!(log);
    summary
}

/// Stays with a run until it is over, which is looked at `every` so often. Time in which the computer slept doesn't count.
fn watch(app: &App, repo: &str, limit: f64, every: Duration, is_over: impl Fn() -> bool, kill: impl Fn()) -> Ended {
    let patience = number(&app.own.settings.get("index_stall_timeout")).unwrap_or(3600.0);
    let (mut worked, mut last) = (0.0, now());
    let mut asked: Option<(f64, Cause)> = None;
    let (mut seen, mut seen_at) = (Value::Null, 0.0);
    let ask = |cause: Cause| {
        tracing::warn!("repository {repo}: the index run {}: asking it to save and stop", if cause == Cause::Stuck { "makes no progress" } else { "reached its time limit" });
        let _ = fs::write(stop_file(&app.own.data, repo), "");
        Some((now(), cause))
    };
    loop {
        let look = Instant::now();
        while look.elapsed().as_secs_f64() < POLL {
            if is_over() {
                let _ = fs::remove_file(stop_file(&app.own.data, repo));
                return Ended { asked: asked.map(|a| a.1), is_killed: false };
            }
            std::thread::sleep(every);
        }
        let gap = now() - last;
        last += gap;
        worked += if gap < ASLEEP { gap } else { POLL };
        match asked {
            Some((at, cause)) if now() - at > GRACE => {
                kill();
                let _ = fs::remove_file(stop_file(&app.own.data, repo));
                return Ended { asked: Some(cause), is_killed: true };
            }
            Some(_) => {}
            None if worked > limit => asked = ask(Cause::TooLong),
            None => {
                // Only the reading tells how far it is, and waiting for a repository has a limit of its own
                let progress = read_progress(app, repo).unwrap_or_default();
                let sync = &progress["sync"];
                let is_reading = progress["phase"] == "tree sync" && sync.is_object() && sync["waiting_since"].is_null();
                let now_at = if is_reading { json!([sync["level"], sync["level_read"], sync["read"], sync["pieces_read"]]) } else { Value::Null };
                if now_at != seen || now_at.is_null() {
                    (seen, seen_at) = (now_at, worked);
                } else if patience > 0.0 && worked - seen_at > patience {
                    asked = ask(Cause::Stuck);
                }
            }
        }
    }
}

// ---- the end of a run

fn step(app: &App, name: &'static str) {
    if let Some(n) = held(&app.passes.now).as_mut() {
        n.step = name;
    }
}

/// `number`: of the list the run has read. `None`: another server had started it.
fn complete(app: &Shared, repo: &Repo, mut summary: Value, trigger: &str, is_full: bool, started: f64, number: Option<u64>) {
    let ok = summary["ok"] == true;
    if ok && !repo.demo {
        step(app, STEPS[1]);
        let begun = Instant::now();
        afterwards(app, repo, number);
        if summary["stages"].is_object() {
            summary["stages"][STEPS[1]] = json!((begun.elapsed().as_secs_f64() * 10.0).round() / 10.0);
        }
    }
    let elapsed = now() - started;
    let reason = summary["reason"].as_str().map(str::to_owned);
    held(&app.passes.past).insert(repo.id.clone(), Past { started, elapsed, error: if ok { None } else { reason.clone() } });
    record(app, repo, &summary, trigger, is_full, elapsed);
    // One that was skipped wasn't an attempt
    if summary["skipped"] != true {
        note_result(app, repo, ok, reason.as_deref());
    }
    *held(&app.passes.now) = None;
    crate::encrypting::catch_up(app, repo);
    let steps: Vec<String> = summary["stages"].as_object().into_iter().flatten().map(|(name, s)| format!("{name} {s}s")).collect();
    let told = [if ok { format!("OK in {elapsed:.0}s") } else { format!("FAILED in {elapsed:.0}s") }, steps.join(", "), reason.unwrap_or_default()];
    let told = told.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" - ");
    if ok {
        tracing::info!("repo={} index pass: {told}", repo.id)
    } else {
        tracing::warn!("repo={} index pass: {told}", repo.id)
    }
    app.passes.bell.ring();
}

/// What belongs to a new index: its policies, a copy of them when they changed, and whether KopiaLens still reads
/// kopia's retention as kopia does. None of it can make the run fail.
fn afterwards(app: &Shared, repo: &Repo, number: Option<u64>) {
    let Ok(repo) = app.repo(&repo.id) else { return };
    if app.indexes.older_are_gone(&repo.id) {
        tidy(&app.indexes.folder(&repo.id));
    }
    if !number.is_some_and(|n| app.listings.take_newer(&app.kopia, &repo, n)) {
        app.forget_listing(&repo.id);
    }
    let (defined, export) = match policies::read_again(app, &repo) {
        Ok(d) => d,
        Err(e) => return tracing::warn!("repository {}: the policies couldn't be read again: {}", repo.id, e.sentence()),
    };
    if let Err(e) = policies::read_new_ignore_files(app, &repo, &defined) {
        tracing::warn!("repository {}: its ignore files weren't read: {}", repo.id, e.sentence());
    }
    if let Err(e) = policy_copies::make_if_changed(app, &repo, &export) {
        tracing::error!("repository {}: the policies couldn't be copied: {}", repo.id, e.sentence());
    }
    match app.listing(&repo.id) {
        Ok(listing) => {
            let checked = crate::retention::compare(&listing, &defined);
            let differ = checked["mismatches"].as_array().map_or(0, Vec::len);
            if differ > 0 {
                tracing::error!("repository {}: for {differ} of {} sources KopiaLens would keep other snapshots than kopia", repo.id, checked["checked"]);
            }
            app.saved.put(&format!("retention_repo{}", repo.id), &checked);
        }
        Err(e) => tracing::warn!("repository {}: retention wasn't compared: {}", repo.id, e.sentence()),
    }
}

/// One line for every run, however it ended.
fn record(app: &App, repo: &Repo, summary: &Value, trigger: &str, is_full: bool, elapsed: f64) {
    let at = now();
    let time = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::from_microsecond((at * 1e6) as i64).unwrap_or_default());
    let mut one = json!({
        "ts": time.strftime("%Y-%m-%dT%H:%M:%S").to_string(), "ts_epoch": at, "repo": repo.id, "trigger": trigger, "full": is_full, "ok": summary["ok"] == true, "reason": summary["reason"],
        "elapsed": (elapsed * 10.0).round() / 10.0,
    });
    for name in ["stages", "errors", "skipped", "unreadable_dirs", "warnings", "by", "actor"] {
        if !summary[name].is_null() {
            one[name] = summary[name].clone();
        }
    }
    if truth(&summary["log"]) {
        one["log"] = summary["log"].clone();
    }
    if !app.own.vault.append(&app.own.data.join("runs").join(format!("repo{}.jsonl", repo.id)), &one.to_string()) {
        tracing::warn!("the record of repository {}'s index run couldn't be written", repo.id);
    }
}

// ---- after a restart

/// A process that is an index run of this program. Never by its number alone: numbers are used again.
fn is_a_run(id: u32) -> bool {
    let id = Pid::from_u32(id);
    let Some(mut system) = programs() else { return false };
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, whole_programs().with_cmd(UpdateKind::Always).with_exe(UpdateKind::Always));
    let Some(process) = system.process(id) else { return false };
    let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_owned()));
    let is_own = process.exe().and_then(|p| p.file_name()).is_none_or(|n| Some(n) == own.as_deref());
    is_own && process.cmd().iter().any(|a| a == "--index")
}

fn end(id: u32) {
    let id = Pid::from_u32(id);
    let Some(mut system) = programs() else { return };
    system.refresh_processes(ProcessesToUpdate::Some(&[id]), false);
    if let Some(p) = system.process(id) {
        p.kill();
    }
}

fn numbered(app: &App, start: &str) -> Vec<(String, PathBuf)> {
    let files = fs::read_dir(&app.own.data).into_iter().flatten().flatten().filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())));
    files.filter_map(|(name, path)| Some((name.strip_prefix(start)?.strip_suffix(".json")?.to_owned(), path))).filter(|(id, _)| app.repos.list().get(id).is_some()).collect()
}

/// Takes over a run the server before had started, and notes what became of those that ended meanwhile.
pub fn resume(app: &Shared) {
    let (mut taken, mut lost) = (vec![], HashMap::new());
    for (id, file) in numbered(app, "index_progress_repo") {
        let info: Value = fs::read(&file).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let process = info["pid"].as_u64().unwrap_or(0) as u32;
        let started = info["started"].as_f64().unwrap_or_else(now);
        if process == 0 || !is_a_run(process) {
            let _ = fs::remove_file(&file);
            lost.insert(id, info);
            continue;
        }
        let Some(repo) = app.repos.list().get(&id).cloned() else { continue };
        let is_full = info["full"] == true;
        if app.passes.reserve(&id, started, is_full).is_err() {
            continue;
        }
        tracing::info!("repository {id}: taking over the index run that is still on (process {process})");
        taken.push(id.clone());
        let app = app.clone();
        std::thread::spawn(move || {
            // Asking for a process that isn't a child goes through all of the computer's
            let ended = watch(&app, &id, time_limit(&app, &id), Duration::from_secs(1), || !is_a_run(process), || end(process));
            let file = result_file(&app.own.data, &id);
            let said = app.own.vault.read_json(&file).filter(|s| s["pid"].as_u64() == Some(u64::from(process)));
            let _ = fs::remove_file(&file);
            let summary = if said.is_none() && !ended.is_killed { json!({"ok": false, "reason": INTERRUPTED}) } else { explained(&app, &id, said, ended, process) };
            complete(&app, &repo, summary, info["trigger"].as_str().unwrap_or("nightly"), is_full, started, None);
        });
    }
    for (id, file) in numbered(app, "index_result_repo") {
        if taken.contains(&id) {
            continue;
        }
        let Some(summary) = app.own.vault.read_json(&file) else {
            // Encrypted, and nobody has given the key yet: it waits for the next start
            if !app.own.vault.is_shut() {
                let _ = fs::remove_file(&file);
            }
            continue;
        };
        let _ = fs::remove_file(&file);
        lost.remove(&id);
        tracing::info!("repository {id}: an index run ended while KopiaLens was closed");
        finished_alone(app, &id, summary);
    }
    for (id, info) in lost {
        let (started, updated) = (info["started"].as_f64().unwrap_or(0.0), info["updated"].as_f64().unwrap_or(0.0));
        let summary = json!({"ok": false, "reason": INTERRUPTED, "elapsed": (updated - started).max(0.0), "trigger": info["trigger"], "full": info["full"]});
        finished_alone(app, &id, summary);
    }
    // An attempt that is still open has nothing behind it unless its run was just taken over
    let open: Vec<String> = kept(app)["attempts"].as_object().into_iter().flatten().filter(|(id, a)| a["ok"].is_null() && !taken.contains(id)).map(|(id, _)| id.clone()).collect();
    for id in open {
        if let Some(repo) = app.repos.list().get(&id).filter(|r| r.kind == "kopia") {
            tracing::warn!("repository {id}: the last index run never came to an end");
            note_result(app, repo, false, Some(INTERRUPTED));
        }
    }
}

/// Notes a run that ended while no server was there.
fn finished_alone(app: &Shared, id: &str, summary: Value) {
    let Some(repo) = app.repos.list().get(id).cloned() else { return };
    let elapsed = summary["elapsed"].as_f64().unwrap_or(0.0);
    let (trigger, is_full) = (summary["trigger"].as_str().unwrap_or("nightly").to_owned(), summary["full"] == true);
    let summary = explained(app, id, Some(summary), Ended { asked: None, is_killed: false }, 0);
    let (ok, reason) = (summary["ok"] == true, summary["reason"].as_str().map(str::to_owned));
    record(app, &repo, &summary, &trigger, is_full, elapsed);
    note_result(app, &repo, ok, reason.as_deref());
}

// ---- how far it is

fn read_progress(app: &App, repo: &str) -> Option<Value> {
    serde_json::from_slice(&fs::read(reporting::file(&app.own.data, repo)).ok()?).ok().filter(Value::is_object)
}

/// How long each step usually takes: the median of the last good runs of the same kind.
fn usual(app: &App, repo: &str, is_full: bool) -> Map<String, Value> {
    const RUNS: usize = 5;
    let lines = app.own.vault.last_lines(&app.own.data.join("runs").join(format!("repo{repo}.jsonl")), 40);
    let runs: Vec<Value> =
        lines.iter().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|r| r["ok"] == true && r["by"] == 2 && r["full"] == is_full).take(RUNS).collect();
    let middle = |step: &str| {
        let mut all: Vec<f64> = runs.iter().filter_map(|r| r["stages"][step].as_f64()).filter(|s| *s > 0.0).collect();
        all.sort_by(f64::total_cmp);
        all.get(all.len() / 2).copied()
    };
    STEPS.iter().filter_map(|s| Some(((*s).to_owned(), json!(middle(s)?)))).collect()
}

/// The share of a whole run that is done, and what is left, from how long runs usually take. Without any to go by
/// there is no share: a bar that guesses is worse than none.
fn share(app: &App, now_on: &Now, progress: &Value) -> Value {
    let (mut usual, mut is_first) = (usual(app, &now_on.repo, now_on.is_full), false);
    if usual.is_empty()
        && let Some(guess) = progress["estimate"]["stage_seconds"].as_object()
    {
        (usual, is_first) = (guess.clone(), true);
    }
    let seconds = |step: &str| usual.get(step).and_then(Value::as_f64);
    let whole: f64 = STEPS.iter().filter_map(|s| seconds(s)).sum();
    let at = STEPS.iter().position(|s| *s == now_on.step).unwrap_or(0);
    let state = |i: usize| {
        if whole == 0.0 || i > at {
            "pending"
        } else if i < at {
            "done"
        } else {
            "current"
        }
    };
    let steps: Vec<Value> = STEPS.iter().enumerate().map(|(i, s)| json!({"name": s, "seconds": seconds(s), "state": state(i)})).collect();
    if whole == 0.0 {
        return json!({"stage": now_on.step, "pct": null, "eta_seconds": null, "estimated": false, "stages": steps});
    }
    let before: f64 = STEPS[..at].iter().filter_map(|s| seconds(s)).sum();
    let mine = seconds(now_on.step).unwrap_or(0.0);
    let spent = (now() - now_on.started - before).max(0.0);
    let done = before + if mine > 0.0 { mine * (spent / mine).min(0.95) } else { 0.0 };
    json!({
        "stage": now_on.step, "pct": (100.0 * (done / whole).min(0.99)) as i64, "eta_seconds": (whole - done).max(0.0) as i64, "estimated": true, "first_estimate": is_first, "stages": steps,
    })
}

/// What the page shows while a repository is being indexed. `None`: it isn't.
pub fn progress(app: &App, repo: &str, listed: usize, is_indexed: bool) -> Option<Value> {
    let on = held(&app.passes.now).clone().filter(|n| n.repo == repo)?;
    let progress = read_progress(app, repo).unwrap_or_default();
    let run = share(app, &on, &progress);
    let total = progress["total"].as_u64().filter(|t| *t > 0).unwrap_or(listed as u64);
    let block = json!({
        "stage": on.step, "pct": run["pct"], "eta_seconds": run["eta_seconds"], "estimated": run["estimated"] == true, "first_estimate": run["first_estimate"] == true, "estimate": progress["estimate"],
        "stages": run["stages"], "phase": progress["phase"], "sync": progress["sync"], "seed": null, "current_source": null, "slow": progress["slow"],
    });
    Some(json!({
        "repo": repo, "snapshots": total, "indexed_snapshots": progress["indexed"].as_u64().unwrap_or(0), "files": null, "building": true, "never_indexed": !is_indexed, "offline": false,
        "offline_reason": null, "offline_since": null, "stage": on.step, "current_source": null, "targets": null, "error": null, "phase": progress["phase"], "sync": progress["sync"], "seed": null,
        "pct": null, "run": run, "log_tail": log_lines(app, repo, 0, 200).0, "queued_repo": next_in_line(app, repo), "progress": block, "steps": STEPS,
    }))
}

/// The repository the schedule takes next, once this one is done.
fn next_in_line(app: &App, repo: &str) -> Option<String> {
    let kept = kept(app);
    let slot = [&kept["attempts"][repo]["slot"], &kept["nightly"][repo]].into_iter().find_map(|t| t.as_f64().filter(|t| *t != 0.0))?;
    let list = app.repos.list();
    let mut after = list.all.iter().filter(|r| r.kind != "backblaze").skip_while(|r| r.id != repo).skip(1);
    after.find(|r| kept["nightly"][&r.id].as_f64().unwrap_or(0.0) < slot).map(|r| r.id.clone())
}

/// For the line under a repository's name: whether it is being indexed, since when, and the last run of this server.
pub fn now_and_last(app: &App, repo: &str) -> (Value, bool) {
    if let Some(on) = held(&app.passes.now).as_ref().filter(|n| n.repo == repo) {
        return (json!({"started": on.started, "elapsed": null, "error": null, "progress": read_progress(app, repo)}), true);
    }
    let past = held(&app.passes.past).get(repo).cloned();
    (past.map_or(Value::Null, |p| json!({"started": p.started, "elapsed": p.elapsed, "error": p.error})), false)
}

fn log_lines(app: &App, repo: &str, after: usize, most: usize) -> (Vec<String>, usize) {
    let lines = app.own.vault.all_lines(&log_file(&app.own.data, repo));
    // Without a place to go on from, or when the file has begun anew since: from the last run on
    let from = if after == 0 || after > lines.len() { lines.iter().rposition(|l| l.starts_with("===== run started")).unwrap_or(0) } else { after };
    let some: Vec<String> = lines[from..].iter().take(most.max(1)).cloned().collect();
    let end = from + some.len();
    (some, end)
}

// ---- the routes

/// While another server runs the indexing, only it can start, stop, and tell.
fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

/// Only kopia's repositories are indexed this way.
pub fn needs_kopia(app: &App, repo: &str) -> Result<(), Refusal> {
    match app.repos.list().get(repo) {
        None => Err(Refusal::bad(format!("unknown repo '{repo}'"))),
        Some(r) if r.kind != "kopia" => Err(Refusal::bad(format!("repo '{repo}' is not a kopia repo (use /api/backblaze/*)"))),
        Some(_) => Ok(()),
    }
}

pub async fn build(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut q = asked.query();
    let (repo, is_full) = (q.needed("repo"), q.yes("full"));
    q.checked()?;
    needs_kopia(&app, &repo)?;
    let actor = asked.caller().actor;
    let work = move || {
        let begun = start(&app, &repo, is_full, Trigger::Somebody(&actor));
        note_token(&app, &actor, "index-start", &repo, begun["started"] == true);
        begun
    };
    sent(apart(work).await?)
}

/// What a token does to an index run goes into the audit log, like everything else it does. A person's runs stand in the
/// history of the runs.
pub fn note_token(app: &App, actor: &str, action: &str, repo: &str, has_worked: bool) {
    if has_worked && actor.starts_with("token:") {
        app.own.audit.write(actor, Entry { event: "executed", action, repo: Some(repo), ..Entry::default() });
    }
}

/// Asks a run to save what it has and to end, and keeps the schedule from starting it again.
pub async fn stop(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let actor = asked.caller().actor;
    let work = move || {
        if !app.passes.is_running(&repo) {
            return json!({"stopped": false, "reason": "nothing is indexing this repo"});
        }
        let process = read_progress(&app, &repo).and_then(|p| p["pid"].as_u64()).unwrap_or(0) as u32;
        if process == 0 {
            return json!({"stopped": false, "reason": "the worker has already exited"});
        }
        let file = stop_file(&app.own.data, &repo);
        if let Err(e) = fs::write(&file, "") {
            return json!({"stopped": false, "reason": format!("it couldn't be asked to stop: {e}")});
        }
        tracing::info!("repository {repo}: the index run (process {process}) was asked to stop");
        note_stop(&app, &repo);
        crate::scheduler::forget_all(&app);
        note_token(&app, &actor, "index-stop", &repo, true);
        std::thread::spawn(move || {
            let asked = Instant::now();
            while is_a_run(process) {
                if asked.elapsed().as_secs_f64() > GRACE {
                    tracing::warn!("repository {repo}: the index run didn't stop in {GRACE} s and is ended");
                    end(process);
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            let _ = fs::remove_file(&file);
        });
        json!({"stopped": true, "pid": process})
    };
    sent(apart(work).await?)
}

pub async fn log(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, after, most) = (q.needed("repo"), q.whole("after", 0).max(0) as usize, q.whole("limit", 400).max(1) as usize);
    q.checked()?;
    let work = move || {
        let (lines, cursor) = log_lines(&app, &repo, after, most);
        json!({"repo": repo, "lines": lines, "cursor": cursor})
    };
    sent(apart(work).await?)
}
