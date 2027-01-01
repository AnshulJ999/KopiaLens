//! What changed in which version, from the changelog: this copy's own, or a newer release's at its tag.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::App;
use crate::checkin::{is_version, order, project};
use crate::web;

const OWN: &str = include_str!("../../../CHANGELOG.md");
const PATIENCE: Duration = Duration::from_secs(10);
const LARGEST: u64 = 1_000_000;
/// After a failure nobody asks again for this long.
const PAUSE: Duration = Duration::from_secs(300);

/// Changelogs of other versions that were read, or when that failed. They stay as long as KopiaLens runs.
#[derive(Default)]
pub struct Read(Mutex<HashMap<String, Result<String, Instant>>>);

struct Section<'a> {
    version: &'a str,
    /// `2026-01-31`, if the heading has one.
    date: Option<&'a str>,
    text: String,
}

fn date_in(text: &str) -> Option<&str> {
    let is_date = |t: &&str| t.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    (0..text.len()).filter_map(|i| text.get(i..i + 10)).find(is_date)
}

/// `## [1.2.3] - 2026-01-31`: the version and what follows it.
fn heading(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix("## [")?.split_once(']').filter(|(version, _)| is_version(version))
}

/// The versions in the order they are listed, the newest first.
fn sections(text: &str) -> Vec<Section<'_>> {
    let mut out: Vec<Section> = vec![];
    for line in text.lines() {
        match (heading(line), out.last_mut()) {
            (Some((version, rest)), _) => out.push(Section { version, date: date_in(rest), text: String::new() }),
            (None, Some(section)) => {
                section.text.push_str(line);
                section.text.push('\n');
            }
            (None, None) => {}
        }
    }
    out
}

/// The versions newer than `after`, up to `upto`. Without `after` only `upto` itself.
fn between(text: &str, after: Option<&str>, upto: &str) -> Vec<Value> {
    let is_wanted = |v: &str| match after {
        Some(after) => order(v) > order(after) && order(v) <= order(upto),
        None => order(v) == order(upto),
    };
    let found = sections(text).into_iter().filter(|s| !s.text.trim().is_empty() && is_wanted(s.version));
    found.map(|s| json!({"version": s.version, "date": s.date, "text": s.text.trim()})).collect()
}

/// What this version brought, and those since `after`.
pub fn own(after: Option<&str>) -> Vec<Value> {
    between(OWN, after, crate::version::VERSION)
}

/// What an update brings. `None`: its changelog can't be read now. It is asked for only when somebody looks at the update.
pub fn of_update(app: &App, version: &str) -> Option<Vec<Value>> {
    let mut all = app.changelogs.0.lock().unwrap_or_else(PoisonError::into_inner);
    if !matches!(all.get(version), Some(Ok(_))) {
        if all.get(version).is_some_and(|r| r.as_ref().is_err_and(|at| at.elapsed() < PAUSE)) {
            return None;
        }
        let address = format!("{}/raw/v{version}/CHANGELOG.md", project());
        let read = web::text_from(&address, PATIENCE, LARGEST).inspect_err(|e| app.failures.note("release notes", e));
        all.insert(version.to_owned(), read.map_err(|_| Instant::now()));
    }
    let text = all.get(version)?.as_ref().ok()?;
    Some(between(text, Some(crate::version::VERSION), version))
}
