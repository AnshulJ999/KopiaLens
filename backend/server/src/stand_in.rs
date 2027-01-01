//! Another server that answers what this one can't yet. Only for previews and tests.

use std::io;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

/// This server has checked every request before it gets there, so the other one only serves this computer.
const TRUSTING: [(&str, &str); 4] = [("KOPIALENS_PROFILE", "desktop"), ("KOPIALENS_ACCESS", "computer"), ("KOPIALENS_HTTPS", "off"), ("KOPIALENS_BIND_HOST", "127.0.0.1")];

pub struct StandIn {
    client: Client<HttpConnector, Body>,
    address: String,
    child: Mutex<Child>,
}

impl StandIn {
    /// Starts it on a free port with the same data folder, and waits until it answers.
    pub async fn start(command: &str, data: &Path) -> io::Result<StandIn> {
        let wrong = |e: String| io::Error::new(io::ErrorKind::InvalidInput, format!("KOPIALENS_STAND_IN: {e}"));
        let words: Vec<String> = serde_json::from_str(command).map_err(|e| wrong(e.to_string()))?;
        let (program, rest) = words.split_first().ok_or_else(|| wrong("it is empty".into()))?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let child = Command::new(program)
            .args(rest)
            .env("KOPIALENS_DATA_DIR", data)
            .env("KOPIALENS_PORT", port.to_string())
            .envs(TRUSTING)
            .env_remove("KOPIALENS_STAND_IN")
            .env_remove("KOPIALENS_PASSWORD")
            .spawn()?;
        let out = StandIn { client: Client::builder(TokioExecutor::new()).build(HttpConnector::new()), address: format!("http://127.0.0.1:{port}"), child: Mutex::new(child) };
        for _ in 0..600 {
            let asked = Request::get(format!("{}/health", out.address)).body(Body::empty()).map_err(|e| wrong(e.to_string()))?;
            if out.client.request(asked).await.is_ok_and(|r| r.status().is_success()) {
                tracing::info!("the stand-in answers on port {port}");
                return Ok(out);
            }
            if out.child.lock().unwrap_or_else(PoisonError::into_inner).try_wait()?.is_some() {
                return Err(io::Error::other("the stand-in ended at once"));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        out.stop();
        Err(io::Error::other("the stand-in didn't answer within a minute"))
    }

    /// Passes a request on. `session`: the cookie that signs it in there, since both read the same accounts.
    pub async fn pass(&self, mut request: Request, session: Option<String>) -> Response {
        let headers = request.headers_mut();
        for name in [header::HOST, header::AUTHORIZATION] {
            headers.remove(name);
        }
        for name in ["x-forwarded-for", "x-forwarded-proto", "x-ingress-path"] {
            headers.remove(name);
        }
        if let Some(session) = session.and_then(|s| HeaderValue::from_str(&s).ok()) {
            headers.insert(header::COOKIE, session);
        }
        let path = request.uri().path_and_query().map_or("/", |p| p.as_str());
        match Uri::try_from(format!("{}{path}", self.address)) {
            Ok(uri) => *request.uri_mut() = uri,
            Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        }
        match self.client.request(request).await {
            Ok(response) => response.map(Body::new),
            Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        }
    }

    pub fn stop(&self) {
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop();
    }
}
