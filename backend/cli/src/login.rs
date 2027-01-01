//! The address and the token `klens login` keeps. The token stands where the system keeps secrets, and on Linux in a
//! file only its owner can read.

use std::env::var;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::client::Failed;

#[cfg(any(windows, target_os = "macos"))]
const SERVICE: &str = "KopiaLens CLI";

fn set(name: &str) -> Option<PathBuf> {
    var(name).ok().filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn file() -> PathBuf {
    let home = || set("USERPROFILE").filter(|_| cfg!(windows)).or_else(|| set("HOME")).unwrap_or_default();
    let folder =
        if cfg!(windows) { set("APPDATA").unwrap_or_else(home).join("KopiaLens") } else { set("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")).join("kopialens") };
    folder.join("cli.json")
}

pub fn kept() -> Value {
    fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn keep(value: &Value) -> Result<(), Failed> {
    let (path, text) = (file(), serde_json::to_string_pretty(value).unwrap_or_default());
    let draft = path.with_extension("json.tmp");
    let write = || -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap_or(&path))?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&draft)?.write_all(text.as_bytes())?;
        kopialens_files::replace(&draft, &path)
    };
    write().map_err(|e| Failed::new(format!("{} couldn't be written: {e}", path.display()), 1))
}

pub fn remember_address(url: &str) -> Result<(), Failed> {
    let mut all = kept();
    all["url"] = json!(url);
    keep(&all)
}

#[cfg(windows)]
mod place {
    use std::collections::HashMap;
    use std::sync::Arc;

    use keyring_core::{CredentialStore, Entry, Error};
    use windows_native_keyring_store::Store;

    use super::{Failed, SERVICE};

    const NAME: &str = "Windows Credential Manager";
    const USER: &str = "token";

    fn entry(url: &str) -> Result<Entry, Error> {
        let store: Arc<CredentialStore> = Store::new()?;
        Entry::new_in_store_with_modifiers(&store, SERVICE, USER, &HashMap::from([("target", format!("{SERVICE}:{url}").as_str())]))
    }

    pub fn token(url: &str) -> Option<String> {
        String::from_utf8(entry(url).ok()?.get_secret().ok()?).ok()
    }

    pub fn store(url: &str, token: Option<&str>) -> Result<String, Failed> {
        let done = entry(url).and_then(|e| match token {
            Some(token) => e.set_secret(token.as_bytes()).and_then(|()| e.update_attributes(&HashMap::from([("username", USER)]))),
            None => match e.delete_credential() {
                Err(Error::NoEntry) => Ok(()),
                other => other,
            },
        });
        done.map(|()| NAME.to_owned()).map_err(|e| Failed::new(format!("{NAME} refused: {e}"), 1))
    }
}

/// The system's own tool: entries it made would ask for a password when another program reads them.
#[cfg(target_os = "macos")]
mod place {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::{Failed, SERVICE};

    pub fn token(url: &str) -> Option<String> {
        let out = Command::new("security").args(["find-generic-password", "-s", SERVICE, "-a", url, "-w"]).output().ok()?;
        let token = String::from_utf8(out.stdout).ok()?.trim().to_owned();
        (out.status.success() && !token.is_empty()).then_some(token)
    }

    /// Through its input, so that no other program can see the token among the arguments.
    pub fn store(url: &str, token: Option<&str>) -> Result<String, Failed> {
        let command = match token {
            Some(token) => format!("add-generic-password -U -s \"{SERVICE}\" -a \"{url}\" -w \"{token}\"\n"),
            None => format!("delete-generic-password -s \"{SERVICE}\" -a \"{url}\"\n"),
        };
        let run = || {
            let mut child = Command::new("security").arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
            if let Some(mut input) = child.stdin.take() {
                input.write_all(command.as_bytes())?;
            }
            child.wait()
        };
        run().map_err(|e| Failed::new(format!("The macOS Keychain can't be reached: {e}"), 1))?;
        // The tool ends well even where the keychain is locked
        if token.is_some() && self::token(url).as_deref() != token {
            return Err(Failed::new("The macOS Keychain didn't save the token. Unlock it and try again.", 1));
        }
        Ok("the macOS Keychain".to_owned())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod place {
    use serde_json::json;

    use super::{Failed, file, keep, kept};

    pub fn token(url: &str) -> Option<String> {
        kept()["tokens"][url].as_str().map(str::to_owned)
    }

    pub fn store(url: &str, token: Option<&str>) -> Result<String, Failed> {
        let mut all = kept();
        if !all["tokens"].is_object() {
            all["tokens"] = json!({});
        }
        if let Some(tokens) = all["tokens"].as_object_mut() {
            match token {
                Some(token) => drop(tokens.insert(url.to_owned(), json!(token))),
                None => drop(tokens.shift_remove(url)),
            }
        }
        keep(&all)?;
        Ok(file().display().to_string())
    }
}

/// Keeps a token, or with `None` forgets it. Says where it stands.
pub use place::store;
pub use place::token;
