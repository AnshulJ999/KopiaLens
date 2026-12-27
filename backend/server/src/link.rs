//! Talking to another KopiaLens. One that serves HTTPS with a certificate it made itself is known again by that certificate:
//! whoever joins it takes the certificate it shows then, and later no other one.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::http::{Request, Uri};
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme};

use crate::web;

#[derive(Debug, thiserror::Error)]
pub enum Problem {
    #[error("Couldn't reach KopiaLens at this address ({0}).")]
    Unreachable(String),
    #[error("KopiaLens shows another certificate than before. If that is right, add this computer again with a new code.")]
    OtherCertificate,
    #[error("{1}")]
    Refused(u16, String),
    #[error("What answers at this address isn't KopiaLens.")]
    Strange,
}

/// How the other side is known to be the right one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// As this computer trusts any other address, or over plain HTTP.
    System,
    /// By the SHA-256 of its certificate.
    Certificate(String),
}

#[derive(Clone)]
pub struct Link {
    pub address: String,
    pub token: Option<String>,
    pub trust: Trust,
}

/// Believes one certificate, or notes the first one it sees.
#[derive(Debug)]
struct Only {
    wanted: Option<String>,
    seen: Mutex<Option<String>>,
    ciphers: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Only {
    fn verify_server_cert(&self, shown: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, TlsError> {
        let print: String = Sha256::digest(shown).iter().map(|b| format!("{b:02x}")).collect();
        let is_it = self.wanted.as_ref().is_none_or(|w| *w == print);
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(print);
        if is_it { Ok(ServerCertVerified::assertion()) } else { Err(TlsError::General("another certificate".into())) }
    }

    fn verify_tls12_signature(&self, message: &[u8], shown: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(message, shown, signed, &self.ciphers.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], shown: &CertificateDer<'_>, signed: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(message, shown, signed, &self.ciphers.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.ciphers.signature_verification_algorithms.supported_schemes()
    }
}

/// An address as somebody types it, made whole.
pub fn cleaned(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches('/');
    let whole = if address.contains("://") { address.to_owned() } else { format!("http://{address}") };
    let uri: Uri = whole.parse().ok()?;
    let is_web = matches!(uri.scheme_str(), Some("http" | "https"));
    (is_web && uri.host().is_some_and(|h| !h.is_empty()) && uri.query().is_none()).then_some(whole)
}

impl Link {
    /// The first contact: finds out how this address can be trusted from now on, and gives the answer to one question.
    pub fn first(address: &str, path: &str, body: &Value) -> Result<(Trust, Value), Problem> {
        let limit = Duration::from_secs(30);
        let link = Link { address: address.to_owned(), token: None, trust: Trust::System };
        let content = body.to_string().into_bytes();
        match link.by_system("POST", path, "application/json", content.clone(), limit) {
            Err(web::Error::Transport(e)) if address.starts_with("https://") && is_certificate(&e) => {
                let (seen, answer) = link.by_certificate(None, "POST", path, "application/json", content, limit)?;
                Ok((Trust::Certificate(seen), read(answer)?))
            }
            answer => Ok((Trust::System, read(answer.map_err(problem)?)?)),
        }
    }

    pub fn ask(&self, path: &str, body: &Value, limit: Duration) -> Result<Value, Problem> {
        read(self.call("POST", path, "application/json", body.to_string().into_bytes(), limit)?)
    }

    pub fn send(&self, path: &str, content: Vec<u8>, limit: Duration) -> Result<Value, Problem> {
        read(self.call("POST", path, "application/octet-stream", content, limit)?)
    }

    pub fn fetch(&self, path: &str, limit: Duration) -> Result<Vec<u8>, Problem> {
        self.call("GET", path, "application/octet-stream", vec![], limit)
    }

    fn call(&self, method: &str, path: &str, kind: &str, content: Vec<u8>, limit: Duration) -> Result<Vec<u8>, Problem> {
        match &self.trust {
            Trust::System => self.by_system(method, path, kind, content, limit).map_err(problem),
            Trust::Certificate(print) => self.by_certificate(Some(print), method, path, kind, content, limit).map(|a| a.1),
        }
    }

    fn by_system(&self, method: &str, path: &str, kind: &str, content: Vec<u8>, limit: Duration) -> Result<Vec<u8>, web::Error> {
        let unreadable = |e: axum::http::Error| web::Error::Unreadable(e.to_string());
        let request = self.request(method, path, kind);
        let mut answer = web::outside(limit).run(request.body(content).map_err(unreadable)?).map_err(web::Error::Transport)?;
        let content = answer.body_mut().with_config().limit(u64::MAX).read_to_vec().map_err(|e| web::Error::Unreadable(e.to_string()))?;
        if answer.status().is_success() { Ok(content) } else { Err(web::Error::Refused(answer.status().as_u16(), reason(&content))) }
    }

    fn request(&self, method: &str, path: &str, kind: &str) -> axum::http::request::Builder {
        let request = Request::builder().method(method).uri(format!("{}{path}", self.address)).header("Content-Type", kind).header("User-Agent", web::name_and_version());
        match &self.token {
            Some(token) => request.header("Authorization", format!("Bearer {token}")),
            None => request,
        }
    }

    /// The same over a connection of its own, that ends with the answer. Which certificate was shown comes with it.
    fn by_certificate(&self, wanted: Option<&str>, method: &str, path: &str, kind: &str, content: Vec<u8>, limit: Duration) -> Result<(String, Vec<u8>), Problem> {
        let gone = |e: &dyn std::fmt::Display| Problem::Unreachable(e.to_string());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| gone(&e))?;
        let ciphers = Arc::new(aws_lc_rs::default_provider());
        let only = Arc::new(Only { wanted: wanted.map(str::to_owned), seen: Mutex::default(), ciphers: ciphers.clone() });
        let config = ClientConfig::builder_with_provider(ciphers).with_safe_default_protocol_versions().map_err(|e| gone(&e))?;
        let config = config.dangerous().with_custom_certificate_verifier(only.clone()).with_no_client_auth();
        let uri: Uri = format!("{}{path}", self.address).parse().map_err(|e| gone(&e))?;
        let host = uri.host().unwrap_or_default().to_owned();
        let place = uri.path_and_query().map_or("/", |p| p.as_str()).to_owned();
        let request = self.request(method, path, kind).header("Host", uri.authority().map_or("", |a| a.as_str())).uri(place);
        let request = request.body(Full::new(axum::body::Bytes::from(content))).map_err(|e| gone(&e))?;
        let work = async {
            let address = (host.trim_matches(['[', ']']).to_owned(), uri.port_u16().unwrap_or(443));
            let stream = tokio::net::TcpStream::connect(address).await.map_err(|e| gone(&e))?;
            let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned()).map_err(|e| gone(&e))?;
            let stream = TlsConnector::from(Arc::new(config)).connect(name, stream).await;
            let seen = only.seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let stream = stream.map_err(|e| if wanted.is_some() && seen.as_deref() != wanted && seen.is_some() { Problem::OtherCertificate } else { gone(&e) })?;
            let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(|e| gone(&e))?;
            tokio::spawn(connection);
            let answer = sender.send_request(request).await.map_err(|e| gone(&e))?;
            let status = answer.status();
            let content = answer.into_body().collect().await.map_err(|e| gone(&e))?.to_bytes().to_vec();
            if status.is_success() { Ok((seen.unwrap_or_default(), content)) } else { Err(Problem::Refused(status.as_u16(), reason(&content))) }
        };
        runtime.block_on(async { tokio::time::timeout(limit, work).await.unwrap_or_else(|_| Err(gone(&"it took too long"))) })
    }
}

/// Whether a certificate isn't believed, or anything else is wrong with HTTPS.
fn is_certificate(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => true,
        // Some systems wrap it into a failed read
        ureq::Error::Io(e) => e.get_ref().is_some_and(|inner| inner.is::<TlsError>()),
        _ => false,
    }
}

fn problem(e: web::Error) -> Problem {
    match e {
        web::Error::Refused(status, text) => Problem::Refused(status, text),
        other => Problem::Unreachable(other.to_string()),
    }
}

/// Why the other side says no.
fn reason(content: &[u8]) -> String {
    let said: Option<Value> = serde_json::from_slice(content).ok();
    let text = said.as_ref().and_then(|v| v["detail"].as_str().map(str::to_owned));
    text.unwrap_or_else(|| String::from_utf8_lossy(content).chars().take(200).collect())
}

/// A value as part of an address.
pub fn quoted(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

/// 64 hexadecimal digits as the bytes they stand for.
pub fn bytes_of(digits: &str) -> Option<[u8; 32]> {
    let all: Option<Vec<u8>> = (0..32).map(|i| u8::from_str_radix(digits.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    all?.try_into().ok()
}

fn read(content: Vec<u8>) -> Result<Value, Problem> {
    serde_json::from_slice(&content).map_err(|_| Problem::Strange)
}
