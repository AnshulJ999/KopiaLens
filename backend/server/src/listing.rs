//! The snapshots kopia lists for a repository. This is the truth about which snapshots exist; the index
//! can be a night behind.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kopialens_state::vault::Vault;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::kopia::Kopia;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::times;
use crate::touched::Question;

const FRESH: Duration = Duration::from_secs(45);
/// The same where the repository's files tell whether kopia has to be asked, since looking at them takes next to nothing.
const FRESH_WITHOUT_KOPIA: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub id: String,
    /// As kopia writes them.
    pub start: String,
    pub end: String,
    /// Microseconds since 1970.
    pub started: Option<i64>,
    pub size: u64,
    pub files: u64,
    pub dirs: u64,
    /// kopia's own list, or null.
    pub pins: Value,
    pub retention: Vec<String>,
    pub description: String,
    /// The source's folder in this snapshot.
    pub root: Option<String>,
    /// The size and the time kopia wrote for that folder.
    pub root_size: u64,
    pub root_changed: String,
    /// Why it was cut short, or empty.
    pub incomplete: String,
    /// The files it had when it was made. Fewer now means that some were taken out of it.
    pub files_when_made: u64,
    /// What kopia couldn't read when it made it.
    pub unread: u64,
}

impl Snapshot {
    pub fn is_pinned(&self) -> bool {
        self.pins.as_array().is_some_and(|p| !p.is_empty())
    }

    /// Whether its backup came to its end.
    pub fn is_whole(&self) -> bool {
        self.incomplete.is_empty()
    }

    /// When it ended, or began when nobody knows its end.
    pub fn ended(&self) -> &str {
        if self.end.is_empty() { &self.start } else { &self.end }
    }
}

/// kopia notes how far a long backup is about every 45 minutes. One that is younger than this can still go on, in microseconds.
const NOTED: i64 = 60 * 60 * 1_000_000;

/// A source whose last backup was stopped before its end.
pub struct Stopped<'a> {
    pub snapshot: &'a Snapshot,
    /// The last one that came to its end.
    pub last: Option<&'a Snapshot>,
}

/// `snapshots`: of one source, the oldest first. `now`: in microseconds since 1970.
pub fn stopped(snapshots: &[Snapshot], now: i64) -> Option<Stopped<'_>> {
    let snapshot = snapshots.last().filter(|s| !s.is_whole())?;
    let goes_on = snapshot.incomplete == "checkpoint" && times::read(snapshot.ended()).is_some_and(|at| now - at < NOTED);
    (!goes_on).then(|| Stopped { snapshot, last: last_whole(snapshots) })
}

pub fn last_whole(snapshots: &[Snapshot]) -> Option<&Snapshot> {
    snapshots.iter().rev().find(|s| s.is_whole())
}

impl Stopped<'_> {
    pub fn shown(&self) -> Value {
        let s = self.snapshot;
        json!({"by": s.incomplete, "start": s.start, "end": s.ended(), "files": s.files, "last": self.last.map(Snapshot::ended)})
    }
}

/// Every source with its snapshots, the oldest first.
#[derive(Default)]
pub struct Listing {
    pub sources: Vec<(String, Vec<Snapshot>)>,
}

impl Listing {
    pub fn get(&self, source: &str) -> Option<&[Snapshot]> {
        self.sources.iter().find(|(key, _)| key == source).map(|(_, s)| s.as_slice())
    }

    /// Source keys in alphabetical order.
    pub fn keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.sources.iter().map(|(k, _)| k.as_str()).collect();
        keys.sort_unstable();
        keys
    }

    /// The source somebody means: by its exact key, by one that differs only in case or a separator at the
    /// end, or by the only one that contains the text.
    pub fn resolve(&self, asked: &str) -> Result<&str, String> {
        let keys = self.keys();
        if let Some(exact) = keys.iter().find(|k| **k == asked) {
            return Ok(exact);
        }
        let plain = |s: &str| s.trim_end_matches(['\\', '/']).to_lowercase();
        let wanted = plain(asked);
        if let [one] = keys.iter().filter(|k| plain(k) == wanted).collect::<Vec<_>>()[..] {
            return Ok(one);
        }
        let part = asked.to_lowercase();
        let hits: Vec<&&str> = keys.iter().filter(|k| k.to_lowercase().contains(&part)).collect();
        match hits[..] {
            [one] => Ok(one),
            _ => Err(format!("'{asked}' matched {} sources; be exact or use source_index", hits.len())),
        }
    }
}

/// What tells a snapshot apart when its id changes, as it does whenever kopia takes files out of it or pins it.
#[derive(Clone)]
pub struct Moment {
    pub source: String,
    pub started: i64,
    /// Several half-finished ones can have begun at once. The index doesn't know when they ended.
    pub end: Option<String>,
}

impl Moment {
    fn of(source: &str, s: &Snapshot) -> Option<Moment> {
        Some(Moment { source: source.to_owned(), started: s.started?, end: Some(s.end.clone()) })
    }
}

/// Former ids kept for each repository.
const FORMER: usize = 20_000;

struct Known {
    at: Instant,
    /// The moment the list is true for, in seconds since 1970.
    true_at: f64,
    list: Arc<Listing>,
    /// Larger than those of all lists and changes KopiaLens knew of when it asked kopia for it.
    number: u64,
    /// It is from before the last start, and kopia wasn't asked since.
    is_from_before: bool,
    /// What the repository was like when kopia gave a list from before the start, as `Touches` notes it.
    mark: Option<u64>,
}

#[derive(Default)]
pub struct Listings {
    known: Mutex<HashMap<String, Known>>,
    /// One listing at a time per repository: a start brings many first questions at once.
    turns: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// Repositories whose list has to be read before the next answer, with the number of the newest change in them.
    changed: Mutex<HashMap<String, u64>>,
    /// The number of the newest change in each repository, which stays also when kopia couldn't be asked after it.
    newest: Mutex<HashMap<String, u64>>,
    changes: AtomicU64,
    failed: Mutex<HashMap<String, String>>,
    /// When kopia was asked last or needn't be, in seconds since 1970.
    looked: Mutex<HashMap<String, f64>>,
    /// Snapshots by ids that kopia's list doesn't have any more, while a page can still show them.
    former: Mutex<HashMap<String, HashMap<String, Moment>>>,
    /// Where the last list of each repository is kept, so that a start doesn't have to wait for kopia, or for a storage that
    /// can't be reached.
    place: Option<(PathBuf, Arc<Vault>)>,
}

impl Listings {
    pub fn kept(data: &Path, vault: Arc<Vault>) -> Self {
        Listings { place: Some((data.join("engine").join("answers"), vault)), ..Listings::default() }
    }

    fn file(folder: &Path, repo: &str) -> PathBuf {
        folder.join(format!("snapshots_repo{repo}.json"))
    }

    /// Takes over the list from before the start where kopia hasn't given one yet.
    fn take_up(&self, repo: &str) {
        let Some((folder, vault)) = &self.place else { return };
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.contains_key(repo) {
            return;
        }
        let Some((true_at, listing, mark)) = on_disk(vault, &Self::file(folder, repo)) else { return };
        known.insert(repo.to_owned(), Known { at: Instant::now(), true_at, list: Arc::new(listing), number: self.number(), is_from_before: true, mark });
    }

    /// A number for a list kopia is asked for from now on: larger than those of all lists and changes until now.
    pub fn number(&self) -> u64 {
        self.changes.fetch_add(1, Ordering::Relaxed)
    }

    /// Takes over the list an index run has read and kept. `number`: from before the run. `false`: KopiaLens has changed
    /// something since, or there is no list, so kopia has to be asked.
    pub fn take_newer(&self, kopia: &Kopia, repo: &Repo, number: u64) -> bool {
        let turn = self.turn(&repo.id);
        let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((folder, vault)) = &self.place else { return false };
        let Some((true_at, listing, mark)) = on_disk(vault, &Self::file(folder, &repo.id)) else { return false };
        if self.change(&repo.id).is_some() || self.newest.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).is_some_and(|n| *n > number) {
            return false;
        }
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.get(&repo.id).is_some_and(|k| k.true_at >= true_at) {
            return true;
        }
        kopia.touches.keep(repo, Question::Snapshots, mark);
        let ago = Duration::try_from_secs_f64(kopialens_state::now() - true_at).unwrap_or_default();
        let (at, listing) = (Instant::now().checked_sub(ago).unwrap_or_else(Instant::now), Arc::new(listing));
        let old = known.insert(repo.id.clone(), Known { at, true_at, list: listing.clone(), number, is_from_before: false, mark: None });
        drop(known);
        if let Some(old) = old {
            self.keep_former(&repo.id, &old.list, &listing);
        }
        true
    }

    /// The snapshots of some ids, as far as this or an earlier list knows them.
    pub fn moments(&self, repo: &str, ids: &HashSet<String>) -> HashMap<String, Moment> {
        let mut out: HashMap<String, Moment> = {
            let former = self.former.lock().unwrap_or_else(PoisonError::into_inner);
            former.get(repo).into_iter().flatten().filter(|(id, _)| ids.contains(*id)).map(|(id, m)| (id.clone(), m.clone())).collect()
        };
        if let Some(listing) = self.known(repo) {
            let all = listing.sources.iter().flat_map(|(source, all)| all.iter().map(move |s| (source, s)));
            out.extend(all.filter(|(_, s)| ids.contains(&s.id)).filter_map(|(source, s)| Some((s.id.clone(), Moment::of(source, s)?))));
        }
        out
    }

    fn keep_former(&self, repo: &str, before: &Listing, now: &Listing) {
        let here: HashSet<&str> = now.sources.iter().flat_map(|(_, all)| all).map(|s| s.id.as_str()).collect();
        let all = before.sources.iter().flat_map(|(source, all)| all.iter().map(move |s| (source, s)));
        let gone: Vec<(String, Moment)> = all.filter(|(_, s)| !here.contains(s.id.as_str())).filter_map(|(source, s)| Some((s.id.clone(), Moment::of(source, s)?))).collect();
        if gone.is_empty() {
            return;
        }
        let mut former = self.former.lock().unwrap_or_else(PoisonError::into_inner);
        let of_repo = former.entry(repo.to_owned()).or_default();
        if of_repo.len() + gone.len() > FORMER {
            of_repo.clear();
        }
        of_repo.extend(gone);
    }

    /// The next question asks kopia again.
    pub fn forget(&self, repo: &str) {
        let number = self.number();
        self.newest.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.to_owned(), number);
        self.changed.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.to_owned(), number);
    }

    /// The list in memory, if kopia was asked for it after the last change KopiaLens knows of, with a number that no other
    /// list has: kopia can say something else also when KopiaLens has changed nothing.
    pub fn settled(&self, repo: &str) -> Option<(Arc<Listing>, u64)> {
        let newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner).get(repo).copied();
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.get(repo).filter(|k| !k.is_from_before && newest.is_none_or(|n| n < k.number)).map(|k| (k.list.clone(), k.number))
    }

    fn change(&self, repo: &str) -> Option<u64> {
        self.changed.lock().unwrap_or_else(PoisonError::into_inner).get(repo).copied()
    }

    /// Whether the list is from before the last start, so that kopia wasn't asked by this server yet.
    pub fn is_from_before(&self, repo: &str) -> bool {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).get(repo).is_some_and(|k| k.is_from_before)
    }

    /// The list in memory, however old. Never starts kopia.
    pub fn known(&self, repo: &str) -> Option<Arc<Listing>> {
        self.take_up(repo);
        self.known.lock().unwrap_or_else(PoisonError::into_inner).get(repo).map(|k| k.list.clone())
    }

    /// The same with the moment it is true for.
    pub fn dated(&self, repo: &str) -> Option<(Arc<Listing>, f64)> {
        self.take_up(repo);
        self.known.lock().unwrap_or_else(PoisonError::into_inner).get(repo).map(|k| (k.list.clone(), k.true_at))
    }

    /// When somebody looked for new snapshots last, whatever came of it.
    pub fn looked(&self, repo: &str) -> Option<f64> {
        self.looked.lock().unwrap_or_else(PoisonError::into_inner).get(repo).copied()
    }

    fn note_look(&self, repo: &str) {
        self.looked.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.to_owned(), kopialens_state::now());
    }

    /// What went wrong when kopia was asked last.
    pub fn failure(&self, repo: &str) -> Option<String> {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner).get(repo).cloned()
    }

    fn turn(&self, repo: &str) -> Arc<Mutex<()>> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner).entry(repo.to_owned()).or_default().clone()
    }

    /// What is known, and whether kopia should be asked again behind it.
    pub fn get(&self, kopia: &Kopia, repo: &Repo) -> Result<(Arc<Listing>, bool), Refusal> {
        let has_changed = || self.change(&repo.id).is_some();
        let fresh = if kopia.touches.can_tell(repo) { FRESH_WITHOUT_KOPIA } else { FRESH };
        if !repo.demo {
            self.take_up(&repo.id);
        }
        let known =
            || self.known.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).map(|k| (k.list.clone(), !repo.demo && (k.is_from_before || k.at.elapsed() >= fresh)));
        if let Some(found) = known().filter(|_| !has_changed()) {
            return Ok(found);
        }
        // Waiting for kopia, or for somebody who waits for it, must not hold up other requests
        tokio::task::block_in_place(|| {
            let turn = self.turn(&repo.id);
            let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(found) = known().filter(|_| !has_changed()) {
                return Ok(found);
            }
            // Somebody waits for it, so the repository's files aren't looked at as well
            match self.read_in_turn(kopia, repo, None) {
                Ok(listing) => Ok((listing, false)),
                // An old list that is true is better than none
                Err(e) => known().map(|(l, _)| (l, false)).ok_or(e),
            }
        })
    }

    /// Asks kopia, once whoever asks already has its answer: of two at a time, the older one could come in last. A
    /// failure never replaces a list that was read before.
    pub fn read(&self, kopia: &Kopia, repo: &Repo) -> Result<Arc<Listing>, Refusal> {
        let turn = self.turn(&repo.id);
        let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
        self.read_in_turn(kopia, repo, None)
    }

    /// The same for a list that is kept and used later, also by another process: with what the repository was like.
    pub fn read_marked(&self, kopia: &Kopia, repo: &Repo) -> Result<Arc<Listing>, Refusal> {
        let turn = self.turn(&repo.id);
        let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
        self.read_in_turn(kopia, repo, kopia.touches.before(repo, Question::Snapshots))
    }

    /// The same, unless nothing was written to the repository since: then kopia isn't asked, and the answer is `false`.
    pub fn look(&self, kopia: &Kopia, repo: &Repo) -> Result<bool, Refusal> {
        let turn = self.turn(&repo.id);
        let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
        let began = kopialens_state::now();
        let ago = self.known.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&repo.id).map(|k| {
            if let Some(mark) = k.mark.take() {
                kopia.touches.keep(repo, Question::Snapshots, Some(mark));
            }
            if k.is_from_before { (began - k.true_at).max(0.0) } else { k.at.elapsed().as_secs_f64() }
        });
        if self.change(&repo.id).is_none() && ago.is_some_and(|ago| kopia.touches.is_same(repo, Question::Snapshots, ago)) {
            if let Some(known) = self.known.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&repo.id) {
                (known.at, known.true_at, known.is_from_before) = (Instant::now(), began, false);
            }
            self.note_look(&repo.id);
            return Ok(false);
        }
        self.read_in_turn(kopia, repo, kopia.touches.before(repo, Question::Snapshots)).map(|_| true)
    }

    /// `before`: what the repository was like just before.
    fn read_in_turn(&self, kopia: &Kopia, repo: &Repo, before: Option<u64>) -> Result<Arc<Listing>, Refusal> {
        self.note_look(&repo.id);
        let began = kopialens_state::now();
        let (change, number) = (self.change(&repo.id), self.number());
        let read = || {
            let reply = kopia.read(repo, &["snapshot", "list", "--json"])?;
            if reply.rc != 0 {
                let said: String = reply.err.trim().chars().take(300).collect();
                let said = if said.is_empty() { format!("kopia stopped with exit code {}.", reply.rc) } else { crate::programs::explained(&said) };
                return Err(Refusal::NoListing(said));
            }
            let text = if reply.out.trim().is_empty() { "[]" } else { &reply.out };
            let listing = parse(text).map_err(|e| Refusal::failed(e.to_string()))?;
            if let Some((folder, vault)) = self.place.as_ref().filter(|_| !repo.demo) {
                // It names folders of the backups, so it is as private as the index
                vault.write_with_index(&Self::file(folder, &repo.id), json!({"at": began, "answer": text, "mark": before}).to_string().as_bytes());
            }
            Ok(listing)
        };
        let answer = read();
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let out = match answer {
            Ok(listing) => {
                failed.remove(&repo.id);
                kopia.touches.keep(repo, Question::Snapshots, before);
                let listing = Arc::new(listing);
                let old = self
                    .known
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(repo.id.clone(), Known { at: Instant::now(), true_at: began, list: listing.clone(), number, is_from_before: false, mark: None });
                if let Some(old) = old {
                    self.keep_former(&repo.id, &old.list, &listing);
                }
                Ok(listing)
            }
            Err(e) => {
                if failed.insert(repo.id.clone(), e.sentence()).is_none() {
                    tracing::warn!("repo={} snapshot listing failed, keeping the previous listing: {}", repo.id, e.sentence());
                }
                Err(e)
            }
        };
        // Only now, or somebody else would get the old list while this one was being read. A change that came meanwhile
        // has a number of its own and stays.
        let mut changed = self.changed.lock().unwrap_or_else(PoisonError::into_inner);
        if changed.get(&repo.id).copied() == change {
            changed.remove(&repo.id);
        }
        out
    }
}

/// A list that was kept, with the moment it is true for and what the repository was like then.
fn on_disk(vault: &Vault, file: &Path) -> Option<(f64, Listing, Option<u64>)> {
    let kept = vault.read_json(file)?;
    Some((kept["at"].as_f64()?, parse(kept["answer"].as_str()?).ok()?, kept["mark"].as_u64()))
}

fn parse(text: &str) -> serde_json::Result<Listing> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Origin {
        host: String,
        #[serde(rename = "userName")]
        user: String,
        path: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Stats {
        #[serde(rename = "totalSize")]
        size: u64,
        #[serde(rename = "cachedFiles")]
        cached: u64,
        #[serde(rename = "nonCachedFiles")]
        read: u64,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Summary {
        files: u64,
        dirs: u64,
        size: u64,
        #[serde(rename = "numFailed")]
        failed: Option<u64>,
        #[serde(rename = "numIgnoredErrors")]
        ignored: Option<u64>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Root {
        obj: Option<String>,
        summ: Option<Summary>,
        mtime: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        id: String,
        source: Origin,
        #[serde(default)]
        start_time: String,
        #[serde(default)]
        end_time: String,
        #[serde(default)]
        stats: Stats,
        #[serde(default)]
        root_entry: Root,
        #[serde(default)]
        pins: Value,
        #[serde(default)]
        retention_reason: Option<Vec<String>>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        incomplete: Option<String>,
    }
    let entries: Vec<Entry> = if text.trim().is_empty() { vec![] } else { serde_json::from_str(text)? };
    let mut out = Listing::default();
    let mut place: HashMap<String, usize> = HashMap::new();
    for e in entries {
        let key = format!("{}@{}:{}", e.source.user, e.source.host, e.source.path);
        let at = *place.entry(key.clone()).or_insert_with(|| {
            out.sources.push((key, vec![]));
            out.sources.len() - 1
        });
        let about = e.root_entry.summ.unwrap_or_default();
        out.sources[at].1.push(Snapshot {
            id: e.id,
            started: times::read(&e.start_time),
            start: e.start_time,
            end: e.end_time,
            // kopia writes no total into some of those that were stopped
            size: if e.stats.size == 0 { about.size } else { e.stats.size },
            files: about.files,
            dirs: about.dirs,
            pins: e.pins,
            retention: e.retention_reason.unwrap_or_default(),
            description: e.description.unwrap_or_default(),
            root: e.root_entry.obj.filter(|o| !o.is_empty()),
            root_size: about.size,
            root_changed: e.root_entry.mtime.unwrap_or_default(),
            incomplete: e.incomplete.unwrap_or_default(),
            files_when_made: e.stats.cached + e.stats.read,
            unread: about.failed.unwrap_or(0) + about.ignored.unwrap_or(0),
        });
    }
    out.sources.iter_mut().for_each(|(_, s)| s.sort_by(|a, b| a.end.cmp(&b.end)));
    Ok(out)
}
