//! The key to everything KopiaLens encrypts of its own, and the encryption of its smaller files.
//!
//! One random data key protects all files. It is kept wrapped with a key made from the password, so a new password wraps
//! it anew and rewrites nothing else. A recovery key locks it a second time, in a file of its own; older recovery keys
//! have their copy here.
//! How much is encrypted is a setting; whether a file is, stands in the file.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hkdf::Hkdf;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::document::read_json;
use crate::files::save;
use crate::random;
use crate::settings::{Settings, truth};

type Key = [u8; 32];

const FILE_MARK: &[u8] = b"KLE1";
const LINE_MARK: &str = "kle:";
const NONCE: usize = 12;
const TAG: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Off,
    /// The index and what is made from it.
    Index,
    /// Also the small files, the histories, and the logs.
    Full,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Off, Level::Index, Level::Full];

    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Index => "index",
            Level::Full => "full",
        }
    }

    pub fn named(name: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.name() == name.trim().to_lowercase())
    }
}

/// How a file stands on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sealing {
    Encrypted,
    Plain,
    /// Written across a change of the level.
    Mixed,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, thiserror::Error)]
pub enum KeyError {
    #[error("the password or recovery key is wrong")]
    Wrong,
    #[error("the keystore is damaged")]
    Damaged,
    #[error("encryption isn't set up")]
    NotSetUp,
    #[error("the keystore couldn't be saved")]
    Unsaved,
}

struct Open {
    key: Key,
    /// Derived from it for the small files, so that they never share a key with the index.
    files: Aes256Gcm,
}

pub struct Vault {
    folder: PathBuf,
    settings: Arc<Settings>,
    open: RwLock<Option<Arc<Open>>>,
    /// The key comes from somebody else, and the index is always encrypted with it.
    is_given: AtomicBool,
    /// One change of the keystore at a time.
    changing: Mutex<()>,
    /// One writer of encrypted lines at a time.
    writing: Mutex<()>,
}

fn cipher(key: &Key) -> Aes256Gcm {
    Aes256Gcm::new(key.into())
}

fn sealed(with: &Aes256Gcm, content: &[u8]) -> Option<Vec<u8>> {
    let nonce = random::bytes::<NONCE>();
    let mut out = nonce.to_vec();
    out.extend(with.encrypt(Nonce::from_slice(&nonce), content).ok()?);
    Some(out)
}

fn opened(with: &Aes256Gcm, content: &[u8]) -> Option<Vec<u8>> {
    let (nonce, rest) = content.split_at_checked(NONCE)?;
    with.decrypt(Nonce::from_slice(nonce), rest).ok()
}

fn decoded(text: &str) -> Option<Key> {
    BASE64_STANDARD.decode(text.trim()).ok()?.try_into().ok()
}

/// What a password is stretched with. Kept beside the wrapped key, so that it can become harder later.
fn new_stretching() -> Value {
    json!({"name": "argon2id", "salt": BASE64_STANDARD.encode(random::bytes::<16>()), "time_cost": 3, "memory_cost": 65536, "parallelism": 4})
}

fn stretched(password: &str, how: &Value) -> Result<Key, KeyError> {
    let salt = how["salt"].as_str().ok_or(KeyError::NotSetUp)?;
    let salt = BASE64_STANDARD.decode(salt).map_err(|_| KeyError::Damaged)?;
    let number = |name: &str, usual: u32| how[name].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(usual);
    let costs = Params::new(number("memory_cost", 65536), number("time_cost", 3), number("parallelism", 4), Some(32)).map_err(|_| KeyError::Damaged)?;
    let mut out = [0; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, costs).hash_password_into(password.as_bytes(), &salt, &mut out).map_err(|_| KeyError::Damaged)?;
    Ok(out)
}

/// Opens a keystore of KopiaLens 1.x: a small encrypted DuckDB database that holds the data key as text.
fn from_database(file: &Path, wrapping: &Key) -> Result<Key, KeyError> {
    /// Where the main header's encryption part starts: after a checksum, a mark, a version, flags, and two texts.
    const HEADER: usize = 8 + 4 + 8 + 32 + 64;
    const BLOCKS: usize = 3 * 4096;
    const BLOCK: usize = 262_144;
    const BLOCK_START: usize = 32;
    let content = match fs::read(file) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(KeyError::NotSetUp),
        Err(_) => return Err(KeyError::Damaged),
    };
    let part = |from: usize, len: usize| content.get(HEADER + from..HEADER + from + len).ok_or(KeyError::Damaged);
    if content.get(8..12) != Some(b"DUCK") {
        return Err(KeyError::Damaged);
    }
    let (salt, known, nonce, tag) = (part(8, 16)?, part(24, 8)?, part(32, NONCE)?, part(44, TAG)?);
    let key: Key = Sha256::new().chain_update(salt).chain_update(wrapping).finalize().into();
    let with = cipher(&key);
    let refused = |_| KeyError::Wrong;
    if with.decrypt(Nonce::from_slice(nonce), [known, tag].concat().as_slice()).map_err(refused)? != b"DUCKKEY\0" {
        return Err(KeyError::Wrong);
    }
    for block in content.get(BLOCKS..).unwrap_or_default().as_chunks::<BLOCK>().0 {
        let (start, body) = block.split_at(BLOCK_START);
        let sealed = [body, &start[NONCE..NONCE + TAG]].concat();
        let Ok(plain) = with.decrypt(Nonce::from_slice(&start[..NONCE]), sealed.as_slice()) else { continue };
        // 32 bytes as text: 43 letters and one sign that fills up
        let found = plain.windows(44).find(|w| w[43] == b'=' && w[..43].iter().all(|b| b.is_ascii_alphanumeric() || b"+/".contains(b)));
        if let Some(key) = found.and_then(|w| decoded(std::str::from_utf8(w).ok()?)) {
            return Ok(key);
        }
    }
    Err(KeyError::Damaged)
}

impl Vault {
    /// `folder`: where the configuration files are.
    pub fn new(folder: &Path, settings: Arc<Settings>) -> Self {
        Vault { folder: folder.to_owned(), settings, open: RwLock::default(), is_given: AtomicBool::new(false), changing: Mutex::default(), writing: Mutex::default() }
    }

    fn store(&self) -> PathBuf {
        self.folder.join("keystore-2.json")
    }

    fn stored(&self) -> Option<Value> {
        fs::read(self.store()).ok().and_then(|t| read_json(&t)).filter(|v| v["password"].is_object())
    }

    fn old_description(&self) -> Value {
        fs::read(self.folder.join("keystore.json")).ok().and_then(|t| read_json(&t)).unwrap_or(Value::Null)
    }

    fn old(&self, kind: &str) -> PathBuf {
        self.folder.join(format!("keystore-{kind}.kdb"))
    }

    /// Whether a password was set up.
    pub fn is_set_up(&self) -> bool {
        self.is_given.load(Ordering::Acquire) || self.store().is_file() || self.old("password").is_file()
    }

    /// Whether a recovery key from before still opens this.
    pub fn has_old_recovery(&self) -> bool {
        self.stored().is_some_and(|s| s["recovery"].is_string()) || truth(&self.old_description()["has_recovery"]) && self.old("recovery").is_file()
    }

    /// What the settings ask for. Only what somebody chose counts, never a default: an install from before the
    /// levels has a plain yes or no.
    pub fn level(&self) -> Level {
        if self.is_given.load(Ordering::Acquire) {
            return Level::Index;
        }
        let chosen = self.settings.chosen("encryption_level").and_then(|v| Level::named(v.as_str()?));
        chosen.unwrap_or_else(|| if self.settings.chosen("encryption").is_some_and(|v| truth(&v)) { Level::Index } else { Level::Off })
    }

    /// Whether a new index is to be encrypted.
    pub fn covers_index(&self) -> bool {
        self.level() != Level::Off && self.is_set_up()
    }

    pub fn covers_files(&self) -> bool {
        self.level() == Level::Full && self.is_set_up()
    }

    fn current(&self) -> Option<Arc<Open>> {
        self.open.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn is_open(&self) -> bool {
        self.current().is_some()
    }

    pub fn key(&self) -> Option<Key> {
        self.current().map(|o| o.key)
    }

    fn hold(&self, key: Key) {
        let mut files = [0; 32];
        // The length asked for is always one the function can give
        let _ = Hkdf::<Sha256>::new(None, &key).expand(b"kopialens:files:v1", &mut files);
        *self.open.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(Open { key, files: cipher(&files) }));
    }

    /// From now on there is no password here: the key comes by [`Vault::give`], and until then this counts as locked.
    pub fn wait_for_key(&self) {
        self.is_given.store(true, Ordering::Release);
    }

    pub fn give(&self, key: Key) {
        self.hold(key);
    }

    /// Another key made from this one, which doesn't lead back to it.
    pub fn derived(&self, purpose: &str) -> Option<Key> {
        let mut out = [0; 32];
        Hkdf::<Sha256>::new(None, &self.key()?).expand(purpose.as_bytes(), &mut out).ok()?;
        Some(out)
    }

    /// Tells one data key from another, and doesn't lead back to it.
    pub fn mark(&self) -> Option<String> {
        self.derived("kopialens:recovery-mark:v1").map(|m| m.iter().take(8).map(|b| format!("{b:02x}")).collect())
    }

    /// Whether this is the password, without opening anything.
    pub fn fits(&self, password: &str) -> bool {
        self.by_password(password).is_ok()
    }

    /// Takes a data key that was kept elsewhere, unless the vault is open already. Whether it is one.
    pub fn adopt(&self, key: &str) -> bool {
        let Some(key) = decoded(key) else { return false };
        if !self.is_open() {
            self.hold(key);
        }
        true
    }

    /// The data key as text, for the system's keychain only.
    pub fn as_text(&self) -> Option<String> {
        self.key().map(|k| BASE64_STANDARD.encode(k))
    }

    /// The name of this copy's entry in the keychain. Two copies on one computer have different keys.
    pub fn entry(&self) -> String {
        let of: String = Sha256::digest(self.folder.display().to_string().as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect();
        format!("data-key:{of}")
    }

    fn description(&self) -> PathBuf {
        if self.store().is_file() { self.store() } else { self.folder.join("keystore.json") }
    }

    /// Whether the key was put into the keychain, as far as that was ever said.
    pub fn is_remembered(&self) -> Option<bool> {
        read_json(&fs::read(self.description()).ok()?)?["remembered"].as_bool()
    }

    pub fn note_remembered(&self, on: bool) {
        let _turn = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.description();
        let Some(mut about) = fs::read(&path).ok().and_then(|t| read_json(&t)).filter(|v| v.is_object() && v["remembered"].as_bool() != Some(on)) else { return };
        about["remembered"] = json!(on);
        if let Err(e) = serde_json::to_vec_pretty(&about).map_err(std::io::Error::from).and_then(|t| save(&path, &t)) {
            tracing::warn!("{} couldn't be saved: {e}", path.display());
        }
    }

    /// The files of the keystore, of this version and of the one before.
    pub fn files(&self) -> Vec<PathBuf> {
        let all = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut out: Vec<PathBuf> = all.filter(|e| e.file_name().to_string_lossy().starts_with("keystore")).map(|e| e.path()).collect();
        out.sort_unstable();
        out
    }

    pub fn close(&self) {
        *self.open.write().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn by_password(&self, password: &str) -> Result<Key, KeyError> {
        if let Some(store) = self.stored() {
            let wrapping = stretched(password, &store["password"])?;
            return unwrapped(&store["password"]["key"], &wrapping);
        }
        if !self.old("password").is_file() {
            return Err(KeyError::NotSetUp);
        }
        let about = self.old_description();
        let found = from_database(&self.old("password"), &stretched(password, &about["kdf"])?);
        if found != Err(KeyError::Wrong) || !about["kdf_prev"].is_object() {
            return found;
        }
        // A change of the password was cut off half-way: the password from before still opens it
        let before = stretched(password, &about["kdf_prev"])?;
        [self.old("password"), self.folder.join("keystore-password.kdb.prev")].iter().find_map(|f| from_database(f, &before).ok()).ok_or(KeyError::Wrong)
    }

    fn by_recovery(&self, recovery: &str) -> Result<Key, KeyError> {
        let wrapping = decoded(recovery).ok_or(KeyError::Wrong)?;
        match self.stored() {
            Some(store) if store["recovery"].is_string() => unwrapped(&store["recovery"], &wrapping),
            // The data key never changes, so a recovery key from 1.x goes on opening its own file
            _ => from_database(&self.old("recovery"), &wrapping),
        }
    }

    pub fn unlock(&self, password: &str) -> Result<(), KeyError> {
        self.hold(self.by_password(password)?);
        Ok(())
    }

    pub fn unlock_with_recovery(&self, recovery: &str) -> Result<(), KeyError> {
        if !self.is_set_up() {
            return Err(KeyError::NotSetUp);
        }
        self.hold(self.by_recovery(recovery)?);
        Ok(())
    }

    /// Makes a new data key. Refused while there is one: another key would shut out everything encrypted so far.
    pub fn set_up(&self, password: &str) -> Result<(), KeyError> {
        let _turn = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_set_up() {
            return Err(KeyError::Damaged);
        }
        let key = random::bytes::<32>();
        self.write(&key, password, None)?;
        self.hold(key);
        Ok(())
    }

    /// Writes the whole keystore in one step, so that a crash leaves the one before it. An older recovery key that
    /// isn't given goes on working. What it replaces is taken away once the new keystore was read back, or an
    /// old password would go on opening a file of 1.x.
    fn write(&self, key: &Key, password: &str, recovery: Option<&Key>) -> Result<(), KeyError> {
        let mut by_password = new_stretching();
        by_password["key"] = wrapped(key, &stretched(password, &by_password)?);
        let kept = self.stored().map(|s| s["recovery"].clone()).unwrap_or(Value::Null);
        let by_recovery = recovery.map_or(kept, |r| wrapped(key, r));
        let mut store = json!({"version": 2, "password": by_password, "recovery": by_recovery});
        if let Some(on) = self.is_remembered() {
            store["remembered"] = json!(on);
        }
        let text = serde_json::to_vec_pretty(&store).map_err(|_| KeyError::Unsaved)?;
        save(&self.store(), &text).map_err(|e| {
            tracing::error!("the keystore couldn't be saved: {e}");
            KeyError::Unsaved
        })?;
        if self.by_password(password)? != *key {
            return Err(KeyError::Unsaved);
        }
        let mut replaced = vec![self.old("password"), self.folder.join("keystore-password.kdb.prev")];
        replaced.extend(by_recovery.is_string().then(|| self.old("recovery")));
        for file in replaced.iter().filter(|f| f.is_file()) {
            if let Err(e) = fs::remove_file(file) {
                tracing::warn!("{} is no longer needed but couldn't be removed: {e}", file.display());
            }
        }
        Ok(())
    }

    pub fn change_password(&self, old: &str, new: &str) -> Result<(), KeyError> {
        let _turn = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let key = self.by_password(old)?;
        self.write(&key, new, None)
    }

    /// Sets a new password with an older recovery key, which goes on working.
    pub fn reset_password(&self, recovery: &str, new: &str) -> Result<(), KeyError> {
        let _turn = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.is_set_up() {
            return Err(KeyError::NotSetUp);
        }
        let key = self.by_recovery(recovery)?;
        let wrapping = decoded(recovery).ok_or(KeyError::Wrong)?;
        self.write(&key, new, Some(&wrapping))
    }

    /// Sets a new password with the data key itself, which a recovery key has opened.
    pub fn reset_with(&self, key: &Key, new: &str) -> Result<(), KeyError> {
        let _turn = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.is_set_up() {
            return Err(KeyError::NotSetUp);
        }
        self.write(key, new, None)?;
        self.hold(*key);
        Ok(())
    }

    /// Ends an older recovery key, here and in the copies of the configuration.
    pub fn drop_old_recovery(&self) {
        let _turn = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let copies = fs::read_dir(self.folder.join("config-backups")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
        for folder in std::iter::once(self.folder.clone()).chain(copies) {
            for (name, field, none) in [("keystore-2.json", "recovery", Value::Null), ("keystore.json", "has_recovery", json!(false))] {
                let path = folder.join(name);
                let Some(mut about) = fs::read(&path).ok().and_then(|t| read_json(&t)).filter(|v| !v[field].is_null() && v[field] != none) else { continue };
                about[field] = none;
                if let Err(e) = serde_json::to_vec_pretty(&about).map_err(std::io::Error::from).and_then(|t| save(&path, &t)) {
                    tracing::warn!("{} still knows the older recovery key: {e}", path.display());
                }
            }
            let _ = fs::remove_file(folder.join("keystore-recovery.kdb"));
        }
    }

    // ---- the small files

    /// How a file stands, from its beginning and its end. `None`: it is empty or not there.
    pub fn sealing(path: &Path) -> Option<Sealing> {
        const END: u64 = 4096;
        let mut file = fs::File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        let mut start = vec![];
        (&mut file).take(END).read_to_end(&mut start).ok()?;
        if start.starts_with(FILE_MARK) {
            return Some(Sealing::Encrypted);
        }
        let mut end = vec![];
        file.seek(SeekFrom::Start(size.saturating_sub(END))).ok()?;
        file.read_to_end(&mut end).ok()?;
        let line = |text: &[u8], is_last: bool| -> Option<bool> {
            let text = String::from_utf8_lossy(text);
            let mut lines = text.lines().map(str::trim);
            let line = if is_last { lines.next_back() } else { lines.next() };
            line.filter(|l| !l.is_empty()).map(|l| l.starts_with(LINE_MARK))
        };
        match (line(&start, false), line(&end, true)) {
            (None, None) => None,
            (a, b) if a.unwrap_or(b == Some(true)) != b.unwrap_or(a == Some(true)) => Some(Sealing::Mixed),
            (a, b) => Some(if a.or(b) == Some(true) { Sealing::Encrypted } else { Sealing::Plain }),
        }
    }

    /// Writes a file once more, encrypted or not, whatever the level says. What was written is read back and compared
    /// before it takes the file's place. How many lines couldn't be read and were left out.
    pub fn rewrite(&self, path: &Path, is_whole: bool, encrypted: bool) -> std::io::Result<usize> {
        let wrong = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_owned());
        let open = self.current().ok_or_else(|| wrong("KopiaLens is locked"))?;
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let content = fs::read(path)?;
        if is_whole {
            let plain = match content.strip_prefix(FILE_MARK) {
                Some(s) => opened(&open.files, s).ok_or_else(|| wrong("the key doesn't fit"))?,
                None => content,
            };
            read_json(&plain).ok_or_else(|| wrong("it isn't readable as JSON"))?;
            let written = if encrypted { sealed(&open.files, &plain).map(|s| [FILE_MARK, &s].concat()).ok_or_else(|| wrong("it couldn't be encrypted"))? } else { plain.clone() };
            let back = written.strip_prefix(FILE_MARK).map_or_else(|| Some(written.clone()), |s| opened(&open.files, s));
            return if back.as_deref() == Some(&plain) { save(path, &written).map(|()| 0) } else { Err(wrong("the copy came out different")) };
        }
        let text = String::from_utf8_lossy(&content);
        let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let lines: Vec<String> = all.iter().filter_map(|l| self.line(l)).collect();
        if lines.is_empty() && !all.is_empty() {
            // Another key, or damage: an empty copy would pass for the whole file
            return Err(wrong("none of its lines can be read"));
        }
        let as_written =
            |line: &String| if encrypted { sealed(&open.files, line.as_bytes()).map(|s| format!("{LINE_MARK}{}", BASE64_STANDARD.encode(s))) } else { Some(line.clone()) };
        let written = lines.iter().map(as_written).collect::<Option<Vec<_>>>().ok_or_else(|| wrong("it couldn't be encrypted"))?;
        if written.iter().zip(&lines).any(|(w, l)| self.line(w).as_ref() != Some(l)) {
            return Err(wrong("the copy came out different"));
        }
        save(path, written.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>().as_bytes())?;
        Ok(all.len() - lines.len())
    }

    /// Leaves only the lines nobody needs a key for. The content as it was.
    pub fn keep_readable(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let content = fs::read(path)?;
        let text = String::from_utf8_lossy(&content);
        save(path, text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with(LINE_MARK)).flat_map(|l| [l, "\n"]).collect::<String>().as_bytes())?;
        Ok(content)
    }

    /// Whether nothing may be written now: it should be encrypted, and the key isn't there.
    pub fn is_shut(&self) -> bool {
        self.covers_files() && !self.is_open()
    }

    /// A file's content, decrypted if it is encrypted. `None` when it isn't there or can't be read.
    pub fn read(&self, path: &Path) -> Option<Vec<u8>> {
        let content = fs::read(path).ok()?;
        match content.strip_prefix(FILE_MARK) {
            Some(sealed) => opened(&self.current()?.files, sealed),
            None => Some(content),
        }
    }

    /// Saves a file, encrypted if the level asks for it. Whether it was saved.
    pub fn write_file(&self, path: &Path, content: &[u8]) -> bool {
        let name = path.file_name().unwrap_or_default().display();
        let content = match (self.covers_files(), self.current()) {
            (false, _) => Some(content.to_vec()),
            (true, None) => {
                tracing::warn!("{name} isn't saved: it would have to be encrypted, and KopiaLens is locked");
                return false;
            }
            (true, Some(open)) => sealed(&open.files, content).map(|s| [FILE_MARK, &s].concat()),
        };
        content.is_some_and(|c| save(path, &c).inspect_err(|e| tracing::warn!("{name} couldn't be saved: {e}")).is_ok())
    }

    /// The same for what is as private as the index: encrypted as soon as that is.
    pub fn write_with_index(&self, path: &Path, content: &[u8]) -> bool {
        let content = match (self.covers_index(), self.current()) {
            (false, _) => Some(content.to_vec()),
            (true, None) => None,
            (true, Some(open)) => sealed(&open.files, content).map(|s| [FILE_MARK, &s].concat()),
        };
        content.is_some_and(|c| save(path, &c).inspect_err(|e| tracing::warn!("{} couldn't be saved: {e}", path.display())).is_ok())
    }

    pub fn read_json(&self, path: &Path) -> Option<Value> {
        read_json(&self.read(path)?)
    }

    pub fn write_json(&self, path: &Path, value: &Value) -> bool {
        serde_json::to_vec_pretty(value).is_ok_and(|text| self.write_file(path, &text))
    }

    pub(crate) fn line(&self, line: &str) -> Option<String> {
        match line.strip_prefix(LINE_MARK) {
            Some(sealed) => String::from_utf8(opened(&self.current()?.files, &BASE64_STANDARD.decode(sealed).ok()?)?).ok(),
            None => Some(line.to_owned()),
        }
    }

    /// Adds a line to a history. Whether it was written.
    pub fn append(&self, path: &Path, line: &str) -> bool {
        self.add(path, line).inspect_err(|e| tracing::warn!("{} couldn't be written: {e}", path.display())).unwrap_or(false)
    }

    /// The same for the log itself, which can't report that it failed.
    pub(crate) fn append_quietly(&self, path: &Path, line: &str) {
        let _ = self.add(path, line);
    }

    /// A line as it is written. `None`: it may not be written now.
    fn as_written(&self, line: &str) -> Option<String> {
        match (self.covers_files(), self.current()) {
            (false, _) => Some(line.to_owned()),
            (true, None) => None,
            (true, Some(open)) => sealed(&open.files, line.as_bytes()).map(|s| format!("{LINE_MARK}{}", BASE64_STANDARD.encode(s))),
        }
    }

    /// A new text file that is written line by line.
    pub fn lines(self: &Arc<Self>, path: &Path) -> std::io::Result<Lines> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        Ok(Lines { vault: self.clone(), file: fs::File::create(path)? })
    }

    /// Encrypts the lines another program wrote in the clear, where the level asks for it.
    pub fn seal_lines(&self, path: &Path) {
        let Ok(content) = fs::read(path) else { return };
        let content = String::from_utf8_lossy(&content);
        if !self.covers_files() || !self.is_open() || content.lines().all(|l| l.trim().is_empty() || l.starts_with(LINE_MARK)) {
            return;
        }
        let lines: Vec<String> = content.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| self.line(l)).collect();
        if !self.write_lines(path, &lines) {
            tracing::warn!("{} couldn't be encrypted", path.display());
        }
    }

    /// One line of a history as it was. `None`: it can't be read.
    pub fn opened_line(&self, line: &str) -> Option<String> {
        self.line(line)
    }

    /// Every line of a history.
    pub fn all_lines(&self, path: &Path) -> Vec<String> {
        let content = fs::read(path).unwrap_or_default();
        String::from_utf8_lossy(&content).lines().filter(|l| !l.trim().is_empty()).filter_map(|l| self.line(l)).collect()
    }

    /// Lets a history go on with its newest lines only. They stay as they are, encrypted or not.
    pub fn keep_newest(&self, path: &Path, count: usize) {
        let shorten = || -> std::io::Result<()> {
            let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
            let content = fs::read(path)?;
            let lines: Vec<&[u8]> = content.split_inclusive(|b| *b == b'\n').collect();
            if lines.len() > count { save(path, &lines[lines.len() - count..].concat()) } else { Ok(()) }
        };
        // Said only now: the log is written through this vault too, and would wait for the same turn
        match shorten() {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::warn!("{} couldn't be shortened: {e}", path.display()),
            _ => {}
        }
    }

    /// Replaces a history by some of its lines.
    pub fn write_lines(&self, path: &Path, lines: &[String]) -> bool {
        let Some(written) = lines.iter().map(|l| self.as_written(l)).collect::<Option<Vec<_>>>() else { return false };
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        save(path, written.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>().as_bytes()).is_ok()
    }

    fn add(&self, path: &Path, line: &str) -> std::io::Result<bool> {
        let Some(line) = self.as_written(line) else { return Ok(false) };
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        OpenOptions::new().append(true).create(true).open(path)?.write_all(format!("{line}\n").as_bytes())?;
        Ok(true)
    }

    /// The last lines of a history. A line that was cut off by a crash, or that the key doesn't fit, is left out.
    pub fn last_lines(&self, path: &Path, count: usize) -> Vec<String> {
        let wanted = 65536.max(count as u64 * 512);
        let read = || -> std::io::Result<Vec<u8>> {
            let mut file = fs::File::open(path)?;
            let size = file.metadata()?.len();
            let from = size.saturating_sub(wanted);
            file.seek(SeekFrom::Start(from))?;
            let mut content = vec![];
            file.read_to_end(&mut content)?;
            if from > 0 {
                // The first line was probably met in its middle
                let end = content.iter().position(|b| *b == b'\n').map_or(content.len(), |i| i + 1);
                content.drain(..end);
            }
            Ok(content)
        };
        let content = read().unwrap_or_default();
        let lines: Vec<String> = String::from_utf8_lossy(&content).lines().filter(|l| !l.trim().is_empty()).filter_map(|l| self.line(l)).collect();
        lines[lines.len().saturating_sub(count)..].to_vec()
    }
}

/// A text file that grows line by line, each one encrypted if the level asks for it. A line that can't be written is
/// lost, as what it tells about matters more than itself.
pub struct Lines {
    vault: Arc<Vault>,
    file: fs::File,
}

impl Lines {
    pub fn line(&mut self, line: &str) {
        if let Some(line) = self.vault.as_written(line) {
            let _ = self.file.write_all(format!("{line}\n").as_bytes());
        }
    }
}

fn wrapped(key: &Key, wrapping: &Key) -> Value {
    sealed(&cipher(wrapping), key).map_or(Value::Null, |s| BASE64_STANDARD.encode(s).into())
}

fn unwrapped(sealed: &Value, wrapping: &Key) -> Result<Key, KeyError> {
    let sealed = sealed.as_str().and_then(|t| BASE64_STANDARD.decode(t).ok()).filter(|s| s.len() > NONCE + TAG).ok_or(KeyError::Damaged)?;
    opened(&cipher(wrapping), &sealed).and_then(|k| k.try_into().ok()).ok_or(KeyError::Wrong)
}
