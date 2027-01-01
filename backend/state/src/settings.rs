//! `settings.json`. The file holds only what differs from the defaults, so that a changed default reaches
//! everybody who never chose otherwise.

use std::path::Path;
use std::sync::{Arc, LazyLock};

use serde_json::{Map, Value, json};

use crate::backups::Backups;
use crate::document::Document;
use crate::{Error, Result, refused};

/// Settings that have a screen and checks of their own, with the place where they are changed.
pub const ELSEWHERE: &[(&str, &str)] = &[
    ("auth_enabled", "Settings > Account"),
    ("access", "Settings > Remote access"),
    ("access_addresses", "Settings > Remote access"),
    ("allowed_hosts", "Settings > Remote access"),
    ("https", "Settings > Remote access"),
    ("https_cert", "Settings > Remote access"),
    ("https_key", "Settings > Remote access"),
    ("trusted_proxies", "Settings > Remote access"),
    ("bind_host", "settings.json"),
    ("base_path", "settings.json"),
    ("encryption", "Settings > Encryption"),
    ("encryption_level", "Settings > Encryption"),
    ("kopia_path", "Settings > Repositories"),
    ("write_mode", "Settings > Permissions"),
];

/// Kept in the file even when they equal the default, because that depends on the build.
const BY_BUILD: &[&str] = &["control_api", "exp_notes", "experimental", "update_channel"];

const BLOCKS: [&str; 2] = ["kopialens", "backblaze"];

/// How this copy was made, which decides a few defaults.
#[derive(Clone, Copy, Debug, Default)]
pub struct Build {
    /// Made for testers: the experimental section starts switched on.
    pub testing: bool,
    /// A packaged copy, as opposed to one run from its source.
    pub packaged: bool,
    /// The version itself says that it comes before a release.
    pub prerelease: bool,
}

pub struct Settings {
    file: Document,
    defaults: Value,
}

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

impl Settings {
    pub fn new(folder: &Path, kept: Arc<Backups>, build: Build) -> Self {
        Settings { file: Document::new(folder.join("settings.json"), Some(kept), Value::is_object), defaults: defaults(build) }
    }

    pub fn defaults(&self) -> &Value {
        &self.defaults
    }

    /// Every setting: what the file says, and the default for the rest.
    pub fn all(&self) -> Value {
        merged(&self.defaults, &self.file.read())
    }

    /// A setting of KopiaLens itself, or its default.
    pub fn get(&self, name: &str) -> Value {
        self.chosen(name).unwrap_or_else(|| self.defaults["kopialens"][name].clone())
    }

    /// A setting of KopiaLens itself only if somebody chose it.
    pub fn chosen(&self, name: &str) -> Option<Value> {
        self.file.read()["kopialens"].get(name).cloned()
    }

    pub fn count(&self, name: &str, other: usize) -> usize {
        self.get(name).as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(other)
    }

    pub fn text(&self, name: &str) -> String {
        self.get(name).as_str().map(|t| t.trim().to_owned()).unwrap_or_default()
    }

    pub fn is_on(&self, name: &str) -> bool {
        truth(&self.get(name))
    }

    /// The texts of a list, without empty ones.
    pub fn list(&self, name: &str) -> Vec<String> {
        let texts = |v: &Value| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string());
        self.get(name).as_array().map(|l| l.iter().map(texts).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).collect()).unwrap_or_default()
    }

    /// Sets some settings of KopiaLens itself and forgets others.
    pub fn change(&self, new: Map<String, Value>, forget: &[&str]) -> Result<()> {
        self.file.change(|all| {
            let own = block(all, "kopialens");
            forget.iter().for_each(|name| {
                own.shift_remove(*name);
            });
            own.extend(new);
            Ok(())
        })
    }

    /// Sets settings of KopiaLens itself, whatever they are. For screens that check them first.
    pub fn set(&self, new: impl IntoIterator<Item = (String, Value)>) -> Result<()> {
        self.file.change(|all| {
            block(all, "kopialens").extend(new);
            Ok(())
        })
    }

    /// The same, with values equal to their default left out of the file.
    pub fn set_or_default(&self, new: Map<String, Value>) -> Result<()> {
        self.file.change(|all| {
            let names: Vec<(&str, String)> = new.keys().map(|k| ("kopialens", k.clone())).collect();
            block(all, "kopialens").extend(new);
            drop_defaults(all, &self.defaults, &names);
            Ok(())
        })
    }

    /// Saves what the settings screen sends: whole values at the top, single ones in the two blocks.
    pub fn save(&self, sent: Map<String, Value>) -> Result<Value> {
        if let Some(own) = sent.get("kopialens").and_then(object) {
            if let Some((name, place)) = own.keys().find_map(|k| ELSEWHERE.iter().find(|(name, _)| name == k)) {
                let how = if *place == "settings.json" { "Set it in settings.json.".to_owned() } else { format!("Change it in {place}.") };
                return refused(format!("{name} isn't saved here. {how}"));
            }
            if own.contains_key("port") || own.contains_key("control_port") {
                let port = |name: &str| own.get(name).cloned().unwrap_or_else(|| self.get(name));
                let same = |v: Value| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string());
                if !port("port").is_null() && same(port("port")) == same(port("control_port")) {
                    return refused("Use a different port for App and Control.");
                }
            }
        }
        self.file.change(|all| -> Result<()> {
            let mut names = vec![];
            for (name, value) in sent {
                match (BLOCKS.iter().find(|b| **b == name), value) {
                    (Some(b), Value::Object(values)) => {
                        names.extend(values.keys().map(|k| (*b, k.clone())));
                        block(all, b).extend(values);
                    }
                    // A block that isn't one is left out, as if it hadn't been sent
                    (Some(_), _) => {}
                    (None, value) => {
                        if let Some(all) = all.as_object_mut() {
                            all.insert(name.clone(), value);
                        }
                        names.push(("", name));
                    }
                }
            }
            drop_defaults(all, &self.defaults, &names);
            Ok(())
        })?;
        Ok(self.all())
    }
}

fn block<'a>(all: &'a mut Value, name: &str) -> &'a mut Map<String, Value> {
    if !all[name].is_object() {
        all[name] = json!({});
    }
    match &mut all[name] {
        Value::Object(map) => map,
        _ => unreachable!("it was made an object above"),
    }
}

/// Whether a value counts as yes, as loosely as hand-written settings are read.
pub fn truth(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(t) => !t.is_empty(),
        Value::Array(l) => !l.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

fn merged(defaults: &Value, file: &Value) -> Value {
    let mut out = defaults.clone();
    let (Some(all), Some(file)) = (out.as_object_mut(), file.as_object()) else { return out };
    for (name, value) in file {
        match (all.get_mut(name), value) {
            (Some(Value::Object(block)), Value::Object(own)) if BLOCKS.contains(&name.as_str()) => block.extend(own.clone()),
            (Some(Value::Object(_)), _) if BLOCKS.contains(&name.as_str()) => {}
            _ => {
                all.insert(name.clone(), value.clone());
            }
        }
    }
    out
}

/// Equal as a setting: 1 and 1.0 are, 1 and `true` aren't.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

fn drop_defaults(all: &mut Value, defaults: &Value, names: &[(&str, String)]) {
    for (block, name) in names {
        let explicit = BY_BUILD.contains(&name.as_str()) || ELSEWHERE.iter().any(|(n, _)| n == name);
        let (place, default) = if block.is_empty() { (Some(&mut *all), defaults.get(name)) } else { (all.get_mut(*block), defaults[*block].get(name)) };
        let (Some(place), Some(default)) = (place.and_then(Value::as_object_mut), default) else { continue };
        if !explicit && !(block.is_empty() && default.is_object()) && place.get(name).is_some_and(|v| same(v, default)) {
            place.shift_remove(name);
        }
    }
}

fn defaults(build: Build) -> Value {
    static WRITTEN: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("defaults.json")).unwrap_or_else(|e| unreachable!("defaults.json: {e}")));
    let mut out = WRITTEN.clone();
    let own = &mut out["kopialens"];
    own["experimental"] = json!(build.testing);
    own["exp_notes"] = json!(build.testing);
    own["control_api"] = json!(!build.packaged);
    own["update_channel"] = json!(if build.prerelease { "beta" } else { "stable" });
    out
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Refused(e.to_string())
    }
}
