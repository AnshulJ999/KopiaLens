//! What KopiaLens keeps about itself, apart from the index: settings, accounts, permissions, tokens, and the
//! keys to its own files. Nothing here knows about web requests.

pub mod accounts;
pub mod approvals;
pub mod audit;
pub mod backups;
pub mod document;
pub mod files;
pub mod keychain;
pub mod licences;
pub mod logs;
pub mod permissions;
pub mod random;
pub mod reach;
pub mod recovery;
pub mod schedule;
pub mod settings;
pub mod signed;
pub mod tokens;
pub mod vault;

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Something a person can put right, in words for them.
    #[error("{0}")]
    Refused(String),
    #[error("{0} can't be read right now: {1}")]
    Unreadable(String, io::Error),
    #[error("{0} couldn't be saved: {1}")]
    Unsaved(String, io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn refused<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Refused(text.into()))
}

/// Seconds since 1970.
pub fn now() -> f64 {
    jiff::Timestamp::now().as_microsecond() as f64 / 1e6
}

/// An environment variable that is set and not empty, without spaces around it.
pub fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}
