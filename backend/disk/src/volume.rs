//! What a drive is known by, whatever letter or folder it is shown under.

use std::path::Path;

/// A short text for a folder that has no better number: always the same for the same path.
fn of_path(top: &Path) -> String {
    format!("path-{}", &blake3::hash(top.to_string_lossy().as_bytes()).to_hex()[..12])
}

/// `is_whole`: the top of the list is the top of a drive. A folder on one is known by its path.
pub fn number_of(top: &Path, is_whole: bool) -> String {
    let own = if is_whole { of_drive(top) } else { None };
    own.unwrap_or_else(|| of_path(top))
}

#[cfg(windows)]
fn of_drive(top: &Path) -> Option<String> {
    crate::windows::serial_of(top).filter(|s| *s != 0).map(|s| format!("{s:08x}"))
}

#[cfg(target_os = "macos")]
fn of_drive(top: &Path) -> Option<String> {
    crate::mac::volume_of(top)
}

/// The links udev makes for each file system. A container has none of them.
#[cfg(target_os = "linux")]
fn of_drive(top: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let device = std::fs::metadata(top).ok()?.dev();
    let mut all = std::fs::read_dir("/dev/disk/by-uuid").ok()?.flatten();
    all.find(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.rdev() == device)).map(|e| e.file_name().to_string_lossy().into_owned())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn of_drive(_top: &Path) -> Option<String> {
    None
}
