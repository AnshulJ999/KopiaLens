//! Finding files: by text, size, date, and everything else the Search page can ask for.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering as Memory};

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::index::Index;
use crate::price::{Holding, frees, is_freed, stored};
use crate::scope::blocks;
use crate::text::{Entered, Pattern, lower};
use crate::typed::{Condition, Typed, What};

/// What a file has to be like. Everything left at its default lets every file through.
#[derive(Default, Clone, Debug)]
pub struct Filter {
    pub typed: Typed,
    pub deleted_only: bool,
    pub latest_only: bool,
    pub min_size: u64,
    pub max_size: u64,
    /// Source keys; unknown ones hold nothing.
    pub sources: Option<Vec<String>>,
    pub extensions: Vec<String>,
    pub without_extensions: Vec<String>,
    /// Microseconds since 1970: last backed up between these, first backed up since.
    pub seen_from: Option<i64>,
    pub seen_to: Option<i64>,
    pub first_from: Option<i64>,
    pub min_versions: u32,
    /// Only contents that stand at this many different paths.
    pub at_paths: u32,
}

/// A filter made ready for one index: a yes or no per name and per folder, looked up for each file.
pub struct Test<'a> {
    index: &'a Index,
    filter: &'a Filter,
    name: Option<Vec<bool>>,
    sources: Option<Vec<bool>>,
    spread: Option<Vec<bool>>,
    /// What was typed. Every group has to hold, and one of its leaves is enough for that.
    groups: Vec<Vec<Leaf>>,
    /// Texts that can begin in a folder's path and end in the file's name.
    across: Vec<Pattern>,
}

/// One condition. `not` turns it around.
struct Leaf {
    not: bool,
    is: Is,
}

enum Is {
    /// Which names fit, and for a text anywhere in the path, which folders lie below one of them.
    Named {
        names: Vec<bool>,
        folders: Option<Vec<bool>>,
    },
    /// The number of a text in `across`.
    Across(usize),
    Size(u64, u64),
    Versions(u32, u32),
    Deleted,
    LastSeen(i64, i64),
    FirstSeen(i64, i64),
    /// By content.
    Spread(Vec<bool>),
}

pub fn split_extensions(list: &str) -> Vec<String> {
    list.split(',').map(str::trim).filter(|e| !e.is_empty()).map(|e| lower(e).trim_start_matches('.').to_owned()).collect()
}

/// Which names have an extension that is wanted.
fn with_extension(index: &Index, is_wanted: impl Fn(&String) -> bool) -> Vec<bool> {
    let e = index.extensions();
    let good: Vec<bool> = e.all.iter().map(is_wanted).collect();
    (0..e.of_name.len()).into_par_iter().map(|n| good[e.of_name.get(n) as usize]).collect()
}

fn with_text(index: &Index, pattern: &Pattern) -> Vec<bool> {
    (0..index.names.len() as u32).into_par_iter().with_min_len(4096).map(|n| pattern.matches(index.names.folded(n))).collect()
}

/// Which folders have one of these names, or lie in one that has.
fn below(index: &Index, names: &[bool]) -> Vec<bool> {
    let mut folders = vec![false; index.path_count()];
    for p in 0..folders.len() {
        let above = index.paths.parent[p];
        folders[p] = names[index.paths.name[p] as usize] || folders.get(above as usize).copied().unwrap_or(false);
    }
    folders
}

impl<'a> Test<'a> {
    pub fn new(index: &'a Index, filter: &'a Filter) -> Test<'a> {
        let name = (!filter.extensions.is_empty() || !filter.without_extensions.is_empty())
            .then(|| with_extension(index, |x| (filter.extensions.is_empty() || filter.extensions.contains(x)) && !filter.without_extensions.contains(x)));
        let mut across = vec![];
        let mut leaf = |c: &Condition| Leaf {
            not: c.not,
            is: match &c.what {
                What::Path(text) => {
                    let pattern = Pattern::new(text);
                    if pattern.spans(&['\\', '/']) {
                        across.push(pattern);
                        Is::Across(across.len() - 1)
                    } else {
                        let names = with_text(index, &pattern);
                        Is::Named { folders: Some(below(index, &names)), names }
                    }
                }
                What::Name(text) => Is::Named { names: with_text(index, &Pattern::new(text)), folders: None },
                What::Extension(all) => Is::Named { names: with_extension(index, |x| all.contains(x)), folders: None },
                What::Size(least, most) => Is::Size(*least, *most),
                What::Versions(least, most) => Is::Versions(*least, *most),
                What::Deleted => Is::Deleted,
                What::LastSeen(from, to) => Is::LastSeen(*from, *to),
                What::FirstSeen(from, to) => Is::FirstSeen(*from, *to),
                What::Paths(least) => Is::Spread(contents_at_paths(index, *least)),
            },
        };
        let groups = filter.typed.groups.iter().map(|group| group.iter().map(&mut leaf).collect()).collect();
        let sources = filter.sources.as_ref().map(|keys| index.sources.iter().map(|s| keys.contains(&s.key)).collect());
        let spread = (filter.at_paths > 1).then(|| contents_at_paths(index, filter.at_paths));
        Test { index, filter, name, sources, spread, groups, across }
    }

    /// Everything but what was typed.
    fn fits(&self, row: usize) -> bool {
        let (rows, f) = (&self.index.rows, self.filter);
        let object = rows.object[row] as usize;
        !(f.deleted_only && rows.latest[row] != 0)
            && !(f.latest_only && rows.latest[row] == 0)
            && self.name.as_ref().is_none_or(|ok| ok[rows.name[row] as usize])
            && self.sources.as_ref().is_none_or(|ok| ok[rows.source.get(row) as usize])
            && (f.min_size == 0 || self.index.size(row) >= f.min_size)
            && (f.max_size == 0 || self.index.size(row) <= f.max_size)
            && f.seen_from.is_none_or(|t| self.index.last_seen(row) >= t)
            && f.seen_to.is_none_or(|t| self.index.last_seen(row) <= t)
            && f.first_from.is_none_or(|t| self.index.first_seen(row) >= t)
            && (f.min_versions == 0 || rows.versions(row) >= f.min_versions)
            && self.spread.as_ref().is_none_or(|ok| ok[object])
    }

    /// Whether a leaf holds for a file. `hits`: which of the texts in `across` stand in its path.
    fn holds(&self, leaf: &Leaf, path: u32, row: usize, hits: &[bool]) -> bool {
        let (index, rows) = (self.index, &self.index.rows);
        let is = match &leaf.is {
            Is::Named { names, folders } => names[rows.name[row] as usize] || folders.as_ref().is_some_and(|f| f[path as usize]),
            Is::Across(text) => hits[*text],
            Is::Size(least, most) => (*least..=*most).contains(&index.size(row)),
            Is::Versions(least, most) => (*least..=*most).contains(&rows.versions(row)),
            Is::Deleted => rows.latest[row] == 0,
            Is::LastSeen(from, to) => (*from..=*to).contains(&index.last_seen(row)),
            Is::FirstSeen(from, to) => (*from..=*to).contains(&index.first_seen(row)),
            Is::Spread(ok) => ok[rows.object[row] as usize],
        };
        is != leaf.not
    }

    /// Calls `found` for every file directly in this folder that fits.
    pub fn folder(&self, path: u32, mut found: impl FnMut(usize)) {
        let files = self.index.files_in(path);
        if files.is_empty() {
            return;
        }
        // A text in the folder's own path answers for all of its files
        let by_folder = |leaf: &Leaf| matches!(&leaf.is, Is::Named { folders: Some(f), .. } if f[path as usize]).then_some(!leaf.not);
        if self.groups.iter().any(|g| g.iter().all(|l| by_folder(l) == Some(false))) {
            return;
        }
        if self.groups.iter().all(|g| g.iter().any(|l| by_folder(l) == Some(true))) {
            files.filter(|r| self.fits(*r)).for_each(found);
            return;
        }
        let rows = &self.index.rows;
        if self.across.is_empty() {
            files.filter(|r| self.groups.iter().all(|g| g.iter().any(|l| self.holds(l, path, *r, &[]))) && self.fits(*r)).for_each(found);
            return;
        }
        let mut folder = lower(&self.index.folder_path(path));
        folder.push(self.index.separator(path));
        let entered: Vec<Entered> = self.across.iter().map(|p| p.enter(&folder)).collect();
        let (mut buffer, mut hits, mut last) = (vec![], vec![false; entered.len()], None);
        for r in files {
            let name = rows.name[r];
            if last != Some(name) {
                last = Some(name);
                hits.iter_mut().zip(&entered).for_each(|(hit, e)| *hit = e.matches(self.index.names.folded(name), &mut buffer));
            }
            if self.groups.iter().all(|g| g.iter().any(|l| self.holds(l, path, r, &hits))) && self.fits(r) {
                found(r);
            }
        }
    }
}

/// Which contents stand at this many different paths, counting each file's newest version.
fn contents_at_paths(index: &Index, at_least: u32) -> Vec<bool> {
    let counts: Vec<AtomicU32> = (0..index.contents.size.len()).map(|_| AtomicU32::new(0)).collect();
    everywhere(index).into_par_iter().for_each(|block| {
        let mut here: Vec<u32> = vec![];
        for path in block {
            let files = index.files_in(path);
            for file in index.rows.name[files.clone()].chunk_by(|a, b| a == b).scan(files.start, |at, same| {
                let from = *at;
                *at += same.len();
                Some(from..*at)
            }) {
                here.clear();
                here.extend_from_slice(&index.rows.object[file]);
                here.sort_unstable();
                here.dedup();
                here.iter().for_each(|o| {
                    counts[*o as usize].fetch_add(1, Memory::Relaxed);
                });
            }
        }
    });
    counts.into_iter().map(|c| c.into_inner() >= at_least).collect()
}

/// All folders in runs of about as many files each.
pub fn everywhere(index: &Index) -> Vec<std::ops::Range<u32>> {
    blocks(index, 0..index.path_count() as u32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Size,
    Physical,
    Path,
    Name,
    Extension,
    Versions,
    LastSeen,
    FirstSeen,
    Latest,
    Source,
    /// Bytes all versions of the row take.
    Stored,
    /// Bytes that come back when the file is removed from every source of its computer.
    Freed,
}

impl Sort {
    pub fn named(text: &str) -> Option<Sort> {
        Some(match text {
            "size" => Sort::Size,
            "physical" => Sort::Physical,
            "full_path" => Sort::Path,
            "name" => Sort::Name,
            "ext" => Sort::Extension,
            "versions" => Sort::Versions,
            "last_seen" => Sort::LastSeen,
            "first_seen" => Sort::FirstSeen,
            "in_latest" => Sort::Latest,
            "source" => Sort::Source,
            "stored" => Sort::Stored,
            "frees" => Sort::Freed,
            _ => return None,
        })
    }
}

/// Which part of a sorted list is wanted.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    pub sort: Sort,
    pub descending: bool,
    pub offset: usize,
    pub limit: usize,
}

pub struct Hits {
    pub total: u64,
    /// Row numbers, in order.
    pub rows: Vec<usize>,
}

/// Makes the tables a sort looks things up in, before the work is shared out.
pub fn prepare(index: &Index, sort: Sort) {
    match sort {
        Sort::Path => {
            index.path_order();
        }
        Sort::Extension => {
            index.extensions();
        }
        _ => {}
    }
}

/// Every file of every source that fits, one page of them in order. Files equal in the chosen column
/// stand by last backup, newest first, then by source and path.
pub fn files(index: &Index, filter: &Filter, page: Page, stop: &AtomicBool) -> Result<Hits> {
    let test = Test::new(index, filter);
    let keep = page.offset.saturating_add(page.limit);
    let space = Space::for_sort(index, page.sort);
    let value = |folder: u32, row: usize| -> Option<u64> {
        Some(match page.sort {
            Sort::Stored | Sort::Freed => return space.of(folder, row),
            Sort::Size => index.size(row),
            Sort::Physical => index.packed(row),
            Sort::Name => index.rows.name[row] as u64,
            Sort::Extension => index.extensions().of_name.get(index.rows.name[row] as usize) as u64,
            Sort::Versions => index.rows.versions(row) as u64,
            Sort::LastSeen => index.rows.last_seen.get(row) as u64,
            Sort::FirstSeen => index.rows.first_seen.get(row) as u64,
            Sort::Latest => index.rows.latest[row] as u64,
            Sort::Source => index.source_rank[index.rows.source.get(row) as usize] as u64,
            Sort::Path => 0,
        })
    };
    prepare(index, page.sort);
    let order = |a: &Hit, b: &Hit| -> Ordering {
        let path = || index.compare_paths((a.folder, index.rows.name[a.row]), (b.folder, index.rows.name[b.row]));
        let chosen = if page.sort == Sort::Path { path() } else { compare_known(a.value, b.value, page.descending) };
        (if page.descending && page.sort == Sort::Path { chosen.reverse() } else { chosen })
            .then_with(|| index.rows.last_seen.get(b.row).cmp(&index.rows.last_seen.get(a.row)))
            .then_with(|| index.source_rank[index.rows.source.get(a.row) as usize].cmp(&index.source_rank[index.rows.source.get(b.row) as usize]))
            .then_with(path)
    };
    let parts: Vec<(u64, Vec<Hit>)> = everywhere(index)
        .into_par_iter()
        .map(|block| {
            let (mut total, mut best) = (0u64, Best::new(keep));
            if !stop.load(Memory::Relaxed) {
                for folder in block {
                    test.folder(folder, |row| {
                        total += 1;
                        best.push(Hit { value: value(folder, row), row, folder }, &order);
                    });
                }
            }
            (total, best.finish(&order))
        })
        .collect();
    if stop.load(Memory::Relaxed) {
        return Err(Error::Cancelled);
    }
    let total = parts.iter().map(|p| p.0).sum();
    let mut all = Best::new(keep);
    parts.into_iter().flat_map(|p| p.1).for_each(|h| all.push(h, &order));
    Ok(Hits { total, rows: all.finish(&order).into_iter().skip(page.offset).map(|h| h.row).collect() })
}

struct Hit {
    /// `None` when it isn't known; such rows come last in either direction.
    value: Option<u64>,
    row: usize,
    folder: u32,
}

/// Known values in the chosen direction, and the unknown ones after them.
pub fn compare_known(a: Option<u64>, b: Option<u64>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if descending => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        _ => a.is_none().cmp(&b.is_none()),
    }
}

/// What rows take over all versions, or give back, worked out row by row.
pub struct Space<'a> {
    index: &'a Index,
    /// Only needed for what is given back.
    held: Option<Holding>,
}

impl<'a> Space<'a> {
    pub fn for_sort(index: &'a Index, sort: Sort) -> Self {
        Space { index, held: (sort == Sort::Freed).then(|| Holding::of(index)) }
    }

    pub fn of(&self, folder: u32, row: usize) -> Option<u64> {
        let Some(held) = &self.held else { return stored(self.index, row) };
        let index = self.index;
        let computer = |r: usize| index.computer[index.rows.source.get(r) as usize];
        // The file's other rows stand beside this one
        let name = index.rows.name[row];
        let files = index.files_in(folder);
        let first = (files.start..row).rev().take_while(|r| index.rows.name[*r] == name).last().unwrap_or(row);
        let last = (row..files.end).take_while(|r| index.rows.name[*r] == name).last().unwrap_or(row);
        if first == last
            && let [object] = index.contents_of(row)
            && index.contents.splits.of_file(*object).is_none()
        {
            let goes = held.get(*object) == 1 && is_freed(index, *object, 1, 1);
            return Some(if goes { index.contents.packed[*object as usize] as u64 } else { 0 });
        }
        let rows: Vec<usize> = (first..=last).filter(|r| computer(*r) == computer(row)).collect();
        frees(index, &rows, |o| held.get(o))
    }
}

/// Keeps the first `keep` of any number of items, looking at them in batches.
pub struct Best<T> {
    keep: usize,
    items: Vec<T>,
}

impl<T> Best<T> {
    pub fn new(keep: usize) -> Self {
        Best { keep, items: vec![] }
    }

    pub fn push(&mut self, item: T, order: &impl Fn(&T, &T) -> Ordering) {
        if self.keep == 0 {
            return;
        }
        self.items.push(item);
        if self.items.len() >= self.keep.saturating_mul(2).max(1024) {
            self.trim(order);
        }
    }

    fn trim(&mut self, order: &impl Fn(&T, &T) -> Ordering) {
        if self.items.len() > self.keep {
            self.items.select_nth_unstable_by(self.keep - 1, order);
            self.items.truncate(self.keep);
        }
    }

    pub fn finish(mut self, order: &impl Fn(&T, &T) -> Ordering) -> Vec<T> {
        if self.keep > 0 {
            self.trim(order);
        }
        self.items.sort_unstable_by(order);
        self.items
    }
}

/// How many different paths and sources hold each of these contents as a file's newest version.
pub fn copies(index: &Index, objects: &[u32]) -> ahash::HashMap<u32, (u32, u32)> {
    let mut wanted = vec![false; index.contents.size.len()];
    objects.iter().for_each(|o| wanted[*o as usize] = true);
    let mut found: Vec<(u32, u32, u32, u32)> = everywhere(index)
        .into_par_iter()
        .flat_map_iter(|block| {
            let mut here = vec![];
            for path in block {
                for row in index.files_in(path) {
                    let object = index.rows.object[row];
                    if wanted[object as usize] {
                        here.push((object, path, index.rows.name[row], index.rows.source.get(row)));
                    }
                }
            }
            here
        })
        .collect();
    found.par_sort_unstable();
    let mut out = ahash::HashMap::default();
    for same in found.chunk_by(|a, b| a.0 == b.0) {
        let paths = same.chunk_by(|a, b| (a.1, a.2) == (b.1, b.2)).count() as u32;
        let mut sources: Vec<u32> = same.iter().map(|x| x.3).collect();
        sources.sort_unstable();
        sources.dedup();
        out.insert(same[0].0, (paths, sources.len() as u32));
    }
    out
}
