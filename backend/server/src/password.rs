//! Changing a repository's password.
//!
//! The password opens two small files in the repository's storage. kopia writes them anew one after the other, and if it
//! breaks off in between, no password opens the repository any more. So both are kept until the change is whole, and put
//! back if it isn't, also at the next start when KopiaLens or the computer went down meanwhile.
//!
//! In a folder they are simply put in place. Any other storage is written by kopia alone: for a quarter of an hour it goes
//! by the copies in its cache. With the kept ones there it opens the repository as it was, and "changing" the password to the
//! one it had writes both files anew.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::http::StatusCode;
use kopialens_state::audit::Entry;
use kopialens_state::files;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::asked::Asked;
use crate::help::apart;
use crate::jobs::Alone;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::run::{self, Bytes};
use crate::{Answer, App, Shared, backups, coexist, connecting, engine, mounts, sent, temporary, web};

/// In the order kopia writes them. A repository without special settings for its storage may lack the first.
const FILES: [&str; 2] = ["kopia.blobcfg", "kopia.repository"];
const LIMIT: Duration = Duration::from_secs(300);
pub const WRONG: &str = "invalid repository password";
/// For a question somebody waits for: a sleeping disk needs some seconds, a storage that is away would take minutes.
const LOOK: Duration = Duration::from_secs(60);
/// Seconds before each try to put the files back: while somebody waits for the answer, and afterwards or after a start.
const TRIES: [u64; 2] = [0, 5];
const LATER_TRIES: [u64; 6] = [0, 20, 60, 120, 300, 600];

type Pair = [Option<Vec<u8>>; 2];

fn conflict(text: impl Into<String>) -> Refusal {
    Refusal::Said(StatusCode::CONFLICT, text.into())
}

/// Runs kopia with passwords that nobody else can see. Without one, kopia takes what it saved.
pub fn ask(repo: &Repo, words: &[&str], password: Option<&str>, new: Option<&str>, limit: Duration) -> Result<Bytes, String> {
    let (program, start) = repo.start.split_first().ok_or("kopia was not found")?;
    let args: Vec<String> = start.iter().cloned().chain(words.iter().map(|w| (*w).to_owned())).collect();
    let mut command = run::command(program, &args);
    command.env("KOPIA_CHECK_FOR_UPDATES", "false");
    if let Some(password) = password {
        command.env("KOPIA_PASSWORD", password);
    }
    if let Some(new) = new {
        command.env("KOPIA_NEW_PASSWORD", new);
    }
    let said = run::finish_bytes(command, None, Some(limit)).map_err(|e| e.to_string())?;
    if said.code == Some(0) { Ok(said) } else { Err(if said.is_late { "kopia took too long.".into() } else { said.err }) }
}

/// Both files as kopia reads them from the storage. Opening the repository for that also tells whether the password fits.
fn through_kopia(repo: &Repo, password: Option<&str>) -> Result<Pair, String> {
    let mut out = Pair::default();
    for (at, name) in FILES.iter().enumerate().rev() {
        out[at] = match ask(repo, &["blob", "show", name], password, None, LIMIT) {
            Ok(said) => Some(said.out),
            Err(e) if at == 0 && e.to_lowercase().contains("not found") => None,
            Err(e) => return Err(e),
        };
    }
    Ok(out)
}

/// The folder of a repository that is kept in one.
fn folder_of(repo: &Repo) -> Option<PathBuf> {
    let connection = coexist::read_connection(&coexist::connection_file(repo));
    let path = connection["storage"]["config"]["path"].as_str().filter(|_| connection["storage"]["type"] == "filesystem")?;
    Some(PathBuf::from(path)).filter(|p| place(p, FILES[1]).is_file())
}

fn place(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.f"))
}

/// What the two files are called in the repository's storage. Where it has folders, kopia adds an ending.
fn names_there(repo: &Repo) -> String {
    let connection = coexist::read_connection(&coexist::connection_file(repo));
    let has_ending = matches!(connection["storage"]["type"].as_str(), Some("filesystem" | "sftp" | "webdav" | "rclone"));
    FILES.map(|name| format!("{name}{}", if has_ending { ".f" } else { "" })).join(" and ")
}

/// Where kopia keeps what it has read of this repository.
fn cache_of(repo: &Repo) -> Option<PathBuf> {
    let file = coexist::connection_file(repo);
    let connection = coexist::read_connection(&file);
    let cache = connection["caching"]["cacheDirectory"].as_str().filter(|c| !c.is_empty())?;
    // Written as seen from the connection file's folder
    Some(file.parent().unwrap_or(Path::new("")).join(cache))
}

/// Has kopia read both files from the storage again. It keeps them for a quarter of an hour, and would go on with one that
/// was put back since.
pub fn forget_cached(repo: &Repo) {
    if let Some(cache) = cache_of(repo) {
        FILES.iter().for_each(|name| drop(fs::remove_file(cache.join(name))));
    }
}

/// Both files by their names, read anew.
pub fn key_files(repo: &Repo, password: &str) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    forget_cached(repo);
    let files = through_kopia(repo, Some(password))?;
    Ok(FILES.into_iter().zip(files).filter_map(|(name, content)| Some((name, content?))).collect())
}

/// Whether a password opens the repository now. An error: nobody can say, as it can't be reached.
pub fn opens(repo: &Repo, password: &str) -> Result<bool, String> {
    // What kopia kept would still open with a password from before
    forget_cached(repo);
    // Not `repository status`: that fails on servers that can't say how much room they have
    match ask(repo, &["blob", "show", FILES[1]], Some(password), None, LOOK) {
        Ok(_) => Ok(true),
        Err(e) if e.contains(WRONG) => Ok(false),
        Err(e) => Err(web::last_words(&e)),
    }
}

/// kopia's own id of the repository.
pub fn unique(repo: &Repo, password: &str) -> Option<String> {
    crate::storage_file::unique_of(&ask(repo, &["blob", "show", FILES[1]], Some(password), None, LOOK).ok()?.out)
}

/// Tells one state of the file with the password from the next, as far as kopia has seen it on this computer. Reads nothing
/// of the storage, so no disk is woken for it.
pub fn mark(repo: &Repo) -> Option<String> {
    let kept = fs::read(cache_of(repo)?.join(FILES[1])).ok()?;
    Some(Sha256::digest(&kept).iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// Writes both files as they were before a change. `true`: the repository opens again with the password it had.
fn put_back(repo: &Repo, before: &Pair, password: &str) -> bool {
    let into = |place: &dyn Fn(&str) -> PathBuf| FILES.iter().zip(before).all(|(name, content)| content.as_ref().is_none_or(|c| files::save(&place(name), c).is_ok()));
    match folder_of(repo) {
        Some(folder) => drop(into(&|name| place(&folder, name))),
        None => {
            if cache_of(repo).is_some_and(|cache| fs::create_dir_all(&cache).is_ok() && into(&|name| cache.join(name))) {
                // The first file alone can be enough, so what counts is whether it opens afterwards
                let _ = ask(repo, &["repository", "change-password"], Some(password), Some(password), LIMIT);
            }
        }
    }
    forget_cached(repo);
    through_kopia(repo, Some(password)).is_ok()
}

/// Both files as they are now, by whatever way still works.
fn now(repo: &Repo, passwords: [&str; 2]) -> Option<Pair> {
    match folder_of(repo) {
        Some(folder) => Some(FILES.map(|name| fs::read(place(&folder, name)).ok())),
        None => passwords.iter().find_map(|p| through_kopia(repo, Some(p)).ok()),
    }
}

/// Copies of both files on this computer. They open the repository with the password it had, so they go once it has
/// another.
struct Kept(PathBuf);

impl Kept {
    fn new(app: &crate::App, repo: &Repo, files: &Pair) -> Result<Kept, String> {
        let time = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y%m%d-%H%M%S").to_string();
        let kept = Kept(app.own.data.join("password-change").join(format!("repo{}-{time}", repo.id)));
        fs::create_dir_all(&kept.0).map_err(|e| e.to_string())?;
        for (name, content) in FILES.iter().zip(files) {
            if let Some(content) = content {
                files::save(&kept.0.join(name), content).map_err(|e| e.to_string())?;
            }
        }
        Ok(kept)
    }

    /// All that are left of a repository.
    fn left(app: &App, repo: &str) -> Vec<Kept> {
        let start = format!("repo{repo}-");
        let folders = fs::read_dir(app.own.data.join("password-change")).into_iter().flatten().flatten();
        folders.filter(|e| e.file_name().to_string_lossy().starts_with(&start)).map(|e| Kept(e.path())).collect()
    }

    /// `None`: the one every repository has isn't there.
    fn read(&self) -> Option<Pair> {
        let files = FILES.map(|name| fs::read(self.0.join(name)).ok());
        files[1].is_some().then_some(files)
    }

    /// What somebody can do with them.
    fn by_hand(&self, repo: &Repo) -> String {
        format!("Put the files from {} into the repository's storage as {}, then use the old password.", self.0.display(), names_there(repo))
    }

    fn discard(self) {
        for name in FILES {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
        let _ = self.0.parent().map(fs::remove_dir);
    }
}

/// What became of a change that kopia didn't end well.
enum Outcome {
    Changed,
    Unchanged,
    /// Nobody can open the repository until the files are put back by hand.
    Broken,
}

fn mend(repo: &Repo, before: &Pair, current: &str, new: &str) -> Outcome {
    match now(repo, [current, new]) {
        Some(files) if files == *before => return Outcome::Unchanged,
        Some(files) if files[1] != before[1] => return Outcome::Changed,
        // Only the first file is new. kopia still remembers both as they were for some minutes, so it can go on from there
        Some(_) if ask(repo, &["repository", "change-password"], Some(current), Some(new), LIMIT).is_ok() => return Outcome::Changed,
        _ => {}
    }
    for pause in TRIES {
        std::thread::sleep(Duration::from_secs(pause));
        if put_back(repo, before, current) {
            return Outcome::Unchanged;
        }
    }
    Outcome::Broken
}

fn change_it(app: &Shared, actor: &str, repo: &Repo, current: &str, new: &str) -> Result<(), Refusal> {
    let _no_index_run = app.passes.keep_out(Some(&repo.id)).ok_or_else(|| conflict("This repository is being indexed right now. Try again when it's done."))?;
    let _alone = Alone::take(app, &repo.id).map_err(conflict)?;
    if app.engine.is_backing_up(&repo.id) {
        return Err(conflict("A backup is running or waiting on this repository. Try again when it's done."));
    }
    // Its kopia would stop reading files with the old password within minutes
    if mounts::has_any(app, &repo.id) {
        return Err(conflict("A snapshot of this repository is mounted. Unmount it first, then try again."));
    }
    // Its server goes on with the old password for a while and would then fail in the middle of something
    app.engine.stand_aside(&repo.id);
    // What kopia kept would refuse a password that was set on another computer, and accept the one from before
    forget_cached(repo);
    let before = through_kopia(repo, Some(current)).map_err(|e| {
        if e.contains(WRONG) {
            Refusal::bad("That isn't the current password.")
        } else {
            Refusal::Said(StatusCode::BAD_GATEWAY, or(web::last_words(&e), "kopia couldn't open the repository."))
        }
    })?;
    let kept = Kept::new(app, repo, &before).map_err(|e| Refusal::failed(format!("Nothing was changed: {e}")))?;
    crate::recovery::before_change(app, repo, current, new);
    let Err(why) = ask(repo, &["repository", "change-password"], Some(current), Some(new), LIMIT) else {
        kept.discard();
        return Ok(());
    };
    let why = or(web::last_words(&why), "kopia couldn't change the password.");
    tracing::error!("repository {}: kopia broke off while it changed the password: {why}", repo.id);
    match mend(repo, &before, current, new) {
        Outcome::Unchanged => {
            kept.discard();
            crate::recovery::after_no_change(app, repo, current);
            Err(Refusal::Said(StatusCode::BAD_GATEWAY, format!("The password wasn't changed: {why}")))
        }
        Outcome::Changed => {
            kept.discard();
            // What failed came after it, most likely saving the password for this computer
            connecting::save_password(app, actor, &repo.id, new);
            Ok(())
        }
        Outcome::Broken => {
            let by_hand = kept.by_hand(repo);
            look_after(app, repo);
            Err(Refusal::Said(
                StatusCode::BAD_GATEWAY,
                format!(
                    "kopia broke off while it changed the password ({why}), and the repository may not open now. Your backups are still there. KopiaLens keeps trying to put the old password back. If it still doesn't open in half an hour: {by_hand}"
                ),
            ))
        }
    }
}

// ---- changes that were cut off

/// Repositories that don't open since a password change was cut off, and what can be done.
#[derive(Default)]
pub struct CutOff(Mutex<HashMap<String, String>>);

impl CutOff {
    fn set(&self, repo: &str, what: Option<String>) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match what {
            Some(what) => drop(all.insert(repo.to_owned(), what)),
            None => drop(all.remove(repo)),
        }
    }

    /// The same for the list of what is wrong with a repository.
    pub fn check(&self, repo: &Repo) -> Option<Value> {
        let what = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).cloned()?;
        Some(
            json!({"id": "password-cut-off", "status": "warn", "title": "The password change was cut off, and the repository doesn't open now", "detail": format!("Your backups are still there. {what}"), "fix_command": null}),
        )
    }
}

/// How a repository is after a change that was cut off.
enum After {
    Opens,
    IsBack,
    /// Something else goes on there, or its storage doesn't answer.
    Unknown,
    Shut(String),
}

/// Whether kopia opens the first of the two files with the password and not the second: the one state that is put right here.
/// A password that fits neither file is the user's to enter.
fn is_cut_off(said: &str) -> bool {
    !said.contains(WRONG) && said.to_lowercase().contains("blobcfg")
}

fn try_again(app: &Shared, repo: &Repo) -> After {
    let Some(_no_index_run) = app.passes.keep_out(Some(&repo.id)) else { return After::Unknown };
    let Ok(_alone) = Alone::take(app, &repo.id) else { return After::Unknown };
    let kept = Kept::left(app, &repo.id);
    let Some(by_hand) = kept.last().map(|k| k.by_hand(repo)) else { return After::Opens };
    forget_cached(repo);
    match through_kopia(repo, None) {
        Ok(_) => {
            kept.into_iter().for_each(Kept::discard);
            After::Opens
        }
        Err(e) if is_cut_off(&e) => {
            // With several, nobody can say which one belongs to it
            let [one] = kept.as_slice() else { return After::Shut(by_hand) };
            let Some(password) = temporary::saved_password(&coexist::connection_file(repo)) else { return After::Shut(by_hand) };
            app.engine.stand_aside(&repo.id);
            if !one.read().is_some_and(|before| put_back(repo, &before, &password)) {
                return After::Shut(by_hand);
            }
            kept.into_iter().for_each(Kept::discard);
            After::IsBack
        }
        Err(e) => {
            tracing::warn!("repository {}: a password change was cut off, and it doesn't open to look: {}", repo.id, web::last_words(&e));
            After::Unknown
        }
    }
}

/// Puts a repository right whose password change was cut off, behind everything else, and tells what came of it.
fn look_after(app: &Shared, repo: &Repo) {
    let (app, repo) = (app.clone(), repo.clone());
    std::thread::spawn(move || {
        let title = format!("The password change of {} was cut off", engine::called(&repo));
        let mut shut = None;
        for pause in LATER_TRIES {
            std::thread::sleep(Duration::from_secs(pause));
            shut = match try_again(&app, &repo) {
                After::Opens => return app.passwords.set(&repo.id, None),
                After::IsBack => {
                    app.passwords.set(&repo.id, None);
                    app.engine.forgive(&repo.id);
                    app.forget_listing(&repo.id);
                    app.engine.wake();
                    let summary = json!({"ok": true, "put_back": true});
                    app.own.audit.write("KopiaLens", Entry { event: "executed", action: "repo-password", repo: Some(&repo.id), summary, code: Some(0), ..Entry::default() });
                    return engine::alert(&app, Some(&repo.id), "warn", &title, "KopiaLens put the old password back. Your backups are fine.");
                }
                After::Unknown => shut,
                After::Shut(by_hand) => {
                    app.passwords.set(&repo.id, Some(by_hand.clone()));
                    Some(by_hand)
                }
            };
        }
        if let Some(by_hand) = shut {
            engine::alert(&app, Some(&repo.id), "error", &title, &format!("The repository doesn't open now. Your backups are still there. {by_hand}"));
        }
    });
}

/// At the start: changes that KopiaLens didn't live to see the end of.
pub fn begin(app: &Shared) {
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo && !Kept::left(app, &r.id).is_empty()) {
        if let Ok(repo) = app.repo(&repo.id) {
            look_after(app, &repo);
        }
    }
}

fn or(text: String, other: &str) -> String {
    if text.is_empty() { other.into() } else { text }
}

/// Apps on this computer with a connection of their own to the repository, which ask for the new password.
fn strangers(view: &coexist::View) -> Vec<&'static str> {
    let own = [("KopiaUI", view.kopiaui_connection.is_some() && !view.kopiaui_shares_file), ("BlinkDisk", view.has_vault())];
    own.into_iter().filter(|(_, has)| *has).map(|(name, _)| name).collect()
}

pub async fn change(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, current, new) = (b.needed("repo"), b.needed("current"), b.needed("new"));
    b.checked()?;
    let record = backups::needed(&app, &repo)?;
    let actor = asked.caller().actor;
    sent(apart(move || give_new(&app, &actor, &record, &current, &new)).await??)
}

/// Changes a repository's password, after making sure that nobody else has it open.
pub fn give_new(app: &Shared, actor: &str, record: &Repo, current: &str, new: &str) -> Result<Value, Refusal> {
    if current.is_empty() || new.trim().is_empty() {
        return Err(Refusal::bad("Enter the current password and a new one."));
    }
    if current == new {
        return Err(Refusal::bad("The new password is the same as the current one."));
    }
    if coexist::read_connection(&coexist::connection_file(record))["apiServer"].is_object() {
        return Err(conflict("This repository is reached through a kopia server. Its password is changed there."));
    }
    app.watch.forget();
    let view = coexist::view(app, record);
    if !view.conflict.is_empty() {
        return Err(conflict(format!("{} has this repository open. Quit it first, then try again.", view.other())));
    }
    let done = change_it(app, actor, record, current, new);
    app.own.audit.write(
        actor,
        Entry {
            event: "executed",
            action: "repo-password",
            repo: Some(&record.id),
            summary: json!({"ok": done.is_ok()}),
            code: Some(i64::from(done.is_err())),
            ..Entry::default()
        },
    );
    done?;
    // kopia reads its file anew here, so that this change isn't taken for another program's later
    let _ = opens(record, new);
    crate::recovery::learned(app, &record.id, new, true);
    crate::recovery::is_renewed(app, &record.id);
    Ok(json!({"ok": true, "ask_again": strangers(&view)}))
}
