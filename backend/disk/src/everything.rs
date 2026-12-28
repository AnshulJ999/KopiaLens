//! A first list of a drive within seconds, from the program Everything where that runs. It knows names, sizes, and dates,
//! but leaves out what somebody told it to, so the list only stands until a look at the drive itself is done.

#![allow(unsafe_code)]

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ahash::AHashMap;
use kopialens_index::column::NONE;
use kopialens_index::text::{Texts, lower};
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS};

use crate::list::List;
use crate::tree::put_together;
use crate::walk::{Content, Met, Part};
use crate::windows::seconds;

/// Everything answers one question after another, so another program's can hold it up.
const PATIENCE: Duration = Duration::from_secs(20);
const ROOM: u32 = 1 << 20;
const NO_WINDOW: u32 = 0x0800_0000;
/// It gives this size where it doesn't know one.
const UNKNOWN: u64 = u64::MAX;

/// Hands over each line `es` writes for a question. It writes into a pipe, so that no name is ever put on the disk.
fn ask(es: &Path, drive: &str, kind: &str, each: &mut dyn FnMut(&str)) -> io::Result<()> {
    let name = format!(r"\\.\pipe\kopialens-{}-{:x}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
    let wide: Vec<u16> = OsStr::new(&name).encode_wide().chain([0]).collect();
    // SAFETY: the name ends with a zero, and no other pointer goes in.
    let pipe = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_REJECT_REMOTE_CLIENTS, 1, ROOM, ROOM, 0, std::ptr::null()) };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was just made and belongs to nobody else.
    let file = unsafe { std::fs::File::from_raw_handle(pipe.cast()) };
    let mut child = Command::new(es)
        .args(["-cp", "65001", "-path", drive, kind, "-full-path-and-name", "-size", "-date-modified", "-size-format", "1", "-date-format", "2", "-export-csv", &name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()?;
    let is_heard = AtomicBool::new(false);
    std::thread::scope(|s| {
        let is_heard = &is_heard;
        let watcher = s.spawn(move || watch(&mut child, &name, is_heard));
        // SAFETY: the pipe is open, and a wait without the last argument ends when somebody opens the other end.
        let is_open = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED };
        let mut read = if is_open { Ok(()) } else { Err(io::Error::last_os_error()) };
        let mut lines = BufReader::with_capacity(ROOM as usize, file);
        let mut line = vec![];
        while read.is_ok() {
            line.clear();
            match lines.read_until(b'\n', &mut line) {
                Ok(0) => break,
                // The other end was closed
                Err(e) if e.kind() == ErrorKind::BrokenPipe => break,
                Err(e) => read = Err(e),
                Ok(_) => {
                    is_heard.store(true, Ordering::Relaxed);
                    each(std::str::from_utf8(&line).unwrap_or_default());
                }
            }
        }
        drop(lines);
        let said = watcher.join().unwrap_or(None);
        read?;
        if said == Some(0) { Ok(()) } else { Err(io::Error::new(ErrorKind::NotConnected, format!("Everything didn't answer: {said:?}"))) }
    })
}

/// Files below a folder and their bytes. `None`: it doesn't answer, or knows nothing of the folder.
pub fn weigh(es: &Path, folder: &Path) -> Option<(u64, u64)> {
    let number = |what: &str| {
        let mut child = Command::new(es)
            .arg("-path")
            .arg(folder)
            .args(["file:", what])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .ok()?;
        let start = Instant::now();
        while child.try_wait().ok()?.is_none() {
            if start.elapsed() > PATIENCE {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let said = child.wait_with_output().ok().filter(|o| o.status.success())?;
        String::from_utf8_lossy(&said.stdout).lines().rev().map(str::trim).find(|l| !l.is_empty())?.parse::<u64>().ok()
    };
    let bytes = number("-get-total-size").filter(|n| *n > 0)?;
    Some((number("-get-result-count")?, bytes))
}

/// Waits for `es` to end, and ends it when nothing comes from it. The other side can still wait for it to open the pipe, so
/// this one opens it once itself.
fn watch(child: &mut Child, name: &str, is_heard: &AtomicBool) -> Option<i32> {
    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Err(_) => break None,
            Ok(None) if start.elapsed() > PATIENCE && !is_heard.load(Ordering::Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    if !is_heard.load(Ordering::Relaxed) {
        let _ = OpenOptions::new().write(true).open(name);
    }
    code
}

/// `"C:\folder\file.txt",123,134384635040975657`: the way below the drive, the size, and the date.
fn parts<'a>(line: &'a str, drive: &str) -> Option<(&'a str, u64, i64)> {
    let (path, rest) = line.strip_prefix('"')?.split_once('"')?;
    let mut rest = rest.trim_end().split(',').skip(1);
    let size = rest.next()?.parse().ok().filter(|s| *s != UNKNOWN).unwrap_or(0);
    let changed = rest.next()?.parse().map_or(0, seconds);
    path.get(..drive.len()).filter(|d| d.eq_ignore_ascii_case(drive)).map(|_| (&path[drive.len()..], size, changed))
}

/// The way to the folder above, and where the last name begins.
fn above(way: &str) -> (&str, usize) {
    way.rsplit_once('\\').map_or(("", 0), |(up, _)| (up, up.len() + 1))
}

/// `drive`: `C:\`. `skipped`: folders that aren't wanted, as lower-case ways with `/` between the names.
pub fn read(es: &Path, drive: &str, skipped: &HashSet<String>) -> io::Result<List> {
    let is_skipped = |way: &str| {
        !skipped.is_empty() && {
            let way = lower(way).replace('\\', "/");
            skipped.contains(&way) || way.match_indices('/').any(|(at, _)| skipped.contains(&way[..at]))
        }
    };
    let mut folders: Vec<(Box<str>, i64)> = vec![("".into(), 0)];
    ask(es, drive, "folder:", &mut |line| {
        if let Some((way, _, changed)) = parts(line, drive).filter(|p| !p.0.is_empty() && !is_skipped(p.0)) {
            folders.push((way.into(), changed));
        }
    })?;
    let numbers: AHashMap<&str, u32> = folders.iter().enumerate().map(|(i, f)| (&*f.0, i as u32)).collect();

    let (mut names, mut rows) = (Texts::default(), vec![]);
    ask(es, drive, "file:", &mut |line| {
        let Some((way, size, changed)) = parts(line, drive) else { return };
        let (up, from) = above(way);
        if let Some(folder) = numbers.get(up) {
            rows.push((*folder, names.len() as u32, size, changed));
            names.push(&way[from..]);
        }
    })?;
    if rows.is_empty() {
        return Err(io::Error::new(ErrorKind::NotFound, "Everything knows nothing of this drive"));
    }
    rows.sort_unstable_by_key(|r| (r.0, r.1));

    let mut part = Part::default();
    let mut at = 0;
    for (number, (way, changed)) in folders.iter().enumerate() {
        let (up, from) = above(way);
        let parent = if number == 0 { Some(NONE) } else { numbers.get(up).copied() };
        let first = part.size.len();
        while at < rows.len() && rows[at].0 as usize == number {
            let (_, name, size, date) = rows[at];
            part.names.push(names.get(name as usize));
            part.size.push(size);
            part.changed.push(date);
            part.created.push(0);
            part.attributes.push(0);
            at += 1;
        }
        // One whose folder above isn't known stays out, and with it all below
        let Some(parent) = parent else { continue };
        part.met.push(Met { number: number as u32, parent, id: 0, changed: *changed, state: 0, content: Content::Read, first, files: part.size.len() - first });
        part.folder_names.push(&way[from..]);
    }
    let list = put_together(&[part], folders.len(), None);
    list.check().map_err(|e| io::Error::new(ErrorKind::InvalidData, e.to_string()))?;
    Ok(list)
}
