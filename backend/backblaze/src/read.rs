//! Small helpers for Backblaze's files.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// A small file as text, empty when it can't be read.
pub fn text(path: &Path) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// The names in a folder, sorted.
pub fn names_in(folder: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    out.sort_unstable();
    out
}

/// When a file was changed, in seconds since 1970, and its size.
pub fn state(path: &Path) -> Option<(f64, u64)> {
    let about = fs::metadata(path).ok()?;
    let at = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((at.as_secs_f64(), about.len()))
}

/// Files whose names begin and end like this, with when each was changed and its size.
pub fn like(folder: &Path, begins: &str, ends: &str) -> Vec<(String, f64, u64)> {
    let fits = |n: &String| n.starts_with(begins) && n.ends_with(ends);
    names_in(folder).into_iter().filter(fits).filter_map(|n| state(&folder.join(&n)).map(|(at, size)| (n, at, size))).collect()
}

pub fn path_of(folder: &Path, name: &str) -> PathBuf {
    folder.join(name)
}

/// The value of the first `name="..."`.
pub fn attribute<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("{name}=\""))? + name.len() + 2;
    text[start..].split_once('"').map(|(value, _)| value)
}

/// The same where the name isn't the end of a longer one.
pub fn whole_attribute<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let wanted = format!("{name}=\"");
    let is_start = |at: usize| !text[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
    let at = text.match_indices(&wanted).map(|(at, _)| at).find(|at| is_start(*at))?;
    text[at + wanted.len()..].split_once('"').map(|(value, _)| value)
}

pub fn digits<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    attribute(text, name).filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

pub fn number(text: &str, name: &str) -> Option<i64> {
    digits(text, name)?.parse().ok()
}

/// Every `name="value"` of an element, the names in lower case.
pub fn attributes(element: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = element;
    while let Some(at) = rest.find("=\"") {
        let name: String = rest[..at].chars().rev().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<Vec<_>>().into_iter().rev().collect();
        let Some((value, after)) = rest[at + 2..].split_once('"') else { break };
        if !name.is_empty() {
            out.push((name.to_lowercase(), value.to_owned()));
        }
        rest = after;
    }
    out
}

/// A moment on this computer's clock.
pub fn local(at: f64) -> DateTime {
    let zone = TimeZone::system();
    Timestamp::from_microsecond((at * 1e6) as i64).map_or(DateTime::constant(1970, 1, 1, 0, 0, 0, 0), |t| zone.to_datetime(t))
}

pub fn day(at: f64) -> String {
    local(at).strftime("%Y-%m-%d").to_string()
}

pub fn day_and_time(at: f64) -> String {
    local(at).strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// Seconds since 1970 of `2026-01-02 03:04:05` on this computer's clock.
pub fn moment(text: &str) -> Option<f64> {
    let at: DateTime = text.get(..19)?.replace(' ', "T").parse().ok()?;
    Some(TimeZone::system().to_timestamp(at).ok()?.as_second() as f64)
}
