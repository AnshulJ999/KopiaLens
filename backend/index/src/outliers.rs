//! Old versions of big files that would each give back the most space if they alone were removed.

use std::cmp::Reverse;
use std::sync::atomic::AtomicBool;

use rayon::prelude::*;

use crate::error::Result;
use crate::index::Index;
use crate::scope::Scope;

/// A version that isn't its file's newest and stands at a single path.
pub struct Outlier {
    /// The file's row in the first of the sources that hold the version.
    pub row: usize,
    pub folder: u32,
    pub object: u32,
    /// When this version first was there, in microseconds since 1970.
    pub first: i64,
    pub size: u64,
    /// How many versions the file has that are made of several pieces.
    pub versions: u32,
    pub freed: u64,
}

/// Only files cut into pieces are looked at: versions of those share most of what they are made of, so the
/// few that share little stand out. The ones that give back the most come first.
pub fn outliers(index: &Index, limit: usize, stop: &AtomicBool) -> Result<Vec<Outlier>> {
    let splits = &index.contents.splits;
    let mut is_split = vec![false; index.contents.size.len()];
    splits.object[..splits.first_folder as usize].iter().for_each(|o| is_split[*o as usize] = true);
    let first_there = index.first_there()?;
    let rows = &index.rows;

    struct Version {
        object: u32,
        folder: u32,
        row: usize,
        first: u32,
        holders: u32,
        versions: u32,
        is_newest: bool,
    }
    let parts: Vec<Vec<Version>> = Scope::top(index).blocks(index, stop, |_, block| {
        let mut out = vec![];
        // The object, its row, and when it first was there
        let mut here: Vec<(u32, u32, usize, u32)> = vec![];
        for folder in block {
            let all: Vec<usize> = index.files_in(folder).collect();
            for file in all.chunk_by(|a, b| rows.name[*a] == rows.name[*b]) {
                here.clear();
                for row in file {
                    let versions = rows.contents_of[*row] as usize..rows.contents_of[*row + 1] as usize;
                    here.extend(versions.filter(|v| is_split[rows.contents[*v] as usize]).map(|v| (rows.contents[v], rows.source.get(*row), *row, first_there.get(v))));
                }
                here.sort_unstable();
                let versions = here.chunk_by(|a, b| a.0 == b.0).count() as u32;
                if versions == 0 {
                    continue;
                }
                for same in here.chunk_by(|a, b| a.0 == b.0) {
                    let object = same[0].0;
                    out.push(Version {
                        object,
                        folder,
                        row: same[0].2,
                        first: same.iter().map(|s| s.3).min().unwrap_or(0),
                        holders: same.len() as u32,
                        versions,
                        is_newest: file.iter().any(|r| rows.object[*r] == object),
                    });
                }
            }
        }
        out
    })?;
    let mut all: Vec<Version> = parts.into_iter().flatten().collect();
    all.par_sort_unstable_by_key(|v| v.object);
    let mut out: Vec<Outlier> = all
        .chunk_by(|a, b| a.object == b.object)
        .filter_map(|paths| match paths {
            [v] if v.versions > 1 && !v.is_newest => Some(v),
            _ => None,
        })
        .filter_map(|v| {
            let c = &index.contents;
            let is_alone = |p: &&u32| c.sources.get(**p as usize) <= v.holders && c.pairs.get(**p as usize) <= v.holders;
            let freed: u64 = splits.of_file(v.object)?.iter().filter(is_alone).map(|p| c.packed[*p as usize] as u64).sum();
            (freed > 0).then(|| Outlier {
                row: v.row,
                folder: v.folder,
                object: v.object,
                first: rows.dates[v.first as usize],
                size: c.size[v.object as usize],
                versions: v.versions,
                freed,
            })
        })
        .collect();
    out.sort_unstable_by_key(|o| (Reverse(o.freed), o.folder, o.row, o.object));
    out.truncate(limit);
    Ok(out)
}
