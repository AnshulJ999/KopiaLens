//! Everything about one file: its versions, what it takes and gives back, and who shares its data.

use std::cmp::{Ordering, Reverse};

use ahash::{HashMap, HashSet};

use crate::error::{Error, Result};
use crate::history::FileLists;
use crate::index::Index;
use crate::price::{Price, contents_of, files, holders, is_freed, objects};

/// A file in a snapshot: the newest one that holds its content, or that holds it in the same folder object.
#[derive(Clone, Copy, Debug)]
pub struct Version {
    /// The snapshot's number in the index.
    pub snapshot: usize,
    pub object: u32,
    pub size: u64,
    /// The file's own time, in nanoseconds since 1970, or `NO_TIME`.
    pub time: i64,
}

/// All versions of a row, each content once, the newest first.
pub fn versions(index: &Index, row: usize) -> Result<Vec<Version>> {
    let mut all = states(index, row)?;
    let mut seen = HashSet::default();
    all.retain(|v| seen.insert(v.object));
    Ok(all)
}

/// The file in every folder object that held it, the newest first. The same content comes again whenever
/// something else in the folder changed.
pub fn states(index: &Index, row: usize) -> Result<Vec<Version>> {
    let history = index.history()?;
    let (path, name, source) = (index.folder_of(row), index.rows.name[row], index.rows.source.get(row));
    let first = index.snapshots.first[source as usize];
    let mut lists = FileLists::new(index)?;
    let mut out = vec![];
    for place in history.places_at(path).filter(|p| history.source.get(*p) == source) {
        if let Some(e) = lists.find(history.folder[place], name)?.filter(|e| !e.is_link()) {
            out.push(Version { snapshot: (first + history.newest.get(place)) as usize, object: e.object, size: index.contents.size.get(e.object as usize), time: e.time });
        }
    }
    let s = &index.snapshots;
    out.sort_by(|a, b| s.start[b.snapshot].cmp(&s.start[a.snapshot]).then_with(|| s.id[b.snapshot].cmp(&s.id[a.snapshot])));
    Ok(out)
}

/// A file with all it uses: every version, from every source on its computer that holds the path.
pub struct FilePrice<'a> {
    index: &'a Index,
    /// The file's rows: the one that was asked for, then the other sources' in alphabetical order.
    pub rows: Vec<usize>,
    pub versions: Vec<Version>,
    /// Every different object of any version in any of its sources, sorted.
    pub objects: Vec<u32>,
    /// Those that another path, or another computer, holds too.
    pub kept_objects: Vec<u32>,
    /// Every row that holds one of the objects.
    holding: Vec<(u32, u32)>,
    /// The contents, each once, with whether removing the file frees it, and whether a kept object needs it.
    pub contents: Vec<Use>,
}

#[derive(Clone, Copy, Debug)]
pub struct Use {
    pub content: u32,
    pub packed: u64,
    pub is_freed: bool,
    pub is_kept: bool,
}

impl<'a> FilePrice<'a> {
    pub fn of(index: &'a Index, row: usize) -> Result<Option<Self>> {
        let versions = versions(index, row)?;
        if versions.is_empty() {
            return Ok(None);
        }
        let source = |r: usize| index.rows.source.get(r) as usize;
        let mut others: Vec<usize> = same_path(index, row).filter(|r| *r != row && index.computer[source(*r)] == index.computer[source(row)]).collect();
        others.sort_by_key(|r| index.source_rank[source(*r)]);
        let rows: Vec<usize> = std::iter::once(row).chain(others).collect();

        let mut all: Vec<u32> = rows.iter().flat_map(|r| index.contents_of(*r)).copied().collect();
        all.sort_unstable();
        let own: HashMap<u32, usize> = all.chunk_by(|a, b| a == b).map(|same| (same[0], same.len())).collect();
        all.dedup();
        let holding = holders(index, &all);
        let kept_objects: Vec<u32> = holding.chunk_by(|a, b| a.0 == b.0).filter(|same| same.len() > own.get(&same[0].0).copied().unwrap_or(0)).map(|same| same[0].0).collect();

        let mut uses: Vec<(u32, u32, u32)> = vec![];
        for r in &rows {
            for object in index.contents_of(*r) {
                uses.extend(contents_of(index, object).ok_or(Error::NotHeld)?.iter().map(|c| (*c, source(*r) as u32, *object)));
            }
        }
        uses.sort_unstable();
        uses.dedup();
        let kept: HashSet<u32> = kept_objects.iter().filter_map(|o| contents_of(index, o)).flatten().copied().collect();
        let contents = uses
            .chunk_by(|a, b| a.0 == b.0)
            .map(|same| {
                let content = same[0].0;
                let sources = same.chunk_by(|a, b| a.1 == b.1).count() as u32;
                let is_kept = kept.contains(&content);
                Use { content, packed: index.contents.packed[content as usize] as u64, is_freed: !is_kept && is_freed(index, content, sources, same.len() as u32), is_kept }
            })
            .collect();
        Ok(Some(FilePrice { index, rows, versions, objects: all, kept_objects, holding, contents }))
    }

    pub fn row(&self) -> usize {
        self.rows[0]
    }

    pub fn packed(&self) -> u64 {
        self.contents.iter().map(|u| u.packed).sum()
    }

    pub fn freed(&self) -> u64 {
        self.contents.iter().filter(|u| u.is_freed).map(|u| u.packed).sum()
    }

    /// The contents of the newest version, the largest first, equal ones by `id`.
    pub fn newest_contents(&self, id: &mut impl FnMut(u32) -> Result<String>) -> Result<Vec<(Use, String)>> {
        let newest = self.versions[0].object;
        let mut mine: Vec<u32> = contents_of(self.index, &newest).unwrap_or_default().to_vec();
        mine.sort_unstable();
        mine.dedup();
        let mut out = Vec::with_capacity(mine.len());
        for c in mine {
            if let Ok(i) = self.contents.binary_search_by_key(&c, |u| u.content) {
                out.push((self.contents[i], id(c)?));
            }
        }
        out.sort_by(|a, b| b.0.packed.cmp(&a.0.packed).then_with(|| a.1.cmp(&b.1)));
        Ok(out)
    }

    /// Rows elsewhere that hold the newest version's object, in any version. Empty when nobody does.
    pub fn same_content(&self) -> Vec<usize> {
        let newest = self.versions[0].object;
        if self.kept_objects.binary_search(&newest).is_err() {
            return vec![];
        }
        let from = self.holding.partition_point(|h| h.0 < newest);
        self.holding[from..].iter().take_while(|h| h.0 == newest).map(|h| h.1 as usize).collect()
    }

    /// What removing every version's object everywhere would give back.
    pub fn everywhere(&self) -> Price {
        objects(self.index, &self.objects, None)
    }
}

fn same_path(index: &Index, row: usize) -> impl Iterator<Item = usize> + '_ {
    let (folder, name) = (index.folder_of(row), index.rows.name[row]);
    let files = index.files_in(folder);
    let first = files.start + index.rows.name[files.clone()].partition_point(|n| *n < name);
    (first..files.end).take_while(move |r| index.rows.name[*r] == name)
}

/// A file named by where it is: folder, name, and computer.
pub type Whole = (u32, u32, u32);

pub fn whole(index: &Index, row: usize) -> Whole {
    (index.folder_of(row), index.rows.name[row], index.computer[index.rows.source.get(row) as usize])
}

/// Another file, with the first of its sources in alphabetical order.
#[derive(Clone, Copy, Debug)]
pub struct Other {
    pub row: usize,
    /// Bytes it shares.
    pub shared: u64,
}

/// Where a file's space goes when it is deleted: what comes back, and who keeps the rest.
pub struct Breakdown {
    pub packed: u64,
    pub freed: u64,
    /// Bytes that identical copies keep, and those copies, by path.
    pub copied: u64,
    pub copies: Vec<Other>,
    /// Bytes that other files keep, and those files, the ones that share most first.
    pub shared: u64,
    pub sharers: Vec<Other>,
    /// Bytes something else uses that isn't in the index.
    pub unmatched: u64,
    /// Deleting all of them together, when there are few enough: how many others, and the price.
    pub together: Option<(u64, Price)>,
    /// Contents that somebody else uses too: whose paths, and whether an identical copy does.
    pub users: HashMap<u32, (Vec<usize>, bool)>,
}

pub fn breakdown(price: &FilePrice, few: usize) -> Result<Breakdown> {
    let index = price.index;
    let own: HashSet<u32> = price.rows.iter().map(|r| *r as u32).collect();
    let mut copies: Vec<u32> = price.holding.iter().filter(|h| price.kept_objects.binary_search(&h.0).is_ok() && !own.contains(&h.1)).map(|h| h.1).collect();
    copies.sort_unstable();
    copies.dedup();

    // Other objects that use a content which stays: split ones that list it, and whole files that are it
    let stays: HashSet<u32> = price.contents.iter().filter(|u| !u.is_freed && !u.is_kept).map(|u| u.content).collect();
    let mut using: HashMap<u32, Vec<u32>> = HashMap::default();
    if !stays.is_empty() {
        let splits = &index.contents.splits;
        for i in 0..splits.first_folder as usize {
            let object = splits.object[i];
            if price.objects.binary_search(&object).is_ok() {
                continue;
            }
            for piece in splits.pieces(i).iter().filter(|p| stays.contains(p)) {
                let list = using.entry(object).or_default();
                if !list.contains(piece) {
                    list.push(*piece);
                }
            }
        }
        for content in stays.iter().filter(|c| (**c as usize) < index.contents.size.len() && price.objects.binary_search(c).is_err()) {
            using.entry(*content).or_default().push(*content);
        }
    }
    let mut wanted: Vec<u32> = using.keys().copied().collect();
    wanted.sort_unstable();
    let mut by_row: HashMap<u32, Vec<u32>> = HashMap::default();
    for (object, row) in holders(index, &wanted) {
        if !own.contains(&row) {
            by_row.entry(row).or_default().extend(&using[&object]);
        }
    }

    let mut others: Vec<usize> = by_row.keys().chain(&copies).map(|r| *r as usize).collect();
    others.sort_unstable();
    others.dedup();
    let together = (!others.is_empty() && others.len() <= few).then(|| {
        let different: HashSet<Whole> = others.iter().map(|r| whole(index, *r)).collect();
        let all: Vec<usize> = price.rows.iter().chain(&others).copied().collect();
        (different.len() as u64, files(index, &all, true, true))
    });

    let packed = |contents: &mut Vec<u32>| -> u64 {
        contents.sort_unstable();
        contents.dedup();
        contents.iter().map(|c| index.contents.packed[*c as usize] as u64).sum()
    };
    let matched: HashSet<u32> = by_row.values().flatten().copied().collect();
    let sum = |fits: &dyn Fn(&Use) -> bool| price.contents.iter().filter(|u| fits(u)).map(|u| u.packed).sum::<u64>();

    let mut users: HashMap<u32, (Vec<usize>, bool)> = HashMap::default();
    for (row, contents) in &by_row {
        for c in contents {
            users.entry(*c).or_default().0.push(*row as usize);
        }
    }
    for (rows, _) in users.values_mut() {
        rows.sort_by(|a, b| by_path(index, *a, *b));
        rows.dedup_by_key(|r| (index.folder_of(*r), index.rows.name[*r]));
    }
    for u in price.contents.iter().filter(|u| u.is_kept) {
        users.entry(u.content).or_default().1 = true;
    }

    let mut sharers: HashMap<Whole, (usize, Vec<u32>)> = HashMap::default();
    for (row, contents) in &by_row {
        let one = sharers.entry(whole(index, *row as usize)).or_insert_with(|| (*row as usize, vec![]));
        one.0 = first_source(index, one.0, *row as usize);
        one.1.extend(contents);
    }
    let mut sharers: Vec<Other> = sharers.into_values().map(|(row, mut contents)| Other { row, shared: packed(&mut contents) }).collect();
    sharers.sort_by(|a, b| b.shared.cmp(&a.shared).then_with(|| by_path(index, a.row, b.row)).then_with(|| rank(index, a.row).cmp(&rank(index, b.row))));

    let mut one_each: HashMap<Whole, usize> = HashMap::default();
    for row in &copies {
        let one = one_each.entry(whole(index, *row as usize)).or_insert(*row as usize);
        *one = first_source(index, *one, *row as usize);
    }
    let mut copies: Vec<Other> = one_each.into_values().map(|row| Other { row, shared: 0 }).collect();
    copies.sort_by(|a, b| by_path(index, a.row, b.row).then_with(|| rank(index, a.row).cmp(&rank(index, b.row))));

    Ok(Breakdown {
        packed: price.packed(),
        freed: price.freed(),
        copied: sum(&|u| !u.is_freed && u.is_kept),
        copies,
        shared: sum(&|u| matched.contains(&u.content) && stays.contains(&u.content)),
        sharers,
        unmatched: sum(&|u| stays.contains(&u.content) && !matched.contains(&u.content)),
        together,
        users,
    })
}

fn rank(index: &Index, row: usize) -> u32 {
    index.source_rank[index.rows.source.get(row) as usize]
}

fn first_source(index: &Index, a: usize, b: usize) -> usize {
    if rank(index, b) < rank(index, a) { b } else { a }
}

pub fn by_path(index: &Index, a: usize, b: usize) -> Ordering {
    index.compare_paths((index.folder_of(a), index.rows.name[a]), (index.folder_of(b), index.rows.name[b]))
}

/// A set of files, as the panel for several of them sums it up.
pub struct Batch {
    pub files: usize,
    pub contents: usize,
    /// Sources by number, in alphabetical order.
    pub sources: Vec<usize>,
    pub versions: u64,
    /// The newest sizes, identical contents once.
    pub size: u64,
    pub price: Price,
}

/// `keep_copies`: only these paths go, so that data a copy elsewhere needs stays.
pub fn batch(index: &Index, rows: &[usize], all_versions: bool, keep_copies: bool) -> Batch {
    let different: HashSet<Whole> = rows.iter().map(|r| whole(index, *r)).collect();
    let mut newest: Vec<u32> = rows.iter().map(|r| index.rows.object[*r]).collect();
    newest.sort_unstable();
    newest.dedup();
    let mut sources: Vec<usize> = rows.iter().map(|r| index.rows.source.get(*r) as usize).collect();
    sources.sort_unstable();
    sources.dedup();
    sources.sort_by_key(|s| index.source_rank[*s]);
    Batch {
        files: different.len(),
        contents: newest.len(),
        sources,
        versions: if all_versions { rows.iter().map(|r| index.rows.versions(*r) as u64).sum() } else { rows.len() as u64 },
        size: newest.iter().map(|o| index.contents.size.get(*o as usize)).sum(),
        price: files(index, rows, all_versions, keep_copies),
    }
}

/// Rows in the order of what they take, the most first.
pub fn largest_first(index: &Index, rows: &mut [usize]) {
    rows.sort_by(|a, b| {
        (Reverse(index.packed(*a)), Reverse(index.size(*a)), rank(index, *a))
            .cmp(&(Reverse(index.packed(*b)), Reverse(index.size(*b)), rank(index, *b)))
            .then_with(|| by_path(index, *a, *b))
    });
}
