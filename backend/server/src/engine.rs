//! Backups that KopiaLens runs itself: one `kopia server` for each repository somebody chose KopiaLens for. That server
//! is kopia's own scheduler: planned snapshots, another try after a failure, maintenance. Everything else goes on
//! through the command line, and the server is told to look again after a change.
//!
//! A server runs only while backups aren't paused and no other app runs on the repository. When one appears, KopiaLens
//! stops its own and says so; it never fights. Nothing here runs at all while no repository is chosen.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use kopialens_state::audit::Entry;
use kopialens_state::logs::LogFile;
use kopialens_state::settings::truth;
use kopialens_state::{now, random};
use serde_json::{Value, json};

use crate::coexist::{self, MOVED};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::web::Client;
use crate::{App, Shared, run, silence, web};

const LOOK_EVERY: Duration = Duration::from_secs(20);
const POLL_EVERY: Duration = Duration::from_secs(5);
/// Opening a very large repository can take minutes.
const OPENING: Duration = Duration::from_secs(900);
const GRACE: Duration = Duration::from_secs(15);
/// Somebody who asked an index something this recently is still there.
const IN_USE: Duration = Duration::from_secs(1800);
const LOG_SIZE: u64 = 5_000_000;
/// Alerts kept for the screens.
const ALERTS: usize = 200;
/// Snapshots retention removed that are named with their task, the newest of them.
const REMOVED: usize = 50;
/// Seconds after its time at which a backup counts as overdue.
const OVERDUE: f64 = 900.0;
const DAY: f64 = 86400.0;
/// What stands for the backups a server makes where those that run are watched.
const PLANNED: &str = "server";

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One kopia server that KopiaLens started.
pub struct Server {
    pub repo: Repo,
    child: Mutex<Child>,
    /// Closing it tells kopia to end cleanly.
    stdin: Mutex<Option<ChildStdin>>,
    process: u32,
    /// For what its screens may do, and for what controls it.
    pub screens: Client,
    control: Client,
    is_secure: bool,
    began: Instant,
    /// Names this run: kopia counts its tasks from 1 again after every start.
    pub tag: String,
    connected: Mutex<Option<Instant>>,
    is_stopping: AtomicBool,
    /// Something changed in the repository that it may have read already.
    is_behind: AtomicBool,
    sources: Mutex<Vec<Value>>,
    tasks: Mutex<HashMap<String, Value>>,
    recorded: Mutex<HashSet<String>>,
    /// Sources this run was told to pause.
    paused: Mutex<HashSet<String>>,
    /// kopia's log of each task as it was read last.
    seen: Mutex<HashMap<String, Vec<Value>>>,
    /// Tasks whose log is whole. Reading it again would add everything a second time.
    written: Mutex<HashSet<String>>,
    /// When the snapshots were taken that retention removed during a task.
    removed: Mutex<HashMap<String, Vec<f64>>>,
    log: LogFile,
    last_words: Mutex<String>,
}

impl Server {
    fn is_over(&self) -> bool {
        !matches!(held(&self.child).try_wait(), Ok(None))
    }

    fn note(&self, line: &str) {
        self.log.write(&format!("{} {line}", TimeZone::system().to_datetime(Timestamp::now()).strftime("%Y-%m-%d %H:%M:%S")));
    }

    fn stop(&self, reason: &str) {
        self.is_stopping.store(true, Ordering::Release);
        drop(held(&self.stdin).take());
        let asked = Instant::now();
        while !self.is_over() && asked.elapsed() < GRACE {
            std::thread::sleep(Duration::from_millis(100));
        }
        if !self.is_over() {
            let _ = held(&self.child).kill();
        }
        self.note(&format!("=== KopiaLens stopped its kopia server ({reason}) ==="));
        let is_usual = ["off", "paused", "maintenance", "write_mode", "removed", "KopiaLens is closing"].contains(&reason);
        let line = format!("engine stopped repo={} reason={reason}", self.repo.id);
        if is_usual { tracing::info!("{line}") } else { tracing::warn!("{line}") }
    }

    /// The live view of each source: what it does, when its next snapshot comes, and how far one has got.
    pub fn sources(&self, paused: &HashMap<String, Value>) -> Vec<Value> {
        let progress = |up: &Value| {
            const FIELDS: [&str; 6] = ["hashedBytes", "cachedBytes", "estimatedBytes", "hashedFiles", "cachedFiles", "directory"];
            up.as_object().filter(|u| !u.is_empty()).map(|u| FIELDS.iter().map(|f| ((*f).to_owned(), u.get(*f).cloned().unwrap_or_default())).collect::<serde_json::Map<_, _>>())
        };
        held(&self.sources)
            .iter()
            .map(|s| {
                let key = source_key(&s["source"]);
                json!({
                    "source": key, "status": s["status"].as_str().unwrap_or_default(), "next": s["nextSnapshotTime"], "task": s["currentTask"].as_str().unwrap_or_default(),
                    "paused": paused.get(&key), "progress": progress(&s["upload"]),
                })
            })
            .collect()
    }

    fn task_file(&self, app: &App, task: &str) -> PathBuf {
        logs(app).join(format!("task_repo{}_{}_{task}.log", self.repo.id, self.tag))
    }

    /// Adds what kopia logged for a task since the last look to its file. kopia keeps only the newest 1000 lines, so
    /// they are taken while the task runs.
    fn collect(&self, app: &App, task: &str) -> PathBuf {
        let file = self.task_file(app, task);
        let mut seen = held(&self.seen);
        if held(&self.written).contains(task) {
            return file;
        }
        let Ok(answer) = self.screens.get(&format!("/api/v1/tasks/{task}/logs")) else { return file };
        let lines = answer["logs"].as_array().cloned().unwrap_or_default();
        let (new, has_gap) = new_lines(seen.get(task).map_or(&[], Vec::as_slice), &lines);
        if has_gap {
            app.own.vault.append(&file, "… kopia dropped some log lines before KopiaLens could read them");
        }
        new.iter().for_each(|l| {
            app.own.vault.append(&file, &log_line(l));
        });
        let gone: Vec<f64> = new.iter().filter_map(removed_snapshot).collect();
        if !gone.is_empty() {
            held(&self.removed).entry(task.to_owned()).or_default().extend(gone);
        }
        seen.insert(task.to_owned(), lines);
        file
    }
}

fn logs(app: &App) -> PathBuf {
    app.own.data.join("logs").join("engine")
}

fn source_key(source: &Value) -> String {
    let word = |name: &str| source[name].as_str().unwrap_or_default();
    format!("{}@{}:{}", word("userName"), word("host"), word("path"))
}

/// A source as kopia's server wants it named.
fn source_query(source: &str) -> [(&'static str, String); 3] {
    let (who, path) = source.split_once(':').unwrap_or((source, ""));
    let (user, host) = who.split_once('@').unwrap_or((who, ""));
    [("userName", user.to_owned()), ("host", host.to_owned()), ("path", path.to_owned())]
}

/// The lines that weren't there at the last look, and whether some were dropped in between.
pub fn new_lines<'a>(seen: &[Value], now: &'a [Value]) -> (&'a [Value], bool) {
    let Some(last) = seen.last() else { return (now, false) };
    for j in (0..now.len()).rev() {
        if now[j] == *last && seen.ends_with(&now[..=j]) {
            return (&now[j + 1..], false);
        }
    }
    (now, true)
}

/// The time of a snapshot that retention removes, when a line of kopia's log is about that. It names nothing else.
fn removed_snapshot(line: &Value) -> Option<f64> {
    let nanoseconds: i64 = line["msg"].as_str()?.trim().strip_prefix("deleting ")?.parse().ok()?;
    Some(nanoseconds as f64 / 1e9)
}

/// One of kopia's log lines as text: time, how bad it is, what it says, and after a tab the rest.
pub fn log_line(line: &Value) -> String {
    let Some(fields) = line.as_object() else { return line.as_str().map_or_else(|| line.to_string(), str::to_owned).replace('\n', " ") };
    let time = fields.get("ts").and_then(Value::as_f64).and_then(|t| Timestamp::from_microsecond((t * 1e6) as i64).ok());
    let time = time.map_or_else(|| "--:--:--".into(), |t| TimeZone::system().to_datetime(t).strftime("%H:%M:%S").to_string());
    let level = match fields.get("level") {
        Some(Value::Number(n)) => match n.as_i64() {
            Some(0 | 1) => String::new(),
            Some(2) => "warning ".into(),
            Some(3) => "error ".into(),
            _ => format!("{n} "),
        },
        Some(Value::String(l)) if !l.is_empty() && l != "info" => format!("{l} "),
        _ => String::new(),
    };
    let plain = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    let rest: Vec<String> = fields.iter().filter(|(k, _)| !matches!(k.as_str(), "ts" | "level" | "msg" | "mod")).map(|(k, v)| format!("{k}={}", plain(v))).collect();
    let rest = if rest.is_empty() { String::new() } else { format!("\t{}", rest.join(" ")) };
    format!("{time} {level}{}{rest}", fields.get("msg").map(plain).unwrap_or_default()).replace('\n', " ")
}

/// Seconds since 1970 of a time as kopia writes it.
pub fn seconds(value: &Value) -> Option<f64> {
    crate::stats::moment(value).map(|t| t.as_microsecond() as f64 / 1e6)
}

/// Why a server isn't running, and when it is tried again.
#[derive(Clone, Default)]
struct Failure {
    count: u32,
    next_try: f64,
    error: String,
}

#[derive(Default)]
pub struct Engine {
    servers: Mutex<HashMap<String, Arc<Server>>>,
    failures: Mutex<HashMap<String, Failure>>,
    /// The state each repository was found in last, to notice changes.
    states: Mutex<HashMap<String, &'static str>>,
    /// Repositories another app holds back, and whether KopiaLens ran their backups before it came.
    waited: Mutex<HashMap<String, bool>>,
    /// Goes up with each finished backup, so that screens know when to load again.
    finished: Mutex<HashMap<String, u64>>,
    alerts: Mutex<VecDeque<Value>>,
    alert_count: AtomicU64,
    /// Tasks that belong to a job of KopiaLens, which is listed in their place.
    hidden: Mutex<HashSet<String>>,
    /// HTTPS to its own server didn't work: plain HTTP until the next start.
    is_plain: AtomicBool,
    is_watching: AtomicBool,
    is_closing: AtomicBool,
    bell: (Mutex<bool>, Condvar),
    pruned: Mutex<f64>,
}

impl Engine {
    pub fn process_ids(&self) -> Vec<u32> {
        held(&self.servers).values().filter(|s| !s.is_over()).map(|s| s.process).collect()
    }

    /// The server of a repository, once it has opened it.
    pub fn running(&self, repo: &str) -> Option<Arc<Server>> {
        held(&self.servers).get(repo).filter(|s| held(&s.connected).is_some() && !s.is_over()).cloned()
    }

    /// Has a repository's server read its sources and policies again. One that is still opening the repository does so as
    /// soon as it is there.
    pub fn refresh(&self, repo: &str) {
        let Some(server) = held(&self.servers).get(repo).cloned() else { return };
        server.is_behind.store(true, Ordering::Release);
        if held(&server.connected).is_some() {
            server.catch_up();
        }
    }

    pub fn alerts(&self, after: u64) -> Vec<Value> {
        held(&self.alerts).iter().filter(|a| a["id"].as_u64().is_some_and(|id| id > after)).cloned().collect()
    }

    pub fn last_alert(&self) -> u64 {
        self.alert_count.load(Ordering::Acquire)
    }

    pub fn hide(&self, task: String) {
        held(&self.hidden).insert(task);
    }

    /// Looks at once instead of at the next turn.
    pub fn wake(&self) {
        *held(&self.bell.0) = true;
        self.bell.1.notify_all();
    }

    fn rest(&self, time: Duration) {
        let rung = held(&self.bell.0);
        let (mut rung, _) = self.bell.1.wait_timeout_while(rung, time, |rung| !*rung).unwrap_or_else(PoisonError::into_inner);
        *rung = false;
    }

    /// Ends every server: without KopiaLens there are no planned backups.
    pub fn close(&self) {
        self.is_closing.store(true, Ordering::Release);
        self.wake();
        let servers: Vec<Arc<Server>> = held(&self.servers).drain().map(|(_, s)| s).collect();
        std::thread::scope(|threads| servers.iter().for_each(|s| drop(threads.spawn(|| s.stop("KopiaLens is closing")))));
    }

    /// Whether a repository's server backs something up now, or has folders waiting for that.
    pub fn is_backing_up(&self, repo: &str) -> bool {
        let is_busy = |all: &[Value]| all.iter().any(|s| matches!(s["status"].as_str(), Some("PENDING" | "UPLOADING")));
        self.running(repo).is_some_and(|server| {
            // Its last look says it cheaply; only a "no" has to be true at this moment
            let was_busy = is_busy(&held(&server.sources));
            was_busy || server.control.get("/api/v1/control/sources").map_or(true, |all| all["sources"].as_array().is_some_and(|all| is_busy(all)))
        })
    }

    /// The server of a repository, also one that is only just starting.
    pub fn running_soon(&self, app: &App, repo: &Repo) -> Option<Arc<Server>> {
        const PATIENCE: Duration = Duration::from_secs(30);
        let asked = Instant::now();
        loop {
            let server = self.running(&repo.id);
            if server.is_some() || !wanted(app, repo).0 || asked.elapsed() > PATIENCE {
                return server;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Ends a repository's server while maintenance needs the repository alone. It starts again when that is over, and kopia
    /// then makes up for the backups it missed.
    pub fn stand_aside(&self, repo: &str) {
        let server = held(&self.servers).remove(repo);
        if let Some(server) = server {
            server.stop("maintenance");
        }
        self.wake();
    }

    /// Ends a server so that it starts anew with its changed connection. Whether one ran.
    pub fn restart(&self, repo: &str, reason: &str) -> bool {
        let server = held(&self.servers).remove(repo);
        if let Some(server) = &server {
            server.stop(reason);
            self.wake();
        }
        server.is_some()
    }

    pub fn forgive(&self, repo: &str) {
        held(&self.failures).remove(repo);
    }
}

// ---- pauses, kept in a file

fn state_file(app: &App) -> PathBuf {
    app.own.data.join("engine_state.json")
}

fn kept(app: &App) -> Value {
    app.own.vault.read_json(&state_file(app)).filter(Value::is_object).unwrap_or(json!({}))
}

fn change(app: &App, change: impl FnOnce(&mut Value)) {
    let mut state = kept(app);
    change(&mut state);
    app.own.vault.write_json(&state_file(app), &state);
}

/// A pause as it is now: one whose time is over is none.
fn active(app: &App, pause: &Value) -> Value {
    let until = pause["until"].as_f64().filter(|u| *u != 0.0);
    if !truth(&pause["on"]) || until.is_some_and(|u| u <= app.now()) { json!({"on": false, "until": null}) } else { json!({"on": true, "until": until}) }
}

/// The pause that counts: of all backups, else of one repository.
pub fn pause_of(app: &App, repo: Option<&str>) -> Value {
    let state = kept(app);
    let mut all = active(app, &state["pause"]);
    match repo {
        Some(repo) if all["on"] != true => {
            let mut one = active(app, &state["repos"][repo]);
            one["scope"] = json!("repo");
            one
        }
        _ => {
            all["scope"] = json!("all");
            all
        }
    }
}

fn entry(app: &App, hours: f64) -> Value {
    json!({"on": true, "until": (hours > 0.0).then(|| app.now() + hours * 3600.0), "since": app.now()})
}

fn audit(app: &App, actor: &str, action: &str, repo: Option<&str>, summary: Value) {
    app.own.audit.write(actor, Entry { event: "executed", action, repo: Some(repo.unwrap_or_default()), summary, ..Entry::default() });
}

pub fn set_pause(app: &App, actor: &str, repo: Option<&str>, hours: Option<f64>) -> Value {
    let new = hours.map_or(json!({"on": false}), |h| entry(app, h));
    change(app, |state| match repo {
        None => state["pause"] = new,
        Some(repo) => state["repos"][repo] = new,
    });
    match hours {
        Some(hours) => audit(app, actor, "engine-pause", repo, json!({"hours": hours})),
        None => audit(app, actor, "engine-resume", repo, json!({})),
    }
    app.engine.wake();
    pause_of(app, repo)
}

/// Sources whose planned backups are paused.
pub fn paused_sources(app: &App, repo: &str) -> HashMap<String, Value> {
    let state = kept(app);
    let all = state["sources"][repo].as_object().into_iter().flatten();
    all.filter_map(|(source, pause)| {
        let mut now = active(app, pause);
        now["since"] = pause["since"].clone();
        (now["on"] == true).then(|| (source.clone(), now))
    })
    .collect()
}

/// kopia forgets a source's pause when its server ends, so it is kept here and set again at every look.
pub fn pause_source(app: &App, actor: &str, repo: &str, source: &str, hours: Option<f64>) -> Value {
    let new = hours.map(|h| entry(app, h));
    change(app, |state| match new {
        Some(new) => state["sources"][repo][source] = new,
        None => {
            if let Some(all) = state["sources"][repo].as_object_mut() {
                all.shift_remove(source);
            }
        }
    });
    match hours {
        Some(hours) => audit(app, actor, "engine-pause-source", Some(repo), json!({"source": source, "hours": hours})),
        None => audit(app, actor, "engine-resume-source", Some(repo), json!({"source": source})),
    }
    if let Some(server) = app.engine.running(repo) {
        apply_pauses(app, &server);
    }
    let shown = paused_sources(app, repo).remove(source).filter(|_| hours.is_some());
    shown.unwrap_or(json!({"on": false, "until": null}))
}

/// Makes kopia's server pause exactly the sources that are paused here. kopia works out a source's next backup only
/// when it refreshes, every few hours by itself: without asking for that, a resumed source would have none till then.
fn apply_pauses(app: &App, server: &Server) {
    let wanted = paused_sources(app, &server.repo.id);
    let mut has_changed = false;
    for source in held(&server.sources).iter() {
        let key = source_key(&source["source"]);
        let (is_wanted, was_asked) = (wanted.contains_key(&key), held(&server.paused).contains(&key));
        if is_wanted == was_asked && (is_wanted || source["status"] != "PAUSED") {
            continue;
        }
        let what = if is_wanted { "pause-source" } else { "resume-source" };
        match server.control.post_to(&format!("/api/v1/control/{what}"), &source_query(&key)) {
            Ok(_) if is_wanted => drop(held(&server.paused).insert(key)),
            Ok(_) => drop(held(&server.paused).remove(&key)),
            Err(e) => {
                tracing::debug!("engine folder pause repo={}: {e}", server.repo.id);
                continue;
            }
        }
        has_changed = true;
    }
    if has_changed {
        server.refresh();
    }
}

// ---- alerts

/// Tells the desktop app, the screens, and the webhook, if there is one. An `info` shows only to those who want
/// everything; a `notice` is good news for everybody.
pub fn alert(app: &App, repo: Option<&str>, level: &'static str, title: &str, body: &str) {
    {
        let mut alerts = held(&app.engine.alerts);
        let id = app.engine.alert_count.fetch_add(1, Ordering::AcqRel) + 1;
        alerts.push_back(json!({"id": id, "ts": now(), "repo": repo, "level": level, "title": title, "body": body}));
        if alerts.len() > ALERTS {
            alerts.pop_front();
        }
    }
    let line = format!("alert repo={} {level}: {title} {body}", repo.unwrap_or("-"));
    if matches!(level, "info" | "notice") {
        tracing::info!("{line}")
    } else {
        tracing::warn!("{line}")
    }
    web::tell(app, title, body, level);
}

// ---- starting and ending servers

fn start(app: &Shared, repo: &Repo) -> Result<Arc<Server>, String> {
    if app.programs.find(&app.own.settings).is_none() {
        return Err("kopia was not found".into());
    }
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
    let (screens, control) = (random::hex(24), random::hex(24));
    let certificate = if app.engine.is_plain.load(Ordering::Acquire) {
        None
    } else {
        // Plain HTTP that never leaves this computer still works
        let made = web::certificate(&app.own.data.join("tls"), "engine", &["localhost", "127.0.0.1"]);
        made.inspect_err(|e| tracing::warn!("engine: could not make its HTTPS certificate ({e}) - using plain HTTP")).ok()
    };
    let mut args = repo.start[1..].to_vec();
    args.extend(["server", "start"].map(String::from));
    match &certificate {
        Some((cert, key)) => args.extend([format!("--tls-cert-file={}", cert.display()), format!("--tls-key-file={}", key.display())]),
        None => args.push("--insecure".into()),
    }
    args.extend(
        ["--disable-csrf-token-checks", "--no-grpc", "--async-repo-connect", "--shutdown-on-stdin", "--kopiaui-notifications", "--error-notifications=always"].map(String::from),
    );
    args.push(format!("--address=127.0.0.1:{port}"));
    let mut command = run::command(&repo.start[0], &args);
    command.env("KOPIA_SERVER_PASSWORD", &screens).env("KOPIA_SERVER_CONTROL_PASSWORD", &control).env("KOPIA_CHECK_FOR_UPDATES", "false");
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (stdin, errors, process) = (child.stdin.take(), child.stderr.take(), child.id());
    let address = format!("{}://127.0.0.1:{port}", if certificate.is_some() { "https" } else { "http" });
    let trusted = certificate.as_ref().map(|c| c.0.as_path());
    let _ = fs::create_dir_all(logs(app));
    let server = Arc::new(Server {
        repo: repo.clone(),
        child: Mutex::new(child),
        stdin: Mutex::new(stdin),
        process,
        screens: Client::new(&address, "kopia", &screens, trusted)?,
        control: Client::new(&address, "server-control", &control, trusted)?,
        is_secure: certificate.is_some(),
        began: Instant::now(),
        tag: (now() as u64).to_string(),
        connected: Mutex::default(),
        is_stopping: AtomicBool::new(false),
        is_behind: AtomicBool::new(false),
        sources: Mutex::default(),
        tasks: Mutex::default(),
        recorded: Mutex::default(),
        paused: Mutex::default(),
        seen: Mutex::default(),
        written: Mutex::default(),
        removed: Mutex::default(),
        log: LogFile::new(logs(app).join(format!("engine_repo{}.log", repo.id)), app.own.vault.clone(), LOG_SIZE, 1),
        last_words: Mutex::default(),
    });
    server.note(&format!("=== KopiaLens started its kopia server (pid {process}, port {port}, {}) ===", if server.is_secure { "HTTPS" } else { "HTTP" }));
    tracing::info!("engine started repo={} pid={process} port={port} {}", repo.id, if server.is_secure { "https" } else { "http" });
    if let Some(errors) = errors {
        let (app, server) = (app.clone(), server.clone());
        std::thread::spawn(move || listen(&app, &server, errors));
    }
    let (app, follow) = (app.clone(), server.clone());
    std::thread::spawn(move || {
        while !follow.is_stopping.load(Ordering::Acquire) && poll(&app, &follow) {
            std::thread::sleep(POLL_EVERY);
        }
    });
    Ok(server)
}

/// Reads what the server writes: all of it into its log, and its notifications as alerts.
fn listen(app: &App, server: &Server, from: impl std::io::Read) {
    let (mut from, mut line) = (BufReader::new(from), vec![]);
    while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line).trim_end().to_owned();
        line.clear();
        if text.is_empty() {
            continue;
        }
        if let Some(note) = text.strip_prefix("NOTIFICATION: ").and_then(|n| serde_json::from_str::<Value>(n).ok()) {
            let level = match note["severity"].as_i64().unwrap_or(0) {
                20.. => "error",
                10..20 => "warn",
                _ => "info",
            };
            let title: String = note["subject"].as_str().unwrap_or("Kopia notification").chars().take(200).collect();
            alert(app, Some(&server.repo.id), level, &title, "");
        }
        let long = text.chars().count().saturating_sub(300);
        *held(&server.last_words) = text.chars().skip(long).collect();
        server.note(&text);
    }
}

/// Whether KopiaLens's server should run now, and the word for it when not.
fn wanted(app: &App, repo: &Repo) -> (bool, &'static str) {
    if repo.record["engine"] != "kopialens" || repo.kind != "kopia" || repo.demo {
        return (false, "off");
    }
    if pause_of(app, Some(&repo.id))["on"] == true {
        return (false, "paused");
    }
    if app.jobs.keeps_backups_away(&repo.id) {
        return (false, "maintenance");
    }
    if app.mode(Some(&repo.id)) < kopialens_state::permissions::Mode::NonDestructive {
        return (false, "write_mode");
    }
    if !coexist::view(app, repo).conflict.is_empty() {
        return (false, "blocked");
    }
    if held(&app.engine.failures).get(&repo.id).is_some_and(|f| f.next_try > now()) {
        return (false, "failed");
    }
    (true, "running")
}

/// Whether KopiaLens's server makes a repository's backups, now or once maintenance is done.
pub fn makes_backups(app: &App, repo: &Repo) -> bool {
    matches!(wanted(app, repo), (true, _) | (false, "maintenance"))
}

/// Begins to watch if any repository was chosen, and stops watching when none is left.
pub fn watch(app: &Shared) {
    let has_any = |app: &App| app.repos.list().all.iter().any(|r| r.record["engine"] == "kopialens") || !held(&app.engine.servers).is_empty();
    if app.is_demo || app.stand_in.is_some() || !has_any(app) || app.engine.is_watching.swap(true, Ordering::AcqRel) {
        app.engine.wake();
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        while !app.engine.is_closing.load(Ordering::Acquire) && has_any(&app) {
            reconcile(&app);
            prune_history(&app);
            app.engine.rest(LOOK_EVERY);
        }
        app.engine.is_watching.store(false, Ordering::Release);
    });
}

pub fn called(repo: &Repo) -> String {
    let word = |name: &str| repo.record[name].as_str().filter(|n| !n.is_empty()).map(str::to_owned);
    word("short_name").or_else(|| word("name")).unwrap_or_else(|| format!("Repo {}", repo.id))
}

/// Makes what runs match what should run, and tells about what changed by itself.
fn reconcile(app: &Shared) {
    let list = app.repos.list();
    for repo in &list.all {
        let Ok(repo) = app.repo(&repo.id) else { continue };
        let (is_wanted, state) = wanted(app, &repo);
        let server = held(&app.engine.servers).get(&repo.id).cloned();
        let before = held(&app.engine.states).get(&repo.id).copied();
        let was_ours = matches!(before, Some("running" | "starting" | "maintenance"));
        match state {
            "blocked" => *held(&app.engine.waited).entry(repo.id.clone()).or_default() |= was_ours,
            "off" | "paused" | "write_mode" => drop(held(&app.engine.waited).remove(&repo.id)),
            _ => {}
        }
        if state == "blocked" && was_ours {
            let waits = app.own.settings.text("engine_takeback") == "wait";
            if waits {
                change(app, |s| s["repos"][&repo.id] = json!({"on": true, "until": null, "since": now(), "reason": "other-app"}));
            }
            let body = format!("KopiaLens stopped its own backup schedule there.{}", if waits { " Resume it when you're ready." } else { "" });
            alert(app, Some(&repo.id), "warn", &format!("{} started running backups for {}", coexist::view(app, &repo).other(), called(&repo)), &body);
        }
        let mut is_open = server.as_ref().is_some_and(|s| held(&s.connected).is_some());
        match (is_wanted, server) {
            (true, None) => match start(app, &repo) {
                Ok(server) => {
                    held(&app.engine.servers).insert(repo.id.clone(), server);
                    app.watch.forget();
                    is_open = false;
                }
                Err(e) => {
                    failed(app, &repo, &e);
                    continue;
                }
            },
            (false, Some(server)) => {
                held(&app.engine.servers).remove(&repo.id);
                server.stop(state);
            }
            _ => {}
        }
        held(&app.engine.states).insert(
            repo.id.clone(),
            if !is_wanted {
                state
            } else if is_open {
                "running"
            } else {
                "starting"
            },
        );
    }
    let gone: Vec<Arc<Server>> = {
        let mut servers = held(&app.engine.servers);
        let ids: Vec<String> = servers.keys().filter(|id| list.get(id).is_none()).cloned().collect();
        ids.iter().filter_map(|id| servers.remove(id)).collect()
    };
    gone.iter().for_each(|s| s.stop("removed"));
}

fn failed(app: &App, repo: &Repo, error: &str) {
    let long = error.chars().count().saturating_sub(300);
    let failure = {
        let mut all = held(&app.engine.failures);
        let f = all.entry(repo.id.clone()).or_default();
        f.count += 1;
        f.error = error.chars().skip(long).collect();
        f.next_try = now() + (60.0 * 2f64.powi(f.count as i32 - 1)).min(1800.0);
        f.clone()
    };
    if matches!(failure.count, 1 | 3) || failure.count.is_multiple_of(10) {
        let body: String = failure.error.chars().skip(failure.error.chars().count().saturating_sub(200)).collect();
        alert(app, Some(&repo.id), "error", &format!("Backups for {} stopped", called(repo)), &body);
    }
    tracing::error!("engine repo={} failed ({}): {}", repo.id, failure.count, failure.error);
}

/// A server on HTTPS that never answered: later ones go without.
fn give_up_https(app: &App, server: &Server) {
    if server.is_secure && held(&server.connected).is_none() && !app.engine.is_plain.swap(true, Ordering::AcqRel) {
        tracing::warn!("engine repo={}: kopia server on HTTPS never came up - using plain HTTP until KopiaLens restarts", server.repo.id);
    }
}

/// Takes a server that went wrong out of service.
fn give_up(app: &App, server: &Server, reason: &str, error: &str) -> bool {
    held(&app.engine.servers).remove(&server.repo.id);
    if !server.is_over() {
        server.stop(reason);
    }
    server.is_stopping.store(true, Ordering::Release);
    failed(app, &server.repo, error);
    false
}

/// One look at a server: whether it lives, its sources, and what it finished. `false`: it is over.
fn poll(app: &Shared, server: &Arc<Server>) -> bool {
    const SLOW: &str = "KopiaLens's kopia server didn't open the repository in time";
    if server.is_over() {
        app.silences.over(&server.repo.id, PLANNED);
        if server.is_stopping.load(Ordering::Acquire) {
            return false;
        }
        give_up_https(app, server);
        let words = held(&server.last_words).clone();
        return give_up(app, server, "", if words.is_empty() { "kopia server exited" } else { &words });
    }
    let is_late = server.began.elapsed() > OPENING;
    let status = match server.control.get("/api/v1/control/status") {
        Ok(status) => status,
        Err(e) if server.is_secure && e.is_about_https() => {
            give_up_https(app, server);
            return give_up(app, server, "HTTPS failed", &format!("KopiaLens couldn't talk to its kopia server over HTTPS: {e}"));
        }
        Err(_) if is_late => {
            give_up_https(app, server);
            return give_up(app, server, "did not open the repository", SLOW);
        }
        // Still starting
        Err(_) => return true,
    };
    if status["connected"] != true {
        // kopia goes on trying for ever, also when it only lacks the password
        let words = held(&server.last_words).clone();
        let is_refused = words.to_lowercase().contains("unable to open repository");
        if is_refused || is_late {
            return give_up(app, server, "could not open the repository", if is_refused { &words } else { SLOW });
        }
        return true;
    }
    let open_for = held(&server.connected).get_or_insert_with(Instant::now).elapsed();
    held(&app.engine.states).insert(server.repo.id.clone(), "running");
    let waited = held(&app.engine.waited).remove(&server.repo.id);
    if let Some(ran_before) = waited {
        alert(app, Some(&server.repo.id), "notice", &format!("KopiaLens is running backups for {} {}", called(&server.repo), if ran_before { "again" } else { "now" }), "");
    }
    if open_for > Duration::from_secs(600) {
        app.engine.forgive(&server.repo.id);
    }
    server.catch_up();
    if let Ok(all) = server.control.get("/api/v1/control/sources") {
        *held(&server.sources) = all["sources"].as_array().cloned().unwrap_or_default();
        apply_pauses(app, server);
    }
    let Ok(tasks) = server.screens.get("/api/v1/tasks") else { return true };
    let (mut has_changed, mut has_backed_up) = (false, false);
    let uploads = tasks["tasks"].as_array().into_iter().flatten().filter(|t| t["kind"] == "Snapshot" && t["endTime"].as_str().is_none());
    let counted: String = uploads.map(|t| t["counters"].to_string()).collect();
    if counted.is_empty() {
        app.silences.over(&server.repo.id, PLANNED);
    } else {
        silence::look(app, &server.repo, PLANNED, counted);
    }
    for task in tasks["tasks"].as_array().into_iter().flatten() {
        let id = task["id"].as_str().unwrap_or_default().to_owned();
        held(&server.tasks).insert(id.clone(), task.clone());
        if held(&server.recorded).contains(&id) {
            continue;
        }
        if task["endTime"].as_str().is_none() {
            server.collect(app, &id);
            continue;
        }
        held(&server.recorded).insert(id);
        record(app, server, task);
        has_changed |= task["kind"] != "Repository";
        has_backed_up |= task["kind"] == "Snapshot";
    }
    if has_changed {
        if has_backed_up {
            // With nobody there, the next question asks kopia, once for all the backups until then
            if app.indexes.since_last_question().is_some_and(|t| t < IN_USE) {
                app.refresh_listing(&server.repo);
            } else {
                app.forget_listing(&server.repo.id);
            }
        }
        *held(&app.engine.finished).entry(server.repo.id.clone()).or_default() += 1;
    }
    true
}

// ---- what the servers did

fn history_file(app: &App) -> PathBuf {
    app.own.data.join("engine_tasks.jsonl")
}

/// The server opening its repository: it comes with every start and tells nothing.
fn is_noise(task: &Value) -> bool {
    task["kind"] == "Repository" && task["status"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("success"))
}

/// A server's task as the list of tasks shows it.
pub fn as_task(server: &Server, task: &Value) -> Value {
    let word = |name: &str| task[name].as_str().unwrap_or_default().to_owned();
    let description = word("description");
    let source = if task["kind"] == "Snapshot" { description.rsplit_once(" at ").map_or(description.as_str(), |(s, _)| s).to_owned() } else { String::new() };
    let mut out = json!({
        "id": format!("engine:{}:{}.{}", server.repo.id, server.tag, word("id")), "repo": server.repo.id, "origin": "engine", "kind": word("kind"), "description": description, "source": source,
        "status": word("status").to_lowercase(), "start": seconds(&task["startTime"]), "end": seconds(&task["endTime"]), "error": word("errorMessage"), "progress": word("progressInfo"),
        "counters": if task["counters"].is_object() { task["counters"].clone() } else { json!({}) },
    });
    if let Some(gone) = held(&server.removed).get(task["id"].as_str().unwrap_or_default()) {
        out["removed"] = json!({"count": gone.len(), "taken": gone.iter().rev().take(REMOVED).collect::<Vec<_>>()});
    }
    out
}

fn record(app: &App, server: &Server, task: &Value) {
    if is_noise(task) {
        return;
    }
    if held(&app.engine.hidden).contains(as_task(server, task)["id"].as_str().unwrap_or_default()) {
        return;
    }
    let id = task["id"].as_str().unwrap_or_default();
    let log = server.collect(app, id);
    let mut out = as_task(server, task);
    held(&server.written).insert(id.to_owned());
    held(&server.seen).remove(id);
    out["log_path"] = json!(if log.is_file() { log.display().to_string() } else { String::new() });
    app.own.vault.append(&history_file(app), &out.to_string());
    let error: String = out["error"].as_str().unwrap_or_default().chars().take(200).collect();
    let is_failed = out["status"] == "failed";
    if out["kind"] == "Snapshot" && is_failed {
        let source = out["source"].as_str().unwrap_or_default();
        alert(app, Some(&server.repo.id), "error", &format!("Backup failed: {}", source.split_once(':').map_or(source, |(_, p)| p)), &error);
    }
    if out["kind"] == "Maintenance" {
        if is_failed {
            alert(app, Some(&server.repo.id), "error", &format!("Maintenance failed on {}", called(&server.repo)), &error);
        }
        app.saved.age(&format!("maintenance_repo{}", server.repo.id));
    }
}

pub fn history(app: &App, limit: usize) -> Vec<Value> {
    app.own.vault.last_lines(&history_file(app), limit).iter().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// The same with what only one that runs has.
fn as_live_task(app: &App, server: &Server, task: &Value) -> Value {
    let mut out = as_task(server, task);
    if out["kind"] == "Snapshot"
        && out["status"] == "running"
        && let Some(since) = app.silences.since(&server.repo.id)
    {
        out["storage_silent_since"] = json!(since);
    }
    out
}

/// Tasks of the servers that run now.
pub fn live_tasks(app: &App) -> Vec<Value> {
    let servers: Vec<Arc<Server>> = held(&app.engine.servers).values().cloned().collect();
    let hidden = held(&app.engine.hidden).clone();
    let all = servers.iter().flat_map(|s| held(&s.tasks).values().filter(|t| !is_noise(t)).map(|t| as_live_task(app, s, t)).collect::<Vec<_>>());
    all.filter(|t| !hidden.contains(t["id"].as_str().unwrap_or_default())).collect()
}

/// A task of a server that still runs, with all its log lines so far.
pub fn live_task(app: &App, repo: &str, tag: &str, id: &str) -> Option<(Value, Vec<String>)> {
    let server = app.engine.running(repo).filter(|s| s.tag == tag)?;
    let task = held(&server.tasks).get(id).cloned()?;
    let lines = app.own.vault.all_lines(&server.collect(app, id));
    Some((as_live_task(app, &server, &task), lines))
}

/// Lets go of old tasks and their logs once a day; those that found nothing to do sooner. Where retention removed a
/// snapshot, only the log goes sooner: nothing else tells afterwards which one it was.
pub fn prune_history(app: &App) {
    {
        let mut last = held(&app.engine.pruned);
        if now() - *last < DAY {
            return;
        }
        *last = now();
    }
    let number = |name: &str, usual: f64| app.own.settings.get(name).as_f64().unwrap_or(usual);
    let days = number("task_history_days", 90.0);
    let (cut, routine_cut, routine) = (if days > 0.0 { now() - days * DAY } else { 0.0 }, now() - number("task_routine_hours", 48.0) * 3600.0, number("task_routine_seconds", 1.0));
    let lines = app.own.vault.all_lines(&history_file(app));
    let (mut stay, mut logs_to_go) = (vec![], vec![]);
    for (line, mut task) in lines.into_iter().filter_map(|l| Some((l.clone(), serde_json::from_str::<Value>(&l).ok()?))) {
        let at = task["end"].as_f64().or(task["start"].as_f64()).unwrap_or(0.0);
        let is_done_with = at < routine_cut && crate::starting::is_routine(&task, routine);
        let log = task["log_path"].as_str().filter(|p| !p.is_empty()).map(PathBuf::from);
        if at >= cut && !is_done_with {
            stay.push(line);
        } else if at >= cut && truth(&task["removed"]) {
            task["log_path"] = json!("");
            stay.push(if log.is_some() { task.to_string() } else { line });
            logs_to_go.extend(log);
        } else {
            logs_to_go.push(log.unwrap_or_default());
        }
    }
    if logs_to_go.is_empty() || !app.own.vault.write_lines(&history_file(app), &stay) {
        return;
    }
    let folder = logs(app);
    for path in logs_to_go.iter().filter(|p| p.starts_with(&folder)) {
        let _ = fs::remove_file(path);
    }
}

// ---- what somebody asks a server for

fn unreachable(what: &str, e: &web::Error) -> Refusal {
    Refusal::Said(axum::http::StatusCode::BAD_GATEWAY, format!("Couldn't {what}: {e}"))
}

impl Server {
    pub fn trigger(&self, source: &str) -> Result<(), web::Error> {
        self.control.post_to("/api/v1/control/trigger-snapshot", &source_query(source)).map(drop)
    }

    /// Whether a source is being backed up or waits for its turn, and the one that is backed up meanwhile. The server
    /// takes one folder after another, and asking for one that waits would make a second backup of it.
    pub fn turn(&self, source: &str) -> Result<(bool, Option<String>), web::Error> {
        let all = self.control.get("/api/v1/control/sources")?;
        let all: Vec<(String, &str)> = all["sources"].as_array().into_iter().flatten().map(|s| (source_key(&s["source"]), s["status"].as_str().unwrap_or_default())).collect();
        let is_on = all.iter().any(|(key, status)| key == source && matches!(*status, "PENDING" | "UPLOADING"));
        Ok((is_on, all.into_iter().find(|(key, status)| key != source && *status == "UPLOADING").map(|(key, _)| key)))
    }

    /// Whether the server is about to back up a source by itself, as it does with a new one that has a schedule. `None`: it
    /// doesn't know the source yet.
    pub fn starts_by_itself(&self, source: &str) -> Result<Option<bool>, web::Error> {
        /// Its plan is due by then, and its scheduler only has to come round.
        const SOON: f64 = 10.0;
        let all = self.control.get("/api/v1/control/sources")?;
        let known = all["sources"].as_array().into_iter().flatten().find(|s| source_key(&s["source"]) == source);
        Ok(known.map(|s| seconds(&s["nextSnapshotTime"]).is_some_and(|at| at < kopialens_state::now() + SOON)))
    }

    /// The server's tasks that back up a source, also the finished ones it still knows.
    pub fn backups_of(&self, source: &str) -> Result<Vec<Value>, web::Error> {
        let start = format!("{source} at ");
        let all = self.screens.get("/api/v1/tasks")?;
        let is_its = |t: &&Value| t["kind"] == "Snapshot" && t["description"].as_str().is_some_and(|d| d.starts_with(&start));
        Ok(all["tasks"].as_array().into_iter().flatten().filter(is_its).cloned().collect())
    }

    /// Ends a source's next backup when its turn comes: kopia can't take a folder out of its queue. `is_wanted`: somebody
    /// has asked for it again since.
    pub fn end_when_it_begins(&self, source: &str, known: &[Value], is_wanted: impl Fn() -> bool) {
        while !self.is_over() && !self.is_stopping.load(Ordering::Acquire) && !is_wanted() {
            let Ok(all) = self.backups_of(source) else { return };
            if let Some(id) = all.iter().find(|t| !known.iter().any(|k| k["id"] == t["id"])).and_then(|t| t["id"].as_str()) {
                let _ = self.screens.post(&format!("/api/v1/tasks/{id}/cancel"), &json!({}));
                return;
            }
            if !self.turn(source).is_ok_and(|(is_on, _)| is_on) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub fn describe(&self, snapshot: &str, text: &str) -> Result<(), web::Error> {
        self.screens.post("/api/v1/snapshots/edit", &json!({"snapshots": [snapshot], "description": text})).map(drop)
    }

    /// New speed limits, which count at once, also for a backup that is under way.
    pub fn limit(&self, limits: &Value) -> Result<(), web::Error> {
        self.control.put("/api/v1/control/throttle", limits).map(drop)
    }

    /// The server reads the repository's sources and policies again, after a change on the command line.
    pub fn refresh(&self) {
        if let Err(e) = self.control.post("/api/v1/control/refresh", &json!({})) {
            tracing::debug!("engine refresh repo={}: {e}", self.repo.id);
        }
    }

    fn catch_up(&self) {
        if self.is_behind.swap(false, Ordering::AcqRel) {
            self.refresh();
        }
    }
}

/// Starts a snapshot now. `false`: KopiaLens doesn't run this repository's backups.
pub fn snapshot_now(app: &App, repo: &str, source: &str) -> Result<bool, Refusal> {
    if app.jobs.keeps_backups_away(repo) {
        return Err(Refusal::Said(axum::http::StatusCode::CONFLICT, "Backups of this repository wait until maintenance is done.".into()));
    }
    let Some(server) = app.engine.running(repo) else { return Ok(false) };
    server.trigger(source).map(|()| true).map_err(|e| unreachable("start the snapshot", &e))
}

pub fn cancel_snapshot(app: &App, repo: &str, source: &str) -> Result<bool, Refusal> {
    let Some(server) = app.engine.running(repo) else { return Ok(false) };
    server.control.post_to("/api/v1/control/cancel-snapshot", &source_query(source)).map(|_| true).map_err(|e| unreachable("cancel the snapshot", &e))
}

pub fn cancel_task(app: &App, repo: &str, tag: &str, id: &str) -> Result<bool, Refusal> {
    let Some(server) = app.engine.running(repo).filter(|s| s.tag == tag && held(&s.tasks).contains_key(id)) else { return Ok(false) };
    server.screens.post(&format!("/api/v1/tasks/{id}/cancel"), &json!({})).map(|_| true).map_err(|e| unreachable("stop the task", &e))
}

// ---- who runs the backups

/// KopiaLens runs a repository's backups from now on, or another app does.
///
/// With `moves`, KopiaLens makes a connection of its own out of KopiaUI's and renames that one, so that KopiaUI no
/// longer finds it at its next start. Giving the backups back renames it again. Without, both share the one file, and
/// KopiaUI must not run.
pub fn choose(app: &Shared, actor: &str, repo: &Repo, is_ours: bool, moves: bool, password: &str) -> Result<Value, String> {
    if repo.kind != "kopia" || repo.demo {
        return Err("KopiaLens can't run backups for this repository.".into());
    }
    if !is_ours {
        let moved = coexist::put_aside(repo);
        let mut fields = vec![("engine", Value::Null), ("engine_since", Value::Null)];
        if let Some((before, aside)) = &moved {
            kopialens_state::files::replace(aside, before).map_err(|e| format!("Couldn't put KopiaUI's connection file back: {e}"))?;
            fields.extend([("config_file", json!(before.display().to_string())), ("engine_moved_from", Value::Null)]);
        }
        app.repos.set(&repo.id, fields)?;
        app.engine.forgive(&repo.id);
        audit(app, actor, "engine-choice", Some(&repo.id), json!({"choice": "external", "restored": moved.is_some()}));
        watch(app);
        return Ok(status(app, &app.repo(&repo.id).map_err(|e| e.sentence())?));
    }
    let view = coexist::view(app, repo);
    if moves {
        let Some(theirs) = view.kopiaui_connection.as_ref().filter(|_| view.kopiaui_shares_file) else {
            return Err("This repository doesn't use KopiaUI's connection file.".into());
        };
        if password.trim().is_empty() {
            return Err("Enter the repository password.".into());
        }
        let own = app.own.data.join("configs").join(format!("repo{}.config", repo.id));
        fs::create_dir_all(own.parent().unwrap_or(&own)).map_err(|e| e.to_string())?;
        let args = ["--config-file", &own.display().to_string(), "repository", "connect", "from-config", "--file", &theirs.display().to_string(), "--no-check-for-updates"]
            .map(String::from);
        let before = coexist::read_connection(theirs);
        let mut command = run::command(&repo.start[0], &args);
        command.env("KOPIA_PASSWORD", password).env("KOPIA_CHECK_FOR_UPDATES", "false");
        let said = run::finish(command, Some(Duration::from_secs(300))).map_err(|e| e.to_string())?;
        if said.code != Some(0) {
            if said.err.contains(crate::password::WRONG) {
                return Err("That isn't this repository's password.".into());
            }
            let why = web::last_words(&said.err);
            return Err(if why.is_empty() { "kopia couldn't open the repository with that password.".into() } else { why });
        }
        coexist::carry_over(&before, &own);
        kopialens_state::files::replace(theirs, Path::new(&format!("{}{MOVED}", theirs.display())))
            .map_err(|e| format!("KopiaLens connected, but couldn't rename KopiaUI's file: {e}"))?;
        app.repos.set(&repo.id, vec![("config_file", json!(own.display().to_string())), ("engine_moved_from", json!(theirs.display().to_string()))])?;
    } else if !view.conflict.is_empty() {
        return Err(format!("{} Quit it first, then try again.", view.conflict));
    }
    app.repos.set(&repo.id, vec![("engine", json!("kopialens")), ("engine_since", json!(now()))])?;
    app.engine.forgive(&repo.id);
    audit(app, actor, "engine-choice", Some(&repo.id), json!({"choice": "kopialens", "how": if moves { "move" } else { "share" }}));
    watch(app);
    Ok(status(app, &app.repo(&repo.id).map_err(|e| e.sentence())?))
}

/// Everything the screens need to know about one repository's backups.
pub fn status(app: &App, repo: &Repo) -> Value {
    let mut out = standing(app, repo);
    out["evidence"] = if out["choice"] == "external" { crate::dashboard::evidence(app, repo) } else { json!({}) };
    out
}

/// How a repository's backups stand. Asked for every few seconds, so it starts nothing.
pub fn standing(app: &App, repo: &Repo) -> Value {
    let (is_wanted, mut state) = wanted(app, repo);
    let server = app.engine.running(&repo.id);
    let is_connecting = held(&app.engine.servers).get(&repo.id).is_some_and(|s| held(&s.connected).is_none());
    if is_wanted {
        state = if server.is_some() { "running" } else { "starting" };
    }
    let view = coexist::view(app, repo);
    let paused = paused_sources(app, &repo.id);
    let next = server.iter().flat_map(|s| s.sources(&paused)).filter_map(|s| s["next"].as_str().map(str::to_owned)).min();
    let failure = held(&app.engine.failures).get(&repo.id).cloned().filter(|_| state == "failed");
    // KopiaUI goes on with a connection KopiaLens took from it until it starts anew; then KopiaLens takes over
    let moved = repo.record["engine_moved_from"].as_str().unwrap_or_default();
    let others: Vec<_> = view.running.iter().filter(|r| r.0 != "kopialens").collect();
    let until_restart = state == "blocked" && !moved.is_empty() && !others.is_empty() && others.iter().all(|r| r.2.to_string_lossy().eq_ignore_ascii_case(moved));
    json!({
        "repo": repo.id, "choice": if view.is_chosen { "kopialens" } else { "external" }, "state": state, "engine": view.engine, "conflict": view.conflict, "until_restart": until_restart,
        "pause": pause_of(app, Some(&repo.id)), "next": next, "paused_sources": paused.len(), "done_seq": held(&app.engine.finished).get(&repo.id).copied().unwrap_or(0),
        "evidence": {}, "error": failure.as_ref().map_or("", |f| f.error.as_str()),
        "retry_at": failure.as_ref().map(|f| f.next_try), "connecting": is_connecting, "maintenance": crate::upkeep::now(app, repo, &view),
    })
}

fn path_of(source: &str) -> &str {
    source.split_once(':').map_or(source, |(_, p)| p)
}

/// What is wrong with the backups and the maintenance of a repository KopiaLens runs.
pub fn health(app: &App, repo: &Repo) -> Vec<Value> {
    let mut out = vec![];
    if repo.record["engine"] != "kopialens" {
        return out;
    }
    let mut say = |level: &str, title: String, detail: String| out.push(json!({"level": level, "title": title, "detail": detail}));
    let mut last: std::collections::BTreeMap<String, Value> = Default::default();
    for task in history(app, 2000).into_iter().filter(|t| t["repo"] == repo.id.as_str() && t["kind"] == "Snapshot") {
        if let Some(source) = task["source"].as_str().filter(|s| !s.is_empty()) {
            last.insert(source.to_owned(), task);
        }
    }
    for (source, task) in last.iter().filter(|(_, t)| t["status"] == "failed") {
        say("error", format!("Last backup failed: {}", path_of(source)), task["error"].as_str().unwrap_or_default().to_owned());
    }
    let paused = paused_sources(app, &repo.id);
    let mut long: Vec<(&String, f64)> = paused.iter().filter_map(|(s, p)| Some((s, app.now() - p["since"].as_f64()?))).filter(|(_, t)| *t > 7.0 * DAY).collect();
    long.sort_unstable_by(|a, b| a.0.cmp(b.0));
    for (source, time) in long {
        say("warn", format!("Backups paused for {} days: {}", (time / DAY) as u64, path_of(source)), String::new());
    }
    for source in app.engine.running(&repo.id).iter().flat_map(|s| s.sources(&paused)) {
        if source["status"] == "IDLE" && seconds(&source["next"]).is_some_and(|n| app.now() - n > OVERDUE) {
            say("warn", format!("Backup overdue: {}", path_of(source["source"].as_str().unwrap_or_default())), String::new());
        }
    }
    let info = coexist::maintenance_facts(app, repo, coexist::FACTS_SHOWN);
    if info.as_object().is_none_or(serde_json::Map::is_empty) {
        return out;
    }
    let me = coexist::identity(&coexist::read_connection(&coexist::connection_file(repo)));
    let owner = info["owner"].as_str().unwrap_or_default();
    let runs = &info["schedule"]["runs"];
    let newest = |list: &Value| list.as_array().into_iter().flatten().filter_map(|r| seconds(&r["start"])).fold(0.0, f64::max);
    let any = runs.as_object().into_iter().flatten().map(|(_, l)| newest(l)).fold(0.0, f64::max);
    let full = newest(&runs["snapshot-gc"]);
    let every = |kind: &str| info[kind]["interval"].as_f64().unwrap_or(0.0) / 1e9;
    let mut say = |level: &str, title: &str, detail: String| out.push(json!({"level": level, "title": title, "detail": detail}));
    if !owner.is_empty() && owner != me {
        if any > 0.0 && app.now() - any > 7.0 * DAY {
            say("warn", "Maintenance hasn't run for a week", format!("It runs on {owner}, not on this computer."));
        }
        return out;
    }
    if every("quick") > 0.0 && any > 0.0 && app.now() - any > 2.0 * every("quick") {
        say("warn", "Quick maintenance is overdue", String::new());
    }
    let is_full_on = info["full"].get("enabled").is_none_or(truth);
    if is_full_on && every("full") > 0.0 && full > 0.0 && app.now() - full > (2.0 * DAY).max(2.0 * every("full")) {
        say("warn", "Full maintenance is overdue", String::new());
    }
    let broken = runs.as_object().into_iter().flatten().filter_map(|(_, l)| l.get(0)).find(|r| r["success"] == false);
    if let Some(run) = broken {
        say("error", "The last maintenance run failed", run["error"].as_str().unwrap_or_default().chars().take(200).collect());
    }
    out
}

/// Signs of another app: snapshots and maintenance that KopiaLens didn't start since it took over. Only a hint, as
/// somebody may have used the command line.
pub fn hints(app: &App, repo: &Repo) -> Vec<Value> {
    let since = repo.record["engine_since"].as_f64().unwrap_or(0.0);
    if repo.record["engine"] != "kopialens" || since == 0.0 {
        return vec![];
    }
    let week = since.max(app.now() - 7.0 * DAY);
    let time = |v: &Value, name: &str| v[name].as_f64().unwrap_or(0.0);
    let mut ours: Vec<(f64, f64)> = history(app, 2000).iter().filter(|t| t["repo"] == repo.id.as_str()).map(|t| (time(t, "start"), time(t, "end").max(time(t, "start")))).collect();
    ours.extend(app.jobs.past(app, 500).iter().filter(|j| j["repo"] == repo.id.as_str()).map(|j| (time(j, "started").max(time(j, "created")), time(j, "finished"))));
    if let Some(server) = held(&app.engine.servers).get(&repo.id) {
        ours.extend(held(&server.tasks).values().map(|t| (seconds(&t["startTime"]).unwrap_or(0.0), seconds(&t["endTime"]).unwrap_or_else(now))));
    }
    let by_us = |t: f64| ours.iter().any(|(a, b)| (a - 120.0..=b.max(*a) + 120.0).contains(&t));
    let me = coexist::identity(&coexist::read_connection(&coexist::connection_file(repo)));
    let latest = |times: &[f64]| {
        let t = Timestamp::from_microsecond((times.iter().copied().fold(0.0, f64::max) * 1e6) as i64).unwrap_or_default();
        format!("Latest {}", TimeZone::system().to_datetime(t).strftime("%Y-%m-%d %H:%M"))
    };
    let mut out = vec![];
    if let Ok(listing) = app.listing(&repo.id) {
        let mine = listing.keys().into_iter().filter(|k| k.starts_with(&format!("{me}:"))).filter_map(|k| listing.get(k)).flatten();
        let foreign: Vec<f64> = mine.filter_map(|s| s.started).map(|t| t as f64 / 1e6).filter(|t| *t >= week && !by_us(*t)).collect();
        if !foreign.is_empty() {
            let (n, one) = (foreign.len(), foreign.len() == 1);
            out.push(json!({
                "level": "info", "title": format!("{n} snapshot{} here {}n't taken by KopiaLens", if one { "" } else { "s" }, if one { "was" } else { "were" }), "detail": latest(&foreign),
            }));
        }
    }
    let info = coexist::maintenance_facts(app, repo, coexist::FACTS_SHOWN);
    let runs = info["schedule"]["runs"].as_object().into_iter().flatten().flat_map(|(_, l)| l.as_array().into_iter().flatten());
    let foreign: Vec<f64> = runs.filter_map(|r| seconds(&r["start"])).filter(|t| *t >= week && !by_us(*t)).collect();
    if !foreign.is_empty() {
        out.push(json!({"level": "info", "title": "Maintenance ran here without KopiaLens", "detail": latest(&foreign)}));
    }
    out
}
