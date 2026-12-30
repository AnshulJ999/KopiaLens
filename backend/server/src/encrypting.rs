//! Encryption of KopiaLens's own data: setting it up, unlocking, the password and the recovery key, how much is
//! encrypted, and starting over without a key. The repositories themselves are never touched.
//!
//! The level is what somebody wants; how each file stands is seen in the file. A change of the level is a job that
//! rewrites what doesn't match yet. It can be run again at any time and finishes what was left.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use axum::http::StatusCode;
use jiff::tz::TimeZone;
use kopialens_index::store::{reseal, tidy};
use kopialens_index::table::{Key, is_encrypted};
use kopialens_state::audit::Entry;
use kopialens_state::keychain::{self, Keychain};
use kopialens_state::recovery::{RecoveryKey, Typed};
use kopialens_state::settings::truth;
use kopialens_state::variable;
use kopialens_state::vault::{KeyError, Level, Sealing, Vault};
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::jobs::{Job, Kind, Order, Step};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, sent};

const NOT_SET_UP: &str = "Encryption is not set up on this install.";
/// Entries of older versions had one name for every copy on a computer.
const OLDER_ENTRY: &str = "data-key";
const ASIDE: &str = "encryption-reset-";

/// The data key in the system's keychain.
#[derive(Default)]
pub struct Remembering {
    keychain: Keychain,
    /// As last known. The keychain isn't asked for it, since it could open a window.
    is_kept: Arc<AtomicBool>,
    has_failed: AtomicBool,
}

impl Remembering {
    fn state(&self) -> &'static str {
        if self.keychain.state() == keychain::State::Waiting {
            "waiting"
        } else if self.has_failed.load(Ordering::Acquire) {
            "unavailable"
        } else if self.is_kept.load(Ordering::Acquire) {
            "on"
        } else {
            "off"
        }
    }

    /// Opens the vault with the key in the keychain, also when the answer comes late.
    fn unlock(&self, vault: &Arc<Vault>) {
        if vault.is_remembered() == Some(false) {
            return;
        }
        let (kept, own) = (self.is_kept.clone(), vault.clone());
        self.keychain.look(vault.entry(), OLDER_ENTRY.into(), move |key| {
            kept.store(key.is_some(), Ordering::Release);
            match key.map(|k| own.adopt(&k)) {
                Some(true) => tracing::info!("unlocked with the key from the keychain"),
                Some(false) => tracing::warn!("what the keychain holds isn't a key and is left alone"),
                None => {}
            }
        });
        self.has_failed.store(self.keychain.state() == keychain::State::Unavailable, Ordering::Release);
    }

    fn change(&self, vault: &Arc<Vault>, on: bool) -> keychain::State {
        let key = if on { vault.as_text() } else { None };
        if on && key.is_none() {
            return keychain::State::Unavailable;
        }
        let (kept, own) = (self.is_kept.clone(), vault.clone());
        let done = self.keychain.change(vec![vault.entry(), OLDER_ENTRY.into()], key, move || {
            kept.store(on, Ordering::Release);
            own.note_remembered(on);
        });
        // Where there is no keychain, nothing is kept in it either
        if !on && done == keychain::State::Unavailable {
            self.is_kept.store(false, Ordering::Release);
            vault.note_remembered(false);
            self.has_failed.store(false, Ordering::Release);
            return keychain::State::Ready;
        }
        self.has_failed.store(done == keychain::State::Unavailable, Ordering::Release);
        done
    }
}

/// Whether a repository's index can only be read or written with the key. The level alone doesn't say: the index
/// may still be encrypted from before the level was lowered.
pub fn needs_key(app: &App, repo: &str) -> bool {
    app.own.vault.covers_index() || index_state(app, repo).is_some_and(|(_, is_encrypted)| is_encrypted)
}

/// At the start: from the keychain, or with the password in the file a container was given.
pub fn open_at_start(app: &App) {
    let vault = &app.own.vault;
    let is_needed = || vault.covers_index() || app.repos.list().all.iter().any(|r| r.kind == "kopia" && needs_key(app, &r.id));
    if !vault.is_set_up() || vault.is_open() || !is_needed() {
        return;
    }
    app.remembering.unlock(vault);
    let Some(file) = variable("KOPIALENS_KEY_FILE").filter(|_| !vault.is_open()) else { return };
    match fs::read_to_string(&file).map(|password| vault.unlock(password.trim())) {
        Ok(Ok(())) => tracing::info!("unlocked with the password from the key file"),
        Ok(Err(e)) => tracing::warn!("the key file didn't unlock the index: {e}"),
        Err(e) => tracing::warn!("the key file {file} can't be read: {e}"),
    }
}

// ---- how everything stands

/// The number and the state of a repository's index on disk.
fn index_state(app: &App, repo: &str) -> Option<(Value, bool)> {
    let manifest = fs::read(app.indexes.folder(repo).join("manifest.json")).ok()?;
    let manifest = kopialens_state::document::read_json(&manifest)?;
    let number = Some(&manifest["made_from"]["generation"]).filter(|g| !g.is_null()).unwrap_or(&manifest["generation"]);
    Some((number.clone(), truth(&manifest["encrypted"])))
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    out.sort_unstable();
    out
}

/// Every small file the highest level covers, and whether it is encrypted as a whole or line by line. The
/// configuration isn't among them: it is read before anybody can unlock.
fn covered(app: &App) -> Vec<(PathBuf, bool)> {
    const PLAIN: [&str; 14] = [
        "settings.json",
        "drives.json",
        "set-aside.json",
        "drive-recovery.json",
        "repos.json",
        "keystore.json",
        "keystore-2.json",
        "recovery-key.json",
        "users.json",
        "ui_state.json",
        "tokens.json",
        "data_version.json",
        "server.json",
        "desktop-instance.json",
    ];
    let data = &app.own.data;
    let files = |folder: PathBuf| entries(&folder).into_iter().filter(|p| p.is_file());
    let mut out: Vec<(PathBuf, bool)> = files(data.clone())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            let is_progress = name.starts_with("index_progress_repo");
            match path.extension()?.to_str()? {
                "jsonl" => Some((path, false)),
                "json" if !is_progress && !PLAIN.contains(&name.as_str()) => Some((path, true)),
                _ => None,
            }
        })
        .collect();
    let logs = data.join("logs");
    for folder in [logs.clone(), logs.join("app"), logs.join("indexing"), logs.join("jobs"), data.join("runs")] {
        out.extend(files(folder).map(|p| (p, false)));
    }
    out.extend(Some(data.join("licence").join("online.json")).filter(|p| p.is_file()).map(|p| (p, true)));
    out.extend(entries(&data.join("policy-backups")).into_iter().flat_map(files).map(|p| (p, true)));
    out.sort_unstable();
    out
}

fn size_of(path: &Path) -> u64 {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => entries(path).iter().map(|p| size_of(p)).sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn set_aside(app: &App) -> Vec<Value> {
    let is_one = |p: &PathBuf| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(ASIDE));
    entries(&app.own.data).iter().filter(|p| is_one(p)).map(|p| json!({"path": app.shown_path(p), "bytes": size_of(p)})).collect()
}

pub fn status(app: &App) -> Value {
    let vault = &app.own.vault;
    let level = vault.level();
    let is_wanted = level != Level::Off;
    let list = app.repos.list();
    let repos: Vec<Value> = list
        .all
        .iter()
        .filter(|r| r.kind == "kopia")
        .map(|r| match index_state(app, &r.id) {
            Some((number, is_encrypted)) => json!({"repo": r.id, "generation": number, "encrypted": is_encrypted, "pending": is_encrypted != is_wanted}),
            // The first one is written as the level asks
            None => json!({"repo": r.id, "generation": null, "encrypted": is_wanted, "pending": false}),
        })
        .collect();
    let pending: Vec<&Value> = repos.iter().filter(|r| r["pending"] == true).map(|r| &r["repo"]).collect();
    let wanted = if vault.covers_files() { Sealing::Encrypted } else { Sealing::Plain };
    let files = covered(app).iter().filter(|(p, _)| Vault::sealing(p) != Some(wanted)).count();
    json!({
        "configured": vault.is_set_up(), "level": level.name(), "enabled": vault.covers_index(), "unlocked": vault.is_open(),
        "remembered": app.remembering.is_kept.load(Ordering::Acquire), "remember_state": app.remembering.state(), "has_recovery": vault.has_old_recovery() || crate::recovery::has_main(app),
        "pending": pending, "repos": repos, "backblaze": crate::backblaze::sealing(app), "drives_pending": crate::drives::unlike(app, is_wanted).len(),
        "files_pending": files, "set_aside": set_aside(app),
    })
}

// ---- changing the level

type Say<'a> = &'a mut dyn FnMut(&str);

fn megabytes(bytes: u64) -> f64 {
    (bytes as f64 / 1e5).round_ties_even() / 10.0
}

fn change_index(app: &App, repo: &str, key: &Key, encrypted: bool, say: Say) -> Result<(), String> {
    let (folder, begun) = (app.indexes.folder(repo), Instant::now());
    let done = reseal(&folder, key, encrypted, |table| say(&format!("{table}: 1 file(s) rewritten"))).map_err(|e| e.to_string())?;
    let Some(done) = done else { return Ok(()) };
    if app.indexes.let_go(repo) {
        let gone = tidy(&folder);
        if gone > 0 {
            say(&format!("removed {gone} superseded file(s)"));
        }
    } else {
        say("the previous copy is still in use - it goes with the next index pass");
    }
    let seconds = (begun.elapsed().as_secs_f64() * 10.0).round_ties_even() / 10.0;
    tracing::info!("the index of repository {repo} was {} in {seconds} s ({} rows)", if encrypted { "encrypted" } else { "decrypted" }, done.rows);
    say(&format!("repo {repo}: {} file(s), {:.1} MB, {seconds:.1}s", done.files, megabytes(done.bytes)));
    Ok(())
}

/// Saved answers are made again when somebody asks. Those that stand otherwise than the level asks go.
fn change_answers(app: &App, encrypted: bool, say: Say) {
    let wanted = if encrypted { Sealing::Encrypted } else { Sealing::Plain };
    let stale = entries(&app.own.data.join("engine").join("answers")).into_iter().filter(|p| p.is_file() && Vault::sealing(p) != Some(wanted));
    let gone = stale.filter(|p| fs::remove_file(p).is_ok()).count();
    if gone > 0 {
        say(&format!("caches: 0 rewritten, {gone} dropped"));
    }
}

/// What KopiaLens 1.x kept: its index, once it was taken over, and its caches. They hold the same names, so they may
/// not stay behind readable, and nothing reads them any more.
fn drop_old(app: &App, say: Say) {
    let data = &app.own.data;
    let is_table = |p: &PathBuf| p.is_file() && p.extension().is_some_and(|e| e == "parquet");
    let mut old: Vec<PathBuf> = [data.clone(), data.join("cache")].iter().flat_map(|f| entries(f)).filter(is_table).collect();
    old.extend(app.repos.list().all.iter().filter(|r| r.kind == "kopia" && index_state(app, &r.id).is_some()).map(|r| app.indexes.old_folder(&r.id)).filter(|p| p.is_dir()));
    old.extend(crate::backblaze::left_over(app));
    let mut bytes = 0;
    for path in &old {
        let size = size_of(path);
        match if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) } {
            Ok(()) => bytes += size,
            Err(e) => tracing::warn!("{} is left over from an older version and couldn't be removed: {e}", path.display()),
        }
    }
    if bytes > 0 {
        say(&format!("removed what an older version had left: {:.1} MB", megabytes(bytes)));
    }
}

fn change_files(app: &App, encrypted: bool, say: Say) {
    let wanted = if encrypted { Sealing::Encrypted } else { Sealing::Plain };
    let in_use = app.jobs.open_logs();
    let (mut done, mut skipped, mut failed) = (0, 0, 0);
    for (path, is_whole) in covered(app) {
        let name = path.file_name().unwrap_or_default().display();
        if Vault::sealing(&path).is_none_or(|now| now == wanted) {
            continue;
        }
        if in_use.contains(&path) {
            skipped += 1;
            continue;
        }
        match app.own.vault.rewrite(&path, is_whole, encrypted) {
            Ok(lost) => {
                done += 1;
                if lost > 0 {
                    tracing::warn!("{name}: {lost} line(s) that couldn't be read were left out");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                skipped += 1;
                tracing::warn!("{name} is in use and was left alone: {e}");
            }
            Err(e) => {
                failed += 1;
                tracing::error!("{name} couldn't be rewritten: {e}");
            }
        }
    }
    if done + skipped + failed > 0 {
        say(&format!("files: {done} rewritten, {skipped} skipped, {failed} failed"));
    }
}

/// The work of the job: makes everything stand as the level asks.
pub fn apply(app: &App, level: Level, say: Say) -> Result<(), String> {
    let vault = &app.own.vault;
    if level != Level::Off && !vault.is_set_up() {
        return Err("set up encryption before turning it on".into());
    }
    if vault.is_set_up() && !vault.is_open() {
        return Err("unlock KopiaLens before changing the encryption level".into());
    }
    let is_wanted = level != Level::Off;
    // One index that can't be rewritten doesn't keep the rest from being done
    let mut failed: Vec<String> = vec![];
    if let Some(key) = vault.key().map(Key) {
        for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia") {
            // A run writes tables no manifest names yet, and works with the key it was started with
            let Some(_closed) = app.passes.keep_out(Some(&repo.id)) else {
                say(&format!("repo {}: an index pass is running - deferred to the next attempt", repo.id));
                continue;
            };
            drop_unfinished(app, &repo.id, is_wanted);
            if index_state(app, &repo.id).is_some_and(|(_, is_encrypted)| is_encrypted != is_wanted) {
                match change_index(app, &repo.id, &key, is_wanted, say) {
                    Ok(()) => drop(crate::index_copies::sync(&app.own, repo)),
                    Err(e) => failed.push(format!("repo {}: {e}", repo.id)),
                }
            }
        }
        // The lists of the drives hold names as the indexes do
        match crate::drives::seal(app, &key.0, is_wanted) {
            Ok((0, 0)) => {}
            Ok((done, waiting)) => say(&format!("drives: {done} rewritten, {waiting} in use and done later")),
            Err(e) => failed.push(format!("drives: {e}")),
        }
        // Backblaze's data is only covered by the highest level
        match crate::backblaze::seal(app, &key, level == Level::Full) {
            Ok(0) => {}
            Ok(files) => say(&format!("backblaze: {files} file(s) rewritten")),
            Err(e) => failed.push(format!("backblaze: {e}")),
        }
        change_answers(app, is_wanted, say);
        drop_old(app, say);
        change_files(app, level == Level::Full, say);
    }
    if !failed.is_empty() {
        return Err(failed.join("; "));
    }
    tracing::info!("the encryption level {} is applied", level.name());
    Ok(())
}

/// After a run: brings its index to the level that was chosen while it was on.
pub fn catch_up(app: &App, repo: &Repo) {
    let vault = &app.own.vault;
    let is_wanted = vault.level() != Level::Off;
    if index_state(app, &repo.id).is_none_or(|(_, is_encrypted)| is_encrypted == is_wanted) {
        return;
    }
    let (Some(key), Some(_closed)) = (vault.key().map(Key), app.passes.keep_out(Some(&repo.id))) else { return };
    match change_index(app, &repo.id, &key, is_wanted, &mut |line| tracing::info!("{line}")) {
        Ok(()) => drop(crate::index_copies::sync(&app.own, repo)),
        Err(e) => tracing::error!("the index of repository {} doesn't stand as the encryption level asks: {e}", repo.id),
    }
}

/// The same for every index, once the key is there: KopiaLens may have ended before it could be done.
pub fn catch_up_all(app: &App) {
    if app.stand_in.is_some() || !app.own.vault.is_open() {
        return;
    }
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia") {
        catch_up(app, repo);
    }
    if let Some(key) = app.own.vault.key().map(Key)
        && let Err(e) = crate::drives::seal(app, &key.0, app.own.vault.covers_index())
    {
        tracing::error!("the lists of the drives don't stand as the encryption level asks: {e}");
    }
    // Backblaze's too, which only the highest level covers
    if let Some(key) = app.own.vault.key().map(Key).filter(|_| crate::backblaze::is_pending(app, app.own.vault.covers_files()))
        && let Err(e) = crate::backblaze::seal(app, &key, app.own.vault.covers_files())
    {
        tracing::error!("Backblaze's index doesn't stand as the encryption level asks: {e}");
    }
}

/// Lets go of what a stopped run had saved when it stands otherwise than the level asks. It is only read again.
fn drop_unfinished(app: &App, repo: &str, encrypted: bool) {
    let folder = app.indexes.folder(repo).join(crate::indexing::UNFINISHED);
    let manifest = fs::read(folder.join("manifest.json")).ok().and_then(|t| kopialens_state::document::read_json(&t));
    if folder.is_dir()
        && manifest.is_none_or(|m| truth(&m["encrypted"]) != encrypted)
        && let Err(e) = fs::remove_dir_all(&folder)
    {
        tracing::warn!("{} couldn't be removed: {e}", folder.display());
    }
}

/// The job's own log was open while the others were rewritten.
fn settle(app: &Shared, job: &Arc<Job>) {
    let (app, log) = (app.clone(), job.log().to_owned());
    std::thread::spawn(move || {
        if app.own.vault.is_open()
            && let Err(e) = app.own.vault.rewrite(&log, false, app.own.vault.covers_files())
        {
            tracing::warn!("the log of the job couldn't be rewritten: {e}");
        }
    });
}

// ---- the routes

fn refused(why: KeyError) -> Refusal {
    match why {
        KeyError::Wrong => Refusal::Said(StatusCode::UNAUTHORIZED, "Wrong password.".into()),
        KeyError::Damaged | KeyError::Unsaved => {
            Refusal::Said(StatusCode::INTERNAL_SERVER_ERROR, "The keystore file cannot be read. Restore it from a backup, or rebuild the index from kopia.".into())
        }
        KeyError::NotSetUp => Refusal::Said(StatusCode::CONFLICT, NOT_SET_UP.into()),
    }
}

fn conflict(text: &str) -> Refusal {
    Refusal::Said(StatusCode::CONFLICT, text.into())
}

/// While another server runs the indexing, it also keeps the keystore.
fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

fn long_enough(password: &str) -> Result<(), Refusal> {
    if password.chars().count() < 8 { Err(Refusal::bad("Use a password of at least 8 characters.")) } else { Ok(()) }
}

fn as_level(asked: &str, tail: &str) -> Result<Level, Refusal> {
    let quote = if asked.contains('\'') && !asked.contains('"') { '"' } else { '\'' };
    Level::named(asked).ok_or_else(|| Refusal::bad(format!("Unknown level {quote}{asked}{quote}.{tail}")))
}

fn choose(app: &App, level: Level) -> Result<(), Refusal> {
    let new = Map::from_iter([("encryption_level".to_owned(), json!(level.name()))]);
    app.own.settings.change(new, &["encryption"]).map_err(|e| Refusal::failed(e.to_string()))?;
    crate::helper::tell(app);
    Ok(())
}

/// The password for encryption was changed alone, so it isn't the account's any more.
fn unlink(app: &App) {
    if let Some(account) = app.own.accounts.primary().filter(|a| a.unlocks_encryption)
        && let Err(e) = app.own.accounts.set_unlocks_encryption(&account.username, false)
    {
        tracing::warn!("the account couldn't be changed: {e}");
    }
}

fn changed(app: &App) -> Answer {
    sent(json!({"ok": true, "status": status(app)}))
}

/// Does something with the keystore, which takes a moment on purpose, and answers with how everything stands then.
async fn with_vault(app: Shared, work: impl FnOnce(&App) -> Result<(), Refusal> + Send + 'static) -> Answer {
    let own = app.clone();
    apart(move || work(&own)).await??;
    changed(&app)
}

/// After every way the key can come: an index of an older version may have waited for it.
pub fn look_again(app: &Shared) {
    crate::backblaze::unlocked(app);
    crate::index_copies::reconnect(app);
    crate::helper::tell(app);
    crate::recovery::look_after(app);
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        crate::cut_off::take_up(&app);
        let taken = app.indexes.take_over();
        catch_up_all(&app);
        crate::policies::read_ignore_files_of(&app, &taken);
    });
}

pub async fn state(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    sent(apart(move || status(&app)).await?)
}

pub async fn set_up(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (password, remember) = (b.needed("password"), b.yes("remember"));
    let level = b.text_or_empty("level");
    b.checked()?;
    if app.own.vault.is_set_up() {
        return Err(conflict("Encryption is already set up. Use Change password, or the recovery key if the password is lost."));
    }
    long_enough(&password)?;
    let level = if level.is_empty() { Level::Index } else { as_level(&level, "")? };
    let own = app.clone();
    apart(move || -> Result<(), Refusal> {
        own.own.vault.set_up(&password).map_err(refused)?;
        if remember {
            own.remembering.change(&own.own.vault, true);
        }
        choose(&own, level)?;
        // The account's own password serves both from now on
        if let Some(account) = own.own.accounts.primary().filter(|a| kopialens_state::accounts::password_fits(&password, &a.password_hash)) {
            own.own.accounts.set_unlocks_encryption(&account.username, true).map_err(|e| Refusal::failed(e.to_string()))?;
        }
        // A key that is there already opens this from now on, too
        crate::recovery::cover_own(&own);
        Ok(())
    })
    .await??;
    changed(&app)
}

/// Opens KopiaLens's data with a recovery key, a new one or one from before. Gives the data key where a new one did.
fn open_with(app: &App, given: &str) -> Result<Option<Key>, Refusal> {
    let vault = &app.own.vault;
    let unauthorized = |text: &str| Refusal::Said(StatusCode::UNAUTHORIZED, text.into());
    match RecoveryKey::read(given) {
        _ if !vault.is_set_up() => Err(refused(KeyError::NotSetUp)),
        Typed::Old(old) => vault.unlock_with_recovery(&old).map(|()| None).map_err(|_| unauthorized("This recovery key doesn't open KopiaLens.")),
        Typed::Key(key) => {
            let data = crate::recovery::data_key(&app.own.recovery.read(), &key).ok_or_else(|| unauthorized("This recovery key doesn't open KopiaLens."))?;
            vault.give(data);
            Ok(Some(Key(data)))
        }
        Typed::Mistyped => Err(unauthorized("This key has a typing mistake. Check it and try again.")),
    }
}

pub async fn unlock(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let password = b.needed("password");
    b.checked()?;
    let out = with_vault(app.clone(), move |app| app.own.vault.unlock(&password).map_err(refused)).await?;
    look_again(&app);
    Ok(out)
}

pub async fn unlock_with_recovery(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let recovery = b.needed("recovery_key");
    b.checked()?;
    let out = with_vault(app.clone(), move |app| open_with(app, &recovery).map(drop)).await?;
    look_again(&app);
    Ok(out)
}

pub async fn lock(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    app.own.vault.close();
    app.indexes.close_all();
    app.drives.lists.close_all();
    app.backblaze.forget();
    crate::helper::tell(&app);
    changed(&app)
}

pub async fn change_password(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (old, new) = (b.needed("old"), b.needed("new"));
    b.checked()?;
    long_enough(&new)?;
    let work = move |app: &App| {
        app.own.vault.change_password(&old, &new).map_err(refused)?;
        unlink(app);
        Ok(())
    };
    with_vault(app, work).await
}

pub async fn reset_password(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (recovery, new) = (b.needed("recovery_key"), b.needed("new"));
    b.checked()?;
    long_enough(&new)?;
    let work = move |app: &App| {
        match open_with(app, &recovery)? {
            Some(data) => app.own.vault.reset_with(&data.0, &new),
            None => app.own.vault.reset_password(recovery.trim(), &new),
        }
        .map_err(refused)?;
        unlink(app);
        Ok(())
    };
    with_vault(app, work).await
}

pub async fn remember(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    if b.value.get("on").is_none() {
        b.needed("on");
    }
    let on = b.yes("on");
    b.checked()?;
    if on && !app.own.vault.is_open() {
        return Err(conflict("Unlock KopiaLens first."));
    }
    let work = move |app: &App| match app.remembering.change(&app.own.vault, on) {
        keychain::State::Unavailable => {
            Err(Refusal::Said(StatusCode::INTERNAL_SERVER_ERROR, "This computer's keychain didn't accept the key. KopiaLens will ask for the password after a restart.".into()))
        }
        _ => Ok(()),
    };
    with_vault(app, work).await
}

pub async fn change_level(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let is_named = b.value.get("level").is_some();
    let (level, password) = (b.text_or_empty("level"), b.text_or_empty("password"));
    b.checked()?;
    let level = if is_named { as_level(&level, " One of: off, index, full.")? } else { Level::Full };
    let vault = &app.own.vault;
    if level != Level::Off && !vault.is_set_up() {
        return Err(conflict("Set up encryption before turning it on."));
    }
    if vault.is_set_up() && !vault.is_open() {
        return Err(conflict("Unlock KopiaLens first."));
    }
    if vault.is_set_up() && level < vault.level() {
        if password.is_empty() {
            return Err(Refusal::Said(StatusCode::UNAUTHORIZED, "Enter the encryption password to lower encryption.".into()));
        }
        let own = app.clone();
        apart(move || own.own.vault.unlock(&password)).await?.map_err(refused)?;
    }
    choose(&app, level)?;
    let kind = Kind::named("encryption_level").ok_or(Refusal::NotOurs)?;
    let order = Order {
        kind,
        // Not one repository's job: it goes through all of them
        repo: Repo::everything(),
        steps: vec![Step::Encrypt(level)],
        label: format!("encryption level -> {}", level.name()),
        dry: false,
        also_deletes: false,
        detail: json!({"level": level.name(), "dry": false}),
        actor: asked.caller().actor,
    };
    let job = app.jobs.start(&app, order, settle).map_err(|e| conflict(&e.to_string()))?;
    sent(json!({"started": job.id, "job": app.jobs.followed(&app, &job.id, 0), "status": status(&app)}))
}

// ---- starting over

struct Plan {
    /// Goes whole: the path and what it is.
    remove: Vec<(PathBuf, &'static str)>,
    /// Keeps the lines that can be read.
    trim: Vec<PathBuf>,
    reindex: Vec<String>,
}

fn plan(app: &App) -> Plan {
    let mut out = Plan { remove: app.own.vault.files().into_iter().map(|p| (p, "keystore")).collect(), trim: vec![], reindex: vec![] };
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia") {
        if index_state(app, &repo.id).is_some_and(|(_, is_encrypted)| is_encrypted) {
            out.remove.push((app.indexes.folder(&repo.id), "index"));
            out.reindex.push(repo.id.clone());
        }
        // An index of 1.x that couldn't be taken over without the key
        let old = app.indexes.old_folder(&repo.id);
        if entries(&old)
            .iter()
            .flat_map(|p| if p.is_dir() { entries(p) } else { vec![p.clone()] })
            .any(|p| p.extension().is_some_and(|e| e == "parquet") && is_encrypted(&p).unwrap_or(false))
        {
            out.remove.push((old, "index"));
            if !out.reindex.contains(&repo.id) {
                out.reindex.push(repo.id.clone());
            }
        }
    }
    let data = &app.own.data;
    out.remove.extend(crate::drives::unlike(app, false).into_iter().map(|id| (crate::drives::folder(app, &id), "drives")));
    out.remove.extend(crate::backblaze::encrypted_folders(app).into_iter().map(|p| (p, "backblaze")));
    let caches = [data.clone(), data.join("cache")]
        .iter()
        .flat_map(|f| entries(f))
        .filter(|p| p.extension().is_some_and(|e| e == "parquet") && is_encrypted(p).unwrap_or(false))
        .collect::<Vec<_>>();
    let answers = entries(&data.join("engine").join("answers")).into_iter().filter(|p| Vault::sealing(p) == Some(Sealing::Encrypted));
    out.remove.extend(caches.into_iter().chain(answers).map(|p| (p, "cache")));
    for (path, _) in covered(app) {
        match Vault::sealing(&path) {
            Some(Sealing::Encrypted) => out.remove.push((path, "history")),
            Some(Sealing::Mixed) => out.trim.push(path),
            _ => {}
        }
    }
    out
}

pub async fn preview_reset(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    let work = move || {
        let plan = plan(&app);
        let shown = |path: &Path, what: &str| json!({"path": app.shown_path(path), "what": what, "bytes": size_of(path)});
        let remove: Vec<Value> = plan.remove.iter().map(|(p, what)| shown(p, what)).collect();
        let trim: Vec<Value> = plan.trim.iter().map(|p| shown(p, "history")).collect();
        let lost = remove.iter().chain(&trim).filter(|i| i["what"] == "history").count();
        json!({
            "configured": app.own.vault.is_set_up(), "bytes": remove.iter().filter_map(|i| i["bytes"].as_u64()).sum::<u64>(), "remove": remove, "trim": trim, "reindex": plan.reindex,
            "backblaze": plan.remove.iter().any(|(_, what)| *what == "backblaze"), "history_lost": lost, "aside_dir": app.shown_folder(&[]),
            "drives": plan.remove.iter().filter(|(_, what)| *what == "drives").count(),
        })
    };
    sent(apart(work).await?)
}

fn start_over(app: &App, actor: &str, with_copy: bool) -> Value {
    let plan = plan(app);
    app.own.vault.close();
    app.remembering.change(&app.own.vault, false);
    app.indexes.close_all();
    app.drives.lists.close_all();
    app.backblaze.forget();
    if let Err(e) = choose(app, Level::Off) {
        tracing::error!("the encryption level couldn't be saved: {}", e.sentence());
    }
    crate::recovery::forget_own(app);
    let data = &app.own.data;
    let time = TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y%m%d-%H%M%S").to_string();
    let aside = with_copy.then(|| data.join(format!("{ASIDE}{time}")));
    // Under its place in the data folder, so that two files of one name never meet
    let place = |aside: &Path, path: &Path| aside.join(path.strip_prefix(data).map(Path::to_owned).unwrap_or_else(|_| path.file_name().unwrap_or_default().into()));
    let (mut done, failed) = (0, Mutex::new(vec![]));
    let mut note = |path: &Path, result: std::io::Result<()>| match result {
        Ok(()) => done += 1,
        Err(e) => {
            tracing::warn!("starting over couldn't remove {}: {e}", path.display());
            failed.lock().unwrap_or_else(PoisonError::into_inner).push(json!({"path": app.shown_path(path), "error": e.to_string()}));
        }
    };
    for (path, _) in &plan.remove {
        let result = match &aside {
            Some(aside) => {
                let to = place(aside, path);
                fs::create_dir_all(to.parent().unwrap_or(&to)).and_then(|()| fs::rename(path, to))
            }
            None if path.is_dir() => fs::remove_dir_all(path),
            None => fs::remove_file(path),
        };
        note(path, result);
    }
    for path in &plan.trim {
        let result = app.own.vault.keep_readable(path).and_then(|before| match &aside {
            Some(aside) => {
                let to = place(aside, path);
                fs::create_dir_all(to.parent().unwrap_or(&to)).and_then(|()| fs::write(to, before))
            }
            None => Ok(()),
        });
        note(path, result);
    }
    let failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    let summary = json!({"removed": done, "failed": failed.len(), "kept_copy": aside.map(|a| app.shown_path(&a)).unwrap_or_default(), "reindex": plan.reindex});
    app.own.audit.write(actor, Entry { event: "executed", action: "encryption-reset", summary: summary.clone(), ..Entry::default() });
    let mut out = json!({"ok": true});
    if let (Some(out), Value::Object(summary)) = (out.as_object_mut(), summary) {
        out.extend(summary);
        out.insert("failed_paths".into(), json!(failed));
        out.insert("status".into(), status(app));
    }
    out
}

pub async fn reset(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let (is_sure, with_copy) = (b.yes("confirm"), b.yes("keep_copy"));
    b.checked()?;
    if !is_sure {
        return Err(Refusal::bad("Starting over needs confirm=true (see reset-preview first)."));
    }
    let actor = asked.caller().actor;
    let work = move || {
        // A run has its key from the start, and would write an index nobody can open any more
        let _closed = app.passes.keep_out(None).ok_or_else(|| conflict("an index pass is running - start over after it finishes"))?;
        let _held = app.backblaze.hold().ok_or_else(|| conflict("Backblaze's data is being read - start over after it finishes"))?;
        let _lists = crate::drives::keep_all_out(&app).ok_or_else(|| conflict("A drive is being read - start over after it finishes"))?;
        Ok::<_, Refusal>(start_over(&app, &actor, with_copy))
    };
    sent(apart(work).await??)
}
