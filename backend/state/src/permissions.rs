//! How much KopiaLens may change in a repository, and what an API token may do.
//!
//! There is one write mode for the whole app and, if wanted, another for a repository. Each token has one too, and
//! the stricter of the two holds. Some requests need a person's approval as well, whatever the mode.

mod tables;

use std::collections::HashMap;

use serde_json::Value;

use tables::{DRY_KINDS, JOBS, READS, ROUTES, WRITES};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    ReadOnly,
    Restores,
    NonDestructive,
    Full,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::ReadOnly, Mode::Restores, Mode::NonDestructive, Mode::Full];

    pub fn name(self) -> &'static str {
        match self {
            Mode::ReadOnly => "read_only",
            Mode::Restores => "restores",
            Mode::NonDestructive => "non_destructive",
            Mode::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::ReadOnly => "Read-only",
            Mode::Restores => "Restores allowed",
            Mode::NonDestructive => "Non-destructive",
            Mode::Full => "Full Access",
        }
    }

    pub fn named(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// What a route is to a token. Those after `Never` depend on what is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Changes nothing.
    Read,
    /// Changes KopiaLens's own state, on the safe side.
    App,
    /// Changes a repository, as far as the write mode allows.
    Repository,
    /// Needs a person's approval.
    Person,
    /// Sets or shows a secret, manages tokens, or decides an approval.
    Never,
    Job,
    PolicySave,
    Settings,
    WriteMode,
    EncryptionLevel,
    TurnOn,
    Access,
    KopiaReadOnly,
    Export,
}

/// A request as far as permissions look at it.
pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub body: &'a Value,
    pub query: &'a HashMap<String, String>,
}

/// What the rules have to ask about the current state.
pub trait Current {
    fn mode(&self, repo: Option<&str>) -> Mode;
    fn app_mode(&self) -> Mode;
    /// Whether these changes of a policy lower a retention number or remove it. What can't be told counts as yes.
    fn lowers_retention(&self, repo: &str, target: &str, changes: &Value) -> bool;
    /// The encryption level from 0 (off) up, and the place of a level by its name.
    fn encryption(&self) -> usize;
    fn encryption_named(&self, name: &str) -> Option<usize>;
    /// The access mode, from the strictest (0) on, and the place of a mode by its name.
    fn access(&self) -> usize;
    fn access_named(&self, name: &str) -> Option<usize>;
}

fn is_dry(kind: &str, params: &Value) -> bool {
    crate::settings::truth(&params["dry"]) && DRY_KINDS.contains(&kind)
}

/// Whether a kind of job can be rehearsed.
pub fn can_rehearse(kind: &str) -> bool {
    DRY_KINDS.contains(&kind)
}

/// The write mode a request needs. `None`: it changes no repository.
pub fn needed(method: &str, path: &str, body: &Value) -> Option<Mode> {
    if (method, path) != ("POST", "/api/jobs/start") {
        return ROUTES.iter().find(|(m, p, _)| (*m, *p) == (method, path)).map(|(_, _, mode)| *mode);
    }
    let (kind, params) = (body["kind"].as_str().unwrap_or_default(), &body["params"]);
    if is_dry(kind, params) {
        return None;
    }
    // Excluding something and deleting it as well
    if kind == "policy_write" && crate::settings::truth(&params["then"]) {
        return Some(Mode::Full);
    }
    JOBS.iter().find(|(k, _)| *k == kind).map_or(Some(Mode::Full), |(_, mode)| *mode)
}

/// Whether a route can change a repository at all.
pub fn is_gated(method: &str, path: &str) -> bool {
    (method, path) == ("POST", "/api/jobs/start") || ROUTES.iter().any(|(m, p, _)| (*m, *p) == (method, path))
}

/// The changes of one policy write. A job sends them side by side, a save inside `changes`.
pub fn policy_changes(write: &Value) -> Value {
    if write["changes"].is_object() {
        return write["changes"].clone();
    }
    ["add", "remove", "delete_policy", "fields"].iter().filter_map(|k| Some(((*k).to_owned(), write.get(k)?.clone()))).collect::<serde_json::Map<_, _>>().into()
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

fn job(body: &Value, current: &dyn Current) -> Rule {
    let (kind, params) = (body["kind"].as_str().unwrap_or_default(), &body["params"]);
    if ["remove_files", "prune_versions", "snapshot_delete", "source_delete"].contains(&kind) {
        return if is_dry(kind, params) { Rule::Read } else { Rule::Person };
    }
    if kind == "encryption_level" {
        return Rule::Person;
    }
    if kind == "policy_write" {
        // The policies are written for real even when what follows is only a rehearsal
        let lowers = |w: &Value| current.lowers_retention(&text(&body["repo"]), &text(&w["target"]), &policy_changes(w));
        if crate::settings::truth(&params["then"]) || params["writes"].as_array().is_some_and(|l| l.iter().any(lowers)) {
            return Rule::Person;
        }
    }
    if JOBS.iter().any(|(k, _)| *k == kind) { Rule::Repository } else { Rule::Person }
}

fn settings(body: &Value) -> Rule {
    let empty = serde_json::Map::new();
    let own = body["kopialens"].as_object().unwrap_or(&empty);
    // Saving these is refused anyway, so there is nothing to approve
    if own.keys().any(|k| crate::settings::ELSEWHERE.iter().any(|(name, _)| name == k)) {
        return Rule::App;
    }
    let others = body.as_object().is_some_and(|b| b.keys().any(|k| k != "kopialens" && k != "backblaze"));
    if others || own.contains_key("session_days") { Rule::Person } else { Rule::App }
}

/// Whether a path is one of a pattern's, such as `/api/tokens/{token_id}`.
fn fits(pattern: &str, path: &str) -> bool {
    let (mut wanted, mut parts) = (pattern.split('/'), path.split('/'));
    loop {
        match (wanted.next(), parts.next()) {
            (None, None) => return true,
            (Some(w), Some(p)) if w == p || w.starts_with('{') && !p.is_empty() => {}
            _ => return false,
        }
    }
}

fn listed_as(table: &'static [(&str, &str, Rule)], method: &str, path: &str) -> Option<(&'static str, Rule)> {
    let of_method = || table.iter().filter(|(m, _, _)| *m == method);
    let found = of_method().find(|(_, r, _)| *r == path).or_else(|| of_method().find(|(_, r, _)| fits(r, path)));
    found.map(|(_, r, rule)| (*r, *rule))
}

/// The pattern of a route that changes something.
pub fn pattern(method: &str, path: &str) -> Option<&'static str> {
    listed_as(WRITES, method, path).map(|(pattern, _)| pattern)
}

/// What a request is to a token.
pub fn sorted(request: &Request, current: &dyn Current) -> Rule {
    let Request { method, path, body, query } = request;
    let looks = ["GET", "HEAD", "OPTIONS"].contains(method);
    let (table, method, other) = if looks { (READS, "GET", Rule::Read) } else { (WRITES, *method, Rule::Person) };
    let rule = listed_as(table, method, path).map_or(other, |(_, rule)| rule);
    let safe = |yes: bool| if yes { Rule::App } else { Rule::Person };
    match rule {
        Rule::Job => job(body, current),
        Rule::PolicySave if current.lowers_retention(&text(&body["repo"]), &text(&body["target"]), &body["changes"]) => Rule::Person,
        Rule::PolicySave => Rule::Repository,
        Rule::Settings => settings(body),
        Rule::WriteMode => {
            let repo = body["repo"].as_str();
            let new = match body["mode"].as_str().filter(|m| !m.is_empty()) {
                Some(name) => Mode::named(name),
                None => repo.map(|_| current.app_mode()),
            };
            safe(new.is_some_and(|new| new <= current.mode(repo)))
        }
        Rule::EncryptionLevel => safe(current.encryption_named(&text(&body["level"]).trim().to_lowercase()).is_some_and(|new| new >= current.encryption())),
        Rule::TurnOn => safe(body["on"] == true),
        // Only a stricter mode, with nothing else changed
        Rule::Access => {
            let sent: Vec<&String> = body.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()).map(|(k, _)| k).collect();
            safe(sent == ["access"] && body["access"].as_str().and_then(|m| current.access_named(m)).is_some_and(|new| new <= current.access()))
        }
        // Agreeing that other programs lose the connection is a person's choice
        Rule::KopiaReadOnly => safe(body["on"] == true && !crate::settings::truth(&body["shared_ok"])),
        Rule::Export => {
            let groups = query.get("groups").filter(|g| !g.is_empty()).map_or("settings,repos", String::as_str);
            if groups.split(',').filter(|g| !g.is_empty()).all(|g| g == "settings" || g == "repos") { Rule::Read } else { Rule::Never }
        }
        plain => plain,
    }
}

/// Why a token may not do something.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its own mode doesn't allow it.
    Mode(String),
    /// A person has to approve it first.
    Person,
    Never,
}

impl Refused {
    pub fn kind(&self) -> &'static str {
        match self {
            Refused::Mode(_) => "mode",
            Refused::Person => "person",
            Refused::Never => "never",
        }
    }

    pub fn text(&self) -> String {
        match self {
            Refused::Mode(text) => text.clone(),
            Refused::Person => "This needs the user's approval in KopiaLens.".into(),
            Refused::Never => "This step stays with the user in KopiaLens; an API token can never do it.".into(),
        }
    }
}

/// Whether a token with this mode may make a request. An approval never lifts a token above its own mode.
pub fn check(mode: Option<Mode>, request: &Request, current: &dyn Current) -> Result<(), Refused> {
    let rule = sorted(request, current);
    if rule == Rule::Read {
        return Ok(());
    }
    if rule == Rule::Never {
        return Err(Refused::Never);
    }
    let need = if rule == Rule::App { None } else { needed(request.method, request.path, request.body) };
    if rule == Rule::Repository && need.is_none() {
        return Ok(());
    }
    let label = mode.unwrap_or(Mode::ReadOnly).label();
    let Some(mode) = mode.filter(|m| *m != Mode::ReadOnly) else {
        return Err(Refused::Mode(format!("This token is {label}, so it can't change anything.")));
    };
    if let Some(need) = need.filter(|need| mode < *need) {
        return Err(Refused::Mode(format!("This token is {label}. This needs {}.", need.label())));
    }
    if rule == Rule::Person { Err(Refused::Person) } else { Ok(()) }
}

/// The jobs and routes with the mode each needs, for the screens.
pub fn listed() -> (serde_json::Map<String, Value>, serde_json::Map<String, Value>) {
    let name = |mode: Option<Mode>| mode.map_or(Value::Null, |m| m.name().into());
    let jobs = JOBS.iter().map(|(kind, mode)| ((*kind).to_owned(), name(*mode))).collect();
    let start = [("POST /api/jobs/start".to_owned(), Value::from("by kind"))];
    let routes = start.into_iter().chain(ROUTES.iter().map(|(m, p, mode)| (format!("{m} {p}"), name(Some(*mode))))).collect();
    (jobs, routes)
}
