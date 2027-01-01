//! Every file of a drive in memory, laid out like a backup index.

use std::ops::Range;

use kopialens_index::column::{Column, NONE, Sizes};
use kopialens_index::text::{Names, lower};
use kopialens_index::{Error, Result};
use rayon::prelude::*;

/// Dates in seconds since 1970. They take four bytes each; the few outside of 1970 to 2106 are kept beside them.
#[derive(Default)]
pub struct Times(Sizes);

impl Times {
    pub fn new(times: Vec<i64>) -> Self {
        Times(Sizes::new(times.into_iter().map(|t| t as u64).collect()))
    }

    #[inline]
    pub fn get(&self, i: usize) -> i64 {
        self.0.get(i) as i64
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.0.bytes()
    }
}

/// The folder's files and folders couldn't be read.
pub const UNREADABLE: u8 = 1;
/// Another disk is shown there. It has a list of its own.
pub const ELSEWHERE: u8 = 2;
/// Its files are only in the cloud, and looking for them would download them.
pub const IN_CLOUD: u8 = 3;
/// It is a kopia repository. Its folders aren't read: there are hundreds of thousands, and their names say nothing.
pub const REPOSITORY: u8 = 4;

/// A folder's own number comes before those of everything in it, and `end` is the first number after them.
#[derive(Default)]
pub struct Folders {
    pub parent: Vec<u32>,
    pub name: Vec<u32>,
    pub end: Vec<u32>,
    /// Where each folder's files begin; one more than there are folders.
    pub first: Vec<u32>,
    /// The number the file system knows it by.
    pub id: Vec<u64>,
    pub changed: Times,
    /// 0, or why nothing is known of what is in it: [`UNREADABLE`], [`ELSEWHERE`], [`IN_CLOUD`], [`REPOSITORY`].
    pub state: Vec<u8>,
    /// Like [`List::from`].
    pub from: Column,
}

/// The folder with the number 0 is the top of what was read, and has an empty name.
#[derive(Default)]
pub struct List {
    /// Sorted as written, so a name's number is its place in the alphabet.
    pub names: Names,
    pub folders: Folders,
    pub name: Vec<u32>,
    pub size: Sizes,
    pub changed: Times,
    pub created: Times,
    pub attributes: Column,
    /// The first snapshot that holds a row as it is. Empty when nobody has compared the list with an earlier one: then
    /// all of it belongs to the first.
    pub from: Column,
    /// The last one. Only in trees of rows that came and went, see [`crate::history`].
    pub until: Column,
}

impl List {
    pub fn files(&self) -> usize {
        self.name.len()
    }

    pub fn files_in(&self, folder: u32) -> Range<usize> {
        self.folders.first[folder as usize] as usize..self.folders.first[folder as usize + 1] as usize
    }

    pub fn files_below(&self, folder: u32) -> Range<usize> {
        self.folders.first[folder as usize] as usize..self.folders.first[self.folders.end[folder as usize] as usize] as usize
    }

    pub fn subfolders(&self, folder: u32) -> impl Iterator<Item = u32> + '_ {
        let end = self.folders.end[folder as usize];
        std::iter::successors(Some(folder + 1).filter(|f| *f < end), move |f| Some(self.folders.end[*f as usize]).filter(|f| *f < end))
    }

    pub fn folder_name(&self, folder: u32) -> &str {
        self.names.get(self.folders.name[folder as usize])
    }

    /// The names from the top down to a folder.
    pub fn way(&self, folder: u32) -> Vec<&str> {
        let (mut parts, mut at) = (vec![], folder);
        while self.folders.parent[at as usize] != NONE {
            parts.push(self.folder_name(at));
            at = self.folders.parent[at as usize];
        }
        parts.reverse();
        parts
    }

    /// The folder these names lead to, whatever their case where `fold` is set.
    pub fn find<'a>(&self, way: impl IntoIterator<Item = &'a str>, fold: bool) -> Option<u32> {
        // Two lists without a difference between them leave one that has no top either
        if self.folders.end.is_empty() {
            return None;
        }
        way.into_iter().filter(|p| !p.is_empty()).try_fold(0, |at, part| {
            let folded = lower(part);
            let exact = self.subfolders(at).find(|f| self.folder_name(*f) == part);
            exact.or_else(|| self.subfolders(at).find(|f| fold && self.names.folded(self.folders.name[*f as usize]) == folded))
        })
    }

    /// Kopia repositories that weren't gone into.
    pub fn closed_repositories(&self) -> impl Iterator<Item = u32> + '_ {
        self.folders.state.iter().enumerate().filter(|(_, s)| **s == REPOSITORY).map(|(i, _)| i as u32)
    }

    pub fn folder_of(&self, file: usize) -> u32 {
        self.folders.first.partition_point(|first| *first as usize <= file) as u32 - 1
    }

    /// Bytes held, roughly.
    pub fn bytes(&self) -> usize {
        let f = &self.folders;
        let words = [&f.parent, &f.name, &f.end, &f.first, &self.name].iter().map(|v| v.capacity() * 4).sum::<usize>();
        self.names.bytes()
            + words
            + f.id.capacity() * 8
            + f.changed.bytes()
            + f.state.capacity()
            + self.size.bytes()
            + self.changed.bytes()
            + self.created.bytes()
            + self.attributes.bytes()
    }

    /// Whether every number points at something that is there.
    pub fn check(&self) -> Result<()> {
        let (f, folders, files) = (&self.folders, self.folders.parent.len(), self.name.len());
        let nests = |i: usize| {
            let (up, end) = (f.parent[i], f.end[i] as usize);
            end > i && end <= folders && if i == 0 { up == NONE && end == folders } else { (up as usize) < i && end <= f.end[up as usize] as usize }
        };
        let is_good = folders > 0
            && [f.name.len(), f.end.len(), f.id.len(), f.changed.len(), f.state.len()].iter().all(|l| *l == folders)
            && f.first.len() == folders + 1
            && f.first.is_sorted()
            && f.first[0] == 0
            && f.first[folders] as usize == files
            && [self.size.len(), self.changed.len()].iter().all(|l| *l == files)
            && (0..folders).into_par_iter().all(nests)
            && f.name.par_iter().chain(&self.name).all(|n| (*n as usize) < self.names.len());
        if is_good { Ok(()) } else { Err(Error::Damaged("the list of a drive doesn't fit together".into())) }
    }
}
