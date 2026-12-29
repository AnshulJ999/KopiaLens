//! What a typed or clicked path stands for, the files in it, and what they add up to.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering as Memory};

use ahash::HashMap;
use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::index::{Index, SHARE_DEPTH};
use crate::search::Test;
use crate::source::separator_of;
use crate::text::lower;

/// The files a path names: everything in a folder, or one file.
pub struct Scope {
    /// The path without a separator at its end.
    pub base: String,
    /// `None` at the very top, where drives, shares, and `/` stand side by side.
    pub separator: Option<char>,
    pub areas: Vec<Area>,
}

/// A run of folders and what counts in them.
pub struct Area {
    pub folders: Range<u32>,
    /// The sources that count; `None` for all.
    pub sources: Option<Vec<bool>>,
    /// Set when the path named a file: only files of this name directly in the one folder.
    pub file: Option<FileName>,
}

pub struct FileName {
    exact: String,
    folded: String,
}

impl Scope {
    /// Everything there is.
    pub fn top(index: &Index) -> Scope {
        Scope { base: String::new(), separator: None, areas: vec![Area { folders: 0..index.path_count() as u32, sources: None, file: None }] }
    }

    /// A folder and everything below it. A folder no source has files in is no folder.
    pub fn folder(index: &Index, path: &str) -> Scope {
        if path.is_empty() {
            return Scope::top(index);
        }
        let separator = separator_of(path);
        let areas = index
            .find_folder(path)
            .into_iter()
            .filter(|f| index.files_under(f.path).any(|r| f.sources[index.rows.source.get(r) as usize]))
            .map(|f| Area { folders: f.path..index.paths.end[f.path as usize], sources: Some(f.sources), file: None })
            .collect();
        Scope { base: path.trim_end_matches(separator).to_owned(), separator: Some(separator), areas }
    }

    /// A folder, or, when there is none of that name, the file.
    pub fn path(index: &Index, path: &str) -> Scope {
        let mut scope = Scope::folder(index, path);
        if let (true, Some(separator)) = (scope.areas.is_empty(), scope.separator)
            && let Some((parent, name)) = scope.base.rsplit_once(separator)
            && !name.is_empty()
            && (separator == '/' || !parent.is_empty())
        {
            let file = || FileName { exact: name.to_owned(), folded: lower(name) };
            scope.areas = index.find_parts(separator, parent).into_iter().map(|f| Area { folders: f.path..f.path + 1, sources: Some(f.sources), file: Some(file()) }).collect();
        }
        scope
    }

    /// Only the files that lie directly in a folder.
    pub fn directly_in(index: &Index, path: &str) -> Scope {
        let separator = separator_of(path);
        let areas = index.find_folder(path).into_iter().map(|f| Area { folders: f.path..f.path + 1, sources: Some(f.sources), file: None }).collect();
        Scope { base: path.trim_end_matches(separator).to_owned(), separator: Some(separator), areas }
    }

    pub fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }

    /// Runs `work` over all folders in blocks, on all threads, and returns the results in order.
    pub fn blocks<T: Send>(&self, index: &Index, stop: &AtomicBool, work: impl Fn(&Area, Range<u32>) -> T + Sync) -> Result<Vec<T>> {
        let all: Vec<(&Area, Range<u32>)> = self.areas.iter().flat_map(|a| blocks(index, a.folders.clone()).into_iter().map(move |b| (a, b))).collect();
        let out: Vec<Option<T>> = all.into_par_iter().map(|(area, block)| (!stop.load(Memory::Relaxed)).then(|| work(area, block))).collect();
        out.into_iter().collect::<Option<_>>().ok_or(Error::Cancelled)
    }
}

impl Area {
    pub fn holds(&self, index: &Index, row: usize) -> bool {
        let source = index.rows.source.get(row) as usize;
        self.sources.as_ref().is_none_or(|ok| ok[source]) && self.file.as_ref().is_none_or(|f| f.is(index, row))
    }
}

impl FileName {
    fn is(&self, index: &Index, row: usize) -> bool {
        let name = index.rows.name[row];
        if index.sources[index.rows.source.get(row) as usize].case_sensitive { index.names.get(name) == self.exact } else { index.names.folded(name) == self.folded }
    }
}

/// Folders in runs of about as many files each, for sharing the work out.
pub fn blocks(index: &Index, folders: Range<u32>) -> Vec<Range<u32>> {
    const FILES: u32 = 32_768;
    let first = &index.rows.first_of;
    let (mut out, mut from) = (vec![], folders.start);
    while from < folders.end {
        let goal = first[from as usize].saturating_add(FILES);
        let to = (first.partition_point(|f| *f < goal) as u32).clamp(from + 1, folders.end);
        out.push(from..to);
        from = to;
    }
    out
}

/// What counts as one file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Per {
    /// Each source's own.
    Source,
    /// A path on one computer, whichever sources hold it.
    Computer,
    /// A path, on whichever computer.
    Path,
}

/// One file, made of the rows that count as it. Its size is that of the row backed up last; of everything else the
/// largest value of any of them stands for it.
#[derive(Clone, Copy, Debug)]
pub struct File {
    pub folder: u32,
    pub name: u32,
    pub size: u64,
    pub packed: u64,
    pub versions: u32,
    /// Places in the index's list of dates.
    pub first_seen: u32,
    pub last_seen: u32,
    pub latest: bool,
    /// The first of its sources in alphabetical order.
    pub source_rank: u32,
    /// The source its size is from.
    sized_by: u32,
}

/// Puts rows that come in the index's order together into files.
pub struct Merger<'a> {
    index: &'a Index,
    per: Per,
    at: (u32, u32),
    open: Vec<(u32, File)>,
}

impl<'a> Merger<'a> {
    pub fn new(index: &'a Index, per: Per) -> Self {
        Merger { index, per, at: (0, 0), open: vec![] }
    }

    pub fn push(&mut self, folder: u32, row: usize, done: &mut impl FnMut(&File)) {
        let rows = &self.index.rows;
        let source = rows.source.get(row);
        let here = (folder, rows.name[row]);
        if here != self.at {
            self.finish(done);
            self.at = here;
        }
        let one = File {
            folder,
            name: here.1,
            size: self.index.size(row),
            packed: self.index.packed(row),
            versions: rows.versions(row),
            first_seen: rows.first_seen.get(row),
            last_seen: rows.last_seen.get(row),
            latest: rows.latest[row] != 0,
            source_rank: self.index.source_rank[source as usize],
            sized_by: self.index.source_rank[source as usize],
        };
        let owner = match self.per {
            Per::Source => return done(&one),
            Per::Computer => self.index.computer[source as usize],
            Per::Path => 0,
        };
        match self.open.iter_mut().find(|(o, _)| *o == owner) {
            Some((_, f)) => {
                // The same choice as `newest_of`
                if (one.last_seen, one.sized_by) > (f.last_seen, f.sized_by) {
                    (f.size, f.packed, f.sized_by) = (one.size, one.packed, one.sized_by);
                }
                f.versions = f.versions.max(one.versions);
                f.first_seen = f.first_seen.min(one.first_seen);
                f.last_seen = f.last_seen.max(one.last_seen);
                f.latest |= one.latest;
                f.source_rank = f.source_rank.min(one.source_rank);
            }
            None => self.open.push((owner, one)),
        }
    }

    pub fn finish(&mut self, done: &mut impl FnMut(&File)) {
        self.open.iter().for_each(|(_, f)| done(f));
        self.open.clear();
    }
}

/// Puts the rows of one folder, which come by name, together into files: a path on one computer.
pub struct Files<'a> {
    index: &'a Index,
    same: Vec<usize>,
    mine: Vec<usize>,
}

impl<'a> Files<'a> {
    pub fn new(index: &'a Index) -> Self {
        Files { index, same: vec![], mine: vec![] }
    }

    pub fn push(&mut self, row: usize, done: &mut impl FnMut(&[usize])) {
        if self.same.first().is_some_and(|f| self.index.rows.name[*f] != self.index.rows.name[row]) {
            self.finish(done);
        }
        self.same.push(row);
    }

    /// Has to be called after the last row of each folder.
    pub fn finish(&mut self, done: &mut impl FnMut(&[usize])) {
        let computer = |r: usize| self.index.computer[self.index.rows.source.get(r) as usize];
        while let Some(first) = self.same.first().copied() {
            if self.same.iter().all(|r| computer(*r) == computer(first)) {
                done(&self.same);
                self.same.clear();
                return;
            }
            self.mine.clear();
            self.mine.extend(self.same.iter().copied().filter(|r| computer(*r) == computer(first)));
            self.same.retain(|r| computer(*r) != computer(first));
            done(&self.mine);
        }
    }
}

/// What a number of files come to.
#[derive(Clone, Copy, Debug)]
pub struct Sum {
    pub files: u64,
    /// Files no source's newest snapshot holds.
    pub deleted: u64,
    pub size: u64,
    pub packed: u64,
    pub versions: u64,
    pub most_versions: u32,
    pub first_seen: u32,
    pub last_seen: u32,
    pub source_rank: u32,
}

impl Default for Sum {
    fn default() -> Self {
        Sum { files: 0, deleted: 0, size: 0, packed: 0, versions: 0, most_versions: 0, first_seen: u32::MAX, last_seen: 0, source_rank: u32::MAX }
    }
}

impl Sum {
    pub fn add(&mut self, f: &File) {
        self.files += 1;
        self.deleted += !f.latest as u64;
        self.size += f.size;
        self.packed += f.packed;
        self.versions += f.versions as u64;
        self.most_versions = self.most_versions.max(f.versions);
        self.first_seen = self.first_seen.min(f.first_seen);
        self.last_seen = self.last_seen.max(f.last_seen);
        self.source_rank = self.source_rank.min(f.source_rank);
    }

    pub fn join(&mut self, other: &Sum) {
        self.files += other.files;
        self.deleted += other.deleted;
        self.size += other.size;
        self.packed += other.packed;
        self.versions += other.versions;
        self.most_versions = self.most_versions.max(other.most_versions);
        self.first_seen = self.first_seen.min(other.first_seen);
        self.last_seen = self.last_seen.max(other.last_seen);
        self.source_rank = self.source_rank.min(other.source_rank);
    }
}

/// Everything in a scope that passes, added up.
pub fn total(index: &Index, scope: &Scope, test: &Test, per: Per, stop: &AtomicBool) -> Result<Sum> {
    let parts = scope.blocks(index, stop, |area, block| {
        let (mut sum, mut merger) = (Sum::default(), Merger::new(index, per));
        for folder in block {
            test.folder(folder, |row| {
                if area.holds(index, row) {
                    merger.push(folder, row, &mut |f| sum.add(f));
                }
            });
        }
        merger.finish(&mut |f| sum.add(f));
        sum
    })?;
    let mut sum = Sum::default();
    parts.iter().for_each(|p| sum.join(p));
    Ok(sum)
}

/// Something directly in a folder: a subfolder with all that is below it, or a file.
#[derive(Clone, Debug)]
pub struct Child<T> {
    pub name: String,
    pub is_folder: bool,
    pub sum: T,
}

/// Which child of a scope each folder belongs to.
pub struct Children<'a> {
    index: &'a Index,
    at_top: bool,
    /// The children that are folders, by number.
    folders: Vec<u32>,
}

/// A child before its name is looked up: a folder path at the top, else a name.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChildKey {
    Top(u32),
    Name(u32),
}

impl<'a> Children<'a> {
    pub fn of(index: &'a Index, scope: &Scope) -> Self {
        let mut folders: Vec<u32> = vec![];
        for area in scope.areas.iter().filter(|a| a.file.is_none()) {
            if scope.separator.is_some() {
                folders.extend(index.subfolders(area.folders.start));
                continue;
            }
            for top in index.top_folders() {
                if index.on_a_share(top) {
                    folders.extend((top..index.paths.end[top as usize]).filter(|p| index.depth[*p as usize] as u32 == SHARE_DEPTH));
                } else {
                    folders.push(top);
                }
            }
        }
        folders.sort_unstable();
        Children { index, at_top: scope.separator.is_none(), folders }
    }

    /// The child folder this folder is or lies in, if it isn't the scope's own.
    pub fn holding(&self, folder: u32) -> Option<ChildKey> {
        let at = self.folders.partition_point(|f| *f <= folder).checked_sub(1)?;
        let child = self.folders[at];
        (folder < self.index.paths.end[child as usize]).then(|| if self.at_top { ChildKey::Top(child) } else { ChildKey::Name(self.index.paths.name[child as usize]) })
    }

    pub fn name(&self, key: ChildKey) -> String {
        match key {
            ChildKey::Top(folder) => self.index.shown_path(folder),
            ChildKey::Name(name) => self.index.names.get(name).to_owned(),
        }
    }

    /// Joins the blocks' children by name. A file and a folder of the same name in different sources are one line.
    pub fn joined<T>(&self, blocks: Vec<Vec<(ChildKey, bool, T)>>, mut join: impl FnMut(&mut T, T)) -> Vec<Child<T>> {
        let mut by: HashMap<ChildKey, (bool, T)> = HashMap::default();
        for (key, is_folder, sum) in blocks.into_iter().flatten() {
            match by.entry(key) {
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    e.get_mut().0 |= is_folder;
                    join(&mut e.get_mut().1, sum);
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert((is_folder, sum));
                }
            }
        }
        by.into_iter().map(|(key, (is_folder, sum))| Child { name: self.name(key), is_folder, sum }).collect()
    }
}

/// What is directly in a scope, each child added up, in no particular order.
pub fn children(index: &Index, scope: &Scope, test: &Test, per: Per, stop: &AtomicBool) -> Result<Vec<Child<Sum>>> {
    let children = Children::of(index, scope);
    let parts = scope.blocks(index, stop, |area, block| {
        let mut out: Vec<(ChildKey, bool, Sum)> = vec![];
        let mut merger = Merger::new(index, per);
        for folder in block {
            let child = children.holding(folder);
            let mut add = |f: &File| {
                let (key, is_folder) = child.map_or((ChildKey::Name(f.name), false), |k| (k, true));
                match out.last_mut() {
                    Some((k, d, sum)) if *k == key && *d == is_folder => sum.add(f),
                    _ => {
                        let mut sum = Sum::default();
                        sum.add(f);
                        out.push((key, is_folder, sum));
                    }
                }
            };
            test.folder(folder, |row| {
                if area.holds(index, row) {
                    merger.push(folder, row, &mut add);
                }
            });
            merger.finish(&mut add);
        }
        out
    })?;
    Ok(children.joined(parts, |a, b| a.join(&b)))
}
