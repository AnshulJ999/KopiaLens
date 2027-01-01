//! When backups are due: cron lines as kopia reads them (it uses `hashicorp/cronexpr`), and kopia's choice
//! of the next time. All times are on this computer's clock.
//!
//! Five fields are minute, hour, day, month, and weekday; a sixth is the year, and with seven the first one
//! is the second.

use std::collections::BTreeSet;

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::Value;

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const SHORT: [(&str, &str); 6] = [
    ("@yearly", "0 0 0 1 1 * *"),
    ("@annually", "0 0 0 1 1 * *"),
    ("@monthly", "0 0 0 1 * * *"),
    ("@weekly", "0 0 0 * * 0 *"),
    ("@daily", "0 0 0 * * * *"),
    ("@hourly", "0 0 * * * * *"),
];

struct Kind {
    name: &'static str,
    first: u32,
    last: u32,
}

const SECOND: Kind = Kind { name: "second", first: 0, last: 59 };
const MINUTE: Kind = Kind { name: "minute", first: 0, last: 59 };
const HOUR: Kind = Kind { name: "hour", first: 0, last: 23 };
const DAY: Kind = Kind { name: "dom", first: 1, last: 31 };
const MONTH: Kind = Kind { name: "month", first: 1, last: 12 };
const WEEKDAY: Kind = Kind { name: "dow", first: 0, last: 6 };
const YEAR: Kind = Kind { name: "year", first: 1970, last: 2099 };

impl Kind {
    fn read(&self, text: &str) -> Option<u32> {
        let named = |names: &[&str]| names.iter().position(|n| n.eq_ignore_ascii_case(text) || text.len() == 3 && n[..3].eq_ignore_ascii_case(text)).map(|i| i as u32);
        let digits = if self.name == YEAR.name { 4..=4 } else { 1..=2 };
        let number = Some(text).filter(|t| digits.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit())).and_then(|t| t.parse::<u32>().ok());
        match self.name {
            // Seven is Sunday too
            "dow" => number.filter(|n| *n <= 7).map(|n| n % 7).or_else(|| named(&WEEKDAYS)),
            "month" => number.filter(|n| (1..=12).contains(n)).or_else(|| named(&MONTHS).map(|m| m + 1)),
            _ => number.filter(|n| (self.first..=self.last).contains(n)),
        }
    }

    /// The parts between commas. Whatever isn't a number or a range is left to the caller.
    fn parts<'a>(&self, text: &'a str) -> Result<Vec<(Part, &'a str)>, String> {
        let entries: Vec<&str> = text.split(',').filter(|e| !e.is_empty()).collect();
        if entries.is_empty() {
            return Err(format!("{} field: missing directive", self.name));
        }
        entries
            .into_iter()
            .map(|entry| {
                if matches!(entry, "*" | "?") {
                    return Ok((Part::All, entry));
                }
                if let Some(n) = self.read(entry) {
                    return Ok((Part::One(n), entry));
                }
                let (range, step) = entry.split_once('/').map_or((entry, None), |(r, s)| (r, Some(s)));
                let ends = match range.split_once('-') {
                    Some((a, b)) => self.read(a).zip(self.read(b)),
                    None if step.is_none() => None,
                    None if range == "*" => Some((self.first, self.last)),
                    None => self.read(range).map(|a| (a, self.last)),
                };
                let is_number = step.is_none_or(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
                let Some((from, to)) = ends.filter(|_| is_number) else { return Ok((Part::Other, entry)) };
                let step =
                    step.map_or(Ok(1), |s| s.parse::<u32>().ok().filter(|n| (1..=self.last).contains(n)).ok_or_else(|| format!("invalid interval {}", entry.to_lowercase())))?;
                Ok((Part::Span(from, to, step), entry))
            })
            .collect()
    }

    fn values(&self, text: &str) -> Result<Vec<u32>, String> {
        let mut out = BTreeSet::new();
        for (part, entry) in self.parts(text)? {
            match part {
                Part::All => return Ok((self.first..=self.last).collect()),
                Part::One(n) => {
                    out.insert(n);
                }
                Part::Span(from, to, step) => out.extend((from..=to).step_by(step as usize)),
                Part::Other => return Err(format!("syntax error in {} field: '{entry}'", self.name)),
            }
        }
        Ok(out.into_iter().collect())
    }
}

enum Part {
    All,
    One(u32),
    Span(u32, u32, u32),
    Other,
}

/// The days of the month a line names.
#[derive(Default)]
struct Days {
    any: bool,
    days: BTreeSet<u32>,
    last: bool,
    last_workday: bool,
    /// The workday closest to each of these.
    workdays: BTreeSet<u32>,
}

#[derive(Default)]
struct Weekdays {
    any: bool,
    days: BTreeSet<u32>,
    /// The nth of a weekday, as `(n - 1) * 7 + weekday`.
    nth: BTreeSet<u32>,
    last: BTreeSet<u32>,
}

pub struct Cron {
    seconds: Vec<u32>,
    minutes: Vec<u32>,
    hours: Vec<u32>,
    days: Days,
    months: Vec<u32>,
    weekdays: Weekdays,
    years: Vec<u32>,
}

/// A cron line up to its `#`.
pub fn without_comment(line: &str) -> &str {
    line.split('#').next().unwrap_or_default().trim()
}

impl Cron {
    pub fn new(line: &str) -> Result<Cron, String> {
        let line = SHORT.iter().fold(line.to_owned(), |l, (short, long)| l.replace(short, long));
        let mut fields: Vec<&str> = line.split_whitespace().take(7).collect();
        if fields.len() < 5 {
            return Err("missing field(s)".into());
        }
        let seconds = if fields.len() == 7 { SECOND.values(fields.remove(0))? } else { vec![0] };
        let (minutes, hours) = (MINUTE.values(fields[0])?, HOUR.values(fields[1])?);
        let days = days(fields[2])?;
        let months = MONTH.values(fields[3])?;
        let weekdays = weekdays(fields[4])?;
        let years = fields.get(5).map_or_else(|| Ok((YEAR.first..=YEAR.last).collect()), |f| YEAR.values(f))?;
        Ok(Cron { seconds, minutes, hours, days, months, weekdays, years })
    }

    fn days_in(&self, year: u32, month: u32) -> BTreeSet<u32> {
        let Ok(first) = Date::new(year as i16, month as i8, 1) else { return BTreeSet::new() };
        let last = first.days_in_month() as u32;
        if self.days.any && self.weekdays.any {
            return (1..=last).collect();
        }
        let first_weekday = first.weekday().to_sunday_zero_offset() as u32;
        let weekday = |day: u32| (first_weekday + day - 1) % 7;
        // Never into another month
        let workday = |day: u32| match weekday(day) {
            6 => {
                if day > 1 {
                    day - 1
                } else {
                    day + 2
                }
            }
            0 => {
                if day < last {
                    day + 1
                } else {
                    day - 2
                }
            }
            _ => day,
        };
        let mut out = BTreeSet::new();
        if !self.days.any {
            out.extend(self.days.last.then_some(last));
            out.extend(self.days.last_workday.then(|| workday(last)));
            out.extend(self.days.days.iter().copied().filter(|d| *d <= last));
            out.extend(self.days.workdays.iter().copied().filter(|d| *d <= last).map(workday));
        }
        if !self.weekdays.any {
            let first_of = |w: u32| 1 + (7 - first_weekday + w) % 7;
            for w in &self.weekdays.days {
                out.extend((first_of(*w)..=last).step_by(7));
            }
            out.extend(self.weekdays.nth.iter().map(|n| 7 * (n / 7) + first_of(n % 7)).filter(|d| *d <= last));
            for w in &self.weekdays.last {
                out.extend((last - 6..=last).find(|d| weekday(*d) == *w));
            }
        }
        out
    }

    /// The first fitting second after a moment.
    pub fn next(&self, after: DateTime) -> Option<DateTime> {
        let t = whole_second(after).checked_add(1.second()).ok()?;
        let now = (t.year() as u32, t.month() as u32, t.day() as u32, t.hour() as u32, t.minute() as u32, t.second() as u32);
        for year in self.years.iter().copied().filter(|y| *y >= now.0) {
            for month in self.months.iter().copied().filter(|m| (year, *m) >= (now.0, now.1)) {
                for day in self.days_in(year, month).into_iter().filter(|d| (year, month, *d) >= (now.0, now.1, now.2)) {
                    for hour in &self.hours {
                        for minute in &self.minutes {
                            if (year, month, day, *hour, *minute) < (now.0, now.1, now.2, now.3, now.4) {
                                continue;
                            }
                            if let Some(second) = self.seconds.iter().find(|s| (year, month, day, *hour, *minute, **s) >= now) {
                                return DateTime::new(year as i16, month as i8, day as i8, *hour as i8, *minute as i8, *second as i8, 0).ok();
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// The usual shapes in words.
    fn meaning(&self) -> String {
        let custom = "Custom schedule".to_owned();
        let (d, w) = (&self.days, &self.weekdays);
        let special = d.last || d.last_workday || !d.workdays.is_empty() || !w.nth.is_empty() || !w.last.is_empty();
        if self.seconds != [0] || self.years.len() < 130 || special || self.months.len() != 12 {
            return custom;
        }
        let [minute] = self.minutes[..] else { return custom };
        let when = match self.hours.len() {
            24 => format!("every hour at minute {minute}"),
            1..=6 => format!("at {}", self.hours.iter().map(|h| format!("{h:02}:{minute:02}")).collect::<Vec<_>>().join(", ")),
            _ => return custom,
        };
        match (d.any, w.any) {
            (true, true) if self.hours.len() == 24 => format!("E{}", &when[1..]),
            (true, true) => format!("Every day {when}"),
            (false, true) if d.days.len() == 1 => format!("Day {} of every month, {when}", d.days.first().copied().unwrap_or(1)),
            (true, false) if w.days.iter().copied().eq(1..=5) => format!("Weekdays, {when}"),
            (true, false) => format!("{}, {when}", w.days.iter().map(|d| WEEKDAYS[*d as usize % 7]).collect::<Vec<_>>().join(", ")),
            _ => custom,
        }
    }
}

fn days(text: &str) -> Result<Days, String> {
    let mut out = Days::default();
    for (part, entry) in DAY.parts(text)? {
        match part {
            Part::All => {
                out.days.extend(DAY.first..=DAY.last);
                out.any = true;
            }
            Part::One(n) => {
                out.days.insert(n);
            }
            Part::Span(from, to, step) => out.days.extend((from..=to).step_by(step as usize)),
            Part::Other => match entry.to_lowercase().as_str() {
                "l" => out.last = true,
                "lw" => out.last_workday = true,
                other => match other.strip_suffix('w').and_then(|n| DAY.read(n)) {
                    Some(day) => {
                        out.workdays.insert(day);
                    }
                    None => return Err(format!("syntax error in day-of-month field: '{entry}'")),
                },
            },
        }
    }
    Ok(out)
}

fn weekdays(text: &str) -> Result<Weekdays, String> {
    let mut out = Weekdays::default();
    for (part, entry) in WEEKDAY.parts(text)? {
        match part {
            Part::All => {
                out.days.extend(WEEKDAY.first..=WEEKDAY.last);
                out.any = true;
            }
            Part::One(n) => {
                out.days.insert(n);
            }
            // Up to Sunday means up to the end of the week
            Part::Span(from, to, step) => out.days.extend((from..=if to == 0 { 6 } else { to }).step_by(step as usize)),
            Part::Other => {
                let entry_lower = entry.to_lowercase();
                let nth =
                    entry_lower.split_once('#').and_then(|(day, n)| Some((WEEKDAY.read(day)?, n.parse::<u32>().ok().filter(|n| n.to_string().len() == 1 && (1..=5).contains(n))?)));
                if let Some(day) = entry_lower.strip_suffix('l').and_then(|d| WEEKDAY.read(d)) {
                    out.last.insert(day);
                } else if let Some((day, n)) = nth {
                    out.nth.insert((n - 1) * 7 + day);
                } else {
                    return Err(format!("syntax error in day-of-week field: '{entry}'"));
                }
            }
        }
    }
    Ok(out)
}

/// What a line means in words; empty when it isn't valid.
pub fn meaning(line: &str) -> String {
    Cron::new(without_comment(line)).map(|c| c.meaning()).unwrap_or_default()
}

pub fn next(line: &str, after: DateTime) -> Option<DateTime> {
    Cron::new(without_comment(line)).ok()?.next(after)
}

fn whole_second(t: DateTime) -> DateTime {
    t.with().subsec_nanosecond(0).build().unwrap_or(t)
}

// ---- a policy's schedule

fn next_time_of_day(schedule: &Value, now: DateTime) -> Option<DateTime> {
    let times = schedule["timeOfDay"].as_array()?;
    let at = |t: &Value| {
        let part = |name: &str| t[name].as_i64().and_then(|n| i8::try_from(n).ok()).unwrap_or(0);
        let today = now.date().to_datetime(jiff::civil::Time::new(part("hour"), part("min"), 0, 0).ok()?);
        if now > today { today.checked_add(1.day()).ok() } else { Some(today) }
    };
    times.iter().filter_map(at).min()
}

fn next_cron(schedule: &Value, now: DateTime) -> Option<DateTime> {
    schedule["cron"].as_array()?.iter().filter_map(|line| next(line.as_str()?, now)).min()
}

/// The first full interval after the last backup, counted from year one as kopia does.
fn next_interval(seconds: i64, last: DateTime) -> Option<DateTime> {
    const FROM_YEAR_ONE: i64 = 62_135_596_800;
    let here = TimeZone::system();
    let due = here.to_timestamp(last.checked_add(seconds.seconds()).ok()?).ok()?.as_second() + FROM_YEAR_ONE;
    Some(here.to_datetime(Timestamp::from_second(due - due.rem_euclid(seconds) - FROM_YEAR_ONE).ok()?))
}

/// When kopia would back up next, after a backup at `last`.
pub fn next_backup(schedule: &Value, last: DateTime, now: DateTime) -> Option<DateTime> {
    if schedule["manual"].as_bool() == Some(true) {
        return None;
    }
    let every = schedule["intervalSeconds"].as_i64().filter(|n| *n > 0);
    let due = every.and_then(|n| next_interval(n, last)).map(|t| t.max(now));
    let next = [due, next_time_of_day(schedule, now), next_cron(schedule, now)].into_iter().flatten().min()?;
    if schedule["runMissed"].as_bool() == Some(true) {
        let after = last.checked_add(1.second()).ok()?;
        let missed = [next_time_of_day(schedule, after), next_cron(schedule, after)].into_iter().flatten().min().map(|t| t.min(next));
        if missed.is_some_and(|t| t < now) && now.checked_add(30.minutes()).is_ok_and(|soon| next > soon) {
            return Some(now);
        }
    }
    Some(next)
}

/// The next backup, never in the past, and the last turn when it went by without one.
pub fn next_and_missed(schedule: &Value, last: DateTime, now: DateTime) -> (Option<DateTime>, Option<DateTime>) {
    let Some(next) = next_backup(schedule, last, now) else { return (None, None) };
    if next > now {
        return (Some(next), None);
    }
    let second = |t: DateTime| t.checked_add(1.second()).unwrap_or(t);
    let mut plain = schedule.clone();
    plain["runMissed"] = Value::Bool(false);
    let turn = next_backup(&plain, last, second(last)).unwrap_or(next).min(next);
    (next_backup(schedule, now, second(now)), Some(turn))
}

/// The next few times, each as if the one before had run.
pub fn next_backups(schedule: &Value, last: Option<DateTime>, now: DateTime, count: usize) -> Vec<DateTime> {
    let mut out: Vec<DateTime> = vec![];
    let (mut last, mut at) = (last.unwrap_or(now), now);
    while out.len() < count {
        let Some(t) = next_backup(schedule, last, at).filter(|t| out.last().is_none_or(|before| t > before)) else { break };
        out.push(t);
        last = t;
        let Ok(later) = t.checked_add(1.second()) else { break };
        at = later;
    }
    out
}
