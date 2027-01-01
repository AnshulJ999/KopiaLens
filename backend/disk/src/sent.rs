//! A drive's record on its way from the computer it was made on to the one that shows it.
//!
//! The sender offers its files by name and fingerprint, and only those the other side lacks are sent. Each side has a key of
//! its own, so on the way they are locked with one that is made up for this. They stand there under the same names, encrypted
//! where records are to be. A record that doesn't go on from the one that is there, since its maker began anew, is put
//! together beside it and takes its place in one step.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use kopialens_index::table::{Key, Table, copy};
use kopialens_index::{Error, Result};
use serde::{Deserialize, Serialize};

use crate::record::{FORMAT, MANIFEST, Manifest, Record, copy_record};
use crate::store::TABLES;

/// Names the files that came, as the sender knows them.
const RECEIVED: &str = "received.json";
/// Follows the folder's name while a record is put together, and while the old one goes.
const NEW: &str = "new";
const OLD: &str = "old";
/// Where a file is made ready for its way.
const OUT: &str = "out";
/// Where a record goes that nobody can read any more.
const DAMAGED: &str = "damaged";

/// One file of a record.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Part {
    /// With `/` between folders.
    pub name: String,
    /// BLAKE3 of the file as its maker has it, in hexadecimal digits: the same as long as nothing wrote it anew.
    pub hash: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Received {
    files: BTreeMap<String, String>,
}

impl Received {
    fn read(folder: &Path) -> Received {
        std::fs::read(folder.join(RECEIVED)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
    }

    fn write(&self, folder: &Path) -> Result<()> {
        kopialens_index::versions::write(&folder.join(RECEIVED), &serde_json::to_vec(self)?)
    }
}

/// Whether a name is one of a record's own: nothing else is ever written or read for another computer.
fn is_part(name: &str) -> bool {
    let is_number = |t: &str| (1..=20).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    let Some(rest) = name.strip_suffix(".parquet") else { return false };
    match rest.split('/').collect::<Vec<_>>()[..] {
        ["trees", tree, table] => is_number(tree) && TABLES.contains(&table),
        ["sums" | "hashes", number] => is_number(number),
        _ => false,
    }
}

fn name_of(file: &Path) -> String {
    file.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn beside(folder: &Path, what: &str) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{what}"));
    folder.with_file_name(name)
}

/// Whether a folder is only on its way to become a record, or isn't one any more.
pub fn is_passing(name: &str) -> bool {
    [NEW, OLD, OUT, DAMAGED].iter().any(|w| name.strip_suffix(w).is_some_and(|rest| rest.ends_with('.')))
}

/// Whether the record in a folder was made on another computer.
pub fn is_from_elsewhere(folder: &Path) -> bool {
    folder.join(RECEIVED).is_file()
}

fn clear(folder: &Path) -> Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::file(folder, e)),
        _ => Ok(()),
    }
}

/// Puts a record that is complete in the place of another. Nobody may read the old one meanwhile.
fn swap(new: &Path, folder: &Path) -> Result<()> {
    let old = beside(folder, OLD);
    clear(&old)?;
    if folder.exists() {
        std::fs::rename(folder, &old).map_err(|e| Error::file(folder, e))?;
    }
    if let Err(e) = std::fs::rename(new, folder) {
        let _ = std::fs::rename(&old, folder);
        return Err(Error::file(new, e));
    }
    let _ = clear(&old);
    Ok(())
}

/// Takes a record that can't be read out of the way. It stays beside its place until the next one goes there. Nobody may read it
/// meanwhile.
pub fn set_aside(folder: &Path) -> Result<()> {
    let to = beside(folder, DAMAGED);
    clear(&to)?;
    std::fs::rename(folder, &to).map_err(|e| Error::file(folder, e))
}

/// Brings a copy of a record beside its place, if all of it can be read. Whether it is ready for [`put_back`].
pub fn fetch_copy(copy: &Path, folder: &Path, key: Option<Key>) -> Result<bool> {
    let new = beside(folder, NEW);
    clear(&new)?;
    copy_record(copy, &new)?;
    let is_good = Record::open(&new, key)?.is_some_and(|r| r.is_readable());
    if !is_good {
        clear(&new)?;
    }
    Ok(is_good)
}

/// Puts what [`fetch_copy`] brought in the place of a record that can't be read.
pub fn put_back(folder: &Path) -> Result<()> {
    set_aside(folder)?;
    std::fs::rename(beside(folder, NEW), folder).map_err(|e| Error::file(folder, e))
}

/// What tells one state of a record from another: where it began, how often it changed, and which files it has.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stamp {
    pub origin: String,
    pub generation: u64,
    pub files: String,
}

fn stamp<'a>(manifest: &Manifest, names: impl Iterator<Item = &'a str>) -> Stamp {
    let mut names: Vec<&str> = names.collect();
    names.sort_unstable();
    Stamp { origin: manifest.origin().to_owned(), generation: manifest.generation, files: blake3::hash(names.join("\n").as_bytes()).to_hex()[..16].to_owned() }
}

/// The state of a record that was made here.
pub fn stamp_here(folder: &Path) -> Result<Option<Stamp>> {
    let Some(manifest) = Manifest::read(folder)? else { return Ok(None) };
    let names: Vec<String> = manifest.files(folder).iter().map(|f| name_of(f)).collect();
    Ok(Some(stamp(&manifest, names.iter().map(String::as_str))))
}

/// The state of a record as its maker had it when it came.
pub fn stamp_received(folder: &Path) -> Option<Stamp> {
    let manifest = Manifest::read(folder).ok().flatten()?;
    Some(stamp(&manifest, Received::read(folder).files.keys().map(String::as_str)))
}

/// A record as it is offered: its manifest, and every file that belongs to it.
pub fn offer(folder: &Path) -> Result<(Vec<u8>, Vec<Part>)> {
    let path = folder.join(MANIFEST);
    let text = std::fs::read(&path).map_err(|e| Error::file(&path, e))?;
    let manifest: Manifest = serde_json::from_slice(&text)?;
    let part = |file: PathBuf| {
        let content = std::fs::read(folder.join(&file)).map_err(|e| Error::file(&file, e))?;
        Ok(Part { name: name_of(&file), hash: blake3::hash(&content).to_hex().to_string() })
    };
    Ok((text, manifest.files(folder).into_iter().map(part).collect::<Result<_>>()?))
}

/// A record that is coming in.
pub struct Incoming {
    folder: PathBuf,
    /// Where its files go: the record's own folder, or one beside it.
    into: PathBuf,
    manifest: Manifest,
    parts: Vec<Part>,
    /// Its files are locked with this one on their way.
    once: Key,
    key: Option<Key>,
    received: Received,
}

impl Incoming {
    /// `key`: the record is to stand encrypted with it.
    pub fn begin(folder: &Path, manifest: &[u8], parts: Vec<Part>, once: Key, key: Option<Key>) -> Result<Incoming> {
        let mut manifest: Manifest = serde_json::from_slice(manifest)?;
        if manifest.format != FORMAT {
            return Err(Error::Format { found: manifest.format, expected: FORMAT });
        }
        let offered: HashSet<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        let is_whole = manifest.tables().iter().all(|f| offered.contains(name_of(f).as_str()));
        if !is_whole || !parts.iter().all(|p| is_part(&p.name)) {
            return Err(Error::Damaged("what was offered isn't a drive's list".into()));
        }
        manifest.encrypted = key.is_some();
        let goes_on = |place: &Path| {
            let known = Received::read(place);
            let is_same = parts.iter().all(|p| known.files.get(&p.name).is_none_or(|h| *h == p.hash));
            is_same.then_some(known)
        };
        let is_alike = |place: &Path| match Manifest::read(place) {
            Ok(Some(there)) => there.origin() == manifest.origin() && there.encrypted == manifest.encrypted,
            Ok(None) => true,
            Err(_) => false,
        };
        // The manifest of one that is put together comes last, so its files alone have to tell how they stand
        let new = beside(folder, NEW);
        let is_sealed_alike = |known: &Received| {
            let some = known.files.keys().map(|n| new.join(n)).find(|f| f.is_file());
            some.is_none_or(|f| kopialens_index::table::is_encrypted(&f).is_ok_and(|e| e == manifest.encrypted))
        };
        let (into, received) = match goes_on(folder).filter(|_| is_alike(folder)) {
            Some(known) => (folder.to_path_buf(), known),
            None => match goes_on(&new).filter(is_sealed_alike) {
                Some(known) => (new, known),
                None => {
                    clear(&new)?;
                    (new, Received::default())
                }
            },
        };
        std::fs::create_dir_all(&into).map_err(|e| Error::file(&into, e))?;
        Ok(Incoming { folder: folder.to_path_buf(), into, manifest, parts, once, key, received })
    }

    /// The files that still have to be sent.
    pub fn missing(&self) -> Vec<&Part> {
        self.parts.iter().filter(|p| self.received.files.get(&p.name) != Some(&p.hash) || !self.into.join(&p.name).is_file()).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.parts.iter().any(|p| p.name == name)
    }

    /// Takes one file in. Where records are encrypted, it never touches the disk in the clear.
    pub fn take(&mut self, name: &str, content: Vec<u8>) -> Result<()> {
        let part = self.parts.iter().find(|p| p.name == name).ok_or_else(|| Error::Damaged(format!("{name} wasn't offered")))?.clone();
        // One that was changed on its way can't be opened
        put(&self.into.join(&part.name), content, Some(&self.once), self.key.as_ref())?;
        self.received.files.insert(part.name, part.hash);
        self.received.write(&self.into)
    }

    /// Makes it the record of the drive. Nobody may read the one before meanwhile.
    pub fn finish(mut self) -> Result<()> {
        let now = if self.into == self.folder { Manifest::read(&self.folder)? } else { None };
        if !self.missing().is_empty() || now.is_some_and(|m| m.encrypted != self.manifest.encrypted) {
            return Err(Error::Damaged("some files of the list are still missing".into()));
        }
        let wanted: HashSet<&str> = self.parts.iter().map(|p| p.name.as_str()).collect();
        let gone: Vec<String> = self.received.files.keys().filter(|n| !wanted.contains(n.as_str())).cloned().collect();
        self.received.files.retain(|n, _| wanted.contains(n.as_str()));
        kopialens_index::versions::write(&self.into.join(MANIFEST), &serde_json::to_vec_pretty(&self.manifest)?)?;
        self.received.write(&self.into)?;
        if self.into != self.folder {
            return swap(&self.into, &self.folder);
        }
        for file in gone.iter().filter(|n| is_part(n)).map(|n| self.folder.join(n)) {
            let _ = std::fs::remove_file(&file);
            // Only an empty one goes
            let _ = file.parent().map(std::fs::remove_dir);
        }
        Ok(())
    }
}

/// Writes a table under a name, taking `from` off and putting `to` on.
fn put(file: &Path, content: Vec<u8>, from: Option<&Key>, to: Option<&Key>) -> Result<()> {
    let folder = file.parent().unwrap_or(file);
    std::fs::create_dir_all(folder).map_err(|e| Error::file(folder, e))?;
    let part = file.with_extension("part");
    copy(&Table::of_bytes(content, file, from)?, &part, to)?;
    std::fs::rename(&part, file).map_err(|e| Error::file(file, e))
}

/// Writes a record that came from elsewhere once more, encrypted or not, with all its names as they are, so that its maker can
/// go on sending only what is new. Nobody may read it meanwhile.
pub fn reseal(folder: &Path, key: &Key, encrypted: bool) -> Result<()> {
    write_anew(folder, key, encrypted.then_some(key))
}

/// Locks an encrypted record with another key. `before`: the keys it can be locked with now. Nobody may read it meanwhile.
pub fn lock_anew(folder: &Path, before: &[Key], key: &Key) -> Result<()> {
    let first = Manifest::read(folder)?.ok_or(Error::NoIndex)?.tables().into_iter().next().ok_or(Error::NoIndex)?;
    let opens = |k: &Key| Table::open(&folder.join(&first), Some(k)).is_ok();
    // One that broke off half-way through several records has done some of them
    if opens(key) {
        return Ok(());
    }
    write_anew(folder, before.iter().find(|k| opens(k)).ok_or(Error::Locked)?, Some(key))
}

fn write_anew(folder: &Path, from: &Key, to_key: Option<&Key>) -> Result<()> {
    let mut manifest = Manifest::read(folder)?.ok_or(Error::NoIndex)?;
    let (new, received) = (beside(folder, NEW), is_from_elsewhere(folder).then(|| Received::read(folder)));
    clear(&new)?;
    for file in manifest.files(folder) {
        let to = new.join(&file);
        let parent = to.parent().unwrap_or(&new);
        std::fs::create_dir_all(parent).map_err(|e| Error::file(parent, e))?;
        copy(&Table::open(&folder.join(&file), Some(from))?, &to, to_key)?;
    }
    manifest.encrypted = to_key.is_some();
    received.map_or(Ok(()), |r| r.write(&new))?;
    kopialens_index::versions::write(&new.join(MANIFEST), &serde_json::to_vec_pretty(&manifest)?)?;
    swap(&new, folder)
}

// ---- back to the computer it came from, when that lost its own

/// What a record that is given back consists of.
pub fn names(folder: &Path) -> Result<(Vec<u8>, Vec<String>)> {
    let mut manifest = Manifest::read(folder)?.ok_or(Error::NoIndex)?;
    manifest.encrypted = false;
    Ok((serde_json::to_vec(&manifest)?, manifest.files(folder).iter().map(|f| name_of(f)).collect()))
}

/// One file of a record, locked with a key that is only for its way, so that it lies nowhere in the clear.
pub fn for_the_way(folder: &Path, name: &str, key: Option<&Key>, once: &Key) -> Result<Vec<u8>> {
    if !is_part(name) {
        return Err(Error::Damaged(format!("{name} isn't part of a list")));
    }
    let out = beside(folder, OUT);
    std::fs::create_dir_all(&out).map_err(|e| Error::file(&out, e))?;
    let file = out.join(format!("{}.parquet", blake3::hash(name.as_bytes()).to_hex()));
    let content = copy(&Table::open(&folder.join(name), key)?, &file, Some(once)).and_then(|_| std::fs::read(&file).map_err(|e| Error::file(&file, e)));
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&out);
    content
}

/// A record that is put together again on the computer it came from.
pub struct Returning {
    folder: PathBuf,
    new: PathBuf,
    key: Option<Key>,
}

impl Returning {
    /// `key`: the record is to stand encrypted with it.
    pub fn begin(folder: &Path, key: Option<Key>) -> Result<Returning> {
        let new = beside(folder, NEW);
        clear(&new)?;
        std::fs::create_dir_all(&new).map_err(|e| Error::file(&new, e))?;
        Ok(Returning { folder: folder.to_path_buf(), new, key })
    }

    pub fn take(&self, name: &str, content: Vec<u8>, once: &Key) -> Result<()> {
        if !is_part(name) {
            return Err(Error::Damaged(format!("{name} isn't part of a list")));
        }
        put(&self.new.join(name), content, Some(once), self.key.as_ref())
    }

    pub fn finish(self, manifest: &[u8]) -> Result<()> {
        let mut manifest: Manifest = serde_json::from_slice(manifest)?;
        if manifest.format != FORMAT {
            return Err(Error::Format { found: manifest.format, expected: FORMAT });
        }
        manifest.encrypted = self.key.is_some();
        kopialens_index::versions::write(&self.new.join(MANIFEST), &serde_json::to_vec_pretty(&manifest)?)?;
        swap(&self.new, &self.folder)
    }
}
