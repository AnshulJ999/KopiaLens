//! Sets of files a deletion reaches: by content, by name, by a filter, and the copies outside.

use std::cmp::{Ordering, Reverse};
use std::sync::atomic::AtomicBool;

use ahash::{HashMap, HashSet};
use rayon::prelude::*;

use crate::error::Result;
use crate::index::Index;
use crate::panel::{Whole, whole};
use crate::price::{holders, newest_of};
use crate::scope::{Files, Scope};
use crate::search::Test;

/// One file with its rows: the same path on one computer, in each source that counts.
#[derive(Clone, Debug)]
pub struct FileRows {
    /// In the alphabetical order of their sources.
    pub rows: Vec<usize>,
    /// The newest version's.
    pub size: u64,
    pub packed: u64,
    pub latest: bool,
}

impl FileRows {
    fn new(index: &Index, mut rows: Vec<usize>) -> Self {
        rows.sort_unstable_by_key(|r| index.source_rank[index.rows.source.get(*r) as usize]);
        let newest = newest_of(index, &rows).unwrap_or(rows[0]);
        FileRows { size: index.size(newest), packed: index.packed(newest), latest: rows.iter().any(|r| index.rows.latest[*r] != 0), rows }
    }

    fn rank(&self, index: &Index) -> u32 {
        index.source_rank[index.rows.source.get(self.rows[0]) as usize]
    }

    pub fn path(&self, index: &Index) -> String {
        index.row_path(self.rows[0])
    }

    pub fn sources<'a>(&'a self, index: &'a Index) -> impl Iterator<Item = &'a str> {
        self.rows.iter().map(|r| index.sources[index.rows.source.get(*r) as usize].key.as_str())
    }

    pub fn whole(&self, index: &Index) -> Whole {
        whole(index, self.rows[0])
    }
}

/// Rows in any order put together into files.
pub fn as_files(index: &Index, rows: Vec<usize>) -> Vec<FileRows> {
    let mut by: HashMap<Whole, Vec<usize>> = HashMap::default();
    rows.into_iter().for_each(|r| by.entry(whole(index, r)).or_default().push(r));
    by.into_values().map(|rows| FileRows::new(index, rows)).collect()
}

fn by_path(index: &Index, a: &FileRows, b: &FileRows) -> Ordering {
    crate::panel::by_path(index, a.rows[0], b.rows[0])
}

/// By first source, then by path.
pub fn by_source(index: &Index, a: &FileRows, b: &FileRows) -> Ordering {
    a.rank(index).cmp(&b.rank(index)).then_with(|| by_path(index, a, b))
}

/// The ones that take the most first, then the largest, then by source and path.
pub fn largest_first(index: &Index, a: &FileRows, b: &FileRows) -> Ordering {
    (Reverse(a.packed), Reverse(a.size)).cmp(&(Reverse(b.packed), Reverse(b.size))).then_with(|| by_source(index, a, b))
}

/// Every file in some sources that has one of these names, exactly as written.
pub fn named(index: &Index, names: &[String], sources: &[bool]) -> Vec<FileRows> {
    let wanted: HashSet<u32> = names.iter().filter_map(|n| index.names.find(n)).collect();
    if wanted.is_empty() {
        return vec![];
    }
    let mut is_wanted = vec![false; index.names.len()];
    wanted.iter().for_each(|n| is_wanted[*n as usize] = true);
    let rows: Vec<usize> = (0..index.rows.name.len())
        .into_par_iter()
        .with_min_len(65_536)
        .filter(|r| is_wanted[index.rows.name[*r] as usize] && sources[index.rows.source.get(*r) as usize])
        .collect();
    as_files(index, rows)
}

/// Every row in its source's newest snapshot whose file has one of these names, given in lower case.
pub fn latest_called(index: &Index, names: &[String]) -> Vec<usize> {
    let wanted: Vec<bool> = (0..index.names.len() as u32).into_par_iter().map(|n| names.iter().any(|w| w == index.names.folded(n))).collect();
    if !wanted.contains(&true) {
        return vec![];
    }
    (0..index.rows.name.len()).into_par_iter().with_min_len(65_536).filter(|r| wanted[index.rows.name[*r] as usize] && index.rows.latest[*r] != 0).collect()
}

/// Every file that holds one of these objects in any version. `sources`: only those rows count.
pub fn with_contents(index: &Index, objects: &[u32], sources: Option<&[bool]>) -> Vec<FileRows> {
    let mut rows: Vec<usize> = holders(index, objects).into_iter().map(|h| h.1 as usize).filter(|r| sources.is_none_or(|ok| ok[index.rows.source.get(*r) as usize])).collect();
    rows.sort_unstable();
    rows.dedup();
    as_files(index, rows)
}

/// Sources that hold one of these objects in any version, by number.
pub fn sources_with(index: &Index, objects: &[u32]) -> Vec<usize> {
    let mut found = vec![false; index.sources.len()];
    holders(index, objects).into_iter().for_each(|(_, r)| found[index.rows.source.get(r as usize) as usize] = true);
    let mut out: Vec<usize> = (0..found.len()).filter(|s| found[*s]).collect();
    out.sort_unstable_by_key(|s| index.source_rank[*s]);
    out
}

/// Identical copies: files that hold an object of these rows but are none of them, the ones that take the most
/// first. A file that another source holds among the rows is the same file and no copy.
pub fn copies_outside(index: &Index, rows: &[usize], sources: Option<&[bool]>, all_versions: bool) -> Vec<FileRows> {
    let inside: HashSet<usize> = rows.iter().copied().collect();
    let own: HashSet<Whole> = rows.iter().map(|r| whole(index, *r)).collect();
    let mut objects: Vec<u32> =
        if all_versions { rows.iter().flat_map(|r| index.contents_of(*r)).copied().collect() } else { rows.iter().map(|r| index.rows.object[*r]).collect() };
    objects.sort_unstable();
    objects.dedup();
    let mut found: Vec<usize> = holders(index, &objects)
        .into_iter()
        .map(|h| h.1 as usize)
        .filter(|r| !inside.contains(r) && !own.contains(&whole(index, *r)) && sources.is_none_or(|ok| ok[index.rows.source.get(*r) as usize]))
        .collect();
    found.sort_unstable();
    found.dedup();
    let mut files = as_files(index, found);
    files.par_sort_unstable_by(|a, b| {
        (Reverse(a.packed), Reverse(a.size)).cmp(&(Reverse(b.packed), Reverse(b.size))).then_with(|| by_path(index, a, b)).then(a.rank(index).cmp(&b.rank(index)))
    });
    files
}

/// Every file in a scope that passes, the ones that take the most first.
pub fn matching(index: &Index, scope: &Scope, test: &Test, stop: &AtomicBool) -> Result<Vec<FileRows>> {
    let parts = scope.blocks(index, stop, |area, block| {
        let mut out = vec![];
        let mut files = Files::new(index);
        let mut add = |rows: &[usize]| out.push(FileRows::new(index, rows.to_vec()));
        for folder in block {
            test.folder(folder, |row| {
                if area.holds(index, row) {
                    files.push(row, &mut add);
                }
            });
            files.finish(&mut add);
        }
        out
    })?;
    let mut all: Vec<FileRows> = parts.into_iter().flatten().collect();
    all.par_sort_unstable_by(|a, b| largest_first(index, a, b));
    Ok(all)
}
