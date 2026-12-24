//! Copies of the indexes: earlier versions beside each one, a copy in a folder somebody chose, and the notice when a
//! damaged index was replaced by one of them.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use kopialens_index::versions::{self, Recovered};
use kopialens_state::audit::Entry;
use kopialens_state::now;
use kopialens_state::random;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::own::Own;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, sent};

/// Notices that are kept, also when they were read.
const NOTICES: usize = 20;

fn engine_folder(own: &Own, repo: &str) -> PathBuf {
    own.data.join("engine").join(format!("repo{repo}"))
}

/// Where the copy of a repository's index belongs, if somebody chose a folder for copies.
pub fn place(own: &Own, repo: &str) -> Option<PathBuf> {
    let chosen = own.settings.text("index_backup_dir");
    (!chosen.is_empty()).then(|| Path::new(&chosen).join(format!("repo{repo}")))
}

fn status_file(own: &Own) -> PathBuf {
    own.data.join("index_backup_status.json")
}

fn is_within(path: &Path, folder: &Path) -> bool {
    let whole = |p: &Path| {
        // The folder may not exist yet, but what it lies in does
        let there = p.ancestors().find_map(|a| fs::canonicalize(a).ok().map(|c| c.join(p.strip_prefix(a).unwrap_or(Path::new("")))));
        PathBuf::from(there.unwrap_or_else(|| p.to_path_buf()).display().to_string().to_lowercase())
    };
    // By whole names, so that a separator at the end makes no difference
    whole(path).starts_with(whole(folder))
}

/// Brings the copy of an index up to date and notes how that went. Only one at a time for each repository, whoever
/// wants it.
pub fn sync(own: &Own, repo: &Repo) -> Value {
    let Some(to) = place(own, &repo.id) else { return json!({"repo": repo.id, "skipped": true}) };
    let folder = engine_folder(own, &repo.id);
    let mut status = json!({"at": now(), "path": to});
    if !folder.join("manifest.json").is_file() {
        (status["ok"], status["note"]) = (json!(true), json!("not indexed yet"));
        note(own, &repo.id, &status);
        return status;
    }
    let lock = fs::File::create(folder.join(".copying"));
    let _turn = match &lock {
        Ok(file) if file.try_lock().is_err() => {
            tracing::info!("the index of repository {} is being copied already", repo.id);
            return json!({"repo": repo.id, "busy": true});
        }
        other => other,
    };
    let done = if is_within(&to, &own.data) {
        Err("the copy folder is inside KopiaLens's own data folder - pick another drive".to_owned())
    } else {
        versions::copy(&folder, &to, &repo.id, repo.record["unique_id"].as_str().unwrap_or_default())
    };
    match done {
        Ok(c) => {
            for (name, value) in [
                ("ok", json!(true)),
                ("files", json!(c.files)),
                ("bytes", json!(c.bytes)),
                ("copied", json!(c.new_files)),
                ("generation", json!(c.generation)),
                ("encrypted", json!(c.encrypted)),
            ] {
                status[name] = value;
            }
            tracing::info!("the index of repository {} was copied to {}: {} files, {} new, {} MB", repo.id, to.display(), c.files, c.new_files, c.bytes / 1_000_000);
        }
        Err(why) => {
            (status["ok"], status["error"]) = (json!(false), json!(why.chars().take(300).collect::<String>()));
            tracing::warn!("the index of repository {} couldn't be copied to {}: {why}", repo.id, to.display());
        }
    }
    note(own, &repo.id, &status);
    status
}

fn note(own: &Own, repo: &str, status: &Value) {
    let file = status_file(own);
    let mut all = own.vault.read_json(&file).filter(Value::is_object).unwrap_or_else(|| json!({}));
    all[repo] = status.clone();
    own.vault.write_json(&file, &all);
}

fn is_being_copied(own: &Own, repo: &str) -> bool {
    fs::File::open(engine_folder(own, repo).join(".copying")).is_ok_and(|f| f.try_lock().is_err())
}

/// The versions kept of an index, each with the disk space only it holds, and the last copy.
fn report(own: &Own, repo: &Repo) -> Value {
    let folder = engine_folder(own, &repo.id);
    let current = fs::read(folder.join("manifest.json")).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok()).unwrap_or_default();
    let mut seen: Vec<String> =
        current["tables"].as_object().into_iter().flat_map(|t| t.values()).filter_map(Value::as_array).flatten().filter_map(|f| f.as_str().map(str::to_owned)).collect();
    let mut shown = vec![];
    for one in versions::kept(&folder) {
        let files: Vec<String> = one.manifest.tables.into_values().flatten().filter(|f| !seen.contains(f)).collect();
        let bytes: u64 = files.iter().filter_map(|f| fs::metadata(folder.join(f)).ok()).map(|m| m.len()).sum();
        shown.push(json!({"generation": one.manifest.generation, "published_at": one.published, "bytes": bytes}));
        seen.extend(files);
    }
    let copy = own.vault.read_json(&status_file(own)).map_or(Value::Null, |mut all| all[&repo.id].take());
    json!({"repo": repo.id, "versions": shown, "copying": is_being_copied(own, &repo.id), "copy": copy})
}

// ---- when a damaged index was replaced

fn notices_file(own: &Own) -> PathBuf {
    own.data.join("index_notices.json")
}

/// Remembers that an earlier version took the place of a damaged one, for the page and for the server to tell about.
pub fn note_recovery(own: &Own, repo: &str, why: &str, from: &Recovered) {
    let info = json!({
        "repo": repo, "from": if from.from_copy { "copy" } else { "kept" }, "generation": from.generation, "version_at": from.made, "reason": why.chars().take(300).collect::<String>(),
    });
    tracing::warn!(
        "the index of repository {repo} was damaged ({why}): the {} takes its place until the next run",
        if from.from_copy { "copy in the other folder" } else { "version kept before" }
    );
    let file = notices_file(own);
    let mut all = own.vault.read_json(&file).and_then(|n| n.as_array().cloned()).unwrap_or_default();
    let mut notice = info.clone();
    (notice["id"], notice["at"], notice["kind"]) = (json!(random::hex(6)), json!(now()), json!("recovered"));
    all.push(notice);
    let from = all.len().saturating_sub(NOTICES);
    own.vault.write_json(&file, &json!(all[from..]));
    own.audit.write("KopiaLens", Entry { event: "executed", action: "index_recovered", repo: Some(repo), summary: info, ..Entry::default() });
}

/// Tells about recoveries nobody was told of yet.
pub fn tell_pending(app: &App) {
    let file = notices_file(&app.own);
    let Some(Value::Array(mut all)) = app.own.vault.read_json(&file) else { return };
    let is_set = |n: &Value, name: &str| n[name] == true;
    let mut has_told = false;
    for notice in all.iter_mut().filter(|n| !is_set(n, "alerted") && !is_set(n, "dismissed")) {
        let body = "The current index was damaged, so KopiaLens switched to the last good copy. The next index run brings it up to date.";
        crate::engine::alert(app, notice["repo"].as_str(), "warn", "Index switched to a backup copy", body);
        notice["alerted"] = json!(true);
        has_told = true;
    }
    if has_told {
        app.own.vault.write_json(&file, &json!(all));
    }
}

/// Puts an earlier version in the place of an index that can't be read. Whether there was one.
pub fn recover(app: &App, repo: &str, why: &str) -> bool {
    let copy = place(&app.own, repo);
    match versions::recover(&app.indexes.folder(repo), copy.as_deref()) {
        Ok(Some(from)) => {
            note_recovery(&app.own, repo, why, &from);
            tell_pending(app);
            true
        }
        Ok(None) => {
            tracing::error!("the index of repository {repo} is damaged ({why}) and there is no earlier version: the next run makes it again from kopia");
            false
        }
        Err(e) => {
            tracing::error!("the index of repository {repo} is damaged ({why}), and an earlier version couldn't take its place: {e}");
            false
        }
    }
}

// ---- the routes

fn indexed(app: &App) -> Vec<Repo> {
    app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo).cloned().collect()
}

pub async fn list(app: Shared, _: Asked) -> Answer {
    if app.stand_in.is_some() {
        return Err(Refusal::NotOurs);
    }
    let work = move || {
        let repos: Vec<Value> = indexed(&app).iter().map(|r| report(&app.own, r)).collect();
        let copying = app.passes.is_copying.load(Ordering::Acquire) || repos.iter().any(|r| r["copying"] == true);
        json!({"keep": app.own.settings.count("index_keep_versions", 1).min(3), "dir": app.own.settings.text("index_backup_dir"), "copying": copying, "repos": repos})
    };
    sent(apart(work).await?)
}

/// Copies every index now, one after another, behind the answer.
pub async fn copy_now(app: Shared, _: Asked) -> Answer {
    if app.stand_in.is_some() {
        return Err(Refusal::NotOurs);
    }
    if app.own.settings.text("index_backup_dir").is_empty() {
        return Err(Refusal::bad("Choose a folder first."));
    }
    if app.passes.is_copying.swap(true, Ordering::AcqRel) {
        return sent(json!({"started": false}));
    }
    std::thread::spawn(move || {
        for repo in indexed(&app) {
            sync(&app.own, &repo);
        }
        app.passes.is_copying.store(false, Ordering::Release);
    });
    sent(json!({"started": true}))
}
