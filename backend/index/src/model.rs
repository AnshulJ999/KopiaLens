//! The facts an index is made of, and what follows from them.
//!
//! kopia keeps each folder as an object of its own that lists what is directly in it, and an unchanged
//! folder is the same object in every snapshot. Those lists, the snapshots, and the stored sizes are the
//! facts. Everything the app shows about paths follows from them: [`places`] finds every path a folder
//! object stands at, and [`rows`] every file that was ever at a path, with its versions.

use ahash::AHashMap;
use rayon::prelude::*;

use crate::column::{Column, Marks, NONE, Sizes, make_room, starts};
use crate::error::{Error, Result};
use crate::source::Source;
use crate::text::Names;

/// An entry that is a link and not a file has this added to its mode.
pub const LINK: u8 = 128;
/// A mode kopia wrote that isn't in [`MODES`].
pub const ODD_MODE: u8 = 127;
/// A time kopia left out.
pub const NO_TIME: i64 = i64::MIN;

/// File modes as kopia writes them. Stored as the position, so new ones are only ever added at the end.
pub const MODES: [&str; 19] =
    ["0666", "0777", "0555", "0444", "0644", "0755", "0600", "0700", "0640", "0750", "0664", "0775", "0660", "0770", "0400", "0500", "040000755", "020000755", "04000777"];

/// What kopia wrote about everything inside a folder. Numbers are -1 where it wrote none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub size: i64,
    pub files: i64,
    pub symlinks: i64,
    pub dirs: i64,
    pub newest: i64,
    pub failed: i64,
    pub ignored: i64,
    /// Some old folders carry a size of their own beside the summary.
    pub own_size: i64,
}

impl Default for Summary {
    fn default() -> Self {
        Summary { size: -1, files: -1, symlinks: -1, dirs: -1, newest: NO_TIME, failed: -1, ignored: -1, own_size: -1 }
    }
}

type Field = fn(&mut Summary) -> &mut i64;

/// The numbers of a summary, each under the name its column has in the tables.
pub const SUMMARY: [(&str, Field); 8] = [
    ("size", |s| &mut s.size),
    ("file_count", |s| &mut s.files),
    ("symlinks", |s| &mut s.symlinks),
    ("dirs", |s| &mut s.dirs),
    ("newest", |s| &mut s.newest),
    ("failed", |s| &mut s.failed),
    ("ignored", |s| &mut s.ignored),
    ("own_size", |s| &mut s.own_size),
];

/// A subfolder entry whose folder object wasn't read, and what the entry says about it: nobody says that again when the
/// folder object is read later.
#[derive(Clone, Debug, Default)]
pub struct Unread {
    pub entry: u32,
    pub id: String,
    pub summary: Summary,
    pub cut_short: String,
    pub errors: String,
}

/// Folder objects and what they list. Subfolders and files are kept apart, each in the order of their
/// names, which is the order kopia lists them in.
#[derive(Default)]
pub struct Folders {
    /// Where each folder's subfolders begin; one more than there are folders. The same for its files.
    pub subs: Vec<u32>,
    pub files: Vec<u32>,
    pub sub_name: Vec<u32>,
    pub sub_folder: Vec<u32>,
    pub sub_mode: Vec<u8>,
    pub sub_time: Vec<i64>,
    pub file_name: Vec<u32>,
    pub file_object: Vec<u32>,
    /// The mode, and [`LINK`] for a link.
    pub file_kind: Vec<u8>,
    pub file_time: Vec<i64>,
}

impl Folders {
    pub fn len(&self) -> usize {
        self.subs.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn subs_of(&self, folder: u32) -> std::ops::Range<usize> {
        self.subs[folder as usize] as usize..self.subs[folder as usize + 1] as usize
    }

    pub fn files_of(&self, folder: u32) -> std::ops::Range<usize> {
        self.files[folder as usize] as usize..self.files[folder as usize + 1] as usize
    }
}

/// Every snapshot, one source after another, each source's from the newest to the oldest.
#[derive(Default, Clone)]
pub struct Snapshots {
    /// Where each source's snapshots begin; one more than there are sources.
    pub first: Vec<u32>,
    pub id: Vec<String>,
    /// Microseconds since 1970, UTC.
    pub start: Vec<i64>,
    /// The folder object of the source's own folder, or [`NONE`] when kopia couldn't read it.
    pub root: Vec<u32>,
}

impl Snapshots {
    pub fn of(&self, source: usize) -> std::ops::Range<usize> {
        self.first[source] as usize..self.first[source + 1] as usize
    }
}

/// Every folder path, numbered from the top down with names in order, so that everything below a folder
/// is one unbroken run of numbers. Windows paths come first, then those that begin with `/`.
#[derive(Default)]
pub struct Paths {
    pub parent: Vec<u32>,
    pub name: Vec<u32>,
    /// The number after the last folder below this one.
    pub end: Vec<u32>,
    pub first_posix: u32,
}

/// One folder object at one path in one source, with the newest and the oldest of the source's
/// snapshots that hold it there (0 is the source's newest).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Place {
    pub path: u32,
    pub source: u32,
    pub newest: u32,
    pub oldest: u32,
    pub folder: u32,
}

/// Every file a source ever had at a path: ordered by folder, name, and source, so that copies of one
/// file held by several sources stand next to each other.
#[derive(Default)]
pub struct Rows {
    /// Where each path's files begin; one more than there are paths.
    pub first_of: Vec<u32>,
    pub name: Vec<u32>,
    pub source: Column,
    /// The newest content.
    pub object: Vec<u32>,
    /// Whether the source's newest snapshot holds it.
    pub latest: Vec<u8>,
    /// When it was first and last backed up, as places in the list of dates.
    pub first_seen: Column,
    pub last_seen: Column,
    pub several: Several,
    /// When the content of a row that never had another first was at its path, as a place in the list of dates.
    /// Only filled when an index is made; [`crate::index::Index::first_there`] loads it.
    pub there: Vec<u32>,
    /// Microseconds since 1970, UTC, sorted.
    pub dates: Vec<i64>,
}

impl Rows {
    /// The same with first dates that no snapshot can give any more, by row number.
    pub fn dated(mut self, earlier: &[(u32, i64)]) -> Rows {
        if earlier.is_empty() {
            return self;
        }
        let mut dates: Vec<i64> = self.dates.iter().copied().chain(earlier.iter().map(|e| e.1)).collect();
        dates.sort_unstable();
        dates.dedup();
        let place = |time: i64| dates.binary_search(&time).unwrap_or(0) as u32;
        let moved: Vec<u32> = self.dates.iter().map(|d| place(*d)).collect();
        let shifted = |c: &Column| c.iter().map(|d| moved[d as usize]).collect::<Vec<u32>>();
        let mut first_seen = shifted(&self.first_seen);
        for (row, time) in earlier {
            if let Some(seen) = first_seen.get_mut(*row as usize) {
                *seen = (*seen).min(place(*time));
            }
        }
        self.last_seen = Column::new(shifted(&self.last_seen));
        self.first_seen = Column::new(first_seen);
        self.there.iter_mut().chain(&mut self.several.there).for_each(|d| *d = moved[*d as usize]);
        self.dates = dates;
        self
    }

    /// The different contents of a row, sorted.
    #[inline]
    pub fn contents(&self, row: usize) -> &[u32] {
        match self.several.marks.number(row) {
            None => std::slice::from_ref(&self.object[row]),
            Some(i) => self.several.of(i),
        }
    }

    /// How many versions a row has: its different contents, however many snapshots hold them.
    #[inline]
    pub fn versions(&self, row: usize) -> u32 {
        self.contents(row).len() as u32
    }

    /// The versions of all rows.
    pub fn all_versions(&self) -> usize {
        self.object.len() - self.several.row.len() + self.several.object.len()
    }
}

/// The contents of rows that have had more than one. Nearly all files never change, so all other rows only have
/// their newest.
#[derive(Default)]
pub struct Several {
    pub marks: Marks,
    /// These rows, sorted.
    pub row: Vec<u32>,
    /// Where each one's contents begin; one more than there are such rows.
    pub first: Vec<u32>,
    pub object: Vec<u32>,
    /// When each content first was at its path. Like [`Rows::there`].
    pub there: Vec<u32>,
}

impl Several {
    /// `row`: the row of each content, sorted. `rows`: how many rows there are.
    pub fn new(rows: usize, mut row: Vec<u32>, object: Vec<u32>, there: Vec<u32>) -> Self {
        let first = starts(row.chunk_by(|a, b| a == b).map(|same| same.len() as u32).collect::<Vec<_>>().into_iter());
        row.dedup();
        row.shrink_to_fit();
        Several { marks: Marks::new(rows, &row), row, first, object, there }
    }

    pub fn of(&self, i: usize) -> &[u32] {
        &self.object[self.first[i] as usize..self.first[i + 1] as usize]
    }

    /// The row of each content.
    pub fn rows(&self) -> Vec<u32> {
        self.row.iter().enumerate().flat_map(|(i, row)| std::iter::repeat_n(*row, self.of(i).len())).collect()
    }

    pub fn bytes(&self) -> usize {
        self.marks.bytes() + (self.row.capacity() + self.first.capacity() + self.object.capacity()) * 4
    }
}

const DEEPEST: usize = 4096;

/// Finds every path every folder object stands at, level by level over all sources at once.
pub fn places(folders: &Folders, snapshots: &Snapshots, sources: &[Source], names: &Names) -> Result<(Paths, Vec<Place>)> {
    let mut parent: Vec<u32> = vec![];
    let mut name: Vec<u32> = vec![];
    // Folders above and at the sources' own ones. A top folder's parent is NONE, or NONE - 1 for "/".
    let mut known: AHashMap<(u32, u32), u32> = AHashMap::new();
    let mut begin: Vec<Vec<Place>> = vec![];
    for (s, source) in sources.iter().enumerate() {
        let mut at = if source.separator == '/' { NONE - 1 } else { NONE };
        let mut depth = 0;
        for part in source.root_parts() {
            let id = names.find(part).ok_or_else(|| Error::Damaged(format!("a folder above source {s} has no name")))?;
            at = *known.entry((at, id)).or_insert_with(|| {
                parent.push(at);
                name.push(id);
                parent.len() as u32 - 1
            });
            depth += 1;
        }
        if begin.len() <= depth {
            begin.resize_with(depth + 1, Vec::new);
        }
        for (rank, snap) in snapshots.of(s).enumerate() {
            let folder = snapshots.root[snap];
            if folder != NONE {
                begin[depth].push(Place { path: at, source: s as u32, newest: rank as u32, oldest: rank as u32, folder });
            }
        }
    }

    let (mut all, mut level): (Vec<Place>, Vec<Place>) = (vec![], vec![]);
    let mut depth = 0;
    while depth < begin.len() || !level.is_empty() {
        if depth > DEEPEST {
            return Err(Error::Damaged("folders lie deeper than any real one".into()));
        }
        if let Some(more) = begin.get_mut(depth) {
            level.append(more);
        }
        merge(&mut level);
        let mut below: Vec<(u32, u32, Place)> = level
            .par_iter()
            .flat_map_iter(|p| {
                folders.subs_of(p.folder).filter(|&i| folders.sub_folder[i] != NONE).map(|i| (p.path, folders.sub_name[i], Place { folder: folders.sub_folder[i], ..*p }))
            })
            .collect();
        all.append(&mut level);
        below.par_sort_unstable_by_key(|(path, name, _)| (*path, *name));
        let mut last = (NONE, NONE, NONE);
        level.reserve(below.len());
        for (above, id, mut place) in below {
            if (above, id) != (last.0, last.1) {
                let number = known.get(&(above, id)).copied().unwrap_or_else(|| {
                    parent.push(above);
                    name.push(id);
                    parent.len() as u32 - 1
                });
                last = (above, id, number);
            }
            place.path = last.2;
            level.push(place);
        }
        depth += 1;
    }

    let (paths, number) = from_the_top(&parent, &name);
    all.par_iter_mut().for_each(|p| p.path = number[p.path as usize]);
    all.par_sort_unstable();
    Ok((paths, all))
}

/// The same folder object at the same path in the same source once, with its newest and oldest snapshot.
fn merge(places: &mut Vec<Place>) {
    places.par_sort_unstable_by_key(|p| (p.path, p.source, p.folder));
    places.dedup_by(|next, kept| {
        let same = next.path == kept.path && next.source == kept.source && next.folder == kept.folder;
        if same {
            kept.newest = kept.newest.min(next.newest);
            kept.oldest = kept.oldest.max(next.oldest);
        }
        same
    });
}

/// Numbers folders from the top down. Returns them with each old number's new one.
fn from_the_top(parent: &[u32], name: &[u32]) -> (Paths, Vec<u32>) {
    let n = parent.len();
    // Windows tops, then "/" tops, then everybody else by parent
    let group = |p: u32| match p {
        NONE => 0u32,
        p if p == NONE - 1 => 1,
        p => p + 2,
    };
    let mut children: Vec<(u32, u32, u32)> = (0..n).map(|i| (group(parent[i]), name[i], i as u32)).collect();
    children.par_sort_unstable();
    let mut size = vec![0u32; n + 2];
    children.iter().for_each(|c| size[c.0 as usize] += 1);
    let first = starts(size.into_iter());
    let of = |g: usize| children[first[g] as usize..first[g + 1] as usize].iter().rev().map(|c| (c.2, false));

    let (mut number, mut order, mut end) = (vec![0u32; n], Vec::with_capacity(n), vec![0u32; n]);
    let mut first_posix = 0;
    for top in 0..2 {
        if top == 1 {
            first_posix = order.len() as u32;
        }
        let mut open: Vec<(u32, bool)> = of(top).collect();
        while let Some((folder, done)) = open.pop() {
            if done {
                end[number[folder as usize] as usize] = order.len() as u32;
                continue;
            }
            number[folder as usize] = order.len() as u32;
            order.push(folder);
            open.push((folder, true));
            open.extend(of(folder as usize + 2));
        }
    }
    let up = |p: u32| if p >= NONE - 1 { NONE } else { number[p as usize] };
    let paths = Paths { parent: order.iter().map(|&f| up(parent[f as usize])).collect(), name: order.iter().map(|&f| name[f as usize]).collect(), end, first_posix };
    (paths, number)
}

/// A file in one place: name, source, newest and oldest snapshot, content. Sorted, that puts a file's
/// newest version first.
type Seen = (u32, u32, u32, u32, u32);

#[derive(Default)]
struct Block {
    files: Vec<u32>,
    name: Vec<u32>,
    source: Vec<u32>,
    object: Vec<u32>,
    latest: Vec<u8>,
    first_seen: Vec<u32>,
    last_seen: Vec<u32>,
    there: Vec<u32>,
    /// Row in the block, content, and when it first was there.
    several: Vec<(u32, u32, u32)>,
}

impl Block {
    /// Adds the files of the next block.
    fn append(&mut self, next: &Block) {
        fn add<T: Copy>(all: &mut Vec<T>, next: &[T]) {
            make_room(all, next.len());
            all.extend_from_slice(next);
        }
        let before = self.name.len() as u32;
        make_room(&mut self.several, next.several.len());
        self.several.extend(next.several.iter().map(|s| (before + s.0, s.1, s.2)));
        add(&mut self.files, &next.files);
        add(&mut self.name, &next.name);
        add(&mut self.source, &next.source);
        add(&mut self.object, &next.object);
        add(&mut self.latest, &next.latest);
        add(&mut self.first_seen, &next.first_seen);
        add(&mut self.last_seen, &next.last_seen);
        add(&mut self.there, &next.there);
    }
}

/// Finds every file that was ever at a path.
pub fn rows(folders: &Folders, snapshots: &Snapshots, paths: usize, places: &[Place]) -> Rows {
    let mut at = vec![0u32; paths];
    places.iter().for_each(|p| at[p.path as usize] += 1);
    let first_place = starts(at.into_iter());

    let mut dates: Vec<i64> = snapshots.start.clone();
    dates.sort_unstable();
    dates.dedup();
    let date = |time: i64| dates.binary_search(&time).unwrap_or(0) as u32;
    let snapshot_date: Vec<u32> = snapshots.start.iter().map(|&t| date(t)).collect();

    const STEP: usize = 2048;
    let block = |b: usize| {
        let mut out = Block::default();
        let mut seen: Vec<Seen> = vec![];
        let mut contents: Vec<(u32, u32)> = vec![];
        for path in b * STEP..((b + 1) * STEP).min(paths) {
            seen.clear();
            for p in &places[first_place[path] as usize..first_place[path + 1] as usize] {
                for f in folders.files_of(p.folder) {
                    if folders.file_kind[f] & LINK == 0 {
                        seen.push((folders.file_name[f], p.source, p.newest, p.oldest, folders.file_object[f]));
                    }
                }
            }
            seen.sort_unstable();
            let before = out.name.len();
            for versions in seen.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
                let (name, source, newest, _, object) = versions[0];
                let oldest = versions.iter().map(|v| v.3).max().unwrap_or(newest);
                let snaps = snapshots.first[source as usize];
                // Each content once, with the oldest snapshot that holds it here
                contents.clear();
                contents.extend(versions.iter().map(|v| (v.4, v.3)));
                contents.sort_unstable_by_key(|c| (c.0, std::cmp::Reverse(c.1)));
                contents.dedup_by_key(|c| c.0);
                out.name.push(name);
                out.source.push(source);
                out.object.push(object);
                out.latest.push((newest == 0) as u8);
                out.last_seen.push(snapshot_date[(snaps + newest) as usize]);
                out.first_seen.push(snapshot_date[(snaps + oldest) as usize]);
                let there = |oldest: u32| snapshot_date[(snaps + oldest) as usize];
                if let [only] = contents.as_slice() {
                    out.there.push(there(only.1));
                } else {
                    let row = out.there.len() as u32;
                    out.there.push(0);
                    out.several.extend(contents.iter().map(|c| (row, c.0, there(c.1))));
                }
            }
            out.files.push((out.name.len() - before) as u32);
        }
        out
    };
    // A few blocks for each thread at a time, or all of it would be held twice
    let mut all = Block::default();
    for some in (0..paths.div_ceil(STEP)).collect::<Vec<_>>().chunks(rayon::current_num_threads() * 4) {
        let blocks: Vec<Block> = some.par_iter().map(|b| block(*b)).collect();
        blocks.iter().for_each(|b| all.append(b));
    }

    let part = |of: fn(&(u32, u32, u32)) -> u32| all.several.iter().map(of).collect::<Vec<u32>>();
    Rows {
        first_of: starts(all.files.into_iter()),
        several: Several::new(all.name.len(), part(|s| s.0), part(|s| s.1), part(|s| s.2)),
        name: all.name,
        source: Column::new(all.source),
        object: all.object,
        latest: all.latest,
        first_seen: Column::new(all.first_seen),
        last_seen: Column::new(all.last_seen),
        there: all.there,
        dates,
    }
}

/// What is stored in the repository. A whole file, and each piece of a split one, is a content; contents
/// are numbered with the file objects first and the pieces of split objects after them.
#[derive(Default)]
pub struct Contents {
    /// The size of each file object, as the file had it.
    pub size: Sizes,
    /// Bytes each content takes in the repository. For a split file object this is 0: its pieces count.
    pub packed: Vec<u32>,
    /// How many sources use each content, and how many different (source, object) pairs. A content that
    /// is no object's piece has 0 pairs.
    pub sources: Column,
    pub pairs: Column,
    pub splits: Splits,
}

/// Objects too big for one content, and the contents each is made of.
#[derive(Default)]
pub struct Splits {
    /// File object numbers, sorted, and after them split folder objects.
    pub object: Vec<u32>,
    pub first_folder: u32,
    /// Where each one's pieces begin; one more than there are split objects.
    pub first: Vec<u32>,
    pub piece: Vec<u32>,
}

impl Splits {
    pub fn of_file(&self, object: u32) -> Option<&[u32]> {
        let files = &self.object[..self.first_folder as usize];
        files.binary_search(&object).ok().map(|i| self.pieces(i))
    }

    pub fn of_folder(&self, folder: u32) -> Option<&[u32]> {
        let at = self.first_folder as usize;
        self.object[at..].binary_search(&folder).ok().map(|i| self.pieces(at + i))
    }

    pub fn pieces(&self, i: usize) -> &[u32] {
        &self.piece[self.first[i] as usize..self.first[i + 1] as usize]
    }
}

/// kopia's ids of objects and contents: a few letters that say what it is, and a hash.
#[derive(Default, Clone)]
pub struct Ids {
    /// Bytes per hash, the same throughout a repository.
    pub width: usize,
    pub hash: Vec<u8>,
    /// The letters, as places in a list all ids share.
    pub letters: Vec<u8>,
}

impl Ids {
    /// Room for `count` ids, to be [`put`](Ids::put) in place.
    pub fn with_room(width: usize, count: usize) -> Self {
        Ids { width, hash: vec![0; count * width], letters: vec![0; count] }
    }

    /// Puts an id in its place; [`NONE`] is no place.
    pub fn put(&mut self, at: u32, (letters, hash): (u8, &[u8])) {
        if at != NONE {
            let at = at as usize;
            self.letters[at] = letters;
            self.hash[at * self.width..(at + 1) * self.width].copy_from_slice(hash);
        }
    }

    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    pub fn text(&self, i: usize, letters: &[String]) -> String {
        id_text(letters.get(self.letters[i] as usize).map_or("", String::as_str), &self.hash[i * self.width..(i + 1) * self.width])
    }
}

/// An id as kopia writes it.
pub fn id_text(letters: &str, hash: &[u8]) -> String {
    let mut out = String::with_capacity(letters.len() + hash.len() * 2);
    out.push_str(letters);
    for byte in hash {
        out.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        out.push(char::from(b"0123456789abcdef"[(byte & 15) as usize]));
    }
    out
}

/// An id taken apart: its letters and its hash.
pub fn parse_id(id: &str) -> Option<(&str, Vec<u8>)> {
    let at = id.bytes().position(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)).unwrap_or(id.len());
    let (letters, hash) = id.split_at(at);
    let digits: Option<Vec<u8>> = hash.bytes().map(|b| (b as char).to_digit(16).map(|d| d as u8)).collect();
    let digits = digits.filter(|d| d.len() % 2 == 0 && !d.is_empty())?;
    Some((letters, digits.as_chunks::<2>().0.iter().map(|[high, low]| high << 4 | low).collect()))
}

/// An entry kopia wrote with something this version doesn't know, kept word for word.
#[derive(Clone, Debug)]
pub struct Oddity {
    pub is_folder: bool,
    /// The entry's number among the subfolders or the files of all folders.
    pub entry: u32,
    pub text: String,
}

/// All facts of one repository.
#[derive(Default)]
pub struct Facts {
    pub names: Names,
    pub sources: Vec<String>,
    pub snapshots: Snapshots,
    pub folders: Folders,
    pub summaries: Vec<Summary>,
    /// "incomplete" and "errors" of the few folders that have them.
    pub troubles: Vec<(u32, String, String)>,
    pub oddities: Vec<Oddity>,
    /// The next run asks for these again.
    pub unread: Vec<Unread>,
    pub contents: Contents,
    /// Bytes each folder object takes, and how many sources use it.
    pub folder_packed: Vec<u32>,
    pub folder_sources: Vec<u32>,
    pub letters: Vec<String>,
    pub object_ids: Ids,
    pub folder_ids: Ids,
    pub piece_ids: Ids,
    /// First dates kopia can't give any more, by row number.
    pub earlier: Vec<(u32, i64)>,
}
