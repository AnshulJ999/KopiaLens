//! Folders ranked by what is in them, at the levels a person asks for. A drive and a network share are
//! both level 1.
//!
//! What a folder takes can't be added up from its files, since files share contents. The sum of its files is
//! never less, though, so folders are priced from the largest sum down, until no other one can come in.

use std::cmp::Ordering;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as Memory};

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::index::{Index, SHARE_DEPTH};
use crate::price::{contents_of, kept_outside, newest_of, pair, price, stored};
use crate::scope::{File, Files, Merger, Per, Scope, Sum, blocks};
use crate::search::{Filter, Test};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Levels {
    /// Whole folders at the deepest level, and higher ones that have no subfolders. `loose` adds the files
    /// lying directly in a higher folder that does have some.
    Deepest { loose: bool },
    /// Every folder between the levels, each with everything below it.
    Nested,
    /// Every folder between the levels, each with only the files directly in it.
    Own,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum By {
    /// What the newest versions take.
    Packed,
    /// What all versions take.
    Stored,
    /// What removing all versions gives back.
    Freed,
    Size,
    Files,
}

pub struct Wanted {
    pub levels: Levels,
    pub from: u32,
    pub to: u32,
    pub min_packed: u64,
    pub min_files: u64,
    pub by: By,
    pub descending: bool,
    pub limit: usize,
}

pub struct Group {
    pub folder: u32,
    /// The row stands for the files directly in the folder only.
    pub loose: bool,
    pub sum: Sum,
    /// Bytes of the files' newest versions, each content once.
    pub packed: u64,
    /// Bytes of all versions, each content once, and those that removing the files gives back. `None` for a very
    /// large folder, unless the list goes by it.
    pub stored: Option<u64>,
    pub freed: Option<Freed>,
    /// How many sources these files are in, and which when it is a single one.
    pub sources: u32,
    pub source: Option<usize>,
}

/// Bytes that come back when a group's files go, and when identical copies elsewhere go with them.
#[derive(Clone, Copy, Debug)]
pub struct Freed {
    pub alone: u64,
    pub with_copies: u64,
}

/// Sums by folder, with a set of sources for each.
struct Groups {
    /// Words per set.
    words: usize,
    keys: Vec<Key>,
    sums: Vec<Sum>,
    sets: Vec<u64>,
    /// What each file's versions take, added up. Only filled in when the list goes by all versions.
    versions: Vec<u64>,
}

/// A folder, and whether only the files directly in it are meant.
type Key = (u32, bool);

impl Groups {
    fn new(sources: usize) -> Self {
        Groups { words: sources.div_ceil(64).max(1), keys: vec![], sums: vec![], sets: vec![], versions: vec![] }
    }

    /// The place of a group. Rows come folder by folder, so it is nearly always the last one.
    fn at(&mut self, key: Key) -> usize {
        match self.keys.iter().rev().take(2).position(|k| *k == key) {
            Some(back) => self.keys.len() - 1 - back,
            None => self.add(key),
        }
    }

    fn add(&mut self, key: Key) -> usize {
        self.keys.push(key);
        self.sums.push(Sum::default());
        self.sets.resize(self.sets.len() + self.words, 0);
        self.versions.push(0);
        self.keys.len() - 1
    }

    fn join(&mut self, at: usize, other: &Groups, i: usize) {
        self.sums[at].join(&other.sums[i]);
        self.versions[at] += other.versions[i];
        self.sets[at * self.words..].iter_mut().zip(other.set(i)).for_each(|(a, b)| *a |= b);
    }

    fn set(&self, i: usize) -> &[u64] {
        &self.sets[i * self.words..(i + 1) * self.words]
    }
}

pub fn group(index: &Index, filter: &Filter, wanted: &Wanted, stop: &AtomicBool) -> Result<Vec<Group>> {
    let test = Test::new(index, filter);
    let all = added_up(index, &test, wanted, stop)?;
    let members = Members { index, test: &test, wanted, stop };
    let bound = |i: usize| match wanted.by {
        By::Packed => all.sums[i].packed,
        By::Stored | By::Freed => all.versions[i],
        By::Size => all.sums[i].size,
        By::Files => all.sums[i].files,
    };
    let by_path = |a: Key, b: Key| if a.0 == b.0 { a.1.cmp(&b.1) } else { index.shown_path(a.0).cmp(&index.shown_path(b.0)) };
    let turned = |o: Ordering| if wanted.descending { o.reverse() } else { o };

    let mut candidates: Vec<usize> = (0..all.keys.len())
        .filter(|i| {
            let (folder, sum) = (all.keys[*i].0, &all.sums[*i]);
            let deep_enough = wanted.levels != Levels::Nested || index.level(folder, index.on_a_share(folder)).max(0) as u32 >= wanted.from.max(1);
            deep_enough && sum.files > 0 && sum.packed >= wanted.min_packed && sum.files >= wanted.min_files
        })
        .collect();
    // These need no pricing: what bounds them is the value itself
    let is_known = matches!(wanted.by, By::Size | By::Files);
    let is_rising = is_known && !wanted.descending;
    candidates.par_sort_unstable_by(|a, b| if is_rising { bound(*a).cmp(&bound(*b)) } else { bound(*b).cmp(&bound(*a)) });

    /// A folder with what it is placed by, what its newest versions take, and what it gives back when it goes by that.
    type Priced = (usize, u64, u64, Option<Freed>);
    let order = |a: &Priced, b: &Priced| turned(a.1.cmp(&b.1)).then_with(|| by_path(all.keys[a.0], all.keys[b.0]));
    let mut best: Vec<Priced> = vec![];
    let mut rest = &candidates[..];
    while !rest.is_empty() && wanted.limit > 0 {
        let (now, later) = rest.split_at(rest.len().min(wanted.limit.clamp(64, 512)));
        rest = later;
        let priced = now
            .par_iter()
            .map(|i| -> Result<Priced> {
                let packed = if wanted.by == By::Packed || wanted.min_packed > 0 { members.space(all.keys[*i], false) } else { 0 };
                let freed = if wanted.by == By::Freed { Some(members.freed(all.keys[*i])?) } else { None };
                let value = match wanted.by {
                    By::Packed => packed,
                    By::Stored => members.space(all.keys[*i], true),
                    By::Freed => freed.map_or(0, |f| f.alone),
                    By::Size | By::Files => bound(*i),
                };
                Ok((*i, value, packed, freed))
            })
            .collect::<Result<Vec<Priced>>>()?;
        if stop.load(Memory::Relaxed) {
            return Err(Error::Cancelled);
        }
        best.extend(priced.into_iter().filter(|p| p.2 >= wanted.min_packed));
        if best.len() < wanted.limit {
            continue;
        }
        best.select_nth_unstable_by(wanted.limit - 1, order);
        best.truncate(wanted.limit);
        // A folder can turn out smaller than its bound, so with the smallest first, any later one may still come in
        let (last, next) = (best[wanted.limit - 1].1, rest.first().map(|next| bound(*next)));
        if next.is_none_or(|next| if is_rising { next > last } else { wanted.descending && next < last }) {
            break;
        }
    }
    best.par_sort_by(order);
    best.truncate(wanted.limit);

    let out = best
        .par_iter()
        .map(|&(i, value, packed, freed)| {
            let (key, set) = (all.keys[i], all.set(i));
            let sources: u32 = set.iter().map(|w| w.count_ones()).sum();
            let first = set.iter().position(|w| *w != 0).map(|w| w * 64 + set[w].trailing_zeros() as usize);
            let is_priced = wanted.by == By::Packed || wanted.min_packed > 0;
            let is_small = members.rows(key).len() <= FEW_ROWS;
            Ok(Group {
                folder: key.0,
                loose: key.1,
                sum: all.sums[i],
                packed: if is_priced { packed } else { members.space(key, false) },
                stored: if wanted.by == By::Stored { Some(value) } else { is_small.then(|| members.space(key, true)) },
                freed: if freed.is_none() && is_small { Some(members.freed(key)?) } else { freed },
                sources,
                source: first.filter(|_| sources == 1),
            })
        })
        .collect::<Result<Vec<Group>>>()?;
    if stop.load(Memory::Relaxed) { Err(Error::Cancelled) } else { Ok(out) }
}

/// How many files a folder may have to count as small: it is priced on one thread, and with every figure.
const FEW_ROWS: usize = 20_000;

/// The files that groups stand for.
struct Members<'a> {
    index: &'a Index,
    test: &'a Test<'a>,
    wanted: &'a Wanted,
    stop: &'a AtomicBool,
}

impl Members<'_> {
    fn is_deepest(&self, folder: u32) -> bool {
        self.index.depth[folder as usize] >= deepest(self.wanted, if self.index.on_a_share(folder) { SHARE_DEPTH - 1 } else { 0 })
    }

    fn folders(&self, (folder, loose): Key) -> Range<u32> {
        let whole = match self.wanted.levels {
            Levels::Own => false,
            Levels::Nested => true,
            Levels::Deepest { .. } => !loose && self.is_deepest(folder),
        };
        folder..if whole { self.index.paths.end[folder as usize] } else { folder + 1 }
    }

    /// A range that holds all of a group's rows, the ones its filter leaves out included.
    fn rows(&self, key: Key) -> Range<usize> {
        let folders = self.folders(key);
        self.index.files_in(folders.start).start..self.index.files_in(folders.end - 1).end
    }

    /// Calls `found` for each row of some folders of a group, then `end` after each folder.
    fn each(&self, key: Key, folders: Range<u32>, mut found: impl FnMut(usize), mut end: impl FnMut()) {
        // Higher up, a folder is split by whether a source has subfolders there
        let split = (matches!(self.wanted.levels, Levels::Deepest { .. }) && !self.is_deepest(key.0)).then(|| sources_below(self.index, key.0));
        for folder in folders {
            self.test.folder(folder, |row| {
                if split.as_ref().is_none_or(|s| s[self.index.rows.source.get(row) as usize] == key.1) {
                    found(row);
                }
            });
            end();
        }
    }

    /// Bytes a group's newest versions take, or all of them, each content once.
    fn space(&self, key: Key, all_versions: bool) -> u64 {
        let index = self.index;
        let packed = |c: &u32| index.contents.packed[*c as usize] as u64;
        let each = |folders: Range<u32>, add: &mut dyn FnMut(&[u32])| {
            if self.stop.load(Memory::Relaxed) {
                return;
            }
            if all_versions {
                return self.each(key, folders, |row| index.contents_of(row).iter().for_each(|o| add(contents_of(index, o).unwrap_or_default())), || ());
            }
            let files = std::cell::RefCell::new(Files::new(index));
            let add = std::cell::RefCell::new(add);
            let newest = |file: &[usize]| {
                if let Some(row) = newest_of(index, file) {
                    (add.borrow_mut())(contents_of(index, &index.rows.object[row]).unwrap_or_default());
                }
            };
            self.each(key, folders, |row| files.borrow_mut().push(row, &mut |f| newest(f)), || files.borrow_mut().finish(&mut |f| newest(f)));
        };
        let folders = self.folders(key);
        if self.rows(key).len() <= FEW_ROWS {
            let mut contents: Vec<u32> = vec![];
            each(folders, &mut |some| contents.extend_from_slice(some));
            contents.sort_unstable();
            contents.dedup();
            return contents.iter().map(packed).sum();
        }
        // Many files: one bit for each content
        let bits: Vec<AtomicU64> = (0..index.contents.packed.len().div_ceil(64)).map(|_| AtomicU64::new(0)).collect();
        blocks(index, folders).into_par_iter().for_each(|block| {
            each(block, &mut |some| {
                for c in some {
                    let (word, bit) = (&bits[*c as usize / 64], 1 << (c % 64));
                    if word.load(Memory::Relaxed) & bit == 0 {
                        word.fetch_or(bit, Memory::Relaxed);
                    }
                }
            });
        });
        bits.into_par_iter()
            .enumerate()
            .map(|(i, word)| {
                let (mut word, mut sum) = (word.into_inner(), 0);
                while word != 0 {
                    sum += packed(&(i as u32 * 64 + word.trailing_zeros()));
                    word &= word - 1;
                }
                sum
            })
            .sum()
    }

    /// What removing a group's files, in all versions, gives back.
    fn freed(&self, key: Key) -> Result<Freed> {
        let folders = self.folders(key);
        let runs = if self.rows(key).len() <= FEW_ROWS { vec![folders] } else { blocks(self.index, folders) };
        let (pairs, objects): (Vec<Vec<u64>>, Vec<Vec<u32>>) = runs
            .into_par_iter()
            .map(|run| {
                let (mut out, mut objects) = (vec![], vec![]);
                if !self.stop.load(Memory::Relaxed) {
                    self.each(
                        key,
                        run,
                        |row| {
                            let source = self.index.rows.source.get(row);
                            out.extend(self.index.contents_of(row).iter().map(|o| pair(*o, source)));
                            objects.extend_from_slice(self.index.contents_of(row));
                        },
                        || (),
                    );
                }
                (out, objects)
            })
            .unzip();
        let price = price(self.index, pairs.concat(), &kept_outside(self.index, objects.concat())?);
        Ok(Freed { alone: price.freed, with_copies: price.freed_with_copies })
    }
}

/// The depth in the index of the deepest level that is asked for. `shift`: how much deeper a share's folders lie.
fn deepest(wanted: &Wanted, shift: u32) -> u16 {
    u16::try_from(wanted.to.max(1).saturating_add(shift)).unwrap_or(u16::MAX)
}

/// Every group with the sums of its files, in the order of their folders.
fn added_up(index: &Index, test: &Test, wanted: &Wanted, stop: &AtomicBool) -> Result<Groups> {
    let (from, to) = (wanted.from.max(1), wanted.to.max(1));
    let deepest = |shift: u32| deepest(wanted, shift);
    let goes_by_versions = matches!(wanted.by, By::Stored | By::Freed);
    // A row whose pieces aren't all known counts with the ones that are
    let versions = |row: usize| {
        stored(index, row)
            .unwrap_or_else(|| index.contents_of(row).iter().flat_map(|o| contents_of(index, o).unwrap_or_default()).map(|c| index.contents.packed[*c as usize] as u64).sum())
    };

    let parts = Scope::top(index).blocks(index, stop, |_, block| {
        let mut groups = Groups::new(index.sources.len());
        // How much deeper this part of the tree lies than a person counts, and up to which folder
        let (mut shift, mut shift_until) = (0, 0);
        let (mut unit, mut unit_end) = (0u32, 0u32);
        let mut merger = Merger::new(index, Per::Computer);
        let mut split_merger = Merger::new(index, Per::Computer);
        for folder in block {
            if folder >= shift_until {
                shift = if index.on_a_share(folder) { SHARE_DEPTH - 1 } else { 0 };
                shift_until = top_end(index, folder);
            }
            if index.files_in(folder).is_empty() {
                continue;
            }
            let depth = index.depth[folder as usize];
            let level = (depth as u32).saturating_sub(shift);
            if folder >= unit_end || folder < unit {
                (unit, unit_end) = match index.ancestor_at(folder, deepest(shift)) {
                    Some(above) => (above, index.paths.end[above as usize]),
                    None => (folder, folder + 1),
                };
            }
            // Which sources have subfolders here: their files are only a part of the folder
            let split: Option<Vec<bool>> = match wanted.levels {
                Levels::Deepest { .. } if (depth as u32) < deepest(shift) as u32 => Some(sources_below(index, folder)),
                _ => None,
            };
            let take = match wanted.levels {
                Levels::Deepest { .. } => (index.depth[unit as usize] as u32).saturating_sub(shift) >= from,
                Levels::Nested => true,
                Levels::Own => (from..=to).contains(&level),
            };
            if !take {
                continue;
            }
            let own = wanted.levels == Levels::Own;
            let key = if own { folder } else { unit };
            test.folder(folder, |row| {
                let source = index.rows.source.get(row) as usize;
                let loose = split.as_ref().is_some_and(|s| s[source]);
                if loose && wanted.levels == (Levels::Deepest { loose: false }) {
                    return;
                }
                let at = groups.at((key, loose || own));
                let word = at * groups.words + source / 64;
                groups.sets[word] |= 1 << (source % 64);
                if goes_by_versions {
                    groups.versions[at] += versions(row);
                }
                let which = if loose { &mut split_merger } else { &mut merger };
                which.push(folder, row, &mut |f: &File| groups.sums[at].add(f));
            });
            // Files of one folder never go into two groups, except loose beside whole
            let mut settle = |merger: &mut Merger, loose: bool| {
                merger.finish(&mut |f| {
                    let at = groups.at((key, loose || own));
                    groups.sums[at].add(f);
                });
            };
            settle(&mut merger, false);
            settle(&mut split_merger, true);
        }
        groups
    })?;

    let mut all = Groups::new(index.sources.len());
    let mut order: Vec<(Key, usize, usize)> = parts.iter().enumerate().flat_map(|(p, g)| g.keys.iter().enumerate().map(move |(i, k)| (*k, p, i))).collect();
    order.sort_unstable();
    for (key, p, i) in order {
        let at = all.at(key);
        all.join(at, &parts[p], i);
    }
    drop(parts);
    Ok(if wanted.levels == Levels::Nested { rolled_up(index, all) } else { all })
}

/// Gives every folder what its subfolders hold, up to the top. Groups are in the order of their folders.
fn rolled_up(index: &Index, below: Groups) -> Groups {
    let mut place: ahash::HashMap<u32, usize> = ahash::HashMap::default();
    let mut all = Groups { words: below.words, keys: vec![], sums: vec![], sets: vec![], versions: vec![] };
    for (i, (folder, _)) in below.keys.iter().enumerate() {
        let mut at = *folder;
        while at != crate::column::NONE {
            let slot = *place.entry(at).or_insert_with(|| all.add((at, false)));
            all.join(slot, &below, i);
            at = index.paths.parent[at as usize];
        }
    }
    all
}

fn top_end(index: &Index, folder: u32) -> u32 {
    index.ancestor_at(folder, 1).map_or(folder + 1, |top| index.paths.end[top as usize])
}

/// The sources with files anywhere below a folder, looking only for those with files directly in it.
fn sources_below(index: &Index, folder: u32) -> Vec<bool> {
    let mut found = vec![false; index.sources.len()];
    let own = index.files_in(folder);
    let mut wanted: Vec<u32> = own.clone().map(|r| index.rows.source.get(r)).collect();
    wanted.sort_unstable();
    wanted.dedup();
    for row in own.end..index.files_under(folder).end {
        if wanted.is_empty() {
            break;
        }
        let source = index.rows.source.get(row);
        if let Some(i) = wanted.iter().position(|s| *s == source) {
            wanted.swap_remove(i);
            found[source as usize] = true;
        }
    }
    found
}
