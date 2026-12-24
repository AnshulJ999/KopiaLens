//! What folders hold: over all snapshots, in the newest ones, in one of them, and what a set of them changed.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as Memory};

use rayon::prelude::*;

use crate::column::NONE;
use crate::error::{Error, Result};
use crate::history::{FileLists, SubEntries, Summaries};
use crate::index::Index;
use crate::model::{LINK, NO_TIME, Summary};
use crate::price::contents_of;
use crate::reach::Reached;
use crate::scope::{Area, Child, ChildKey, Children, Merger, Per, Scope, Sum};
use crate::search::{Best, Test};

/// The biggest first, then by name.
pub fn by_size(a: &Child<Sum>, b: &Child<Sum>) -> Ordering {
    b.sum.size.cmp(&a.sum.size).then_with(|| a.name.cmp(&b.name))
}

/// Everything that passes in a scope, one row per file and source, the ones that take the most space
/// first. Returns row numbers.
pub fn flat(index: &Index, scope: &Scope, test: &Test, limit: usize, stop: &AtomicBool) -> Result<Vec<usize>> {
    index.path_order();
    let order = |a: &(usize, u32), b: &(usize, u32)| {
        let of = |x: &(usize, u32)| (index.packed(x.0), index.size(x.0));
        let source = |x: &(usize, u32)| index.source_rank[index.rows.source.get(x.0) as usize];
        of(b).cmp(&of(a)).then_with(|| source(a).cmp(&source(b))).then_with(|| index.compare_paths((a.1, index.rows.name[a.0]), (b.1, index.rows.name[b.0])))
    };
    let parts = scope.blocks(index, stop, |area, block| {
        let mut best = Best::new(limit);
        for folder in block {
            test.folder(folder, |row| {
                if area.holds(index, row) {
                    best.push((row, folder), &order);
                }
            });
        }
        best.finish(&order)
    })?;
    let mut all = Best::new(limit);
    parts.into_iter().flatten().for_each(|r| all.push(r, &order));
    Ok(all.finish(&order).into_iter().map(|r| r.0).collect())
}

/// What each source holds of a scope: the source's number and its files added up, the most space first.
pub fn per_source(index: &Index, scope: &Scope, stop: &AtomicBool) -> Result<Vec<(usize, Sum)>> {
    let parts = scope.blocks(index, stop, |area, block| {
        let mut sums = vec![Sum::default(); index.sources.len()];
        let mut merger = Merger::new(index, Per::Source);
        for folder in block {
            for row in index.files_in(folder).filter(|r| area.holds(index, *r)) {
                merger.push(folder, row, &mut |f| sums[index.rows.source.get(row) as usize].add(f));
            }
        }
        sums
    })?;
    let mut sums = vec![Sum::default(); index.sources.len()];
    for part in parts {
        sums.iter_mut().zip(&part).for_each(|(a, b)| a.join(b));
    }
    let mut out: Vec<(usize, Sum)> = sums.into_iter().enumerate().filter(|(_, s)| s.files > 0).collect();
    out.sort_by_key(|(source, s)| (std::cmp::Reverse(s.packed), index.source_rank[*source]));
    Ok(out)
}

/// Files by extension, the most space first. A file without one stands under an empty text.
pub fn by_extension(index: &Index, scope: &Scope, test: &Test, stop: &AtomicBool) -> Result<Vec<(String, Sum)>> {
    let extensions = index.extensions();
    let parts = scope.blocks(index, stop, |area, block| {
        let mut sums: ahash::HashMap<u32, Sum> = ahash::HashMap::default();
        let mut add = |f: &crate::scope::File| sums.entry(extensions.of_name.get(f.name as usize)).or_default().add(f);
        let mut merger = Merger::new(index, Per::Computer);
        for folder in block {
            test.folder(folder, |row| {
                if area.holds(index, row) {
                    merger.push(folder, row, &mut add);
                }
            });
        }
        merger.finish(&mut add);
        sums
    })?;
    let mut sums: ahash::HashMap<u32, Sum> = ahash::HashMap::default();
    parts.into_iter().flatten().for_each(|(e, s)| sums.entry(e).or_default().join(&s));
    let mut out: Vec<(u32, Sum)> = sums.into_iter().collect();
    out.sort_by_key(|(e, s)| (std::cmp::Reverse(s.packed), *e));
    Ok(out.into_iter().map(|(e, s)| (extensions.all[e as usize].clone(), s)).collect())
}

/// Files that snapshots brought in, added up.
#[derive(Clone, Copy, Debug)]
pub struct Changes {
    pub files: u64,
    pub size: u64,
    pub packed: u64,
    /// The files' own newest time, in nanoseconds since 1970.
    pub time: i64,
    pub most_versions: u32,
    pub last_seen: u32,
}

impl Changes {
    fn join(&mut self, o: Changes) {
        self.files += o.files;
        self.size += o.size;
        self.packed += o.packed;
        self.time = self.time.max(o.time);
        self.most_versions = self.most_versions.max(o.most_versions);
        self.last_seen = self.last_seen.max(o.last_seen);
    }
}

/// What is directly in a scope, counting only the versions credited to these snapshots (`wanted`: a yes or
/// no per snapshot). A version belongs to the newest snapshot that holds its folder unchanged. The biggest first.
pub fn changed(index: &Index, scope: &Scope, wanted: &[bool], source: Option<usize>, stop: &AtomicBool) -> Result<Vec<Child<Changes>>> {
    let history = index.history()?;
    let children = Children::of(index, scope);
    // (path, folder object, source), in the order of paths
    let mut work: Vec<(u32, u32, u32)> = vec![];
    for area in &scope.areas {
        for path in area.folders.clone() {
            work.extend(history.places_at(path).filter_map(|p| {
                let s = history.source.get(p);
                let snapshot = index.snapshots.first[s as usize] + history.newest.get(p);
                let holds = wanted[snapshot as usize] && source.is_none_or(|only| only == s as usize) && area.sources.as_ref().is_none_or(|ok| ok[s as usize]);
                (holds && !history.files_of(history.folder[p]).is_empty()).then_some((path, history.folder[p], s))
            }));
        }
    }
    let parts: Vec<Result<Vec<(ChildKey, bool, Changes)>>> = shares(&work, |w| history.files_of(w.1).len())
        .into_par_iter()
        .map(|share| {
            let mut lists = FileLists::new(index)?;
            let mut out: Vec<(ChildKey, bool, Changes)> = vec![];
            let mut here: Vec<(u32, Changes)> = vec![];
            for same in share.chunk_by(|a, b| a.0 == b.0) {
                if stop.load(Memory::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let path = same[0].0;
                here.clear();
                for (_, folder, source) in same {
                    lists.of(*folder, |e| {
                        if !e.is_link() {
                            let row = index.row_of(path, e.name, *source);
                            here.push((
                                e.name,
                                Changes {
                                    files: 1,
                                    size: index.contents.size[e.object as usize],
                                    packed: index.object_packed[e.object as usize],
                                    time: e.time,
                                    most_versions: row.map_or(0, |r| index.rows.versions.get(r)),
                                    last_seen: row.map_or(0, |r| index.rows.last_seen.get(r)),
                                },
                            ));
                        }
                    })?;
                }
                if same.len() > 1 {
                    // One line per path, with the largest value of any source's
                    here.sort_unstable_by_key(|x| x.0);
                    here.dedup_by(|next, kept| {
                        let twice = next.0 == kept.0;
                        if twice {
                            kept.1.size = kept.1.size.max(next.1.size);
                            kept.1.packed = kept.1.packed.max(next.1.packed);
                            kept.1.time = kept.1.time.max(next.1.time);
                            kept.1.most_versions = kept.1.most_versions.max(next.1.most_versions);
                            kept.1.last_seen = kept.1.last_seen.max(next.1.last_seen);
                        }
                        twice
                    });
                }
                let child = children.holding(path);
                for (name, one) in &here {
                    let (key, is_folder) = child.map_or((ChildKey::Name(*name), false), |k| (k, true));
                    match out.last_mut() {
                        Some((k, d, sum)) if *k == key && *d == is_folder => sum.join(*one),
                        _ => out.push((key, is_folder, *one)),
                    }
                }
            }
            Ok(out)
        })
        .collect();
    let mut out = children.joined(parts.into_iter().collect::<Result<_>>()?, Changes::join);
    out.sort_unstable_by(|a, b| b.sum.size.cmp(&a.sum.size).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// A file that came with a snapshot.
#[derive(Clone, Copy, Debug)]
pub struct NewFile {
    pub folder: u32,
    pub name: u32,
    pub source: u32,
    pub size: u64,
}

/// The largest files among the versions credited to these snapshots, each path once. `alone`: only those whose
/// content a single source uses.
pub fn largest_new(index: &Index, wanted: &[bool], alone: bool, limit: usize, stop: &AtomicBool) -> Result<Vec<NewFile>> {
    let history = index.history()?;
    let mut work: Vec<(u32, u32, u32)> = vec![];
    for path in 0..index.path_count() as u32 {
        work.extend(history.places_at(path).filter_map(|p| {
            let s = history.source.get(p);
            wanted[(index.snapshots.first[s as usize] + history.newest.get(p)) as usize].then_some((path, history.folder[p], s))
        }));
    }
    let order = |a: &NewFile, b: &NewFile| b.size.cmp(&a.size).then_with(|| index.compare_paths((a.folder, a.name), (b.folder, b.name)));
    let parts: Vec<Result<Vec<NewFile>>> = shares(&work, |w| history.files_of(w.1).len())
        .into_par_iter()
        .map(|share| {
            let mut lists = FileLists::new(index)?;
            let mut best = Best::new(limit);
            let mut here: Vec<NewFile> = vec![];
            for same in share.chunk_by(|a, b| a.0 == b.0) {
                if stop.load(Memory::Relaxed) {
                    return Err(Error::Cancelled);
                }
                for (folder, object, source) in same {
                    lists.of(*object, |e| {
                        if !e.is_link() && (!alone || index.contents.sources.get(e.object as usize) == 1) {
                            here.push(NewFile { folder: *folder, name: e.name, source: *source, size: index.contents.size[e.object as usize] });
                        }
                    })?;
                }
                here.sort_unstable_by_key(|f| (f.name, std::cmp::Reverse(f.size)));
                here.dedup_by_key(|f| f.name);
                here.drain(..).for_each(|f| best.push(f, &order));
            }
            Ok(best.finish(&order))
        })
        .collect();
    let mut all = Best::new(limit);
    parts.into_iter().collect::<Result<Vec<_>>>()?.into_iter().flatten().for_each(|f| all.push(f, &order));
    Ok(all.finish(&order))
}

/// The files that go with a snapshot: those with contents none of the `others` of its source and no other
/// source holds, with how many bytes of them, the largest first.
pub fn only_in(index: &Index, snapshot: usize, others: &[usize], limit: usize) -> Result<Vec<(String, u64)>> {
    let history = index.history()?;
    let source = index.snapshots.first.partition_point(|f| *f as usize <= snapshot) - 1;
    let (mine, others) = (Reached::by(index, &[snapshot])?, Reached::by(index, others)?);
    let alone = |c: u32| mine.has(c) && !others.has(c) && index.contents.sources.get(c as usize) <= 1;

    let from = &index.sources[source];
    let mut lists = FileLists::new(index)?;
    let mut found: Vec<(u64, usize, String)> = vec![];
    // A folder's subfolders come before its own files. A folder another snapshot holds too has nothing to show
    let mut open = vec![(index.snapshots.root[snapshot], from.root.trim_end_matches(from.separator).to_owned(), false)];
    while let Some((folder, path, is_ready)) = open.pop() {
        if !is_ready {
            let subs = history.subs_of(folder);
            open.push((folder, path.clone(), true));
            open.extend(
                subs.rev()
                    .filter(|e| history.sub_folder[*e] != NONE && !others.has_folder(history.sub_folder[*e]))
                    .map(|e| (history.sub_folder[e], format!("{path}{}{}", from.separator, index.names.get(history.sub_name[e])), false)),
            );
            continue;
        }
        lists.of(folder, |e| {
            let Some(contents) = contents_of(index, &e.object).filter(|_| !e.is_link()) else { return };
            let mut contents: Vec<u32> = contents.iter().copied().filter(|c| alone(*c)).collect();
            contents.sort_unstable();
            contents.dedup();
            if !contents.is_empty() {
                let bytes = contents.iter().map(|c| index.contents.packed[*c as usize] as u64).sum();
                found.push((bytes, found.len(), format!("{path}{}{}", from.separator, index.names.get(e.name))));
            }
        })?;
    }
    found.sort_by_key(|f| (std::cmp::Reverse(f.0), f.1));
    found.truncate(limit);
    Ok(found.into_iter().map(|f| (f.2, f.0)).collect())
}

/// Cuts work into shares of about the same size, never between two items of one path.
fn shares(work: &[(u32, u32, u32)], size: impl Fn(&(u32, u32, u32)) -> usize) -> Vec<&[(u32, u32, u32)]> {
    const FILES: usize = 131_072;
    let (mut out, mut from, mut sum) = (vec![], 0, 0);
    for i in 0..work.len() {
        if sum >= FILES && work[i].0 != work[i - 1].0 {
            out.push(&work[from..i]);
            (from, sum) = (i, 0);
        }
        sum += size(&work[i]);
    }
    out.push(&work[from..]);
    out
}

/// An entry of a folder object, as kopia lists it: subfolders first, each kind by name.
#[derive(Clone, Copy, Debug)]
pub struct Listed {
    /// Its number among the subfolders or the files of all folder objects.
    pub entry: u32,
    pub name: u32,
    /// A place in [`crate::model::MODES`], or `ODD_MODE`.
    pub mode: u8,
    /// Nanoseconds since 1970, or `NO_TIME`.
    pub time: i64,
    pub what: What,
}

#[derive(Clone, Copy, Debug)]
pub enum What {
    /// `folder` is [`NONE`] when kopia couldn't read it.
    Folder {
        folder: u32,
        summary: Summary,
    },
    File {
        object: u32,
        is_link: bool,
    },
}

pub fn listing(index: &Index, folder: u32) -> Result<Vec<Listed>> {
    let history = index.history()?;
    let mut out = Vec::with_capacity(history.subs_of(folder).len() + history.files_of(folder).len());
    let (mut summaries, mut entries) = (Summaries::new(index)?, SubEntries::new(index)?);
    for i in history.subs_of(folder) {
        let (mode, time) = entries.of(index, i)?;
        let sub = history.sub_folder[i];
        let summary = if sub == NONE { Summary::default() } else { summaries.of(sub)? };
        out.push(Listed { entry: i as u32, name: history.sub_name[i], mode, time, what: What::Folder { folder: sub, summary } });
    }
    FileLists::new(index)?.of(folder, |e| {
        out.push(Listed { entry: e.entry, name: e.name, mode: e.kind & !LINK, time: e.time, what: What::File { object: e.object, is_link: e.is_link() } });
    })?;
    Ok(out)
}

/// Goes down from a folder object by exact names. `Ok(None)`: no such folder.
pub fn walk_down<'a>(index: &Index, from: u32, names: impl Iterator<Item = &'a str>) -> Result<Option<u32>> {
    let history = index.history()?;
    let mut at = from;
    for name in names {
        let Some(entry) = index.names.find(name).and_then(|n| history.find_sub(at, n)) else { return Ok(None) };
        at = history.sub_folder[entry];
        if at == NONE {
            return Err(Error::NotHeld);
        }
    }
    Ok(Some(at))
}

/// The time to show for a listing, `None` when kopia wrote none.
pub fn time_of(time: i64) -> Option<i64> {
    (time != NO_TIME).then_some(time)
}

/// Whether an area counts a source.
pub fn counts(area: &Area, source: usize) -> bool {
    area.sources.as_ref().is_none_or(|ok| ok[source])
}
