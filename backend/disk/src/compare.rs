//! Says for every file of a list whether it is backed up, and if not, why.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ahash::AHashMap;
use kopialens_index::column::NONE;
use kopialens_index::ignore::{ByName, Needs, Rule};
use kopialens_index::index::Index;
use kopialens_index::text::Names;
use rayon::prelude::*;

use crate::list::List;

/// The better ones come first: a file counts as the best that any backup can say of it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
#[repr(u8)]
pub enum State {
    /// The newest snapshot holds it as it is.
    BackedUp,
    /// The newest snapshot holds it, but it changed since.
    Changed,
    /// It came after the newest snapshot.
    New,
    /// A backup of its folder would take it, and still it isn't there. That counts also where another backup leaves it out,
    /// such as the one of the whole drive around a folder with a backup of its own.
    Missed,
    /// A rule leaves it out, or a limit of the policy.
    LeftOut,
    /// No backup covers its folder.
    Nowhere,
    /// It is part of a kopia repository, which nobody expects in a backup.
    Repository,
}

pub const STATES: [State; 7] = [State::BackedUp, State::Changed, State::New, State::Missed, State::LeftOut, State::Nowhere, State::Repository];
/// Files and bytes in each state, in the order of [`STATES`].
pub type Sums = [Sum; STATES.len()];
/// A state and the number of a rule in one value, so that the smaller one is the better one; for a missed file, the number of
/// the backed-up folder. While files are compared, the bits between them say how far above a file that folder begins: the
/// closest one counts.
const RULE_BITS: u32 = 24;
const STATE_AT: u32 = 29;
const FARTHEST: u32 = (1 << (STATE_AT - RULE_BITS)) - 1;
const NO_RULE: u32 = (1 << RULE_BITS) - 1;
/// In the place of a rule: what a policy leaves out without one.
const TOO_LARGE: u32 = NO_RULE - 1;
const CACHE: u32 = NO_RULE - 2;
/// The file that marks a cache folder, and the size it has at least.
const CACHE_MARK: (&str, u64) = ("CACHEDIR.TAG", 43);

/// What keeps a file out of every backup.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    Rule(u32),
    Limit(Limit),
    /// Nothing does, and still it isn't there.
    Missed,
    /// No backup covers its folder.
    Nowhere,
}

fn packed(state: State, rule: u32) -> u32 {
    (state as u32) << STATE_AT | rule.min(NO_RULE)
}

/// `depth`: how many folders of the list lie above the backed-up one.
fn from_above(state: State, number: u32, depth: usize) -> u32 {
    packed(state, number) | (FARTHEST - depth.min(FARTHEST as usize) as u32) << RULE_BITS
}

fn left_out(rule: u32, depth: usize) -> u32 {
    from_above(State::LeftOut, rule, depth)
}

/// What a policy leaves out besides its rules.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Limits {
    pub largest: Option<u64>,
    /// Folders with the mark of a cache are left out.
    pub skips_caches: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    TooLarge,
    Cache,
}

/// Rules that hold from a folder on.
pub struct Layer {
    pub folder: u32,
    /// For a layer that begins above the list or at the covered folder itself: the letters of the way from the backed-up
    /// folder to the layer's own.
    pub from: usize,
    /// Places in the list of all rules.
    pub rules: Vec<u32>,
}

/// A backed-up folder and what its backup leaves out.
pub struct Covered {
    pub folder: u32,
    /// The way from the backed-up folder to this one, with `/` before each name, where the backup begins above the list.
    pub way: Vec<char>,
    /// The rule that leaves out all of it already.
    pub out: Option<u32>,
    /// The time of its newest snapshot, in seconds since 1970.
    pub newest: i64,
    /// In the order kopia meets them.
    pub layers: Vec<Layer>,
    /// The covered folder's own first, then those of folders below with a policy that says something else.
    pub limits: Vec<(u32, Limits)>,
}

/// One repository.
pub struct Side<'a> {
    pub index: &'a Index,
    /// The folders of the index that stand for the top of the list.
    pub tops: Vec<u32>,
    /// Which of the index's sources count, by their numbers.
    pub counts: Vec<bool>,
    pub covered: Vec<Covered>,
    /// A file that only an earlier snapshot holds counts as well, as when somebody wants to know what can be restored.
    pub any_snapshot: bool,
}

/// The answer for every file of a list.
pub struct Compared {
    states: Vec<u32>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    pub files: u64,
    pub bytes: u64,
}

impl Compared {
    pub fn state(&self, file: usize) -> State {
        STATES[(self.states[file] >> STATE_AT) as usize]
    }

    /// The rule that leaves it out.
    pub fn rule(&self, file: usize) -> Option<u32> {
        match Self::reason(self.states[file]) {
            Some(Reason::Rule(rule)) if rule != NO_RULE => Some(rule),
            _ => None,
        }
    }

    /// The limit that leaves it out where no rule does.
    pub fn limit(&self, file: usize) -> Option<Limit> {
        match Self::reason(self.states[file]) {
            Some(Reason::Limit(limit)) => Some(limit),
            _ => None,
        }
    }

    /// For a missed file: the closest backed-up folder that should have it, by its place among those of all sides.
    pub fn missed_by(&self, file: usize) -> Option<usize> {
        (self.state(file) == State::Missed).then(|| (self.states[file] & NO_RULE) as usize)
    }

    /// The value of a file without what tells one missed file from another.
    fn plain(&self, file: usize) -> u32 {
        let value = self.states[file];
        if value >> STATE_AT == State::Missed as u32 { packed(State::Missed, NO_RULE) } else { value }
    }

    fn reason(value: u32) -> Option<Reason> {
        match (STATES[(value >> STATE_AT) as usize], value & NO_RULE) {
            (State::LeftOut, TOO_LARGE) => Some(Reason::Limit(Limit::TooLarge)),
            (State::LeftOut, CACHE) => Some(Reason::Limit(Limit::Cache)),
            (State::LeftOut, rule) => Some(Reason::Rule(rule)),
            (State::Missed, _) => Some(Reason::Missed),
            (State::Nowhere, _) => Some(Reason::Nowhere),
            _ => None,
        }
    }

    /// Every reason that keeps some of these files out of the backups, with what it keeps out and one of its files. The one
    /// with the most bytes comes first.
    pub fn reasons(&self, list: &List, files: Range<usize>) -> Vec<(Reason, Sum, usize)> {
        const PART: usize = 1 << 16;
        type Found = AHashMap<u32, (Sum, usize)>;
        let add = |all: &mut Found, value: u32, sum: Sum, file: usize| {
            let (of, _) = all.entry(value).or_insert((Sum::default(), file));
            (of.files, of.bytes) = (of.files + sum.files, of.bytes + sum.bytes);
        };
        let one = |range: Range<usize>| {
            let mut out = Found::default();
            // Files beside each other mostly have the same reason
            let mut at = range.start;
            while at < range.end {
                let value = self.plain(at);
                let end = (at..range.end).find(|i| self.plain(*i) != value).unwrap_or(range.end);
                if Self::reason(value).is_some() {
                    add(&mut out, value, Sum { files: (end - at) as u64, bytes: (at..end).map(|i| list.size.get(i)).sum() }, at);
                }
                at = end;
            }
            out
        };
        let parts = files.len().div_ceil(PART);
        let all = (0..parts).into_par_iter().map(|p| one(files.start + p * PART..files.end.min(files.start + (p + 1) * PART))).reduce(Found::default, |mut a, b| {
            b.into_iter().for_each(|(value, (sum, file))| add(&mut a, value, sum, file));
            a
        });
        let mut out: Vec<_> = all.into_iter().filter_map(|(value, (sum, file))| Some((Self::reason(value)?, sum, file))).collect();
        out.sort_unstable_by_key(|(_, sum, file)| (std::cmp::Reverse((sum.bytes, sum.files)), *file));
        out
    }

    /// Files of a kopia repository. One that a backup holds all the same stays backed up.
    pub fn mark_repository(&mut self, files: Range<usize>) {
        self.states[files].par_iter_mut().filter(|s| **s > packed(State::Changed, NO_RULE)).for_each(|s| *s = packed(State::Repository, NO_RULE));
    }

    pub fn sums(&self, list: &List, files: Range<usize>) -> Sums {
        let one = |range: Range<usize>| {
            let mut out = Sums::default();
            for i in range {
                let sum = &mut out[(self.states[i] >> STATE_AT) as usize];
                sum.files += 1;
                sum.bytes += list.size.get(i);
            }
            out
        };
        const PART: usize = 1 << 16;
        if files.len() <= PART {
            return one(files);
        }
        let parts = files.len().div_ceil(PART);
        (0..parts).into_par_iter().map(|p| one(files.start + p * PART..files.end.min(files.start + (p + 1) * PART))).reduce(Default::default, |mut a, b| {
            a.iter_mut().zip(b).for_each(|(a, b)| {
                a.files += b.files;
                a.bytes += b.bytes;
            });
            a
        })
    }
}

/// `rules`: all rules of all repositories, each text once. `first_seen`: when the list first had a file, since one that was
/// copied from elsewhere can have old dates only. `now`: no file can have changed later than that, whatever its date says.
pub fn compare(list: &List, rules: &[Arc<Rule>], sides: &[Side], first_seen: &(dyn Fn(usize) -> i64 + Sync), now: i64) -> Compared {
    let states: Vec<AtomicU32> = (0..list.files()).into_par_iter().map(|_| AtomicU32::new(packed(State::Nowhere, NO_RULE))).collect();
    // All that is backed up first: the rules are only asked about the rest
    for side in sides {
        Backed::new(list, side, now).mark(&states);
    }
    let by_name = ByName::new(&list.names, rules);
    let covered: Vec<&Covered> = sides.iter().flat_map(|s| &s.covered).collect();
    let mark = list.names.find(CACHE_MARK.0);
    covered.par_iter().with_max_len(1).enumerate().for_each(|(number, covered)| {
        let active = covered.layers.iter().enumerate().filter(|(_, l)| l.folder == covered.folder).map(|(i, l)| Active::new(i, l.from)).collect();
        let layers = covered.layers.iter().map(|l| ReadyLayer::new(l, rules)).collect();
        let depth = list.way(covered.folder).len();
        let all = Rules { list, rules, by_name: &by_name, covered, depth, missed: from_above(State::Missed, number as u32, depth), layers, states: &states, first_seen, mark };
        match covered.out {
            Some(rule) => all.all(list.files_below(covered.folder), left_out(rule, all.depth)),
            None => all.enter(covered.folder, &mut covered.way.clone(), active, Limits::default()),
        }
    });
    Compared { states: states.into_iter().map(|s| s.into_inner() & !(FARTHEST << RULE_BITS)).collect() }
}

/// The number each name of a list has in an index, [`NONE`] where it isn't there.
pub(crate) fn same_names(list: &Names, index: &Names) -> Vec<u32> {
    const PART: usize = 1 << 14;
    let mut out = vec![NONE; list.len()];
    out.par_chunks_mut(PART).enumerate().for_each(|(p, part)| {
        let mut at = index.place_for(list.get((p * PART) as u32));
        for (i, number) in part.iter_mut().enumerate() {
            let name = list.get((p * PART + i) as u32);
            while (at as usize) < index.len() && index.get(at) < name {
                at += 1;
            }
            if (at as usize) < index.len() && index.get(at) == name {
                *number = at;
            }
        }
    });
    out
}

struct Backed<'a> {
    list: &'a List,
    side: &'a Side<'a>,
    /// Each name of the list in the index.
    name: Vec<u32>,
    /// Each folder of the list in the index. A second one, whose name differs in case only, stands in `more`.
    path: Vec<u32>,
    more: AHashMap<u32, Vec<u32>>,
    /// When each source's newest snapshot began. The smallest number for a source that doesn't count.
    newest: Vec<i64>,
    /// Whether some source doesn't tell case apart.
    fold: bool,
    now: i64,
}

impl<'a> Backed<'a> {
    fn new(list: &'a List, side: &'a Side<'a>, now: i64) -> Self {
        let index = side.index;
        let name = same_names(&list.names, &index.names);
        let newest = (0..index.sources.len())
            .map(|s| {
                let first = index.snapshots.of(s).next().filter(|_| side.counts.get(s).is_some_and(|c| *c));
                first.map_or(i64::MIN, |i| index.snapshots.start[i].div_euclid(1_000_000))
            })
            .collect();
        let fold = index.sources.iter().any(|s| !s.case_sensitive);
        let mut out = Backed { list, side, name, path: vec![NONE; list.folders.parent.len()], more: AHashMap::new(), newest, fold, now };
        out.pair();
        out
    }

    fn paths_of(&self, folder: u32) -> impl Iterator<Item = u32> + '_ {
        let one = Some(self.path[folder as usize]).filter(|p| *p != NONE);
        one.into_iter().chain(self.more.get(&folder).into_iter().flatten().copied())
    }

    fn found(&mut self, folder: u32, path: u32) {
        if self.path[folder as usize] == NONE {
            self.path[folder as usize] = path;
        } else {
            self.more.entry(folder).or_default().push(path);
        }
    }

    fn pair(&mut self) {
        for top in self.side.tops.clone() {
            self.found(0, top);
        }
        let (index, list) = (self.side.index, self.list);
        let mut at = 0;
        let mut below: Vec<(u32, u32)> = vec![];
        while (at as usize) < self.path.len() {
            if self.path[at as usize] == NONE {
                at = list.folders.end[at as usize];
                continue;
            }
            for path in self.paths_of(at).collect::<Vec<_>>() {
                below.clear();
                below.extend(index.subfolders(path).map(|p| (index.paths.name[p as usize], p)));
                if below.is_empty() {
                    continue;
                }
                let mut left = below.len();
                let mut by_text: Option<AHashMap<&str, Vec<(u32, u32)>>> = None;
                for sub in list.subfolders(at) {
                    let called = list.folders.name[sub as usize];
                    let exact = self.name[called as usize];
                    if exact != NONE
                        && let Ok(i) = below.binary_search_by_key(&exact, |b| b.0)
                    {
                        self.found(sub, below[i].1);
                        left -= 1;
                    }
                    if self.fold && left > 0 {
                        let by_text = by_text.get_or_insert_with(|| {
                            let mut all: AHashMap<&str, Vec<(u32, u32)>> = AHashMap::with_capacity(below.len());
                            below.iter().for_each(|b| all.entry(index.names.folded(b.0)).or_default().push(*b));
                            all
                        });
                        for (_, path) in by_text.get(list.names.folded(called)).into_iter().flatten().filter(|b| b.0 != exact) {
                            self.found(sub, *path);
                        }
                    }
                }
            }
            at += 1;
        }
    }

    fn mark(&self, states: &[AtomicU32]) {
        blocks(self.list, 0..self.path.len() as u32).into_par_iter().for_each(|folders| {
            for folder in folders {
                for path in self.paths_of(folder) {
                    self.files(folder, path, &mut |file, row| self.meet(file, row, states));
                }
            }
        });
    }

    /// Hands each file of a folder to `meet` with every row of the same name. That one says whether the row counts.
    fn files(&self, folder: u32, path: u32, meet: &mut impl FnMut(usize, usize) -> bool) {
        let (list, index) = (self.list, self.side.index);
        let rows = index.files_in(path);
        if rows.is_empty() {
            return;
        }
        let mut at = rows.start;
        let mut others = vec![];
        for file in list.files_in(folder) {
            let name = self.name[list.name[file] as usize];
            let mut is_there = false;
            if name != NONE {
                at += index.rows.name[at..rows.end].partition_point(|n| *n < name);
                let mut row = at;
                while row < rows.end && index.rows.name[row] == name {
                    is_there |= meet(file, row);
                    row += 1;
                }
            }
            if !is_there && self.fold {
                others.push(file);
            }
        }
        if others.is_empty() {
            return;
        }
        let mut by_text: AHashMap<&str, Vec<usize>> = AHashMap::with_capacity(others.len());
        others.iter().for_each(|f| by_text.entry(list.names.folded(list.name[*f])).or_default().push(*f));
        for row in rows.filter(|r| self.side.any_snapshot || index.rows.latest[*r] != 0) {
            for file in by_text.get(index.names.folded(index.rows.name[row])).into_iter().flatten() {
                meet(*file, row);
            }
        }
    }

    /// Whether a row says something about the file on disk with its name.
    fn meet(&self, file: usize, row: usize, states: &[AtomicU32]) -> bool {
        let index = self.side.index;
        let newest = self.newest[index.rows.source.get(row) as usize];
        if index.rows.latest[row] == 0 && !self.side.any_snapshot || newest == i64::MIN {
            return false;
        }
        let changed = self.list.changed.get(file);
        let is_same = index.size(row) == self.list.size.get(file) && (changed <= newest || changed > self.now);
        states[file].fetch_min(packed(if is_same { State::BackedUp } else { State::Changed }, NO_RULE), Ordering::Relaxed);
        true
    }
}

/// Every file of a list with every row of a repository that is a copy of it, in whichever snapshot, by the files' numbers.
pub fn copies(list: &List, side: &Side) -> Vec<(u32, u32)> {
    let side = Side { index: side.index, tops: side.tops.clone(), counts: side.counts.clone(), covered: vec![], any_snapshot: true };
    let all = Backed::new(list, &side, 0);
    let of = |folders: Range<u32>| {
        let mut out = vec![];
        for folder in folders {
            for path in all.paths_of(folder) {
                all.files(folder, path, &mut |file, row| {
                    let counts = all.newest[side.index.rows.source.get(row) as usize] != i64::MIN;
                    if counts {
                        out.push((file as u32, row as u32));
                    }
                    counts
                });
            }
        }
        out
    };
    let mut out: Vec<(u32, u32)> = blocks(list, 0..all.path.len() as u32).into_par_iter().flat_map_iter(of).collect();
    out.par_sort_unstable();
    out
}

/// The rows of files that the newest snapshots hold and the list doesn't, in order. What lies in a folder that couldn't be
/// read, or in one of `skipped` (lower-case ways with `/` between the names), isn't known to be gone.
pub fn gone(list: &List, side: &Side, skipped: &[String]) -> Vec<u32> {
    let (index, fold) = (side.index, side.index.sources.iter().any(|s| !s.case_sensitive));
    let is_held = |row: usize| index.rows.latest[row] != 0 && side.counts.get(index.rows.source.get(row) as usize).is_some_and(|c| *c);
    let text = |list: &Names, n: u32| if fold { list.folded(n).to_owned() } else { list.get(n).to_owned() };
    let mut out = vec![];
    // Each folder of the index beside the same one of the list
    let mut open: Vec<(u32, Option<u32>, String)> = side.tops.iter().map(|t| (*t, Some(0), String::new())).collect();
    while let Some((path, folder, way)) = open.pop() {
        let Some(folder) = folder else {
            out.extend(index.files_under(path).filter(|r| is_held(*r)).map(|r| r as u32));
            continue;
        };
        if list.folders.state[folder as usize] != 0 {
            continue;
        }
        let files: AHashMap<String, ()> = list.files_in(folder).map(|f| (text(&list.names, list.name[f]), ())).collect();
        out.extend(index.files_in(path).filter(|r| is_held(*r) && !files.contains_key(&text(&index.names, index.rows.name[*r]))).map(|r| r as u32));
        let folders: AHashMap<String, u32> = list.subfolders(folder).map(|f| (text(&list.names, list.folders.name[f as usize]), f)).collect();
        for sub in index.subfolders(path) {
            let name = index.paths.name[sub as usize];
            let below = if way.is_empty() { index.names.folded(name).to_owned() } else { format!("{way}/{}", index.names.folded(name)) };
            if !skipped.contains(&below) {
                open.push((sub, folders.get(&text(&index.names, name)).copied(), below));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Folders in parts with about as many files each.
fn blocks(list: &List, folders: Range<u32>) -> Vec<Range<u32>> {
    const FILES: u32 = 1 << 14;
    let (mut out, mut from) = (vec![], folders.start);
    while from < folders.end {
        let enough = list.folders.first[from as usize] + FILES;
        let to = (list.folders.first.partition_point(|f| *f < enough) as u32).clamp(from + 1, folders.end).min(from + FILES);
        out.push(from..to);
        from = to;
    }
    out
}

/// A layer's rules, set out for finding those that fit.
struct ReadyLayer {
    /// The rules that need a certain name, each with its places in the layer, in the order of the rules' numbers.
    by_name: Vec<(u32, u32)>,
    /// The others, each with its place.
    others: Vec<(u32, u32)>,
}

/// A layer that holds in a folder.
#[derive(Clone)]
struct Active {
    layer: usize,
    /// The length of the way to the layer's own folder.
    from: usize,
    /// The places of rules that fit everything below this folder.
    all: Vec<u32>,
}

impl Active {
    fn new(layer: usize, from: usize) -> Self {
        Active { layer, from, all: vec![] }
    }
}

impl ReadyLayer {
    fn new(layer: &Layer, rules: &[Arc<Rule>]) -> Self {
        let (mut by_name, others): (Vec<_>, Vec<_>) = layer.rules.iter().enumerate().map(|(i, r)| (*r, i as u32)).partition(|(r, _)| rules[*r as usize].needs() != Needs::Path);
        by_name.sort_unstable();
        ReadyLayer { by_name, others }
    }

    /// Where a rule stands in the layer.
    fn places(&self, rule: u32) -> impl Iterator<Item = u32> + '_ {
        let first = self.by_name.partition_point(|r| r.0 < rule);
        self.by_name[first..].iter().take_while(move |r| r.0 == rule).map(|r| r.1)
    }
}

struct Rules<'a> {
    list: &'a List,
    rules: &'a [Arc<Rule>],
    by_name: &'a ByName,
    covered: &'a Covered,
    /// How many folders of the list lie above the covered one.
    depth: usize,
    /// What this backup says of a file that it should have.
    missed: u32,
    layers: Vec<ReadyLayer>,
    states: &'a [AtomicU32],
    first_seen: &'a (dyn Fn(usize) -> i64 + Sync),
    mark: Option<u32>,
}

impl Rules<'_> {
    fn is_cache(&self, folder: u32) -> bool {
        let files = self.list.files_in(folder);
        let at = self.mark.and_then(|m| self.list.name[files.clone()].binary_search(&m).ok());
        at.is_some_and(|i| self.list.size.get(files.start + i) >= CACHE_MARK.1)
    }
    /// The rule that leaves something out, asked as kopia does: once it is out, only rules with `!` count, and the
    /// other way round.
    fn out(&self, active: &[Active], path: &[char], name: u32, is_folder: bool) -> Option<u32> {
        let (mut out, mut fitting) = (None, vec![]);
        for Active { layer, from, all: below } in active {
            let (ready, all) = (&self.layers[*layer], &self.covered.layers[*layer].rules);
            fitting.clear();
            fitting.extend(below);
            for number in self.by_name.of(name) {
                let rule = &self.rules[*number as usize];
                let fits = match rule.needs() {
                    Needs::Name => true,
                    Needs::NameAndPath => rule.fits_path(&path[*from..]),
                    Needs::FolderAbove | Needs::Path => false,
                };
                if fits {
                    fitting.extend(ready.places(*number));
                }
            }
            fitting.extend(ready.others.iter().filter(|(rule, _)| self.rules[*rule as usize].fits_path(&path[*from..])).map(|r| r.1));
            fitting.sort_unstable();
            for number in fitting.iter().map(|place| all[*place as usize]) {
                let rule = &self.rules[number as usize];
                if rule.negated == out.is_some() && (is_folder || !rule.is_for_folders()) {
                    out = if rule.negated { None } else { Some(number) };
                }
            }
        }
        out
    }

    fn all(&self, files: Range<usize>, state: u32) {
        self.states[files].par_iter().with_min_len(1 << 14).for_each(|s| {
            s.fetch_min(state, Ordering::Relaxed);
        });
    }

    /// `path`: the way from the backed-up folder, with `/` before each name. `active`: the layers that hold above here.
    fn enter(&self, folder: u32, path: &mut Vec<char>, mut active: Vec<Active>, limits: Limits) {
        let list = self.list;
        let limits = self.covered.limits.iter().find(|l| l.0 == folder).map_or(limits, |l| l.1);
        if limits.skips_caches && self.is_cache(folder) {
            return self.all(list.files_below(folder), left_out(CACHE, self.depth));
        }
        if folder != self.covered.folder {
            for Active { layer, from, all } in &mut active {
                for number in self.by_name.of(list.folders.name[folder as usize]) {
                    let rule = &self.rules[*number as usize];
                    if rule.needs() == Needs::FolderAbove && rule.fits_all_below(&path[*from..]) {
                        all.extend(self.layers[*layer].places(*number));
                    }
                }
            }
            active.extend(self.covered.layers.iter().enumerate().filter(|(_, l)| l.folder == folder).map(|(i, _)| Active::new(i, path.len())));
        }
        let here = path.len();
        path.push('/');
        for file in list.files_in(folder) {
            let state = &self.states[file];
            if state.load(Ordering::Relaxed) <= packed(State::Changed, NO_RULE) {
                continue;
            }
            path.truncate(here + 1);
            path.extend(list.names.get(list.name[file]).chars());
            let is_new = list.changed.get(file).max(list.created.get(file)).max((self.first_seen)(file)) > self.covered.newest;
            let what = match self.out(&active, path, list.name[file], false) {
                Some(rule) => left_out(rule, self.depth),
                None if limits.largest.is_some_and(|most| list.size.get(file) > most) => left_out(TOO_LARGE, self.depth),
                None if is_new => packed(State::New, NO_RULE),
                None => self.missed,
            };
            state.fetch_min(what, Ordering::Relaxed);
        }
        let mut open = vec![];
        for sub in list.subfolders(folder) {
            path.truncate(here + 1);
            path.extend(list.folder_name(sub).chars());
            match self.out(&active, path, list.folders.name[sub as usize], true) {
                Some(rule) => self.all(list.files_below(sub), left_out(rule, self.depth)),
                None => open.push((sub, path.len())),
            }
        }
        const ENOUGH: u32 = 256;
        if list.folders.end[folder as usize] - folder > ENOUGH {
            path.truncate(here + 1);
            open.par_iter().for_each(|(sub, _)| {
                let mut own = path.clone();
                own.extend(list.folder_name(*sub).chars());
                self.enter(*sub, &mut own, active.clone(), limits);
            });
        } else {
            for (sub, _) in open {
                path.truncate(here + 1);
                path.extend(list.folder_name(sub).chars());
                self.enter(sub, path, active.clone(), limits);
            }
        }
        path.truncate(here);
    }
}
