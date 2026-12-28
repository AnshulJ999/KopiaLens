//! Folders as Linux hands them over. What is known of the files is asked for in the order of their numbers, which on most
//! file systems is the order on the disk.

#![allow(unsafe_code)]

use std::ffi::{CStr, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Statx, StatxFlags, open, statx};
use rustix::io::Errno;

use crate::list::ELSEWHERE;
use crate::read::{Entry, Place, plain};

#[derive(Default)]
pub struct Block {
    /// All names of a folder, each with a zero after it.
    names: Vec<u8>,
    /// Number, and where the name begins and ends.
    found: Vec<(u64, usize, usize)>,
}

fn wanted() -> StatxFlags {
    StatxFlags::BASIC_STATS | StatxFlags::BTIME
}

/// Opens a file for reading, without a note of when it was last read where that is allowed: only its owner may ask for it.
pub(crate) fn unnoted(path: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let quiet = std::fs::OpenOptions::new().read(true).custom_flags(OFlags::NOATIME.bits() as i32).open(path);
    quiet.or_else(|_| std::fs::File::open(path))
}

/// Reads and writes of this thread stand back behind those of other programs, where the disk's scheduler knows ranks.
pub(crate) fn stand_back() {
    const THIS_THREAD: libc::c_int = 1;
    /// The last place among ordinary programs.
    const LAST: libc::c_int = 2 << 13 | 7;
    // SAFETY: three numbers go in and one comes out.
    unsafe { libc::syscall(libc::SYS_ioprio_set, THIS_THREAD, 0, LAST) };
}

fn device(about: &Statx) -> (u32, u32) {
    (about.stx_dev_major, about.stx_dev_minor)
}

impl Block {
    pub fn read(&mut self, place: &Place, mut each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let folder = open(&place.path, flags | OFlags::NOATIME, Mode::empty()).or_else(|_| open(&place.path, flags, Mode::empty()))?;
        let own = match statx(&folder, c"", AtFlags::EMPTY_PATH, wanted()) {
            Ok(own) => own,
            // Old kernels, and containers that don't let the question through
            Err(Errno::NOSYS | Errno::PERM | Errno::INVAL) => return plain(&place.path, each),
            Err(e) => return Err(e.into()),
        };
        self.names.clear();
        self.found.clear();
        for entry in Dir::read_from(&folder)? {
            let entry = entry?;
            let name = entry.file_name().to_bytes_with_nul();
            if name == b".\0" || name == b"..\0" || !matches!(entry.file_type(), FileType::Directory | FileType::RegularFile | FileType::Unknown) {
                continue;
            }
            let from = self.names.len();
            self.names.extend(name);
            self.found.push((entry.ino(), from, self.names.len()));
        }
        self.found.sort_unstable();
        for (_, from, to) in &self.found {
            let Ok(name) = CStr::from_bytes_with_nul(&self.names[*from..*to]) else { continue };
            // Gone meanwhile
            let Ok(about) = statx(&folder, name, AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT, wanted()) else { continue };
            let is_folder = match FileType::from_raw_mode(about.stx_mode.into()) {
                FileType::Directory => true,
                FileType::RegularFile => false,
                _ => continue,
            };
            let text = name.to_string_lossy();
            let is_proper = matches!(text, std::borrow::Cow::Borrowed(_));
            each(Entry {
                name: &text,
                exact: (!is_proper).then(|| OsStr::from_bytes(name.to_bytes()).to_owned()),
                is_folder,
                id: about.stx_ino,
                size: about.stx_size,
                changed: about.stx_mtime.tv_sec,
                created: if about.stx_mask & StatxFlags::BTIME.bits() != 0 { about.stx_btime.tv_sec } else { 0 },
                attributes: about.stx_mode.into(),
                closed: if is_folder && device(&about) != device(&own) { ELSEWHERE } else { 0 },
            });
        }
        Ok(Some(own.stx_mtime.tv_sec))
    }
}
