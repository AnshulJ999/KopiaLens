//! KopiaLens's server.
//!
//! What this server doesn't answer itself yet can be passed on to another one (`KOPIALENS_STAND_IN`, a
//! command as a JSON list). That is for previews and tests of an unfinished server only.

mod access;
mod activity;
mod approving;
mod asked;
mod backblaze;
mod backups;
mod changelog;
mod checkin;
mod churn;
mod coexist;
mod computers;
mod connecting;
mod cron;
mod cut_off;
mod dashboard;
mod deletes;
mod describing;
mod diagnostics;
mod disk;
mod door;
mod drive_lists;
mod drive_questions;
mod drive_sums;
mod drives;
mod encrypting;
mod engine;
mod estimates;
mod everything;
mod excluded;
mod exports;
mod folders;
mod free;
mod fresh;
mod gate;
mod gone;
mod help;
mod helper;
mod helper_key;
mod here;
mod home;
mod host;
mod including;
mod index_copies;
mod indexes;
mod indexing;
mod jobs;
mod keeping;
mod kopia;
mod layers;
mod leaving_out;
mod licence;
mod limits;
mod link;
mod listing;
mod logging;
mod looks;
mod memory;
mod missing;
mod mounts;
mod not_restored;
mod notes;
mod notify;
mod overview;
mod own;
mod own_folders;
mod pages;
mod panels;
mod passes;
mod password;
mod playback;
mod policies;
mod policy;
mod policy_copies;
mod policy_fields;
mod programs;
mod pruning;
mod recovering;
mod recovery;
mod refusal;
mod reporting;
mod repos;
mod reset;
mod restoring;
mod retention;
mod returned;
mod run;
mod sample;
mod saved;
mod scanner;
mod scheduler;
mod scripts;
mod search;
mod shell;
mod signing;
mod silence;
mod snapshots;
mod stand_in;
mod starting;
mod stats;
mod storage_file;
mod targets;
mod temporary;
mod times;
mod touched;
mod tree;
mod typed;
mod unfinished;
mod upkeep;
mod version;
mod web;

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, any, delete, get, patch, post};
use axum::{Json, RequestPartsExt, Router};
use kopialens_index::index::Index;
use kopialens_state::keychain::Keychain;
use serde::Serialize;

use asked::Asked;
use indexes::Indexes;
use keeping::Imports;
use kopia::Kopia;
use listing::{Listing, Listings};
use own::Own;
use policies::Policies;
use pruning::Plans;
use refusal::Refusal;
use repos::{Repo, Repos};
use stand_in::StandIn;

#[global_allocator]
static MEMORY: memory::Memory = memory::Memory;

const LARGEST_BODY: usize = 64 << 20;
/// How long answers that are being given may still take once the server ends.
const LAST_ANSWERS: std::time::Duration = std::time::Duration::from_secs(2);

tokio::task_local! {
    /// Set while a request is answered, so that what the server asks itself can be told from it.
    static REQUEST: ();
}

pub struct App {
    pub repos: Arc<Repos>,
    pub indexes: Arc<Indexes>,
    pub remembering: encrypting::Remembering,
    pub backblaze: backblaze::Backblaze,
    /// The data folder holds sample data only; nothing on this computer is looked at.
    pub is_demo: bool,
    /// Seconds since 1970 at which the clock stands still, for comparing answers. `None`: it runs.
    clock: Option<f64>,
    /// Turns kopia's ids into something that only tells equal ones apart, differently each time the server runs.
    pub disguise: std::hash::RandomState,
    pub kopia: Kopia,
    listings: Listings,
    pub own: Own,
    pub imports: Imports,
    pub autostart: shell::Autostart,
    pub programs: Arc<programs::Finder>,
    pub plans: Plans,
    pub policies: Policies,
    pub checks: restoring::Checks,
    pub jobs: jobs::Jobs,
    pub removals: deletes::Removals,
    pub stats: stats::Stats,
    pub passwords: password::CutOff,
    pub recovery: recovery::Running,
    pub saved: saved::Saved,
    pub engine: engine::Engine,
    pub silences: silence::Silences,
    pub watch: coexist::Watch,
    pub upkeep: upkeep::Logs,
    pub disk: disk::Disk,
    pub drives: drives::Drives,
    pub computers: computers::Computers,
    pub helper: helper::Child,
    /// This process only makes lists for another KopiaLens.
    pub is_helper: bool,
    pub excluded: excluded::Listings,
    pub licences: licence::Licences,
    pub hidden: free::Hidden,
    pub returned: returned::Returned,
    pub failures: web::Failures,
    pub checkin: checkin::Checkin,
    pub changelogs: changelog::Read,
    pub mounts: mounts::Mounts,
    pub sample: sample::Progress,
    pub passes: Arc<passes::Passes>,
    pub is_restart_wished: AtomicBool,
    /// Rung when the server is to end by itself.
    pub end: tokio::sync::Notify,
    /// What is being found out behind an answer that was already given.
    behind: Mutex<HashSet<String>>,
    me: OnceLock<Weak<App>>,
    handle: tokio::runtime::Handle,
    pub stand_in: Option<StandIn>,
}

type Shared = Arc<App>;
type Answer = Result<Response, Refusal>;

impl App {
    /// Seconds since 1970.
    pub fn now(&self) -> f64 {
        self.clock.unwrap_or_else(|| jiff::Timestamp::now().as_microsecond() as f64 / 1e6)
    }

    pub fn has_own_clock(&self) -> bool {
        self.clock.is_some()
    }

    /// Whether kopia itself holds this connection read-only.
    pub fn is_kopia_read_only(&self, repo: &Repo) -> bool {
        self.kopia.connection(repo).is_read_only
    }

    /// A folder in the data folder, as it is shown. Sample data shows a made-up place instead of this computer's.
    pub fn shown_folder(&self, parts: &[&str]) -> String {
        let sample = if cfg!(windows) { r"C:\Users\demo\AppData\Local\KopiaLens" } else { "/home/demo/.local/share/kopialens" };
        let root = if self.is_demo { sample.to_owned() } else { self.own.data.display().to_string() };
        std::iter::once(root.as_str()).chain(parts.iter().copied()).collect::<Vec<_>>().join(std::path::MAIN_SEPARATOR_STR)
    }

    /// A path as it is shown: in sample data a made-up place stands for this computer's.
    pub fn shown_path(&self, path: &std::path::Path) -> String {
        self.shown_text(&path.display().to_string())
    }

    pub fn shown_text(&self, path: &str) -> String {
        let own = self.own.data.display().to_string();
        match path.strip_prefix(own.as_str()).filter(|_| self.is_demo) {
            Some(rest) => self.shown_folder(&[]) + rest,
            None => path.to_owned(),
        }
    }

    /// Whether the sample copy is to show something it leaves out when it is used for pictures.
    pub fn sample_shows(&self, what: &str) -> bool {
        overview::sample(self).is_none_or(|s| s.get("show").is_none_or(|show| show[what] == true))
    }

    /// kopia lists the snapshots again for the next question.
    pub fn forget_listing(&self, repo: &str) {
        self.listings.forget(repo);
    }

    /// Asks kopia for the snapshots again. Until it has answered, questions get the list from before.
    pub fn refresh_listing(&self, repo: &Repo) {
        self.behind(format!("listing {}", repo.id), repo, |app, repo| app.read_listing(repo));
    }

    /// The same after no change of KopiaLens's own: somebody else may have written to the repository, or nobody.
    fn look_for_snapshots(&self, repo: &Repo) {
        self.behind(format!("look {}", repo.id), repo, |app, repo| {
            // After a start kopia is asked at once: a backup of the last minutes would be missing until then
            if !app.listings.is_from_before(&repo.id) {
                app.kopia.touches.settle(repo);
            }
            app.read_listing(repo);
        });
    }

    /// Asks kopia for its snapshots now, unless nothing was written to the repository. A failure is noted and changes nothing
    /// else.
    pub fn read_listing(&self, repo: &Repo) {
        if matches!(self.listings.look(&self.kopia, repo), Ok(true)) {
            returned::look(self, repo);
        }
    }

    /// Looks for backups another app made, for a page that shows them. `every`: at most once in so many seconds.
    pub fn follow_others(&self, repo: &Repo, every: f64) {
        if !repo.demo && self.stand_in.is_none() && self.listings.looked(&repo.id).is_some_and(|at| kopialens_state::now() - at > every) {
            self.look_for_snapshots(repo);
        }
    }

    /// Why kopia couldn't list a repository's snapshots when it was asked last.
    pub fn listing_failure(&self, repo: &str) -> Option<String> {
        self.listings.failure(repo)
    }

    /// The folder of a repository that is on this computer.
    pub fn own_folder(&self, repo: &Repo) -> Option<String> {
        if !repo.demo {
            return storage_file::folder(repo).filter(|_| storage_file::of(repo) == storage_file::Storage::Folder).map(|f| f.display().to_string());
        }
        let storage = &stats::status(self, repo)?["storage"];
        storage["config"]["path"].as_str().filter(|_| storage["type"] == "filesystem").map(str::to_owned)
    }

    /// What a folder takes on disk, if that can be found out quickly.
    pub fn folder_size(&self, path: &str) -> Option<u64> {
        disk::size_now(self, path)
    }

    /// The made-up folder of kopia's connections that sample data shows.
    pub fn sample_config_folder(&self) -> String {
        kopia::sample_folder()
    }

    /// The desktop app is to start this server anew.
    pub fn wish_restart(&self) {
        self.is_restart_wished.store(true, Ordering::Relaxed);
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
        let mut repo = self.repos.list().get(id).cloned().ok_or(Refusal::NotOurs)?;
        repo.start = self.kopia.start(&repo).unwrap_or_default();
        Ok(repo)
    }

    /// Waits for an answer on a thread that may wait. Never on one that serves requests.
    pub fn wait<T>(&self, answer: impl Future<Output = T>) -> T {
        self.handle.block_on(answer)
    }

    /// Itself, for work that goes on after an answer.
    pub fn me(&self) -> Option<Shared> {
        self.me.get()?.upgrade()
    }

    /// Finds something out behind an answer that was given from memory. The same thing only once at a time.
    pub fn behind(&self, what: String, repo: &Repo, work: impl FnOnce(&Shared, &Repo) + Send + 'static) {
        let Some(app) = self.me() else { return };
        if !self.behind.lock().unwrap_or_else(PoisonError::into_inner).insert(what.clone()) {
            return;
        }
        let repo = repo.clone();
        std::thread::spawn(move || {
            work(&app, &repo);
            app.behind.lock().unwrap_or_else(PoisonError::into_inner).remove(&what);
        });
    }

    /// Whether something is being found out behind an answer.
    pub fn is_behind(&self, what: &str) -> bool {
        self.behind.lock().unwrap_or_else(PoisonError::into_inner).contains(what)
    }

    /// The snapshots kopia lists, from memory if they were read before.
    pub fn listing(&self, repo: &str) -> Result<Arc<Listing>, Refusal> {
        let repo = self.repo(repo)?;
        let (listing, is_old) = self.listings.get(&self.kopia, &repo)?;
        if is_old {
            self.look_for_snapshots(&repo);
        } else if returned::is_due(self, &repo) {
            self.behind(format!("returned {}", repo.id), &repo, |app, repo| returned::look(app, repo));
        }
        Ok(listing)
    }

    /// The list in memory with the moment it is true for, in seconds since 1970: later backups aren't in it. Never
    /// starts kopia.
    pub fn dated_listing(&self, repo: &Repo) -> Option<(Arc<Listing>, f64)> {
        self.listings.dated(&repo.id).map(|(list, at)| (list, if self.has_own_clock() { self.now() } else { at }))
    }

    /// The same if it is in memory. Never starts kopia.
    pub fn known_listing(&self, repo: &str) -> Option<Arc<Listing>> {
        self.listings.known(repo)
    }

    /// Asks kopia for its maintenance facts again, behind an answer with the last ones.
    pub fn look_again(&self, repo: &Repo) {
        self.behind(format!("maintenance {}", repo.id), repo, stats::look_at_maintenance);
    }

    /// A copy that is made for pictures.
    pub fn is_showcase(&self) -> bool {
        overview::sample(self).is_some_and(|s| s.get("show").is_some())
    }

    /// Whether an earlier version may take the place of a damaged index: not of sample data, and not while a run is
    /// about to make a new one.
    fn may_recover(&self, repo: &str) -> bool {
        self.stand_in.is_none() && !self.is_demo && !self.passes.is_running(repo)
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
        let index = match self.indexes.get(repo).await {
            Err(Refusal::Index(e)) if e.is_damage() && self.may_recover(repo) => {
                let (app, id, why) = (self.me().ok_or(Refusal::NotOurs)?, repo.to_owned(), e.to_string());
                if !help::apart(move || index_copies::recover(&app, &id, &why)).await? {
                    return Err(Refusal::Index(e));
                }
                self.indexes.get(repo).await?
            }
            other => other?,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let _gone = Gone(stop.clone());
        let answer = tokio::task::spawn_blocking(move || work(&index, &stop)).await;
        self.indexes.asked();
        if REQUEST.try_with(|()| ()).is_ok() {
            scheduler::is_used(self);
        }
        answer.map_err(|e| Refusal::failed(e.to_string()))?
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
            let (mut parts, body) = request.into_parts();
            let open = parts.extract::<Path<std::collections::HashMap<String, String>>>().await.map(|p| p.0).unwrap_or_default();
            let body = match axum::body::to_bytes(body, LARGEST_BODY).await {
                Ok(b) => b,
                Err(e) => return Refusal::bad(e.to_string()).into_response(),
            };
            let mut response = match REQUEST.scope((), answer(app.clone(), Asked { parts: parts.clone(), body: body.clone(), open })).await {
                Err(Refusal::NotOurs) if app.stand_in.is_some() => return pass_on(State(app), Request::from_parts(parts, Body::from(body))).await,
                done => done.unwrap_or_else(IntoResponse::into_response),
            };
            if response.status().as_u16() < 400 {
                app.checkin.note_request(parts.uri.path());
            }
            if app.stand_in.is_some() {
                response.headers_mut().insert("x-kopialens-by", HeaderValue::from_static("rust"));
            }
            response
        })
    }
}

async fn pass_on(State(app): State<Shared>, request: Request) -> Response {
    let is_page = !request.uri().path().starts_with("/api/") && !request.uri().path().starts_with("/classic");
    if is_page && let Some(page) = pages::at_address(&app, &request) {
        return page;
    }
    match &app.stand_in {
        Some(other) => {
            let accounts = &app.own.accounts;
            let session = accounts.primary().filter(|_| accounts.needed()).map(|a| format!("{}={}", app.own.cookies("session", true)[0], accounts.session(&a, false)));
            other.pass(request, session).await
        }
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

/// Compression is for browsers on other computers; on this one it only takes time. Files to download and fonts
/// are left alone.
async fn squeezed(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let is_text = path.starts_with("/api/") && !path.starts_with("/api/restore/download") || path.starts_with("/assets/") && (path.ends_with(".js") || path.ends_with(".css"));
    let is_far = request.extensions().get::<gate::Caller>().is_some_and(|c| !kopialens_state::reach::is_here(&c.address));
    let mut request = request;
    if !(is_text && is_far) {
        request.headers_mut().remove(header::ACCEPT_ENCODING);
    }
    next.run(request).await
}

/// The version of the API, which other programs check before they use it.
const API: u32 = 1;

async fn health(_: Shared, _: Asked) -> Answer {
    sent(serde_json::json!({"ok": true, "version": crate::version::VERSION, "api": API}))
}

fn routes() -> Router<Shared> {
    Router::new()
        .route("/", get(pages::start))
        .route("/next", get(pages::next))
        .route("/next/{*place}", get(pages::next))
        .route("/assets/{*name}", get(pages::asset))
        .route("/static/{*name}", get(pages::picture))
        .route("/devnotes/{*name}", get(notes::part))
        .route("/api/devnotes/{*path}", any(notes::pass))
        .route("/health", read(health))
        .route("/login", read(signing::sign_in_page))
        .route("/login/recover", read(signing::recover_page))
        .route("/shell/open", read(signing::open_window))
        .route("/api/shell/open-code", write(signing::window_code))
        .route("/api/shell/reset-code", write(signing::reset_code))
        .route("/api/shell/autostart", write(shell::report_autostart))
        .route("/api/shell/prefs", write(shell::set_preferences))
        .route("/api/app/autostart", get(ours(shell::autostart)).post(ours(shell::set_autostart)).fallback(pass_on))
        .route("/api/auth/login", write(signing::sign_in))
        .route("/api/auth/logout", write(signing::sign_out))
        .route("/api/auth/recover", write(signing::recover))
        .route("/api/auth/reset", write(signing::reset))
        .route("/api/account", read(signing::account))
        .route("/api/account/create", write(signing::create))
        .route("/api/account/password", write(signing::password))
        .route("/api/account/username", write(signing::rename))
        .route("/api/account/sign-out-all", write(signing::sign_out_everywhere))
        .route("/api/account/enabled", write(signing::switch))
        .route("/api/account/encryption/split", write(signing::split))
        .route("/api/account/encryption/join", write(signing::join))
        .route("/api/onboarding/setup-code", write(signing::setup_code))
        .route("/api/access", get(ours(access::reach)).post(ours(access::set_reach)).fallback(pass_on))
        .route("/api/write-mode", get(ours(access::write_modes)).post(ours(access::set_write_mode)).fallback(pass_on))
        .route("/api/tokens", get(ours(access::list_tokens)).post(ours(access::create_token)).fallback(pass_on))
        .route("/api/tokens/{token_id}", patch(ours(access::edit_token)).merge(delete(ours(access::revoke_token))).fallback(pass_on))
        .route("/api/approvals", read(access::list_approvals))
        .route("/api/approvals/{approval_id}", read(access::approval))
        .route("/api/approvals/{approval_id}/approve", write(access::approve))
        .route("/api/approvals/{approval_id}/deny", write(access::deny))
        .route("/api/settings", write(keeping::save))
        .route("/api/settings/defaults", read(keeping::defaults))
        .route("/api/settings/tables", read(keeping::layouts))
        .route("/api/settings/table", write(keeping::save_layout))
        .route("/api/audit", read(keeping::audit))
        .route("/api/shell/state", read(shell::state))
        .route("/api/shell/update-progress", write(shell::update_progress))
        .route("/api/app/notices", read(help::notices))
        .route("/api/app/web-check", read(help::web_check))
        .route("/api/app/restart", write(help::restart))
        .route("/api/help/docs", read(help::docs))
        .route("/api/help/docs/file", read(help::docs_file))
        .route("/api/help/info", read(help::info))
        .route("/api/help/check-updates", write(help::check_updates))
        .route("/api/help/install-update", write(help::install_update))
        .route("/api/help/usage-preview", read(help::usage_preview))
        .route("/api/help/feedback", write(help::feedback))
        .route("/api/diagnostics/preview", read(diagnostics::preview))
        .route("/api/diagnostics/download", read(diagnostics::download))
        .route("/api/notify/profiles", read(notify::profiles))
        .route("/api/notify/profile", write(notify::save))
        .route("/api/notify/profile/test", write(notify::test))
        .route("/api/notify/profile/delete", write(notify::delete))
        .route("/api/notify/webhook/test", write(notify::test_webhook))
        .route("/api/setup/sample", get(ours(sample::state)).post(ours(sample::add)).fallback(pass_on))
        .route("/api/setup/kopia", get(ours(connecting::programs)).post(ours(connecting::choose_program)).fallback(pass_on))
        .route("/api/setup/providers", read(connecting::providers))
        .route("/api/setup/detect-configs", read(connecting::detect))
        .route("/api/setup/detect-folders", read(connecting::detect_folders))
        .route("/api/help/changes", read(help::changes))
        .route("/api/help/changes/seen", write(help::changes_seen))
        .route("/api/help/skip-update", write(help::skip_update))
        .route("/api/setup/probe", write(connecting::check))
        .route("/api/setup/connect", write(connecting::connect))
        .route("/api/setup/create", write(connecting::create))
        .route("/api/setup/attach", write(connecting::attach_existing))
        .route("/api/setup/repos/{repo}", patch(ours(connecting::edit)).merge(delete(ours(connecting::remove_repository))).fallback(pass_on))
        .route("/api/setup/repos/{repo}/unlock", write(connecting::give_password))
        .route("/api/setup/repos/{repo}/reconnect", write(connecting::connect_again))
        .route("/api/setup/repos/{repo}/take-connection", get(ours(connecting::preview_move)).post(ours(connecting::take_over)).fallback(pass_on))
        .route("/api/setup/repos/{repo}/readonly", write(connecting::read_only))
        .route("/api/setup/repos/{repo}/summary", read(connecting::summary))
        .route("/api/setup/repos/{repo}/remove-preview", read(connecting::preview_removal))
        .route("/api/licence", get(ours(licence::show)).post(ours(licence::add)).merge(delete(ours(licence::remove))).fallback(pass_on))
        .route("/api/licence/activate", write(licence::activate))
        .route("/api/licence/renew", write(licence::renew))
        .route("/api/licence/patreon/start", write(licence::patreon_start))
        .route("/api/licence/patreon/claim", write(licence::patreon_claim))
        .route("/api/logs/app", read(activity::log))
        .route("/api/index/runs", read(activity::runs))
        .route("/api/index/pause", get(ours(activity::pause)).post(ours(activity::begin_pause)).fallback(pass_on))
        .route("/api/index/resume", write(activity::end_pause))
        .route("/api/index/pending", read(scheduler::waiting))
        .route("/api/index/pending/run", write(scheduler::run_waiting))
        .route("/api/index/build", write(passes::build))
        .route("/api/index/build-all", write(scheduler::index_all))
        .route("/api/index/stop", write(passes::stop))
        .route("/api/index/log", read(passes::log))
        .route("/api/index/backups", read(index_copies::list))
        .route("/api/index/backups/copy", write(index_copies::copy_now))
        .route("/api/index/backups/look", read(index_copies::look))
        .route("/api/index/backups/take-over", write(index_copies::take_over))
        .route("/api/onboarding/start-indexing", write(scheduler::index_new))
        .route("/api/index/notices", read(activity::list_notices))
        .route("/api/index/notices/{notice_id}/dismiss", write(activity::dismiss))
        .route("/api/onboarding/begin", write(activity::begin_setup))
        .route("/api/onboarding/restart", write(activity::restart_setup))
        .route("/api/onboarding/answer", write(activity::answer_setup))
        .route("/api/onboarding/skip", write(activity::skip_setup))
        .route("/api/onboarding/resume", write(activity::resume_setup))
        .route("/api/onboarding/close", write(activity::close_setup))
        .route("/api/onboarding/dismiss", write(activity::dismiss_setup))
        .route("/api/onboarding/finish", write(activity::finish_setup))
        .route("/api/config-backups", get(ours(keeping::backups)).post(ours(keeping::back_up)).fallback(pass_on))
        .route("/api/config-backups/export", read(keeping::export))
        .route("/api/config-backups/import", write(keeping::import))
        .route("/api/config-backups/import/apply", write(keeping::apply_import))
        .route("/api/config-backups/{backup_id}/preview", read(keeping::preview))
        .route("/api/config-backups/{backup_id}/restore", write(keeping::restore))
        .route("/api/config-backups/notices/{notice_id}/dismiss", write(keeping::dismiss))
        .route("/api/app/host", read(host::about))
        .route("/api/app/about", read(overview::about))
        .route("/api/repos", read(overview::repos))
        .route("/api/onboarding/state", read(overview::setup))
        .route("/api/index/freshness", read(overview::freshness))
        .route("/api/index/status", read(overview::index_status))
        .route("/api/encryption/status", read(encrypting::state))
        .route("/api/encryption/setup", write(encrypting::set_up))
        .route("/api/encryption/unlock", write(encrypting::unlock))
        .route("/api/encryption/unlock-recovery", write(encrypting::unlock_with_recovery))
        .route("/api/encryption/lock", write(encrypting::lock))
        .route("/api/encryption/change-password", write(encrypting::change_password))
        .route("/api/encryption/reset-password", write(encrypting::reset_password))
        .route("/api/recovery", read(recovery::show))
        .route("/api/recovery/new", write(recovery::make))
        .route("/api/recovery/confirm", write(recovery::begin))
        .route("/api/recovery/check", write(recovery::check))
        .route("/api/recovery/file", write(recovery::file))
        .route("/api/recovery/use", write(recovery::open))
        .route("/api/recovery/repository", write(recovery::choose))
        .route("/api/recovery/renew", write(recovery::renew))
        .route("/api/recovery/renew/end", write(recovery::end_renewing))
        .route("/api/recovery/skip", write(recovery::skip))
        .route("/api/recovery/off", write(recovery::turn_off))
        .route("/api/encryption/remember", write(encrypting::remember))
        .route("/api/encryption/level", write(encrypting::change_level))
        .route("/api/encryption/reset-preview", read(encrypting::preview_reset))
        .route("/api/encryption/reset", write(encrypting::reset))
        .route("/api/actions/batch-detail", write(panels::batch_detail))
        .route("/api/actions/remove-bat", write(scripts::removal_script))
        .route("/api/actions/remove-list", write(scripts::removal_list))
        .route("/api/actions/snapshot-delete", write(scripts::snapshot_commands))
        .route("/api/actions/folders", read(folders::list))
        .route("/api/actions/browse-folder", write(folders::browse))
        .route("/api/actions/mounts", read(mounts::list))
        .route("/api/actions/mount-open", write(mounts::open))
        .route("/api/actions/mount-browse", write(mounts::browse))
        .route("/api/actions/unmount", write(mounts::unmount))
        .route("/api/actions/unmount-all", write(mounts::unmount_all))
        .route("/api/restore/download", read(restoring::download))
        .route("/api/restore/open", write(folders::open))
        .route("/api/engine/snapshot-description", write(describing::of_snapshot))
        .route("/api/stats/description", write(describing::of_connection))
        .route("/api/repository/limits", write(limits::change))
        .route("/api/repository/password", write(password::change))
        .route("/api/client/scripts", write(describing::scripts))
        .route("/api/snapshots/analyze", write(snapshots::analyze))
        .route("/api/snapshots/analyze-all", write(snapshots::analyze_all))
        .route("/api/snapshots/analyze-status", read(snapshots::analysis))
        .route("/api/actions/remove-detail", write(deletes::remove_detail))
        .route("/api/actions/remove-plan", write(deletes::remove_plan))
        .route("/api/jobs/start", write(starting::start))
        .route("/api/jobs/status", read(starting::status))
        .route("/api/jobs/stop", write(starting::stop))
        .route("/api/jobs/list", read(starting::list))
        .route("/api/tasks", read(starting::tasks))
        .route("/api/tasks/detail", read(starting::task))
        .route("/api/tasks/cancel", write(starting::cancel))
        .route("/api/stats", read(stats::stats))
        .route("/api/excluded/drives", read(excluded::drives))
        .route("/api/excluded/list", read(excluded::list))
        .route("/api/excluded/include-cmds", read(excluded::commands))
        .route("/api/excluded/include-plan", write(including::plan))
        .route("/api/drives", read(drives::show))
        .route("/api/drives/setup", write(drives::set_up))
        .route("/api/drives/scan", write(drives::scan))
        .route("/api/drives/stop", write(drives::stop))
        .route("/api/drives/pause", write(drives::pause))
        .route("/api/drives/trust", write(drives::trust))
        .route("/api/drives/check", get(ours(drives::check_state)).post(ours(drives::check)).fallback(pass_on))
        .route("/api/drives/lost", read(drive_questions::lost))
        .route("/api/drives/sums", read(drive_sums::sums))
        .route("/api/drives/files", read(drive_sums::files))
        .route("/api/drives/lost/sums", read(drive_sums::lost))
        .route("/api/drives/lost/files", read(recovering::files))
        .route("/api/recoveries", read(recovering::all))
        .route("/api/recoveries/plan", read(recovering::preview))
        .route("/api/recoveries/start", write(recovering::start))
        .route("/api/recoveries/{plan}", write(recovering::act))
        .route("/api/drives/missing", read(missing::groups))
        .route("/api/drives/missing/files", read(missing::files))
        .route("/api/drives/missing/aside", write(missing::put_aside))
        .route("/api/drives/check-by-backup", read(drive_questions::check_by_backup))
        .route("/api/excluded/why", read(drive_questions::why))
        .route("/api/excluded/reasons", read(drive_lists::reasons))
        .route("/api/drives/only-backed-up", read(drive_questions::only_backed_up))
        .route("/api/drives/beside-backblaze", read(drive_questions::beside_backblaze))
        .route("/api/drives/presence", write(drive_questions::presence))
        .route("/api/helpers", read(computers::list))
        .route("/api/helpers/code", write(computers::new_code))
        .route("/api/helpers/edit", write(computers::edit))
        .route("/api/helpers/remove", write(computers::remove))
        .route("/api/helpers/join", write(computers::join_other))
        .route("/api/helpers/leave", write(computers::leave_other))
        .route("/api/helper/join", write(computers::join))
        .route("/api/helper/hello", write(computers::hello))
        .route("/api/helper/offer", write(computers::offer))
        .route("/api/helper/file", write(computers::file))
        .route("/api/helper/record", write(computers::record))
        .route("/api/helper/record/file", read(computers::record_file))
        .route("/api/helper/leave", write(computers::left))
        .route("/api/drives/snapshots", read(drive_lists::snapshots))
        .route("/api/drives/browse", read(drive_lists::browse))
        .route("/api/drives/differences", read(drive_lists::differences))
        .route("/api/disk-lookup", read(excluded::status))
        .route("/api/disk-lookup/count", write(excluded::count))
        .route("/api/disk-lookup/stop", write(excluded::stop))
        .route("/api/disk-lookup/left", write(excluded::left))
        .route("/api/disk-lookup/computers", read(excluded::computers))
        .route("/api/engine/status", read(backups::status))
        .route("/api/engine/repo", read(backups::repo))
        .route("/api/engine/sources", read(backups::sources))
        .route("/api/engine/alerts", read(backups::alerts))
        .route("/api/engine/choice", write(backups::choose))
        .route("/api/engine/pause", write(backups::pause))
        .route("/api/engine/resume", write(backups::resume))
        .route("/api/engine/source-pause", write(backups::pause_source))
        .route("/api/engine/source-resume", write(backups::resume_source))
        .route("/api/engine/snapshot", write(backups::snapshot))
        .route("/api/engine/cancel", write(backups::cancel))
        .route("/api/engine/identity", write(backups::rename))
        .route("/api/churn", read(churn::churn))
        .route("/api/client", read(policies::client))
        .route("/api/cli/equivalent", read(policy_copies::behind))
        .route("/api/policies/save", write(policies::save_one))
        .route("/api/policies/backup", write(policy_copies::copy_now))
        .route("/api/policies/restore", write(policy_copies::restore))
        .route("/api/policies/backups", read(policy_copies::list))
        .route("/api/policies/backup-file", read(policy_copies::content))
        .route("/api/policies/restore-cmd", read(policy_copies::restore_command))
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
        .route("/api/policies/retention-effect", write(snapshots::retention_effect))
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
        .route("/api/newsnap/places", read(here::places))
        .route("/api/newsnap/measure", write(here::measure))
        .route("/api/prune/plan", write(pruning::plan))
        .route("/api/prune/price", write(pruning::price))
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
        .route("/api/backblaze/status", read(backblaze::status))
        .route("/api/backblaze/refresh", write(backblaze::refresh))
        .route("/api/backblaze/overview", read(backblaze::overview))
        .route("/api/backblaze/stats", read(backblaze::stats))
        .route("/api/backblaze/churn", read(backblaze::churn))
        .route("/api/backblaze/search", read(backblaze::search))
        .route("/api/backblaze/path-status", read(backblaze::path_status))
        .route("/api/backblaze/export", read(backblaze::export))
        .route("/api/backblaze/group-by-folder", read(backblaze::groups))
        .route("/api/backblaze/folder", read(backblaze::folder_of))
        .route("/api/backblaze/exclusions", read(backblaze::exclusions))
        .route("/api/backblaze/exclusions/generate", write(backblaze::make_rule))
        .route("/api/backblaze/naming-gap", read(backblaze::named))
        .route("/api/backblaze/queue", read(backblaze::queue))
        .route("/api/backblaze/sessions", read(backblaze::sessions))
        .route("/api/backblaze/health", read(backblaze::health))
        .route("/api/backblaze/left", read(backblaze::left))
        .route("/api/backblaze/excluded/drives", read(backblaze::covered_drives))
        .route("/api/backblaze/excluded/list", read(backblaze::covered))
        .route("/api/backblaze/excluded/kopia-coverage", read(backblaze::kopia_coverage))
        .route("/api/setup/backblaze", get(ours(backblaze::found)).post(ours(backblaze::add)).fallback(pass_on))
        .route("/api/setup/backblaze/folder", write(backblaze::choose_folder))
        .fallback(pass_on)
}

fn main() -> std::process::ExitCode {
    memory::settle();
    match std::env::args().nth(1).as_deref() {
        Some("--scan") => {
            scanner::main();
            return std::process::ExitCode::SUCCESS;
        }
        Some("--drive") => return std::process::ExitCode::from(kopialens_disk::job::main() as u8),
        Some("--reset-password") => return reset::main(),
        Some("--cli") => return kopialens_cli::main(std::env::args_os().skip(2), version::VERSION, &helper::command).into(),
        Some("--helper") => return helper::main(std::env::args().nth(2).as_deref() == Some("--with-server")),
        Some("--version") => {
            println!("kopialens-server {}", version::VERSION);
            return std::process::ExitCode::SUCCESS;
        }
        None | Some("--server" | "--index") => {}
        // A mistyped option mustn't start a second server
        Some(other) => {
            eprintln!("kopialens-server: unknown option {other}\nusage: kopialens-server --server | --reset-password | --cli <command>");
            return std::process::ExitCode::from(2);
        }
    }
    logging::begin();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some((_, rest)) = args.split_first().filter(|(first, _)| *first == "--index") {
        return indexing::main(rest);
    }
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

/// Waits until the server is to end: somebody stops it, the system or a container does, or it was asked to.
async fn ended(app: Shared) {
    #[cfg(unix)]
    let told = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => drop(signal.recv().await),
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let told = std::future::pending::<()>();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = told => {}
        () = app.end.notified() => {}
    }
}

/// Everything that works together, not yet at work.
fn made(own: Own, repos: Arc<Repos>, clock: Option<f64>, stand_in: Option<StandIn>, is_helper: bool) -> Shared {
    let indexes = Arc::new(Indexes::new(&own.data, repos.clone(), own.vault.clone()));
    let programs = Arc::new(programs::Finder::default());
    let keychain = Arc::new(Keychain::default());
    let licences = licence::Licences::new(&own.data, keychain);
    let saved = saved::Saved::new(&own.data, own.vault.clone());
    let app = Arc::new(App {
        repos,
        indexes: indexes.clone(),
        remembering: encrypting::Remembering::default(),
        backblaze: backblaze::Backblaze::default(),
        is_demo: own.data.join("demo.json").is_file(),
        clock,
        disguise: Default::default(),
        kopia: Kopia::new(&own.data, programs.clone(), own.settings.clone()),
        listings: Listings::kept(&own.data, own.vault.clone()),
        imports: Imports::default(),
        autostart: shell::Autostart::default(),
        programs,
        plans: Plans::default(),
        policies: Policies::default(),
        checks: restoring::Checks::default(),
        jobs: jobs::Jobs::default(),
        removals: deletes::Removals::default(),
        stats: stats::Stats::default(),
        passwords: password::CutOff::default(),
        recovery: recovery::Running::default(),
        saved,
        engine: engine::Engine::default(),
        silences: silence::Silences::default(),
        watch: coexist::Watch::default(),
        upkeep: upkeep::Logs::default(),
        disk: disk::Disk::default(),
        drives: drives::Drives::default(),
        computers: computers::Computers::new(&own.config),
        helper: helper::Child::default(),
        is_helper,
        excluded: excluded::Listings::default(),
        licences,
        hidden: free::Hidden::default(),
        returned: returned::Returned::default(),
        failures: web::Failures::default(),
        checkin: checkin::Checkin::default(),
        changelogs: changelog::Read::default(),
        mounts: mounts::Mounts::default(),
        sample: sample::Progress::default(),
        passes: Arc::default(),
        is_restart_wished: AtomicBool::new(false),
        end: tokio::sync::Notify::new(),
        behind: Mutex::default(),
        me: OnceLock::new(),
        handle: tokio::runtime::Handle::current(),
        stand_in,
        own,
    });
    let _ = app.me.set(Arc::downgrade(&app));
    app
}

async fn serve() -> std::io::Result<()> {
    let data = home::data().map_err(std::io::Error::other)?;
    let mut own = Own::new(&data);
    home::check(&own.data, &own.config).map_err(std::io::Error::other)?;
    let port = home::port(&own);
    // The port comes first: where another copy has it, this one ends without having touched anything
    let bind = own.started.bind.clone();
    let free = if door::is_taken(port) { Err(std::io::ErrorKind::AddrInUse.into()) } else { Ok(()) };
    let listener = match free.map(|()| tokio::net::TcpListener::bind((bind.as_str(), port))) {
        Ok(listener) => listener.await,
        Err(e) => Err(e),
    };
    let listener = match listener {
        Ok(listener) => listener,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            tracing::warn!("port {port} is already in use (another KopiaLens, or another program): this one ends. Set another port in Settings > Advanced, or KOPIALENS_PORT.");
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    own.record_server(port);
    home::mark(&data);
    if std::env::var_os("KOPIALENS_STAND_IN").is_some() {
        logging::no_files();
    } else {
        logging::write_files(&own);
    }
    // Read before any copy of the configuration is made, so that a damaged list is put right and not copied
    let repos = Arc::new(Repos::new(&own.config, own.backups.clone()));
    repos.list();
    own.begin();
    looks::bring_over(&own.settings);
    let certificate = door::certificate(&own);
    own.started.certificate = certificate.as_ref().map(|(file, _)| file.display().to_string());
    let stand_in = match std::env::var("KOPIALENS_STAND_IN") {
        Ok(command) => Some(StandIn::start(&command, &data).await?),
        Err(_) => None,
    };
    let clock = std::env::var("KOPIALENS_CLOCK").ok().and_then(|t| times::read(&t)).map(|t| t as f64 / 1e6);
    let app = made(own, repos, clock, stand_in, false);
    excluded::count_all_again(&app);
    engine::watch(&app);
    licence::begin(&app);
    checkin::begin(&app);
    helper::look_after(&app);
    {
        let app = app.clone();
        tokio::task::spawn_blocking(move || {
            restoring::clear_downloads(&app);
            temporary::clear_left_over();
            mounts::look_after(&app);
            if !app.is_demo && app.stand_in.is_none() {
                connecting::look_at_storages(&app);
            }
        });
    }
    if !app.is_demo {
        let app = app.clone();
        tokio::task::spawn_blocking(move || app.programs.ask_version(&app.own.settings));
    }
    {
        let app = app.clone();
        tokio::task::spawn_blocking(move || {
            encrypting::open_at_start(&app);
            backblaze::begin(&app);
            cut_off::take_up(&app);
            if !app.is_demo && app.stand_in.is_none() {
                password::begin(&app);
            }
            let taken = app.indexes.take_over();
            encrypting::catch_up_all(&app);
            scheduler::begin(&app);
            policies::read_ignore_files_of(&app, &taken);
        });
    }

    if !kopialens_state::reach::is_here(&bind) && bind != "localhost" && !app.own.accounts.needed() && app.own.started.access != kopialens_state::reach::Access::Addresses {
        tracing::warn!("listening on {bind} without signing in: anybody who reaches port {port} can browse the backups and delete from them");
    }
    let door = match certificate {
        Some((_, config)) => door::Door::secure(listener, config)?,
        None => door::Door::Plain(listener),
    };
    tracing::info!("listening on {}://{bind}:{port}", if app.own.started.certificate.is_some() { "https" } else { "http" });
    let service = routes()
        .layer(tower_http::compression::CompressionLayer::new())
        .layer(middleware::from_fn(squeezed))
        .layer(middleware::from_fn_with_state(app.clone(), gate::pass))
        .with_state(app.clone())
        .into_make_service_with_connect_info::<door::Peer>();
    let (is_over, over) = tokio::sync::oneshot::channel::<()>();
    let asked = app.clone();
    let serving = axum::serve(door, service).with_graceful_shutdown(async move {
        ended(asked.clone()).await;
        let _ = is_over.send(());
        let _ = help::apart(move || asked.jobs.stop_all()).await;
    });
    tokio::select! {
        done = serving => done?,
        // An answer that takes long doesn't hold up the end
        () = async { let _ = over.await; tokio::time::sleep(LAST_ANSWERS).await } => {}
    }
    std::thread::scope(|threads| {
        threads.spawn(|| app.jobs.end_all());
        // Outside of a container a mount goes on without the server; in one it would leave a dead folder on the host
        if host::in_container() {
            threads.spawn(|| mounts::end_all(&app));
        }
        app.engine.close();
    });
    if let Some(other) = &app.stand_in {
        other.stop();
    }
    Ok(())
}
