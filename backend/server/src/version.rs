//! Which version this is. The build says so (`KOPIALENS_BUILD_VERSION`, `KOPIALENS_COMMIT`), from the tag it is made of.
//! Without that it is 0.0.0: a program somebody built for trying things out.

/// `1.2.3`, or `1.2.3-beta.1`.
pub const VERSION: &str = match option_env!("KOPIALENS_BUILD_VERSION") {
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};

pub const COMMIT: &str = match option_env!("KOPIALENS_COMMIT") {
    Some(commit) => commit,
    None => "",
};

/// Its first number, which decides whether a licence covers it.
pub fn major() -> Option<i64> {
    VERSION.split('.').next()?.parse().ok()
}

/// Nobody gave this build a version.
pub fn is_unnamed() -> bool {
    VERSION == "0.0.0"
}
