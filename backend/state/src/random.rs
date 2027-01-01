//! Values nobody can guess, from the system's own source.

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;

/// Without a source of randomness no key, ticket, or salt would be safe, so there is nothing sensible to go on with.
#[allow(clippy::expect_used)]
pub fn bytes<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::fill(&mut out).expect("the system gives no random numbers");
    out
}

/// Twice as many letters and digits as `count`.
pub fn hex(count: usize) -> String {
    bytes::<32>().iter().cycle().take(count.min(32)).map(|b| format!("{b:02x}")).collect()
}

/// `N` random bytes in letters that can stand in an address.
pub fn url_text<const N: usize>() -> String {
    BASE64_URL_SAFE_NO_PAD.encode(bytes::<N>())
}

/// Picks `count` letters out of `letters`, each as likely as the others.
pub fn letters(letters: &[u8], count: usize) -> String {
    let fair = 256 - 256 % letters.len();
    let mut out = String::with_capacity(count);
    while out.len() < count {
        out.extend(bytes::<32>().into_iter().map(usize::from).filter(|b| *b < fair).map(|b| char::from(letters[b % letters.len()])).take(count - out.len()));
    }
    out
}
