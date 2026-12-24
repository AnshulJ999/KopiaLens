//! API tokens: named credentials for scripts and agents that can be taken back. `tokens.json` keeps only their
//! hashes; the token itself is shown once.

use std::path::Path;

use serde_json::{Value, json};

use crate::accounts::{digest, equal};
use crate::document::Document;
use crate::permissions::Mode;
use crate::{Result, now, random, refused};

pub const PREFIX: &str = "kl_";
/// Days a token can be made for; 0 = until it is revoked.
pub const EXPIRY_DAYS: [i64; 5] = [30, 90, 180, 365, 0];
pub const DEFAULT_DAYS: i64 = 90;
const DAY: f64 = 86400.0;
/// Seconds between two notes of when a token was last used.
const NOTE_EVERY: f64 = 60.0;

#[derive(Clone, Debug)]
pub struct Token {
    pub id: String,
    pub name: String,
    /// `None`: a mode this version doesn't know, which allows nothing.
    pub mode: Option<Mode>,
}

pub struct Tokens(Document);

impl Tokens {
    pub fn new(folder: &Path) -> Self {
        Tokens(Document::new(folder.join("tokens.json"), None, |v| v["tokens"].is_array()))
    }

    /// Every token as the screens may see it, without its hash.
    pub fn list(&self) -> Vec<Value> {
        self.0.read()["tokens"].as_array().map(|l| l.iter().map(shown).collect()).unwrap_or_default()
    }

    fn change<T>(&self, change: impl FnOnce(&mut Vec<Value>) -> Result<T>) -> Result<T> {
        self.0.change(|all| {
            if !all["tokens"].is_array() {
                *all = json!({"version": 1, "tokens": []});
            }
            match &mut all["tokens"] {
                Value::Array(list) => change(list),
                _ => unreachable!("it was made a list above"),
            }
        })
    }

    /// A new token and how it is listed.
    pub fn create(&self, name: &str, mode: &str, days: i64, by: &str) -> Result<(String, Value)> {
        let name = checked_name(name)?;
        checked(Some(mode), Some(days))?;
        let (secret, now) = (format!("{PREFIX}{}", random::url_text::<32>()), now());
        let token = json!({
            "id": random::hex(4), "name": name, "hash": digest(&secret), "scopes": {"write_mode": mode}, "created": now, "created_by": by,
            "expires": (days > 0).then_some(now + days as f64 * DAY), "last_used": null,
        });
        self.change(|list| {
            is_free(list, name, "")?;
            list.push(token.clone());
            Ok(())
        })?;
        Ok((secret, shown(&token)))
    }

    /// Changes what is given; the token itself stays the same. Before and after, or `None` when there is no such token.
    pub fn update(&self, id: &str, name: Option<&str>, mode: Option<&str>, days: Option<i64>) -> Result<Option<(Value, Value)>> {
        let name = name.map(checked_name).transpose()?;
        checked(mode, days)?;
        self.change(|list| {
            if !list.iter().any(|t| t["id"] == id) {
                return Ok(None);
            }
            if let Some(name) = name {
                is_free(list, name, id)?;
            }
            let Some(token) = list.iter_mut().find(|t| t["id"] == id) else { return Ok(None) };
            let before = shown(token);
            if let Some(name) = name {
                token["name"] = json!(name);
            }
            if let Some(mode) = mode {
                token["scopes"]["write_mode"] = json!(mode);
            }
            if let Some(days) = days {
                token["expires"] = json!((days > 0).then(|| now() + days as f64 * DAY));
            }
            Ok(Some((before, shown(token))))
        })
    }

    pub fn revoke(&self, id: &str) -> Result<Option<Value>> {
        self.change(|list| Ok(list.iter().position(|t| t["id"] == id).map(|at| shown(&list.remove(at)))))
    }

    /// The token this secret belongs to, unless it has expired.
    pub fn of(&self, secret: &str) -> Option<Token> {
        let (hash, now, all) = (digest(secret), now(), self.0.read());
        let found = all["tokens"].as_array()?.iter().find(|t| equal(t["hash"].as_str().unwrap_or_default(), &hash))?;
        if found["expires"].as_f64().is_some_and(|at| at != 0.0 && at <= now) {
            return None;
        }
        let text = |name: &str| found[name].as_str().unwrap_or_default().to_owned();
        let id = text("id");
        if found["last_used"].as_f64().is_none_or(|at| now - at > NOTE_EVERY) {
            let noted = self.change(|list| {
                list.iter_mut().filter(|t| t["id"] == id.as_str()).for_each(|t| t["last_used"] = json!(now));
                Ok(())
            });
            // Not worth refusing the request for
            if let Err(e) = noted {
                tracing::warn!("when a token was last used wasn't noted: {e}");
            }
        }
        let mode = found["scopes"]["write_mode"].as_str().filter(|m| !m.is_empty()).map_or(Some(Mode::ReadOnly), Mode::named);
        Some(Token { id, name: text("name"), mode })
    }
}

/// The token in an `Authorization` header. Other schemes and other bearers aren't ours.
pub fn in_header(header: &str) -> Option<&str> {
    let (scheme, value) = header.trim().split_once(' ')?;
    Some(value.trim()).filter(|v| scheme.eq_ignore_ascii_case("bearer") && v.starts_with(PREFIX))
}

fn shown(token: &Value) -> Value {
    let expires = &token["expires"];
    json!({
        "id": token["id"], "name": token["name"], "mode": token["scopes"]["write_mode"], "created": token["created"],
        "created_by": token["created_by"].as_str().unwrap_or_default(), "expires": expires,
        "expired": expires.as_f64().is_some_and(|at| at != 0.0 && at <= now()), "last_used": token["last_used"],
    })
}

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    let fits = (1..=40).contains(&name.chars().count()) && !name.chars().any(|c| u32::from(c) < 32);
    if fits { Ok(name) } else { refused("Give the token a name of up to 40 characters.") }
}

fn checked(mode: Option<&str>, days: Option<i64>) -> Result<()> {
    if mode.is_some_and(|m| Mode::named(m).is_none()) {
        return refused("Pick one of the listed permissions.");
    }
    if days.is_some_and(|d| !EXPIRY_DAYS.contains(&d)) {
        return refused("Pick one of the listed expiry choices.");
    }
    Ok(())
}

fn is_free(list: &[Value], name: &str, own: &str) -> Result<()> {
    let taken = list.iter().any(|t| t["id"] != own && t["name"].as_str().is_some_and(|n| n.to_lowercase() == name.to_lowercase()));
    if taken { refused("A token with that name already exists.") } else { Ok(()) }
}
