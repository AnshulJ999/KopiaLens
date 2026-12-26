//! Descriptions of snapshots and connections, and whether kopia may run scripts here.
//!
//! kopia changes a snapshot's description only through its server. Where KopiaLens runs none for the repository, one is
//! started for a moment.

use std::fs;

use axum::http::StatusCode;
use kopialens_state::audit::Entry;
use kopialens_state::files;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::backups::set_client;
use crate::help::apart;
use crate::jobs::{Ticket, id_now};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::temporary::{Failed, Temporary, Wish, connection};
use crate::{Answer, App, Shared, coexist, sent, stats};

const NAME: &str = crate::temporary::FOR_EDITING;

fn edit_with(repo: &Repo, snapshot: &str, text: &str, typed: Option<&str>) -> Result<(), Failed> {
    let server = Temporary::start(repo, &Wish { name: NAME, only_reads: false, shares_cache: false, at_once: 1, password: typed })?;
    let done = server.client.post("/api/v1/snapshots/edit", &json!({"snapshots": [snapshot], "description": text}));
    done.map(drop).map_err(|_| Failed::Said("kopia refused the description change.".into()))
}

fn edit(app: &App, repo: &Repo, snapshot: &str, text: &str, typed: Option<&str>) -> Result<(), Failed> {
    match app.engine.running(&repo.id) {
        Some(server) => server.describe(snapshot, text).map_err(|_| Failed::Said("kopia refused the change.".into())),
        None => edit_with(repo, snapshot, text, typed),
    }
}

pub async fn of_snapshot(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, snapshot, text, typed) = (b.needed("repo"), b.needed("snapshot_id"), b.needed("description"), b.text("password"));
    b.checked()?;
    let record = crate::backups::needed(&app, &repo)?;
    if record.demo {
        return Err(Refusal::Said(StatusCode::CONFLICT, "Not available in the demo.".into()));
    }
    let (state, id, handle) = (app.clone(), snapshot.clone(), tokio::runtime::Handle::current());
    let done = apart(move || {
        // kopia writes the snapshot anew for this, as a delete does, and two of them at a time would both leave theirs
        let Some(_turn) = Ticket::take(&state, &record.id) else {
            return Err(Refusal::Said(StatusCode::CONFLICT, "A delete is still running. Try again when it's done.".into()));
        };
        let now = id_now(&state, &record, &id, &handle)?.ok_or_else(|| Refusal::Said(StatusCode::CONFLICT, "This snapshot isn't there any more.".into()))?;
        Ok(edit(&state, &record, &now, text.trim(), typed.as_deref()))
    })
    .await??;
    match done {
        Err(Failed::NeedsPassword) => return sent(json!({"ok": false, "need_password": true})),
        Err(Failed::Said(why)) => {
            tracing::warn!("the description of a snapshot couldn't be changed in repository {repo}");
            return Err(Refusal::Said(StatusCode::BAD_GATEWAY, format!("Couldn't change the description: {why}")));
        }
        Ok(()) => {}
    }
    app.forget_listing(&repo);
    app.own
        .audit
        .write(&asked.caller().actor, Entry { event: "executed", action: "snapshot-description", repo: Some(&repo), summary: json!({"snapshot": snapshot}), ..Entry::default() });
    sent(json!({"ok": true}))
}

/// The description of this computer's connection.
pub async fn of_connection(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, text) = (b.needed("repo"), b.text_or_empty("description"));
    b.checked()?;
    let is_real = app.repos.list().get(&repo).is_some_and(|r| r.kind == "kopia" && !r.demo);
    if !is_real {
        return Err(Refusal::missing(format!("unknown repository: {repo}")));
    }
    let record = app.repo(&repo)?;
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    let (state, of, flag) = (app.clone(), record.clone(), format!("--description={text}"));
    let (code, said) = apart(move || set_client(&state, &of, &[flag])).await?;
    app.own.audit.write(
        &asked.caller().actor,
        Entry { event: "executed", action: "repo-set-client", repo: Some(&repo), summary: json!({"description": text}), code: Some(i64::from(code)), ..Entry::default() },
    );
    if code != 0 {
        return Err(Refusal::Said(StatusCode::BAD_GATEWAY, if said.is_empty() { "kopia couldn't change the description.".into() } else { said }));
    }
    app.behind(format!("details {repo}"), &record, stats::refresh);
    sent(json!({"ok": true, "description": text}))
}

/// Allows or blocks the scripts of snapshots on this computer. kopia has no command for it, so the one value in the
/// connection file is changed, with a copy kept first.
pub async fn scripts(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    if b.value.get("enable").is_none() {
        b.needed("enable");
    }
    let on = b.yes("enable");
    b.checked()?;
    let record = crate::policies::check(&app, &repo)?;
    if app.own.reach.profile() != "desktop" {
        return Err(Refusal::Said(StatusCode::FORBIDDEN, "Scripts can only be turned on or off in the desktop app.".into()));
    }
    let (state, actor) = (app.clone(), asked.caller().actor);
    let done = apart(move || -> Result<Value, String> {
        let app = state;
        let file = coexist::connection_file(&record);
        let mut all = connection(&file)?;
        if (all["enableActions"] == true) != on {
            fs::copy(&file, format!("{}.kopialens-backup", file.display())).map_err(|e| e.to_string())?;
            all["enableActions"] = json!(on);
            files::save(&file, serde_json::to_string_pretty(&all).unwrap_or_default().as_bytes()).map_err(|e| e.to_string())?;
        }
        let has_restarted = app.engine.restart(&record.id, "scripts setting changed");
        let view = coexist::view(&app, &record);
        let mut others: Vec<String> = view.shown(&record, None)["running"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["app"] != "kopialens")
            .filter_map(|r| r["label"].as_str().map(str::to_owned))
            .collect();
        others.sort_unstable();
        others.dedup();
        app.own.audit.write(&actor, Entry { event: "executed", action: "client-scripts", repo: Some(&record.id), summary: json!({"enable": on}), ..Entry::default() });
        Ok(json!({"enable_actions": on, "restarted": has_restarted, "restart_apps": others}))
    });
    sent(done.await?.map_err(|e| Refusal::Said(StatusCode::CONFLICT, e))?)
}
