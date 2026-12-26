//! Who can open KopiaLens and what they may do: remote access, write modes, API tokens, and approvals.

use std::path::Path;

use axum::http::StatusCode;
use kopialens_state::approvals::{self, Decision};
use kopialens_state::audit::Entry;
use kopialens_state::permissions::{Mode, listed};
use kopialens_state::reach::{Access, HTTPS_MODES, is_here, sort_addresses};
use kopialens_state::tokens::{DEFAULT_DAYS, EXPIRY_DAYS};
use kopialens_state::{now, variable};
use serde_json::{Map, Value, json};

use crate::asked::{Asked, Body};
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent};

const NOT_LISTED: &str = "Pick one of the listed choices.";

fn wrong(text: &str) -> Refusal {
    Refusal::Said(StatusCode::UNAUTHORIZED, text.into())
}

// ---- remote access

fn remote(app: &App, client: &str) -> Value {
    const VARIABLES: [&str; 8] = [
        "KOPIALENS_ACCESS",
        "KOPIALENS_ACCESS_ADDRESSES",
        "KOPIALENS_BIND_HOST",
        "KOPIALENS_HTTPS",
        "KOPIALENS_HTTPS_CERT",
        "KOPIALENS_HTTPS_KEY",
        "KOPIALENS_TRUSTED_PROXIES",
        "KOPIALENS_ALLOWED_HOSTS",
    ];
    let (reach, started) = (&app.own.reach, &app.own.started);
    let file = |name: &str| app.own.settings.chosen(name).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let has_https = started.certificate.is_some();
    let needs_restart = started.access != reach.access() || started.bind != reach.bind() || has_https != (reach.https() != "off") || started.proxies != reach.proxies();
    json!({
        "profile": reach.profile(),
        "access": reach.access().name(),
        "modes": Access::ALL.iter().filter(|a| **a != Access::Window || reach.is_desktop).map(|a| a.name()).collect::<Vec<_>>(),
        "access_addresses": reach.addresses(),
        "https": reach.https(),
        "https_allowed": !reach.is_desktop,
        "https_cert": file("https_cert"),
        "https_key": file("https_key"),
        "trusted_proxies": reach.proxies(),
        "allowed_hosts": reach.hosts(),
        "bind_override": reach.bind_override().unwrap_or_default(),
        "env": VARIABLES.iter().filter(|v| variable(v).is_some()).collect::<Vec<_>>(),
        "running": {
            "bind": started.bind, "mode": started.access.name(), "https": has_https, "cert": started.certificate, "proxies": started.proxies,
            "cert_info": started.certificate.as_deref().map(crate::door::about),
        },
        "restart_needed": needs_restart,
        "you_are_remote": kopialens_state::reach::address(client).is_some() && !is_here(client),
        "you_are": client,
    })
}

pub async fn reach(app: Shared, asked: Asked) -> Answer {
    sent(remote(&app, &asked.caller().address))
}

/// A name a computer can have on a network.
fn is_host(name: &str) -> bool {
    let part = |p: &str| {
        let edge = |c: Option<u8>| c.is_some_and(|b| b.is_ascii_alphanumeric());
        (1..=64).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && edge(p.bytes().next()) && edge(p.bytes().last())
    };
    name.split('.').all(part)
}

fn some_texts(b: &mut Body, name: &str) -> Option<Vec<String>> {
    b.value.get(name).is_some_and(|v| !v.is_null()).then(|| b.texts(name))
}

pub async fn set_reach(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (access, https) = (b.text("access"), b.text("https"));
    let addresses = some_texts(&mut b, "access_addresses");
    let (proxies, hosts) = (some_texts(&mut b, "trusted_proxies"), some_texts(&mut b, "allowed_hosts"));
    let files: Vec<(&str, Option<String>)> = ["https_cert", "https_key"].into_iter().map(|n| (n, b.value[n].as_str().map(|t| t.trim().to_owned()))).collect();
    b.checked()?;

    let (reach, settings) = (&app.own.reach, &app.own.settings);
    let mut change = Map::new();
    let mut mode = reach.access();
    let networks = |given: &[String]| {
        let (good, bad) = sort_addresses(given);
        if bad.is_empty() { Ok(good) } else { Err(Refusal::bad(format!("Not an address or network: {}", bad.join(", ")))) }
    };
    if let Some(name) = &access {
        mode = Access::ALL.into_iter().find(|a| a.name() == name).filter(|a| *a != Access::Window || reach.is_desktop).ok_or_else(|| Refusal::bad(NOT_LISTED))?;
        change.insert("access".into(), json!(name));
    }
    let listed = addresses.as_deref().map(networks).transpose()?;
    if mode == Access::Addresses && (access.is_some() || listed.is_some()) && listed.clone().unwrap_or_else(|| reach.addresses()).is_empty() {
        return Err(Refusal::bad("Add at least one address first."));
    }
    if let Some(listed) = listed {
        change.insert("access_addresses".into(), json!(listed));
    }
    if let Some(https) = &https {
        if !HTTPS_MODES.contains(&https.as_str()) {
            return Err(Refusal::bad(NOT_LISTED));
        }
        if https != "off" && reach.is_desktop {
            return Err(Refusal::bad("The desktop app serves plain HTTP. Use a reverse proxy for HTTPS."));
        }
        change.insert("https".into(), json!(https));
    }
    for (name, file) in files {
        let Some(file) = file else { continue };
        if !file.is_empty() && !Path::new(&file).is_file() {
            return Err(Refusal::bad(format!("No file at {file}")));
        }
        change.insert(name.into(), json!(file));
    }
    let is_set = |name: &str| change.get(name).cloned().or_else(|| settings.chosen(name)).is_some_and(|v| v.as_str().is_some_and(|t| !t.is_empty()));
    if https.as_deref() == Some("files") && !(is_set("https_cert") && is_set("https_key")) {
        return Err(Refusal::bad("Set the certificate and key files first."));
    }
    if let Some(proxies) = proxies {
        change.insert("trusted_proxies".into(), json!(networks(&proxies)?));
    }
    if let Some(hosts) = hosts {
        let hosts: Vec<String> = hosts.iter().map(|h| h.trim().to_lowercase()).filter(|h| !h.is_empty()).collect();
        let bad: Vec<&str> = hosts.iter().filter(|h| !is_host(h)).map(String::as_str).collect();
        if !bad.is_empty() {
            return Err(Refusal::bad(format!("Not a hostname: {}", bad.join(", "))));
        }
        change.insert("allowed_hosts".into(), json!(hosts));
    }
    if !change.is_empty() {
        let before = settings.all();
        settings.set(change)?;
        crate::keeping::note_changes(&app, &asked.caller().actor, &before);
    }
    sent(remote(&app, &asked.caller().address))
}

// ---- write modes

fn modes(app: &App) -> Value {
    let labels: Map<String, Value> = Mode::ALL.iter().map(|m| (m.name().to_owned(), json!(m.label()))).collect();
    let list = app.repos.list();
    let repos: Map<String, Value> = list
        .all
        .iter()
        .filter(|r| r.kind == "kopia")
        .map(|r| {
            let own = r.write_mode.as_deref().and_then(Mode::named).map(Mode::name);
            (r.id.clone(), json!({"override": own, "mode": app.mode(Some(&r.id)).name(), "kopia_readonly": app.is_kopia_read_only(r)}))
        })
        .collect();
    let (jobs, routes) = listed();
    json!({
        "modes": Mode::ALL.map(Mode::name), "labels": labels, "global": app.app_mode().name(), "repos": repos,
        "password": app.own.accounts.any(), "jobs": jobs, "routes": routes,
    })
}

pub async fn write_modes(app: Shared, _: Asked) -> Answer {
    sent(modes(&app))
}

/// Gives a repository a write mode of its own, or lets it follow the app again.
async fn set_mode_of(app: Shared, asked: Asked, id: &str, mode: Option<&str>, password: String) -> Answer {
    let new = match mode {
        None | Some("" | "default" | "follow") => None,
        Some(name) => Some(Mode::named(name).ok_or_else(|| Refusal::bad("unknown write mode"))?),
    };
    let (caller, before) = (asked.caller(), app.mode(Some(id)));
    if new.unwrap_or(app.app_mode()) == Mode::Full && before != Mode::Full {
        let (own, who) = (app.clone(), caller.clone());
        if !tokio::task::spawn_blocking(move || own.is_password_right(&who, &password)).await.map_err(|e| Refusal::failed(e.to_string()))? {
            return Err(wrong("Enter your KopiaLens password to allow Full Access."));
        }
    }
    app.repos.set(id, vec![("write_mode", new.map_or(Value::Null, |m| json!(m.name())))]).map_err(Refusal::bad)?;
    let after = app.mode(Some(id));
    tracing::info!("write mode of repo {id}: {} -> {}", before.name(), after.name());
    let summary = json!({"from": before.name(), "to": after.name()});
    app.own.audit.write(&caller.actor, Entry { event: "executed", action: "write-mode", repo: Some(id), summary, ..Entry::default() });
    // Its backups stop or start with it
    crate::engine::watch(&app);
    sent(modes(&app))
}

/// Sets the app's write mode, or a repository's own. Stricter is always free; Full Access takes the password.
pub async fn set_write_mode(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, mode, password) = (b.text("repo"), b.text("mode"), b.text("password").unwrap_or_default());
    b.checked()?;
    if let Some(id) = &repo {
        if app.repos.list().get(id).is_none_or(|r| r.kind != "kopia") {
            return Err(Refusal::missing(format!("unknown repository: {id}")));
        }
        // The other server keeps the list of repositories in memory and would write over a change
        if app.stand_in.is_some() {
            return Err(Refusal::NotOurs);
        }
        return set_mode_of(app, asked, id, mode.as_deref(), password).await;
    }
    let new = mode.as_deref().and_then(Mode::named).ok_or_else(|| Refusal::bad("unknown write mode"))?;
    let (caller, before) = (asked.caller(), app.app_mode());
    if new == Mode::Full && before != Mode::Full {
        let (own, who) = (app.clone(), caller.clone());
        if !tokio::task::spawn_blocking(move || own.is_password_right(&who, &password)).await.map_err(|e| Refusal::failed(e.to_string()))? {
            return Err(wrong("Enter your KopiaLens password to allow Full Access."));
        }
    }
    app.own.settings.set([("write_mode".to_owned(), json!(new.name()))])?;
    tracing::info!("write mode of the app: {} -> {}", before.name(), new.name());
    app.own
        .audit
        .write(&caller.actor, Entry { event: "executed", action: "write-mode", repo: Some(""), summary: json!({"from": before.name(), "to": new.name()}), ..Entry::default() });
    sent(modes(&app))
}

// ---- API tokens

fn tokens(app: &App) -> Value {
    let labels: Map<String, Value> = Mode::ALL.iter().map(|m| (m.name().to_owned(), json!(m.label()))).collect();
    json!({
        "tokens": app.own.tokens.list(), "modes": Mode::ALL.map(Mode::name), "labels": labels, "expiry_days": EXPIRY_DAYS,
        "default_expiry_days": DEFAULT_DAYS, "default_mode": Mode::ReadOnly.name(), "sign_in": app.own.accounts.needed(),
    })
}

pub async fn list_tokens(app: Shared, _: Asked) -> Answer {
    sent(tokens(&app))
}

fn days(b: &mut Body) -> Option<i64> {
    b.value.get("days").is_some_and(|d| !d.is_null()).then(|| b.whole("days"))
}

/// Whether the asker gave the password that a more powerful token takes, or needs none.
async fn has_password(app: &Shared, asked: &Asked, password: Option<String>) -> Result<bool, Refusal> {
    if !app.own.accounts.needed() {
        return Ok(true);
    }
    let (own, who) = (app.clone(), asked.caller());
    tokio::task::spawn_blocking(move || own.is_password_right(&who, &password.unwrap_or_default())).await.map_err(|e| Refusal::failed(e.to_string()))
}

pub async fn create_token(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (name, mode, days, password) = (b.needed("name"), b.text("mode"), if b.value.get("days").is_some() { b.whole("days") } else { DEFAULT_DAYS }, b.text("password"));
    b.checked()?;
    let mode = mode.unwrap_or_else(|| Mode::ReadOnly.name().into());
    if mode != Mode::ReadOnly.name() && !has_password(&app, &asked, password).await? {
        return Err(wrong("Enter your KopiaLens password to create this token."));
    }
    let actor = asked.caller().actor;
    let (secret, token) = app.own.tokens.create(&name, &mode, days, &actor)?;
    app.own.audit.write(
        &actor,
        Entry { event: "executed", action: "token-create", summary: json!({"name": token["name"], "mode": token["mode"], "expires": token["expires"]}), ..Entry::default() },
    );
    let mut out = tokens(&app);
    out["created"] = token;
    out["secret"] = json!(secret);
    sent(out)
}

fn no_token() -> Refusal {
    Refusal::missing("That token doesn't exist.")
}

/// Changes a token. More permission or a later end takes the password.
pub async fn edit_token(app: Shared, asked: Asked) -> Answer {
    let id = asked.part("token_id");
    let mut b = asked.body()?;
    let (name, mode, days, password) = (b.value["name"].as_str().map(str::to_owned), b.text("mode"), days(&mut b), b.text("password"));
    b.checked()?;
    let old = app.own.tokens.list().into_iter().find(|t| t["id"] == id.as_str()).ok_or_else(no_token)?;
    let (before, after) = (old["mode"].as_str().and_then(Mode::named), mode.as_deref().and_then(Mode::named));
    let raises = matches!((before, after), (Some(before), Some(after)) if after > before);
    // Picking the same length again isn't asking for more
    let extends = days.is_some_and(|d| old["expires"].as_f64().is_some_and(|end| d == 0 || now() + d as f64 * 86400.0 > end + 3600.0));
    if (raises || extends) && !has_password(&app, &asked, password).await? {
        return Err(wrong("Enter your KopiaLens password to save this change."));
    }
    let (before, after) = app.own.tokens.update(&id, name.as_deref(), mode.as_deref(), days)?.ok_or_else(no_token)?;
    let summary = json!({
        "name": after["name"], "renamed_from": if before["name"] == after["name"] { Value::Null } else { before["name"].clone() }, "mode": after["mode"],
        "mode_before": before["mode"], "expires": after["expires"], "expires_before": before["expires"],
    });
    app.own.audit.write(&asked.caller().actor, Entry { event: "executed", action: "token-edit", summary, ..Entry::default() });
    sent(tokens(&app))
}

pub async fn revoke_token(app: Shared, asked: Asked) -> Answer {
    let gone = app.own.tokens.revoke(&asked.part("token_id"))?.ok_or_else(no_token)?;
    app.own.audit.write(&asked.caller().actor, Entry { event: "executed", action: "token-revoke", summary: json!({"name": gone["name"]}), ..Entry::default() });
    sent(tokens(&app))
}

// ---- approvals

fn waiting(app: &App) -> Value {
    json!({"approvals": app.own.approvals.list(), "waiting": app.own.approvals.waiting(), "ttl": approvals::TIME as u64, "has_account": app.own.accounts.any()})
}

pub async fn list_approvals(app: Shared, _: Asked) -> Answer {
    sent(waiting(&app))
}

fn no_approval() -> Refusal {
    Refusal::missing("There's no such approval request. It may have expired.")
}

pub async fn approval(app: Shared, asked: Asked) -> Answer {
    sent(app.own.approvals.one(&asked.part("approval_id"), asked.caller().token.as_ref()).ok_or_else(no_approval)?)
}

async fn decide(app: Shared, asked: Asked, approve: bool) -> Answer {
    let (id, caller) = (asked.part("approval_id"), asked.caller());
    let password = if asked.body.is_empty() { None } else { asked.body()?.text("password") };
    let one = app.own.approvals.one(&id, None).ok_or_else(no_approval)?;
    let takes_password = approve && one["status"] == "waiting" && one["needs_password"] == true && app.own.accounts.any();
    if takes_password {
        let (own, who) = (app.clone(), caller.clone());
        let is_right = tokio::task::spawn_blocking(move || own.is_password_right(&who, &password.unwrap_or_default())).await.map_err(|e| Refusal::failed(e.to_string()))?;
        if !is_right {
            return Err(wrong("Enter your KopiaLens password to approve this."));
        }
    }
    let decided = match app.own.approvals.decide(&id, approve, &caller.actor, takes_password) {
        Decision::Done(decided) => decided,
        Decision::NotThere => return Err(no_approval()),
        Decision::Settled(text) => return Err(Refusal::Said(StatusCode::CONFLICT, text)),
    };
    let action = if approve { "approval-approve" } else { "approval-deny" };
    app.own
        .audit
        .write(&caller.actor, Entry { event: "executed", action, summary: json!({"id": id, "label": decided["label"], "token": decided["token_name"]}), ..Entry::default() });
    sent(waiting(&app))
}

pub async fn approve(app: Shared, asked: Asked) -> Answer {
    decide(app, asked, true).await
}

pub async fn deny(app: Shared, asked: Asked) -> Answer {
    decide(app, asked, false).await
}
