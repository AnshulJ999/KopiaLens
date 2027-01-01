//! Drives that were always connected and aren't any more. The Dashboard has a line about each, and one notification says so. One
//! that comes and goes is never named.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use kopialens_state::now;
use kopialens_state::schedule::number;
use serde::{Deserialize, Serialize};

use crate::drives::{self, Choice};
use crate::{App, engine};

/// Between two looks at which drives are there.
const LOOK: Duration = Duration::from_secs(600);
const HOUR: f64 = 3600.0;
/// A drive has to have been there on each of this many days on which KopiaLens ran.
const DAYS: usize = 14;
/// Days that are remembered, so that a drive which went long ago can still be judged by the days before.
const KEPT: usize = 400;
/// Or on all since it is listed, if these are at least so many.
const FEWEST: usize = 3;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    /// The days on which KopiaLens looked, as in `2030-01-31`.
    days: Vec<String>,
    drives: BTreeMap<String, One>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct One {
    /// The days on which it was there.
    days: Vec<String>,
    /// When it was there last, and since when it isn't, in seconds since 1970.
    last: f64,
    gone: Option<f64>,
    is_told: bool,
}

#[derive(Default)]
pub struct Gone(Mutex<Known>);

#[derive(Default)]
struct Known {
    looked: Option<Instant>,
    seen: Option<Seen>,
}

impl Seen {
    /// Whether a drive was there on every day until it went.
    fn is_always_there(&self, one: &One) -> bool {
        let (Some(first), Some(last)) = (one.days.first(), one.days.last()) else { return false };
        let looked: Vec<&String> = self.days.iter().filter(|d| (first..=last).contains(d)).collect();
        looked.len() >= FEWEST && looked.iter().all(|d| one.days.contains(d))
    }

    /// `hours`: how long a drive may be away before anybody hears of it. 0: for ever.
    fn is_missed(&self, one: &One, at: f64, hours: f64) -> bool {
        hours > 0.0 && one.gone.is_some_and(|since| at - since >= hours * HOUR) && self.is_always_there(one)
    }
}

fn file(app: &App) -> PathBuf {
    app.own.data.join("drives_seen.json")
}

fn read(app: &App) -> Seen {
    app.own.vault.read_json(&file(app)).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

fn hours(app: &App) -> f64 {
    number(&app.own.settings.get("drive_gone_hours")).unwrap_or(24.0)
}

fn day(at: f64) -> String {
    TimeZone::system().to_datetime(Timestamp::from_second(at as i64).unwrap_or_default()).date().to_string()
}

/// Whether the day is new.
fn note(days: &mut Vec<String>, today: &str, most: usize) -> bool {
    if days.last().is_some_and(|d| d == today) {
        return false;
    }
    days.push(today.to_owned());
    days.drain(..days.len().saturating_sub(most));
    true
}

fn in_words(hours: f64) -> String {
    let count = |n: f64, one: &str| if n == 1.0 { format!("1 {one}") } else { format!("{n} {one}s") };
    match hours {
        h if h % 168.0 == 0.0 => count(h / 168.0, "week"),
        h if h % 24.0 == 0.0 => count(h / 24.0, "day"),
        h => count(h, "hour"),
    }
}

/// Notes which drives are there, and tells once about one that has been away for too long. Called once a minute.
pub fn look(app: &App, choice: &Choice) {
    let (at, hours) = (now(), hours(app));
    let mut news = vec![];
    {
        let mut known = app.drives.gone.0.lock().unwrap_or_else(PoisonError::into_inner);
        if known.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        known.looked = Some(Instant::now());
        let here: HashSet<String> = drives::found(app).into_iter().filter(|f| f.is_there()).map(|f| f.id).collect();
        let today = day(at);
        let mut seen = known.seen.take().unwrap_or_else(|| read(app));
        let mut is_new = note(&mut seen.days, &today, KEPT);
        for d in choice.ours().filter(|d| drives::manifest(app, &d.id).is_some()) {
            let mut one = seen.drives.remove(&d.id).unwrap_or_default();
            if here.contains(&d.id) {
                is_new |= note(&mut one.days, &today, DAYS + 1) || one.gone.is_some() || at - one.last > HOUR;
                (one.last, one.gone, one.is_told) = (at, None, false);
            } else if one.last > 0.0 {
                is_new |= one.gone.is_none();
                one.gone.get_or_insert(at);
                if !one.is_told && seen.is_missed(&one, at, hours) {
                    (one.is_told, is_new) = (true, true);
                    news.push(d.path.clone());
                }
            }
            seen.drives.insert(d.id.clone(), one);
        }
        seen.drives.retain(|id, _| choice.drive(id).is_some_and(|d| d.on));
        if is_new {
            app.own.vault.write_json(&file(app), &serde_json::json!(seen));
        }
        known.seen = Some(seen);
    }
    for path in news {
        let title = format!("{} isn't connected", path.trim_end_matches(['\\', '/']));
        let body = format!("It has been gone for {}. If it has failed, Tools > Drive recovery shows what comes back from your backups.", in_words(hours));
        engine::alert(app, None, "warn", &title, &body);
    }
}

/// When a drive that is missed was there last. `None`: it is there, comes and goes, or isn't away for long enough yet.
pub fn since(app: &App, id: &str) -> Option<f64> {
    let mut known = app.drives.gone.0.lock().unwrap_or_else(PoisonError::into_inner);
    if app.own.vault.is_shut() {
        return None;
    }
    let seen = known.seen.get_or_insert_with(|| read(app));
    let one = seen.drives.get(id)?;
    seen.is_missed(one, now(), hours(app)).then_some(one.last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(looked: &[&str], there: &[&str], gone: f64) -> (Seen, One) {
        let days = |all: &[&str]| all.iter().map(|d| format!("2030-01-{d}")).collect();
        (Seen { days: days(looked), drives: BTreeMap::new() }, One { days: days(there), last: 1.0, gone: Some(gone), is_told: false })
    }

    #[test]
    fn only_a_drive_that_was_always_there_is_missed() {
        let day = 24.0 * HOUR;
        // The computer was off on the 3rd
        let (all, always) = seen(&["01", "02", "04", "05"], &["01", "02", "04"], 0.0);
        assert!(all.is_missed(&always, day, 24.0));
        assert!(!all.is_missed(&always, day - 1.0, 24.0));
        assert!(!all.is_missed(&always, 100.0 * day, 0.0));
        let (all, now_and_then) = seen(&["01", "02", "03", "04"], &["01", "02", "04"], 0.0);
        assert!(!all.is_missed(&now_and_then, 100.0 * day, 24.0));
        let (all, new) = seen(&["01", "02", "03", "04"], &["02", "03"], 0.0);
        assert!(!all.is_missed(&new, 100.0 * day, 24.0));
    }
}
