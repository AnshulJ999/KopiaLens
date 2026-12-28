//! The key that the lists on a helper's computer are locked with. Nobody has to do anything for it.
//!
//! Where the KopiaLens of that computer encrypts its own data, the key is made from that one's, and is there whenever that
//! one is unlocked: the server hands it over on stdin, and takes it back when it is locked. Everywhere else the helper makes up
//! a key of its own. It stands in the system's keychain, or where there is none, in a file that only this account can read.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kopialens_index::table::Key;
use kopialens_state::accounts::digest;
use kopialens_state::document::read_json;
use kopialens_state::keychain::{Keychain, State};
use kopialens_state::random;
use kopialens_state::vault::Vault;
use serde_json::{Value, json};

use crate::link::bytes_of;
use crate::own::Own;
use crate::{App, drives, helper};

/// Says where the key is and tells it from another one. Where there is no keychain, it holds the key.
const FILE: &str = "key.json";
const PURPOSE: &str = "kopialens:helper:v1";
/// How long a keychain that held the key may be silent, as after a start, before another key is made.
const PATIENCE: Duration = Duration::from_secs(600);

/// What the KopiaLens of this computer says of the key.
#[derive(Clone, PartialEq)]
pub enum Word {
    Key([u8; 32]),
    /// It encrypts its data, and nobody has unlocked it.
    Locked,
    /// It doesn't encrypt, so the helper takes a key of its own.
    Own,
}

fn digits(key: &[u8; 32]) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

impl Word {
    pub fn of(vault: &Vault) -> Word {
        if vault.covers_index() { vault.derived(PURPOSE).map_or(Word::Locked, Word::Key) } else { Word::Own }
    }

    pub fn line(&self) -> String {
        match self {
            Word::Key(key) => json!({"key": digits(key)}),
            Word::Locked => json!({"locked": true}),
            Word::Own => json!({"own": true}),
        }
        .to_string()
    }

    fn read(line: &str) -> Option<Word> {
        let said: Value = serde_json::from_str(line).ok()?;
        match said["key"].as_str() {
            Some(key) => bytes_of(key).map(Word::Key),
            None => Some(if said["own"] == true { Word::Own } else { Word::Locked }),
        }
    }
}

/// The name of a helper's own key in the keychain.
fn account(folder: &Path) -> String {
    format!("helper-key:{}", &digest(&folder.display().to_string())[..12])
}

fn kept(folder: &Path) -> Value {
    std::fs::read(folder.join(FILE)).ok().and_then(|t| read_json(&t)).unwrap_or_default()
}

/// Takes the key out of the keychain when a computer isn't a helper any more.
pub fn forget(folder: &Path) {
    if kept(folder)["of"] == "keychain" {
        Keychain::default().remove(account(folder));
    }
}

pub struct Keys {
    folder: PathBuf,
    said: Arc<Mutex<Option<Word>>>,
    /// The KopiaLens of this computer, where the helper runs without it and has to look for itself.
    ours: Option<Own>,
    keychain: Keychain,
    begun: Instant,
}

impl Keys {
    /// `is_with_server`: the server beside it says what the key is. The helper ends with it.
    pub fn new(folder: &Path, is_with_server: bool) -> Keys {
        let said: Arc<Mutex<Option<Word>>> = Arc::default();
        if is_with_server {
            let said = said.clone();
            std::thread::spawn(move || {
                for word in std::io::stdin().lock().lines().map_while(Result::ok).filter_map(|l| Word::read(&l)) {
                    *said.lock().unwrap_or_else(PoisonError::into_inner) = Some(word);
                }
                std::process::exit(0);
            });
        }
        let ours = folder.parent().filter(|_| !is_with_server).map(Own::new);
        Keys { folder: folder.to_owned(), said, ours, keychain: Keychain::default(), begun: Instant::now() }
    }

    fn word(&self) -> Word {
        let Some(ours) = &self.ours else { return self.said.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or(Word::Locked) };
        if ours.vault.covers_index()
            && !ours.vault.is_open()
            && let Some(key) = self.keychain.get(ours.vault.entry())
        {
            ours.vault.adopt(&key);
        }
        Word::of(&ours.vault)
    }

    /// Whether the KopiaLens of this computer has to be unlocked first, which only one that runs can be.
    pub fn is_waiting_for_ours(&self) -> bool {
        self.ours.as_ref().is_some_and(|o| o.vault.covers_index() && !o.vault.is_open())
    }

    /// The keys that the lists can be locked with until now, as far as they are known here.
    fn before(&self, app: &App, kept: &Value) -> Vec<Key> {
        let in_keychain = if kept["of"] == "keychain" { self.keychain.get(account(&self.folder)) } else { None };
        let kept = [kept["key"].as_str(), in_keychain.as_deref()].into_iter().flatten().filter_map(bytes_of);
        app.own.vault.key().into_iter().chain(kept).map(Key).collect()
    }

    /// The helper's own key and where it stands. `None`: the keychain hasn't answered yet.
    fn own(&self, app: &App) -> Option<([u8; 32], &'static str)> {
        let kept = kept(&self.folder);
        let is_in_keychain = kept["of"] == "keychain";
        if let Some(key) = app.own.vault.key().filter(|_| is_in_keychain) {
            return Some((key, "keychain"));
        }
        if let Some(key) = kept["key"].as_str().and_then(bytes_of) {
            return Some((key, "file"));
        }
        if let Some(key) = self.keychain.get(account(&self.folder)).as_deref().and_then(bytes_of) {
            return Some((key, "keychain"));
        }
        let state = self.keychain.state();
        if state != State::Ready && self.begun.elapsed() < PATIENCE && (is_in_keychain || state == State::Waiting) {
            return None;
        }
        let new = random::bytes::<32>();
        let is_kept = state == State::Ready && self.keychain.set(account(&self.folder), digits(&new));
        Some((new, if is_kept { "keychain" } else { "file" }))
    }

    /// Opens or closes the helper's vault as the key comes and goes. Whether it is open now.
    pub fn settle(&self, app: &App) -> bool {
        let vault = &app.own.vault;
        let found = match self.word() {
            Word::Key(key) => Some((key, "kopialens")),
            Word::Own => self.own(app),
            Word::Locked => None,
        };
        let Some((key, of)) = found else {
            if vault.is_open() {
                vault.close();
                app.drives.lists.close_all();
            }
            return false;
        };
        if vault.key() == Some(key) {
            return true;
        }
        let check = digest(&format!("helper key {}", digits(&key)))[..16].to_owned();
        let kept = kept(&self.folder);
        if kept["check"] != check.as_str() {
            // Where the key from before isn't known any more, the other side has these lists and gives them back
            let before = self.before(app, &kept);
            if !drives::unlike(app, false).iter().all(|id| drives::lock_anew(app, id, &before, &Key(key))) {
                return false;
            }
            let about = if of == "file" { json!({"of": of, "check": check, "key": digits(&key)}) } else { json!({"of": of, "check": check}) };
            if let Err(e) = helper::save(&self.folder.join(FILE), &about) {
                tracing::error!("the key for the lists couldn't be saved: {e}");
                return false;
            }
        }
        vault.give(key);
        if let Err(e) = drives::seal(app, &key, true) {
            tracing::error!("the lists of the drives couldn't be encrypted: {e}");
        }
        true
    }
}
