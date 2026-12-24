//! Who runs a repository's backups, pausing them, and taking one now.

use axum::http::StatusCode;
use kopialens_state::audit::Entry;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, coexist, engine, run, sent, web};

const LONGEST_PAUSE: f64 = 24.0 * 366.0;

fn conflict(text: impl Into<String>) -> Refusal {
    Refusal::Said(StatusCode::CONFLICT, text.into())
}

/// A real kopia repository.
pub fn needed(app: &App, repo: &str) -> Result<Repo, Refusal> {
    match app.repos.list().get(repo) {
        Some(r) if r.kind == "kopia" && !r.demo => app.repo(repo),
        _ => Err(Refusal::missing(format!("unknown repository: {repo}"))),
    }
}

/// While another server runs the backups, it answers for them.
fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

/// Looking at programs, files, and kopia's servers takes a moment, so it is done away from the threads that serve.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work).await.map_err(|e| Refusal::failed(e.to_string()))?
}

pub async fn status(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    let waiting = app.own.approvals.waiting();
    sent(
        apart(move || {
            let list = app.repos.list();
            let repos: Vec<Value> = list.all.iter().filter(|r| r.kind == "kopia" && !r.demo).map(|r| engine::status(&app, r)).collect();
            let running = engine::live_tasks(&app).iter().filter(|t| t["status"] == "running").count();
            Ok(json!({"pause": engine::pause_of(&app, None), "repos": repos, "running_tasks": running, "alert_seq": app.engine.last_alert(), "approvals_waiting": waiting}))
        })
        .await?,
    )
}

pub async fn repo(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let is_sample = app.repos.list().get(&repo).is_some_and(|r| r.demo);
    if is_sample && app.is_showcase() {
        // A copy for pictures reads as run by KopiaLens; nothing runs behind it
        return sent(json!({
            "status": {"repo": repo, "choice": "kopialens"}, "view": {"engine": "kopialens", "running": [], "conflict": false}, "health": null, "hints": [], "identity": null, "sources": [],
        }));
    }
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    sent(
        apart(move || {
            let facts = coexist::maintenance_facts(&app, &repo, coexist::FACTS_SHOWN);
            let view = coexist::view(&app, &repo).shown(&repo, facts["owner"].as_str());
            Ok(json!({
                "status": engine::status(&app, &repo), "view": view, "health": engine::health(&app, &repo), "hints": engine::hints(&app, &repo),
                "identity": coexist::identity_check(&app, &repo).map(|n| n.shown(&repo)), "sources": sources_of(&app, &repo.id),
            }))
        })
        .await?,
    )
}

fn sources_of(app: &App, repo: &str) -> Vec<Value> {
    app.engine.running(repo).map(|s| s.sources(&engine::paused_sources(app, repo))).unwrap_or_default()
}

pub async fn sources(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    sent(json!({"running": app.engine.running(&repo.id).is_some(), "sources": sources_of(&app, &repo.id)}))
}

pub async fn alerts(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let after = q.count("after", 0);
    q.checked()?;
    ours(&app)?;
    sent(json!({"alerts": app.engine.alerts(after as u64)}))
}

pub async fn choose(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, choice) = (b.needed("repo"), b.needed("choice"));
    let (how, password) = (b.text("how").unwrap_or_else(|| "share".into()), b.text("password").unwrap_or_default());
    b.checked()?;
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    if !["kopialens", "external"].contains(&choice.as_str()) {
        return Err(conflict("unknown choice"));
    }
    let actor = asked.caller().actor;
    sent(apart(move || engine::choose(&app, &actor, &repo, choice == "kopialens", how == "move", &password).map_err(conflict)).await?)
}

fn hours(hours: f64) -> Result<f64, Refusal> {
    if (0.0..=LONGEST_PAUSE).contains(&hours) { Ok(hours) } else { Err(Refusal::bad(format!("hours must be between 0 and {LONGEST_PAUSE}"))) }
}

pub async fn pause(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, time) = (b.text("repo"), b.number("hours", 0.0));
    b.checked()?;
    if let Some(repo) = &repo {
        needed(&app, repo)?;
    }
    ours(&app)?;
    sent(engine::set_pause(&app, &asked.caller().actor, repo.as_deref(), Some(hours(time)?)))
}

pub async fn resume(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.text("repo");
    b.checked()?;
    if let Some(repo) = &repo {
        needed(&app, repo)?;
    }
    ours(&app)?;
    sent(engine::set_pause(&app, &asked.caller().actor, repo.as_deref(), None))
}

async fn change_source(app: Shared, asked: Asked, is_pause: bool) -> Answer {
    let mut b = asked.body()?;
    let (repo, source, time) = (b.needed("repo"), b.needed("source"), b.number("hours", 0.0));
    b.checked()?;
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    if is_pause && repo.record["engine"] != "kopialens" {
        return Err(conflict("KopiaLens isn't running backups for this repository."));
    }
    let time = if is_pause { Some(hours(time)?) } else { None };
    let actor = asked.caller().actor;
    sent(apart(move || Ok(engine::pause_source(&app, &actor, &repo.id, &source, time))).await?)
}

pub async fn pause_source(app: Shared, asked: Asked) -> Answer {
    change_source(app, asked, true).await
}

pub async fn resume_source(app: Shared, asked: Asked) -> Answer {
    change_source(app, asked, false).await
}

pub async fn snapshot(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, source) = (b.needed("repo"), b.needed("source"));
    b.checked()?;
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    let (state, id, of) = (app.clone(), repo.id.clone(), source.clone());
    if !apart(move || engine::snapshot_now(&state, &id, &of)).await? {
        return Err(conflict("KopiaLens isn't running backups for this repository."));
    }
    app.own.audit.write(
        &asked.caller().actor,
        Entry { event: "executed", action: "snapshot-create", repo: Some(&repo.id), summary: json!({"source": source, "via": "engine"}), ..Entry::default() },
    );
    sent(json!({"ok": true}))
}

pub async fn cancel(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, source) = (b.needed("repo"), b.needed("source"));
    b.checked()?;
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    let ok = apart(move || engine::cancel_snapshot(&app, &repo.id, &source)).await?;
    sent(json!({"ok": ok}))
}

/// Gives this connection the name the repository's snapshots carry. Only its file changes.
pub async fn rename(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, name) = (b.needed("repo"), b.needed("identity"));
    b.checked()?;
    let repo = needed(&app, &repo)?;
    ours(&app)?;
    let actor = asked.caller().actor;
    sent(
        apart(move || {
            let names = coexist::identity_check(&app, &repo).filter(|n| n.is_to_connect && n.suggested == name);
            let names = names.ok_or_else(|| conflict("Nothing to fix: the names match now."))?;
            let code = set_client(&app, &repo, &[format!("--hostname={}", names.host), format!("--username={}", names.user)]);
            let summary = json!({"from": names.current, "to": names.suggested});
            app.own.audit.write(&actor, Entry { event: "executed", action: "repo-set-client", repo: Some(&repo.id), summary, code: Some(code.0.into()), ..Entry::default() });
            if code.0 != 0 {
                let why = if code.1.is_empty() { "kopia couldn't change the connection name.".into() } else { code.1 };
                return Err(Refusal::Said(StatusCode::BAD_GATEWAY, why));
            }
            app.forget_listing(&repo.id);
            Ok(json!({"ok": true, "identity": names.suggested}))
        })
        .await?,
    )
}

/// Changes a value of a connection: kopia's code, and what went wrong.
pub fn set_client(app: &App, repo: &Repo, flags: &[String]) -> (i32, String) {
    let file = coexist::connection_file(repo).display().to_string();
    let program = app.programs.find(&app.own.settings).map_or_else(|| "kopia".into(), |f| f.path.display().to_string());
    let args: Vec<String> = ["--config-file", &file, "repository", "set-client"].map(String::from).into_iter().chain(flags.iter().cloned()).collect();
    let mut command = run::command(&program, &args);
    command.env("KOPIA_CHECK_FOR_UPDATES", "false");
    match run::finish(command, Some(std::time::Duration::from_secs(120))) {
        Ok(said) => (said.code.unwrap_or(-9), web::last_words(&said.err)),
        Err(e) => (1, e.to_string()),
    }
}
