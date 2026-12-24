//! What snapshots hold: every folder and content that can be reached from their roots. That answers what
//! deleting some of them gives back, and what each one brought in.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arrow_array::types::{UInt8Type, UInt32Type};
use rayon::prelude::*;

use crate::column::NONE;
use crate::error::{Error, Result};
use crate::history::History;
use crate::index::Index;
use crate::model::LINK;
use crate::table::numbers;

/// A set of numbers below a limit.
struct Bits(Vec<u64>);

/// Everything some snapshots hold.
pub struct Reached {
    folders: Vec<bool>,
    contents: Bits,
}

/// What a set of snapshots gives back when it is deleted and another set stays.
#[derive(Clone, Copy, Default, Debug)]
pub struct Given {
    pub freed: u64,
    /// Bytes that go from these snapshots' sources but that another one still holds.
    pub held_elsewhere: u64,
}

impl Reached {
    /// `snapshots`: their numbers in the index. Fails when the index couldn't read one's root folder.
    pub fn by(index: &Index, snapshots: &[usize]) -> Result<Reached> {
        let history = index.history()?;
        let mut folders = vec![false; history.len()];
        let mut open = vec![];
        for s in snapshots {
            let root = index.snapshots.root[*s];
            if root == NONE {
                return Err(Error::NotHeld);
            }
            open.push(root);
        }
        while let Some(folder) = open.pop() {
            if std::mem::replace(&mut folders[folder as usize], true) {
                continue;
            }
            open.extend(history.sub_folder[history.subs_of(folder)].iter().copied().filter(|f| *f != NONE && !folders[*f as usize]));
        }
        let contents = contents_in(index, &history, &folders)?;
        Ok(Reached { folders, contents })
    }

    pub fn has(&self, content: u32) -> bool {
        self.contents.0[content as usize / 64] >> (content % 64) & 1 != 0
    }

    pub fn has_folder(&self, folder: u32) -> bool {
        self.folders[folder as usize]
    }
}

/// The contents of all files in these folder objects, and the pieces of split folder objects.
fn contents_in(index: &Index, history: &History, folders: &[bool]) -> Result<Bits> {
    let marks: Vec<AtomicU64> = (0..index.contents.packed.len().div_ceil(64)).map(|_| AtomicU64::new(0)).collect();
    let mark = |c: u32| {
        let (word, bit) = (&marks[c as usize / 64], 1u64 << (c % 64));
        if word.load(Ordering::Relaxed) & bit == 0 {
            word.fetch_or(bit, Ordering::Relaxed);
        }
    };
    each_file(index, history, |folder, objects| {
        if folders[folder as usize] {
            objects.iter().for_each(|o| mark(*o));
        }
    })?;
    let splits = &index.contents.splits;
    for i in 0..splits.object.len() {
        let owner = splits.object[i] as usize;
        let reached =
            if i < splits.first_folder as usize { marks[owner / 64].load(Ordering::Relaxed) >> (owner % 64) & 1 != 0 } else { folders.get(owner).copied().unwrap_or(false) };
        if reached {
            splits.pieces(i).iter().for_each(|p| mark(*p));
        }
    }
    Ok(Bits(marks.into_iter().map(AtomicU64::into_inner).collect()))
}

/// Calls `f` with every folder object and the objects of its files, a block of the table at a time on all
/// threads. A folder whose list crosses two blocks comes twice, with a part each time.
fn each_file(index: &Index, history: &History, f: impl Fn(u32, &[u32]) + Sync) -> Result<()> {
    let table = index.store.table("files")?;
    let starts = table.block_starts();
    let objects = index.contents.size.len();
    (0..starts.len() - 1).into_par_iter().try_for_each(|b| -> Result<()> {
        let batch = table.block(b, &["object"])?;
        let values = numbers::<UInt32Type>(&batch, "object")?;
        let values = values.values();
        if values.iter().any(|o| *o as usize >= objects) {
            return Err(Error::Damaged("a file entry points at something that isn't there".into()));
        }
        let (from, to) = (starts[b], starts[b + 1]);
        let mut folder = history.files.partition_point(|s| *s as usize <= from).saturating_sub(1);
        while folder < history.len() && (history.files[folder] as usize) < to {
            let (a, z) = ((history.files[folder] as usize).max(from), (history.files[folder + 1] as usize).min(to));
            if a < z {
                f(folder as u32, &values[a - from..z - from]);
            }
            folder += 1;
        }
        Ok(())
    })
}

/// Contents of folder objects: bytes and how many sources use each.
struct FolderContents {
    packed: Vec<u32>,
    sources: Vec<u32>,
}

impl FolderContents {
    fn load(index: &Index) -> Result<Self> {
        Ok(FolderContents { packed: index.store.u32s("folders", "packed")?, sources: index.store.u32s("folders", "sources")? })
    }
}

/// Adds up what only the deleted snapshots hold. `goes`: whether a content that so many sources use is freed.
pub fn given(index: &Index, deleted: &Reached, kept: Option<&Reached>, goes: impl Fn(u32) -> bool) -> Result<Given> {
    let mut out = Given::default();
    let mut add = |packed: u32, sources: u32| {
        *(if goes(sources) { &mut out.freed } else { &mut out.held_elsewhere }) += packed as u64;
    };
    let c = &index.contents;
    for (w, word) in deleted.contents.0.iter().enumerate() {
        let mut left = word & !kept.map_or(0, |k| k.contents.0[w]);
        while left != 0 {
            let i = w * 64 + left.trailing_zeros() as usize;
            left &= left - 1;
            add(c.packed[i], c.sources.get(i));
        }
    }
    let folders = FolderContents::load(index)?;
    for f in 0..deleted.folders.len() {
        if deleted.folders[f] && !kept.is_some_and(|k| k.folders[f]) {
            add(folders.packed[f], folders.sources[f]);
        }
    }
    Ok(out)
}

/// One snapshot's figures.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Figures {
    /// Bytes of contents no older snapshot of the source holds.
    pub brought_in: u64,
    /// Bytes its files take, the same folder counted once.
    pub packed: u64,
    /// Bytes only this snapshot holds, and no other source.
    pub only_here: u64,
}

/// The figures of a source's snapshots, and what the source takes in all.
#[derive(Clone, Default, Debug)]
pub struct SourceFigures {
    /// The newest first.
    pub snapshots: Vec<Figures>,
    /// Bytes of everything any of its snapshots holds, each content once.
    pub packed: u64,
    /// Bytes of that which no other source uses.
    pub alone: u64,
    /// Bytes of everything the newest snapshot holds.
    pub newest: u64,
}

/// Works out figures for one source after another. What all of them need is loaded once.
pub struct Figuring<'a> {
    index: &'a Index,
    history: Arc<History>,
    /// The object of every file of every folder object.
    objects: Vec<u32>,
    /// Which of them are links, by their places in that list. They take no part in a snapshot's size.
    links: Vec<u32>,
    /// The newest and the oldest snapshot of every content, for the source at hand.
    spans: Vec<AtomicU64>,
    folders: FolderContents,
}

impl<'a> Figuring<'a> {
    pub fn new(index: &'a Index) -> Result<Self> {
        let objects = index.store.u32s("files", "object")?;
        let known = index.contents.size.len();
        if objects.par_iter().any(|o| *o as usize >= known) {
            return Err(Error::Damaged("a file entry points at something that isn't there".into()));
        }
        let links = index.store.table("files")?.numbers::<UInt8Type>("kind", 0)?.par_iter().enumerate().filter(|(_, kind)| *kind & LINK != 0).map(|(i, _)| i as u32).collect();
        let spans = (0..index.contents.packed.len()).map(|_| AtomicU64::new(NEVER)).collect();
        Ok(Figuring { index, history: index.history()?, objects, links, spans, folders: FolderContents::load(index)? })
    }

    fn files_of(&self, folder: u32) -> &[u32] {
        &self.objects[self.history.files_of(folder)]
    }

    fn links_in(&self, folder: u32) -> &[u32] {
        let files = self.history.files_of(folder);
        let at = |entry: usize| self.links.partition_point(|l| (*l as usize) < entry);
        &self.links[at(files.start)..at(files.end)]
    }

    /// Snapshots of one source that stand for all it has, the newest first. The index can still know some that
    /// were deleted since; those would take the credit for what they brought in.
    pub fn of(&self, snapshots: &[usize]) -> SourceFigures {
        figures(self, snapshots)
    }
}

fn figures(work: &Figuring, snapshots: &[usize]) -> SourceFigures {
    let (index, history, spans) = (work.index, &work.history, &work.spans);
    let count = snapshots.len();
    let mut out = SourceFigures { snapshots: vec![Figures::default(); count], ..Default::default() };
    let roots: Vec<u32> = snapshots.iter().map(|s| index.snapshots.root[*s]).collect();
    if roots.iter().all(|r| *r == NONE) {
        return out;
    }

    let spread = Spread::of(history, &roots);
    let (order, place) = (&spread.order, &spread.place);

    let folder_spans: Vec<(u32, u32)> = (0..order.len()).into_par_iter().map(|i| spread.span(i)).collect();
    let own: Vec<u64> = order
        .par_iter()
        .zip(&folder_spans)
        .map(|(folder, span)| {
            let files = work.files_of(*folder);
            files.iter().for_each(|o| widen(&spans[*o as usize], *span));
            let packed = |o: u32| index.packed_of(o);
            files.iter().map(|o| packed(*o)).sum::<u64>() - work.links_in(*folder).iter().map(|l| packed(work.objects[*l as usize])).sum::<u64>()
        })
        .collect();
    // Pieces take over the spans of the split objects that list them
    let splits = &index.contents.splits;
    let mut touched = vec![];
    for i in 0..splits.object.len() {
        let owner = splits.object[i];
        let of = if i < splits.first_folder as usize {
            read(spans[owner as usize].load(Ordering::Relaxed))
        } else {
            Some(place[owner as usize]).filter(|p| *p != NONE).map(|p| folder_spans[p as usize])
        };
        if let Some(of) = of {
            splits.pieces(i).iter().for_each(|p| widen(&spans[*p as usize], of));
            touched.extend_from_slice(splits.pieces(i));
        }
    }

    let mut add = |packed: u32, sources: u32, (newest, oldest): (u32, u32)| {
        let packed = packed as u64;
        out.packed += packed;
        if newest == 0 {
            out.newest += packed;
        }
        out.snapshots[oldest as usize].brought_in += packed;
        if sources <= 1 {
            out.alone += packed;
            if newest == oldest {
                out.snapshots[oldest as usize].only_here += packed;
            }
        }
    };
    // Each content counts once, and its span is wiped for the next source while it is read
    let mut take = |c: u32| {
        if let Some(span) = read(spans[c as usize].swap(NEVER, Ordering::Relaxed)) {
            add(index.contents.packed[c as usize], index.contents.sources.get(c as usize), span);
        }
    };
    order.iter().for_each(|f| work.files_of(*f).iter().for_each(|o| take(*o)));
    touched.into_iter().for_each(&mut take);
    for (i, f) in order.iter().enumerate() {
        add(work.folders.packed[*f as usize], work.folders.sources[*f as usize], folder_spans[i]);
    }

    // A folder's bytes count in every run of snapshots that holds it: added where a run begins, taken off after it
    let mut change = vec![0i128; count + 1];
    for i in 0..order.len() {
        let bytes = own[i] as i128;
        let set = spread.set(i);
        let has = |r: usize| r < count && set[r / 64] >> (r % 64) & 1 != 0;
        let (mut r, last) = (folder_spans[i].0 as usize, folder_spans[i].1 as usize);
        while r <= last {
            let from = r;
            while has(r) {
                r += 1;
            }
            change[from] += bytes;
            change[r] -= bytes;
            while r <= last && !has(r) {
                r += 1;
            }
        }
    }
    let mut sum = 0i128;
    for (f, c) in out.snapshots.iter_mut().zip(change) {
        sum += c;
        f.packed = u64::try_from(sum).unwrap_or(0);
    }
    out
}

const NEVER: u64 = (u32::MAX as u64) << 32;

fn read(span: u64) -> Option<(u32, u32)> {
    (span != NEVER).then_some(((span >> 32) as u32, span as u32))
}

/// Makes a span reach from the newer of two beginnings to the older of two ends.
fn widen(span: &AtomicU64, by: (u32, u32)) {
    let _ = span.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
        let (newest, oldest) = ((old >> 32) as u32, old as u32);
        let new = (newest.min(by.0) as u64) << 32 | oldest.max(by.1) as u64;
        (new != old).then_some(new)
    });
}

/// Which of some roots every folder object below them is held by.
pub struct Spread {
    /// The folder objects, each one after all that list it.
    pub order: Vec<u32>,
    /// Where each folder object is in `order`, or [`NONE`].
    place: Vec<u32>,
    words: usize,
    /// A bit per root for each folder object.
    held: Vec<u64>,
}

impl Spread {
    /// A root can be [`NONE`]; it holds nothing then.
    pub fn of(history: &History, roots: &[u32]) -> Spread {
        let order = from_the_top(history, roots);
        let mut place = vec![NONE; history.len()];
        order.iter().enumerate().for_each(|(i, f)| place[*f as usize] = i as u32);
        let words = roots.len().div_ceil(64).max(1);
        let mut held = vec![0u64; order.len() * words];
        for (i, root) in roots.iter().enumerate().filter(|(_, r)| **r != NONE) {
            held[place[*root as usize] as usize * words + i / 64] |= 1 << (i % 64);
        }
        for (i, folder) in order.iter().enumerate() {
            let (above, below) = held.split_at_mut((i + 1) * words);
            let mine = &above[i * words..];
            for sub in history.sub_folder[history.subs_of(*folder)].iter().filter(|s| **s != NONE) {
                let at = (place[*sub as usize] as usize - i - 1) * words;
                below[at..at + words].iter_mut().zip(mine).for_each(|(b, a)| *b |= a);
            }
        }
        Spread { order, place, words, held }
    }

    /// The roots that hold the folder object at a place in `order`.
    pub fn set(&self, i: usize) -> &[u64] {
        &self.held[i * self.words..(i + 1) * self.words]
    }

    /// The first and the last of them.
    fn span(&self, i: usize) -> (u32, u32) {
        let set = self.set(i);
        let first = set.iter().position(|w| *w != 0).map_or(0, |w| w * 64 + set[w].trailing_zeros() as usize);
        let last = set.iter().rposition(|w| *w != 0).map_or(0, |w| w * 64 + 63 - set[w].leading_zeros() as usize);
        (first as u32, last as u32)
    }
}

/// Calls `f` with the place of each of these folder objects and the objects of its files, links left out.
pub fn folder_files(index: &Index, folders: &[u32], mut f: impl FnMut(usize, &[u32])) -> Result<()> {
    let mut lists = crate::history::FileLists::new(index)?;
    let mut order: Vec<usize> = (0..folders.len()).collect();
    order.sort_unstable_by_key(|i| folders[*i]);
    let mut objects = vec![];
    for i in order {
        objects.clear();
        lists.of(folders[i], |e| {
            if !e.is_link() {
                objects.push(e.object);
            }
        })?;
        f(i, &objects);
    }
    Ok(())
}

/// Every folder object below the roots, each one after all that list it.
fn from_the_top(history: &History, roots: &[u32]) -> Vec<u32> {
    let mut seen = vec![false; history.len()];
    let mut order = vec![];
    // Finished folders in reverse: whatever lists a folder finishes after it
    let mut open: Vec<(u32, bool)> = vec![];
    for root in roots.iter().filter(|r| **r != NONE) {
        open.push((*root, false));
        while let Some((folder, done)) = open.pop() {
            if done {
                order.push(folder);
                continue;
            }
            if std::mem::replace(&mut seen[folder as usize], true) {
                continue;
            }
            open.push((folder, true));
            open.extend(history.sub_folder[history.subs_of(folder)].iter().filter(|s| **s != NONE && !seen[**s as usize]).map(|s| (*s, false)));
        }
    }
    order.reverse();
    order
}
