//! KopiaLens's server.
//!
//! What this server doesn't answer itself yet can be passed on to another one (`KOPIALENS_STAND_IN`, a
//! command as a JSON list). That is for previews and tests of an unfinished server only.

mod asked;
mod churn;
mod cron;
mod dashboard;
mod deletes;
mod exports;
mod here;
mod indexes;
mod kopia;
mod layers;
mod listing;
mod panels;
mod policies;
mod policy;
mod policy_fields;
mod pruning;
mod refusal;
mod repos;
mod restoring;
mod retention;
mod search;
mod settings;
mod snapshots;
mod stand_in;
mod targets;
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
use kopia::Kopia;
use listing::{Listing, Listings};
use policies::Policies;
use pruning::Plans;
use refusal::Refusal;
use repos::{Repo, Repos};
use settings::Settings;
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
    /// Turns kopia's ids into something that only tells equal ones apart, differently each time the server runs.
    pub disguise: std::hash::RandomState,
    pub kopia: Kopia,
    listings: Listings,
    pub settings: Settings,
    pub plans: Plans,
    pub policies: Policies,
    pub checks: restoring::Checks,
    data: PathBuf,
    stand_in: Option<StandIn>,
}

type Shared = Arc<App>;
type Answer = Result<Response, Refusal>;

impl App {
    /// Seconds since 1970.
    pub fn now(&self) -> f64 {
        self.clock.unwrap_or_else(|| jiff::Timestamp::now().as_microsecond() as f64 / 1e6)
    }

    /// A folder in the data folder, as it is shown. Sample data shows a made-up place instead of this computer's.
    pub fn shown_folder(&self, parts: &[&str]) -> String {
        let sample = if cfg!(windows) { r"C:\Users\demo\AppData\Local\KopiaLens" } else { "/home/demo/.local/share/kopialens" };
        let root = if self.is_demo { sample.to_owned() } else { self.data.display().to_string() };
        std::iter::once(root.as_str()).chain(parts.iter().copied()).collect::<Vec<_>>().join(std::path::MAIN_SEPARATOR_STR)
    }

    /// A ticket nobody can guess, in letters and digits.
    pub fn new_token(&self, length: usize) -> String {
        use std::hash::{BuildHasher, RandomState};
        let mut out = String::new();
        while out.len() < length {
            out.push_str(&format!("{:016x}", RandomState::new().hash_one(self.now().to_bits())));
        }
        out.truncate(length);
        out
    }

    pub fn repo(&self, id: &str) -> Result<Repo, Refusal> {
        self.repos.list().get(id).cloned().ok_or(Refusal::NotOurs)
    }

    /// The snapshots kopia lists, from memory when they are fresh.
    pub fn listing(&self, repo: &str) -> Result<Arc<Listing>, Refusal> {
        self.listings.get(&self.kopia, &self.repo(repo)?)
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

/// Answers whose tickets start a job. While jobs are run by the stand-in, it has to give out the tickets, so
/// these are only for whoever asks for this server's own (`x-kopialens-own`), such as a comparison.
fn for_jobs<F, W>(answer: F) -> MethodRouter<Shared>
where
    F: Fn(Shared, Asked) -> W + Clone + Send + Sync + 'static,
    W: Future<Output = Answer> + Send + 'static,
{
    write(move |app: Shared, asked: Asked| {
        let theirs = app.stand_in.is_some() && !asked.parts.headers.contains_key("x-kopialens-own");
        let answer = answer.clone();
        async move { if theirs { Err(Refusal::NotOurs) } else { answer(app, asked).await } }
    })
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

/// The version of the API, which other programs check before they use it.
const API: u32 = 1;

async fn health(_: Shared, _: Asked) -> Answer {
    sent(serde_json::json!({"ok": true, "version": env!("CARGO_PKG_VERSION"), "api": API}))
}

fn routes() -> Router<Shared> {
    Router::new()
        .route("/health", read(health))
        .route("/api/actions/batch-detail", write(panels::batch_detail))
        .route("/api/actions/remove-detail", write(deletes::remove_detail))
        .route("/api/actions/remove-plan", for_jobs(deletes::remove_plan))
        .route("/api/churn", read(churn::churn))
        .route("/api/client", read(policies::client))
        .route("/api/policies/overview", read(policies::overview))
        .route("/api/policies/detail", read(policies::detail))
        .route("/api/policies/meta", read(policies::fields))
        .route("/api/policies/resolve", write(policies::resolve))
        .route("/api/policies/multi-plan", write(policies::multi_plan))
        .route("/api/policies/diff", write(policies::diff))
        .route("/api/policies/price", write(policies::price))
        .route("/api/policies/stored-prices", read(policies::all_prices))
        .route("/api/policies/preview", write(policies::preview))
        .route("/api/policies/ignore-files", read(policies::files_with_rules))
        .route("/api/policies/path-status", read(policies::path_status))
        .route("/api/policies/exclusion-targets", write(policies::exclusion_targets))
        .route("/api/policies/exclusion-variants", write(policies::exclusion_variants))
        .route("/api/folder/policy", read(policies::of_folder))
        .route("/api/folder/summary", read(panels::folder_summary))
        .route("/api/delete/plan", write(deletes::plan))
        .route("/api/delete/stats", write(deletes::stats))
        .route("/api/dashboard", read(dashboard::dashboard))
        .route("/api/sources", read(dashboard::sources))
        .route("/api/validate", read(snapshots::validate))
        .route("/api/simulate/all", write(snapshots::simulate_every_source))
        .route("/api/snapshots/diff", read(snapshots::difference))
        .route("/api/prune/outliers", read(pruning::suggestions))
        .route("/api/restore/plan", write(restoring::plan))
        .route("/api/restore/check", write(restoring::start_check))
        .route("/api/restore/check/{id}", read(restoring::check))
        .route("/api/restore/check/{id}/stop", write(restoring::stop_check))
        .route("/api/search/export", read(search::export))
        .route("/api/path/disk", read(here::on_disk))
        .route("/api/newsnap/check", read(here::new_snapshot))
        .route("/api/newsnap/source", read(here::source_facts))
        .route("/api/prune/plan", for_jobs(pruning::plan))
        .route("/api/prune/price", for_jobs(pruning::price))
        .route("/api/folder/contents", read(panels::folder_contents))
        .route("/api/folder/detail", write(panels::folder_detail))
        .route("/api/folder/versions", read(snapshots::folder_versions))
        .route("/api/actions/purge-plan", read(snapshots::purge_plan))
        .route("/api/search/folder-versions", write(snapshots::versions_of_folders))
        .route("/api/simulate", write(snapshots::simulate))
        .route("/api/snapshots", read(snapshots::snapshots))
        .route("/api/snapshots/browse", read(snapshots::browse))
        .route("/api/snapshots/delete-preview", read(snapshots::delete_preview))
        .route("/api/snapshots/set-reclaim", write(snapshots::set_reclaim))
        .route("/api/tree/holders", write(snapshots::holders))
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
    let app = Arc::new(App {
        repos,
        indexes: indexes.clone(),
        is_demo: data.join("demo.json").is_file(),
        clock,
        disguise: Default::default(),
        kopia: Kopia::new(&data),
        listings: Listings::default(),
        settings: Settings::new(&data),
        plans: Plans::default(),
        policies: Policies::default(),
        checks: restoring::Checks::default(),
        data: data.clone(),
        stand_in,
    });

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
