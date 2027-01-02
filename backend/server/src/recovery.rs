//! The recovery key: what it opens, and how that is kept up to date.
//!
//! `recovery-key.json` holds the public half and everything it has locked: the password of each repository, how it is
//! reached, and the key to KopiaLens's own data. Nothing in it opens without the key. The same file lies in the copy folder,
//! and each repository's password also in the repository's own storage, so that the key helps on an empty computer.
//!
//! The private half is only ever here while somebody uses it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use kopialens_state::accounts::{equal, password_fits};
use kopialens_state::audit::Entry;
use kopialens_state::permissions::Mode;
use kopialens_state::recovery::{PublicKey, RecoveryKey, Typed, as_text, in_text};
use kopialens_state::{now, random};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::asked::Asked;
use crate::gate::Caller;
use crate::help::apart;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::storage_file::{self, Storage};
use crate::{Answer, App, Shared, activity, backups, coexist, drives, engine, index_copies, password, sent, temporary};

/// How long a new key waits to be confirmed, and how long the password given for it counts for what follows.
const DRAFT: Duration = Duration::from_secs(3600);
/// Seconds before what couldn't be done in a storage is tried again.
const AGAIN: f64 = 3600.0;
/// Seconds before a password kopia has saved is tried again for a repository the key doesn't cover yet.
const TRY_SAVED: f64 = 86400.0;
const DAY: f64 = 86400.0;
const SETTLE: Duration = Duration::from_secs(30);
const MISTYPED: &str = "This key has a typing mistake. Check it and try again.";
const NOT_THIS: &str = "This key doesn't open anything here.";

/// Something locked, as it waits for its key to be confirmed.
struct Draft {
    public: PublicKey,
    ending: String,
    made: Instant,
    /// The one repository it is for. `None`: it is the key for everything.
    only: Option<String>,
    locked: Map<String, Value>,
    kopialens: Option<Value>,
    has_file: bool,
    is_trusted: bool,
}

/// What is only known while KopiaLens runs.
#[derive(Default)]
pub struct Running {
    drafts: Mutex<HashMap<String, Draft>>,
    /// Proof that the password was given just now.
    tickets: Mutex<HashMap<String, Instant>>,
    /// When somebody typed a repository's password.
    typed: Mutex<HashMap<String, Instant>>,
    is_busy: AtomicBool,
    /// Something changed while the work went on, so it begins once more.
    is_wanted: AtomicBool,
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn unpacked(value: &Value) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(value.as_str()?).ok()
}

fn unauthorized(text: &str) -> Refusal {
    Refusal::Said(StatusCode::UNAUTHORIZED, text.into())
}

fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

fn note(app: &App, actor: &str, action: &str, repo: Option<&str>, summary: Value) {
    app.own.audit.write(actor, Entry { event: "executed", action, repo, summary, ..Entry::default() });
}

// ---- the file

fn change<T>(app: &App, change: impl FnOnce(&mut Value) -> T) -> Result<T, Refusal> {
    app.own.recovery.change(|all| -> Result<T, kopialens_state::Error> { Ok(change(all)) }).map_err(|e| Refusal::failed(e.to_string()))
}

/// The same where nobody waits for an answer.
fn change_quietly(app: &App, how: impl FnOnce(&mut Value)) {
    if let Err(e) = change(app, how) {
        tracing::warn!("what the recovery key covers couldn't be saved: {}", e.sentence());
    }
}

fn main_key(all: &Value) -> Option<PublicKey> {
    PublicKey::read(text(&all["main"]["public"]))
}

/// The key a repository is locked with, or will be: its own or the one for everything.
fn key_for(all: &Value, repo: &str) -> Option<PublicKey> {
    if all["left_out"].as_array().is_some_and(|l| l.iter().any(|r| r == repo)) {
        return None;
    }
    let own = all["own"].as_object().into_iter().flat_map(|o| o.values()).find(|k| k["repo"] == repo);
    own.map_or_else(|| main_key(all), |k| PublicKey::read(text(&k["public"])))
}

/// Whether passwords kopia has saved may be locked in for a repository without anybody typing them. Only where the key was made
/// by somebody who knew KopiaLens's own password: otherwise a key made with one password would collect all the others.
fn is_trusted(all: &Value, repo: &str) -> bool {
    let own = all["own"].as_object().into_iter().flat_map(|o| o.values()).find(|k| k["repo"] == repo);
    own.unwrap_or(&all["main"])["is_trusted"] == true
}

/// The public halves here, each with the repository it is for.
fn keys(all: &Value) -> Vec<(PublicKey, Option<String>)> {
    let own = all["own"].as_object().into_iter().flat_map(|o| o.values()).filter_map(|k| Some((PublicKey::read(text(&k["public"]))?, k["repo"].as_str().map(str::to_owned))));
    main_key(all).map(|k| (k, None)).into_iter().chain(own).collect()
}

/// Why no key can cover a repository.
fn impossible(repo: &Repo) -> Option<&'static str> {
    if repo.kind == "backblaze" {
        Some("backblaze")
    } else if storage_file::of(repo) == Storage::Server {
        Some("server")
    } else {
        None
    }
}

/// Repositories a key can be asked for.
fn coverable(app: &App) -> Vec<Repo> {
    app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo && impossible(r).is_none()).filter_map(|r| app.repo(&r.id).ok()).collect()
}

fn unique(repo: &Repo) -> &str {
    text(&repo.record["unique_id"])
}

// ---- locking

/// Locks the passwords of a repository. The first is the one it most likely has. Nothing is locked without knowing which
/// repository it is, since a password is only ever given back for that very one.
fn locked(key: &PublicKey, repo: &Repo, passwords: &[&str], is_proven: bool) -> Option<Value> {
    let known = Some(unique(repo).to_owned()).filter(|u| !u.is_empty());
    let id = known.or_else(|| storage_file::unique_in(&storage_file::folder(repo)?)).or_else(|| password::unique(repo, passwords.first()?))?;
    let inside = json!({"kopialens_recovery": 1, "repository": id, "passwords": passwords});
    let connection = coexist::read_connection(&coexist::connection_file(repo));
    let whole = json!({"kopialens_recovery": 1, "repository": id, "passwords": passwords, "connection": connection});
    let lock = |what: &Value| Some(BASE64_STANDARD.encode(key.lock(what.to_string().as_bytes())?));
    Some(json!({"key": key.id(), "box": lock(&inside)?, "connection": lock(&whole)?, "made": now(), "is_proven": is_proven, "mark": password::mark(repo)}))
}

/// Puts what was locked in the place of what was there, and notes the file of an earlier key that is still in the storage.
fn keep(all: &mut Value, repo: &str, mut new: Value) {
    let before = all["repos"][repo].take();
    if !before["may_write"].is_null() {
        new["may_write"] = before["may_write"].clone();
    }
    if !before["key"].is_null() && before["key"] != new["key"] && !before["storage"].is_null() {
        stray(all, repo, text(&before["key"]));
    } else if !before["storage"].is_null() {
        // The same file, now with other content
        new["storage"] = json!({"was": true});
    }
    if !all["repos"].is_object() {
        all["repos"] = json!({});
    }
    // The file of a key that was given up and is taken again is the present one
    no_stray(all, repo, text(&new["key"]));
    all["repos"][repo] = new;
}

fn stray(all: &mut Value, repo: &str, key: &str) {
    if !all["strays"].is_array() {
        all["strays"] = json!([]);
    }
    if let Some(list) = all["strays"].as_array_mut().filter(|l| !l.iter().any(|s| s["repo"] == repo && s["key"] == key)) {
        list.push(json!({"repo": repo, "key": key}));
    }
}

fn no_stray(all: &mut Value, repo: &str, key: &str) {
    if let Some(list) = all["strays"].as_array_mut() {
        list.retain(|s| s["repo"] != repo || s["key"] != key);
    }
}

fn lock_in(app: &App, repo: &Repo, passwords: &[&str], is_proven: bool) -> bool {
    let Some(key) = key_for(&app.own.recovery.read(), &repo.id) else { return false };
    let Some(new) = locked(&key, repo, passwords, is_proven) else {
        tracing::error!("the password of repository {} couldn't be locked for the recovery key", repo.id);
        return false;
    };
    change(app, |all| keep(all, &repo.id, new)).is_ok()
}

/// kopia has just opened a repository with this password. `is_typed`: somebody entered it.
pub fn learned(app: &App, id: &str, password: &str, is_typed: bool) {
    if is_typed {
        held(&app.recovery.typed).insert(id.to_owned(), Instant::now());
    }
    let Some(repo) = coverable(app).into_iter().find(|r| r.id == id) else { return };
    if lock_in(app, &repo, &[password], true) {
        look_after(app);
    }
}

/// Before a password is changed: both are locked in, so that the key helps however the change ends. The repository is
/// already kept free for it.
pub fn before_change(app: &App, repo: &Repo, current: &str, new: &str) {
    if lock_in(app, repo, &[new, current], true) {
        carry(app, repo, Some(current));
    }
}

/// After one that didn't happen.
pub fn after_no_change(app: &App, repo: &Repo, current: &str) {
    if lock_in(app, repo, &[current], true) {
        look_after(app);
    }
}

/// A repository was removed from KopiaLens. Its file stays in the storage, as the repository does.
pub fn forget(app: &App, id: &str) {
    if app.own.recovery.read()["repos"][id].is_object() {
        change_quietly(app, |all| {
            for name in ["repos", "own"] {
                if let Some(some) = all[name].as_object_mut() {
                    some.retain(|key, value| key != id && value["repo"] != id);
                }
            }
        });
    }
}

/// Locks in the key to KopiaLens's own data, where it isn't yet.
pub fn cover_own(app: &App) {
    let (all, vault) = (app.own.recovery.read(), &app.own.vault);
    let Some(key) = main_key(&all) else { return };
    let (Some(mark), Some(data)) = (vault.mark(), vault.key()) else { return };
    if all["kopialens"]["of"] == json!(mark) && all["kopialens"]["key"] == json!(key.id()) {
        return;
    }
    if let Some(new) = own_locked(&key, &data, &mark) {
        change_quietly(app, |all| all["kopialens"] = new);
    }
}

fn own_locked(key: &PublicKey, data: &[u8; 32], mark: &str) -> Option<Value> {
    let inside = json!({"kopialens_recovery": 1, "data_key": BASE64_STANDARD.encode(data)});
    Some(json!({"key": key.id(), "of": mark, "box": BASE64_STANDARD.encode(key.lock(inside.to_string().as_bytes())?)}))
}

/// KopiaLens's own data was started over: what opened it opens nothing any more.
pub fn forget_own(app: &App) {
    if !app.own.recovery.read()["kopialens"].is_null() {
        change_quietly(app, |all| all["kopialens"] = Value::Null);
    }
}

// ---- opening

/// Reads what somebody typed as the key, or says what is wrong with it.
pub fn typed(given: &str) -> Result<RecoveryKey, Refusal> {
    match RecoveryKey::read(given) {
        Typed::Key(key) => Ok(key),
        Typed::Old(_) => Err(unauthorized("This is an older recovery key. It opens KopiaLens, but no repository.")),
        Typed::Mistyped => Err(unauthorized(MISTYPED)),
    }
}

fn opened(key: &RecoveryKey, locked: &[u8]) -> Option<Value> {
    let inside: Value = serde_json::from_slice(&key.open(locked)?).ok()?;
    (inside["kopialens_recovery"] == 1).then_some(inside)
}

fn passwords_in(inside: &Value) -> Vec<String> {
    inside["passwords"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

/// Whether this is the key that opens KopiaLens itself.
pub fn is_main(app: &App, key: &RecoveryKey) -> bool {
    main_key(&app.own.recovery.read()).is_some_and(|k| k == key.public())
}

pub fn has_main(app: &App) -> bool {
    main_key(&app.own.recovery.read()).is_some()
}

/// The key to KopiaLens's own data.
pub fn data_key(all: &Value, key: &RecoveryKey) -> Option<[u8; 32]> {
    let inside = opened(key, &unpacked(&all["kopialens"]["box"])?)?;
    unpacked(&inside["data_key"])?.try_into().ok()
}

/// How a copy's repositories are reached, with the passwords to try. By repository.
pub fn connections(all: &Value, key: &RecoveryKey) -> Vec<(String, Value, Vec<String>)> {
    let repos = all["repos"].as_object().into_iter().flatten();
    repos.filter_map(|(id, r)| opened(key, &unpacked(&r["connection"])?).map(|mut i| (id.clone(), i["connection"].take(), passwords_in(&i)))).collect()
}

/// Whether one of the keys of a copy's file is this one.
pub fn is_of(all: &Value, key: &RecoveryKey) -> bool {
    keys(all).iter().any(|(k, _)| *k == key.public())
}

// ---- in the repositories' storages

/// Whether KopiaLens puts the locked password into the storage: where it makes the backups or made the repository, or
/// somebody allowed it.
fn may_write(app: &App, all: &Value, repo: &Repo) -> bool {
    if all["repos"][&repo.id]["may_write"] == true {
        return true;
    }
    let is_ours = repo.record["engine"] == "kopialens" || repo.record["source"] == "created";
    is_ours && app.mode(Some(&repo.id)) >= Mode::NonDestructive
}

fn is_in_storage(one: &Value) -> bool {
    one["storage"]["of"].is_number() && one["storage"]["of"] == one["made"]
}

/// Brings a repository's file up to date. `password`: one that opens it, where that is known already and the repository is
/// kept free for this.
fn carry(app: &App, repo: &Repo, password: Option<&str>) -> bool {
    let all = app.own.recovery.read();
    let one = &all["repos"][&repo.id];
    let (Some(content), true) = (unpacked(&one["box"]), may_write(app, &all, repo)) else { return false };
    let done = storage_file::put(app, repo, text(&one["key"]), &content, password);
    let new = match &done {
        Ok(()) => json!({"at": now(), "of": one["made"]}),
        // The next turn finds it free
        Err(why) if why == storage_file::BUSY => return false,
        Err(why) => {
            tracing::warn!("repository {}: the locked password couldn't be put into its storage: {why}", repo.id);
            json!({"error": why, "tried": now(), "was": !one["storage"].is_null()})
        }
    };
    let made = one["made"].clone();
    change_quietly(app, |all| {
        if all["repos"][&repo.id]["made"] == made {
            all["repos"][&repo.id]["storage"] = new;
        }
    });
    done.is_ok()
}

/// Takes away the files of earlier keys, where the new one has taken their place or none is wanted. `is_asked`: somebody waits
/// for it.
fn clear_strays(app: &App, is_asked: bool) {
    let all = app.own.recovery.read();
    for one in all["strays"].as_array().into_iter().flatten() {
        let (id, key) = (text(&one["repo"]), text(&one["key"]));
        let is_replaced = |r: &Repo| !all["repos"][id].is_object() || is_in_storage(&all["repos"][id]) || !may_write(app, &all, r);
        let is_rested = is_asked || now() - one["tried"].as_f64().unwrap_or(0.0) > AGAIN;
        let gone = match app.repo(id) {
            Ok(repo) if !is_rested || storage_file::is_unplugged(&repo) || !is_replaced(&repo) || app.mode(Some(id)) < Mode::NonDestructive => continue,
            Ok(repo) => match storage_file::remove(app, &repo, key, is_asked) {
                Ok(()) => true,
                // The next turn finds it free
                Err(why) if why == storage_file::BUSY => continue,
                Err(why) => {
                    tracing::warn!("repository {id}: an earlier recovery key's file is still in its storage: {why}");
                    false
                }
            },
            // No longer here, so nobody can reach it
            Err(_) => true,
        };
        change_quietly(app, |all| {
            if gone {
                no_stray(all, id, key);
            } else if let Some(s) = all["strays"].as_array_mut().into_iter().flatten().find(|s| s["repo"] == id && s["key"] == key) {
                s["tried"] = json!(now());
            }
        });
    }
}

/// Whether the file is still in the storage: another computer with the same key can have turned it off.
fn look_in_storage(app: &App, repo: &Repo, is_asked: bool) {
    let all = app.own.recovery.read();
    let one = &all["repos"][&repo.id];
    let every = if storage_file::of(repo) == Storage::Folder { DAY } else { 7.0 * DAY };
    let looked = one["storage"]["looked"].as_f64().or_else(|| one["storage"]["at"].as_f64()).unwrap_or(0.0);
    if !is_in_storage(one) || !is_asked && now() - looked < every {
        return;
    }
    let (Some(content), made) = (unpacked(&one["box"]), one["made"].clone()) else { return };
    let Ok(is_there) = storage_file::holds(app, repo, text(&one["key"]), &content) else { return };
    change_quietly(app, |all| {
        if all["repos"][&repo.id]["made"] == made {
            if is_there {
                all["repos"][&repo.id]["storage"]["looked"] = json!(now());
            } else {
                tracing::warn!("repository {}: the locked password was gone from its storage", repo.id);
                all["repos"][&repo.id]["storage"] = json!({"was": true});
            }
        }
    });
}

/// A repository the key doesn't cover yet, though kopia knows its password: one that was added without typing it.
fn take_in(app: &App, repo: &Repo) {
    let all = app.own.recovery.read();
    let is_meant = key_for(&all, &repo.id).is_some_and(|k| all["repos"][&repo.id]["key"] != json!(k.id()));
    if !is_meant || !is_trusted(&all, &repo.id) || now() - all["tried"][&repo.id].as_f64().unwrap_or(0.0) < TRY_SAVED {
        return;
    }
    if storage_file::is_unplugged(repo) {
        return;
    }
    let Some(saved) = temporary::saved_password(&coexist::connection_file(repo)) else { return };
    let tried = match password::opens(repo, &saved) {
        Ok(true) => {
            lock_in(app, repo, &[&saved], true);
            return;
        }
        Ok(false) => now(),
        // The storage didn't answer, which says nothing about the password
        Err(_) => now() - TRY_SAVED + AGAIN,
    };
    change_quietly(app, |all| {
        if !all["tried"].is_object() {
            all["tried"] = json!({});
        }
        all["tried"][&repo.id] = json!(tried);
    });
}

/// kopia's own file has changed since the password was locked in: another program may have set a new one.
fn look_at_password(app: &App, repo: &Repo) {
    let Some(saved) = temporary::saved_password(&coexist::connection_file(repo)) else { return };
    match password::opens(repo, &saved) {
        Ok(true) => {
            lock_in(app, repo, &[&saved], true);
        }
        Ok(false) => {
            change_quietly(app, |all| {
                all["repos"][&repo.id]["is_outdated"] = json!(true);
                all["repos"][&repo.id]["mark"] = json!(password::mark(repo));
            });
            let body = "Enter it in Settings > Recovery key, so that your recovery key opens this repository again.";
            engine::alert(app, Some(&repo.id), "warn", &format!("{} has a new password", engine::called(repo)), body);
        }
        // Its storage is away: the next turn asks again
        Err(_) => change_quietly(app, |all| all["repos"][&repo.id]["asked"] = json!(now())),
    }
}

/// What has to be done for a repository now. Asks nothing but files on this computer.
fn is_due(app: &App, all: &Value, repo: &Repo) -> (bool, bool) {
    let one = &all["repos"][&repo.id];
    if !one.is_object() {
        return (false, false);
    }
    let is_rested = |at: &Value| now() - at.as_f64().unwrap_or(0.0) > AGAIN;
    let mark = password::mark(repo);
    let is_changed = one["is_outdated"] != true && is_rested(&one["asked"]) && (one["is_proven"] == false || mark.is_some() && json!(mark) != one["mark"]);
    (is_changed, !is_in_storage(one) && may_write(app, all, repo) && is_rested(&one["storage"]["tried"]))
}

/// Once a minute, and after every change: locks in what is missing and brings it to the storages, behind everything else.
pub fn look_after(app: &App) {
    let all = app.own.recovery.read();
    if app.is_demo || app.stand_in.is_some() || app.is_helper || all.as_object().is_none_or(Map::is_empty) {
        return;
    }
    app.recovery.is_wanted.store(true, Ordering::Release);
    let Some(app) = app.me().filter(|a| !a.recovery.is_busy.swap(true, Ordering::AcqRel)) else { return };
    std::thread::spawn(move || {
        app.recovery.is_wanted.store(false, Ordering::Release);
        let work = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cover_own(&app);
            for repo in coverable(&app) {
                take_in(&app, &repo);
                if is_due(&app, &app.own.recovery.read(), &repo).0 {
                    look_at_password(&app, &repo);
                }
                look_in_storage(&app, &repo, false);
                if is_due(&app, &app.own.recovery.read(), &repo).1 {
                    carry(&app, &repo, None);
                }
            }
            clear_strays(&app, false);
        }));
        app.recovery.is_busy.store(false, Ordering::Release);
        if work.is_err() {
            tracing::error!("looking after the recovery key met a fault");
        } else if app.recovery.is_wanted.load(Ordering::Acquire) {
            look_after(&app);
        }
    });
}

/// Lets the work that goes on come to its end, for somebody who wants to say what is left.
fn settle(app: &App) {
    let begun = Instant::now();
    while app.recovery.is_busy.load(Ordering::Acquire) && begun.elapsed() < SETTLE {
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---- how everything stands

/// What has to be typed before a key is made: KopiaLens's password, or where it has none, each repository's.
fn asks_for(app: &App) -> &'static str {
    if app.own.accounts.any() {
        "account"
    } else if app.own.vault.is_set_up() {
        "encryption"
    } else {
        "repositories"
    }
}

/// A demo has no passwords to cover, so it shows how things look once a key was made.
fn state_in_demo(app: &App) -> Value {
    let day = |ago: f64| json!(app.now() - ago * 86_400.0);
    let repos: Vec<Value> = (app.repos.list().all.iter().filter(|r| r.kind == "kopia"))
        .map(|r| {
            json!({
                "repo": r.id, "state": "covered", "why": null, "in_storage": true, "in_copy": false, "may_write": true, "can_allow": false, "error": null,
                "is_proven": true, "own_key": null, "older_key": false, "changed": day(64.0),
            })
        })
        .collect();
    json!({
        "key": {"id": "demo", "created": day(64.0), "checked": day(12.0), "file": true}, "kopialens": true, "repos": repos, "asks_for": "account", "old_key": false,
        "offered": true, "copy": {"folder": "", "elsewhere": false, "at": null}, "renewing": [], "left": 0,
    })
}

fn state(app: &App) -> Value {
    if app.is_demo {
        return state_in_demo(app);
    }
    let all = app.own.recovery.read();
    let copy = index_copies::config_copy(app);
    let is_elsewhere = copy.is_some() && drives::is_copy_elsewhere(app);
    let is_away = |one: &Value| one["storage"]["error"].is_string();
    let about = |key: &Value| json!({"id": key["id"], "created": key["created"], "checked": key["checked"], "file": key["file"]});
    let repos: Vec<Value> = app
        .repos
        .list()
        .all
        .iter()
        .filter(|r| !r.demo)
        .map(|r| {
            let one = &all["repos"][&r.id];
            let own = all["own"].as_object().into_iter().flat_map(|o| o.values()).find(|k| k["repo"] == r.id);
            let wanted = key_for(&all, &r.id).map(|k| k.id());
            let is_current = one.is_object() && one["is_outdated"] != true && wanted.as_deref() == one["key"].as_str();
            let (in_storage, in_copy) = (is_current && is_in_storage(one), is_current && is_elsewhere && copy.is_some_and(|at| at >= one["made"].as_f64().unwrap_or(f64::MAX)));
            let state = match () {
                () if impossible(r).is_some() => "impossible",
                () if all["left_out"].as_array().is_some_and(|l| l.iter().any(|x| *x == r.id)) => "left_out",
                () if wanted.is_none() => "none",
                () if one["is_outdated"] == true => "new_password",
                () if !is_current => "needs_password",
                () if in_storage || in_copy => "covered",
                () => "only_here",
            };
            let is_allowed = may_write(app, &all, r);
            json!({
                "repo": r.id, "state": state, "why": impossible(r), "in_storage": in_storage, "in_copy": in_copy, "may_write": is_allowed,
                "can_allow": !is_allowed && (storage_file::of(r) == Storage::Folder || !app.is_kopia_read_only(r)), "error": if is_away(one) { one["storage"]["error"].clone() } else { Value::Null },
                "is_proven": one["is_proven"] != false, "own_key": own.map(about), "older_key": one.is_object() && !is_current && one["is_outdated"] != true && wanted.is_some(),
                "changed": one["made"],
            })
        })
        .collect();
    let main = &all["main"];
    let has_old = app.own.vault.has_old_recovery();
    let is_covered = !main.is_null() && (!app.own.vault.is_set_up() || all["kopialens"]["key"] == main["id"]);
    json!({
        "key": if main.is_null() { Value::Null } else { about(main) }, "kopialens": is_covered, "repos": repos, "asks_for": asks_for(app), "old_key": has_old,
        "offered": all["asked"] == true, "copy": {"folder": app.own.settings.text("index_backup_dir"), "elsewhere": is_elsewhere, "at": copy},
        "renewing": all["renew"]["repos"].as_array().cloned().unwrap_or_default(), "left": all["strays"].as_array().map_or(0, Vec::len),
    })
}

fn answered(app: &App, more: Value) -> Value {
    let mut out = json!({"ok": true, "state": state(app)});
    if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
        out.extend(more);
    }
    out
}

// ---- proof

/// Whether the person who asks knows KopiaLens's password. `false`: it has none, so each repository's own has to be typed.
fn prove(app: &App, caller: &Caller, given: &str) -> Result<bool, Refusal> {
    let what = asks_for(app);
    if what == "repositories" {
        return Ok(false);
    }
    let accounts = &app.own.accounts;
    let wait = accounts.wait(&caller.address) as i64;
    if wait > 0 {
        return Err(Refusal::Said(StatusCode::TOO_MANY_REQUESTS, format!("Too many attempts. Try again in {wait} s.")));
    }
    let is_right = if what == "account" {
        let pool = accounts.find(&caller.actor).map_or_else(|| accounts.all(), |a| vec![a]);
        !given.is_empty() && pool.iter().any(|a| password_fits(given, &a.password_hash))
    } else {
        app.own.vault.fits(given)
    };
    if is_right {
        accounts.succeeded(&caller.address);
        return Ok(true);
    }
    accounts.failed(&caller.address);
    Err(unauthorized(if given.is_empty() { "Enter your KopiaLens password." } else { "Your KopiaLens password is wrong." }))
}

fn ticket(app: &App) -> String {
    let new = random::hex(16);
    let mut all = held(&app.recovery.tickets);
    all.retain(|_, at| at.elapsed() < DRAFT);
    all.insert(new.clone(), Instant::now());
    new
}

fn has_ticket(app: &App, given: &str) -> bool {
    held(&app.recovery.tickets).iter().any(|(t, at)| equal(t, given) && at.elapsed() < DRAFT)
}

// ---- making a key

/// The file somebody saves: the key, and everything it has locked. It opens without KopiaLens, too.
fn as_file(app: &App, key: &RecoveryKey, locked: &Map<String, Value>) -> String {
    let computer = gethostname::gethostname().to_string_lossy().into_owned();
    let mut out = format!(
        "KopiaLens recovery key\n\n{}\n\nMade on {} on {computer}.\n\n\
         Keep this file as safe as your passwords. Together with your backups, it opens them.\n\n\
         In KopiaLens: choose \"Use recovery key\" wherever a password is asked for, and enter the key or this file.\n\
         Without KopiaLens: each block below opens with the age program, 1.3 or newer (age-encryption.org), and this key:\n{}\n",
        key.shown(),
        jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%-d %B %Y"),
        key.for_age()
    );
    for repo in coverable(app).iter().filter(|r| locked.contains_key(&r.id)) {
        if let Some(content) = unpacked(&locked[&repo.id]["box"]) {
            out += &format!("\n{}\n{}", name_and_place(repo), as_text(&content));
        }
    }
    out
}

fn name_and_place(repo: &Repo) -> String {
    let config = &repo.record["storage"]["config"];
    let place = ["path", "bucket", "container", "url", "host", "remotePath", "folderID"].iter().find_map(|n| config[*n].as_str()).filter(|p| !p.is_empty());
    let name = repo.record["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| engine::called(repo), str::to_owned);
    place.map_or(name.clone(), |p| format!("{name} ({p})"))
}

struct Wanted {
    /// One that somebody has already, instead of a new one.
    key: Option<RecoveryKey>,
    only: Option<String>,
    passwords: Map<String, Value>,
    /// Setup isn't finished: what was typed there just now counts as typed.
    in_setup: bool,
}

/// Makes a key and locks everything it is to open. Nothing counts until it is confirmed.
fn draft(app: &Shared, caller: &Caller, given: &str, wanted: Wanted) -> Result<Value, Refusal> {
    let knows = prove(app, caller, given)?;
    let is_known = wanted.key.is_some();
    let key = wanted.key.or_else(RecoveryKey::new).ok_or_else(|| Refusal::failed("The key couldn't be made."))?;
    let public = key.public();
    let all = app.own.recovery.read();
    let is_meant = |r: &Repo| match &wanted.only {
        Some(only) => r.id == *only,
        // One with a key of its own keeps that, and one that was left out stays out
        None => key_for(&all, &r.id).is_none_or(|k| Some(k) == main_key(&all)) && !all["left_out"].as_array().is_some_and(|l| l.iter().any(|x| *x == r.id)),
    };
    let was_typed = |id: &str| wanted.in_setup && held(&app.recovery.typed).get(id).is_some_and(|at| at.elapsed() < DRAFT);
    let repos: Vec<Repo> = coverable(app).into_iter().filter(is_meant).collect();
    let look = |repo: &Repo| -> (Option<Value>, &'static str) {
        let typed = wanted.passwords.get(&repo.id).and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_owned);
        let is_typed = typed.is_some();
        let saved = || (knows || was_typed(&repo.id)).then(|| temporary::saved_password(&coexist::connection_file(repo))).flatten();
        let Some(password) = typed.or_else(saved) else { return (None, "needs_password") };
        let (is_proven, state) = match password::opens(repo, &password) {
            Ok(true) => (true, "covered"),
            Ok(false) => return (None, if is_typed { "wrong" } else { "needs_password" }),
            // What kopia has saved is right as long as nobody says otherwise. A typed one has to be proven
            Err(_) if knows => (false, "away"),
            Err(_) => return (None, "away"),
        };
        locked(&public, repo, &[&password], is_proven).map_or((None, "away"), |l| (Some(l), state))
    };
    let found: Vec<(&Repo, (Option<Value>, &'static str))> = std::thread::scope(|s| {
        let all: Vec<_> = repos.iter().map(|r| (r, s.spawn(|| look(r)))).collect();
        all.into_iter().map(|(r, t)| (r, t.join().unwrap_or((None, "away")))).collect()
    });
    let mut locked_all = Map::new();
    let mut shown = vec![];
    for (repo, (what, state)) in found {
        shown.push(json!({"repo": repo.id, "state": state}));
        if let Some(what) = what {
            locked_all.insert(repo.id.clone(), what);
        }
    }
    if locked_all.is_empty() && (wanted.only.is_some() || !knows) {
        let why = if shown.iter().any(|r| r["state"] == "wrong") {
            "kopia couldn't open the repository with that password."
        } else {
            "Enter the password of at least one repository that can be reached."
        };
        return Err(Refusal::bad(why));
    }
    let vault = &app.own.vault;
    let kopialens = if wanted.only.is_none() { vault.key().zip(vault.mark()).and_then(|(data, mark)| own_locked(&public, &data, &mark)) } else { None };
    if wanted.only.is_none() && vault.is_set_up() && kopialens.is_none() {
        return Err(Refusal::Said(StatusCode::CONFLICT, "Unlock KopiaLens first.".into()));
    }
    let file = as_file(app, &key, &locked_all);
    let id = random::hex(12);
    let mut drafts = held(&app.recovery.drafts);
    drafts.retain(|_, d| d.made.elapsed() < DRAFT);
    drafts.insert(
        id.clone(),
        Draft { public, ending: key.ending().to_owned(), made: Instant::now(), only: wanted.only, locked: locked_all, kopialens, has_file: is_known, is_trusted: knows },
    );
    Ok(json!({"id": id, "key": key.shown(), "file": file, "repos": shown}))
}

/// The key was written down: from now on it is the one.
fn confirm(app: &Shared, actor: &str, id: &str, ending: &str, has_file: bool, is_leaked: bool) -> Result<Value, Refusal> {
    let draft = {
        let mut drafts = held(&app.recovery.drafts);
        let one = drafts.get(id).filter(|d| d.made.elapsed() < DRAFT).ok_or_else(|| Refusal::Said(StatusCode::CONFLICT, "This key has expired. Create another one.".into()))?;
        let typed: String = ending.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase().replace('O', "0").replace(['I', 'L'], "1");
        if !equal(&typed, &one.ending) {
            return Err(Refusal::bad("These aren't the last 4 characters of the key."));
        }
        drafts.remove(id).ok_or_else(|| Refusal::failed("The key is gone."))?
    };
    let key = json!({
        "id": draft.public.id(), "public": draft.public.to_string(), "is_trusted": draft.is_trusted, "created": now(), "checked": now(), "file": if has_file || draft.has_file { json!(now()) } else { Value::Null },
    });
    let covered: Vec<String> = draft.locked.keys().cloned().collect();
    let was_there = has_main(app);
    change(app, |all| {
        all["version"] = json!(1);
        match &draft.only {
            Some(repo) => {
                let mut key = key;
                key["repo"] = json!(repo);
                if !all["own"].is_object() {
                    all["own"] = json!({});
                }
                if let Some(own) = all["own"].as_object_mut() {
                    own.retain(|_, k| k["repo"] != *repo);
                    own.insert(draft.public.id(), key);
                }
                if let Some(out) = all["left_out"].as_array_mut() {
                    out.retain(|r| r != repo);
                }
            }
            None => {
                all["main"] = key;
                all["kopialens"] = draft.kopialens.unwrap_or(Value::Null);
                all["asked"] = json!(true);
            }
        }
        for (repo, what) in draft.locked {
            keep(all, &repo, what);
        }
        if is_leaked {
            all["renew"] = json!({"since": now(), "repos": covered});
        }
    })?;
    if draft.only.is_none() {
        app.own.vault.drop_old_recovery();
    }
    let action = if draft.only.is_none() && was_there { "recovery-key-replace" } else { "recovery-key-create" };
    note(app, actor, action, draft.only.as_deref(), json!({"repos": covered.len(), "leaked": is_leaked}));
    look_after(app);
    Ok(answered(app, json!({"ticket": ticket(app)})))
}

// ---- turning it off

/// Takes the key away, for everything or for one repository, with every file it can reach.
fn remove(app: &Shared, actor: &str, only: Option<&str>) -> Result<Value, Refusal> {
    let gone: Vec<String> = change(app, |all| {
        let ids: Vec<String> = all["repos"].as_object().into_iter().flatten().map(|(id, _)| id.clone()).filter(|id| only.is_none_or(|o| o == id)).collect();
        for id in &ids {
            let one = all["repos"][id].take();
            if !one["storage"].is_null() {
                stray(all, id, text(&one["key"]));
            }
        }
        if let Some(repos) = all["repos"].as_object_mut() {
            repos.retain(|_, r| !r.is_null());
        }
        match (only, all.as_object_mut()) {
            (None, Some(all)) => {
                all.retain(|name, _| name == "strays" || name == "version");
                all.insert("asked".into(), json!(true));
            }
            (Some(only), Some(all)) => {
                if let Some(own) = all.get_mut("own").and_then(Value::as_object_mut) {
                    own.retain(|_, k| k["repo"] != only);
                }
            }
            _ => {}
        }
        ids
    })?;
    if only.is_none() {
        app.own.vault.drop_old_recovery();
    }
    settle(app);
    clear_strays(app, true);
    index_copies::sync_recovery(app);
    let all = app.own.recovery.read();
    let left: Vec<&str> = all["strays"].as_array().into_iter().flatten().map(|s| text(&s["repo"])).filter(|r| only.is_none_or(|o| o == *r)).collect();
    note(app, actor, "recovery-key-remove", only, json!({"repos": gone.len(), "left": left.len()}));
    Ok(answered(app, json!({"left": left, "copy_left": index_copies::has_recovery(app) && only.is_none()})))
}

// ---- using it

/// The locked files somebody gave, and the key if it stands there, too.
fn in_file(file: &str) -> (Option<RecoveryKey>, Vec<(String, Vec<u8>)>) {
    let key = file.lines().find_map(|l| if let Typed::Key(key) = RecoveryKey::read(l) { Some(key) } else { None });
    let mut boxes = in_text(file);
    // One that was downloaded from a storage as it is comes in base64
    if boxes.is_empty()
        && let Ok(whole) = BASE64_STANDARD.decode(file.trim())
        && !whole.is_empty()
    {
        boxes.push((String::new(), whole));
    }
    (key, boxes)
}

/// Finds the password a key opens: for a repository KopiaLens has, for one in a folder, or in a file somebody saved.
fn use_key(app: &App, given: &str, file: &str, repo: Option<&str>, folder: Option<&str>) -> Result<Value, Refusal> {
    let (inside, mut boxes) = in_file(file);
    let key = if given.trim().is_empty() { inside.ok_or_else(|| Refusal::bad("Enter the recovery key."))? } else { typed(given)? };
    let known = repo.map(|id| backups::needed(app, id)).transpose()?;
    let folder = folder.map(PathBuf::from).or_else(|| known.as_ref().and_then(storage_file::folder));
    let wanted = known.as_ref().map(|r| unique(r).to_owned()).filter(|u| !u.is_empty()).or_else(|| folder.as_deref().and_then(storage_file::unique_in));
    if let Some(repo) = &known {
        boxes.extend(unpacked(&app.own.recovery.read()["repos"][&repo.id]["box"]).map(|b| (String::new(), b)));
    }
    if let Some(folder) = &folder {
        boxes.extend(std::fs::read(storage_file::path(folder, &key.public().id())).ok().map(|b| (String::new(), b)));
    }
    let has_any = !boxes.is_empty();
    let found: Vec<(String, Value)> = boxes.iter().filter_map(|(name, b)| Some((name.clone(), opened(&key, b)?))).collect();
    // Only what was locked for this very repository, where it is known which one that is
    let fitting: Vec<&(String, Value)> = found.iter().filter(|(_, i)| wanted.as_ref().is_none_or(|w| i["repository"] == **w)).collect();
    if fitting.is_empty() {
        return Err(unauthorized(match () {
            () if !found.is_empty() => "This key has the password of another repository, but not of this one.",
            () if has_any => "This key doesn't open this repository.",
            () if folder.is_some() || known.is_some() => "There is no password for this key here. If you saved the key as a file, choose that file.",
            () => "Choose the file you saved with the key. For cloud storage, the key alone isn't enough.",
        }));
    }
    let start = known.as_ref().map(|r| r.start.clone());
    let mut out: Vec<Value> = vec![];
    for (name, inside) in fitting {
        let passwords = passwords_in(inside);
        // Two of them stand there while a change of the password isn't over
        let opens = |p: &String| match (&known, &folder) {
            (Some(repo), _) if start.is_some() => password::opens(repo, p),
            (_, Some(folder)) => storage_file::opens(app, folder, p),
            _ => Err(String::new()),
        };
        let tried: Vec<(String, Result<bool, String>)> = passwords.into_iter().map(|p| (p.clone(), opens(&p))).collect();
        let best = tried.iter().find(|(_, o)| *o == Ok(true)).or_else(|| tried.iter().find(|(_, o)| o.is_err()));
        if let Some((password, is_right)) = best
            && !out.iter().any(|o| o["password"] == **password)
        {
            out.push(json!({"name": name, "password": password, "is_proven": *is_right == Ok(true)}));
        }
    }
    if out.iter().any(|o| o["is_proven"] == true) {
        out.retain(|o| o["is_proven"] == true);
    }
    if out.is_empty() {
        return Err(unauthorized("The password in this file is older than the repository's. If you have a newer file, choose that one."));
    }
    Ok(json!({"found": out}))
}

/// What a key opens here. Tried on what is locked, not only compared.
fn checked(app: &App, key: &RecoveryKey) -> Result<Value, Refusal> {
    let all = app.own.recovery.read();
    let public = key.public();
    let Some((_, only)) = keys(&all).into_iter().find(|(k, _)| *k == public) else { return Err(unauthorized(NOT_THIS)) };
    let repos: Vec<&String> = all["repos"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, r)| r["is_outdated"] != true && unpacked(&r["box"]).is_some_and(|b| opened(key, &b).is_some()))
        .map(|(id, _)| id)
        .collect();
    let covered: Vec<Repo> = coverable(app).into_iter().filter(|r| repos.contains(&&r.id)).collect();
    std::thread::scope(|s| covered.iter().for_each(|r| drop(s.spawn(|| look_in_storage(app, r, true)))));
    let opens_own = only.is_none() && (!app.own.vault.is_set_up() || data_key(&all, key).is_some());
    let id = public.id();
    change_quietly(app, |all| {
        let one = if only.is_none() { Some(&mut all["main"]) } else { all["own"].get_mut(&id) };
        if let Some(one) = one {
            one["checked"] = json!(now());
        }
    });
    Ok(json!({"kopialens": opens_own, "repos": repos, "only": only}))
}

// ---- the routes

pub async fn show(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    sent(apart(move || state(&app)).await?)
}

pub async fn make(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (given, existing) = (b.text_or_empty("password"), b.text_or_empty("key"));
    let wanted = Wanted {
        key: if existing.trim().is_empty() { None } else { Some(typed(&existing)?) },
        only: b.text("repo"),
        passwords: b.map_of_texts("passwords"),
        in_setup: activity::is_setup_needed(&app),
    };
    b.checked()?;
    let caller = asked.caller();
    sent(apart(move || draft(&app, &caller, &given, wanted)).await??)
}

pub async fn begin(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (id, ending, has_file, is_leaked) = (b.needed("id"), b.needed("ending"), b.yes("has_file"), b.yes("leaked"));
    b.checked()?;
    let actor = asked.caller().actor;
    sent(apart(move || confirm(&app, &actor, &id, &ending, has_file, is_leaked)).await??)
}

pub async fn turn_off(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (given, only) = (b.text_or_empty("password"), b.text("repo"));
    b.checked()?;
    let caller = asked.caller();
    let work = move || {
        prove(&app, &caller, &given)?;
        remove(&app, &caller.actor, only.as_deref())
    };
    sent(apart(work).await??)
}

pub async fn check(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let given = b.needed("key");
    b.checked()?;
    let actor = asked.caller().actor;
    let work = move || {
        let out = checked(&app, &typed(&given)?)?;
        note(&app, &actor, "recovery-key-check", None, json!({}));
        Ok::<_, Refusal>(answered(&app, out))
    };
    sent(apart(work).await??)
}

/// The file with the key and what it opens now, for somebody who has the key.
pub async fn file(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let given = b.needed("key");
    b.checked()?;
    let work = move || {
        let key = typed(&given)?;
        checked(&app, &key)?;
        let id = key.public().id();
        let all = app.own.recovery.read();
        let own: Map<String, Value> = all["repos"].as_object().into_iter().flatten().filter(|(_, r)| r["key"] == json!(id)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let text = as_file(&app, &key, &own);
        change_quietly(&app, |all| {
            let one = if all["main"]["id"] == json!(id) { Some(&mut all["main"]) } else { all["own"].get_mut(&id) };
            if let Some(one) = one {
                one["file"] = json!(now());
            }
        });
        Ok::<_, Refusal>(answered(&app, json!({"file": text})))
    };
    sent(apart(work).await??)
}

pub async fn open(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (given, file, repo, folder) = (b.text_or_empty("key"), b.text_or_empty("file"), b.text("repo"), b.text("folder"));
    b.checked()?;
    let actor = asked.caller().actor;
    let work = move || {
        let out = use_key(&app, &given, &file, repo.as_deref(), folder.as_deref())?;
        note(&app, &actor, "recovery-key-use", repo.as_deref(), json!({}));
        Ok::<_, Refusal>(out)
    };
    sent(apart(work).await??)
}

/// What a repository's row offers: leaving it out, taking it in again, or letting the storage have the locked password.
pub async fn choose(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (id, to, allow) = (b.needed("repo"), b.text("to"), b.value.get("allow").is_some().then(|| b.yes("allow")));
    b.checked()?;
    let repo = backups::needed(&app, &id)?;
    let actor = asked.caller().actor;
    let work = move || -> Result<Value, Refusal> {
        match to.as_deref() {
            Some("none") => {
                remove(&app, &actor, Some(&id))?;
                change(&app, |all| {
                    if !all["left_out"].is_array() {
                        all["left_out"] = json!([]);
                    }
                    if let Some(out) = all["left_out"].as_array_mut().filter(|l| !l.iter().any(|r| *r == id)) {
                        out.push(json!(id));
                    }
                })?;
            }
            Some("main") => {
                remove(&app, &actor, Some(&id))?;
                change(&app, |all| {
                    if let Some(out) = all["left_out"].as_array_mut() {
                        out.retain(|r| *r != id);
                    }
                })?;
                let is_trusted = is_trusted(&app.own.recovery.read(), &id);
                if let Some(saved) = temporary::saved_password(&coexist::connection_file(&repo)).filter(|_| is_trusted) {
                    lock_in(&app, &repo, &[&saved], password::opens(&repo, &saved) == Ok(true));
                }
            }
            Some(_) => return Err(Refusal::bad("Unknown choice.")),
            None => {}
        }
        if let Some(allow) = allow {
            let before = app.own.recovery.read()["repos"][&id].clone();
            if !before.is_object() {
                return Err(Refusal::bad("No key covers this repository yet."));
            }
            change(&app, |all| all["repos"][&id]["may_write"] = json!(allow))?;
            if allow && !carry(&app, &repo, None) {
                change(&app, |all| all["repos"][&id]["may_write"] = before["may_write"].clone())?;
                let why = app.own.recovery.read()["repos"][&id]["storage"]["error"].clone();
                if !why.is_string() {
                    return Err(Refusal::Said(StatusCode::CONFLICT, "Something else is running on this repository. Try again when it's done.".into()));
                }
                return Err(Refusal::Said(StatusCode::BAD_GATEWAY, format!("The locked password couldn't be put into the repository: {}", text(&why))));
            }
            note(&app, &actor, "recovery-key-allow", Some(&id), json!({"on": allow}));
        }
        look_after(&app);
        Ok(answered(&app, json!({})))
    };
    sent(apart(work).await??)
}

/// "Skip for now", and the notice about an older key put away.
pub async fn skip(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    change(&app, |all| all["asked"] = json!(true))?;
    sent(answered(&app, json!({})))
}

/// Gives a repository a new password after a key got into wrong hands. The one it has is known here or typed.
pub async fn renew(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (id, new, current) = (b.needed("repo"), b.needed("new"), b.text_or_empty("current"));
    let (pass, given) = (b.text_or_empty("ticket"), b.text_or_empty("password"));
    b.checked()?;
    let record = backups::needed(&app, &id)?;
    let caller = asked.caller();
    let work = move || {
        // The ticket stands for what was proven when the key was made, which can be the password of one repository only
        let is_meant = app.own.recovery.read()["renew"]["repos"].as_array().is_some_and(|l| l.iter().any(|r| *r == id));
        let knows = if has_ticket(&app, &pass) { is_meant } else { prove(&app, &caller, &given)? };
        let saved = || temporary::saved_password(&coexist::connection_file(&record)).filter(|_| knows);
        let current = Some(current).filter(|c| !c.is_empty()).or_else(saved).ok_or_else(|| Refusal::bad("Enter the repository's current password."))?;
        let out = password::give_new(&app, &caller.actor, &record, &current, &new)?;
        is_renewed(&app, &id);
        Ok::<_, Refusal>(answered(&app, out))
    };
    sent(apart(work).await??)
}

/// A password that was changed in another way is new as well.
pub fn is_renewed(app: &App, id: &str) {
    if app.own.recovery.read()["renew"]["repos"].as_array().is_some_and(|l| l.iter().any(|r| r == id)) {
        change_quietly(app, |all| {
            if let Some(list) = all["renew"]["repos"].as_array_mut() {
                list.retain(|r| r != id);
            }
        });
    }
}

/// Leaves the passwords that weren't changed as they are.
pub async fn end_renewing(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    change(&app, |all| all["renew"] = Value::Null)?;
    sent(answered(&app, json!({})))
}

// ---- for a copy

/// The file as it goes into the copy folder. `None`: there is no key.
pub fn for_copy(app: &App) -> Option<Vec<u8>> {
    let all = app.own.recovery.read();
    if keys(&all).is_empty() {
        return None;
    }
    let mut out = (*all).clone();
    for name in ["asked", "renew", "strays", "tried"] {
        out.as_object_mut()?.shift_remove(name);
    }
    // How this computer gets on with it isn't the copy's, and would have it written again and again
    for (_, repo) in out["repos"].as_object_mut().into_iter().flatten() {
        for name in ["storage", "asked"] {
            repo.as_object_mut()?.shift_remove(name);
        }
    }
    serde_json::to_vec_pretty(&out).ok()
}

/// How many repositories a copy's file can connect again.
pub fn count(all: &Value) -> usize {
    all["repos"].as_object().into_iter().flatten().filter(|(_, r)| r["connection"].is_string()).count()
}

/// A short sum that changes with what goes into the copy.
pub fn stamp(app: &App) -> String {
    for_copy(app).map(|t| Sha256::digest(&t).iter().take(8).map(|b| format!("{b:02x}")).collect()).unwrap_or_default()
}

/// Tells about the key's use for signing in, wherever KopiaLens tells about things.
pub fn tell_of_reset(app: &App, address: &str) {
    let body = format!("Somebody at {address} set a new KopiaLens password with the recovery key. If that wasn't you, create a new key in Settings > Recovery key.");
    engine::alert(app, None, "warn", "Your KopiaLens password was reset", &body);
}
