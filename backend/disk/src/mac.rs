//! Folders in large blocks and the history of changes, both as macOS hands them to any user.
//!
//! How blocks are read follows `dua-lib`, and how the history is asked follows `cardinal-sdk`, see THIRD-PARTY.md.

#![allow(unsafe_code)]

use std::ffi::{CStr, OsStr, OsString, c_void};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchQueueAttr};
use objc2_core_foundation::{CFArray, CFString, CFUUID};
use objc2_core_services::{
    ConstFSEventStreamRef, FSEventStreamContext, FSEventStreamCreate, FSEventStreamEventFlags, FSEventStreamEventId, FSEventStreamFlushSync, FSEventStreamInvalidate,
    FSEventStreamRelease, FSEventStreamSetDispatchQueue, FSEventStreamStart, FSEventStreamStop, FSEventsCopyUUIDForDevice, FSEventsGetCurrentEventId,
    kFSEventStreamCreateFlagNoDefer, kFSEventStreamCreateFlagWatchRoot, kFSEventStreamEventFlagEventIdsWrapped, kFSEventStreamEventFlagHistoryDone,
    kFSEventStreamEventFlagKernelDropped, kFSEventStreamEventFlagMustScanSubDirs, kFSEventStreamEventFlagRootChanged, kFSEventStreamEventFlagUserDropped,
};

use crate::list::{ELSEWHERE, IN_CLOUD};
use crate::read::{Entry, ONLY_IN_CLOUD, Place, SEVERAL_NAMES, plain, seconds};

const BLOCK: usize = 256 << 10;
/// From `<sys/attr.h>`, `<sys/vnode.h>`, and `<sys/stat.h>`; `libc` lacks them.
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
const REGULAR: u32 = 1;
const FOLDER: u32 = 2;
/// Another volume is mounted there, or will be as soon as somebody looks.
const MOUNTED: u32 = 0x1 | 0x2;
/// A folder of the system's volume that shows one of the user's.
const FIRMLINK: u32 = 0x0080_0000;
/// The content lies in the cloud.
const DATALESS: u32 = 0x4000_0000;

const COMMON: u32 = libc::ATTR_CMN_RETURNED_ATTRS
    | ATTR_CMN_ERROR
    | libc::ATTR_CMN_NAME
    | libc::ATTR_CMN_OBJTYPE
    | libc::ATTR_CMN_CRTIME
    | libc::ATTR_CMN_MODTIME
    | libc::ATTR_CMN_ACCESSMASK
    | libc::ATTR_CMN_FLAGS
    | libc::ATTR_CMN_FILEID;

/// Takes values one after another out of a record. Only what the system says it returned stands there.
struct Values<'a> {
    record: &'a [u8],
    at: usize,
}

impl Values<'_> {
    fn next<const N: usize>(&mut self, is_there: bool) -> Option<[u8; N]> {
        let found = self.record.get(self.at..self.at + N).filter(|_| is_there)?;
        self.at += N;
        found.try_into().ok()
    }

    fn word(&mut self, is_there: bool) -> Option<u32> {
        self.next(is_there).map(u32::from_ne_bytes)
    }

    fn long(&mut self, is_there: bool) -> Option<u64> {
        self.next(is_there).map(u64::from_ne_bytes)
    }

    fn time(&mut self, is_there: bool) -> Option<i64> {
        let seconds = self.long(is_there)?;
        self.long(is_there)?;
        Some(seconds as i64)
    }
}

pub struct Block {
    /// Numbers of eight bytes, since the records have to lie that way.
    room: Vec<u64>,
}

impl Default for Block {
    fn default() -> Self {
        Block { room: vec![0; BLOCK / 8] }
    }
}

impl Block {
    pub fn read(&mut self, place: &Place, mut each: impl FnMut(Entry)) -> io::Result<Option<i64>> {
        let folder = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(&place.path)?;
        let mut wanted = libc::attrlist {
            bitmapcount: libc::ATTR_BIT_MAP_COUNT,
            reserved: 0,
            commonattr: COMMON,
            volattr: 0,
            dirattr: libc::ATTR_DIR_MOUNTSTATUS,
            fileattr: libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_DATALENGTH,
            forkattr: 0,
        };
        let mut is_first = true;
        loop {
            // SAFETY: the folder is open, the question is filled in, and the block is as large as it is said to be.
            let count = unsafe { libc::getattrlistbulk(folder.as_raw_fd(), (&raw mut wanted).cast(), self.room.as_mut_ptr().cast::<c_void>(), BLOCK, 0) };
            if count < 0 {
                let e = io::Error::last_os_error();
                match e.raw_os_error() {
                    Some(libc::EINTR) => continue,
                    // A file system that doesn't know this kind of question
                    Some(libc::ENOTSUP | libc::EOPNOTSUPP | libc::EINVAL | libc::ENOSYS) if is_first => return plain(&place.path, each),
                    _ => return Err(e),
                }
            }
            if count == 0 {
                return Ok(folder.metadata().ok().map(|m| m.mtime()));
            }
            is_first = false;
            // SAFETY: any bytes are good bytes, and the slice covers exactly the block.
            let mut block = unsafe { std::slice::from_raw_parts(self.room.as_ptr().cast::<u8>(), BLOCK) };
            for _ in 0..count {
                let length = Values { record: block, at: 0 }.word(true).unwrap_or(0) as usize;
                if length < 24 || length > block.len() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "a folder's list doesn't fit together"));
                }
                let (record, rest) = block.split_at(length);
                block = rest;
                entry(&place.path, record, &mut each);
            }
        }
    }
}

fn entry(folder: &Path, record: &[u8], each: &mut impl FnMut(Entry)) {
    let mut v = Values { record, at: 4 };
    let mut mask = || v.word(true).unwrap_or(0);
    let (common, _volume, of_folder, of_file, _fork) = (mask(), mask(), mask(), mask(), mask());
    let has = |bit: u32| common & bit != 0;
    let failed = v.word(has(ATTR_CMN_ERROR)).is_some_and(|e| e != 0);
    let name_at = v.at;
    let (offset, length) = (v.word(has(libc::ATTR_CMN_NAME)), v.word(has(libc::ATTR_CMN_NAME)));
    let kind = v.word(has(libc::ATTR_CMN_OBJTYPE)).unwrap_or(0);
    let created = v.time(has(libc::ATTR_CMN_CRTIME)).unwrap_or(0);
    let changed = v.time(has(libc::ATTR_CMN_MODTIME));
    let mode = v.word(has(libc::ATTR_CMN_ACCESSMASK)).unwrap_or(0);
    let flags = v.word(has(libc::ATTR_CMN_FLAGS)).unwrap_or(0);
    let id = v.long(has(libc::ATTR_CMN_FILEID));
    let mounted = v.word(of_folder & libc::ATTR_DIR_MOUNTSTATUS != 0).unwrap_or(0);
    let names = v.word(of_file & libc::ATTR_FILE_LINKCOUNT != 0).unwrap_or(1);
    let size = v.long(of_file & libc::ATTR_FILE_DATALENGTH != 0);

    let from = name_at.wrapping_add(offset.unwrap_or(0) as i32 as usize);
    let Some(name) = record.get(from..from.saturating_add(length.unwrap_or(0) as usize)).and_then(|n| CStr::from_bytes_until_nul(n).ok()) else { return };
    let os = OsStr::from_bytes(name.to_bytes());
    let is_folder = kind == FOLDER;
    if failed || kind != REGULAR && !is_folder {
        return;
    }
    let mut out = Entry {
        name: &os.to_string_lossy(),
        exact: os.to_str().is_none().then(|| OsString::from(os)),
        is_folder,
        id: id.unwrap_or(0),
        size: size.unwrap_or(0),
        changed: changed.unwrap_or(0),
        created,
        attributes: mode & 0xFFFF | if flags & DATALESS != 0 { ONLY_IN_CLOUD } else { 0 } | if !is_folder && names > 1 { SEVERAL_NAMES } else { 0 },
        closed: match () {
            () if is_folder && mounted & MOUNTED != 0 => ELSEWHERE,
            () if is_folder && flags & DATALESS != 0 => IN_CLOUD,
            () => 0,
        },
    };
    // The record is about the folder that stands in for the real one
    if is_folder
        && flags & FIRMLINK != 0
        && let Ok(real) = std::fs::metadata(folder.join(os))
    {
        (out.id, out.changed, out.closed) = (real.ino(), real.mtime(), 0);
    }
    // What the block doesn't tell is asked for by path
    if !is_folder && size.is_none() || changed.is_none() || id.is_none() {
        let Ok(about) = std::fs::symlink_metadata(folder.join(os)) else { return };
        (out.id, out.size, out.changed) = (about.ino(), about.len(), about.mtime());
    }
    each(out);
}

/// The volume that a user's files lie on, for a folder at the top of a drive. `/` only shows it.
fn of_user(top: &Path) -> &Path {
    let data = Path::new("/System/Volumes/Data");
    if top == Path::new("/") && data.is_dir() { data } else { top }
}

/// The number a volume got when it was made.
pub(crate) fn volume_of(top: &Path) -> Option<String> {
    let path = std::ffi::CString::new(of_user(top).as_os_str().as_bytes()).ok()?;
    let mut wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut room = [0u32; 5];
    // SAFETY: the path ends with a zero, and the answer is a length and sixteen bytes.
    let ok = unsafe { libc::getattrlist(path.as_ptr(), (&raw mut wanted).cast(), room.as_mut_ptr().cast(), size_of_val(&room), 0) };
    let number: String = room[1..].iter().flat_map(|w| w.to_ne_bytes()).map(|b| format!("{b:02x}")).collect();
    (ok == 0 && room[1..] != [0; 4]).then_some(number)
}

/// The disk a folder lies on, as "disk3" for "/dev/disk3s5". Volumes that share their room share it.
pub(crate) fn disk_of(top: &Path) -> Option<String> {
    let path = std::ffi::CString::new(of_user(top).as_os_str().as_bytes()).ok()?;
    let mut about = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: the path ends with a zero, and the answer is as large as the room for it.
    let about = unsafe { (libc::statfs(path.as_ptr(), about.as_mut_ptr()) == 0).then(|| about.assume_init())? };
    // SAFETY: the system ends the name with a zero.
    let from = unsafe { CStr::from_ptr(about.f_mntfromname.as_ptr()) }.to_str().ok()?;
    let digits: String = from.strip_prefix("/dev/disk")?.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| format!("disk{digits}"))
}

/// Reads and writes of this thread stand back behind those of other programs.
pub(crate) fn stand_back() {
    const DISK: i32 = 0;
    const THIS_THREAD: i32 = 1;
    const UTILITY: i32 = 4;
    // SAFETY: three numbers go in and one comes out.
    unsafe { setiopolicy_np(DISK, THIS_THREAD, UTILITY) };
}

unsafe extern "C" {
    fn setiopolicy_np(kind: i32, scope: i32, policy: i32) -> i32;
}

/// What this program does never downloads files that lie only in the cloud, and leaves no note of when something was last read.
pub fn leave_all_as_it_is() {
    const ATIME_UPDATES: i32 = 2;
    const MATERIALIZE_DATALESS_FILES: i32 = 3;
    const WHOLE_PROCESS: i32 = 0;
    const OFF: i32 = 1;
    for what in [ATIME_UPDATES, MATERIALIZE_DATALESS_FILES] {
        // SAFETY: three numbers go in and one comes out.
        unsafe { setiopolicy_np(what, WHOLE_PROCESS, OFF) };
    }
}

/// A place in the history of changes that the system keeps for each volume.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mark {
    /// The history's own number. Another one means that it began anew.
    pub history: String,
    pub event: u64,
    /// When that was, in seconds since 1970.
    #[serde(default)]
    pub at: i64,
}

/// The history of what changed below a folder.
pub struct Journal {
    top: PathBuf,
    history: String,
}

/// A folder something changed in, and whether everything below it has to be looked through.
pub type Changed = (PathBuf, bool);

/// What the system's calls hand over, one block of events at a time.
struct Heard {
    changed: Vec<Changed>,
    is_done: bool,
    is_lost: bool,
}

/// How long to wait for the next block.
const PATIENCE: Duration = Duration::from_secs(60);

impl Journal {
    pub fn open(top: &Path) -> io::Result<Journal> {
        let device = File::open(of_user(top))?.metadata()?.dev();
        // SAFETY: a number goes in, and the answer is owned by its wrapper.
        let id = unsafe { FSEventsCopyUUIDForDevice(device as libc::dev_t) };
        let history =
            id.and_then(|id| CFUUID::new_string(None, Some(&id))).ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "the system keeps no history of this volume"))?;
        Ok(Journal { top: top.to_path_buf(), history: history.to_string() })
    }

    pub fn now(&self) -> Mark {
        // SAFETY: nothing goes in and a number comes out.
        Mark { history: self.history.clone(), event: unsafe { FSEventsGetCurrentEventId() }, at: seconds(Ok(std::time::SystemTime::now())) }
    }

    /// The folders something changed in since a mark. `None`: the history doesn't tell, and all has to be read. What happened
    /// in the last second or so can be missing: the system writes it down a little later, and the next look tells of it.
    pub fn since(&self, mark: &Mark) -> io::Result<Option<(Vec<Changed>, Mark)>> {
        let next = self.now();
        if mark.history != self.history || mark.event > next.event || mark.event == 0 {
            return Ok(None);
        }
        let (send, get) = mpsc::channel::<Heard>();
        let stream = Stream::begin(&self.top, mark.event, send)?;
        let mut out = vec![];
        loop {
            let heard = get.recv_timeout(PATIENCE).map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the system didn't tell what changed"))?;
            if heard.is_lost {
                return Ok(None);
            }
            out.extend(heard.changed);
            if heard.is_done {
                break;
            }
        }
        // What happened only just now may still be on its way
        stream.flush();
        for heard in get.try_iter() {
            if heard.is_lost {
                return Ok(None);
            }
            out.extend(heard.changed);
        }
        out.sort_unstable();
        out.dedup();
        Ok(Some((out, next)))
    }
}

struct Stream {
    stream: objc2_core_services::FSEventStreamRef,
    _queue: dispatch2::DispatchRetained<DispatchQueue>,
}

unsafe extern "C-unwind" fn hear(
    _stream: ConstFSEventStreamRef,
    to: *mut c_void,
    count: usize,
    paths: NonNull<c_void>,
    flags: NonNull<FSEventStreamEventFlags>,
    _ids: NonNull<FSEventStreamEventId>,
) {
    // SAFETY: the system hands over as many paths and flags as it says, and `to` is what `begin` gave it.
    let (paths, flags, to) = unsafe {
        (std::slice::from_raw_parts(paths.as_ptr().cast::<*const std::ffi::c_char>(), count), std::slice::from_raw_parts(flags.as_ptr(), count), &*to.cast::<mpsc::Sender<Heard>>())
    };
    let mut heard = Heard { changed: vec![], is_done: false, is_lost: false };
    for (path, flags) in paths.iter().zip(flags) {
        let is = |some: u32| flags & some != 0;
        if is(kFSEventStreamEventFlagHistoryDone) {
            heard.is_done = true;
            continue;
        }
        // SAFETY: each path is a text with a zero at its end.
        let path = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(*path) }.to_bytes())).to_path_buf();
        let all_below = is(kFSEventStreamEventFlagMustScanSubDirs | kFSEventStreamEventFlagUserDropped | kFSEventStreamEventFlagKernelDropped);
        heard.is_lost |= is(kFSEventStreamEventFlagEventIdsWrapped | kFSEventStreamEventFlagRootChanged) || all_below && path == Path::new("/");
        heard.changed.push((path, all_below));
    }
    let _ = to.send(heard);
}

unsafe extern "C-unwind" fn let_go(to: *const c_void) {
    // SAFETY: the box `begin` made, handed back once.
    drop(unsafe { Box::from_raw(to.cast_mut().cast::<mpsc::Sender<Heard>>()) });
}

impl Stream {
    fn begin(top: &Path, since: u64, send: mpsc::Sender<Heard>) -> io::Result<Stream> {
        let paths = CFArray::from_retained_objects(&[CFString::from_str(&top.to_string_lossy())]);
        let mut context = FSEventStreamContext { version: 0, info: Box::into_raw(Box::new(send)).cast(), retain: None, release: Some(let_go), copyDescription: None };
        let queue = DispatchQueue::new("kopialens.disk", DispatchQueueAttr::SERIAL);
        // SAFETY: all that goes in lives through the call; the sender belongs to the stream from here on.
        unsafe {
            let flags = kFSEventStreamCreateFlagNoDefer | kFSEventStreamCreateFlagWatchRoot;
            let stream = FSEventStreamCreate(None, Some(hear), &mut context, paths.as_opaque(), since, 0.0, flags);
            if stream.is_null() {
                return Err(io::Error::other("the system's history of changes can't be opened"));
            }
            FSEventStreamSetDispatchQueue(stream, Some(&queue));
            let out = Stream { stream, _queue: queue };
            if FSEventStreamStart(stream) { Ok(out) } else { Err(io::Error::other("the system's history of changes can't be read")) }
        }
    }

    fn flush(&self) {
        // SAFETY: the stream runs, and this isn't its own queue.
        unsafe { FSEventStreamFlushSync(self.stream) };
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the stream was made by `begin` and is used no more.
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
        }
    }
}
