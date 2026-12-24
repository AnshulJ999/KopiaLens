//! Help: the guides that come with KopiaLens, where to ask, updates, feedback, and restarting.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use kopialens_state::licences::State;
use kopialens_state::variable;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, changelog, checkin, host, sent, web};

const FEEDBACK: &str = "https://checkin.kopialens.com/v1/feedback";

/// Waits for something slow away from the threads that serve requests.
pub async fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work).await.map_err(|e| Refusal::failed(e.to_string()))
}

// ---- the guides

/// Beside the program, or where a variable says.
fn folder() -> PathBuf {
    variable("KOPIALENS_DOCS").map(PathBuf::from).unwrap_or_else(|| {
        let program = std::env::current_exe().ok();
        program.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).join("docs")
    })
}

fn files_below(folder: &Path, top: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_below(&path, top, out);
        } else if path.extension().is_none_or(|e| e != "md")
            && let Ok(below) = path.strip_prefix(top)
        {
            out.push(below.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
        }
    }
}

/// The page a line of the overview links to: `- [Title](page.md) ...`.
fn linked(line: &str) -> Option<&str> {
    let (title, rest) = line.trim_start().strip_prefix('-')?.trim_start().strip_prefix('[')?.split_once("](")?;
    let page = rest.split([')', '#']).next()?.strip_suffix(".md")?;
    (!title.is_empty() && !title.contains(']')).then(|| page.rsplit('/').next().unwrap_or(page))
}

/// Every guide, in the groups the overview puts them in. One it leaves out comes last.
fn guides() -> Value {
    let top = folder();
    let mut pages: BTreeMap<String, (String, String)> = BTreeMap::new();
    for entry in fs::read_dir(&top).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(name) = path.file_stem().and_then(|n| n.to_str()).filter(|_| path.extension().is_some_and(|e| e == "md")) else { continue };
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let text = text.replace("\r\n", "\n");
        let title = text.lines().find_map(|l| l.strip_prefix("# ")).map_or(name, str::trim).to_owned();
        pages.insert(name.to_owned(), (title, text));
    }
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for line in pages.get("README").map_or("", |p| p.1.as_str()).lines() {
        if let Some(title) = line.strip_prefix("## ") {
            groups.push((title.trim().to_owned(), vec![]));
        } else if let Some(page) = linked(line)
            && pages.contains_key(page)
            && !groups.iter().any(|g| g.1.iter().any(|p| p == page))
            && let Some(group) = groups.last_mut()
        {
            group.1.push(page.to_owned());
        }
    }
    let rest = pages.keys().filter(|p| *p != "README" && !groups.iter().any(|g| g.1.contains(p))).cloned().collect();
    groups.push(("More".into(), rest));
    let mut files = vec![];
    files_below(&top, &top, &mut files);
    files.sort_unstable();
    json!({
        "pages": pages.into_iter().map(|(name, (title, text))| (name, json!({"title": title, "md": text}))).collect::<serde_json::Map<_, _>>(),
        "groups": groups.into_iter().filter(|g| !g.1.is_empty()).map(|(title, pages)| json!({"title": title, "pages": pages})).collect::<Vec<_>>(),
        "files": files,
    })
}

pub async fn docs(_: Shared, _: Asked) -> Answer {
    sent(apart(guides).await?)
}

fn kind_of(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "txt" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "yml" | "yaml" => "application/yaml",
        _ => "application/octet-stream",
    }
}

/// A picture or another file a guide links to. Nothing outside the guides' folder.
pub async fn docs_file(_: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let path = q.needed("path");
    q.checked()?;
    let read = apart(move || {
        let top = folder().canonicalize().ok()?;
        let file = top.join(&path).canonicalize().ok().filter(|f| f.starts_with(&top) && f.is_file())?;
        Some((kind_of(&file), fs::read(&file).ok()?))
    });
    let (kind, content) = read.await?.ok_or_else(|| Refusal::missing("not found"))?;
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static(kind))], content).into_response())
}

// ---- about this copy

pub async fn info(app: Shared, _: Asked) -> Answer {
    let link = |name: &str, other: &str| variable(name).unwrap_or_else(|| other.into());
    let project = checkin::project();
    let support = [
        ("GitHub Sponsors", "https://github.com/sponsors/AnshulJ999", "github"),
        ("Patreon", "https://www.patreon.com/AnshulJain", "patreon"),
        ("Ko-fi", "https://ko-fi.com/anshul99", "coffee"),
        ("PayPal", "https://paypal.me/AnshulJain99", "paypal"),
    ];
    let work = move || {
        json!({
            "version": crate::version::VERSION, "install_type": checkin::kind_of_install(), "os": checkin::system(), "pro": app.licences.current().state == State::Active,
            "access": app.own.started.access.name(),
            "links": {
                "docs": link("KOPIALENS_DOCS_URL", "https://kopialens.com/docs"), "repo": project, "issues": format!("{}/issues/new/choose", project.trim_end_matches('/')),
                "support_email": link("KOPIALENS_SUPPORT_EMAIL", "support@kopialens.com"), "discord": link("KOPIALENS_DISCORD_URL", "https://discord.gg/22EU4cqEf6"),
                "support": support.iter().map(|(label, url, icon)| json!({"label": label, "url": url, "icon": icon})).collect::<Vec<_>>(),
            },
            "update": checkin::status(&app), "changes_unseen": checkin::has_unseen_changes(&app),
        })
    };
    sent(apart(work).await?)
}

/// What changed, the newest version first: in this version and those since the changes were shown last, or in the update
/// that is out. `read` is false when an update's notes can't be read right now.
pub async fn changes(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let of = q.text_or("of", "installed");
    q.checked()?;
    let work = move || {
        let versions = match of.as_str() {
            "installed" => Some(changelog::own(checkin::changes_since(&app).filter(|_| checkin::has_unseen_changes(&app)).as_deref())),
            "update" => checkin::status(&app)["latest"].as_str().and_then(|latest| changelog::of_update(&app, latest)),
            other => {
                let wrong = json!({"type": "literal_error", "loc": ["query", "of"], "msg": "Input should be 'installed' or 'update'", "input": other, "ctx": {"expected": "'installed' or 'update'"}});
                return Err(Refusal::Wrong(vec![wrong]));
            }
        };
        Ok(json!({"read": versions.is_some(), "versions": versions.unwrap_or_default()}))
    };
    sent(apart(work).await??)
}

pub async fn changes_seen(app: Shared, _: Asked) -> Answer {
    apart(move || checkin::note_changes_seen(&app)).await?;
    sent(json!({"ok": true}))
}

pub async fn skip_update(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let version = b.needed("version");
    b.checked()?;
    let work = move || {
        if checkin::status(&app)["latest"] != json!(version) {
            return Err(Refusal::bad("Another version is out by now. Look again."));
        }
        checkin::skip_version(&app, &version);
        Ok(json!({"ok": true, "update": checkin::status(&app)}))
    };
    sent(apart(work).await??)
}

pub async fn check_updates(app: Shared, _: Asked) -> Answer {
    sent(apart(move || json!({"ok": checkin::check_now(&app, true), "update": checkin::status(&app)})).await?)
}

/// Asks the desktop app to install the update, which waits until no indexing and no job runs.
pub async fn install_update(app: Shared, _: Asked) -> Answer {
    if checkin::status(&app)["can_install"] != true {
        return Err(Refusal::bad("This copy of KopiaLens can't install updates itself. Download the new version instead."));
    }
    app.checkin.wish_install();
    sent(json!({"ok": true}))
}

/// Exactly what the next check-in sends.
pub async fn usage_preview(app: Shared, _: Asked) -> Answer {
    let work = move || {
        let is_sent = checkin::looks_for_updates(&app) || checkin::sends_statistics(&app);
        json!({"sends": is_sent, "payload": is_sent.then(|| checkin::payload(&app, checkin::sends_statistics(&app)))})
    };
    sent(apart(work).await?)
}

/// What somebody writes, with nothing added but the version and the system.
pub async fn feedback(_: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (message, email) = (b.text_or_empty("message"), b.text_or_empty("email"));
    let rating = if b.value.get("rating").is_none_or(Value::is_null) { 0 } else { b.whole("rating") };
    let may_quote = b.value.get("quote").is_none() || b.yes("quote");
    b.checked()?;
    let message: String = message.trim().chars().take(2000).collect();
    if message.is_empty() {
        return Err(Refusal::bad("Write a message first."));
    }
    let body = json!({
        "message": message, "email": Some(email.trim()).filter(|e| !e.is_empty()), "rating": Some(rating).filter(|r| (1..=5).contains(r)), "quote": may_quote,
        "version": crate::version::VERSION, "install_type": checkin::kind_of_install(), "os": checkin::system(),
    });
    let address = variable("KOPIALENS_FEEDBACK_URL").unwrap_or_else(|| FEEDBACK.into());
    let answer = apart(move || web::ask(&address, &body, Duration::from_secs(15))).await?;
    let text = match answer {
        Ok(_) | Err(web::Error::Unreadable(_)) => return sent(json!({"ok": true})),
        Err(web::Error::Refused(_, said)) if !said.starts_with("status ") => said,
        Err(web::Error::Refused(..)) => "Couldn't send your feedback. Try again later.".into(),
        Err(web::Error::Transport(_)) => "Couldn't send your feedback. Check the internet connection and try again.".into(),
    };
    Err(Refusal::Said(StatusCode::BAD_GATEWAY, text))
}

// ---- the licences of others, the way to the internet, and restarting

/// A release puts this file beside the program.
pub fn notices_file() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    Some(program.parent()?.join("THIRD-PARTY-NOTICES.txt")).filter(|f| f.is_file())
}

pub async fn notices(_: Shared, _: Asked) -> Answer {
    let text = notices_file().and_then(|f| fs::read(f).ok()).ok_or_else(|| Refusal::missing("This copy has no third-party notices file."))?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8")),
        (header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"KopiaLens-third-party-notices.txt\"")),
    ];
    Ok((headers, text).into_response())
}

/// One request to the licence service, for the test of a release: can this copy reach the internet safely?
pub async fn web_check(app: Shared, _: Asked) -> Answer {
    let reached = apart(move || app.licences.reach_service()).await?;
    sent(match reached {
        Ok(status) => json!({"ok": true, "status": status, "certificates": web::trusts()}),
        Err(e) => json!({"ok": false, "cert_error": e.is_about_https(), "error": e.to_string().chars().take(300).collect::<String>(), "certificates": web::trusts()}),
    })
}

/// The desktop app starts this server anew at its next question; a container's own rule does it once the server ended.
pub async fn restart(app: Shared, _: Asked) -> Answer {
    match host::restarts_through(&app) {
        "desktop" => {
            app.wish_restart();
            tracing::info!("a restart was asked for: waiting for the desktop app");
            sent(json!({"ok": true}))
        }
        "" => sent(json!({"ok": false, "reason": "no-tray"})),
        _ => {
            tracing::info!("a restart was asked for: ending, so that the container starts again");
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                app.end.notify_one();
            });
            sent(json!({"ok": true, "how": "container"}))
        }
    }
}

/// Whether the desktop app is to start the server anew.
pub fn is_restart_wished(app: &App) -> bool {
    app.is_restart_wished.load(std::sync::atomic::Ordering::Relaxed)
}
