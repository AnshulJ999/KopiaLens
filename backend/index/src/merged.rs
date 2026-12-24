//! Search with several rows made one: a file that nested sources each hold, or files with the same content.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as Memory};

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::index::Index;
use crate::model::Ids;
use crate::search::{Best, Filter, Page, Sort, Test, blocks};

/// Several rows as one. Dates are places in the index's list of dates.
#[derive(Clone, Debug)]
pub struct Merged {
    /// The row that stands for all: the one backed up last.
    pub row: usize,
    pub folder: u32,
    pub size: u64,
    pub packed: u64,
    pub versions: u32,
    pub first_seen: u32,
    pub last_seen: u32,
    pub latest: bool,
    /// Different paths and sources among the rows that were made one.
    pub paths: u32,
    pub sources: u32,
}

pub struct MergedHits {
    pub total: u64,
    pub rows: Vec<Merged>,
}

/// One row per file: a path on one computer, however many sources hold it. Its size is the newest version's.
pub fn by_file(index: &Index, filter: &Filter, page: Page, stop: &AtomicBool) -> Result<MergedHits> {
    let test = Test::new(index, filter);
    if page.sort == Sort::Path {
        index.path_order();
    }
    let order = |a: &Merged, b: &Merged| in_order(index, page, a, b).then_with(|| by_path(index, a, b));
    let keep = page.offset.saturating_add(page.limit);
    let parts: Vec<(u64, Vec<Merged>)> = blocks(index)
        .into_par_iter()
        .map(|block| {
            let (mut total, mut best) = (0u64, Best::new(keep));
            let mut same: Vec<usize> = vec![];
            for folder in block {
                if stop.load(Memory::Relaxed) {
                    break;
                }
                let mut settle = |same: &mut Vec<usize>| {
                    while let Some(first) = same.first() {
                        let host = &index.sources[index.rows.source.get(*first) as usize].host;
                        let (mine, others): (Vec<usize>, Vec<usize>) = same.iter().partition(|r| index.sources[index.rows.source.get(**r) as usize].host == *host);
                        let mut one = merge(index, folder, &mine);
                        (one.size, one.packed) = (index.size(one.row), index.packed(one.row));
                        total += 1;
                        best.push(one, &order);
                        *same = others;
                    }
                };
                test.folder(folder, |row| {
                    if same.first().is_some_and(|f| index.rows.name[*f] != index.rows.name[row]) {
                        settle(&mut same);
                    }
                    same.push(row);
                });
                settle(&mut same);
            }
            (total, best.finish(&order))
        })
        .collect();
    finish(parts, page, stop, order)
}

/// One row per content, for finding identical files. Contents that tie stand in the order of their ids.
pub fn by_content(index: &Index, filter: &Filter, page: Page, ids: &Ids, stop: &AtomicBool) -> Result<MergedHits> {
    let test = Test::new(index, filter);
    if page.sort == Sort::Path {
        index.path_order();
    }
    let mut found: Vec<(u32, u32, u32)> = blocks(index)
        .into_par_iter()
        .flat_map_iter(|block| {
            let mut here = vec![];
            for folder in block {
                test.folder(folder, |row| here.push((index.rows.object[row], folder, row as u32)));
            }
            here
        })
        .collect();
    if stop.load(Memory::Relaxed) {
        return Err(Error::Cancelled);
    }
    found.par_sort_unstable();
    let order = |a: &Merged, b: &Merged| {
        in_order(index, page, a, b).then_with(|| compare_ids(ids, &index.manifest.letters, index.rows.object[a.row] as usize, index.rows.object[b.row] as usize))
    };
    let keep = page.offset.saturating_add(page.limit);
    // Cut into blocks where the content changes
    const BLOCK: usize = 65_536;
    let mut cuts = vec![0];
    while let Some(at) = cuts.last().copied().filter(|at| *at < found.len()) {
        let goal = (at + BLOCK).min(found.len());
        let object = found[goal - 1].0;
        cuts.push(goal + found[goal..].iter().take_while(|f| f.0 == object).count());
    }
    let parts: Vec<(u64, Vec<Merged>)> = cuts
        .par_windows(2)
        .map(|w| {
            let (mut total, mut best) = (0u64, Best::new(keep));
            for same in found[w[0]..w[1]].chunk_by(|a, b| a.0 == b.0) {
                total += 1;
                best.push(merge_places(index, same), &order);
            }
            (total, best.finish(&order))
        })
        .collect();
    finish(parts, page, stop, order)
}

fn finish(parts: Vec<(u64, Vec<Merged>)>, page: Page, stop: &AtomicBool, order: impl Fn(&Merged, &Merged) -> Ordering) -> Result<MergedHits> {
    if stop.load(Memory::Relaxed) {
        return Err(Error::Cancelled);
    }
    let total = parts.iter().map(|p| p.0).sum();
    let mut all = Best::new(page.offset.saturating_add(page.limit));
    parts.into_iter().flat_map(|p| p.1).for_each(|m| all.push(m, &order));
    Ok(MergedHits { total, rows: all.finish(&order).into_iter().skip(page.offset).collect() })
}

/// The chosen column, then the last backup, newest first.
fn in_order(index: &Index, page: Page, a: &Merged, b: &Merged) -> Ordering {
    let name = |m: &Merged| index.rows.name[m.row];
    let source = |m: &Merged| index.source_rank[index.rows.source.get(m.row) as usize];
    let chosen = match page.sort {
        Sort::Size => a.size.cmp(&b.size),
        Sort::Physical => a.packed.cmp(&b.packed),
        Sort::Path => by_path(index, a, b),
        Sort::Name => name(a).cmp(&name(b)),
        Sort::Extension => {
            let of = &index.extensions().of_name;
            of.get(name(a) as usize).cmp(&of.get(name(b) as usize))
        }
        Sort::Versions => a.versions.cmp(&b.versions),
        Sort::LastSeen => a.last_seen.cmp(&b.last_seen),
        Sort::FirstSeen => a.first_seen.cmp(&b.first_seen),
        Sort::Latest => a.latest.cmp(&b.latest),
        Sort::Source => source(a).cmp(&source(b)),
    };
    (if page.descending { chosen.reverse() } else { chosen }).then(b.last_seen.cmp(&a.last_seen))
}

fn by_path(index: &Index, a: &Merged, b: &Merged) -> Ordering {
    index.compare_paths((a.folder, index.rows.name[a.row]), (b.folder, index.rows.name[b.row]))
}

fn merge(index: &Index, folder: u32, rows: &[usize]) -> Merged {
    let places: Vec<(u32, u32, u32)> = rows.iter().map(|r| (0, folder, *r as u32)).collect();
    merge_places(index, &places)
}

/// `places`: content, folder, and row, in the order of folders and rows.
fn merge_places(index: &Index, places: &[(u32, u32, u32)]) -> Merged {
    let rows = &index.rows;
    let rank = |row: usize| index.source_rank[rows.source.get(row) as usize];
    let mut out = Merged { row: 0, folder: 0, size: 0, packed: 0, versions: 0, first_seen: u32::MAX, last_seen: 0, latest: false, paths: 0, sources: 0 };
    let mut sources: Vec<u32> = Vec::with_capacity(places.len().min(16));
    let mut before = None;
    for (i, (_, folder, row)) in places.iter().enumerate() {
        let (folder, row) = (*folder, *row as usize);
        let last = rows.last_seen.get(row);
        let newer = i == 0 || last > out.last_seen || last == out.last_seen && {
            let path = || index.compare_paths((folder, rows.name[row]), (out.folder, rows.name[out.row]));
            rank(row).cmp(&rank(out.row)).then_with(path) == Ordering::Greater
        };
        if newer {
            (out.row, out.folder, out.last_seen) = (row, folder, last);
        }
        out.size = out.size.max(index.size(row));
        out.packed = out.packed.max(index.packed(row));
        out.versions = out.versions.max(rows.versions.get(row));
        out.first_seen = out.first_seen.min(rows.first_seen.get(row));
        out.latest |= rows.latest[row] != 0;
        if before != Some((folder, rows.name[row])) {
            before = Some((folder, rows.name[row]));
            out.paths += 1;
        }
        if !sources.contains(&rows.source.get(row)) {
            sources.push(rows.source.get(row));
        }
    }
    out.sources = sources.len() as u32;
    out
}

/// Two ids in the order of their texts.
pub fn compare_ids(ids: &Ids, letters: &[String], a: usize, b: usize) -> Ordering {
    if ids.letters[a] == ids.letters[b] {
        return ids.hash[a * ids.width..(a + 1) * ids.width].cmp(&ids.hash[b * ids.width..(b + 1) * ids.width]);
    }
    ids.text(a, letters).cmp(&ids.text(b, letters))
}
