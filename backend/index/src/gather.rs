//! What an index run reads from kopia: folder objects, the pieces of split objects, and stored sizes. Everything
//! is kept in the order it came and gets a number when it is first seen; [`crate::grow`] puts it in place.

use std::collections::HashMap;

use ahash::RandomState;
use hashbrown::HashTable;
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::column::{NONE, make_room};
use crate::error::{Error, Result};
use crate::model::{Ids, LINK, MODES, NO_TIME, ODD_MODE, Oddity, Summary, id_text, parse_id};
use crate::text::Texts;

/// Texts with a number each: the same text always gets the same one.
#[derive(Default)]
pub struct Words {
    pub texts: Texts,
    table: HashTable<u32>,
    hasher: RandomState,
}

impl Words {
    pub fn number(&mut self, text: &str) -> u32 {
        let hash = self.hasher.hash_one(text);
        if let Some(n) = self.table.find(hash, |n| self.texts.get(*n as usize) == text) {
            return *n;
        }
        let n = self.texts.len() as u32;
        self.texts.push(text);
        let (texts, hasher) = (&self.texts, &self.hasher);
        self.table.insert_unique(hash, n, |n| hasher.hash_one(texts.get(*n as usize)));
        n
    }
}

/// Ids with a number each. A hash is as good as random, so its first bytes say where to look.
#[derive(Default)]
pub struct Numbered {
    pub ids: Ids,
    table: HashTable<u32>,
}

fn place(letters: u8, hash: &[u8]) -> u64 {
    let start = hash.first_chunk::<8>().map_or(0, |b| u64::from_le_bytes(*b));
    start.wrapping_add(letters as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

impl Numbered {
    pub fn new(ids: Ids) -> Self {
        let mut table = HashTable::with_capacity(ids.len());
        for n in 0..ids.len() as u32 {
            let (letters, hash) = ids.parts(n as usize);
            table.insert_unique(place(letters, hash), n, |n| {
                let (letters, hash) = ids.parts(*n as usize);
                place(letters, hash)
            });
        }
        Numbered { ids, table }
    }

    pub fn find(&self, letters: u8, hash: &[u8]) -> Option<u32> {
        self.table.find(place(letters, hash), |n| self.ids.parts(*n as usize) == (letters, hash)).copied()
    }

    /// The id's number, a new one when it wasn't seen before.
    pub fn number(&mut self, letters: u8, hash: &[u8]) -> u32 {
        if let Some(n) = self.find(letters, hash) {
            return n;
        }
        let n = self.ids.len() as u32;
        make_room(&mut self.ids.hash, hash.len());
        make_room(&mut self.ids.letters, 1);
        self.ids.hash.extend_from_slice(hash);
        self.ids.letters.push(letters);
        let ids = &self.ids;
        self.table.insert_unique(place(letters, hash), n, |n| {
            let (letters, hash) = ids.parts(*n as usize);
            place(letters, hash)
        });
        n
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

/// The letters ids begin with, by code. All ids of a repository share the list.
#[derive(Default, Clone)]
pub struct Letters(pub Vec<String>);

impl Letters {
    pub fn code(&mut self, letters: &str) -> Result<u8> {
        if let Some(i) = self.0.iter().position(|l| l == letters) {
            return Ok(i as u8);
        }
        let code = u8::try_from(self.0.len()).map_err(|_| Error::Damaged("too many kinds of ids".into()))?;
        self.0.push(letters.to_owned());
        Ok(code)
    }

    pub fn get(&self, code: u8) -> &str {
        self.0.get(code as usize).map_or("", String::as_str)
    }
}

/// An entry of a folder as kopia writes it. A field that isn't here makes the whole entry an odd one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry<'a> {
    #[serde(borrow, default)]
    name: std::borrow::Cow<'a, str>,
    #[serde(borrow, default, rename = "type")]
    kind: std::borrow::Cow<'a, str>,
    #[serde(borrow)]
    mode: Option<std::borrow::Cow<'a, str>>,
    size: Option<i64>,
    #[serde(borrow)]
    mtime: Option<std::borrow::Cow<'a, str>>,
    #[serde(borrow)]
    obj: Option<std::borrow::Cow<'a, str>>,
    // Who owns a file on Linux and macOS; nothing here shows it
    #[serde(default, rename = "uid")]
    _user: serde::de::IgnoredAny,
    #[serde(default, rename = "gid")]
    _group: serde::de::IgnoredAny,
    #[serde(borrow)]
    summ: Option<Summ<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Summ<'a> {
    size: Option<i64>,
    files: Option<i64>,
    symlinks: Option<i64>,
    dirs: Option<i64>,
    #[serde(borrow, rename = "maxTime")]
    newest: Option<std::borrow::Cow<'a, str>>,
    #[serde(rename = "numFailed")]
    failed: Option<i64>,
    #[serde(borrow)]
    incomplete: Option<std::borrow::Cow<'a, str>>,
    #[serde(rename = "numIgnoredErrors")]
    ignored: Option<i64>,
    #[serde(borrow)]
    errors: Option<&'a RawValue>,
}

/// The same entry when it holds something unknown: what can be read of it.
#[derive(Deserialize)]
struct Loose {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    kind: String,
    mode: Option<String>,
    size: Option<i64>,
    mtime: Option<String>,
    obj: Option<String>,
    summ: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Listing<'a> {
    #[serde(borrow, default)]
    /// kopia writes `null` for an empty folder.
    entries: Option<Vec<Entry<'a>>>,
}

#[derive(Deserialize)]
struct Raw<'a> {
    #[serde(borrow, default)]
    entries: Option<Vec<&'a RawValue>>,
}

/// A time as kopia writes it, in nanoseconds since 1970.
pub fn time(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let number = |from: usize, to: usize| b.get(from..to)?.iter().try_fold(0i64, |n, c| c.is_ascii_digit().then(|| n * 10 + (c - b'0') as i64));
    let marks = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    if marks.iter().any(|(at, mark)| b.get(*at) != Some(mark)) {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut at = 19;
    let mut rest = 0;
    if b.get(at) == Some(&b'.') {
        let digits = b[at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        rest = number(at + 1, at + 1 + digits)? * 10i64.pow(9 - digits as u32);
        at += 1 + digits;
    }
    let shift = match b.get(at)? {
        b'Z' if b.len() == at + 1 => 0,
        sign @ (b'+' | b'-') if b.len() == at + 6 && b[at + 3] == b':' => {
            let minutes = number(at + 1, at + 3)? * 60 + number(at + 4, at + 6)?;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => return None,
    };
    // Days since 1970 in the calendar that begins its years in March, so that a leap day comes last
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let era = y.div_euclid(400);
    let in_era = y - era * 400;
    let days = era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + (153 * m + 2) / 5 + day - 1 - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - shift * 60;
    seconds.checked_mul(1_000_000_000)?.checked_add(rest)
}

/// A run of folders one thread has read, before they get their numbers.
#[derive(Default)]
pub struct Part {
    letters: Letters,
    width: usize,
    /// How many subfolders and files each folder has.
    folders: Vec<(u32, u32)>,
    subs: Vec<Row>,
    files: Vec<Row>,
    sub_names: Texts,
    file_names: Texts,
    /// The objects of subfolders and of files, `width` bytes each.
    sub_ids: Vec<u8>,
    file_ids: Vec<u8>,
    summaries: Vec<Summary>,
    troubles: Vec<(u32, String, String)>,
    odd: Vec<Oddity>,
}

struct Row {
    /// The letters of its object, or [`WITHOUT`].
    letters: u8,
    kind: u8,
    size: u64,
    time: i64,
}

/// An entry without an object of its own.
const WITHOUT: &str = "?";

fn mode_of(mode: Option<&str>) -> (u8, bool) {
    match mode {
        // An entry without a mode isn't odd, it only has none
        None => (ODD_MODE, true),
        Some(m) => MODES.iter().position(|x| *x == m).map_or((ODD_MODE, false), |i| (i as u8, true)),
    }
}

impl Part {
    pub fn folders(&self) -> usize {
        self.folders.len()
    }

    /// Reads one folder object: a line as `kopia content show` prints it. One that can't be read leaves nothing behind.
    pub fn read(&mut self, line: &str) -> Result<()> {
        let (subs, files, odd) = (self.subs.len(), self.files.len(), self.odd.len());
        let done = self.read_whole(line);
        if done.is_err() {
            self.take_back(subs, files);
            self.odd.truncate(odd);
        }
        done
    }

    fn read_whole(&mut self, line: &str) -> Result<()> {
        let (subs, files) = (self.subs.len(), self.files.len());
        match serde_json::from_str::<Listing>(line) {
            Ok(listing) => {
                for e in listing.entries.unwrap_or_default() {
                    let (mode, is_known_mode) = mode_of(e.mode.as_deref());
                    let when = e.mtime.as_deref().map(time);
                    let is_plain = is_known_mode && when != Some(None) && matches!(&*e.kind, "f" | "d" | "s");
                    let newest = e.summ.as_ref().and_then(|s| s.newest.as_deref()).map(time);
                    if !is_plain || newest == Some(None) {
                        // Kept word for word, which needs the text of the entry
                        self.take_back(subs, files);
                        return self.read_loosely(line);
                    }
                    let when = when.flatten().unwrap_or(NO_TIME);
                    if e.kind == "d" {
                        let s = e.summ.as_ref();
                        let number = |of: fn(&Summ) -> Option<i64>| s.and_then(of).unwrap_or(-1);
                        self.summaries.push(Summary {
                            size: number(|s| s.size),
                            files: number(|s| s.files),
                            symlinks: number(|s| s.symlinks),
                            dirs: number(|s| s.dirs),
                            newest: newest.flatten().unwrap_or(NO_TIME),
                            failed: number(|s| s.failed),
                            ignored: number(|s| s.ignored),
                            own_size: e.size.unwrap_or(-1),
                        });
                        let (cut_short, errors) = (s.and_then(|s| s.incomplete.as_deref()).unwrap_or(""), s.and_then(|s| s.errors).map_or("", RawValue::get));
                        if !cut_short.is_empty() || !errors.is_empty() {
                            self.troubles.push((self.subs.len() as u32, cut_short.to_owned(), errors.to_owned()));
                        }
                    }
                    self.add(&e.name, &e.kind, mode, e.size, when, e.obj.as_deref())?;
                }
            }
            // Something in it isn't known, or it isn't a folder at all; the second look tells
            Err(_) => return self.read_loosely(line),
        }
        self.folders.push(((self.subs.len() - subs) as u32, (self.files.len() - files) as u32));
        Ok(())
    }

    fn take_back(&mut self, subs: usize, files: usize) {
        self.subs.truncate(subs);
        self.files.truncate(files);
        self.sub_names.truncate(subs);
        self.file_names.truncate(files);
        self.sub_ids.truncate(subs * self.width);
        self.file_ids.truncate(files * self.width);
        self.summaries.truncate(subs);
        self.troubles.retain(|t| (t.0 as usize) < subs);
    }

    fn read_loosely(&mut self, line: &str) -> Result<()> {
        let (subs, files) = (self.subs.len(), self.files.len());
        let raw: Raw = serde_json::from_str(line)?;
        for text in raw.entries.unwrap_or_default() {
            let e: Loose = serde_json::from_str(text.get())?;
            let is_folder = e.kind == "d";
            let entry = if is_folder { self.subs.len() } else { self.files.len() } as u32;
            let (mode, is_known_mode) = mode_of(e.mode.as_deref());
            let when = e.mtime.as_deref().map(time);
            let is_strict = serde_json::from_str::<Entry>(text.get()).is_ok_and(|s| s.summ.is_none_or(|s| s.newest.as_deref().is_none_or(|t| time(t).is_some())));
            if !is_strict || !is_known_mode || when == Some(None) || !matches!(&*e.kind, "f" | "d" | "s") {
                self.odd.push(Oddity { is_folder, entry, text: text.get().to_owned() });
            }
            if is_folder {
                let s = e.summ.unwrap_or_default();
                let number = |name: &str| s[name].as_i64().unwrap_or(-1);
                self.summaries.push(Summary {
                    size: number("size"),
                    files: number("files"),
                    symlinks: number("symlinks"),
                    dirs: number("dirs"),
                    newest: s["maxTime"].as_str().and_then(time).unwrap_or(NO_TIME),
                    failed: number("numFailed"),
                    ignored: number("numIgnoredErrors"),
                    own_size: e.size.unwrap_or(-1),
                });
                let (cut_short, errors) = (s["incomplete"].as_str().unwrap_or(""), Some(&s["errors"]).filter(|e| !e.is_null()).map(ToString::to_string).unwrap_or_default());
                if !cut_short.is_empty() || !errors.is_empty() {
                    self.troubles.push((entry, cut_short.to_owned(), errors));
                }
            }
            self.add(&e.name, &e.kind, mode, e.size, when.flatten().unwrap_or(NO_TIME), e.obj.as_deref())?;
        }
        self.folders.push(((self.subs.len() - subs) as u32, (self.files.len() - files) as u32));
        Ok(())
    }

    fn add(&mut self, name: &str, kind: &str, mode: u8, size: Option<i64>, time: i64, object: Option<&str>) -> Result<()> {
        let is_folder = kind == "d";
        let ids = if is_folder { &mut self.sub_ids } else { &mut self.file_ids };
        let letters = match object.filter(|o| !o.is_empty()) {
            Some(object) => {
                let (letters, hash) = parse_id(object).ok_or_else(|| Error::Damaged(format!("an id kopia wouldn't write: {object}")))?;
                if self.width == 0 {
                    self.width = hash.len();
                }
                if hash.len() != self.width {
                    return Err(Error::Damaged("ids of different lengths".into()));
                }
                ids.extend_from_slice(&hash);
                self.letters.code(letters)?
            }
            None if self.width == 0 => return Err(Error::Damaged("a folder begins with an entry that has no object".into())),
            None => {
                ids.extend(std::iter::repeat_n(0, self.width));
                self.letters.code(WITHOUT)?
            }
        };
        let row = Row { letters, kind: mode | if kind == "s" { LINK } else { 0 }, size: size.unwrap_or(0).max(0) as u64, time };
        if is_folder {
            self.subs.push(row);
            self.sub_names.push(name);
        } else {
            self.files.push(row);
            self.file_names.push(name);
        }
        Ok(())
    }
}

/// Everything an index run has read so far.
#[derive(Default)]
pub struct Gathered {
    pub letters: Letters,
    pub names: Words,
    /// Every folder object that was read or is listed by one that was.
    pub folders: Numbered,
    /// Every file object, piece, and index content that was seen.
    pub contents: Numbered,
    /// The folder objects that were read, in this order, and where the entries of each begin.
    pub read: Vec<u32>,
    pub subs: Vec<u32>,
    pub files: Vec<u32>,
    pub sub_name: Vec<u32>,
    pub sub_folder: Vec<u32>,
    pub sub_mode: Vec<u8>,
    pub sub_time: Vec<i64>,
    /// What kopia wrote about each folder object, by its number. Every entry that points at one says the same.
    pub summaries: Vec<Summary>,
    pub file_name: Vec<u32>,
    pub file_object: Vec<u32>,
    pub file_kind: Vec<u8>,
    pub file_time: Vec<i64>,
    /// The size of each content that a file has, by its number. Pieces have none.
    pub size: Vec<u64>,
    pub troubles: Vec<(u32, String, String)>,
    pub oddities: Vec<Oddity>,
    /// The pieces of split objects, the index content first. `true`: the number is a folder's.
    pub pieces: Vec<(bool, u32, Vec<u32>)>,
    /// Whether each folder object was read.
    is_read: Vec<bool>,
}

impl Gathered {
    /// `letters` and `width` of the ids of an index that is continued, so that both speak of the same.
    pub fn new(letters: Vec<String>, width: usize) -> Self {
        let empty = || Numbered { ids: Ids { width, ..Default::default() }, table: HashTable::new() };
        Gathered { letters: Letters(letters), folders: empty(), contents: empty(), subs: vec![0], files: vec![0], ..Default::default() }
    }

    /// The number of a folder object by its id.
    pub fn folder(&mut self, id: &str) -> Result<u32> {
        let (letters, hash) = parse_id(id).ok_or_else(|| Error::Damaged(format!("an id kopia wouldn't write: {id}")))?;
        let code = self.letters.code(letters)?;
        self.fits(hash.len())?;
        Ok(self.folders.number(code, &hash))
    }

    pub fn content(&mut self, id: &str) -> Result<u32> {
        let (letters, hash) = parse_id(id).ok_or_else(|| Error::Damaged(format!("an id kopia wouldn't write: {id}")))?;
        let code = self.letters.code(letters)?;
        self.fits(hash.len())?;
        Ok(self.contents.number(code, &hash))
    }

    fn fits(&mut self, width: usize) -> Result<()> {
        if self.folders.ids.width == 0 {
            (self.folders.ids.width, self.contents.ids.width) = (width, width);
        }
        if self.folders.ids.width == width { Ok(()) } else { Err(Error::Damaged("ids of different lengths".into())) }
    }

    pub fn folder_text(&self, number: u32) -> String {
        self.folders.ids.text(number as usize, &self.letters.0)
    }

    pub fn content_text(&self, number: u32) -> String {
        self.contents.ids.text(number as usize, &self.letters.0)
    }

    pub fn summary(&self, folder: u32) -> Summary {
        self.summaries.get(folder as usize).copied().unwrap_or_default()
    }

    pub fn is_read(&self, folder: u32) -> bool {
        self.is_read.get(folder as usize).copied().unwrap_or(false)
    }

    /// Takes over what one thread read. `asked`: the folder objects it was given, in order; it may have read only the
    /// first of them. Calls `found` with every subfolder object that is listed.
    pub fn take(&mut self, asked: &[u32], part: &Part, mut found: impl FnMut(u32)) -> Result<()> {
        if part.width != 0 {
            self.fits(part.width)?;
        }
        let codes: Vec<u8> = part.letters.0.iter().map(|l| self.letters.code(l)).collect::<Result<_>>()?;
        let (first_sub, first_file) = (self.sub_name.len() as u32, self.file_name.len() as u32);
        let hash = |ids: &'_ [u8], i: usize| -> std::ops::Range<usize> {
            debug_assert!(ids.len() >= (i + 1) * part.width);
            i * part.width..(i + 1) * part.width
        };
        let (subs, files) = (part.subs.len(), part.files.len());
        make_room(&mut self.sub_name, subs);
        make_room(&mut self.sub_folder, subs);
        make_room(&mut self.sub_mode, subs);
        make_room(&mut self.sub_time, subs);
        make_room(&mut self.file_name, files);
        make_room(&mut self.file_object, files);
        make_room(&mut self.file_kind, files);
        make_room(&mut self.file_time, files);
        for (i, row) in part.subs.iter().enumerate() {
            let folder = self.folders.number(codes[row.letters as usize], &part.sub_ids[hash(&part.sub_ids, i)]);
            let name = self.names.number(part.sub_names.get(i));
            self.sub_name.push(name);
            self.sub_folder.push(folder);
            self.sub_mode.push(row.kind);
            self.sub_time.push(row.time);
            let at = folder as usize;
            if self.summaries.len() <= at {
                let more = at + 1 - self.summaries.len();
                make_room(&mut self.summaries, more);
                self.summaries.resize(at + 1, Summary::default());
            }
            if self.summaries[at] == Summary::default() {
                self.summaries[at] = part.summaries[i];
            }
            found(folder);
        }
        for (i, row) in part.files.iter().enumerate() {
            let object = self.contents.number(codes[row.letters as usize], &part.file_ids[hash(&part.file_ids, i)]);
            if self.size.len() <= object as usize {
                let more = object as usize + 1 - self.size.len();
                make_room(&mut self.size, more);
                self.size.resize(object as usize + 1, 0);
            }
            self.size[object as usize] = row.size;
            let name = self.names.number(part.file_names.get(i));
            self.file_name.push(name);
            self.file_object.push(object);
            self.file_kind.push(row.kind);
            self.file_time.push(row.time);
        }
        self.troubles.extend(part.troubles.iter().map(|(e, a, b)| (first_sub + e, a.clone(), b.clone())));
        self.oddities.extend(part.odd.iter().map(|o| Oddity { entry: o.entry + if o.is_folder { first_sub } else { first_file }, ..o.clone() }));
        for ((subs, files), folder) in part.folders.iter().zip(asked) {
            self.read.push(*folder);
            self.subs.push(self.subs.last().copied().unwrap_or(0) + subs);
            self.files.push(self.files.last().copied().unwrap_or(0) + files);
            if self.is_read.len() <= *folder as usize {
                self.is_read.resize(*folder as usize + 1, false);
            }
            self.is_read[*folder as usize] = true;
        }
        Ok(())
    }

    /// Notes the pieces of a split object, as kopia's list of them has them.
    pub fn take_pieces(&mut self, is_folder: bool, object: u32, ids: &[String]) -> Result<()> {
        let pieces = ids.iter().map(|id| self.content(id)).collect::<Result<_>>()?;
        self.pieces.push((is_folder, object, pieces));
        Ok(())
    }

    /// Whether an object is split: its id begins with an `I` for every time its list was.
    pub fn is_split(&self, ids: &Ids, number: u32) -> bool {
        self.letters.get(ids.letters[number as usize]).starts_with('I')
    }
}

/// The ids of the pieces an index content lists, as kopia prints it.
pub fn pieces(text: &str) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct List {
        #[serde(default)]
        entries: Vec<Piece>,
    }
    #[derive(Deserialize)]
    struct Piece {
        o: Option<String>,
    }
    let list: List = serde_json::from_str(text)?;
    Ok(list.entries.into_iter().filter_map(|p| p.o).filter(|o| !o.is_empty()).collect())
}

/// The stored size of every content of a repository, for when most of them will be needed.
#[derive(Default)]
pub struct AllSizes {
    letters: Letters,
    ids: Ids,
    packed: Vec<u32>,
}

impl AllSizes {
    pub fn add(&mut self, id: &str, packed: u64) {
        let Some((letters, hash)) = parse_id(id) else { return };
        if self.ids.width == 0 {
            self.ids.width = hash.len();
        }
        // An id of another length can't belong to an object of this repository
        let Ok(code) = self.letters.code(letters) else { return };
        if hash.len() == self.ids.width {
            make_room(&mut self.ids.hash, hash.len());
            make_room(&mut self.ids.letters, 1);
            make_room(&mut self.packed, 1);
            self.ids.hash.extend_from_slice(&hash);
            self.ids.letters.push(code);
            self.packed.push(u32::try_from(packed).unwrap_or(NONE - 1));
        }
    }

    pub fn len(&self) -> usize {
        self.packed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packed.is_empty()
    }
}

/// What one of kopia's index files says about a content. Several can name the same one, as when two backups stored it at
/// the same moment, one of them compressed. kopia then goes by the later record, then by one that isn't deleted, then by
/// the name of the pack, which is the order of these fields.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Record {
    when: String,
    is_there: bool,
    pack: String,
}

/// Stored sizes by content, for the ids of a run. The list of a whole repository goes past here, and only what is
/// needed is kept.
pub struct Sizes<'a> {
    letters: &'a Letters,
    contents: &'a Numbered,
    folders: &'a Numbered,
    pub of_content: Vec<u32>,
    pub of_folder: Vec<u32>,
    /// Which of them the current index holds already, so that nothing is missing without them.
    is_known: [Vec<bool>; 2],
    /// The records the sizes so far come from. One without a record comes from kopia's own list, which has chosen.
    records: [HashMap<u32, Record>; 2],
}

impl<'a> Sizes<'a> {
    pub fn of(g: &'a Gathered, base: Option<&crate::grow::Base>) -> Self {
        let known = |n: usize, has: &dyn Fn(&crate::grow::Base, u32) -> bool| (0..n as u32).map(|i| base.is_some_and(|b| has(b, i))).collect();
        Sizes {
            letters: &g.letters,
            contents: &g.contents,
            folders: &g.folders,
            of_content: vec![NONE; g.contents.len()],
            of_folder: vec![NONE; g.folders.len()],
            is_known: [known(g.contents.len(), &|b, i| b.has_content(g, i)), known(g.folders.len(), &|b, i| b.has_folder(g, i))],
            records: Default::default(),
        }
    }

    /// Asks for sizes the current index should hold but doesn't.
    pub fn ask_again(&mut self, contents: &[u32], folders: &[u32]) {
        contents.iter().for_each(|n| self.is_known[0][*n as usize] = false);
        folders.iter().for_each(|n| self.is_known[1][*n as usize] = false);
    }

    /// Takes the sizes of a whole list that was read beside the folders.
    pub fn take(&mut self, all: &AllSizes) {
        let codes: Vec<Option<u8>> = all.letters.0.iter().map(|l| self.letters.0.iter().position(|x| x == l).map(|p| p as u8)).collect();
        for (i, packed) in all.packed.iter().enumerate() {
            if let Some(code) = codes[all.ids.letters[i] as usize] {
                self.set_parts(code, &all.ids.hash[i * all.ids.width..(i + 1) * all.ids.width], *packed);
            }
        }
    }

    /// Takes a line of `kopia index inspect`: date, time, and zone of the index file and its name, the content, whether
    /// it was made or deleted, when, its pack, and its place and size in there.
    pub fn take_record(&mut self, line: &str) {
        let words: Vec<&str> = line.split_ascii_whitespace().collect();
        let [_, _, _, _, id, state, date, time, _, pack, _, .., size] = words[..] else { return };
        let (Some((letters, hash)), Ok(size)) = (parse_id(id), size.parse::<u64>()) else { return };
        let Some(code) = self.letters.0.iter().position(|l| l == letters) else { return };
        let size = u32::try_from(size).unwrap_or(NONE - 1);
        let places = [(self.contents.find(code as u8, &hash), &mut self.of_content), (self.folders.find(code as u8, &hash), &mut self.of_folder)];
        for ((n, sizes), records) in places.into_iter().zip(&mut self.records) {
            let Some(n) = n else { continue };
            let record = Record { when: format!("{date} {time}"), is_there: state != "deleted", pack: pack.to_owned() };
            let is_better = match records.get(&n) {
                Some(before) => record > *before,
                None => sizes[n as usize] == NONE,
            };
            if is_better {
                sizes[n as usize] = size;
                records.insert(n, record);
            }
        }
    }

    pub fn set(&mut self, id: &str, packed: u64) {
        let Some((letters, hash)) = parse_id(id) else { return };
        let Some(code) = self.letters.0.iter().position(|l| l == letters) else { return };
        self.set_parts(code as u8, &hash, u32::try_from(packed).unwrap_or(NONE - 1));
    }

    fn set_parts(&mut self, code: u8, hash: &[u8], packed: u32) {
        if let Some(n) = self.contents.find(code, hash) {
            self.of_content[n as usize] = packed;
        }
        if let Some(n) = self.folders.find(code, hash) {
            self.of_folder[n as usize] = packed;
        }
    }

    /// How many new contents have no size yet. Split objects have none of their own.
    pub fn missing(&self) -> usize {
        let whole = |ids: &Ids, n: usize| !self.letters.get(ids.letters[n]).starts_with(['I', '?']);
        let count = |sizes: &[u32], ids: &Ids, known: &[bool]| sizes.iter().enumerate().filter(|(n, s)| **s == NONE && !known[*n] && whole(ids, *n)).count();
        count(&self.of_content, &self.contents.ids, &self.is_known[0]) + count(&self.of_folder, &self.folders.ids, &self.is_known[1])
    }
}

impl Ids {
    pub fn parts(&self, i: usize) -> (u8, &[u8]) {
        (self.letters[i], &self.hash[i * self.width..(i + 1) * self.width])
    }

    /// The id of the content an object that isn't split lies in, and of the list of one that is.
    pub fn list_of(&self, i: usize, letters: &Letters) -> String {
        let (code, hash) = self.parts(i);
        id_text(letters.get(code).trim_start_matches('I'), hash)
    }
}
