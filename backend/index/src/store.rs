//! The index on disk: a folder of tables and a manifest that names them. Files are never changed after
//! they are written; a new index is a new set of files and a new manifest, swapped in as one step.
//!
//! The tables hold the facts (what kopia said), the ids, and three that follow from the facts and are
//! kept because loading them needs a third of the memory of working them out again.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use arrow_array::types::{Int64Type, UInt8Type, UInt32Type, UInt64Type};
use arrow_array::{Array, ArrayRef};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::column::{Column, NONE, Sizes, counts, starts};
use crate::error::{Error, Result};
use crate::model::{Contents, Facts, Folders, Ids, NO_TIME, Oddity, Paths, Place, Rows, Several, Snapshots, Splits, Summary};
use crate::table::{Key, Table, column_i64, column_ids, column_text, column_u8, column_u16, column_u32, column_u64, copy, write};
use crate::text::Names;
use crate::versions;

pub const FORMAT: u32 = 2;
pub(crate) const MANIFEST: &str = "manifest.json";
const SECOND: i64 = 1_000_000_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Manifest {
    pub format: u32,
    pub generation: u64,
    pub encrypted: bool,
    /// Table names and the files each is made of, in order.
    pub tables: BTreeMap<String, Vec<String>>,
    /// Paths from this number on begin with "/".
    pub first_posix: u32,
    /// Split objects from this place in the list on are folders.
    pub first_split_folder: u32,
    /// The letters ids begin with, by code.
    pub letters: Vec<String>,
    pub id_width: usize,
    /// Nanoseconds per step in the "rest" columns: the largest unit that fits every time exactly.
    pub time_unit: u32,
    /// What the index was made from: another program's index, or a run of our own.
    #[serde(default)]
    pub made_from: serde_json::Value,
}

/// An index folder.
pub struct Store {
    pub folder: PathBuf,
    pub manifest: Manifest,
    key: Option<Key>,
    opened: Mutex<HashMap<String, Arc<Table>>>,
}

impl Store {
    pub fn open(folder: &Path, key: Option<Key>) -> Result<Store> {
        let path = folder.join(MANIFEST);
        let text = match std::fs::read(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::NoIndex),
            Err(e) => return Err(Error::file(&path, e)),
        };
        let manifest: Manifest = serde_json::from_slice(&text)?;
        if manifest.format != FORMAT {
            return Err(Error::Format { found: manifest.format, expected: FORMAT });
        }
        if manifest.encrypted && key.is_none() {
            return Err(Error::Locked);
        }
        Ok(Store { folder: folder.to_path_buf(), manifest, key, opened: Mutex::default() })
    }

    pub fn table(&self, name: &str) -> Result<Arc<Table>> {
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = opened.get(name) {
            return Ok(t.clone());
        }
        let table = Arc::new(self.open_table(name)?);
        opened.insert(name.to_owned(), table.clone());
        Ok(table)
    }

    fn open_table(&self, name: &str) -> Result<Table> {
        let files = self.manifest.tables.get(name).ok_or_else(|| Error::Damaged(format!("the manifest names no table {name}")))?;
        let [file] = files.as_slice() else {
            return Err(Error::Damaged(format!("table {name} has {} parts", files.len())));
        };
        Table::open(&self.folder.join(file), self.key.as_ref())
    }

    pub fn u32s(&self, table: &str, column: &str) -> Result<Vec<u32>> {
        self.table(table)?.numbers::<UInt32Type>(column, 0)
    }

    pub fn u64s(&self, table: &str, column: &str) -> Result<Vec<u64>> {
        self.table(table)?.numbers::<UInt64Type>(column, 0)
    }

    pub fn column(&self, table: &str, column: &str) -> Result<Column> {
        Ok(Column::new(self.u32s(table, column)?))
    }

    fn starts(&self, table: &str, column: &str) -> Result<Vec<u32>> {
        Ok(starts(self.u32s(table, column)?.into_iter()))
    }

    pub fn names(&self) -> Result<Names> {
        self.table("names")?.names("name")
    }

    pub fn sources(&self) -> Result<Vec<String>> {
        self.table("sources")?.texts("source")
    }

    pub fn snapshots(&self) -> Result<Snapshots> {
        let t = self.table("snapshots")?;
        Ok(Snapshots { first: self.starts("sources", "snapshots")?, id: t.texts("id")?, start: t.numbers::<Int64Type>("start", 0)?, root: t.numbers::<UInt32Type>("root", NONE)? })
    }

    pub fn paths(&self) -> Result<Paths> {
        Ok(Paths { parent: self.u32s("paths", "parent")?, name: self.u32s("paths", "name")?, end: self.u32s("paths", "end")?, first_posix: self.manifest.first_posix })
    }

    pub fn rows(&self) -> Result<Rows> {
        let count = self.table("rows")?.rows();
        let (several, contents) = (self.u32s("several", "row")?, self.u32s("several", "object")?);
        if !several.is_sorted() || several.last().is_some_and(|r| *r as usize >= count) {
            return Err(Error::Damaged("versions belong to files that aren't there".into()));
        }
        Ok(Rows {
            first_of: self.starts("paths", "files")?,
            name: self.u32s("rows", "name")?,
            source: self.column("rows", "source")?,
            object: self.u32s("rows", "object")?,
            latest: self.table("rows")?.numbers::<UInt8Type>("latest", 0)?,
            first_seen: self.column("rows", "first_seen")?,
            last_seen: self.column("rows", "last_seen")?,
            versions: self.column("rows", "versions")?,
            several: Several::new(count, several, contents, vec![]),
            there: vec![],
            dates: self.table("dates")?.numbers::<Int64Type>("date", 0)?,
        })
    }

    pub fn contents(&self) -> Result<Contents> {
        let both = |column: &str| -> Result<Vec<u32>> {
            let mut all = self.u32s("objects", column)?;
            all.extend(self.u32s("pieces", column)?);
            Ok(all)
        };
        Ok(Contents {
            size: Sizes::new(self.u64s("objects", "size")?),
            packed: both("packed")?,
            sources: Column::new(both("sources")?),
            pairs: Column::new(both("pairs")?),
            splits: self.splits()?,
        })
    }

    pub fn splits(&self) -> Result<Splits> {
        Ok(Splits {
            object: self.u32s("splits", "object")?,
            first_folder: self.manifest.first_split_folder,
            first: self.starts("splits", "pieces")?,
            piece: self.u32s("split_pieces", "content")?,
        })
    }

    pub fn unread(&self) -> Result<Vec<(u32, String)>> {
        let t = self.table("unread")?;
        Ok(t.numbers::<UInt32Type>("entry", 0)?.into_iter().zip(t.texts("id")?).collect())
    }

    /// Folder objects a snapshot could only save in part: "incomplete" and "errors" as kopia wrote them.
    pub fn troubles(&self) -> Result<Vec<(u32, String, String)>> {
        let t = self.table("folder_troubles")?;
        Ok(t.numbers::<UInt32Type>("folder", 0)?.into_iter().zip(t.texts("incomplete")?).zip(t.texts("errors")?).map(|((f, i), e)| (f, i, e)).collect())
    }

    pub fn places(&self) -> Result<Vec<Place>> {
        let t = self.table("places")?;
        let (path, source) = (t.numbers::<UInt32Type>("path", 0)?, t.numbers::<UInt32Type>("source", 0)?);
        let (newest, oldest) = (t.numbers::<UInt32Type>("newest", 0)?, t.numbers::<UInt32Type>("oldest", 0)?);
        let folder = t.numbers::<UInt32Type>("folder", 0)?;
        Ok((0..path.len()).map(|i| Place { path: path[i], source: source[i], newest: newest[i], oldest: oldest[i], folder: folder[i] }).collect())
    }

    /// The folder objects' lists without the times, which only the panels need.
    pub fn folders(&self) -> Result<Folders> {
        Ok(Folders {
            subs: self.starts("folders", "subs")?,
            files: self.starts("folders", "files")?,
            sub_name: self.u32s("subfolders", "name")?,
            sub_folder: self.table("subfolders")?.numbers::<UInt32Type>("folder", NONE)?,
            sub_mode: vec![],
            sub_time: vec![],
            file_name: self.u32s("files", "name")?,
            file_object: self.u32s("files", "object")?,
            file_kind: self.table("files")?.numbers::<UInt8Type>("kind", 0)?,
            file_time: vec![],
        })
    }

    pub fn sub_starts(&self) -> Result<Vec<u32>> {
        self.starts("folders", "subs")
    }

    pub fn file_starts(&self) -> Result<Vec<u32>> {
        self.starts("folders", "files")
    }

    pub fn ids(&self, table: &str) -> Result<Ids> {
        let t = self.table(table)?;
        let width = self.manifest.id_width;
        let parts = t.scan(&["hash", "letters"], |b| {
            let hash = crate::table::fixed(b, "hash")?;
            let letters = crate::table::numbers::<UInt8Type>(b, "letters")?;
            if hash.value_length() as usize != width {
                return Err(Error::Damaged("ids of another length".into()));
            }
            Ok(((0..hash.len()).flat_map(|i| hash.value(i).iter().copied()).collect::<Vec<u8>>(), letters.values().to_vec()))
        })?;
        let mut ids = Ids { width, ..Default::default() };
        for (hash, letters) in parts {
            ids.hash.extend(hash);
            ids.letters.extend(letters);
        }
        Ok(ids)
    }
}

/// Everything that follows from the facts.
pub struct Ready {
    pub paths: Paths,
    pub places: Vec<Place>,
    pub rows: Rows,
}

fn clock(times: &[i64], unit: u32) -> (ArrayRef, ArrayRef) {
    // Seconds and the rest apart: many times are whole seconds, and the rest doesn't pack at all
    let seconds = times.iter().map(|&t| if t == NO_TIME { NO_TIME } else { t.div_euclid(SECOND) }).collect();
    let rest = times.iter().map(|&t| if t == NO_TIME { 0 } else { t.rem_euclid(SECOND) as u32 / unit }).collect();
    (column_i64(seconds), column_u32(rest))
}

/// Windows counts in steps of 100 ns, other systems in single ones.
fn common_unit(times: &[&[i64]]) -> u32 {
    fn divisor(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { divisor(b, a % b) }
    }
    let all = times.iter().flat_map(|t| t.iter()).filter(|t| **t != NO_TIME);
    all.fold(0, |unit, t| if unit == 1 { 1 } else { divisor(t.rem_euclid(SECOND) as u32, unit) }).max(1)
}

impl Manifest {
    /// The time an entry's two columns stand for, in nanoseconds since 1970.
    pub fn time(&self, seconds: i64, rest: u32) -> i64 {
        if seconds == NO_TIME { NO_TIME } else { seconds.saturating_mul(SECOND).saturating_add(rest as i64 * self.time_unit as i64) }
    }
}

/// Writes a whole index beside the current one and then points the manifest at it.
pub fn save(folder: &Path, facts: &Facts, ready: &Ready, key: Option<&Key>, made_from: serde_json::Value) -> Result<Manifest> {
    let generation = versions::next(folder);
    let pool = folder.join("tables");
    std::fs::create_dir_all(&pool).map_err(|e| Error::file(&pool, e))?;

    let objects = facts.contents.size.len();
    let (f, c, r) = (&facts.folders, &facts.contents, &ready.rows);
    let summary = |get: fn(&Summary) -> i64| column_i64(facts.summaries.iter().map(get).collect());
    let time_unit = common_unit(&[&f.sub_time, &f.file_time]);
    let (sub_seconds, sub_rest) = clock(&f.sub_time, time_unit);
    let (file_seconds, file_rest) = clock(&f.file_time, time_unit);
    let part = |v: &Column, from: usize, to: usize| column_u32((from..to).map(|i| v.get(i)).collect());
    let ids = |ids: &Ids| -> Result<Vec<(&'static str, ArrayRef)>> { Ok(vec![("hash", column_ids(ids.hash.clone(), ids.width)?), ("letters", column_u8(ids.letters.clone()))]) };

    let tables: Vec<(&str, Vec<(&str, ArrayRef)>)> = vec![
        ("names", vec![("name", column_text((0..facts.names.len()).map(|i| facts.names.get(i as u32))))]),
        ("sources", vec![("source", column_text(facts.sources.iter().map(String::as_str))), ("snapshots", column_u32(counts(&facts.snapshots.first)))]),
        (
            "snapshots",
            vec![
                ("id", column_text(facts.snapshots.id.iter().map(String::as_str))),
                ("start", column_i64(facts.snapshots.start.clone())),
                ("root", column_u32(facts.snapshots.root.clone())),
            ],
        ),
        (
            "folders",
            vec![
                ("subs", column_u32(counts(&f.subs))),
                ("files", column_u32(counts(&f.files))),
                ("size", summary(|s| s.size)),
                ("file_count", summary(|s| s.files)),
                ("symlinks", summary(|s| s.symlinks)),
                ("dirs", summary(|s| s.dirs)),
                ("newest", summary(|s| s.newest)),
                ("failed", summary(|s| s.failed)),
                ("ignored", summary(|s| s.ignored)),
                ("own_size", summary(|s| s.own_size)),
                ("packed", column_u32(facts.folder_packed.clone())),
                ("sources", column_u32(facts.folder_sources.clone())),
            ],
        ),
        (
            "folder_troubles",
            vec![
                ("folder", column_u32(facts.troubles.iter().map(|t| t.0).collect())),
                ("incomplete", column_text(facts.troubles.iter().map(|t| t.1.as_str()))),
                ("errors", column_text(facts.troubles.iter().map(|t| t.2.as_str()))),
            ],
        ),
        (
            "oddities",
            vec![
                ("is_folder", column_u8(facts.oddities.iter().map(|o| o.is_folder as u8).collect())),
                ("entry", column_u32(facts.oddities.iter().map(|o| o.entry).collect())),
                ("text", column_text(facts.oddities.iter().map(|o| o.text.as_str()))),
            ],
        ),
        ("unread", vec![("entry", column_u32(facts.unread.iter().map(|u| u.0).collect())), ("id", column_text(facts.unread.iter().map(|u| u.1.as_str())))]),
        (
            "subfolders",
            vec![
                ("name", column_u32(f.sub_name.clone())),
                ("folder", column_u32(f.sub_folder.clone())),
                ("mode", column_u8(f.sub_mode.clone())),
                ("seconds", sub_seconds),
                ("rest", sub_rest),
            ],
        ),
        (
            "files",
            vec![
                ("name", column_u32(f.file_name.clone())),
                ("object", column_u32(f.file_object.clone())),
                ("kind", column_u8(f.file_kind.clone())),
                ("seconds", file_seconds),
                ("rest", file_rest),
            ],
        ),
        (
            "objects",
            vec![
                ("size", column_u64(c.size.iter().collect())),
                ("packed", column_u32(c.packed[..objects].to_vec())),
                ("sources", part(&c.sources, 0, objects)),
                ("pairs", part(&c.pairs, 0, objects)),
            ],
        ),
        (
            "pieces",
            vec![("packed", column_u32(c.packed[objects..].to_vec())), ("sources", part(&c.sources, objects, c.packed.len())), ("pairs", part(&c.pairs, objects, c.packed.len()))],
        ),
        ("splits", vec![("object", column_u32(c.splits.object.clone())), ("pieces", column_u32(counts(&c.splits.first)))]),
        ("split_pieces", vec![("content", column_u32(c.splits.piece.clone()))]),
        ("object_ids", ids(&facts.object_ids)?),
        ("folder_ids", ids(&facts.folder_ids)?),
        ("piece_ids", ids(&facts.piece_ids)?),
        ("earlier", vec![("row", column_u32(facts.earlier.iter().map(|e| e.0).collect())), ("date", column_i64(facts.earlier.iter().map(|e| e.1).collect()))]),
        (
            "paths",
            vec![
                ("parent", column_u32(ready.paths.parent.clone())),
                ("name", column_u32(ready.paths.name.clone())),
                ("end", column_u32(ready.paths.end.clone())),
                ("files", column_u32(counts(&r.first_of))),
            ],
        ),
        (
            "places",
            vec![
                ("path", column_u32(ready.places.iter().map(|p| p.path).collect())),
                ("source", column_u16(ready.places.iter().map(|p| p.source as u16).collect())),
                ("newest", column_u32(ready.places.iter().map(|p| p.newest).collect())),
                ("oldest", column_u32(ready.places.iter().map(|p| p.oldest).collect())),
                ("folder", column_u32(ready.places.iter().map(|p| p.folder).collect())),
            ],
        ),
        (
            "rows",
            vec![
                ("name", column_u32(r.name.clone())),
                ("source", column_u32(r.source.iter().collect())),
                ("object", column_u32(r.object.clone())),
                ("latest", column_u8(r.latest.clone())),
                ("first_seen", column_u32(r.first_seen.iter().collect())),
                ("last_seen", column_u32(r.last_seen.iter().collect())),
                ("versions", column_u32(r.versions.iter().collect())),
                ("there", column_u32(r.there.clone())),
            ],
        ),
        ("several", vec![("row", column_u32(r.several.rows())), ("object", column_u32(r.several.object.clone())), ("there", column_u32(r.several.there.clone()))]),
        ("dates", vec![("date", column_i64(r.dates.clone()))]),
    ];
    let written: Vec<Result<(String, Vec<String>)>> = tables
        .into_par_iter()
        .with_max_len(1)
        .map(|(name, columns)| {
            let file = format!("{name}-{generation}.parquet");
            write(&pool.join(&file), columns, key)?;
            Ok((name.to_owned(), vec![format!("tables/{file}")]))
        })
        .collect();
    let manifest = Manifest {
        format: FORMAT,
        generation,
        encrypted: key.is_some(),
        tables: written.into_iter().collect::<Result<_>>()?,
        first_posix: ready.paths.first_posix,
        first_split_folder: c.splits.first_folder,
        letters: facts.letters.clone(),
        id_width: facts.object_ids.width.max(facts.folder_ids.width).max(1),
        time_unit,
        made_from,
    };
    publish(folder, &manifest)?;
    Ok(manifest)
}

fn publish(folder: &Path, manifest: &Manifest) -> Result<()> {
    versions::write(&folder.join(MANIFEST), &serde_json::to_vec_pretty(manifest)?)
}

/// What a copy of an index came to.
pub struct Resealed {
    pub generation: u64,
    pub files: usize,
    pub rows: usize,
    pub bytes: u64,
}

/// Writes the index and the versions kept of it once more, encrypted or not, and points each manifest at its copy
/// when all of it was read back and compared. `None`: they are in that state already. The key is needed either way.
pub fn reseal(folder: &Path, key: &Key, encrypted: bool, mut each: impl FnMut(&str)) -> Result<Option<Resealed>> {
    let mut out = Resealed { generation: 0, files: 0, rows: 0, bytes: 0 };
    let mut again = |store: &Store, generation: u64| -> Result<Manifest> {
        // Counted on from the highest, or a kept version's copy could take another file's place
        let number = versions::next(folder);
        let mut manifest = Manifest { generation, encrypted, tables: BTreeMap::new(), ..store.manifest.clone() };
        for name in store.manifest.tables.keys() {
            let (table, file) = (store.open_table(name)?, format!("tables/{name}-{number}.parquet"));
            out.bytes += copy(&table, &folder.join(&file), encrypted.then_some(key))?;
            out.files += 1;
            out.rows += table.rows();
            manifest.tables.insert(name.clone(), vec![file]);
            each(name);
        }
        out.generation = out.generation.max(generation);
        Ok(manifest)
    };
    for kept in versions::kept(folder).iter().filter(|k| k.manifest.encrypted != encrypted) {
        let store = Store { folder: folder.to_path_buf(), manifest: kept.manifest.clone(), key: Some(key.clone()), opened: Mutex::default() };
        // A version that can't be read is no way back, and it may hold names in the clear
        match again(&store, kept.manifest.generation) {
            Ok(manifest) => versions::replace(kept, &manifest)?,
            Err(e) => {
                tracing::warn!("version {} of the index couldn't be rewritten and is dropped: {e}", kept.manifest.generation);
                versions::remove(kept);
            }
        }
    }
    let store = Store::open(folder, Some(key.clone()))?;
    if store.manifest.encrypted != encrypted {
        let manifest = again(&store, versions::next(folder))?;
        publish(folder, &manifest)?;
    }
    Ok(Some(out).filter(|o| o.files > 0))
}

/// Removes the tables neither the current index nor a kept version needs. Only for when nobody reads an older one any
/// more. How many went.
pub fn tidy(folder: &Path) -> usize {
    let named = versions::named(folder);
    if named.is_empty() {
        return 0;
    }
    let found = std::fs::read_dir(folder.join("tables")).into_iter().flatten().flatten().map(|e| e.path());
    found.filter(|p| p.extension().is_some_and(|e| e == "parquet") && !named.contains(p)).filter(|p| std::fs::remove_file(p).is_ok()).count()
}

impl Oddity {
    pub fn load(store: &Store) -> Result<Vec<Oddity>> {
        let t = store.table("oddities")?;
        if t.rows() == 0 {
            return Ok(vec![]);
        }
        let is_folder = t.numbers::<UInt8Type>("is_folder", 0)?;
        let (entry, text) = (t.numbers::<UInt32Type>("entry", 0)?, t.texts("text")?);
        Ok(text.into_iter().enumerate().map(|(i, text)| Oddity { is_folder: is_folder[i] != 0, entry: entry[i], text }).collect())
    }
}
