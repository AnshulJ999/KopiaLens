//! When an index run is due. A repository is judged by its own last attempt only: a time shared by all of them once
//! kept every one but the first from ever being indexed.

use jiff::civil::time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::Value;

use crate::settings::truth;

const DAY: f64 = 86_400.0;
const SHORTEST_INTERVAL: f64 = 300.0;
const SHORTEST_RETRY: f64 = 60.0;
/// The usual pause between two runs that follow changes.
const GAP: f64 = 3600.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// Once a day at this time of this computer's clock.
    Daily(i8, i8),
    /// Every so many seconds.
    Interval(f64),
    /// When there are new backups, at least so many seconds after the last run.
    Changes(f64),
    Off,
}

/// What looking for new backups has shown of one repository.
#[derive(Clone, Copy, Debug)]
pub struct Change {
    /// When backups were first seen that the last run didn't know.
    pub since: f64,
    /// Nothing more came between the last two looks. Many folders are often backed up one after another.
    pub is_settled: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub mode: Mode,
    /// Seconds after a failure before it is tried again, and how often for one slot.
    pub retry_delay: f64,
    pub retries: i64,
}

fn whole(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

fn time_of_day(text: &str) -> (i8, i8) {
    let (hour, minute) = text.split_once(':').unwrap_or((text, ""));
    let read = || Some((whole(hour)?, if minute.is_empty() { 0 } else { whole(minute)? }));
    let (hour, minute) = read().unwrap_or((23, 0));
    (hour.clamp(0, 23) as i8, minute.clamp(0, 59) as i8)
}

/// A number, also when it was saved as text.
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(t) => t.trim().parse().ok(),
        other => other.as_f64(),
    }
}

impl Rules {
    /// From KopiaLens's settings.
    pub fn of(get: impl Fn(&str) -> Value) -> Rules {
        let mode = match get("index_mode").as_str().map(str::to_lowercase).as_deref() {
            Some("off") => Mode::Off,
            Some("interval") => Mode::Interval(number(&get("index_interval")).unwrap_or(DAY).max(SHORTEST_INTERVAL)),
            Some("changes") => Mode::Changes(number(&get("index_min_gap")).unwrap_or(GAP).max(SHORTEST_INTERVAL)),
            _ => {
                let at = get("index_time");
                let (hour, minute) = time_of_day(at.as_str().unwrap_or("23:00"));
                Mode::Daily(hour, minute)
            }
        };
        Rules {
            mode,
            retry_delay: number(&get("index_retry_delay")).unwrap_or(900.0).max(SHORTEST_RETRY),
            retries: number(&get("index_max_retries")).map_or(1, |n| n as i64).max(0),
        }
    }

    /// Whether a failed attempt may be tried again. One that somebody stopped never is.
    fn may_retry(&self, attempt: &Value, now: f64) -> bool {
        let time = |name: &str| attempt[name].as_f64().filter(|t| *t != 0.0);
        attempt["ok"] == Value::Bool(false)
            && !truth(&attempt["stopped"])
            && number(&attempt["retries"]).unwrap_or(0.0) < self.retries as f64
            && now - time("finished").or(time("at")).unwrap_or(0.0) >= self.retry_delay
    }

    /// The slot a run is due for, or nothing. `last`: when this repository's last run began, or when it was added,
    /// whichever is later. A retry keeps the slot of the attempt that failed.
    pub fn due(&self, last: f64, attempt: &Value, now: f64, zone: &TimeZone) -> Option<f64> {
        let slot_of_attempt = attempt["slot"].as_f64();
        match self.mode {
            Mode::Off => None,
            Mode::Interval(every) if now - last >= every => Some(now),
            Mode::Interval(_) | Mode::Changes(_) => slot_of_attempt.filter(|_| self.may_retry(attempt, now)),
            Mode::Daily(hour, minute) => {
                let slot = newest(hour, minute, now, zone)?;
                (last < slot || slot_of_attempt == Some(slot) && self.may_retry(attempt, now)).then_some(slot)
            }
        }
    }
}

impl Rules {
    /// Whether a run is due because of new backups. One that never settles is due all the same after the pause, or a
    /// repository that is backed up all the time would never be indexed.
    pub fn follows(&self, last: f64, change: Option<Change>, now: f64) -> bool {
        let Mode::Changes(gap) = self.mode else { return false };
        change.is_some_and(|c| now - last >= gap && (c.is_settled || now - c.since >= gap))
    }
}

/// The last time the clock showed this time of day. A computer that was off then is caught up with by it.
fn newest(hour: i8, minute: i8, now: f64, zone: &TimeZone) -> Option<f64> {
    let here = zone.to_datetime(Timestamp::from_microsecond((now * 1e6) as i64).ok()?);
    let today = here.date().to_datetime(time(hour, minute, 0, 0));
    let at = if today <= here { today } else { today.checked_sub(1.day()).ok()? };
    Some(zone.to_ambiguous_timestamp(at).compatible().ok()?.as_second() as f64)
}
