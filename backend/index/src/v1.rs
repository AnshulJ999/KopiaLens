//! Reads the index a KopiaLens 1.x wrote, once, when its data folder is taken over. That keeps what kopia
//! can't give back: when a file was first backed up, if that snapshot has expired since.

use std::collections::HashMap;
use std::path::Path;

use ahash::{AHashMap, AHashSet};
use arrow_array::Array;
use arrow_array::types::{Int8Type, Int32Type, Int64Type, TimestampMicrosecondType, UInt64Type};
use rayon::prelude::*;

use crate::column::{Column, NONE, Sizes, starts};
use crate::error::{Error, Result};
use crate::model::{Contents, Facts, Folders, Ids, LINK, NO_TIME, ODD_MODE, Oddity, Paths, Rows, Snapshots, Splits, Summary, parse_id, places, rows};
use crate::source::{PathRules, Source};
use crate::table::{Key, Table, numbers, texts};
use crate::text::Names;
use crate::writing::Ready;

const FOLDER: i8 = 1;
const SYMLINK: i8 = 2;

/// One artifact of the old index, made of one or many files.
struct Old {
    tables: Vec<Table>,
}

impl Old {
    fn rows(&self) -> usize {
        self.tables.iter().map(Table::rows).sum()
    }

    fn numbers<T: arrow_array::types::ArrowPrimitiveType>(&self, column: &str, missing: T::Native) -> Result<Vec<T::Native>>
    where
        T::Native: Send + Sync,
    {
        let mut out = Vec::with_capacity(self.rows());
        for t in &self.tables {
            out.extend(t.numbers::<T>(column, missing)?);
        }
        Ok(out)
    }

    fn scan<T: Send>(&self, columns: &[&str], f: impl Fn(&arrow_array::RecordBatch) -> Result<T> + Sync) -> Result<Vec<T>> {
        let mut out = vec![];
        for t in &self.tables {
            out.extend(t.scan(columns, &f)?);
        }
        Ok(out)
    }

    fn pairs(&self, value: &str) -> Result<Vec<(i32, u64)>> {
        Ok(self.numbers::<Int32Type>("cid_id", -1)?.into_iter().zip(self.numbers::<UInt64Type>(value, 0)?).collect())
    }
}

/// The generation number of a 1.x index folder, without reading more of it.
pub fn generation(folder: &Path) -> Result<u64> {
    let man = manifest(folder)?;
    man["generation"].as_u64().ok_or_else(|| Error::Damaged("the old manifest has no generation".into()))
}

/// Whether nobody can read it without the key.
pub fn is_encrypted(folder: &Path) -> Result<bool> {
    Ok(manifest(folder)?["encrypted"] == true)
}

fn manifest(folder: &Path) -> Result<serde_json::Value> {
    let path = folder.join("manifest.json");
    match std::fs::read(&path) {
        Ok(text) => Ok(serde_json::from_slice(&text)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Error::NoIndex),
        Err(e) => Err(Error::file(&path, e)),
    }
}

/// Reads a 1.x index folder and works out everything the new index holds.
pub fn read(folder: &Path, key: Option<&Key>, rules: &HashMap<String, PathRules>) -> Result<(Facts, Ready)> {
    let man = manifest(folder)?;
    let open = |name: &str| -> Result<Old> {
        let files = man["artifacts"][name].as_array().ok_or_else(|| Error::Damaged(format!("the old index has no {name}")))?;
        let tables = files.iter().filter_map(|f| f.as_str()).map(|f| Table::open_duckdb(&folder.join(f), key)).collect::<Result<_>>()?;
        Ok(Old { tables })
    };
    let has = |name: &str| man["artifacts"][name].is_array();

    // --- ids: every object and content has a number, and a text kopia knows it by
    let cid = open("cid")?;
    let cid_no = cid.numbers::<Int32Type>("cid_id", -1)?;
    let cids = cid_no.iter().max().map_or(0, |m| *m as usize + 1);
    let mut letters: Vec<String> = vec![];
    let mut raw: Vec<Option<(u8, Vec<u8>)>> = vec![None; cids];
    let mut number = cid_no.iter();
    for part in cid.scan(&["content_id"], |b| {
        let t = texts(b, "content_id")?;
        (0..t.len()).map(|i| parse_id(t.value(i)).map(|(l, h)| (l.to_owned(), h)).ok_or_else(|| Error::Damaged("an id kopia wouldn't write".into()))).collect::<Result<Vec<_>>>()
    })? {
        for (l, hash) in part {
            let code = letters.iter().position(|x| *x == l).unwrap_or_else(|| {
                letters.push(l);
                letters.len() - 1
            });
            if let Some(slot) = number.next().and_then(|n| raw.get_mut(*n as usize)) {
                *slot = Some((code as u8, hash));
            }
        }
    }
    let width = raw.iter().flatten().map(|r| r.1.len()).next().unwrap_or(16);

    // --- folder objects
    let tdir = open("tdir")?;
    let (dir_no, dir_cid) = (tdir.numbers::<Int32Type>("dir_id", -1)?, tdir.numbers::<Int32Type>("cid_id", -1)?);
    let dirs = dir_no.iter().max().map_or(0, |m| *m as usize + 1);
    let mut cid_of_dir = vec![NONE; dirs];
    let mut dir_of_cid = vec![NONE; cids];
    for (d, c) in dir_no.iter().zip(&dir_cid) {
        cid_of_dir[*d as usize] = *c as u32;
        dir_of_cid[*c as usize] = *d as u32;
    }

    // --- entries
    let tent = open("tent")?;
    let e_dir = tent.numbers::<Int32Type>("dir_id", -1)?;
    let e_type = tent.numbers::<Int8Type>("etype", -1)?;
    let e_mode = tent.numbers::<Int8Type>("mode", -1)?;
    let e_cid = tent.numbers::<Int32Type>("cid_id", -1)?;
    let e_size = tent.numbers::<Int64Type>("size", -1)?;
    let e_time = tent.numbers::<Int64Type>("mtime", NO_TIME)?;
    let e_text = tent.scan(&["name"], |b| texts(b, "name"))?;

    let mut keys: Vec<(i64, String)> = open("src")?
        .scan(&["src_id", "source"], |b| {
            let (n, t) = (numbers::<Int64Type>(b, "src_id")?, texts(b, "source")?);
            Ok((0..t.len()).map(|i| (n.value(i), t.value(i).to_owned())).collect::<Vec<_>>())
        })?
        .concat();
    keys.sort_by(|a, b| a.1.cmp(&b.1));
    let sources: Vec<Source> = keys.iter().map(|(_, k)| Source::new(k, rules)).collect();

    let hasher = ahash::RandomState::with_seeds(1, 2, 3, 4);
    let mut words: Vec<&str> = (0..64u64)
        .into_par_iter()
        .flat_map_iter(|shard| {
            let mut mine: AHashSet<&str> = AHashSet::new();
            for t in &e_text {
                mine.extend((0..t.len()).map(|i| t.value(i)).filter(|w| hasher.hash_one(w) >> 58 == shard));
            }
            mine
        })
        .collect();
    words.extend(sources.iter().flat_map(Source::root_parts));
    words.par_sort_unstable();
    words.dedup();
    let e_name: Vec<u32> = e_text.par_iter().flat_map_iter(|t| (0..t.len()).map(|i| words.binary_search(&t.value(i)).unwrap_or(0) as u32)).collect();
    let mut names = Names::default();
    words.iter().for_each(|w| names.push(w));
    names.shrink();
    drop(words);
    drop(e_text);

    // --- snapshots, each source's from the newest to the oldest, equal times by id
    let snapshots = snapshots(&open("isnaps")?, &keys, &raw, &letters, &dir_of_cid)?;

    // --- each folder's subfolders and files, in the order of their names
    let mut size = vec![0u32; dirs];
    e_dir.iter().for_each(|d| size[*d as usize] += 1);
    let first = starts(size.into_iter());
    let mut entry: Vec<u32> = (0..e_dir.len() as u32).collect();
    entry.par_sort_unstable_by_key(|&e| (e_dir[e as usize], e_type[e as usize] != FOLDER, e_name[e as usize]));
    let of = |dir: u32| {
        let all = &entry[first[dir as usize] as usize..first[dir as usize + 1] as usize];
        all.split_at(all.partition_point(|&e| e_type[e as usize] == FOLDER))
    };

    // --- where everything stands, with today's folder numbers
    let mut old = Folders { subs: Vec::with_capacity(dirs + 1), files: vec![0; dirs + 1], ..Default::default() };
    old.subs.push(0);
    for d in 0..dirs as u32 {
        for &e in of(d).0 {
            old.sub_name.push(e_name[e as usize]);
            old.sub_folder.push(dir_of_cid.get(e_cid[e as usize] as usize).copied().unwrap_or(NONE));
        }
        old.subs.push(old.sub_name.len() as u32);
    }
    let (paths, mut places) = places(&old, &snapshots, &sources, &names)?;
    drop(old);

    // --- folder objects numbered by the first place they stand at, file objects by the first folder they are in
    let mut new_dir = vec![NONE; dirs];
    let mut order: Vec<u32> = vec![];
    for p in &places {
        if new_dir[p.folder as usize] == NONE {
            new_dir[p.folder as usize] = order.len() as u32;
            order.push(p.folder);
        }
    }
    places.par_iter_mut().for_each(|p| p.folder = new_dir[p.folder as usize]);
    places.par_sort_unstable();
    let mut snapshots = snapshots;
    snapshots.root.iter_mut().filter(|r| **r != NONE).for_each(|r| *r = new_dir[*r as usize]);

    let mut f = Folders { subs: vec![0], files: vec![0], ..Default::default() };
    let mut object_of = vec![NONE; cids];
    let (mut object_cid, mut object_size): (Vec<u32>, Vec<u64>) = (vec![], vec![]);
    let mut new_entry = vec![NONE; e_dir.len()];
    let mode = |e: usize| if e_mode[e] < 0 { ODD_MODE } else { e_mode[e] as u8 };
    for &d in &order {
        let (subs, files) = of(d);
        for &e in subs {
            let e = e as usize;
            new_entry[e] = f.sub_name.len() as u32;
            f.sub_name.push(e_name[e]);
            f.sub_folder.push(dir_of_cid.get(e_cid[e] as usize).filter(|d| **d != NONE).map_or(NONE, |d| new_dir[*d as usize]));
            f.sub_mode.push(mode(e));
            f.sub_time.push(e_time[e]);
        }
        for &e in files {
            let e = e as usize;
            new_entry[e] = f.file_name.len() as u32;
            let slot = object_of.get_mut(e_cid[e] as usize).ok_or_else(|| Error::Damaged("an entry without an object".into()))?;
            if *slot == NONE {
                *slot = object_cid.len() as u32;
                object_cid.push(e_cid[e] as u32);
                object_size.push(e_size[e].max(0) as u64);
            }
            f.file_name.push(e_name[e]);
            f.file_object.push(*slot);
            f.file_kind.push(mode(e) | if e_type[e] == SYMLINK { LINK } else { 0 });
            f.file_time.push(e_time[e]);
        }
        f.subs.push(f.sub_name.len() as u32);
        f.files.push(f.file_name.len() as u32);
    }

    let (summaries, troubles) = summaries(&tent, &e_type, &e_cid, &dir_of_cid, &new_dir, order.len())?;
    let oddities = oddities(&tent, &e_type, &new_entry)?;

    // --- what is stored
    let is_split = |c: u32| raw[c as usize].as_ref().is_some_and(|(code, _)| letters[*code as usize].starts_with('I'));
    let split: Vec<u32> = object_cid.iter().enumerate().filter(|(_, c)| is_split(**c)).map(|(i, _)| i as u32).collect();
    let (contents, piece_cid) = contents(&open, has("crefo"), object_size, &split, &object_cid, &object_of, &dir_of_cid, &new_dir, cids)?;
    let folder_cid: Vec<u32> = order.iter().map(|d| cid_of_dir[*d as usize]).collect();
    let lookup = |table: &str, value: &str| -> Result<Vec<u32>> {
        let mut by = vec![0u32; cids];
        open(table)?.pairs(value)?.into_iter().for_each(|(c, v)| by[c as usize] = u32::try_from(v).unwrap_or(u32::MAX));
        Ok(folder_cid.iter().map(|c| by[*c as usize]).collect())
    };
    let ids = |numbers: &[u32]| -> Result<Ids> {
        let mut ids = Ids { width, hash: Vec::with_capacity(numbers.len() * width), letters: Vec::with_capacity(numbers.len()) };
        for n in numbers {
            let (code, hash) = raw[*n as usize].as_ref().ok_or_else(|| Error::Damaged("an object without an id".into()))?;
            if hash.len() != width {
                return Err(Error::Damaged("ids of different lengths".into()));
            }
            ids.hash.extend_from_slice(hash);
            ids.letters.push(*code);
        }
        Ok(ids)
    };
    let (folder_packed, folder_sources) = (lookup("csize", "packed")?, lookup("crefs", "refs")?);
    let (object_ids, folder_ids, piece_ids) = (ids(&object_cid)?, ids(&folder_cid)?, ids(&piece_cid)?);

    // --- files at paths, and the first dates only the old index knows
    let without = rows(&f, &snapshots, paths.parent.len(), &places);
    let earlier = earlier(&open("pathx")?, &open("dir")?, &keys, &sources, &names, &paths, &without)?;
    let rows = without.dated(&earlier);

    let facts = Facts {
        names,
        sources: sources.into_iter().map(|s| s.key).collect(),
        snapshots,
        folders: f,
        summaries,
        troubles,
        oddities,
        unread: vec![],
        contents,
        folder_packed,
        folder_sources,
        letters,
        object_ids,
        folder_ids,
        piece_ids,
        earlier,
    };
    Ok((facts, Ready { paths, places, rows }))
}

fn snapshots(isnaps: &Old, keys: &[(i64, String)], raw: &[Option<(u8, Vec<u8>)>], letters: &[String], dir_of_cid: &[u32]) -> Result<Snapshots> {
    let all: Vec<(String, i64, String, String)> = isnaps
        .scan(&["source", "start_time", "snapshot_id", "root_obj"], |b| {
            let (s, t, i, r) = (texts(b, "source")?, numbers::<TimestampMicrosecondType>(b, "start_time")?, texts(b, "snapshot_id")?, texts(b, "root_obj")?);
            Ok((0..s.len())
                .map(|k| (s.value(k).to_owned(), t.value(k), i.value(k).to_owned(), if r.is_null(k) { String::new() } else { r.value(k).to_owned() }))
                .collect::<Vec<_>>())
        })?
        .concat();
    let wanted: AHashMap<(&str, Vec<u8>), u32> = all.iter().filter_map(|x| parse_id(&x.3)).map(|id| (id, NONE)).collect();
    let mut root_of = wanted;
    for (c, r) in raw.iter().enumerate() {
        if dir_of_cid[c] == NONE {
            continue;
        }
        if let Some((code, hash)) = r
            && let Some(found) = root_of.get_mut(&(letters[*code as usize].as_str(), hash.clone()))
        {
            *found = dir_of_cid[c];
        }
    }
    let mut by: HashMap<&str, Vec<(i64, &str, u32)>> = HashMap::new();
    for (source, start, id, root) in &all {
        let folder = parse_id(root).and_then(|r| root_of.get(&r).copied()).unwrap_or(NONE);
        by.entry(source).or_default().push((-start, id, folder));
    }
    let mut out = Snapshots { first: vec![0], ..Default::default() };
    for (_, key) in keys {
        let mut mine = by.remove(key.as_str()).unwrap_or_default();
        mine.sort_unstable();
        for (start, id, folder) in mine {
            out.start.push(-start);
            out.id.push(id.to_owned());
            out.root.push(folder);
        }
        out.first.push(out.id.len() as u32);
    }
    Ok(out)
}

type Troubles = Vec<(u32, String, String)>;

/// A folder's summary stands in the entries that point at it, always the same.
fn summaries(tent: &Old, e_type: &[i8], e_cid: &[i32], dir_of_cid: &[u32], new_dir: &[u32], folders: usize) -> Result<(Vec<Summary>, Troubles)> {
    let folder_of = |e: usize| -> Option<usize> {
        let dir = (e_type[e] == FOLDER).then(|| dir_of_cid.get(e_cid[e] as usize).copied()).flatten().filter(|d| *d != NONE)?;
        Some(new_dir[dir as usize]).filter(|n| *n != NONE).map(|n| n as usize)
    };
    let mut out = vec![Summary::default(); folders];
    type Field = fn(&mut Summary) -> &mut i64;
    let fields: [(&str, i64, Field); 8] = [
        ("s_size", -1, |s| &mut s.size),
        ("s_files", -1, |s| &mut s.files),
        ("s_symlinks", -1, |s| &mut s.symlinks),
        ("s_dirs", -1, |s| &mut s.dirs),
        ("s_maxtime", NO_TIME, |s| &mut s.newest),
        ("s_numfailed", -1, |s| &mut s.failed),
        ("s_numignorederrors", -1, |s| &mut s.ignored),
        ("size", -1, |s| &mut s.own_size),
    ];
    for (column, missing, field) in fields {
        for (e, v) in tent.numbers::<Int64Type>(column, missing)?.into_iter().enumerate() {
            if let Some(n) = folder_of(e) {
                *field(&mut out[n]) = v;
            }
        }
    }
    let mut troubles: HashMap<usize, (String, String)> = HashMap::new();
    for column in ["s_incomplete", "s_errors"] {
        let mut at = 0;
        for t in tent.scan(&[column], |b| texts(b, column))? {
            for i in (0..t.len()).filter(|i| !t.is_null(*i)) {
                if let Some(n) = folder_of(at + i) {
                    let slot = troubles.entry(n).or_default();
                    *(if column == "s_incomplete" { &mut slot.0 } else { &mut slot.1 }) = t.value(i).to_owned();
                }
            }
            at += t.len();
        }
    }
    let mut troubles: Vec<(u32, String, String)> = troubles.into_iter().map(|(n, (a, b))| (n as u32, a, b)).collect();
    troubles.sort_unstable();
    Ok((out, troubles))
}

fn oddities(tent: &Old, e_type: &[i8], new_entry: &[u32]) -> Result<Vec<Oddity>> {
    let (mut out, mut at) = (vec![], 0);
    for t in tent.scan(&["extra"], |b| texts(b, "extra"))? {
        out.extend((0..t.len()).filter(|i| !t.is_null(*i) && new_entry[at + i] != NONE).map(|i| Oddity {
            is_folder: e_type[at + i] == FOLDER,
            entry: new_entry[at + i],
            text: t.value(i).to_owned(),
        }));
        at += t.len();
    }
    out.sort_by_key(|o| (o.is_folder, o.entry));
    Ok(out)
}

/// Sizes, uses, and the pieces of split objects. Returns today's number of each piece as well. `split` are
/// the file objects that have pieces: one whose pieces the old index doesn't know gets an empty list.
#[allow(clippy::too_many_arguments)]
fn contents(
    open: &dyn Fn(&str) -> Result<Old>,
    has_pairs: bool,
    size: Vec<u64>,
    split: &[u32],
    object_cid: &[u32],
    object_of: &[u32],
    dir_of_cid: &[u32],
    new_dir: &[u32],
    cids: usize,
) -> Result<(Contents, Vec<u32>)> {
    let tpart = open("tpart")?;
    let mut parts: Vec<(i32, i32, i32)> = tpart
        .scan(&["iobj_cid", "ord", "part_cid"], |b| {
            let (o, n, p) = (numbers::<Int32Type>(b, "iobj_cid")?, numbers::<Int32Type>(b, "ord")?, numbers::<Int32Type>(b, "part_cid")?);
            Ok((0..o.len()).map(|i| (o.value(i), n.value(i), p.value(i))).collect::<Vec<_>>())
        })?
        .concat();
    parts.par_sort_unstable();
    // Files first, then folders, each by their new number
    type Pieces<'a> = (bool, u32, &'a [(i32, i32, i32)]);
    let mut lists: Vec<Pieces> = parts
        .chunk_by(|a, b| a.0 == b.0)
        .filter_map(|list| {
            let cid = list[0].0 as usize;
            if object_of[cid] != NONE {
                return Some((false, object_of[cid], list));
            }
            let folder = Some(dir_of_cid[cid]).filter(|d| *d != NONE).map(|d| new_dir[d as usize]).filter(|n| *n != NONE)?;
            Some((true, folder, list))
        })
        .collect();
    let known: AHashSet<u32> = lists.iter().filter(|l| !l.0).map(|l| l.1).collect();
    lists.extend(split.iter().filter(|o| !known.contains(o)).map(|o| (false, *o, [].as_slice())));
    lists.sort_unstable_by_key(|l| (l.0, l.1));

    let mut number = vec![NONE; cids];
    object_cid.iter().enumerate().for_each(|(i, c)| number[*c as usize] = i as u32);
    let mut piece_cid: Vec<u32> = vec![];
    let mut splits = Splits { first_folder: lists.partition_point(|l| !l.0) as u32, first: vec![0], ..Default::default() };
    for (_, object, list) in &lists {
        splits.object.push(*object);
        for (_, _, piece) in *list {
            let n = &mut number[*piece as usize];
            if *n == NONE {
                *n = (object_cid.len() + piece_cid.len()) as u32;
                piece_cid.push(*piece as u32);
            }
            splits.piece.push(*n);
        }
        splits.first.push(splits.piece.len() as u32);
    }
    let all = object_cid.len() + piece_cid.len();
    let by_number = |table: &str, value: &str| -> Result<Vec<u32>> {
        let mut out = vec![0u32; all];
        for (c, v) in open(table)?.pairs(value)? {
            if let Some(slot) = number.get(c as usize).and_then(|n| out.get_mut(*n as usize)) {
                *slot = u32::try_from(v).map_err(|_| Error::Damaged(format!("{table} holds a number that is too large")))?;
            }
        }
        Ok(out)
    };
    let pairs = if has_pairs { by_number("crefo", "refs")? } else { vec![0; all] };
    let contents = Contents { size: Sizes::new(size), packed: by_number("csize", "packed")?, sources: Column::new(by_number("crefs", "refs")?), pairs: Column::new(pairs), splits };
    Ok((contents, piece_cid))
}

/// First dates that lie before every snapshot still there. The old rows are found by folder, name, and source.
fn earlier(pathx: &Old, dir: &Old, keys: &[(i64, String)], sources: &[Source], names: &Names, paths: &Paths, rows: &Rows) -> Result<Vec<(u32, i64)>> {
    let source_no: HashMap<i64, u32> = keys.iter().enumerate().map(|(i, (n, _))| (*n, i as u32)).collect();
    let mut at: AHashMap<(u32, u32), u32> = AHashMap::with_capacity(paths.parent.len());
    for p in 0..paths.parent.len() {
        let above = match paths.parent[p] {
            NONE if p as u32 >= paths.first_posix => NONE - 1,
            above => above,
        };
        at.insert((above, paths.name[p]), p as u32);
    }
    let dirs: Vec<Vec<(i32, i32, i64, u32)>> = dir.scan(&["dir_id", "parent_id", "src_id", "name"], |b| {
        let (d, p, s, n) = (numbers::<Int32Type>(b, "dir_id")?, numbers::<Int32Type>(b, "parent_id")?, numbers::<Int64Type>(b, "src_id")?, texts(b, "name")?);
        Ok((0..d.len()).map(|i| (d.value(i), if p.is_null(i) { -1 } else { p.value(i) }, s.value(i), names.find(n.value(i)).unwrap_or(NONE))).collect())
    })?;
    let mut above: AHashMap<i32, (i32, i64, u32)> = AHashMap::new();
    dirs.into_iter().flatten().for_each(|(d, p, s, n)| {
        above.insert(d, (p, s, n));
    });
    let mut path_of: AHashMap<i32, u32> = AHashMap::with_capacity(above.len());
    fn find(d: i32, above: &AHashMap<i32, (i32, i64, u32)>, path_of: &mut AHashMap<i32, u32>, step: &dyn Fn(Option<u32>, i64, u32) -> u32) -> u32 {
        if let Some(p) = path_of.get(&d) {
            return *p;
        }
        let Some((parent, source, name)) = above.get(&d).copied() else { return NONE };
        let up = (parent >= 0).then(|| find(parent, above, path_of, step));
        let p = if up == Some(NONE) { NONE } else { step(up, source, name) };
        path_of.insert(d, p);
        p
    }
    let step = |up: Option<u32>, source: i64, name: u32| {
        let top = source_no.get(&source).map_or(NONE, |s| if sources[*s as usize].separator == '/' { NONE - 1 } else { NONE });
        at.get(&(up.unwrap_or(top), name)).copied().unwrap_or(NONE)
    };
    for d in above.keys().copied().collect::<Vec<_>>() {
        find(d, &above, &mut path_of, &step);
    }
    let mut out: Vec<(u32, i64)> = pathx
        .scan(&["src_id", "dir_id", "name", "first_seen"], |b| {
            let (s, d) = (numbers::<Int64Type>(b, "src_id")?, numbers::<Int32Type>(b, "dir_id")?);
            let (n, t) = (texts(b, "name")?, numbers::<TimestampMicrosecondType>(b, "first_seen")?);
            Ok((0..s.len())
                .filter(|i| !t.is_null(*i))
                .filter_map(|i| {
                    let path = *path_of.get(&d.value(i)).filter(|p| **p != NONE)? as usize;
                    let (name, source) = (names.find(n.value(i))?, *source_no.get(&s.value(i))?);
                    let (from, to) = (rows.first_of[path] as usize, rows.first_of[path + 1] as usize);
                    let row = from + rows.name[from..to].partition_point(|x| *x < name);
                    let row = (row..to).take_while(|r| rows.name[*r] == name).find(|r| rows.source.get(*r) == source)?;
                    (t.value(i) < rows.dates[rows.first_seen.get(row) as usize]).then_some((row as u32, t.value(i)))
                })
                .collect::<Vec<_>>())
        })?
        .concat();
    out.sort_unstable();
    out.dedup_by_key(|e| e.0);
    Ok(out)
}
