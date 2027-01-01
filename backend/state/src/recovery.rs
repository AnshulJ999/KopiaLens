//! The recovery key: one key that opens everything it was locked with, without being kept anywhere here.
//!
//! It is the private half of a pair. KopiaLens keeps the public half, which can only lock, so new passwords are locked in
//! without asking for the key. What it locks is a file of the `age` format, which other programs open as well.
//!
//! People get 32 letters and digits: 28 random ones, and 4 worked out from them that give a typing mistake away. The private
//! half is HKDF-SHA256 over these 32 characters, with "kopialens recovery key v1" as its purpose, written as `age` does it.

use std::fmt;

use age::pq::{Identity, Recipient};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use bech32::{Bech32, Hrp};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};

use crate::random;

/// Without I, L, O, and U, which are easily taken for others.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const RANDOM: usize = 28;
const LENGTH: usize = 32;
const PURPOSE: &[u8] = b"kopialens recovery key v1";
const PREFIX: &str = "AGE-SECRET-KEY-PQ-";
/// What is locked is filled up to a multiple of this, so that its size doesn't tell a password's length.
const STEP: usize = 512;

#[derive(Clone)]
pub struct RecoveryKey {
    text: String,
    identity: Identity,
}

/// What somebody typed as a recovery key.
pub enum Typed {
    Key(RecoveryKey),
    /// One from before, which opens KopiaLens's own data only.
    Old(String),
    Mistyped,
}

fn check_letters(random: &str) -> String {
    let sum = Sha256::new().chain_update(PURPOSE).chain_update(random).finalize();
    sum.iter().take(LENGTH - RANDOM).map(|b| char::from(LETTERS[usize::from(b % 32)])).collect()
}

impl RecoveryKey {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Option<RecoveryKey> {
        let random = random::letters(LETTERS, RANDOM);
        Self::from_text(format!("{random}{}", check_letters(&random)))
    }

    fn from_text(text: String) -> Option<RecoveryKey> {
        let mut own = [0; 32];
        Hkdf::<Sha256>::new(None, text.as_bytes()).expand(PURPOSE, &mut own).ok()?;
        let written = bech32::encode::<Bech32>(Hrp::parse(PREFIX).ok()?, &own).ok()?;
        Some(RecoveryKey { text, identity: written.to_uppercase().parse().ok()? })
    }

    /// Reads what somebody typed or pasted, with or without dashes and spaces, in large or small letters.
    pub fn read(typed: &str) -> Typed {
        let old = typed.trim();
        if old.len() == 44 && BASE64_STANDARD.decode(old).is_ok_and(|k| k.len() == 32) {
            return Typed::Old(old.to_owned());
        }
        let clean = typed.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '\u{2010}'..='\u{2015}'));
        let text: String = clean
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            })
            .collect();
        let is_one = text.len() == LENGTH && text.bytes().all(|b| LETTERS.contains(&b)) && check_letters(&text[..RANDOM]) == text[RANDOM..];
        is_one.then(|| Self::from_text(text)).flatten().map_or(Typed::Mistyped, Typed::Key)
    }

    /// In groups of four.
    pub fn shown(&self) -> String {
        self.text.as_bytes().chunks(4).map(|g| String::from_utf8_lossy(g).into_owned()).collect::<Vec<_>>().join("-")
    }

    /// The last four characters, by which somebody shows that the key was written down.
    pub fn ending(&self) -> &str {
        &self.text[RANDOM..]
    }

    /// The private half as the `age` program takes it.
    pub fn for_age(&self) -> String {
        use age::secrecy::ExposeSecret;
        self.identity.to_string().expose_secret().to_owned()
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.identity.to_public())
    }

    pub fn open(&self, locked: &[u8]) -> Option<Vec<u8>> {
        let mut out = age::decrypt(&self.identity, locked).ok()?;
        out.truncate(out.trim_ascii_end().len());
        Some(out)
    }
}

/// The half that only locks.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey(Recipient);

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl PublicKey {
    pub fn read(text: &str) -> Option<PublicKey> {
        text.parse().ok().map(PublicKey)
    }

    /// Six letters that tell one key from another, and nothing about either half.
    pub fn id(&self) -> String {
        let sum = Sha256::digest(self.to_string().as_bytes());
        sum.iter().take(6).map(|b| char::from(LETTERS[usize::from(b % 32)]).to_ascii_lowercase()).collect()
    }

    /// Locks a text. Spaces at its end aren't kept.
    pub fn lock(&self, text: &[u8]) -> Option<Vec<u8>> {
        let mut filled = text.to_vec();
        filled.resize(text.len().next_multiple_of(STEP), b' ');
        age::encrypt(&self.0, &filled).ok()
    }
}

/// A locked file as text, as the `age` program reads it, too.
pub fn as_text(locked: &[u8]) -> String {
    let body = BASE64_STANDARD.encode(locked);
    let lines: Vec<&str> = body.as_bytes().chunks(64).map(|l| std::str::from_utf8(l).unwrap_or_default()).collect();
    format!("{BEGIN}\n{}\n{END}\n", lines.join("\n"))
}

const BEGIN: &str = "-----BEGIN AGE ENCRYPTED FILE-----";
const END: &str = "-----END AGE ENCRYPTED FILE-----";

/// Every locked file that stands in a text, each with the line before it.
pub fn in_text(text: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    let (mut before, mut body): (String, Option<String>) = (String::new(), None);
    for line in text.lines().map(str::trim) {
        match &mut body {
            Some(all) if line == END => {
                if let Ok(locked) = BASE64_STANDARD.decode(all.as_bytes()) {
                    out.push((std::mem::take(&mut before), locked));
                }
                body = None;
            }
            Some(all) => all.push_str(line),
            None if line == BEGIN => body = Some(String::new()),
            None if !line.is_empty() => line.clone_into(&mut before),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written down in the docs, so that a key goes on opening what it locked. Worked out with Python's `hkdf` and `bech32`.
    #[test]
    fn a_key_always_leads_to_the_same_private_half() {
        let random = "0123456789ABCDEFGHJKMNPQRSTV";
        let Typed::Key(key) = RecoveryKey::read(&format!("{random}{}", check_letters(random))) else { panic!("not read") };
        assert_eq!((key.ending(), key.for_age().as_str()), ("PZFE", "AGE-SECRET-KEY-PQ-1ML3UJS5J5JSZKH0CV0GP45FPU94UQNLKND92VELLD72A8G5TU0TSHKQ7DD"));
    }
}
