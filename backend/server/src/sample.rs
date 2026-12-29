//! Sample data: an invented repository to look around in. Few people ever want it, so it is downloaded when somebody asks
//! for it. It is made once (`packaging/sample_data.py`), and its times are moved so that its last backup is a recent one.

use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fancy_regex::{Captures, Regex};
use jiff::ToSpan;
use jiff::civil::DateTime;
use kopialens_index::store::{self, FORMAT};
use kopialens_index::table::Key;
use kopialens_state::{now, random, variable};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::asked::Asked;
use crate::connecting::{give_back, reserve};
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent, web};

/// A new file gets the next number and leaves this one in place, for the versions that ask for it.
const ADDRESS: &str = "https://kopialens.com/downloads/kopialens-sample-data-1.zip";
/// The SHA-256 of that file. Nothing else is ever unpacked.
const CHECKSUM: &str = "2c9ad069a04a4189566e18ccde73014c7ffefac5e66a4843cc187cc77eede80a";
const LARGEST: u64 = 64 << 20;
const LIMIT: Duration = Duration::from_secs(600);
const DAY: f64 = 86_400.0;

/// How far adding the sample is.
pub struct Progress(Mutex<Value>);

impl Default for Progress {
    fn default() -> Self {
        Progress(Mutex::new(json!({"state": "idle"})))
    }
}

impl Progress {
    fn held(&self) -> MutexGuard<'_, Value> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `false`: it is being added already.
    fn begin(&self) -> bool {
        let mut state = self.held();
        let is_first = state["state"] != "building";
        if is_first {
            *state = json!({"state": "building", "started": now()});
        }
        is_first
    }

    fn step(&self, name: &str) {
        self.held()["step"] = json!(name);
    }
}

/// A folder that is gone when nobody needs it any more.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fetch() -> Result<Vec<u8>, String> {
    let address = variable("KOPIALENS_SAMPLE_URL").unwrap_or_else(|| ADDRESS.to_owned());
    let package = web::bytes_from(&address, LIMIT, LARGEST).map_err(|e| format!("The sample data couldn't be downloaded: {e}"))?;
    let sum: String = Sha256::digest(&package).iter().map(|b| format!("{b:02x}")).collect();
    if sum == CHECKSUM { Ok(package) } else { Err("The sample data that arrived isn't the right file. Try again later.".into()) }
}

fn unpack(package: &[u8], to: &Path) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| format!("The sample data couldn't be unpacked: {e}");
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).map_err(|e| text(&e))?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| text(&e))?;
        let name = PathBuf::from(&*file.name().map_err(|e| text(&e))?);
        if file.is_dir() || !name.components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let mut content = vec![];
        file.by_ref().take(LARGEST).read_to_end(&mut content).map_err(|e| text(&e))?;
        let path = to.join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(to)).and_then(|()| std::fs::write(&path, content)).map_err(|e| text(&e))?;
    }
    Ok(())
}

/// Moves every time in what kopia answered.
fn moved(text: &str, by: i64) -> String {
    static TIME: LazyLock<Regex> = LazyLock::new(|| crate::diagnostics::pattern(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?=(?:\.\d+)?(?:Z|\+00:00))"));
    let later = |t: &str| Some(t.parse::<DateTime>().ok()?.checked_add(by.seconds()).ok()?.strftime("%Y-%m-%dT%H:%M:%S").to_string());
    TIME.replace_all(text, |found: &Captures<str>| later(&found[0]).unwrap_or_else(|| found[0].to_owned())).into_owned()
}

/// Adds the sample as a repository of its own and gives its number and name.
fn install(app: &App) -> Result<(String, String), String> {
    let vault = &app.own.vault;
    let key = vault.key().map(Key).filter(|_| vault.covers_index());
    if vault.covers_index() && key.is_none() {
        return Err("KopiaLens is locked. Unlock it first.".into());
    }
    app.sample.step("fetching");
    let package = fetch()?;
    app.sample.step("adding");
    let aside = Aside(app.own.data.join("tmp").join(format!("sample-{}", random::hex(4))));
    unpack(&package, &aside.0)?;
    let read = |name: &str| std::fs::read_to_string(aside.0.join(name)).map_err(|e| format!("The sample data lacks a part: {e}"));
    let about: Value = serde_json::from_str(&read("sample.json")?).map_err(|e| e.to_string())?;
    if about["format"] != FORMAT {
        return Err("This sample data is for another version of KopiaLens.".into());
    }
    // Whole days, so that its backups keep their time of day
    let by = ((now() - about["made"].as_f64().unwrap_or_else(now)) / DAY).floor().max(0.0) as i64 * DAY as i64;
    let index = aside.0.join("index");
    store::redate(&index, by, key.as_ref()).map_err(|e| e.to_string())?;
    store::tidy(&index);
    let answers = moved(&read("replies.json")?, by);

    let id = reserve(app)?;
    let put = || -> Result<(), String> {
        let folder = app.indexes.folder(&id);
        std::fs::create_dir_all(folder.parent().unwrap_or(&folder)).map_err(|e| e.to_string())?;
        kopialens_state::files::replace(&index, &folder).map_err(|e| e.to_string())?;
        kopialens_state::files::save(&app.own.data.join(format!("demo_replies_repo{id}.json")), answers.as_bytes()).map_err(|e| e.to_string())?;
        let mut record = about["record"].clone();
        for (name, value) in
            [("id", json!(id)), ("demo", json!(true)), ("sample", json!(true)), ("source", json!("sample")), ("counts_as_backup", json!(false)), ("status_at", json!(now()))]
        {
            record[name] = value;
        }
        app.repos.change(|all| {
            all["repos"].as_array_mut().ok_or("the list of repositories is damaged")?.push(record);
            Ok(())
        })
    };
    put().inspect_err(|_| {
        let _ = std::fs::remove_dir_all(app.indexes.folder(&id));
        let _ = std::fs::remove_file(app.own.data.join(format!("demo_replies_repo{id}.json")));
        give_back(app, &id);
    })?;
    tracing::info!("the sample data was added as repository {id}");
    Ok((id, about["record"]["name"].as_str().unwrap_or("Sample data").to_owned()))
}

pub async fn state(app: Shared, _: Asked) -> Answer {
    let state = app.sample.held().clone();
    sent(state)
}

pub async fn add(app: Shared, _: Asked) -> Answer {
    if app.repos.list().all.iter().any(|r| r.record["sample"] == true) {
        return Err(Refusal::bad("The sample data is already added."));
    }
    if app.sample.begin() {
        let app = app.clone();
        std::thread::spawn(move || {
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| install(&app))).unwrap_or_else(|_| Err("a fault in KopiaLens".into()));
            let started = app.sample.held()["started"].clone();
            *app.sample.held() = match done {
                Ok((id, name)) => json!({"state": "done", "started": started, "repo": id, "name": name}),
                Err(why) => {
                    tracing::warn!("the sample data couldn't be added: {why}");
                    json!({"state": "error", "started": started, "error": why})
                }
            };
        });
    }
    let state = app.sample.held().clone();
    sent(state)
}
