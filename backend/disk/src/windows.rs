//! Folders in large blocks and the journal of changes, both as Windows hands them to any user.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::{OsStr, OsString, c_void};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};

use ahash::AHashSet;
use rayon::prelude::*;
use windows_sys::Wdk::Storage::FileSystem::{FileHardLinkInformation, NtQueryInformationFile};
use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_TRAVERSE,
    FILE_WRITE_ATTRIBUTES, FileBasicInfo, FileIdBothDirectoryInfo, FileIdType, GetDiskFreeSpaceExW, GetFileInformationByHandleEx, OpenFileById, SYNCHRONIZE,
    SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK};
use windows_sys::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, IOCTL_STORAGE_GET_DEVICE_NUMBER, USN_REASON_CLOSE};

use crate::read::{Entry, Place, plain};

const FOLDER: u32 = 0x10;
/// Says that a file has no other attribute.
pub(crate) const NOTHING_SPECIAL: u32 = 0x80;
const REPARSE: u32 = 0x400;
/// Set in the tag of every reparse point that stands for another place: links, junctions, mounted drives.
const STANDS_FOR_ANOTHER: u32 = 0x2000_0000;
const SHARE_ALL: u32 = 7;
/// A block of 64 KB is the most a network share answers with.
const BLOCK: usize = 64 << 10;
const JOURNAL_BLOCK: usize = 1 << 20;

/// How large a folder's volume is, and what this user may still write there.
pub fn space_of(folder: &Path) -> Option<(u64, u64)> {
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([u16::from(b'\\'), 0]).collect();
    let (mut free, mut all) = (0, 0);
    // SAFETY: the path ends with a zero, and both numbers live through the call
    let is_told = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &raw mut free, &raw mut all, std::ptr::null_mut()) };
    (is_told != 0).then_some((all, free))
}

fn number<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    b.get(at..at + N).and_then(|v| v.try_into().ok()).unwrap_or([0; N])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(number(b, at))
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(number(b, at))
}

/// Windows counts in steps of 100 ns since 1601.
pub(crate) fn seconds(time: u64) -> i64 {
    (time / 10_000_000) as i64 - 11_644_473_600
}

/// The path in the form that has no limit on its length.
pub(crate) fn long(path: &Path) -> PathBuf {
    let text: Vec<u16> = path.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect();
    let starts = |with: &str| text.len() >= with.len() && with.encode_utf16().zip(&text).all(|(a, b)| a == *b);
    if starts(r"\\?\") || starts(r"\\.\") {
        return path.to_path_buf();
    }
    let (prefix, rest) = if starts(r"\\") { (r"\\?\UNC\", &text[2..]) } else { (r"\\?\", &text[..]) };
    let mut out = OsString::from(prefix);
    out.push(OsString::from_wide(rest));
    out.into()
}

/// Whether Windows notes when something was last read. These notes are writes: on a hard disk, those for all of its folders
/// keep it busy for longer than reading them.
fn notes_reading() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    static NOTES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *NOTES.get_or_init(|| {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name) = (wide(r"SYSTEM\CurrentControlSet\Control\FileSystem"), wide("NtfsDisableLastAccessUpdate"));
        let (mut value, mut size) = (0u32, 4u32);
        // SAFETY: both texts end with a zero, and the answer has the size it is said to have.
        let failed = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut size) };
        failed != 0 || value & 1 == 0
    })
}

/// Opens something for reading so that Windows doesn't note it, where that is allowed. `open` gets the access that takes.
pub(crate) fn unnoted(open: impl Fn(u32) -> io::Result<File>) -> io::Result<File> {
    if notes_reading()
        && let Ok(file) = open(FILE_WRITE_ATTRIBUTES)
    {
        // 0 leaves a date as it is, and -1 keeps this handle from ever changing it
        let about = FILE_BASIC_INFO { LastAccessTime: -1, ..Default::default() };
        // SAFETY: the handle is open, and the block has the size it is said to have.
        unsafe { SetFileInformationByHandle(file.as_raw_handle(), FileBasicInfo, (&raw const about).cast(), size_of::<FILE_BASIC_INFO>() as u32) };
        return Ok(file);
    }
    open(0)
}

fn open_folder(path: &Path) -> io::Result<File> {
    let path = long(path);
    unnoted(|more| OpenOptions::new().access_mode(FILE_LIST_DIRECTORY | SYNCHRONIZE | more).share_mode(SHARE_ALL).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&path))
}

fn open_by_id(near: &File, id: u64, access: u32) -> io::Result<File> {
    let what = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id as i64 } };
    // SAFETY: both handles are owned by a File, and the description outlives the call.
    unsafe {
        let handle = OpenFileById(near.as_raw_handle(), &what, access | SYNCHRONIZE, SHARE_ALL, std::ptr::null(), FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        if handle == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(File::from_raw_handle(handle)) }
    }
}

/// The number of a folder that is given by its path.
pub fn id_of(path: &Path) -> io::Result<u64> {
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let folder = open_folder(path)?;
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and the answer has the size the call writes.
    if unsafe { GetFileInformationByHandle(folder.as_raw_handle(), &mut about) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((about.nFileIndexHigh as u64) << 32 | about.nFileIndexLow as u64)
}

pub struct Block {
    /// Numbers of eight bytes, since the entries have to lie that way.
    room: Vec<u64>,
    wide: Vec<u16>,
    name: String,
}

impl Default for Block {
    fn default() -> Self {
        Block { room: vec![0; BLOCK / 8], wide: vec![], name: String::new() }
    }
}

impl Block {
    pub fn read(&mut self, place: &Place, mut each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
        let folder = if place.is_odd {
            let drive = open_folder(place.path.ancestors().last().unwrap_or(&place.path))?;
            unnoted(|more| open_by_id(&drive, place.id, FILE_LIST_DIRECTORY | more))?
        } else {
            open_folder(&place.path)?
        };
        let (mut own, mut is_first) = (None, true);
        loop {
            // SAFETY: the block is as large as it is said to be and lies on a multiple of eight.
            let ok = unsafe { GetFileInformationByHandleEx(folder.as_raw_handle(), FileIdBothDirectoryInfo, self.room.as_mut_ptr().cast::<c_void>(), BLOCK as u32) };
            if ok == 0 {
                let e = io::Error::last_os_error();
                return match e.raw_os_error().map(|c| c as u32) {
                    Some(ERROR_NO_MORE_FILES) => Ok(own),
                    // A file system that doesn't know this kind of question
                    Some(ERROR_INVALID_PARAMETER | ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED) if is_first => plain(&place.path, each),
                    _ => Err(e),
                };
            }
            is_first = false;
            // SAFETY: any bytes are good bytes, and the slice covers exactly the block.
            let block = unsafe { std::slice::from_raw_parts(self.room.as_ptr().cast::<u8>(), BLOCK) };
            let mut at = 0;
            loop {
                let e = &block[at..];
                let (attributes, tag, letters) = (u32_at(e, 56), u32_at(e, 64), u32_at(e, 60) as usize);
                self.wide.clear();
                self.wide.extend(e.get(104..104 + letters).unwrap_or_default().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
                let is_link = attributes & REPARSE != 0 && tag & STANDS_FOR_ANOTHER != 0;
                if self.wide == [b'.' as u16] {
                    own = Some(seconds(u64_at(e, 24)));
                } else if self.wide != [b'.' as u16; 2] && !is_link {
                    self.name.clear();
                    let mut is_proper = true;
                    self.name.extend(char::decode_utf16(self.wide.iter().copied()).map(|c| {
                        c.unwrap_or_else(|_| {
                            is_proper = false;
                            char::REPLACEMENT_CHARACTER
                        })
                    }));
                    each(Entry {
                        name: &self.name,
                        exact: (!is_proper).then(|| OsString::from_wide(&self.wide)),
                        is_folder: attributes & FOLDER != 0,
                        id: u64_at(e, 96),
                        size: u64_at(e, 40),
                        changed: seconds(u64_at(e, 24)),
                        created: seconds(u64_at(e, 8)),
                        attributes: attributes & !NOTHING_SPECIAL,
                        closed: 0,
                    });
                }
                match u32_at(e, 0) as usize {
                    0 => break,
                    next if at + next + 104 <= BLOCK => at += next,
                    _ => break,
                }
            }
        }
    }
}

/// A place in a drive's journal of changes.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mark {
    pub journal: u64,
    pub next: i64,
    /// Files that were being written to there, each with its folder. As long as a file is open, the journal has only the
    /// first write to it.
    #[serde(default)]
    pub open: HashMap<u64, u64>,
}

/// A drive's journal. It names the folder of every file that was made, changed, renamed, or deleted, by its number.
pub struct Journal {
    volume: File,
}

fn ask(volume: &File, code: u32, question: &[u8], room: &mut [u64]) -> io::Result<usize> {
    let mut got = 0u32;
    // SAFETY: both blocks are as large as they are said to be, and nothing is kept after the call.
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            code,
            question.as_ptr().cast::<c_void>(),
            question.len() as u32,
            room.as_mut_ptr().cast::<c_void>(),
            size_of_val(room) as u32,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(got as usize) }
}

fn bytes(room: &[u64], count: usize) -> &[u8] {
    // SAFETY: any bytes are good bytes, and no more than the block has are taken.
    unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<u8>(), count.min(size_of_val(room))) }
}

/// The first cluster of an open file, for reading many of them in the order they have on the disk. 0 for one so small that
/// it stands in the file table.
pub(crate) fn place_of(file: &File) -> u64 {
    use windows_sys::Win32::System::Ioctl::FSCTL_GET_RETRIEVAL_POINTERS;
    let mut room = [0u64; 4];
    // More pieces than fit are an error, but the first one is there
    let _ = ask(file, FSCTL_GET_RETRIEVAL_POINTERS, &[0; 8], &mut room);
    room[3]
}

/// Reads and writes of this thread stand back behind those of other programs.
pub(crate) fn stand_back() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    // SAFETY: the handle stands for this very thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

/// The number a drive got when it was formatted.
pub(crate) fn serial_of(top: &Path) -> Option<u32> {
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    let wide: Vec<u16> = top.as_os_str().encode_wide().chain([0]).collect();
    let mut serial = 0;
    let none = std::ptr::null_mut();
    // SAFETY: the path ends with a zero, and only the number is asked for.
    let ok = unsafe { GetVolumeInformationW(wide.as_ptr(), none, 0, &mut serial, none.cast(), none.cast(), none, 0) };
    (ok != 0).then_some(serial)
}

/// The number of the disk a drive lies on. `None`: a network drive, or one made of several disks.
pub(crate) fn disk_of(top: &Path) -> Option<u32> {
    let letter = top.to_str().map(|t| t.trim_start_matches(r"\\?\")).filter(|t| t.as_bytes().get(1) == Some(&b':'))?.get(..2)?;
    let volume = OpenOptions::new().access_mode(0).share_mode(SHARE_ALL).open(format!(r"\\.\{letter}")).ok()?;
    // Its kind, its number, and the number of the partition
    let mut room = [0u64; 2];
    let got = ask(&volume, IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], &mut room).ok()?;
    (got >= 8).then_some((room[0] >> 32) as u32)
}

fn note_open(open: &mut HashMap<u64, u64>, file: u64, folder: u64, reason: u32, is_folder: bool) {
    if reason & USN_REASON_CLOSE != 0 {
        open.remove(&file);
    } else if !is_folder {
        open.insert(file, folder);
    }
}

impl Journal {
    /// `volume`: `\\.\C:` or `\\?\Volume{...}`, without a backslash at its end.
    pub fn open(volume: &OsStr) -> io::Result<Journal> {
        let volume = OpenOptions::new().access_mode(FILE_TRAVERSE | SYNCHRONIZE).share_mode(SHARE_ALL).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(volume)?;
        Ok(Journal { volume })
    }

    /// The first record it still has, and the place after the last one.
    fn ends(&self) -> io::Result<(i64, Mark)> {
        let mut room = [0u64; 10];
        let got = ask(&self.volume, FSCTL_QUERY_USN_JOURNAL, &[], &mut room)?;
        let b = bytes(&room, got);
        Ok((u64_at(b, 8) as i64, Mark { journal: u64_at(b, 0), next: u64_at(b, 16) as i64, open: HashMap::new() }))
    }

    /// Where the journal is now. All of it is read, for the files that are open.
    pub fn now(&self) -> io::Result<Mark> {
        for _ in 0..3 {
            let (first, mut end) = self.ends()?;
            let start = Mark { next: first, ..end.clone() };
            if self.each(&start, end.next, |file, folder, reason, is_folder| note_open(&mut end.open, file, folder, reason, is_folder))? {
                return Ok(end);
            }
        }
        Err(io::Error::other("the journal of changes is overwritten faster than it can be read"))
    }

    /// The numbers of all folders something changed in since a mark. `None`: the journal doesn't reach back that far.
    pub fn since(&self, mark: &Mark) -> io::Result<Option<(AHashSet<u64>, Mark)>> {
        let (first, mut end) = self.ends()?;
        if mark.journal != end.journal || mark.next < first || mark.next > end.next {
            return Ok(None);
        }
        end.open = mark.open.clone();
        let mut folders: AHashSet<u64> = mark.open.values().copied().collect();
        let mut files = AHashSet::new();
        let is_whole = self.each(mark, end.next, |file, folder, reason, is_folder| {
            folders.insert(folder);
            if !is_folder {
                files.insert(file);
            }
            note_open(&mut end.open, file, folder, reason, is_folder);
        })?;
        if !is_whole {
            return Ok(None);
        }
        // A file can have names in several folders, and the journal only tells the one it was written through
        let files: Vec<u64> = files.into_iter().collect();
        let more: Vec<u64> = files.par_iter().flat_map_iter(|id| self.folders_of(*id)).collect();
        folders.extend(more);
        Ok(Some((folders, end)))
    }

    /// Hands over the records from a mark up to a place: the file, its folder, why, and whether it is a folder itself.
    /// `false`: some were overwritten before they could be read.
    fn each(&self, mark: &Mark, end: i64, mut record_of: impl FnMut(u64, u64, u32, bool)) -> io::Result<bool> {
        let (mut room, mut at) = (vec![0u64; JOURNAL_BLOCK / 8], mark.next);
        while at < end {
            // From where, all reasons, not only closed files, no waiting, which journal
            let mut question = Vec::with_capacity(40);
            question.extend(at.to_le_bytes());
            question.extend(u32::MAX.to_le_bytes());
            question.extend([0u8; 20]);
            question.extend(mark.journal.to_le_bytes());
            let got = match ask(&self.volume, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, &question, &mut room) {
                Ok(got) => got,
                Err(e) if e.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) => break,
                // Overwritten while it was read
                Err(_) if self.ends()?.0 > at => return Ok(false),
                Err(e) => return Err(e),
            };
            let b = bytes(&room, got);
            let next = u64_at(b, 0) as i64;
            let mut record = 8;
            while record + 60 <= b.len() {
                let length = u32_at(b, record) as usize;
                // What came after the end belongs to the next time
                if length == 0 || u64_at(b, record + 24) as i64 >= end {
                    break;
                }
                record_of(u64_at(b, record + 8), u64_at(b, record + 16), u32_at(b, record + 40), u32_at(b, record + 52) & FOLDER != 0);
                record += length;
            }
            if next <= at {
                break;
            }
            at = next;
        }
        Ok(true)
    }

    /// The folders a file has its names in. Nothing for a file that is gone.
    fn folders_of(&self, id: u64) -> Vec<u64> {
        let Ok(file) = open_by_id(&self.volume, id, FILE_READ_ATTRIBUTES) else { return vec![] };
        let mut room = vec![0u64; 128];
        loop {
            let mut about = IO_STATUS_BLOCK::default();
            let size = size_of_val(room.as_slice());
            // SAFETY: the handle is open, and the block is as large as it is said to be.
            unsafe { NtQueryInformationFile(file.as_raw_handle(), &mut about, room.as_mut_ptr().cast::<c_void>(), size as u32, FileHardLinkInformation) };
            let b = bytes(&room, size);
            let (needed, count) = (u32_at(b, 0) as usize, u32_at(b, 4));
            if needed > size && size < 1 << 20 {
                room = vec![0; needed.div_ceil(8)];
                continue;
            }
            let (mut out, mut at) = (vec![], 8);
            for _ in 0..count {
                out.push(u64_at(b, at + 8));
                match u32_at(b, at) as usize {
                    0 => break,
                    next => at += next,
                }
            }
            return out;
        }
    }
}
