//! Whether a repository's maintenance runs right now, who runs it, and since when. It can keep a drive busy for hours,
//! and everything else that needs the drive then waits.
//!
//! For KopiaLens's own jobs that is known. A kopia server, KopiaLens's own or another app's, writes it into its log on
//! this computer, which is only read here; the repository isn't touched. Maintenance on another computer can't be seen.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use memchr::memmem;
use serde_json::{Value, json};

use crate::coexist::{View, label};
use crate::repos::Repo;
use crate::{App, run};

/// Read at a time, from the end of a log to its beginning. KopiaUI's logs have parts of 50 MB.
const PART: u64 = 4 << 20;
/// Longer than any line that counts, so that none is missed where two parts meet.
const LINE: u64 = 256;
const MODULE: &[u8] = b" maintenance ";

/// Full or quick, and since when.
type Run = (bool, f64);

/// How far the log of each kopia server was read, by its process.
#[derive(Default)]
pub struct Logs(Mutex<HashMap<u32, Place>>);

struct Place {
    /// The log's name up to the number of its part.
    name: String,
    part: u32,
    at: u64,
    now: Option<Run>,
}

/// What a line says: that maintenance began, or `Some(None)`, that it ended.
fn said(line: &str) -> Option<Option<Run>> {
    let mut words = line.trim_end().splitn(4, ' ');
    let (time, _, module, rest) = (words.next()?, words.next()?, words.next()?, words.next()?);
    if module != "maintenance" {
        return None;
    }
    if let Some(mode) = rest.strip_prefix("Running ").and_then(|r| r.strip_suffix(" maintenance...")) {
        let since = time.parse::<jiff::Timestamp>().ok()?;
        return Some(Some((mode == "full", since.as_microsecond() as f64 / 1e6)));
    }
    rest.strip_prefix("Finished ").and_then(|r| r.strip_suffix(" maintenance.")).map(|_| None)
}

/// The last thing a log says about maintenance from a place on, and its length.
fn last_said(path: &Path, from: u64) -> Option<(Option<Option<Run>>, u64)> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let mut end = length;
    let mut part = vec![];
    while end > from {
        let start = end.saturating_sub(PART).max(from);
        file.seek(SeekFrom::Start(start)).ok()?;
        part.clear();
        (&mut file).take((end - start + LINE).min(length - start)).read_to_end(&mut part).ok()?;
        for hit in memmem::rfind_iter(&part, MODULE) {
            let begin = part[..hit].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            let stop = part[hit..].iter().position(|b| *b == b'\n').map(|i| hit + i);
            // The rest of a line that is being written comes with the next look
            let Some(found) = stop.and_then(|stop| said(std::str::from_utf8(&part[begin..stop]).ok()?)) else { continue };
            return Some((Some(found), length));
        }
        end = start;
    }
    Some((None, length))
}

/// Where kopia writes its logs when nobody tells it another place.
fn usual_folder() -> Option<PathBuf> {
    let home = |rest: &[&str]| std::env::var_os("HOME").map(|h| rest.iter().fold(PathBuf::from(h), |p, r| p.join(r)));
    if let Some(folder) = std::env::var_os("KOPIA_LOG_DIR").filter(|f| !f.is_empty()) {
        return Some(folder.into());
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home(&["Library", "Logs"])
    } else {
        std::env::var_os("XDG_CACHE_HOME").filter(|f| !f.is_empty()).map(PathBuf::from).or_else(|| home(&[".cache"]))
    };
    base.map(|b| b.join("kopia"))
}

/// The newest log of a process, up to the number of its part. Its number may have belonged to another one before.
fn log_name(folder: &Path, process: u32) -> Option<String> {
    let mark = format!("-{process}-server-start.");
    let names = fs::read_dir(folder).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok());
    names.filter(|n| n.starts_with("kopia-")).filter_map(|n| Some(n[..n.find(&mark)? + mark.len()].to_owned())).max()
}

impl Logs {
    /// Whether the kopia server of a process runs maintenance.
    fn of(&self, folder: &Path, process: u32) -> Option<Run> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !all.contains_key(&process) {
            // Those of servers that are gone; a living one is found again
            if all.len() > 50 {
                all.clear();
            }
            all.insert(process, Place { name: log_name(folder, process)?, part: 0, at: 0, now: None });
        }
        let place = all.get_mut(&process)?;
        let file = |part: u32| folder.join(format!("{}{part}.log", place.name));
        let newest = (place.part..).take_while(|p| file(p + 1).is_file()).count() as u32 + place.part;
        let mut found = None;
        let mut read_to = 0;
        for part in (place.part..=newest).rev() {
            let from = if part == place.part { place.at } else { 0 };
            let (last, length) = last_said(&file(part), from)?;
            if part == newest {
                read_to = length;
            }
            if last.is_some() {
                found = last;
                break;
            }
        }
        (place.part, place.at) = (newest, read_to.saturating_sub(LINE));
        if let Some(found) = found {
            place.now = found;
        }
        place.now
    }
}

/// The maintenance that runs on a repository now, for the page.
pub fn now(app: &App, repo: &Repo, view: &View) -> Value {
    let shown = |app: &str, (is_full, since): Run| json!({"app": app, "label": label(app), "full": is_full, "since": since});
    if let Some(run) = app.jobs.maintenance(&repo.id) {
        return shown("kopialens", run);
    }
    if let Some(run) = view.by_hand {
        return json!({"app": "kopia", "label": "Kopia", "full": run.0, "since": run.1});
    }
    let logs = |app: &str| if app == "kopialens" { run::kopia_logs().map(Path::to_owned) } else { usual_folder() };
    // BlinkDisk's kopia keeps its logs elsewhere
    let servers = view.running.iter().filter(|s| s.0 != "blinkdisk");
    servers.filter_map(|(name, process, ..)| Some(shown(name, app.upkeep.of(&logs(name)?.join("cli-logs"), *process)?))).next().unwrap_or(Value::Null)
}
