//! Putting a finished file in the place of another, for everything that saves files.

use std::path::Path;
use std::time::Duration;
use std::{fs, io, thread};

/// Whether Windows refused something because another program has the file open: access denied, or a sharing or lock
/// violation.
pub fn is_in_use(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// Moves `from` over `to`. On Windows that fails while a virus scanner, a backup program, or a reader has
/// either file open, so it is tried again for a few seconds.
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    if cfg!(windows) {
        for wait in [50, 100, 200, 400, 800, 1000, 1000, 1000, 1000] {
            match fs::rename(from, to) {
                Err(e) if is_in_use(&e) => thread::sleep(Duration::from_millis(wait)),
                done => return done,
            }
        }
    }
    fs::rename(from, to)
}
