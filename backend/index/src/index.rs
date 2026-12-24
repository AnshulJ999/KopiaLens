//! One repository's index in memory, ready to be asked. It never changes: a new index is loaded beside
//! the old one, and questions that began on the old one finish on it.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use arrow_array::types::UInt8Type;
use rayon::prelude::*;

use crate::column::{Column, NONE};
use crate::error::{Error, Result};
use crate::history::History;
use crate::model::{Contents, Paths, Rows, Snapshots, id_text};
use crate::reach::{Figuring, SourceFigures};
use crate::source::{PathRules, Source, separator_of};
use crate::store::{Manifest, Store};
use crate::table::{fixed, numbers};
use crate::text::{Names, extension, lower};

/// A network share is one place, though its path has four parts: two empty ones, the computer, the share.
pub const SHARE_DEPTH: u32 = 4;

/// The snapshots of a source that were asked about last, with their figures.
type Figured = (Vec<usize>, Arc<SourceFigures>);

pub struct Index {
    pub store: Store,
    pub manifest: Manifest,
    pub names: Names,
    pub sources: Vec<Source>,
    /// Each source's place among all of them in alphabetical order.
    pub source_rank: Vec<u32>,
    /// A number per computer: sources with the same one are on the same computer.
    pub computer: Vec<u32>,
    pub snapshots: Snapshots,
    pub paths: Paths,
    /// How many parts a path has: 1 for a drive.
    pub depth: Vec<u16>,
    pub rows: Rows,
    pub contents: Contents,
    /// Bytes each file object takes in the repository, all its pieces together.
    pub object_packed: Vec<u64>,
    extensions: OnceLock<Extensions>,
    path_order: OnceLock<Vec<u32>>,
    history: OnceLock<History>,
    first_there: OnceLock<Column>,
    id_order: OnceLock<Vec<u64>>,
    figures: Mutex<HashMap<usize, Figured>>,
}

/// Every name's extension, as a place in the alphabet of all extensions.
pub struct Extensions {
    pub of_name: Column,
    pub all: Vec<String>,
}

impl Index {
    pub fn load(store: Store, rules: &HashMap<String, PathRules>) -> Result<Index> {
        let ((names, paths), (rows, contents)) = rayon::join(|| rayon::join(|| store.names(), || store.paths()), || rayon::join(|| store.rows(), || store.contents()));
        let (names, paths, rows, contents) = (names?, paths?, rows?, contents?);
        let sources: Vec<Source> = store.sources()?.iter().map(|k| Source::new(k, rules)).collect();
        let snapshots = store.snapshots()?;
        check(&names, &paths, &rows, &contents, &sources, &snapshots)?;

        let mut depth = vec![1u16; paths.parent.len()];
        for p in 0..depth.len() {
            if paths.parent[p] != NONE {
                depth[p] = depth[paths.parent[p] as usize].saturating_add(1);
            }
        }
        let mut by_key: Vec<usize> = (0..sources.len()).collect();
        by_key.sort_by(|a, b| sources[*a].key.cmp(&sources[*b].key));
        let mut source_rank = vec![0; sources.len()];
        by_key.iter().enumerate().for_each(|(rank, s)| source_rank[*s] = rank as u32);

        let computer = sources.iter().map(|s| sources.iter().position(|o| o.host == s.host).unwrap_or(0) as u32).collect();

        let mut object_packed: Vec<u64> = contents.packed[..contents.size.len()].iter().map(|b| *b as u64).collect();
        for i in 0..contents.splits.first_folder as usize {
            object_packed[contents.splits.object[i] as usize] = contents.splits.pieces(i).iter().map(|p| contents.packed[*p as usize] as u64).sum();
        }
        Ok(Index {
            manifest: store.manifest.clone(),
            store,
            names,
            sources,
            source_rank,
            computer,
            snapshots,
            paths,
            depth,
            rows,
            contents,
            object_packed,
            extensions: OnceLock::new(),
            path_order: OnceLock::new(),
            history: OnceLock::new(),
            first_there: OnceLock::new(),
            id_order: OnceLock::new(),
            figures: Mutex::default(),
        })
    }

    /// When each content of each row first was at its path, as places in the list of dates.
    pub fn first_there(&self) -> Result<&Column> {
        if let Some(f) = self.first_there.get() {
            return Ok(f);
        }
        let loaded = self.store.column("row_contents", "first")?;
        if loaded.len() != self.rows.contents.len() || loaded.max().is_some_and(|d| d as usize >= self.rows.dates.len()) {
            return Err(Error::Damaged("there isn't one first date per version".into()));
        }
        Ok(self.first_there.get_or_init(|| loaded))
    }

    /// What each of these snapshots brought in, takes, and alone holds. Each list stands for all snapshots its
    /// source has, the newest first.
    pub fn figures(&self, lists: &[(usize, Vec<usize>)]) -> Result<Vec<Arc<SourceFigures>>> {
        let known = |source: usize, snapshots: &Vec<usize>| {
            let figures = self.figures.lock().unwrap_or_else(PoisonError::into_inner);
            figures.get(&source).filter(|f| f.0 == *snapshots).map(|f| f.1.clone())
        };
        let mut work = None;
        let mut out = Vec::with_capacity(lists.len());
        for (source, snapshots) in lists {
            if let Some(figures) = known(*source, snapshots) {
                out.push(figures);
                continue;
            }
            let work = match &work {
                Some(w) => w,
                None => work.insert(Figuring::new(self)?),
            };
            let figures = Arc::new(work.of(snapshots));
            self.figures.lock().unwrap_or_else(PoisonError::into_inner).insert(*source, (snapshots.clone(), figures.clone()));
            out.push(figures);
        }
        Ok(out)
    }

    /// A number per file object that puts them in the order of kopia's ids: the first eight characters.
    pub fn id_order(&self) -> Result<&Vec<u64>> {
        if let Some(o) = self.id_order.get() {
            return Ok(o);
        }
        let letters = &self.manifest.letters;
        let parts = self.store.table("object_ids")?.scan(&["hash", "letters"], |b| {
            let (hash, code) = (fixed(b, "hash")?, numbers::<UInt8Type>(b, "letters")?);
            Ok((0..b.num_rows())
                .map(|i| {
                    let start = id_text(letters.get(code.value(i) as usize).map_or("", String::as_str), hash.value(i).get(..8).unwrap_or_default());
                    start.bytes().chain(std::iter::repeat(0)).take(8).fold(0u64, |n, b| n << 8 | b as u64)
                })
                .collect::<Vec<u64>>())
        })?;
        let order = parts.concat();
        if order.len() != self.contents.size.len() {
            return Err(Error::Damaged("there isn't one id per file object".into()));
        }
        Ok(self.id_order.get_or_init(|| order))
    }

    /// Which folder object stood where, loaded when it is first asked for.
    pub fn history(&self) -> Result<&History> {
        if let Some(h) = self.history.get() {
            return Ok(h);
        }
        let loaded = History::load(self)?;
        Ok(self.history.get_or_init(|| loaded))
    }

    /// Bytes held, roughly.
    pub fn bytes(&self) -> usize {
        let words = |v: &Vec<u32>| v.capacity() * 4;
        let r = &self.rows;
        self.names.bytes()
            + words(&self.paths.parent)
            + words(&self.paths.name)
            + words(&self.paths.end)
            + self.depth.capacity() * 2
            + words(&r.first_of)
            + words(&r.name)
            + words(&r.object)
            + words(&r.contents)
            + words(&r.contents_of)
            + r.latest.capacity()
            + [&r.source, &r.first_seen, &r.last_seen, &r.versions, &self.contents.sources, &self.contents.pairs].iter().map(|c| c.bytes()).sum::<usize>()
            + self.contents.size.capacity() * 8
            + self.object_packed.capacity() * 8
            + words(&self.contents.packed)
            + words(&self.contents.splits.piece)
            + self.history.get().map_or(0, History::bytes)
    }

    // ---- paths

    pub fn path_count(&self) -> usize {
        self.paths.parent.len()
    }

    pub fn separator(&self, path: u32) -> char {
        if path >= self.paths.first_posix { '/' } else { '\\' }
    }

    /// The folder's path as it was written: `C:`, `C:\Users`, `\\nas\share`, and an empty text for `/`.
    pub fn folder_path(&self, path: u32) -> String {
        let mut parts = vec![];
        let mut at = path;
        while at != NONE {
            parts.push(self.names.get(self.paths.name[at as usize]));
            at = self.paths.parent[at as usize];
        }
        parts.reverse();
        parts.join(self.separator(path).encode_utf8(&mut [0; 4]))
    }

    /// The folder's path as it is shown, where the top of a Linux computer is `/`.
    pub fn shown_path(&self, path: u32) -> String {
        let text = self.folder_path(path);
        if text.is_empty() && path >= self.paths.first_posix { "/".into() } else { text }
    }

    pub fn file_path(&self, path: u32, name: u32) -> String {
        let mut text = self.folder_path(path);
        text.push(self.separator(path));
        text.push_str(self.names.get(name));
        text
    }

    pub fn row_path(&self, row: usize) -> String {
        self.file_path(self.folder_of(row), self.rows.name[row])
    }

    pub fn folder_of(&self, row: usize) -> u32 {
        self.rows.first_of.partition_point(|first| *first as usize <= row) as u32 - 1
    }

    /// The files directly in a folder.
    pub fn files_in(&self, path: u32) -> Range<usize> {
        self.rows.first_of[path as usize] as usize..self.rows.first_of[path as usize + 1] as usize
    }

    /// The files in a folder and everything below it.
    pub fn files_under(&self, path: u32) -> Range<usize> {
        self.rows.first_of[path as usize] as usize..self.rows.first_of[self.paths.end[path as usize] as usize] as usize
    }

    pub fn subfolders(&self, path: u32) -> Subfolders<'_> {
        Subfolders { paths: &self.paths, next: path + 1, end: self.paths.end[path as usize] }
    }

    pub fn top_folders(&self) -> Subfolders<'_> {
        Subfolders { paths: &self.paths, next: 0, end: self.path_count() as u32 }
    }

    /// Whether the path is on a network share, which counts as one level like a drive letter.
    pub fn on_a_share(&self, path: u32) -> bool {
        let mut top = path;
        while self.paths.parent[top as usize] != NONE {
            top = self.paths.parent[top as usize];
        }
        path < self.paths.first_posix && self.names.get(self.paths.name[top as usize]).is_empty()
    }

    /// The level a person counts a folder at: 1 for a drive and for a share.
    pub fn level(&self, path: u32, on_a_share: bool) -> i32 {
        self.depth[path as usize] as i32 - if on_a_share { SHARE_DEPTH as i32 - 1 } else { 0 }
    }

    /// The folder `depth` parts down on the way to this one, if it lies that deep.
    pub fn ancestor_at(&self, path: u32, depth: u16) -> Option<u32> {
        let mut at = path;
        while self.depth[at as usize] > depth {
            at = self.paths.parent[at as usize];
        }
        (self.depth[at as usize] == depth).then_some(at)
    }

    /// Every folder a path names, and the sources each may be read for: one whose names differ only in
    /// case counts for the sources that don't tell case apart.
    pub fn find_folder(&self, text: &str) -> Vec<Found> {
        let separator = separator_of(text);
        self.find_parts(separator, text.trim_end_matches(separator))
    }

    /// The same for a path without a separator at its end, which for `/` is an empty text.
    pub fn find_parts(&self, separator: char, text: &str) -> Vec<Found> {
        if text.is_empty() && separator != '/' {
            return vec![];
        }
        let folded_sources: Vec<bool> = self.sources.iter().map(|s| s.separator == separator && !s.case_sensitive).collect();
        let exact_sources: Vec<bool> = self.sources.iter().map(|s| s.separator == separator && s.case_sensitive).collect();
        let (any_folded, any_exact) = (folded_sources.contains(&true), exact_sources.contains(&true));

        let of_kind = |p: &u32| (*p >= self.paths.first_posix) == (separator == '/');
        let mut level: Vec<(u32, bool)> = vec![];
        for (i, part) in text.split(separator).enumerate() {
            let folded = lower(part);
            let fits = |p: u32| {
                let name = self.paths.name[p as usize];
                let exact = self.names.get(name) == part;
                (exact || any_folded && self.names.folded(name) == folded).then_some((p, exact))
            };
            level = if i == 0 {
                self.top_folders().filter(of_kind).filter_map(fits).collect()
            } else {
                level.iter().flat_map(|(above, exact)| self.subfolders(*above).filter_map(fits).map(|(p, e)| (p, e && *exact)).collect::<Vec<_>>()).collect()
            };
        }
        level
            .into_iter()
            .filter_map(|(path, exact)| {
                let sources = match (any_folded, exact && any_exact) {
                    (true, true) => folded_sources.iter().zip(&exact_sources).map(|(a, b)| *a || *b).collect(),
                    (true, false) => folded_sources.clone(),
                    (false, true) => exact_sources.clone(),
                    (false, false) => return None,
                };
                Some(Found { path, sources })
            })
            .collect()
    }

    pub fn find_source(&self, key: &str) -> Option<usize> {
        self.sources.iter().position(|s| s.key == key)
    }

    /// The rows of one file, exactly as its path is written, one per source that holds it.
    pub fn find_rows(&self, full_path: &str) -> Range<usize> {
        let separator = separator_of(full_path);
        let Some((folder, name)) = full_path.rsplit_once(separator) else { return 0..0 };
        let Some(name) = self.names.find(name) else { return 0..0 };
        let mut at: Option<u32> = None;
        for part in folder.split(separator) {
            let Some(id) = self.names.find(part) else { return 0..0 };
            let below = match at {
                Some(above) => self.subfolders(above),
                None => self.top_folders(),
            };
            let kind = separator == '/';
            at = below.into_iter().find(|p| self.paths.name[*p as usize] == id && (*p >= self.paths.first_posix) == kind);
            if at.is_none() {
                return 0..0;
            }
        }
        let Some(folder) = at else { return 0..0 };
        let files = self.files_in(folder);
        let names = &self.rows.name[files.clone()];
        files.start + names.partition_point(|n| *n < name)..files.start + names.partition_point(|n| *n <= name)
    }

    /// The row of a name in a folder in one source.
    pub fn row_of(&self, folder: u32, name: u32, source: u32) -> Option<usize> {
        let files = self.files_in(folder);
        let first = files.start + self.rows.name[files.clone()].partition_point(|n| *n < name);
        (first..files.end).take_while(|r| self.rows.name[*r] == name).find(|r| self.rows.source.get(*r) == source)
    }

    pub fn find_row(&self, source: usize, full_path: &str) -> Option<usize> {
        self.find_rows(full_path).find(|r| self.rows.source.get(*r) as usize == source)
    }

    // ---- files

    pub fn size(&self, row: usize) -> u64 {
        self.contents.size.get(self.rows.object[row] as usize).copied().unwrap_or(0)
    }

    pub fn packed(&self, row: usize) -> u64 {
        self.object_packed.get(self.rows.object[row] as usize).copied().unwrap_or(0)
    }

    pub fn first_seen(&self, row: usize) -> i64 {
        self.rows.dates[self.rows.first_seen.get(row) as usize]
    }

    pub fn last_seen(&self, row: usize) -> i64 {
        self.rows.dates[self.rows.last_seen.get(row) as usize]
    }

    pub fn contents_of(&self, row: usize) -> &[u32] {
        &self.rows.contents[self.rows.contents_of[row] as usize..self.rows.contents_of[row + 1] as usize]
    }

    pub fn extensions(&self) -> &Extensions {
        self.extensions.get_or_init(|| {
            let mut all: Vec<String> =
                (0..self.names.len() as u32).into_par_iter().map(|n| extension(self.names.folded(n))).collect::<ahash::HashSet<_>>().into_iter().map(str::to_owned).collect();
            all.par_sort_unstable();
            let of_name =
                (0..self.names.len() as u32).into_par_iter().map(|n| all.binary_search_by(|e| e.as_str().cmp(extension(self.names.folded(n)))).unwrap_or(0) as u32).collect();
            Extensions { of_name: Column::new(of_name), all }
        })
    }

    /// Each folder's place when full paths are put in order as plain text. That isn't the order of the
    /// folders' numbers: `a b\x` comes before `a\x`, because a blank sorts before the separator.
    pub fn path_order(&self) -> &[u32] {
        self.path_order.get_or_init(|| {
            let mut texts: Vec<(String, u32)> = (0..self.path_count() as u32)
                .into_par_iter()
                .map(|p| {
                    let mut text = self.folder_path(p);
                    text.push(self.separator(p));
                    (text, p)
                })
                .collect();
            texts.par_sort_unstable();
            let mut order = vec![0; texts.len()];
            texts.iter().enumerate().for_each(|(place, (_, p))| order[*p as usize] = place as u32);
            order
        })
    }

    /// Puts two files in the order of their full paths as plain text. Fast once [`Index::path_order`] has been
    /// called. It isn't called here: a thread of the pool that waits for a table the pool is making could wait
    /// forever, so whoever shares work out makes the tables before.
    pub fn compare_paths(&self, a: (u32, u32), b: (u32, u32)) -> std::cmp::Ordering {
        if a.0 == b.0 {
            return a.1.cmp(&b.1);
        }
        let nested = |outer: u32, inner: u32| outer < inner && inner < self.paths.end[outer as usize];
        if nested(a.0, b.0) || nested(b.0, a.0) {
            return self.file_path(a.0, a.1).cmp(&self.file_path(b.0, b.1));
        }
        match self.path_order.get() {
            Some(order) => order[a.0 as usize].cmp(&order[b.0 as usize]),
            None => self.file_path(a.0, a.1).cmp(&self.file_path(b.0, b.1)),
        }
    }
}

/// A folder that a path names.
pub struct Found {
    pub path: u32,
    pub sources: Vec<bool>,
}

/// The folders directly inside one.
pub struct Subfolders<'a> {
    paths: &'a Paths,
    next: u32,
    end: u32,
}

impl Iterator for Subfolders<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        (self.next < self.end).then(|| {
            let folder = self.next;
            self.next = self.paths.end[folder as usize];
            folder
        })
    }
}

/// Every number has to point at something that is there, so that no question can trip over a damaged file.
fn check(names: &Names, paths: &Paths, rows: &Rows, contents: &Contents, sources: &[Source], snapshots: &Snapshots) -> Result<()> {
    let bad = |what: &str| Err(Error::Damaged(format!("{what} point at something that isn't there")));
    let below = |v: &[u32], limit: usize| v.par_iter().all(|x| (*x as usize) < limit);
    let climbs = |v: &[u32], last: usize| v.par_windows(2).all(|w| w[0] <= w[1]) && v.last().copied() == Some(last as u32);
    let (n, r) = (paths.parent.len(), rows.name.len());
    if paths.name.len() != n || paths.end.len() != n || rows.first_of.len() != n + 1 || !climbs(&rows.first_of, r) {
        return bad("folders");
    }
    let nested = (0..n).into_par_iter().all(|p| {
        let (up, end) = (paths.parent[p], paths.end[p] as usize);
        end > p && end <= n && (up == NONE || (up as usize) < p && end <= paths.end[up as usize] as usize)
    });
    if !nested || !below(&paths.name, names.len()) || paths.first_posix as usize > n {
        return bad("folders");
    }
    let same = [rows.source.len(), rows.object.len(), rows.latest.len(), rows.first_seen.len(), rows.last_seen.len(), rows.versions.len()].iter().all(|l| *l == r);
    let dated = |c: &Column| c.max().is_none_or(|d| (d as usize) < rows.dates.len());
    if !same || !below(&rows.name, names.len()) || !dated(&rows.first_seen) || !dated(&rows.last_seen) || rows.source.max().is_some_and(|s| s as usize >= sources.len()) {
        return bad("files");
    }
    let objects = contents.size.len();
    if !below(&rows.object, objects) || !below(&rows.contents, objects) || rows.contents_of.len() != r + 1 || !climbs(&rows.contents_of, rows.contents.len()) {
        return bad("versions");
    }
    let (all, s) = (contents.packed.len(), &contents.splits);
    let splits = s.first.len() == s.object.len() + 1 && climbs(&s.first, s.piece.len()) && s.first_folder as usize <= s.object.len();
    if all < objects || contents.sources.len() != all || contents.pairs.len() != all || !splits || !below(&s.piece, all) || !below(&s.object[..s.first_folder as usize], objects) {
        return bad("pieces");
    }
    if snapshots.first.len() != sources.len() + 1 || !climbs(&snapshots.first, snapshots.id.len()) || snapshots.start.len() != snapshots.id.len() {
        return bad("snapshots");
    }
    Ok(())
}
