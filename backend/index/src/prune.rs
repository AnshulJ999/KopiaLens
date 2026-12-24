//! Removing chosen versions of a file, or a folder from chosen snapshots: what each choice gives back.
//!
//! A row of the plan is what can be ticked. It stands for objects in sources, as pairs. Ticking rows drops
//! the pairs no other row and no other path still holds; a content is freed when all pairs that use it go,
//! and nothing else in the repository uses it.

use ahash::HashMap;

use crate::error::Result;
use crate::index::Index;
use crate::price::{contents_of, holders, is_freed};
use crate::reach::{Spread, folder_files};
use crate::scope::Scope;

/// What a row stands for in one source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    File(u32),
    Folder(u32),
}

pub struct Plan {
    rows: usize,
    words: usize,
    /// (source, object) pairs with the rows that hold each, a bit per row.
    pairs: Vec<(u32, u32)>,
    held: Vec<u64>,
    /// Pairs another path, or another source, holds too: they stay whatever is ticked.
    stays: Vec<bool>,
    /// Every use of a content by a pair, sorted by content.
    uses: Vec<(u32, u32)>,
    /// Objects whose pieces the index doesn't know.
    pub unknown: u64,
}

impl Plan {
    /// `rows`: what each stands for, with its source. `target`: the path; `sources`: those it is removed from.
    pub fn new(index: &Index, rows: &[Vec<(u32, Part)>], target: &Scope, sources: &[bool]) -> Result<Plan> {
        let words = rows.len().div_ceil(64).max(1);
        let mut held: HashMap<(u32, u32), Vec<u64>> = HashMap::default();
        let mut set = |pair: (u32, u32), row: usize| held.entry(pair).or_insert_with(|| vec![0; words])[row / 64] |= 1 << (row % 64);
        let mut folders: Vec<(u32, u32, usize)> = vec![];
        for (row, parts) in rows.iter().enumerate() {
            for (source, part) in parts {
                match part {
                    Part::File(object) => set((*source, *object), row),
                    Part::Folder(folder) => folders.push((*source, *folder, row)),
                }
            }
        }
        if !folders.is_empty() {
            let roots: Vec<u32> = folders.iter().map(|f| f.1).collect();
            let spread = Spread::of(&*index.history()?, &roots);
            // Which of the folder rows hold each object, over all their subfolders
            let words_in = roots.len().div_ceil(64);
            let mut by_object: HashMap<u32, Vec<u64>> = HashMap::default();
            folder_files(index, &spread.order, |i, objects| {
                for object in objects {
                    let mine = by_object.entry(*object).or_insert_with(|| vec![0; words_in]);
                    mine.iter_mut().zip(spread.set(i)).for_each(|(a, b)| *a |= b);
                }
            })?;
            for (object, bits) in by_object {
                for (i, (source, _, row)) in folders.iter().enumerate() {
                    if bits[i / 64] >> (i % 64) & 1 != 0 {
                        set((*source, object), *row);
                    }
                }
            }
        }

        let mut pairs: Vec<(u32, u32)> = held.keys().copied().collect();
        pairs.sort_unstable();
        let bits: Vec<u64> = pairs.iter().flat_map(|p| held[p].iter().copied()).collect();
        let mut objects: Vec<u32> = pairs.iter().map(|p| p.1).collect();
        objects.sort_unstable();
        objects.dedup();

        let mut stays = vec![false; pairs.len()];
        let mut elsewhere = vec![];
        for (object, row) in holders(index, &objects) {
            let row = row as usize;
            let source = index.rows.source.get(row);
            let folder = index.folder_of(row);
            let inside = sources[source as usize] && target.areas.iter().any(|a| a.folders.contains(&folder) && a.holds(index, row));
            if !inside {
                elsewhere.push((source, object));
            }
        }
        elsewhere.sort_unstable();
        elsewhere.dedup();

        let mut uses = vec![];
        let mut unknown = 0;
        for object in &objects {
            unknown += contents_of(index, object).is_none() as u64;
        }
        // Pairs elsewhere that aren't in any row still need their contents
        let mut all = pairs.clone();
        for pair in elsewhere {
            match pairs.binary_search(&pair) {
                Ok(i) => stays[i] = true,
                Err(_) => {
                    all.push(pair);
                    stays.push(true);
                }
            }
        }
        for (i, (_, object)) in all.iter().enumerate() {
            uses.extend(contents_of(index, object).unwrap_or_default().iter().map(|c| (*c, i as u32)));
        }
        uses.sort_unstable();
        uses.dedup();
        let mut held = bits;
        held.resize(all.len() * words, 0);
        Ok(Plan { rows: rows.len(), words, pairs: all, held, stays, uses, unknown })
    }

    fn set(&self, pair: usize) -> &[u64] {
        &self.held[pair * self.words..(pair + 1) * self.words]
    }

    /// Whether another path or source holds an object as well.
    pub fn is_elsewhere(&self, object: u32) -> bool {
        self.pairs.iter().zip(&self.stays).any(|(p, stays)| *stays && p.1 == object)
    }

    /// Bytes all rows' contents take together.
    pub fn stored(&self, index: &Index) -> u64 {
        self.uses
            .chunk_by(|a, b| a.0 == b.0)
            .filter(|same| same.iter().any(|u| self.set(u.1 as usize).iter().any(|w| *w != 0)))
            .map(|same| index.contents.packed[same[0].0 as usize] as u64)
            .sum()
    }

    fn freed_when(&self, index: &Index, goes: impl Fn(usize) -> bool) -> u64 {
        let mut out = 0;
        for same in self.uses.chunk_by(|a, b| a.0 == b.0) {
            if same.iter().all(|u| !self.stays[u.1 as usize] && goes(u.1 as usize)) && self.nobody_else(index, same) {
                out += index.contents.packed[same[0].0 as usize] as u64;
            }
        }
        out
    }

    fn nobody_else(&self, index: &Index, uses: &[(u32, u32)]) -> bool {
        // Pairs are sorted by source, and so are the uses of one content
        let sources = uses.chunk_by(|a, b| self.pairs[a.1 as usize].0 == self.pairs[b.1 as usize].0).count() as u32;
        is_freed(index, uses[0].0, sources, uses.len() as u32)
    }

    /// What each row gives back when it alone is removed.
    pub fn alone(&self, index: &Index) -> Vec<u64> {
        let mut out = vec![0; self.rows];
        // A content comes back with a row only if that row is the one that holds all pairs using it
        let only_row = |pair: usize| -> Option<usize> {
            let set = self.set(pair);
            (set.iter().map(|w| w.count_ones()).sum::<u32>() == 1).then(|| set.iter().position(|w| *w != 0).map(|w| w * 64 + set[w].trailing_zeros() as usize)).flatten()
        };
        for same in self.uses.chunk_by(|a, b| a.0 == b.0) {
            let first = only_row(same[0].1 as usize);
            let Some(row) = first.filter(|_| same.iter().all(|u| !self.stays[u.1 as usize] && only_row(u.1 as usize) == first)) else { continue };
            if self.nobody_else(index, same) {
                out[row] += index.contents.packed[same[0].0 as usize] as u64;
            }
        }
        out
    }

    /// What removing these rows together gives back.
    pub fn freed(&self, index: &Index, removed: &[usize]) -> u64 {
        let mut wanted = vec![0u64; self.words];
        removed.iter().filter(|r| **r < self.rows).for_each(|r| wanted[r / 64] |= 1 << (r % 64));
        self.freed_when(index, |pair| self.set(pair).iter().zip(&wanted).all(|(held, gone)| held & !gone == 0))
    }
}
