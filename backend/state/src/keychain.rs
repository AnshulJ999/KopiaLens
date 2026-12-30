//! The system's keychain, for secrets that shouldn't stand in a file. Entries are found, and written, where
//! versions before this one had them.

#[cfg(not(target_os = "macos"))]
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use keyring_core::{CredentialStore, Entry, Error};

const SERVICE: &str = "KopiaLens";
/// On a Linux desktop a question can open a window and wait for a person. Nobody else waits for that longer.
const PATIENCE: Duration = Duration::from_secs(10);
/// The same for what another program has saved, over all the names it may have.
const OTHERS_PATIENCE: Duration = Duration::from_secs(15);

/// One question at a time, so that never two windows open.
pub struct Keychain {
    /// `None`: this computer's keychain isn't used.
    service: Option<String>,
    is_busy: Arc<AtomicBool>,
    /// The last question ended with an error: there is no keychain, or it refused.
    has_failed: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Somebody has to answer a window first.
    Waiting,
    Unavailable,
    Ready,
}

impl Default for Keychain {
    /// `KOPIALENS_KEYCHAIN` names another service, or turns it off.
    fn default() -> Self {
        let service = crate::variable("KOPIALENS_KEYCHAIN").unwrap_or_else(|| SERVICE.into());
        Keychain { service: Some(service).filter(|s| s != "off"), is_busy: Arc::default(), has_failed: Arc::default() }
    }
}

impl Keychain {
    fn ask<T: Send + 'static>(&self, work: impl FnOnce(&str) -> Result<T, Error> + Send + 'static) -> Option<T> {
        let service = self.service.clone()?;
        if self.is_busy.swap(true, Ordering::AcqRel) {
            return None;
        }
        let (busy, failed, (send, receive)) = (self.is_busy.clone(), self.has_failed.clone(), mpsc::channel());
        std::thread::spawn(move || {
            let done = work(&service);
            let had_failed = failed.swap(done.is_err(), Ordering::AcqRel);
            busy.store(false, Ordering::Release);
            let _ = send.send((done, had_failed));
        });
        match receive.recv_timeout(PATIENCE) {
            Ok((Ok(done), _)) => Some(done),
            Ok((Err(e), had_failed)) => {
                // Whoever waits for a key asks every few seconds
                if !had_failed {
                    tracing::info!("the keychain isn't available: {e}");
                }
                None
            }
            Err(_) => {
                tracing::info!("the keychain hasn't answered yet");
                None
            }
        }
    }

    pub fn state(&self) -> State {
        if self.is_busy.load(Ordering::Acquire) {
            State::Waiting
        } else if self.service.is_none() || self.has_failed.load(Ordering::Acquire) {
            State::Unavailable
        } else {
            State::Ready
        }
    }

    /// Looks for a secret under its name, else under an older one, from which it is copied to the new. `found` hears
    /// what came of it, also when the answer comes after everybody stopped waiting.
    pub fn look(&self, account: String, older: String, found: impl FnOnce(Option<String>) + Send + 'static) {
        self.ask(move |service| {
            let mut secret = read(service, &account)?;
            if secret.is_none() {
                secret = read(service, &older)?;
                if let Some(secret) = &secret {
                    let _ = write(service, &account, secret);
                }
            }
            found(secret);
            Ok(())
        });
    }

    /// Keeps a secret, or takes it out under every name it may have. `done` is called when that worked, however late.
    pub fn change(&self, accounts: Vec<String>, secret: Option<String>, done: impl FnOnce() + Send + 'static) -> State {
        let kept = self.ask(move |service| {
            match (&secret, accounts.first()) {
                (Some(secret), Some(account)) => write(service, account, secret)?,
                _ => accounts.iter().try_for_each(|a| delete(service, a))?,
            }
            done();
            Ok(())
        });
        if kept.is_some() { State::Ready } else { self.state() }
    }

    pub fn get(&self, account: String) -> Option<String> {
        self.ask(move |service| read(service, &account)).flatten().filter(|secret| !secret.is_empty())
    }

    /// Whether it is kept there now.
    pub fn set(&self, account: String, secret: String) -> bool {
        self.ask(move |service| write(service, &account, &secret)).is_some()
    }

    pub fn remove(&self, account: String) {
        self.ask(move |service| delete(service, &account));
    }
}

/// A secret kopia has saved, under one of the names its own library may have given it. Nothing where the keychain isn't
/// to be used, or where somebody would have to answer a window first: whoever asks can do without it.
pub fn of_another_program(items: Vec<String>, user: String) -> Option<String> {
    if crate::variable("KOPIALENS_KEYCHAIN").as_deref() == Some("off") {
        return None;
    }
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(saved_by_another(&items, &user));
    });
    let text = receive.recv_timeout(OTHERS_PATIENCE).inspect_err(|_| tracing::info!("the keychain hasn't answered, so kopia's saved password isn't used")).ok()??;
    let decoded = text.strip_prefix("go-keyring-base64:").and_then(|t| String::from_utf8(BASE64_STANDARD.decode(t).ok()?).ok());
    decoded.or(Some(text)).filter(|secret| !secret.is_empty())
}

#[cfg(not(target_os = "macos"))]
fn saved_by_another(items: &[String], user: &str) -> Option<String> {
    let store = store().ok()?;
    #[cfg(windows)]
    let entry = |item: &String| under(&store, &format!("{item}:{user}"), item, user);
    #[cfg(not(windows))]
    let entry = |item: &String| Entry::new_in_store(&store, item, user);
    items.iter().find_map(|item| String::from_utf8(entry(item).ok()?.get_secret().ok()?).ok())
}

#[cfg(target_os = "macos")]
fn saved_by_another(items: &[String], user: &str) -> Option<String> {
    items.iter().find_map(|item| saved_by_security(item, user))
}

/// macOS lets only the program that saved an entry read it without asking the person, and kopia saves with this one.
#[cfg(target_os = "macos")]
fn saved_by_security(item: &str, user: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut asked = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", item, "-a", user, "-w"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let until = std::time::Instant::now() + OTHERS_PATIENCE;
    while asked.try_wait().ok()?.is_none() {
        if std::time::Instant::now() > until {
            let _ = asked.kill();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let said = asked.wait_with_output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(said.stdout).ok()?.trim_end_matches('\n').to_owned())
}

/// `None` where there is no such entry.
fn found<T>(answer: Result<T, Error>) -> Result<Option<T>, Error> {
    match answer {
        Err(Error::NoEntry) => Ok(None),
        other => other.map(Some),
    }
}

/// Opened anew for each question: a Linux desktop may bring its keychain up only after KopiaLens has started, or start
/// it once more.
fn store() -> Result<Arc<CredentialStore>, Error> {
    #[cfg(windows)]
    return Ok(windows_native_keyring_store::Store::new_with_configuration(&HashMap::from([("divider", "@")]))?);
    #[cfg(target_os = "macos")]
    return Ok(apple_native_keyring_store::keychain::Store::new()?);
    #[cfg(not(any(windows, target_os = "macos")))]
    return Ok(zbus_secret_service_keyring_store::Store::new()?);
}

/// An entry by the one text Windows knows it by.
#[cfg(windows)]
fn under(store: &Arc<CredentialStore>, name: &str, service: &str, account: &str) -> Result<Entry, Error> {
    Entry::new_in_store_with_modifiers(store, service, account, &HashMap::from([("target", name)]))
}

/// The first entry of a service has the service's name, and the others have the account before it, so whose the first
/// one is has to be looked at.
#[cfg(windows)]
fn places(service: &str, account: &str) -> Result<Vec<Entry>, Error> {
    let store = store()?;
    let first = under(&store, service, service, account)?;
    let is_ours = found(first.get_attributes())?.is_some_and(|about| about.get("username").is_some_and(|name| name == account));
    let own = Entry::new_in_store(&store, service, account)?;
    Ok(if is_ours { vec![first, own] } else { vec![own] })
}

#[cfg(target_os = "macos")]
fn places(service: &str, account: &str) -> Result<Vec<Entry>, Error> {
    Ok(vec![Entry::new_in_store(&store()?, service, account)?])
}

/// Linux allows several entries of one name, and version 1 made a second one beside an entry without its mark.
#[cfg(not(any(windows, target_os = "macos")))]
fn places(service: &str, account: &str) -> Result<Vec<Entry>, Error> {
    let one = Entry::new_in_store(&store()?, service, account)?;
    Ok(match one.get_attributes() {
        Err(Error::Ambiguous(all)) => all,
        _ => vec![one],
    })
}

/// The mark by which version 1 finds an entry it may replace.
#[cfg(not(any(windows, target_os = "macos")))]
fn mark(entry: &Entry) {
    let _ = entry.update_attributes(&HashMap::from([("application", "Python keyring library")]));
}

fn read(service: &str, account: &str) -> Result<Option<String>, Error> {
    for place in places(service, account)? {
        if let Some(secret) = found(place.get_password())? {
            return Ok(Some(secret));
        }
    }
    Ok(None)
}

fn write(service: &str, account: &str, secret: &str) -> Result<(), Error> {
    let places = places(service, account)?;
    let (first, others) = places.split_first().ok_or(Error::NoEntry)?;
    first.set_password(secret)?;
    #[cfg(not(any(windows, target_os = "macos")))]
    mark(first);
    // Nobody may find an older secret there
    others.iter().try_for_each(|place| found(place.delete_credential()).map(drop))
}

fn delete(service: &str, account: &str) -> Result<(), Error> {
    places(service, account)?.iter().try_for_each(|place| found(place.delete_credential()).map(drop))
}
