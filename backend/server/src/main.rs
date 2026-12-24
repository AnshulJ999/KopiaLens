//! KopiaLens's server.
//!
//! What this server doesn't answer itself yet can be passed on to another one (`KOPIALENS_STAND_IN`, a
//! command as a JSON list). That is for previews and tests of an unfinished server only.

mod asked;
mod indexes;
mod panels;
mod refusal;
mod repos;
mod search;
mod stand_in;
mod times;
mod tree;

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post};
use axum::{Json, Router};
use kopialens_index::index::Index;
use serde::Serialize;

use asked::Asked;
use indexes::Indexes;
use refusal::Refusal;
use repos::Repos;
use stand_in::StandIn;

#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

const LARGEST_BODY: usize = 64 << 20;

pub struct App {
    pub repos: Arc<Repos>,
    pub indexes: Arc<Indexes>,
    /// The data folder holds sample data only; nothing on this computer is looked at.
    pub is_demo: bool,
    /// Seconds since 1970 at which the clock stands still, for comparing answers. `None`: it runs.
    clock: Option<f64>,
    stand_in: Option<StandIn>,
}

type Shared = Arc<App>;
type Answer = Result<Response, Refusal>;

impl App {
    /// Seconds since 1970.
    pub fn now(&self) -> f64 {
        self.clock.unwrap_or_else(|| jiff::Timestamp::now().as_microsecond() as f64 / 1e6)
    }
    /// Puts a question to a repository's index, away from the threads that serve requests. When the asker
    /// goes away, the question is told to stop.
    pub async fn ask<T: Send + 'static>(&self, repo: &str, work: impl FnOnce(&Index, &AtomicBool) -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
        struct Gone(Arc<AtomicBool>);
        impl Drop for Gone {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let index = self.indexes.get(repo).await?;
        let stop = Arc::new(AtomicBool::new(false));
        let _gone = Gone(stop.clone());
        tokio::task::spawn_blocking(move || work(&index, &stop)).await.map_err(|e| Refusal::failed(e.to_string()))?
    }
}

pub fn sent(value: impl Serialize) -> Answer {
    Ok(Json(value).into_response())
}

type Waiting = Pin<Box<dyn Future<Output = Response> + Send>>;

/// A route this server answers itself, unless the answer turns out not to be its to give.
fn ours<F, W>(answer: F) -> impl Fn(State<Shared>, Request) -> Waiting + Clone + Send + Sync + 'static
where
    F: Fn(Shared, Asked) -> W + Clone + Send + Sync + 'static,
    W: Future<Output = Answer> + Send + 'static,
{
    move |State(app), request| {
        let answer = answer.clone();
        Box::pin(async move {
            let (parts, body) = request.into_parts();
            let body = match axum::body::to_bytes(body, LARGEST_BODY).await {
                Ok(b) => b,
                Err(e) => return Refusal::bad(e.to_string()).into_response(),
            };
            let mut response = match answer(app.clone(), Asked { parts: parts.clone(), body: body.clone() }).await {
                Err(Refusal::NotOurs) if app.stand_in.is_some() => return pass_on(State(app), Request::from_parts(parts, Body::from(body))).await,
                done => done.unwrap_or_else(IntoResponse::into_response),
            };
            let headers = response.headers_mut();
            headers.insert("x-kopialens-by", HeaderValue::from_static("rust"));
            headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
            headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
            headers.insert("permissions-policy", HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=(), usb=()"));
            response
        })
    }
}

async fn pass_on(State(app): State<Shared>, request: Request) -> Response {
    match &app.stand_in {
        Some(other) => other.pass(request).await,
        None => Refusal::NotOurs.into_response(),
    }
}

fn read<F, W>(answer: F) -> MethodRouter<Shared>
where
    F: Fn(Shared, Asked) -> W + Clone + Send + Sync + 'static,
    W: Future<Output = Answer> + Send + 'static,
{
    get(ours(answer)).fallback(pass_on)
}

fn write<F, W>(answer: F) -> MethodRouter<Shared>
where
    F: Fn(Shared, Asked) -> W + Clone + Send + Sync + 'static,
    W: Future<Output = Answer> + Send + 'static,
{
    post(ours(answer)).fallback(pass_on)
}

fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/actions/batch-detail", write(panels::batch_detail))
        .route("/api/folder/contents", read(panels::folder_contents))
        .route("/api/folder/detail", write(panels::folder_detail))
        .route("/api/search/breakdown", read(panels::storage))
        .route("/api/search/detail", read(panels::file_detail))
        .route("/api/search/folder-values", write(panels::folder_values))
        .route("/api/search/versions", get(ours(panels::file_versions)).post(ours(panels::space_of_rows)).fallback(pass_on))
        .route("/api/search", read(search::search))
        .route("/api/search/mixed", read(search::mixed))
        .route("/api/search/all-repos", read(search::all_repos))
        .route("/api/search/group-by-folder", read(search::folders))
        .route("/api/tree", read(tree::tree))
        .fallback(pass_on)
}

fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_env("KOPIALENS_LOG").unwrap_or_else(|_| "info".into())).with_ansi(false).init();
    // Half the processors: the computer has other things to do than answer quickly
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).max(2);
    if let Err(e) = rayon::ThreadPoolBuilder::new().num_threads(threads).build_global() {
        tracing::warn!("{e}");
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("{e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn serve() -> std::io::Result<()> {
    let wrong = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, what.to_owned());
    let data = PathBuf::from(std::env::var_os("KOPIALENS_DATA_DIR").ok_or_else(|| wrong("KOPIALENS_DATA_DIR isn't set"))?);
    let port: u16 = std::env::var("KOPIALENS_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(7123);

    let stand_in = match std::env::var("KOPIALENS_STAND_IN") {
        Ok(command) => Some(StandIn::start(&command, &data).await?),
        Err(_) => None,
    };
    let repos = Arc::new(Repos::new(&data));
    let indexes = Arc::new(Indexes::new(&data, repos.clone()));
    let clock = std::env::var("KOPIALENS_CLOCK").ok().and_then(|t| times::read(&t)).map(|t| t as f64 / 1e6);
    let app = Arc::new(App { repos, indexes: indexes.clone(), is_demo: data.join("demo.json").is_file(), clock, stand_in });

    let taking = indexes.clone();
    tokio::task::spawn_blocking(move || taking.take_over());
    tokio::spawn(async move {
        let mut minute = tokio::time::interval(Duration::from_secs(60));
        loop {
            minute.tick().await;
            indexes.rest();
        }
    });

    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    tracing::info!("listening on http://127.0.0.1:{port}");
    axum::serve(listener, routes().with_state(app.clone()))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    if let Some(other) = &app.stand_in {
        other.stop();
    }
    Ok(())
}
