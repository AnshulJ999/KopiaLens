//! What the lists of drives say: each file beside the backups, a drive as it was at an earlier time, and what changed
//! between two of them.
//!
//! A list is loaded when somebody asks for it and let go a few minutes later, as the indexes are.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use kopialens_disk::compare::{Compared, Covered, Layer, Limit, Limits, Reason, STATES, Side, State, Sum, Sums, compare};
use kopialens_disk::history::{FOLDER_ROW, STILL, Stays, between, pruned};
use kopialens_disk::list::{ELSEWHERE, IN_CLOUD, List, UNREADABLE};
use kopialens_disk::record::{AsOf, Manifest, Record, Snapshot};
use kopialens_index::Error;
use kopialens_index::ignore::Rule;
use kopialens_index::index::Index;
use kopialens_index::scope::Scope;
use kopialens_index::source::separator_of;
use rayon::prelude::*;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::computers::Computer;
use crate::help::apart;
use crate::layers::{Book, IgnoreFile, Known};
use crate::licence::{Feature, allows};
use crate::policy::{self, Defined};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, disk, drives, excluded, policies, sent};

/// How long a list stays in memory after the last question.
const IDLE: Duration = Duration::from_secs(180);
/// How long opening a page leaves a list alone after the last look for changes, and the rules of the repositories.
pub const LOOKED: Duration = Duration::from_secs(300);
const LOOKED_AT_RULES: Duration = Duration::from_secs(30);
/// Entries of one folder in an answer.
const MOST: usize = 20_000;
/// Reasons of one folder that are named in a listing, and when somebody asks about it.
const TOP_REASONS: usize = 4;
const MOST_REASONS: usize = 1000;
const DAMAGED: &str = "The list of this drive is damaged. KopiaLens is making it again now.";

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct Lists {
    loaded: Mutex<HashMap<String, Arc<Loaded>>>,
    /// One load at a time, and no tables go while somebody reads them.
    reading: Mutex<()>,
    looked: Mutex<HashMap<String, Instant>>,
}

impl Lists {
    pub fn close_all(&self) {
        held(&self.loaded).clear();
    }

    /// Keeps tables from going or changing while this value lives.
    pub fn hold(&self) -> MutexGuard<'_, ()> {
        held(&self.reading)
    }
    /// Whether something may be looked at for changes again.
    pub fn may_freshen(&self, id: &str, after: Duration) -> bool {
        let mut looked = held(&self.looked);
        let may = looked.get(id).is_none_or(|t| t.elapsed() > after);
        if may {
            looked.insert(id.to_owned(), Instant::now());
        }
        may
    }
}

/// What a comparison was made from: each repository, the number of its index, and where its policies and ignore files
/// stand in memory.
type Stamp = Vec<(String, u64, usize, usize)>;
/// Something that was worked out, and for what.
type Kept<K, T> = Mutex<Option<(K, Arc<T>)>>;
/// A drive with a list, and the names that lead from its top to a path.
type Within<'a> = (Arc<Loaded>, Vec<&'a str>);

/// A drive's newest list in memory, and what was worked out from it.
pub struct Loaded {
    pub id: String,
    pub manifest: Arc<Manifest>,
    pub list: List,
    /// Kopia repositories that weren't gone into: the folder, its files, and their bytes. 0 for what nobody knows.
    repositories: Vec<(u32, u64, u64)>,
    pub top: String,
    /// The path and the computer it is backed up as, when that isn't this one.
    elsewhere: Option<(String, String)>,
    /// The computer the drive is in, when that isn't this one.
    pub computer: Option<Computer>,
    used: Mutex<Instant>,
    compared: Kept<Stamp, Comparison>,
    /// The last two that were asked for, so that they can be compared.
    past: Mutex<Vec<(u32, Arc<AsOf>)>>,
    past_compared: Kept<(u32, Stamp), Comparison>,
    between: Kept<(u32, u32), Changes>,
}

/// Every file of a list beside the backups.
pub struct Comparison {
    states: Compared,
    rules: Vec<String>,
    /// The backed-up folders of the drive, in the order the comparison numbers them.
    pub sources: Vec<Backed>,
    /// Repositories that couldn't be asked.
    pub without: Vec<Value>,
    _held: Vec<(Arc<Defined>, Arc<Vec<IgnoreFile>>)>,
}

/// A folder of a drive with a backup.
pub struct Backed {
    pub repo: String,
    /// The key of its source.
    pub source: String,
    /// In the list; its top where the backup begins above the drive.
    pub folder: u32,
}

impl Backed {
    pub fn is(&self, repo: Option<&str>, source: Option<&str>) -> bool {
        repo.is_none_or(|r| r == self.repo) && source.is_none_or(|s| s == self.source)
    }
}

/// Whether an answer failed because a drive's list can't be read.
pub fn is_damaged(why: &Refusal) -> bool {
    matches!(why, Refusal::Said(_, text) if text == DAMAGED)
}

/// The list of a drive as it is now. `None`: it has none. One that is damaged is made again.
pub fn get(app: &App, id: &str) -> Result<Option<Arc<Loaded>>, Refusal> {
    match load(app, id) {
        Err(Refusal::Index(e)) if e.is_damage() => {
            tracing::warn!("the list of drive {id} can't be read: {e}");
            drives::mend(app, id);
            Err(Refusal::Said(axum::http::StatusCode::SERVICE_UNAVAILABLE, DAMAGED.into()))
        }
        other => other,
    }
}

fn load(app: &App, id: &str) -> Result<Option<Arc<Loaded>>, Refusal> {
    let Some(manifest) = drives::manifest(app, id) else { return Ok(None) };
    let known = |lists: &Lists| held(&lists.loaded).get(id).filter(|l| l.manifest.generation == manifest.generation).cloned();
    if let Some(loaded) = known(&app.drives.lists) {
        *held(&loaded.used) = Instant::now();
        return Ok(Some(loaded));
    }
    let _turn = held(&app.drives.lists.reading);
    if let Some(loaded) = known(&app.drives.lists) {
        return Ok(Some(loaded));
    }
    let start = Instant::now();
    let record = Record::open(&drives::folder(app, id), drives::key(app, id)?)?.ok_or(Error::NoIndex)?;
    let list = record.list()?;
    let choice = drives::choice(app);
    let top = choice.drive(id).map_or_else(|| record.manifest.top.clone(), |d| d.path.clone());
    let computer = choice.computer(id).cloned();
    tracing::info!("loaded the list of drive {id} in {} ms, {} files, {} MB", start.elapsed().as_millis(), list.files(), list.bytes() / 1_000_000);
    let weight = |f: u32| {
        let way = list.way(f).join("/");
        record.manifest.repositories.iter().find(|r| r.0 == way).map_or((f, 0, 0), |r| (f, r.1, r.2))
    };
    let loaded = Arc::new(Loaded {
        repositories: list.closed_repositories().map(weight).collect(),
        id: id.to_owned(),
        manifest: Arc::new(record.manifest),
        list,
        elsewhere: computer.as_ref().map_or_else(|| disk::backed_up_as(app, &top), |c| Some((top.clone(), c.host.clone()))),
        computer,
        top,
        used: Mutex::new(Instant::now()),
        compared: Mutex::default(),
        past: Mutex::default(),
        past_compared: Mutex::default(),
        between: Mutex::default(),
    });
    held(&app.drives.lists.loaded).insert(id.to_owned(), loaded.clone());
    crate::memory::hand_back();
    Ok(Some(loaded))
}

/// Whether a drive's list is in memory.
pub fn is_open(app: &App, id: &str) -> bool {
    held(&app.drives.lists.loaded).contains_key(id)
}

/// Lets go of a list that was only needed for a moment.
pub fn let_go(app: &App, id: &str) {
    held(&app.drives.lists.loaded).remove(id);
    crate::memory::hand_back();
}

/// Every file of a drive beside the backups, and what they come to by state.
pub fn states(app: &App, l: &Loaded) -> Result<(Arc<Comparison>, Value), Refusal> {
    let c = compared(app, l)?;
    let sums = by_state(&l.sums(&c, 0));
    Ok((c, sums))
}

/// What is in memory of a drive is out of date.
pub fn forget(app: &App, id: &str) {
    app.excluded.forget();
    held(&app.drives.lists.loaded).remove(id);
}

/// A new list is there: tables that only the one before needed go.
pub fn is_new(app: &App, id: &str) {
    app.excluded.forget();
    let _turn = held(&app.drives.lists.reading);
    held(&app.drives.lists.loaded).remove(id);
    let record = drives::key(app, id).ok().and_then(|key| Record::open(&drives::folder(app, id), key).ok().flatten());
    if let Some(record) = record {
        record.tidy();
        if let Some(s) = record.manifest.snapshots.last().filter(|s| s.is_doubted) {
            let before = record.manifest.snapshots.iter().rev().find(|b| !b.is_doubted).map_or(0, |b| b.files);
            tracing::warn!("drive {id} has {} files, and had {before} before: its earlier lists stay", s.files);
        }
    }
}

/// Lets go of lists nobody has asked for a while.
pub fn rest(app: &App) {
    let mut loaded = held(&app.drives.lists.loaded);
    let before = loaded.len();
    loaded.retain(|_, l| held(&l.used).elapsed() < IDLE);
    if loaded.len() < before {
        drop(loaded);
        crate::memory::hand_back();
    }
}

/// The drive of this computer with a list that a path is on, and the names below its top.
pub fn of_path<'a>(app: &App, path: &'a str) -> Result<Option<Within<'a>>, Refusal> {
    within(app, path, None)
}

/// The same on a drive that is named, which can be of another computer.
pub fn within<'a>(app: &App, path: &'a str, drive: Option<&str>) -> Result<Option<Within<'a>>, Refusal> {
    let choice = drives::choice(app);
    let is_it = |d: &&drives::Chosen| d.on && drive.map_or(d.computer.is_empty(), |id| d.id == id);
    let of = choice.drives.iter().filter(is_it).filter_map(|d| Some((d, drives::way_below(path, &d.path)?)));
    let Some((drive, way)) = of.max_by_key(|(d, _)| d.path.len()) else { return Ok(None) };
    Ok(get(app, &drive.id)?.map(|l| (l, way)))
}

impl Loaded {
    pub fn fold(&self) -> bool {
        self.manifest.fold
    }

    /// The path of a folder of the list, on the computer it is in.
    pub fn path(&self, folder: u32) -> String {
        self.path_in(&self.list, folder)
    }

    /// The same for a list of an earlier time.
    pub fn path_in(&self, list: &List, folder: u32) -> String {
        let separator = self.manifest.separator;
        let way = list.way(folder);
        if way.is_empty() { self.top.clone() } else { format!("{}{separator}{}", self.top.trim_end_matches(separator), way.join(&separator.to_string())) }
    }

    /// The path of a file of the list.
    pub fn path_of(&self, file: usize) -> String {
        let separator = self.manifest.separator;
        format!("{}{separator}{}", self.path(self.list.folder_of(file)).trim_end_matches(separator), self.list.names.get(self.list.name[file]))
    }

    /// What the list doesn't have of the repositories in some folders. The files at the top of each are in it already.
    fn unlisted(&self, folders: Range<u32>) -> impl Iterator<Item = (u32, u64, u64)> + '_ {
        let here = self.repositories.iter().filter(move |r| folders.contains(&r.0));
        here.map(|(f, files, bytes)| {
            let listed = kopialens_disk::groups::files_of_repository(&self.list, *f);
            let count: usize = listed.iter().map(ExactSizeIterator::len).sum();
            (*f, files.saturating_sub(count as u64), bytes.saturating_sub(listed.into_iter().flatten().map(|i| self.list.size.get(i)).sum()))
        })
    }

    /// Files and bytes by state of everything below a folder.
    fn sums(&self, c: &Comparison, folder: u32) -> Sums {
        let mut sums = c.states.sums(&self.list, self.list.files_below(folder));
        let of_repositories = &mut sums[State::Repository as usize];
        for (_, files, bytes) in self.unlisted(folder..self.list.folders.end[folder as usize]) {
            (of_repositories.files, of_repositories.bytes) = (of_repositories.files + files, of_repositories.bytes + bytes);
        }
        sums
    }

    /// Whether these names lead into a repository that wasn't gone into.
    fn is_in_repository(&self, way: &[&str]) -> bool {
        self.repositories.iter().any(|r| {
            let own = self.list.way(r.0);
            let is_same = |(a, b): (&&str, &&str)| if self.fold() { a.to_lowercase() == b.to_lowercase() } else { a == b };
            way.len() >= own.len() && own.iter().zip(way).all(is_same) && way.get(own.len()).is_none_or(|next| kopialens_disk::groups::is_kopias(next))
        })
    }

    /// The top as the backups name it.
    fn in_backups(&self) -> (&str, Option<&str>) {
        self.elsewhere.as_ref().map_or((self.top.as_str(), None), |(path, computer)| (path.as_str(), Some(computer.as_str())))
    }

    /// A folder of the drive as the backups name it.
    pub fn inside_backups(&self, path: &str) -> String {
        let (top, _) = self.in_backups();
        let separator = separator_of(top);
        let way = drives::way_below(path, &self.top).unwrap_or_default();
        if way.is_empty() { top.to_owned() } else { format!("{}{separator}{}", top.trim_end_matches(separator), way.join(&separator.to_string())) }
    }

    /// When the list first saw a file, in seconds since 1970. 0 for the first list: it saw all of them at once.
    fn first_seen(&self) -> impl Fn(usize) -> i64 + Sync + '_ {
        let (m, list) = (&self.manifest, &self.list);
        // The time of the snapshot, or of the next one that is still there
        let times: Vec<i64> = (0..m.last + 2).map(|n| m.snapshots.iter().find(|s| s.number >= n).map_or(m.fresh, |s| s.at)).collect();
        move |file| {
            let from = if list.from.is_empty() { 1 } else { list.from.get(file) as usize };
            if from <= 1 { 0 } else { times.get(from).copied().unwrap_or(0) }
        }
    }
}

// ---- beside the backups

/// One repository, ready to be compared.
pub struct Beside {
    pub repo: Repo,
    pub index: Arc<Index>,
    pub book: Book,
    pub computer: String,
}

/// Everything a list can be compared with, and the repositories that can't be asked.
pub struct Sides {
    pub all: Vec<Beside>,
    top: String,
    pub without: Vec<Value>,
}

impl Sides {
    fn stamp(&self) -> Stamp {
        self.all.iter().map(|b| (b.repo.id.clone(), b.index.manifest.generation, Arc::as_ptr(&b.book.defined) as usize, Arc::as_ptr(&b.book.files) as usize)).collect()
    }

    /// For a path as the backups name it: the backed-up folders of each repository that it lies in, and the rule that leaves it
    /// out there.
    pub fn why(&self, path: &str, is_folder: bool) -> Vec<Value> {
        let of_repo = |b: &Beside| {
            let known = Known::default();
            let view = b.book.view(&known);
            let ours = b.index.sources.iter().filter(|s| b.computer.is_empty() || s.host == b.computer);
            let sources: Vec<Value> = ours
                .filter_map(|s| Some((s, crate::layers::below(path, &s.root, s.separator, !s.case_sensitive)?)))
                .map(|(s, below)| json!({"source": s.key, "why": if below.is_empty() { None } else { view.why_left_out(&s.key, &below, is_folder) }}))
                .collect();
            json!({"repo": b.repo.id, "name": b.repo.record["name"], "sources": sources})
        };
        self.all.iter().map(of_repo).collect()
    }

    /// Asks something of each repository by itself, without its rules.
    pub fn each<T>(&self, mut ask: impl FnMut(&str, &Side) -> T) -> impl Iterator<Item = T> {
        self.all.iter().map(move |b| {
            let counts = b.index.sources.iter().map(|s| b.computer.is_empty() || s.host == b.computer).collect();
            let tops = Scope::folder(&b.index, &self.top).areas.iter().map(|a| a.folders.start).collect();
            ask(&b.repo.id, &Side { index: &b.index, tops, counts, covered: vec![], any_snapshot: false })
        })
    }
}

/// The list of a snapshot, or the newest one.
pub enum Which {
    Newest,
    Past(Arc<AsOf>),
}

impl Which {
    pub fn list<'a>(&'a self, l: &'a Loaded) -> &'a List {
        match self {
            Which::Newest => &l.list,
            Which::Past(past) => &past.list,
        }
    }
}

/// A drive as it was at a snapshot (0: now) beside every snapshot of every repository, not only the newest.
pub fn against_all(app: &App, l: &Loaded, number: u32) -> Result<(Which, Arc<Comparison>), Refusal> {
    let which = if number == 0 { Which::Newest } else { Which::Past(looked_back(app, l, number)?) };
    let sides = sides_without(app, l)?;
    let mut kept = held(&l.past_compared);
    let of = (number, sides.stamp());
    if let Some((_, known)) = kept.as_ref().filter(|(k, _)| *k == of) {
        return Ok((which, known.clone()));
    }
    let new = Arc::new(work_out(l, which.list(l), sides, true));
    *kept = Some((of, new.clone()));
    Ok((which, new))
}

/// The same for the day the drive fails: a repository that lies on it goes with it.
pub fn sides_without(app: &App, l: &Loaded) -> Result<Sides, Refusal> {
    let mut out = sides(app, l)?;
    if l.computer.is_none() {
        let deeper: Vec<String> = drives::found(app).into_iter().map(|f| f.path).filter(|p| p.len() > l.top.len()).collect();
        // Another drive can be mounted below this one
        let is_on_it = |path: &str| drives::way_below(path, &l.top).is_some() && !deeper.iter().any(|d| drives::way_below(path, d).is_some());
        let storage = |b: &Beside| b.repo.record["storage"]["config"]["path"].as_str().filter(|_| b.repo.record["storage"]["type"] == "filesystem").map(str::to_owned);
        let (gone, all): (Vec<Beside>, Vec<Beside>) = std::mem::take(&mut out.all).into_iter().partition(|b| storage(b).is_some_and(|p| is_on_it(&p)));
        out.without
            .extend(gone.iter().map(|b| json!({"repo": b.repo.id, "name": b.repo.record["name"], "part": "drive", "why": "It lies on this drive and would be gone with it."})));
        out.all = all;
    }
    Ok(out)
}

pub fn sides(app: &App, l: &Loaded) -> Result<Sides, Refusal> {
    let me = app.me().ok_or(Refusal::NotOurs)?;
    let (top, computer) = l.in_backups();
    let (repos, mut without) = excluded::with_index(app);
    let mut all = vec![];
    for repo in repos {
        // One that can't be asked is named, and the others still count
        let mut lacks = |part: &str, why: &Refusal| without.push(json!({"repo": repo.id, "name": repo.record["name"], "part": part, "why": why.sentence()}));
        let index = match app.wait(app.indexes.get(&repo.id)) {
            Ok(index) => index,
            Err(e @ Refusal::Index(Error::Locked)) => return Err(e),
            Err(e) => {
                lacks("index", &e);
                continue;
            }
        };
        let book = app.wait(policies::book_of_index(&me, &repo, &index)).unwrap_or_else(|e| {
            lacks("rules", &e);
            Book::new(Arc::default(), &[], Arc::default(), HashMap::new())
        });
        let computer = excluded::of_computer(app, &repo, computer);
        all.push(Beside { repo, index, book, computer });
    }
    app.wait(async { app.indexes.asked() });
    Ok(Sides { all, top: top.to_owned(), without })
}

pub fn compared(app: &App, l: &Loaded) -> Result<Arc<Comparison>, Refusal> {
    let sides = sides(app, l)?;
    let stamp = sides.stamp();
    let mut kept = held(&l.compared);
    if let Some((_, known)) = kept.as_ref().filter(|(of, _)| *of == stamp) {
        return Ok(known.clone());
    }
    let new = Arc::new(work_out(l, &l.list, sides, false));
    *kept = Some((stamp, new.clone()));
    Ok(new)
}

pub fn work_out(l: &Loaded, list: &List, beside: Sides, any_snapshot: bool) -> Comparison {
    let start = Instant::now();
    let mut rules = Rules::default();
    let (mut sides, mut sources) = (vec![], vec![]);
    for b in &beside.all {
        let (side, keys) = side(l, list, b, &beside.top, &mut rules);
        sources.extend(keys.into_iter().zip(&side.covered).map(|(source, c)| Backed { repo: b.repo.id.clone(), source, folder: c.folder }));
        sides.push(Side { any_snapshot, ..side });
    }
    let is_newest = std::ptr::eq(list, &l.list);
    let first_seen = l.first_seen();
    let mut states = compare(list, &rules.read, &sides, &|f| if is_newest { first_seen(f) } else { 0 }, kopialens_state::now() as i64);
    for folder in kopialens_disk::groups::repositories(list) {
        kopialens_disk::groups::files_of_repository(list, folder).into_iter().for_each(|files| states.mark_repository(files));
    }
    tracing::info!("compared drive {} with {} repositories in {} ms", l.id, beside.all.len(), start.elapsed().as_millis());
    let held = beside.all.iter().map(|b| (b.book.defined.clone(), b.book.files.clone())).collect();
    Comparison { states, rules: rules.written, sources, without: beside.without, _held: held }
}

impl Comparison {
    pub fn state(&self, file: usize) -> State {
        self.states.state(file)
    }

    /// The rule that leaves a file out, as it is written, or the limit.
    pub fn rule_of(&self, file: usize) -> Option<&str> {
        self.states.rule(file).and_then(|r| self.rules.get(r as usize)).map(String::as_str)
    }

    pub fn limit_of(&self, file: usize) -> Option<Limit> {
        self.states.limit(file)
    }

    /// For a missed file: which of [`Self::sources`] should have it.
    pub fn missed_by(&self, file: usize) -> Option<usize> {
        self.states.missed_by(file)
    }
}

/// All rules of all repositories, each text once.
#[derive(Default)]
struct Rules {
    numbers: HashMap<String, Option<u32>>,
    read: Vec<Arc<Rule>>,
    written: Vec<String>,
}

impl Rules {
    /// `None`: kopia wouldn't take it.
    fn number(&mut self, text: &str) -> Option<u32> {
        if let Some(known) = self.numbers.get(text) {
            return *known;
        }
        let number = Rule::new(text).ok().map(|rule| {
            self.read.push(Arc::new(rule));
            self.written.push(text.to_owned());
            self.read.len() as u32 - 1
        });
        self.numbers.insert(text.to_owned(), number);
        number
    }

    fn all(&mut self, texts: &[String]) -> Vec<u32> {
        texts.iter().filter_map(|t| self.number(t)).collect()
    }
}

/// What the policy that holds for a target leaves out besides its rules.
fn limits_of(defined: &Defined, target: &str) -> Limits {
    let policy = policy::applied(defined, target, None).policy;
    Limits { largest: policy["files"]["maxFileSize"].as_u64().filter(|m| *m > 0), skips_caches: policy["files"]["ignoreCacheDirs"] != false }
}

/// One repository for the comparison, and the keys of the sources it covers folders for.
fn side<'a>(l: &Loaded, list: &List, b: &'a Beside, top: &str, rules: &mut Rules) -> (Side<'a>, Vec<String>) {
    let index = b.index.as_ref();
    let is_ours = |host: &str| b.computer.is_empty() || host == b.computer;
    let (known, mut covered, mut keys) = (Known::default(), vec![], vec![]);
    let view = b.book.view(&known);
    for (s, source) in index.sources.iter().enumerate().filter(|(_, s)| is_ours(&s.host)) {
        let Some(newest) = index.snapshots.of(s).next().map(|i| index.snapshots.start[i].div_euclid(1_000_000)) else { continue };
        // The backup begins on this drive, or the drive is shown inside of what is backed up
        let (folder, above) = match (drives::way_below(&source.root, top), drives::way_below(top, &source.root)) {
            (Some(way), _) => match list.find(way, l.fold()) {
                Some(folder) => (folder, vec![]),
                None => continue,
            },
            (None, Some(above)) => (0, above),
            _ => continue,
        };
        let above = above.join("/");
        let mut layers = vec![];
        for (below, texts) in view.lists_in(source) {
            let rules = rules.all(texts);
            let from = if below.is_empty() { 0 } else { below.chars().count() + 1 };
            if below.is_empty() || above == below || above.strip_prefix(below.as_str()).is_some_and(|rest| rest.starts_with('/')) {
                layers.push(Layer { folder, from, rules });
                continue;
            }
            let inside = if above.is_empty() { Some(below.as_str()) } else { below.strip_prefix(above.as_str()).and_then(|rest| rest.strip_prefix('/')) };
            let way: Option<Vec<&str>> = inside.map(|i| list.way(folder).into_iter().chain(i.split('/')).collect());
            if let Some(at) = way.and_then(|way| list.find(way, l.fold())) {
                layers.push(Layer { folder: at, from, rules });
            }
        }
        let out = (!above.is_empty()).then(|| view.rule_against(source, &above)).flatten().and_then(|r| rules.number(r));
        let way = above.split('/').filter(|n| !n.is_empty()).flat_map(|n| std::iter::once('/').chain(n.chars())).collect();
        let whose = source.key.strip_suffix(source.root.as_str()).unwrap_or_default();
        // The list begins inside of what is backed up: the policy that holds at its top counts
        let own = if above.is_empty() { source.key.clone() } else { format!("{whose}{top}") };
        let mut limits = vec![(folder, limits_of(&b.book.defined, &own))];
        for target in b.book.defined.keys() {
            let below = target.strip_prefix(whose).filter(|_| !whose.is_empty()).and_then(|path| list.find(drives::way_below(path, top)?, l.fold()));
            if let Some(at) = below.filter(|at| *at > folder && *at < list.folders.end[folder as usize]) {
                limits.push((at, limits_of(&b.book.defined, target)));
            }
        }
        covered.push(Covered { folder, way, out, newest, layers, limits });
        keys.push(source.key.clone());
    }
    let side = Side {
        index,
        tops: Scope::folder(index, top).areas.iter().map(|a| a.folders.start).collect(),
        counts: index.sources.iter().map(|s| is_ours(&s.host)).collect(),
        covered,
        any_snapshot: false,
    };
    (side, keys)
}

const NAMES: [&str; STATES.len()] = ["backed", "changed", "new", "missed", "left_out", "nowhere", "repository"];

fn name_of(state: State) -> &'static str {
    NAMES[state as usize]
}

/// Files and bytes by state, only those there are.
fn by_state(sums: &Sums) -> Value {
    let all: Map<String, Value> = NAMES.iter().zip(sums).filter(|(_, s)| s.files > 0).map(|(n, s)| ((*n).to_owned(), json!([s.files, s.bytes]))).collect();
    Value::Object(all)
}

fn word_of(limit: Limit) -> &'static str {
    match limit {
        Limit::TooLarge => "too_large",
        Limit::Cache => "cache",
    }
}

impl Comparison {
    fn reason(&self, (reason, sum, _): &(Reason, Sum, usize)) -> Value {
        let (kind, rule) = match reason {
            Reason::Rule(r) => ("rule", self.rules.get(*r as usize)),
            Reason::Limit(l) => (word_of(*l), None),
            Reason::Missed => ("missed", None),
            Reason::Nowhere => ("nowhere", None),
        };
        json!({"kind": kind, "rule": rule, "files": sum.files, "bytes": sum.bytes})
    }

    /// Why some files aren't in a backup: how many reasons there are, how many of them are rules, and the biggest ones.
    /// Null where nothing is missing without being new.
    fn reasons(&self, list: &List, sums: &Sums, files: Range<usize>) -> Value {
        if [State::LeftOut, State::Missed, State::Nowhere].iter().all(|s| sums[*s as usize].files == 0) {
            return Value::Null;
        }
        let all = self.states.reasons(list, files);
        let rules = all.iter().filter(|(r, ..)| matches!(r, Reason::Rule(_))).count();
        json!({"count": all.len(), "rules": rules, "top": all.iter().take(TOP_REASONS).map(|r| self.reason(r)).collect::<Vec<_>>()})
    }
}

/// Files and bytes that are in a backup, and those that should be in one and aren't.
fn told_apart(sums: &Sums) -> ((u64, u64), (u64, u64)) {
    let of = |some: &[State]| some.iter().fold((0, 0), |a, s| (a.0 + sums[*s as usize].files, a.1 + sums[*s as usize].bytes));
    (of(&[State::BackedUp, State::Changed]), of(&[State::New, State::LeftOut, State::Missed, State::Nowhere]))
}

fn status_of(sums: &Sums) -> &'static str {
    let files = |s: State| sums[s as usize].files;
    let (backed, missing) = told_apart(sums);
    match () {
        () if sums.iter().all(|s| s.files == 0) => "empty",
        () if backed.0 + missing.0 == 0 => "repository",
        () if missing.0 == 0 => "backed",
        // What came after the last backup is on its way into the next one
        () if missing.0 == files(State::New) => {
            if backed.0 > 0 {
                "backed"
            } else {
                "new"
            }
        }
        () if backed.0 == 0 => "excluded",
        () => "partial",
    }
}

fn share(missing: u64, all: u64) -> f64 {
    if all == 0 { 0.0 } else { (missing as f64 / all as f64 * 1000.0).round() / 10.0 }
}

fn shown_time(seconds: i64) -> String {
    let time = if seconds < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))
    } else {
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))
    };
    time.map(disk::shown_time).unwrap_or_default()
}

impl Loaded {
    fn row(&self, c: &Comparison, name: &str, files: Range<usize>, folder: Option<u32>) -> Value {
        let list = &self.list;
        let sums = folder.map_or_else(|| c.states.sums(list, files.clone()), |f| self.sums(c, f));
        let (backed, missing) = told_apart(&sums);
        let all = sums.iter().fold((0, 0), |a, s| (a.0 + s.files, a.1 + s.bytes));
        let mut out = json!({
            "name": name, "is_dir": folder.is_some(), "disk_bytes": all.1, "total_size": all.1, "total_files": all.0, "backed_bytes": backed.1, "backed_files": backed.0,
            "excluded_bytes": missing.1, "excluded_files": missing.0, "pct_excluded": share(missing.1, all.1), "states": by_state(&sums), "last_backed": "", "repo": "", "bz_backed_bytes": 0, "bz_backed_files": 0,
        });
        match folder {
            Some(f) => {
                out["status"] = json!(match list.folders.state[f as usize] {
                    ELSEWHERE => "other_disk",
                    UNREADABLE => "unreadable",
                    IN_CLOUD => "in_cloud",
                    _ => status_of(&sums),
                });
                out["reasons"] = c.reasons(list, &sums, files);
                out["is_uncounted"] = json!(self.repositories.iter().any(|r| r.0 == f && r.2 == 0));
                out["mtime"] = json!(shown_time(list.folders.changed.get(f as usize)));
            }
            None => {
                let file = files.start;
                let state = c.states.state(file);
                out["status"] = json!(match state {
                    State::BackedUp => "backed",
                    State::LeftOut | State::Nowhere => "excluded",
                    other => name_of(other),
                });
                out["state"] = json!(name_of(state));
                out["mtime"] = json!(shown_time(list.changed.get(file)));
                out["rule"] = json!(c.states.rule(file).map(|r| &c.rules[r as usize]));
                out["limit"] = json!(c.states.limit(file).map(word_of));
            }
        }
        out
    }
}

/// Looks behind an answer for rules that somebody changed in another program. Only where the repository's own files tell
/// whether anything changed, so that kopia isn't started for nothing.
fn freshen_rules(app: &App) {
    let Some(me) = app.me().filter(|a| !a.has_own_clock() && a.drives.lists.may_freshen("rules", LOOKED_AT_RULES)) else { return };
    std::thread::spawn(move || {
        for repo in excluded::with_index(&me).0.iter().filter(|r| me.kopia.touches.can_tell(r)) {
            if let Err(e) = policies::keep_current(&me, repo, 60.0) {
                tracing::debug!("the rules of repository {} weren't read again: {}", repo.id, e.sentence());
            }
        }
    });
}

/// What Excluded shows of a folder that lies on a drive with a list. `None`: it doesn't.
pub fn excluded(app: &App, folder: &str, drive: Option<&str>) -> Result<Option<Value>, Refusal> {
    let Some((l, way)) = within(app, folder, drive)? else { return Ok(None) };
    drives::freshen(app, &l.id);
    freshen_rules(app);
    let list = &l.list;
    let base = json!({
        "folder": folder, "counting": 0, "not_counted": 0, "counted_at": l.manifest.fresh, "not_indexed": false, "scans": [], "drive": l.id,
        "backed_up_as": l.elsewhere.as_ref().map(|(_, computer)| json!({"path": l.inside_backups(folder), "computer": computer})), "computer": l.computer,
        "is_repository": l.is_in_repository(&way),
    });
    let with = |more: Value| {
        let mut out = base.clone();
        more.as_object().into_iter().flatten().for_each(|(k, v)| out[k] = v.clone());
        out
    };
    let Some(at) = list.find(way, l.fold()) else {
        let is_gone = base["is_repository"] != true;
        return Ok(Some(with(
            json!({"items": [], "count": 0, "total_excluded": 0, "total_backed": 0, "notes": {"unreadable": [], "other_fs": []}, "states": {}, "without": [], "gone": is_gone}),
        )));
    };
    let c = compared(app, &l)?;
    let mut items: Vec<Value> = list.subfolders(at).map(|f| l.row(&c, list.folder_name(f), list.files_below(f), Some(f))).collect();
    items.extend(list.files_in(at).map(|f| l.row(&c, list.names.get(list.name[f]), f..f + 1, None)));
    items.sort_by_cached_key(|i| (i["is_dir"] != true, std::cmp::Reverse(i["excluded_bytes"].as_u64()), i["name"].as_str().unwrap_or_default().to_lowercase()));
    let count = items.len();
    items.truncate(MOST);

    // Which repositories hold it, and since when, stands in the indexes
    let (path, computer) = (l.inside_backups(folder), l.elsewhere.as_ref().map(|e| e.1.as_str()));
    let backed = excluded::beside(app, &path, computer, l.elsewhere.is_none())?;
    let is_folded = separator_of(&path) == '\\';
    for item in &mut items {
        let name = item["name"].as_str().unwrap_or_default();
        if let Some(b) = backed.get(&if is_folded { name.to_lowercase() } else { name.to_owned() }) {
            b.tell(item);
        }
    }
    let sums = l.sums(&c, at);
    let (backed, missing) = told_apart(&sums);
    let f = &list.folders;
    let below = at as usize..f.end[at as usize] as usize;
    let shown = |state: u8| -> Vec<String> {
        let some = below.clone().filter(|i| f.state[*i] == state).take(50);
        some.map(|i| l.path(i as u32)).collect()
    };
    Ok(Some(with(json!({
        "items": items, "count": count, "total_excluded": missing.1, "total_backed": backed.1, "states": by_state(&sums), "without": c.without, "gone": false,
        "notes": {"unreadable": shown(UNREADABLE), "other_fs": shown(ELSEWHERE)},
    }))))
}

/// The same for a whole drive, without its folders. `None`: it has no list.
pub fn whole(app: &App, id: &str) -> Result<Option<Value>, Refusal> {
    let Some(l) = get(app, id)? else { return Ok(None) };
    let c = compared(app, &l)?;
    let sums = l.sums(&c, 0);
    let (backed, missing) = told_apart(&sums);
    let all = sums.iter().fold((0, 0), |a, s| (a.0 + s.files, a.1 + s.bytes));
    Ok(Some(json!({
        "total_size": all.1, "total_files": all.0, "backed_bytes": backed.1, "backed_files": backed.0, "excluded_bytes": missing.1, "excluded_files": missing.0,
        "states": by_state(&sums), "counted_at": l.manifest.fresh, "state": "counted", "counting": false, "without": c.without,
        "reasons": c.reasons(&l.list, &sums, l.list.files_below(0)),
    })))
}

/// Everything that keeps parts of a folder out of the backups, and where each rule stands in each repository.
pub async fn reasons(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (path, drive) = (q.needed("path"), q.text("drive"));
    q.checked()?;
    let work = move || {
        let (l, way) = within(&app, &path, drive.as_deref())?.ok_or_else(|| Refusal::missing("This folder isn't on a drive that has a list."))?;
        let list = &l.list;
        let at = list.find(way, l.fold()).ok_or_else(|| Refusal::missing("This folder isn't in the list."))?;
        let c = compared(&app, &l)?;
        let sides = sides(&app, &l)?;
        let all = c.states.reasons(list, list.files_below(at));
        let about = |r: &(Reason, Sum, usize)| {
            let mut out = c.reason(r);
            let example = l.path_of(r.2);
            // Only the backups that this very rule keeps it out of
            let is_it = |s: &Value| s["why"]["rule"] == out["rule"];
            let repos: Vec<Value> = if out["rule"].is_null() { vec![] } else { sides.why(&l.inside_backups(&example), false) }
                .into_iter()
                .filter_map(|mut repo| {
                    let sources: Vec<Value> = repo["sources"].as_array()?.iter().filter(|s| is_it(s)).cloned().collect();
                    (!sources.is_empty()).then(|| {
                        repo["sources"] = json!(sources);
                        repo
                    })
                })
                .collect();
            (out["example"], out["repos"]) = (json!(example), json!(repos));
            out
        };
        let reasons: Vec<Value> = all.iter().take(MOST_REASONS).map(about).collect();
        let rest = all.iter().skip(MOST_REASONS).fold((0, 0, 0), |a, (_, s, _)| (a.0 + 1, a.1 + s.files, a.2 + s.bytes));
        Ok::<_, Refusal>(json!({"path": path, "reasons": reasons, "rest": {"count": rest.0, "files": rest.1, "bytes": rest.2}, "without": sides.without}))
    };
    sent(apart(work).await??)
}

// ---- instead of a search on the disk

/// Whether a folder stands in the list of a drive.
pub fn has(app: &App, path: &str) -> bool {
    of_path(app, path).ok().flatten().is_some_and(|(l, way)| l.list.find(way, l.fold()).is_some())
}

/// Everything below a folder whose name fits, and whether that is all. `None`: no list has this folder.
pub fn find(app: &App, root: &str, fits: &(dyn Fn(&str) -> bool + Sync), only_folders: bool, most: usize) -> Option<(Vec<disk::Hit>, bool)> {
    let (l, way) = of_path(app, root).ok().flatten()?;
    let (list, separator) = (&l.list, l.manifest.separator);
    let top = list.find(way, l.fold())?;
    // Each name is looked at once, however many files have it
    let wanted: Vec<bool> = (0..list.names.len() as u32).into_par_iter().map(|n| fits(list.names.get(n))).collect();
    let base = l.top.trim_end_matches(separator).to_owned();
    let path = |folder: u32| list.way(folder).iter().fold(base.clone(), |p, n| p + &separator.to_string() + n);
    let (mut out, mut is_all) = (vec![], true);
    for folder in top..list.folders.end[top as usize] {
        if folder != top && wanted[list.folders.name[folder as usize] as usize] {
            let unlisted: u64 = l.unlisted(folder..list.folders.end[folder as usize]).map(|r| r.2).sum();
            out.push(disk::Hit { path: path(folder), is_folder: true, size: Some(unlisted + list.files_below(folder).map(|f| list.size.get(f)).sum::<u64>()) });
        }
        if !only_folders {
            let here: Vec<usize> = list.files_in(folder).filter(|f| wanted[list.name[*f] as usize]).collect();
            if !here.is_empty() {
                let base = path(folder);
                out.extend(here.into_iter().map(|f| disk::Hit {
                    path: format!("{base}{separator}{}", list.names.get(list.name[f])),
                    is_folder: false,
                    size: Some(list.size.get(f)),
                }));
            }
        }
        if out.len() >= most {
            out.truncate(most);
            is_all = false;
            break;
        }
    }
    Some((out, is_all))
}

/// Bytes and files of a whole folder. `None`: no list has it, or it holds a repository whose size isn't known.
pub fn size(app: &App, path: &str) -> Option<(u64, u64)> {
    let (l, way) = of_path(app, path).ok().flatten()?;
    let at = l.list.find(way, l.fold())?;
    let (files, folders) = (l.list.files_below(at), at..l.list.folders.end[at as usize]);
    if l.repositories.iter().any(|r| folders.contains(&r.0) && r.2 == 0) {
        return None;
    }
    let listed = (files.clone().map(|f| l.list.size.get(f)).sum::<u64>(), files.len() as u64);
    Some(l.unlisted(folders).fold(listed, |a, r| (a.0 + r.2, a.1 + r.1)))
}

// ---- a drive at another time

fn needed(app: &App, id: &str) -> Result<Arc<Loaded>, Refusal> {
    get(app, id)?.ok_or_else(|| Refusal::missing("This drive has no list."))
}

/// What a snapshot held.
fn as_of(app: &App, l: &Loaded, number: u32) -> Result<Arc<AsOf>, Refusal> {
    if !l.manifest.snapshots.iter().any(|s| s.number == number) {
        return Err(Refusal::missing("This snapshot of the drive isn't there any more."));
    }
    let known = || held(&l.past).iter().find(|p| p.0 == number).map(|p| p.1.clone());
    if let Some(known) = known() {
        return Ok(known);
    }
    let _turn = held(&app.drives.lists.reading);
    if let Some(known) = known() {
        return Ok(known);
    }
    let record = Record::open(&drives::folder(app, &l.id), drives::key(app, &l.id)?)?.ok_or(Error::NoIndex)?;
    let new = Arc::new(record.snapshot(number, &l.list)?);
    let mut past = held(&l.past);
    past.insert(0, (number, new.clone()));
    past.truncate(2);
    Ok(new)
}

/// The snapshots of a drive, the newest first.
/// The first snapshot of a drive that can be looked at without Pro: of the last 30 days, or the newest that is sure, as
/// somebody whose drive died long ago needs exactly that one.
fn first_free(app: &App, m: &Manifest) -> u32 {
    const DAYS: f64 = 30.0;
    if allows(app, Feature::History, None) {
        return 0;
    }
    let since = (app.now() - DAYS * 86400.0) as i64;
    let sure = m.snapshots.iter().rfind(|s| !s.is_doubted).map(|s| s.number);
    let recent = m.snapshots.iter().find(|s| s.at >= since).map(|s| s.number);
    sure.into_iter().chain(recent).min().unwrap_or(0)
}

/// What a snapshot held, for somebody who looks back.
fn looked_back(app: &App, l: &Loaded, number: u32) -> Result<Arc<AsOf>, Refusal> {
    if number < first_free(app, &l.manifest) && l.manifest.snapshots.iter().any(|s| s.number == number) {
        return Err(Refusal::NeedsPro(Feature::History));
    }
    as_of(app, l, number)
}

pub async fn snapshots(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let id = q.needed("drive");
    q.checked()?;
    let work = move || {
        let m = drives::manifest(&app, &id).ok_or_else(|| Refusal::missing("This drive has no list."))?;
        let free = first_free(&app, &m);
        let shown = |s: &Snapshot| {
            let mut out = json!(s);
            out["needs_pro"] = json!(s.number < free);
            out
        };
        let all: Vec<Value> = m.snapshots.iter().rev().map(shown).collect();
        Ok::<_, Refusal>(json!({"drive": id, "path": m.top, "snapshots": all}))
    };
    sent(apart(work).await??)
}

fn way_of(path: &str) -> Vec<&str> {
    path.split('/').filter(|p| !p.is_empty()).collect()
}

/// A folder of a drive as it was. `path`: the names that lead to it, with `/` between them.
pub async fn browse(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (id, path, number) = (q.needed("drive"), q.text_or("path", ""), q.whole("snapshot", 0) as u32);
    q.checked()?;
    let work = move || {
        let l = needed(&app, &id)?;
        let past = if number == 0 { None } else { Some(looked_back(&app, &l, number)?) };
        let (list, held) = past.as_ref().map_or((&l.list, l.repositories.as_slice()), |p| (&p.list, p.held.as_slice()));
        let at = list.find(way_of(&path), l.fold()).ok_or_else(|| Refusal::missing("This folder wasn't there then."))?;
        let kept_out = |f: u32| held.binary_search_by_key(&f, |h| h.0).ok().map(|i| held[i]);
        // What lies below, with folders of which only the sum is known
        let below = |f: u32| weight(list, held, f);
        let mut items: Vec<Value> = list
            .subfolders(at)
            .map(|f| {
                let (files, bytes) = below(f);
                json!({"name": list.folder_name(f), "is_dir": true, "files": files, "bytes": bytes, "changed": list.folders.changed.get(f as usize), "names_kept": kept_out(f).is_none(), "state": list.folders.state[f as usize]})
            })
            .collect();
        items.extend(list.files_in(at).map(|f| json!({"name": list.names.get(list.name[f]), "is_dir": false, "files": 1, "bytes": list.size.get(f), "changed": list.changed.get(f), "names_kept": true, "state": 0})));
        let count = items.len();
        items.truncate(MOST);
        let (files, bytes) = below(at);
        Ok::<_, Refusal>(
            json!({"drive": id, "path": path, "snapshot": number, "files": files, "bytes": bytes, "count": count, "names_kept": kept_out(at).is_none(), "items": items}),
        )
    };
    sent(apart(work).await??)
}

/// A folder whose files one of two snapshots doesn't name: what it held in each, where it was there.
struct Unnamed {
    way: Vec<String>,
    /// The way as text, for finding what lies below a folder.
    key: String,
    before: Option<(u64, u64)>,
    after: Option<(u64, u64)>,
}

/// The way between two snapshots of a drive.
struct Changes {
    /// Files that came, went, or changed. Nothing in the folders below.
    rows: List,
    unnamed: Vec<Unnamed>,
    /// Folders that hold a kopia repository that wasn't gone into on one of the two days, so their sums say nothing.
    unknown: Vec<Unnamed>,
}

/// Files and bytes of a folder as a snapshot knows them, with or without their names.
fn weight(list: &List, sums: &[(u32, u64, u64)], folder: u32) -> (u64, u64) {
    let files = list.files_below(folder);
    let mut sum = (files.len() as u64, files.map(|i| list.size.get(i)).sum::<u64>());
    let from = sums.partition_point(|h| h.0 < folder);
    for h in sums[from..].iter().take_while(|h| h.0 < list.folders.end[folder as usize]) {
        sum = (sum.0 + h.1, sum.1 + h.2);
    }
    sum
}

fn key_of<'a>(way: impl IntoIterator<Item = &'a str>, fold: bool) -> String {
    let key = way.into_iter().fold(String::new(), |k, name| k + name + "/");
    if fold { key.to_lowercase() } else { key }
}

fn changes(old: (&List, &[(u32, u64, u64)]), new: (&List, &[(u32, u64, u64)]), fold: bool) -> Changes {
    let ways = |(list, sums): (&List, &[(u32, u64, u64)])| -> Vec<Vec<String>> { sums.iter().map(|h| list.way(h.0).into_iter().map(str::to_owned).collect()).collect() };
    let mut all: Vec<(String, Vec<String>)> = ways(old).into_iter().chain(ways(new)).map(|way| (key_of(way.iter().map(String::as_str), fold), way)).collect();
    all.sort();
    // The topmost ones hold the others
    all.dedup_by(|next, top| next.0.starts_with(&top.0));
    let rows = between(old.0, new.0);
    let inside: HashSet<u32> = all.iter().filter_map(|(_, way)| rows.find(way.iter().map(String::as_str), fold)).collect();
    let rows = if inside.is_empty() { rows } else { pruned(&rows, |f| if inside.contains(&f) { Stays::Empty } else { Stays::Whole }) };
    let of = |(list, sums): (&List, &[(u32, u64, u64)]), way: &[String]| list.find(way.iter().map(String::as_str), fold).map(|f| weight(list, sums, f));
    let closed: Vec<(&List, Vec<u32>)> = [old.0, new.0].map(|list| (list, list.closed_repositories().collect())).into();
    let has_closed = |u: &Unnamed| {
        closed.iter().any(|(list, some)| {
            let folder = list.find(u.way.iter().map(String::as_str), fold);
            folder.is_some_and(|f| some[some.partition_point(|r| *r < f)..].first().is_some_and(|r| *r < list.folders.end[f as usize]))
        })
    };
    let all = all.into_iter().map(|(key, way)| Unnamed { before: of(old, &way), after: of(new, &way), way, key }).filter(|u| u.before != u.after);
    let (unknown, unnamed) = all.partition(|u| u.before.is_some() && u.after.is_some() && has_closed(u));
    Changes { rows, unnamed, unknown }
}

/// Files and bytes that came, went, and changed. `unnamed`: by how much folders grew or shrank of which only that is known.
#[derive(Default, PartialEq)]
struct Tally {
    came: (u64, u64),
    went: (u64, u64),
    changed: (u64, u64),
    unnamed: (i64, i64),
}

impl Tally {
    fn json(&self) -> Value {
        let two = |n: (u64, u64)| [n.0, n.1];
        json!({"came": two(self.came), "went": two(self.went), "changed": two(self.changed), "unnamed": [self.unnamed.0, self.unnamed.1]})
    }
}

impl Changes {
    /// All that is different below a folder. `folder`: its number among the rows, where it has any.
    fn below(&self, folder: Option<u32>, key: &str) -> Tally {
        let mut out = folder.map_or_else(Tally::default, |f| tally(&self.rows, self.rows.files_below(f)));
        for u in self.unnamed.iter().filter(|u| u.key.starts_with(key)) {
            match (u.before, u.after) {
                (Some(b), Some(a)) => out.unnamed = (out.unnamed.0 + a.0 as i64 - b.0 as i64, out.unnamed.1 + a.1 as i64 - b.1 as i64),
                (Some(b), None) => out.went = (out.went.0 + b.0, out.went.1 + b.1),
                (None, Some(a)) => out.came = (out.came.0 + a.0, out.came.1 + a.1),
                (None, None) => {}
            }
        }
        out
    }
}

/// What came, went, and changed between two snapshots of a drive, by what is directly in a folder.
pub async fn differences(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (id, path, from, to) = (q.needed("drive"), q.text_or("path", ""), q.whole("from", 0) as u32, q.whole("to", 0) as u32);
    q.checked()?;
    let work = move || {
        let l = needed(&app, &id)?;
        let old = looked_back(&app, &l, from)?;
        let new = if to == 0 { None } else { Some(looked_back(&app, &l, to)?) };
        let (then, now) = ((&old.list, old.held.as_slice()), new.as_ref().map_or((&l.list, [].as_slice()), |n| (&n.list, n.held.as_slice())));
        let known = held(&l.between).as_ref().filter(|b| b.0 == (from, to)).map(|b| b.1.clone());
        let changes = known.unwrap_or_else(|| {
            let new = Arc::new(changes(then, now, l.fold()));
            *held(&l.between) = Some(((from, to), new.clone()));
            new
        });
        let (all, way) = (&changes.rows, way_of(&path));
        let key = key_of(way.iter().copied(), l.fold());
        let at = all.find(way.iter().copied(), l.fold());
        // Folders that are there, or have a difference below them
        let (there_then, there_now) = (then.0.find(way.iter().copied(), l.fold()), now.0.find(way.iter().copied(), l.fold()));
        let named = |list: &'_ List, folder: Option<u32>| -> BTreeMap<String, (String, u32)> {
            let all = folder.into_iter().flat_map(|f| list.subfolders(f));
            all.map(|f| (key_of([list.folder_name(f)], l.fold()), (list.folder_name(f).to_owned(), f))).collect()
        };
        let (was, is, mut rows) = (named(then.0, there_then), named(now.0, there_now), named(all, at));
        let is_different = |k: &String| was.contains_key(k) != is.contains_key(k);
        let mut names: BTreeMap<String, String> = was.iter().chain(&is).filter(|(k, _)| is_different(k)).chain(&rows).map(|(k, v)| (k.clone(), v.0.clone())).collect();
        for u in changes.unnamed.iter().chain(&changes.unknown).filter(|u| u.key.len() > key.len() && u.key.starts_with(&key)) {
            let name = &u.way[way.len()];
            names.entry(key_of([name.as_str()], l.fold())).or_insert_with(|| name.clone());
        }
        let mut items = vec![];
        for (k, name) in names {
            let own = format!("{key}{k}");
            let sum = changes.below(rows.remove(&k).map(|r| r.1), &own);
            let (was, is) = (was.contains_key(&k), is.contains_key(&k));
            let is_unknown = changes.unknown.iter().any(|u| u.key == own);
            if sum != Tally::default() || was != is || is_unknown {
                let names_kept = !changes.unnamed.iter().any(|u| u.key == own);
                items.push(json!({"name": name, "is_dir": true, "sum": sum.json(), "was": was, "is": is, "names_kept": names_kept, "is_unknown": is_unknown}));
            }
        }
        let here = at.map_or(0..0, |at| all.files_in(at));
        let mut file = here.start;
        while file < here.end {
            let end = (file..here.end).find(|f| all.name[*f] != all.name[file]).unwrap_or(here.end);
            let of = |is_new: bool| (file..end).find(|f| all.attributes.get(*f) & FOLDER_ROW == 0 && (all.until.get(*f) == STILL) == is_new);
            let about = |f: Option<usize>| f.map(|f| json!({"bytes": all.size.get(f), "changed": all.changed.get(f)}));
            let (before, after) = (of(false), of(true));
            if before.is_some() || after.is_some() {
                items.push(json!({
                    "name": all.names.get(all.name[file]), "is_dir": false, "sum": tally(all, file..end).json(), "before": about(before), "after": about(after),
                    "was": before.is_some(), "is": after.is_some(), "names_kept": true,
                }));
            }
            file = end;
        }
        let count = items.len();
        items.truncate(MOST);
        Ok::<_, Refusal>(json!({
            "drive": id, "path": path, "from": from, "to": to, "items": items, "count": count, "sum": changes.below(at, &key).json(), "was": there_then.is_some(), "is": there_now.is_some(),
        }))
    };
    sent(apart(work).await??)
}

/// What some rows of differences come to.
fn tally(all: &List, rows: Range<usize>) -> Tally {
    let mut out = Tally::default();
    let mut at = rows.start;
    while at < rows.end {
        let folder_end = all.folders.first[all.folder_of(at) as usize + 1] as usize;
        let end = (at..rows.end.min(folder_end)).find(|f| all.name[*f] != all.name[at]).unwrap_or(rows.end.min(folder_end));
        let of = |is_new: bool| {
            (at..end)
                .filter(|f| all.attributes.get(*f) & FOLDER_ROW == 0 && (all.until.get(*f) == STILL) == is_new)
                .map(|f| all.size.get(f))
                .fold((0, 0), |a, s| (a.0 + 1, a.1 + s))
        };
        let (old, new): ((u64, u64), (u64, u64)) = (of(false), of(true));
        let to = match (old.0, new.0) {
            (0, _) => &mut out.came,
            (_, 0) => &mut out.went,
            _ => &mut out.changed,
        };
        (to.0, to.1) = (to.0 + old.0.max(new.0), to.1 + if new.0 > 0 { new.1 } else { old.1 });
        at = end;
    }
    out
}
