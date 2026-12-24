//! The repositories, as `repos.json` in the data folder lists them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use kopialens_index::source::PathRules;
use kopialens_state::backups::Backups;
use kopialens_state::document::Document;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Repo {
    #[serde(deserialize_with = "text_or_number")]
    pub id: String,
    #[serde(default = "kopia")]
    pub kind: String,
    #[serde(default)]
    pub demo: bool,
    #[serde(default)]
    short_name: Option<String>,
    #[serde(default)]
    pub path_overrides: HashMap<String, PathRules>,
    /// How much may be changed in this repository, when that differs from the rest.
    #[serde(default)]
    pub write_mode: Option<String>,
    #[serde(default)]
    name: Option<String>,
    /// The file with kopia's connection. `None`: kopia's usual one.
    #[serde(default)]
    pub config_file: Option<String>,
    /// Everything the list says about it.
    #[serde(skip)]
    pub record: serde_json::Value,
    /// How every kopia command for it begins. Filled in where one is about to be made.
    #[serde(skip)]
    pub start: Vec<String>,
}

impl Repo {
    /// Stands for all of them, in a job that isn't one repository's.
    pub fn everything() -> Repo {
        Repo { id: "all".into(), kind: "kopia".into(), ..Repo::default() }
    }

    /// The short name if there is one, else the whole.
    pub fn called(&self) -> String {
        [&self.short_name, &self.name].into_iter().flatten().find(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("repo {}", self.id))
    }

    /// How the repository is called where there is little room.
    pub fn label(&self) -> String {
        self.short_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| if self.kind == "backblaze" { "BZ".into() } else { format!("Repo {}", self.id) })
    }
}

fn kopia() -> String {
    "kopia".into()
}

fn text_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(t) => t,
        other => other.to_string(),
    })
}

#[derive(Default, Clone)]
pub struct Listed {
    pub all: Vec<Repo>,
    /// Separator and case rules by source, which hold in every repository.
    pub rules: HashMap<String, PathRules>,
}

impl Listed {
    pub fn get(&self, id: &str) -> Option<&Repo> {
        self.all.iter().find(|r| r.id == id)
    }
}

/// Reads the file again whenever it has changed. A damaged one is replaced by its last good copy.
pub struct Repos {
    document: Document,
    /// What was read last, and what it says.
    read: Mutex<Option<(Arc<Value>, Arc<Listed>)>>,
}

fn is_list(all: &Value) -> bool {
    all.is_object() && (all["repos"].is_null() || all["repos"].is_array())
}

impl Repos {
    pub fn new(data: &Path, kept: Arc<Backups>) -> Self {
        Repos { document: Document::new(data.join("repos.json"), Some(kept), is_list), read: Mutex::default() }
    }

    /// Changes the whole list. `change` gets the file's content.
    pub fn change<T>(&self, change: impl FnOnce(&mut Value) -> Result<T, String>) -> Result<T, String> {
        let done = self.document.change(|all| {
            if !all["repos"].is_array() {
                all["repos"] = json!([]);
            }
            change(all).map_err(kopialens_state::Error::Refused)
        });
        done.map_err(|e| e.to_string())
    }

    /// Sets some facts about one repository. `null` takes a fact away.
    pub fn set(&self, id: &str, facts: Vec<(&str, Value)>) -> Result<(), String> {
        self.change(|all| {
            let is_it = |r: &Value| r["id"].as_str().map_or_else(|| r["id"].to_string(), str::to_owned) == id;
            let one = all["repos"].as_array_mut().and_then(|a| a.iter_mut().find(|r| is_it(r))).and_then(Value::as_object_mut);
            let one = one.ok_or_else(|| format!("unknown repo: {id}"))?;
            for (name, value) in facts {
                if value.is_null() {
                    one.shift_remove(name);
                } else {
                    one.insert(name.to_owned(), value);
                }
            }
            Ok(())
        })
    }

    pub fn list(&self) -> Arc<Listed> {
        let now = self.document.read();
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, list)) = read.as_ref().filter(|(seen, _)| Arc::ptr_eq(seen, &now)) {
            return list.clone();
        }
        let list = Arc::new(listed(&now));
        *read = Some((now, list.clone()));
        list
    }
}

fn listed(file: &Value) -> Listed {
    let records = file["repos"].as_array().into_iter().flatten();
    let all: Vec<Repo> = records
        .filter_map(|r| {
            let read: serde_json::Result<Repo> = serde_json::from_value(r.clone());
            read.map(|repo| Repo { record: r.clone(), ..repo }).inspect_err(|e| tracing::warn!("a repository record was skipped: {e}")).ok()
        })
        .collect();
    let rules = all.iter().flat_map(|r| r.path_overrides.clone()).collect();
    Listed { all, rules }
}
