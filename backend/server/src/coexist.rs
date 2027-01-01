//! Who runs the backups of a repository. KopiaUI and BlinkDisk start a kopia server for each of theirs, which takes
//! snapshots and runs maintenance. Two of them on one repository take every snapshot twice, so KopiaLens runs one only
//! where somebody chose it and no other is found.
//!
//! What decides is certain: a server that runs on the same connection or the same storage. Snapshots that KopiaLens
//! didn't take only give a hint, as the command line makes them too.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::repos::Repo;
use crate::run::{programs, whole_programs};
use crate::{App, stats};

/// How long a look at the running programs is good for.
const LOOK: Duration = Duration::from_secs(10);
/// Seconds the maintenance facts are good for, and for a screen that shows their times.
const FACTS: f64 = 86400.0;
pub const FACTS_SHOWN: f64 = 3600.0;
/// Added to the name of a connection KopiaLens took over from KopiaUI.
pub const MOVED: &str = ".moved-to-kopialens";

/// Where programs keep what belongs to a user.
fn apps_folder() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".config")))
    }
}

/// Where kopia and KopiaUI keep their connections.
pub fn kopia_folder() -> Option<PathBuf> {
    apps_folder().map(|f| f.join("kopia"))
}

pub fn blinkdisk_folder() -> Option<PathBuf> {
    apps_folder().map(|f| f.join("blinkdisk").join("vaults"))
}

/// The file with a repository's connection: its own, or kopia's usual one.
pub fn connection_file(repo: &Repo) -> PathBuf {
    match repo.config_file.as_deref().filter(|f| !f.is_empty()) {
        Some(file) => file.into(),
        None => kopia_folder().unwrap_or_default().join("repository.config"),
    }
}

/// A connection as it stands in its file. One that can't be read is empty.
pub fn read_connection(file: &Path) -> Value {
    fs::read(file).ok().and_then(|t| kopialens_state::document::read_json(&t)).filter(Value::is_object).unwrap_or(json!({}))
}

/// Gives a connection that kopia has just made anew what the one before it had besides the storage: this computer's name,
/// whether scripts may run, speed limits, sizes of the cache. kopia would begin with its usual values.
pub fn carry_over(before: &Value, file: &Path) {
    let mut new = read_connection(file);
    let (Some(old), Some(all)) = (before.as_object(), new.as_object_mut().filter(|n| !n.is_empty())) else { return };
    for (name, value) in old.iter().filter(|(name, _)| !matches!(name.as_str(), "storage" | "apiServer" | "caching")) {
        all.insert(name.clone(), value.clone());
    }
    if let (Some(old), Some(caching)) = (before["caching"].as_object(), all.get_mut("caching").and_then(Value::as_object_mut)) {
        // The folder belongs to the file
        old.iter().filter(|(name, _)| *name != "cacheDirectory").for_each(|(name, value)| drop(caching.insert(name.clone(), value.clone())));
    }
    if let Err(e) = kopialens_state::files::save(file, serde_json::to_string_pretty(&new).unwrap_or_default().as_bytes()) {
        tracing::error!("{} lost the settings it had before: {e}", file.display());
    }
}

/// A path in a form that two spellings of it share.
pub fn same(path: &str) -> String {
    let whole = std::path::absolute(path).map_or_else(|_| path.to_owned(), |p| p.display().to_string());
    if cfg!(windows) { whole.replace('/', "\\").to_lowercase() } else { whole }
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    same(&a.display().to_string()) == same(&b.display().to_string())
}

/// One text for each place a repository can be at, the same in every connection to it. It never holds a credential.
pub fn storage_key(connection: &Value) -> Option<String> {
    let word = |v: &Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_owned);
    if connection["apiServer"].as_object().is_some_and(|s| !s.is_empty()) {
        return Some(format!("server|{}", word(&connection["apiServer"]["url"]).trim_end_matches('/').to_lowercase()));
    }
    let (kind, config) = (word(&connection["storage"]["type"]), &connection["storage"]["config"]);
    let fields: &[&str] = match kind.as_str() {
        "filesystem" => return Some(word(&config["path"])).filter(|p| !p.is_empty()).map(|p| format!("filesystem|{}", same(&p))),
        "s3" => &["endpoint", "bucket", "prefix"],
        "b2" | "gcs" => &["bucket", "prefix"],
        "azureBlob" => &["storageAccount", "container", "prefix"],
        "sftp" => &["host", "port", "path"],
        "webdav" => &["url"],
        "rclone" => &["remotePath"],
        "gdrive" => &["folderID"],
        _ => return None,
    };
    let parts: Vec<String> = fields.iter().map(|f| word(&config[*f]).trim().trim_end_matches('/').to_lowercase()).collect();
    Some(format!("{kind}|{}", parts.join("|")))
}

/// `user@computer` of a connection, or nothing.
pub fn identity(connection: &Value) -> String {
    let (user, host) = (connection["username"].as_str().unwrap_or_default(), connection["hostname"].as_str().unwrap_or_default());
    if user.is_empty() || host.is_empty() { String::new() } else { format!("{user}@{host}") }
}

/// This computer's name in more than one spelling.
pub struct Names {
    pub current: String,
    /// The spelling to stay with.
    pub suggested: String,
    /// This connection uses another one, so a snapshot from here starts a history of its own.
    pub is_to_connect: bool,
    /// Another spelling that still has snapshots.
    pub merge_from: Option<String>,
    pub sources: usize,
    pub user: String,
    pub host: String,
}

impl Names {
    pub fn shown(&self, repo: &Repo) -> Value {
        let in_kopia_folder = connection_file(repo).parent().zip(kopia_folder()).is_some_and(|(a, b)| is_same_file(a, &b));
        json!({
            "current": self.current, "suggested": self.suggested, "sources": self.sources, "connect_needed": self.is_to_connect, "merge_from": self.merge_from,
            "split": self.merge_from.is_some(), "user": self.user, "host": self.host, "kopiaui_shares_file": in_kopia_folder && crate::programs::has_kopiaui(),
        })
    }
}

/// Whether this computer's snapshots are kept under several spellings of its name. BlinkDisk writes it as the system
/// does, kopia in small letters.
pub fn identity_check(app: &App, repo: &Repo) -> Option<Names> {
    if repo.demo {
        return None;
    }
    let current = Some(identity(&read_connection(&connection_file(repo)))).filter(|i| !i.is_empty())?;
    let listing = app.listing(&repo.id).ok()?;
    // Snapshots and sources by spelling
    let mut found: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for key in listing.keys() {
        let who = key.split(':').next().unwrap_or_default();
        if !who.starts_with("BLINKDISK-DRAFT-") && who.to_lowercase() == current.to_lowercase() {
            let of = found.entry(who.to_owned()).or_default();
            *of = (of.0 + listing.get(key).map_or(0, <[_]>::len), of.1 + 1);
        }
    }
    if found.is_empty() || found.len() == 1 && found.contains_key(&current) {
        return None;
    }
    let owner = maintenance_facts(app, repo, FACTS)["owner"].as_str().unwrap_or_default().to_owned();
    let suggested = if owner.to_lowercase() == current.to_lowercase() {
        owner
    } else {
        // The one with the most snapshots; this connection's own when several have as many
        let most = |name: &String| (found.get(name).map_or(0, |f| f.0), *name == current);
        [&current].into_iter().chain(found.keys()).max_by_key(|n| most(n)).cloned().unwrap_or_default()
    };
    let merge_from = found.iter().filter(|(name, _)| **name != suggested).max_by_key(|(_, f)| f.0).map(|(name, _)| name.clone());
    let is_to_connect = current != suggested;
    if !is_to_connect && merge_from.is_none() {
        return None;
    }
    let (user, host) = suggested.split_once('@').map(|(u, h)| (u.to_owned(), h.to_owned()))?;
    Some(Names { sources: found.get(&suggested).map_or(0, |f| f.1), current, suggested, is_to_connect, merge_from, user, host })
}

/// kopia's facts about its maintenance, as they were found last. kopia is asked at once only when nothing is known;
/// older answers are fetched again in the background.
pub fn maintenance_facts(app: &App, repo: &Repo, good_for: f64) -> Value {
    match app.saved.get(&format!("maintenance_repo{}", repo.id)) {
        Some((at, facts)) => {
            if app.now() - at > good_for {
                app.look_again(repo);
            }
            facts
        }
        None => stats::read_maintenance(app, repo),
    }
}

// ---- running programs

/// A `kopia server start` that runs on this computer.
#[derive(Clone)]
struct Server {
    id: u32,
    app: &'static str,
    connection: PathBuf,
    is_read_only: bool,
}

#[derive(Clone, Default)]
struct Look {
    servers: Vec<Server>,
    /// Maintenance somebody runs with kopia's command: the connection, whether it is a full one, and since when.
    by_hand: Vec<(PathBuf, (bool, f64))>,
    is_kopiaui_open: bool,
}

#[derive(Default)]
pub struct Watch(Mutex<Option<(Instant, Look)>>);

pub fn label(app: &str) -> &'static str {
    match app {
        "kopiaui" => "KopiaUI",
        "blinkdisk" => "BlinkDisk",
        "kopialens" => "KopiaLens",
        _ => "A kopia server",
    }
}

fn is_kopiaui(name: &str) -> bool {
    name.starts_with("kopiaui") || name.starts_with("kopia-ui")
}

impl Watch {
    fn look(&self, ours: &[u32]) -> Look {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, look)) = last.as_ref().filter(|(at, _)| at.elapsed() < LOOK) {
            return look.clone();
        }
        let look = scan(ours);
        *last = Some((Instant::now(), look.clone()));
        look
    }

    /// The next question looks again.
    pub fn forget(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Names of all programs first, which is cheap; command lines only of the few that could be a server.
fn scan(ours: &[u32]) -> Look {
    use sysinfo::{Pid, ProcessesToUpdate, UpdateKind};
    let Some(mut system) = programs() else { return Look::default() };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, whole_programs());
    let name = |p: &sysinfo::Process| p.name().to_string_lossy().to_lowercase();
    let is_kopiaui_open = system.processes().values().any(|p| is_kopiaui(&name(p)));
    let could: Vec<Pid> =
        system.processes().iter().filter(|(_, p)| !is_kopiaui(&name(p)) && (name(p).contains("kopia") || name(p).contains("blinkdisk"))).map(|(id, _)| *id).collect();
    let what = whole_programs().with_cmd(UpdateKind::Always).with_exe(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&could), false, what);
    let usual = kopia_folder().unwrap_or_default().join("repository.config");
    let words_of = |program: &sysinfo::Process| -> Vec<String> { program.cmd().iter().map(|w| w.to_string_lossy().into_owned()).collect() };
    let connection_of = |words: &[String]| {
        let named = words.iter().position(|w| w == "--config-file").and_then(|i| words.get(i + 1).cloned());
        named.or_else(|| words.iter().find_map(|w| w.strip_prefix("--config-file=").map(str::to_owned))).map_or_else(|| usual.clone(), PathBuf::from)
    };
    let by_hand = could
        .iter()
        .filter_map(|id| system.process(*id))
        // KopiaLens's own are jobs
        .filter(|program| program.parent().is_none_or(|p| p.as_u32() != std::process::id()))
        .map(|program| (program, words_of(program)))
        .filter(|(_, words)| words.windows(2).any(|w| w[0] == "maintenance" && w[1] == "run"))
        .map(|(program, words)| (connection_of(&words), (words.iter().any(|w| w == "--full"), program.start_time() as f64)))
        .collect();
    let mut servers: Vec<Server> = could
        .iter()
        .filter_map(|id| {
            let program = system.process(*id)?;
            let words = words_of(program);
            if !["server", "start"].iter().all(|w| words.iter().any(|x| x == w)) {
                return None;
            }
            // By its parent: the kopia of KopiaUI is often the one on the PATH, too
            let parent = program.parent().and_then(|p| system.process(p)).map(name).unwrap_or_default();
            let exe = program.exe().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            // Scoop and Chocolatey put a small program in front of kopia, which starts the real one
            let is_behind_ours = program.parent().is_some_and(|p| ours.contains(&p.as_u32()));
            let app = match () {
                () if is_behind_ours || ours.contains(&id.as_u32()) => "kopialens",
                () if is_kopiaui(&parent) => "kopiaui",
                () if parent.contains("blinkdisk") || exe.contains("blinkdisk") => "blinkdisk",
                () => "kopia",
            };
            Some(Server { id: id.as_u32(), app, connection: connection_of(&words), is_read_only: words.iter().any(|w| w == "--readonly") })
        })
        .collect();
    servers.sort_unstable_by_key(|s| s.id);
    Look { servers, by_hand, is_kopiaui_open }
}

fn connections_in(folder: Option<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = folder
        .and_then(|f| fs::read_dir(f).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "config") && p.is_file())
        .collect();
    out.sort_unstable();
    out
}

/// BlinkDisk gives its repositories an id that says so.
fn is_blinkdisk_id(id: &str) -> bool {
    let bytes: Option<Vec<u8>> = (0..id.len() / 2).map(|i| u8::from_str_radix(id.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    bytes.and_then(|b| String::from_utf8(b).ok()).is_some_and(|t| t.starts_with("vlt_") && t.chars().all(|c| c.is_ascii() && !c.is_ascii_control()))
}

/// KopiaUI's connection that was put aside when KopiaLens took a repository over: where it was, and where it lies now.
pub fn put_aside(repo: &Repo) -> Option<(PathBuf, PathBuf)> {
    let before = PathBuf::from(repo.record["engine_moved_from"].as_str().filter(|p| !p.is_empty())?);
    let aside = PathBuf::from(format!("{}{MOVED}", before.display()));
    (aside.is_file() && !before.exists()).then_some((before, aside))
}

/// Everything found about who runs a repository's backups.
pub struct View {
    pub is_chosen: bool,
    pub connection: PathBuf,
    pub identity: String,
    /// The programs that run on it: app, process, connection, and whether it is the very same file.
    pub running: Vec<(&'static str, u32, PathBuf, bool)>,
    /// Maintenance somebody runs on it with kopia's command: whether it is a full one, and since when.
    pub by_hand: Option<(bool, f64)>,
    pub kopiaui_connection: Option<PathBuf>,
    pub kopiaui_shares_file: bool,
    has_kopiaui: bool,
    is_kopiaui_open: bool,
    starts_kopiaui: bool,
    vault: Option<PathBuf>,
    is_blinkdisk: bool,
    /// The app that runs them now, or `none`.
    pub engine: &'static str,
    /// Why KopiaLens may not.
    pub conflict: String,
}

pub fn view(app: &App, repo: &Repo) -> View {
    let file = connection_file(repo);
    let connection = read_connection(&file);
    let mut out = View {
        is_chosen: repo.record["engine"] == "kopialens",
        identity: identity(&connection),
        connection: file,
        running: vec![],
        by_hand: None,
        kopiaui_connection: None,
        kopiaui_shares_file: false,
        has_kopiaui: false,
        is_kopiaui_open: false,
        starts_kopiaui: false,
        vault: None,
        is_blinkdisk: false,
        engine: "none",
        conflict: String::new(),
    };
    let Some(key) = storage_key(&connection) else { return out };
    let look = app.watch.look(&app.engine.process_ids());
    out.by_hand = look.by_hand.iter().find(|(file, _)| is_same_file(file, &out.connection) || storage_key(&read_connection(file)).as_ref() == Some(&key)).map(|(_, run)| *run);
    for server in &look.servers {
        // A server goes on with a connection that was renamed under it until its app starts anew
        let theirs = match read_connection(&server.connection) {
            v if v.as_object().is_some_and(|v| !v.is_empty()) => v,
            _ => read_connection(&PathBuf::from(format!("{}{MOVED}", server.connection.display()))),
        };
        // One that only reads never takes a snapshot
        if server.is_read_only || theirs["readonly"] == true {
            continue;
        }
        let is_this = is_same_file(&server.connection, &out.connection);
        if is_this || storage_key(&theirs).as_ref() == Some(&key) {
            out.running.push((server.app, server.id, server.connection.clone(), is_this));
        }
    }
    let starts = || starts_kopiaui();
    // An AppImage has no folder it is installed in, so seeing it run or start counts on Linux
    out.has_kopiaui = crate::programs::has_kopiaui() || cfg!(target_os = "linux") && (look.is_kopiaui_open || starts());
    out.kopiaui_connection = connections_in(kopia_folder()).into_iter().find(|c| storage_key(&read_connection(c)).as_ref() == Some(&key));
    out.kopiaui_shares_file = out.kopiaui_connection.as_deref().is_some_and(|c| is_same_file(c, &out.connection));
    if out.has_kopiaui && out.kopiaui_connection.is_some() {
        (out.is_kopiaui_open, out.starts_kopiaui) = (look.is_kopiaui_open, starts());
    }
    out.vault = connections_in(blinkdisk_folder()).into_iter().find(|c| storage_key(&read_connection(c)).as_ref() == Some(&key));
    out.is_blinkdisk = out.vault.is_some() || is_blinkdisk_id(repo.record["unique_id"].as_str().unwrap_or_default());
    if let Some((other, ..)) = out.running.iter().find(|r| r.0 != "kopialens") {
        out.engine = other;
        out.conflict = format!("{} is running backups for this repository.", label(other));
    } else if !out.running.is_empty() {
        out.engine = "kopialens";
    } else if out.is_kopiaui_open && !out.is_chosen {
        // It starts one server per connection; this one just hasn't been seen yet
        out.engine = "kopiaui";
    } else if out.is_blinkdisk && !out.is_chosen {
        out.engine = "blinkdisk";
    }
    out
}

impl View {
    pub fn shown(&self, repo: &Repo, owner: Option<&str>) -> Value {
        let path = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        json!({
            "repo": repo.id, "choice": if self.is_chosen { "kopialens" } else { "external" }, "config": self.connection.display().to_string(), "identity": self.identity,
            "running": self.running.iter().map(|(app, id, file, same)| json!({"app": app, "label": label(app), "pid": id, "config": file.display().to_string(), "same_file": same})).collect::<Vec<_>>(),
            "kopiaui_config": path(&self.kopiaui_connection), "kopiaui_shares_file": self.kopiaui_shares_file, "kopiaui_installed": self.has_kopiaui, "kopiaui_running": self.is_kopiaui_open,
            "kopiaui_autostart": self.starts_kopiaui, "kopiaui_gets_back": self.is_chosen && put_aside(repo).is_some(), "blinkdisk_vault": path(&self.vault), "blinkdisk": self.is_blinkdisk, "engine": self.engine, "conflict": self.conflict,
            "owner": owner, "owner_is_us": owner.filter(|o| !o.is_empty() && !self.identity.is_empty()).map(|o| o == self.identity),
        })
    }

    /// Whether BlinkDisk has a connection to it on this computer.
    pub fn has_vault(&self) -> bool {
        self.vault.is_some()
    }

    /// The apps besides KopiaLens that run on exactly this file, as they are called.
    pub fn others_on(&self, file: &Path) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self.running.iter().filter(|r| r.0 != "kopialens" && is_same_file(&r.2, file)).map(|r| label(r.0)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The first app besides KopiaLens that runs on it, as it is called.
    pub fn other(&self) -> &'static str {
        self.running.iter().find(|r| r.0 != "kopialens").map_or("Another app", |r| label(r.0))
    }
}

/// Whether KopiaUI starts when somebody logs on.
#[cfg(windows)]
fn starts_kopiaui() -> bool {
    use windows_registry::CURRENT_USER;
    let Ok(run) = CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Run") else { return false };
    let switched_off = |name: &str| {
        // What the Task Manager's list of start-up apps notes when somebody turns one off
        let noted = CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run").and_then(|k| k.get_value(name));
        noted.is_ok_and(|v| v.first() == Some(&3))
    };
    run.values().into_iter().flatten().any(|(name, value)| String::try_from(value).is_ok_and(|v| v.to_lowercase().contains("kopiaui")) && !switched_off(&name))
}

#[cfg(not(windows))]
fn starts_kopiaui() -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return false };
    let files: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec![home.join("Library/LaunchAgents/Kopia.plist")]
    } else {
        let folders = [Some(home.join(".config")), std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)];
        folders.into_iter().flatten().flat_map(|f| ["Kopia.desktop", "KopiaUI.desktop"].map(|n| f.join("autostart").join(n))).collect()
    };
    files.iter().filter_map(|f| fs::read_to_string(f).ok()).map(|t| t.to_lowercase()).any(|t| (t.contains("kopiaui") || t.contains("kopia-ui")) && !t.contains("hidden=true"))
}
