//! The file table of an NTFS drive, read from one end to the other. On a hard disk that takes a small part of the time that
//! going from folder to folder does. Windows lets any user do this on some drives, and only administrators on others.
//!
//! No list is made this way: before the first read of a volume Windows writes out all it holds of it, and until then the
//! drive answers no program, which took a minute on a busy disk. It is here to check the other ways against.

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::fs::FileExt;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError, mpsc};

use kopialens_index::column::NONE;
use kopialens_index::text::Texts;

use crate::list::List;
use crate::tree::put_together;
use crate::walk::{Content, Met, Part, Walk};
use crate::windows::{NOTHING_SPECIAL, seconds};

/// The part of a file's number that is its place in the table.
const PLACE: u64 = 0xFFFF_FFFF_FFFF;
/// The first records are the file system's own. The one of the topmost folder is among them.
const OWN: u64 = 24;
const TOP: u64 = 5;
const REPARSE: u32 = 0x400;
const STANDS_FOR_ANOTHER: u32 = 0x2000_0000;
const BLOCK: u64 = 4 << 20;
const READERS: usize = 4;

const STANDARD: usize = 0x10;
const MORE_RECORDS: usize = 0x20;
const FILE_NAME: usize = 0x30;
const DATA: usize = 0x80;
const REPARSE_POINT: usize = 0xC0;
/// A short name that only stands beside the real one.
const DOS_NAME: u8 = 2;

fn number<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    b.get(at..at + N).and_then(|v| v.try_into().ok()).unwrap_or([0; N])
}
fn u16_at(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes(number(b, at)) as usize
}
fn u32_at(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes(number(b, at)) as usize
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(number(b, at))
}

/// Puts the last two bytes of each sector back in their place. `false`: the record was only written in part.
fn mend(r: &mut [u8]) -> bool {
    let (at, count) = (u16_at(r, 4), u16_at(r, 6));
    if count < 2 || at + count * 2 > r.len() {
        return false;
    }
    let mark = [r[at], r[at + 1]];
    for i in 1..count {
        let end = i * 512;
        if end > r.len() || r[end - 2..end] != mark {
            return false;
        }
        (r[end - 2], r[end - 1]) = (r[at + i * 2], r[at + i * 2 + 1]);
    }
    true
}

fn attributes(r: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = u16_at(r, 0x14);
    std::iter::from_fn(move || {
        if at + 8 > r.len() || u32_at(r, at) == u32::MAX as usize {
            return None;
        }
        let length = u32_at(r, at + 4);
        let one = r.get(at..at + length).filter(|_| length >= 24)?;
        at += length;
        Some(one)
    })
}

fn value(a: &[u8]) -> &[u8] {
    let (length, at) = (u32_at(a, 0x10), u16_at(a, 0x14));
    a.get(at..at + length).unwrap_or_default()
}

/// The first cluster and the number of clusters of each piece.
fn pieces(a: &[u8]) -> Vec<(u64, u64)> {
    let (mut at, mut cluster, mut out) = (u16_at(a, 0x20), 0i64, vec![]);
    while at < a.len() && a[at] != 0 {
        let (n, m) = ((a[at] & 15) as usize, (a[at] >> 4) as usize);
        at += 1;
        if n > 8 || m > 8 || at + n + m > a.len() {
            break;
        }
        let length = (0..n).fold(0u64, |v, i| v | u64::from(a[at + i]) << (8 * i));
        let mut by = (0..m).fold(0i64, |v, i| v | i64::from(a[at + n + i]) << (8 * i));
        if m > 0 && m < 8 && a[at + n + m - 1] & 0x80 != 0 {
            by -= 1 << (8 * m);
        }
        cluster += by;
        out.push((cluster as u64, length));
        at += n + m;
    }
    out
}

/// Where the table lies.
struct Layout {
    record: usize,
    cluster: u64,
    length: u64,
    pieces: Vec<(u64, u64)>,
}

fn bad(what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, what.to_owned())
}

impl Layout {
    fn read(volume: &File) -> Result<Layout> {
        let mut boot = vec![0; 4096];
        volume.seek_read(&mut boot, 0)?;
        if &boot[3..7] != b"NTFS" {
            return Err(bad("not an NTFS drive"));
        }
        let sectors = if boot[0x0D] > 0x80 { 1 << (256 - u64::from(boot[0x0D])).min(16) } else { u64::from(boot[0x0D]) };
        let cluster = u16_at(&boot, 0x0B) as u64 * sectors;
        let size = boot[0x40] as i8;
        let record = if size < 0 { 1usize << u32::from(size.unsigned_abs()).min(16) } else { size as usize * cluster as usize };
        if cluster == 0 || !(512..=65_536).contains(&record) {
            return Err(bad("a drive with sizes nobody uses"));
        }
        let mut own = vec![0; record.max(4096)];
        volume.seek_read(&mut own, u64_at(&boot, 0x30) * cluster)?;
        own.truncate(record);
        if !mend(&mut own) {
            return Err(bad("the table's first record is damaged"));
        }
        let data = attributes(&own).find(|a| u32_at(a, 0) == DATA && a[8] != 0).ok_or_else(|| bad("the table has no place"))?;
        let mut out = Layout { record, cluster, length: u64_at(data, 0x30), pieces: pieces(data) };
        if out.known() < out.length
            && let Some(more) = attributes(&own).find(|a| u32_at(a, 0) == MORE_RECORDS)
        {
            out.read_more(volume, more)?;
        }
        if out.known() < out.length { Err(bad("parts of the table weren't found")) } else { Ok(out) }
    }

    fn known(&self) -> u64 {
        self.pieces.iter().map(|p| p.1 * self.cluster).sum()
    }

    /// The table is in so many pieces that their list goes on in other records.
    fn read_more(&mut self, volume: &File, more: &[u8]) -> Result<()> {
        let mut text = vec![];
        if more[8] == 0 {
            text = value(more).to_vec();
        } else {
            for (first, count) in pieces(more) {
                let mut part = vec![0; (count * self.cluster).min(BLOCK) as usize];
                volume.seek_read(&mut part, first * self.cluster)?;
                text.extend(part);
            }
            text.truncate(u64_at(more, 0x30) as usize);
        }
        let mut at = 0;
        while at + 26 <= text.len() && u16_at(&text, at + 4) > 0 {
            let place = u64_at(&text, at + 16) & PLACE;
            if u32_at(&text, at) == DATA && place != 0 {
                let mut offset = place * self.record as u64;
                let mut found = None;
                for (first, count) in &self.pieces {
                    if offset < count * self.cluster {
                        found = Some(first * self.cluster + offset);
                        break;
                    }
                    offset -= count * self.cluster;
                }
                let found = found.ok_or_else(|| bad("a part of the table lies where nothing is known yet"))?;
                let mut around = vec![0; self.record.max(4096) + 4096];
                volume.seek_read(&mut around, found & !4095)?;
                let inner = (found & 4095) as usize;
                let mut record = around[inner..inner + self.record].to_vec();
                if !mend(&mut record) {
                    return Err(bad("a record about the table is damaged"));
                }
                let new: Vec<(u64, u64)> = attributes(&record).filter(|a| u32_at(a, 0) == DATA && a[8] != 0).flat_map(pieces).collect();
                self.pieces.extend(new);
            }
            at += u16_at(&text, at + 4);
        }
        Ok(())
    }
}

/// What the table says of one file or folder.
#[derive(Clone, Copy, Default)]
struct About {
    place: u64,
    id: u64,
    size: Option<u64>,
    changed: i64,
    created: i64,
    attributes: u32,
    is_folder: bool,
    is_link: bool,
}

#[derive(Default)]
struct Found {
    all: Vec<About>,
    /// Each name with its file and its folder. A file can have several.
    names: Texts,
    of: Vec<(u64, u64)>,
    /// Sizes that stand in a file's further records.
    sizes: Vec<(u64, u64)>,
    links: Vec<u64>,
}

fn read_block(block: &mut [u8], first: u64, record: usize, found: &mut Found, name: &mut String) {
    for (i, r) in block.chunks_exact_mut(record).enumerate() {
        const IN_USE: usize = 1;
        const FOLDER: usize = 2;
        if &r[..4] != b"FILE" || u16_at(r, 0x16) & IN_USE == 0 || !mend(r) {
            continue;
        }
        let (own, base) = (first + i as u64, u64_at(r, 0x20) & PLACE);
        let place = if base == 0 { own } else { base };
        if place < OWN && place != TOP {
            continue;
        }
        let mut about = About { place, id: (u16_at(r, 0x10) as u64) << 48 | own, is_folder: u16_at(r, 0x16) & FOLDER != 0, ..Default::default() };
        for a in attributes(r) {
            match u32_at(a, 0) {
                STANDARD => {
                    let v = value(a);
                    (about.created, about.changed, about.attributes) = (seconds(u64_at(v, 0)), seconds(u64_at(v, 8)), u32_at(v, 32) as u32);
                }
                FILE_NAME => {
                    let v = value(a);
                    let letters = v.get(0x40).copied().unwrap_or(0) as usize;
                    if v.get(0x41).is_none_or(|kind| *kind == DOS_NAME) {
                        continue;
                    }
                    let wide = v.get(0x42..0x42 + letters * 2).unwrap_or_default().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
                    name.clear();
                    name.extend(char::decode_utf16(wide).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
                    found.names.push(name);
                    found.of.push((place, u64_at(v, 0) & PLACE));
                }
                // Only the content without a name of its own
                DATA if a[9] == 0 => {
                    let size = if a[8] == 0 { Some(u32_at(a, 0x10) as u64) } else { (u64_at(a, 0x10) == 0).then(|| u64_at(a, 0x30)) };
                    about.size = about.size.or(size);
                }
                REPARSE_POINT if a[8] == 0 => about.is_link |= u32_at(value(a), 0) as u32 & STANDS_FOR_ANOTHER != 0,
                _ => {}
            }
        }
        if base == 0 {
            found.all.push(about);
        } else {
            found.sizes.extend(about.size.map(|s| (place, s)));
            found.links.extend(about.is_link.then_some(place));
        }
    }
}

/// Reads the table of a drive (`\\.\E:`) and makes the list of its files. Fails with "access denied" where only an
/// administrator may.
pub fn read(volume: &std::ffi::OsStr, walk: &Walk) -> Result<List> {
    let volume = File::open(volume)?;
    let layout = Layout::read(&volume)?;
    let (send, get) = mpsc::sync_channel::<(u64, Vec<u8>)>(READERS * 2);
    let get = Mutex::new(get);
    let parts: Vec<Found> = std::thread::scope(|threads| -> Result<Vec<Found>> {
        let readers: Vec<_> = (0..READERS)
            .map(|_| {
                threads.spawn(|| {
                    let (mut found, mut name) = (Found::default(), String::new());
                    loop {
                        let next = get.lock().unwrap_or_else(PoisonError::into_inner).recv();
                        let Ok((first, mut block)) = next else { return found };
                        let (names, folders) = (found.of.len(), found.all.len());
                        read_block(&mut block, first, layout.record, &mut found, &mut name);
                        walk.seen.files.fetch_add((found.of.len() - names) as u64, Ordering::Relaxed);
                        walk.seen.folders.fetch_add(found.all[folders..].iter().filter(|a| a.is_folder).count() as u64, Ordering::Relaxed);
                    }
                })
            })
            .collect();
        let sent = send_blocks(&volume, &layout, send, walk);
        let found = readers.into_iter().map(|r| r.join().map_err(|_| Error::other("a thread that read the table broke off"))).collect();
        sent.and(found)
    })?;
    make(parts, (layout.length / layout.record as u64) as usize, walk)
}

fn send_blocks(volume: &File, layout: &Layout, send: mpsc::SyncSender<(u64, Vec<u8>)>, walk: &Walk) -> Result<()> {
    let mut done = 0u64;
    for (first, count) in &layout.pieces {
        let (mut at, end) = (first * layout.cluster, (first + count) * layout.cluster);
        while at < end && done < layout.length {
            if walk.stop.load(Ordering::Relaxed) {
                return Err(ErrorKind::Interrupted.into());
            }
            let mut block = vec![0; (end - at).min(BLOCK) as usize];
            let got = volume.seek_read(&mut block, at)?;
            if got == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            block.truncate(got.min((layout.length - done) as usize));
            send.send((done / layout.record as u64, block)).map_err(|_| Error::other("nobody reads the table any more"))?;
            at += got as u64;
            done += got as u64;
        }
    }
    Ok(())
}

/// Turns records into folders with their files.
fn make(mut parts: Vec<Found>, records: usize, walk: &Walk) -> Result<List> {
    let mut abouts = vec![About::default(); records.max(OWN as usize)];
    for a in parts.iter().flat_map(|p| &p.all) {
        abouts[a.place as usize] = *a;
    }
    for (place, size) in parts.iter().flat_map(|p| &p.sizes) {
        let about = &mut abouts[*place as usize];
        about.size = about.size.or(Some(*size));
    }
    parts.iter().flat_map(|p| &p.links).for_each(|place| abouts[*place as usize].is_link = true);
    let is_wanted = |a: &About| a.id != 0 && !(a.is_link && a.attributes & REPARSE != 0);

    // The numbers folders get, the topmost one first
    let (mut number, mut count) = (vec![NONE; abouts.len()], 1u32);
    number[TOP as usize] = 0;
    for (place, about) in abouts.iter().enumerate().filter(|(i, a)| a.is_folder && is_wanted(a) && *i != TOP as usize) {
        debug_assert!(about.place as usize == place);
        number[place] = count;
        count += 1;
    }
    let mut out = Part::default();
    let mut files: Vec<(u32, u32, u32)> = vec![];
    let mut first = vec![(0usize, 0usize); count as usize];
    let mut folders: Vec<(u32, u32, u64, u32, u32)> = vec![(0, NONE, TOP, 0, NONE)];
    for (p, part) in parts.iter().enumerate() {
        for (n, (place, above)) in part.of.iter().enumerate() {
            let (about, above) = (&abouts[*place as usize], number.get(*above as usize).copied().unwrap_or(NONE));
            if above == NONE || !is_wanted(about) || *place == TOP {
                continue;
            }
            if about.is_folder {
                folders.push((number[*place as usize], above, *place, p as u32, n as u32));
            } else {
                files.push((above, p as u32, n as u32));
            }
        }
    }
    files.sort_unstable();
    for (folder, p, n) in &files {
        let part = &parts[*p as usize];
        let about = &abouts[part.of[*n as usize].0 as usize];
        let at = &mut first[*folder as usize];
        if at.1 == 0 {
            at.0 = out.size.len();
        }
        at.1 += 1;
        out.names.push(part.names.get(*n as usize));
        out.size.push(about.size.unwrap_or(0));
        out.changed.push(about.changed);
        out.created.push(about.created);
        out.attributes.push(about.attributes & !NOTHING_SPECIAL);
    }
    for (number, parent, place, p, n) in &folders {
        let (about, (first, files)) = (&abouts[*place as usize], first[*number as usize]);
        out.met.push(Met { number: *number, parent: *parent, id: about.id, changed: about.changed, state: 0, content: Content::Read, first, files });
        out.folder_names.push(if *n == NONE { "" } else { parts[*p as usize].names.get(*n as usize) });
    }
    walk.seen.bytes.store(out.size.iter().sum(), Ordering::Relaxed);
    parts.clear();
    Ok(put_together(&[out], count as usize, None))
}
