//! Talking to KopiaLens, and waiting for somebody to approve what a token may not do alone.

use std::net::IpAddr;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::{HeaderMap, Request, Uri};
use ureq::tls::{RootCerts, TlsConfig};

use crate::shown;

const APPROVAL: &str = "X-KopiaLens-Approval";
const NEEDS: &str = "X-KopiaLens-Needs";
/// Asking kopia what a removal would do can take minutes.
const PATIENCE: Duration = Duration::from_secs(600);

/// Why a command ends early, and the exit code that says so.
#[derive(Debug)]
pub struct Failed {
    pub text: String,
    pub code: u8,
}

impl Failed {
    pub const USAGE: u8 = 2;
    pub const REFUSED: u8 = 3;
    pub const WAITING: u8 = 4;

    pub fn new(text: impl Into<String>, code: u8) -> Failed {
        Failed { text: text.into(), code }
    }
}

struct Reply {
    status: u16,
    headers: HeaderMap,
    content: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }

    fn reason(&self) -> String {
        match serde_json::from_slice::<Value>(&self.content) {
            Ok(Value::Object(said)) => match said.get("detail") {
                Some(Value::String(text)) => text.clone(),
                other => shown::json(other.unwrap_or(&Value::Null)),
            },
            _ => String::from_utf8_lossy(&self.content).chars().take(300).collect(),
        }
    }
}

pub struct Client {
    pub url: String,
    pub token: Option<String>,
    /// A request that was approved before.
    pub approval: Option<String>,
    pub waits: bool,
    pub is_insecure: bool,
    /// Nobody chose this address, so HTTPS is tried where plain HTTP doesn't answer.
    pub is_usual: bool,
}

pub fn quoted(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn is_this_computer(url: &str) -> bool {
    let Some(host) = url.parse::<Uri>().ok().and_then(|u| u.host().map(str::to_owned)) else { return false };
    host == "localhost" || host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok_and(|a| a.is_loopback())
}

impl Client {
    fn agent(&self) -> Agent {
        // No public authority vouches for the certificate KopiaLens makes for itself
        let is_trusted = self.is_insecure || is_this_computer(&self.url);
        let tls = TlsConfig::builder().disable_verification(is_trusted).root_certs(RootCerts::PlatformVerifier).build();
        Agent::config_builder().timeout_global(Some(PATIENCE)).http_status_as_error(false).allow_non_standard_methods(true).tls_config(tls).build().into()
    }

    fn try_once(&self, method: &str, path: &str, body: Option<&Value>, approval: Option<&str>) -> Result<Reply, String> {
        let mut request = Request::builder().method(method).uri(format!("{}{path}", self.url)).header("Accept", "application/json");
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(id) = approval {
            request = request.header(APPROVAL, id);
        }
        let agent = self.agent();
        let answer = match body {
            Some(body) => request.header("Content-Type", "application/json").body(body.to_string()).map(|r| agent.run(r)),
            None => request.body(()).map(|r| agent.run(r)),
        };
        let mut answer = answer.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let content = answer.body_mut().with_config().limit(u64::MAX).read_to_vec().map_err(|e| e.to_string())?;
        Ok(Reply { status: answer.status().as_u16(), headers: answer.headers().clone(), content })
    }

    fn send(&mut self, method: &str, path: &str, body: Option<&Value>, approval: Option<&str>) -> Result<Reply, Failed> {
        let mut answer = self.try_once(method, path, body, approval);
        if answer.is_err() && self.is_usual {
            self.is_usual = false;
            if let Some(rest) = self.url.strip_prefix("http://") {
                self.url = format!("https://{rest}");
                answer = self.try_once(method, path, body, approval);
            }
        }
        answer.map_err(|e| Failed::new(format!("Couldn't reach KopiaLens at {} ({e}). Is it running?", self.url), 1))
    }

    /// One request. What isn't JSON, such as a page of the docs, comes back as text.
    pub fn ask(&mut self, method: &str, path: &str, query: &[(&str, Option<String>)], body: Option<&Value>) -> Result<Value, Failed> {
        let query: Vec<String> = query.iter().filter_map(|(name, value)| Some(format!("{}={}", quoted(name), quoted(value.as_deref()?)))).collect();
        let joint = if path.contains('?') { "&" } else { "?" };
        let path = if query.is_empty() { path.to_owned() } else { format!("{path}{joint}{}", query.join("&")) };
        let approval = self.approval.clone();
        let mut answer = self.send(method, &path, body, approval.as_deref())?;
        if answer.status == 403 && answer.header(NEEDS) == Some("approval") && self.approval.is_none() {
            let waiting = answer.header(APPROVAL).map(str::to_owned);
            if let Some(id) = waiting {
                self.wait_for(&id, &answer.reason())?;
                answer = self.send(method, &path, body, Some(&id))?;
            }
        }
        if answer.status >= 400 {
            let code = if [401, 403].contains(&answer.status) { Failed::REFUSED } else { 1 };
            let reason = answer.reason();
            return Err(Failed::new(
                match answer.header(NEEDS) {
                    Some(needs) => format!("{reason} ({needs})"),
                    None if reason.is_empty() => format!("KopiaLens answered {}.", answer.status),
                    None => reason,
                },
                code,
            ));
        }
        if answer.content.is_empty() {
            return Ok(json!({}));
        }
        Ok(serde_json::from_slice(&answer.content).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&answer.content).into_owned())))
    }

    pub fn get(&mut self, path: &str, query: &[(&str, Option<String>)]) -> Result<Value, Failed> {
        self.ask("GET", path, query, None)
    }

    pub fn post(&mut self, path: &str, body: &Value) -> Result<Value, Failed> {
        self.ask("POST", path, &[], Some(body))
    }

    fn wait_for(&mut self, id: &str, why: &str) -> Result<(), Failed> {
        if !self.waits {
            shown::say(&shown::json(&json!({"approval": id, "status": "waiting", "detail": why})));
            return Err(Failed::new(format!("Left waiting for approval {id}. Run the same command with --approval {id} once it's approved."), Failed::WAITING));
        }
        shown::note(&format!("Waiting for approval in KopiaLens (request {id}). Approve or deny it in Settings > API tokens."));
        loop {
            let answer = self.send("GET", &format!("/api/approvals/{}", quoted(id)), None, None)?;
            let request: Value = Some(&answer).filter(|a| a.status == 200).and_then(|a| serde_json::from_slice(&a.content).ok()).unwrap_or_default();
            match request["status"].as_str() {
                Some("approved") => {
                    shown::note("Approved.");
                    return Ok(());
                }
                Some("waiting") => sleep(Duration::from_secs(2)),
                other => return Err(Failed::new(format!("The request was {}.", other.unwrap_or("dropped")), Failed::REFUSED)),
            }
        }
    }

    /// Follows a job to its end. What it says goes to the error output, so that the answer stays clean.
    pub fn follow(&mut self, job: &Value) -> Result<Value, Failed> {
        let id = job["job_id"].as_str().map(str::to_owned);
        let mut cursor = json!(0);
        loop {
            let mut state = self.get("/api/jobs/status", &[("job_id", id.clone()), ("after", Some(cursor.to_string()))])?;
            for line in state["lines"].as_array().into_iter().flatten() {
                shown::note(line.as_str().unwrap_or_default());
            }
            if state["state"] != "running" {
                if let Some(fields) = state.as_object_mut() {
                    fields.shift_remove("lines");
                }
                return Ok(state);
            }
            if !state["cursor"].is_null() {
                cursor = state["cursor"].take();
            }
            sleep(Duration::from_secs(1));
        }
    }
}
