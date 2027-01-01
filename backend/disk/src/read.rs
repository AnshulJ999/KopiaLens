//! What one folder holds.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// Set for a file or folder whose content lies in the cloud only: reading it would download it.
pub const ONLY_IN_CLOUD: u32 = 0x0040_0000;
/// Set on a Mac for a file with more than one name: when it is written to, the system tells of one of its folders only.
pub const SEVERAL_NAMES: u32 = 0x2000_0000;

/// Something in a folder. Links are left out: what they point at is listed where it lies.
pub struct Entry<'a> {
    pub name: &'a str,
    /// The name as the system has it, where that isn't proper text.
    pub exact: Option<OsString>,
    pub is_folder: bool,
    /// The number the file system knows it by, 0 where there is none.
    pub id: u64,
    pub size: u64,
    /// Seconds since 1970, UTC.
    pub changed: i64,
    pub created: i64,
    /// Windows' own, or the mode of a file elsewhere, and [`ONLY_IN_CLOUD`] on every system.
    pub attributes: u32,
    /// Of a folder that isn't to be entered: why, as in [`crate::list::Folders::state`]. Otherwise 0.
    pub closed: u8,
}

/// A folder to read.
#[derive(Clone)]
pub struct Place {
    pub path: PathBuf,
    pub id: u64,
    /// Its path holds a name that isn't proper text, so only the number finds it.
    pub is_odd: bool,
}

/// Reads folders one after another, with one block of memory for all of them.
#[derive(Default)]
pub struct Reader {
    #[cfg(windows)]
    inner: crate::windows::Block,
    #[cfg(target_os = "macos")]
    inner: crate::mac::Block,
    #[cfg(target_os = "linux")]
    inner: crate::linux::Block,
}

impl Reader {
    /// Hands over all that is in a folder. The result is the folder's own date, where the system tells it on the way.
    pub fn read(&mut self, place: &Place, each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        return self.inner.read(place, each);
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        plain(&place.path, each)
    }
}

/// The number of a folder that is given by its path.
#[cfg(windows)]
pub use crate::windows::id_of;
#[cfg(unix)]
pub fn id_of(path: &Path) -> io::Result<u64> {
    std::fs::metadata(path).map(|m| std::os::unix::fs::MetadataExt::ino(&m))
}

pub(crate) fn seconds(time: io::Result<std::time::SystemTime>) -> i64 {
    match time.map(|t| t.duration_since(std::time::UNIX_EPOCH)) {
        Ok(Ok(after)) => after.as_secs() as i64,
        Ok(Err(before)) => -(before.duration().as_secs_f64().ceil() as i64),
        Err(_) => 0,
    }
}

/// The same through the standard library, for any system.
pub fn plain(path: &Path, mut each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let own = std::fs::metadata(path)?;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let Ok(about) = entry.metadata() else { continue };
        if about.is_symlink() || !about.is_dir() && !about.is_file() {
            continue;
        }
        let os = entry.file_name();
        let (name, is_proper) = (os.to_string_lossy().into_owned(), os.to_str().is_some());
        #[cfg(unix)]
        let (id, attributes, closed) = (about.ino(), about.mode(), if about.is_dir() && about.dev() != own.dev() { crate::list::ELSEWHERE } else { 0 });
        #[cfg(windows)]
        let (id, attributes, closed) = (0, std::os::windows::fs::MetadataExt::file_attributes(&about), 0);
        each(Entry {
            name: &name,
            exact: (!is_proper).then_some(os),
            is_folder: about.is_dir(),
            id,
            size: about.len(),
            changed: seconds(about.modified()),
            created: seconds(about.created()),
            attributes,
            closed,
        });
    }
    Ok(Some(seconds(own.modified())))
}
