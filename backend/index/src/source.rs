//! What a backup source's name says about its paths. Separator and case belong to the source, never to
//! the computer KopiaLens runs on.

use std::collections::HashMap;

use crate::text::lower;

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// `user@host:path`, as kopia writes it.
    pub key: String,
    /// The computer, in lower case; empty when the key names none.
    pub host: String,
    pub root: String,
    pub separator: char,
    pub case_sensitive: bool,
}

/// What a repository record says about a source instead of what its path looks like.
#[derive(Clone, Default, Debug, serde::Deserialize)]
pub struct PathRules {
    pub sep: Option<String>,
    pub case_sensitive: Option<bool>,
}

impl Source {
    pub fn new(key: &str, rules: &HashMap<String, PathRules>) -> Self {
        let root = key.split_once(':').map_or(key, |(_, path)| path);
        let who = key.split_once(':').map_or(key, |(who, _)| who);
        let posix = root.starts_with('/');
        let own = rules.get(key);
        Source {
            key: key.to_owned(),
            host: who.split_once('@').map(|(_, host)| lower(host)).unwrap_or_default(),
            root: root.to_owned(),
            separator: own.and_then(|r| r.sep.as_ref()).and_then(|s| s.chars().next()).unwrap_or(if posix { '/' } else { '\\' }),
            case_sensitive: own.and_then(|r| r.case_sensitive).unwrap_or(posix),
        }
    }

    /// The folders from the top down to the source's own.
    pub fn root_parts(&self) -> impl Iterator<Item = &str> {
        self.root.trim_end_matches(self.separator).split(self.separator)
    }
}

/// The separator a full path is written with, from its shape alone.
pub fn separator_of(path: &str) -> char {
    if path.starts_with('/') { '/' } else { '\\' }
}
