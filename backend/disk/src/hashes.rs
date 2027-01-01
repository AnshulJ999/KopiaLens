//! Fingerprints of files. Each belongs to one version of a file, that is its path, size, and date, as in kopia: as long as
//! these stay the same, the file isn't read again.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use ahash::AHashSet;
use arrow_array::types::{UInt8Type, UInt32Type, UInt64Type};
use kopialens_index::table::{Key, Table, Written, copy, fixed, write};
use kopialens_index::{Error, Result};
use sha1::{Digest, Sha1};

/// The first half of a hash is plenty to tell whether a file is the same.
pub const WIDTH: usize = 16;
pub type Value = [u8; WIDTH];

/// How a fingerprint is worked out. The best one to have comes first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Kind {
    Blake3 = 1,
    Sha1 = 2,
    /// Of the SHA-1 of each piece of 10 MiB, as Backblaze keeps them for large files.
    Sha1OfPieces = 3,
}

impl Kind {
    fn of(number: u8) -> Option<Kind> {
        [Kind::Blake3, Kind::Sha1, Kind::Sha1OfPieces].into_iter().find(|k| *k as u8 == number)
    }
}

pub(crate) const PIECE: usize = 10 << 20;
const ROOM: usize = 1 << 20;

/// The number of one version of a file. `way`: the names that lead to it.
pub fn version<'a>(way: impl IntoIterator<Item = &'a str>, size: u64, changed: i64) -> u64 {
    let mut all = blake3::Hasher::new();
    for name in way {
        all.update(name.as_bytes());
        all.update(b"/");
    }
    all.update(&size.to_le_bytes());
    all.update(&changed.to_le_bytes());
    let mut first = [0; 8];
    first.copy_from_slice(&all.finalize().as_bytes()[..8]);
    u64::from_le_bytes(first)
}

fn short(hash: &[u8]) -> Value {
    let mut out = [0; WIDTH];
    out.copy_from_slice(&hash[..WIDTH]);
    out
}

/// One fingerprint of the pieces' own.
pub fn of_pieces<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> Value {
    let mut all = blake3::Hasher::new();
    pieces.into_iter().for_each(|p| {
        all.update(p);
    });
    short(all.finalize().as_bytes())
}

pub fn of_sha1(whole: &[u8; 20]) -> Value {
    short(whole)
}

/// Opens a file for reading all of it, and never downloads it. Where the system lets us, it doesn't note that the file was read.
pub fn open(path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const ONE_AFTER_ANOTHER: u32 = 0x0800_0000;
        const DONT_DOWNLOAD: u32 = 0x0010_0000;
        const READ: u32 = 0x8000_0000;
        let path = crate::windows::long(path);
        crate::windows::unnoted(|more| std::fs::OpenOptions::new().access_mode(READ | more).share_mode(7).custom_flags(ONE_AFTER_ANOTHER | DONT_DOWNLOAD).open(&path))
    }
    #[cfg(target_os = "linux")]
    return crate::linux::unnoted(path);
    #[cfg(not(any(windows, target_os = "linux")))]
    File::open(path)
}

/// Fills a block as far as the file goes.
fn fill(file: &mut File, room: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < room.len() {
        match file.read(&mut room[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

/// Reads a file to its end. `seen` hears of the bytes of each block.
pub fn of_file(file: &mut File, kind: Kind, room: &mut Vec<u8>, mut seen: impl FnMut(u64)) -> io::Result<Value> {
    room.resize(ROOM, 0);
    let (mut blake, mut sha, mut in_piece, mut pieces) = (blake3::Hasher::new(), Sha1::new(), 0usize, vec![]);
    loop {
        let most = if kind == Kind::Sha1OfPieces { ROOM.min(PIECE - in_piece) } else { ROOM };
        let got = fill(file, &mut room[..most])?;
        seen(got as u64);
        if kind == Kind::Blake3 {
            blake.update(&room[..got]);
        } else {
            sha.update(&room[..got]);
        }
        in_piece += got;
        if kind == Kind::Sha1OfPieces && (in_piece == PIECE || got < most && in_piece > 0) {
            pieces.push(sha.finalize_reset());
            in_piece = 0;
        }
        if got < most {
            break;
        }
    }
    Ok(match kind {
        Kind::Blake3 => short(blake.finalize().as_bytes()),
        Kind::Sha1 => short(&sha.finalize()),
        Kind::Sha1OfPieces => of_pieces(pieces.iter().map(|p| p.as_slice())),
    })
}

/// Fingerprints by the version they belong to, sorted.
#[derive(Default, Clone)]
pub struct Prints {
    version: Vec<u64>,
    kind: Vec<u8>,
    value: Vec<u8>,
    /// When the file was read, or its backup was made: seconds since 1970.
    at: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Print {
    pub version: u64,
    pub kind: Kind,
    pub value: Value,
    pub at: u32,
}

impl Prints {
    /// Of several for the same version and kind, the last one counts.
    pub fn new(mut all: Vec<Print>) -> Prints {
        all.reverse();
        all.sort_by_key(|p| (p.version, p.kind));
        all.dedup_by_key(|p| (p.version, p.kind));
        Prints {
            version: all.iter().map(|p| p.version).collect(),
            kind: all.iter().map(|p| p.kind as u8).collect(),
            value: all.iter().flat_map(|p| p.value).collect(),
            at: all.iter().map(|p| p.at).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.version.len()
    }

    pub fn is_empty(&self) -> bool {
        self.version.is_empty()
    }

    fn print(&self, i: usize) -> Option<Print> {
        let kind = Kind::of(self.kind[i])?;
        Some(Print { version: self.version[i], kind, value: short(&self.value[i * WIDTH..]), at: self.at[i] })
    }

    /// The best fingerprint of a version.
    pub fn get(&self, version: u64) -> Option<Print> {
        let i = self.version.partition_point(|v| *v < version);
        (self.version.get(i) == Some(&version)).then(|| self.print(i)).flatten()
    }

    pub fn all(&self) -> impl Iterator<Item = Print> + '_ {
        (0..self.len()).filter_map(|i| self.print(i))
    }
}

/// Where they are kept: in some files, of which a later one counts more.
pub struct Store {
    folder: PathBuf,
    key: Option<Key>,
}

/// From this many files on, one is made of all.
const MOST_FILES: usize = 12;

impl Store {
    pub fn new(record: &Path, key: Option<Key>) -> Store {
        Store { folder: record.join("hashes"), key }
    }

    fn files(&self) -> Vec<(u64, PathBuf)> {
        let number = |p: &Path| p.file_stem()?.to_str()?.parse().ok();
        let all = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "parquet"));
        let mut out: Vec<(u64, PathBuf)> = all.filter_map(|p| Some((number(&p)?, p))).collect();
        out.sort_unstable();
        out
    }

    pub fn bytes(&self) -> u64 {
        self.files().iter().filter_map(|f| f.1.metadata().ok()).map(|m| m.len()).sum()
    }

    fn read(&self, path: &Path, out: &mut Vec<Print>) -> Result<()> {
        let table = Table::open(path, self.key.as_ref())?;
        let (version, kind, at) = (table.numbers::<UInt64Type>("version", 0)?, table.numbers::<UInt8Type>("kind", 0)?, table.numbers::<UInt32Type>("at", 0)?);
        let values = table.scan(&["value"], |b| Ok(fixed(b, "value")?.iter().flat_map(|v| v.map_or([0; WIDTH], short)).collect::<Vec<u8>>()))?.concat();
        let all = Prints { version, kind, value: values, at };
        if all.value.len() != all.len() * WIDTH {
            return Err(Error::Damaged(format!("{} holds fingerprints of another length", path.display())));
        }
        out.extend(all.all());
        Ok(())
    }

    /// All there are. What a damaged file held counts as missing, so that it is made again.
    fn read_all(&self, files: &[(u64, PathBuf)]) -> Result<Vec<Print>> {
        let mut all = vec![];
        for (_, file) in files {
            match self.read(file, &mut all) {
                Err(e) if e.is_damage() => tracing::warn!("some fingerprints can't be read and are made again: {e}"),
                other => other?,
            }
        }
        Ok(all)
    }

    pub fn load(&self) -> Result<Prints> {
        Ok(Prints::new(self.read_all(&self.files())?))
    }

    fn save(&self, prints: &Prints, number: u64) -> Result<()> {
        std::fs::create_dir_all(&self.folder).map_err(|e| Error::file(&self.folder, e))?;
        let (file, new) = (self.folder.join(format!("{number}.parquet")), self.folder.join(format!("{number}.new")));
        let columns = [
            Written::u64s("version", |i| prints.version[i]),
            Written::u8s("kind", |i| prints.kind[i]),
            Written::ids("value", &prints.value, WIDTH),
            Written::u32s("at", |i| prints.at[i]),
        ];
        write(&new, prints.len(), &columns, self.key.as_ref())?;
        std::fs::rename(&new, &file).map_err(|e| Error::file(&file, e))
    }

    pub fn add(&self, prints: Vec<Print>) -> Result<()> {
        if prints.is_empty() {
            return Ok(());
        }
        let next = self.files().last().map_or(1, |f| f.0 + 1);
        self.save(&Prints::new(prints), next)
    }

    /// Makes one file of many, and lets go of versions that nobody needs. `needed`: worked out only when there is a reason.
    pub fn tidy(&self, needed: impl FnOnce() -> Result<AHashSet<u64>>) -> Result<()> {
        let files = self.files();
        if files.len() < MOST_FILES {
            return Ok(());
        }
        let (needed, mut all) = (needed()?, self.read_all(&files)?);
        all.retain(|p| needed.contains(&p.version));
        self.save(&Prints::new(all), files.last().map_or(1, |f| f.0 + 1))?;
        for (_, old) in files {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }

    /// Writes all of them once more, encrypted or not.
    pub fn reseal(&self, key: &Key, encrypted: bool) -> Result<()> {
        for (_, file) in self.files() {
            if kopialens_index::table::is_encrypted(&file)? != encrypted {
                let new = file.with_extension("new");
                copy(&Table::open(&file, Some(key))?, &new, encrypted.then_some(key))?;
                std::fs::rename(&new, &file).map_err(|e| Error::file(&file, e))?;
            }
        }
        Ok(())
    }
}
