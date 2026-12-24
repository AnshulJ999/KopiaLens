//! Notifications: kopia's own profiles, which are kept in the repository and shared with KopiaUI and the command line,
//! and a test of KopiaLens's webhook.
//!
//! kopia keeps what a profile had for every option that is left out, so a profile can be changed without typing its
//! password again. It takes these options only on its command line.

use std::time::Duration;

use axum::http::StatusCode;
use kopialens_state::audit::Entry;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::kopia::{self, Reply};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, Shared, sent, web};

const LEVELS: [&str; 5] = ["verbose", "success", "report", "warning", "error"];
/// Never sent to a page: only whether there is one.
const SECRET: [&str; 3] = ["smtpPassword", "appToken", "userKey"];
const LIMIT: Duration = Duration::from_secs(90);

/// The options of each kind of profile, with kopia's names for them.
fn options(kind: &str) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match kind {
        "email" => &[
            ("smtpServer", "--smtp-server"),
            ("smtpPort", "--smtp-port"),
            ("smtpIdentity", "--smtp-identity"),
            ("smtpUsername", "--smtp-username"),
            ("smtpPassword", "--smtp-password"),
            ("from", "--mail-from"),
            ("to", "--mail-to"),
            ("cc", "--mail-cc"),
            ("format", "--format"),
        ],
        "pushover" => &[("appToken", "--app-token"), ("userKey", "--user-key"), ("format", "--format")],
        "webhook" => &[("endpoint", "--endpoint"), ("method", "--method"), ("format", "--format")],
        _ => return None,
    })
}

fn needed(app: &Shared, repo: &str) -> Result<Repo, Refusal> {
    let is_real = app.repos.list().get(repo).is_some_and(|r| r.kind == "kopia" && !r.demo);
    if is_real { app.repo(repo) } else { Err(Refusal::missing(format!("unknown repository: {repo}"))) }
}

fn unreachable(text: String) -> Refusal {
    Refusal::Said(StatusCode::BAD_GATEWAY, text)
}

/// kopia's last line, or a sentence of our own when it said nothing.
fn said(reply: &Reply, otherwise: &str) -> Refusal {
    let last = reply.err.lines().map(str::trim).rfind(|l| !l.is_empty());
    unreachable(last.unwrap_or(otherwise).to_owned())
}

async fn run(repo: &Repo, args: Vec<String>) -> Result<Reply, Refusal> {
    let command = [kopia::whole(repo, &["notification", "profile"])?, args].concat();
    apart(move || kopia::answer(&command, Some(LIMIT))).await
}

pub async fn profiles(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let reply = run(&needed(&app, &repo)?, ["list", "--json", "--raw"].map(str::to_owned).to_vec()).await?;
    if reply.rc != 0 {
        return Err(said(&reply, "kopia couldn't list the notification profiles."));
    }
    let all: Vec<Value> = serde_json::from_str(&reply.out).unwrap_or_default();
    let shown = |p: &Value| {
        let mut config = Map::new();
        for (name, value) in p["method"]["config"].as_object().into_iter().flatten() {
            if SECRET.contains(&name.as_str()) {
                config.insert(name.clone(), json!(""));
                config.insert(format!("{name}Set"), json!(kopialens_state::settings::truth(value)));
            } else {
                config.insert(name.clone(), value.clone());
            }
        }
        json!({"name": p["profile"].as_str().unwrap_or_default(), "type": p["method"]["type"].as_str().unwrap_or_default(), "min_severity": p.get("minSeverity").cloned().unwrap_or(json!(0)), "config": config})
    };
    sent(json!({"profiles": all.iter().map(shown).collect::<Vec<_>>(), "severities": LEVELS}))
}

/// Makes or changes a profile. `test`: kopia sends a message through it first.
pub async fn save(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, name, kind, level) = (b.needed("repo"), b.needed("name"), b.needed("type"), b.text_or_empty("min_severity"));
    let (fields, headers, is_test) = (b.map("fields"), b.texts_or_none("headers"), b.yes("test"));
    b.checked()?;
    let repo = needed(&app, &repo)?;
    let options = options(&kind).ok_or_else(|| Refusal::bad("Unknown notification type."))?;
    let name = name.trim();
    if name.is_empty() || name.contains(['\n', '\r']) {
        return Err(Refusal::bad("Enter a profile name."));
    }
    let mut args = vec!["configure".to_owned(), kind.clone(), format!("--profile-name={name}")];
    if !level.is_empty() {
        if !LEVELS.contains(&level.as_str()) {
            return Err(Refusal::bad("Unknown severity."));
        }
        args.push(format!("--min-severity={level}"));
    }
    for (field, option) in options {
        let value = match fields.get(*field) {
            None | Some(Value::Null) => continue,
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
        };
        if value.is_empty() {
            continue;
        }
        if value.contains(['\n', '\r']) {
            return Err(Refusal::bad(format!("{field} can't contain a line break.")));
        }
        args.push(format!("{option}={value}"));
    }
    args.extend(headers.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).map(|h| format!("--http-header={h}")));
    if is_test {
        args.push("--send-test-notification".into());
    }
    let reply = run(&repo, args).await?;
    let summary = json!({"profile": name, "type": kind, "test": is_test});
    app.own.audit.write(
        &asked.caller().actor,
        Entry { event: "executed", action: "notification-profile", repo: Some(&repo.id), summary, code: Some(i64::from(reply.rc)), ..Entry::default() },
    );
    if reply.rc == 0 { sent(json!({"ok": true})) } else { Err(said(&reply, "kopia couldn't save the profile.")) }
}

fn named(app: &Shared, asked: &Asked) -> Result<(Repo, String), Refusal> {
    let mut b = asked.body()?;
    let (repo, name) = (b.needed("repo"), b.needed("name"));
    b.checked()?;
    Ok((needed(app, &repo)?, name))
}

pub async fn test(app: Shared, asked: Asked) -> Answer {
    let (repo, name) = named(&app, &asked)?;
    let reply = run(&repo, vec!["test".into(), format!("--profile-name={name}")]).await?;
    if reply.rc == 0 { sent(json!({"ok": true})) } else { Err(said(&reply, "The test message wasn't sent.")) }
}

pub async fn delete(app: Shared, asked: Asked) -> Answer {
    let (repo, name) = named(&app, &asked)?;
    let reply = run(&repo, vec!["delete".into(), format!("--profile-name={name}")]).await?;
    let entry = Entry {
        event: "executed",
        action: "notification-profile-delete",
        repo: Some(&repo.id),
        summary: json!({"profile": name}),
        code: Some(i64::from(reply.rc)),
        ..Entry::default()
    };
    app.own.audit.write(&asked.caller().actor, entry);
    if reply.rc == 0 { sent(json!({"ok": true})) } else { Err(said(&reply, "kopia couldn't delete the profile.")) }
}

/// Sends a message through KopiaLens's own webhook, whatever its level.
pub async fn test_webhook(app: Shared, _: Asked) -> Answer {
    let done = apart(move || web::send(&app, "KopiaLens test message", "Notifications from KopiaLens reach you here.", "info", true)).await?;
    done.map_err(|e| unreachable(format!("The test message wasn't sent: {e}")))?;
    sent(json!({"ok": true}))
}
