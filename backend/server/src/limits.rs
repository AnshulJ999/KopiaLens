//! How fast kopia may send to a repository's storage and read from it. kopia keeps the limits in the connection file, so
//! every app that uses that file goes by them.

use std::time::Duration;

use axum::http::StatusCode;
use kopialens_state::audit::Entry;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, backups, coexist, run, sent, web};

/// Bytes a second. Anything slower is a slip of the keyboard.
const LEAST: f64 = 10_000.0;
const LIMIT: Duration = Duration::from_secs(120);

/// The limits of a connection in bytes a second, each `null` where there is none. Nothing for one that leads to a kopia
/// server, which has limits of its own.
pub fn of(connection: &Value) -> Value {
    if connection["apiServer"].is_object() {
        return Value::Null;
    }
    let one = |name: &str| connection["throttlingLimits"][name].as_f64().filter(|n| *n > 0.0);
    json!({"upload": one("maxUploadSpeedBytesPerSecond"), "download": one("maxDownloadSpeedBytesPerSecond")})
}

/// Sets both limits, 0 for none, and returns the other apps that only notice at their next start.
fn set(app: &App, repo: &Repo, upload: f64, download: f64) -> Result<Vec<&'static str>, String> {
    let file = coexist::connection_file(repo);
    if of(&coexist::read_connection(&file)).is_null() {
        return Err("This repository is reached through a kopia server. Its speed limits are set there.".into());
    }
    let word = |n: f64| if n > 0.0 { format!("{n:.0}") } else { "unlimited".into() };
    let mut args = repo.start[1..].to_vec();
    args.extend(["repository", "throttle", "set"].map(String::from));
    args.extend([format!("--upload-bytes-per-second={}", word(upload)), format!("--download-bytes-per-second={}", word(download))]);
    let mut command = run::command(&repo.start[0], &args);
    command.env("KOPIA_CHECK_FOR_UPDATES", "false");
    let said = run::finish(command, Some(LIMIT)).map_err(|e| e.to_string())?;
    if said.code != Some(0) {
        let why = web::last_words(&said.err);
        return Err(if why.is_empty() { "kopia couldn't set the speed limits.".into() } else { why });
    }
    if let Some(server) = app.engine.running(&repo.id) {
        let limits = coexist::read_connection(&file)["throttlingLimits"].clone();
        if let Err(e) = server.limit(&if limits.is_object() { limits } else { json!({}) }) {
            tracing::warn!("repository {}: its kopia server goes by the new speed limits only after its next start: {e}", repo.id);
        }
    }
    Ok(coexist::view(app, repo).others_on(&file))
}

pub async fn change(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, upload, download) = (b.needed("repo"), b.number("upload", 0.0), b.number("download", 0.0));
    b.checked()?;
    if [upload, download].iter().any(|n| !n.is_finite() || *n != 0.0 && *n < LEAST) {
        return Err(Refusal::bad("Enter at least 0.01 MB/s, or nothing for no limit."));
    }
    let record = backups::needed(&app, &repo)?;
    let (state, of_it) = (app.clone(), record.clone());
    let done = apart(move || set(&state, &of_it, upload, download)).await?;
    let summary = json!({"upload": upload, "download": download, "ok": done.is_ok()});
    app.own
        .audit
        .write(&asked.caller().actor, Entry { event: "executed", action: "repo-limits", repo: Some(&repo), summary, code: Some(i64::from(done.is_err())), ..Entry::default() });
    let others = done.map_err(|e| Refusal::Said(StatusCode::CONFLICT, e))?;
    sent(json!({"ok": true, "limits": of(&coexist::read_connection(&coexist::connection_file(&record))), "restart_apps": others}))
}
