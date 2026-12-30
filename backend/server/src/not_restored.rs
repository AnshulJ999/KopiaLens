//! What a restore couldn't restore. Told to go on, kopia ends as if all had worked, and only writes a line for each thing
//! it left out and their number in its last one.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Kept in memory, and with a job of the past. The log has them all.
const IN_MEMORY: usize = 1000;
/// Of so many files it is known which ones were there already.
const KEPT: usize = 100_000;
pub const IN_HISTORY: usize = 200;
/// How often a destination or a storage is looked for while one thing after another fails.
const LOOK: Duration = Duration::from_secs(1);

const SEPARATOR: &str = if cfg!(windows) { "\\" } else { "/" };

#[derive(Default)]
pub struct NotRestored {
    pub count: usize,
    folders: usize,
    items: Vec<Value>,
    /// Files that are there already, differ from the backup, and were to stay as they are.
    pub kept: usize,
    /// Their paths, with the target.
    pub kept_paths: HashSet<PathBuf>,
    /// kopia's lines about errors since it last gave their number.
    lines: usize,
    /// What kopia's last lines say it wrote or found there already.
    pub written: u64,
    looked: Option<Instant>,
}

/// Why a restore that goes on over errors has to end all the same.
pub enum End {
    Full,
    TargetGone,
    StorageGone,
    /// Somebody wants it to stop at the first error.
    Asked,
}

impl End {
    pub fn sentence(&self) -> &'static str {
        match self {
            End::Full => "The disk is full, so restoring stopped.",
            End::TargetGone => "The destination can't be reached any more, so restoring stopped.",
            End::StorageGone => "The repository's storage can't be reached any more, so restoring stopped.",
            End::Asked => "Restoring stopped at the first error, because Continue on errors is off.",
        }
    }
}

/// kopia's reason in one word for the page.
pub fn why(said: &str) -> &'static str {
    let said = said.to_lowercase();
    let has = |any: &[&str]| any.iter().any(|a| said.contains(a));
    if has(&[
        "unable to open object",
        "unable to open snapshot file",
        "unexpected content error",
        "error reading directory",
        "content not found",
        "blob not found",
        "object not found",
    ]) {
        "unreadable"
    } else if has(&["not enough space", "no space left", "disk quota exceeded"]) {
        "full"
    } else if has(&["used by another process", "another process has locked", "text file busy"]) {
        "in_use"
    } else if has(&["access is denied", "permission denied", "operation not permitted", "read-only file system"]) {
        "denied"
    } else if has(&["syntax is incorrect", "file name too long", "invalid name"]) {
        "name"
    } else {
        "other"
    }
}

/// kopia's reason and the path below the destination, from `<reason> on <path>`. Both can hold an " on " of their own,
/// but where the reason names the file, that settles it.
fn parted(text: &str) -> (&str, &str) {
    const NOT_THE_PATH: [&str; 3] = [" on the disk", " on device", " on the device"];
    let all: Vec<(&str, &str)> = text.match_indices(" on ").map(|(i, on)| (&text[..i], &text[i + on.len()..])).collect();
    let named = |(reason, path): &&(&str, &str)| !path.is_empty() && reason.contains(&format!("{SEPARATOR}{}", path.replace('/', SEPARATOR)));
    let is_path = |(reason, _): &&(&str, &str)| !NOT_THE_PATH.iter().any(|n| text[reason.len()..].starts_with(n));
    let whole = || (text.strip_suffix(" on").unwrap_or(text), "");
    all.iter().find(named).or_else(|| all.iter().find(is_path)).copied().unwrap_or_else(whole)
}

/// Whether kopia left something alone only because it is there already. It calls that an error.
fn is_there_already(line: &str) -> bool {
    let is_file = line.contains("unable to create \"") && line.contains("\", it already exists on");
    is_file || line.contains("will not overwrite existing symlink on") || line.contains("\" already exists and is not a symlink on")
}

/// The number before a word: `Restored 12 files, 3 directories`.
fn number_before(text: &str, word: &str) -> u64 {
    let Some((before, _)) = text.split_once(word) else { return 0 };
    before.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Whether the folder a target lies in is gone, such as a drive somebody has unplugged.
pub fn is_gone(target: &Path) -> bool {
    let root: PathBuf = target.components().take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir)).collect();
    let above = if cfg!(windows) { root.as_path() } else { target.parent().unwrap_or(target) };
    !above.as_os_str().is_empty() && !above.exists()
}

/// One command of a restore.
pub struct Restore<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub is_archive: bool,
    /// Files that are there already stay as they are.
    pub keeps: bool,
    pub stops_at_errors: bool,
}

impl NotRestored {
    /// Takes one line of kopia's. Why the restore has to end, if it does.
    pub fn take(&mut self, line: &str, restore: &Restore, storage: impl FnOnce() -> Option<PathBuf>) -> Option<End> {
        let target = restore.to;
        if let Some(rest) = line.strip_prefix("Restored ") {
            self.written += number_before(rest, " files") + number_before(rest, " symbolic links");
            self.written += rest.split_once(", skipped ").and_then(|(_, r)| r.split(' ').next()?.parse::<u64>().ok()).unwrap_or(0);
            // Lines can be missing where kopia's words change one day; its own count is always there
            let counted: usize = rest.split_once(", ignored ").and_then(|(_, r)| r.split(' ').next()?.parse().ok()).unwrap_or(0);
            self.count += counted.saturating_sub(std::mem::take(&mut self.lines));
            return None;
        }
        let line = line.strip_prefix("ignored error ")?;
        self.lines += 1;
        if restore.keeps && is_there_already(line) {
            self.kept += 1;
            if self.kept_paths.len() < KEPT {
                self.kept_paths.insert(Path::new(target).join(parted(line).1.replace('/', SEPARATOR)));
            }
            return None;
        }
        let (said, path) = parted(line);
        let why = why(said);
        // The very thing asked for: kopia couldn't look into it, but a folder's id says what it is
        let is_folder = if path.is_empty() { restore.from.starts_with('k') } else { !said.starts_with("copy file") && !said.starts_with("create symlink") };
        self.count += 1;
        self.folders += usize::from(is_folder);
        if self.items.len() < IN_MEMORY {
            let below = path.replace('/', SEPARATOR);
            let shown = match (restore.is_archive, below.is_empty()) {
                (_, true) => target.to_owned(),
                (true, _) => below,
                _ => format!("{}{SEPARATOR}{below}", target.trim_end_matches(['\\', '/'])),
            };
            self.items.push(json!({"path": shown, "is_dir": is_folder, "why": why, "said": said.chars().take(500).collect::<String>()}));
        }
        if why == "full" {
            return Some(End::Full);
        }
        if restore.stops_at_errors {
            return Some(End::Asked);
        }
        if self.looked.is_some_and(|at| at.elapsed() < LOOK) {
            return None;
        }
        self.looked = Some(Instant::now());
        if why == "unreadable" { storage().is_some_and(|s| !s.exists()).then_some(End::StorageGone) } else { is_gone(Path::new(target)).then_some(End::TargetGone) }
    }

    /// What kopia said about one thing it left out.
    pub fn said_of(&self, path: &str) -> Option<&str> {
        let bare = |p: &str| p.trim_end_matches(['\\', '/']).to_owned();
        self.items.iter().find(|i| i["path"].as_str().is_some_and(|p| bare(p) == bare(path)))?["said"].as_str()
    }

    /// `most`: how many things are named. `None`: only their number.
    pub fn shown(&self, most: Option<usize>) -> Value {
        let mut out = json!({"count": self.count, "folders": self.folders});
        if let Some(most) = most {
            out["items"] = self.items.iter().take(most).cloned().collect();
        }
        out
    }
}
