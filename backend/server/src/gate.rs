//! What every request passes before a route sees it: which name and address it uses, who asks, and whether they
//! may do this.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use ipnet::IpNet;
use kopialens_state::approvals::Sent;
use kopialens_state::permissions::{self, Current, Mode, Refused, pattern};
use kopialens_state::reach::{self, Access, address, is_here};
use kopialens_state::tokens::{Token, in_header};
use kopialens_state::variable;
use kopialens_state::vault::Level;
use serde_json::{Value, json};

use crate::approving::described;
use crate::door::Peer;
use crate::pages;
use crate::policies::lowers_retention;
use crate::refusal::Refusal;
use crate::{App, LARGEST_BODY, Shared, computers};

/// Home Assistant's own proxy, the only one its add-ons are reached through.
const HOME_ASSISTANT: &str = "172.30.32.2";
const APPROVAL: &str = "x-kopialens-approval";
const NEEDS: &str = "x-kopialens-needs";

/// Who sent a request, and how it came.
#[derive(Clone, Default)]
pub struct Caller {
    /// The name under which it is written down.
    pub actor: String,
    pub token: Option<Token>,
    /// The computer whose helper asks.
    pub helper: Option<String>,
    pub address: String,
    pub is_secure: bool,
    /// The path KopiaLens is served under, for every address sent back.
    pub base: String,
    pub from_home_assistant: bool,
    /// The person who approved this request gave the password for it.
    pub password_given: bool,
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let all = headers.get_all(header::COOKIE).into_iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';'));
    all.filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v.trim_matches('"'))
}

/// What a browser holds of one of KopiaLens's own cookies, under either of its names.
pub fn own_cookies<'a>(headers: &'a HeaderMap, app: &App, kind: &str, is_secure: bool) -> Vec<&'a str> {
    app.own.cookies(kind, is_secure).iter().filter_map(|name| cookie(headers, name)).collect()
}

/// The cookie of a browser that gave the right setup code.
pub fn setup_cookie<'a>(headers: &'a HeaderMap, app: &App, is_secure: bool) -> Option<&'a str> {
    own_cookies(headers, app, "setup", is_secure).into_iter().find(|c| app.own.is_setup_cookie(Some(c)))
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty())
}

/// The address and protocol of whoever asked first, as far as proxies are trusted to tell.
fn behind_proxies(headers: &HeaderMap, peer: IpAddr, trusted: &[String]) -> (String, bool) {
    let nets: Vec<IpNet> = trusted.iter().filter_map(|t| t.parse().ok()).collect();
    let is_trusted = |a: IpAddr| nets.iter().any(|n| n.contains(&a));
    let peer = peer.to_canonical();
    if !is_trusted(peer) {
        return (peer.to_string(), false);
    }
    let is_secure = text(headers, "x-forwarded-proto").is_some_and(|p| p.eq_ignore_ascii_case("https"));
    // From the last proxy back to the first address none of them vouches for
    let hops: Vec<&str> = text(headers, "x-forwarded-for").map(|v| v.split(',').map(str::trim).collect()).unwrap_or_default();
    let first = hops.iter().rev().find(|h| address(h).is_none_or(|a| !is_trusted(a))).or(hops.first());
    (first.map_or_else(|| peer.to_string(), |h| (*h).to_owned()), is_secure)
}

fn is_api(path: &str) -> bool {
    path.starts_with("/api/")
}

/// Pages and calls that work without being signed in. Exact addresses only: a rule for a beginning would open
/// whatever is added below it later.
fn is_open(path: &str) -> bool {
    ["/login", "/login/recover", "/health", "/api/auth/login", "/api/auth/recover", "/api/auth/reset", "/api/auth/logout", "/shell/open"].contains(&path)
}

/// What the desktop app may ask with its own secret.
fn is_for_shell(path: &str) -> bool {
    const PATHS: [&str; 12] = [
        "/api/shell/state",
        "/api/shell/prefs",
        "/api/shell/open-code",
        "/api/shell/reset-code",
        "/api/shell/autostart",
        "/api/shell/update-progress",
        "/api/index/build",
        "/api/index/stop",
        "/api/index/pause",
        "/api/index/resume",
        "/api/engine/pause",
        "/api/engine/resume",
    ];
    PATHS.contains(&path)
}

fn said(status: StatusCode, value: Value) -> Response {
    (status, axum::Json(value)).into_response()
}

fn turned_away(path: &str, short: &str, page: &str) -> Response {
    if is_api(path) { said(StatusCode::FORBIDDEN, json!({"detail": short})) } else { (StatusCode::FORBIDDEN, pages::plain(page)).into_response() }
}

pub async fn pass(State(app): State<Shared>, ConnectInfo(Peer(peer)): ConnectInfo<Peer>, request: Request, next: Next) -> Response {
    let mut response = match admitted(&app, peer, request).await {
        Ok(request) => next.run(request).await,
        Err(refused) => *refused,
    };
    let headers = response.headers_mut();
    for (name, value) in
        [("x-content-type-options", "nosniff"), ("referrer-policy", "same-origin"), ("permissions-policy", "camera=(), microphone=(), geolocation=(), payment=(), usb=()")]
    {
        if !headers.contains_key(name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
    response
}

async fn admitted(app: &Shared, peer: SocketAddr, mut request: Request) -> Result<Request, Box<Response>> {
    let own = &app.own;
    let (path, headers) = (request.uri().path().to_owned(), request.headers());
    let (address, is_secure) = behind_proxies(headers, peer.ip(), &own.started.proxies);
    let is_secure = is_secure || own.started.certificate.is_some();
    let is_addon = variable("KOPIALENS_HA_INGRESS").is_some_and(|v| ["1", "true", "yes", "on"].contains(&v.to_lowercase().as_str()));
    let ingress = text(headers, "x-ingress-path").filter(|_| is_addon && address == HOME_ASSISTANT);
    let base = ingress.map(reach::clean_base).filter(|b| !b.is_empty()).unwrap_or_else(|| own.reach.base());
    let mut caller = Caller { actor: "admin".into(), address: address.clone(), is_secure, base, from_home_assistant: ingress.is_some(), ..Caller::default() };

    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    if ingress.is_none() && !own.reach.answers_as(host) {
        let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
        let detail = format!(
            "KopiaLens doesn't know the name '{name}'. Open it by its IP address, and add the name in Settings > Remote access > Hostnames. In Docker, set KOPIALENS_ALLOWED_HOSTS."
        );
        let status = StatusCode::MISDIRECTED_REQUEST;
        return Err(Box::new(if is_api(&path) {
            said(status, json!({"detail": detail}))
        } else {
            (status, pages::plain_with(&detail, "Set up a reverse proxy", "https://kopialens.com/docs/guide-reverse-proxy")).into_response()
        }));
    }
    let access = own.started.access;
    if !own.reach.may_connect(&address, access) {
        tracing::info!("refused a request from {address}, which isn't an allowed address");
        let page = "This address may not open KopiaLens. Ask whoever runs it to add it in Settings > Remote access.";
        return Err(Box::new(turned_away(&path, "This address may not open KopiaLens.", page)));
    }

    // A helper's token opens its own routes and nothing else, and nothing else opens those
    let bearer = text(headers, "authorization").and_then(|h| h.split_once(' ')).filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer")).map(|(_, v)| v.trim());
    let helpers = bearer.filter(|b| b.starts_with(computers::PREFIX));
    if computers::is_route(&path) {
        if access == Access::Window && !is_here(&address) {
            let detail = "This KopiaLens opens only in its own window. Change that there in Settings > Remote access.";
            return Err(Box::new(said(StatusCode::FORBIDDEN, json!({"detail": detail}))));
        }
        if path != computers::JOIN {
            caller.helper = helpers.and_then(|secret| app.computers.of(secret));
            let Some(id) = &caller.helper else {
                return Err(Box::new(said(StatusCode::UNAUTHORIZED, json!({"detail": "This computer was removed from KopiaLens."}))));
            };
            caller.actor = format!("helper:{id}");
        }
        request.extensions_mut().insert(caller);
        return Ok(request);
    }
    if helpers.is_some() {
        return Err(Box::new(said(StatusCode::FORBIDDEN, json!({"detail": "A helper can only send lists of its drives."}))));
    }

    if let Some(secret) = text(headers, "authorization").and_then(in_header) {
        let Some(token) = own.tokens.of(secret) else {
            return Err(Box::new(said(StatusCode::UNAUTHORIZED, json!({"detail": "This API token isn't valid. It may have been revoked, expired or mistyped."}))));
        };
        if access == Access::Window && !is_here(&address) {
            let detail = "KopiaLens opens only in its own window, so API tokens work from this computer only.";
            return Err(Box::new(said(StatusCode::FORBIDDEN, json!({"detail": detail}))));
        }
        caller.actor = format!("token:{}", token.name);
        caller.token = Some(token);
    } else {
        let is_shell = is_for_shell(&path) && own.reach.is_shell(text(headers, "x-kopialens-shell"), &address);
        let is_window = || own_cookies(headers, app, "window", is_secure).into_iter().any(|c| own.reach.is_window(Some(c)));
        if access == Access::Window && !["/shell/open", "/health"].contains(&path.as_str()) && !is_shell && !is_window() {
            let page = "KopiaLens is set to open only in its own window. Open it from the tray icon, or change this in Settings > Remote access.";
            return Err(Box::new(turned_away(&path, "KopiaLens opens only in its own window.", page)));
        }
        let is_for_setup = is_open(&path) || ["/api/onboarding/state", "/api/onboarding/setup-code"].contains(&path.as_str());
        if ingress.is_some() {
            caller.actor = text(headers, "x-remote-user-name").map_or_else(|| "Home Assistant".into(), |n| format!("{n} (Home Assistant)"));
        } else if is_shell {
            caller.actor = "desktop app".into();
        } else if is_api(&path) && !is_for_setup && own.first_run().needs_code() && setup_cookie(headers, app, is_secure).is_none() {
            let detail = "Setup is closed. Enter the setup code from the KopiaLens log.";
            return Err(Box::new(said(StatusCode::FORBIDDEN, json!({"detail": detail, "setup_code": true}))));
        } else if own.accounts.needed() && !is_open(&path) {
            match own_cookies(headers, app, "session", is_secure).into_iter().find_map(|c| own.accounts.of_session(c)) {
                Some(account) => caller.actor = account.username,
                None if is_api(&path) => return Err(Box::new(said(StatusCode::UNAUTHORIZED, json!({"detail": "Not signed in.", "login": "/login"})))),
                None => {
                    let asked = request.uri().path_and_query().map_or("/", |p| p.as_str());
                    let back = if request.method() == Method::GET { asked } else { "/" };
                    return Err(Box::new((StatusCode::UNAUTHORIZED, pages::sign_in(app, &caller.base, "", "", back)).into_response()));
                }
            }
        }
    }
    request.extensions_mut().insert(caller.clone());
    permitted(app, caller, &path, request).await
}

/// Refuses what a token may not do, and then a change the repository's write mode doesn't allow.
async fn permitted(app: &Shared, mut caller: Caller, path: &str, request: Request) -> Result<Request, Box<Response>> {
    let method = request.method().as_str().to_owned();
    let writes = ["POST", "PUT", "PATCH", "DELETE"].contains(&method.as_str());
    let is_gated = permissions::is_gated(&method, path);
    if !is_api(path) || !is_gated && caller.token.is_none() {
        return Ok(request);
    }
    let query: HashMap<String, String> = form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()).into_owned().collect();
    let (mut parts, body) = request.into_parts();
    let content = if writes { axum::body::to_bytes(body, LARGEST_BODY).await.map_err(|e| Box::new(Refusal::bad(e.to_string()).into_response()))? } else { Bytes::new() };
    let sent = serde_json::from_slice::<Value>(&content).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));

    let by_mode = || -> Result<(), Box<Response>> {
        let Some(need) = permissions::needed(&method, path, &sent).filter(|_| is_gated) else { return Ok(()) };
        // The address and the body can name different ones: then the stricter counts, whichever the route goes by
        let named = [query.get("repo").map(String::as_str), sent["repo"].as_str()].into_iter().filter(|r| r.is_some_and(|r| !r.is_empty()));
        let repo = named.min_by_key(|r| app.mode(*r)).flatten();
        if app.mode(repo) >= need { Ok(()) } else { Err(Box::new(said(StatusCode::FORBIDDEN, json!({"detail": app.why_not(repo, need)})))) }
    };
    if let Some(token) = &caller.token {
        let asked = permissions::Request { method: &method, path, body: &sent, query: &query };
        let mut refused = permissions::check(token.mode, &asked, &**app).err().map(|r| (r.kind(), r.text(), r));
        if matches!(refused, Some((_, _, Refused::Person))) {
            // Nobody is asked to approve what would be refused afterwards
            by_mode()?;
            let sent = Sent { method: &method, route: pattern(&method, path).unwrap_or(path), path, body: &sent, query: &query };
            match text(&parts.headers, APPROVAL) {
                Some(id) => match app.own.approvals.redeem(id, token, &sent) {
                    Ok(password_given) => {
                        caller.password_given = password_given;
                        refused = None;
                    }
                    Err(why) => refused = Some(("approval", why, Refused::Person)),
                },
                None => return Err(Box::new(waits(app, token, &sent))),
            }
        }
        if let Some((kind, detail, _)) = refused {
            let mut response = said(StatusCode::FORBIDDEN, json!({"detail": detail}));
            response.headers_mut().insert(NEEDS, HeaderValue::from_static(kind));
            return Err(Box::new(response));
        }
    }
    by_mode()?;
    parts.extensions.insert(caller);
    Ok(Request::from_parts(parts, Body::from(content)))
}

/// Puts a request before a person, or finds it there already, and says how to go on.
fn waits(app: &Shared, token: &Token, sent: &Sent) -> Response {
    let own = &app.own;
    let shown = own.approvals.same(token, sent).unwrap_or_else(|| {
        let shown = own.approvals.ask(token, sent, described(app, sent));
        let summary = json!({"id": shown["id"], "label": shown["label"], "route": format!("{} {}", sent.method, sent.route)});
        own.audit.write(&format!("token:{}", token.name), kopialens_state::audit::Entry { event: "requested", action: "approval", summary, ..Default::default() });
        let body = format!("API token \"{}\" asks to: {}. Approve or deny it in KopiaLens, Settings > API tokens.", token.name, shown["label"].as_str().unwrap_or_default());
        crate::engine::alert(app, None, "warn", "Approval needed", &body);
        shown
    });
    let (id, label) = (shown["id"].as_str().unwrap_or_default(), shown["label"].as_str().unwrap_or_default());
    let detail = format!(
        "Waiting for the user to approve this in KopiaLens: {label}. Once it's approved, send the same request again with the header \
         X-KopiaLens-Approval: {id}. Check its status at /api/approvals/{id}."
    );
    let mut response = said(StatusCode::FORBIDDEN, json!({"detail": detail}));
    response.headers_mut().insert(NEEDS, HeaderValue::from_static("approval"));
    if let Ok(id) = HeaderValue::from_str(id) {
        response.headers_mut().insert(APPROVAL, id);
    }
    response
}

impl App {
    /// The write mode of a repository: its own or the app's, and never more than kopia's connection allows.
    pub fn mode(&self, repo: Option<&str>) -> Mode {
        let all = self.app_mode();
        let Some(record) = repo.and_then(|id| self.repos.list().get(id).cloned()) else { return all };
        let mode = record.write_mode.as_deref().and_then(Mode::named).unwrap_or(all);
        if self.is_kopia_read_only(&record) { mode.min(Mode::Restores) } else { mode }
    }

    pub fn app_mode(&self) -> Mode {
        self.own.settings.chosen("write_mode").and_then(|m| Mode::named(m.as_str()?)).unwrap_or(Mode::Full)
    }

    /// Why a change is refused, in words for the screen.
    pub fn why_not(&self, repo: Option<&str>, need: Mode) -> String {
        if repo.and_then(|id| self.repos.list().get(id).cloned()).is_some_and(|r| self.is_kopia_read_only(&r)) {
            return "This repository is connected read-only, so kopia refuses changes to it. Change it in Settings > Repositories.".into();
        }
        let mode = self.mode(repo).label();
        format!("This repository is in {mode} mode, which doesn't allow this. It needs {}. Change it in Settings > Permissions.", need.label())
    }
}

impl Current for App {
    fn mode(&self, repo: Option<&str>) -> Mode {
        App::mode(self, repo)
    }

    fn app_mode(&self) -> Mode {
        App::app_mode(self)
    }

    fn lowers_retention(&self, repo: &str, target: &str, changes: &Value) -> bool {
        lowers_retention(self, repo, target, changes)
    }

    fn encryption(&self) -> usize {
        self.own.vault.level() as usize
    }

    fn encryption_named(&self, name: &str) -> Option<usize> {
        Level::named(name).map(|l| l as usize)
    }

    fn access(&self) -> usize {
        self.own.reach.access() as usize
    }

    fn access_named(&self, name: &str) -> Option<usize> {
        Access::ALL.iter().position(|a| a.name() == name)
    }
}
