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

/// Whether all of a disk is shown at a place, and not only a folder of it, which can be mounted once more elsewhere.
#[cfg(target_os = "linux")]
fn is_all_of_it(top: &Path) -> bool {
    let top = std::fs::canonicalize(top).unwrap_or_else(|_| top.to_path_buf());
    let all = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    // Spaces and the like stand there as `\040`
    let plain = |text: &str| [(r"\040", " "), (r"\011", "\t"), (r"\012", "\n"), (r"\134", r"\")].iter().fold(text.to_owned(), |t, (from, to)| t.replace(from, to));
    let mut mounts = all.lines().filter_map(|line| {
        let mut parts = line.split(' ').skip(3);
        Some((parts.next()?, parts.next()?))
    });
    // The last one lies over those before it
    mounts.rfind(|(_, at)| Path::new(&plain(at)) == top).is_none_or(|(root, _)| root == "/")
}

/// The links udev makes for each file system. A container has none of them.
#[cfg(target_os = "linux")]
fn of_drive(top: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    if !is_all_of_it(top) {
        return None;
    }
    let device = std::fs::metadata(top).ok()?.dev();
    let mut all = std::fs::read_dir("/dev/disk/by-uuid").ok()?.flatten();
    all.find(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.rdev() == device)).map(|e| e.file_name().to_string_lossy().into_owned())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn of_drive(_top: &Path) -> Option<String> {
    None
}

/// How large the volume is that a folder lies on, and what is free there, as its own file system says. A list of the computer's
/// disks can lack network folders and others, and the disk around them would answer in their place. Can wait long for a share
/// that is off.
pub fn space_of(folder: &Path) -> Option<(u64, u64)> {
    space_by_system(folder).filter(|(all, _)| *all > 0)
}

#[cfg(windows)]
fn space_by_system(folder: &Path) -> Option<(u64, u64)> {
    crate::windows::space_of(folder)
}

/// By `statfs`, since `statvfs` counts in 32 bits there.
#[cfg(target_os = "macos")]
fn space_by_system(folder: &Path) -> Option<(u64, u64)> {
    let told = rustix::fs::statfs(folder).ok()?;
    let block = u64::from(told.f_bsize);
    Some((told.f_blocks * block, told.f_bavail * block))
}

#[cfg(target_os = "linux")]
fn space_by_system(folder: &Path) -> Option<(u64, u64)> {
    let told = rustix::fs::statvfs(folder).ok()?;
    Some((told.f_blocks * told.f_frsize, told.f_bavail * told.f_frsize))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn space_by_system(_folder: &Path) -> Option<(u64, u64)> {
    None
}

/// The physical disk a folder lies on, to tell whether two drives would fail together. `None`: nobody can say.
#[cfg(windows)]
pub fn disk_of(top: &Path) -> Option<String> {
    crate::windows::disk_of(top).map(|n| n.to_string())
}

#[cfg(target_os = "macos")]
pub fn disk_of(top: &Path) -> Option<String> {
    crate::mac::disk_of(top)
}

#[cfg(target_os = "linux")]
pub fn disk_of(top: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let device = std::fs::metadata(top).ok()?.dev();
    let mut at = std::fs::canonicalize(format!("/sys/dev/block/{}:{}", rustix::fs::major(device), rustix::fs::minor(device))).ok()?;
    // An encrypted or joined volume stands on another one. Where that is several, no single disk holds it
    while let Ok(below) = std::fs::read_dir(at.join("slaves")) {
        let all: Vec<_> = below.flatten().collect();
        match &all[..] {
            [] => break,
            [one] => at = std::fs::canonicalize(one.path()).ok()?,
            _ => return None,
        }
    }
    let disk = if at.join("partition").exists() { at.parent()? } else { &at };
    disk.file_name().map(|n| n.to_string_lossy().into_owned())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn disk_of(_top: &Path) -> Option<String> {
    None
}
