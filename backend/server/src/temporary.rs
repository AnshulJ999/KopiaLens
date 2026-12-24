//! A kopia server for a moment, for what kopia's commands can't do, or only slowly. It runs on a copy of a repository's
//! connection file with another computer's name, so that it plans no backups and never owns the maintenance. The copy
//! can't find the password kopia has saved, which goes by the file's path, so it is looked up for the real file and
//! handed over in the environment. It is never stored, logged, or shown.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use base64::prelude::{BASE64_STANDARD, Engine as _};
use kopialens_state::{keychain, random};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::repos::Repo;
use crate::web::Client;
use crate::{coexist, run};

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

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Temporary {
    server: Child,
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

fn saved_password(file: &Path) -> Option<String> {
    let beside = fs::read_to_string(format!("{}.kopia-password", file.display())).ok();
    let beside = beside.and_then(|t| String::from_utf8(BASE64_STANDARD.decode(t.trim()).ok()?).ok()).filter(|p| !p.is_empty());
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
    let name = file.file_name()?.to_string_lossy().into_owned();
    beside.or_else(|| {
        spellings(file).iter().find_map(|path| {
            let code: String = Sha256::digest(path.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
            keychain::of_another_program(&format!("{name}-{code}"), &user)
        })
    })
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
        let folder = Folder(std::env::temp_dir().join(format!("{}-{}", wish.name, random::hex(6))));
        fs::create_dir_all(&folder.0).map_err(|e| said(&e))?;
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
        let server = command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| said(&e))?;
        let client = Client::busy(&format!("http://127.0.0.1:{port}"), "kopia", &own, wish.at_once);
        // From here on it is ended whatever happens
        let mut me = Temporary { server, client, _folder: folder };
        let begun = Instant::now();
        while !me.client.get("/api/v1/repo/status").is_ok_and(|s| s["connected"] == true) {
            if me.is_over() {
                return Err(if wish.password.is_some() { Failed::Said("kopia couldn't open the repository with that password.".into()) } else { Failed::NeedsPassword });
            }
            if begun.elapsed() > PATIENCE {
                return Err(Failed::Said("kopia took too long to open the repository.".into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(me)
    }

    pub fn is_over(&mut self) -> bool {
        !matches!(self.server.try_wait(), Ok(None))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // It ends by itself once nothing can be written to it any more
        drop(self.server.stdin.take());
        let asked = Instant::now();
        while !self.is_over() {
            if asked.elapsed() > FAREWELL {
                let _ = self.server.kill();
                let _ = self.server.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
