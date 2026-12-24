//! What has been going on: past index runs, pauses, updates that wait, notices, the app's own log, and how far
//! setting up has come.

use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use kopialens_state::logs::end_of;
use kopialens_state::settings::truth;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::gate::cookie;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent};

/// Longest pause that can be asked for, in hours.
const LONGEST_PAUSE: f64 = 24.0 * 366.0;
/// Bytes at the end of a log that are looked at.
const LOG_END: u64 = 524_288;

/// Past index runs of every repository, the newest first.
pub async fn runs(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let limit = q.whole("limit", 100).clamp(1, 500) as usize;
    q.checked()?;
    let read = move || {
        let mut files: Vec<PathBuf> = fs::read_dir(app.own.data.join("runs")).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.retain(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("repo") && n.ends_with(".jsonl")));
        files.sort_unstable();
        let damaged = || json!({"ts": null, "repo": "?", "ok": false, "reason": "corrupt record"});
        let mut runs: Vec<Value> = files.iter().flat_map(|f| app.own.vault.last_lines(f, limit)).map(|l| serde_json::from_str(&l).unwrap_or_else(|_| damaged())).collect();
        runs.sort_by(|a, b| b["ts_epoch"].as_f64().unwrap_or(0.0).total_cmp(&a["ts_epoch"].as_f64().unwrap_or(0.0)));
        runs.truncate(limit);
        json!({"runs": runs})
    };
    sent(tokio::task::spawn_blocking(read).await.map_err(|e| Refusal::failed(e.to_string()))?)
}

// ---- pausing the indexing

pub fn pause_state(app: &App) -> Value {
    let kept = app.own.vault.read_json(&app.own.data.join("index_pause.json")).unwrap_or_default();
    let (since, until) = (kept["since"].as_f64().filter(|s| *s != 0.0), kept["until"].as_f64());
    let is_over = until.is_some_and(|until| app.now() >= until);
    match since {
        Some(since) if !is_over => json!({"paused": true, "since": since, "until": until}),
        _ => json!({"paused": false, "since": null, "until": null}),
    }
}

pub async fn pause(app: Shared, _: Asked) -> Answer {
    sent(pause_state(&app))
}

fn set_pause(app: &App, since: Option<f64>, until: Option<f64>) -> Answer {
    // Whoever runs the indexing keeps the pause in mind
    if app.stand_in.is_some() {
        return Err(Refusal::NotOurs);
    }
    app.own.vault.write_json(&app.own.data.join("index_pause.json"), &json!({"since": since, "until": until}));
    sent(pause_state(app))
}

pub async fn begin_pause(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let hours = b.number("hours", 0.0);
    b.checked()?;
    if !(0.0..=LONGEST_PAUSE).contains(&hours) {
        return Err(Refusal::bad(format!("hours must be between 0 and {LONGEST_PAUSE}")));
    }
    let now = app.now();
    tracing::info!("indexing paused {}", if hours > 0.0 { format!("for {hours} h") } else { "until resumed".into() });
    set_pause(&app, Some(now), (hours > 0.0).then_some(now + hours * 3600.0))
}

pub async fn end_pause(app: Shared, _: Asked) -> Answer {
    tracing::info!("indexing resumed");
    set_pause(&app, None, None)
}

/// Index updates that wait for deleting to end.
pub async fn waiting(app: Shared, _: Asked) -> Answer {
    let kept = app.own.vault.read_json(&app.own.data.join("reindex_pending.json")).unwrap_or_default();
    let one = |(repo, w): (&String, &Value)| {
        let (requested, due) = (w["requested"].as_f64()?, w["due"].as_f64()?);
        Some(json!({"repo": repo, "requested": requested, "due": due, "reason": w["reason"].as_str().filter(|r| !r.is_empty()).unwrap_or("delete")}))
    };
    let list: Vec<Value> = kept.as_object().into_iter().flatten().filter_map(one).collect();
    let delay = app.own.settings.get("reindex_after_delete_delay").as_i64().unwrap_or(300).max(0);
    sent(json!({"pending": list, "delay": delay, "now": app.now()}))
}

// ---- notices about a damaged index

fn notices(app: &App) -> Vec<Value> {
    app.own.vault.read_json(&app.own.data.join("index_notices.json")).and_then(|n| n.as_array().cloned()).unwrap_or_default()
}

pub async fn list_notices(app: Shared, _: Asked) -> Answer {
    let open: Vec<Value> = notices(&app).into_iter().filter(|n| !truth(&n["dismissed"])).collect();
    sent(json!({"notices": open}))
}

pub async fn dismiss(app: Shared, asked: Asked) -> Answer {
    let (id, mut all) = (asked.part("notice_id"), notices(&app));
    for notice in all.iter_mut().filter(|n| n["id"] == id.as_str()) {
        notice["dismissed"] = json!(true);
    }
    app.own.vault.write_json(&app.own.data.join("index_notices.json"), &json!(all));
    sent(json!({"ok": true}))
}

// ---- the app's own log

fn weight(level: &str) -> u32 {
    match level {
        "DEBUG" => 10,
        "WARNING" | "WARN" => 30,
        "ERROR" => 40,
        "CRITICAL" => 50,
        _ => 20,
    }
}

/// `2026-01-02 03:04:05,678 INFO  kopialens.app | what was said`; the thousandths may be missing.
fn entry(line: &str) -> Option<Value> {
    let (time, rest) = line.split_at_checked(19)?;
    let at: DateTime = DateTime::strptime("%Y-%m-%d %H:%M:%S", time).ok()?;
    let (millis, rest) = match rest.strip_prefix(',') {
        Some(rest) => (rest.get(..3)?.parse::<u32>().ok()?, &rest[3..]),
        None => (0, rest),
    };
    let (head, message) = rest.strip_prefix(' ')?.split_once(" |")?;
    let mut words = head.split_whitespace();
    let (level, logger) = (words.next().filter(|l| l.bytes().all(|b| b.is_ascii_uppercase()))?, words.next()?);
    if words.next().is_some() {
        return None;
    }
    let seconds = TimeZone::system().to_timestamp(at).ok().map(|t| t.as_second() as f64 + f64::from(millis) / 1000.0);
    Some(json!({"ts": seconds, "level": level, "logger": logger, "message": message.strip_prefix(' ').unwrap_or(message)}))
}

/// The newest entries of the app's log. Lines without a time of their own belong to the one before.
pub async fn log(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let limit = q.whole("limit", 500).clamp(1, 2000) as usize;
    let (is_detailed, least) = (q.text_or("file", "app") == "debug", q.text_or("level", "info").to_uppercase());
    q.checked()?;
    let read = move || -> Result<Value, Refusal> {
        let file = |detailed: bool| if detailed { "kopialens-debug.log" } else { "kopialens.log" };
        let folder = app.own.data.join("logs").join("app");
        let (text, size) = end_of(&app.own.vault, &folder.join(file(is_detailed)), LOG_END).map_err(|e| Refusal::missing(format!("log not found: {e}")))?;
        let mut entries: Vec<Value> = vec![];
        for line in text.lines() {
            match (entry(line), entries.last_mut()) {
                (Some(new), _) => entries.push(new),
                (None, Some(last)) => last["message"] = json!(format!("{}\n{line}", last["message"].as_str().unwrap_or_default())),
                (None, None) => {}
            }
        }
        entries.retain(|e| weight(e["level"].as_str().unwrap_or_default()) >= weight(&least));
        entries.reverse();
        let is_cut = entries.len() > limit || size > LOG_END;
        entries.truncate(limit);
        Ok(json!({
            "records": entries, "path": app.shown_folder(&["logs", "app", file(is_detailed)]), "file": if is_detailed { "debug" } else { "app" },
            "debug_available": folder.join(file(true)).exists(), "truncated": is_cut,
        }))
    };
    sent(tokio::task::spawn_blocking(read).await.map_err(|e| Refusal::failed(e.to_string()))??)
}

// ---- how far setting up has come

static STEPS: LazyLock<[Value; 4]> = LazyLock::new(|| ["connect", "protect", "start", "summary"].map(Value::from));

pub fn is_setup_needed(app: &App) -> bool {
    let chosen = |name: &str| app.own.settings.chosen(name);
    match chosen("onboarded") {
        Some(Value::Bool(false)) => true,
        _ if chosen("setup_skipped").is_some_and(|s| truth(&s)) => false,
        _ => app.repos.list().all.is_empty(),
    }
}

/// Notes where setting up stands. `null` forgets a note.
fn note(app: &App, notes: Value) -> Answer {
    let Value::Object(notes) = notes else { return sent(json!({"ok": true})) };
    let (gone, kept): (Map<String, Value>, Map<String, Value>) = notes.into_iter().partition(|(_, v)| v.is_null());
    app.own.settings.change(kept, &gone.keys().map(String::as_str).collect::<Vec<_>>())?;
    sent(json!({"ok": true}))
}

pub async fn begin_setup(app: Shared, _: Asked) -> Answer {
    if is_setup_needed(&app) {
        note(&app, json!({"onboarded": false}))?;
    }
    sent(json!({"ok": true, "needed": is_setup_needed(&app)}))
}

pub async fn restart_setup(app: Shared, _: Asked) -> Answer {
    note(&app, json!({"onboarded": false, "setup_rerun": true}))
}

pub async fn answer_setup(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let answer = b.text("kopia_user").unwrap_or_default();
    b.checked()?;
    if answer != "yes" && answer != "no" {
        return Err(Refusal::bad("Answer yes or no."));
    }
    note(&app, json!({"kopia_user": answer}))
}

/// Leaves setting up for later. Without a decision about protection, signing in is switched off by it.
pub async fn skip_setup(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (step, code) = (json!(b.text("step").unwrap_or_default()), b.text("code").unwrap_or_default());
    b.checked()?;
    if !app.own.accounts.decided() {
        if !app.own.may_set_up(&code, cookie(&asked.parts.headers, &app.own.cookie("setup"))) {
            return Err(Refusal::Said(axum::http::StatusCode::FORBIDDEN, "Setup is closed. Enter the setup code from the KopiaLens log.".into()));
        }
        app.own.accounts.switch(false)?;
    }
    note(&app, json!({"onboarded": true, "setup_skipped": true, "setup_rerun": null, "setup_step": if STEPS.contains(&step) { step } else { Value::Null }}))
}

pub async fn resume_setup(app: Shared, _: Asked) -> Answer {
    note(&app, json!({"onboarded": false, "setup_rerun": null}))
}

pub async fn close_setup(app: Shared, _: Asked) -> Answer {
    note(&app, json!({"onboarded": true, "setup_rerun": null}))
}

pub async fn dismiss_setup(app: Shared, _: Asked) -> Answer {
    note(&app, json!({"setup_skipped": null, "setup_step": null}))
}

pub async fn finish_setup(app: Shared, _: Asked) -> Answer {
    if app.repos.list().all.is_empty() {
        return Err(Refusal::bad("Connect a repository first."));
    }
    note(&app, json!({"onboarded": true, "setup_skipped": null, "setup_step": null, "setup_rerun": null}))
}
