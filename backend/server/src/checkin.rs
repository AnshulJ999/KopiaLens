//! The check-in: whether there is a new version, and anonymous usage statistics where they are on. At most one request
//! a day, only while one of the two is switched on, and never from sample data. What it sends is described in
//! `docs/usage-stats.md`, which has to be kept in step.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use kopialens_state::settings::truth;
use kopialens_state::signed::is_signed;
use kopialens_state::{now, variable};
use serde_json::{Map, Value, json};

use crate::overview::{sample, storage_of};
use crate::{App, Shared, activity, host, web};

const ADDRESS: &str = "https://checkin.kopialens.com/v1/checkin";
const PROJECT: &str = "https://github.com/AnshulJ999/KopiaLens";
/// The updater's public key, as the desktop app's configuration has it.
const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVCM0Q0QjhFQTBBN0EyNEQKUldSTm9xZWdqa3M5NndIQ0pzUnhwaUpaaW1VZ0gvVFduVE9UT0hCeDFiU1RJSDUvbUlCcGQyMXcK";
const EVERY: f64 = 86400.0;
const AFTER_FAILURE: f64 = 6.0 * 3600.0;
const FIRST: Duration = Duration::from_secs(60);
/// Settings can change while the server runs, so it looks more often than it asks.
const LOOK: Duration = Duration::from_secs(3600);

/// The beginning of a request's address and the feature it stands for. The first that fits counts.
const FEATURES: [(&str, &str); 17] = [
    ("/api/search/export", "csv_export"),
    ("/api/search/breakdown", "storage_breakdown"),
    ("/api/search", "search"),
    ("/api/dashboard", "dashboard"),
    ("/api/snapshots", "snapshots"),
    ("/api/tree", "tree"),
    ("/api/churn", "churn"),
    ("/api/simulate", "simulate"),
    ("/api/stats", "repository"),
    ("/api/policies", "policies"),
    ("/api/excluded", "excluded"),
    ("/api/logs", "logs"),
    ("/api/backblaze", "backblaze"),
    ("/api/prune", "prune"),
    ("/api/delete", "delete"),
    ("/api/restore", "restore"),
    ("/api/diagnostics", "diagnostics"),
];

fn locked<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Used since the last check-in: names only, no counts and no paths. And an update the desktop app installs.
#[derive(Default)]
pub struct Checkin {
    used: Mutex<BTreeSet<&'static str>>,
    is_opened: AtomicBool,
    install: Mutex<Option<Install>>,
    is_install_wished: AtomicBool,
}

struct Install {
    state: String,
    percent: Option<i64>,
    error: Option<String>,
    at: f64,
}

impl Checkin {
    pub fn note_request(&self, path: &str) {
        // The tray asks all the time; that isn't somebody using the app
        if !path.starts_with("/api/") || path.starts_with("/api/shell") {
            return;
        }
        self.is_opened.store(true, Ordering::Relaxed);
        if let Some((_, name)) = FEATURES.iter().find(|(start, _)| path.starts_with(start)) {
            self.note(name);
        }
    }

    /// Something an address doesn't tell, such as a kind of job.
    pub fn note(&self, name: &'static str) {
        locked(&self.used).insert(name);
    }

    pub fn wish_install(&self) {
        self.is_install_wished.store(true, Ordering::Relaxed);
    }

    pub fn is_install_wished(&self) -> bool {
        self.is_install_wished.load(Ordering::Relaxed)
    }

    fn install_shown(&self) -> Value {
        locked(&self.install).as_ref().map_or(Value::Null, |i| json!({"state": i.state, "pct": i.percent, "error": i.error, "at": i.at}))
    }

    /// How far the desktop app is. Hearing from it ends the wish.
    pub fn set_install(&self, app: &App, state: &str, percent: Option<i64>, error: Option<String>) {
        const STEPS: [&str; 4] = ["waiting", "checking", "downloading", "installing"];
        self.is_install_wished.store(false, Ordering::Relaxed);
        let mut install = locked(&self.install);
        if state == "failed" {
            // The step it stopped at goes out once, with the next statistics
            let step = install.as_ref().map(|i| i.state.clone()).filter(|s| STEPS.contains(&s.as_str())).unwrap_or_else(|| "unknown".into());
            app.own.remember_checkin(vec![("update_failed_at", json!(step))]);
        }
        *install = Some(Install { state: state.to_owned(), percent, error, at: now() });
    }
}

// ---- versions

/// Orders versions as Semantic Versioning does: 1.0.0-beta.1 < 1.0.0-beta.2 < 1.0.0-rc.1 < 1.0.0.
pub fn order(version: &str) -> ([u64; 3], bool, Vec<(bool, u64, String)>) {
    let version = version.trim_start_matches(['v', 'V']).split('+').next().unwrap_or_default();
    let (core, before) = version.split_once('-').unwrap_or((version, ""));
    let mut numbers = core.split('.').map(|n| n.parse().unwrap_or(0));
    let core = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    let parts = before.split('.').filter(|p| !p.is_empty()).map(|p| p.parse().map_or_else(|_| (true, 0, p.to_owned()), |n| (false, n, String::new())));
    (core, before.is_empty(), parts.collect())
}

fn is_newer(a: Option<&str>, b: &str) -> bool {
    a.is_some_and(|a| order(a) > order(b))
}

fn own_version() -> &'static str {
    crate::version::VERSION
}

/// Newer than the newest stable version. A beta has an ordinary number, so only the last answer can tell, and it
/// stops being one when that version is released.
fn is_beta(last: &Value) -> bool {
    !order(own_version()).1 || is_newer(own_version().into(), last["stable"].as_str().unwrap_or("999999"))
}

/// The channel somebody chose, else the one this version belongs to.
fn channel_with(app: &App, last: &Value) -> &'static str {
    match app.own.settings.chosen("update_channel").as_ref().and_then(Value::as_str) {
        Some("stable") => "stable",
        Some("beta") => "beta",
        _ if is_beta(last) => "beta",
        _ => "stable",
    }
}

pub fn channel(app: &App) -> &'static str {
    channel_with(app, &app.own.checkin()["update_info"])
}

pub fn channel_is_beta(app: &App) -> bool {
    is_beta(&app.own.checkin()["update_info"])
}

/// As people see it: "1.3.0 Beta".
pub fn version_shown(app: &App) -> String {
    let is_beta = order(own_version()).1 && is_beta(&app.own.checkin()["update_info"]);
    if is_beta { format!("{} Beta", own_version()) } else { own_version().into() }
}

// ---- what is on

fn is_on(app: &App, variable_off: &str, setting: &str) -> bool {
    let is_off = variable(variable_off).is_some_and(|v| ["1", "true", "yes", "on"].contains(&v.to_lowercase().as_str()));
    let chosen = app.own.settings.get(setting);
    !is_off && (chosen.is_null() || truth(&chosen))
}

pub fn looks_for_updates(app: &App) -> bool {
    is_on(app, "KOPIALENS_NO_UPDATE_CHECK", "update_check")
}

pub fn sends_statistics(app: &App) -> bool {
    is_on(app, "KOPIALENS_NO_USAGE_STATS", "usage_stats")
}

// ---- what is sent

pub fn system() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub fn kind_of_install() -> &'static str {
    if variable("KOPIALENS_HA_INGRESS").is_some() {
        "ha_addon"
    } else if Path::new("/.dockerenv").exists() {
        "docker"
    } else if cfg!(debug_assertions) {
        "source"
    } else {
        system()
    }
}

/// The processor's family, by the name the system uses for it.
fn processor() -> &'static str {
    match (std::env::consts::ARCH, cfg!(target_os = "linux")) {
        ("x86_64", false) if cfg!(windows) => "amd64",
        ("aarch64", false) => "arm64",
        (other, _) => other,
    }
}

/// The plan in short: "Pro · Yearly" is "pro-yearly", and a subscription from the shop ends in "-sub".
fn tier(app: &App) -> String {
    let licence = app.licences.current();
    if licence.state != kopialens_state::licences::State::Active {
        return "free".into();
    }
    let words: Vec<String> = licence.plan.to_lowercase().split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    let mut tier = if words.is_empty() { "pro".into() } else { words.join("-") };
    if licence.source == "polar" && licence.is_renewable {
        tier.push_str("-sub");
    }
    tier.chars().take(30).collect()
}

fn class(size: u64, classes: &[(f64, &'static str)], most: &'static str) -> &'static str {
    classes.iter().find(|(limit, _)| (size as f64) < limit * f64::from(1 << 30)).map_or(most, |(_, name)| name)
}

fn bytes_in(folder: &Path) -> u64 {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|e| e.metadata().map_or(0, |m| if m.is_dir() { bytes_in(&e.path()) } else { m.len() })).sum()
}

pub fn payload(app: &App, with_statistics: bool) -> Value {
    let mut out = json!({"schema": 2, "version": own_version(), "install_type": kind_of_install(), "os": system(), "channel": channel(app)});
    let kept = app.own.checkin();
    if !with_statistics {
        let state = if !sends_statistics(app) {
            "off"
        } else if host::is_data_kept(&app.own.data) {
            "on"
        } else {
            "waiting"
        };
        out["stats"] = json!(state);
        if state == "off" && kept["stats_last"] == true {
            out["stats_turned_off"] = json!(true);
        }
        return out;
    }
    let list = app.repos.list();
    let kopia: Vec<_> = list.all.iter().filter(|r| r.kind == "kopia" && !r.demo).collect();
    let storages: BTreeSet<String> = kopia.iter().map(|r| storage_of(app, r)["type"].as_str().filter(|t| !t.is_empty()).unwrap_or("unknown").to_owned()).collect();
    let folder = |id: &str| app.own.data.join("engine").join(format!("repo{id}"));
    let mut program = app.programs.shown(&app.own.settings, false);
    if !app.is_demo && program["available"] == true && program["version"] == "" {
        // The first message can come before kopia has answered the question of the start
        app.programs.ask_version(&app.own.settings);
        program = app.programs.shown(&app.own.settings, false);
    }
    let memory = host::memory();
    let chosen = |name: &str| app.own.settings.chosen(name).unwrap_or(Value::Null);
    let setup = if truth(&chosen("setup_skipped")) {
        "skipped"
    } else if activity::is_setup_needed(app) {
        "not_yet"
    } else {
        "finished"
    };
    let more = json!({
        "install_id": app.own.install_id(),
        "arch": processor(),
        "tier": tier(app),
        "repos": kopia.len(),
        "storage_types": storages,
        "backblaze": list.all.iter().any(|r| r.kind == "backblaze"),
        "opened": app.checkin.is_opened.load(Ordering::Relaxed),
        "features_used": *locked(&app.checkin.used),
        "setup": setup,
        "kopia_user": chosen("kopia_user").as_str().filter(|v| ["yes", "no"].contains(v)).unwrap_or("unanswered"),
        // An index of 1.x counts too, while it waits to be taken over
        "first_index": kopia.iter().any(|r| folder(&r.id).join("manifest.json").exists() || kopialens_index::v1::generation(&app.indexes.old_folder(&r.id)).is_ok()),
        "kopia_version": program["version"].as_str().filter(|v| !v.is_empty()).unwrap_or("unknown"),
        "kopia_bundled": program["bundled"],
        "own_server": kopia.iter().any(|r| r.record["engine"] == "kopialens"),
        "index_class": class(kopia.iter().map(|r| bytes_in(&folder(&r.id))).sum(), &[(0.1, "under_100mb"), (1.0, "100mb_1gb"), (5.0, "1_5gb"), (20.0, "5_20gb")], "over_20gb"),
        "memory_class": if memory == 0 { "unknown" } else { class(memory, &[(4.0, "under_4gb"), (8.0, "4_8gb"), (16.0, "8_16gb")], "over_16gb") },
    });
    if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
        out.extend(more);
    }
    if let Some(step) = kept["update_failed_at"].as_str().filter(|s| !s.is_empty()) {
        out["update_failed_at"] = json!(step);
    }
    out
}

// ---- asking, and what is known since

pub fn is_version(text: &str) -> bool {
    (1..=32).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
}

/// Only what has the right form is taken over.
fn cleaned(answer: &Value) -> Value {
    let version = |v: &Value| v.as_str().filter(|t| is_version(t)).map(str::to_owned);
    let by_major: Map<String, Value> = answer["latest_by_major"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| k.bytes().all(|b| b.is_ascii_digit()) && !k.is_empty())
        .filter_map(|(k, v)| Some((k.clone(), json!(version(v)?))))
        .collect();
    let notice = answer["notice"].as_str().filter(|n| !n.is_empty());
    let is_ours = notice.is_some_and(|n| answer["notice_sig"].as_str().is_some_and(|s| is_signed(n.as_bytes(), s, KEY)));
    if notice.is_some() && !is_ours {
        tracing::warn!("a notice was ignored: it isn't signed with the updater's key");
    }
    json!({"latest": version(&answer["latest"]), "stable": version(&answer["stable"]), "notice": notice.filter(|_| is_ours), "latest_by_major": by_major, "checked_at": now()})
}

/// One check-in. `by_hand`: somebody asked, so it looks for updates whatever the setting says. Whether it worked.
pub fn check_now(app: &App, by_hand: bool) -> bool {
    let updates = looks_for_updates(app) || by_hand;
    let statistics = sends_statistics(app) && host::is_data_kept(&app.own.data);
    // While the files are locked nothing can be remembered, and the install would look like a new one each time
    if !(updates || statistics) || app.is_demo || app.own.vault.is_shut() {
        return false;
    }
    let address = variable("KOPIALENS_CHECKIN_URL").unwrap_or_else(|| ADDRESS.into());
    let answer = web::ask(&address, &payload(app, statistics), Duration::from_secs(10))
        .and_then(|a| if a.as_object().is_some_and(|a| !a.is_empty()) { Ok(a) } else { Err(web::Error::Unreadable(a.to_string())) });
    let answer = match answer {
        Ok(a) => a,
        Err(e) => {
            app.failures.note("check-in", &e);
            app.own.remember_checkin(vec![("retry_at", json!(now() + AFTER_FAILURE))]);
            return false;
        }
    };
    let mut known = cleaned(&answer);
    // The answer itself can move a copy that never chose a channel
    let channel = channel_with(app, &known);
    if channel == "stable" && known["stable"].is_string() {
        known["latest"] = known["stable"].clone();
    }
    known["manual"] = json!(by_hand);
    known["channel"] = json!(channel);
    let mut changes = vec![("last_checkin_at", json!(now())), ("retry_at", json!(0)), ("stats_last", json!(sends_statistics(app))), ("update_info", known)];
    if statistics {
        changes.push(("update_failed_at", Value::Null));
        locked(&app.checkin.used).clear();
        app.checkin.is_opened.store(false, Ordering::Relaxed);
    }
    app.own.remember_checkin(changes);
    true
}

/// Whether there is an update, where, and whether the licence covers it.
pub fn status(app: &App) -> Value {
    let kept = app.own.checkin();
    let last = &kept["update_info"];
    let (channel, is_beta) = (channel_with(app, last), is_beta(last));
    // An answer for the other channel says nothing any more
    let nothing = json!({});
    let last = if last["channel"].as_str().unwrap_or("stable") == channel && last.is_object() { last } else { &nothing };
    let latest = last["latest"].as_str();
    let is_shown = looks_for_updates(app) || truth(&last["manual"]);
    let is_available = is_shown && is_newer(latest, own_version());
    let mut out = json!({
        "version": own_version(), "beta": is_beta, "channel": channel, "checks_enabled": looks_for_updates(app), "stats_enabled": sends_statistics(app), "available": is_available,
        "skipped": is_available && latest.is_some() && kept["skipped_version"].as_str() == latest,
        "latest": latest.filter(|_| is_available), "latest_beta": is_available && last["stable"].as_str().is_some_and(|stable| is_newer(latest, stable)),
        "url": latest.filter(|_| is_available).map(|v| format!("{}/releases/tag/v{v}", project())), "notice": if is_shown { last["notice"].clone() } else { Value::Null },
        "checked_at": last["checked_at"], "licence": null, "can_install": is_available && variable("KOPIALENS_IN_APP_UPDATES").as_deref() == Some("1"), "install": app.checkin.install_shown(),
    });
    let major = |v: Option<&str>| v.and_then(|v| v.split('.').next()?.parse::<i64>().ok());
    if is_available
        && let Some(through) = app.licences.current().through
        && major(latest).unwrap_or(0) > through
    {
        let covered = last["latest_by_major"][through.to_string()].as_str().filter(|v| is_newer(Some(v), own_version()));
        out["licence"] = json!({"covers_through": through, "latest_covered": covered});
    }
    out
}

/// No more reminders about this version. The next one is announced again.
pub fn skip_version(app: &App, version: &str) {
    app.own.remember_checkin(vec![("skipped_version", json!(version))]);
}

/// The version whose changes were shown last. `None`: that never happened.
pub fn changes_since(app: &App) -> Option<String> {
    app.own.checkin()["seen_version"].as_str().filter(|v| is_version(v)).map(str::to_owned)
}

/// Whether this copy was updated and nobody has seen what is new yet. A new install has nothing to catch up on, so
/// finishing or skipping setup counts as seen.
pub fn has_unseen_changes(app: &App) -> bool {
    !app.is_demo && !app.own.vault.is_shut() && changes_since(app).is_none_or(|seen| is_newer(Some(own_version()), &seen))
}

pub fn note_changes_seen(app: &App) {
    app.own.remember_checkin(vec![("seen_version", json!(own_version()))]);
}

pub fn project() -> String {
    variable("KOPIALENS_REPO_URL").unwrap_or_else(|| PROJECT.into())
}

/// The daily check-in, and the weekly list of withdrawn licences.
pub fn begin(app: &Shared) {
    if app.is_demo || app.stand_in.is_some() || sample(app).is_some() {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            let me = app.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let kept = me.own.checkin();
                let at = |name: &str| kept[name].as_f64().unwrap_or(0.0);
                if now() - at("last_checkin_at") >= EVERY && now() >= at("retry_at") {
                    check_now(&me, false);
                }
                me.licences.refresh_list_if_due(&me);
            })
            .await;
            tokio::time::sleep(LOOK).await;
        }
    });
}
