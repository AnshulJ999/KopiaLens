//! Every file Backblaze knows of, with the rule that leaves it out where there is one. In memory and on disk.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

use kopialens_index::column::{Column, NONE, Sizes, starts};
use kopialens_index::table::{Key, Table, Written, copy, write};
use kopialens_index::text::{Names, lower};
use kopialens_index::{Error, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::history::Days;

pub const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";

/// A folder's own number comes before those of everything in it, and `end` is the first number after them.
#[derive(Default)]
pub struct Folders {
    pub parent: Vec<u32>,
    pub name: Vec<u32>,
    pub end: Vec<u32>,
    /// Where each folder's files begin; one more than there are folders.
    pub first: Vec<u32>,
}

/// What a drive holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drive {
    pub key: String,
    pub total: u64,
    pub files: u64,
    pub bytes: u64,
    pub left_out: u64,
    pub left_out_bytes: u64,
}

#[derive(Default)]
pub struct Files {
    /// Sorted as written, so a name's number is its place in the alphabet.
    pub names: Names,
    pub folders: Folders,
    pub name: Vec<u32>,
    pub size: Sizes,
    /// 0 for a file that is backed up, else the number of its rule.
    pub rule: Column,
    /// Rules, and how many files and bytes each leaves out. The first one has the number 1.
    pub rules: Vec<(String, u64, u64)>,
    /// The folders at the top, each with its drive's place in `drives`.
    pub tops: Vec<(u32, u32)>,
    pub drives: Vec<Drive>,
    pub separator: char,
    /// Made by the first question that needs it: each folder's place when full paths are sorted as plain text.
    pub(crate) order: OnceLock<Vec<u32>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Manifest {
    pub format: u32,
    pub generation: u64,
    pub encrypted: bool,
    pub is_mac: bool,
    /// Seconds since 1970.
    pub made: f64,
    pub tables: BTreeMap<String, String>,
}

impl Manifest {
    /// `None`: there is no index, or one of another format.
    pub fn read(folder: &Path) -> Option<Manifest> {
        let about: Manifest = serde_json::from_slice(&std::fs::read(folder.join(MANIFEST)).ok()?).ok()?;
        (about.format == FORMAT).then_some(about)
    }

    fn open(&self, folder: &Path, table: &str, key: Option<&Key>) -> Result<Table> {
        let file = self.tables.get(table).ok_or_else(|| Error::Damaged(format!("the manifest names no table {table}")))?;
        Table::open(&folder.join(file), key)
    }

    fn write(&self, folder: &Path) -> Result<()> {
        let path = folder.join(MANIFEST);
        kopialens_index::versions::write(&path, &serde_json::to_vec_pretty(self)?)
    }
}

pub fn written(folder: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(folder.join(MANIFEST)).and_then(|m| m.modified()).ok()
}

/// What the drives hold, without loading their files.
pub fn drives(folder: &Path, about: &Manifest, key: Option<&Key>) -> Result<Vec<Drive>> {
    let t = about.open(folder, "drives", key)?;
    let number = |column: &str| t.numbers::<arrow::UInt64Type>(column, 0);
    let (total, files, bytes, left_out, left_out_bytes) = (number("total")?, number("files")?, number("bytes")?, number("left_out")?, number("left_out_bytes")?);
    let keys = t.texts("key")?;
    Ok(keys
        .into_iter()
        .enumerate()
        .map(|(i, key)| Drive { key, total: total[i], files: files[i], bytes: bytes[i], left_out: left_out[i], left_out_bytes: left_out_bytes[i] })
        .collect())
}

/// Each rule with the files and bytes it leaves out.
pub fn rules(folder: &Path, about: &Manifest, key: Option<&Key>) -> Result<Vec<(String, u64, u64)>> {
    let t = about.open(folder, "rules", key)?;
    let (files, bytes) = (t.numbers::<arrow::UInt64Type>("files", 0)?, t.numbers::<arrow::UInt64Type>("bytes", 0)?);
    Ok(t.texts("rule")?.into_iter().zip(files).zip(bytes).map(|((r, f), b)| (r, f, b)).collect())
}

pub fn days(folder: &Path, about: &Manifest, key: Option<&Key>) -> Result<Days> {
    let (of, folders) = (about.open(folder, "days", key)?, about.open(folder, "day_folders", key)?);
    Ok(Days {
        folders: folders.texts("folder")?,
        day: of.numbers::<arrow::UInt32Type>("day", 0)?,
        folder: of.numbers::<arrow::UInt32Type>("folder", 0)?,
        files: of.numbers::<arrow::UInt32Type>("files", 0)?,
        bytes: of.numbers::<arrow::UInt64Type>("bytes", 0)?,
    })
}

/// The number types of tables.
mod arrow {
    pub use arrow_array::types::{UInt32Type, UInt64Type};
}

impl Files {
    pub fn load(folder: &Path, about: &Manifest, key: Option<&Key>) -> Result<Files> {
        let of_folders = about.open(folder, "folders", key)?;
        let of_files = about.open(folder, "files", key)?;
        let tops = about.open(folder, "tops", key)?;
        let number = |t: &Table, column: &str| t.numbers::<arrow::UInt32Type>(column, 0);
        let (names, (folders, (files, rest))) = rayon::join(
            || about.open(folder, "names", key)?.names("name"),
            || {
                rayon::join(
                    || {
                        Ok::<_, Error>(Folders {
                            parent: number(&of_folders, "parent")?,
                            name: number(&of_folders, "name")?,
                            end: number(&of_folders, "end")?,
                            first: starts(number(&of_folders, "files")?.into_iter()),
                        })
                    },
                    || {
                        rayon::join(
                            || Ok::<_, Error>((number(&of_files, "name")?, Column::new(number(&of_files, "rule")?), Sizes::new(of_files.numbers::<arrow::UInt64Type>("size", 0)?))),
                            || Ok::<_, Error>((number(&tops, "folder")?, number(&tops, "drive")?, rules(folder, about, key)?, drives(folder, about, key)?)),
                        )
                    },
                )
            },
        );
        let (names, folders, (name, rule, size), (top, drive, rules, drives)) = (names?, folders?, files?, rest?);
        let tops = top.into_iter().zip(drive).collect();
        let separator = if about.is_mac { '/' } else { '\\' };
        let out = Files { names, folders, name, size, rule, rules, tops, drives, separator, order: OnceLock::new() };
        out.check()?;
        Ok(out)
    }

    /// Whether every number points at something that is there.
    fn check(&self) -> Result<()> {
        let (f, folders) = (&self.folders, self.folders.parent.len());
        let nests = |i: usize| (f.parent[i] == NONE || (f.parent[i] as usize) < i) && f.end[i] as usize > i && f.end[i] as usize <= folders;
        let is_good = f.name.len() == folders
            && f.end.len() == folders
            && f.first.len() == folders + 1
            && f.first.is_sorted()
            && f.first.last().is_some_and(|l| *l as usize == self.name.len())
            && self.rule.len() == self.name.len()
            && (0..folders).all(nests)
            && f.name.iter().chain(&self.name).all(|n| (*n as usize) < self.names.len())
            && self.rule.max().is_none_or(|r| r as usize <= self.rules.len())
            && self.tops.iter().all(|(t, d)| (*t as usize) < folders && (*d as usize) < self.drives.len());
        if is_good { Ok(()) } else { Err(Error::Damaged("Backblaze's file list doesn't fit together".into())) }
    }

    /// Writes a whole index beside the current one and then puts it in its place.
    pub fn save(&self, folder: &Path, days: &Days, made: f64, key: Option<&Key>) -> Result<Manifest> {
        let generation = Manifest::read(folder).map_or(0, |m| m.generation) + 1;
        std::fs::create_dir_all(folder.join("tables")).map_err(|e| Error::file(folder, e))?;
        let (f, d) = (&self.folders, &self.drives);
        let tables: Vec<(&str, usize, Vec<Written>)> = vec![
            ("names", self.names.len(), vec![Written::texts("name", |i| self.names.get(i as u32))]),
            (
                "folders",
                f.parent.len(),
                vec![
                    Written::u32s("parent", |i| f.parent[i]),
                    Written::u32s("name", |i| f.name[i]),
                    Written::u32s("end", |i| f.end[i]),
                    Written::u32s("files", |i| f.first[i + 1] - f.first[i]),
                ],
            ),
            ("files", self.name.len(), vec![Written::u32s("name", |i| self.name[i]), Written::u64s("size", |i| self.size.get(i)), Written::u32s("rule", |i| self.rule.get(i))]),
            (
                "rules",
                self.rules.len(),
                vec![Written::texts("rule", |i| &self.rules[i].0), Written::u64s("files", |i| self.rules[i].1), Written::u64s("bytes", |i| self.rules[i].2)],
            ),
            ("tops", self.tops.len(), vec![Written::u32s("folder", |i| self.tops[i].0), Written::u32s("drive", |i| self.tops[i].1)]),
            (
                "drives",
                d.len(),
                vec![
                    Written::texts("key", |i| &d[i].key),
                    Written::u64s("total", |i| d[i].total),
                    Written::u64s("files", |i| d[i].files),
                    Written::u64s("bytes", |i| d[i].bytes),
                    Written::u64s("left_out", |i| d[i].left_out),
                    Written::u64s("left_out_bytes", |i| d[i].left_out_bytes),
                ],
            ),
            ("day_folders", days.folders.len(), vec![Written::texts("folder", |i| &days.folders[i])]),
            (
                "days",
                days.day.len(),
                vec![
                    Written::u32s("day", |i| days.day[i]),
                    Written::u32s("folder", |i| days.folder[i]),
                    Written::u32s("files", |i| days.files[i]),
                    Written::u64s("bytes", |i| days.bytes[i]),
                ],
            ),
        ];
        let done: Vec<Result<(String, String)>> = tables
            .into_par_iter()
            .with_max_len(1)
            .map(|(name, rows, columns)| {
                let file = format!("tables/{name}-{generation}.parquet");
                write(&folder.join(&file), rows, &columns, key)?;
                Ok((name.to_owned(), file))
            })
            .collect();
        let about = Manifest { format: FORMAT, generation, encrypted: key.is_some(), is_mac: self.separator == '/', made, tables: done.into_iter().collect::<Result<_>>()? };
        about.write(folder)?;
        Ok(about)
    }

    // ---- folders and paths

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

    /// A folder's path as written, without a separator at its end; empty for `/`.
    pub fn folder_path(&self, folder: u32) -> String {
        let mut parts = vec![];
        let mut at = folder;
        while at != NONE {
            parts.push(self.names.get(self.folders.name[at as usize]));
            at = self.folders.parent[at as usize];
        }
        parts.reverse();
        parts.join(self.separator.encode_utf8(&mut [0; 4]))
    }

    pub fn file_path(&self, folder: u32, file: usize) -> String {
        let mut path = self.folder_path(folder);
        path.push(self.separator);
        path.push_str(self.names.get(self.name[file]));
        path
    }

    pub fn folder_of(&self, file: usize) -> u32 {
        self.folders.first.partition_point(|first| *first as usize <= file) as u32 - 1
    }

    pub fn drive_of(&self, folder: u32) -> &Drive {
        let top = self.tops.partition_point(|(t, _)| *t <= folder).saturating_sub(1);
        &self.drives[self.tops[top].1 as usize]
    }

    /// The folders a path names, whatever its case. One on another drive that is mounted there counts too.
    pub fn find(&self, path: &str) -> Vec<u32> {
        let path = lower(path.trim_end_matches(self.separator));
        let mut out = vec![];
        for (top, _) in &self.tops {
            let name = self.names.folded(self.folders.name[*top as usize]);
            let Some(rest) = path.strip_prefix(name) else { continue };
            if rest.is_empty() {
                out.push(*top);
            } else if let Some(rest) = rest.strip_prefix(self.separator) {
                let step = |at: u32, part: &str| self.subfolders(at).find(|f| self.names.folded(self.folders.name[*f as usize]) == part);
                out.extend(rest.split(self.separator).try_fold(*top, step));
            }
        }
        out
    }

    /// Drives that are mounted somewhere below a path.
    pub fn mounted_below(&self, path: &str) -> Vec<u32> {
        let mut path = lower(path.trim_end_matches(self.separator));
        path.push(self.separator);
        self.tops.iter().map(|(t, _)| *t).filter(|t| self.names.folded(self.folders.name[*t as usize]).starts_with(&path)).collect()
    }

    pub fn rule_of(&self, file: usize) -> Option<&str> {
        self.rule.get(file).checked_sub(1).and_then(|r| self.rules.get(r as usize)).map(|r| r.0.as_str())
    }

    pub fn bytes(&self) -> usize {
        let f = &self.folders;
        self.names.bytes() + (f.parent.len() * 3 + f.first.len() + self.name.len()) * 4 + self.size.bytes() + self.rule.bytes()
    }
}

/// Writes an index once more, encrypted or not. `None`: there is none, or it is in that state already.
pub fn reseal(folder: &Path, key: &Key, encrypted: bool) -> Result<Option<usize>> {
    let Some(about) = Manifest::read(folder).filter(|a| a.encrypted != encrypted) else { return Ok(None) };
    let mut next = Manifest { generation: about.generation + 1, encrypted, tables: BTreeMap::new(), ..about.clone() };
    for name in about.tables.keys() {
        let file = format!("tables/{name}-{}.parquet", next.generation);
        copy(&about.open(folder, name, Some(key))?, &folder.join(&file), encrypted.then_some(key))?;
        next.tables.insert(name.clone(), file);
    }
    next.write(folder)?;
    Ok(Some(next.tables.len()))
}

/// Removes the tables the current index doesn't name.
pub fn tidy(folder: &Path) {
    let Some(about) = Manifest::read(folder) else { return };
    let named: Vec<_> = about.tables.values().map(|f| folder.join(f)).collect();
    let found = std::fs::read_dir(folder.join("tables")).into_iter().flatten().flatten().map(|e| e.path());
    for old in found.filter(|p| p.extension().is_some_and(|e| e == "parquet") && !named.contains(p)) {
        let _ = std::fs::remove_file(old);
    }
}
