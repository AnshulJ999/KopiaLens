//! Moments as text, and text as moments. The index counts microseconds since 1970 in UTC; a file's own
//! time is in nanoseconds. Text that leaves the server names its zone, except for a time on this computer's clock.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

fn utc(micros: i64) -> DateTime {
    Timestamp::from_microsecond(micros).map_or(DateTime::constant(1970, 1, 1, 0, 0, 0, 0), |t| TimeZone::UTC.to_datetime(t))
}

/// `2026-01-02T03:04:05Z`, with a fraction only when there is one.
pub fn iso(micros: i64) -> String {
    clock(utc(micros)) + "Z"
}

/// A time on a clock the reader shares: `2026-01-02T03:04:05`, with a fraction only when there is one.
pub fn clock(t: DateTime) -> String {
    let mut out = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second());
    let rest = t.subsec_nanosecond() / 1000;
    if rest != 0 {
        out.push_str(&format!(".{rest:06}"));
    }
    out
}

/// `2026-01-02 03:04:05` in UTC, as kopia's own output has it.
pub fn plain(micros: i64) -> String {
    utc(micros).strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// `2026-01-02 03:04:05` on this computer's clock, for people and their spreadsheets.
pub fn here(micros: i64) -> String {
    TimeZone::system().to_datetime(Timestamp::from_microsecond(micros).unwrap_or_default()).strftime("%Y-%m-%d %H:%M:%S").to_string()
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

fn on_this_clock(t: DateTime) -> Option<i64> {
    TimeZone::system().to_timestamp(t).ok().map(|t| t.as_microsecond())
}

/// A day, or a day and a time. Without a zone it is on this computer's clock. In microseconds.
pub fn read(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(t) = text.parse::<Timestamp>() {
        return Some(t.as_microsecond());
    }
    on_this_clock(text.parse::<DateTime>().ok().or_else(|| text.parse::<Date>().ok().map(|d| d.at(0, 0, 0, 0)))?)
}

/// The same for the end of a range: a day counts whole.
pub fn read_end(text: &str) -> Option<i64> {
    let day = text.trim().parse::<Date>().ok().filter(|_| text.trim().len() == 10);
    day.map_or_else(|| read(text), |d| on_this_clock(d.at(23, 59, 59, 999_999_999)))
}

/// The day of a moment on this computer's clock.
pub fn day_here(text: &str) -> Option<String> {
    Some(here(read(text)?).chars().take(10).collect())
}

/// The first and the last moment of the seven days that end with this one, on this computer's clock.
pub fn week_ending(day: &str) -> Option<(i64, i64)> {
    let last: Date = day.parse().ok()?;
    let first = last.checked_sub(6.days()).ok()?;
    Some((on_this_clock(first.at(0, 0, 0, 0))?, on_this_clock(last.at(23, 59, 59, 0))?))
}
