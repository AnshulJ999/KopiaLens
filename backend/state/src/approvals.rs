//! Requests of API tokens that wait for a person. An approval is good for one token and exactly the same request,
//! once, for an hour. They are kept in memory only: after a restart, an agent asks again.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use crate::accounts::digest;
use crate::permissions::Mode;
use crate::tokens::Token;
use crate::{now, random};

/// Seconds an approval waits, and holds.
pub const TIME: f64 = 3600.0;
/// Seconds a decided one stays on the list after its time.
const KEPT: f64 = 3600.0;
const LONGEST_REQUEST: usize = 4000;

/// What a person is told about a request.
#[derive(Default)]
pub struct Described {
    pub label: String,
    pub detail: String,
    /// Pairs of a name and its value.
    pub facts: Vec<[String; 2]>,
    pub sample: Vec<Value>,
    pub sample_total: u64,
    pub needs_password: bool,
}

/// A request as a token sent it.
pub struct Sent<'a> {
    pub method: &'a str,
    pub route: &'a str,
    pub path: &'a str,
    pub body: &'a Value,
    pub query: &'a HashMap<String, String>,
}

struct Waiting {
    token: String,
    fingerprint: String,
    expires: f64,
    status: &'static str,
    password_given: bool,
    shown: Value,
}

#[derive(Default)]
pub struct Approvals(Mutex<HashMap<String, Waiting>>);

pub enum Decision {
    Done(Value),
    NotThere,
    /// Somebody decided already, or it expired.
    Settled(String),
}

/// With sorted names, so that the same request sent again is recognised in any order.
fn in_order(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut names: Vec<&String> = map.keys().collect();
            names.sort_unstable();
            names.into_iter().map(|n| (n.clone(), in_order(&map[n]))).collect::<serde_json::Map<_, _>>().into()
        }
        Value::Array(list) => list.iter().map(in_order).collect(),
        other => other.clone(),
    }
}

impl Sent<'_> {
    fn pairs(&self) -> Vec<(&String, &String)> {
        let mut pairs: Vec<_> = self.query.iter().collect();
        pairs.sort_unstable();
        pairs
    }

    fn fingerprint(&self) -> String {
        digest(&json!([self.method, self.path, in_order(self.body), self.pairs()]).to_string())
    }

    fn text(&self) -> String {
        let query: Vec<String> = self.pairs().iter().map(|(k, v)| format!("{k}={v}")).collect();
        let mut text = format!("{} {}", self.method, self.path);
        if !query.is_empty() {
            text += &format!("?{}", query.join("&"));
        }
        if self.body.as_object().is_some_and(|b| !b.is_empty()) {
            text += &format!("\n{}", serde_json::to_string_pretty(self.body).unwrap_or_default());
        }
        text.chars().take(LONGEST_REQUEST).collect()
    }
}

impl Approvals {
    /// The list, with what has expired marked or forgotten.
    fn current(&self) -> MutexGuard<'_, HashMap<String, Waiting>> {
        let (now, mut all) = (now(), self.0.lock().unwrap_or_else(PoisonError::into_inner));
        for one in all.values_mut().filter(|w| ["waiting", "approved"].contains(&w.status) && w.expires <= now) {
            one.set("expired");
        }
        all.retain(|_, w| ["waiting", "approved"].contains(&w.status) || now - w.expires <= KEPT);
        all
    }

    /// The same request of the same token that waits already, or was approved and not used.
    pub fn same(&self, token: &Token, sent: &Sent) -> Option<Value> {
        let fingerprint = sent.fingerprint();
        self.current().values().find(|w| w.token == token.id && w.fingerprint == fingerprint && ["waiting", "approved"].contains(&w.status)).map(|w| w.shown.clone())
    }

    /// Puts a request on the list.
    pub fn ask(&self, token: &Token, sent: &Sent, described: Described) -> Value {
        let (id, now) = (random::hex(4), now());
        let shown = json!({
            "id": id, "token_id": token.id, "token_name": token.name, "token_mode": token.mode.map_or("", Mode::label), "method": sent.method,
            "route": sent.route, "label": described.label, "detail": described.detail, "facts": described.facts, "sample": described.sample,
            "sample_total": described.sample_total, "request": sent.text(), "needs_password": described.needs_password, "created": now,
            "expires": now + TIME, "status": "waiting", "decided_by": null, "decided": null,
        });
        let waiting = Waiting { token: token.id.clone(), fingerprint: sent.fingerprint(), expires: now + TIME, status: "waiting", password_given: false, shown: shown.clone() };
        self.current().insert(id, waiting);
        shown
    }

    /// Uses up an approval for this request: whether its approver gave the password, or why it doesn't count.
    pub fn redeem(&self, id: &str, token: &Token, sent: &Sent) -> Result<bool, String> {
        let mut all = self.current();
        let Some(one) = all.get_mut(id).filter(|w| w.token == token.id) else {
            return Err("There's no such approval request for this token. It may have expired after a restart.".into());
        };
        match one.status {
            "waiting" => Err("This request is still waiting for the user to approve it in KopiaLens.".into()),
            "approved" if one.fingerprint != sent.fingerprint() => Err("This request isn't the one that was approved. Send exactly the approved request.".into()),
            "approved" => {
                one.set("used");
                Ok(one.password_given)
            }
            other => Err(format!("This approval request was {other}. Ask again with a new request.")),
        }
    }

    /// One request. A token sees only its own.
    pub fn one(&self, id: &str, token: Option<&Token>) -> Option<Value> {
        self.current().get(id).filter(|w| token.is_none_or(|t| t.id == w.token)).map(|w| w.shown.clone())
    }

    /// All of them, the newest first.
    pub fn list(&self) -> Vec<Value> {
        let mut out: Vec<Value> = self.current().values().map(|w| w.shown.clone()).collect();
        out.sort_by(|a, b| b["created"].as_f64().unwrap_or(0.0).total_cmp(&a["created"].as_f64().unwrap_or(0.0)));
        out
    }

    pub fn waiting(&self) -> usize {
        self.current().values().filter(|w| w.status == "waiting").count()
    }

    pub fn decide(&self, id: &str, approve: bool, by: &str, password_given: bool) -> Decision {
        let mut all = self.current();
        let Some(one) = all.get_mut(id) else { return Decision::NotThere };
        if one.status != "waiting" {
            return Decision::Settled(format!("This request was already {}.", one.status));
        }
        one.set(if approve { "approved" } else { "denied" });
        one.password_given = password_given;
        one.shown["decided_by"] = json!(by);
        one.shown["decided"] = json!(now());
        Decision::Done(one.shown.clone())
    }
}

impl Waiting {
    fn set(&mut self, status: &'static str) {
        self.status = status;
        self.shown["status"] = json!(status);
    }
}
