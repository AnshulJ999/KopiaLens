//! Folders as Linux hands them over. What is known of the files is asked for in the order of their numbers, which on most
//! file systems is the order on the disk.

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

fn device(about: &Statx) -> (u32, u32) {
    (about.stx_dev_major, about.stx_dev_minor)
}

impl Block {
    pub fn read(&mut self, place: &Place, mut each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
        let folder = open(&place.path, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?;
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
