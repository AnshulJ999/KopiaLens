//! Copies of KopiaLens's own configuration files, never of a repository.
//!
//! Each stands in `config-backups/<time>-<kind>/` with an `info.json`. Every kind keeps its own number of
//! copies. Beside them, `last-good/` holds each file as it was last saved, for the day one of them is damaged.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::document::read_json;
use crate::files::{Lock, replace, save};
use crate::{Error, Result, now, random, refused};

pub const GROUPS: [&str; 4] = ["settings", "repos", "accounts", "keys"];
/// How many copies of a kind are kept.
pub const KEEP: [(&str, usize); 5] = [("change", 10), ("weekly", 4), ("upgrade", 3), ("manual", 10), ("safety", 5)];
/// Seconds between two copies made because something changed.
const CHANGE_GAP: f64 = 600.0;
const WEEK: f64 = 7.0 * 86400.0;
const MOST_NOTICES: usize = 20;

pub type Files = BTreeMap<String, Vec<u8>>;

pub struct Backups {
    folder: PathBuf,
    version: String,
    /// When the last copy because of a change was made; `None` until the folder was looked at.
    last_change: Mutex<Option<f64>>,
}

pub fn group_of(name: &str) -> Option<&'static str> {
    match name {
        "settings.json" | "ui_state.json" | "drives.json" | "set-aside.json" => Some("settings"),
        "repos.json" => Some("repos"),
        "users.json" => Some("accounts"),
        "keystore.json" | "keystore-2.json" => Some("keys"),
        _ if name.starts_with("keystore-") && name.ends_with(".kdb") => Some("keys"),
        _ => None,
    }
}

/// Whether a file could be put to use: JSON files must hold an object, key files anything at all.
fn is_whole(name: &str, content: &[u8]) -> bool {
    if name.ends_with(".json") { read_json(content).is_some_and(|v| v.is_object()) } else { !content.is_empty() }
}

/// `20261224-121530-change`, or with a number after the time when one second held several.
fn is_id(name: &str) -> bool {
    let digits = |t: &str, n: usize| t.len() == n && t.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = name.split('-').collect();
    let (middle, kind) = match parts[..] {
        [day, time, kind] if digits(day, 8) && digits(time, 6) => (None, kind),
        [day, time, more, kind] if digits(day, 8) && digits(time, 6) => (Some(more), kind),
        _ => return false,
    };
    middle.is_none_or(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit())) && KEEP.iter().any(|(k, _)| *k == kind)
}

fn stamp() -> String {
    jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y%m%d-%H%M%S").to_string()
}

impl Backups {
    /// `folder`: where the configuration files are.
    pub fn new(folder: &Path, version: &str) -> Self {
        Backups { folder: folder.to_owned(), version: version.to_owned(), last_change: Mutex::default() }
    }

    fn root(&self) -> PathBuf {
        self.folder.join("config-backups")
    }

    fn turn(&self) -> MutexGuard<'_, Option<f64>> {
        self.last_change.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The configuration files there are now.
    fn live(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        names.retain(|n| group_of(n).is_some() && self.folder.join(n).is_file());
        names.sort_unstable();
        names
    }

    /// Every copy, the newest first.
    pub fn list(&self) -> Vec<Value> {
        let mut out: Vec<Value> = fs::read_dir(self.root()).into_iter().flatten().flatten().filter_map(|e| self.described(&e.file_name().into_string().ok()?)).collect();
        out.sort_by(|a, b| b["at"].as_f64().unwrap_or(0.0).total_cmp(&a["at"].as_f64().unwrap_or(0.0)).then_with(|| b["id"].as_str().cmp(&a["id"].as_str())));
        out
    }

    fn described(&self, id: &str) -> Option<Value> {
        let folder = self.root().join(id);
        if !is_id(id) {
            return None;
        }
        let info = read_json(&fs::read(folder.join("info.json")).ok()?).filter(Value::is_object)?;
        let (mut files, mut size) = (vec![], 0);
        for entry in fs::read_dir(&folder).ok()?.flatten() {
            if let Some(name) = entry.file_name().into_string().ok().filter(|n| n != "info.json") {
                size += entry.metadata().map_or(0, |m| m.len());
                files.push(name);
            }
        }
        files.sort_unstable();
        let mut groups: Vec<&str> = files.iter().filter_map(|f| group_of(f)).collect();
        groups.sort_unstable();
        groups.dedup();
        let text = |name: &str| info[name].as_str().unwrap_or_default().to_owned();
        Some(json!({"id": id, "kind": info["kind"], "at": info["at"], "app_version": text("app_version"), "note": text("note"), "files": files, "groups": groups, "size": size}))
    }

    /// Copies every configuration file. `None` when there is nothing to copy yet, or it failed.
    pub fn create(&self, kind: &str, note: &str) -> Option<Value> {
        self.copy(&mut self.turn(), kind, note)
    }

    fn copy(&self, last_change: &mut Option<f64>, kind: &str, note: &str) -> Option<Value> {
        let live = self.live();
        // Nobody has chosen anything on a fresh install
        if !live.iter().any(|n| n == "settings.json" || n == "users.json") {
            return None;
        }
        let (root, stamp) = (self.root(), stamp());
        let id = (1..).map(|n| if n == 1 { format!("{stamp}-{kind}") } else { format!("{stamp}-{n}-{kind}") }).find(|id| !root.join(id).exists())?;
        let draft = root.join(format!(".tmp-{id}"));
        let made = || -> io::Result<()> {
            fs::create_dir_all(&draft)?;
            for name in &live {
                fs::copy(self.folder.join(name), draft.join(name))?;
            }
            let info = json!({"kind": kind, "at": now(), "app_version": self.version, "note": note, "files": live});
            fs::write(draft.join("info.json"), serde_json::to_vec_pretty(&info)?)?;
            replace(&draft, &root.join(&id))
        };
        if let Err(e) = made() {
            tracing::warn!("the configuration backup ({kind}) failed: {e}");
            let _ = fs::remove_dir_all(&draft);
            return None;
        }
        if kind == "change" {
            *last_change = Some(now());
        }
        let keep = KEEP.iter().find(|(k, _)| *k == kind).map_or(0, |(_, n)| *n);
        for old in self.list().iter().filter(|b| b["kind"] == kind).skip(keep) {
            if let Some(id) = old["id"].as_str() {
                let _ = fs::remove_dir_all(root.join(id));
            }
        }
        tracing::info!("configuration backup {id} ({} files)", live.len());
        self.described(&id)
    }

    fn newest(&self, kind: &str) -> Option<f64> {
        self.list().iter().find(|b| b["kind"] == kind).map(|b| b["at"].as_f64().unwrap_or(0.0))
    }

    /// Before a change is saved: keeps the state from before a burst of them.
    pub fn before_change(&self) {
        let mut last = self.turn();
        let at = *last.get_or_insert_with(|| self.newest("change").unwrap_or(-1.0));
        if now() - at >= CHANGE_GAP {
            self.copy(&mut last, "change", "");
        }
    }

    pub fn weekly(&self) {
        if self.newest("weekly").is_none_or(|at| now() - at >= WEEK) {
            self.create("weekly", "");
        }
    }

    /// Before the first run of another version, and the weekly copy.
    pub fn at_start(&self) {
        let mut state = self.state();
        let before = state["last_version"].as_str().unwrap_or_default().to_owned();
        if before != self.version {
            if !before.is_empty() && self.newest("upgrade").is_none_or(|at| now() - at >= 60.0) {
                self.create("upgrade", &format!("before {before} -> {}", self.version));
            }
            state["last_version"] = json!(self.version);
            self.keep_state(&state);
        }
        self.weekly();
    }

    /// Keeps what was just saved as the last good copy.
    pub fn remember(&self, name: &str, content: &[u8]) {
        if let Err(e) = save(&self.root().join("last-good").join(name), content) {
            tracing::debug!("the last good copy of {name} wasn't kept: {e}");
        }
    }

    fn state(&self) -> Value {
        fs::read(self.root().join("state.json")).ok().and_then(|t| read_json(&t)).filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    fn keep_state(&self, state: &Value) {
        let saved = serde_json::to_vec_pretty(state).map_err(io::Error::from).and_then(|t| save(&self.root().join("state.json"), &t));
        if let Err(e) = saved {
            tracing::warn!("the state of the configuration backups couldn't be saved: {e}");
        }
    }

    /// A configuration file is damaged: sets it aside and puts the newest good copy back. Whether there was one.
    pub fn recover(&self, name: &str) -> bool {
        let path = self.folder.join(name);
        let mut kept = None;
        if path.exists() {
            let aside = format!("{name}.damaged-{}", stamp());
            if let Err(e) = replace(&path, &self.folder.join(&aside)) {
                tracing::error!("{name} is damaged and can't be set aside: {e}");
                return false;
            }
            kept = Some(aside);
        }
        let last_good = self.root().join("last-good").join(name);
        let changed = fs::metadata(&last_good).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64());
        let mut candidates = vec![("last-good".to_owned(), json!(changed), last_good)];
        candidates.extend(self.list().iter().filter_map(|b| b["id"].as_str().map(|id| (id.to_owned(), b["at"].clone(), self.root().join(id).join(name)))));
        let found = candidates.into_iter().find_map(|(id, at, file)| Some((id, at, fs::read(file).ok().filter(|c| is_whole(name, c))?)));
        let mut notice = json!({"id": random::hex(6), "at": now(), "file": name, "kept_as": kept});
        let restored = found.is_some_and(|(id, at, content)| {
            let done = save(&path, &content).inspect_err(|e| tracing::error!("{name} couldn't be put back: {e}")).is_ok();
            if done {
                tracing::warn!("{name} was damaged; the copy from {id} was put back");
                notice["backup_id"] = json!(id);
                notice["backup_at"] = at;
            }
            done
        });
        notice["kind"] = json!(if restored { "recovered" } else { "reset" });
        if !restored {
            tracing::error!("{name} was damaged and there is no good copy of it; starting from the defaults");
        }
        let _turn = self.turn();
        let mut state = self.state();
        let mut notices = state["notices"].as_array().cloned().unwrap_or_default();
        notices.push(notice);
        let first = notices.len().saturating_sub(MOST_NOTICES);
        state["notices"] = json!(notices[first..]);
        self.keep_state(&state);
        restored
    }

    pub fn notices(&self) -> Vec<Value> {
        self.state()["notices"].as_array().map(|l| l.iter().filter(|n| n["dismissed"] != true).cloned().collect()).unwrap_or_default()
    }

    pub fn dismiss(&self, id: &str) {
        let _turn = self.turn();
        let mut state = self.state();
        for notice in state["notices"].as_array_mut().into_iter().flatten().filter(|n| n["id"] == id) {
            notice["dismissed"] = json!(true);
        }
        self.keep_state(&state);
    }

    /// The files of one copy.
    pub fn files(&self, id: &str) -> Result<Files> {
        let folder = self.root().join(id);
        if !is_id(id) || !folder.is_dir() {
            return refused("unknown backup");
        }
        let unreadable = |e| Error::Unreadable(id.to_owned(), e);
        let mut out = Files::new();
        for entry in fs::read_dir(&folder).map_err(unreadable)?.flatten() {
            if let Some(name) = entry.file_name().into_string().ok().filter(|n| group_of(n).is_some()) {
                out.insert(name, fs::read(entry.path()).map_err(unreadable)?);
            }
        }
        Ok(out)
    }

    /// Puts the files of the chosen groups in place, after a copy of what is there now. Every file is looked at
    /// first, so that a broken one never replaces a working one.
    pub fn put_back(&self, files: &Files, groups: &[String], note: &str) -> Result<(Vec<String>, Option<String>)> {
        let chosen: Vec<(&String, &Vec<u8>)> = files.iter().filter(|(n, _)| group_of(n).is_some_and(|g| groups.iter().any(|c| c == g))).collect();
        let damaged: Vec<&str> = chosen.iter().filter(|(n, c)| !is_whole(n, c)).map(|(n, _)| n.as_str()).collect();
        if !damaged.is_empty() {
            return refused(format!("damaged in the backup: {}", damaged.join(", ")));
        }
        let safety = self.create("safety", note).and_then(|b| b["id"].as_str().map(str::to_owned));
        for (name, content) in &chosen {
            let path = self.folder.join(name);
            let _lock = Lock::of(&path);
            let own = (*name == "users.json").then(|| with_secret_of(content, fs::read(&path).ok().as_deref()));
            save(&path, own.as_deref().unwrap_or(content)).map_err(|e| Error::Unsaved((*name).clone(), e))?;
        }
        let names: Vec<String> = chosen.into_iter().map(|(n, _)| n.clone()).collect();
        tracing::info!("configuration put back ({note}): {}", names.join(", "));
        Ok((names, safety))
    }

    /// The files of the chosen groups as they go out of the house: without the secret that signs cookies.
    pub fn to_export(&self, groups: &[String]) -> Result<Files> {
        let mut out = Files::new();
        for name in self.live().into_iter().filter(|n| group_of(n).is_some_and(|g| groups.iter().any(|c| c == g))) {
            let content = fs::read(self.folder.join(&name)).map_err(|e| Error::Unreadable(name.clone(), e))?;
            let content = if name == "users.json" { with_secret_of(&content, None) } else { content };
            out.insert(name, content);
        }
        Ok(out)
    }

    /// A configuration file as it is now.
    pub fn current(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.folder.join(name)).ok()
    }

    pub fn version(&self) -> &str {
        &self.version
    }
}

/// `users.json` with the secret of `own`, or with none: this install keeps its own, and never hands it out.
pub fn with_secret_of(content: &[u8], own: Option<&[u8]>) -> Vec<u8> {
    let Some(Value::Object(mut accounts)) = read_json(content) else { return content.to_vec() };
    accounts.shift_remove("secret");
    if let Some(secret) = own.and_then(read_json).and_then(|v| v.get("secret").cloned()).filter(|s| s.as_str().is_some_and(|t| !t.is_empty())) {
        accounts.insert("secret".into(), secret);
    }
    serde_json::to_vec_pretty(&accounts).unwrap_or_else(|_| content.to_vec())
}
