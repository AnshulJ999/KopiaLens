//! Copies of a repository's policies, and the kopia commands behind the screens.

use std::fs;
use std::path::PathBuf;

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::kopia::{as_text, for_screen};
use crate::policies::check;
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
