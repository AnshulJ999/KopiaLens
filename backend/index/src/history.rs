//! Which folder object stood where and when, and what each one lists. Loaded on the first question about
//! versions or single snapshots; the lists of files stay on disk and are read a block at a time.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use arrow_array::RecordBatch;
use arrow_array::types::{Int64Type, UInt8Type, UInt32Type};

use crate::column::{Column, NONE, starts};
use crate::error::{Error, Result};
use crate::index::Index;
use crate::model::{LINK, Summary};
use crate::store::Store;
use crate::table::{Table, numbers};

pub struct History {
    /// Where each folder object's subfolders and files begin; one more than there are folder objects.
    pub subs: Vec<u32>,
    pub files: Vec<u32>,
    pub sub_name: Vec<u32>,
    /// The folder object, or [`NONE`] when kopia couldn't read it.
    pub sub_folder: Vec<u32>,
    /// Where each path's places begin; one more than there are paths. A place is one folder object at one
    /// path in one source, with the newest and the oldest snapshot that hold it there (0 is the newest).
    pub first_place: Vec<u32>,
    pub source: Column,
    pub newest: Column,
    pub oldest: Column,
    pub folder: Vec<u32>,
}

impl History {
    pub fn load(index: &Index) -> Result<History> {
        let store = &index.store;
        let mut per_path = vec![0u32; index.path_count()];
        for p in store.u32s("places", "path")? {
            *per_path.get_mut(p as usize).ok_or_else(|| Error::Damaged("a place without a path".into()))? += 1;
        }
        let ((subs, files), (sub_name, sub_folder)) = rayon::join(
            || rayon::join(|| store.sub_starts(), || store.file_starts()),
            || rayon::join(|| store.u32s("subfolders", "name"), || store.table("subfolders")?.numbers::<UInt32Type>("folder", NONE)),
        );
        let h = History {
            subs: subs?,
            files: files?,
            sub_name: sub_name?,
            sub_folder: sub_folder?,
            first_place: starts(per_path.into_iter()),
            source: store.column("places", "source")?,
            newest: store.column("places", "newest")?,
            oldest: store.column("places", "oldest")?,
            folder: store.u32s("places", "folder")?,
        };
        h.check(index)?;
        Ok(h)
    }

    fn check(&self, index: &Index) -> Result<()> {
        let folders = self.len();
        let snapshots: Vec<u32> = index.snapshots.first.windows(2).map(|w| w[1] - w[0]).collect();
        let lists = self.files.len() == folders + 1 && self.subs.last().copied() == Some(self.sub_name.len() as u32) && self.sub_folder.len() == self.sub_name.len();
        let entries = self.sub_name.iter().all(|n| (*n as usize) < index.names.len()) && self.sub_folder.iter().all(|f| *f == NONE || (*f as usize) < folders);
        let same = [self.source.len(), self.newest.len(), self.oldest.len()].iter().all(|l| *l == self.folder.len());
        let places = same
            && (0..self.folder.len()).all(|i| {
                let source = self.source.get(i) as usize;
                (self.folder[i] as usize) < folders && self.newest.get(i) <= self.oldest.get(i) && snapshots.get(source).is_some_and(|n| self.oldest.get(i) < *n)
            });
        let roots = index.snapshots.root.iter().all(|r| *r == NONE || (*r as usize) < folders);
        if lists && entries && places && roots { Ok(()) } else { Err(Error::Damaged("the backup tree points at something that isn't there".into())) }
    }

    /// The number of folder objects.
    pub fn len(&self) -> usize {
        self.subs.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn bytes(&self) -> usize {
        [&self.subs, &self.files, &self.sub_name, &self.sub_folder, &self.first_place, &self.folder].iter().map(|v| v.capacity() * 4).sum::<usize>()
            + [&self.source, &self.newest, &self.oldest].iter().map(|c| c.bytes()).sum::<usize>()
    }

    pub fn subs_of(&self, folder: u32) -> Range<usize> {
        self.subs[folder as usize] as usize..self.subs[folder as usize + 1] as usize
    }

    pub fn files_of(&self, folder: u32) -> Range<usize> {
        self.files[folder as usize] as usize..self.files[folder as usize + 1] as usize
    }

    pub fn places_at(&self, path: u32) -> Range<usize> {
        self.first_place[path as usize] as usize..self.first_place[path as usize + 1] as usize
    }

    /// The entry of this name among a folder object's subfolders.
    pub fn find_sub(&self, folder: u32, name: u32) -> Option<usize> {
        let subs = self.subs_of(folder);
        self.sub_name[subs.clone()].binary_search(&name).ok().map(|i| subs.start + i)
    }
}

/// Reads runs of rows from disk and keeps the last few blocks unpacked, since questions tend to go on
/// close to where they began.
pub struct Pages {
    table: Arc<Table>,
    columns: &'static [&'static str],
    starts: Vec<usize>,
    kept: VecDeque<(usize, RecordBatch)>,
}

impl Pages {
    const KEEP: usize = 6;

    pub fn new(store: &Store, table: &str, columns: &'static [&'static str]) -> Result<Pages> {
        let table = store.table(table)?;
        let starts = table.block_starts();
        Ok(Pages { table, columns, starts, kept: VecDeque::new() })
    }

    /// Calls `each` with every block that holds some of these rows, and with where they are in it.
    pub fn run(&mut self, rows: Range<usize>, mut each: impl FnMut(&RecordBatch, Range<usize>, usize) -> Result<()>) -> Result<()> {
        let mut at = rows.start;
        while at < rows.end {
            let block = self.starts.partition_point(|s| *s <= at).saturating_sub(1);
            let (from, to) = (self.starts[block], self.starts.get(block + 1).copied().unwrap_or(0));
            if at >= to {
                return Err(Error::Damaged("a table is shorter than it should be".into()));
            }
            let end = rows.end.min(to);
            let i = match self.kept.iter().position(|(b, _)| *b == block) {
                Some(i) => i,
                None => {
                    if self.kept.len() == Self::KEEP {
                        self.kept.pop_front();
                    }
                    self.kept.push_back((block, self.table.block(block, self.columns)?));
                    self.kept.len() - 1
                }
            };
            each(&self.kept[i].1, at - from..end - from, at)?;
            at = end;
        }
        Ok(())
    }
}

/// A file in a folder object's list.
#[derive(Clone, Copy, Debug)]
pub struct FileEntry {
    /// Its number among all files of all folder objects.
    pub entry: u32,
    pub name: u32,
    pub object: u32,
    pub kind: u8,
    /// Nanoseconds since 1970, or `NO_TIME`.
    pub time: i64,
}

impl FileEntry {
    pub fn is_link(&self) -> bool {
        self.kind & LINK != 0
    }
}

/// The files folder objects list.
pub struct FileLists<'a> {
    index: &'a Index,
    history: Arc<History>,
    pages: Pages,
}

impl<'a> FileLists<'a> {
    pub fn new(index: &'a Index) -> Result<Self> {
        Ok(FileLists { index, history: index.history()?, pages: Pages::new(&index.store, "files", &["name", "object", "kind", "seconds", "rest"])? })
    }

    pub fn of(&mut self, folder: u32, mut each: impl FnMut(FileEntry)) -> Result<()> {
        let (names, objects, manifest) = (self.index.names.len(), self.index.contents.size.len(), &self.index.manifest);
        self.pages.run(self.history.files_of(folder), |b, rows, first| {
            let (name, object, kind) = (numbers::<UInt32Type>(b, "name")?, numbers::<UInt32Type>(b, "object")?, numbers::<UInt8Type>(b, "kind")?);
            let (seconds, rest) = (numbers::<Int64Type>(b, "seconds")?, numbers::<UInt32Type>(b, "rest")?);
            for (i, row) in rows.enumerate() {
                let e = FileEntry {
                    entry: (first + i) as u32,
                    name: name.value(row),
                    object: object.value(row),
                    kind: kind.value(row),
                    time: manifest.time(seconds.value(row), rest.value(row)),
                };
                if e.name as usize >= names || e.object as usize >= objects {
                    return Err(Error::Damaged("a file entry points at something that isn't there".into()));
                }
                each(e);
            }
            Ok(())
        })
    }

    /// The file of this name in a folder object.
    pub fn find(&mut self, folder: u32, name: u32) -> Result<Option<FileEntry>> {
        // Names are in order, so whole blocks and halves can be left out
        let manifest = &self.index.manifest;
        let mut found = None;
        self.pages.run(self.history.files_of(folder), |b, rows, first| {
            let names = numbers::<UInt32Type>(b, "name")?;
            if let Ok(i) = names.values()[rows.clone()].binary_search(&name) {
                let row = rows.start + i;
                let time = manifest.time(numbers::<Int64Type>(b, "seconds")?.value(row), numbers::<UInt32Type>(b, "rest")?.value(row));
                let object = numbers::<UInt32Type>(b, "object")?.value(row);
                found = Some(FileEntry { entry: (first + i) as u32, name, object, kind: numbers::<UInt8Type>(b, "kind")?.value(row), time });
            }
            Ok(())
        })?;
        match found {
            Some(e) if e.object as usize >= self.index.contents.size.len() => Err(Error::Damaged("a file entry points at something that isn't there".into())),
            other => Ok(other),
        }
    }
}

/// What kopia wrote about everything inside folder objects.
pub struct Summaries {
    pages: Pages,
}

impl Summaries {
    pub fn new(index: &Index) -> Result<Self> {
        Ok(Summaries { pages: Pages::new(&index.store, "folders", &["size", "file_count", "symlinks", "dirs", "newest", "failed", "ignored", "own_size"])? })
    }

    pub fn of(&mut self, folder: u32) -> Result<Summary> {
        let mut out = Summary::default();
        self.pages.run(folder as usize..folder as usize + 1, |b, rows, _| {
            let get = |column: &str| numbers::<Int64Type>(b, column).map(|v| v.value(rows.start));
            out = Summary {
                size: get("size")?,
                files: get("file_count")?,
                symlinks: get("symlinks")?,
                dirs: get("dirs")?,
                newest: get("newest")?,
                failed: get("failed")?,
                ignored: get("ignored")?,
                own_size: get("own_size")?,
            };
            Ok(())
        })?;
        Ok(out)
    }
}

/// The modes and times of subfolder entries.
pub struct SubEntries {
    pages: Pages,
}

impl SubEntries {
    pub fn new(index: &Index) -> Result<Self> {
        Ok(SubEntries { pages: Pages::new(&index.store, "subfolders", &["mode", "seconds", "rest"])? })
    }

    pub fn of(&mut self, index: &Index, entry: usize) -> Result<(u8, i64)> {
        let mut out = (0, 0);
        self.pages.run(entry..entry + 1, |b, rows, _| {
            let time = index.manifest.time(numbers::<Int64Type>(b, "seconds")?.value(rows.start), numbers::<UInt32Type>(b, "rest")?.value(rows.start));
            out = (numbers::<UInt8Type>(b, "mode")?.value(rows.start), time);
            Ok(())
        })?;
        Ok(out)
    }
}

/// Ids as kopia writes them, looked up by number: file objects with the pieces of split ones after them,
/// or folder objects.
pub struct IdTexts<'a> {
    index: &'a Index,
    first: Pages,
    more: Option<Pages>,
    split: usize,
}

const ID: &[&str] = &["hash", "letters"];

impl<'a> IdTexts<'a> {
    pub fn contents(index: &'a Index) -> Result<Self> {
        Ok(IdTexts { index, first: Pages::new(&index.store, "object_ids", ID)?, more: Some(Pages::new(&index.store, "piece_ids", ID)?), split: index.contents.size.len() })
    }

    pub fn folders(index: &'a Index) -> Result<Self> {
        Ok(IdTexts { index, first: Pages::new(&index.store, "folder_ids", ID)?, more: None, split: usize::MAX })
    }

    /// The numbers of some ids. Reads through all of them.
    pub fn numbers(&mut self, count: usize, wanted: &std::collections::HashSet<String>) -> Result<Vec<u32>> {
        let mut out = vec![];
        self.first.run(0..count, |b, rows, first| {
            let (codes, hashes) = (numbers::<UInt8Type>(b, "letters")?, crate::table::fixed(b, "hash")?);
            for (i, row) in rows.enumerate() {
                let letters = self.index.manifest.letters.get(codes.value(row) as usize).map_or("", String::as_str);
                if wanted.contains(&crate::model::id_text(letters, hashes.value(row))) {
                    out.push((first + i) as u32);
                }
            }
            Ok(())
        })?;
        Ok(out)
    }

    pub fn get(&mut self, number: u32) -> Result<String> {
        let number = number as usize;
        let (pages, row) = match &mut self.more {
            Some(more) if number >= self.split => (more, number - self.split),
            _ => (&mut self.first, number),
        };
        let mut out = String::new();
        pages.run(row..row + 1, |b, rows, _| {
            let code = numbers::<UInt8Type>(b, "letters")?.value(rows.start) as usize;
            out = crate::model::id_text(self.index.manifest.letters.get(code).map_or("", String::as_str), crate::table::fixed(b, "hash")?.value(rows.start));
            Ok(())
        })?;
        Ok(out)
    }
}
