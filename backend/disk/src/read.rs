//! What one folder holds.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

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
    pub attributes: u32,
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
}

impl Reader {
    /// Hands over all that is in a folder. The result is the folder's own date, where the system tells it on the way.
    pub fn read(&mut self, place: &Place, each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
        #[cfg(windows)]
        return self.inner.read(place, each);
        #[cfg(not(windows))]
        plain(&place.path, each)
    }
}

/// The same through the standard library, for any system.
pub fn plain(path: &std::path::Path, mut each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
    let seconds = |t: io::Result<std::time::SystemTime>| match t.map(|t| t.duration_since(std::time::UNIX_EPOCH)) {
        Ok(Ok(after)) => after.as_secs() as i64,
        Ok(Err(before)) => -(before.duration().as_secs_f64().ceil() as i64),
        Err(_) => 0,
    };
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let Ok(about) = entry.metadata() else { continue };
        if about.is_symlink() || !about.is_dir() && !about.is_file() {
            continue;
        }
        let (os, name) = (entry.file_name(), entry.file_name().to_string_lossy().into_owned());
        let exact = os.to_str().is_none().then_some(os);
        #[cfg(unix)]
        let (id, attributes) = (std::os::unix::fs::MetadataExt::ino(&about), std::os::unix::fs::MetadataExt::mode(&about));
        #[cfg(windows)]
        let (id, attributes) = (0, std::os::windows::fs::MetadataExt::file_attributes(&about));
        each(Entry { name: &name, exact, is_folder: about.is_dir(), id, size: about.len(), changed: seconds(about.modified()), created: seconds(about.created()), attributes });
    }
    Ok(std::fs::metadata(path).ok().map(|m| seconds(m.modified())))
}
