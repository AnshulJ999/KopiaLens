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

///
/// It stays open on a screen for a while, so it takes what it needs from the index and doesn't hold on to it.
pub struct Plan {
    rows: usize,
    words: usize,
    /// The rows that hold each (source, object) pair, a bit per row.
    held: Vec<u64>,
    /// Pairs another path, or another source, holds too: they stay whatever is ticked.
    stays: Vec<bool>,
    /// The objects of those, sorted.
    elsewhere: Vec<u32>,
    /// Where each content's part of `uses` begins; one more than there are contents.
    first: Vec<u32>,
    /// The pairs that use each content.
    uses: Vec<u32>,
    packed: Vec<u32>,
    /// Whether nothing outside the pairs uses the content.
    is_ours: Vec<bool>,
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

        let mut uses: Vec<(u32, u32)> = vec![];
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
        let (mut first, mut packed, mut is_ours) = (vec![0], vec![], vec![]);
        for same in uses.chunk_by(|a, b| a.0 == b.0) {
            first.push(first.last().copied().unwrap_or(0) + same.len() as u32);
            packed.push(index.contents.packed[same[0].0 as usize]);
            // Pairs from the rows are sorted by source, and so are the uses of one content by them
            let mut sources: Vec<u32> = same.iter().map(|u| all[u.1 as usize].0).collect();
            sources.dedup();
            is_ours.push(is_freed(index, same[0].0, sources.len() as u32, same.len() as u32));
        }
        let mut elsewhere: Vec<u32> = all.iter().zip(&stays).filter(|(_, stays)| **stays).map(|(pair, _)| pair.1).collect();
        elsewhere.sort_unstable();
        elsewhere.dedup();
        Ok(Plan { rows: rows.len(), words, held, stays, elsewhere, first, uses: uses.into_iter().map(|u| u.1).collect(), packed, is_ours, unknown })
    }

    /// Bytes held, roughly.
    pub fn bytes(&self) -> usize {
        self.held.len() * 8 + self.stays.len() + (self.elsewhere.len() + self.first.len() + self.uses.len() + self.packed.len()) * 4 + self.is_ours.len()
    }

    /// Each content's size, whether nobody else uses it, and the pairs that do.
    fn contents(&self) -> impl Iterator<Item = (u64, bool, &[u32])> {
        self.first.windows(2).zip(self.packed.iter().zip(&self.is_ours)).map(|(w, (packed, ours))| (*packed as u64, *ours, &self.uses[w[0] as usize..w[1] as usize]))
    }

    fn set(&self, pair: usize) -> &[u64] {
        &self.held[pair * self.words..(pair + 1) * self.words]
    }

    /// Whether another path or source holds an object as well.
    pub fn is_elsewhere(&self, object: u32) -> bool {
        self.elsewhere.binary_search(&object).is_ok()
    }

    /// Bytes all rows' contents take together.
    pub fn stored(&self) -> u64 {
        self.contents().filter(|(_, _, pairs)| pairs.iter().any(|p| self.set(*p as usize).iter().any(|w| *w != 0))).map(|c| c.0).sum()
    }

    /// What each row gives back when it alone is removed.
    pub fn alone(&self) -> Vec<u64> {
        let mut out = vec![0; self.rows];
        // A content comes back with a row only if that row is the one that holds all pairs using it
        let only_row = |pair: usize| -> Option<usize> {
            let set = self.set(pair);
            (set.iter().map(|w| w.count_ones()).sum::<u32>() == 1).then(|| set.iter().position(|w| *w != 0).map(|w| w * 64 + set[w].trailing_zeros() as usize)).flatten()
        };
        for (packed, _, pairs) in self.contents().filter(|c| c.1) {
            let first = pairs.first().and_then(|p| only_row(*p as usize));
            if let Some(row) = first.filter(|_| pairs.iter().all(|p| !self.stays[*p as usize] && only_row(*p as usize) == first)) {
                out[row] += packed;
            }
        }
        out
    }

    /// What removing these rows together gives back.
    pub fn freed(&self, removed: &[usize]) -> u64 {
        let mut wanted = vec![0u64; self.words];
        removed.iter().filter(|r| **r < self.rows).for_each(|r| wanted[r / 64] |= 1 << (r % 64));
        let goes = |pair: usize| !self.stays[pair] && self.set(pair).iter().zip(&wanted).all(|(held, gone)| held & !gone == 0);
        self.contents().filter(|(_, is_ours, pairs)| *is_ours && pairs.iter().all(|p| goes(*p as usize))).map(|c| c.0).sum()
    }
}
