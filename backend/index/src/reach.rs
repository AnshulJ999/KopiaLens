//! What snapshots hold: every folder and content that can be reached from their roots. That answers what
//! deleting some of them gives back, and what each one brought in.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use arrow_array::types::UInt32Type;
use rayon::prelude::*;

use crate::column::NONE;
use crate::error::{Error, Result};
use crate::history::History;
use crate::index::Index;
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
    /// Bytes of everything it holds, each content once.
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

impl SourceFigures {
    /// Counts one content, which stands in the snapshots from the newest to the oldest given.
    fn add(&mut self, packed: u32, sources: u32, (newest, oldest): (u32, u32)) {
        let packed = u64::from(packed);
        self.packed += packed;
        if newest == 0 {
            self.newest += packed;
        }
        let its = &mut self.snapshots[oldest as usize];
        its.brought_in += packed;
        if sources <= 1 {
            self.alone += packed;
            if newest == oldest {
                its.only_here += packed;
            }
        }
    }

    fn join(&mut self, other: &SourceFigures) {
        self.packed += other.packed;
        self.alone += other.alone;
        self.newest += other.newest;
        for (mine, its) in self.snapshots.iter_mut().zip(&other.snapshots) {
            mine.brought_in += its.brought_in;
            mine.only_here += its.only_here;
        }
    }
}

/// Works out figures for one source after another. What all of them need is loaded once.
pub struct Figuring<'a> {
    index: &'a Index,
    history: Arc<History>,
    /// The object of every file of every folder object.
    objects: Vec<u32>,
    /// The newest and the oldest snapshot of every content, for the source at hand.
    spans: Vec<AtomicU64>,
    /// The one folder object that holds a content, or [`MANY`], and in the upper half which source that is about.
    holder: Vec<AtomicU64>,
    sources_done: AtomicU32,
    folders: FolderContents,
}

impl<'a> Figuring<'a> {
    pub fn new(index: &'a Index) -> Result<Self> {
        let objects = index.store.u32s("files", "object")?;
        let known = index.contents.size.len();
        if objects.par_iter().any(|o| *o as usize >= known) {
            return Err(Error::Damaged("a file entry points at something that isn't there".into()));
        }
        let each = |value: u64| (0..index.contents.packed.len()).map(|_| AtomicU64::new(value)).collect();
        Ok(Figuring { index, history: index.history()?, objects, spans: each(NEVER), holder: each(0), sources_done: AtomicU32::new(0), folders: FolderContents::load(index)? })
    }

    fn files_of(&self, folder: u32) -> &[u32] {
        &self.objects[self.history.files_of(folder)]
    }

    /// The contents of a folder object's files, and of its own list when that is split, each once.
    fn contents_of(&self, folder: u32, out: &mut Vec<u32>) {
        let contents = &self.index.contents;
        out.clear();
        for object in self.files_of(folder) {
            match contents.splits.of_file(*object).filter(|_| contents.packed[*object as usize] == 0) {
                Some(pieces) => out.extend_from_slice(pieces),
                None => out.push(*object),
            }
        }
        out.extend_from_slice(contents.splits.of_folder(folder).unwrap_or_default());
        out.sort_unstable();
        out.dedup();
    }

    /// Bytes each of a source's snapshots holds. Most contents belong to a single folder object and count wherever that
    /// one stands. The others count in every snapshot that holds any of their folder objects.
    fn held(&self, spread: &Spread, count: usize) -> Vec<u64> {
        const MANY: u32 = u32::MAX;
        let packed = |c: u32| self.index.contents.packed[c as usize] as u64;
        let source = u64::from(self.sources_done.fetch_add(1, Ordering::Relaxed) + 1) << 32;
        let folders = || spread.order.par_iter().enumerate();
        folders().for_each_init(Vec::new, |mine, (i, folder)| {
            self.contents_of(*folder, mine);
            for c in &*mine {
                let _ = self.holder[*c as usize].try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                    let new = source | u64::from(if old >> 32 == source >> 32 { MANY } else { i as u32 });
                    (new != old).then_some(new)
                });
            }
        });

        let mut shared: Vec<(u32, u32)> = vec![];
        let mut change = vec![0i128; count.next_multiple_of(64) + 65];
        let parts: Vec<(Vec<(u32, u32)>, u64)> = folders()
            .map_init(Vec::new, |mine, (i, folder)| {
                self.contents_of(*folder, mine);
                let (mut shared, mut own) = (vec![], 0);
                for c in &*mine {
                    if self.holder[*c as usize].load(Ordering::Relaxed) as u32 == MANY { shared.push((*c, i as u32)) } else { own += packed(*c) }
                }
                (shared, own)
            })
            .collect();
        for (i, (some, own)) in parts.into_iter().enumerate() {
            shared.extend(some);
            add_to(&mut change, spread.set(i), own + self.folders.packed[spread.order[i] as usize] as u64);
        }
        shared.par_sort_unstable();
        let mut set = vec![0u64; spread.words];
        for same in shared.chunk_by(|a, b| a.0 == b.0) {
            set.fill(0);
            for (_, i) in same {
                set.iter_mut().zip(spread.set(*i as usize)).for_each(|(a, b)| *a |= b);
            }
            add_to(&mut change, &set, packed(same[0].0));
        }
        let mut sum = 0i128;
        change[..count]
            .iter()
            .map(|c| {
                sum += c;
                u64::try_from(sum).unwrap_or(0)
            })
            .collect()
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
    order.par_iter().zip(&folder_spans).for_each(|(folder, span)| work.files_of(*folder).iter().for_each(|o| widen(&spans[*o as usize], *span)));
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

    // Each content counts once, and its span is wiped for the next source while it is read
    let take = |sum: &mut SourceFigures, c: u32| {
        if let Some(span) = read(spans[c as usize].swap(NEVER, Ordering::Relaxed)) {
            sum.add(index.contents.packed[c as usize], index.contents.sources.get(c as usize), span);
        }
    };
    let nothing = || SourceFigures { snapshots: vec![Figures::default(); count], ..Default::default() };
    // Sources with many snapshots would spend more on the sums than on the files if these were shared out finely
    let at_least = 1024.max(count);
    let parts: Vec<SourceFigures> = (0..order.len())
        .into_par_iter()
        .with_min_len(at_least)
        .fold(nothing, |mut sum, i| {
            let f = order[i];
            work.files_of(f).iter().for_each(|o| take(&mut sum, *o));
            sum.add(work.folders.packed[f as usize], work.folders.sources[f as usize], folder_spans[i]);
            sum
        })
        .collect();
    touched.into_iter().for_each(|c| take(&mut out, c));
    parts.iter().for_each(|part| out.join(part));

    out.snapshots.iter_mut().zip(work.held(&spread, count)).for_each(|(f, packed)| f.packed = packed);
    out
}

/// Counts bytes in every run of snapshots in a set: added where a run begins, taken off after it.
fn add_to(change: &mut [i128], set: &[u64], bytes: u64) {
    let mut before = 0;
    for (i, word) in set.iter().chain([&0]).enumerate() {
        let shifted = word << 1 | before;
        let (mut begins, mut ends) = (word & !shifted, shifted & !word);
        while begins != 0 {
            change[i * 64 + begins.trailing_zeros() as usize] += i128::from(bytes);
            begins &= begins - 1;
        }
        while ends != 0 {
            change[i * 64 + ends.trailing_zeros() as usize] -= i128::from(bytes);
            ends &= ends - 1;
        }
        before = word >> 63;
    }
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
