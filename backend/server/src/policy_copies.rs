//! Copies of a repository's policies, and the kopia commands behind the screens.

use std::fs;
use std::path::PathBuf;

use axum::http::StatusCode;
use jiff::tz::TimeZone;
use kopialens_state::audit::Entry;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::kopia::{as_text, for_screen};
use crate::policies::{check, run_write};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, sent};

const REASONS: [&str; 4] = ["pre-write", "pre-restore", "nightly", "manual"];

/// `20260102_030405_manual.json`: its time and why it was made.
fn read_name(name: &str) -> Option<(String, &str)> {
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    let (time, reason) = name.strip_suffix(".json")?.split_at_checked(16)?;
    let (day, clock) = (time.get(..8)?, time.get(9..15)?);
    let is_ours = digits(day) && digits(clock) && time.as_bytes()[8] == b'_' && time.as_bytes()[15] == b'_' && REASONS.contains(&reason);
    is_ours.then(|| (format!("{}-{}-{} {}:{}:{}", &day[..4], &day[4..6], &day[6..], &clock[..2], &clock[2..4], &clock[4..]), reason))
}

fn folder(app: &App, repo: &Repo) -> PathBuf {
    app.own.data.join("policy-backups").join(format!("repo{}", repo.id))
}

/// The file of a copy, by its name alone.
fn file(app: &App, repo: &Repo, name: &str) -> Result<PathBuf, Refusal> {
    let path = folder(app, repo).join(name);
    if read_name(name).is_some() && path.is_file() { Ok(path) } else { Err(Refusal::missing(format!("unknown backup '{name}'"))) }
}

pub async fn list(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let repo = check(&app, &repo)?;
    let mut names: Vec<String> = fs::read_dir(folder(&app, &repo)).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    let one = |name: &String| {
        let (time, reason) = read_name(name)?;
        let size = fs::metadata(folder(&app, &repo).join(name)).ok()?.len();
        Some(json!({"name": name, "ts": time, "trigger": reason, "size": size}))
    };
    let copies: Vec<Value> = names.iter().filter_map(one).collect();
    sent(json!({"repo": repo.id, "dir": app.shown_folder(&["policy-backups", &format!("repo{}", repo.id)]), "backups": copies}))
}

pub async fn content(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, name) = (q.needed("repo"), q.text_or("name", ""));
    q.checked()?;
    let repo = check(&app, &repo)?;
    let content = app.own.vault.read(&file(&app, &repo, &name)?);
    let content = content.ok_or_else(|| Refusal::Said(StatusCode::CONFLICT, format!("backup {name} cannot be read - wrong or missing key?")))?;
    sent(json!({"repo": repo.id, "name": name, "content": String::from_utf8_lossy(&content)}))
}

/// How many copies of each kind are kept. Those made before a change are the last way back, so more of them stay.
fn kept(reason: &str) -> usize {
    if reason.starts_with("pre-") { 25 } else { 15 }
}

/// Hands some content to kopia in a file that is gone afterwards.
pub fn with_file<T>(app: &App, name: &str, content: &[u8], run: impl FnOnce(&str) -> Result<T, Refusal>) -> Result<T, Refusal> {
    let folder = app.own.data.join("tmp");
    let file = folder.join(format!("{name}{}.json", kopialens_state::random::hex(6)));
    fs::create_dir_all(&folder).and_then(|()| fs::write(&file, content)).map_err(|e| Refusal::failed(e.to_string()))?;
    let done = run(&file.display().to_string());
    let _ = fs::remove_file(&file);
    done
}

/// Every policy as kopia exports it now. An export that can't be read again is no export.
fn export(app: &App, repo: &Repo) -> Result<String, Refusal> {
    let reply = app.kopia.read(repo, &["policy", "export"])?;
    if reply.rc != 0 {
        return Err(Refusal::failed(format!("kopia policy export failed rc={}: {}", reply.rc, reply.err.trim().chars().take(300).collect::<String>())));
    }
    match serde_json::from_str::<Value>(&reply.out) {
        Ok(Value::Object(_)) => Ok(reply.out),
        Ok(_) => Err(Refusal::failed("export failed verification: export is not a JSON object")),
        Err(e) => Err(Refusal::failed(format!("export failed verification: {e}"))),
    }
}

/// Makes a copy of all policies, and lets go of the oldest of its kind.
pub fn make(app: &App, repo: &Repo, reason: &str) -> Result<Value, Refusal> {
    keep(app, repo, reason, &export(app, repo)?)
}

/// The nightly copy of what kopia has just exported: only when something changed since the last one, or the older ones would
/// soon all be the same.
pub fn make_if_changed(app: &App, repo: &Repo, content: &str) -> Result<(), Refusal> {
    const REASON: &str = "nightly";
    let folder = folder(app, repo);
    let names = fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    let newest = names.filter(|n| read_name(n).is_some_and(|(_, r)| r == REASON)).max();
    if newest.and_then(|n| app.own.vault.read(&folder.join(n))).is_some_and(|before| before == content.as_bytes()) {
        return Ok(());
    }
    keep(app, repo, REASON, content).map(drop)
}

fn keep(app: &App, repo: &Repo, reason: &str, content: &str) -> Result<Value, Refusal> {
    let folder = folder(app, repo);
    // Names count in seconds, and several policies can be saved within one. None may take another's place.
    let (mut at, mut name) = (jiff::Timestamp::now(), String::new());
    while name.is_empty() || folder.join(&name).exists() {
        name = format!("{}_{reason}.json", TimeZone::system().to_datetime(at).strftime("%Y%m%d_%H%M%S"));
        at += jiff::SignedDuration::from_secs(1);
    }
    let path = folder.join(&name);
    fs::create_dir_all(&folder).map_err(|e| Refusal::failed(e.to_string()))?;
    if !app.own.vault.write_file(&path, content.as_bytes()) {
        return Err(Refusal::failed(format!("could not write the backup file {name}")));
    }
    let size = fs::metadata(&path).map(|m| m.len()).unwrap_or_default();
    tracing::info!("policy backup repo={} trigger={reason} file={name} ({size} bytes)", repo.id);
    let mut names: Vec<String> = fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    names.retain(|n| read_name(n).is_some_and(|(_, r)| r == reason));
    names.sort_unstable_by(|a, b| b.cmp(a));
    for old in names.iter().skip(kept(reason)) {
        match fs::remove_file(folder.join(old)) {
            Ok(()) => tracing::info!("pruned old policy backup {old}"),
            Err(e) => tracing::warn!("could not prune {old}: {e}"),
        }
    }
    Ok(json!({"name": name, "path": app.shown_path(&path), "verified": true, "size": size}))
}

/// Makes a copy because somebody asked for one.
pub async fn copy_now(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    b.checked()?;
    let repo = check(&app, &repo)?;
    let (state, of) = (app.clone(), repo.clone());
    let copy = tokio::task::spawn_blocking(move || make(&state, &of, "manual")).await.map_err(|e| Refusal::failed(e.to_string()))??;
    let summary = json!({"trigger": "manual", "file": copy["name"]});
    app.own.audit.write(&asked.caller().actor, Entry { event: "executed", action: "policy-backup", repo: Some(&repo.id), summary, code: Some(0), ..Entry::default() });
    sent(json!({"ok": true, "backup": copy}))
}

/// Puts a copy back, after making one of what is there now.
pub async fn restore(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, name, mode, confirmed) = (b.needed("repo"), b.needed("name"), b.text("mode").unwrap_or_else(|| "merge".into()), b.yes("confirmed"));
    b.checked()?;
    let repo = check(&app, &repo)?;
    if !confirmed {
        return Err(Refusal::Said(StatusCode::UNPROCESSABLE_ENTITY, "confirmed=false - the confirm dialog must run first".into()));
    }
    if mode != "merge" && mode != "mirror" {
        return Err(Refusal::bad("mode must be merge or mirror"));
    }
    let (state, of, who) = (app.clone(), repo.clone(), asked.caller().actor);
    let done = tokio::task::spawn_blocking(move || -> Result<Value, Refusal> {
        let content = state.own.vault.read(&file(&state, &of, &name)?).ok_or_else(|| Refusal::failed(format!("backup {name} cannot be read - wrong or missing key?")))?;
        if !serde_json::from_slice::<Value>(&content).is_ok_and(|v| v.is_object()) {
            return Err(Refusal::failed(format!("backup {name} failed verification: backup is not a JSON object")));
        }
        let before = make(&state, &of, "pre-restore")?;
        let start = std::time::Instant::now();
        let (reply, command) = with_file(&state, "policy_restore_", &content, |file| run_write(&state, &of, crate::kopia::import_policies(&of, file, None, mode == "mirror")?))?;
        state.policies.forget(&state, &of);
        let summary = json!({"file": name, "mirror": mode == "mirror", "pre_restore_backup": before["name"]});
        let entry = Entry {
            event: "executed",
            action: "policy-restore",
            repo: Some(&of.id),
            summary,
            code: Some(i64::from(reply.rc)),
            seconds: Some(start.elapsed().as_secs_f64()),
            log_file: None,
        };
        state.own.audit.write(&who, entry);
        let output: Vec<char> = format!("{}\n{}", reply.out, reply.err).trim().chars().collect();
        Ok(json!({
            "ok": reply.rc == 0, "returncode": reply.rc, "output_tail": output[output.len().saturating_sub(4000)..].iter().collect::<String>(), "command": as_text(&[command]),
            "pre_restore_backup": before,
        }))
    });
    sent(done.await.map_err(|e| Refusal::failed(e.to_string()))??)
}

/// The command that puts a copy back.
pub async fn restore_command(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, name, mode) = (q.needed("repo"), q.text_or("name", ""), q.text_or("mode", "merge"));
    q.checked()?;
    let repo = check(&app, &repo)?;
    if mode != "merge" && mode != "mirror" {
        return Err(Refusal::bad("mode must be merge or mirror"));
    }
    let path = file(&app, &repo, &name)?;
    let is_encrypted = fs::read(&path).is_ok_and(|c| c.starts_with(b"KLE1"));
    let mut command = for_screen(&repo);
    // This one is there to be run, so it names the very kopia that is used here
    if let Some(found) = app.programs.find(&app.own.settings).filter(|_| !repo.demo) {
        command[0] = found.path.display().to_string();
    }
    command.extend(["policy", "import", "--from-file"].map(String::from));
    command.push(app.shown_folder(&["policy-backups", &format!("repo{}", repo.id), &name]));
    if mode == "mirror" {
        command.push("--delete-other-policies".into());
    }
    // kopia reads the file itself, which it can't when it is encrypted
    let note = if is_encrypted { "This backup is encrypted on disk, so kopia cannot read it directly. Use Restore in KopiaLens instead." } else { "" };
    sent(json!({"repo": repo.id, "name": name, "mode": mode, "command": as_text(&[command]), "encrypted": is_encrypted, "note": note}))
}

/// The kopia command behind a screen. It is only shown, never run.
pub async fn behind(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, what, target) = (q.needed("repo"), q.needed("what"), q.text_or("target", ""));
    q.checked()?;
    let repo = app.repos.list().get(&repo).filter(|r| r.kind == "kopia").cloned().ok_or_else(|| Refusal::missing(format!("unknown repository: {repo}")))?;
    let commands: Vec<Vec<&str>> = match what.as_str() {
        "sources" => vec![vec!["snapshot", "list", "--all"]],
        "repository" => vec![vec!["repository", "status"], vec!["content", "stats"], vec!["maintenance", "info"]],
        "policies" => vec![vec!["policy", "list"]],
        "maintenance" => vec![vec!["maintenance", "info"]],
        "snapshots" => vec![vec!["snapshot", "list", if target.is_empty() || target == "*ALL*" { "--all" } else { &target }]],
        "policy" => vec![vec!["policy", "show", if target.is_empty() || target == "global" { "--global" } else { &target }]],
        _ => return Err(Refusal::bad(format!("unknown view: {what}"))),
    };
    let shown: Vec<String> = commands.iter().map(|c| as_text(&[for_screen(&repo).into_iter().chain(c.iter().map(|a| (*a).to_owned())).collect()])).collect();
    sent(json!({"commands": shown}))
}
