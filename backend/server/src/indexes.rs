//! The repositories' indexes: found on disk, taken over from KopiaLens 1.x, loaded on the first question,
//! and let go when nobody has asked for a while.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

use kopialens_index::index::Index;
use kopialens_index::store::{Store, tidy};
use kopialens_index::table::Key;
use kopialens_index::writing::save;
use kopialens_index::{Error, v1, versions};
use kopialens_state::vault::Vault;
use serde_json::json;

use crate::fresh::Fresh;
use crate::memory::hand_back;
use crate::refusal::Refusal;
use crate::repos::Repos;

/// How long nobody has to ask before memory that questions left behind is handed back.
const QUIET: Duration = Duration::from_secs(5);
/// After that long, what only some questions need goes too.
const PAUSE: Duration = Duration::from_secs(30);
/// How long an index stays loaded after the last question. Loading it again takes a tenth of a second.
const IDLE: Duration = Duration::from_secs(3 * 60);

pub struct Indexes {
    data: PathBuf,
    repos: Arc<Repos>,
    /// Has the key of encrypted indexes.
    vault: Arc<Vault>,
    loaded: Mutex<HashMap<String, Loaded>>,
    /// Indexes that were replaced, as long as a question still reads them.
    older: Mutex<Vec<(String, Weak<Index>)>>,
    /// One load at a time per repository, so that several first questions share it.
    loading: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    taking_over: Mutex<HashSet<String>>,
    /// Held by whoever takes over: the start and a password that comes at the same moment both want to.
    one_takes_over: Mutex<()>,
    /// Those whose index of 1.x can't be taken over, so that a run has to make a new one.
    given_up: Mutex<HashSet<String>>,
    /// Folders of newer snapshots, which rest with the indexes.
    pub fresh: Fresh,
    last_question: Mutex<Instant>,
    began: Instant,
    /// Something waits for the questions to end.
    is_watched: AtomicBool,
}

/// What an index of KopiaLens 1.x still waits for.
#[derive(Clone, Copy, PartialEq)]
pub enum Waiting {
    Key,
    Turn,
}

/// Whether an index was made by a run of this version, as far as its manifest can be read.
fn is_our_own(folder: &Path) -> bool {
    let manifest = std::fs::read(folder.join("manifest.json")).ok().and_then(|t| serde_json::from_slice::<serde_json::Value>(&t).ok());
    manifest.is_some_and(|m| m["made_from"]["version"] == 2)
}

struct Loaded {
    index: Arc<Index>,
    written: SystemTime,
    asked: Instant,
}

impl Indexes {
    pub fn new(data: &Path, repos: Arc<Repos>, vault: Arc<Vault>) -> Self {
        let began = Instant::now();
        Indexes {
            began,
            data: data.to_path_buf(),
            repos,
            vault,
            loaded: Mutex::default(),
            older: Mutex::default(),
            loading: Mutex::default(),
            taking_over: Mutex::default(),
            one_takes_over: Mutex::default(),
            given_up: Mutex::default(),
            fresh: Fresh::default(),
            last_question: Mutex::new(began),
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

    /// Set while there is no index only because the one of KopiaLens 1.x hasn't been taken over yet.
    pub fn waiting(&self, repo: &str) -> Option<Waiting> {
        let has = |of: &Mutex<HashSet<String>>| of.lock().unwrap_or_else(PoisonError::into_inner).contains(repo);
        if has(&self.taking_over) {
            return Some(Waiting::Turn);
        }
        if self.folder(repo).join("manifest.json").exists() || has(&self.given_up) {
            return None;
        }
        let is_encrypted = v1::is_encrypted(&self.old_folder(repo)).ok()?;
        let needs_key = is_encrypted || self.vault.covers_index();
        Some(if needs_key && self.vault.key().is_none() { Waiting::Key } else { Waiting::Turn })
    }

    /// The index to ask. A new one on disk is loaded here, while questions that run finish on the old one.
    pub async fn get(self: &Arc<Self>, repo: &str) -> Result<Arc<Index>, Refusal> {
        if self.repos.list().get(repo).is_none_or(|r| r.kind != "kopia") {
            return Err(Refusal::NotOurs);
        }
        if self.taking_over.lock().unwrap_or_else(PoisonError::into_inner).contains(repo) {
            return Err(Refusal::Index(Error::NoIndex));
        }
        let manifest = self.folder(repo).join("manifest.json");
        let Ok(written) = std::fs::metadata(&manifest).and_then(|m| m.modified()) else {
            // The page asks for the password then, instead of offering a run
            return Err(Refusal::Index(if self.waiting(repo) == Some(Waiting::Key) { Error::Locked } else { Error::NoIndex }));
        };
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
        let before = self.loaded.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.to_owned(), Loaded { index: index.clone(), written, asked: Instant::now() });
        if let Some(before) = before {
            self.older.lock().unwrap_or_else(PoisonError::into_inner).push((repo.to_owned(), Arc::downgrade(&before.index)));
        }
        // What loading needed on the way
        tokio::task::spawn_blocking(hand_back);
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

    /// Whether nobody reads a replaced index any more, so that its tables can go. Waits a while for that.
    pub fn older_are_gone(&self, repo: &str) -> bool {
        let written = std::fs::metadata(self.folder(repo).join("manifest.json")).and_then(|m| m.modified()).ok();
        let replaced = {
            let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
            if loaded.get(repo).is_some_and(|l| Some(l.written) != written) { loaded.remove(repo) } else { None }
        };
        let mut older = self.older.lock().unwrap_or_else(PoisonError::into_inner);
        older.extend(replaced.map(|l| (repo.to_owned(), Arc::downgrade(&l.index))));
        older.retain(|(_, index)| index.strong_count() > 0);
        let mine: Vec<Weak<Index>> = older.iter().filter(|(r, _)| r == repo).map(|(_, i)| i.clone()).collect();
        drop(older);
        let until = Instant::now() + QUIET;
        while mine.iter().any(|i| i.strong_count() > 0) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        mine.iter().all(|i| i.strong_count() == 0)
    }

    /// How long ago an index was asked last. `None`: not since the start.
    pub fn since_last_question(&self) -> Option<Duration> {
        let last = *self.last_question.lock().unwrap_or_else(PoisonError::into_inner);
        (last != self.began).then(|| last.elapsed())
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
        type Step = (Duration, fn(&Indexes));
        const STEPS: [Step; 3] = [(QUIET, |_| hand_back()), (PAUSE, Indexes::lighten), (IDLE, Indexes::rest)];
        let (mut since, mut step) = (Instant::now(), 0);
        loop {
            let last = *self.last_question.lock().unwrap_or_else(PoisonError::into_inner);
            if last != since {
                (since, step) = (last, 0);
            }
            let (after, take) = STEPS[step];
            let left = after.saturating_sub(last.elapsed());
            if !left.is_zero() {
                tokio::time::sleep(left + Duration::from_millis(10)).await;
                continue;
            }
            step += 1;
            let is_last = step == STEPS.len();
            if is_last {
                self.is_watched.store(false, Ordering::Release);
            }
            let me = self.clone();
            let _ = tokio::task::spawn_blocking(move || take(&me)).await;
            if is_last {
                return;
            }
        }
    }

    /// Lets go of what only some questions need.
    fn lighten(&self) {
        let loaded: Vec<Arc<Index>> = self.loaded.lock().unwrap_or_else(PoisonError::into_inner).values().map(|l| l.index.clone()).collect();
        loaded.iter().for_each(|index| {
            index.rest();
        });
        hand_back();
    }

    /// Lets go of indexes nobody has asked for a while, and hands their memory back.
    fn rest(&self) {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let before = loaded.len();
        loaded.retain(|_, l| l.asked.elapsed() < IDLE);
        let gone = before - loaded.len();
        drop(loaded);
        self.fresh.clear();
        if gone > 0 {
            hand_back();
        }
    }

    /// Makes new indexes from those of KopiaLens 1.x where there is none yet or the old one is newer. Of which repositories.
    pub fn take_over(&self) -> Vec<String> {
        let _turn = self.one_takes_over.lock().unwrap_or_else(PoisonError::into_inner);
        let (list, mut taken) = (self.repos.list(), vec![]);
        for repo in list.all.iter().filter(|r| r.kind == "kopia") {
            let (old, new) = (self.old_folder(&repo.id), self.folder(&repo.id));
            let Ok(generation) = v1::generation(&old) else { continue };
            let key = self.key();
            match Store::open(&new, key.clone()) {
                // One of our own runs knows more than the old index, whatever that does since
                Ok(s) if s.manifest.made_from["version"] == 2 => continue,
                Ok(s) if s.manifest.made_from["generation"] == json!(generation) => continue,
                // It can't be read now, and it isn't written in the clear instead
                Err(Error::Locked) => continue,
                Ok(_) | Err(Error::NoIndex) => {}
                // A damaged one has a better successor than what 1.x knew: a version that was kept, or the next run
                Err(_) if is_our_own(&new) || !versions::kept(&new).is_empty() => continue,
                Err(e) => tracing::warn!("the index of repository {} can't be read ({e}): the one of KopiaLens 1.x takes its place", repo.id),
            }
            if self.vault.covers_index() && key.is_none() {
                continue;
            }
            let writing = key.clone().filter(|_| self.vault.covers_index());
            self.taking_over.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone());
            let start = Instant::now();
            let done =
                v1::read(&old, key.as_ref(), &list.rules).and_then(|(facts, ready)| save(&new, &facts, &ready, writing.as_ref(), json!({"version": 1, "generation": generation})));
            match done {
                Ok(_) => {
                    if self.let_go(&repo.id) {
                        tidy(&new);
                    }
                    tracing::info!("took over the index of repository {} in {} ms", repo.id, start.elapsed().as_millis());
                    taken.push(repo.id.clone());
                }
                Err(e) => {
                    tracing::error!("the index of repository {} couldn't be taken over: {e}", repo.id);
                    self.given_up.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone());
                }
            }
            self.taking_over.lock().unwrap_or_else(PoisonError::into_inner).remove(&repo.id);
            hand_back();
        }
        taken
    }
}
