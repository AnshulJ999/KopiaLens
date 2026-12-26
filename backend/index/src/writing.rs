//! Writes a new index beside the current one. An index of millions of files takes hundreds of megabytes, so its tables
//! can be written one after another, and what is written can go before the rest is made.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::model::{Contents, Facts, Ids, NO_TIME, Paths, Place, Rows, SUMMARY, Snapshots, Summary};
use crate::store::{FORMAT, Manifest, SECOND, publish};
use crate::table::{Key, Written, write};
use crate::text::Names;
use crate::versions;

/// Everything that follows from the facts.
pub struct Ready {
    pub paths: Paths,
    pub places: Vec<Place>,
    pub rows: Rows,
}

/// A table to write: its name, how many rows it has, and its columns.
pub type Planned<'a> = (&'static str, usize, Vec<Written<'a>>);

/// What the manifest says about the tables.
#[derive(Default)]
pub struct About {
    pub first_posix: u32,
    pub first_split_folder: u32,
    pub letters: Vec<String>,
    pub id_width: usize,
    pub time_unit: u32,
}

/// An index whose tables are being written. Nobody sees it before it is published, and without that its files go again.
pub struct Writing<'k> {
    folder: PathBuf,
    generation: u64,
    key: Option<&'k Key>,
    tables: BTreeMap<String, Vec<String>>,
}

impl<'k> Writing<'k> {
    pub fn begin(folder: &Path, key: Option<&'k Key>) -> Result<Self> {
        let pool = folder.join("tables");
        std::fs::create_dir_all(&pool).map_err(|e| Error::file(&pool, e))?;
        Ok(Writing { folder: folder.to_path_buf(), generation: versions::next(folder), key, tables: BTreeMap::new() })
    }

    /// Writes some tables side by side.
    pub fn add(&mut self, tables: Vec<Planned>) -> Result<()> {
        // Named before they are there, so that half a file goes too
        let file = |name: &str| format!("tables/{name}-{}.parquet", self.generation);
        let files: Vec<(String, Vec<String>)> = tables.iter().map(|(name, ..)| ((*name).to_owned(), vec![file(name)])).collect();
        self.tables.extend(files);
        tables.into_par_iter().with_max_len(1).try_for_each(|(name, rows, columns)| write(&self.folder.join(file(name)), rows, &columns, self.key).map(drop))
    }

    /// Puts the new index in the place of the current one, in one step.
    pub fn publish(mut self, about: About, made_from: serde_json::Value) -> Result<Manifest> {
        let manifest = Manifest {
            format: FORMAT,
            generation: self.generation,
            encrypted: self.key.is_some(),
            tables: self.tables.clone(),
            first_posix: about.first_posix,
            first_split_folder: about.first_split_folder,
            letters: about.letters,
            id_width: about.id_width,
            time_unit: about.time_unit,
            made_from,
        };
        publish(&self.folder, &manifest)?;
        self.tables.clear();
        Ok(manifest)
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        for file in self.tables.values().flatten() {
            let _ = std::fs::remove_file(self.folder.join(file));
        }
    }
}

/// Writes a whole index at once.
pub fn save(folder: &Path, facts: &Facts, ready: &Ready, key: Option<&Key>, made_from: serde_json::Value) -> Result<Manifest> {
    let time_unit = common_unit(&[&facts.folders.sub_time, &facts.folders.file_time]);
    let mut writing = Writing::begin(folder, key)?;
    let mut all = vec![of_names(&facts.names)];
    all.extend(of_snapshots(&facts.sources, &facts.snapshots));
    all.extend(of_folders(facts, time_unit));
    all.extend(of_contents(&facts.contents));
    let ids = [("object_ids", &facts.object_ids), ("folder_ids", &facts.folder_ids), ("piece_ids", &facts.piece_ids)];
    all.extend(ids.map(|(name, ids)| of_ids(name, ids, 0..ids.len())));
    all.extend(of_paths(ready, &facts.earlier));
    writing.add(all)?;
    let about = About {
        first_posix: ready.paths.first_posix,
        first_split_folder: facts.contents.splits.first_folder,
        letters: facts.letters.clone(),
        id_width: facts.object_ids.width.max(facts.folder_ids.width).max(1),
        time_unit,
    };
    writing.publish(about, made_from)
}

// ---- the tables

// Seconds and the rest stand apart: many times are whole seconds, and the rest doesn't pack at all
fn seconds(time: i64) -> i64 {
    if time == NO_TIME { NO_TIME } else { time.div_euclid(SECOND) }
}

fn rest(time: i64, unit: u32) -> u32 {
    if time == NO_TIME { 0 } else { time.rem_euclid(SECOND) as u32 / unit }
}

/// How many each one has, from where each begins.
fn count<'a>(name: &'static str, starts: &'a [u32]) -> Written<'a> {
    Written::u32s(name, |i| starts[i + 1] - starts[i])
}

fn summaries<'a>(of: impl Fn(usize) -> Summary + Copy + Send + Sync + 'a) -> impl Iterator<Item = Written<'a>> {
    SUMMARY.into_iter().map(move |(name, field)| Written::i64s(name, move |i| *field(&mut of(i))))
}

/// Windows counts in steps of 100 ns, other systems in single ones.
pub fn common_unit(times: &[&[i64]]) -> u32 {
    fn divisor(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { divisor(b, a % b) }
    }
    let all = times.iter().flat_map(|t| t.iter()).filter(|t| **t != NO_TIME);
    all.fold(0, |unit, t| if unit == 1 { 1 } else { divisor(t.rem_euclid(SECOND) as u32, unit) }).max(1)
}

pub fn of_names(names: &Names) -> Planned<'_> {
    ("names", names.len(), vec![Written::texts("name", |i| names.get(i as u32))])
}

/// `these`: which of the ids belong to the table.
pub fn of_ids<'a>(name: &'static str, ids: &'a Ids, these: Range<usize>) -> Planned<'a> {
    let (hash, letters) = (&ids.hash[these.start * ids.width..these.end * ids.width], &ids.letters[these]);
    (name, letters.len(), vec![Written::ids("hash", hash, ids.width), Written::u8s("letters", |i| letters[i])])
}

pub fn of_snapshots<'a>(sources: &'a [String], snapshots: &'a Snapshots) -> Vec<Planned<'a>> {
    vec![
        ("sources", sources.len(), vec![Written::texts("source", |i| &sources[i]), count("snapshots", &snapshots.first)]),
        (
            "snapshots",
            snapshots.id.len(),
            vec![Written::texts("id", |i| &snapshots.id[i]), Written::i64s("start", |i| snapshots.start[i]), Written::u32s("root", |i| snapshots.root[i])],
        ),
    ]
}

/// Folder objects with their lists, what kopia says about them, and what they take.
pub fn of_folders(facts: &Facts, time_unit: u32) -> Vec<Planned<'_>> {
    let f = &facts.folders;
    let mut folders = vec![count("subs", &f.subs), count("files", &f.files)];
    folders.extend(summaries(|i| facts.summaries[i]));
    folders.extend([Written::u32s("packed", |i| facts.folder_packed[i]), Written::u32s("sources", |i| facts.folder_sources[i])]);
    let mut unread = vec![Written::u32s("entry", |i| facts.unread[i].entry), Written::texts("id", |i| &facts.unread[i].id)];
    unread.extend(summaries(|i| facts.unread[i].summary));
    unread.extend([Written::texts("incomplete", |i| &facts.unread[i].cut_short), Written::texts("errors", |i| &facts.unread[i].errors)]);
    vec![
        ("folders", f.len(), folders),
        (
            "folder_troubles",
            facts.troubles.len(),
            vec![Written::u32s("folder", |i| facts.troubles[i].0), Written::texts("incomplete", |i| &facts.troubles[i].1), Written::texts("errors", |i| &facts.troubles[i].2)],
        ),
        (
            "oddities",
            facts.oddities.len(),
            vec![
                Written::u8s("is_folder", |i| facts.oddities[i].is_folder as u8),
                Written::u32s("entry", |i| facts.oddities[i].entry),
                Written::texts("text", |i| &facts.oddities[i].text),
            ],
        ),
        ("unread", facts.unread.len(), unread),
        (
            "subfolders",
            f.sub_name.len(),
            vec![
                Written::u32s("name", |i| f.sub_name[i]),
                Written::u32s("folder", |i| f.sub_folder[i]),
                Written::u8s("mode", |i| f.sub_mode[i]),
                Written::i64s("seconds", |i| seconds(f.sub_time[i])),
                Written::u32s("rest", move |i| rest(f.sub_time[i], time_unit)),
            ],
        ),
        (
            "files",
            f.file_name.len(),
            vec![
                Written::u32s("name", |i| f.file_name[i]),
                Written::u32s("object", |i| f.file_object[i]),
                Written::u8s("kind", |i| f.file_kind[i]),
                Written::i64s("seconds", |i| seconds(f.file_time[i])),
                Written::u32s("rest", move |i| rest(f.file_time[i], time_unit)),
            ],
        ),
    ]
}

/// What is stored, and what uses it.
pub fn of_contents(c: &Contents) -> Vec<Planned<'_>> {
    let objects = c.size.len();
    vec![
        (
            "objects",
            objects,
            vec![
                Written::u64s("size", |i| c.size.get(i)),
                Written::u32s("packed", |i| c.packed[i]),
                Written::u32s("sources", |i| c.sources.get(i)),
                Written::u32s("pairs", |i| c.pairs.get(i)),
            ],
        ),
        (
            "pieces",
            c.packed.len() - objects,
            vec![
                Written::u32s("packed", move |i| c.packed[objects + i]),
                Written::u32s("sources", move |i| c.sources.get(objects + i)),
                Written::u32s("pairs", move |i| c.pairs.get(objects + i)),
            ],
        ),
        ("splits", c.splits.object.len(), vec![Written::u32s("object", |i| c.splits.object[i]), count("pieces", &c.splits.first)]),
        ("split_pieces", c.splits.piece.len(), vec![Written::u32s("content", |i| c.splits.piece[i])]),
    ]
}

/// Folders and files as paths, with their dates.
pub fn of_paths<'a>(ready: &'a Ready, earlier: &'a [(u32, i64)]) -> Vec<Planned<'a>> {
    let (paths, places, r) = (&ready.paths, &ready.places, &ready.rows);
    let several = Arc::new(r.several.rows());
    vec![
        ("earlier", earlier.len(), vec![Written::u32s("row", |i| earlier[i].0), Written::i64s("date", |i| earlier[i].1)]),
        (
            "paths",
            paths.parent.len(),
            vec![Written::u32s("parent", |i| paths.parent[i]), Written::u32s("name", |i| paths.name[i]), Written::u32s("end", |i| paths.end[i]), count("files", &r.first_of)],
        ),
        (
            "places",
            places.len(),
            vec![
                Written::u32s("path", |i| places[i].path),
                Written::u16s("source", |i| places[i].source as u16),
                Written::u32s("newest", |i| places[i].newest),
                Written::u32s("oldest", |i| places[i].oldest),
                Written::u32s("folder", |i| places[i].folder),
            ],
        ),
        (
            "rows",
            r.name.len(),
            vec![
                Written::u32s("name", |i| r.name[i]),
                Written::u32s("source", |i| r.source.get(i)),
                Written::u32s("object", |i| r.object[i]),
                Written::u8s("latest", |i| r.latest[i]),
                Written::u32s("first_seen", |i| r.first_seen.get(i)),
                Written::u32s("last_seen", |i| r.last_seen.get(i)),
                Written::u32s("versions", |i| r.versions.get(i)),
                Written::u32s("there", |i| r.there[i]),
            ],
        ),
        (
            "several",
            several.len(),
            vec![Written::u32s("row", move |i| several[i]), Written::u32s("object", |i| r.several.object[i]), Written::u32s("there", |i| r.several.there[i])],
        ),
        ("dates", r.dates.len(), vec![Written::i64s("date", |i| r.dates[i])]),
    ]
}
