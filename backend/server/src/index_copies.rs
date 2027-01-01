//! Copies of what KopiaLens can't do without: earlier versions beside each index, and the folder somebody chose for a copy of
//! the indexes, the lists of the drives, and the configuration with its key files, from which a new install can go on.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use kopialens_disk::record::copy_record;
use kopialens_index::versions::{self, Recovered};
use kopialens_state::audit::Entry;
use kopialens_state::backups::{Files, GROUPS, group_of};
use kopialens_state::document::read_json;
use kopialens_state::now;
use kopialens_state::random;
use kopialens_state::recovery::{RecoveryKey, Typed};
use kopialens_state::vault::Vault;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::own::Own;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, coexist, connecting, drives, recovery, sent, temporary};

const CONFIG: &str = "config";
const DRIVES: &str = "drives";
/// How each repository is reached, with its password: only there while KopiaLens encrypts its own data, and locked like that.
const CONNECTIONS: &str = "connections.json";
/// What the recovery key opens. It is locked by itself, so it is there without encryption, too.
const RECOVERY: &str = "recovery-key.json";
/// Connections from a copy that aren't made again yet, in the data folder.
const WAITING: &str = "connections-waiting.json";
/// Seconds between two tries, as a drive may not be plugged in yet, and until nobody tries any more.
const TRY_AGAIN: f64 = 3600.0;
const GIVE_UP: f64 = 30.0 * 86400.0;
/// Tells whose copy it is. Without the configuration nobody could use the rest, so it stands beside that.
const ABOUT: &str = "info.json";
/// Stands in the data folder while a copy is taken over: which install made it. When that breaks off, it can go on.
const TAKING: &str = "taking-over.json";
/// Seconds after which nobody is taking over a copy any more.
const TAKING_TIME: f64 = 86400.0;
/// Seconds between two copies of a drive's lists, and before one that failed is tried again.
const GAP: f64 = 20.0 * 3600.0;
const AGAIN: f64 = 3600.0;
const OF_ANOTHER: &str = "This folder holds the copy of another KopiaLens install. Take that copy over, or choose another folder.";
const INSIDE: &str = "This folder is inside KopiaLens's own data folder. Choose a folder on another disk.";
const OF_A_STRANGER: &str = "This folder already has a folder called config that isn't KopiaLens's. Choose another folder.";

/// Notices that are kept, also when they were read.
const NOTICES: usize = 20;

fn engine_folder(own: &Own, repo: &str) -> PathBuf {
    own.data.join("engine").join(format!("repo{repo}"))
}

/// The folder somebody chose for the copy.
fn chosen(own: &Own) -> Option<PathBuf> {
    Some(own.settings.text("index_backup_dir")).filter(|c| !c.is_empty()).map(PathBuf::from)
}

/// Where the copy of a repository's index belongs, if somebody chose a folder for copies.
pub fn place(own: &Own, repo: &str) -> Option<PathBuf> {
    Some(chosen(own)?.join(format!("repo{repo}")))
}

fn about(folder: &Path) -> Option<Value> {
    fs::read(folder.join(CONFIG).join(ABOUT)).ok().and_then(|t| read_json(&t)).filter(Value::is_object)
}

/// Whether the copy in a folder may be written over. After a drive has died it can be all there is left, so a new install
/// must never take its place by itself. Neither may it touch what another program keeps there.
fn may_write(own: &Own, folder: &Path) -> Result<(), String> {
    if is_within(folder, &own.data) {
        return Err(INSIDE.into());
    }
    let about = about(folder);
    if about.is_none() && fs::read_dir(folder.join(CONFIG)).is_ok_and(|mut d| d.next().is_some()) {
        return Err(OF_A_STRANGER.into());
    }
    let owner = about.and_then(|a| a["install"].as_str().map(str::to_owned)).filter(|o| !o.is_empty());
    if owner.is_none() || owner == own.install_id() { Ok(()) } else { Err(OF_ANOTHER.into()) }
}

/// Refuses a folder for the copy right when somebody chooses it. One that doesn't answer is taken, since it can be away now.
pub async fn check_folder(app: &Shared, folder: &str) -> Result<(), Refusal> {
    const PATIENCE: Duration = Duration::from_secs(5);
    let (app, folder) = (app.clone(), PathBuf::from(folder));
    let look = tokio::task::spawn_blocking(move || may_write(&app.own, &folder));
    match tokio::time::timeout(PATIENCE, look).await {
        Ok(Ok(Err(why))) => Err(Refusal::bad(why)),
        _ => Ok(()),
    }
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
    let may = may_write(own, to.parent().unwrap_or(&to));
    let done = may.and_then(|()| versions::copy(&folder, &to, &repo.id, repo.record["unique_id"].as_str().unwrap_or_default()));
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

fn change_statuses(own: &Own, change: impl FnOnce(&mut Value)) {
    static NOTING: Mutex<()> = Mutex::new(());
    let _turn = NOTING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = statuses(own);
    change(&mut all);
    own.vault.write_json(&status_file(own), &all);
}

fn note(own: &Own, repo: &str, status: &Value) {
    change_statuses(own, |all| all[repo] = status.clone());
}

/// How the last copy of everything went: by repository, `drives` by drive, and `config`.
fn statuses(own: &Own) -> Value {
    own.vault.read_json(&status_file(own)).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// The copy of a drive's list in the chosen folder, if that is this install's.
pub fn list_of(app: &App, id: &str) -> Option<PathBuf> {
    let folder = chosen(&app.own).filter(|f| may_write(&app.own, f).is_ok())?;
    Some(folder.join(DRIVES).join(id)).filter(|f| f.join("manifest.json").is_file())
}

fn sync_drive(app: &App, id: &str) {
    let Some(folder) = chosen(&app.own) else { return };
    // The list can be opened and compared meanwhile, only not replaced. One that is being made is copied later
    let Some(_still) = drives::keep_still(app, id) else { return };
    let to = folder.join(DRIVES).join(id);
    let done = may_write(&app.own, &folder).and_then(|()| copy_record(&drives::folder(app, id), &to).map_err(|e| e.to_string()));
    let status = match done {
        Ok(c) => {
            tracing::info!("the list of drive {id} was copied to {}: {} files, {} new, {} MB", to.display(), c.files, c.new_files, c.bytes / 1_000_000);
            json!({"at": now(), "path": to, "ok": true, "files": c.files, "copied": c.new_files, "bytes": c.bytes})
        }
        Err(why) => {
            tracing::warn!("the list of drive {id} couldn't be copied to {}: {why}", to.display());
            json!({"at": now(), "path": to, "ok": false, "error": why.chars().take(300).collect::<String>()})
        }
    };
    change_statuses(&app.own, |all| {
        if !all[DRIVES].is_object() {
            all[DRIVES] = json!({});
        }
        all[DRIVES][id] = status;
    });
}

/// How the configuration files were when they were copied last, so that the other drive isn't woken for nothing.
type Stamps = Vec<(String, SystemTime, u64)>;
static COPIED: Mutex<Option<(PathBuf, Stamps)>> = Mutex::new(None);

fn stamps(app: &App) -> Stamps {
    let own = &app.own;
    let all = fs::read_dir(&own.config).into_iter().flatten().flatten();
    let of = |name: String, path: &Path| {
        let about = fs::metadata(path).ok()?;
        Some((name, about.modified().ok()?, about.len()))
    };
    let mut out: Stamps = all.filter_map(|e| of(e.file_name().into_string().ok().filter(|n| group_of(n).is_some())?, &e.path())).collect();
    out.extend(indexed(app).iter().filter_map(|r| of(format!("connection of {}", r.id), &coexist::connection_file(r))));
    out.push((format!("recovery {}", recovery::stamp(app)), SystemTime::UNIX_EPOCH, 0));
    // A password can change without any of these files, so all is looked at once a day anyway
    let day = Duration::from_secs((now() / 86400.0) as u64 * 86400);
    out.push(("day".into(), SystemTime::UNIX_EPOCH + day, u64::from(own.vault.covers_index()) + u64::from(own.vault.is_open())));
    out.sort_unstable();
    out
}

fn is_config_copied(app: &App, folder: &Path) -> bool {
    COPIED.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|(f, s)| f == folder && *s == stamps(app))
}

/// Copies how the repositories are reached, where KopiaLens encrypts its own data. How many, and of how many the password
/// isn't known. `None`: they are left out.
fn write_connections(app: &App, folder: &Path) -> std::io::Result<Option<(usize, usize)>> {
    let (vault, to) = (&app.own.vault, folder.join(CONFIG).join(CONNECTIONS));
    if !vault.covers_index() {
        return if to.exists() { fs::remove_file(&to).map(|()| None) } else { Ok(None) };
    }
    if !vault.is_open() {
        return Ok(None);
    }
    let (mut all, mut unknown) = (serde_json::Map::new(), 0);
    for repo in indexed(app) {
        let file = coexist::connection_file(&repo);
        let connection = coexist::read_connection(&file);
        if connection.as_object().is_none_or(|c| c.is_empty()) {
            continue;
        }
        let password = temporary::saved_password(&file);
        unknown += usize::from(password.is_none());
        all.insert(repo.id.clone(), json!({"connection": connection, "password": password}));
    }
    let count = all.len();
    let text = serde_json::to_vec(&Value::Object(all))?;
    // Encrypted anew it never looks the same, so its content decides whether it is written
    if vault.read(&to).as_ref() != Some(&text) && !vault.write_with_index(&to, &text) {
        return Err(std::io::Error::other("the connections to the repositories couldn't be encrypted"));
    }
    Ok(Some((count, unknown)))
}

/// Copies what the recovery key opens. How many repositories it can connect again.
fn write_recovery(app: &App, folder: &Path) -> std::io::Result<usize> {
    let to = folder.join(CONFIG).join(RECOVERY);
    let Some(text) = recovery::for_copy(app) else {
        return if to.exists() { fs::remove_file(&to).map(|()| 0) } else { Ok(0) };
    };
    if fs::read(&to).ok().as_ref() != Some(&text) {
        kopialens_state::files::save(&to, &text)?;
    }
    Ok(read_json(&text).map_or(0, |all| recovery::count(&all)))
}

/// The same at once, when a key was turned off.
pub fn sync_recovery(app: &App) {
    if let Some(folder) = chosen(&app.own).filter(|f| about(f).is_some() && may_write(&app.own, f).is_ok())
        && let Err(e) = write_recovery(app, &folder)
    {
        tracing::warn!("the copy folder still holds what the recovery key opened: {e}");
    }
}

/// Whether the copy folder holds what a recovery key opens. One that is away may, too.
pub fn has_recovery(app: &App) -> bool {
    let Some(folder) = chosen(&app.own) else { return false };
    folder.join(CONFIG).join(RECOVERY).exists() || !folder.exists() && statuses(&app.own)[CONFIG]["by_key"].as_u64().unwrap_or(0) > 0
}

/// When the configuration was copied last into the folder that is chosen now, if that went well.
pub fn config_copy(app: &App) -> Option<f64> {
    let (folder, last) = (chosen(&app.own)?, statuses(&app.own)[CONFIG].take());
    let is_it = last["ok"] == true && last["path"].as_str() == folder.join(CONFIG).to_str();
    last["at"].as_f64().filter(|_| is_it)
}

fn write_config(own: &Own, folder: &Path, files: &Files) -> std::io::Result<()> {
    use kopialens_state::files::save;
    let to = folder.join(CONFIG);
    let computer = gethostname::gethostname().to_string_lossy().into_owned();
    let tell = |names: &BTreeSet<String>| {
        let about = json!({"install": own.install_id(), "computer": computer, "at": now(), "app_version": own.backups.version(), "files": names});
        save(&to.join(ABOUT), &serde_json::to_vec_pretty(&about)?)
    };
    let before: BTreeSet<String> = about(folder).and_then(|a| serde_json::from_value(a["files"].clone()).ok()).unwrap_or_default();
    let new: BTreeSet<String> = files.keys().cloned().collect();
    // First whose folder this is and which files are its own, so that one that breaks off can go on
    if before != new {
        tell(&before.union(&new).cloned().collect())?;
    }
    for (name, content) in files {
        if fs::read(to.join(name)).ok().as_ref() != Some(content) {
            save(&to.join(name), content)?;
        }
    }
    // A key file that was replaced has another name than the new one
    for old in before.difference(&new).filter(|n| group_of(n).is_some()).map(|n| to.join(n)).filter(|f| f.is_file()) {
        fs::remove_file(old)?;
    }
    tell(&new)
}

/// Copies settings, repositories, accounts, and key files. The last are locked with the password or the recovery key.
fn sync_config(app: &App) {
    let own = &app.own;
    let Some(folder) = chosen(own) else { return };
    let seen = stamps(app);
    let groups = GROUPS.map(str::to_owned);
    let done = may_write(own, &folder)
        .and_then(|()| own.backups.to_export(&groups).map_err(|e| e.to_string()))
        .and_then(|files| write_config(own, &folder, &files).map_err(|e| e.to_string()))
        .and_then(|()| Ok((write_connections(app, &folder).map_err(|e| e.to_string())?, write_recovery(app, &folder).map_err(|e| e.to_string())?)));
    if done.is_ok() {
        *COPIED.lock().unwrap_or_else(PoisonError::into_inner) = Some((folder.clone(), seen));
    }
    let path = folder.join(CONFIG);
    let status = match done {
        Ok((connections, by_key)) => {
            json!({"at": now(), "path": path, "ok": true, "connections": connections.map(|c| c.0), "without_password": connections.map_or(0, |c| c.1), "by_key": by_key})
        }
        Err(why) => {
            tracing::warn!("the configuration couldn't be copied to {}: {why}", path.display());
            json!({"at": now(), "path": path, "ok": false, "error": why.chars().take(300).collect::<String>()})
        }
    };
    note(own, CONFIG, &status);
}

/// Whether the last copy of the configuration failed just now. The drive may not be plugged in, so it is tried again later.
fn is_resting(own: &Own, folder: &Path) -> bool {
    let last = &statuses(own)[CONFIG];
    last["ok"] == false && last["path"].as_str() == folder.join(CONFIG).to_str() && now() - last["at"].as_f64().unwrap_or(0.0) < AGAIN
}

/// The drives whose lists changed since they were copied.
fn due(app: &App) -> Vec<String> {
    let all = statuses(&app.own);
    let is_due = |id: &String| {
        let (last, made) = (&all[DRIVES][id], drives::manifest(app, id).and_then(|m| m.snapshots.last().map(|s| s.at as f64)));
        let (at, is_ok) = (last["at"].as_f64().unwrap_or(0.0), last["ok"] == true);
        let is_elsewhere = chosen(&app.own).is_some_and(|c| last["path"].as_str() != c.join(DRIVES).join(id).to_str());
        let is_busy = [drives::What::List, drives::What::Take].iter().any(|w| drives::is_at_work(app, id, *w));
        !is_busy && made.is_some_and(|m| is_elsewhere || m > at || !is_ok) && (is_elsewhere || now() - at > if is_ok { GAP } else { AGAIN })
    };
    drives::folders(app).into_iter().filter(is_due).collect()
}

fn waiting_file(own: &Own) -> PathBuf {
    own.data.join(WAITING)
}

/// Connections from a copy that aren't made again yet, by repository.
fn waiting(own: &Own) -> Option<Value> {
    let file = waiting_file(own);
    if file.is_file() { own.vault.read_json(&file).filter(Value::is_object) } else { None }
}

/// Makes the connections again that came with a copy, as soon as the password or the recovery key has opened it.
pub fn reconnect(app: &Shared) {
    static IS_BUSY: AtomicBool = AtomicBool::new(false);
    static TRIED: Mutex<f64> = Mutex::new(0.0);
    let file = waiting_file(&app.own);
    if !file.is_file() || app.stand_in.is_some() {
        return;
    }
    let age = fs::metadata(&file).and_then(|m| m.created()).ok().and_then(|t| t.elapsed().ok()).map_or(0.0, |a| a.as_secs_f64());
    if !app.own.vault.is_set_up() || age > GIVE_UP {
        let _ = fs::remove_file(&file);
        return;
    }
    let mut tried = TRIED.lock().unwrap_or_else(PoisonError::into_inner);
    if !app.own.vault.is_open() || now() - *tried < TRY_AGAIN || IS_BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    *tried = now();
    let app = app.clone();
    std::thread::spawn(move || {
        let mut left = waiting(&app.own).and_then(|w| w.as_object().cloned()).unwrap_or_default();
        let ids: Vec<String> = left.keys().cloned().collect();
        for id in ids {
            // Without its password somebody has to connect it again, which the page offers
            let Some(password) = left[&id]["password"].as_str().map(str::to_owned) else {
                left.shift_remove(&id);
                continue;
            };
            match connecting::put_back(&app, &id, &left[&id]["connection"], &password) {
                Ok(()) => drop(left.shift_remove(&id)),
                Err(_) if app.repos.list().get(&id).is_none() => drop(left.shift_remove(&id)),
                Err(why) => {
                    tracing::warn!("repository {id} couldn't be connected with what the copy holds: {why}");
                    left[&id]["error"] = json!(why.chars().take(300).collect::<String>());
                }
            }
        }
        if left.is_empty() {
            let _ = fs::remove_file(waiting_file(&app.own));
        } else {
            let text = serde_json::to_vec(&Value::Object(left)).unwrap_or_default();
            if app.own.vault.covers_index() {
                app.own.vault.write_with_index(&waiting_file(&app.own), &text);
            }
        }
        IS_BUSY.store(false, Ordering::Release);
    });
}

/// Copies what changed, behind everything else. Called once a minute.
pub fn tick(app: &Shared) {
    reconnect(app);
    let may = !app.is_demo && app.stand_in.is_none() && !app.own.vault.is_shut() && !is_taking_over(app);
    let Some(folder) = chosen(&app.own).filter(|_| may) else { return };
    let (lists, has_config) = (due(app), !is_config_copied(app, &folder) && !is_resting(&app.own, &folder));
    if lists.is_empty() && !has_config || app.passes.is_copying.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if has_config {
            sync_config(&app);
        }
        lists.iter().for_each(|id| sync_drive(&app, id));
        app.passes.is_copying.store(false, Ordering::Release);
    });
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
        let all = statuses(&app.own);
        let of_drive = |id: String| json!({"drive": id, "path": drives::manifest(&app, &id).map(|m| m.top.clone()), "copy": all[DRIVES][&id]});
        let lists: Vec<Value> = drives::folders(&app).into_iter().map(of_drive).collect();
        json!({
            "keep": app.own.settings.count("index_keep_versions", 1).min(3), "dir": app.own.settings.text("index_backup_dir"), "copying": copying, "repos": repos, "drives": lists,
            "config": all[CONFIG],
            "waiting": waiting(&app.own).and_then(|w| w.as_object().cloned()).unwrap_or_default().iter().map(|(id, w)| json!({"repo": id, "error": w["error"]})).collect::<Vec<_>>(),
        })
    };
    sent(apart(work).await?)
}

/// Copies everything now, one after another, behind the answer.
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
        sync_config(&app);
        for repo in indexed(&app) {
            sync(&app.own, &repo);
        }
        drives::folders(&app).iter().for_each(|id| sync_drive(&app, id));
        app.passes.is_copying.store(false, Ordering::Release);
    });
    sent(json!({"started": true}))
}

// ---- going on from a copy

fn of_copy(folder: &Path) -> Result<(Value, Files), Refusal> {
    let about = about(folder).ok_or_else(|| Refusal::bad("There is no KopiaLens copy in this folder."))?;
    let mut files = Files::new();
    for entry in fs::read_dir(folder.join(CONFIG)).into_iter().flatten().flatten() {
        if let Some(name) = entry.file_name().into_string().ok().filter(|n| group_of(n).is_some()) {
            files.insert(name, fs::read(entry.path()).map_err(|e| Refusal::failed(e.to_string()))?);
        }
    }
    Ok((about, files))
}

/// What a recovery key opens in a copy.
fn recovery_in(folder: &Path) -> Value {
    fs::read(folder.join(CONFIG).join(RECOVERY)).ok().and_then(|t| read_json(&t)).filter(|v| v["main"].is_object() || v["own"].is_object()).unwrap_or(Value::Null)
}

/// How a copy is opened: with the key to the data of the install that made it, or without one where that wasn't encrypted.
type Opened = (Option<[u8; 32]>, Option<RecoveryKey>);

/// Tries the password or recovery key somebody gave for a copy, before anything is changed here.
fn opened_with(app: &App, folder: &Path, by_key: &Value, secret: &str) -> Result<Opened, Refusal> {
    let refused = |text: &str| Refusal::Said(axum::http::StatusCode::UNAUTHORIZED, text.into());
    let vault = Vault::new(&folder.join(CONFIG), app.own.settings.clone());
    let done = match RecoveryKey::read(secret) {
        _ if secret.trim().is_empty() => return Ok((None, None)),
        Typed::Key(key) if recovery::is_of(by_key, &key) => return Ok((recovery::data_key(by_key, &key), Some(key))),
        Typed::Key(_) => return Err(refused("This recovery key doesn't belong to this copy.")),
        _ if !vault.is_set_up() => {
            return Err(refused(if by_key.is_null() {
                "This copy isn't encrypted and has no recovery key. Leave the field empty."
            } else {
                "This copy opens with its recovery key only. Check it for a typing mistake."
            }));
        }
        Typed::Old(old) => vault.unlock_with_recovery(&old),
        Typed::Mistyped => vault.unlock(secret),
    };
    done.map_err(|_| refused("That isn't the password or recovery key of this copy. Check it and try again."))?;
    Ok((vault.key(), None))
}

/// Connects the repositories of a copy with what its recovery key opens. Those that were connected, and those that weren't.
fn connect_with(app: &App, by_key: &Value, key: &RecoveryKey) -> (Vec<String>, Vec<Value>) {
    let all = recovery::connections(by_key, key);
    let connect = |(id, connection, passwords): &(String, Value, Vec<String>)| {
        let mut why = String::new();
        for password in passwords {
            match connecting::put_back(app, id, connection, password) {
                Ok(()) => return (id.clone(), None),
                Err(e) => why = e,
            }
        }
        (id.clone(), Some(why))
    };
    let done: Vec<(String, Option<String>)> = std::thread::scope(|s| {
        let running: Vec<_> = all.iter().map(|one| s.spawn(|| connect(one))).collect();
        running.into_iter().filter_map(|r| r.join().ok()).collect()
    });
    let (good, bad): (Vec<_>, Vec<_>) = done.into_iter().partition(|(_, why)| why.is_none());
    (good.into_iter().map(|(id, _)| id).collect(), bad.into_iter().map(|(id, why)| json!({"repo": id, "error": why})).collect())
}

fn repositories_in(files: &Files) -> Vec<Value> {
    let repos = files.get("repos.json").and_then(|t| read_json(t)).map(|mut r| r["repos"].take());
    repos.and_then(|r| r.as_array().cloned()).unwrap_or_default().into_iter().filter(|r| r["id"].is_string()).collect()
}

fn lists_in(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder.join(DRIVES)).into_iter().flatten().flatten();
    all.filter(|e| e.path().join("manifest.json").is_file()).filter_map(|e| e.file_name().into_string().ok()).collect()
}

/// The install whose copy is being taken over, and since when.
fn taking(own: &Own) -> Option<Value> {
    fs::read(own.data.join(TAKING)).ok().and_then(|t| read_json(&t))
}

pub fn is_taking_over(app: &App) -> bool {
    taking(&app.own).is_some_and(|t| now() - t["at"].as_f64().unwrap_or(0.0) < TAKING_TIME)
}

/// Whether nothing stands here yet that a copy would mix with, or only what came from this very copy when taking it over broke
/// off.
fn may_take_over(app: &App, about: &Value) -> bool {
    let is_new = !indexed(app).iter().any(|r| app.indexes.folder(&r.id).join("manifest.json").is_file()) && drives::folders(app).is_empty();
    is_new || taking(&app.own).is_some_and(|t| t["install"] == about["install"])
}

/// What the copy in a folder holds.
pub async fn look(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let folder = PathBuf::from(q.needed("dir"));
    q.checked()?;
    let work = move || {
        let (about, files) = of_copy(&folder)?;
        let repos: Vec<Value> = repositories_in(&files)
            .iter()
            .map(|r| json!({"id": r["id"], "name": r["name"], "has_index": folder.join(format!("repo{}", r["id"].as_str().unwrap_or_default())).join("manifest.json").is_file()}))
            .collect();
        Ok::<_, Refusal>(json!({
            "at": about["at"], "computer": about["computer"], "app_version": about["app_version"], "repos": repos, "drives": lists_in(&folder).len(),
            "has_keys": files.keys().any(|n| group_of(n) == Some("keys")), "has_account": files.contains_key("users.json"),
            "has_connections": folder.join(CONFIG).join(CONNECTIONS).is_file(), "by_key": recovery::count(&recovery_in(&folder)),
            "is_ours": about["install"].is_string() && about["install"].as_str().map(str::to_owned) == app.own.install_id(), "may_take_over": may_take_over(&app, &about),
        }))
    };
    sent(apart(work).await??)
}

/// Makes this install go on where the one that wrote a copy has ended.
pub async fn take_over(app: Shared, asked: Asked) -> Answer {
    if app.stand_in.is_some() {
        return Err(Refusal::NotOurs);
    }
    let mut b = asked.body()?;
    let folder = PathBuf::from(b.needed("dir"));
    let secret = b.text_or_empty("secret");
    b.checked()?;
    let actor = asked.caller().actor;
    let work = move || {
        let failed = |e: &dyn std::fmt::Display| Refusal::failed(format!("The copy couldn't be taken over: {e}"));
        let (mut about, mut files) = of_copy(&folder)?;
        if app.is_demo || !may_take_over(&app, &about) {
            return Err(Refusal::bad("This KopiaLens has lists of its own already. Only a new install can take over a copy."));
        }
        let by_key = recovery_in(&folder);
        let (data, key) = opened_with(&app, &folder, &by_key, &secret)?;
        let marker = app.own.data.join(TAKING);
        let since = serde_json::to_vec(&json!({"install": about["install"], "at": now()})).unwrap_or_default();
        kopialens_state::files::save(&marker, &since).map_err(|e| failed(&e))?;
        // The large files first: as long as the configuration isn't in place, nothing has changed here
        let (mut indexes, mut lists) = (0, 0);
        for repo in repositories_in(&files) {
            let name = format!("repo{}", repo["id"].as_str().unwrap_or_default());
            let (from, to) = (folder.join(&name), app.own.data.join("engine").join(&name));
            if from.join("manifest.json").is_file() {
                // One that is there already came in before this broke off
                let is_there = to.join("manifest.json").is_file();
                indexes += usize::from(is_there || versions::recover(&to, Some(&from)).map_err(|e| failed(&e))?.is_some());
            }
        }
        for id in lists_in(&folder) {
            copy_record(&folder.join(DRIVES).join(&id), &drives::folder(&app, &id)).map_err(|e| failed(&e))?;
            lists += 1;
        }
        // Still locked: they are made again once the password or the recovery key was given
        let connections = folder.join(CONFIG).join(CONNECTIONS);
        let has_connections = connections.is_file();
        if has_connections {
            fs::read(&connections).and_then(|c| kopialens_state::files::save(&waiting_file(&app.own), &c)).map_err(|e| failed(&e))?;
        }
        // The folder can have another letter now
        if let Some(mut settings) = files.get("settings.json").and_then(|t| read_json(t)).filter(|s| s["kopialens"].is_object()) {
            settings["kopialens"]["index_backup_dir"] = json!(folder);
            files.insert("settings.json".into(), serde_json::to_vec_pretty(&settings).unwrap_or_default());
        }
        let (restored, _) = app.own.backups.put_back(&files, &GROUPS.map(str::to_owned), "before taking over a copy")?;
        if by_key.is_object() {
            let text = serde_json::to_vec_pretty(&by_key).unwrap_or_default();
            kopialens_state::files::save(app.own.recovery.file(), &text).map_err(|e| failed(&e))?;
        }
        about["install"] = json!(app.own.install_id());
        kopialens_state::files::save(&folder.join(CONFIG).join(ABOUT), &serde_json::to_vec_pretty(&about).unwrap_or_default()).map_err(|e| failed(&e))?;
        fs::remove_file(&marker).map_err(|e| failed(&e))?;
        let summary = json!({"from": folder, "computer": about["computer"], "files": restored, "indexes": indexes, "drives": lists});
        app.own.audit.write(&actor, Entry { event: "config", action: "take-over", summary, ..Entry::default() });
        let (mut connected, mut left) = (vec![], vec![]);
        if let Some(data) = data {
            app.own.vault.give(data);
            reconnect(&app);
        }
        // Without encryption, the copy holds the connections only for the key
        if let Some(key) = key.filter(|_| data.is_none() || !has_connections) {
            (connected, left) = connect_with(&app, &by_key, &key);
        }
        Ok(json!({
            "indexes": indexes, "drives": lists, "restored": restored, "has_connections": has_connections, "restart_needed": true, "is_opened": data.is_some(), "connected": connected, "not_connected": left,
        }))
    };
    sent(apart(work).await??)
}
