//! Makes the next index from the current one and from what a run read from kopia. Folder objects never change, so
//! everything the current index knows is taken over; what no snapshot reaches any more is left behind.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use ahash::AHashMap;
use arrow_array::types::{Int64Type, UInt8Type, UInt32Type};
use rayon::prelude::*;

use crate::column::{Column, NONE, Sizes};
use crate::error::Result;
use crate::gather::{Gathered, Numbered};
use crate::index::Index;
use crate::model::{Contents, Facts, Folders, Ids, LINK, NO_TIME, Oddity, Paths, Rows, SUMMARY, Snapshots, Splits, Summary, Unread, places, rows};
use crate::source::{PathRules, Source};
use crate::store::{Ready, Store};
use crate::text::Names;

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

    pub fn width(&self) -> usize {
        self.store.manifest.id_width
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

/// Puts everything together. `sizes`: of what is new. `before`: the index first dates are taken from, when that isn't
/// the base.
pub fn assemble(
    base: Option<Base>,
    before: Option<Store>,
    g: Gathered,
    mut listing: Vec<Taken>,
    sizes: Stored,
    rules: &HashMap<String, PathRules>,
) -> Result<(Facts, Ready, Grown)> {
    // Each source's snapshots from the newest to the oldest, equal times by id
    listing.sort_unstable_by(|a, b| (&a.source, std::cmp::Reverse(a.start), &a.id).cmp(&(&b.source, std::cmp::Reverse(b.start), &b.id)));
    let mut keys: Vec<String> = listing.iter().map(|t| t.source.clone()).collect();
    keys.dedup();
    let sources: Vec<Source> = keys.iter().map(|k| Source::new(k, rules)).collect();
    let mut g = g;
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

    let mut old = match &base {
        Some(b) => b.store.folders()?,
        None => Folders { subs: vec![0], files: vec![0], ..Default::default() },
    };
    // Folder objects that weren't read before and are there now
    let (mut still_unread, mut read_since): (Vec<&Unread>, Vec<(u32, &Unread)>) = (vec![], vec![]);
    for u in base.iter().flat_map(|b| &b.unread) {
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
    let mut is_reached = vec![false; both.len()];
    let mut open: Vec<u32> = snapshots.root.iter().copied().filter(|r| *r != NONE).collect();
    while let Some(f) = open.pop() {
        if !std::mem::replace(&mut is_reached[f as usize], true) {
            open.extend(both.subs(f).filter(|s| !is_reached[*s as usize]));
        }
    }

    // ---- names: those in use, in order
    let old_names = base.as_ref().map(|b| b.store.names()).transpose()?.unwrap_or_default();
    let (names, name_of_old, name_of_new) = names(&old_names, &both, &is_reached, &root_parts);
    drop(old_names);

    // ---- where everything stands
    let sub_name: Vec<u32> = old.sub_name.par_iter().map(|n| name_of_old[*n as usize]).chain(g.sub_name.par_iter().map(|n| name_of_new[*n as usize])).collect();
    let sub_folder: Vec<u32> = old.sub_folder.par_iter().copied().chain(g.sub_folder.par_iter().map(|f| both.folder[*f as usize])).collect();
    let first = old.sub_name.len() as u32;
    let subs: Vec<u32> = old.subs.iter().copied().chain(g.subs.iter().skip(1).map(|s| s + first)).collect();
    let graph = Folders { subs, sub_name, sub_folder, ..Default::default() };
    let (paths, mut places) = places(&graph, &snapshots, &sources, &names)?;

    // ---- new numbers: folder objects by the first place they stand at, file objects by the first folder they are in
    let mut new_folder = vec![NONE; both.len()];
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
    let (old_subs, old_files) = (old.sub_name.len(), old.file_name.len());
    let mut sub_from: Vec<u32> = Vec::with_capacity(graph.sub_name.len());
    let mut file_from: Vec<u32> = Vec::with_capacity(old_files + g.file_name.len());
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
    out.file_name = pick(&file_from, old_files, |e| name_of_old[old.file_name[e] as usize], |e| name_of_new[g.file_name[e] as usize]);
    out.file_kind = pick(&file_from, old_files, |e| old.file_kind[e], |e| g.file_kind[e]);

    let mut number = vec![NONE; known_contents + new_contents.len()];
    let mut objects: Vec<u32> = vec![];
    out.file_object = pick(&file_from, old_files, |e| old.file_object[e], |e| content[g.file_object[e] as usize]);
    for o in &mut out.file_object {
        let slot = &mut number[*o as usize];
        if *slot == NONE {
            *slot = objects.len() as u32;
            objects.push(*o);
        }
        *o = *slot;
    }
    drop((name_of_old, name_of_new, graph));

    // What of the old entries is no longer needed by itself goes before the times come
    let mut unread: Vec<Unread> = vec![];
    let mut new_entry_of = EntryMap::new(&sub_from, &file_from, old_subs, old_files);
    for u in still_unread {
        if let Some(entry) = new_entry_of.sub(u.entry) {
            unread.push(Unread { entry, ..u.clone() });
        }
    }
    for (e, f) in g.sub_folder.iter().enumerate() {
        if both.folder[*f as usize] == NONE
            && let Some(entry) = new_entry_of.sub((old_subs + e) as u32)
        {
            let trouble = g.troubles.binary_search_by_key(&(e as u32), |t| t.0).ok().map(|i| g.troubles[i].clone());
            let (_, cut_short, errors) = trouble.unwrap_or_default();
            unread.push(Unread { entry, id: g.folder_text(*f), summary: g.summaries[e], cut_short, errors });
        }
    }
    unread.sort_unstable_by_key(|u| u.entry);
    let folder_of_new = both.folder;
    let old_splits = base.as_ref().map(|b| b.store.splits()).transpose()?.unwrap_or_default();
    drop(old);

    // ---- times and what else kopia wrote about entries and folders
    let mut oddities: Vec<Oddity> = vec![];
    if let Some(b) = &base {
        for o in Oddity::load(&b.store)? {
            if let Some(entry) = new_entry_of.any(o.is_folder, o.entry) {
                oddities.push(Oddity { entry, ..o });
            }
        }
    }
    for o in &g.oddities {
        if let Some(entry) = new_entry_of.any(o.is_folder, o.entry + if o.is_folder { old_subs } else { old_files } as u32) {
            oddities.push(Oddity { entry, ..o.clone() });
        }
    }
    oddities.sort_by_key(|o| (o.is_folder, o.entry));
    drop(new_entry_of);
    let store = base.as_ref().map(|b| &b.store);
    out.sub_time = times(store, "subfolders", &sub_from, old_subs, &g.sub_time)?;
    out.file_time = times(store, "files", &file_from, old_files, &g.file_time)?;
    let old_modes = store.map(|s| s.table("subfolders")?.numbers::<UInt8Type>("mode", 0)).transpose()?.unwrap_or_default();
    out.sub_mode = pick(&sub_from, old_subs, |e| old_modes[e], |e| g.sub_mode[e]);
    drop((sub_from, file_from, old_modes));

    let (summaries, troubles) = summaries(store, &g, &order, &new_folder, &folder_of_new, known, &read_since)?;

    // ---- what is stored
    let entries = out.sub_name.len() + out.file_name.len();
    let is_split = |c: u32| {
        let code = if (c as usize) < known_contents {
            base.as_ref().map(|b| b.contents.ids.letters[c as usize])
        } else {
            new_contents.get(c as usize - known_contents).map(|n| g.contents.ids.letters[*n as usize])
        };
        code.is_some_and(|code| g.letters.get(code).starts_with('I'))
    };
    let mut lists: Vec<(bool, u32, Vec<u32>)> = vec![];
    for i in 0..old_splits.object.len() {
        let is_folder = i >= old_splits.first_folder as usize;
        let now = if is_folder { new_folder[old_splits.object[i] as usize] } else { number[old_splits.object[i] as usize] };
        // An empty list means that the pieces aren't known, so a list that came now is better
        if now != NONE && !old_splits.pieces(i).is_empty() {
            lists.push((is_folder, now, old_splits.pieces(i).to_vec()));
        }
    }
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
            Some(n) => g.folders.ids.letters[g.read[n] as usize],
            None => base.as_ref().map_or(0, |b| b.folders.ids.letters[f as usize]),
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
    let old_size = store.map(|s| s.u64s("objects", "size")).transpose()?.unwrap_or_default();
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
    let old_packed = match store {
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
    drop(old_packed);
    let old_folder_packed = store.map(|s| s.u32s("folders", "packed")).transpose()?.unwrap_or_default();
    let folder_packed: Vec<u32> = order
        .iter()
        .map(|f| match (*f as usize).checked_sub(known) {
            None if old_folder_packed[*f as usize] == 0 => found_folders.get(f).copied().unwrap_or(0),
            None => old_folder_packed[*f as usize],
            Some(n) => sizes.of_folder.get(g.read[n] as usize).copied().filter(|p| *p != NONE).unwrap_or(0),
        })
        .collect();

    let id_width = g.folders.ids.width.max(base.as_ref().map_or(0, Base::width)).max(1);
    let gather_ids = |numbers: &[u32], known: usize, old: Option<&Ids>, new: &dyn Fn(usize) -> u32, of: &Ids| -> Ids {
        let mut ids = Ids { width: id_width, hash: Vec::with_capacity(numbers.len() * id_width), letters: Vec::with_capacity(numbers.len()) };
        for c in numbers {
            let (letters, hash) = match (old, (*c as usize).checked_sub(known)) {
                (Some(old), None) => old.parts(*c as usize),
                (_, n) => of.parts(new(n.unwrap_or(0)) as usize),
            };
            ids.letters.push(letters);
            ids.hash.extend_from_slice(hash);
        }
        ids
    };
    let known_ids = base.as_ref().map(|b| &b.contents.ids);
    let object_ids = gather_ids(&objects, known_contents, known_ids, &|n| new_contents[n], &g.contents.ids);
    let piece_ids = gather_ids(&pieces, known_contents, known_ids, &|n| new_contents[n], &g.contents.ids);
    let folder_ids = gather_ids(&order, known, base.as_ref().map(|b| &b.folders.ids), &|n| g.read[n], &g.folders.ids);
    let letters = g.letters.0.clone();
    let dropped = known + g.read.len() - order.len();
    drop((g, number, content, new_contents, common));

    let counted = count(&out, &snapshots, &splits, objects.len(), packed.len());
    let contents = Contents { size: Sizes::new(size), packed, sources: Column::new(counted.sources), pairs: Column::new(counted.pairs), splits };

    // ---- files at paths, and the first dates only the current index knows
    let without = rows(&out, &snapshots, paths.parent.len(), &places);
    let mut earlier = match before.or(base.map(|b| b.store)) {
        Some(store) => earlier(&Index::load(store, rules)?, &sources, &names, &paths, &without)?,
        None => vec![],
    };
    let rows = without.dated(&earlier);
    let more = other_spellings(&sources, &names, &paths, &rows);
    let rows = rows.dated(&more);
    // Of two dates for one row the second is the older
    earlier.extend(more);
    earlier.sort_unstable();
    earlier.dedup_by_key(|e| e.0);
    let grown = Grown { folders: order.len(), entries, pieces: contents.splits.piece.len(), dropped, rows: rows.name.len(), earlier: earlier.len() };
    let facts = Facts {
        names,
        sources: keys,
        snapshots,
        folders: out,
        summaries,
        troubles,
        oddities,
        unread,
        contents,
        folder_packed,
        folder_sources: counted.of_folder,
        letters,
        object_ids,
        folder_ids,
        piece_ids,
        earlier,
    };
    Ok((facts, Ready { paths, places, rows }, grown))
}

/// One column in the new order.
fn pick<T: Send>(from: &[u32], old: usize, of_old: impl Fn(usize) -> T + Sync, of_new: impl Fn(usize) -> T + Sync) -> Vec<T> {
    from.par_iter().map(|e| if (*e as usize) < old { of_old(*e as usize) } else { of_new(*e as usize - old) }).collect()
}

fn times(store: Option<&Store>, table: &str, from: &[u32], old: usize, new: &[i64]) -> Result<Vec<i64>> {
    let Some(store) = store else { return Ok(pick(from, 0, |_| NO_TIME, |e| new[e])) };
    let seconds = store.table(table)?.numbers::<Int64Type>("seconds", NO_TIME)?;
    let mut out = pick(from, old, |e| seconds[e], |e| new[e]);
    drop(seconds);
    let rest = store.table(table)?.numbers::<UInt32Type>("rest", 0)?;
    out.par_iter_mut().zip(from).filter(|(_, e)| (**e as usize) < old).for_each(|(t, e)| *t = store.manifest.time(*t, rest[*e as usize]));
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

/// Where entries went. Only few are looked for, so the way back is made on the first question.
struct EntryMap<'a> {
    sub_from: &'a [u32],
    file_from: &'a [u32],
    subs: Option<Vec<u32>>,
    files: Option<Vec<u32>>,
    old: (usize, usize),
}

impl<'a> EntryMap<'a> {
    fn new(sub_from: &'a [u32], file_from: &'a [u32], old_subs: usize, old_files: usize) -> Self {
        EntryMap { sub_from, file_from, subs: None, files: None, old: (old_subs, old_files) }
    }

    fn way_back(from: &[u32], old: usize) -> Vec<u32> {
        let mut out = vec![NONE; from.iter().max().map_or(0, |m| *m as usize + 1).max(old)];
        from.iter().enumerate().for_each(|(now, was)| out[*was as usize] = now as u32);
        out
    }

    fn sub(&mut self, entry: u32) -> Option<u32> {
        let map = self.subs.get_or_insert_with(|| Self::way_back(self.sub_from, self.old.0));
        map.get(entry as usize).copied().filter(|e| *e != NONE)
    }

    fn any(&mut self, is_folder: bool, entry: u32) -> Option<u32> {
        if is_folder {
            return self.sub(entry);
        }
        let map = self.files.get_or_insert_with(|| Self::way_back(self.file_from, self.old.1));
        map.get(entry as usize).copied().filter(|e| *e != NONE)
    }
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
    let mut note = |folder: u32, summary: &Summary, trouble: Option<(&String, &String)>| {
        let Some(n) = at(folder) else { return };
        if out[n as usize] == Summary::default() {
            out[n as usize] = *summary;
        }
        if let Some((cut_short, errors)) = trouble.filter(|t| !t.0.is_empty() || !t.1.is_empty()) {
            troubles.entry(n).or_insert_with(|| (cut_short.clone(), errors.clone()));
        }
    };
    read_since.iter().for_each(|(folder, u)| note(*folder, &u.summary, Some((&u.cut_short, &u.errors))));
    let mut more = g.troubles.iter().peekable();
    for (e, s) in g.summaries.iter().enumerate() {
        let trouble = more.next_if(|t| t.0 as usize == e);
        note(folder_of_new[g.sub_folder[e] as usize], s, trouble.map(|t| (&t.1, &t.2)));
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
fn other_spellings(sources: &[Source], names: &Names, paths: &Paths, rows: &Rows) -> Vec<(u32, i64)> {
    let hasher = ahash::RandomState::with_seeds(5, 6, 7, 8);
    let folded: Vec<u64> = (0..names.len() as u32).into_par_iter().map(|n| hasher.hash_one(names.folded(n))).collect();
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
            let (group, twins, folded) = (group[p], &twins, &folded);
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

/// First dates from the current index that lie before every snapshot still there. The same file is the same path in the
/// same source; where the source doesn't tell case apart, a folder or file that only changed its case is the same.
fn earlier(old: &Index, sources: &[Source], names: &Names, paths: &Paths, rows: &Rows) -> Result<Vec<(u32, i64)>> {
    let by_key: HashMap<&str, u32> = sources.iter().enumerate().map(|(i, s)| (s.key.as_str(), i as u32)).collect();
    let source_of: Vec<u32> = old.sources.iter().map(|s| by_key.get(s.key.as_str()).copied().unwrap_or(NONE)).collect();
    // Names compare by a number: the same one for all that differ only in case
    let hasher = ahash::RandomState::with_seeds(5, 6, 7, 8);
    let folded = |names: &Names| -> Vec<u64> { (0..names.len() as u32).into_par_iter().map(|n| hasher.hash_one(names.folded(n))).collect() };
    let exact = |names: &Names| -> Vec<u64> { (0..names.len() as u32).into_par_iter().map(|n| hasher.hash_one(names.get(n))).collect() };
    let (old_folded, new_folded, old_exact, new_exact) = (folded(&old.names), folded(names), exact(&old.names), exact(names));

    let mut below: AHashMap<(u32, u64), Vec<u32>> = AHashMap::with_capacity(old.path_count());
    let top = |is_posix: bool| if is_posix { NONE - 1 } else { NONE };
    for p in 0..old.path_count() {
        let above = match old.paths.parent[p] {
            NONE => top(p as u32 >= old.paths.first_posix),
            above => above,
        };
        below.entry((above, old_folded[old.paths.name[p] as usize])).or_default().push(p as u32);
    }
    // The old folders each new one is, and whether its whole path is written the same
    let mut same: Vec<Vec<(u32, bool)>> = Vec::with_capacity(paths.parent.len());
    for p in 0..paths.parent.len() {
        let name = paths.name[p] as usize;
        let above = match paths.parent[p] {
            NONE => vec![(top(p as u32 >= paths.first_posix), true)],
            above => same[above as usize].clone(),
        };
        let found = above
            .into_iter()
            .flat_map(|(above, is_exact)| below.get(&(above, new_folded[name])).into_iter().flatten().map(move |q| (*q, is_exact)))
            .map(|(q, is_exact)| (q, is_exact && old_exact[old.paths.name[q as usize] as usize] == new_exact[name]))
            .collect();
        same.push(found);
    }
    drop(below);

    let out: Vec<Vec<(u32, i64)>> = (0..paths.parent.len())
        .into_par_iter()
        .with_min_len(256)
        .map(|p| {
            let files = rows.first_of[p] as usize..rows.first_of[p + 1] as usize;
            if files.is_empty() || same[p].is_empty() {
                return vec![];
            }
            // Source, name without its case, name as written (0 when a folder above is written differently), date
            let mut known: Vec<(u32, u64, u64, i64)> = vec![];
            for (q, is_exact) in &same[p] {
                for r in old.files_in(*q) {
                    let source = source_of[old.rows.source.get(r) as usize];
                    if source != NONE {
                        let name = old.rows.name[r] as usize;
                        known.push((source, old_folded[name], if *is_exact { old_exact[name] } else { 0 }, old.first_seen(r)));
                    }
                }
            }
            known.sort_unstable();
            files
                .filter_map(|r| {
                    let (source, name) = (rows.source.get(r), rows.name[r] as usize);
                    let from = known.partition_point(|k| (k.0, k.1) < (source, new_folded[name]));
                    let is_same = |k: &&(u32, u64, u64, i64)| !sources[source as usize].case_sensitive || k.2 == new_exact[name];
                    let first = known[from..].iter().take_while(|k| (k.0, k.1) == (source, new_folded[name])).filter(is_same).map(|k| k.3).min()?;
                    (first < rows.dates[rows.first_seen.get(r) as usize]).then_some((r as u32, first))
                })
                .collect()
        })
        .collect();
    Ok(out.concat())
}
