//! The system's keychain, for secrets that shouldn't stand in a file. Entries are found, and written, where
//! versions before this one had them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use keyring::{Entry, Error};

const SERVICE: &str = "KopiaLens";
/// On a Linux desktop a question can open a window and wait for a person. Nobody else waits for that longer.
const PATIENCE: Duration = Duration::from_secs(10);

/// One question at a time, so that never two windows open.
pub struct Keychain {
    /// `None`: this computer's keychain isn't used.
    service: Option<String>,
    is_busy: Arc<AtomicBool>,
}

impl Default for Keychain {
    /// `KOPIALENS_KEYCHAIN` names another service, or turns it off.
    fn default() -> Self {
        let service = crate::variable("KOPIALENS_KEYCHAIN").unwrap_or_else(|| SERVICE.into());
        Keychain { service: Some(service).filter(|s| s != "off"), is_busy: Arc::default() }
    }
}

impl Keychain {
    fn ask<T: Send + 'static>(&self, work: impl FnOnce(&str) -> Result<T, Error> + Send + 'static) -> Option<T> {
        let service = self.service.clone()?;
        if self.is_busy.swap(true, Ordering::AcqRel) {
            return None;
        }
        let (busy, (send, receive)) = (self.is_busy.clone(), mpsc::channel());
        std::thread::spawn(move || {
            let done = work(&service);
            busy.store(false, Ordering::Release);
            let _ = send.send(done);
        });
        match receive.recv_timeout(PATIENCE) {
            Ok(Ok(done)) => Some(done),
            Ok(Err(e)) => {
                tracing::info!("the keychain isn't available: {e}");
                None
            }
            Err(_) => {
                tracing::info!("the keychain hasn't answered yet");
                None
            }
        }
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

/// A secret kopia has saved, under the names its own library gives. Nothing where the keychain isn't to be used.
pub fn of_another_program(item: &str, user: &str) -> Option<String> {
    if crate::variable("KOPIALENS_KEYCHAIN").as_deref() == Some("off") {
        return None;
    }
    let entry = if cfg!(windows) { Entry::new_with_target(&format!("{item}:{user}"), item, user) } else { Entry::new(item, user) };
    let text = String::from_utf8(entry.ok()?.get_secret().ok()?).ok()?;
    let decoded = text.strip_prefix("go-keyring-base64:").and_then(|t| String::from_utf8(BASE64_STANDARD.decode(t).ok()?).ok());
    decoded.or(Some(text)).filter(|secret| !secret.is_empty())
}

/// `None` where there is no such entry.
fn found<T>(answer: Result<T, Error>) -> Result<Option<T>, Error> {
    match answer {
        Err(Error::NoEntry) => Ok(None),
        other => other.map(Some),
    }
}

/// Windows names an entry by one text. The first one of a service has the service's name, and the others have the
/// account before it, so whose the first one is has to be looked at.
#[cfg(windows)]
fn places(service: &str, account: &str) -> Result<Vec<Entry>, Error> {
    let first = Entry::new_with_target(service, service, account)?;
    let is_ours = found(first.get_attributes())?.is_some_and(|about| about.get("username").is_some_and(|name| name == account));
    let own = Entry::new_with_target(&format!("{account}@{service}"), service, account)?;
    Ok(if is_ours { vec![first, own] } else { vec![own] })
}

#[cfg(not(windows))]
fn places(service: &str, account: &str) -> Result<Vec<Entry>, Error> {
    Ok(vec![Entry::new(service, account)?])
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
    places(service, account)?.first().map_or(Err(Error::NoEntry), |place| place.set_password(secret))
}

fn delete(service: &str, account: &str) -> Result<(), Error> {
    places(service, account)?.iter().try_for_each(|place| found(place.delete_credential()).map(drop))
}
