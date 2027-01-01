//! What snapshots hold, also those the index doesn't know yet: every backup since its last run is one. Their folders
//! that are new are read from kopia, each once, and the last ones stay in memory. Everything below that didn't change
//! comes from the index.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use kopialens_index::Error;
use kopialens_index::browse::{Listed, What, listing, time_of};
use kopialens_index::column::NONE;
use kopialens_index::gather;
use kopialens_index::history::{IdTexts, SubEntries, Summaries};
use kopialens_index::holding::{Finder, Held};
use kopialens_index::index::Index;
use kopialens_index::text::lower;
use serde::Deserialize;

use crate::App;
use crate::listing::Snapshot;
use crate::refusal::Refusal;
use crate::web::last_words;

/// Folder objects read with one start of kopia.
const PER_CALL: usize = 200;
/// Objects kopia can't read that are stepped over before the rest is given up.
const MOST_SKIPS: usize = 20;
/// Bytes of kopia's text that stay in memory.
const ROOM: usize = 32 << 20;

/// A folder object: its number in the index, or kopia's id of one the index doesn't have.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Folder {
    Known(u32),
    New(String),
    Unread,
}

#[derive(Clone, Debug)]
pub enum Thing {
    Folder {
        at: Folder,
        files: u64,
    },
    /// `object`: its number, if the index knows this content.
    File {
        object: Option<u32>,
        is_link: bool,
    },
}

/// What stands at a path in one snapshot.
#[derive(Clone, Debug)]
pub enum At {
    Nothing,
    There(Entry),
    /// A folder on the way can't be read, for this reason, so nobody knows.
    Unknown(String),
}

/// Something in a folder of a snapshot.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    /// Nanoseconds since 1970.
    pub time: Option<i64>,
    pub thing: Thing,
    /// kopia's id, where it had to be read anyway.
    id: Option<String>,
}

impl Entry {
    pub fn is_folder(&self) -> bool {
        matches!(self.thing, Thing::Folder { .. })
    }

    pub fn files(&self) -> u64 {
        if let Thing::Folder { files, .. } = &self.thing { *files } else { 0 }
    }

    /// Stands for its object: equal for equal ones. `true`: a folder.
    pub fn object(self) -> (bool, Folder) {
        match self.thing {
            Thing::Folder { at, .. } => (true, at),
            Thing::File { object: Some(n), .. } => (false, Folder::Known(n)),
            Thing::File { object: None, .. } => (false, Folder::New(self.id.unwrap_or_default())),
        }
    }
}

// ---- kopia's lists

#[derive(Deserialize)]
struct Sum {
    #[serde(default)]
    size: i64,
    #[serde(default)]
    files: i64,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    name: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    size: u64,
    mtime: Option<String>,
    #[serde(default)]
    obj: String,
    summ: Option<Sum>,
}

struct Kept {
    repo: String,
    id: String,
    bytes: usize,
    entries: Arc<Vec<Raw>>,
}

/// Folders kopia was asked for, the last used at the end.
#[derive(Default)]
pub struct Fresh(Mutex<VecDeque<Kept>>);

impl Fresh {
    fn get(&self, repo: &str, id: &str) -> Option<Arc<Vec<Raw>>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = all.iter().position(|k| k.id == id && k.repo == repo)?;
        let kept = all.remove(at)?;
        let out = kept.entries.clone();
        all.push_back(kept);
        Some(out)
    }

    fn put(&self, repo: &str, id: &str, bytes: usize, entries: Arc<Vec<Raw>>) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.push_back(Kept { repo: repo.to_owned(), id: id.to_owned(), bytes, entries });
        while all.len() > 1 && all.iter().map(|k| k.bytes).sum::<usize>() > ROOM {
            all.pop_front();
        }
    }

    pub fn clear(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = VecDeque::new();
    }
}

/// What is in a folder object, or why kopia couldn't say. Never an empty folder instead.
type Known = Result<Arc<Vec<Raw>>, String>;

fn parsed(text: &str) -> Known {
    #[derive(Deserialize)]
    struct List {
        entries: Option<Vec<Raw>>,
    }
    let list: List = serde_json::from_str(text).map_err(|e| format!("kopia's list of a folder can't be read: {e}"))?;
    Ok(Arc::new(list.entries.unwrap_or_default()))
}

/// Reads folder objects the index doesn't have, each in its place.
fn read(app: &App, repo: &str, ids: &[String], stop: &AtomicBool) -> Result<Vec<Known>, Refusal> {
    let mut found: HashMap<&str, Known> = HashMap::new();
    let (mut missing, mut looked_up): (Vec<&str>, HashSet<&str>) = (vec![], HashSet::new());
    for id in ids.iter().map(String::as_str) {
        if !looked_up.insert(id) {
            continue;
        }
        match app.indexes.fresh.get(repo, id) {
            Some(entries) => drop(found.insert(id, Ok(entries))),
            None => missing.push(id),
        }
    }
    if !missing.is_empty() {
        let go_on = || if stop.load(Ordering::Relaxed) { Err(Refusal::Index(Error::Cancelled)) } else { Ok(()) };
        let record = app.repo(repo)?;
        let is_through_server = app.kopia.connection(&record).is_through_server;
        let why = |err: &str| format!("kopia couldn't read a folder of this snapshot: {}", last_words(err));
        let mut keep = |id, text: &str| {
            let entries = parsed(text);
            if let Ok(entries) = &entries {
                app.indexes.fresh.put(repo, id, text.len(), entries.clone());
            }
            found.insert(id, entries);
        };
        // Only `show` puts a split object together, or works through a server
        let (alone, together): (Vec<&str>, Vec<&str>) = missing.into_iter().partition(|id| is_through_server || id.starts_with('I'));
        let mut unread: Vec<(&str, String)> = vec![];
        for id in alone {
            go_on()?;
            let reply = app.kopia.read(&record, &["show", id])?;
            if reply.rc == 0 { keep(id, &reply.out) } else { unread.push((id, why(&reply.err))) }
        }
        let mut is_there = None;
        for some in together.chunks(PER_CALL) {
            let (mut open, mut skips, mut silent) = (some, 0, 0);
            while !open.is_empty() {
                go_on()?;
                let reply = app.kopia.read(&record, &[&["content", "show"], open].concat())?;
                // The answer holds no ids: a line's place says whose it is. kopia stops at the first it can't read.
                let lines: Vec<&str> = reply.out.lines().filter(|l| !l.trim().is_empty()).take(open.len()).collect();
                open.iter().zip(&lines).for_each(|(id, line)| keep(id, line));
                let Some((bad, rest)) = open[lines.len()..].split_first() else { break };
                unread.push((bad, why(&reply.err)));
                skips += 1;
                silent = if lines.is_empty() { silent + 1 } else { 0 };
                // Answers in a row without any line: the repository is away, or damaged folders lie side by side
                let mut is_away = || !*is_there.get_or_insert_with(|| app.kopia.read(&record, &["repository", "status", "--json"]).is_ok_and(|r| r.rc == 0));
                if skips > MOST_SKIPS || silent > 1 && is_away() {
                    unread.extend(rest.iter().map(|id| (*id, why(&reply.err))));
                    break;
                }
                open = rest;
            }
        }
        if let Some((id, why)) = unread.first() {
            tracing::warn!("repository {repo}: {} folder(s) since the last index can't be read, the first is {id}: {why}", unread.len());
        }
        found.extend(unread.into_iter().map(|(id, why)| (id, Err(why))));
    }
    ids.iter().map(|id| found.get(id.as_str()).cloned().ok_or(Refusal::Index(Error::NotHeld))).collect()
}

// ---- both together

pub struct Reader<'a> {
    pub app: &'a App,
    repo: &'a str,
    index: &'a Index,
    finder: Finder<'a>,
    contents: IdTexts<'a>,
    folders: IdTexts<'a>,
    summaries: Summaries,
    entries: SubEntries,
    /// Of folder objects and files that came up already, since most snapshots hold the same ones.
    known_ids: HashMap<(bool, u32), String>,
    known_sums: HashMap<u32, (u64, u64)>,
    known_times: HashMap<u32, i64>,
    /// The folders that were prepared last.
    ready: HashMap<String, Known>,
    /// Nobody waits for the answer any more.
    stop: &'a AtomicBool,
}

/// How many of these folders to prepare at once: as many as one start of kopia reads.
pub fn portion<'f>(folders: impl Iterator<Item = &'f Folder>) -> usize {
    let mut new = 0;
    let is_in = |f: &&Folder| {
        new += usize::from(matches!(f, Folder::New(_)));
        new <= PER_CALL
    };
    folders.take_while(is_in).count()
}

impl<'a> Reader<'a> {
    pub fn new(app: &'a App, repo: &'a str, index: &'a Index, stop: &'a AtomicBool) -> Result<Self, Refusal> {
        Ok(Reader {
            app,
            repo,
            index,
            stop,
            ready: HashMap::new(),
            finder: Finder::new(index)?,
            contents: IdTexts::contents(index)?,
            folders: IdTexts::folders(index)?,
            summaries: Summaries::new(index)?,
            entries: SubEntries::new(index)?,
            known_ids: HashMap::new(),
            known_sums: HashMap::new(),
            known_times: HashMap::new(),
        })
    }

    /// The folder object with one of kopia's ids.
    pub fn at(&mut self, id: &str) -> Result<Folder, Refusal> {
        Ok(self.placed([id.to_owned()])?.remove(0))
    }

    pub fn index(&self) -> &'a Index {
        self.index
    }

    /// Folder objects by kopia's ids: numbers where the index has them.
    fn placed(&mut self, ids: impl IntoIterator<Item = String>) -> Result<Vec<Folder>, Refusal> {
        let ids: Vec<String> = ids.into_iter().collect();
        let numbers = numbers(&mut self.folders, self.index.history()?.len(), &ids)?;
        Ok(ids.into_iter().map(|id| numbers.get(&id).map_or_else(|| if id.is_empty() { Folder::Unread } else { Folder::New(id.clone()) }, |n| Folder::Known(*n))).collect())
    }

    /// The folders some listed snapshots of a source begin with.
    pub fn roots(&mut self, source: &str, snapshots: &[&Snapshot]) -> Result<Vec<Folder>, Refusal> {
        let index = self.index;
        let numbers: HashMap<&str, u32> = index
            .find_source(source)
            .map(|s| index.snapshots.of(s).map(|i| (index.snapshots.id[i].as_str(), index.snapshots.root[i])).filter(|r| r.1 != NONE).collect())
            .unwrap_or_default();
        let new: Vec<String> = snapshots.iter().filter(|s| !numbers.contains_key(s.id.as_str())).map(|s| s.root.clone().unwrap_or_default()).collect();
        // A backup that found nothing new begins with a folder the index knows
        let mut placed = if new.is_empty() { vec![] } else { self.placed(new)? }.into_iter();
        Ok(snapshots.iter().map(|s| numbers.get(s.id.as_str()).map_or_else(|| placed.next().unwrap_or(Folder::Unread), |n| Folder::Known(*n))).collect())
    }

    fn of_index(&mut self, name: String, held: Held) -> Result<At, Refusal> {
        Ok(At::There(match held {
            Held::Unknown => return Ok(At::Unknown(Error::NotHeld.to_string())),
            Held::Folder { entry, folder } => {
                let time = match self.known_times.get(&entry) {
                    Some(time) => *time,
                    None => {
                        let time = self.entries.of(self.index, entry as usize)?.1;
                        self.known_times.insert(entry, time);
                        time
                    }
                };
                let (size, files) = if folder == NONE { (0, 0) } else { self.sum(folder)? };
                let at = if folder == NONE { Folder::Unread } else { Folder::Known(folder) };
                Entry { name, size, time: time_of(time), thing: Thing::Folder { at, files }, id: None }
            }
            Held::File { object, is_link, time } => {
                Entry { name, size: self.index.contents.size.get(object as usize), time: time_of(time), thing: Thing::File { object: Some(object), is_link }, id: None }
            }
        }))
    }

    fn sum(&mut self, folder: u32) -> Result<(u64, u64), Refusal> {
        if let Some(sum) = self.known_sums.get(&folder) {
            return Ok(*sum);
        }
        let s = self.summaries.of(folder)?;
        let sum = (s.size.max(0) as u64, s.files.max(0) as u64);
        self.known_sums.insert(folder, sum);
        Ok(sum)
    }

    /// Reads the folders of these the index doesn't have, all with one question, so that each costs nothing more. They
    /// stay at hand until the next ones are prepared.
    pub fn prepare<'f>(&mut self, folders: impl Iterator<Item = &'f Folder>) -> Result<(), Refusal> {
        let new: Vec<String> = folders.filter_map(|f| if let Folder::New(id) = f { Some(id.clone()) } else { None }).collect();
        let lists = if new.is_empty() { vec![] } else { read(self.app, self.repo, &new, self.stop)? };
        self.ready = new.into_iter().zip(lists).collect();
        Ok(())
    }

    /// What is in a folder.
    pub fn entries(&mut self, at: &Folder) -> Result<Vec<Entry>, Refusal> {
        self.listed(at)?.map_err(Refusal::failed)
    }

    /// The same, or why nobody can say what is in it.
    pub fn listed(&mut self, at: &Folder) -> Result<Result<Vec<Entry>, String>, Refusal> {
        match at {
            Folder::Known(folder) => {
                let mut out = vec![];
                for Listed { name, time, what, .. } in listing(self.index, *folder)? {
                    let (size, thing) = match what {
                        What::Folder { folder: NONE, .. } => (0, Thing::Folder { at: Folder::Unread, files: 0 }),
                        What::Folder { folder, summary } => (summary.size.max(0) as u64, Thing::Folder { at: Folder::Known(folder), files: summary.files.max(0) as u64 }),
                        What::File { object, is_link } => (self.index.contents.size.get(object as usize), Thing::File { object: Some(object), is_link }),
                    };
                    out.push(Entry { name: self.index.names.get(name).to_owned(), size, time: time_of(time), thing, id: None });
                }
                Ok(Ok(out))
            }
            Folder::New(id) => {
                let known = match self.ready.get(id) {
                    Some(known) => known.clone(),
                    None => read(self.app, self.repo, std::slice::from_ref(id), self.stop)?.remove(0),
                };
                match known {
                    Ok(raw) => self.of_kopia(raw.iter()).map(Ok),
                    Err(why) => Ok(Err(why)),
                }
            }
            Folder::Unread => Ok(Err(Error::NotHeld.to_string())),
        }
    }

    fn of_kopia<'r>(&mut self, raw: impl Iterator<Item = &'r Raw>) -> Result<Vec<Entry>, Refusal> {
        let (folders, files): (Vec<&Raw>, Vec<&Raw>) = raw.partition(|r| r.kind == "d");
        let placed = self.placed(folders.iter().map(|r| r.obj.clone()))?;
        let ids: Vec<String> = files.iter().map(|r| r.obj.clone()).collect();
        let objects = numbers(&mut self.contents, self.index.contents.size.len(), &ids)?;
        let time = |r: &Raw| r.mtime.as_deref().and_then(gather::time);
        let mut out = vec![];
        for (r, at) in folders.into_iter().zip(placed) {
            let (size, files) = r.summ.as_ref().map_or((0, 0), |s| (s.size.max(0) as u64, s.files.max(0) as u64));
            out.push(Entry { name: r.name.clone(), size, time: time(r), thing: Thing::Folder { at, files }, id: Some(r.obj.clone()) });
        }
        out.extend(files.into_iter().map(|r| {
            let thing = Thing::File { object: objects.get(&r.obj).copied(), is_link: r.kind == "s" };
            Entry { name: r.name.clone(), size: r.size, time: time(r), thing, id: Some(r.obj.clone()) }
        }));
        Ok(out)
    }

    /// The same path below several folders. A name that differs only in case is taken when no exact one is there and the
    /// source doesn't tell case apart.
    pub fn find(&mut self, roots: &[Folder], names: &[&str], any_case: bool) -> Result<Vec<At>, Refusal> {
        let mut out: Vec<At> = vec![At::Nothing; roots.len()];
        let mut open: Vec<(usize, Folder)> = roots.iter().cloned().enumerate().collect();
        for depth in 0..names.len() {
            for (i, _) in open.iter().filter(|(_, at)| *at == Folder::Unread) {
                out[*i] = At::Unknown(Error::NotHeld.to_string());
            }
            // From a folder the index has, the rest of the way is in it too
            let known: Vec<(usize, u32)> = open.iter().filter_map(|(i, at)| if let Folder::Known(n) = at { Some((*i, *n)) } else { None }).collect();
            if !known.is_empty() {
                let numbers: Vec<u32> = known.iter().map(|k| k.1).collect();
                let found = self.finder.find(&numbers, &names[depth..], any_case)?;
                for ((i, _), held) in known.into_iter().zip(found) {
                    if let Some(held) = held {
                        out[i] = self.of_index(names[names.len() - 1].to_owned(), held)?;
                    }
                }
            }
            let new: Vec<(usize, String)> = open.drain(..).filter_map(|(i, at)| if let Folder::New(id) = at { Some((i, id)) } else { None }).collect();
            if new.is_empty() {
                break;
            }
            let ids: Vec<String> = new.iter().map(|n| n.1.clone()).collect();
            let lists = read(self.app, self.repo, &ids, self.stop)?;
            let folded = lower(names[depth]);
            let (mut places, mut next) = (vec![], vec![]);
            for ((i, _), list) in new.into_iter().zip(&lists) {
                let list = match list {
                    Ok(list) => list,
                    Err(why) => {
                        out[i] = At::Unknown(why.clone());
                        continue;
                    }
                };
                let exact = list.iter().find(|r| r.name == names[depth]);
                let Some(found) = exact.or_else(|| list.iter().find(|r| any_case && lower(&r.name) == folded)) else { continue };
                if depth + 1 == names.len() {
                    out[i] = self.of_kopia(std::iter::once(found))?.pop().map_or(At::Nothing, At::There);
                } else if found.kind == "d" {
                    places.push(i);
                    next.push(found.obj.clone());
                }
            }
            open = places.into_iter().zip(self.placed(next)?).collect();
        }
        Ok(out)
    }

    /// kopia's id of an entry's object.
    pub fn id(&mut self, entry: &Entry) -> Result<String, Refusal> {
        if let Some(id) = &entry.id {
            return Ok(id.clone());
        }
        let key = match &entry.thing {
            Thing::Folder { at: Folder::Known(n), .. } => (true, *n),
            Thing::File { object: Some(n), .. } => (false, *n),
            _ => return Ok(String::new()),
        };
        if let Some(id) = self.known_ids.get(&key) {
            return Ok(id.clone());
        }
        let id = if key.0 { self.folders.get(key.1)? } else { self.contents.get(key.1)? };
        self.known_ids.insert(key, id.clone());
        Ok(id)
    }
}

fn numbers(ids: &mut IdTexts, count: usize, wanted: &[String]) -> Result<HashMap<String, u32>, Refusal> {
    let wanted: HashSet<String> = wanted.iter().filter(|id| !id.is_empty()).cloned().collect();
    if wanted.is_empty() {
        return Ok(HashMap::new());
    }
    ids.numbers(count, &wanted)?.into_iter().map(|n| Ok((ids.get(n)?, n))).collect()
}

/// kopia's ids of the folder at one path below several roots, as kopia lists them now. `None`: it isn't there.
pub fn folders_at(app: &App, repo: &str, roots: &[String], names: &[&str], any_case: bool) -> Result<Vec<Option<String>>, Refusal> {
    let mut at: Vec<Option<String>> = roots.iter().cloned().map(Some).collect();
    for name in names {
        let ids: Vec<String> = at.iter().flatten().cloned().collect();
        let mut lists = read(app, repo, &ids, &AtomicBool::new(false))?.into_iter();
        let folded = lower(name);
        for place in at.iter_mut().filter(|p| p.is_some()) {
            let list = lists.next().unwrap_or_else(|| Err(Error::NotHeld.to_string())).map_err(Refusal::failed)?;
            let folders = || list.iter().filter(|r| r.kind == "d");
            *place = folders().find(|r| r.name == *name).or_else(|| folders().find(|r| any_case && lower(&r.name) == folded)).map(|r| r.obj.clone());
        }
    }
    Ok(at)
}

/// How large the file at a path below a folder object is, as kopia lists it now. `None`: no file is there.
pub fn size_of_file(app: &App, repo: &str, root: &str, path: &[&str], any_case: bool) -> Result<Option<u64>, Refusal> {
    let Some((name, folders)) = path.split_last() else { return Ok(None) };
    let Some(Some(folder)) = folders_at(app, repo, &[root.to_owned()], folders, any_case)?.pop() else { return Ok(None) };
    let list = read(app, repo, &[folder], &AtomicBool::new(false))?.remove(0).map_err(Refusal::failed)?;
    let folded = lower(name);
    let files = || list.iter().filter(|r| r.kind != "d");
    Ok(files().find(|r| r.name == *name).or_else(|| files().find(|r| any_case && lower(&r.name) == folded)).map(|r| r.size))
}

/// A snapshot's own folder as an entry. Only kopia's list of snapshots says how much is in it.
pub fn own_folder(at: Folder, snapshot: &Snapshot) -> Entry {
    Entry { name: String::new(), size: snapshot.root_size, time: None, thing: Thing::Folder { at, files: snapshot.files }, id: snapshot.root.clone() }
}

/// The snapshot in the index that counts for a listed one.
#[derive(Clone, Copy)]
pub struct Stand {
    pub at: usize,
    /// It is the listed one. Otherwise that one came since the last run, or couldn't be read, and this is the newest
    /// before it: what the listed one brought in isn't counted, so a figure can be too small but never promises too much.
    pub is_itself: bool,
}

/// Which snapshots in the index count for a source's listed ones. A new pin or description gives a snapshot another id,
/// but its time and its folder stay.
pub fn standing(index: &Index, source: &str, listed: &[Snapshot]) -> Result<Vec<Option<Stand>>, Refusal> {
    let Some(source) = index.find_source(source) else { return Ok(vec![None; listed.len()]) };
    let known: Vec<usize> = index.snapshots.of(source).filter(|i| index.snapshots.root[*i] != NONE).collect();
    let by_id: HashMap<&str, usize> = known.iter().map(|i| (index.snapshots.id[*i].as_str(), *i)).collect();
    let mut folders = None;
    let mut out = vec![];
    for s in listed {
        let mut itself = by_id.get(s.id.as_str()).copied();
        if itself.is_none() {
            let texts = match &mut folders {
                Some(texts) => texts,
                none => none.insert(IdTexts::folders(index)?),
            };
            for i in known.iter().filter(|i| Some(index.snapshots.start[**i]) == s.started) {
                if s.root.as_ref() == Some(&texts.get(index.snapshots.root[*i])?) {
                    itself = Some(*i);
                    break;
                }
            }
        }
        out.push(itself.map(|at| Stand { at, is_itself: true }).or_else(|| {
            let before = known.iter().filter(|i| s.started.is_none_or(|t| index.snapshots.start[**i] <= t));
            before.max_by_key(|i| index.snapshots.start[**i]).map(|at| Stand { at: *at, is_itself: false })
        }));
    }
    Ok(out)
}
