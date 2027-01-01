//! Getting a whole drive back, or a folder of one: which snapshot each file is taken from, the restores that bring it all to
//! another place one after the other, what has to be ordered from Backblaze, and the check at the end.
//!
//! A plan is kept on disk with how far it is, since it can take days. Everything is restored without touching a file that is
//! there already, so a plan that was interrupted simply goes on, and what is newer has to come first.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::http::StatusCode;
use kopialens_disk::compare::{State, copies};
use kopialens_disk::list::List;
use kopialens_index::holding::names_below;
use kopialens_index::index::Index;
use kopialens_state::permissions::Mode;
use kopialens_state::random;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::drive_lists::{self, Comparison, Loaded, Which};
use crate::drive_questions::{BACKED_UP, way, with_sizes};
use crate::help::apart;
use crate::jobs::{self, Job, Kind, Order, Step};
use crate::licence::{Feature, allows};
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, backblaze, drives, engine, kopia, not_restored, restoring, sent, silence, starting};

type Sum = (u64, u64);

/// Up to so many files are restored one by one rather than with the folder around them.
const FEW: usize = 20;
/// A folder larger than this is restored folder by folder, so that the small ones are back soon.
const LARGE: u64 = 20_000_000_000;
const MOST_PARTS: usize = 200;
/// Files of older snapshots that no folder brings along. More would keep kopia starting for days.
const MOST_SINGLE: usize = 2000;
/// Folders and files that are named for an order from Backblaze.
const MOST_ORDERED: usize = 500;
/// What a folder may bring that nobody asked for, such as files that were deleted since: so much at least, or half of what is
/// needed.
const SPARE: Sum = (1000, 1_000_000_000);
/// Files of one folder that are restored one by one, so that the rest of it stays away.
const MOST_OWN: usize = 200;
/// Files in one answer, the biggest first.
const SHOWN: usize = 5000;
/// Finished plans that are remembered.
const KEPT: usize = 10;
/// How often a restore that fails is tried before the others go on without it, and how long the plan waits in between.
const TRIES: u32 = 2;
const BREATH: Duration = Duration::from_secs(2);
/// So many failing one after the other mean that something else is wrong than one folder.
const MOST_IN_A_ROW: u32 = 10;
const NO_STORAGE: &str = "The repository's storage can't be reached, so restoring stopped.";
const NO_TARGET: &str = "The destination can't be reached, so restoring stopped.";

fn refused(text: impl Into<String>) -> Refusal {
    Refusal::Said(StatusCode::CONFLICT, text.into())
}

// ---- what comes from where

/// One restore: a file or folder of a snapshot, and where it goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Piece {
    repo: String,
    /// The snapshot and the way inside of it, as kopia is told.
    from: String,
    /// The source of the snapshot and when that began. Its id changes once it is pinned or a file is taken out of it.
    #[serde(default)]
    source: String,
    #[serde(default)]
    began: i64,
    /// What the restore writes in all, also files that are gone from the drive since.
    #[serde(default)]
    brings: Sum,
    /// The way below the target, with `/` between the names.
    to: String,
    /// What it is needed for. It can bring more, such as files that were deleted since.
    files: u64,
    bytes: u64,
    /// When the snapshot was taken, in seconds since 1970.
    at: i64,
    /// Something only an older snapshot has.
    is_old: bool,
}

/// The copy of a file that is taken: the repository, the source, the snapshot, and the row that names it there.
#[derive(Clone, Copy)]
struct Copy {
    side: u32,
    source: u32,
    snapshot: u32,
    row: u32,
    is_newest: bool,
}

struct Plan {
    pieces: Vec<Piece>,
    /// Files kopia has only as they were before their last change.
    outdated: Sum,
    /// What only older snapshots have.
    older: Sum,
    /// Those of them that would have to be restored one by one, and are too many.
    left: Sum,
}

fn add(a: Sum, b: Sum) -> Sum {
    (a.0 + b.0, a.1 + b.1)
}

/// The best copy of each file from `first` on: the file as it was last, from a newest snapshot if one has it like that. Where
/// none has it like that, the latest.
fn best_copies(list: &List, sides: &drive_lists::Sides, files: std::ops::Range<usize>) -> Vec<Option<Copy>> {
    // As it was last, from a newest snapshot, and when
    type Worth = (bool, bool, i64);
    let mut best: Vec<Option<(Copy, Worth)>> = vec![None; files.len()];
    let mut number = 0;
    for all in sides.each(|_, side| copies(list, side)) {
        let index = &sides.all[number].index;
        // The snapshot a row was last seen in, by its time
        let mut by_time: HashMap<(usize, i64), u32> = HashMap::new();
        for s in 0..index.sources.len() {
            index.snapshots.of(s).for_each(|i| {
                by_time.insert((s, index.snapshots.start[i]), i as u32);
            });
        }
        for (file, row) in all {
            let (file, r) = (file as usize, row as usize);
            if !files.contains(&file) {
                continue;
            }
            let source = index.rows.source.get(r);
            let is_newest = index.rows.latest[r] != 0;
            let snapshot = if is_newest { index.snapshots.of(source as usize).next().map(|i| i as u32) } else { by_time.get(&(source as usize, index.last_seen(r))).copied() };
            let Some(snapshot) = snapshot else { continue };
            let at = index.snapshots.start[snapshot as usize];
            let is_current = index.size(r) == list.size.get(file) && list.changed.get(file) <= at.div_euclid(1_000_000);
            let worth = (is_current, is_current && is_newest, at);
            let slot = &mut best[file - files.start];
            if slot.as_ref().is_none_or(|(_, w)| worth > *w) {
                *slot = Some((Copy { side: number as u32, source, snapshot, row, is_newest }, worth));
            }
        }
        number += 1;
    }
    best.into_iter().map(|b| b.map(|(c, _)| c)).collect()
}

/// Names a place in a snapshot from a row that lies somewhere below it.
struct Places<'a> {
    list: &'a List,
    sides: &'a drive_lists::Sides,
    /// The folder of the list everything is restored below.
    scope: u32,
}

impl Places<'_> {
    fn index(&self, copy: Copy) -> &Index {
        &self.sides.all[copy.side as usize].index
    }

    fn depth(&self, folder: u32) -> usize {
        self.list.way(folder).len()
    }

    fn below_target(&self, folder: u32) -> Vec<String> {
        self.list.way(folder).into_iter().skip(self.depth(self.scope)).map(str::to_owned).collect()
    }

    /// `None`: the folder lies above what is backed up.
    fn inside(&self, copy: Copy, file: usize, folder: u32) -> Option<Vec<String>> {
        let index = self.index(copy);
        let mut path = index.folder_of(copy.row as usize);
        for _ in 0..self.depth(self.list.folder_of(file)).checked_sub(self.depth(folder))? {
            path = *index.paths.parent.get(path as usize)?;
        }
        if path as usize >= index.paths.parent.len() {
            return None;
        }
        let path = index.folder_path(path);
        let names = names_below(&index.sources[copy.source as usize], &path)?;
        Some(names.into_iter().map(str::to_owned).collect())
    }

    fn piece(&self, copy: Copy, inside: &[String], to: &[String], sum: Sum) -> Piece {
        let index = self.index(copy);
        let from: Vec<&str> = std::iter::once(index.snapshots.id[copy.snapshot as usize].as_str()).chain(inside.iter().map(String::as_str)).collect();
        Piece {
            repo: self.sides.all[copy.side as usize].repo.id.clone(),
            from: from.join("/"),
            source: index.sources[copy.source as usize].key.clone(),
            began: index.snapshots.start[copy.snapshot as usize],
            brings: sum,
            to: to.join("/"),
            files: sum.0,
            bytes: sum.1,
            at: index.snapshots.start[copy.snapshot as usize].div_euclid(1_000_000),
            is_old: !copy.is_newest,
        }
    }

    fn folder(&self, copy: Copy, file: usize, folder: u32, sum: Sum) -> Option<Piece> {
        let mut out = self.piece(copy, &self.inside(copy, file, folder)?, &self.below_target(folder), sum);
        let index = self.index(copy);
        let mut path = index.folder_of(copy.row as usize);
        for _ in 0..self.depth(self.list.folder_of(file)) - self.depth(folder) {
            path = index.paths.parent[path as usize];
        }
        let at = index.snapshots.start[copy.snapshot as usize];
        let is_in = |r: &usize| {
            index.rows.source.get(*r) == copy.source && if copy.is_newest { index.rows.latest[*r] != 0 } else { index.first_seen(*r) <= at && index.last_seen(*r) >= at }
        };
        out.brings = index.files_under(path).filter(is_in).fold((0, 0), |a, r| add(a, (1, index.size(r))));
        Some(out)
    }

    fn file(&self, copy: Copy, file: usize) -> Option<Piece> {
        let folder = self.list.folder_of(file);
        let (mut inside, mut to) = (self.inside(copy, file, folder)?, self.below_target(folder));
        let index = self.index(copy);
        inside.push(index.names.get(index.rows.name[copy.row as usize]).to_owned());
        to.push(self.list.names.get(self.list.name[file]).to_owned());
        Some(self.piece(copy, &inside, &to, (1, self.list.size.get(file))))
    }

    /// The deepest folder that holds all of these files, and lies in what is backed up.
    fn around(&self, copy: Copy, files: &[usize]) -> u32 {
        let (first, last) = (files[0], files[files.len() - 1]);
        let mut folder = self.list.folder_of(first);
        while !self.list.files_below(folder).contains(&last) && folder > self.scope {
            folder = self.list.folders.parent[folder as usize];
        }
        // Files are numbered from the top down, so the first and the last one are enough. A source can begin below the scope
        while self.inside(copy, first, folder).is_none() && folder != self.list.folder_of(first) {
            folder = self.list.subfolders(folder).find(|f| self.list.files_below(*f).contains(&first)).unwrap_or_else(|| self.list.folder_of(first));
        }
        folder
    }

    /// Whether a restore brings much more than what it is for.
    fn is_wasteful(piece: &Piece) -> bool {
        piece.brings.0 > piece.files + SPARE.0.max(piece.files / 2) || piece.brings.1 > piece.bytes + SPARE.1.max(piece.bytes / 2)
    }

    fn sum(&self, files: &[usize]) -> Sum {
        files.iter().fold((0, 0), |a, f| add(a, (1, self.list.size.get(*f))))
    }

    /// Files that the newest snapshot of one source is to bring.
    fn take_newest(&self, best: &[Option<Copy>], first: usize, files: &[usize], out: &mut Vec<Piece>) {
        let copy_of = |f: usize| best[f - first];
        let Some(copy) = copy_of(files[0]) else { return };
        let around = self.around(copy, files);
        // Where the source has much more than these, another backup brings the rest already
        if files.len() <= FEW && files.len() * 2 < self.list.files_below(around).len() {
            out.extend(files.iter().filter_map(|f| self.file(copy_of(*f)?, *f)));
            return;
        }
        let sum = self.sum(files);
        let parts: Vec<(u32, &[usize])> = self
            .list
            .subfolders(around)
            .filter_map(|sub| {
                let below = self.list.files_below(sub);
                let some = &files[files.partition_point(|f| *f < below.start)..files.partition_point(|f| *f < below.end)];
                (!some.is_empty()).then_some((sub, some))
            })
            .collect();
        let own: Vec<usize> = files.iter().copied().filter(|f| self.list.folder_of(*f) == around).collect();
        let whole = self.folder(copy, files[0], around, sum);
        let is_split = whole.as_ref().is_some_and(Self::is_wasteful) && own.len() <= MOST_OWN;
        if !is_split && (sum.1 < LARGE || parts.len() < 2 || parts.len() > MOST_PARTS) {
            out.extend(whole);
            return;
        }
        for (sub, some) in &parts {
            match copy_of(some[0]).and_then(|c| self.folder(c, some[0], *sub, self.sum(some))) {
                Some(p) if Self::is_wasteful(&p) => self.take_newest(best, first, some, out),
                other => out.extend(other),
            }
        }
        if is_split {
            out.extend(own.iter().filter_map(|f| self.file(copy_of(*f)?, *f)));
            return;
        }
        if own.len() > FEW {
            out.extend(self.folder(copy, own[0], around, self.sum(&own)));
        } else {
            out.extend(own.iter().filter_map(|f| self.file(copy_of(*f)?, *f)));
        }
    }

    /// Files that only older snapshots hold. A folder of which no newest snapshot has anything comes back whole.
    fn take_older(&self, best: &[Option<Copy>], first: usize, files: &[usize], out: &mut Vec<Piece>) -> Sum {
        // How many files before each one come from a newest snapshot
        let mut newest_before = Vec::with_capacity(best.len() + 1);
        newest_before.push(0u32);
        for copy in best {
            newest_before.push(newest_before[newest_before.len() - 1] + u32::from(copy.is_some_and(|c| c.is_newest)));
        }
        let is_apart = |folder: u32| {
            let below = self.list.files_below(folder);
            folder != self.scope && newest_before[below.end - first] == newest_before[below.start - first]
        };
        let mut groups: BTreeMap<(u32, u32, u32, u32), Vec<usize>> = BTreeMap::new();
        let mut single: Vec<usize> = vec![];
        let mut known: HashMap<(u32, u32, u32), Option<u32>> = HashMap::new();
        for f in files {
            let Some(copy) = best[*f - first] else { continue };
            let own = self.list.folder_of(*f);
            let top = *known.entry((own, copy.side, copy.source)).or_insert_with(|| {
                let (mut at, mut top) = (own, None);
                while is_apart(at) && self.inside(copy, *f, at).is_some() {
                    top = Some(at);
                    at = self.list.folders.parent[at as usize];
                }
                top
            });
            match top {
                Some(top) => groups.entry((top, copy.side, copy.source, copy.snapshot)).or_default().push(*f),
                None => single.push(*f),
            }
        }
        // The snapshot with most of a folder brings the folder, and others only what is worth a restore of its own
        let mut most: HashMap<(u32, u32, u32), usize> = HashMap::new();
        for ((top, side, source, _), some) in &groups {
            let n = most.entry((*top, *side, *source)).or_default();
            *n = (*n).max(some.len());
        }
        for ((top, side, source, _), some) in groups {
            let Some(copy) = best[some[0] - first] else { continue };
            if some.len() > FEW || some.len() == most[&(top, side, source)] {
                match self.folder(copy, some[0], top, self.sum(&some)) {
                    Some(p) if Self::is_wasteful(&p) => self.take_newest(best, first, &some, out),
                    other => out.extend(other),
                }
            } else {
                single.extend(some);
            }
        }
        single.sort_unstable_by_key(|f| std::cmp::Reverse(self.list.size.get(*f)));
        let rest = single.split_off(single.len().min(MOST_SINGLE));
        out.extend(single.iter().filter_map(|f| self.file(best[*f - first]?, *f)));
        self.sum(&rest)
    }
}

/// Whether one restore writes into the folder of another.
fn is_inside(way: &str, folder: &str) -> bool {
    folder.is_empty() || way == folder || way.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// Small ones first, so that somebody can work again soon. But where one lies in another, the newer goes first, whichever that is,
/// since a file that is there stays. Pieces of one repository stand together as far as that allows.
fn in_order(mut pieces: Vec<Piece>) -> Vec<Piece> {
    pieces.sort_by(|a, b| (a.is_old, a.bytes, &a.to, b.at).cmp(&(b.is_old, b.bytes, &b.to, a.at)));
    let mut waits_for: Vec<HashSet<usize>> = vec![HashSet::new(); pieces.len()];
    let folders: HashSet<&str> = pieces.iter().map(|p| p.to.as_str()).collect();
    let mut by_folder: HashMap<&str, Vec<usize>> = HashMap::new();
    pieces.iter().enumerate().for_each(|(i, p)| by_folder.entry(p.to.as_str()).or_default().push(i));
    for (i, p) in pieces.iter().enumerate() {
        let mut above = Some(p.to.as_str());
        while let Some(folder) = above {
            if folders.contains(folder) {
                for outer in &by_folder[folder] {
                    let o = &pieces[*outer];
                    if *outer == i || !is_inside(&p.to, &o.to) {
                        continue;
                    }
                    // Of the same moment, the one that lies deeper goes first
                    let goes_first = (p.at, !p.is_old, folder != p.to, std::cmp::Reverse(i)) > (o.at, !o.is_old, false, std::cmp::Reverse(*outer));
                    let (first, second) = if goes_first { (i, *outer) } else { (*outer, i) };
                    waits_for[second].insert(first);
                }
            }
            above = if folder.is_empty() { None } else { Some(folder.rsplit_once('/').map_or("", |(a, _)| a)) };
        }
    }
    let mut left: Vec<usize> = (0..pieces.len()).collect();
    let (mut order, mut done, mut repo) = (vec![], HashSet::new(), String::new());
    while !left.is_empty() {
        let is_ready = |i: &usize| waits_for[*i].is_subset(&done);
        let next = left.iter().position(|i| pieces[*i].repo == repo && is_ready(i)).or_else(|| left.iter().position(is_ready)).unwrap_or(0);
        let i = left.remove(next);
        repo.clone_from(&pieces[i].repo);
        done.insert(i);
        order.push(i);
    }
    let mut taken: Vec<Option<Piece>> = pieces.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| taken[i].take()).collect()
}

/// A part of a drive as it was, beside every snapshot of every repository.
struct Scene {
    l: Arc<Loaded>,
    which: Which,
    compared: Arc<Comparison>,
    scope: u32,
    /// What Backblaze has of each file. Empty: it isn't used on that computer.
    theirs: Vec<u8>,
}

impl Scene {
    fn of(app: &App, drive: &str, path: &str, snapshot: u32) -> Result<Scene, Refusal> {
        let l = drive_lists::get(app, drive)?.ok_or_else(|| Refusal::missing("This drive has no list."))?;
        let (which, compared) = drive_lists::against_all(app, &l, snapshot)?;
        let list = which.list(&l);
        let scope = list.find(way(path), l.fold()).ok_or_else(|| Refusal::missing("This folder wasn't there then."))?;
        let files = if l.computer.is_none() { backblaze::files_here(app) } else { None };
        let theirs = files.map(|files| with_sizes(list, &l.top, &files)).unwrap_or_default();
        Ok(Scene { which, compared, scope, theirs, l })
    }

    fn list(&self) -> &List {
        self.which.list(&self.l)
    }

    fn files(&self) -> std::ops::Range<usize> {
        self.list().files_below(self.scope)
    }

    fn is_held(&self, file: usize) -> bool {
        matches!(self.compared.state(file), State::BackedUp | State::Changed)
    }

    /// Backblaze has it, and no snapshot has it as it was last.
    fn is_ordered(&self, file: usize) -> bool {
        let has = |what: u8| self.theirs.get(file) == Some(&what);
        match self.compared.state(file) {
            State::BackedUp => false,
            // The size it had last, which kopia's older one hasn't got for certain
            State::Changed => has(BACKED_UP),
            _ => has(BACKED_UP) || has(crate::drive_questions::OTHER_SIZE),
        }
    }

    fn is_gone(&self, file: usize) -> bool {
        !self.is_held(file) && !self.is_ordered(file) && self.compared.state(file) != State::Repository
    }

    fn sum(&self, fits: impl Fn(usize) -> bool + Sync) -> Sum {
        let list = self.list();
        self.files().into_par_iter().filter(|f| fits(*f)).map(|f| (1, list.size.get(f))).reduce(|| (0, 0), add)
    }

    fn plan(&self, app: &App) -> Result<Plan, Refusal> {
        let (list, files) = (self.list(), self.files());
        let sides = drive_lists::sides_without(app, &self.l)?;
        let best = best_copies(list, &sides, files.clone());
        let places = Places { list, sides: &sides, scope: self.scope };
        let mut newest: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
        let mut older = vec![];
        for (i, copy) in best.iter().enumerate() {
            match copy {
                Some(c) if c.is_newest => newest.entry((c.side, c.source)).or_default().push(files.start + i),
                Some(_) => older.push(files.start + i),
                None => {}
            }
        }
        let mut pieces = vec![];
        newest.values().for_each(|some| places.take_newest(&best, files.start, some, &mut pieces));
        let left = places.take_older(&best, files.start, &older, &mut pieces);
        Ok(Plan { pieces: in_order(pieces), outdated: self.sum(|f| self.compared.state(f) == State::Changed), older: places.sum(&older), left })
    }

    /// The folders and files to tick on Backblaze's website: a folder is named as soon as nearly all it has there is needed.
    fn to_order(&self) -> (Vec<Value>, usize) {
        let list = self.list();
        if self.theirs.is_empty() {
            return (vec![], 0);
        }
        let of = |folder: u32| {
            let files = list.files_below(folder);
            let there = files.clone().filter(|f| self.theirs[*f] == BACKED_UP).fold((0, 0), |a, f| add(a, (1, list.size.get(f))));
            (files.filter(|f| self.is_ordered(*f)).fold((0, 0), |a, f| add(a, (1, list.size.get(f)))), there)
        };
        let mut out = vec![];
        let mut open = vec![self.scope];
        while let Some(folder) = open.pop() {
            let (wanted, there): (Sum, Sum) = of(folder);
            if wanted.0 == 0 {
                continue;
            }
            if folder != 0 && wanted.0 * 10 >= there.0 * 9 && wanted.1 * 10 >= there.1 * 9 {
                out.push((wanted, json!({"path": self.l.path_in(list, folder), "is_dir": true, "files": wanted.0, "bytes": wanted.1})));
                continue;
            }
            open.extend(list.subfolders(folder));
            let own = list.files_in(folder).filter(|f| self.is_ordered(*f));
            out.extend(own.map(|f| ((1, list.size.get(f)), json!({"path": self.path_of(f), "is_dir": false, "files": 1, "bytes": list.size.get(f)}))));
        }
        out.sort_by_key(|(sum, _)| std::cmp::Reverse(sum.1));
        let count = out.len();
        (out.into_iter().take(MOST_ORDERED).map(|o| o.1).collect(), count)
    }

    fn path_of(&self, file: usize) -> String {
        let (list, separator) = (self.list(), self.l.manifest.separator);
        format!("{}{separator}{}", self.l.path_in(list, list.folder_of(file)).trim_end_matches(separator), list.names.get(list.name[file]))
    }

    fn sums(&self) -> Value {
        json!({
            "all": self.sum(|_| true), "kopia": self.sum(|f| self.is_held(f)), "backblaze": self.sum(|f| self.is_ordered(f) && !self.is_held(f)), "nowhere": self.sum(|f| self.is_gone(f)),
            // Kopia has them as well, but as they were before
            "newer": self.sum(|f| self.is_ordered(f) && self.is_held(f)),
        })
    }
}

// ---- looking at it

fn asked_scene(asked: &Asked) -> Result<(String, String, u32, String), Refusal> {
    let mut q = asked.query();
    let out = (q.needed("drive"), q.text_or("path", ""), q.whole("snapshot", 0) as u32, q.text_or("what", "nowhere"));
    q.checked()?;
    Ok(out)
}

/// What all restores write together. One inside another brings little that the outer one doesn't.
fn brought(pieces: &[Piece]) -> Sum {
    let folders: HashMap<&str, usize> = pieces.iter().enumerate().map(|(i, p)| (p.to.as_str(), i)).collect();
    let is_inner = |p: &Piece| {
        let mut above = p.to.rsplit_once('/').map_or("", |(a, _)| a);
        while !above.is_empty() && !folders.contains_key(above) {
            above = above.rsplit_once('/').map_or("", |(a, _)| a);
        }
        !p.to.is_empty() && folders.contains_key(above)
    };
    pieces.iter().filter(|p| !is_inner(p)).fold((0, 0), |a, p| add(a, p.brings))
}

/// By repository, in the order they are first needed: what comes from it, in how many restores, and how old that is.
fn by_repo(pieces: &[Piece]) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for p in pieces {
        let at = out.iter().position(|o| o["repo"] == p.repo.as_str()).unwrap_or_else(|| {
            out.push(json!({"repo": p.repo, "files": 0, "bytes": 0, "restores": 0, "newest": p.at}));
            out.len() - 1
        });
        let one = &mut out[at];
        let more = |v: &Value, n: u64| json!(v.as_u64().unwrap_or(0) + n);
        (one["files"], one["bytes"], one["restores"]) = (more(&one["files"], p.files), more(&one["bytes"], p.bytes), more(&one["restores"], 1));
        one["newest"] = json!(one["newest"].as_i64().unwrap_or(0).max(p.at));
    }
    out
}

/// The plan as it would be now, without keeping it.
pub async fn preview(app: Shared, asked: Asked) -> Answer {
    let (drive, path, snapshot, _) = asked_scene(&asked)?;
    let work = move || {
        let scene = Scene::of(&app, &drive, &path, snapshot)?;
        let plan = scene.plan(&app)?;
        let (order, count) = scene.to_order();
        Ok::<_, Refusal>(json!({
            "sums": scene.sums(), "repos": by_repo(&plan.pieces), "outdated": plan.outdated, "older": plan.older, "left": plan.left, "order": order, "order_count": count, "without": scene.compared.without,
            "brings": brought(&plan.pieces),
        }))
    };
    sent(apart(work).await??)
}

/// The files that nothing brings back, or that are only with Backblaze, the biggest first.
pub async fn files(app: Shared, asked: Asked) -> Answer {
    let (drive, path, snapshot, what) = asked_scene(&asked)?;
    if !["nowhere", "backblaze"].contains(&what.as_str()) {
        return Err(Refusal::bad("what is one of nowhere, backblaze"));
    }
    let work = move || {
        let scene = Scene::of(&app, &drive, &path, snapshot)?;
        let list = scene.list();
        let fits = |f: usize| if what == "nowhere" { scene.is_gone(f) } else { scene.is_ordered(f) };
        let mut all: Vec<usize> = scene.files().into_par_iter().filter(|f| fits(*f)).collect();
        let sum = all.iter().fold((0, 0), |a, f| add(a, (1, list.size.get(*f))));
        all.sort_unstable_by_key(|f| (std::cmp::Reverse(list.size.get(*f)), *f));
        all.truncate(SHOWN);
        let shown: Vec<Value> = all.into_iter().map(|f| json!({"path": scene.path_of(f), "bytes": list.size.get(f), "changed": list.changed.get(f)})).collect();
        Ok::<_, Refusal>(json!({"files": shown, "count": sum.0, "bytes": sum.1}))
    };
    sent(apart(work).await??)
}

// ---- plans that are kept

/// A restore that didn't bring everything. The others went on without it, and it can be tried again.
#[derive(Clone, Serialize, Deserialize)]
struct Aside {
    piece: Piece,
    /// Files and folders that didn't come. `None`: nothing of it did.
    missing: Option<u64>,
    /// What kopia said, for one of which nothing came.
    said: String,
    job: Option<String>,
    /// Its snapshot was deleted since the plan was made.
    is_gone: bool,
}

/// What somebody follows from the first restore to the last check.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    id: String,
    drive: String,
    /// The top of the drive, and the folder of it that is wanted, with `/` between the names.
    top: String,
    way: String,
    /// The drive's list it goes by, and when that was made.
    snapshot: u32,
    at: i64,
    made: f64,
    target: String,
    /// One folder, to see that it works.
    is_trial: bool,
    sums: Value,
    outdated: Sum,
    older: Sum,
    left: Sum,
    order: Vec<Value>,
    order_count: usize,
    pieces: Vec<Piece>,
    /// Pieces that are restored, from the first on.
    done: usize,
    /// "running", "stopped", "failed", or "done".
    state: String,
    error: Option<String>,
    job: Option<String>,
    /// How many pieces the job has. 0 once they are counted in `done`.
    job_pieces: usize,
    /// What a plan from before `aside` counted.
    #[serde(default)]
    not_restored: u64,
    #[serde(default)]
    aside: Vec<Aside>,
    /// How often the next restore has failed, and how many were put aside since one went through.
    #[serde(default)]
    tries: u32,
    #[serde(default)]
    in_a_row: u32,
    /// Somebody wants it to go on while its job is still ending.
    #[serde(default)]
    is_wanted: bool,
    /// What all restores write, also what was deleted from the drive since.
    #[serde(default)]
    brings: Sum,
    /// Somebody says that everything from Backblaze has arrived.
    has_arrived: bool,
    check: Option<u64>,
    /// What the last check found, and when.
    checked: Option<Value>,
    finished: Option<f64>,
    actor: String,
}

impl Kept {
    /// Everything from the first restore on. What is there already is passed over.
    fn begin_again(&mut self) {
        let aside = std::mem::take(&mut self.aside).into_iter().map(|a| a.piece);
        self.pieces = in_order(std::mem::take(&mut self.pieces).into_iter().chain(aside).collect());
        (self.done, self.job_pieces, self.not_restored, self.tries, self.in_a_row, self.checked) = (0, 0, 0, 0, 0, None);
    }

    /// Only what didn't come.
    fn try_aside(&mut self) {
        let aside = std::mem::take(&mut self.aside).into_iter().map(|a| a.piece).collect();
        self.pieces.extend(in_order(aside));
        (self.not_restored, self.tries, self.in_a_row, self.checked) = (0, 0, 0, None);
    }

    /// Takes in what a job did. Whether the plan goes on, or the reason why not.
    fn take(&mut self, job: &Job, through: usize, is_there: impl FnOnce() -> bool) -> Result<bool, String> {
        let target = self.target.clone();
        let (count, first, state) = (std::mem::take(&mut self.job_pieces), self.done, job.state());
        // The last one that ran didn't come to its end
        let ran = if state == jobs::State::Done { count } else { through.saturating_sub(1).min(count) };
        self.done += ran;
        for (step, missing) in job.lacking().into_iter().rev().filter(|(step, _)| *step < ran) {
            let piece = self.pieces.remove(first + step);
            self.done -= 1;
            let to = target_of(&target, &piece.to);
            let (missing, said) = match job.said_of(&to) {
                // kopia couldn't even look into it, which it counts as one thing
                Some(said) => (None, said),
                None => (Some(lacking(&piece, Path::new(&to)).max(missing as u64).min(piece.files)), String::new()),
            };
            self.aside.push(Aside { piece, missing, said, job: Some(job.id.clone()), is_gone: false });
        }
        if ran > 0 {
            (self.tries, self.in_a_row) = (0, 0);
        }
        match state {
            jobs::State::Done => return Ok(true),
            jobs::State::Stopped => return Ok(std::mem::take(&mut self.is_wanted)),
            _ => {}
        }
        if let Some(why) = job.broke_off() {
            return Err(why.into());
        }
        if !is_there() {
            return Err(NO_STORAGE.into());
        }
        self.tries += 1;
        if self.tries < TRIES || self.done >= self.pieces.len() {
            return Ok(true);
        }
        let said = job.record()["error"].as_str().unwrap_or("The restore failed.").to_owned();
        let piece = self.pieces.remove(self.done);
        self.aside.push(Aside { piece, missing: None, said: said.clone(), job: Some(job.id.clone()), is_gone: false });
        (self.tries, self.in_a_row) = (0, self.in_a_row + 1);
        if self.in_a_row >= MOST_IN_A_ROW && self.done < self.pieces.len() {
            self.in_a_row = 0;
            return Err(said);
        }
        Ok(true)
    }
}

/// How many files of a restore aren't at its target. kopia counts a folder it couldn't read as one.
fn lacking(piece: &Piece, to: &Path) -> u64 {
    fn files_in(folder: &Path) -> u64 {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|e| if e.file_type().is_ok_and(|t| t.is_dir()) { files_in(&e.path()) } else { 1 }).sum()
    }
    piece.brings.0.max(piece.files).saturating_sub(if to.is_dir() { files_in(to) } else { u64::from(to.exists()) })
}

fn kept(app: &App) -> Vec<Kept> {
    serde_json::from_value(app.own.recoveries.read()["plans"].clone()).unwrap_or_default()
}

/// Changes one plan. `None`: there is none of this name.
fn change<T>(app: &App, id: &str, with: impl FnOnce(&mut Kept) -> T) -> Option<T> {
    let mut out = None;
    let saved = app.own.recoveries.change(|file| {
        let mut all: Vec<Kept> = serde_json::from_value(file["plans"].take()).unwrap_or_default();
        out = all.iter_mut().find(|p| p.id == id).map(with);
        file["plans"] = json!(all);
    });
    if let Err(e) = saved {
        tracing::error!("recovery plan {id}: {e}");
    }
    out
}

fn found(app: &App, id: &str) -> Result<Kept, Refusal> {
    kept(app).into_iter().find(|p| p.id == id).ok_or_else(|| Refusal::missing("This plan isn't there any more."))
}

/// Snapshots of a drive's list that a plan still goes by.
pub fn needed(app: &App, drive: &str) -> Vec<u32> {
    kept(app).iter().filter(|p| p.drive == drive && p.finished.is_none()).map(|p| p.snapshot).collect()
}

fn target_of(target: &str, to: &str) -> String {
    let below: PathBuf = to.split('/').filter(|n| !n.is_empty()).collect();
    let whole = Path::new(target).join(below);
    whole.display().to_string().trim_end_matches(MAIN_SEPARATOR).to_owned() + if to.is_empty() && target.ends_with(MAIN_SEPARATOR) { MAIN_SEPARATOR_TEXT } else { "" }
}
const MAIN_SEPARATOR_TEXT: &str = if cfg!(windows) { "\\" } else { "/" };

/// What is there stays. A file that isn't finished when a restore ends early is taken away again, as after every restore.
fn options() -> Value {
    json!({
        "skip_existing": true, "overwrite_files": false, "overwrite_directories": true, "overwrite_symlinks": false, "ignore_errors": true,
        "ignore_permission_errors": true, "restore_owners": true, "restore_permissions": true, "restore_times": true, "parallel": 8,
    })
}

/// Whether a repository can be restored from now, as far as that is known without starting kopia.
fn may_restore(app: &App, id: &str) -> Result<(), Refusal> {
    let repo = app.repo(id)?;
    if app.mode(Some(id)) < Mode::Restores {
        return Err(refused(format!("{} is read-only. Allow restores for it under Settings > Permissions.", engine::called(&repo))));
    }
    let storage = &repo.record["storage"];
    let is_away = storage["type"] == "filesystem" && storage["config"]["path"].as_str().is_some_and(|p| !Path::new(p).exists());
    if is_away && !repo.demo { Err(refused(format!("{} can't be reached. Connect its drive first.", engine::called(&repo)))) } else { Ok(()) }
}

/// Held while a job is started and noted in its plan. A quick one could be over before its plan knows of it.
static STARTING: Mutex<()> = Mutex::new(());

/// Starts the restores that come next, all of one repository, unless some run already.
fn go_on(app: &Shared, id: &str) -> Result<(), Refusal> {
    let plan = found(app, id)?;
    if plan.state != "running" || plan.job.as_ref().and_then(|j| app.jobs.get(j)).is_some_and(|j| j.is_running()) {
        return Ok(());
    }
    let rest = &plan.pieces[plan.done.min(plan.pieces.len())..];
    let Some(first) = rest.first() else {
        change(app, id, |p| (p.state, p.job) = ("done".into(), None));
        return Ok(());
    };
    may_restore(app, &first.repo)?;
    let repo = app.repo(&first.repo)?;
    if !repo.demo && not_restored::is_gone(Path::new(&plan.target)) {
        return Err(refused(NO_TARGET));
    }
    let some: Vec<&Piece> = rest.iter().take_while(|p| p.repo == first.repo).collect();
    let now = if repo.demo { None } else { Some(app.listings.read(&app.kopia, &repo)?) };
    let id_now = |p: &Piece| -> Option<String> {
        let Some(listing) = now.as_ref().filter(|_| !p.source.is_empty()) else { return Some(p.from.clone()) };
        let id = &listing.get(&p.source)?.iter().find(|s| s.started == Some(p.began))?.id;
        Some(p.from.split_once('/').map_or_else(|| id.clone(), |(_, way)| format!("{id}/{way}")))
    };
    let ids: Vec<Option<String>> = some.iter().map(|p| id_now(p)).collect();
    if ids.iter().any(Option::is_none) {
        // Their snapshots were deleted since. The others go on without them
        change(app, id, |p| {
            for step in (0..ids.len()).rev().filter(|i| ids[*i].is_none()) {
                let piece = p.pieces.remove(p.done + step);
                p.aside.push(Aside { piece, missing: None, said: String::new(), job: None, is_gone: true });
            }
        });
        return go_on(app, id);
    }
    let mut steps = vec![];
    for (p, from) in some.iter().zip(ids.iter().flatten()) {
        let to = target_of(&plan.target, &p.to);
        if let Some(parent) = Path::new(&to).parent().filter(|parent| !repo.demo && !parent.as_os_str().is_empty() && !parent.is_dir()) {
            // Where that fails, so does the restore, and it says why
            let _ = std::fs::create_dir_all(parent);
        }
        steps.push(Step::Kopia(kopia::without_start(&repo, restoring::command(&repo, from, &to, &options())?)));
    }
    let kind = Kind::named("restore").ok_or(Refusal::NotOurs)?;
    let order = Order {
        kind,
        repo,
        steps,
        label: format!("{} to {}", plan.top.trim_end_matches(['\\', '/']), plan.target),
        dry: false,
        also_deletes: false,
        detail: json!({"source_id": some[0].from, "target": plan.target, "items": some.len(), "dry": false, "recovery": id}),
        actor: plan.actor.clone(),
    };
    let count = some.len();
    let _noted = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    // Looking the snapshots up takes a while. Somebody can have stopped the plan since, or started it as well
    let Some(now) = kept(app).into_iter().find(|p| p.id == id) else { return Ok(()) };
    let is_running = now.job.as_ref().and_then(|j| app.jobs.get(j)).is_some_and(|j| j.is_running());
    if now.state != "running" || is_running || (now.done, now.pieces.len(), &now.target) != (plan.done, plan.pieces.len(), &plan.target) {
        return Ok(());
    }
    let job = app.jobs.start(app, order, after_restores).map_err(refused)?;
    change(app, id, |p| (p.job, p.job_pieces) = (Some(job.id.clone()), count));
    Ok(())
}

/// A job of a plan is over: notes how far it came and starts the next one.
fn after_restores(app: &Shared, job: &Arc<Job>) {
    starting::afterwards(app, job);
    // The plan can't be read or written while KopiaLens is locked
    while app.own.vault.is_shut() {
        std::thread::sleep(BREATH);
    }
    let shown = job.shown(app);
    drop(STARTING.lock().unwrap_or_else(PoisonError::into_inner));
    let Some(plan) = kept(app).into_iter().find(|p| p.job.as_deref() == Some(job.id.as_str())) else { return };
    let through = shown["done"].as_u64().unwrap_or(0) as usize;
    let is_there = job.state() != jobs::State::Failed || job.repo.demo || silence::answers(app, &job.repo);
    let goes_on = change(app, &plan.id, |p| {
        let next = p.take(job, through, || is_there);
        match &next {
            // The plan keeps the job until the next one has begun, or it would look stopped for a moment
            Ok(true) if p.state == "running" => {}
            Ok(true) => p.job = None,
            Ok(false) => (p.state, p.job) = ("stopped".into(), None),
            Err(why) => (p.state, p.error, p.job) = ("failed".into(), Some(why.clone()), None),
        }
        next.is_ok_and(|goes_on| goes_on)
    });
    if goes_on != Some(true) {
        return;
    }
    if job.state() == jobs::State::Failed {
        std::thread::sleep(BREATH);
    }
    if let Err(e) = go_on(app, &plan.id) {
        change(app, &plan.id, |p| (p.state, p.error, p.job) = ("failed".into(), Some(e.sentence()), None));
    }
}

/// How a plan stands now.
fn shown(app: &App, mut p: Kept) -> Value {
    let job = p.job.as_ref().and_then(|id| app.jobs.get(id));
    let status = job.as_ref().map(|j| j.shown(app));
    if p.state == "running" && job.as_ref().is_none_or(|j| j.state() == jobs::State::Interrupted) {
        // KopiaLens was closed in between, or it crashed
        p.state = "stopped".into();
    }
    let mut checking = Value::Null;
    if let Some(check) = p.check {
        match drives::check_result(app, check) {
            Some((is_over, _, result)) if is_over => {
                let checked = json!({"at": kopialens_state::now(), "result": result});
                change(app, &p.id, |kept| (kept.check, kept.checked) = (None, Some(checked.clone())));
                (p.check, p.checked) = (None, Some(checked));
            }
            Some((_, how_far, _)) => checking = how_far,
            None => {
                change(app, &p.id, |kept| kept.check = None);
                p.check = None;
            }
        }
    }
    let through = p.done + status.as_ref().map_or(0, |s| s["done"].as_u64().unwrap_or(0) as usize).min(p.job_pieces);
    let sum = |some: &[Piece]| some.iter().fold((0, 0), |a, x| add(a, (x.files, x.bytes)));
    let now = p.pieces.get(through).filter(|_| job.is_some());
    let lacks = |a: &Aside| a.missing.unwrap_or(a.piece.files);
    let partly = p.aside.iter().filter(|a| a.missing.is_some()).fold((0, 0), |s, a| add(s, (a.piece.files.saturating_sub(lacks(a)), a.piece.bytes)));
    let mut out = json!(p);
    if let Some(out) = out.as_object_mut() {
        out.retain(|name, _| !["tries", "in_a_row", "is_wanted", "job_pieces"].contains(&name.as_str()));
    }
    out["checking"] = checking;
    out["pieces"] = json!(p.pieces.len());
    out["done"] = json!(through);
    out["repos"] = json!(by_repo(&p.pieces));
    out["restored"] = json!(add(sum(&p.pieces[..through.min(p.pieces.len())]), partly));
    out["to_restore"] = json!(p.aside.iter().fold(sum(&p.pieces), |s, a| add(s, (a.piece.files, a.piece.bytes))));
    out["now"] = now.map_or(Value::Null, |x| json!({"to": target_of(&p.target, &x.to), "files": x.files, "bytes": x.bytes, "repo": x.repo}));
    let running = status.filter(|_| p.job_pieces > 0).map_or(0, |s| s["not_restored"]["count"].as_u64().unwrap_or(0));
    out["not_restored"] = json!(p.not_restored + p.aside.iter().map(lacks).sum::<u64>() + running);
    let aside = p.aside.iter().map(|a| {
        let why = if a.is_gone {
            "gone"
        } else if a.missing.is_some() {
            "partly"
        } else {
            not_restored::why(&a.said)
        };
        json!({"to": target_of(&p.target, &a.piece.to), "repo": a.piece.repo, "files": a.piece.files, "missing": lacks(a), "why": why, "said": a.said, "job": a.job})
    });
    out["aside"] = aside.collect();
    out["is_here"] = json!(drives::is_here(app, &p.drive));
    out
}

pub async fn all(app: Shared, asked: Asked) -> Answer {
    asked.query().checked()?;
    let work = move || {
        let mut all: Vec<Value> = kept(&app).into_iter().map(|p| shown(&app, p)).collect();
        all.sort_by(|a, b| b["made"].as_f64().unwrap_or(0.0).total_cmp(&a["made"].as_f64().unwrap_or(0.0)));
        json!({"plans": all})
    };
    sent(apart(work).await?)
}

/// The place everything goes to can't be what it comes from, or a folder that would hold itself.
fn checked_target(target: &str, origin: &str) -> Result<String, Refusal> {
    let target = target.trim();
    // "K:" alone means the folder that is open there
    let whole = if cfg!(windows) && target.len() == 2 && target.ends_with(':') { format!("{target}\\") } else { target.to_owned() };
    let target = whole.as_str();
    if target.is_empty() || !Path::new(target).is_absolute() {
        return Err(Refusal::bad("Choose a drive or folder to restore to."));
    }
    if !origin.is_empty() && drives::way_below(target, origin).is_some() {
        return Err(Refusal::bad(format!("Choose another place than {origin}: this is where the files come from.")));
    }
    let root: PathBuf = Path::new(target).components().take_while(|c| matches!(c, std::path::Component::Prefix(_) | std::path::Component::RootDir)).collect();
    if !root.exists() {
        return Err(Refusal::bad(format!("{} isn't there.", root.display())));
    }
    Ok(target.to_owned())
}

/// Makes a plan and starts its restores.
pub async fn start(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (drive, path, snapshot) = (b.needed("drive"), b.text_or_empty("path"), b.count("snapshot", 0) as u32);
    let (target, is_trial) = (b.needed("target"), b.yes("trial"));
    b.checked()?;
    if !is_trial && !allows(&app, Feature::Recover, None) {
        return Err(Refusal::NeedsPro(Feature::Recover));
    }
    if is_trial && path.trim_matches('/').is_empty() {
        return Err(Refusal::bad("Choose one folder to try it with."));
    }
    let actor = asked.caller().actor;
    let work = move || {
        // The list a plan goes by has to stay the same, so the newest one gets its number
        let manifest = drives::manifest(&app, &drive).ok_or_else(|| Refusal::missing("This drive has no list."))?;
        let newest = || manifest.snapshots.iter().rev().find(|s| !s.is_doubted).or(manifest.snapshots.last()).map(|s| s.number);
        let number = if snapshot == 0 { newest().ok_or_else(|| Refusal::bad("This drive hasn't been scanned yet."))? } else { snapshot };
        let at = manifest.snapshots.iter().find(|s| s.number == number).map_or(0, |s| s.at);
        let scene = Scene::of(&app, &drive, &path, number)?;
        let origin = scene.l.path_in(scene.list(), scene.scope);
        // A drive that is gone can come back under its letter, and then that is the place
        let is_gone = !drives::is_here(&app, &drive);
        let target = if is_gone && !is_trial { checked_target(&target, "")? } else { checked_target(&target, &origin)? };
        let plan = scene.plan(&app)?;
        if plan.pieces.is_empty() {
            return Err(Refusal::bad("No snapshot has anything of this."));
        }
        plan.pieces.iter().map(|p| p.repo.as_str()).collect::<HashSet<_>>().into_iter().try_for_each(|repo| may_restore(&app, repo))?;
        let (order, order_count) = scene.to_order();
        let new = Kept {
            id: random::hex(6),
            drive,
            top: scene.l.top.clone(),
            way: way(&path).collect::<Vec<_>>().join("/"),
            snapshot: number,
            at,
            made: kopialens_state::now(),
            target,
            is_trial,
            sums: scene.sums(),
            outdated: plan.outdated,
            older: plan.older,
            left: plan.left,
            order,
            order_count,
            brings: brought(&plan.pieces),
            pieces: plan.pieces,
            aside: vec![],
            tries: 0,
            in_a_row: 0,
            is_wanted: false,
            done: 0,
            state: "running".into(),
            error: None,
            job: None,
            job_pieces: 0,
            not_restored: 0,
            has_arrived: false,
            check: None,
            checked: None,
            finished: None,
            actor,
        };
        let id = new.id.clone();
        let saved = app.own.recoveries.change(|file| {
            let mut all: Vec<Kept> = serde_json::from_value(file["plans"].take()).unwrap_or_default();
            all.push(new);
            let over = all.iter().filter(|p| p.finished.is_some()).count().saturating_sub(KEPT);
            let old: Vec<String> = all.iter().filter(|p| p.finished.is_some()).take(over).map(|p| p.id.clone()).collect();
            all.retain(|p| !old.contains(&p.id));
            *file = json!({"plans": all});
        });
        saved.map_err(refused)?;
        if let Err(e) = go_on(&app, &id) {
            forget(&app, &id)?;
            return Err(e);
        }
        Ok(shown(&app, found(&app, &id)?))
    };
    sent(apart(work).await??)
}

fn forget(app: &App, id: &str) -> Result<(), Refusal> {
    let saved = app.own.recoveries.change(|file| {
        let mut all: Vec<Kept> = serde_json::from_value(file["plans"].take()).unwrap_or_default();
        all.retain(|p| p.id != id);
        *file = json!({"plans": all});
    });
    saved.map_err(refused)
}

/// One step of a plan that somebody takes.
pub async fn act(app: Shared, asked: Asked) -> Answer {
    let id = asked.part("plan");
    let mut b = asked.body()?;
    let (what, target) = (b.needed("do"), b.text_or_empty("target"));
    b.checked()?;
    let work = move || {
        // Not between a restore's start and the plan's note of it
        let _noted = ["stop", "finish", "forget"].contains(&what.as_str()).then(|| STARTING.lock().unwrap_or_else(PoisonError::into_inner));
        let plan = found(&app, &id)?;
        let job = plan.job.as_ref().and_then(|j| app.jobs.get(j)).filter(|j| j.is_running());
        let not_now = || refused("Stop the restore first.");
        match what.as_str() {
            "restore" | "again" => {
                if !plan.is_trial && !allows(&app, Feature::Recover, None) {
                    return Err(Refusal::NeedsPro(Feature::Recover));
                }
                if what == "again" && job.is_some() {
                    return Err(not_now());
                }
                let is_ending = change(&app, &id, |p| {
                    if what == "again" {
                        p.try_aside();
                    }
                    (p.state, p.error) = ("running".into(), None);
                    // What a restore did is noted when it ends, and then the next one starts
                    p.is_wanted = p.job_pieces > 0 && p.job.as_ref().and_then(|j| app.jobs.get(j)).is_some_and(|j| j.is_near());
                    p.is_wanted
                });
                if is_ending == Some(true) {
                    return Ok(shown(&app, found(&app, &id)?));
                }
                if let Err(e) = go_on(&app, &id) {
                    change(&app, &id, |p| (p.state, p.error) = ("failed".into(), Some(e.sentence())));
                    return Err(e);
                }
            }
            "stop" => {
                change(&app, &id, |p| (p.state, p.is_wanted) = ("stopped".into(), false));
                job.map(|j| app.jobs.stop(&j.id));
            }
            "target" => {
                if job.is_some() {
                    return Err(not_now());
                }
                let target = checked_target(&target, "")?;
                // The same drive under another letter has what was restored. Another place begins anew, also one with folders of these names
                let through = &plan.pieces[..plan.done.min(plan.pieces.len())];
                let has_begun = !through.is_empty() || !plan.aside.is_empty();
                let is_there = !through.is_empty() && through.iter().all(|x| lacking(x, Path::new(&target_of(&target, &x.to))) == 0);
                let _noted = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
                let now = found(&app, &id)?;
                if now.done != plan.done || now.job.as_ref().and_then(|j| app.jobs.get(j)).is_some_and(|j| j.is_running()) {
                    return Err(not_now());
                }
                change(&app, &id, |p| {
                    p.target = target;
                    if has_begun && !is_there {
                        p.begin_again();
                        p.state = "stopped".into();
                    }
                });
            }
            "arrived" | "not_arrived" => {
                change(&app, &id, |p| p.has_arrived = what == "arrived");
            }
            "check" => {
                let work = drives::check_folder(&app, &plan.drive, Some(plan.snapshot), &plan.way, &plan.target)?;
                change(&app, &id, |p| p.check = Some(work.id()));
            }
            "finish" => {
                if job.is_some() {
                    return Err(not_now());
                }
                change(&app, &id, |p| p.finished = Some(kopialens_state::now()));
            }
            "forget" => {
                if job.is_some() {
                    return Err(not_now());
                }
                forget(&app, &id)?;
                return Ok(json!({"forgotten": true}));
            }
            _ => return Err(Refusal::bad("do is one of restore, again, stop, target, arrived, not_arrived, check, finish, forget")),
        }
        Ok(shown(&app, found(&app, &id)?))
    };
    sent(apart(work).await??)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(repo: &str, to: &str, bytes: u64, at: i64, is_old: bool) -> Piece {
        Piece { repo: repo.into(), from: format!("{at}/{to}"), source: String::new(), began: 0, brings: (1, bytes), to: to.into(), files: 1, bytes, at, is_old }
    }

    #[test]
    fn a_newer_backup_inside_an_older_one_goes_first() {
        // The folder around it is smaller, and would leave its older files there
        let order = in_order(vec![piece("1", "", 5, 100, false), piece("2", "work", 9, 200, false), piece("1", "music", 7, 100, false), piece("1", "old", 1, 50, true)]);
        let place = |to: &str| order.iter().position(|p| p.to == to);
        assert!(place("work") < place(""));
        assert_eq!(order.len(), 4);
    }

    #[test]
    fn an_older_backup_inside_a_newer_one_waits() {
        let order = in_order(vec![piece("1", "work", 1, 100, false), piece("2", "", 9, 200, false), piece("1", "work/deep", 1, 300, false), piece("1", "work/a.txt", 1, 50, true)]);
        assert_eq!(order.iter().map(|p| p.to.as_str()).collect::<Vec<_>>(), ["work/deep", "", "work", "work/a.txt"]);
    }
}
