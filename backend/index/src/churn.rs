//! What brought new data into the repository since a moment: which sources, folders, and types of files.
//!
//! New is a content that wasn't at its path before. A file that is new altogether counts with all its
//! contents; an old one with those that came after the moment. Bytes are counted per path, so that data two
//! files share is charged to both; [`Churn::distinct`] is what the repository really grew by.

use std::sync::atomic::AtomicBool;

use ahash::HashMap;

use crate::error::Result;
use crate::index::{Index, SHARE_DEPTH};
use crate::scope::Scope;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Grown {
    pub packed: u64,
    pub size: u64,
    pub versions: u64,
    pub files: u64,
}

impl Grown {
    pub fn join(&mut self, o: &Grown) {
        self.packed += o.packed;
        self.size += o.size;
        self.versions += o.versions;
        self.files += o.files;
    }
}

/// Everything of one type in one folder that came from one source.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub source: u32,
    /// The folder at the level that was asked for, or a higher one that holds the files itself.
    pub folder: u32,
    /// A place in the index's list of extensions.
    pub extension: u32,
    pub grown: Grown,
}

pub struct Churn {
    pub parts: Vec<Part>,
    /// Bytes of the new contents, each once.
    pub distinct: u64,
}

/// The folder at a level on the way to another, with network shares counted as one level.
struct Level {
    depth: u32,
    shift: u32,
    shift_until: u32,
    unit: u32,
    unit_end: u32,
}

impl Level {
    fn new(depth: u32) -> Self {
        Level { depth, shift: 0, shift_until: 0, unit: 0, unit_end: 0 }
    }

    /// Folders have to be asked about in their order.
    fn of(&mut self, index: &Index, folder: u32) -> u32 {
        if folder >= self.shift_until {
            self.shift = if index.on_a_share(folder) { SHARE_DEPTH - 1 } else { 0 };
            self.shift_until = index.ancestor_at(folder, 1).map_or(folder + 1, |top| index.paths.end[top as usize]);
        }
        if folder >= self.unit_end || folder < self.unit {
            let depth = u16::try_from(self.depth.saturating_add(self.shift)).unwrap_or(u16::MAX);
            (self.unit, self.unit_end) = match index.ancestor_at(folder, depth) {
                Some(above) => (above, index.paths.end[above as usize]),
                None => (folder, folder + 1),
            };
        }
        self.unit
    }
}

/// New data since a moment (microseconds since 1970, UTC), in the folders of a scope.
pub fn since(index: &Index, scope: &Scope, moment: i64, depth: u32, stop: &AtomicBool) -> Result<Churn> {
    let first = index.first_there()?;
    let rows = &index.rows;
    // Dates are sorted, so a moment is a place among them
    let from = rows.dates.partition_point(|d| *d < moment) as u32;
    let extensions = index.extensions();
    let parts = scope.blocks(index, stop, |area, block| {
        let mut parts: HashMap<(u32, u32, u32), Grown> = HashMap::default();
        let mut objects: Vec<u32> = vec![];
        let mut level = Level::new(depth);
        for folder in block {
            if index.files_in(folder).is_empty() {
                continue;
            }
            let unit = level.of(index, folder);
            for row in index.files_in(folder).filter(|r| area.holds(index, *r)) {
                let contents = rows.contents(row);
                let is_new = rows.first_seen.get(row) >= from;
                if !is_new && contents.len() == 1 {
                    continue;
                }
                let there = |i: usize| first.get(rows, row, i);
                let oldest = (0..contents.len()).map(there).min().unwrap_or(0);
                let mut grown = Grown::default();
                for (_, object) in contents.iter().enumerate().filter(|(i, _)| is_new || there(*i) >= from && there(*i) > oldest) {
                    grown.packed += index.packed_of(*object);
                    grown.size += index.contents.size.get(*object as usize);
                    grown.versions += 1;
                    objects.push(*object);
                }
                if grown.versions > 0 {
                    grown.files = 1;
                    parts.entry((rows.source.get(row), unit, extensions.of_name.get(rows.name[row] as usize))).or_default().join(&grown);
                }
            }
        }
        objects.sort_unstable();
        objects.dedup();
        (parts, objects)
    })?;
    let mut all: HashMap<(u32, u32, u32), Grown> = HashMap::default();
    let mut is_new = vec![false; index.contents.size.len()];
    for (parts, objects) in parts {
        parts.into_iter().for_each(|(key, grown)| all.entry(key).or_default().join(&grown));
        objects.into_iter().for_each(|o| is_new[o as usize] = true);
    }
    Ok(Churn {
        parts: all.into_iter().map(|((source, folder, extension), grown)| Part { source, folder, extension, grown }).collect(),
        distinct: is_new.iter().enumerate().filter(|(_, new)| **new).map(|(o, _)| index.packed_of(o as u32)).sum(),
    })
}

/// Sizes of what the newest snapshots hold: as the files have them, and as they are stored.
pub type Now = (u64, u64);

/// What sources, folders at a level, and types of files hold now.
#[derive(Default)]
pub struct Holding {
    pub sources: HashMap<u32, Now>,
    pub folders: HashMap<u32, Now>,
    pub extensions: HashMap<u32, Now>,
}

pub fn now(index: &Index, depth: u32, stop: &AtomicBool) -> Result<Holding> {
    let extensions = index.extensions();
    let rows = &index.rows;
    let parts = Scope::top(index).blocks(index, stop, |_, block| {
        let mut out = Holding::default();
        let mut level = Level::new(depth);
        for folder in block {
            if index.files_in(folder).is_empty() {
                continue;
            }
            let unit = level.of(index, folder);
            for row in index.files_in(folder).filter(|r| rows.latest[*r] != 0) {
                let mine = (index.size(row), index.packed(row));
                add(&mut out.sources, rows.source.get(row), mine);
                add(&mut out.folders, unit, mine);
                add(&mut out.extensions, extensions.of_name.get(rows.name[row] as usize), mine);
            }
        }
        out
    })?;
    let mut all = Holding::default();
    for part in parts {
        part.sources.into_iter().for_each(|(k, v)| add(&mut all.sources, k, v));
        part.folders.into_iter().for_each(|(k, v)| add(&mut all.folders, k, v));
        part.extensions.into_iter().for_each(|(k, v)| add(&mut all.extensions, k, v));
    }
    Ok(all)
}

fn add(to: &mut HashMap<u32, Now>, key: u32, (size, packed): Now) {
    let sum = to.entry(key).or_default();
    sum.0 += size;
    sum.1 += packed;
}
