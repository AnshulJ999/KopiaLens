//! Backups whose storage is gone: a NAS that is switched off, a line that is down. kopia tries each piece again and again
//! and never gives up as a whole, so such a backup just goes on for hours. What it counts as uploaded grows meanwhile,
//! since it counts before it writes. So when a backup hasn't moved for a while, the storage itself is asked something
//! short, and only when no answer comes is anything said.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use kopialens_state::now;

use crate::repos::Repo;
use crate::{App, Shared, engine};

/// How often a backup is looked at.
const LOOK: Duration = Duration::from_secs(5);
/// Seconds without any movement before the storage is asked.
const STILL: f64 = 30.0;
/// Seconds until it is asked again when it didn't answer, and when it did: then the line is only slow.
const SOON: f64 = 20.0;
const RARELY: f64 = 300.0;
/// Seconds between two looks that mean the computer slept. Nothing could move then.
const ASLEEP: f64 = 60.0;
/// How long an answer may take.
const PATIENCE: Duration = Duration::from_secs(20);
/// Seconds of silence after which somebody is told who isn't looking.
const LONG: f64 = 300.0;

#[derive(Default)]
struct Watched {
    /// Stands for all that kopia counts.
    counted: u64,
    moved: f64,
    looked: f64,
    next: f64,
    is_asking: bool,
    /// The storage hasn't answered since then.
    since: Option<f64>,
    is_told: bool,
}

/// What is known of the backups that run, by repository and by what runs them.
#[derive(Default)]
pub struct Silences(Mutex<HashMap<(String, String), Watched>>);

impl Silences {
    fn all(&self) -> MutexGuard<'_, HashMap<(String, String), Watched>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Since when the storage of a repository hasn't answered, in seconds since 1970.
    pub fn since(&self, repo: &str) -> Option<f64> {
        self.all().iter().filter(|((r, _), _)| r == repo).filter_map(|(_, w)| w.since).min_by(f64::total_cmp)
    }

    /// Nothing is backed up there any more.
    pub fn over(&self, repo: &str, who: &str) {
        self.all().remove(&(repo.to_owned(), who.to_owned()));
    }
}

/// Whether the storage answers. A list of one file always comes from there, never from a cache.
pub fn answers(app: &App, repo: &Repo) -> bool {
    let is_through_server = app.kopia.connection(repo).is_through_server;
    let question: &[&str] = if is_through_server { &["repository", "status", "--json"] } else { &["blob", "list", "--prefix=kopia.r", "--json"] };
    app.kopia.read_within(repo, question, Some(PATIENCE)).is_ok_and(|reply| reply.rc == 0)
}

/// One look at a backup that runs. `counted`: all that kopia counts, whatever it is.
pub fn look(app: &Shared, repo: &Repo, who: &str, counted: impl Hash) {
    let mut hasher = DefaultHasher::new();
    counted.hash(&mut hasher);
    let (counted, now) = (hasher.finish(), now());
    let key = (repo.id.clone(), who.to_owned());
    {
        let mut all = app.silences.all();
        let w = all.entry(key.clone()).or_insert_with(|| Watched { moved: now, looked: now, ..Watched::default() });
        let has_slept = now - w.looked > ASLEEP;
        w.looked = now;
        if w.counted != counted || has_slept {
            (w.counted, w.moved) = (counted, now);
        }
        if has_slept && w.since.is_some() {
            w.since = Some(now);
        }
        let is_due = !w.is_asking && now >= w.next && (w.since.is_some() || now - w.moved >= STILL);
        if !is_due {
            return;
        }
        w.is_asking = true;
    }
    let (app, repo) = (app.clone(), repo.clone());
    std::thread::spawn(move || {
        let is_there = answers(&app, &repo);
        let now = kopialens_state::now();
        let tells = {
            let mut all = app.silences.all();
            // The backup ended meanwhile
            let Some(w) = all.get_mut(&key) else { return };
            w.is_asking = false;
            w.next = now + if is_there { RARELY } else { SOON };
            if is_there {
                if w.since.take().is_some() {
                    tracing::info!("repository {}: its storage answers again", repo.id);
                }
                w.is_told = false;
            } else if w.since.is_none() {
                w.since = Some(w.moved);
                tracing::warn!("repository {}: its storage doesn't answer while a backup runs", repo.id);
            }
            let is_news = !w.is_told && w.since.is_some_and(|since| now - since >= LONG);
            w.is_told |= is_news;
            is_news
        };
        if tells {
            let title = format!("The storage of {} doesn't answer", engine::called(&repo));
            engine::alert(&app, Some(&repo.id), "warn", &title, "A backup or restore there has been waiting for 5 minutes. It goes on by itself when the storage is back.");
        }
    });
}

/// Looks at one backup for as long as it is kept.
pub struct Watch {
    app: Shared,
    key: (String, String),
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    pub fn begin(app: &Shared, repo: &Repo, who: &str, counted: impl Fn() -> String + Send + 'static) -> Watch {
        let is_over = Arc::new(AtomicBool::new(false));
        let (state, record, name, over) = (app.clone(), repo.clone(), who.to_owned(), is_over.clone());
        let thread = std::thread::spawn(move || {
            while !over.load(Ordering::Acquire) {
                look(&state, &record, &name, counted());
                std::thread::park_timeout(LOOK);
            }
        });
        Watch { app: app.clone(), key: (repo.id.clone(), who.to_owned()), is_over, thread: Some(thread) }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        self.app.silences.over(&self.key.0, &self.key.1);
    }
}
