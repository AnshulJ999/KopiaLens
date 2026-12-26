//! Changing a repository's password.
//!
//! The password opens two small files in the repository's storage. kopia writes them anew one after the other, and if it
//! breaks off in between, no password opens the repository any more. So both are kept until the change is whole, and put
//! back if it isn't.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::http::StatusCode;
use kopialens_state::audit::Entry;
use kopialens_state::files;
use serde_json::json;

use crate::asked::Asked;
use crate::help::apart;
use crate::jobs::Alone;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::run::{self, Bytes};
use crate::{Answer, Shared, backups, coexist, connecting, sent, web};

/// In the order kopia writes them. A repository without special settings for its storage may lack the first.
const FILES: [&str; 2] = ["kopia.blobcfg", "kopia.repository"];
const LIMIT: Duration = Duration::from_secs(300);
const WRONG: &str = "invalid repository password";

type Pair = [Option<Vec<u8>>; 2];

fn conflict(text: impl Into<String>) -> Refusal {
    Refusal::Said(StatusCode::CONFLICT, text.into())
}

/// Runs kopia with passwords that nobody else can see.
fn ask(repo: &Repo, words: &[&str], password: &str, new: Option<&str>) -> Result<Bytes, String> {
    let args: Vec<String> = repo.start[1..].iter().cloned().chain(words.iter().map(|w| (*w).to_owned())).collect();
    let mut command = run::command(&repo.start[0], &args);
    command.env("KOPIA_PASSWORD", password).env("KOPIA_CHECK_FOR_UPDATES", "false");
    if let Some(new) = new {
        command.env("KOPIA_NEW_PASSWORD", new);
    }
    let said = run::finish_bytes(command, None, Some(LIMIT)).map_err(|e| e.to_string())?;
    if said.code == Some(0) { Ok(said) } else { Err(if said.is_late { "kopia took too long.".into() } else { said.err }) }
}

/// Both files as kopia reads them from the storage. Opening the repository for that also tells whether the password fits.
fn through_kopia(repo: &Repo, password: &str) -> Result<Pair, String> {
    let mut out = Pair::default();
    for (at, name) in FILES.iter().enumerate().rev() {
        out[at] = match ask(repo, &["blob", "show", name], password, None) {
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

/// Has kopia read both files from the storage again. It keeps them for a quarter of an hour, and would go on with one that
/// was put back since.
fn forget_cached(repo: &Repo) {
    let file = coexist::connection_file(repo);
    let connection = coexist::read_connection(&file);
    if let Some(cache) = connection["caching"]["cacheDirectory"].as_str().filter(|c| !c.is_empty()) {
        // Written as seen from the connection file's folder
        let cache = file.parent().unwrap_or(Path::new("")).join(cache);
        FILES.iter().for_each(|name| drop(fs::remove_file(cache.join(name))));
    }
}

/// Both files as they are now, by whatever way still works.
fn now(repo: &Repo, passwords: [&str; 2]) -> Option<Pair> {
    match folder_of(repo) {
        Some(folder) => Some(FILES.map(|name| fs::read(place(&folder, name)).ok())),
        None => passwords.iter().find_map(|p| through_kopia(repo, p).ok()),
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
    let Some(files) = now(repo, [current, new]) else { return Outcome::Broken };
    if files == *before {
        return Outcome::Unchanged;
    }
    if files[1] != before[1] {
        return Outcome::Changed;
    }
    // Only the first file is new. kopia still remembers both as they were for some minutes, so it can go on from there
    if ask(repo, &["repository", "change-password"], current, Some(new)).is_ok() {
        return Outcome::Changed;
    }
    let Some(folder) = folder_of(repo) else { return Outcome::Broken };
    let is_back = FILES.iter().zip(before).all(|(name, content)| content.as_ref().is_none_or(|c| files::save(&place(&folder, name), c).is_ok()));
    forget_cached(repo);
    if is_back && now(repo, [current, new]).as_ref() == Some(before) { Outcome::Unchanged } else { Outcome::Broken }
}

fn change_it(app: &Shared, actor: &str, repo: &Repo, current: &str, new: &str) -> Result<(), Refusal> {
    let _no_index_run = app.passes.keep_out(Some(&repo.id)).ok_or_else(|| conflict("This repository is being indexed right now. Try again when it's done."))?;
    let _alone = Alone::take(app, &repo.id).map_err(conflict)?;
    if app.engine.is_backing_up(&repo.id) {
        return Err(conflict("A backup is running or waiting on this repository. Try again when it's done."));
    }
    // Its server goes on with the old password for a while and would then fail in the middle of something
    app.engine.stand_aside(&repo.id);
    let before = through_kopia(repo, current).map_err(|e| {
        if e.contains(WRONG) {
            Refusal::bad("That isn't the current password.")
        } else {
            Refusal::Said(StatusCode::BAD_GATEWAY, or(web::last_words(&e), "kopia couldn't open the repository."))
        }
    })?;
    let kept = Kept::new(app, repo, &before).map_err(|e| Refusal::failed(format!("Nothing was changed: {e}")))?;
    let Err(why) = ask(repo, &["repository", "change-password"], current, Some(new)) else {
        kept.discard();
        return Ok(());
    };
    let why = or(web::last_words(&why), "kopia couldn't change the password.");
    tracing::error!("repository {}: kopia broke off while it changed the password: {why}", repo.id);
    match mend(repo, &before, current, new) {
        Outcome::Unchanged => {
            kept.discard();
            Err(Refusal::Said(StatusCode::BAD_GATEWAY, format!("The password wasn't changed: {why}")))
        }
        Outcome::Changed => {
            kept.discard();
            // What failed came after it, most likely saving the password for this computer
            connecting::save_password(app, actor, &repo.id, new);
            Ok(())
        }
        Outcome::Broken => Err(Refusal::Said(
            StatusCode::BAD_GATEWAY,
            format!(
                "kopia broke off while it changed the password ({why}), and the repository may not open now. Your backups are still there. Put the files from {} back into the repository's storage, over the ones with the same names, and use the current password.",
                kept.0.display()
            ),
        )),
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
    if current.is_empty() || new.trim().is_empty() {
        return Err(Refusal::bad("Enter the current password and a new one."));
    }
    if current == new {
        return Err(Refusal::bad("The new password is the same as the current one."));
    }
    let actor = asked.caller().actor;
    let work = move || {
        if coexist::read_connection(&coexist::connection_file(&record))["apiServer"].is_object() {
            return Err(conflict("This repository is reached through a kopia server. Its password is changed there."));
        }
        app.watch.forget();
        let view = coexist::view(&app, &record);
        if !view.conflict.is_empty() {
            return Err(conflict(format!("{} has this repository open. Quit it first, then try again.", view.other())));
        }
        let done = change_it(&app, &actor, &record, &current, &new);
        app.own.audit.write(
            &actor,
            Entry {
                event: "executed",
                action: "repo-password",
                repo: Some(&record.id),
                summary: json!({"ok": done.is_ok()}),
                code: Some(i64::from(done.is_err())),
                ..Entry::default()
            },
        );
        done.map(|()| json!({"ok": true, "ask_again": strangers(&view)}))
    };
    sent(apart(work).await??)
}
