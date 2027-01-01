//! Counts folders and looks for names on disk, in a process of its own (`--scan`), so that it can always be ended.
//!
//!   --scan totals <root> [--depth N]
//!       size, files, and folders of <root> and of every folder up to N levels below it
//!   --scan find <root> <pattern> [--or <pattern>]... [--dirs] [--fold] [--limit N]
//!       everything whose name fits a pattern (`*`, `?`, `[...]`, `[!...]`)
//!
//! For both: `--time-ms N` (unfinished folders say `complete: false`), `--threads N`, `--skip <path>` (a folder that is
//! never entered), `--one-fs` (never enter another filesystem), `--follow-links` (each target once), `--progress-ms N`,
//! and `--watch-stdin` (end when stdin closes, so that it never outlives whoever started it). One JSON object per line,
//! then `{"end": true, ...}`. Links are neither followed nor counted otherwise, and only regular files count.

use std::collections::HashSet;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use kopialens_disk::list::{ELSEWHERE, IN_CLOUD};
use kopialens_disk::read::{Place, Reader};
use serde_json::{Value, json};

/// How many entries of one folder are read between two checks of the time limit.
const CHECK_EVERY: u64 = 2048;
/// Paths listed in the end line for unreadable folders and other filesystems.
const LIST_MAX: usize = 50;

#[derive(PartialEq)]
enum Mode {
    Totals,
    Find,
}

struct Opts {
    mode: Mode,
    root: PathBuf,
    depth: usize,
    time: Option<Duration>,
    threads: usize,
    skip: Vec<String>,
    patterns: Vec<Vec<char>>,
    dirs_only: bool,
    fold: bool,
    limit: usize,
    one_fs: bool,
    follow: bool,
    progress: Option<Duration>,
    watch_stdin: bool,
}

struct Task {
    path: PathBuf,
    depth: usize,
    chain: Vec<usize>,
}

#[derive(Default)]
struct Node {
    rel: Vec<String>,
    size: u64,
    files: u64,
    dirs: u64,
    cut: bool,
}

struct Queue {
    tasks: Vec<Task>,
    active: usize,
    done: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    stop: AtomicBool,
    limited: AtomicBool,
    nodes: Mutex<Vec<Node>>,
    hits: Mutex<Vec<Value>>,
    errors: AtomicU64,
    unreadable: Mutex<Vec<String>>,
    other_fs: Mutex<Vec<String>>,
    links: Mutex<HashSet<PathBuf>>,
    seen_files: AtomicU64,
    seen_dirs: AtomicU64,
    seen_bytes: AtomicU64,
    root_dev: Option<u64>,
    deadline: Option<Instant>,
}

fn usage() -> ! {
    eprintln!("usage: --scan totals <root> [--depth N] | find <root> <pattern> [--or <pattern>]... [--dirs] [--fold] [--limit N]");
    eprintln!("       shared: [--time-ms N] [--threads N] [--skip <path>]... [--one-fs] [--follow-links] [--progress-ms N] [--watch-stdin]");
    std::process::exit(2);
}

fn number(v: Option<String>) -> u64 {
    v.and_then(|s| s.parse().ok()).unwrap_or_else(|| usage())
}

/// A path as compared with `--skip`: separators unified, no trailing separator, case folded on
/// Windows (where paths are case-insensitive).
fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = if s.len() > 1 { s.trim_end_matches('/').to_string() } else { s };
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn parse() -> Opts {
    // The first two words are the program's name and `--scan`
    let mut args = std::env::args().skip(2);
    let mode = match args.next().as_deref() {
        Some("totals") => Mode::Totals,
        Some("find") => Mode::Find,
        _ => usage(),
    };
    let root = PathBuf::from(args.next().unwrap_or_else(|| usage()));
    let mut patterns = Vec::new();
    if mode == Mode::Find {
        patterns.push(args.next().unwrap_or_else(|| usage()));
    }
    let auto = thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let mut o = Opts {
        mode,
        root,
        depth: 1,
        time: None,
        threads: auto,
        skip: Vec::new(),
        patterns: Vec::new(),
        dirs_only: false,
        fold: false,
        limit: usize::MAX,
        one_fs: false,
        follow: false,
        progress: None,
        watch_stdin: false,
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--depth" => o.depth = number(args.next()) as usize,
            "--time-ms" => o.time = Some(Duration::from_millis(number(args.next()))),
            "--threads" => o.threads = (number(args.next()) as usize).clamp(1, 64),
            "--skip" => o.skip.push(path_key(Path::new(&args.next().unwrap_or_else(|| usage())))),
            "--or" => patterns.push(args.next().unwrap_or_else(|| usage())),
            "--dirs" => o.dirs_only = true,
            "--fold" => o.fold = true,
            "--limit" => o.limit = (number(args.next()) as usize).max(1),
            "--one-fs" => o.one_fs = true,
            "--follow-links" => o.follow = true,
            "--progress-ms" => o.progress = Some(Duration::from_millis(number(args.next()).max(100))),
            "--watch-stdin" => o.watch_stdin = true,
            _ => usage(),
        }
    }
    let fold = o.fold;
    o.patterns = patterns.into_iter().map(|p| if fold { p.to_lowercase() } else { p }.chars().collect()).collect();
    o
}

/// One `[...]` class starting at `p[i] == '['`: (index after the class, does `c` match). None when
/// the class never closes, in which case the `[` is a literal (fnmatch's rule).
fn class(p: &[char], i: usize, c: char) -> Option<(usize, bool)> {
    let mut j = i + 1;
    let negate = j < p.len() && p[j] == '!';
    if negate {
        j += 1;
    }
    let start = j;
    let mut hit = false;
    while j < p.len() && (p[j] != ']' || j == start) {
        if j + 2 < p.len() && p[j + 1] == '-' && p[j + 2] != ']' {
            if p[j] <= c && c <= p[j + 2] {
                hit = true;
            }
            j += 3;
        } else {
            if p[j] == c {
                hit = true;
            }
            j += 1;
        }
    }
    if j >= p.len() {
        return None;
    }
    Some((j + 1, hit != negate))
}

fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while si < s.len() {
        let step = if pi < p.len() {
            match p[pi] {
                '*' => {
                    star = Some((pi, si));
                    pi += 1;
                    continue;
                }
                '?' => Some(pi + 1),
                '[' => match class(p, pi, s[si]) {
                    Some((next, true)) => Some(next),
                    Some((_, false)) => None,
                    None => (s[si] == '[').then_some(pi + 1),
                },
                c => (c == s[si]).then_some(pi + 1),
            }
        } else {
            None
        };
        match step {
            Some(next) => {
                pi = next;
                si += 1;
            }
            None => match star {
                Some((sp, ss)) => {
                    pi = sp + 1;
                    si = ss + 1;
                    star = Some((sp, ss + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// Patterns for a file or folder name, read once.
pub struct Patterns(Vec<Vec<char>>, bool);

impl Patterns {
    /// `fold`: whatever the case.
    pub fn new(all: &[&str], fold: bool) -> Patterns {
        Patterns(all.iter().map(|p| if fold { p.to_lowercase() } else { (*p).to_owned() }.chars().collect()).collect(), fold)
    }

    pub fn fit(&self, name: &str) -> bool {
        let chars: Vec<char> = if self.1 { name.to_lowercase().chars().collect() } else { name.chars().collect() };
        self.0.iter().any(|p| glob(p, &chars))
    }
}

fn matches(o: &Opts, name: &str) -> bool {
    let chars: Vec<char> = if o.fold { name.to_lowercase().chars().collect() } else { name.chars().collect() };
    o.patterns.iter().any(|p| glob(p, &chars))
}

fn add_hit(sh: &Shared, o: &Opts, hit: Value) {
    let mut hits = sh.hits.lock().unwrap_or_else(PoisonError::into_inner);
    if hits.len() < o.limit {
        hits.push(hit);
    }
    if hits.len() >= o.limit {
        sh.limited.store(true, Ordering::Relaxed);
        sh.stop.store(true, Ordering::Relaxed);
    }
}

fn note(list: &Mutex<Vec<String>>, path: &Path) {
    let mut l = list.lock().unwrap_or_else(PoisonError::into_inner);
    if l.len() < LIST_MAX {
        l.push(path.to_string_lossy().into_owned());
    }
}

#[cfg(unix)]
fn device(m: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(m.dev())
}

#[cfg(not(unix))]
fn device(_m: &fs::Metadata) -> Option<u64> {
    None
}

/// Is a folder on another filesystem than the root (only asked with `--one-fs`)?
fn other_fs(sh: &Shared, m: &fs::Metadata) -> bool {
    matches!((sh.root_dev, device(m)), (Some(r), Some(d)) if r != d)
}

/// A link to follow: the folder or file it points at, or None when it is broken, already
/// followed once, or leads back into a folder above it (a loop).
fn link_target(sh: &Shared, path: &Path) -> Option<(fs::Metadata, bool)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_dir() {
        return Some((meta, false));
    }
    let target = fs::canonicalize(path).ok()?;
    if path.parent().and_then(|p| fs::canonicalize(p).ok()).is_some_and(|parent| parent.starts_with(&target)) {
        return None;
    }
    if !sh.links.lock().unwrap_or_else(PoisonError::into_inner).insert(target) {
        return None;
    }
    Some((meta, true))
}

fn time_up(sh: &Shared) -> bool {
    if sh.deadline.is_some_and(|d| Instant::now() >= d) {
        sh.stop.store(true, Ordering::Relaxed);
    }
    sh.stop.load(Ordering::Relaxed)
}

/// Something in a folder.
struct Item {
    path: PathBuf,
    name: String,
    is_folder: bool,
    /// `None`: it couldn't be asked for.
    size: Option<u64>,
    is_on_other_fs: bool,
}

/// Hands over what is in a folder, with what its links lead to. `false`: it couldn't be read. `each` says whether to go on.
fn with_links(sh: &Shared, o: &Opts, folder: &Path, each: &mut dyn FnMut(Item) -> bool) -> bool {
    let Ok(entries) = fs::read_dir(folder) else { return false };
    for entry in entries {
        let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|k| (e, k))) else {
            sh.errors.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let path = entry.path();
        let about = if kind.is_symlink() {
            match link_target(sh, &path) {
                Some((about, _)) => Some(about),
                None => continue,
            }
        } else {
            entry.metadata().ok()
        };
        let is_folder = about.as_ref().map_or(kind.is_dir(), fs::Metadata::is_dir);
        if !is_folder && !about.as_ref().map_or(kind.is_file(), fs::Metadata::is_file) {
            continue;
        }
        let is_on_other_fs = o.one_fs && is_folder && about.as_ref().is_some_and(|m| other_fs(sh, m));
        if !each(Item { path, name: entry.file_name().to_string_lossy().into_owned(), is_folder, size: about.map(|m| m.len()), is_on_other_fs }) {
            break;
        }
    }
    true
}

/// The same without links, and without the system noting that the folder was read.
fn plainly(o: &Opts, reader: &mut Reader, folder: &Path, each: &mut dyn FnMut(Item) -> bool) -> bool {
    let mut goes_on = true;
    let read = reader.read(&Place { path: folder.to_path_buf(), id: 0, is_odd: false }, |e| {
        // Looking into a folder that is only in the cloud would download it
        if goes_on && e.closed != IN_CLOUD {
            let path = folder.join(e.exact.as_deref().unwrap_or(e.name.as_ref()));
            goes_on = each(Item { path, name: e.name.to_owned(), is_folder: e.is_folder, size: Some(e.size), is_on_other_fs: o.one_fs && e.closed == ELSEWHERE });
        }
    });
    read.is_ok()
}

/// Reads one folder: adds its files to every folder in its chain and returns its subfolders.
fn visit(sh: &Shared, o: &Opts, t: &Task, reader: &mut Reader) -> Vec<Task> {
    let (mut size, mut files, mut read) = (0u64, 0u64, 0u64);
    let mut cut = false;
    let mut subdirs: Vec<(PathBuf, String)> = Vec::new();
    let mut each = |item: Item| {
        read += 1;
        if read % CHECK_EVERY == 0 && time_up(sh) {
            cut = true;
            return false;
        }
        let Item { path, name, is_folder, size: len, is_on_other_fs } = item;
        if is_folder {
            if !o.skip.is_empty() && o.skip.contains(&path_key(&path)) {
                return true;
            }
            if is_on_other_fs {
                note(&sh.other_fs, &path);
                return true;
            }
            if o.mode == Mode::Find && matches(o, &name) {
                add_hit(sh, o, json!({"path": path.to_string_lossy(), "dir": true}));
            }
            subdirs.push((path, name));
        } else if o.mode == Mode::Totals {
            match len {
                Some(n) => size += n,
                None => {
                    sh.errors.fetch_add(1, Ordering::Relaxed);
                }
            }
            files += 1;
            sh.seen_files.fetch_add(1, Ordering::Relaxed);
            sh.seen_bytes.fetch_add(len.unwrap_or(0), Ordering::Relaxed);
        } else if !o.dirs_only && matches(o, &name) {
            add_hit(sh, o, json!({"path": path.to_string_lossy(), "dir": false, "size": len}));
        }
        true
    };
    let is_read = if o.follow { with_links(sh, o, &t.path, &mut each) } else { plainly(o, reader, &t.path, &mut each) };
    if !is_read {
        sh.errors.fetch_add(1, Ordering::Relaxed);
        note(&sh.unreadable, &t.path);
        return Vec::new();
    }
    sh.seen_dirs.fetch_add(1, Ordering::Relaxed);
    if o.mode == Mode::Find {
        if cut {
            return Vec::new();
        }
        return subdirs.into_iter().map(|(path, _)| Task { path, depth: t.depth + 1, chain: Vec::new() }).collect();
    }
    let mut nodes = sh.nodes.lock().unwrap_or_else(PoisonError::into_inner);
    for &id in &t.chain {
        let n = &mut nodes[id];
        n.size += size;
        n.files += files;
        n.dirs += subdirs.len() as u64;
        n.cut |= cut;
    }
    if cut {
        return Vec::new();
    }
    let parent_rel = t.chain.last().map(|id| nodes[*id].rel.clone()).unwrap_or_default();
    subdirs
        .into_iter()
        .map(|(path, name)| {
            let mut chain = t.chain.clone();
            if t.depth < o.depth {
                let mut rel = parent_rel.clone();
                rel.push(name);
                nodes.push(Node { rel, ..Node::default() });
                chain.push(nodes.len() - 1);
            }
            Task { path, depth: t.depth + 1, chain }
        })
        .collect()
}

/// A folder that was never read: every folder above it is incomplete.
fn cut(sh: &Shared, t: &Task) {
    if t.chain.is_empty() {
        return;
    }
    let mut nodes = sh.nodes.lock().unwrap_or_else(PoisonError::into_inner);
    for &id in &t.chain {
        nodes[id].cut = true;
    }
}

fn worker(sh: &Shared, o: &Opts) {
    let mut reader = Reader::default();
    loop {
        let task = {
            let mut q = sh.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if q.done {
                    return;
                }
                if let Some(t) = q.tasks.pop() {
                    q.active += 1;
                    break t;
                }
                if q.active == 0 {
                    q.done = true;
                    sh.wake.notify_all();
                    return;
                }
                q = sh.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let next = if time_up(sh) {
            cut(sh, &task);
            Vec::new()
        } else {
            visit(sh, o, &task, &mut reader)
        };
        let mut q = sh.queue.lock().unwrap_or_else(PoisonError::into_inner);
        q.active -= 1;
        let added = next.len();
        q.tasks.extend(next);
        if added > 1 {
            sh.wake.notify_all();
        } else if added == 1 {
            sh.wake.notify_one();
        } else if q.active == 0 && q.tasks.is_empty() {
            q.done = true;
            sh.wake.notify_all();
        }
    }
}

fn print_line(line: &Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Progress lines until the scan is done, so the caller can show it and tell a stalled scan
/// (a share that stopped answering) from a slow one.
fn progress(sh: &Shared, every: Duration, started: Instant, finished: &AtomicBool) {
    let step = Duration::from_millis(50);
    let mut next = started + every;
    while !finished.load(Ordering::Relaxed) {
        thread::sleep(step);
        if Instant::now() < next {
            continue;
        }
        next += every;
        print_line(&json!({
            "progress": true,
            "files": sh.seen_files.load(Ordering::Relaxed),
            "dirs": sh.seen_dirs.load(Ordering::Relaxed),
            "bytes": sh.seen_bytes.load(Ordering::Relaxed),
            "ms": started.elapsed().as_millis() as u64,
        }));
    }
}

/// Exits when stdin closes: the program that started the scan has quit or cancelled it.
fn watch_stdin() {
    thread::spawn(|| {
        let mut buf = [0u8; 64];
        let mut stdin = io::stdin();
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => std::process::exit(3),
                Ok(_) => {}
            }
        }
    });
}

pub fn main() {
    let o = parse();
    if o.watch_stdin {
        watch_stdin();
    }
    #[cfg(target_os = "macos")]
    kopialens_disk::mac::leave_all_as_it_is();
    let started = Instant::now();
    let root_meta = fs::metadata(&o.root);
    let sh = Shared {
        queue: Mutex::new(Queue { tasks: Vec::new(), active: 0, done: false }),
        wake: Condvar::new(),
        stop: AtomicBool::new(false),
        limited: AtomicBool::new(false),
        nodes: Mutex::new(vec![Node::default()]),
        hits: Mutex::new(Vec::new()),
        errors: AtomicU64::new(0),
        unreadable: Mutex::new(Vec::new()),
        other_fs: Mutex::new(Vec::new()),
        links: Mutex::new(HashSet::new()),
        seen_files: AtomicU64::new(0),
        seen_dirs: AtomicU64::new(0),
        seen_bytes: AtomicU64::new(0),
        root_dev: root_meta.as_ref().ok().and_then(device),
        deadline: o.time.map(|t| started + t),
    };
    let chain = if o.mode == Mode::Totals { vec![0] } else { Vec::new() };
    let finished = AtomicBool::new(false);
    match &root_meta {
        Ok(m) if m.is_dir() => {
            sh.queue.lock().unwrap_or_else(PoisonError::into_inner).tasks.push(Task { path: o.root.clone(), depth: 0, chain });
            thread::scope(|s| {
                if let Some(every) = o.progress {
                    let (shared, done) = (&sh, &finished);
                    s.spawn(move || progress(shared, every, started, done));
                }
                let workers: Vec<_> = (0..o.threads).map(|_| s.spawn(|| worker(&sh, &o))).collect();
                for w in workers {
                    let _ = w.join();
                }
                finished.store(true, Ordering::Relaxed);
            });
        }
        Ok(m) if m.is_file() && o.mode == Mode::Totals => {
            let mut nodes = sh.nodes.lock().unwrap_or_else(PoisonError::into_inner);
            nodes[0].size = m.len();
            nodes[0].files = 1;
        }
        Ok(_) => {}
        Err(_) => {
            sh.errors.fetch_add(1, Ordering::Relaxed);
            note(&sh.unreadable, &o.root);
        }
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let nodes = sh.nodes.into_inner().unwrap_or_else(PoisonError::into_inner);
    let complete = !sh.stop.load(Ordering::Relaxed);
    if o.mode == Mode::Totals {
        for n in &nodes {
            let line = json!({"rel": n.rel, "size": n.size, "files": n.files, "dirs": n.dirs, "complete": !n.cut});
            let _ = writeln!(out, "{line}");
        }
    } else {
        for h in sh.hits.into_inner().unwrap_or_else(PoisonError::into_inner) {
            let _ = writeln!(out, "{h}");
        }
    }
    let end = json!({
        "end": true,
        "complete": complete,
        "limited": sh.limited.load(Ordering::Relaxed),
        "errors": sh.errors.load(Ordering::Relaxed),
        "unreadable": sh.unreadable.into_inner().unwrap_or_else(PoisonError::into_inner),
        "other_fs": sh.other_fs.into_inner().unwrap_or_else(PoisonError::into_inner),
        "ms": started.elapsed().as_millis() as u64,
    });
    let _ = writeln!(out, "{end}");
    let _ = out.flush();
}
