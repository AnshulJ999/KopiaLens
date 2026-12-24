//! Saving files so that a crash, another program, or a second KopiaLens can't damage them.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::random;

const LOCK_WAIT: Duration = Duration::from_secs(10);

/// Moves `from` over `to`. On Windows that fails while a virus scanner, a backup program, or a reader has
/// either file open, so it is tried again for a few seconds.
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    if cfg!(windows) {
        for wait in [50, 100, 200, 400, 800, 1000, 1000, 1000, 1000] {
            match fs::rename(from, to) {
                // Access denied, or a sharing or lock violation
                Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => sleep(Duration::from_millis(wait)),
                done => return done,
            }
        }
    }
    fs::rename(from, to)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// Writes a whole file: readers see the old content or the new, never a part of it.
pub fn save(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = beside(path, &format!(".tmp-{}", random::hex(4)));
    let written = File::create(&draft).and_then(|mut f| f.write_all(content).and_then(|()| f.sync_all())).and_then(|()| replace(&draft, path));
    if written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    written
}

/// Keeps other processes from changing a file while this value lives. It stands in `<file>.lock`.
pub struct Lock(Option<File>);

impl Lock {
    /// Waits for whoever holds it. A lock that stays stuck must not stop settings from being saved, so after a
    /// while the work goes on without it.
    pub fn of(path: &Path) -> Lock {
        let name = beside(path, ".lock");
        if let Some(folder) = path.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let file = match OpenOptions::new().read(true).append(true).create(true).open(&name) {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("{} can't be opened ({e}); writing without the lock", name.display());
                return Lock(None);
            }
        };
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Lock(Some(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_WAIT => sleep(Duration::from_millis(50)),
                Err(e) => {
                    tracing::warn!("{} couldn't be locked ({e}); writing without the lock", name.display());
                    return Lock(None);
                }
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(file) = &self.0 {
            let _ = file.unlock();
        }
    }
}
