//! A kopia server for a moment, for what kopia's commands can't do, or only slowly. It runs on a copy of a repository's
//! connection file with another computer's name, so that it plans no backups and never owns the maintenance. The copy
//! can't find the password kopia has saved, which goes by the file's path, so it is looked up for the real file and
//! handed over in the environment. It is never stored, logged, or shown.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use base64::prelude::{BASE64_STANDARD, Engine as _};
use kopialens_state::{keychain, random};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sysinfo::{Pid, ProcessesToUpdate};

use crate::repos::Repo;
use crate::web::Client;
use crate::{coexist, run, web};

const PATIENCE: Duration = Duration::from_secs(300);
/// How long it gets to end by itself.
const FAREWELL: Duration = Duration::from_secs(20);
const UNREADABLE: &str = "Couldn't read this repository's connection file.";

pub enum Failed {
    /// No saved password opens the repository, so somebody has to type it.
    NeedsPassword,
    Said(String),
}

pub struct Wish<'a> {
    /// What it calls itself, instead of this computer.
    pub name: &'a str,
    pub only_reads: bool,
    /// Takes what kopia keeps on this computer for the real connection, instead of a new and empty place.
    pub shares_cache: bool,
    /// Requests that will run side by side.
    pub at_once: usize,
    /// A password somebody has typed.
    pub password: Option<&'a str>,
}

/// What such a server calls itself towards kopia. Its folder begins with that, too.
pub const FOR_READING: &str = "kopialens-read";
pub const FOR_EDITING: &str = "kopialens-edit";

/// A folder only this user can read, which goes when nobody needs it any more.
pub struct Folder(pub PathBuf);

impl Folder {
    /// Named after this process, so that somebody can tell later whether it is still in use.
    pub fn new(name: &str) -> std::io::Result<Folder> {
        let folder = std::env::temp_dir().join(format!("{name}-{}-{}", std::process::id(), random::hex(6)));
        #[allow(unused_mut)]
        let mut make = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            make.mode(0o700);
        }
        make.create(&folder)?;
        Ok(Folder(folder))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Takes away the folders of processes that were ended: their copy of the connection holds the keys to the storage.
pub fn clear_left_over() {
    let owner = |name: &str| -> Option<Pid> {
        let rest = [FOR_READING, FOR_EDITING].iter().find_map(|n| name.strip_prefix(n)?.strip_prefix('-'))?;
        let (id, code) = rest.split_once('-')?;
        (code.len() == 12 && code.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id.parse().ok().map(Pid::from_u32))?
    };
    let found = fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten();
    let found: Vec<(PathBuf, Pid)> = found.filter_map(|e| Some((e.path(), owner(e.file_name().to_str()?)?))).collect();
    // Without knowing who is still there, nothing is taken away
    let Some(mut system) = crate::run::programs() else { return };
    system.refresh_processes(ProcessesToUpdate::Some(&found.iter().map(|f| f.1).collect::<Vec<_>>()), false);
    for (folder, id) in found {
        let made = fs::metadata(&folder).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        // Another process can have got the number since
        if system.process(id).is_some_and(|p| p.start_time() <= made) {
            continue;
        }
        match fs::remove_dir_all(&folder) {
            Ok(()) => tracing::info!("took away {}, left over by a process that was ended", folder.display()),
            // Another KopiaLens that starts at the same moment was quicker
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("{} is left over and couldn't be removed: {e}", folder.display()),
        }
    }
}

/// For a command that must see what the storage itself holds. kopia otherwise answers from what it keeps on this
/// computer, and damage in the storage goes unnoticed.
pub struct Uncached {
    folder: Folder,
    /// How such a command begins.
    pub start: Vec<String>,
    password: Option<String>,
}

impl Uncached {
    pub fn of(repo: &Repo) -> std::io::Result<Uncached> {
        let folder = Folder::new(FOR_READING)?;
        let original = coexist::connection_file(repo);
        if let (Some(program), Some(password), Ok(mut copy)) = (repo.start.first(), saved_password(&original), connection(&original)) {
            copy["readonly"] = json!(true);
            // Without a folder kopia keeps nothing. Sizes of 0 make it crash
            if let Some(caching) = copy.get_mut("caching").and_then(Value::as_object_mut) {
                caching.remove("cacheDirectory");
            }
            let file = folder.0.join("repository.config");
            fs::write(&file, copy.to_string())?;
            let start = vec![program.clone(), "--config-file".into(), file.display().to_string()];
            return Ok(Uncached { folder, start, password: Some(password) });
        }
        // kopia finds the password only for the real connection, so that one gets an empty folder of its own
        Ok(Uncached { folder, start: repo.start.clone(), password: None })
    }

    /// The same with a cache that begins empty and goes afterwards. Lists of folders that are needed again and again are read
    /// once then, which on a hard disk is many times as quick as reading each of them by itself.
    pub fn from_empty(repo: &Repo) -> std::io::Result<Uncached> {
        Ok(Uncached { folder: Folder::new(FOR_READING)?, start: repo.start.clone(), password: None })
    }

    pub fn prepare(&self, command: &mut std::process::Command) {
        const FOLDER: &str = "KOPIA_CACHE_DIRECTORY";
        match &self.password {
            Some(password) => command.env("KOPIA_PASSWORD", password).env_remove(FOLDER),
            None => command.env(FOLDER, self.folder.0.join("cache")),
        };
    }
}

pub struct Temporary {
    server: Mutex<Child>,
    pub client: Client,
    _folder: Folder,
}

/// The ways one path may have been written when kopia saved its password.
fn spellings(file: &Path) -> Vec<String> {
    let shown = file.display().to_string();
    let mut all = vec![shown.clone(), std::path::absolute(file).map(|p| p.display().to_string()).unwrap_or_default()];
    if let Some(rest) = shown.get(1..).filter(|r| r.starts_with(':')) {
        all.extend([shown[..1].to_uppercase() + rest, shown[..1].to_lowercase() + rest]);
    }
    all.retain(|s| !s.is_empty());
    all.dedup();
    all
}

/// The password kopia uses for a connection: the one in the environment, as in a container, or the one it has saved.
pub fn saved_password(file: &Path) -> Option<String> {
    if let Some(given) = std::env::var("KOPIA_PASSWORD").ok().filter(|p| !p.is_empty()) {
        return Some(given);
    }
    let beside = fs::read_to_string(format!("{}.kopia-password", file.display())).ok();
    let beside = beside.and_then(|t| String::from_utf8(BASE64_STANDARD.decode(t.trim()).ok()?).ok()).filter(|p| !p.is_empty());
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
    let name = file.file_name()?.to_string_lossy().into_owned();
    let in_keychain = || {
        let code = |path: &str| Sha256::digest(path.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect::<String>();
        keychain::of_another_program(spellings(file).iter().map(|path| format!("{name}-{}", code(path))).collect(), user)
    };
    // In kopia's own order: the other place can still have a password from before it was changed
    if cfg!(any(windows, target_os = "macos")) { in_keychain().or(beside) } else { beside.or_else(in_keychain) }
}

/// A connection file's content.
pub fn connection(file: &Path) -> Result<Value, String> {
    let read = fs::read(file).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok());
    read.filter(|c| c.get("storage").is_some()).ok_or_else(|| UNREADABLE.into())
}

impl Temporary {
    /// Starts one and waits until it has opened the repository.
    pub fn start(repo: &Repo, wish: &Wish) -> Result<Temporary, Failed> {
        let said = |e: &dyn std::fmt::Display| Failed::Said(e.to_string());
        let original = coexist::connection_file(repo);
        let password = wish.password.map(str::to_owned).or_else(|| saved_password(&original)).ok_or(Failed::NeedsPassword)?;
        let folder = Folder::new(wish.name).map_err(|e| said(&e))?;
        let mut copy = connection(&original).map_err(Failed::Said)?;
        copy["hostname"] = json!(wish.name);
        if wish.only_reads {
            copy["readonly"] = json!(true);
        }
        if !wish.shares_cache {
            copy["caching"]["cacheDirectory"] = json!(folder.0.join("cache"));
        } else if let Some(cache) = copy["caching"]["cacheDirectory"].as_str().filter(|c| !c.is_empty()) {
            // Written as seen from the real file's folder
            let cache = original.parent().unwrap_or(Path::new("")).join(cache);
            copy["caching"]["cacheDirectory"] = json!(std::path::absolute(&cache).unwrap_or(cache));
        }
        let file = folder.0.join("repository.config");
        fs::write(&file, copy.to_string()).map_err(|e| said(&e))?;

        let port = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map_err(|e| said(&e))?.port();
        let own = random::hex(24);
        let program = repo.start.first().ok_or_else(|| Failed::Said("kopia was not found".into()))?;
        let address = format!("--address=127.0.0.1:{port}");
        let shown = file.display().to_string();
        let args = ["--config-file", &shown, "server", "start", "--insecure", "--disable-csrf-token-checks", "--no-grpc", &address, "--shutdown-on-stdin"].map(str::to_owned);
        let mut command = run::command(program, &args);
        command.env("KOPIA_PASSWORD", password).env("KOPIA_SERVER_PASSWORD", &own).env("KOPIA_SERVER_CONTROL_PASSWORD", random::hex(24)).env("KOPIA_CHECK_FOR_UPDATES", "false");
        let words = folder.0.join("said.txt");
        let errors = fs::File::create(&words).map_or_else(|_| Stdio::null(), Stdio::from);
        let server = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(errors).spawn().map_err(|e| said(&e))?;
        let client = Client::busy(&format!("http://127.0.0.1:{port}"), "kopia", &own, wish.at_once);
        // From here on it is ended whatever happens
        let me = Temporary { server: Mutex::new(server), client, _folder: folder };
        let begun = Instant::now();
        while !me.client.get("/api/v1/repo/status").is_ok_and(|s| s["connected"] == true) {
            if me.is_over() {
                if wish.password.is_some() {
                    return Err(Failed::Said("kopia couldn't open the repository with that password.".into()));
                }
                let why = web::last_words(&fs::read_to_string(&words).unwrap_or_default());
                return Err(match () {
                    () if why.contains("password") => Failed::NeedsPassword,
                    () if why.is_empty() => Failed::Said("kopia ended without saying why.".into()),
                    () => Failed::Said(why),
                });
            }
            if begun.elapsed() > PATIENCE {
                return Err(Failed::Said("kopia took too long to open the repository.".into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(me)
    }

    fn process(&self) -> MutexGuard<'_, Child> {
        self.server.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_over(&self) -> bool {
        !matches!(self.process().try_wait(), Ok(None))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // It ends by itself once nothing can be written to it any more
        drop(self.process().stdin.take());
        let asked = Instant::now();
        while !self.is_over() {
            if asked.elapsed() > FAREWELL {
                let mut server = self.process();
                let _ = server.kill();
                let _ = server.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
