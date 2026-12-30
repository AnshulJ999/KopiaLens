//! Connecting repositories of every kind kopia knows, making new ones, and changing or removing those KopiaLens has.
//!
//! kopia does the work: KopiaLens runs `kopia repository connect` with a connection file it names itself. Passwords and
//! keys go to kopia in its environment or its input, since every program can read a command line; only an SFTP password
//! or a pasted private key can't, because kopia takes them no other way. kopia keeps the password; KopiaLens never does.
//! A connection that exists already is taken as it is and never copied, since kopia finds the password by the file's
//! full path.
//!
//! What a storage needs stands in `providers.json`, which the page builds its forms from too.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use axum::Json;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use kopialens_state::audit::Entry;
use kopialens_state::settings::truth;
use kopialens_state::{files, now, variable};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::asked::Asked;
use crate::coexist::{self, read_connection, same, storage_key};
use crate::help::apart;
use crate::overview::{described, sample, without_credentials};
use crate::programs::explained;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::storage_file;
use crate::web::last_words;
use crate::{Answer, App, Shared, host, kopia, run, sent};

static KNOWN: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("providers.json")).unwrap_or_default());

/// kopia's own files beside a connection: the password where there is no keychain, notes about updates, and a lock.
const BESIDE: [&str; 4] = ["", ".kopia-password", ".update-info.json", ".mlock"];
/// Stands where a credential was left out.
const LEFT_OUT: &str = "***";
const CONNECT: Duration = Duration::from_secs(600);
const OPEN: Duration = Duration::from_secs(300);
const STATUS: Duration = Duration::from_secs(120);
/// Added to a connection file another app is not to load any more.
const MOVED: &str = coexist::MOVED;

enum Failed {
    Said(String),
    /// KopiaLens has this repository already: its id and name.
    Duplicate(String, String),
    /// Another app uses the connection too.
    Shared(&'static str),
}

impl<T: Into<String>> From<T> for Failed {
    fn from(text: T) -> Failed {
        Failed::Said(text.into())
    }
}

type Done<T> = Result<T, Failed>;

fn answer(done: Done<Value>) -> Answer {
    let conflict = |body: Value| Ok((StatusCode::CONFLICT, Json(body)).into_response());
    match done {
        Ok(value) => sent(value),
        Err(Failed::Said(text)) => Err(Refusal::bad(text)),
        Err(Failed::Duplicate(id, name)) => conflict(json!({"detail": format!("This is the same repository as {name}."), "duplicate_of": id, "duplicate_name": name})),
        Err(Failed::Shared(app)) => conflict(json!({"detail": format!("{app} uses this connection too. Read-only would stop its backups as well."), "shared_with": app})),
    }
}

/// While another server keeps the list of repositories in memory, only it may change it.
fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

// ---- running kopia

fn kopia_program(app: &App) -> Option<String> {
    app.programs.find(&app.own.settings).map(|f| f.path.display().to_string())
}

struct Said {
    code: i32,
    out: String,
    err: String,
}

impl Said {
    fn is_ok(&self) -> bool {
        self.code == 0
    }

    /// kopia's reason in one line, from both of its outputs.
    fn reason(&self) -> String {
        last_words(&format!("{}\n{}", self.err, self.out))
    }
}

/// Runs kopia with a connection file. `input` goes to its input, which is closed otherwise, so that a question for a
/// password fails at once instead of waiting.
fn tell(app: &App, file: Option<&Path>, args: &[String], password: Option<&str>, secrets: &[(String, String)], input: Option<String>, limit: Duration) -> Said {
    let said = tell_once(app, file, args, password, secrets, input, limit);
    let show = |show: Vec<String>| tell_once(app, file, &show, password, secrets, None, limit).out;
    match file.filter(|_| !said.is_ok()).and_then(|f| kopia::status_without_room(args, &said.err, f, show)) {
        Some(out) => Said { code: 0, out, err: String::new() },
        None => said,
    }
}

fn tell_once(app: &App, file: Option<&Path>, args: &[String], password: Option<&str>, secrets: &[(String, String)], input: Option<String>, limit: Duration) -> Said {
    let failed = |code, err| Said { code, out: String::new(), err };
    let Some(program) = kopia_program(app) else { return failed(1, kopia::NOT_FOUND.into()) };
    let start = file.into_iter().flat_map(|f| ["--config-file".to_owned(), f.display().to_string()]);
    let mut command = run::command(&program, &start.chain(args.iter().cloned()).collect::<Vec<_>>());
    command.env("KOPIA_CHECK_FOR_UPDATES", "false").envs(secrets.iter().map(|(k, v)| (k, v)));
    if let Some(password) = password {
        command.env("KOPIA_PASSWORD", password);
    }
    match run::finish_with(command, input, Some(limit)) {
        Ok(said) if said.is_late => failed(-9, format!("kopia timed out after {}s", limit.as_secs())),
        Ok(said) => Said { code: said.code.unwrap_or(1), out: said.out, err: said.err },
        Err(e) => failed(1, format!("{} ({e})", kopia::NOT_FOUND)),
    }
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|w| (*w).to_owned()).collect()
}

fn status_of(app: &App, file: Option<&Path>) -> Option<Value> {
    let said = tell(app, file, &words(&["repository", "status", "--json"]), None, &[], None, STATUS);
    serde_json::from_str::<Value>(&said.out).ok().filter(|s| said.is_ok() && s.is_object())
}

/// Forgets a connection KopiaLens made itself: kopia then takes its saved password and its cache away too.
fn disconnect(app: &App, file: &Path) {
    if file.is_file() {
        let said = tell(app, Some(file), &words(&["repository", "disconnect"]), None, &[], None, Duration::from_secs(60));
        if !said.is_ok() {
            tracing::warn!("a connection couldn't be ended by kopia: {}", said.reason());
        }
    }
}

// ---- where connections are kept

fn siblings(file: &Path) -> Vec<PathBuf> {
    BESIDE.iter().map(|s| PathBuf::from(format!("{}{s}", file.display()))).filter(|p| p.is_file()).collect()
}

/// Only for a connection KopiaLens made itself.
fn remove_files(file: &Path) {
    for path in siblings(file) {
        let _ = fs::remove_file(path);
    }
}

fn own_folder(app: &App) -> PathBuf {
    app.own.data.join("configs")
}

/// Whether a repository's connection file is in KopiaLens's folder already.
pub fn is_own(app: &App, repo: &Repo) -> bool {
    let file = coexist::connection_file(repo);
    file.parent().is_some_and(|p| same(&p.display().to_string()) == same(&own_folder(app).display().to_string()))
}

/// Six letters of this copy's data folder, so that two copies never pick one name.
fn tag(app: &App) -> String {
    Sha256::digest(same(&app.own.data.display().to_string()).as_bytes()).iter().take(3).map(|b| format!("{b:02x}")).collect()
}

/// Where a new connection is kept unless the form says otherwise.
fn usual_place(app: &App) -> String {
    let known = |t: String| Some(t.trim().to_lowercase()).filter(|t| t == "kopia" || t == "data");
    variable("KOPIALENS_KOPIA_CONFIG_LOCATION").and_then(known).or_else(|| known(app.own.settings.text("kopia_config_location"))).unwrap_or_else(|| "data".into())
}

/// A free name for a new connection file. Outside of the data folder it is one KopiaUI recognizes, with this copy's tag.
fn new_file(app: &App, id: &str, place: &str, folder: &str) -> Done<PathBuf> {
    let place = if place.trim().is_empty() { usual_place(app) } else { place.trim().to_lowercase() };
    let (base, stem) = match place.as_str() {
        "data" => (own_folder(app), format!("repo{id}")),
        "kopia" => (coexist::kopia_folder().unwrap_or_default(), format!("repository-kopialens-{}-{id}", tag(app))),
        "folder" => {
            let folder = folder.trim();
            let base = match folder.strip_prefix('~') {
                Some(rest) => PathBuf::from(variable(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default()).join(rest.trim_start_matches(['/', '\\'])),
                None => folder.into(),
            };
            if folder.is_empty() || !base.is_absolute() {
                return Err("Enter the full path of the folder for the connection file.".into());
            }
            if base.exists() && !base.is_dir() {
                return Err(format!("{} is a file, not a folder.", base.display()).into());
            }
            (base, format!("repository-kopialens-{}-{id}", tag(app)))
        }
        other => return Err(format!("Unknown place for the connection file: {other}").into()),
    };
    let names = std::iter::once(format!("{stem}.config")).chain((2..).map(|n| format!("{stem}-{n}.config")));
    names.map(|n| base.join(n)).find(|p| siblings(p).is_empty()).ok_or_else(|| "no free name".into())
}

/// Digits, and maybe `-` and more digits.
fn is_numbered(text: &str, may_repeat: bool) -> bool {
    let is_number = |t: &str, most: usize| (1..=most).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    match text.split_once('-').filter(|_| may_repeat) {
        Some((id, again)) => is_number(id, 12) && is_number(again, usize::MAX),
        None => is_number(text, 12),
    }
}

/// Whether KopiaLens made a connection file. A person's own is never deleted.
fn is_made_here(app: &App, file: &Path) -> bool {
    let Some(name) = file.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".config")) else { return false };
    if name.strip_prefix(&format!("repository-kopialens-{}-", tag(app))).is_some_and(|n| is_numbered(n, true)) {
        return true;
    }
    let is_in = |folder: &Path| file.parent().is_some_and(|p| same(&p.display().to_string()) == same(&folder.display().to_string()));
    let is_ours = is_in(&own_folder(app)) || coexist::kopia_folder().is_some_and(|f| is_in(&f));
    is_ours && (name.strip_prefix("repo").is_some_and(|n| is_numbered(n, true)) || name.strip_prefix("repository-kopialens-").is_some_and(|n| is_numbered(n, false)))
}

/// The other app that opens every connection of the folder a file lies in.
pub fn shared_with(file: &Path) -> Option<&'static str> {
    let is_in = |folder: Option<PathBuf>| folder.is_some_and(|f| file.parent().is_some_and(|p| same(&p.display().to_string()) == same(&f.display().to_string())));
    if is_in(coexist::kopia_folder()) && crate::programs::has_kopiaui() {
        Some("KopiaUI")
    } else if is_in(coexist::blinkdisk_folder()) {
        Some("BlinkDisk")
    } else {
        None
    }
}

// ---- the list of repositories

fn number(value: &Value) -> u64 {
    value.as_u64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(0)
}

fn id_of(record: &Value) -> String {
    record["id"].as_str().map_or_else(|| record["id"].to_string(), str::to_owned)
}

/// Takes the next number, for good: it stands in file names and in what is remembered about a repository, so a number
/// that was used once never comes back.
pub fn reserve(app: &App) -> Result<String, String> {
    app.repos.change(|all| {
        let highest = all["repos"].as_array().into_iter().flatten().filter_map(|r| id_of(r).parse::<u64>().ok()).max().unwrap_or(0);
        let id = number(&all["next_id"]).max(highest + 1).max(1);
        all["next_id"] = json!(id + 1);
        Ok(id.to_string())
    })
}

/// Gives a number back whose connection failed, if nobody took one since.
pub fn give_back(app: &App, id: &str) {
    let back = app.repos.change(|all| {
        let own: u64 = id.parse().map_err(|_| "no number")?;
        let is_used = all["repos"].as_array().into_iter().flatten().any(|r| id_of(r) == id);
        if !is_used && number(&all["next_id"]) == own + 1 {
            all["next_id"] = json!(own);
        }
        Ok(())
    });
    if let Err(e) = back {
        tracing::warn!("the number {id} couldn't be given back: {e}");
    }
}

fn add(app: &App, id: &str, about: &About, file: Option<&Path>, source: &str, usual: &str, storage: Option<Value>) -> Done<Repo> {
    let short = about.short_name.trim();
    let mut record = json!({
        "id": id, "name": if about.name.is_empty() { usual } else { &about.name }, "short_name": if short.is_empty() { format!("Repo {id}") } else { short.into() }, "kind": "kopia",
        "config_file": file, "source": source, "counts_as_backup": about.counts, "created": now(),
    });
    if let Some(storage) = storage {
        record["storage"] = storage;
    }
    let added = app.repos.change(|all| {
        let list = all["repos"].as_array_mut().ok_or("the list of repositories is damaged")?;
        if list.iter().any(|r| id_of(r) == id) {
            return Err(format!("repo id {id} is already in use"));
        }
        list.push(record);
        Ok(())
    });
    added.map_err(Failed::Said)?;
    tracing::info!("repository {id} was added");
    needed(app, id)
}

fn needed(app: &App, id: &str) -> Done<Repo> {
    app.repos.list().get(id).cloned().ok_or_else(|| format!("unknown repo: {id}").into())
}

/// Keeps what kopia says about a repository's storage. Credentials are left out before anything is written.
pub fn capture(app: &App, id: &str, status: Option<Value>) {
    let Some(status) = status else { return };
    let Some(repo) = app.repos.list().get(id).cloned() else { return };
    let mut facts = vec![];
    if let Some(known) = status["uniqueIDHex"].as_str().filter(|u| !u.is_empty() && repo.record["unique_id"] != *u) {
        if truth(&repo.record["unique_id"]) {
            tracing::warn!("repository {id}: its connection leads to another repository now; the index still describes the old one");
        }
        facts.push(("unique_id", json!(known)));
    }
    if truth(&status["storage"]) {
        let storage = json!({"type": status["storage"]["type"].as_str().unwrap_or_default(), "config": without_credentials(&status["storage"]["config"])});
        if repo.record["storage"]["type"] != storage["type"] || repo.record["storage"]["config"] != storage["config"] {
            facts.push(("storage", storage));
        }
    }
    if truth(&status["volume"]) {
        let space = json!({"capacity": status["volume"]["capacity"], "available": status["volume"]["available"]});
        if repo.record["capacity"] != space {
            facts.push(("capacity", space));
        }
    }
    if !facts.is_empty() {
        facts.push(("status_at", json!(now())));
        if let Err(e) = app.repos.set(id, facts) {
            tracing::warn!("what kopia said about repository {id} couldn't be saved: {e}");
        }
    }
}

fn shown(app: &App, id: &str) -> Done<Value> {
    Ok(json!({"ok": true, "repo": described(app, &needed(app, id)?, sample(app).as_ref())}))
}

/// Another entry for the same repository: by kopia's own id where both are known, else by the place of the storage.
fn same_repository(app: &App, file: &Path, unique: &str) -> Option<(String, String)> {
    let key = storage_key(&read_connection(file));
    if key.is_none() && unique.is_empty() {
        return None;
    }
    let list = app.repos.list();
    let found = list.all.iter().filter(|r| r.kind == "kopia" && !r.demo).find(|r| {
        let other = coexist::connection_file(r);
        if same(&other.display().to_string()) == same(&file.display().to_string()) {
            return false;
        }
        match r.record["unique_id"].as_str().filter(|u| !u.is_empty() && !unique.is_empty()) {
            Some(known) => known == unique,
            None => key.is_some() && storage_key(&read_connection(&other)) == key,
        }
    });
    found.map(|r| (r.id.clone(), r.record["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&r.id).to_owned()))
}

// ---- the forms

fn provider(name: &str) -> Done<&'static Value> {
    let all = KNOWN["providers"].as_array();
    all.into_iter().flatten().find(|p| p["key"] == name).ok_or_else(|| format!("unknown storage type: '{name}'").into())
}

fn fields_of(provider: &'static Value) -> impl Iterator<Item = &'static Value> {
    provider["fields"].as_array().into_iter().flatten()
}

/// What somebody typed into a field, as text.
fn typed(fields: &Value, key: &str) -> String {
    match &fields[key] {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

/// What is missing or mistyped, in sentences. Everything else is left to kopia, whose own words are shown.
fn mistakes(kind: &'static Value, fields: &Value) -> Vec<String> {
    let is_empty = |key: &str| typed(fields, key).trim().is_empty();
    let label = |key: &str| fields_of(kind).find(|f| f["key"] == key).and_then(|f| f["label"].as_str()).unwrap_or_default().to_owned();
    let key = |f: &'static Value| f["key"].as_str().unwrap_or_default();
    let mut out: Vec<String> =
        fields_of(kind).filter(|f| f["required"] == true && f["kind"] != "bool" && is_empty(key(f))).map(|f| format!("{} is required.", label(key(f)))).collect();
    let unless = kind["requires_any_unless"].as_str().unwrap_or_default();
    if unless.is_empty() || !truth(&fields[unless]) {
        for group in kind["requires_any"].as_array().into_iter().flatten().filter_map(Value::as_array) {
            let keys: Vec<&str> = group.iter().filter_map(Value::as_str).collect();
            if keys.iter().all(|k| is_empty(k)) {
                out.push(format!("{} is required.", keys.iter().map(|k| label(k)).collect::<Vec<_>>().join(" or ")));
            }
        }
    }
    let text = |key: &str| typed(fields, key).trim().to_owned();
    let (path, server, endpoint) = (text("path"), text("host"), text("endpoint").to_lowercase());
    let is_full = |p: &str| p.starts_with(['\\', '/', '~']) || p.len() > 2 && p.as_bytes()[0].is_ascii_alphabetic() && p.as_bytes()[1] == b':' && b"\\/".contains(&p.as_bytes()[2]);
    if kind["key"] == "filesystem" && !path.is_empty() && !is_full(&path) {
        out.push("Enter the folder's full path, starting from the drive or /.".into());
    }
    if kind["key"] == "sftp" && server.matches(':').count() == 1 && !server.starts_with('[') {
        out.push("Enter the port in the Port field, not after the server name.".into());
    }
    if kind["key"] == "s3" && (endpoint.starts_with("http://") || endpoint.starts_with("https://")) {
        out.push("Enter the endpoint without http:// or https://. For plain HTTP, tick Use plain HTTP under Advanced options.".into());
    }
    out
}

/// A name that is always used where the computer's own changes, as in a container.
fn fixed_name(key: &str) -> Option<String> {
    match key {
        "override_hostname" => variable("KOPIALENS_KOPIA_HOSTNAME"),
        "override_username" => variable("KOPIALENS_KOPIA_USERNAME"),
        _ => None,
    }
}

/// The name kopia gives this computer's connections unless the form says otherwise.
fn usual_identity() -> (String, String) {
    let user = fixed_name("override_username").or_else(|| variable(if cfg!(windows) { "USERNAME" } else { "USER" })).unwrap_or_default();
    let name = || gethostname::gethostname().to_string_lossy().split('.').next().unwrap_or_default().to_lowercase();
    (user, fixed_name("override_hostname").unwrap_or_else(name))
}

/// kopia's arguments for a form. Secrets aren't in them; `secrets` has those.
fn arguments(verb: &str, kind: &'static Value, fields: &Value, options: &Value) -> Done<Vec<String>> {
    if verb == "create" && kind["can_create"] != true {
        return Err(format!("{} cannot host a new repository - connect to one instead.", kind["label"].as_str().unwrap_or_default()).into());
    }
    let word = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let mut out = words(&["repository", verb]);
    out.push(word(&kind["command"]));
    for f in fields_of(kind).filter(|f| verb == "connect" || f["connect_only"] != true) {
        let key = f["key"].as_str().unwrap_or_default();
        if f["kind"] == "bool" {
            let usual = truth(&f["default"]);
            if let Some(on) = fields.get(key).filter(|v| !v.is_null()).map(truth).filter(|on| *on != usual) {
                out.push(word(if on || f["negate"].is_null() { &f["flag"] } else { &f["negate"] }));
            }
            continue;
        }
        let value = Some(typed(fields, key)).filter(|v| !v.trim().is_empty()).or_else(|| fixed_name(key));
        let is_secret = truth(&f["env"]) || kind["key"] == "token" && key == "token";
        if let Some(value) = value.filter(|_| !is_secret) {
            out.extend([word(&f["flag"]), value]);
        }
    }
    if kind["key"] == "token" && !typed(fields, "token").trim().is_empty() {
        out.push("--token-stdin".into());
    }
    for (name, flag) in KNOWN["create_options"].as_object().into_iter().flatten() {
        let value = typed(options, name);
        if value.trim().is_empty() || value.trim() == "0" {
            continue;
        }
        if KNOWN["format_choices"][name].as_array().is_some_and(|known| !known.iter().any(|k| *k == value)) {
            return Err(format!("Unknown choice for {name}: {value}").into());
        }
        out.extend([word(flag), value]);
    }
    out.push("--no-check-for-updates".into());
    Ok(out)
}

/// The secrets of a form as kopia takes them: in variables, and a token through its input.
fn secrets(kind: &'static Value, fields: &Value) -> (Vec<(String, String)>, Option<String>) {
    let given = |f: &'static Value| {
        let name = f["env"].as_str().filter(|n| !n.is_empty())?;
        Some((name.to_owned(), Some(typed(fields, f["key"].as_str()?)).filter(|v| !v.trim().is_empty())?))
    };
    let token = Some(typed(fields, "token").trim().to_owned()).filter(|t| kind["key"] == "token" && !t.is_empty());
    (fields_of(kind).filter_map(given).collect(), token)
}

struct About {
    name: String,
    short_name: String,
    counts: bool,
}

struct Form {
    kind: String,
    fields: Value,
    password: String,
    about: About,
    allows_duplicate: bool,
    place: String,
    folder: String,
    options: Value,
}

/// Items of the repository's folder this user can't read, on Linux and macOS. kopia would try for minutes before it
/// gives up on them.
#[cfg(unix)]
fn unreadable(path: &str) -> usize {
    let is_denied = |e: &std::io::Error| e.kind() == std::io::ErrorKind::PermissionDenied;
    let begun = Instant::now();
    let top = match fs::read_dir(path) {
        Ok(top) => top,
        Err(e) => return usize::from(is_denied(&e)),
    };
    let mut blocked = 0;
    let mut look = |path: &Path| {
        let is_folder = path.is_dir() && !path.is_symlink();
        let opened = if is_folder { fs::read_dir(path).map(drop) } else { fs::File::open(path).map(drop) };
        let is_blocked = opened.is_err_and(|e| is_denied(&e));
        blocked += usize::from(is_blocked);
        is_folder && !is_blocked
    };
    let folders: Vec<PathBuf> = top.flatten().map(|e| e.path()).filter(|p| look(p)).collect();
    for folder in folders {
        if begun.elapsed() > Duration::from_secs(2) {
            break;
        }
        fs::read_dir(folder).into_iter().flatten().flatten().for_each(|e| {
            look(&e.path());
        });
    }
    blocked
}

#[cfg(not(unix))]
fn unreadable(_: &str) -> usize {
    0
}

fn user_id() -> String {
    #[cfg(unix)]
    if let Ok(me) = fs::metadata("/proc/self") {
        return std::os::unix::fs::MetadataExt::uid(&me).to_string();
    }
    variable("USER").unwrap_or_default()
}

/// kopia writes how a folder is laid out into it even when it finds no repository there, and a new repository would
/// follow that older layout. So kopia is only asked about a folder that has one, and a layout without one goes.
fn prepare_folder(verb: &str, path: &str) -> Done<()> {
    let folder = Path::new(path.trim());
    if verb == "connect" {
        let has_none = folder.is_dir() && folder.join("kopia.repository.f").try_exists().is_ok_and(|is_there| !is_there);
        return if has_none { Err("There's no kopia repository in this folder. Choose another folder, or make a new repository there.".into()) } else { Ok(()) };
    }
    let names: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().take(2).map(|e| e.file_name()).collect();
    if names.len() == 1 && names[0] == ".shards" {
        fs::remove_file(folder.join(".shards")).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Connects to a repository, or makes a new one. Nothing is kept of an attempt that failed.
fn establish(app: &App, actor: &str, verb: &'static str, form: &Form) -> Done<Value> {
    let kind = provider(&form.kind)?;
    let wrong = mistakes(kind, &form.fields);
    if !wrong.is_empty() {
        return Err(wrong.join(" ").into());
    }
    if kind["password"] != false && form.password.trim().is_empty() {
        return Err("The repository password is required.".into());
    }
    if verb == "connect" && form.kind == "filesystem" {
        let blocked = unreadable(&typed(&form.fields, "path"));
        if blocked > 0 {
            return Err(format!(
                "KopiaLens (user {}) can't read {blocked} item(s) in this repository folder. Run KopiaLens as the user that writes the repository. In Docker, set PUID/PGID to that user, or leave them unset if kopia runs as root.",
                user_id()
            )
            .into());
        }
    }
    if form.kind == "filesystem" {
        prepare_folder(verb, &typed(&form.fields, "path"))?;
    }
    let args = arguments(verb, kind, &form.fields, &form.options)?;
    // The number and the file are taken before kopia starts: two connections made at once never share them
    let id = reserve(app)?;
    let undo = |file: Option<&Path>| {
        if let Some(file) = file {
            remove_files(file);
        }
        give_back(app, &id);
    };
    let file = match new_file(app, &id, &form.place, &form.folder) {
        Ok(file) => file,
        Err(e) => {
            undo(None);
            return Err(e);
        }
    };
    if let Err(e) = fs::create_dir_all(file.parent().unwrap_or(&file)) {
        undo(None);
        return Err(e.to_string().into());
    }
    let audit = |event: &str, code: Option<i64>, summary: Value| {
        app.own.audit.write(actor, Entry { event, action: if verb == "create" { "repo-create" } else { "repo-connect" }, repo: Some(&id), summary, code, ..Entry::default() });
    };
    let (variables, input) = secrets(kind, &form.fields);
    let said = tell(app, Some(&file), &args, Some(&form.password).filter(|p| !p.is_empty()).map(String::as_str), &variables, input, CONNECT);
    if !said.is_ok() {
        undo(Some(&file));
        let reason = said.reason();
        tracing::warn!("{verb} failed ({}): {reason}", form.kind);
        audit("generated", Some(i64::from(said.code)), json!({"provider": form.kind, "ok": false, "config": file}));
        return Err(if reason.is_empty() { format!("kopia could not {verb} to the repository (exit {}).", said.code) } else { reason }.into());
    }
    let status = if verb == "create" { None } else { status_of(app, Some(&file)) };
    if !form.allows_duplicate && verb != "create" {
        let unique = status.as_ref().and_then(|s| s["uniqueIDHex"].as_str()).unwrap_or_default();
        if let Some((other, name)) = same_repository(app, &file, unique) {
            disconnect(app, &file);
            undo(Some(&file));
            return Err(Failed::Duplicate(other, name));
        }
    }
    let usual = kind["label"].as_str().unwrap_or_default();
    add(app, &id, &form.about, Some(&file), if verb == "create" { "created" } else { "connected" }, usual, None)?;
    capture(app, &id, status.or_else(|| status_of(app, Some(&file))));
    if !form.password.is_empty() {
        crate::recovery::learned(app, &id, &form.password, true);
    }
    let storage = needed(app, &id)?.record["storage"]["type"].clone();
    tracing::info!("repository {id}: {verb} done ({})", form.kind);
    audit("executed", None, json!({"provider": form.kind, "ok": true, "config": file, "storage": storage}));
    shown(app, &id)
}

// ---- connections that are there already

/// What a connection file says about its storage, without credentials.
fn facts(file: &Path) -> (String, Value) {
    let all = read_connection(file);
    let server = &all["apiServer"];
    if truth(server) {
        let word = |name: &str| server[name].as_str().unwrap_or_default();
        return ("server".into(), without_credentials(&json!({"url": word("url"), "serverCertFingerprint": word("serverCertFingerprint")})));
    }
    let config = &all["storage"]["config"];
    (all["storage"]["type"].as_str().unwrap_or_default().to_owned(), if config.is_object() { without_credentials(config) } else { json!({}) })
}

/// KopiaLens's repositories by their connection files and by the places of their storages.
fn known_connections(app: &App) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let (mut files, mut places) = (BTreeMap::new(), BTreeMap::new());
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo) {
        let file = coexist::connection_file(repo);
        files.insert(same(&file.display().to_string()), repo.id.clone());
        if let Some(key) = storage_key(&read_connection(&file)) {
            places.insert(key, repo.id.clone());
        }
    }
    (files, places)
}

/// Every connection on this computer. Only reads the files.
fn found(app: &App) -> Vec<Value> {
    if app.is_demo {
        return vec![];
    }
    let (mut files, places) = known_connections(app);
    let kopias = coexist::kopia_folder().unwrap_or_default();
    let usual = same(&kopias.join("repository.config").display().to_string());
    let has_ui = crate::programs::has_kopiaui();
    let mut out = vec![];
    for (folder, kind) in [(Some(kopias), "kopia"), (Some(own_folder(app)), "data"), (coexist::blinkdisk_folder(), "blinkdisk")] {
        let entries = folder.and_then(|f| fs::read_dir(f).ok()).into_iter().flatten().flatten();
        let mut all: Vec<PathBuf> = entries.map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "config")).collect();
        all.sort_unstable();
        for file in all {
            let (connection, key, (storage, config)) = (read_connection(&file), same(&file.display().to_string()), facts(&file));
            // KopiaLens joins a vault of BlinkDisk with a connection of its own, so the same storage counts there
            if kind == "blinkdisk"
                && !files.contains_key(&key)
                && let Some(id) = storage_key(&connection).and_then(|k| places.get(&k))
            {
                files.insert(key.clone(), id.clone());
            }
            let label = match storage.as_str() {
                "server" => "Kopia repository server",
                "" => "unknown",
                other => other,
            };
            out.push(json!({
                "config_file": file, "filename": file.file_name().map(|n| n.to_string_lossy().into_owned()), "folder": kind, "kopiaui": kind == "kopia" && has_ui, "is_default": key == usual,
                "managed": is_made_here(app, &file), "type": storage, "kind": crate::overview::storage_kind(&storage), "label": label, "config": config,
                "description": connection["description"].as_str().unwrap_or_default(), "in_store": files.contains_key(&key), "repo_id": files.get(&key).cloned().unwrap_or_default(),
            }));
        }
    }
    out
}

/// In a container: the folders attached to it, and the repositories in them if they are to be searched for.
fn attached(app: &App, searches: bool) -> Value {
    const DEEPEST: usize = 3;
    const MOST: usize = 2000;
    const PATIENCE: Duration = Duration::from_secs(3);
    if app.is_demo || !host::in_container() {
        return json!({"docker": false, "attached": [], "folders": []});
    }
    let roots = host::attached_folders(app);
    if !searches {
        return json!({"docker": true, "attached": roots, "folders": []});
    }
    let (_, places) = known_connections(app);
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (PathBuf::from(r), 0)).collect();
    let (begun, mut seen, mut folders) = (Instant::now(), 0, vec![]);
    while let Some((folder, depth)) = queue.pop_front()
        && seen < MOST
        && begun.elapsed() < PATIENCE
    {
        seen += 1;
        // kopia puts this file at the top of every repository it keeps in a folder
        if folder.join("kopia.repository.f").is_file() {
            let key = storage_key(&json!({"storage": {"type": "filesystem", "config": {"path": folder}}}));
            folders.push(json!({"path": folder, "in_store": key.is_some_and(|k| places.contains_key(&k))}));
            continue;
        }
        if depth < DEEPEST {
            let mut below: Vec<PathBuf> = fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .flatten()
                // One folder with very many files on a sleeping share could take all the time alone
                .take_while(|_| begun.elapsed() < PATIENCE)
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.') && e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .take(MOST)
                .collect();
            below.sort_unstable();
            queue.extend(below.into_iter().map(|b| (b, depth + 1)));
        }
    }
    json!({"docker": true, "attached": roots, "folders": folders})
}

/// Asks kopia about a connection now, because somebody wants to know.
fn probe(app: &App, file: Option<PathBuf>, id: Option<&str>) -> Done<Value> {
    let mut file = file;
    if let Some(id) = id {
        let repo = needed(app, id)?;
        if repo.demo {
            return Err("Sample data has no kopia connection to check.".into());
        }
        file = repo.config_file.clone().filter(|f| !f.is_empty()).map(PathBuf::from);
        if !coexist::connection_file(&repo).is_file() {
            return Ok(json!({
                "ok": false, "config_file": file.unwrap_or_default(), "error": explained("repository is not connected"), "missing_config": true, "type": "", "kind": "", "unique_id": "",
                "capacity": null, "available": null, "config": {}, "reconnect": missing_keys(&repo),
            }));
        }
    }
    if let Some(file) = file.as_ref().filter(|f| !f.is_file()) {
        return Err(format!("config file not found: {}", file.display()).into());
    }
    let mut out = json!({
        "ok": false, "config_file": file.clone().unwrap_or_default(), "error": "", "type": "", "kind": "", "unique_id": "", "capacity": null, "available": null, "config": {},
    });
    let said = tell(app, file.as_deref(), &words(&["repository", "status", "--json"]), None, &[], None, STATUS);
    if !said.is_ok() {
        let reason = said.reason();
        out["error"] = json!(if reason.is_empty() { format!("kopia exited {}", said.code) } else { reason });
        return Ok(out);
    }
    let Ok(status) = serde_json::from_str::<Value>(if said.out.trim().is_empty() { "{}" } else { &said.out }) else {
        out["error"] = json!("kopia did not return a readable repository status");
        return Ok(out);
    };
    let (mut kind, mut config) = (status["storage"]["type"].as_str().unwrap_or_default().to_owned(), status["storage"]["config"].clone());
    // kopia names no storage behind a server, but the file says which server it is
    if let Some(file) = file.as_ref().filter(|_| kind.is_empty()) {
        let own = facts(file);
        kind = own.0;
        config = if truth(&config) { config } else { own.1 };
    }
    for (name, value) in [
        ("ok", json!(true)),
        ("unique_id", json!(status["uniqueIDHex"].as_str().unwrap_or_default())),
        ("type", json!(kind)),
        ("kind", json!(crate::overview::storage_kind(&kind))),
        ("config", if config.is_object() { without_credentials(&config) } else { json!({}) }),
        ("capacity", status["volume"]["capacity"].clone()),
        ("available", status["volume"]["available"].clone()),
    ] {
        out[name] = value;
    }
    if let Some(id) = id {
        capture(app, id, Some(status));
    }
    Ok(out)
}

fn attach(app: &App, actor: &str, file: &str, about: &About, allows_duplicate: bool) -> Done<Value> {
    let file = Some(file.trim()).filter(|f| !f.is_empty()).map(|f| std::path::absolute(f).unwrap_or_else(|_| f.into()));
    let mut storage = json!({"type": "", "config": {}});
    if let Some(file) = &file {
        if !file.is_file() {
            return Err(format!("config file not found: {}", file.display()).into());
        }
        let (kind, config) = facts(file);
        if kind.is_empty() {
            return Err("that file is not a kopia connection config (no storage or server settings inside)".into());
        }
        storage = json!({"type": kind, "config": config});
    }
    for repo in &app.repos.list().all {
        let own = repo.config_file.as_deref().filter(|f| !f.is_empty());
        match (&file, own) {
            (None, None) if repo.kind == "kopia" => return Err(format!("the default kopia connection is already attached as repo {}", repo.id).into()),
            (Some(a), Some(b)) if same(&a.display().to_string()) == same(b) => return Err(format!("that connection is already attached as repo {}", repo.id).into()),
            _ => {}
        }
    }
    let status = status_of(app, file.as_deref());
    if !allows_duplicate {
        let unique = status.as_ref().and_then(|s| s["uniqueIDHex"].as_str()).unwrap_or_default();
        let place = file.clone().unwrap_or_else(|| coexist::kopia_folder().unwrap_or_default().join("repository.config"));
        if let Some((other, name)) = same_repository(app, &place, unique) {
            return Err(Failed::Duplicate(other, name));
        }
    }
    let id = reserve(app)?;
    let kind = storage["type"].clone();
    if let Err(e) = add(app, &id, about, file.as_deref(), "attached", &format!("Repo {id}"), Some(storage)) {
        give_back(app, &id);
        return Err(e);
    }
    capture(app, &id, status);
    let shown_file = file.map_or_else(|| "(default)".into(), |f| f.display().to_string());
    app.own.audit.write(actor, Entry { event: "executed", action: "repo-attach", repo: Some(&id), summary: json!({"config": shown_file, "type": kind}), ..Entry::default() });
    crate::recovery::look_after(app);
    shown(app, &id)
}

const NOT_OPENED: &str = "kopia could not open the repository with that password.";

/// Gives kopia the password once more, so that it keeps it for a connection it doesn't know it for.
fn unlock(app: &App, actor: &str, id: &str, password: &str) -> Done<Value> {
    let repo = needed(app, id)?;
    if repo.kind != "kopia" {
        return Err(format!("repo {id} is not a kopia repository").into());
    }
    if repo.demo {
        return Err("Sample data has no kopia connection to unlock.".into());
    }
    if password.trim().is_empty() {
        return Err("Enter the repository password.".into());
    }
    let file = coexist::connection_file(&repo);
    if !file.is_file() {
        return Err(format!("config file not found: {}", file.display()).into());
    }
    let (kind, config) = facts(&file);
    let mut args = if kind == "server" {
        let url = config["url"].as_str().filter(|u| !u.is_empty()).ok_or("the config does not carry a server URL")?;
        words(&["repository", "connect", "server", "--url", url, "--no-check-for-updates"])
    } else {
        words(&["repository", "connect", "from-config", "--file", &file.display().to_string(), "--no-check-for-updates"])
    };
    if let Some(print) = config["serverCertFingerprint"].as_str().filter(|p| kind == "server" && !p.is_empty()) {
        args.extend(words(&["--server-cert-fingerprint", print]));
    }
    // kopia removes a connection it couldn't open just now, and this one is in use. So the password is tried first with a
    // command that changes nothing, and whatever goes wrong afterwards, the files are put back. What kopia kept of the
    // repository would refuse a password that was set on another computer
    crate::password::forget_cached(&repo);
    let mut said = tell(app, Some(&file), &words(&["repository", "status", "--json"]), Some(password), &[], None, OPEN);
    if said.is_ok() {
        let before: Vec<(PathBuf, Vec<u8>)> = siblings(&file).into_iter().filter_map(|p| Some((p.clone(), fs::read(p).ok()?))).collect();
        let had = read_connection(&file);
        said = tell(app, Some(&file), &args, Some(password), &[], None, OPEN);
        if said.is_ok() {
            coexist::carry_over(&had, &file);
        } else {
            for (path, bytes) in before.iter().filter(|(p, _)| !p.exists()) {
                if let Err(e) = files::save(path, bytes) {
                    tracing::error!("repository {id}: {} couldn't be put back: {e}", path.display());
                }
            }
        }
    }
    app.own.audit.write(
        actor,
        Entry { event: "executed", action: "repo-unlock", repo: Some(id), summary: json!({"ok": said.is_ok()}), code: Some(i64::from(said.code)), ..Entry::default() },
    );
    if !said.is_ok() {
        return Err(Some(last_words(&said.err)).filter(|r| !r.is_empty()).unwrap_or_else(|| NOT_OPENED.into()).into());
    }
    crate::recovery::learned(app, id, password, true);
    Ok(json!({"ok": true, "status": probe(app, None, Some(id))?}))
}

/// Has kopia keep a password that was just changed, where it couldn't do that by itself.
pub fn save_password(app: &App, actor: &str, id: &str, password: &str) {
    if unlock(app, actor, id, password).is_err() {
        tracing::warn!("repository {id}: its new password couldn't be saved on this computer");
    }
}

/// What "Connect again" has to ask for: the keys KopiaLens never kept. Not possible where one lies deeper than a field.
fn missing_keys(repo: &Repo) -> Value {
    fn is_cut(value: &Value) -> bool {
        match value {
            Value::Object(map) => map.values().any(is_cut),
            Value::Array(list) => list.iter().any(is_cut),
            other => *other == LEFT_OUT,
        }
    }
    let storage = &repo.record["storage"];
    if storage["type"].as_str().is_none_or(|t| t.is_empty() || t == "server") {
        return json!({"possible": false, "keys": []});
    }
    let config = storage["config"].as_object().cloned().unwrap_or_default();
    let (keys, rest): (Vec<_>, Vec<_>) = config.iter().partition(|(_, v)| **v == LEFT_OUT);
    let label = |key: &str| KNOWN["key_labels"][key].as_str().unwrap_or(key).to_owned();
    json!({"possible": !rest.iter().any(|(_, v)| is_cut(v)), "keys": keys.iter().map(|(k, _)| json!({"key": k, "label": label(k)})).collect::<Vec<_>>()})
}

/// Makes a lost connection file again, at its old place and from what KopiaLens kept, so that the repository keeps its
/// number and its index.
fn reconnect(app: &App, actor: &str, id: &str, password: &str, keys: &Map<String, Value>) -> Done<Value> {
    let repo = needed(app, id)?;
    if repo.kind != "kopia" || repo.demo {
        return Err(format!("unknown repo: {id}").into());
    }
    if password.trim().is_empty() {
        return Err("Enter the repository password.".into());
    }
    let file = coexist::connection_file(&repo);
    if file.is_file() {
        return Err("The connection file is there. Use Check to see what's wrong.".into());
    }
    let needs = missing_keys(&repo);
    if needs["possible"] != true {
        return Err("KopiaLens didn't keep everything this storage needs. Remove this repository and add it again.".into());
    }
    let mut storage = repo.record["storage"].clone();
    for key in needs["keys"].as_array().into_iter().flatten().filter_map(|k| k["key"].as_str()) {
        storage["config"][key] = json!(keys.get(key).and_then(Value::as_str).unwrap_or_default());
    }
    let text = |e: std::io::Error| Failed::Said(e.to_string());
    fs::create_dir_all(file.parent().unwrap_or(&file)).map_err(text)?;
    let given = PathBuf::from(format!("{}.reconnect.json", file.display()));
    fs::write(&given, json!({"storage": {"type": storage["type"], "config": storage["config"]}}).to_string()).map_err(text)?;
    let args = words(&["repository", "connect", "from-config", "--file", &given.display().to_string(), "--no-check-for-updates"]);
    let said = tell(app, Some(&file), &args, Some(password), &[], None, OPEN);
    let _ = fs::remove_file(&given);
    app.own.audit.write(
        actor,
        Entry { event: "executed", action: "repo-reconnect", repo: Some(id), summary: json!({"ok": said.is_ok()}), code: Some(i64::from(said.code)), ..Entry::default() },
    );
    if !said.is_ok() {
        remove_files(&file);
        return Err(Some(last_words(&said.err)).filter(|r| !r.is_empty()).unwrap_or_else(|| NOT_OPENED.into()).into());
    }
    let unique = status_of(app, Some(&file)).and_then(|s| s["uniqueIDHex"].as_str().map(str::to_owned)).unwrap_or_default();
    if repo.record["unique_id"].as_str().is_some_and(|known| !known.is_empty() && !unique.is_empty() && known != unique) {
        disconnect(app, &file);
        remove_files(&file);
        return Err("That storage now holds a different repository. Remove this one and add it again.".into());
    }
    tracing::info!("repository {id}: its connection file was made again");
    crate::recovery::learned(app, id, password, true);
    Ok(json!({"ok": true, "status": probe(app, None, Some(id))?}))
}

/// Makes a connection anew from the content of one that was lost with another disk, in KopiaLens's own folder, so that the
/// repository keeps its number and its index. One that is there already stays.
pub fn put_back(app: &App, id: &str, content: &Value, password: &str) -> Result<(), String> {
    let said = |e: Failed| match e {
        Failed::Said(text) => text,
        _ => NOT_OPENED.into(),
    };
    let repo = needed(app, id).map_err(said)?;
    let there = read_connection(&coexist::connection_file(&repo));
    if storage_key(&there).is_some_and(|k| Some(k) == storage_key(content)) {
        return Ok(());
    }
    let file = new_file(app, id, "data", "").map_err(said)?;
    let text = |e: std::io::Error| e.to_string();
    fs::create_dir_all(own_folder(app)).map_err(text)?;
    let given = PathBuf::from(format!("{}.reconnect.json", file.display()));
    let args = match content["apiServer"]["url"].as_str().filter(|u| !u.is_empty()) {
        Some(url) => {
            let mut args = words(&["repository", "connect", "server", "--url", url, "--no-check-for-updates"]);
            if let Some(print) = content["apiServer"]["serverCertFingerprint"].as_str().filter(|p| !p.is_empty()) {
                args.extend(words(&["--server-cert-fingerprint", print]));
            }
            for (flag, name) in [("--override-username", "username"), ("--override-hostname", "hostname")] {
                if let Some(value) = content[name].as_str().filter(|v| !v.is_empty()) {
                    args.extend(words(&[flag, value]));
                }
            }
            args
        }
        None => {
            files::save(&given, json!({"storage": content["storage"]}).to_string().as_bytes()).map_err(text)?;
            words(&["repository", "connect", "from-config", "--file", &given.display().to_string(), "--no-check-for-updates"])
        }
    };
    let done = tell(app, Some(&file), &args, Some(password), &[], None, OPEN);
    let _ = fs::remove_file(&given);
    app.own
        .audit
        .write("KopiaLens", Entry { event: "executed", action: "repo-reconnect", repo: Some(id), summary: json!({"ok": done.is_ok(), "from": "copy"}), ..Entry::default() });
    if !done.is_ok() {
        remove_files(&file);
        return Err(Some(last_words(&done.err)).filter(|r| !r.is_empty()).unwrap_or_else(|| NOT_OPENED.into()));
    }
    let status = status_of(app, Some(&file));
    let unique = status.as_ref().and_then(|s| s["uniqueIDHex"].as_str()).unwrap_or_default();
    if repo.record["unique_id"].as_str().is_some_and(|known| !known.is_empty() && !unique.is_empty() && known != unique) {
        disconnect(app, &file);
        remove_files(&file);
        return Err("That storage now holds a different repository.".into());
    }
    coexist::carry_over(content, &file);
    app.repos.set(id, vec![("config_file", json!(file))])?;
    capture(app, id, status);
    app.forget_listing(id);
    tracing::info!("repository {id}: its connection was made again from the copy");
    Ok(())
}

/// What moving a connection file into KopiaLens's folder would do, and who else uses it.
fn move_preview(app: &App, id: &str) -> Done<Value> {
    let repo = needed(app, id).ok().filter(|r| r.kind == "kopia" && !r.demo).ok_or("This repository has no kopia connection file.")?;
    let file = coexist::connection_file(&repo);
    if !file.is_file() {
        return Err("The connection file is missing. Use Check connection first.".into());
    }
    let mut users = coexist::view(app, &repo).others_on(&file);
    if let Some(other) = shared_with(&file).filter(|o| !users.contains(o)) {
        users.push(other);
    }
    let is_ours = is_own(app, &repo);
    Ok(
        json!({"repo": id, "from": file, "to": new_file(app, id, "data", "")?, "ours": is_ours, "default": file.file_name().is_some_and(|n| n == "repository.config"), "used_by": users}),
    )
}

/// Makes a connection of KopiaLens's own out of the one in use. `move` also renames the old one, so that the other app
/// doesn't load it at its next start.
fn take(app: &App, actor: &str, id: &str, mode: &str, password: &str) -> Done<Value> {
    if mode != "move" && mode != "copy" {
        return Err("unknown mode".into());
    }
    let preview = move_preview(app, id)?;
    if preview["ours"] == true {
        return Err("This connection file is already in KopiaLens's folder.".into());
    }
    if password.trim().is_empty() {
        return Err("Enter the repository password.".into());
    }
    let place = |name: &str| PathBuf::from(preview[name].as_str().unwrap_or_default());
    let (from, to) = (place("from"), place("to"));
    fs::create_dir_all(own_folder(app)).map_err(|e| Failed::Said(e.to_string()))?;
    let args = words(&["repository", "connect", "from-config", "--file", &from.display().to_string(), "--no-check-for-updates"]);
    let said = tell(app, Some(&to), &args, Some(password), &[], None, OPEN);
    if !said.is_ok() {
        remove_files(&to);
        return Err(Some(last_words(&said.err)).filter(|r| !r.is_empty()).unwrap_or_else(|| "kopia couldn't open the repository with that password.".into()).into());
    }
    coexist::carry_over(&read_connection(&from), &to);
    let mut facts = vec![("config_file", json!(to))];
    if mode == "move" {
        if let Err(e) = files::replace(&from, Path::new(&format!("{}{MOVED}", from.display()))) {
            disconnect(app, &to);
            remove_files(&to);
            return Err(format!("Couldn't rename the old connection file: {e}").into());
        }
        facts.push(("engine_moved_from", json!(from)));
    }
    app.repos.set(id, facts).map_err(Failed::Said)?;
    let summary = json!({"mode": mode, "from": from, "to": to});
    app.own.audit.write(actor, Entry { event: "executed", action: "repo-take-connection", repo: Some(id), summary, ..Entry::default() });
    app.engine.restart(id, "connection file changed");
    crate::recovery::learned(app, id, password, true);
    let mut out = shown(app, id)?;
    out["to"] = json!(to);
    Ok(out)
}

/// Switches kopia's own read-only connection. It opens the repository, so its storage has to be reachable.
fn set_read_only(app: &App, actor: &str, id: &str, on: bool, may_share: bool) -> Done<Value> {
    let repo = needed(app, id).ok().filter(|r| r.kind == "kopia").ok_or_else(|| format!("unknown kopia repository: {id}"))?;
    if repo.demo {
        return Err("Sample data has no kopia connection.".into());
    }
    let file = coexist::connection_file(&repo);
    if !file.is_file() {
        return Err(format!("config file not found: {}", file.display()).into());
    }
    if app.is_kopia_read_only(&repo) == on {
        return shown(app, id);
    }
    let other = shared_with(&file);
    if let Some(other) = other.filter(|_| on && !may_share) {
        return Err(Failed::Shared(other));
    }
    let said = tell(app, Some(&file), &words(&["repository", "set-client", if on { "--read-only" } else { "--read-write" }]), None, &[], None, OPEN);
    let summary = json!({"on": on, "ok": said.is_ok(), "shared": other.unwrap_or_default()});
    app.own.audit.write(actor, Entry { event: "executed", action: "repo-readonly", repo: Some(id), summary, code: Some(i64::from(said.code)), ..Entry::default() });
    if !said.is_ok() {
        return Err(Some(said.reason()).filter(|r| !r.is_empty()).unwrap_or_else(|| "kopia could not change the connection.".into()).into());
    }
    app.engine.wake();
    shown(app, id)
}

// ---- removing

/// Whether a name in the data folder belongs to one repository: `repo1`, `churn_repo1_30d.json`, but not `repo12`.
fn belongs_to(name: &str, id: &str) -> bool {
    let word = format!("repo{id}");
    name.match_indices(&word).any(|(at, _)| {
        let (before, after) = (name[..at].chars().next_back(), name[at + word.len()..].chars().next());
        before.is_none_or(|c| c == '_') && after.is_none_or(|c| c == '.' || c == '_')
    })
}

/// Every file and folder KopiaLens made for a repository, by the number in its name.
fn own_files(app: &App, id: &str) -> Vec<PathBuf> {
    let data = &app.own.data;
    let mut out: Vec<PathBuf> = [data.clone(), data.join("cache"), data.join("policy-backups"), data.join("runs"), data.join("engine"), data.join("engine").join("answers")]
        .iter()
        .flat_map(|f| fs::read_dir(f).into_iter().flatten().flatten())
        .filter(|e| belongs_to(&e.file_name().to_string_lossy(), id))
        .map(|e| e.path())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn size_of(path: &Path) -> u64 {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => fs::read_dir(path).into_iter().flatten().flatten().map(|e| size_of(&e.path())).sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn removal_preview(app: &App, id: &str) -> Done<Value> {
    let repo = needed(app, id)?;
    let listed = |paths: Vec<PathBuf>| paths.iter().map(|p| json!({"path": app.shown_path(p), "bytes": size_of(p)})).collect::<Vec<_>>();
    let files = listed(own_files(app, id));
    let own = repo.config_file.as_deref().filter(|f| !f.is_empty()).map(Path::new).filter(|f| is_made_here(app, f));
    Ok(json!({
        "repo": id, "name": repo.record["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(id), "paths": files.iter().map(|f| f["path"].clone()).collect::<Vec<_>>(),
        "bytes": files.iter().filter_map(|f| f["bytes"].as_u64()).sum::<u64>(), "files": files, "config_file": repo.record["config_file"], "managed_config": own.is_some(),
        "config_files": listed(own.map(siblings).unwrap_or_default()), "kopia_repository_untouched": true,
    }))
}

/// Takes a number out of the files that remember something about every repository.
fn forget(app: &App, id: &str) -> Vec<&'static str> {
    let mut cleaned = vec![];
    for (name, parts) in [("bg_worker_state.json", &["nightly", "attempts", "success", "errors"][..]), ("repo_size_history.json", &[])] {
        let file = app.own.data.join(name);
        let Some(mut all) = app.own.vault.read_json(&file) else { continue };
        let mut has_changed = false;
        let mut drop_from = |value: Option<&mut Value>| has_changed |= value.and_then(Value::as_object_mut).is_some_and(|m| m.shift_remove(id).is_some());
        if parts.is_empty() {
            drop_from(Some(&mut all));
        }
        parts.iter().for_each(|p| drop_from(all.get_mut(*p)));
        if has_changed && app.own.vault.write_json(&file, &all) {
            cleaned.push(name);
        }
    }
    if crate::scheduler::forget(app, id) {
        cleaned.push("reindex_pending.json");
    }
    cleaned
}

/// Removes a repository from KopiaLens, with everything it made for it. The repository itself isn't touched, and a
/// connection somebody else made isn't either.
fn remove(app: &App, actor: &str, id: &str, with_connection: bool) -> Done<Value> {
    let repo = needed(app, id)?;
    if app.passes.is_running(id) {
        return Err(format!("repo {id} is being indexed right now - wait for the pass to finish").into());
    }
    // First the list: files that are gone must not leave an entry behind
    let gone = app.repos.change(|all| {
        let highest = id.parse::<u64>().map_or(0, |n| n + 1);
        all["next_id"] = json!(number(&all["next_id"]).max(highest));
        if let Some(list) = all["repos"].as_array_mut() {
            list.retain(|r| id_of(r) != id);
        }
        Ok(())
    });
    gone.map_err(|e| format!("could not save the repository list ({e}) - nothing was removed"))?;
    app.engine.restart(id, "the repository was removed");
    crate::recovery::forget(app, id);
    let is_closed = app.indexes.close(id);
    app.forget_listing(id);
    let (mut removed, mut failed) = (vec![], vec![]);
    for path in own_files(app, id) {
        match if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) } {
            Ok(()) => removed.push(path),
            Err(e) => {
                tracing::warn!("repository {id}: {} couldn't be deleted: {e}", path.display());
                failed.push(json!({"path": path, "error": e.to_string()}));
            }
        }
    }
    let cleaned = forget(app, id);
    let own = repo.config_file.as_deref().filter(|f| !f.is_empty()).map(PathBuf::from).filter(|f| with_connection && is_made_here(app, f));
    if let Some(file) = &own {
        if ["created", "connected"].iter().any(|s| repo.record["source"] == *s) {
            disconnect(app, file);
        }
        remove_files(file);
    }
    let deleted = own.map(|f| f.display().to_string()).unwrap_or_default();
    let generations = json!({"closed": u8::from(is_closed), "busy": 0});
    let summary = json!({
        "name": repo.record["name"], "removed": removed.len(), "failed": failed.len(), "config_deleted": deleted, "state_cleaned": cleaned, "generations_closed": generations["closed"], "generations_busy": 0,
    });
    app.own.audit.write(actor, Entry { event: "executed", action: "repo-remove", repo: Some(id), summary, ..Entry::default() });
    tracing::info!("repository {id} was removed");
    Ok(json!({"ok": true, "repo": id, "removed": removed, "failed": failed, "state_cleaned": cleaned, "config_deleted": deleted, "generations": generations}))
}

// ---- what a repository holds

fn contents(app: &App, id: &str) -> Done<Value> {
    needed(app, id)?;
    let listing = app.listing(id).map_err(|e| Failed::Said(e.sentence()))?;
    let (mut hosts, mut newest, mut count) = (std::collections::BTreeSet::new(), "", 0);
    for (key, snapshots) in &listing.sources {
        count += snapshots.len();
        if let Some(host) = key.split_once(':').and_then(|(who, _)| who.split_once('@')).map(|(_, host)| host).filter(|h| !h.is_empty()) {
            hosts.insert(host);
        }
        newest = snapshots.iter().map(|s| if s.end.is_empty() { s.start.as_str() } else { s.end.as_str() }).fold(newest, |a, b| a.max(b));
    }
    Ok(json!({"repo": id, "snapshots": count, "sources": listing.sources.len(), "hosts": hosts.len(), "newest": newest, "estimate": crate::estimates::of(&listing)}))
}

// ---- the routes

/// Does something slow with a repository named in the address, and answers with what came of it.
async fn with_repo(app: Shared, asked: &Asked, work: impl FnOnce(&App, &str, &str) -> Done<Value> + Send + 'static) -> Answer {
    ours(&app)?;
    let (id, actor) = (asked.part("repo"), asked.caller().actor);
    answer(apart(move || work(&app, &actor, &id)).await?)
}

pub async fn providers(app: Shared, _: Asked) -> Answer {
    let (user, host) = usual_identity();
    let mut all = KNOWN["providers"].clone();
    for provider in all.as_array_mut().into_iter().flatten() {
        if let Some(p) = provider.as_object_mut() {
            p.shift_remove("command");
        }
        for field in provider["fields"].as_array_mut().into_iter().flatten() {
            match field["identity"].as_str() {
                Some("username") => field["placeholder"] = json!(user),
                Some("hostname") => field["placeholder"] = json!(host),
                _ => {}
            }
        }
    }
    sent(json!({"providers": all, "config_location": usual_place(&app), "kopia_folder_ok": !host::in_container(), "format_choices": KNOWN["format_choices"]}))
}

pub async fn detect(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let searches = q.text("folders").is_none() || q.yes("folders");
    q.checked()?;
    let folder = if app.is_demo { app.sample_config_folder() } else { coexist::kopia_folder().unwrap_or_default().display().to_string() };
    sent(apart(move || json!({"dir": folder, "configs": found(&app), "container": attached(&app, searches)})).await?)
}

/// The repositories in the folders attached to a container. A big or sleeping share can take seconds.
pub async fn detect_folders(app: Shared, _: Asked) -> Answer {
    sent(apart(move || attached(&app, true)).await?)
}

pub async fn check(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (file, repo) = (b.text("config_file"), b.text("repo"));
    b.checked()?;
    answer(apart(move || probe(&app, file.map(PathBuf::from), repo.as_deref())).await?)
}

fn about(b: &mut crate::asked::Body) -> About {
    About { name: b.text_or_empty("name"), short_name: b.text_or_empty("short_name"), counts: b.value.get("counts_as_backup").is_none() || b.yes("counts_as_backup") }
}

async fn from_form(app: Shared, asked: Asked, verb: &'static str) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let form = Form {
        kind: b.needed("provider"),
        fields: Value::Object(b.map("fields")),
        password: b.text_or_empty("password"),
        about: about(&mut b),
        allows_duplicate: b.yes("allow_duplicate"),
        place: b.text_or_empty("config_location"),
        folder: b.text_or_empty("config_folder"),
        options: if verb == "create" { Value::Object(b.map("options")) } else { json!({}) },
    };
    b.checked()?;
    let actor = asked.caller().actor;
    answer(apart(move || establish(&app, &actor, verb, &form)).await?)
}

pub async fn connect(app: Shared, asked: Asked) -> Answer {
    from_form(app, asked, "connect").await
}

pub async fn create(app: Shared, asked: Asked) -> Answer {
    from_form(app, asked, "create").await
}

pub async fn attach_existing(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (file, about, may) = (b.text("config_file").unwrap_or_default(), about(&mut b), b.yes("allow_duplicate"));
    b.checked()?;
    let actor = asked.caller().actor;
    answer(apart(move || attach(&app, &actor, &file, &about, may)).await?)
}

pub async fn give_password(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let password = b.text_or_empty("password");
    b.checked()?;
    with_repo(app, &asked, move |app, actor, id| unlock(app, actor, id, &password)).await
}

pub async fn connect_again(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (password, keys) = (b.text_or_empty("password"), b.map_of_texts("keys"));
    b.checked()?;
    with_repo(app, &asked, move |app, actor, id| reconnect(app, actor, id, &password, &keys)).await
}

pub async fn preview_move(app: Shared, asked: Asked) -> Answer {
    with_repo(app, &asked, |app, _, id| move_preview(app, id)).await
}

pub async fn take_over(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (mode, password) = (b.text("mode").unwrap_or_else(|| "move".into()), b.text_or_empty("password"));
    b.checked()?;
    with_repo(app, &asked, move |app, actor, id| take(app, actor, id, &mode, &password)).await
}

pub async fn read_only(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    if b.value.get("on").is_none() {
        b.needed("on");
    }
    let (on, may_share) = (b.yes("on"), b.yes("shared_ok"));
    b.checked()?;
    with_repo(app, &asked, move |app, actor, id| set_read_only(app, actor, id, on, may_share)).await
}

pub async fn summary(app: Shared, asked: Asked) -> Answer {
    with_repo(app, &asked, |app, _, id| contents(app, id)).await
}

pub async fn edit(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let mut new: Vec<(&'static str, Value)> = vec![];
    for name in ["name", "short_name"] {
        if b.value.get(name).is_some_and(|v| !v.is_null()) {
            new.push((name, json!(b.text_or_empty(name))));
        }
    }
    if b.value.get("counts_as_backup").is_some_and(|v| !v.is_null()) {
        new.push(("counts_as_backup", json!(b.yes("counts_as_backup"))));
    }
    b.checked()?;
    let work = move |app: &App, _: &str, id: &str| {
        needed(app, id)?;
        app.repos.set(id, new).map_err(Failed::Said)?;
        shown(app, id)
    };
    with_repo(app, &asked, work).await
}

pub async fn preview_removal(app: Shared, asked: Asked) -> Answer {
    with_repo(app, &asked, |app, _, id| removal_preview(app, id)).await
}

pub async fn remove_repository(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (is_sure, with_connection) = (q.yes("confirm"), q.yes("delete_config"));
    q.checked()?;
    if !is_sure {
        return Err(Refusal::bad("Removing a repo needs confirm=true (see remove-preview first)."));
    }
    with_repo(app, &asked, move |app, actor, id| remove(app, actor, id, with_connection)).await
}

// ---- which kopia

/// Every kopia on this computer with its version. Starts each of them once, because somebody asked.
pub async fn programs(app: Shared, _: Asked) -> Answer {
    let work = move || {
        app.programs.ask_version(&app.own.settings);
        let mut out = app.programs.shown(&app.own.settings, app.is_demo);
        if !app.is_demo {
            out["searched"] = app.programs.searched(&app.own.settings);
        }
        out["found"] = json!(app.programs.inventory(&app.own.settings));
        out
    };
    sent(apart(work).await?)
}

/// Chooses a kopia, after making sure that it is one. An empty path goes back to finding it.
pub async fn choose_program(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let path = b.text_or_empty("path").trim().to_owned();
    b.checked()?;
    let actor = asked.caller().actor;
    let work = move || -> Done<Value> {
        let mut path = path;
        if !path.is_empty() {
            crate::programs::check(Path::new(&path))?;
            path = std::path::absolute(&path).map(|p| p.display().to_string()).unwrap_or(path);
        }
        let before = app.own.settings.all();
        app.own.settings.set([("kopia_path".to_owned(), json!(path))]).map_err(|e| Failed::Said(e.to_string()))?;
        crate::keeping::note_changes(&app, &actor, &before);
        app.programs.forget();
        app.programs.ask_version(&app.own.settings);
        let out = app.programs.shown(&app.own.settings, app.is_demo);
        if out["available"] == true { Ok(out) } else { Err(out["detail"].as_str().unwrap_or("kopia was not found.").into()) }
    };
    answer(apart(work).await?)
}

/// What a storage that is a folder tells by itself, if it is the one that is known. `None`: kopia has to say.
fn told_by_folder(repo: &Repo) -> Option<Value> {
    let folder = storage_file::folder(repo)?;
    let known = &repo.record["storage"];
    let is_known = known["type"] == "filesystem" && known["config"]["path"].as_str().map(Path::new) == Some(folder.as_path());
    let unique = storage_file::unique_in(&folder).filter(|u| is_known && repo.record["unique_id"] == u.as_str())?;
    let (all, free) = crate::host::space(&folder)?;
    Some(json!({"uniqueIDHex": unique, "volume": {"capacity": all, "available": free}}))
}

/// Looks at every storage once a day and at the start, beside everything else. kopia is asked where only it can tell.
pub fn look_at_storages(app: &App) {
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo) {
        if !coexist::connection_file(repo).is_file() {
            continue;
        }
        let is_folder = storage_file::of(repo) == storage_file::Storage::Folder;
        if is_folder && storage_file::folder(repo).is_some_and(|f| !f.exists()) {
            continue;
        }
        let told = if is_folder { told_by_folder(repo) } else { None };
        capture(app, &repo.id, told.or_else(|| status_of(app, repo.config_file.as_deref().filter(|f| !f.is_empty()).map(Path::new))));
    }
}
