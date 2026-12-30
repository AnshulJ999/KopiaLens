//! Answers kept on disk, so that a page never waits for kopia: what was found out last, and when. Losing one costs
//! no more than asking again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use kopialens_state::now;
use kopialens_state::vault::Vault;
use serde_json::{Value, json};

pub struct Saved {
    folder: PathBuf,
    vault: Arc<Vault>,
    known: Mutex<HashMap<String, (f64, Value)>>,
}

impl Saved {
    pub fn new(data: &Path, vault: Arc<Vault>) -> Self {
        Saved { folder: data.join("engine").join("answers"), vault, known: Mutex::default() }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }

    /// The answer and when it was given, in seconds since 1970.
    pub fn get(&self, name: &str) -> Option<(f64, Value)> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = known.get(name) {
            return Some(found.clone());
        }
        let mut kept = self.vault.read_json(&self.file(name))?;
        let found = (kept["at"].as_f64()?, kept["answer"].take());
        known.insert(name.to_owned(), found.clone());
        Some(found)
    }

    pub fn put(&self, name: &str, answer: &Value) {
        let at = now();
        self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_owned(), (at, answer.clone()));
        // They name files and folders of the backups, so they are as private as the index
        self.vault.write_with_index(&self.file(name), json!({"at": at, "answer": answer}).to_string().as_bytes());
    }

    pub fn forget(&self, name: &str) {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).remove(name);
        let _ = std::fs::remove_file(self.file(name));
    }

    /// Replaces a part of an answer. The rest stays as old as it is.
    pub fn amend(&self, name: &str, with: impl FnOnce(&mut Value)) {
        let Some((at, mut answer)) = self.get(name) else { return };
        with(&mut answer);
        self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_owned(), (at, answer.clone()));
        self.vault.write_with_index(&self.file(name), json!({"at": at, "answer": answer}).to_string().as_bytes());
    }

    /// The answer would still be the same now.
    pub fn renew(&self, name: &str) {
        if let Some(known) = self.known.lock().unwrap_or_else(PoisonError::into_inner).get_mut(name) {
            known.0 = now();
        }
    }

    /// Makes an answer count as old, so that the next one who needs it asks again.
    pub fn age(&self, name: &str) {
        if let Some((_, answer)) = self.get(name) {
            self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_owned(), (0.0, answer));
        }
    }
}
