//! One small file of KopiaLens beside kopia's own in a repository's storage: the password, locked for a recovery key.
//!
//! A storage that is a folder gets it directly. Into any other, kopia carries it: from a small folder that holds kopia's two
//! key files and this one, `repository sync-to` copies what the storage lacks. It is told never to replace a file that is
//! there, so that kopia's key files can't be touched, however old the ones in the small folder are: with outdated ones it
//! would bring an old password back. A new version of the file therefore takes the old one away first.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use kopialens_state::files;
use serde_json::{Value, json};

use crate::jobs::Alone;
use crate::repos::Repo;
use crate::temporary::{self, Folder};
use crate::{App, coexist, password, run, web};

/// At most 20 characters with the key's name, or kopia looks for the file in a subfolder and leaves it out of copies.
const NAME: &str = "kopialens-key-";
const LIMIT: Duration = Duration::from_secs(300);
/// The same for a question somebody waits for.
const FOR_SOMEBODY: Duration = Duration::from_secs(20);
/// Something else goes on in the repository, so it isn't a failure.
pub const BUSY: &str = "the repository is in use";
const AWAY: &str = "The repository can't be reached right now.";

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Storage {
    Folder,
    Remote,
    /// Reached through a kopia server, which has the password and the storage to itself.
    Server,
}

pub fn of(repo: &Repo) -> Storage {
    let connection = coexist::read_connection(&coexist::connection_file(repo));
    let kind = connection["storage"]["type"].as_str().or_else(|| repo.record["storage"]["type"].as_str()).unwrap_or_default();
    match kind {
        _ if connection["apiServer"].is_object() => Storage::Server,
        "server" => Storage::Server,
        "filesystem" => Storage::Folder,
        _ => Storage::Remote,
    }
}

pub fn folder(repo: &Repo) -> Option<PathBuf> {
    let connection = coexist::read_connection(&coexist::connection_file(repo));
    let known = |v: &Value| v["config"]["path"].as_str().filter(|_| v["type"] == "filesystem").map(PathBuf::from);
    known(&connection["storage"]).or_else(|| known(&repo.record["storage"]))
}

/// Whether the repository's drive isn't there now. That costs nothing to see, so nobody has to wait before the next look.
pub fn is_unplugged(repo: &Repo) -> bool {
    folder(repo).is_some_and(|f| !f.to_string_lossy().starts_with(r"\\") && !f.exists())
}

/// The id of the repository that lies in a folder.
pub fn unique_in(folder: &Path) -> Option<String> {
    unique_of(&fs::read(folder.join("kopia.repository.f")).ok()?)
}

/// The same from kopia's own file, where it stands for everybody to read.
pub fn unique_of(file: &[u8]) -> Option<String> {
    let about: Value = serde_json::from_slice(file).ok()?;
    let id = BASE64_STANDARD.decode(about["uniqueID"].as_str()?).ok()?;
    Some(id.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn path(folder: &Path, key: &str) -> PathBuf {
    folder.join(format!("{NAME}{key}.f"))
}

/// Only names this module makes itself are ever written or deleted.
fn named(key: &str) -> Result<String, String> {
    let is_one = key.len() == 6 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if is_one { Ok(format!("{NAME}{key}")) } else { Err("the key has no name".into()) }
}

/// The folder, if it holds this very repository: a drive's letter can lead to another one by now.
fn own_folder(repo: &Repo) -> Result<PathBuf, String> {
    let folder = folder(repo).ok_or(AWAY)?;
    let there = unique_in(&folder).ok_or(AWAY)?;
    match repo.record["unique_id"].as_str().filter(|u| !u.is_empty()) {
        Some(known) if known != there => Err("Another repository is in this folder now.".into()),
        _ => Ok(folder),
    }
}

/// kopia's reason without the names of everything that led there.
fn said(why: String) -> String {
    let words = web::last_words(&why);
    let words = words.rsplit("retries: ").next().unwrap_or_default().trim();
    if words.is_empty() { AWAY.into() } else { words.into() }
}

/// What the storage holds under a name. `None`: nothing.
fn there(repo: &Repo, name: &str, password: &str) -> Result<Option<Vec<u8>>, String> {
    there_within(repo, name, password, LIMIT)
}

fn there_within(repo: &Repo, name: &str, password: &str, limit: Duration) -> Result<Option<Vec<u8>>, String> {
    match password::ask(repo, &["blob", "show", name], Some(password), None, limit) {
        Ok(said) => Ok(Some(said.out)),
        Err(e) if e.to_lowercase().contains("not found") => Ok(None),
        Err(e) => Err(said(e)),
    }
}

fn delete(repo: &Repo, name: &str, password: &str) -> Result<(), String> {
    password::ask(repo, &["blob", "delete", name, "--dangerous-commands=enabled"], Some(password), None, LIMIT).map(drop).map_err(said)
}

/// Keeps a repository free, unless the caller has done that already, and finds the password that opens it.
fn begin(app: &App, repo: &Repo, password: Option<&str>) -> Result<(Option<Alone>, String), String> {
    let alone = match password {
        Some(_) => None,
        None => Some(app.me().and_then(|a| Alone::take(&a, &repo.id).ok()).ok_or(BUSY)?),
    };
    let password = password.map(str::to_owned).or_else(|| temporary::saved_password(&coexist::connection_file(repo)));
    Ok((alone, password.ok_or("The repository's password isn't saved on this computer.")?))
}

/// Puts the file into the storage and reads it back. `password`: one that opens the repository, given by somebody who
/// keeps it free already.
pub fn put(app: &App, repo: &Repo, key: &str, content: &[u8], password: Option<&str>) -> Result<(), String> {
    let name = named(key)?;
    match of(repo) {
        Storage::Server => return Err("This repository is reached through a kopia server.".into()),
        Storage::Folder => {
            let file = path(&own_folder(repo)?, key);
            if fs::read(&file).ok().as_deref() != Some(content) {
                files::save(&file, content).map_err(|e| e.to_string())?;
            }
            return if fs::read(&file).ok().as_deref() == Some(content) { Ok(()) } else { Err("The file couldn't be read back.".into()) };
        }
        Storage::Remote => {}
    }
    let (_alone, password) = begin(app, repo, password)?;
    match there(repo, &name, &password)? {
        Some(now) if now == content => return Ok(()),
        Some(_) => delete(repo, &name, &password)?,
        None => {}
    }
    carry(repo, &name, content, &password)?;
    if there(repo, &name, &password)?.as_deref() == Some(content) { Ok(()) } else { Err("The storage didn't take the file.".into()) }
}

fn carry(repo: &Repo, name: &str, content: &[u8], password: &str) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let folder = Folder::new(temporary::FOR_EDITING).map_err(text)?;
    let small = folder.0.join("small");
    fs::create_dir(&small).map_err(text)?;
    for (own, content) in password::key_files(repo, password).map_err(said)? {
        fs::write(small.join(format!("{own}.f")), content).map_err(text)?;
    }
    fs::write(small.join(format!("{name}.f")), content).map_err(text)?;
    // Holds the keys to the storage, as the connection itself does, and goes with the folder
    let target = folder.0.join("target.json");
    let connection = temporary::connection(&coexist::connection_file(repo))?;
    fs::write(&target, json!({"storage": connection["storage"]}).to_string()).map_err(text)?;
    let shown = |p: &Path| p.display().to_string();
    let mut small_repo = repo.clone();
    small_repo.start.truncate(1);
    small_repo.start.extend(["--config-file".to_owned(), shown(&folder.0.join("small.config"))]);
    let tell = |words: &[&str]| password::ask(&small_repo, words, Some(password), None, LIMIT).map(drop).map_err(said);
    tell(&["repository", "connect", "filesystem", "--path", &shown(&small), "--no-persist-credentials", "--cache-directory", &shown(&folder.0.join("cache"))])?;
    tell(&["repository", "sync-to", "from-config", "--file", &shown(&target), "--no-update", "--no-delete", "--must-exist"])
}

/// Whether the storage holds the file with this content now.
pub fn holds(app: &App, repo: &Repo, key: &str, content: &[u8]) -> Result<bool, String> {
    let name = named(key)?;
    match of(repo) {
        Storage::Server => Ok(false),
        Storage::Folder => Ok(fs::read(path(&own_folder(repo)?, key)).ok().as_deref() == Some(content)),
        Storage::Remote => {
            let (_alone, password) = begin(app, repo, None)?;
            Ok(there_within(repo, &name, &password, FOR_SOMEBODY)?.as_deref() == Some(content))
        }
    }
}

/// Takes the file out of the storage. One that isn't there counts as taken out. `is_asked`: somebody waits for it.
pub fn remove(app: &App, repo: &Repo, key: &str, is_asked: bool) -> Result<(), String> {
    let name = named(key)?;
    match of(repo) {
        Storage::Server => Ok(()),
        Storage::Folder => match fs::remove_file(path(&own_folder(repo)?, key)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
        Storage::Remote => {
            let (_alone, password) = begin(app, repo, None)?;
            if there_within(repo, &name, &password, if is_asked { FOR_SOMEBODY } else { LIMIT })?.is_some() { delete(repo, &name, &password) } else { Ok(()) }
        }
    }
}

/// Whether a password opens the repository in a folder KopiaLens isn't connected to.
pub fn opens(app: &App, folder: &Path, password: &str) -> Result<bool, String> {
    let program = app.programs.find(&app.own.settings).ok_or("kopia was not found")?;
    let own = Folder::new(temporary::FOR_READING).map_err(|e| e.to_string())?;
    let shown = |p: PathBuf| p.display().to_string();
    let args = [
        "--config-file".to_owned(),
        shown(own.0.join("try.config")),
        "repository".into(),
        "connect".into(),
        "filesystem".into(),
        "--path".into(),
        shown(folder.to_owned()),
        "--readonly".into(),
        "--no-persist-credentials".into(),
        "--cache-directory".into(),
        shown(own.0.join("cache")),
    ];
    let mut command = run::command(&program.path.display().to_string(), &args);
    command.env("KOPIA_CHECK_FOR_UPDATES", "false").env("KOPIA_PASSWORD", password);
    let said = run::finish(command, Some(LIMIT)).map_err(|e| e.to_string())?;
    match said.code {
        Some(0) => Ok(true),
        _ if said.err.contains(password::WRONG) => Ok(false),
        _ => Err(web::last_words(&said.err)),
    }
}
