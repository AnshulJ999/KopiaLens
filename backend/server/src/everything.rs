//! Everything, asked through its command line program `es`. It answers from its own index in no time, for local NTFS
//! drives and what else somebody had it index. When it says nothing, nothing is made up.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use kopialens_state::variable;
use serde_json::{Value, json};

use crate::disk::{Entry, Hit};
use crate::{App, run};

/// Everything answers one question after another, so another program's long one can hold up all of ours.
const LIMIT: Duration = Duration::from_secs(20);
/// For the question whether it answers at all.
const SHORT: Duration = Duration::from_secs(4);
/// How long it counts as busy after it didn't answer in time.
const BUSY: Duration = Duration::from_secs(30);
/// `es` says so when Everything doesn't run, which is no fault where it isn't installed.
const NOT_RUNNING: i32 = 8;
const UNKNOWN_SWITCH: i32 = 6;
/// Without this, letters that the console's own code page lacks come back as other ones.
const UTF8: [&str; 2] = ["-cp", "65001"];

/// When it didn't answer in time.
static LATE: Mutex<Option<Instant>> = Mutex::new(None);
/// `es` is too old to know the switch.
static LACKS_UTF8: AtomicBool = AtomicBool::new(false);

/// How many drives wait for a first list from it.
static HELPING: AtomicUsize = AtomicUsize::new(0);

/// Lives as long as a drive waits for a first list from Everything, which answers nobody else meanwhile.
pub struct Helping(());

impl Helping {
    pub fn begin() -> Helping {
        HELPING.fetch_add(1, Ordering::AcqRel);
        Helping(())
    }
}

impl Drop for Helping {
    fn drop(&mut self) {
        HELPING.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn is_helping() -> bool {
    HELPING.load(Ordering::Acquire) > 0
}

fn is_busy() -> bool {
    LATE.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|at| at.elapsed() < BUSY)
}

fn program_folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|v| variable(v)).map(PathBuf::from).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// `es`: the one somebody chose, the one beside this program, the one on the PATH, or the one in Everything's folder.
fn program(app: &App) -> String {
    let chosen = app.own.settings.text("es_path");
    if !chosen.is_empty() {
        return chosen;
    }
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("es.exe")));
    let on_path = || std::env::var_os("PATH").and_then(|all| std::env::split_paths(&all).map(|f| f.join("es.exe")).find(|f| f.is_file()));
    let installed = || program_folders().into_iter().map(|f| f.join("Everything").join("es.exe")).find(|f| f.is_file());
    beside.filter(|f| f.is_file()).or_else(on_path).or_else(installed).map_or_else(|| "es".into(), |f| f.display().to_string())
}

fn ask(app: &App, args: &[&str]) -> String {
    if is_busy() { String::new() } else { ask_within(app, args, LIMIT) }
}

fn ask_within(app: &App, args: &[&str], limit: Duration) -> String {
    let has_utf8 = !LACKS_UTF8.load(Ordering::Relaxed);
    let all: Vec<String> = UTF8.iter().filter(|_| has_utf8).chain(args).map(|a| (*a).to_owned()).collect();
    match run::finish(run::command(&program(app), &all), Some(limit)) {
        Ok(said) if said.code == Some(0) => {
            *LATE.lock().unwrap_or_else(PoisonError::into_inner) = None;
            said.out
        }
        Ok(said) if said.is_late => {
            if LATE.lock().unwrap_or_else(PoisonError::into_inner).replace(Instant::now()).is_none() {
                tracing::warn!("Everything didn't answer within {} s: it is busy with another question", limit.as_secs());
            }
            String::new()
        }
        Ok(said) if said.code == Some(UNKNOWN_SWITCH) && has_utf8 => {
            LACKS_UTF8.store(true, Ordering::Relaxed);
            ask_within(app, args, limit)
        }
        Ok(said) => {
            if said.code != Some(NOT_RUNNING) {
                tracing::warn!("es: code {:?}: {}", said.code, said.err.trim().chars().take(200).collect::<String>());
            }
            String::new()
        }
        Err(e) => {
            tracing::warn!("es couldn't be started: {e}");
            String::new()
        }
    }
}

/// The program to ask it with, where there is one.
pub fn asker(app: &App) -> Option<PathBuf> {
    Some(PathBuf::from(program(app))).filter(|p| cfg!(windows) && p.is_file() && !is_busy())
}

/// Whether Everything itself is installed, whatever its version.
fn is_installed() -> bool {
    let folders = program_folders().into_iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten();
    let starts = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("everything"));
    let has_program =
        |f: PathBuf| std::fs::read_dir(f).into_iter().flatten().flatten().any(|e| starts(&e.path()) && e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")));
    folders.map(|e| e.path()).filter(|p| starts(p)).any(has_program)
}

/// Whether it is there and answers.
pub fn state(app: &App) -> Value {
    if !cfg!(windows) {
        return json!({"supported": false, "installed": false, "running": false, "es_path": ""});
    }
    let program = program(app);
    let is_found = Path::new(&program).is_file();
    let is_running = is_found && (is_helping() || !ask_within(app, &["-n", "1", "-name", "*"], SHORT).trim().is_empty());
    json!({"supported": true, "installed": is_running || is_installed(), "running": is_running, "es_path": program, "es_found": is_found})
}

/// A number stands on the last line.
fn last_number(said: &str) -> Option<u64> {
    said.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(|l| l.parse().unwrap_or(0)).or(Some(0))
}

/// Files below a folder.
pub fn count(app: &App, path: &str) -> Option<u64> {
    last_number(&ask(app, &["-path", path, "file:", "-get-result-count"]))
}

/// Bytes of all files below a folder.
pub fn size(app: &App, path: &str) -> Option<u64> {
    last_number(&ask(app, &["-path", path, "file:", "-get-total-size"]))
}

/// Rows of comma-separated text without their first one, which names the columns. A value in quotes may hold commas,
/// line breaks, and doubled quotes.
fn rows(text: &str) -> Vec<Vec<String>> {
    let (mut out, mut row, mut value) = (vec![], vec![], String::new());
    let (mut is_quoted, mut letters) = (false, text.chars().peekable());
    while let Some(c) = letters.next() {
        match c {
            '"' if is_quoted && letters.peek() == Some(&'"') => {
                value.push('"');
                letters.next();
            }
            '"' => is_quoted = !is_quoted,
            ',' if !is_quoted => row.push(std::mem::take(&mut value)),
            '\r' if !is_quoted => {}
            '\n' if !is_quoted => {
                row.push(std::mem::take(&mut value));
                out.push(std::mem::take(&mut row));
            }
            c => value.push(c),
        }
    }
    if !value.is_empty() || !row.is_empty() {
        row.push(value);
        out.push(row);
    }
    out.into_iter().skip(1).collect()
}

/// What is directly in a folder, folders with the size of all in them.
pub fn children(app: &App, folder: &str) -> Vec<Entry> {
    let said = ask(app, &["-parent", folder, "-csv", "-name", "-size", "-date-modified", "-attributes", "-size-format", "1", "-date-format", "1", "-n", "1000000"]);
    let entry = |r: Vec<String>| {
        let [name, size, changed, attributes, ..] = r.as_slice() else { return None };
        let is_folder = attributes.contains('D');
        Some(Entry {
            name: name.clone(),
            is_folder,
            changed: changed.clone(),
            size: Some(size.parse().unwrap_or(0)),
            files: (!is_folder).then_some(1),
            state: None,
            counted_at: None,
        })
    };
    rows(&said).into_iter().filter_map(entry).collect()
}

/// The files, or the folders, below a folder whose name fits a regular expression, in either case, the biggest first.
/// Everything lists files before folders, whatever their size, so a limit on both together would drop the folders.
pub fn find_named(app: &App, root: &str, expression: &str, is_folder: bool, most: usize) -> Vec<Hit> {
    let (most, kind) = (most.max(1).to_string(), if is_folder { "folder:" } else { "file:" });
    hits(&ask(app, &["-path", root, "-csv", "-full-path-and-name", "-size", "-attributes", "-size-format", "1", "-sort", "size-descending", "-n", &most, kind, "-r", expression]))
}

fn hits(said: &str) -> Vec<Hit> {
    let hit = |r: Vec<String>| {
        let [path, size, attributes, ..] = r.as_slice() else { return None };
        Some(Hit { path: path.clone(), is_folder: attributes.contains('D'), size: Some(size.parse().unwrap_or(0)) })
    };
    rows(said).into_iter().filter_map(hit).collect()
}

/// Everything below a folder whose name fits, the biggest first.
pub fn find(app: &App, root: &str, name: &str, only_folders: bool, most: usize) -> Vec<Hit> {
    let most = most.max(1).to_string();
    let mut args = vec!["-path", root, "-csv", "-full-path-and-name", "-size", "-attributes", "-size-format", "1", "-sort", "size-descending", "-n", &most];
    if only_folders {
        args.push("folder:");
    }
    args.push(name);
    hits(&ask(app, &args))
}
