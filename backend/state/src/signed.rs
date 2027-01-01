//! Texts signed with the key that also signs updates (minisign, as Tauri's tools write it). Whoever controls the server
//! a text comes from still can't put words in front of people.

use base64::prelude::{BASE64_STANDARD, Engine as _};
use blake2::{Blake2b512, Digest};
use ed25519_dalek::{Signature, VerifyingKey};

const COMMENT: &str = "trusted comment: ";

fn text(encoded: &str) -> Option<String> {
    String::from_utf8(BASE64_STANDARD.decode(encoded.trim()).ok()?).ok()
}

/// `key` and `signature` are whole minisign files, once more in base64.
pub fn is_signed(data: &[u8], signature: &str, key: &str) -> bool {
    let check = || -> Option<bool> {
        let key = BASE64_STANDARD.decode(text(key)?.lines().nth(1)?).ok()?;
        let signature = text(signature)?;
        let mut lines = signature.lines().skip(1);
        let (own, comment, whole) = (BASE64_STANDARD.decode(lines.next()?).ok()?, lines.next()?.strip_prefix(COMMENT)?, BASE64_STANDARD.decode(lines.next()?).ok()?);
        let (key_id, key) = key.strip_prefix(b"Ed")?.split_at_checked(8)?;
        let (kind, rest) = own.split_at_checked(2)?;
        let (own_id, own) = rest.split_at_checked(8)?;
        if key_id != own_id {
            return None;
        }
        // "ED" signs a hash of the data, "Ed" the data itself
        let message = match kind {
            b"ED" => Blake2b512::digest(data).to_vec(),
            b"Ed" => data.to_vec(),
            _ => return None,
        };
        let key = VerifyingKey::from_bytes(&key.try_into().ok()?).ok()?;
        let fits = |message: &[u8], signature: &[u8]| Signature::from_slice(signature).is_ok_and(|s| key.verify_strict(message, &s).is_ok());
        Some(fits(&message, own) && fits(&[own, comment.as_bytes()].concat(), &whole))
    };
    check().unwrap_or(false)
}
