//! The repositories' indexes: found on disk, taken over from KopiaLens 1.x, loaded on the first question,
//! and let go when nobody has asked for a while.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use kopialens_index::index::Index;
use kopialens_index::store::{Store, save, tidy};
use kopialens_index::table::Key;
use kopialens_index::{Error, v1};
use kopialens_state::vault::Vault;
use serde_json::json;

use crate::refusal::Refusal;
use crate::repos::Repos;

/// How long an index stays loaded after the last question.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// How long nobody has to ask before memory that questions left behind is handed back.
const QUIET: Duration = Duration::from_secs(5);

pub struct Indexes {
    data: PathBuf,
    repos: Arc<Repos>,
    /// Has the key of encrypted indexes.
    vault: Arc<Vault>,
    loaded: Mutex<HashMap<String, Loaded>>,
    /// One load at a time per repository, so that several first questions share it.
    loading: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    taking_over: Mutex<HashSet<String>>,
    last_question: Mutex<Instant>,
    /// Something waits for the questions to end.
    is_watched: AtomicBool,
}

struct Loaded {
    index: Arc<Index>,
    written: SystemTime,
    asked: Instant,
}

impl Indexes {
    pub fn new(data: &Path, repos: Arc<Repos>, vault: Arc<Vault>) -> Self {
        Indexes {
            data: data.to_path_buf(),
            repos,
            vault,
            loaded: Mutex::default(),
            loading: Mutex::default(),
            taking_over: Mutex::default(),
            last_question: Mutex::new(Instant::now()),
            is_watched: AtomicBool::new(false),
        }
    }

    pub fn folder(&self, repo: &str) -> PathBuf {
        self.data.join("engine").join(format!("repo{repo}"))
    }

    fn key(&self) -> Option<Key> {
        self.vault.key().map(Key)
    }

    /// Where KopiaLens 1.x keeps a repository's index.
    pub fn old_folder(&self, repo: &str) -> PathBuf {
        self.data.join(format!("repo{repo}"))
    }

    /// The index to ask. A new one on disk is loaded here, while questions that run finish on the old one.
    pub async fn get(self: &Arc<Self>, repo: &str) -> Result<Arc<Index>, Refusal> {
        if self.repos.list().get(repo).is_none_or(|r| r.kind != "kopia") {
            return Err(Refusal::NotOurs);
        }
        if self.taking_over.lock().unwrap_or_else(PoisonError::into_inner).contains(repo) {
            return Err(Refusal::NotOurs);
        }
        let manifest = self.folder(repo).join("manifest.json");
        let Ok(written) = std::fs::metadata(&manifest).and_then(|m| m.modified()) else { return Err(Refusal::Index(Error::NoIndex)) };
        if let Some(index) = self.current(repo, written) {
            return Ok(index);
        }
        let turn = self.loading.lock().unwrap_or_else(PoisonError::into_inner).entry(repo.to_owned()).or_default().clone();
        let _turn = turn.lock().await;
        if let Some(index) = self.current(repo, written) {
            return Ok(index);
        }
        let (folder, rules, key) = (self.folder(repo), self.repos.list().rules.clone(), self.key());
        let start = Instant::now();
        let index = tokio::task::spawn_blocking(move || Index::load(Store::open(&folder, key)?, &rules)).await.map_err(|e| Refusal::failed(e.to_string()))??;
        let index = Arc::new(index);
        tracing::info!("loaded the index of repository {repo} in {} ms, {} MB", start.elapsed().as_millis(), index.bytes() / 1_000_000);
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        loaded.insert(repo.to_owned(), Loaded { index: index.clone(), written, asked: Instant::now() });
        Ok(index)
    }

    /// Lets go of a repository's index, for good. Whether one was loaded.
    pub fn close(&self, repo: &str) -> bool {
        self.loaded.lock().unwrap_or_else(PoisonError::into_inner).remove(repo).is_some()
    }

    /// Forgets every index in memory. Questions that run still finish.
    pub fn close_all(&self) {
        self.loaded.lock().unwrap_or_else(PoisonError::into_inner).clear();
        hand_back();
    }

    /// Lets go of an index whose files were replaced, and waits a while for the questions that still read them.
    /// Whether nobody does any more.
    pub fn let_go(&self, repo: &str) -> bool {
        let before = self.loaded.lock().unwrap_or_else(PoisonError::into_inner).remove(repo).map(|l| Arc::downgrade(&l.index));
        let Some(index) = before else { return true };
        let until = Instant::now() + QUIET;
        while index.strong_count() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        index.strong_count() == 0
    }

    /// The number of the index on disk.
    pub fn number(&self, repo: &str) -> Option<u64> {
        Store::open(&self.folder(repo), self.key()).ok().map(|s| s.manifest.generation)
    }

    fn current(&self, repo: &str, written: SystemTime) -> Option<Arc<Index>> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let one = loaded.get_mut(repo).filter(|l| l.written == written)?;
        one.asked = Instant::now();
        Some(one.index.clone())
    }

    /// Notes that a question was answered. The first one after a pause starts the watch for the next pause, so
    /// that nothing at all runs while nobody asks.
    pub fn asked(self: &Arc<Self>) {
        *self.last_question.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        if !self.is_watched.swap(true, Ordering::AcqRel) {
            tokio::spawn(self.clone().wind_down());
        }
    }

    async fn wind_down(self: Arc<Self>) {
        let mut tidied: Option<Instant> = None;
        loop {
            let last = *self.last_question.lock().unwrap_or_else(PoisonError::into_inner);
            let (quiet, is_tidy) = (last.elapsed(), tidied.is_some_and(|t| t > last));
            if quiet >= IDLE {
                self.is_watched.store(false, Ordering::Release);
                let me = self.clone();
                let _ = tokio::task::spawn_blocking(move || me.rest()).await;
                return;
            }
            if quiet >= QUIET && !is_tidy {
                let _ = tokio::task::spawn_blocking(hand_back).await;
                tidied = Some(Instant::now());
            }
            let until = if quiet >= QUIET { IDLE } else { QUIET };
            tokio::time::sleep(until.saturating_sub(quiet) + Duration::from_millis(10)).await;
        }
    }

    /// Lets go of indexes nobody has asked for a while, and hands their memory back.
    fn rest(&self) {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let before = loaded.len();
        loaded.retain(|_, l| l.asked.elapsed() < IDLE);
        let gone = before - loaded.len();
        drop(loaded);
        if gone > 0 {
            hand_back();
        }
    }

    /// Makes new indexes from those of KopiaLens 1.x where there is none yet or the old one is newer.
    pub fn take_over(&self) {
        let list = self.repos.list();
        for repo in list.all.iter().filter(|r| r.kind == "kopia") {
            let (old, new) = (self.old_folder(&repo.id), self.folder(&repo.id));
            let Ok(generation) = v1::generation(&old) else { continue };
            let key = self.key();
            match Store::open(&new, key.clone()) {
                Ok(s) if s.manifest.made_from["generation"] == json!(generation) => continue,
                // It can't be read now, and it isn't written in the clear instead
                Err(Error::Locked) => continue,
                _ => {}
            }
            if self.vault.covers_index() && key.is_none() {
                continue;
            }
            let writing = key.clone().filter(|_| self.vault.covers_index());
            self.taking_over.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone());
            let start = Instant::now();
            let done = v1::read(&old, key.as_ref(), &list.rules).and_then(|(facts, ready)| save(&new, &facts, &ready, writing.as_ref(), json!({"version": 1, "generation": generation})));
            match done {
                Ok(_) => {
                    if self.let_go(&repo.id) {
                        tidy(&new);
                    }
                    tracing::info!("took over the index of repository {} in {} ms", repo.id, start.elapsed().as_millis());
                }
                Err(e) => tracing::error!("the index of repository {} couldn't be taken over: {e}", repo.id),
            }
            self.taking_over.lock().unwrap_or_else(PoisonError::into_inner).remove(&repo.id);
            hand_back();
        }
    }
}

/// Freed memory stays with the thread that freed it until it is told to return it.
#[allow(unsafe_code)]
pub fn hand_back() {
    // SAFETY: the call only asks the allocator to tidy up; it takes no pointers and may be made at any time.
    let tidy = || unsafe { libmimalloc_sys::mi_collect(true) };
    rayon::broadcast(|_| tidy());
    tidy();
}
