//! Moments as text, and text as moments. The index counts microseconds since 1970 in UTC; a file's own
//! time is in nanoseconds.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

fn utc(micros: i64) -> DateTime {
    Timestamp::from_microsecond(micros).map_or(DateTime::constant(1970, 1, 1, 0, 0, 0, 0), |t| TimeZone::UTC.to_datetime(t))
}

fn written(micros: i64, between: char) -> String {
    let t = utc(micros);
    let mut out = format!("{:04}-{:02}-{:02}{between}{:02}:{:02}:{:02}", t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second());
    let rest = micros.rem_euclid(1_000_000);
    if rest != 0 {
        out.push_str(&format!(".{rest:06}"));
    }
    out
}

/// `2026-01-02T03:04:05`, with a fraction only when there is one.
pub fn iso(micros: i64) -> String {
    written(micros, 'T')
}

/// The same with a blank between day and time.
pub fn plain(micros: i64) -> String {
    written(micros, ' ')
}

/// A file's time as kopia writes it: `2026-01-02T03:04:05.1234567Z`.
pub fn kopia(nanos: i64) -> String {
    let t = utc(nanos.div_euclid(1000));
    let mut out = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second());
    let rest = nanos.rem_euclid(1_000_000_000);
    if rest != 0 {
        out.push('.');
        out.push_str(format!("{rest:09}").trim_end_matches('0'));
    }
    out.push('Z');
    out
}

/// A day, or a day and a time, with or without an offset from UTC. In microseconds.
pub fn read(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(t) = text.parse::<Timestamp>() {
        return Some(t.as_microsecond());
    }
    let at = text.parse::<DateTime>().ok().or_else(|| text.parse::<Date>().ok().map(|d| d.at(0, 0, 0, 0)))?;
    Some(TimeZone::UTC.to_timestamp(at).ok()?.as_microsecond())
}

/// The first and the last moment of the seven days that end with this one, on this computer's clock.
pub fn week_ending(day: &str) -> Option<(i64, i64)> {
    let last: Date = day.parse().ok()?;
    let first = last.checked_sub(6.days()).ok()?;
    let here = TimeZone::system();
    let at = |d: DateTime| here.to_timestamp(d).ok().map(|t| t.as_microsecond());
    Some((at(first.at(0, 0, 0, 0))?, at(last.at(23, 59, 59, 0))?))
}
