//! Folders ranked by what is in them, at the levels a person asks for. A drive and a network share are
//! both level 1.

use std::cmp::Ordering;
use std::sync::atomic::AtomicBool;

use crate::error::Result;
use crate::index::{Index, SHARE_DEPTH};
use crate::scope::{File, Merger, Per, Scope, Sum};
use crate::search::{Best, Filter, Test};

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
    Packed,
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
    /// How many sources these files are in, and which when it is a single one.
    pub sources: u32,
    pub source: Option<usize>,
}

/// Sums by folder, with a set of sources for each.
struct Groups {
    /// Words per set.
    words: usize,
    keys: Vec<(u32, bool)>,
    sums: Vec<Sum>,
    sets: Vec<u64>,
}

impl Groups {
    fn new(sources: usize) -> Self {
        Groups { words: sources.div_ceil(64).max(1), keys: vec![], sums: vec![], sets: vec![] }
    }

    /// The place of a group. Rows come folder by folder, so it is nearly always the last one.
    fn at(&mut self, key: (u32, bool)) -> usize {
        match self.keys.iter().rev().take(2).position(|k| *k == key) {
            Some(back) => self.keys.len() - 1 - back,
            None => {
                self.keys.push(key);
                self.sums.push(Sum::default());
                self.sets.resize(self.sets.len() + self.words, 0);
                self.keys.len() - 1
            }
        }
    }

    fn set(&self, i: usize) -> &[u64] {
        &self.sets[i * self.words..(i + 1) * self.words]
    }
}

pub fn group(index: &Index, filter: &Filter, wanted: &Wanted, stop: &AtomicBool) -> Result<Vec<Group>> {
    let test = Test::new(index, filter);
    let (from, to) = (wanted.from.max(1), wanted.to.max(1));
    let deepest = |shift: u32| u16::try_from(to.saturating_add(shift)).unwrap_or(u16::MAX);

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
    let mut order: Vec<((u32, bool), usize, usize)> = parts.iter().enumerate().flat_map(|(p, g)| g.keys.iter().enumerate().map(move |(i, k)| (*k, p, i))).collect();
    order.sort_unstable();
    for (key, p, i) in order {
        let at = all.at(key);
        all.sums[at].join(&parts[p].sums[i]);
        let words = all.words;
        all.sets[at * words..].iter_mut().zip(parts[p].set(i)).for_each(|(a, b)| *a |= b);
    }
    drop(parts);
    if wanted.levels == Levels::Nested {
        all = rolled_up(index, all);
    }

    let words = all.words;
    let value = |i: usize| match wanted.by {
        By::Packed => all.sums[i].packed,
        By::Size => all.sums[i].size,
        By::Files => all.sums[i].files,
    };
    let order = |a: &usize, b: &usize| -> Ordering {
        let chosen = value(*a).cmp(&value(*b));
        let (x, y) = (all.keys[*a], all.keys[*b]);
        (if wanted.descending { chosen.reverse() } else { chosen })
            .then_with(|| if x.0 == y.0 { Ordering::Equal } else { index.shown_path(x.0).cmp(&index.shown_path(y.0)) })
            .then(x.1.cmp(&y.1))
    };
    let mut best = Best::new(wanted.limit);
    for (i, sum) in all.sums.iter().enumerate() {
        let folder = all.keys[i].0;
        let level = index.level(folder, index.on_a_share(folder)).max(0) as u32;
        let deep_enough = wanted.levels != Levels::Nested || level >= from;
        if deep_enough && sum.files > 0 && sum.packed >= wanted.min_packed && sum.files >= wanted.min_files {
            best.push(i, &order);
        }
    }
    Ok(best
        .finish(&order)
        .into_iter()
        .map(|i| {
            let set = &all.sets[i * words..(i + 1) * words];
            let sources: u32 = set.iter().map(|w| w.count_ones()).sum();
            let first = set.iter().position(|w| *w != 0).map(|w| w * 64 + set[w].trailing_zeros() as usize);
            Group { folder: all.keys[i].0, loose: all.keys[i].1, sum: all.sums[i], sources, source: first.filter(|_| sources == 1) }
        })
        .collect())
}

/// Gives every folder what its subfolders hold, up to the top. Groups are in the order of their folders.
fn rolled_up(index: &Index, below: Groups) -> Groups {
    let mut place: ahash::HashMap<u32, usize> = ahash::HashMap::default();
    let mut all = Groups { words: below.words, keys: vec![], sums: vec![], sets: vec![] };
    for (i, (folder, _)) in below.keys.iter().enumerate() {
        let mut at = *folder;
        while at != crate::column::NONE {
            let slot = *place.entry(at).or_insert_with(|| {
                all.keys.push((at, false));
                all.sums.push(Sum::default());
                all.sets.resize(all.sets.len() + all.words, 0);
                all.keys.len() - 1
            });
            all.sums[slot].join(&below.sums[i]);
            let words = all.words;
            all.sets[slot * words..(slot + 1) * words].iter_mut().zip(below.set(i)).for_each(|(a, b)| *a |= b);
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
