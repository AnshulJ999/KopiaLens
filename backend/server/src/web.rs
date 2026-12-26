//! Requests KopiaLens sends itself: to its own kopia servers on this computer, and to the few addresses outside that
//! somebody switched on. And the certificates it makes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use kopialens_state::files::save;
use serde_json::{Value, json};
use ureq::Agent;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

use crate::App;

/// Days a certificate made here is good for, and how many before the end it is replaced.
const CERTIFICATE_DAYS: i64 = 825;
const CERTIFICATE_RENEWAL: i64 = 30;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Transport(ureq::Error),
    #[error("{1}")]
    Refused(u16, String),
    #[error("the answer can't be read: {0}")]
    Unreadable(String),
}

impl Error {
    pub fn is_about_https(&self) -> bool {
        matches!(self, Error::Transport(ureq::Error::Tls(_) | ureq::Error::Rustls(_)))
    }
}

fn agent(tls: TlsConfig, limit: Duration) -> Agent {
    settings(limit).tls_config(tls).build().into()
}

fn settings(limit: Duration) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Agent::config_builder().timeout_global(Some(limit)).timeout_connect(Some(Duration::from_secs(5))).http_status_as_error(false)
}

/// Answers that are read whole have no size anybody could know before.
fn whole(answer: &mut ureq::http::Response<ureq::Body>) -> Result<String, Error> {
    answer.body_mut().with_config().limit(u64::MAX).read_to_string().map_err(|e| Error::Unreadable(e.to_string()))
}

/// Reads an answer. One that says no carries its reason in a field, or none.
fn read(answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, Error> {
    let mut answer = answer.map_err(Error::Transport)?;
    let status = answer.status();
    let text = whole(&mut answer)?;
    let value: Option<Value> = serde_json::from_str(&text).ok();
    if !status.is_success() {
        let said = value.as_ref().and_then(|v| ["error", "message", "detail"].iter().find_map(|f| v[*f].as_str()));
        return Err(Error::Refused(status.as_u16(), said.map_or_else(|| format!("status {status}"), str::to_owned)));
    }
    if text.trim().is_empty() { Ok(json!({})) } else { value.ok_or_else(|| Error::Unreadable(text.chars().take(80).collect())) }
}

/// Talks to one of KopiaLens's own kopia servers.
pub struct Client {
    agent: Agent,
    address: String,
    login: String,
}

impl Client {
    /// `trusted`: the certificate the server was started with, and the only one that is believed.
    pub fn new(address: &str, user: &str, password: &str, trusted: Option<&Path>) -> Result<Client, String> {
        let tls = match trusted {
            None => TlsConfig::default(),
            Some(file) => {
                let pem = std::fs::read(file).map_err(|e| e.to_string())?;
                let certificate = Certificate::from_pem(&pem).map_err(|e| e.to_string())?;
                TlsConfig::builder().root_certs(RootCerts::new_with_certs(&[certificate])).build()
            }
        };
        let login = format!("Basic {}", BASE64_STANDARD.encode(format!("{user}:{password}")));
        Ok(Client { agent: agent(tls, Duration::from_secs(30)), address: address.to_owned(), login })
    }

    /// For a server on this computer that many threads ask at once, and that may have to fetch its answers from far away.
    pub fn busy(address: &str, user: &str, password: &str, at_once: usize) -> Client {
        const LIMIT: Duration = Duration::from_secs(600);
        let agent = settings(LIMIT).max_idle_connections(at_once.max(1)).max_idle_connections_per_host(at_once.max(1)).build().into();
        Client { agent, address: address.to_owned(), login: format!("Basic {}", BASE64_STANDARD.encode(format!("{user}:{password}"))) }
    }

    /// An answer that is a text of its own.
    pub fn text(&self, path: &str) -> Result<String, Error> {
        let mut answer = self.agent.get(format!("{}{path}", self.address)).header("Authorization", &self.login).call().map_err(Error::Transport)?;
        let (status, text) = (answer.status(), whole(&mut answer)?);
        if status.is_success() { Ok(text) } else { Err(Error::Refused(status.as_u16(), text.chars().take(200).collect())) }
    }

    pub fn get(&self, path: &str) -> Result<Value, Error> {
        read(self.agent.get(format!("{}{path}", self.address)).header("Authorization", &self.login).call())
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, Error> {
        read(self.agent.post(format!("{}{path}", self.address)).header("Authorization", &self.login).send_json(body))
    }

    pub fn put(&self, path: &str, body: &Value) -> Result<Value, Error> {
        read(self.agent.put(format!("{}{path}", self.address)).header("Authorization", &self.login).send_json(body))
    }

    /// The same with values behind the `?` and nothing in the body.
    pub fn post_to(&self, path: &str, query: &[(&str, String)]) -> Result<Value, Error> {
        let request = query.iter().fold(self.agent.post(format!("{}{path}", self.address)), |r, (name, value)| r.query(*name, value));
        read(request.header("Authorization", &self.login).send_json(json!({})))
    }
}

/// Where Linux systems keep the certificates they trust. Small container images have none of these.
#[cfg(target_os = "linux")]
const TRUSTED: [&str; 5] =
    ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem", "/etc/ssl/ca-bundle.pem", "/etc/ssl/cert.pem"];

/// This computer's own certificates, or the ones that come with KopiaLens where it has none.
fn trusted() -> (RootCerts, &'static str) {
    #[cfg(target_os = "linux")]
    if std::env::var_os("SSL_CERT_FILE").is_none() && std::env::var_os("SSL_CERT_DIR").is_none() && !TRUSTED.iter().any(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0)) {
        return (RootCerts::WebPki, "the bundle that comes with KopiaLens");
    }
    (RootCerts::PlatformVerifier, "the system default")
}

/// Whose certificates are believed, for people.
pub fn trusts() -> &'static str {
    trusted().1
}

/// For addresses outside, trusted as far as this computer trusts them.
pub fn outside(limit: Duration) -> Agent {
    agent(TlsConfig::builder().root_certs(trusted().0).build(), limit)
}

/// For a server somebody named by hand and that has a certificate of its own making.
pub fn unchecked(limit: Duration) -> Agent {
    agent(TlsConfig::builder().disable_verification(true).build(), limit)
}

/// The last failed request to each service, for a report about problems.
#[derive(Default)]
pub struct Failures(Mutex<BTreeMap<&'static str, Failure>>);

#[derive(Clone)]
pub struct Failure {
    pub at: f64,
    pub error: String,
    pub is_about_https: bool,
}

impl Failures {
    /// Being offline is normal and stays quiet. A certificate that isn't believed is something to put right.
    pub fn note(&self, what: &'static str, error: &Error) {
        let failure = Failure { at: kopialens_state::now(), error: error.to_string().chars().take(300).collect(), is_about_https: error.is_about_https() };
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_known = all.insert(what, failure.clone()).is_some_and(|before| before.is_about_https);
        if failure.is_about_https && !is_known {
            tracing::warn!("{what}: the certificate isn't believed ({}); certificates: {}", failure.error, trusts());
        } else {
            tracing::debug!("{what} failed: {}", failure.error);
        }
    }

    pub fn all(&self) -> BTreeMap<&'static str, Failure> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

pub fn name_and_version() -> String {
    format!("KopiaLens/{}", crate::version::VERSION)
}

/// Reads what lies at an address outside, up to a size.
pub fn bytes_from(address: &str, limit: Duration, largest: u64) -> Result<Vec<u8>, Error> {
    let mut answer = outside(limit).get(address).header("User-Agent", "KopiaLens").call().map_err(Error::Transport)?;
    let status = answer.status();
    if !status.is_success() {
        return Err(Error::Refused(status.as_u16(), format!("status {status}")));
    }
    answer.body_mut().with_config().limit(largest).read_to_vec().map_err(|e| Error::Unreadable(e.to_string()))
}

pub fn text_from(address: &str, limit: Duration, largest: u64) -> Result<String, Error> {
    Ok(String::from_utf8_lossy(&bytes_from(address, limit, largest)?).into_owned())
}

/// Sends JSON to a service and reads what it says.
pub fn ask(address: &str, body: &Value, limit: Duration) -> Result<Value, Error> {
    read(outside(limit).post(address).header("User-Agent", name_and_version()).send_json(body))
}

// ---- KopiaLens's own webhook, for what kopia doesn't tell about itself

fn weight(level: &str) -> u8 {
    match level {
        "error" => 2,
        "warn" | "notice" => 1,
        _ => 0,
    }
}

/// Sends one message now. `is_test`: also when its level is one that isn't sent.
pub fn send(app: &App, title: &str, body: &str, level: &str, is_test: bool) -> Result<(), String> {
    let settings = app.own.settings.get("notify_webhook");
    let word = |name: &str| settings[name].as_str().unwrap_or_default().trim().to_owned();
    let address = word("url");
    if address.is_empty() {
        return Err("no webhook address is set".into());
    }
    let least = word("level");
    if !is_test && weight(level) < weight(if least.is_empty() { "warn" } else { &least }) {
        return Ok(());
    }
    let mut request = outside(Duration::from_secs(15)).post(&address);
    let headers: Vec<(String, String)> = settings["headers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|h| h.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect();
    for (name, value) in &headers {
        request = request.header(name, value);
    }
    let has = |name: &str| headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
    let answer = if word("format") == "json" {
        let (here, now) = (TimeZone::system(), Timestamp::now());
        let minutes = here.to_offset(now).seconds() / 60;
        let time = format!("{}{}{:02}{:02}", here.to_datetime(now).strftime("%Y-%m-%dT%H:%M:%S"), if minutes < 0 { '-' } else { '+' }, minutes.abs() / 60, minutes.abs() % 60);
        request.send_json(json!({"app": "KopiaLens", "title": title, "message": body, "level": level, "time": time}))
    } else {
        // Headers can't carry other letters
        if !has("Title") {
            request = request.header("Title", title.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '?' }).collect::<String>());
        }
        if level == "error" && !has("Priority") {
            request = request.header("Priority", "high");
        }
        request.send(if body.is_empty() { title } else { body })
    };
    match answer {
        Ok(a) if a.status().is_success() => Ok(()),
        Ok(a) => Err(format!("the address answered with status {}", a.status())),
        Err(e) => Err(e.to_string()),
    }
}

/// Sends a message without waiting for it. Nothing fails because of it.
pub fn tell(app: &App, title: &str, body: &str, level: &'static str) {
    if app.own.settings.get("notify_webhook")["url"].as_str().is_none_or(|u| u.trim().is_empty()) {
        return;
    }
    let Some(app) = app.me() else { return };
    let (title, body) = (title.to_owned(), body.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = send(&app, &title, &body, level, false) {
            tracing::warn!("notification webhook failed: {e}");
        }
    });
}

// ---- kopia's words

/// The line that says what went wrong: kopia writes it last, after its progress.
pub fn last_words(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let is_note = |l: &str| ["to disable", "alternatively"].iter().any(|n| l.to_lowercase().starts_with(n));
    lines.rfind(|l| !is_note(l)).map(|l| crate::programs::explained(&l.chars().take(300).collect::<String>())).unwrap_or_default()
}

// ---- certificates

fn is_good(file: &Path) -> bool {
    crate::door::good_until(file).is_some_and(|end| (end - Timestamp::now().as_second()) > CERTIFICATE_RENEWAL * 86400)
}

/// A certificate KopiaLens signed itself, with its key: made at the first use, and again before it ends.
pub fn certificate(folder: &Path, name: &str, names: &[&str]) -> Result<(PathBuf, PathBuf), String> {
    let (cert, key) = (folder.join(format!("{name}.crt")), folder.join(format!("{name}.key")));
    if key.is_file() && is_good(&cert) {
        return Ok((cert, key));
    }
    let say = |e: &dyn std::fmt::Display| e.to_string();
    let mut wanted = rcgen::CertificateParams::new(names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>()).map_err(|e| say(&e))?;
    wanted.distinguished_name = rcgen::DistinguishedName::new();
    wanted.distinguished_name.push(rcgen::DnType::CommonName, "KopiaLens");
    wanted.distinguished_name.push(rcgen::DnType::OrganizationName, "KopiaLens (self-signed)");
    wanted.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let now = time::OffsetDateTime::now_utc();
    wanted.not_before = now - time::Duration::minutes(5);
    wanted.not_after = now + time::Duration::days(CERTIFICATE_DAYS);
    let pair = rcgen::KeyPair::generate().map_err(|e| say(&e))?;
    let made = wanted.self_signed(&pair).map_err(|e| say(&e))?;
    std::fs::create_dir_all(folder).map_err(|e| say(&e))?;
    save(&key, pair.serialize_pem().as_bytes()).map_err(|e| say(&e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).map_err(|e| say(&e))?;
    }
    save(&cert, made.pem().as_bytes()).map_err(|e| say(&e))?;
    tracing::info!("made a self-signed HTTPS certificate for {} (valid {CERTIFICATE_DAYS} days)", names.join(", "));
    Ok((cert, key))
}
