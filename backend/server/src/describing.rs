//! Descriptions of snapshots and connections, and whether kopia may run scripts here.
//!
//! kopia changes a snapshot's description only through its server. Where KopiaLens runs none for the repository, one is
//! started for a moment on a copy of the connection file with another computer's name, so that it plans no backups and
//! never owns the maintenance. The copy can't find the password kopia has saved, which goes by the file's path, so it
//! is looked up for the real file and handed over in the environment. It is never stored, logged, or shown.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use kopialens_state::audit::Entry;
use kopialens_state::{files, keychain, random};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::asked::Asked;
use crate::backups::set_client;
use crate::help::apart;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::run;
use crate::web::Client;
use crate::{Answer, App, Shared, coexist, sent, stats};

const NAME: &str = "kopialens-edit";
const PATIENCE: Duration = Duration::from_secs(300);
const UNREADABLE: &str = "Couldn't read this repository's connection file.";

enum Failed {
    /// No saved password opens the repository, so somebody has to type it.
    NeedsPassword,
    Said(String),
}

// ---- the password kopia has saved

/// The ways one path may have been written when kopia saved its password.
fn spellings(file: &Path) -> Vec<String> {
    let shown = file.display().to_string();
    let mut all = vec![shown.clone(), std::path::absolute(file).map(|p| p.display().to_string()).unwrap_or_default()];
    if let Some(rest) = shown.get(1..).filter(|r| r.starts_with(':')) {
        all.extend([shown[..1].to_uppercase() + rest, shown[..1].to_lowercase() + rest]);
    }
    all.retain(|s| !s.is_empty());
    all.dedup();
    all
}

fn saved_password(file: &Path) -> Option<String> {
    let beside = fs::read_to_string(format!("{}.kopia-password", file.display())).ok();
    let beside = beside.and_then(|t| String::from_utf8(BASE64_STANDARD.decode(t.trim()).ok()?).ok()).filter(|p| !p.is_empty());
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
    let name = file.file_name()?.to_string_lossy().into_owned();
    beside.or_else(|| {
        spellings(file).iter().find_map(|path| {
            let code: String = Sha256::digest(path.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
            keychain::of_another_program(&format!("{name}-{code}"), &user)
        })
    })
}

// ---- a server for a moment

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn connection(file: &Path) -> Result<Value, String> {
    let read = fs::read(file).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok());
    read.filter(|c| c.get("storage").is_some()).ok_or_else(|| UNREADABLE.into())
}

fn edit_with(repo: &Repo, snapshot: &str, text: &str, typed: Option<&str>) -> Result<(), Failed> {
    let said = |e: &dyn std::fmt::Display| Failed::Said(e.to_string());
    let original = coexist::connection_file(repo);
    let password = typed.map(str::to_owned).or_else(|| saved_password(&original)).ok_or(Failed::NeedsPassword)?;
    let folder = Folder(std::env::temp_dir().join(format!("kopialens-edit-{}", random::hex(6))));
    fs::create_dir_all(&folder.0).map_err(|e| said(&e))?;
    let mut copy = connection(&original).map_err(Failed::Said)?;
    copy["hostname"] = json!(NAME);
    copy["caching"]["cacheDirectory"] = json!(folder.0.join("cache"));
    let file = folder.0.join("repository.config");
    fs::write(&file, copy.to_string()).map_err(|e| said(&e))?;

    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map_err(|e| said(&e))?.port();
    let own = random::hex(24);
    let program = repo.start.first().ok_or_else(|| Failed::Said("kopia was not found".into()))?;
    let address = format!("--address=127.0.0.1:{port}");
    let shown = file.display().to_string();
    let args = ["--config-file", &shown, "server", "start", "--insecure", "--disable-csrf-token-checks", "--no-grpc", &address, "--shutdown-on-stdin"].map(str::to_owned);
    let mut command = run::command(program, &args);
    command.env("KOPIA_PASSWORD", password).env("KOPIA_SERVER_PASSWORD", &own).env("KOPIA_SERVER_CONTROL_PASSWORD", random::hex(24)).env("KOPIA_CHECK_FOR_UPDATES", "false");
    let mut server = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| said(&e))?;
    let mut talk = || {
        let client = Client::new(&format!("http://127.0.0.1:{port}"), "kopia", &own, None).map_err(Failed::Said)?;
        let begun = Instant::now();
        while !client.get("/api/v1/repo/status").is_ok_and(|s| s["connected"] == true) {
            if !matches!(server.try_wait(), Ok(None)) {
                return Err(if typed.is_some() { Failed::Said("kopia couldn't open the repository with that password.".into()) } else { Failed::NeedsPassword });
            }
            if begun.elapsed() > PATIENCE {
                return Err(Failed::Said("kopia took too long to open the repository.".into()));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        client
            .post("/api/v1/snapshots/edit", &json!({"snapshots": [snapshot], "description": text}))
            .map(drop)
            .map_err(|_| Failed::Said("kopia refused the description change.".into()))
    };
    let done = talk();
    // It ends by itself once nothing can be written to it any more
    drop(server.stdin.take());
    let asked = Instant::now();
    while matches!(server.try_wait(), Ok(None)) {
        if asked.elapsed() > Duration::from_secs(20) {
            let _ = server.kill();
            let _ = server.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    done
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
    let (state, id) = (app.clone(), snapshot.clone());
    let done = apart(move || edit(&state, &record, &id, text.trim(), typed.as_deref())).await?;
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
