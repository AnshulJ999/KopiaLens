//! The index on disk: a folder of tables and a manifest that names them. Files are never changed after
//! they are written; a new index is a new set of files and a new manifest, swapped in as one step.
//!
//! The tables hold the facts (what kopia said), the ids, and three that follow from the facts and are
//! kept because loading them needs a third of the memory of working them out again.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use arrow_array::types::{Int64Type, UInt8Type, UInt32Type, UInt64Type};
use serde::{Deserialize, Serialize};

use crate::column::{Column, NONE, Sizes, starts};
use crate::error::{Error, Result};
use crate::model::{Contents, Ids, NO_TIME, Oddity, Paths, Place, Rows, SUMMARY, Several, Snapshots, Splits, Summary, Unread};
use crate::table::copy_moved;
use crate::table::{Key, Table, copy};
use crate::text::Names;
use crate::versions;

pub const FORMAT: u32 = 3;
pub(crate) const MANIFEST: &str = "manifest.json";
pub(crate) const SECOND: i64 = 1_000_000_000;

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
            first_of: self.row_starts()?,
            name: self.u32s("rows", "name")?,
            source: self.column("rows", "source")?,
            object: self.u32s("rows", "object")?,
            latest: self.table("rows")?.numbers::<UInt8Type>("latest", 0)?,
            first_seen: self.column("rows", "first_seen")?,
            last_seen: self.column("rows", "last_seen")?,
            versions: self.column("rows", "versions")?,
            several: Several::new(count, several, contents, vec![]),
            there: vec![],
            dates: self.dates()?,
        })
    }

    /// Where each path's files begin among the rows.
    pub fn row_starts(&self) -> Result<Vec<u32>> {
        self.starts("paths", "files")
    }

    pub fn dates(&self) -> Result<Vec<i64>> {
        self.table("dates")?.numbers::<Int64Type>("date", 0)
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

    pub fn unread(&self) -> Result<Vec<Unread>> {
        let t = self.table("unread")?;
        let (entries, troubles) = (t.numbers::<UInt32Type>("entry", 0)?.into_iter().zip(t.texts("id")?), t.texts("incomplete")?.into_iter().zip(t.texts("errors")?));
        let mut out: Vec<Unread> = entries.zip(troubles).map(|((entry, id), (cut_short, errors))| Unread { entry, id, cut_short, errors, summary: Summary::default() }).collect();
        for (column, field) in SUMMARY {
            for (u, value) in out.iter_mut().zip(t.numbers::<Int64Type>(column, -1)?) {
                *field(&mut u.summary) = value;
            }
        }
        Ok(out)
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

    pub fn sub_starts(&self) -> Result<Vec<u32>> {
        self.starts("folders", "subs")
    }

    pub fn file_starts(&self) -> Result<Vec<u32>> {
        self.starts("folders", "files")
    }

    pub fn ids(&self, table: &str) -> Result<Ids> {
        let mut ids = Ids::with_room(self.manifest.id_width, self.table(table)?.rows());
        self.each_id(table, |n, id| ids.put(n as u32, id))?;
        Ok(ids)
    }

    /// Calls `each` with the number, the letters, and the hash of every id of a table.
    pub fn each_id(&self, table: &str, mut each: impl FnMut(usize, (u8, &[u8]))) -> Result<()> {
        self.table(table)?.each_block(&["hash", "letters"], |first, block| {
            let (hash, letters) = (crate::table::fixed(block, "hash")?, crate::table::numbers::<UInt8Type>(block, "letters")?);
            if hash.value_length() as usize != self.manifest.id_width {
                return Err(Error::Damaged("ids of another length".into()));
            }
            letters.values().iter().enumerate().for_each(|(i, l)| each(first + i, (*l, hash.value(i))));
            Ok(())
        })
    }
}

impl Manifest {
    /// The time an entry's two columns stand for, in nanoseconds since 1970.
    pub fn time(&self, seconds: i64, rest: u32) -> i64 {
        if seconds == NO_TIME { NO_TIME } else { seconds.saturating_mul(SECOND).saturating_add(rest as i64 * self.time_unit as i64) }
    }
}

pub(crate) fn publish(folder: &Path, manifest: &Manifest) -> Result<()> {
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

/// Moves all times of an index that isn't encrypted by some seconds, for sample data: that is made once and still has to
/// look recent. The index is written anew, encrypted where a key is given.
pub fn redate(folder: &Path, by: i64, key: Option<&Key>) -> Result<()> {
    let micros = by.saturating_mul(1_000_000);
    let moved = |table: &str| match table {
        "snapshots" => vec![("start", micros)],
        "dates" | "earlier" => vec![("date", micros)],
        "subfolders" | "files" => vec![("seconds", by)],
        "folders" | "unread" => vec![("newest", by.saturating_mul(SECOND))],
        _ => vec![],
    };
    let (store, number) = (Store::open(folder, None)?, versions::next(folder));
    let mut manifest = Manifest { generation: number, encrypted: key.is_some(), tables: BTreeMap::new(), ..store.manifest.clone() };
    for name in store.manifest.tables.keys() {
        let file = format!("tables/{name}-{number}.parquet");
        copy_moved(&store.open_table(name)?, &folder.join(&file), key, &moved(name), NO_TIME)?;
        manifest.tables.insert(name.clone(), vec![file]);
    }
    publish(folder, &manifest)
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
