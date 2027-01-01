//! Who may sign in, and the sessions they hold. `users.json` keeps hashes, never passwords, and the secret that
//! signs session cookies. It stays readable at every encryption level, because signing in comes before unlocking.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::backups::Backups;
use crate::document::Document;
use crate::settings::Settings;
use crate::{Error, Result, now, random, refused, variable};

const ROUNDS: u32 = 200_000;
pub const SHORTEST_PASSWORD: usize = 8;
/// Days one can stay signed in for.
pub const SESSION_CHOICES: [i64; 7] = [1, 7, 14, 30, 90, 180, 365];
const DEFAULT_DAYS: i64 = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub username: String,
    pub password_hash: String,
    #[serde(default = "admin")]
    pub role: String,
    /// Goes up when every device is signed out.
    #[serde(default)]
    pub epoch: i64,
    /// The password is the encryption password too.
    #[serde(default)]
    pub unlocks_encryption: bool,
    #[serde(default)]
    pub created: f64,
}

fn admin() -> String {
    "admin".into()
}

pub fn hash_password(password: &str) -> String {
    let salt = random::bytes::<16>();
    format!("pbkdf2_sha256${ROUNDS}${}${}", hex(&salt), hex(&stretched(password, &salt, ROUNDS)))
}

fn stretched(password: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    pbkdf2::pbkdf2_hmac_array::<Sha256, 32>(password.as_bytes(), salt, rounds)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

pub fn password_fits(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.splitn(4, '$').collect();
    let ["pbkdf2_sha256", rounds, salt, digest] = parts[..] else { return false };
    let (Ok(rounds), Some(salt), Some(digest)) = (rounds.parse(), from_hex(salt), from_hex(digest)) else { return false };
    stretched(password, &salt, rounds).ct_eq(&digest[..]).into()
}

/// Why a name can't be used.
pub fn name_problem(name: &str) -> Option<&'static str> {
    let fits = (1..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (!fits).then_some("Use 1-32 letters, numbers, dots, dashes or underscores.")
}

pub struct Accounts {
    file: Document,
    settings: Arc<Settings>,
    /// Signs cookies until there is a file, and then becomes its secret.
    fresh_secret: String,
    waits: Mutex<HashMap<String, (u32, f64)>>,
}

impl Accounts {
    pub fn new(folder: &Path, kept: Arc<Backups>, settings: Arc<Settings>) -> Self {
        let valid = |v: &Value| v["users"].is_array();
        Accounts { file: Document::new(folder.join("users.json"), Some(kept), valid), settings, fresh_secret: random::hex(32), waits: Mutex::default() }
    }

    pub fn all(&self) -> Vec<Account> {
        let read = |v: &Value| serde_json::from_value(v.clone()).inspect_err(|e| tracing::error!("an account can't be read: {e}")).ok();
        self.file.read()["users"].as_array().map(|l| l.iter().filter_map(read).collect()).unwrap_or_default()
    }

    /// Whether there is any account. One that can't be read counts, so that damage never switches sign-in off.
    pub fn any(&self) -> bool {
        self.file.read()["users"].as_array().is_some_and(|l| !l.is_empty())
    }

    pub fn find(&self, name: &str) -> Option<Account> {
        let name = name.trim().to_lowercase();
        self.all().into_iter().find(|a| !name.is_empty() && a.username.to_lowercase() == name)
    }

    /// The account the screens act on: the first administrator.
    pub fn primary(&self) -> Option<Account> {
        self.all().into_iter().find(|a| a.role == "admin")
    }

    fn secret(&self) -> Vec<u8> {
        let kept = self.file.read()["secret"].as_str().and_then(from_hex).filter(|s| !s.is_empty());
        kept.or_else(|| from_hex(&self.fresh_secret)).unwrap_or_default()
    }

    fn change<T>(&self, change: impl FnOnce(&mut Vec<Value>) -> Result<T>) -> Result<T> {
        self.file.change(|all| {
            if all.get("version").is_none() {
                all["version"] = json!(1);
            }
            if all["secret"].as_str().is_none_or(str::is_empty) {
                all["secret"] = json!(self.fresh_secret);
            }
            if !all["users"].is_array() {
                all["users"] = json!([]);
            }
            match &mut all["users"] {
                Value::Array(list) => change(list),
                _ => unreachable!("it was made a list above"),
            }
        })
    }

    pub fn create(&self, name: &str, password_hash: String, unlocks_encryption: bool) -> Result<Account> {
        let account = Account { username: name.trim().to_owned(), password_hash, role: admin(), epoch: 0, unlocks_encryption, created: now() };
        self.change(|list| {
            if list.iter().any(|a| is_named(a, &account.username)) {
                return refused("That username is taken.");
            }
            list.push(serde_json::to_value(&account)?);
            Ok(account.clone())
        })
    }

    fn update(&self, name: &str, fields: Value) -> Result<Account> {
        self.change(|list| {
            let Some(found) = list.iter_mut().find(|a| is_named(a, name)) else { return refused("That account doesn't exist any more.") };
            if let (Some(found), Value::Object(fields)) = (found.as_object_mut(), fields) {
                found.extend(fields);
            }
            Ok(serde_json::from_value(found.clone())?)
        })
    }

    /// Also ends every session of the account, since its cookies are signed with the hash.
    pub fn set_password(&self, name: &str, password_hash: String) -> Result<Account> {
        self.update(name, json!({"password_hash": password_hash}))
    }

    pub fn rename(&self, name: &str, new: &str) -> Result<Account> {
        if self.find(new).is_some_and(|other| other.username.to_lowercase() != name.to_lowercase()) {
            return refused("That username is taken.");
        }
        self.update(name, json!({"username": new.trim()}))
    }

    pub fn sign_out_everywhere(&self, name: &str) -> Result<Account> {
        let epoch = self.find(name).map_or(0, |a| a.epoch);
        self.update(name, json!({"epoch": epoch + 1}))
    }

    pub fn set_unlocks_encryption(&self, name: &str, on: bool) -> Result<Account> {
        self.update(name, json!({"unlocks_encryption": on}))
    }

    /// The switch alone, whether or not there is an account.
    pub fn switched_on(&self) -> bool {
        match variable("KOPIALENS_AUTH_ENABLED").map(|v| v.to_lowercase()).as_deref() {
            Some("0" | "false" | "no" | "off") => false,
            Some("1" | "true" | "yes" | "on") => true,
            _ => self.settings.is_on("auth_enabled"),
        }
    }

    pub fn switch(&self, on: bool) -> Result<()> {
        self.settings.set([("auth_enabled".to_owned(), json!(on))])
    }

    /// Whether one has to sign in. Never without an account, so nobody is locked out of a new install.
    pub fn needed(&self) -> bool {
        self.switched_on() && self.any()
    }

    /// Somebody decided about protection: made an account, or chose to do without.
    pub fn decided(&self) -> bool {
        self.any() || self.settings.chosen("auth_enabled") == Some(json!(false))
    }

    /// The account these belong to. An unknown name takes as long as a wrong password.
    pub fn sign_in(&self, name: &str, password: &str) -> Option<Account> {
        let account = self.find(name);
        let nobody = format!("pbkdf2_sha256${ROUNDS}${}${}", "00".repeat(16), "00".repeat(32));
        let fits = password_fits(password, account.as_ref().map_or(&nobody, |a| &a.password_hash));
        account.filter(|_| fits)
    }

    pub fn session_days(&self) -> i64 {
        self.settings.get("session_days").as_i64().filter(|d| SESSION_CHOICES.contains(d)).unwrap_or(DEFAULT_DAYS)
    }

    fn signature(&self, payload: &str, account: &Account) -> Vec<u8> {
        sign(&self.secret(), format!("kopialens-session-v2|{payload}|{}", account.password_hash).as_bytes())
    }

    /// What a signed-in browser keeps. It holds everything needed to check it, so nothing is stored here.
    pub fn session(&self, account: &Account, stay: bool) -> String {
        let payload = BASE64_URL_SAFE_NO_PAD.encode(format!("{}|{}|{}|{}", account.username, now() as i64, account.epoch, i32::from(stay)));
        let signature = BASE64_URL_SAFE_NO_PAD.encode(self.signature(&payload, account));
        format!("{payload}.{signature}")
    }

    /// The account a cookie signs in: not a forged one, nor one from before a new password, a "sign out
    /// everywhere", or the longest time allowed.
    pub fn of_session(&self, cookie: &str) -> Option<Account> {
        let (payload, signature) = cookie.rsplit_once('.')?;
        let text = String::from_utf8(BASE64_URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        let parts: Vec<&str> = text.split('|').collect();
        let [name, issued, epoch, _] = parts[..] else { return None };
        let (issued, epoch): (i64, i64) = (issued.parse().ok()?, epoch.parse().ok()?);
        let account = self.find(name)?;
        let given = BASE64_URL_SAFE_NO_PAD.decode(signature).ok()?;
        let genuine: bool = given.ct_eq(&self.signature(payload, &account)).into();
        let age = now() as i64 - issued;
        (genuine && epoch == account.epoch && (-300..=self.session_days() * 86400).contains(&age)).then_some(account)
    }

    /// Whether a cookie was meant to outlive the browser window. One that can't be read was.
    pub fn stays(cookie: &str) -> bool {
        let text = cookie.rsplit_once('.').and_then(|(p, _)| BASE64_URL_SAFE_NO_PAD.decode(p).ok()).and_then(|b| String::from_utf8(b).ok());
        text.as_deref().and_then(|t| t.split('|').nth(3)).is_none_or(|stay| stay == "1")
    }

    /// Something only this install can sign, for other cookies than the session's.
    pub fn sign(&self, text: &str) -> String {
        hex(&sign(&self.secret(), text.as_bytes()))
    }

    /// Seconds an address has to wait before it may try again. Never a lockout: guessing must not be able to
    /// keep the owner out.
    pub fn wait(&self, address: &str) -> f64 {
        match self.waits.lock().unwrap_or_else(PoisonError::into_inner).get(address) {
            Some((failures, last)) if *failures > FREE_TRIES && now() - last <= FORGET => f64::from(2_u32.saturating_pow(failures - FREE_TRIES)).min(LONGEST_WAIT),
            _ => 0.0,
        }
    }

    pub fn failed(&self, address: &str) {
        let (now, mut waits) = (now(), self.waits.lock().unwrap_or_else(PoisonError::into_inner));
        let one = waits.entry(address.to_owned()).or_insert((0, now));
        *one = if now - one.1 <= FORGET { (one.0 + 1, now) } else { (1, now) };
        if waits.len() > MOST_ADDRESSES {
            waits.retain(|_, (_, last)| now - *last <= FORGET);
            if waits.len() > MOST_ADDRESSES {
                waits.clear();
            }
        }
    }

    pub fn succeeded(&self, address: &str) {
        self.waits.lock().unwrap_or_else(PoisonError::into_inner).remove(address);
    }
}

const FREE_TRIES: u32 = 5;
const LONGEST_WAIT: f64 = 30.0;
/// Seconds without a failure after which earlier ones are forgotten.
const FORGET: f64 = 900.0;
const MOST_ADDRESSES: usize = 1024;

fn is_named(account: &Value, name: &str) -> bool {
    account["username"].as_str().is_some_and(|n| n.to_lowercase() == name.trim().to_lowercase())
}

pub fn sign(key: &[u8], text: &[u8]) -> Vec<u8> {
    // Any length of key is allowed here, so making one can't fail
    <Hmac<Sha256> as KeyInit>::new_from_slice(key).map(|m| m.chain_update(text).finalize().into_bytes().to_vec()).unwrap_or_default()
}

/// Whether two texts are equal, taking the same time wherever they differ.
pub fn equal(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

pub fn digest(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

impl From<Error> for String {
    fn from(e: Error) -> Self {
        e.to_string()
    }
}
