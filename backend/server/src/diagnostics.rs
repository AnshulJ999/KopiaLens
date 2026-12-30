//! The report about problems: what support needs to see, without what is private unless somebody chooses otherwise.
//!
//! Paths, names of people and computers, addresses, and mail addresses become short marks made with this install's own
//! id, so that the same folder reads the same in two reports of one person. Passwords, keys, and licences are never in it.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use axum::http::{HeaderValue, header};
use axum::response::IntoResponse;
use fancy_regex::{Captures, Regex};
use hmac::{Hmac, KeyInit, Mac};
use kopialens_state::licences::State;
use kopialens_state::random;
use kopialens_state::settings::truth;
use serde_json::{Map, Value, json};
use sha2::Sha256;

use crate::asked::Asked;
use crate::help::apart;
use crate::overview::storage_of;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, checkin, exports, host, sent, web};

const SECTIONS: [&str; 6] = ["problems", "app_log", "index_logs", "history", "settings", "kopia_status"];
const LOG_LINES: usize = 1500;
const INDEX_LOG_LINES: usize = 300;
const HISTORY: usize = 300;
const JOBS: usize = 100;
const KINDS_OF_PROBLEMS: usize = 300;
const FAILED_RUNS: usize = 3;
/// A storage that can't be reached mustn't hold the report up for longer.
const STATUS_LIMIT: Duration = Duration::from_secs(20);

#[allow(clippy::expect_used)]
pub fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of this file")
}

// ---- hiding what is private

struct Mask {
    salt: String,
    /// The names of the person and the computer.
    words: Vec<(&'static str, Regex)>,
}

/// What looks private, in the order it is replaced.
static PRIVATE: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        ("email", r"[\w.+-]+@[\w-]+\.[\w.-]+"),
        ("url", r#"https?://[^\s"'<>]+"#),
        // The user and the computer of a source, `user@computer:path`
        ("user", r"[\w.-]+(?=@[\w.-]+:)"),
        ("host", r"(?<=@)[\w.-]+(?=:)"),
        // Windows paths, with spaces, and with doubled separators as escaped text has them
        ("path", r#"\b[A-Za-z]:\\{1,2}(?:[^\\\r\n"'<>|:*?]+\\{0,2})*"#),
        ("path", r#"\\\\[^\s"'<>|]+"#),
        ("path", r#"(?<![\w:/.])/(?!api/|static/|v1/|health\b)(?:[^/\s"'<>|]+/)+[^\s"'<>|]*"#),
        // Backblaze's versions have four numbers too
        ("ip", r"(?<![/\w.])(?<![Vv]ersion )(?<![Vv]ersion: )(?<![Vv]ersion=)(?<!\(newest )(?!127\.0\.0\.1\b)(?!0\.0\.0\.0\b)(?:\d{1,3}\.){3}\d{1,3}\b"),
        // IPv6 needs "::" or at least six groups, so that a time of day never fits
        (
            "ip",
            r"(?<![\w:.])(?!::1?(?![\w:]))(?:(?:[0-9A-Fa-f]{1,4}:)*[0-9A-Fa-f]{0,4}::(?:[0-9A-Fa-f]{1,4}:)*[0-9A-Fa-f]{0,4}|(?:[0-9A-Fa-f]{1,4}:){5,7}[0-9A-Fa-f]{1,4})(?:/\d{1,3})?(?![\w:])",
        ),
    ]
    .into_iter()
    .map(|(kind, text)| (kind, pattern(text)))
    .collect()
});

impl Mask {
    fn new(app: &App) -> Mask {
        let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
        let computer = gethostname::gethostname().to_string_lossy().into_owned();
        let words = [("user", user), ("host", computer)].into_iter().filter(|(_, w)| w.chars().count() >= 3);
        Mask {
            salt: app.own.install_id().unwrap_or_else(|| random::hex(16)),
            words: words.filter_map(|(k, w)| Some((k, Regex::new(&format!("(?i){}", fancy_regex::escape(&w))).ok()?))).collect(),
        }
    }

    fn mark(&self, kind: &str, value: &str) -> String {
        let mut code = [0; 32];
        if let Ok(mut hash) = <Hmac<Sha256> as KeyInit>::new_from_slice(self.salt.as_bytes()) {
            hash.update(value.to_lowercase().as_bytes());
            code = hash.finalize().into_bytes().into();
        }
        format!("<{kind}-{:02x}{:02x}{:02x}>", code[0], code[1], code[2])
    }

    /// A text that a pattern can't be tried on to its end is left out rather than sent as it is.
    fn text(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (kind, pattern) in PRIVATE.iter().chain(&self.words) {
            out = match pattern.try_replacen(&out, 0, |found: &Captures<str>| self.mark(kind, found.get(0).map_or("", |m| m.as_str()))) {
                Ok(done) => done.into_owned(),
                Err(e) => return format!("(left out: {e})"),
            };
        }
        out
    }

    /// Every text in JSON, the names of fields too.
    fn value(&self, value: &Value) -> Value {
        // Typed or named by a person: replaced as a whole, whatever it looks like
        const TYPED: [(&str, &str); 6] =
            [("query", "text"), ("filename", "name"), ("actor", "user"), ("allowed_hosts", "host"), ("trusted_proxies", "ip"), ("access_addresses", "ip")];
        match value {
            Value::Object(map) => {
                let field = |(name, value): (&String, &Value)| {
                    let typed = TYPED.iter().find(|(n, _)| n == name).map(|(_, kind)| *kind);
                    match (typed, value) {
                        (Some(kind), Value::String(t)) if !t.is_empty() && t != "admin" => (name.clone(), json!(self.mark(kind, t))),
                        (Some(kind), Value::Array(list)) => {
                            (name.clone(), list.iter().map(|v| v.as_str().filter(|t| !t.is_empty()).map_or_else(|| v.clone(), |t| json!(self.mark(kind, t)))).collect())
                        }
                        _ => (self.text(name), self.value(value)),
                    }
                };
                Value::Object(map.iter().map(field).collect())
            }
            Value::Array(list) => list.iter().map(|v| self.value(v)).collect(),
            Value::String(text) => json!(self.text(text)),
            other => other.clone(),
        }
    }
}

// ---- the parts

fn licence_lines(app: &App) -> Vec<String> {
    let licence = app.licences.current();
    let name = licence.state.name();
    let plan = if licence.plan.is_empty() { "pro" } else { &licence.plan };
    let mut out = vec![format!("Licence: {}", if licence.state == State::Active { format!("Pro ({plan})") } else { "Free".into() }), format!("Licence state: {name}")];
    if licence.state != State::None {
        out.push(format!("Licence id: {}", licence.id));
        out.push(format!("Licence source: {}", licence.source));
        out.push(format!("Licence expires: {}", licence.expires.map_or("never".into(), |e| e.to_string())));
        out.push(format!("Licence covers updates through: {}", licence.through.map_or("all versions".into(), |v| v.to_string())));
    }
    out
}

fn local(at: f64, form: &str) -> String {
    let time = jiff::Timestamp::from_microsecond((at * 1e6) as i64).unwrap_or_default();
    jiff::tz::TimeZone::system().to_datetime(time).strftime(form).to_string()
}

fn system_lines(app: &App) -> Vec<String> {
    let commit = option_env!("KOPIALENS_COMMIT").map(|c| format!(" (commit {c})")).unwrap_or_default();
    let processors = std::thread::available_parallelism().map_or(1, usize::from);
    let mut out = vec![
        format!("KopiaLens version: {}{commit}", checkin::version_shown(app)),
        format!("Install type: {}", checkin::kind_of_install()),
        format!("OS: {} {}", sysinfo::System::name().unwrap_or_default(), sysinfo::System::os_version().unwrap_or_default()),
        format!("CPU: {} x{processors}", std::env::consts::ARCH),
    ];
    if let Some(memory) = Some(host::memory()).filter(|m| *m > 0) {
        out.push(format!("Memory: {} MB{}", memory >> 20, if host::is_memory_limited() { " (container limit)" } else { "" }));
    }
    if let Some(free) = host::free_space(&app.own.data) {
        out.push(format!("Free disk (data folder): {} GB", free >> 30));
    }
    let kopia = app.programs.shown(&app.own.settings, app.is_demo);
    let word = |name: &str, other: &str| kopia[name].as_str().filter(|t| !t.is_empty()).unwrap_or(other).to_owned();
    out.push(format!("Kopia: {} ({})", word("version", "not found"), word("source", "unknown")));
    out.push(format!("HTTPS certificates: {}", web::trusts()));
    for (what, failure) in app.failures.all() {
        let about = if failure.is_about_https { ", certificate" } else { "" };
        out.push(format!("Last {what} failure ({}{about}): {}", local(failure.at, "%Y-%m-%d %H:%M"), failure.error));
    }
    out.push(format!("Encryption: {}", app.own.vault.level().name()));
    out.push(format!("Access: {}", app.own.reach.access().name()));
    out
}

fn repository_lines(app: &App) -> Vec<String> {
    let mut out = vec![];
    for repo in &app.repos.list().all {
        if repo.kind != "kopia" {
            out.push(format!("Repository {}: {}", repo.id, repo.kind));
            if repo.kind == "backblaze" {
                out.extend(crate::backblaze::for_report(app));
            }
            continue;
        }
        let storage = storage_of(app, repo);
        let mut line = format!("Repository {}: kopia, storage {}", repo.id, storage["type"].as_str().filter(|t| !t.is_empty()).unwrap_or("unknown"));
        if app.kopia.connection(repo).is_through_server {
            line.push_str(", through a kopia server");
        }
        if repo.demo {
            line.push_str(", sample data");
        }
        let runs = app.own.vault.last_lines(&app.own.data.join("runs").join(format!("repo{}.jsonl", repo.id)), 200);
        let runs: Vec<Value> = runs.iter().rev().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let word = |run: &Value, name: &str| run[name].as_str().unwrap_or("?").to_owned();
        if let Some(run) = runs.first() {
            line.push_str(&format!(
                ", last index {} {} ({}, {:.0} s)",
                word(run, "ts"),
                if truth(&run["ok"]) { "ok" } else { "failed" },
                word(run, "trigger"),
                run["elapsed"].as_f64().unwrap_or(0.0)
            ));
        }
        out.push(line);
        let space = &repo.record["capacity"];
        if let Some(all) = space["capacity"].as_u64().filter(|c| *c > 0) {
            out.push(format!("  Storage: {} GB free of {} GB", space["available"].as_u64().unwrap_or(0) >> 30, all >> 30));
        }
        let counts = app.wait(app.ask(&repo.id, |index, _| Ok((index.snapshots.id.len(), index.sources.len(), index.rows.object.len()))));
        if let Ok((snapshots, sources, files)) = counts {
            out.push(format!("  Index: {snapshots} snapshots, {sources} sources, {files} files"));
        }
        for run in runs.iter().filter(|r| !truth(&r["ok"])).take(FAILED_RUNS) {
            let why = [&run["reason"], &run["errors"]].into_iter().find(|w| truth(w)).map_or("?".into(), |w| w.as_str().map_or_else(|| w.to_string(), str::to_owned));
            out.push(format!("  Failed index {} ({}): {}", word(run, "ts"), word(run, "trigger"), why.chars().take(300).collect::<String>()));
        }
    }
    out
}

fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    ["password", "hash", "secret", "token", "key", "salt", "cert"].iter().any(|w| name.contains(w))
}

fn changed_settings(app: &App, mask: Option<&Mask>) -> Vec<String> {
    let (now, usual) = (app.own.settings.all(), app.own.settings.defaults());
    let show = |name: &str, value: &Value| {
        if is_secret(name) {
            return "(set)".to_owned();
        }
        let one = Map::from_iter([(name.to_owned(), value.clone())]);
        let value = mask.map_or(value.clone(), |m| m.value(&one.into())[name].clone());
        value.as_str().map_or_else(|| value.to_string(), str::to_owned)
    };
    let names = |a: &Value, b: &Value| {
        let mut all: Vec<String> = [a, b].into_iter().filter_map(Value::as_object).flat_map(|m| m.keys().cloned()).collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let mut out = vec![];
    for name in names(&now, usual) {
        let (own, other) = (&now[&name], &usual[&name]);
        if own.is_object() && other.is_object() {
            for part in names(own, other).iter().filter(|p| own[p.as_str()] != other[p.as_str()]) {
                out.push(format!("  {name}.{part}: {}", show(part, &own[part.as_str()])));
            }
        } else if own != other {
            out.push(format!("  {name}: {}", show(&name, own)));
        }
    }
    out
}

/// The log of the app with its older parts, the newest first.
fn app_logs(app: &App) -> Vec<PathBuf> {
    let folder = app.own.data.join("logs").join("app");
    [folder.join("kopialens.log")].into_iter().chain((1..20).map(|i| folder.join(format!("kopialens.log.{i}")))).filter(|f| f.is_file()).collect()
}

fn index_logs(app: &App) -> Vec<(String, PathBuf)> {
    let folder = app.own.data.join("logs").join("indexing");
    let mut names: Vec<String> = fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    names.retain(|n| n.ends_with(".log"));
    names.sort_unstable();
    let short = |n: &str| n.trim_end_matches(".log").trim_start_matches("index_worker_").to_owned();
    names.into_iter().map(|n| (short(&n), folder.join(n))).collect()
}

/// Warnings and errors, equal ones together whatever numbers they hold, the latest first.
fn problems(app: &App, days: i64) -> String {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}),\d+\s+(WARNING|ERROR|CRITICAL)\s+(\S+) \| (.*)$"));
    // The log of an index run has only the time of day; its day stands where the run begins
    static RUN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^===== run started (\d{4}-\d{2}-\d{2}) "));
    static IN_RUN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\d{2}:\d{2}:\d{2})\s+(WARNING|ERROR|CRITICAL) (.*)$"));
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\d+"));
    struct Kind {
        level: String,
        place: String,
        count: usize,
        first: String,
        last: String,
        said: String,
    }
    let since = local(kopialens_state::now() - days as f64 * 86400.0, "%Y-%m-%d %H:%M:%S");
    let mut kinds: Vec<Kind> = vec![];
    let mut places = HashMap::new();
    let mut add = |time: String, level: &str, place: &str, said: &str| {
        if time < since {
            return;
        }
        let alike: String = NUMBER.replace_all(said, "#").chars().take(200).collect();
        let at = *places.entry((level.to_owned(), place.to_owned(), alike)).or_insert_with(|| {
            kinds.push(Kind { level: level.to_owned(), place: place.to_owned(), count: 0, first: time.clone(), last: time.clone(), said: said.to_owned() });
            kinds.len() - 1
        });
        let kind = &mut kinds[at];
        kind.count += 1;
        if time < kind.first {
            kind.first.clone_from(&time);
        }
        if time >= kind.last {
            kind.last = time;
            kind.said = said.to_owned();
        }
    };
    let part = |found: &Captures<str>, i: usize| found.get(i).map_or(String::new(), |m| m.as_str().to_owned());
    for file in app_logs(app) {
        for line in app.own.vault.all_lines(&file) {
            if let Ok(Some(found)) = LINE.captures(line.as_str()) {
                add(part(&found, 1), &part(&found, 2), &part(&found, 3), &part(&found, 4));
            }
        }
    }
    for (name, file) in index_logs(app) {
        let older = (1..=10).rev().map(|i| PathBuf::from(format!("{}.{i}", file.display())));
        for file in older.chain([file.clone()]).filter(|f| f.is_file()) {
            let mut day = String::new();
            for line in app.own.vault.all_lines(&file) {
                if let Ok(Some(found)) = RUN.captures(line.as_str()) {
                    day = part(&found, 1);
                } else if !day.is_empty()
                    && let Ok(Some(found)) = IN_RUN.captures(line.as_str())
                {
                    add(format!("{day} {}", part(&found, 1)), &part(&found, 2), &format!("index {name}"), &part(&found, 3));
                }
            }
        }
    }
    let head = format!("Warnings and errors since {since} ({days} day{})", if days == 1 { "" } else { "s" });
    if kinds.is_empty() {
        return format!("{head}\nNone.\n");
    }
    kinds.sort_by(|a, b| b.last.cmp(&a.last));
    let mut out = format!("{head}\n{} lines, {} kinds\n\n", kinds.iter().map(|k| k.count).sum::<usize>(), kinds.len());
    for k in kinds.iter().take(KINDS_OF_PROBLEMS) {
        out.push_str(&format!("{}x {} last {} first {} {} | {}\n", k.count, k.level, k.last, k.first, k.place, k.said.chars().take(500).collect::<String>()));
    }
    out
}

/// The end of a log, from the beginning of an entry on.
fn end_of(app: &App, file: &std::path::Path, lines: usize) -> String {
    let lines = app.own.vault.last_lines(file, lines);
    let begins = |l: &String| {
        let digits = l.bytes().take_while(u8::is_ascii_digit).count();
        (2..=4).contains(&digits) && l.as_bytes().get(digits).is_some_and(|b| b"-:".contains(b)) && l.bytes().skip(digits + 1).take(2).filter(u8::is_ascii_digit).count() == 2
    };
    let first = lines.iter().position(begins).unwrap_or(0);
    lines[first..].join("\n")
}

fn kopia_status(app: &App) -> String {
    let mut out = String::new();
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo && !app.kopia.connection(r).is_through_server) {
        let reply = app.kopia.read_within(repo, &["repository", "status", "--json"], Some(STATUS_LIMIT));
        let Some(status) = reply.ok().filter(|r| r.rc == 0).and_then(|r| serde_json::from_str::<Value>(&r.out).ok()) else {
            out.push_str(&format!("Repository {}: kopia could not read its status\n", repo.id));
            continue;
        };
        let (content, retention) = (&status["contentFormat"], &status["blobRetention"]);
        let word = |v: &Value| match v {
            Value::Null => "none".to_owned(),
            Value::String(t) if t.is_empty() => "none".into(),
            Value::String(t) => t.clone(),
            other => other.to_string(),
        };
        out.push_str(&format!(
            "Repository {}: format {}, index {}, hash {}, encryption {}, ecc {}, splitter {}, max pack {} MB, epochs {}, retention {}\n",
            repo.id,
            word(&content["version"]),
            word(&content["indexVersion"]),
            word(&content["hash"]),
            word(&content["encryption"]),
            word(&content["ecc"]),
            word(&status["objectFormat"]["splitter"]),
            content["maxPackSize"].as_u64().unwrap_or(0) >> 20,
            if truth(&content["epochParameters"]["Enabled"]) { "on" } else { "off" },
            word(&retention["mode"])
        ));
    }
    if out.is_empty() { "\n".into() } else { out }
}

fn jobs(app: &App) -> Vec<Value> {
    const KEPT: [&str; 10] = ["kind", "repo", "state", "dry", "rc", "elapsed", "total", "done", "errors", "error"];
    let shown = |job: &Value| {
        let mut row: Map<String, Value> = KEPT.iter().map(|k| ((*k).to_owned(), job[*k].clone())).collect();
        row.insert("finished".into(), json!(job["finished"].as_f64().filter(|t| *t != 0.0).map(|t| local(t, "%Y-%m-%d %H:%M:%S"))));
        if let Some(error) = job["error"].as_str() {
            row.insert("error".into(), json!(error.chars().skip(error.chars().count().saturating_sub(300)).collect::<String>()));
        }
        row.into()
    };
    app.jobs.past(app, JOBS).iter().map(shown).collect()
}

fn without_secrets(value: &Value) -> Value {
    match value {
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), if is_secret(k) && truth(v) { json!("(removed)") } else { without_secrets(v) })).collect::<Map<_, _>>().into(),
        Value::Array(list) => list.iter().map(without_secrets).collect(),
        other => other.clone(),
    }
}

// ---- the whole

struct Asks {
    sections: Vec<String>,
    is_masked: bool,
    days: i64,
    id: Option<String>,
    browser: String,
}

fn asks(asked: &Asked) -> Result<Asks, Refusal> {
    let mut q = asked.query();
    let is_masked = q.text("anonymise").is_none() || q.yes("anonymise");
    let days = match q.whole("days", 7) {
        0 => 7,
        n => n.clamp(1, 90),
    };
    q.checked()?;
    let is_id = |id: &String| id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let browser = asked.parts.headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or_default().chars().take(300).collect();
    Ok(Asks { sections: q.text_or("sections", "").split(',').map(|s| s.trim().to_owned()).collect(), is_masked, days, id: q.text("id").filter(is_id), browser })
}

/// The report's id and its files. The summary always comes first.
fn made(app: &App, asks: Asks) -> (String, Vec<(String, String)>) {
    let id = asks.id.unwrap_or_else(|| random::hex(4));
    let mask = asks.is_masked.then(|| Mask::new(app));
    let changed = changed_settings(app, mask.as_ref());
    let mut lines = vec![
        format!("KopiaLens diagnostics bundle {id}, created {}", local(kopialens_state::now(), "%Y-%m-%d %H:%M:%S")),
        format!("Anonymised: {}", if asks.is_masked { "yes" } else { "no" }),
        String::new(),
    ];
    lines.extend(licence_lines(app));
    lines.push(String::new());
    lines.extend(system_lines(app));
    if !asks.browser.is_empty() {
        lines.push(format!("Browser: {}", asks.browser));
    }
    lines.push(String::new());
    lines.extend(repository_lines(app));
    lines.push(String::new());
    lines.push(format!("Settings changed from defaults: {}", if changed.is_empty() { "none".into() } else { changed.len().to_string() }));
    lines.extend(changed);

    let wants = |name: &str| asks.sections.iter().any(|s| s == name) && SECTIONS.contains(&name);
    let mut texts = vec![("summary.txt".to_owned(), lines.join("\n") + "\n")];
    if wants("problems") {
        texts.push(("problems.txt".into(), problems(app, asks.days)));
    }
    if wants("app_log") {
        texts.push(("app-log.txt".into(), app_logs(app).first().map(|f| end_of(app, f, LOG_LINES)).unwrap_or_default()));
    }
    if wants("index_logs") {
        texts.extend(index_logs(app).iter().map(|(name, file)| (format!("index-{name}.txt"), end_of(app, file, INDEX_LOG_LINES))));
    }
    if wants("kopia_status") {
        texts.push(("kopia-status.txt".into(), kopia_status(app)));
    }
    if let Some(mask) = &mask {
        for (name, text) in &mut texts {
            *text = mask.text(text);
            if name == "summary.txt" {
                let shown = |l: &str| l.strip_prefix("Licence id: ").map_or_else(|| l.to_owned(), |id| format!("Licence id: {}", mask.mark("licence", id)));
                *text = text.lines().map(shown).collect::<Vec<_>>().join("\n") + "\n";
            }
        }
    }
    // JSON is masked before it is written: as text its separators are escaped, and paths wouldn't be seen
    let hidden = |v: &Value| mask.as_ref().map_or_else(|| v.clone(), |m| m.value(v));
    let by_line = |all: &[Value]| all.iter().map(|v| hidden(v).to_string()).collect::<Vec<_>>().join("\n");
    if wants("history") {
        texts.push(("history.jsonl".into(), by_line(&app.own.audit.last(HISTORY))));
        texts.push(("jobs.jsonl".into(), by_line(&jobs(app))));
    }
    if wants("settings") {
        texts.push(("settings.json".into(), serde_json::to_string_pretty(&hidden(&without_secrets(&app.own.settings.all()))).unwrap_or_default()));
    }
    (id, texts)
}

fn file_name(app: &App, id: &str) -> String {
    exports::name("diagnostics", id, "", "zip", exports::today(app))
}

pub async fn preview(app: Shared, asked: Asked) -> Answer {
    let asks = asks(&asked)?;
    let work = move || {
        let (id, files) = made(&app, asks);
        let name = file_name(&app, &id);
        json!({"id": id, "files": files.into_iter().map(|(n, t)| (n, json!(t))).collect::<Map<_, _>>(), "file_name": name})
    };
    sent(apart(work).await?)
}

pub async fn download(app: Shared, asked: Asked) -> Answer {
    let asks = asks(&asked)?;
    let work = move || -> Result<_, Refusal> {
        let (id, files) = made(&app, asks);
        let packed = exports::packed(files.iter().map(|(n, t)| (n.as_str(), t.as_bytes()))).map_err(|e| Refusal::failed(e.to_string()))?;
        Ok((file_name(&app, &id), packed))
    };
    let (name, packed) = apart(work).await??;
    let name = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(|e| Refusal::failed(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("application/zip")), (header::CONTENT_DISPOSITION, name)], packed).into_response())
}
