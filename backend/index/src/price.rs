//! What files take in the repository, and what deleting them gives back.
//!
//! kopia stores a content once, however many files and sources use it. Deleting files frees a content when
//! every source and every pair of a source and a file object that uses it is among what is deleted, and no
//! file that stays needs it.

use std::sync::atomic::AtomicBool;

use ahash::HashSet;
use rayon::prelude::*;

use crate::error::Result;
use crate::index::Index;
use crate::scope::{Files, Scope};
use crate::search::Test;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Price {
    /// Different file objects, and those among them whose pieces the index doesn't know. Their bytes are
    /// left out of everything else.
    pub objects: u64,
    pub unknown: u64,
    pub contents: u64,
    pub packed: u64,
    pub freed: u64,
    /// The same when identical copies outside the deletion go too.
    pub freed_with_copies: u64,
    /// Bytes of contents that files outside the deletion still need.
    pub kept: u64,
}

impl Price {
    fn join(mut self, o: Price) -> Price {
        self.objects += o.objects;
        self.unknown += o.unknown;
        self.contents += o.contents;
        self.packed += o.packed;
        self.freed += o.freed;
        self.freed_with_copies += o.freed_with_copies;
        self.kept += o.kept;
        self
    }

    /// Counts one content that `sources` sources and `pairs` (source, object) pairs of the deletion use.
    fn count(&mut self, index: &Index, content: u32, sources: u32, pairs: u32, is_kept: bool) {
        let packed = index.contents.packed[content as usize] as u64;
        self.contents += 1;
        self.packed += packed;
        let is_freed = is_freed(index, content, sources, pairs);
        self.kept += if is_kept { packed } else { 0 };
        self.freed += if is_freed && !is_kept { packed } else { 0 };
        self.freed_with_copies += if is_freed { packed } else { 0 };
    }
}

/// Whether nothing outside a deletion uses a content.
pub fn is_freed(index: &Index, content: u32, sources: u32, pairs: u32) -> bool {
    index.contents.sources.get(content as usize) <= sources && index.contents.pairs.get(content as usize) <= pairs
}

/// The contents a file object is made of. `None` when the index doesn't know them.
pub fn contents_of<'a>(index: &'a Index, object: &'a u32) -> Option<&'a [u32]> {
    match index.contents.splits.of_file(*object) {
        None => Some(std::slice::from_ref(object)),
        Some([]) => None,
        Some(pieces) => Some(pieces),
    }
}

pub fn pair(object: u32, source: u32) -> u64 {
    (object as u64) << 32 | source as u64
}

fn object_in(pair: u64) -> u32 {
    (pair >> 32) as u32
}

/// A content used by an object in a source: content, source, object.
type Use = (u32, u32, u32);

/// Prices any number of (source, object) pairs. `kept`: contents that stay needed, sorted.
pub fn price(index: &Index, mut pairs: Vec<u64>, kept: &[u32]) -> Price {
    let splits = &index.contents.splits;
    let split_files = &splits.object[..splits.first_folder as usize];
    // Going through every split file only pays off for many
    if pairs.len() < split_files.len() {
        return price_few(index, pairs, kept);
    }
    pairs.par_sort_unstable();
    pairs.dedup();
    let is_kept = |c: u32| !kept.is_empty() && kept.binary_search(&c).is_ok();

    // Every use of a piece: (content, source, object)
    let found: Vec<(u64, Vec<Use>)> = split_files
        .par_chunks(2048)
        .enumerate()
        .map(|(chunk, objects)| {
            let (mut unknown, mut uses) = (0, vec![]);
            let mut at = pairs.partition_point(|p| object_in(*p) < objects[0]);
            for (i, object) in objects.iter().enumerate() {
                at += pairs[at..].partition_point(|p| object_in(*p) < *object);
                let pieces = splits.pieces(chunk * 2048 + i);
                let mut any = false;
                while let Some(p) = pairs.get(at).filter(|p| object_in(**p) == *object) {
                    any = true;
                    uses.extend(pieces.iter().map(|c| (*c, *p as u32, *object)));
                    at += 1;
                }
                unknown += (any && pieces.is_empty()) as u64;
            }
            (unknown, uses)
        })
        .collect();
    let mut out = Price { unknown: found.iter().map(|f| f.0).sum(), ..Default::default() };
    let mut uses: Vec<Use> = found.into_iter().flat_map(|f| f.1).collect();
    uses.par_sort_unstable();
    uses.dedup();

    let whole: Price = cuts(pairs.len(), 65_536, |i| object_in(pairs[i]) != object_in(pairs[i - 1]))
        .par_windows(2)
        .map(|w| {
            let mine = &pairs[w[0]..w[1]];
            let mut sum = Price::default();
            let first = object_in(mine[0]);
            let (mut split, mut use_) = (split_files.partition_point(|o| *o < first), uses.partition_point(|u| u.0 < first));
            for same in mine.chunk_by(|a, b| object_in(*a) == object_in(*b)) {
                let object = object_in(same[0]);
                sum.objects += 1;
                while split_files.get(split).is_some_and(|o| *o < object) {
                    split += 1;
                }
                if split_files.get(split) == Some(&object) {
                    continue;
                }
                while uses.get(use_).is_some_and(|u| u.0 < object) {
                    use_ += 1;
                }
                let (mut sources, mut pairs) = (same.len() as u32, same.len() as u32);
                let mut last = None;
                while let Some(u) = uses.get(use_).filter(|u| u.0 == object) {
                    if last != Some(u.1) && same.binary_search(&pair(object, u.1)).is_err() {
                        sources += 1;
                    }
                    last = Some(u.1);
                    pairs += 1;
                    use_ += 1;
                }
                sum.count(index, object, sources, pairs, is_kept(object));
            }
            sum
        })
        .reduce(Price::default, Price::join);

    let pieces: Price = cuts(uses.len(), 65_536, |i| uses[i].0 != uses[i - 1].0)
        .par_windows(2)
        .map(|w| {
            let mut sum = Price::default();
            for same in uses[w[0]..w[1]].chunk_by(|a, b| a.0 == b.0) {
                let content = same[0].0;
                // A piece that is also a whole file in the deletion was counted there
                if (content as usize) < index.contents.size.len() {
                    let at = pairs.partition_point(|p| object_in(*p) < content);
                    if pairs.get(at).is_some_and(|p| object_in(*p) == content) {
                        continue;
                    }
                }
                let sources = same.chunk_by(|a, b| a.1 == b.1).count() as u32;
                sum.count(index, content, sources, same.len() as u32, is_kept(content));
            }
            sum
        })
        .reduce(Price::default, Price::join);
    out = out.join(whole).join(pieces);
    out
}

/// The same, looking up each object's pieces by themselves.
fn price_few(index: &Index, mut pairs: Vec<u64>, kept: &[u32]) -> Price {
    pairs.sort_unstable();
    pairs.dedup();
    let mut out = Price::default();
    let mut uses: Vec<Use> = Vec::with_capacity(pairs.len());
    for same in pairs.chunk_by(|a, b| object_in(*a) == object_in(*b)) {
        let object = object_in(same[0]);
        out.objects += 1;
        match contents_of(index, &object) {
            None => out.unknown += 1,
            Some(pieces) => same.iter().for_each(|p| uses.extend(pieces.iter().map(|c| (*c, *p as u32, object)))),
        }
    }
    uses.sort_unstable();
    uses.dedup();
    for same in uses.chunk_by(|a, b| a.0 == b.0) {
        let sources = same.chunk_by(|a, b| a.1 == b.1).count() as u32;
        out.count(index, same[0].0, sources, same.len() as u32, kept.binary_search(&same[0].0).is_ok());
    }
    out
}

/// Borders for cutting a sorted list into parts of about `size`, only where `may_cut` allows it.
fn cuts(len: usize, size: usize, may_cut: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut out = vec![0];
    while let Some(at) = out.last().copied().filter(|at| *at < len) {
        out.push((at + size..len).find(|i| may_cut(*i)).unwrap_or(len));
    }
    out
}

/// What a folder's files take and give back.
#[derive(Clone, Copy, Default, Debug)]
pub struct FolderPrice {
    pub files: u64,
    /// Each file with the largest version that goes.
    pub size: u64,
    pub all: Price,
    /// Bytes of the files' newest versions, each content once.
    pub newest: u64,
}

/// The contents that rows outside a deletion need, sorted. `objects`: those of every row inside, in all its
/// versions, one after the other.
pub fn kept_outside(index: &Index, mut objects: Vec<u32>) -> Result<Vec<u32>> {
    let held = index.holding()?;
    objects.par_sort_unstable();
    let mut kept: Vec<u32> = vec![];
    for same in objects.chunk_by(|a, b| a == b) {
        if held.get(same[0]) > same.len() as u32 {
            kept.push(same[0]);
            kept.extend_from_slice(contents_of(index, &same[0]).unwrap_or_default());
        }
    }
    kept.par_sort_unstable();
    kept.dedup();
    Ok(kept)
}

/// Prices deleting every version, or each row's newest one, of every file in a scope that passes.
pub fn folder(index: &Index, scope: &Scope, test: &Test, all_versions: bool, stop: &AtomicBool) -> Result<FolderPrice> {
    struct Part {
        files: u64,
        size: u64,
        all: Vec<u64>,
        newest: Vec<u64>,
        objects: Vec<u32>,
    }
    let parts = scope.blocks(index, stop, |area, block| {
        let mut part = Part { files: 0, size: 0, all: vec![], newest: vec![], objects: vec![] };
        let mut files = Files::new(index);
        let rows = &index.rows;
        let mut add = |file: &[usize]| {
            part.files += 1;
            let mut size = 0;
            for row in file {
                let source = rows.source.get(*row);
                part.objects.extend_from_slice(index.contents_of(*row));
                for object in if all_versions { index.contents_of(*row) } else { std::slice::from_ref(&rows.object[*row]) } {
                    size = size.max(index.contents.size.get(*object as usize));
                    part.all.push(pair(*object, source));
                }
            }
            part.size += size;
            if let Some(newest) = newest_of(index, file) {
                part.newest.push(pair(rows.object[newest], rows.source.get(newest)));
            }
        };
        for folder in block {
            test.folder(folder, |row| {
                if area.holds(index, row) {
                    files.push(row, &mut add);
                }
            });
            files.finish(&mut add);
        }
        for list in [&mut part.all, &mut part.newest] {
            list.sort_unstable();
            list.dedup();
        }
        part
    })?;
    let gather = |of: fn(&Part) -> &Vec<u64>| {
        let mut out = Vec::with_capacity(parts.iter().map(|p| of(p).len()).sum());
        parts.iter().for_each(|p| out.extend_from_slice(of(p)));
        out
    };
    let (all, newest) = (gather(|p| &p.all), gather(|p| &p.newest));
    let (files, size) = parts.iter().fold((0, 0), |(f, s), p| (f + p.files, s + p.size));
    let objects = parts.into_iter().flat_map(|p| p.objects).collect();
    let kept = kept_outside(index, objects)?;
    let (all, newest) = rayon::join(|| price(index, all, &kept), || price(index, newest, &[]));
    Ok(FolderPrice { files, size, all, newest: newest.packed })
}

/// The row that was backed up last, of several that are one file.
pub fn newest_of(index: &Index, file: &[usize]) -> Option<usize> {
    let rows = &index.rows;
    file.iter().copied().max_by_key(|r| (rows.last_seen.get(*r), index.source_rank[rows.source.get(*r) as usize]))
}

/// Every row that ever held one of these objects, as (object, row), sorted.
pub fn holders(index: &Index, objects: &[u32]) -> Vec<(u32, u32)> {
    if objects.is_empty() {
        return vec![];
    }
    let mut wanted = vec![0u64; index.contents.size.len().div_ceil(64)];
    objects.iter().for_each(|o| wanted[*o as usize / 64] |= 1 << (o % 64));
    let is_wanted = |o: &u32| wanted[*o as usize / 64] >> (o % 64) & 1 != 0;
    let (rows, several) = (&index.rows, &index.rows.several);
    // A row with several contents has its newest among them
    const CHUNK: usize = 131_072;
    let mut out: Vec<(u32, u32)> = rows
        .object
        .par_chunks(CHUNK)
        .enumerate()
        .flat_map_iter(|(chunk, objects)| {
            let row = move |i: usize| chunk * CHUNK + i;
            objects
                .iter()
                .enumerate()
                .filter(|(_, o)| is_wanted(o))
                .map(move |(i, o)| (*o, row(i)))
                .filter(|(_, r)| several.marks.number(*r).is_none())
                .map(|(o, r)| (o, r as u32))
                .collect::<Vec<_>>()
        })
        .collect();
    let more = (0..several.row.len()).into_par_iter().flat_map_iter(|i| several.of(i).iter().filter(|o| is_wanted(o)).map(move |o| (*o, several.row[i])));
    out.par_extend(more);
    out.par_sort_unstable();
    out
}

/// What a deletion of some rows removes and what other files still need.
struct Deletion {
    pairs: Vec<u64>,
    /// Contents of objects that rows outside the deletion hold too, sorted.
    kept: Vec<u32>,
}

fn deletion(index: &Index, rows: &[usize], all_versions: bool, keep_copies: bool) -> Deletion {
    let (mut pairs, mut objects) = (vec![], vec![]);
    for row in rows {
        let source = index.rows.source.get(*row);
        let mine = if all_versions { index.contents_of(*row) } else { std::slice::from_ref(&index.rows.object[*row]) };
        pairs.extend(mine.iter().map(|o| pair(*o, source)));
        objects.extend_from_slice(index.contents_of(*row));
    }
    let mut kept = vec![];
    if keep_copies {
        kept = held_elsewhere(index, rows, objects).iter().flat_map(|o| contents_of(index, o).unwrap_or_default().iter().copied().chain([*o])).collect();
        kept.sort_unstable();
        kept.dedup();
    }
    Deletion { pairs, kept }
}

/// Which of these rows' objects a row that isn't among them holds too, in any version.
pub fn held_elsewhere(index: &Index, rows: &[usize], mut objects: Vec<u32>) -> Vec<u32> {
    let inside: HashSet<u32> = rows.iter().map(|r| *r as u32).collect();
    objects.sort_unstable();
    objects.dedup();
    let mut out: Vec<u32> = holders(index, &objects).into_iter().filter(|(_, row)| !inside.contains(row)).map(|h| h.0).collect();
    out.dedup();
    out
}

/// Prices deleting rows. With `keep_copies` only these paths go, so that contents a copy elsewhere needs stay.
pub fn files(index: &Index, rows: &[usize], all_versions: bool, keep_copies: bool) -> Price {
    let d = deletion(index, rows, all_versions, keep_copies);
    price(index, d.pairs, &d.kept)
}

/// Prices deleting whole objects from some sources, at every path there.
pub fn objects(index: &Index, objects: &[u32], sources: Option<&[bool]>) -> Price {
    let pairs = holders(index, objects)
        .into_iter()
        .map(|(object, row)| (object, index.rows.source.get(row as usize)))
        .filter(|(_, source)| sources.is_none_or(|ok| ok[*source as usize]))
        .map(|(object, source)| pair(object, source))
        .collect();
    price(index, pairs, &[])
}

/// Bytes all versions of a row take, each content once. `None` when the index doesn't know all their pieces.
pub fn stored(index: &Index, row: usize) -> Option<u64> {
    let mine = index.contents_of(row);
    if let [one] = mine
        && index.contents.splits.of_file(*one).is_none()
    {
        return Some(index.contents.packed[*one as usize] as u64);
    }
    let mut contents: Vec<u32> = vec![];
    for object in mine {
        contents.extend_from_slice(contents_of(index, object)?);
    }
    contents.sort_unstable();
    contents.dedup();
    Some(contents.iter().map(|c| index.contents.packed[*c as usize] as u64).sum())
}

/// How many rows hold each object, in any version.
pub struct Holding(Vec<u32>);

impl Holding {
    pub fn of(index: &Index) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        let counts: Vec<AtomicU32> = (0..index.contents.size.len()).map(|_| AtomicU32::new(0)).collect();
        let several = &index.rows.several;
        let add = |o: &u32| {
            counts[*o as usize].fetch_add(1, Ordering::Relaxed);
        };
        index.rows.object.par_iter().enumerate().filter(|(row, _)| several.marks.number(*row).is_none()).for_each(|(_, o)| add(o));
        several.object.par_iter().for_each(add);
        Holding(counts.into_iter().map(AtomicU32::into_inner).collect())
    }

    /// The same for only a few objects.
    pub fn of_some(index: &Index, objects: &[u32]) -> ahash::HashMap<u32, u32> {
        let mut out: ahash::HashMap<u32, u32> = ahash::HashMap::default();
        holders(index, objects).into_iter().for_each(|(o, _)| *out.entry(o).or_default() += 1);
        out
    }

    pub fn get(&self, object: u32) -> u32 {
        self.0[object as usize]
    }
}

/// What removing one file gives back: every version, from every source on its computer that holds it, while
/// copies at other paths keep what they need. `rows`: the file's rows. `held`: how many rows hold an object.
/// `None` when the index doesn't know all pieces.
pub fn frees(index: &Index, rows: &[usize], held: impl Fn(u32) -> u32) -> Option<u64> {
    let (mut uses, mut kept): (Vec<Use>, Vec<u32>) = (vec![], vec![]);
    let mut mine: Vec<u32> = rows.iter().flat_map(|r| index.contents_of(*r)).copied().collect();
    mine.sort_unstable();
    for same in mine.chunk_by(|a, b| a == b) {
        let pieces = contents_of(index, &same[0])?;
        if held(same[0]) > same.len() as u32 {
            kept.extend_from_slice(pieces);
        }
    }
    for row in rows {
        let source = index.rows.source.get(*row);
        for object in index.contents_of(*row) {
            uses.extend(contents_of(index, object)?.iter().map(|c| (*c, source, *object)));
        }
    }
    uses.sort_unstable();
    uses.dedup();
    kept.sort_unstable();
    let mut freed = 0;
    for same in uses.chunk_by(|a, b| a.0 == b.0) {
        let sources = same.chunk_by(|a, b| a.1 == b.1).count() as u32;
        if is_freed(index, same[0].0, sources, same.len() as u32) && kept.binary_search(&same[0].0).is_err() {
            freed += index.contents.packed[same[0].0 as usize] as u64;
        }
    }
    Some(freed)
}
