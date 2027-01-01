//! The Notes widget, for whoever reviews KopiaLens: a button on every page for notes about what one sees. It is there
//! only when its files lie beside the server, `devnotes.json` in the data folder names the place that keeps the notes,
//! and both of its switches are on.
//!
//! `{"send_to": "http://<address>", "token": "kl_...", "name": "installed"}`: another KopiaLens, or the whole address of
//! a notes server. The variables `KOPIALENS_NOTES_SEND_TO`, `_TOKEN`, and `_NAME` go first.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use axum::body::{Bytes, to_bytes};
use axum::extract::{Path as Name, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use kopialens_state::document::read_json;
use kopialens_state::files::save;
use kopialens_state::variable;
use serde_json::{Value, json};

use crate::refusal::Refusal;
use crate::{App, LARGEST_BODY, Shared, web};

const FILES: [&str; 4] = ["notes-starter.js", "notes-widget.js", "notes-widget.css", "kopialens-notes.js"];
/// A menu for comparing looks. Only a developer's own build has it beside the widget.
const DESIGN: [&str; 3] = ["design-widget.css", "design-widget.js", "kopialens-design.js"];
const PATH: &str = "/api/devnotes";
const LIMIT: Duration = Duration::from_secs(30);

fn folder() -> Option<PathBuf> {
    let beside = || std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("devnotes")));
    variable("KOPIALENS_DEVNOTES_BUNDLE").map(PathBuf::from).or_else(beside).filter(|d| d.join("BUNDLE.txt").is_file())
}

/// Whether this copy came with it, as only a developer's does.
pub fn is_included() -> bool {
    folder().is_some()
}

fn file(app: &App) -> PathBuf {
    app.own.data.join("devnotes.json")
}

fn kept(app: &App) -> Value {
    fs::read(file(app)).ok().and_then(|t| read_json(&t)).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

struct Place {
    address: String,
    token: String,
    name: String,
    is_on: bool,
}

/// Where the notes go. `None`: nowhere, so there is no widget.
fn place(app: &App) -> Option<Place> {
    let is_wanted = |name: &str| app.own.settings.get(name) == json!(true);
    if !is_wanted("experimental") || !is_wanted("exp_notes") {
        return None;
    }
    let kept = kept(app);
    let either = |name: &str, field: &str| variable(name).or_else(|| kept[field].as_str().map(str::to_owned)).unwrap_or_default();
    let address = either("KOPIALENS_NOTES_SEND_TO", "send_to").trim_end_matches('/').to_owned();
    let address = if address.contains(PATH) { address } else { format!("{address}{PATH}") };
    let place = Place { address, token: either("KOPIALENS_NOTES_TOKEN", "token"), name: either("KOPIALENS_NOTES_NAME", "name"), is_on: kept["enabled"] != false };
    Some(place).filter(|p| p.address.starts_with("http"))
}

/// What a page needs to load the widget.
pub fn markup(app: &App, base: &str) -> String {
    let Some((place, folder)) = place(app).zip(folder()) else { return String::new() };
    let changed = |f: &&str| fs::metadata(folder.join(f)).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
    let version = FILES.iter().chain(&DESIGN).filter_map(changed).max().unwrap_or_default();
    let name = if place.name.is_empty() { "copy" } else { &place.name };
    let own = json!({"instance": name, "build": crate::version::VERSION, "endpoint": format!("{base}{PATH}")});
    let files: Vec<String> = ["notes-widget.css", "notes-widget.js", "kopialens-notes.js"].map(|f| format!("{base}/devnotes/{f}")).into();
    let starter = json!({"state": format!("{base}{PATH}/state"), "v": version, "files": files});
    let inside = crate::pages::in_script;
    let at = crate::pages::escaped(base);
    // Deferred: it looks at the page, and has to be done before the page draws itself
    let design = if DESIGN.iter().all(|f| folder.join(f).is_file()) {
        let [style, menu, rows] = DESIGN.map(|f| format!("{at}/devnotes/{f}?v={version}"));
        format!("<link rel=\"stylesheet\" href=\"{style}\"><script defer src=\"{menu}\"></script><script defer src=\"{rows}\"></script>")
    } else {
        String::new()
    };
    format!(
        "<script>window.__KL_DEVNOTES = {}; window.NotesStarterConfig = {};</script>{design}<script src=\"{at}/devnotes/notes-starter.js?v={version}\"></script>",
        inside(&own),
        inside(&starter)
    )
}

/// The pages a notes server has beside the notes, such as review books and mockups, for a developer's own build. Under
/// this address they can show what KopiaLens looks like live. Another KopiaLens has no such pages.
fn pages_of(app: &App) -> Option<Place> {
    folder().filter(|d| DESIGN.iter().all(|f| d.join(f).is_file()))?;
    let mut place = place(app)?;
    let (server, own) = place.address.split_once(PATH)?;
    place.address = format!("{server}/devnotes/{}", Some(own.trim_matches('/')).filter(|o| !o.is_empty())?);
    Some(place)
}

async fn page(place: Place, address: &Uri) -> Response {
    let asked = address.path_and_query().map_or("", |p| p.as_str()).strip_prefix("/devnotes").unwrap_or_default().to_owned();
    let sent = tokio::task::spawn_blocking(move || {
        forward(&place, &Method::GET, &asked, None, Bytes::new()).unwrap_or_else(|e| {
            tracing::warn!("notes: {}{asked} failed: {e}", place.address);
            (StatusCode::BAD_GATEWAY, format!("Couldn't reach {}: {e}", place.address)).into_response()
        })
    });
    sent.await.unwrap_or_else(|e| Refusal::failed(e.to_string()).into_response())
}

pub async fn part(State(app): State<Shared>, Name(name): Name<String>, address: Uri) -> Response {
    if !FILES.iter().chain(&DESIGN).any(|f| *f == name) {
        return match pages_of(&app) {
            Some(place) => page(place, &address).await,
            None => Refusal::missing("Not found").into_response(),
        };
    }
    let found = place(&app).and(folder()).and_then(|d| fs::read(d.join(&name)).ok());
    let Some(content) = found else { return Refusal::missing("Not found").into_response() };
    let kind = if Path::new(&name).extension().is_some_and(|e| e == "css") { "text/css; charset=utf-8" } else { "text/javascript; charset=utf-8" };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-cache")], content).into_response()
}

fn switch(app: &App, body: &[u8]) -> Response {
    let is_on = read_json(body).is_some_and(|b| b["enabled"] == true);
    let mut kept = kept(app);
    kept["enabled"] = json!(is_on);
    match save(&file(app), kept.to_string().as_bytes()) {
        Ok(()) => axum::Json(json!({"enabled": is_on})).into_response(),
        Err(e) => Refusal::failed(format!("devnotes.json couldn't be written: {e}")).into_response(),
    }
}

/// Passes one request of the widget on to the place that keeps the notes.
fn forward(place: &Place, method: &Method, path: &str, kind: Option<&HeaderValue>, body: Bytes) -> Result<Response, String> {
    let mut request = axum::http::Request::builder().method(method).uri(format!("{}{path}", place.address));
    if !place.token.is_empty() {
        request = request.header(header::AUTHORIZATION, format!("Bearer {}", place.token));
    }
    if let Some(kind) = kind {
        request = request.header(header::CONTENT_TYPE, kind);
    }
    let request = request.body(body.to_vec()).map_err(|e| e.to_string())?;
    let mut answer = web::unchecked(LIMIT).run(request).map_err(|e| e.to_string())?;
    let kind = answer.headers().get(header::CONTENT_TYPE).cloned().unwrap_or(HeaderValue::from_static("application/json"));
    let content = answer.body_mut().with_config().limit(LARGEST_BODY as u64).read_to_vec().map_err(|e| e.to_string())?;
    Ok((answer.status(), [(header::CONTENT_TYPE, kind)], content).into_response())
}

pub async fn pass(State(app): State<Shared>, request: Request) -> Response {
    let Some(place) = place(&app).filter(|_| folder().is_some()) else { return Refusal::missing("Not found").into_response() };
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, LARGEST_BODY).await else { return StatusCode::PAYLOAD_TOO_LARGE.into_response() };
    let asked = parts.uri.path_and_query().map_or("", |p| p.as_str()).strip_prefix(PATH).unwrap_or_default().to_owned();
    if parts.uri.path() == "/api/devnotes/state" {
        return if parts.method == Method::POST { switch(&app, &body) } else { axum::Json(json!({"enabled": place.is_on})).into_response() };
    }
    let sent = tokio::task::spawn_blocking(move || {
        forward(&place, &parts.method, &asked, parts.headers.get(header::CONTENT_TYPE), body).unwrap_or_else(|e| {
            tracing::warn!("notes: {} {}{asked} failed: {e}", parts.method, place.address);
            (StatusCode::BAD_GATEWAY, axum::Json(json!({"error": format!("Couldn't reach {}: {e}", place.address)}))).into_response()
        })
    });
    sent.await.unwrap_or_else(|e| Refusal::failed(e.to_string()).into_response())
}
