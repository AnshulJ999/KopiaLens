//! The pages a browser is given: the app itself, signing in, and the few plain ones.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use kopialens_state::accounts::SHORTEST_PASSWORD;
use kopialens_state::reach::own_path;
use kopialens_state::variable;
use serde_json::{Value, json};

use crate::gate::Caller;
use crate::host;
use crate::refusal::Refusal;
use crate::{App, Shared};

const SIGN_IN: &str = include_str!("../pages/sign-in.html");
const RECOVER: &str = include_str!("../pages/recover.html");
const RECOVER_HERE: &str = include_str!("../pages/recover-here.html");
const RESET: &str = include_str!("../pages/reset.html");
const PASSWORDS: &str = include_str!("../pages/password.js");

/// First words of addresses that never belong to the app's pages, so that a wrong one stays a plain "not found".
const NOT_PAGES: [&str; 10] = ["api", "static", "assets", "login", "shell", "health", "docs", "redoc", "openapi.json", "devnotes"];

pub fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}

/// Fills in every `__NAME__` of a page in one go, so that what is filled in is never read as a name itself.
fn filled(page: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(page.len() + 4096);
    let mut rest = page;
    while let Some(at) = rest.find("__") {
        let found = values.iter().find(|(name, _)| rest[at + 2..].strip_prefix(name).is_some_and(|r| r.starts_with("__")));
        out.push_str(&rest[..at]);
        match found {
            Some((name, value)) => {
                out.push_str(value);
                rest = &rest[at + name.len() + 4..];
            }
            None => {
                out.push_str("__");
                rest = &rest[at + 2..];
            }
        }
    }
    out + rest
}

pub fn plain(text: &str) -> Html<String> {
    Html(format!("<!doctype html><meta charset=utf-8><title>KopiaLens</title><body style=\"font:14px system-ui;margin:3rem\"><p>{}</p></body>", escaped(text)))
}

/// The same with a way to read more.
pub fn plain_with(text: &str, label: &str, address: &str) -> Html<String> {
    let Html(page) = plain(text);
    Html(page.replacen("</p></body>", &format!("</p><p><a href=\"{}\">{}</a></p></body>", escaped(address), escaped(label)), 1))
}

/// A length of time as the sign-in page says it.
fn days(days: i64) -> String {
    match days {
        1 => "1 day".into(),
        7 => "1 week".into(),
        14 => "2 weeks".into(),
        90 => "3 months".into(),
        180 => "6 months".into(),
        365 => "1 year".into(),
        other => format!("{other} days"),
    }
}

/// The sign-in form. `back_to`: where to go afterwards.
pub fn sign_in(app: &App, base: &str, error: &str, name: &str, back_to: &str) -> Html<String> {
    let own = &app.own;
    let unlocks = own.accounts.primary().is_some_and(|a| a.unlocks_encryption) && own.vault.is_set_up() && !own.vault.is_open();
    let when = |yes: bool, text: &str| if yes { text.to_owned() } else { String::new() };
    let lock = "<div class=\"lock\">The index is locked since KopiaLens restarted. Signing in unlocks it.</div>";
    let note = format!("Stays signed in for {} on this browser. Unticked: until you close the browser.", days(own.accounts.session_days()));
    Html(filled(
        SIGN_IN,
        &[
            ("LOCK", when(unlocks, lock)),
            ("NEXT", escaped(own_path(back_to))),
            ("USER", escaped(name)),
            ("FOCUS_USER", when(name.is_empty(), "autofocus")),
            ("FOCUS_PW", when(!name.is_empty(), "autofocus")),
            ("BAD", when(!error.is_empty(), "class=\"bad\"")),
            ("ERROR", if error.is_empty() { String::new() } else { format!("<div class=\"err\">{}</div>", escaped(error)) }),
            ("BUTTON", if unlocks { "Sign in and unlock" } else { "Sign in" }.to_owned()),
            ("REMEMBER_NOTE", note),
            ("BASE", base.to_owned()),
            ("SCRIPT", PASSWORDS.to_owned()),
        ],
    ))
}

/// How to set a new password at the computer KopiaLens runs on. Only that computer is told where the program lies, since
/// the way there can name its user.
fn at_the_computer(app: &App, caller: &Caller) -> String {
    let code = |command: &str| format!("<code>{}</code>", escaped(command));
    if app.own.reach.has_shell() {
        return format!(
            "On the computer running KopiaLens, open KopiaLens from its tray icon and select \"Forgot password?\" there.<br><br>Or use a command. {}",
            by_command(caller, code)
        );
    }
    by_command(caller, code)
}

fn by_command(caller: &Caller, code: impl Fn(&str) -> String) -> String {
    if host::in_container() {
        // Through the entry script, so that the files stay the user's KopiaLens runs as
        return format!("Where the container runs, run {}.", code("docker exec -it <container-name> entrypoint.sh /app/kopialens-server --reset-password"));
    }
    let program = std::env::current_exe().map(|p| p.display().to_string()).ok().filter(|_| kopialens_state::reach::is_here(&caller.address));
    match program {
        None => format!("On the computer running KopiaLens, run {}. To see the whole command, open this page there.", code("kopialens-server --reset-password")),
        Some(program) if cfg!(windows) => format!("On this computer, press Win+R, paste this, and press Enter: {}", code(&format!("cmd /k \"\"{program}\" --reset-password\""))),
        Some(program) => format!("On this computer, run this in a terminal: {}", code(&format!("\"{program}\" --reset-password"))),
    }
}

/// The page for a forgotten password. An older recovery key can only help while one password does both. `code`: what lets the
/// desktop app's window set a new password without a key, or nothing; `without_key`: that was chosen.
pub fn recover(app: &App, caller: &Caller, error: &str, code: &str, without_key: bool) -> Html<String> {
    let error = if error.is_empty() { String::new() } else { format!("<div class=\"err\">{}</div>", escaped(error)) };
    let by_key = by_recovery_key(app);
    let page = match (by_key, code.is_empty()) {
        (_, false) if without_key || !by_key => RESET,
        (true, _) => RECOVER,
        (false, _) => RECOVER_HERE,
    };
    let here = if code.is_empty() {
        at_the_computer(app, caller)
    } else {
        format!("<a href=\"{}/login/recover?code={}&amp;without-key=1\">Set a new password without it</a>", caller.base, escaped(code))
    };
    let account = app.own.accounts.primary();
    let is_shared = account.as_ref().is_some_and(|a| a.unlocks_encryption) && app.own.vault.is_set_up();
    let index = "<div class=\"lock\">Your index is encrypted with your old password and keeps it. Only that password or a recovery key unlocks the index.</div>";
    Html(filled(
        page,
        &[
            ("ERROR", error),
            ("BASE", caller.base.clone()),
            ("HERE", here),
            ("CODE", escaped(code)),
            ("USER", account.map(|a| escaped(&a.username)).unwrap_or_default()),
            ("INDEX", if is_shared { index.to_owned() } else { String::new() }),
            ("SCRIPT", PASSWORDS.to_owned()),
        ],
    ))
}

/// For a window whose code is used up or too old.
pub fn reset_is_over(caller: &Caller) -> Html<String> {
    plain_with("This page can't be used any more, so nothing was changed.", "Start again", &format!("{}/login/recover", caller.base))
}

pub fn by_recovery_key(app: &App) -> bool {
    let by_old = |unlocks: bool| unlocks && app.own.vault.is_set_up() && app.own.vault.has_old_recovery();
    app.own.accounts.primary().is_some_and(|a| crate::recovery::has_main(app) || by_old(a.unlocks_encryption))
}

pub fn too_short() -> String {
    format!("Use a password of at least {SHORTEST_PASSWORD} characters.")
}

// ---- the app

/// Where the built pages are: beside the program, or where a variable says.
fn folder() -> PathBuf {
    variable("KOPIALENS_UI").map(PathBuf::from).unwrap_or_else(|| {
        let program = std::env::current_exe().ok();
        program.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).join("ui")
    })
}

/// JSON that can stand inside a script of a page.
pub fn in_script(value: &Value) -> String {
    value.to_string().replace("</", "<\\/")
}

/// The saved look, stamped onto the page so that it is right before any script runs. Only known values, since
/// they become part of the page.
fn look(app: &App) -> String {
    const THEMES: [&str; 13] = ["daylight", "parchment", "slate", "lilac", "kopia", "sky", "teal", "ember", "midnight", "obsidian", "lens", "graphite", "ink"];
    let settings = &app.own.settings;
    let pick = |name: &str, known: &[&'static str], other: &'static str| {
        let chosen = settings.text(name);
        known.iter().find(|k| **k == chosen).copied().unwrap_or(other)
    };
    let percent = |name: &str, low: i64, high: i64| {
        let value = settings.get(name);
        value.as_i64().or_else(|| value.as_f64().map(|f| f as i64)).or_else(|| value.as_str().and_then(|t| t.trim().parse().ok())).unwrap_or(100).clamp(low, high)
    };
    // A theme that was taken out lives on as its nearest relative
    let chosen = settings.text("theme");
    // One of the user's own is painted by the page, which knows it by its name
    let is_own = chosen.strip_prefix("own-").is_some_and(|rest| (4..=12).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
    let theme = if chosen == "pine" {
        "lens"
    } else if is_own {
        &chosen
    } else {
        pick("theme", &THEMES, "system")
    };
    let density = pick("density", &["comfortable", "normal", "compact", "dense", "custom"], "normal");
    let font = pick("font", &["inter", "geist", "plex", "system", "own"], "inter");
    let arrows = pick("sort_arrows", &["all"], "sorted");
    let icons = pick("file_icons", &["material", "filled", "outline", "fluent", "emoji"], "material");
    let mut out = format!(" data-theme=\"{theme}\" data-density=\"{density}\" data-font=\"{font}\" data-sortarrows=\"{arrows}\" data-fileicons=\"{icons}\"");
    if density == "custom" {
        out += &format!(" style=\"--kl-density-pct:{};--kl-density-space:{}\"", percent("density_pct", 70, 140), percent("density_space", 40, 160));
    }
    out
}

/// Sample data has a clock of its own, which the page has to follow.
fn sample_clock(app: &App) -> String {
    let now = (app.now() * 1000.0) as i64;
    format!(
        "<script>(function () {{\n  var D = Date, off = {now} - D.now();\n  function S() {{ return arguments.length ? new (Function.prototype.bind.apply(D, [null].concat([].slice.call(arguments))))()\n    : (this instanceof S ? new D(D.now() + off) : new D(D.now() + off).toString()); }}\n  S.now = function () {{ return D.now() + off; }}; S.parse = D.parse; S.UTC = D.UTC; S.prototype = D.prototype;\n  window.Date = S;\n}})();</script>"
    )
}

/// The app's page, living at `at` below the path KopiaLens is served under.
fn app_page(app: &App, caller: &Caller, at: &str) -> Response {
    let Ok(page) = std::fs::read_to_string(folder().join("index.html")) else {
        tracing::error!("the page is missing in {}: the installation is incomplete", folder().display());
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            plain("KopiaLens can't show its page because files are missing. Reinstall KopiaLens to fix it. Your settings and index are kept."),
        )
            .into_response();
    };
    let base = &caller.base;
    let boot = json!({
        "base": base, "page": format!("{base}{at}"), "homeAssistant": caller.from_home_assistant,
        "addresses": app.own.settings.get("page_address") != json!(false), "formats": host::formats(&caller.address),
    });
    let mut page = page
        .replacen("<html lang=\"en\"", &format!("<html lang=\"en\"{}", look(app)), 1)
        .replacen("<!--kl-boot-->", &format!("<script>window.KL_BOOT = {};</script>{}", in_script(&boot), crate::notes::markup(app, base)), 1)
        .replace("\"./assets/", &format!("\"{}/assets/", escaped(base)));
    if app.has_own_clock() {
        page = page.replacen("<head>", &format!("<head>\n{}", sample_clock(app)), 1);
    }
    // Never kept: an old page would ask for files that an update has replaced
    ([(header::CACHE_CONTROL, "no-store")], Html(page)).into_response()
}

fn caller(request: &Request) -> Caller {
    request.extensions().get::<Caller>().cloned().unwrap_or_default()
}

pub async fn start(State(app): State<Shared>, request: Request) -> Response {
    app_page(&app, &caller(&request), "")
}

pub async fn next(State(app): State<Shared>, request: Request) -> Response {
    app_page(&app, &caller(&request), "/next")
}

/// The app's page if a request asks for one of its addresses, such as `/<repository>/<tab>`.
pub fn at_address(app: &App, request: &Request) -> Option<Response> {
    let first = request.uri().path().trim_start_matches('/').split('/').next().unwrap_or_default();
    let wants_page = request.headers().get(header::ACCEPT).and_then(|a| a.to_str().ok()).is_some_and(|a| a.contains("text/html"));
    (request.method() == Method::GET && wants_page && !NOT_PAGES.contains(&first)).then(|| app_page(app, &caller(request), ""))
}

/// Where the pictures lie that the page asks for by name: beside it in an install, in the old page's folder of a checkout.
fn pictures() -> PathBuf {
    let ui = folder();
    let beside = ui.with_file_name("static");
    if beside.is_dir() { beside } else { ui.ancestors().nth(2).unwrap_or(Path::new(".")).join("frontend") }
}

/// A file's icon, or one of the tray's. Their names stay the same through updates, so browsers ask again after a day.
pub async fn picture(axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    let is_one = ["vendor/icons/", "logos/tray/"].iter().any(|folder| name.starts_with(folder));
    let path = Path::new(&name);
    let kind = match path.extension().and_then(|e| e.to_str()) {
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => return Refusal::missing("Not Found").into_response(),
    };
    if !is_one || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Refusal::missing("Not Found").into_response();
    }
    let Ok(content) = tokio::fs::read(pictures().join(path)).await else { return Refusal::missing("Not Found").into_response() };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "public, max-age=86400")], content).into_response()
}

/// A built file. Its name changes with its content, so browsers may keep it for good.
pub async fn asset(axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    let name = Path::new(&name);
    if !name.components().all(|c| matches!(c, Component::Normal(_))) {
        return Refusal::missing("Not Found").into_response();
    }
    let Ok(content) = tokio::fs::read(folder().join("assets").join(name)).await else { return Refusal::missing("Not Found").into_response() };
    let kind = match name.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "png" => "image/png",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    };
    let mut response = Response::new(Body::from(content));
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    response
}
