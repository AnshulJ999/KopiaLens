//! Goes through folders on several threads: through all of them, or only through those that changed since a list was made.

use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

use ahash::AHashSet;
use kopialens_index::column::NONE;
use kopialens_index::text::Texts;
use rayon::prelude::*;

use crate::groups::{OF_REPOSITORY, is_kopias};
use crate::job::stand_back;
use crate::list::{List, REPOSITORY, UNREADABLE};
use crate::read::{Place, Reader, SEVERAL_NAMES, id_of};
use crate::tree::put_together;

/// How far a walk is, for whoever watches it.
#[derive(Default)]
pub struct Seen {
    pub files: AtomicU64,
    pub folders: AtomicU64,
    pub bytes: AtomicU64,
    pub unreadable: AtomicU64,
    /// Folders the disk itself failed to read.
    pub failed: AtomicU64,
}

pub struct Walk<'a> {
    pub threads: usize,
    /// Folders are read by their numbers, which is about the order they have on the disk, so that a hard disk moves less.
    pub in_order: bool,
    /// Reading stands back behind other programs.
    pub is_calm: bool,
    /// Folders that are never entered or named.
    pub skip: &'a (dyn Fn(&Path) -> bool + Sync),
    /// Kopia repositories whose folders aren't read.
    pub closes: &'a (dyn Fn(&Path) -> bool + Sync),
    pub stop: &'a AtomicBool,
    pub seen: &'a Seen,
    /// Whether changes are told by the number of a folder, so that one that was moved can be known by it. Where they are
    /// told by path, what changed in it on the way could be missed.
    pub knows_moved: bool,
}

/// What a folder of the new list is made of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Content {
    /// What was just read.
    Read,
    /// The files of this folder in the old list; its folders were gone through one by one.
    Files(u32),
    /// Everything below this folder in the old list.
    All(u32),
}

/// A folder in the order it was met.
#[derive(Clone, Copy)]
pub(crate) struct Met {
    pub number: u32,
    pub parent: u32,
    pub id: u64,
    pub changed: i64,
    pub state: u8,
    pub content: Content,
    /// Where its files begin among those of its part, and how many it has.
    pub first: usize,
    pub files: usize,
}

/// What one thread found.
#[derive(Default)]
pub(crate) struct Part {
    pub met: Vec<Met>,
    /// The name of each folder met.
    pub folder_names: Texts,
    pub names: Texts,
    pub size: Vec<u64>,
    pub changed: Vec<i64>,
    pub created: Vec<i64>,
    pub attributes: Vec<u32>,
}

struct Task {
    place: Place,
    number: u32,
    parent: u32,
    name: String,
    changed: i64,
    /// The same folder in the old list.
    old: Option<u32>,
    is_read_anew: bool,
}

/// The old list and what changed since.
struct Before<'a> {
    list: &'a List,
    changed: &'a AHashSet<u64>,
    /// Every folder with its number, sorted. A number can stand for several: some systems show one folder in two places.
    by_id: Vec<(u64, u32)>,
    /// Folders with a changed one in them, or that changed themselves.
    touched: Vec<bool>,
    knows_moved: bool,
}

impl<'a> Before<'a> {
    fn new(list: &'a List, changed: &'a AHashSet<u64>, knows_moved: bool) -> Self {
        let f = &list.folders;
        let mut by_id: Vec<(u64, u32)> = f.id.iter().enumerate().map(|(i, id)| (*id, i as u32)).collect();
        by_id.par_sort_unstable();
        let mut out = Before { list, changed, by_id, touched: vec![], knows_moved };
        let mut touched = vec![false; f.parent.len()];
        for (_, folder) in changed.iter().flat_map(|id| out.with_id(*id)) {
            let mut at = *folder;
            while at != NONE && !touched[at as usize] {
                touched[at as usize] = true;
                at = f.parent[at as usize];
            }
        }
        out.touched = touched;
        out
    }

    fn with_id(&self, id: u64) -> &[(u64, u32)] {
        let from = self.by_id.partition_point(|f| f.0 < id);
        let some = &self.by_id[from..];
        &some[..some.partition_point(|f| f.0 == id)]
    }

    /// The folder of the old list that was met again. Where it was before if it is there still, else wherever its number
    /// was, as it can have been moved. Nothing where that could be several.
    fn same(&self, above: Option<u32>, name: &str, id: u64) -> Option<u32> {
        let found = self.with_id(id);
        let (parent, names) = (&self.list.folders.parent, |f: u32| self.list.folder_name(f) == name);
        let here = found.iter().map(|f| f.1).find(|f| Some(parent[*f as usize]) == above && names(*f));
        here.or(if let ([(_, one)], true) = (found, self.knows_moved) { Some(*one) } else { None }).filter(|_| id != 0)
    }
}

#[derive(Default)]
struct Queue {
    tasks: Vec<Task>,
    /// The same for a walk in order: by the place on the disk, and the folder's number in the list to tell equal ones apart.
    sorted: BTreeMap<(u64, u32), Task>,
    /// The place that was read last.
    at: u64,
    idle: usize,
    is_done: bool,
}

/// About where a folder lies. Windows counts in the upper bits how often the number was used.
fn on_disk(id: u64) -> u64 {
    if cfg!(windows) { id & 0xFFFF_FFFF_FFFF } else { id }
}

impl Queue {
    /// The next folder from where the disk is now, and from the front again after the last one.
    fn next_on_disk(&mut self) -> Option<Task> {
        let next = self.sorted.range((self.at, 0)..).next().or_else(|| self.sorted.iter().next()).map(|t| *t.0)?;
        self.at = next.0;
        self.sorted.remove(&next)
    }
}

struct Shared<'a> {
    walk: &'a Walk<'a>,
    top: &'a Path,
    /// An older list, for what the disk fails to read now.
    known: Option<&'a List>,
    before: Option<Before<'a>>,
    queue: Mutex<Queue>,
    wake: Condvar,
    hungry: AtomicUsize,
    next: AtomicU32,
    failed: Mutex<Option<io::Error>>,
}

/// Reads everything below a folder. `known`: an older list, whose files stay where the disk fails to read a folder.
pub fn whole(top: &Path, id: u64, known: Option<&List>, walk: &Walk) -> io::Result<List> {
    run(top, id, known, None, walk)
}

/// The list as it is now, when something changed in the folders with these numbers and nowhere else.
pub fn refresh(top: &Path, old: &List, changed: &AHashSet<u64>, walk: &Walk) -> io::Result<List> {
    run(top, old.folders.id[0], Some(old), Some(Before::new(old, changed, walk.knows_moved)), walk)
}

/// The names that lead from one folder to another below it.
pub fn way_below<'a>(path: &'a Path, top: &Path) -> Option<Vec<&'a str>> {
    path.strip_prefix(top).ok()?.components().filter(|c| !matches!(c, Component::CurDir)).map(|c| c.as_os_str().to_str()).collect()
}

/// The numbers of folders that are given by their paths, for [`refresh`]. For one that isn't in the list, the nearest above
/// it counts. The second value of a pair says that everything below it counts as well.
pub fn numbers_of<'a>(list: &List, top: &Path, paths: impl IntoIterator<Item = (&'a Path, bool)>) -> AHashSet<u64> {
    let mut out = AHashSet::new();
    for (path, all_below) in paths {
        let Some(way) = way_below(path, top) else { continue };
        let mut at = 0;
        for part in way {
            let Some(name) = list.names.find(part) else { break };
            let Some(next) = list.subfolders(at).find(|f| list.folders.name[*f as usize] == name) else { break };
            at = next;
        }
        let end = if all_below { list.folders.end[at as usize] } else { at + 1 };
        out.extend(&list.folders.id[at as usize..end as usize]);
    }
    // Folders that are never entered have no number
    out.remove(&0);
    out
}

/// The numbers of folders to look at again although nothing was told of them, where the system tells of changes by path: those
/// with files that have several names, and those with files that changed since a time, as one that a program keeps open isn't
/// told of before it is closed.
pub fn silent(list: &List, since: i64) -> AHashSet<u64> {
    /// More folders with such files than this, as in a backup made of hard links, wait for the next look at everything.
    const MOST: usize = 20_000;
    let of = |fits: &(dyn Fn(usize) -> bool + Sync)| -> Vec<u64> {
        let all = 0..list.folders.parent.len() as u32;
        all.into_par_iter().filter(|f| list.files_in(*f).any(fits)).map(|f| list.folders.id[f as usize]).filter(|id| *id != 0).collect()
    };
    let several = of(&|f| list.attributes.get(f) & SEVERAL_NAMES != 0);
    let mut out: AHashSet<u64> = of(&|f| list.changed.get(f) >= since).into_iter().collect();
    if several.len() <= MOST {
        out.extend(several);
    }
    out
}

fn run(top: &Path, id: u64, known: Option<&List>, before: Option<Before>, walk: &Walk) -> io::Result<List> {
    let is_read_anew = before.as_ref().is_none_or(|b| b.changed.contains(&id));
    let first = Task {
        place: Place { path: top.to_path_buf(), id, is_odd: false },
        number: 0,
        parent: NONE,
        name: String::new(),
        changed: before.as_ref().map_or(0, |b| b.list.folders.changed.get(0)),
        old: before.as_ref().map(|_| 0),
        is_read_anew,
    };
    let shared = Shared {
        walk,
        top,
        known,
        before,
        queue: Mutex::new(Queue { tasks: vec![first], ..Default::default() }),
        wake: Condvar::new(),
        hungry: AtomicUsize::new(0),
        next: AtomicU32::new(1),
        failed: Mutex::new(None),
    };
    let parts: Vec<Part> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..walk.threads.max(1)).map(|_| s.spawn(|| shared.work())).collect();
        threads.into_iter().filter_map(|t| t.join().ok()).collect()
    });
    if let Some(e) = shared.failed.lock().unwrap_or_else(PoisonError::into_inner).take() {
        return Err(e);
    }
    if walk.stop.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if parts.len() != walk.threads.max(1) {
        return Err(io::Error::other("a thread that read folders broke off"));
    }
    // A drive that went away on the way looks as if its folders were empty
    if id != 0 && id_of(top)? != id {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the drive went away while it was read"));
    }
    let folders = shared.next.load(Ordering::Relaxed) as usize;
    Ok(put_together(&parts, folders, known))
}

/// Whether the disk failed, rather than a folder being gone or not for everybody.
fn is_failure(e: &io::Error) -> bool {
    !matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound)
}

impl Shared<'_> {
    fn work(&self) -> Part {
        if self.walk.is_calm {
            stand_back();
        }
        let (mut part, mut reader, mut mine) = (Part::default(), Reader::default(), vec![]);
        while let Some(task) = mine.pop().or_else(|| self.wait(&mut mine)) {
            if self.walk.stop.load(Ordering::Relaxed) {
                mine.clear();
                continue;
            }
            self.visit(task, &mut part, &mut reader, &mut mine);
            if self.walk.in_order {
                if !mine.is_empty() {
                    let found = mine.drain(..).map(|t| ((on_disk(t.place.id), t.number), t));
                    self.queue.lock().unwrap_or_else(PoisonError::into_inner).sorted.extend(found);
                    self.wake.notify_all();
                }
                continue;
            }
            if mine.len() > 1 && self.hungry.load(Ordering::Relaxed) > 0 {
                // The ones met first stand highest, so they are the largest shares
                let some = mine.drain(..mine.len().div_ceil(2)).collect::<Vec<_>>();
                self.queue.lock().unwrap_or_else(PoisonError::into_inner).tasks.extend(some);
                self.wake.notify_all();
            }
        }
        part
    }

    fn wait(&self, mine: &mut Vec<Task>) -> Option<Task> {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.idle += 1;
        self.hungry.fetch_add(1, Ordering::Relaxed);
        loop {
            if let Some(task) = queue.next_on_disk() {
                queue.idle -= 1;
                self.hungry.fetch_sub(1, Ordering::Relaxed);
                return Some(task);
            }
            if !queue.tasks.is_empty() {
                let keep = queue.tasks.len() - queue.tasks.len().div_ceil(queue.idle.max(1));
                *mine = queue.tasks.split_off(keep);
                queue.idle -= 1;
                self.hungry.fetch_sub(1, Ordering::Relaxed);
                return mine.pop();
            }
            if queue.idle == self.walk.threads.max(1) || queue.is_done {
                queue.is_done = true;
                self.wake.notify_all();
                return None;
            }
            queue = self.wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Notes a folder that stays as it was with everything in it, or plans a visit.
    #[allow(clippy::too_many_arguments)]
    fn plan(&self, parent: u32, place: Place, name: &str, changed: i64, old: Option<u32>, part: &mut Part, mine: &mut Vec<Task>) {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        if let (Some(before), Some(old)) = (&self.before, old) {
            let changed = changed.max(before.list.folders.changed.get(old as usize));
            if !before.touched[old as usize] {
                part.met.push(Met { number, parent, id: place.id, changed, state: before.list.folders.state[old as usize], content: Content::All(old), first: 0, files: 0 });
                part.folder_names.push(name);
                return;
            }
            let is_read_anew = before.changed.contains(&place.id);
            mine.push(Task { place, number, parent, name: name.to_owned(), changed, old: Some(old), is_read_anew });
            return;
        }
        mine.push(Task { place, number, parent, name: name.to_owned(), changed, old: None, is_read_anew: true });
    }

    fn visit(&self, task: Task, part: &mut Part, reader: &mut Reader, mine: &mut Vec<Task>) {
        let Task { place, number, parent, name, changed, old, is_read_anew } = task;
        let part_number = number;
        if let (false, Some(before), Some(old)) = (is_read_anew, &self.before, old) {
            let list = before.list;
            part.met.push(Met { number, parent, id: place.id, changed, state: list.folders.state[old as usize], content: Content::Files(old), first: 0, files: 0 });
            part.folder_names.push(&name);
            for sub in list.subfolders(old) {
                let name = list.folder_name(sub);
                let is_odd = place.is_odd || name.contains(char::REPLACEMENT_CHARACTER);
                let below = Place { path: place.path.join(name), id: list.folders.id[sub as usize], is_odd };
                self.plan(number, below, name, list.folders.changed.get(sub as usize), Some(sub), part, mine);
            }
            return;
        }
        let (first, mut bytes, mut subs, mut is_repository) = (part.size.len(), 0u64, vec![], false);
        let read = reader.read(&place, |e| {
            if e.is_folder {
                let is_odd = place.is_odd || e.exact.is_some();
                let path = place.path.join(e.exact.as_deref().unwrap_or(e.name.as_ref()));
                if !(self.walk.skip)(&path) {
                    let id = if e.closed == 0 { e.id } else { 0 };
                    subs.push((Place { path, id, is_odd }, e.name.to_owned(), e.changed, e.closed));
                }
                return;
            }
            bytes += e.size;
            is_repository |= e.name == OF_REPOSITORY;
            part.names.push(e.name);
            part.size.push(e.size);
            part.changed.push(e.changed);
            part.created.push(e.created);
            part.attributes.push(e.attributes);
        });
        let seen = self.walk.seen;
        let files = part.size.len() - first;
        seen.folders.fetch_add(1, Ordering::Relaxed);
        seen.files.fetch_add(files as u64, Ordering::Relaxed);
        seen.bytes.fetch_add(bytes, Ordering::Relaxed);
        let (own, state) = match read {
            Ok(own) if is_repository && (self.walk.closes)(&place.path) => {
                // Somebody can keep other folders beside kopia's, such as on a drive whose top is the repository
                subs.retain(|s| !is_kopias(&s.1));
                (own.unwrap_or(changed), REPOSITORY)
            }
            Ok(own) => (own.unwrap_or(changed), 0),
            Err(e) if number == 0 => {
                self.failed.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(e);
                self.walk.stop.store(true, Ordering::Relaxed);
                return;
            }
            Err(e) => {
                seen.unreadable.fetch_add(1, Ordering::Relaxed);
                if is_failure(&e) {
                    seen.failed.fetch_add(1, Ordering::Relaxed);
                    let was = self.known.and_then(|k| k.find(way_below(&place.path, self.top)?, false));
                    if let Some(was) = was {
                        // What was read of it before it failed goes
                        part.names.truncate(first);
                        part.changed.truncate(first);
                        part.created.truncate(first);
                        part.size.truncate(first);
                        part.attributes.truncate(first);
                        part.met.push(Met { number, parent, id: place.id, changed, state: UNREADABLE, content: Content::All(was), first, files: 0 });
                        part.folder_names.push(&name);
                        return;
                    }
                }
                (changed, UNREADABLE)
            }
        };
        part.met.push(Met { number, parent, id: place.id, changed: own, state, content: Content::Read, first, files });
        part.folder_names.push(&name);
        for (place, name, changed, closed) in subs {
            if closed != 0 {
                let number = self.next.fetch_add(1, Ordering::Relaxed);
                part.met.push(Met { number, parent: part_number, id: 0, changed, state: closed, content: Content::Read, first: 0, files: 0 });
                part.folder_names.push(&name);
                continue;
            }
            let known = self.before.as_ref().and_then(|b| b.same(old, &name, place.id));
            self.plan(number, place, &name, changed, known, part, mine);
        }
    }
}
