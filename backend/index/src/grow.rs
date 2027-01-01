//! Makes the next index from the current one and from what a run read from kopia. Folder objects never change, so
//! everything the current index knows is taken over; what no snapshot reaches any more is left behind.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use ahash::AHashMap;
use arrow_array::types::{Int64Type, UInt8Type, UInt32Type};
use rayon::prelude::*;

use crate::column::{Column, NONE, Sizes};
use crate::error::{Error, Result};
use crate::gather::{Gathered, Numbered};
use crate::model::{Contents, Facts, Folders, Ids, LINK, NO_TIME, Oddity, Paths, Rows, SUMMARY, Snapshots, Splits, Summary, Unread, places, rows};
use crate::source::{PathRules, Source};
use crate::store::{Manifest, Store};
use crate::table::numbers;
use crate::text::Names;
use crate::writing::{About, Ready, Writing, common_unit, of_contents, of_folders, of_ids, of_names, of_paths, of_snapshots};

/// The current index as a run needs it: which objects are known. Everything else is read when its turn comes.
pub struct Base {
    pub store: Store,
    folders: Numbered,
    /// File objects, and after them the pieces of split objects.
    contents: Numbered,
    /// Subfolder entries whose folder object no run has read yet.
    pub unread: Vec<Unread>,
}

impl Base {
    pub fn open(store: Store) -> Result<Base> {
        let (folders, contents) = rayon::join(
            || store.ids("folder_ids").map(Numbered::new),
            || -> Result<Numbered> {
                let (mut all, pieces) = (store.ids("object_ids")?, store.ids("piece_ids")?);
                all.hash.extend(pieces.hash);
                all.letters.extend(pieces.letters);
                Ok(Numbered::new(all))
            },
        );
        let unread = store.unread()?;
        Ok(Base { folders: folders?, contents: contents?, unread, store })
    }

    /// Bytes per id, or 0 when the index holds none: one made before the first backup doesn't know it yet.
    pub fn width(&self) -> usize {
        if self.folders.is_empty() && self.contents.is_empty() { 0 } else { self.store.manifest.id_width }
    }

    /// Whether the index holds a folder object of the run.
    pub fn has_folder(&self, g: &Gathered, folder: u32) -> bool {
        let (letters, hash) = g.folders.ids.parts(folder as usize);
        self.folders.find(letters, hash).is_some()
    }

    pub fn has_content(&self, g: &Gathered, content: u32) -> bool {
        let (letters, hash) = g.contents.ids.parts(content as usize);
        self.contents.find(letters, hash).is_some()
    }

    /// Contents and folder objects whose stored size no run has found yet, by their numbers in `g`, which has to speak
    /// of the same letters.
    pub fn without_size(&self, g: &mut Gathered) -> Result<(Vec<u32>, Vec<u32>)> {
        let letters = &self.store.manifest.letters;
        let of = |ids: &Ids, packed: Vec<u32>, into: &mut Numbered| -> Vec<u32> {
            let is_whole = |i: &usize| !letters.get(ids.letters[*i] as usize).is_some_and(|l| l.starts_with(['I', '?']));
            let without = (0..packed.len()).filter(|i| packed[*i] == 0).filter(is_whole);
            without.map(|i| ids.parts(i)).map(|(letters, hash)| into.number(letters, hash)).collect()
        };
        let contents = [self.store.u32s("objects", "packed")?, self.store.u32s("pieces", "packed")?].concat();
        Ok((of(&self.contents.ids, contents, &mut g.contents), of(&self.folders.ids, self.store.u32s("folders", "packed")?, &mut g.folders)))
    }

    /// Split objects whose pieces kopia couldn't list before. `true`: a folder's.
    pub fn without_pieces(&self) -> Result<Vec<(bool, String)>> {
        let (splits, letters) = (self.store.splits()?, &self.store.manifest.letters);
        let none = (0..splits.object.len()).filter(|i| splits.pieces(*i).is_empty());
        Ok(none
            .map(|i| {
                let is_folder = i >= splits.first_folder as usize;
                (is_folder, if is_folder { &self.folders } else { &self.contents }.ids.text(splits.object[i] as usize, letters))
            })
            .collect())
    }
}

/// A snapshot as kopia lists it.
#[derive(Clone, Debug)]
pub struct Taken {
    pub source: String,
    pub id: String,
    /// Microseconds since 1970, UTC.
    pub start: i64,
    /// Its folder object, by its number in [`Gathered`].
    pub root: Option<u32>,
}

/// Stored sizes for the contents and folder objects of a run, by their numbers in [`Gathered`]; [`NONE`] where there is
/// none.
pub struct Stored {
    pub of_content: Vec<u32>,
    pub of_folder: Vec<u32>,
}

/// A view of both sides' lists with one numbering: the base's folder objects first, then those that were read.
struct Both<'a> {
    base: &'a Folders,
    g: &'a Gathered,
    known: usize,
    /// The common number of each folder object of the run.
    folder: Vec<u32>,
}

impl Both<'_> {
    fn len(&self) -> usize {
        self.known + self.g.read.len()
    }

    /// The subfolder objects of one, by common numbers.
    fn subs(&self, folder: u32) -> impl Iterator<Item = u32> + '_ {
        let f = folder as usize;
        let (base, new) = if f < self.known {
            (&self.base.sub_folder[self.base.subs_of(folder)], &[][..])
        } else {
            let n = f - self.known;
            (&[][..], &self.g.sub_folder[self.g.subs[n] as usize..self.g.subs[n + 1] as usize])
        };
        base.iter().copied().chain(new.iter().map(|s| self.folder[*s as usize])).filter(|s| *s != NONE)
    }
}

/// How the index came out.
#[derive(Default, Debug, Clone)]
pub struct Grown {
    pub folders: usize,
    pub entries: usize,
    pub pieces: usize,
    /// Folder objects that nothing reaches any more.
    pub dropped: usize,
    pub rows: usize,
    pub earlier: usize,
}

/// An index that is whole on disk and only has to take the place of the current one.
pub struct Assembled<'k> {
    writing: Writing<'k>,
    about: About,
    pub grown: Grown,
}

impl Assembled<'_> {
    pub fn publish(self, made_from: serde_json::Value) -> Result<Manifest> {
        self.writing.publish(self.about, made_from)
    }
}

/// Puts everything together and writes it. `sizes`: of what is new. `before`: the index first dates are taken from,
/// when that isn't the base.
///
/// The current index and the new one are both large, so the order of the steps follows from what they need: a part goes
/// as soon as nothing asks for it any more, and a table is written as soon as it is whole.
pub fn assemble<'k>(
    base: Option<Base>,
    before: Option<Store>,
    mut g: Gathered,
    mut listing: Vec<Taken>,
    sizes: Stored,
    rules: &HashMap<String, PathRules>,
    mut to: Writing<'k>,
) -> Result<Assembled<'k>> {
    // Each source's snapshots from the newest to the oldest, equal times by id
    listing.sort_unstable_by(|a, b| (&a.source, std::cmp::Reverse(a.start), &a.id).cmp(&(&b.source, std::cmp::Reverse(b.start), &b.id)));
    let mut keys: Vec<String> = listing.iter().map(|t| t.source.clone()).collect();
    keys.dedup();
    let sources: Vec<Source> = keys.iter().map(|k| Source::new(k, rules)).collect();
    let root_parts: Vec<u32> = sources.iter().flat_map(Source::root_parts).map(|p| g.names.number(p)).collect();

    // ---- one numbering for both sides
    let (known, known_contents) = base.as_ref().map_or((0, 0), |b| (b.folders.len(), b.contents.len()));
    let mut place_in_read = vec![NONE; g.folders.len()];
    g.read.iter().enumerate().for_each(|(i, f)| place_in_read[*f as usize] = i as u32);
    let folder: Vec<u32> = (0..g.folders.len())
        .into_par_iter()
        .map(|n| {
            let (letters, hash) = g.folders.ids.parts(n);
            let there = base.as_ref().and_then(|b| b.folders.find(letters, hash));
            there.unwrap_or(if place_in_read[n] == NONE { NONE } else { known as u32 + place_in_read[n] })
        })
        .collect();
    let mut new_contents: Vec<u32> = vec![];
    let content: Vec<u32> = (0..g.contents.len())
        .map(|n| {
            let (letters, hash) = g.contents.ids.parts(n);
            base.as_ref().and_then(|b| b.contents.find(letters, hash)).unwrap_or_else(|| {
                new_contents.push(n as u32);
                (known_contents + new_contents.len() - 1) as u32
            })
        })
        .collect();
    // From here on an id is only a number. Of the current index's ids the letters stay, and the rest is read again when
    // the new ones are written.
    let (store, known_ids, was_unread) = match base {
        Some(b) => (Some(b.store), [b.folders.ids, b.contents.ids], b.unread),
        None => (None, Default::default(), vec![]),
    };
    let [folder_letters, content_letters] = known_ids.map(|ids| ids.letters);

    let mut old = match &store {
        Some(s) => Folders {
            subs: s.sub_starts()?,
            files: s.file_starts()?,
            sub_name: s.u32s("subfolders", "name")?,
            sub_folder: s.table("subfolders")?.numbers::<UInt32Type>("folder", NONE)?,
            file_name: s.u32s("files", "name")?,
            ..Default::default()
        },
        None => Folders { subs: vec![0], files: vec![0], ..Default::default() },
    };
    // Folder objects that weren't read before and are there now
    let (mut still_unread, mut read_since): (Vec<&Unread>, Vec<(u32, &Unread)>) = (vec![], vec![]);
    for u in &was_unread {
        let now = crate::model::parse_id(&u.id).and_then(|(letters, hash)| {
            let code = g.letters.0.iter().position(|l| l == letters)? as u8;
            Some(folder[g.folders.find(code, &hash)? as usize]).filter(|f| *f != NONE)
        });
        match (now, old.sub_folder.get_mut(u.entry as usize)) {
            (Some(now), Some(slot)) => {
                *slot = now;
                read_since.push((now, u));
            }
            _ => still_unread.push(u),
        }
    }
    let (run_folders, run_contents) = (std::mem::take(&mut g.folders).ids, std::mem::take(&mut g.contents).ids);
    let both = Both { base: &old, g: &g, known, folder };

    // ---- what the snapshots reach
    let mut snapshots = Snapshots { first: vec![0], ..Default::default() };
    for of in listing.chunk_by(|a, b| a.source == b.source) {
        for t in of {
            snapshots.id.push(t.id.clone());
            snapshots.start.push(t.start);
            snapshots.root.push(t.root.map_or(NONE, |r| both.folder[r as usize]));
        }
        snapshots.first.push(snapshots.id.len() as u32);
    }
    let count_of_folders = both.len();
    let mut is_reached = vec![false; count_of_folders];
    let mut open: Vec<u32> = snapshots.root.iter().copied().filter(|r| *r != NONE).collect();
    while let Some(f) = open.pop() {
        if !std::mem::replace(&mut is_reached[f as usize], true) {
            open.extend(both.subs(f).filter(|s| !is_reached[*s as usize]));
        }
    }

    // ---- names: those in use, in order
    let old_names = store.as_ref().map(Store::names).transpose()?.unwrap_or_default();
    let (names, name_of_old, name_of_new) = names(&old_names, &both, &is_reached, &root_parts);
    drop((old_names, is_reached));
    let folder_of_new = both.folder;
    g.names = Default::default();

    // ---- where everything stands
    let (old_subs, old_files, new_subs, new_files) = (old.sub_name.len(), old.file_name.len(), g.sub_name.len(), g.file_name.len());
    let graph = Folders {
        subs: old.subs.iter().copied().chain(g.subs.iter().skip(1).map(|s| s + old_subs as u32)).collect(),
        sub_name: old.sub_name.par_iter().map(|n| name_of_old[*n as usize]).chain(g.sub_name.par_iter().map(|n| name_of_new[*n as usize])).collect(),
        sub_folder: old.sub_folder.par_iter().copied().chain(g.sub_folder.par_iter().map(|f| folder_of_new[*f as usize])).collect(),
        ..Default::default()
    };
    (old.subs, old.sub_name, old.sub_folder, g.sub_name) = Default::default();
    let (paths, mut places) = places(&graph, &snapshots, &sources, &names)?;
    let hashed = Hashed::of(&names);
    to.add(vec![of_names(&names)])?;
    drop(names);

    // ---- new numbers: folder objects by the first place they stand at, file objects by the first folder they are in
    let mut new_folder = vec![NONE; count_of_folders];
    let mut order: Vec<u32> = vec![];
    for p in &places {
        if new_folder[p.folder as usize] == NONE {
            new_folder[p.folder as usize] = order.len() as u32;
            order.push(p.folder);
        }
    }
    places.par_iter_mut().for_each(|p| p.folder = new_folder[p.folder as usize]);
    places.par_sort_unstable();
    snapshots.root.iter_mut().filter(|r| **r != NONE).for_each(|r| *r = new_folder[*r as usize]);

    let mut out = Folders { subs: Vec::with_capacity(order.len() + 1), files: Vec::with_capacity(order.len() + 1), ..Default::default() };
    out.subs.push(0);
    out.files.push(0);
    // Where each entry comes from, in the common order: the old entries first, then the new
    let mut sub_from: Vec<u32> = Vec::with_capacity(graph.sub_name.len());
    let mut file_from: Vec<u32> = Vec::with_capacity(old_files + new_files);
    for f in &order {
        let n = *f as usize;
        let from = sub_from.len();
        sub_from.extend(graph.subs[n]..graph.subs[n + 1]);
        if n < known {
            file_from.extend(old.files[n]..old.files[n + 1]);
        } else {
            // kopia lists names in the order of their bytes, and that order is relied upon everywhere
            let name = |e: &u32| graph.sub_name[*e as usize];
            if !sub_from[from..].is_sorted_by_key(name) {
                sub_from[from..].sort_by_key(name);
            }
            let (n, from) = (n - known, file_from.len());
            file_from.extend((g.files[n]..g.files[n + 1]).map(|e| e + old_files as u32));
            let name = |e: &u32| name_of_new[g.file_name[*e as usize - old_files] as usize];
            if !file_from[from..].is_sorted_by_key(name) {
                file_from[from..].sort_by_key(name);
            }
        }
        out.subs.push(sub_from.len() as u32);
        out.files.push(file_from.len() as u32);
    }
    out.sub_name = sub_from.par_iter().map(|e| graph.sub_name[*e as usize]).collect();
    out.sub_folder = sub_from.par_iter().map(|e| Some(graph.sub_folder[*e as usize]).filter(|f| *f != NONE).map_or(NONE, |f| new_folder[f as usize])).collect();
    drop(graph);
    out.file_name = pick(&file_from, old_files, |e| name_of_old[old.file_name[e] as usize], |e| name_of_new[g.file_name[e] as usize]);
    drop((old, name_of_old, name_of_new));
    g.file_name = vec![];
    let kind = store.as_ref().map(|s| s.table("files")?.numbers::<UInt8Type>("kind", 0)).transpose()?.unwrap_or_default();
    out.file_kind = pick(&file_from, old_files, |e| kind[e], |e| g.file_kind[e]);
    drop(kind);
    g.file_kind = vec![];
    let object = store.as_ref().map(|s| s.u32s("files", "object")).transpose()?.unwrap_or_default();
    out.file_object = pick(&file_from, old_files, |e| object[e], |e| content[g.file_object[e] as usize]);
    drop(object);
    g.file_object = vec![];
    let mut number = vec![NONE; known_contents + new_contents.len()];
    let mut objects: Vec<u32> = vec![];
    for o in &mut out.file_object {
        let slot = &mut number[*o as usize];
        if *slot == NONE {
            *slot = objects.len() as u32;
            objects.push(*o);
        }
        *o = *slot;
    }
    // From here on it is asked the other way round: where an entry went
    let file_to = way_back(&file_from, old_files + new_files);
    drop(file_from);
    let sub_to = way_back(&sub_from, old_subs + new_subs);
    drop(sub_from);

    // ---- files at paths, and the first dates only the current index knows
    let without = rows(&out, &snapshots, paths.parent.len(), &places);
    let mut earlier = match before.as_ref().or(store.as_ref()) {
        Some(old) => earlier(old, &sources, &hashed, &paths, &without)?,
        None => vec![],
    };
    drop(before);
    let rows = without.dated(&earlier);
    let more = other_spellings(&sources, &hashed, &paths, &rows);
    let rows = rows.dated(&more);
    drop(hashed);
    // Of two dates for one row the second is the older
    earlier.extend(more);
    earlier.sort_unstable();
    earlier.dedup_by_key(|e| e.0);
    let mut grown = Grown {
        folders: order.len(),
        entries: out.sub_name.len() + out.file_name.len(),
        pieces: 0,
        dropped: count_of_folders - order.len(),
        rows: rows.name.len(),
        earlier: earlier.len(),
    };
    let mut about = About { first_posix: paths.first_posix, letters: g.letters.0.clone(), ..Default::default() };
    let ready = Ready { paths, places, rows };
    to.add(of_paths(&ready, &earlier))?;
    drop((ready, earlier));

    // ---- what is stored
    let is_split = |c: u32| {
        let code = match (c as usize).checked_sub(known_contents) {
            None => content_letters.get(c as usize),
            Some(n) => new_contents.get(n).map(|n| &run_contents.letters[*n as usize]),
        };
        code.is_some_and(|code| g.letters.get(*code).starts_with('I'))
    };
    let old_splits = store.as_ref().map(Store::splits).transpose()?.unwrap_or_default();
    let mut lists: Vec<(bool, u32, Vec<u32>)> = vec![];
    for i in 0..old_splits.object.len() {
        let is_folder = i >= old_splits.first_folder as usize;
        let now = if is_folder { new_folder[old_splits.object[i] as usize] } else { number[old_splits.object[i] as usize] };
        // An empty list means that the pieces aren't known, so a list that came now is better
        if now != NONE && !old_splits.pieces(i).is_empty() {
            lists.push((is_folder, now, old_splits.pieces(i).to_vec()));
        }
    }
    drop(old_splits);
    for (is_folder, object, pieces) in &g.pieces {
        let at = if *is_folder { folder_of_new[*object as usize] } else { content[*object as usize] };
        let now = if at == NONE {
            NONE
        } else if *is_folder {
            new_folder[at as usize]
        } else {
            number[at as usize]
        };
        if now != NONE {
            lists.push((*is_folder, now, pieces.iter().map(|p| content[*p as usize]).collect()));
        }
    }
    let is_split_folder = |f: u32| {
        let code = match (f as usize).checked_sub(known) {
            None => folder_letters[f as usize],
            Some(n) => run_folders.letters[g.read[n] as usize],
        };
        g.letters.get(code).starts_with('I')
    };
    // A split object without a list is noted too, so that the next run asks for it
    let known_lists: ahash::AHashSet<(bool, u32)> = lists.iter().map(|l| (l.0, l.1)).collect();
    let split_files = objects.iter().enumerate().filter(|(_, c)| is_split(**c)).map(|(i, _)| (false, i as u32));
    let split_folders = order.iter().enumerate().filter(|(_, f)| is_split_folder(**f)).map(|(i, _)| (true, i as u32));
    lists.extend(split_files.chain(split_folders).filter(|s| !known_lists.contains(s)).map(|(is_folder, i)| (is_folder, i, vec![])));
    lists.sort_unstable();
    lists.dedup_by_key(|l| (l.0, l.1));
    let mut pieces: Vec<u32> = vec![];
    let mut splits = Splits { first_folder: lists.partition_point(|l| !l.0) as u32, first: vec![0], ..Default::default() };
    for (_, object, list) in lists {
        splits.object.push(object);
        for piece in list {
            let slot = &mut number[piece as usize];
            if *slot == NONE {
                *slot = (objects.len() + pieces.len()) as u32;
                pieces.push(piece);
            }
            splits.piece.push(*slot);
        }
        splits.first.push(splits.piece.len() as u32);
    }

    let common: Vec<u32> = objects.iter().chain(&pieces).copied().collect();
    let old_size = store.as_ref().map(|s| s.u64s("objects", "size")).transpose()?.unwrap_or_default();
    let new_size = |c: u32| new_contents.get(c as usize - known_contents).and_then(|n| g.size.get(*n as usize)).copied().unwrap_or(0);
    // An object may have been known only as a piece before, and then its size comes with the entry that has it now
    let mut size_of_known: AHashMap<u32, u64> = AHashMap::new();
    for (n, c) in content.iter().enumerate().filter(|(_, c)| (**c as usize) < known_contents && **c as usize >= old_size.len()) {
        size_of_known.insert(*c, g.size.get(n).copied().unwrap_or(0));
    }
    let size: Vec<u64> = objects
        .iter()
        .map(|c| if (*c as usize) < known_contents { old_size.get(*c as usize).copied().unwrap_or_else(|| size_of_known.get(c).copied().unwrap_or(0)) } else { new_size(*c) })
        .collect();
    drop(old_size);
    g.size = vec![];
    let old_packed = match &store {
        Some(s) => [s.u32s("objects", "packed")?, s.u32s("pieces", "packed")?].concat(),
        None => vec![],
    };
    // Sizes that were missing before and have been found now
    let found = |numbers: &[u32], sizes: &[u32], known: usize| -> AHashMap<u32, u32> {
        numbers.iter().zip(sizes).filter(|(c, p)| (**c as usize) < known && **p != NONE).map(|(c, p)| (*c, *p)).collect()
    };
    let (found_contents, found_folders) = (found(&content, &sizes.of_content, known_contents), found(&folder_of_new, &sizes.of_folder, known));
    let packed: Vec<u32> = common
        .par_iter()
        .map(|c| match (*c as usize).checked_sub(known_contents) {
            _ if is_split(*c) => 0,
            None if old_packed[*c as usize] == 0 => found_contents.get(c).copied().unwrap_or(0),
            None => old_packed[*c as usize],
            Some(n) => new_contents.get(n).and_then(|n| sizes.of_content.get(*n as usize)).copied().filter(|p| *p != NONE).unwrap_or(0),
        })
        .collect();
    drop((old_packed, common, content, content_letters));
    let old_folder_packed = store.as_ref().map(|s| s.u32s("folders", "packed")).transpose()?.unwrap_or_default();
    let folder_packed: Vec<u32> = order
        .iter()
        .map(|f| match (*f as usize).checked_sub(known) {
            None if old_folder_packed[*f as usize] == 0 => found_folders.get(f).copied().unwrap_or(0),
            None => old_folder_packed[*f as usize],
            Some(n) => sizes.of_folder.get(g.read[n] as usize).copied().filter(|p| *p != NONE).unwrap_or(0),
        })
        .collect();
    drop((old_folder_packed, sizes));

    let counted = count(&out, &snapshots, &splits, objects.len(), packed.len());
    (grown.pieces, about.first_split_folder) = (splits.piece.len(), splits.first_folder);
    let contents = Contents { size: Sizes::new(size), packed, sources: Column::new(counted.sources), pairs: Column::new(counted.pairs), splits };
    to.add(of_contents(&contents))?;
    drop(contents);

    // ---- ids, the new ones and then those of the current index
    about.id_width = run_folders.width.max(store.as_ref().map_or(0, |s| s.manifest.id_width)).max(1);
    let mut ids = Ids::with_room(about.id_width, objects.len() + pieces.len());
    new_contents.iter().enumerate().for_each(|(n, c)| ids.put(number[known_contents + n], run_contents.parts(*c as usize)));
    if let Some(store) = &store {
        let first = store.table("object_ids")?.rows();
        store.each_id("object_ids", |n, id| ids.put(number[n], id))?;
        store.each_id("piece_ids", |n, id| ids.put(number[first + n], id))?;
    }
    to.add(vec![of_ids("object_ids", &ids, 0..objects.len()), of_ids("piece_ids", &ids, objects.len()..ids.len())])?;
    drop((ids, number, new_contents, run_contents, objects, pieces));
    let mut ids = Ids::with_room(about.id_width, order.len());
    g.read.iter().enumerate().for_each(|(n, f)| ids.put(new_folder[known + n], run_folders.parts(*f as usize)));
    if let Some(store) = &store {
        store.each_id("folder_ids", |n, id| ids.put(new_folder[n], id))?;
    }
    to.add(vec![of_ids("folder_ids", &ids, 0..ids.len())])?;
    drop(ids);

    // ---- times and what else kopia wrote about entries and folders
    let went = |to: &[u32], entry: usize| to.get(entry).copied().filter(|e| *e != NONE);
    let mut unread: Vec<Unread> = still_unread.into_iter().filter_map(|u| went(&sub_to, u.entry as usize).map(|entry| Unread { entry, ..u.clone() })).collect();
    for (e, f) in g.sub_folder.iter().enumerate() {
        if folder_of_new[*f as usize] == NONE
            && let Some(entry) = went(&sub_to, old_subs + e)
        {
            let trouble = g.troubles.binary_search_by_key(&(e as u32), |t| t.0).ok().map(|i| g.troubles[i].clone());
            let (_, cut_short, errors) = trouble.unwrap_or_default();
            unread.push(Unread { entry, id: run_folders.text(*f as usize, &g.letters.0), summary: g.summary(*f), cut_short, errors });
        }
    }
    unread.sort_unstable_by_key(|u| u.entry);
    let mut oddities: Vec<Oddity> = vec![];
    for o in store.as_ref().map(Oddity::load).transpose()?.unwrap_or_default() {
        if let Some(entry) = went(if o.is_folder { &sub_to } else { &file_to }, o.entry as usize) {
            oddities.push(Oddity { entry, ..o });
        }
    }
    for o in &g.oddities {
        let (to, first) = if o.is_folder { (&sub_to, old_subs) } else { (&file_to, old_files) };
        if let Some(entry) = went(to, first + o.entry as usize) {
            oddities.push(Oddity { entry, ..o.clone() });
        }
    }
    oddities.sort_by_key(|o| (o.is_folder, o.entry));
    let (summaries, troubles) = summaries(store.as_ref(), &g, &order, &new_folder, &folder_of_new, known, &read_since)?;
    g.summaries = vec![];

    out.sub_mode = vec![0; out.sub_name.len()];
    if let Some(store) = &store {
        put(&mut out.sub_mode, &sub_to, 0, store.table("subfolders")?.numbers::<UInt8Type>("mode", 0)?.into_iter());
    }
    put(&mut out.sub_mode, &sub_to, old_subs, g.sub_mode.iter().copied());
    out.sub_time = times(store.as_ref(), "subfolders", &sub_to, old_subs, std::mem::take(&mut g.sub_time), out.sub_name.len())?;
    drop(sub_to);
    out.file_time = times(store.as_ref(), "files", &file_to, old_files, std::mem::take(&mut g.file_time), out.file_name.len())?;
    drop(file_to);

    about.time_unit = common_unit(&[&out.sub_time, &out.file_time]);
    let facts = Facts { folders: out, summaries, troubles, oddities, unread, folder_packed, folder_sources: counted.of_folder, ..Default::default() };
    let mut last = of_folders(&facts, about.time_unit);
    last.extend(of_snapshots(&keys, &snapshots));
    to.add(last)?;
    Ok(Assembled { writing: to, about, grown })
}

/// One column in the new order.
fn pick<T: Send>(from: &[u32], old: usize, of_old: impl Fn(usize) -> T + Sync, of_new: impl Fn(usize) -> T + Sync) -> Vec<T> {
    from.par_iter().map(|e| if (*e as usize) < old { of_old(*e as usize) } else { of_new(*e as usize - old) }).collect()
}

/// Where each entry went, from where each one comes; [`NONE`] for those that are left behind.
fn way_back(from: &[u32], count: usize) -> Vec<u32> {
    let mut out = vec![NONE; count];
    from.iter().enumerate().for_each(|(now, was)| out[*was as usize] = now as u32);
    out
}

/// Puts the values of entries from number `first` on where these went.
fn put<T>(out: &mut [T], to: &[u32], first: usize, values: impl Iterator<Item = T>) {
    for (to, value) in to.iter().skip(first).zip(values).filter(|(to, _)| **to != NONE) {
        out[*to as usize] = value;
    }
}

/// The times of all entries. Those of the current index are never all held in the form they lie on disk.
fn times(store: Option<&Store>, table: &str, to: &[u32], old: usize, new: Vec<i64>, count: usize) -> Result<Vec<i64>> {
    let mut out = vec![NO_TIME; count];
    if let Some(store) = store {
        store.table(table)?.each_block(&["seconds", "rest"], |first, block| {
            let (seconds, rest) = (numbers::<Int64Type>(block, "seconds")?, numbers::<UInt32Type>(block, "rest")?);
            put(&mut out, to, first, seconds.values().iter().zip(rest.values()).map(|(s, r)| store.manifest.time(*s, *r)));
            Ok(())
        })?;
    }
    put(&mut out, to, old, new.into_iter());
    Ok(out)
}

/// The names in use on both sides in one sorted list, and the new number of each old and each new one.
fn names(old: &Names, both: &Both, is_reached: &[bool], root_parts: &[u32]) -> (Names, Vec<u32>, Vec<u32>) {
    let g = both.g;
    let (mut of_old, mut of_new) = (vec![NONE; old.len()], vec![NONE; g.names.texts.len()]);
    for f in (0..both.len()).filter(|f| is_reached[*f]) {
        if f < both.known {
            let f = f as u32;
            both.base.sub_name[both.base.subs_of(f)].iter().chain(&both.base.file_name[both.base.files_of(f)]).for_each(|n| of_old[*n as usize] = 0);
        } else {
            let n = f - both.known;
            let (subs, files) = (g.subs[n] as usize..g.subs[n + 1] as usize, g.files[n] as usize..g.files[n + 1] as usize);
            g.sub_name[subs].iter().chain(&g.file_name[files]).for_each(|n| of_new[*n as usize] = 0);
        }
    }
    root_parts.iter().for_each(|n| of_new[*n as usize] = 0);
    let text = |n: u32| g.names.texts.get(n as usize);
    let mut fresh: Vec<u32> = (0..of_new.len() as u32).filter(|n| of_new[*n as usize] != NONE).collect();
    fresh.par_sort_unstable_by(|a, b| text(*a).cmp(text(*b)));
    let mut out = Names::default();
    let mut next = fresh.into_iter().peekable();
    for (n, slot) in of_old.iter_mut().enumerate() {
        let known = old.get(n as u32);
        while let Some(new) = next.next_if(|new| text(*new) < known) {
            of_new[new as usize] = out.len() as u32;
            out.push(text(new));
        }
        let same = next.next_if(|new| text(*new) == known);
        if *slot == NONE && same.is_none() {
            continue;
        }
        *slot = out.len() as u32;
        if let Some(new) = same {
            of_new[new as usize] = out.len() as u32;
        }
        out.push(known);
    }
    for new in next {
        of_new[new as usize] = out.len() as u32;
        out.push(text(new));
    }
    out.shrink();
    (out, of_old, of_new)
}

type Troubles = Vec<(u32, String, String)>;

/// A folder's summary stands in the entries that point at it, always the same. `read_since`: folder objects that were
/// only listed in the index before, with what the entry said then.
fn summaries(
    store: Option<&Store>,
    g: &Gathered,
    order: &[u32],
    new_folder: &[u32],
    folder_of_new: &[u32],
    known: usize,
    read_since: &[(u32, &Unread)],
) -> Result<(Vec<Summary>, Troubles)> {
    let mut out = vec![Summary::default(); order.len()];
    let mut troubles: AHashMap<u32, (String, String)> = AHashMap::new();
    if let Some(store) = store {
        let table = store.table("folders")?;
        for (column, field) in SUMMARY {
            let values = table.numbers::<Int64Type>(column, -1)?;
            out.iter_mut().zip(order).filter(|(_, f)| (**f as usize) < known).for_each(|(s, f)| *field(s) = values[*f as usize]);
        }
        for (folder, cut_short, errors) in store.troubles()? {
            if let Some(now) = new_folder.get(folder as usize).copied().filter(|n| *n != NONE) {
                troubles.insert(now, (cut_short, errors));
            }
        }
    }
    // Also for a folder object the index knew only as the root of a snapshot, which no entry describes
    let at = |f: u32| Some(f).filter(|f| *f != NONE).map(|f| new_folder[f as usize]).filter(|n| *n != NONE);
    let all = read_since.iter().map(|(folder, u)| (*folder, &u.summary)).chain(folder_of_new.iter().copied().zip(&g.summaries));
    for (n, summary) in all.filter_map(|(folder, s)| at(folder).map(|n| (n as usize, s))) {
        if out[n] == Summary::default() {
            out[n] = *summary;
        }
    }
    let of_run = g.troubles.iter().map(|(e, cut_short, errors)| (folder_of_new[g.sub_folder[*e as usize] as usize], cut_short, errors));
    let all = read_since.iter().map(|(folder, u)| (*folder, &u.cut_short, &u.errors)).chain(of_run);
    for (folder, cut_short, errors) in all.filter(|t| !t.1.is_empty() || !t.2.is_empty()) {
        if let Some(n) = at(folder) {
            troubles.entry(n).or_insert_with(|| (cut_short.clone(), errors.clone()));
        }
    }
    let mut troubles: Troubles = troubles.into_iter().map(|(n, (a, b))| (n, a, b)).collect();
    troubles.sort_unstable();
    Ok((out, troubles))
}

struct Counted {
    sources: Vec<u32>,
    pairs: Vec<u32>,
    of_folder: Vec<u32>,
}

/// How many sources use each content, and how many pairs of a source and a file object use each piece. A count that
/// is too low would call something free that isn't, so everything a source's snapshots reach counts: files, folder
/// objects, the pieces of split ones, and their lists.
fn count(f: &Folders, snapshots: &Snapshots, splits: &Splits, objects: usize, contents: usize) -> Counted {
    let sources = snapshots.first.len() - 1;
    let words = sources.div_ceil(64).max(1);
    let mut held = vec![0u64; f.len() * words];
    for s in 0..sources {
        for root in snapshots.root[snapshots.of(s)].iter().filter(|r| **r != NONE) {
            held[*root as usize * words + s / 64] |= 1 << (s % 64);
        }
    }
    // Each folder object after all that list it, so that one pass hands the sources down
    let order = f.parents_first(&snapshots.root);
    let mut mine = vec![0u64; words];
    for folder in &order {
        mine.copy_from_slice(&held[*folder as usize * words..(*folder as usize + 1) * words]);
        for sub in f.sub_folder[f.subs_of(*folder)].iter().filter(|s| **s != NONE) {
            held[*sub as usize * words..(*sub as usize + 1) * words].iter_mut().zip(&mine).for_each(|(b, a)| *b |= a);
        }
    }
    let uses: Vec<AtomicU64> = (0..contents * words).map(|_| AtomicU64::new(0)).collect();
    let add = |content: u32, set: &[u64]| {
        for (slot, bits) in uses[content as usize * words..(content as usize + 1) * words].iter().zip(set) {
            if bits & !slot.load(Ordering::Relaxed) != 0 {
                slot.fetch_or(*bits, Ordering::Relaxed);
            }
        }
    };
    (0..f.len() as u32).into_par_iter().for_each(|folder| {
        let set = &held[folder as usize * words..(folder as usize + 1) * words];
        for e in f.files_of(folder).filter(|e| f.file_kind[*e] & LINK == 0) {
            add(f.file_object[e], set);
        }
    });
    let number = |set: &[AtomicU64]| set.iter().map(|w| w.load(Ordering::Relaxed).count_ones()).sum::<u32>();
    let of = |content: u32| &uses[content as usize * words..(content as usize + 1) * words];
    // Pairs are counted before the pieces take over the sources of what they belong to
    let mut pairs = vec![0u32; contents];
    let split_files = splits.first_folder as usize;
    for i in 0..split_files {
        let mine = number(of(splits.object[i]));
        let mut pieces = splits.pieces(i).to_vec();
        pieces.sort_unstable();
        pieces.dedup();
        pieces.iter().for_each(|p| pairs[*p as usize] += mine);
    }
    for p in splits.piece[..splits.first[split_files] as usize].iter().collect::<ahash::AHashSet<_>>() {
        if (*p as usize) < objects {
            pairs[*p as usize] += number(of(*p));
        }
    }
    for i in 0..splits.object.len() {
        let set: Vec<u64> = if i < split_files {
            of(splits.object[i]).iter().map(|w| w.load(Ordering::Relaxed)).collect()
        } else {
            held[splits.object[i] as usize * words..(splits.object[i] as usize + 1) * words].to_vec()
        };
        splits.pieces(i).iter().for_each(|p| add(*p, &set));
    }
    let mut sources: Vec<u32> = (0..contents as u32).into_par_iter().map(|c| number(of(c))).collect();
    // A split object is no content itself: its pieces count
    splits.object[..split_files].iter().for_each(|o| sources[*o as usize] = 0);
    let mut of_folder: Vec<u32> = held.par_chunks(words).map(|set| set.iter().map(|w| w.count_ones()).sum()).collect();
    splits.object[split_files..].iter().for_each(|o| of_folder[*o as usize] = 0);
    Counted { sources, pairs, of_folder }
}

impl Folders {
    /// Every folder object below the roots, each one after all that list it.
    fn parents_first(&self, roots: &[u32]) -> Vec<u32> {
        let mut seen = vec![false; self.len()];
        let mut order = vec![];
        let mut open: Vec<(u32, bool)> = vec![];
        for root in roots.iter().filter(|r| **r != NONE) {
            open.push((*root, false));
            while let Some((folder, is_done)) = open.pop() {
                if is_done {
                    order.push(folder);
                } else if !std::mem::replace(&mut seen[folder as usize], true) {
                    open.push((folder, true));
                    open.extend(self.sub_folder[self.subs_of(folder)].iter().filter(|s| **s != NONE && !seen[**s as usize]).map(|s| (*s, false)));
                }
            }
        }
        order.reverse();
        order
    }
}

/// The first date of files that stand in the index under several spellings, where the source doesn't tell case apart:
/// a file, or a folder above it, that only changed its case is still the same file.
fn other_spellings(sources: &[Source], names: &Hashed, paths: &Paths, rows: &Rows) -> Vec<(u32, i64)> {
    let folded = &names.folded;
    // Few names have a twin that differs only in case, and nothing else has to be looked at
    let mut sorted = folded.clone();
    sorted.par_sort_unstable();
    let twins: ahash::AHashSet<u64> = sorted.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]).collect();
    if twins.is_empty() {
        return vec![];
    }
    let mut group: Vec<u32> = Vec::with_capacity(paths.parent.len());
    let mut first: AHashMap<(u32, u64), u32> = AHashMap::with_capacity(paths.parent.len());
    let mut has_twin = vec![false; paths.parent.len()];
    for p in 0..paths.parent.len() {
        let above = match paths.parent[p] {
            NONE if p as u32 >= paths.first_posix => NONE - 1,
            NONE => NONE,
            above => group[above as usize],
        };
        let mine = *first.entry((above, folded[paths.name[p] as usize])).or_insert(p as u32);
        if mine != p as u32 {
            has_twin[mine as usize] = true;
        }
        group.push(mine);
    }
    let mut found: Vec<(u32, u32, u64, i64, u32)> = (0..paths.parent.len())
        .into_par_iter()
        .flat_map_iter(|p| {
            let is_twin = has_twin[group[p] as usize];
            let files = rows.first_of[p] as usize..rows.first_of[p + 1] as usize;
            let (group, twins) = (group[p], &twins);
            files.filter_map(move |r| {
                let (source, name) = (rows.source.get(r), folded[rows.name[r] as usize]);
                let counts = !sources[source as usize].case_sensitive && (is_twin || twins.contains(&name));
                counts.then(|| (group, source, name, rows.dates[rows.first_seen.get(r) as usize], r as u32))
            })
        })
        .collect();
    found.par_sort_unstable();
    let same = found.chunk_by(|a, b| (a.0, a.1, a.2) == (b.0, b.1, b.2));
    same.flat_map(|same| same.iter().filter(|f| f.3 > same[0].3).map(|f| (f.4, same[0].3))).collect()
}

/// Names as numbers: the same one for all that differ only in case, and one for each as it is written. Takes a fraction
/// of what the names do.
struct Hashed {
    folded: Vec<u64>,
    exact: Vec<u64>,
}

impl Hashed {
    fn of(names: &Names) -> Self {
        let hasher = ahash::RandomState::with_seeds(5, 6, 7, 8);
        let all = || (0..names.len() as u32).into_par_iter();
        Hashed { folded: all().map(|n| hasher.hash_one(names.folded(n))).collect(), exact: all().map(|n| hasher.hash_one(names.get(n))).collect() }
    }
}

/// First dates from the current index that lie before every snapshot still there. The same file is the same path in the
/// same source; where the source doesn't tell case apart, a folder or file that only changed its case is the same.
fn earlier(old: &Store, sources: &[Source], names: &Hashed, paths: &Paths, rows: &Rows) -> Result<Vec<(u32, i64)>> {
    // Only what this needs of it, since the new index lies in memory beside it
    let (old_names, old_paths, old_sources) = (Hashed::of(&old.names()?), old.paths()?, old.sources()?);
    let (first_of, old_name) = (old.row_starts()?, old.u32s("rows", "name")?);
    let (old_source, old_first, dates) = (old.column("rows", "source")?, old.column("rows", "first_seen")?, old.dates()?);
    let (folders, files) = (old_paths.parent.len(), old_name.len());
    let below = |values: &[u32], limit: usize| values.par_iter().all(|v| (*v as usize) < limit);
    let is_whole = first_of.len() == folders + 1
        && first_of.is_sorted()
        && first_of[folders] as usize == files
        && old_paths.name.len() == folders
        && below(&old_paths.name, old_names.exact.len())
        && below(&old_name, old_names.exact.len())
        && old_source.len() == files
        && old_first.len() == files
        && old_source.max().is_none_or(|s| (s as usize) < old_sources.len())
        && old_first.max().is_none_or(|d| (d as usize) < dates.len());
    if !is_whole {
        return Err(Error::Damaged("files point at something that isn't there".into()));
    }
    let by_key: HashMap<&str, u32> = sources.iter().enumerate().map(|(i, s)| (s.key.as_str(), i as u32)).collect();
    let source_of: Vec<u32> = old_sources.iter().map(|s| by_key.get(s.as_str()).copied().unwrap_or(NONE)).collect();

    // The old folders by the folder above them and their name
    let top = |is_posix: bool| if is_posix { NONE - 1 } else { NONE };
    let mut known: Vec<(u32, u64, u32)> = (0..folders as u32)
        .into_par_iter()
        .map(|p| {
            let above = match old_paths.parent[p as usize] {
                NONE => top(p >= old_paths.first_posix),
                above => above,
            };
            (above, old_names.folded[old_paths.name[p as usize] as usize], p)
        })
        .collect();
    known.par_sort_unstable();
    // Which old folders each new one is, one after another, and whether the whole path is written the same
    let (mut first_same, mut same): (Vec<u32>, Vec<(u32, bool)>) = (vec![0], Vec::with_capacity(paths.parent.len()));
    let mut found: Vec<(u32, bool)> = vec![];
    for p in 0..paths.parent.len() {
        let name = paths.name[p] as usize;
        let mut look = |above: u32, is_exact: bool| {
            let wanted = (above, names.folded[name]);
            let from = known.partition_point(|k| (k.0, k.1) < wanted);
            let these = known[from..].iter().take_while(|k| (k.0, k.1) == wanted);
            found.extend(these.map(|k| (k.2, is_exact && old_names.exact[old_paths.name[k.2 as usize] as usize] == names.exact[name])));
        };
        match paths.parent[p] {
            NONE => look(top(p as u32 >= paths.first_posix), true),
            above => same[first_same[above as usize] as usize..first_same[above as usize + 1] as usize].iter().for_each(|(q, is_exact)| look(*q, *is_exact)),
        }
        same.append(&mut found);
        first_same.push(same.len() as u32);
    }
    drop(known);

    let out = (0..paths.parent.len())
        .into_par_iter()
        .with_min_len(256)
        .flat_map_iter(|p| {
            let files = rows.first_of[p] as usize..rows.first_of[p + 1] as usize;
            let same = &same[first_same[p] as usize..first_same[p + 1] as usize];
            if files.is_empty() || same.is_empty() {
                return vec![];
            }
            // Source, name without its case, name as written (0 when a folder above is written differently), date
            let mut known: Vec<(u32, u64, u64, i64)> = vec![];
            for (q, is_exact) in same {
                for r in first_of[*q as usize] as usize..first_of[*q as usize + 1] as usize {
                    let source = source_of[old_source.get(r) as usize];
                    if source != NONE {
                        let name = old_name[r] as usize;
                        known.push((source, old_names.folded[name], if *is_exact { old_names.exact[name] } else { 0 }, dates[old_first.get(r) as usize]));
                    }
                }
            }
            known.sort_unstable();
            files
                .filter_map(|r| {
                    let (source, name) = (rows.source.get(r), rows.name[r] as usize);
                    let from = known.partition_point(|k| (k.0, k.1) < (source, names.folded[name]));
                    let is_same = |k: &&(u32, u64, u64, i64)| !sources[source as usize].case_sensitive || k.2 == names.exact[name];
                    let first = known[from..].iter().take_while(|k| (k.0, k.1) == (source, names.folded[name])).filter(is_same).map(|k| k.3).min()?;
                    (first < rows.dates[rows.first_seen.get(r) as usize]).then_some((r as u32, first))
                })
                .collect()
        })
        .collect();
    Ok(out)
}
