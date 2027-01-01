//! What the desktop app and this server tell each other: starting at logon, and what the tray itself can change.

use std::sync::{Mutex, PoisonError};

use axum::http::StatusCode;
use serde_json::{Map, Value, json};

use kopialens_state::settings::truth;

use crate::asked::Asked;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, checkin, engine, sent};

/// Settings the tray can change, with their values. The first is the default.
const CHOICES: [(&str, &[&str]); 4] = [
    ("tray_click", &["window", "menu"]),
    ("tray_double_click", &["window", "none"]),
    ("notifications", &["warnings", "all", "off"]),
    ("tray_icon", &["k3g", "k6s", "k3a", "tile", "mono", "q3", "q1", "s3", "r4", "slice", "q"]),
];

/// Starting at logon is the desktop app's to do. It says how it stands, and a wish waits here until it asks.
#[derive(Default)]
pub struct Autostart(Mutex<(Option<bool>, Option<bool>)>);

impl Autostart {
    fn shown(&self) -> Value {
        let (is_on, wish) = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        json!({"available": is_on.is_some(), "on": is_on.unwrap_or(false), "pending": wish.is_some()})
    }
}

/// The computer's kind, as the desktop app knows it.
pub fn platform() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

/// Everything the tray shows, asked for every few seconds.
pub async fn state(app: Shared, _: Asked) -> Answer {
    is_ours(&app)?;
    sent(crate::help::apart(move || state_of(&app)).await?)
}

fn state_of(app: &Shared) -> Value {
    const JOBS: usize = 20;
    const ALERTS: usize = 20;
    let fresh = crate::overview::freshness_of(app);
    // Running jobs first: the updater waits for them, so none may be cut off
    let mut jobs: Vec<Value> = app.jobs.list().iter().map(|j| j.shown(app)).filter(|j| !truth(&j["dry"])).collect();
    jobs.sort_by_key(|j| j["state"] != "running");
    let short = |j: &Value| {
        let always = ["job_id", "kind_label", "label", "repo", "state", "error", "finished"].iter().map(|k| ((*k).to_owned(), j[*k].clone()));
        always.chain(j.get("not_restored").map(|n| ("not_restored".to_owned(), n.clone()))).collect::<Map<_, _>>()
    };
    let update = checkin::status(app);
    let is_under_way = app.checkin.is_install_wished() || update["install"]["state"].as_str().is_some_and(|s| ["waiting", "checking", "downloading", "installing"].contains(&s));
    let update = (update["available"] == true && (update["skipped"] != true || is_under_way)).then(|| {
        json!({
            "latest": update["latest"], "beta": update["latest_beta"], "url": update["url"], "can_install": update["can_install"], "install": update["install"],
            "install_requested": app.checkin.is_install_wished(), "channel": update["channel"],
        })
    });
    let mut backups = Map::new();
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo) {
        let status = engine::standing(app, repo);
        let next = status["next"].as_str().and_then(|t| t.parse::<jiff::Timestamp>().ok()).map(|t| t.as_microsecond() as f64 / 1e6);
        backups.insert(
            repo.id.clone(),
            json!({"choice": status["choice"], "state": status["state"], "engine": status["engine"], "conflict": status["conflict"], "next_ts": next, "paused": status["pause"]["on"] == true}),
        );
    }
    let (is_on, wish) = *app.autostart.0.lock().unwrap_or_else(PoisonError::into_inner);
    let alerts = app.engine.alerts(0);
    json!({
        "version": crate::version::VERSION, "beta": checkin::channel_is_beta(app), "platform": platform(), "data_dir": app.own.data, "log_dir": app.own.data.join("logs"),
        "prefs": preferences(app), "last_repo": app.own.settings.all()["last_repo"], "repos": fresh["repos"], "pause": fresh["pause"],
        "jobs": jobs.iter().take(JOBS).map(short).collect::<Vec<_>>(), "access": app.own.started.access.name(), "update": update,
        "restart_requested": crate::help::is_restart_wished(app), "autostart": is_on, "autostart_request": wish,
        "backups": {"pause": engine::pause_of(app, None), "repos": backups}, "alerts": alerts[alerts.len().saturating_sub(ALERTS)..],
    })
}

/// How far the desktop app is with an update it installs.
pub async fn update_progress(app: Shared, asked: Asked) -> Answer {
    is_ours(&app)?;
    let sent_with = asked.body()?.value;
    let state = sent_with["state"].as_str().filter(|s| ["waiting", "checking", "downloading", "installing", "failed", "none"].contains(s));
    let state = state.ok_or_else(|| Refusal::bad("Unknown update state"))?;
    let error = Some(&sent_with["error"]).filter(|e| truth(e)).map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_owned).chars().take(300).collect());
    app.checkin.set_install(&app, state, sent_with["pct"].as_i64(), error);
    sent(json!({"ok": true}))
}

/// Whichever server answers the desktop app's own questions keeps this in mind.
fn is_ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

pub async fn autostart(app: Shared, _: Asked) -> Answer {
    is_ours(&app)?;
    sent(app.autostart.shown())
}

pub async fn set_autostart(app: Shared, asked: Asked) -> Answer {
    is_ours(&app)?;
    let mut b = asked.body()?;
    if b.value.get("on").is_none() {
        b.needed("on");
    }
    let on = b.yes("on");
    b.checked()?;
    if !app.own.reach.has_shell() {
        return Err(Refusal::Said(StatusCode::CONFLICT, "Only the desktop app starts at logon.".into()));
    }
    app.autostart.0.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(on);
    sent(app.autostart.shown())
}

/// The desktop app says how it stands, after it did what was wished.
pub async fn report_autostart(app: Shared, asked: Asked) -> Answer {
    is_ours(&app)?;
    let on = kopialens_state::settings::truth(&asked.body()?.value["on"]);
    *app.autostart.0.lock().unwrap_or_else(PoisonError::into_inner) = (Some(on), None);
    sent(json!({"ok": true}))
}

fn preferences(app: &App) -> Value {
    let settings = &app.own.settings;
    let mut out: Map<String, Value> = CHOICES
        .iter()
        .map(|(name, values)| {
            let chosen = settings.text(name);
            ((*name).to_owned(), json!(values.iter().find(|v| **v == chosen).unwrap_or(&values[0])))
        })
        .collect();
    out.insert("quit_indexing".into(), json!(if settings.text("quit_indexing") == "stop" { "stop" } else { "finish" }));
    out.insert("control_api".into(), json!(settings.is_on("control_api")));
    out.into()
}

pub async fn set_preferences(app: Shared, asked: Asked) -> Answer {
    let Value::Object(new) = asked.body()?.value else { return Err(Refusal::bad("Not a tray preference value: ")) };
    let is_known = |name: &str, value: &Value| CHOICES.iter().any(|(n, values)| *n == name && value.as_str().is_some_and(|v| values.contains(&v)));
    let wrong: Vec<&str> = new.iter().filter(|(name, value)| !is_known(name, value)).map(|(name, _)| name.as_str()).collect();
    if !wrong.is_empty() {
        return Err(Refusal::bad(format!("Not a tray preference value: {}", wrong.join(", "))));
    }
    let before = app.own.settings.all();
    app.own.settings.set_or_default(new)?;
    crate::keeping::note_changes(&app, &asked.caller().actor, &before);
    sent(preferences(&app))
}
