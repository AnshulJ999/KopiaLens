//! `settings.json` in the data folder. Read again whenever it changed; a value that isn't there is the
//! caller's default.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde_json::Value;

pub struct Settings {
    file: PathBuf,
    read: Mutex<Option<(SystemTime, Arc<Value>)>>,
}

impl Settings {
    pub fn new(data: &Path) -> Self {
        Settings { file: data.join("settings.json"), read: Mutex::default() }
    }

    fn all(&self) -> Arc<Value> {
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(at) = std::fs::metadata(&self.file).and_then(|m| m.modified()) else { return Arc::default() };
        if let Some((_, all)) = read.as_ref().filter(|r| r.0 == at) {
            return all.clone();
        }
        match std::fs::read(&self.file).map_err(|e| e.to_string()).and_then(|t| serde_json::from_slice::<Value>(&t).map_err(|e| e.to_string())) {
            Ok(all) => {
                let all = Arc::new(all);
                *read = Some((at, all.clone()));
                all
            }
            Err(e) => {
                // A half-written file is read again next time; until then the last good one holds
                tracing::warn!("{} can't be read: {e}", self.file.display());
                read.as_ref().map(|r| r.1.clone()).unwrap_or_default()
            }
        }
    }

    /// One of KopiaLens's own settings.
    pub fn get(&self, name: &str) -> Option<Value> {
        self.all().get("kopialens")?.get(name).filter(|v| !v.is_null()).cloned()
    }

    pub fn count(&self, name: &str, other: usize) -> usize {
        self.get(name).and_then(|v| v.as_u64()).and_then(|n| usize::try_from(n).ok()).unwrap_or(other)
    }
}
