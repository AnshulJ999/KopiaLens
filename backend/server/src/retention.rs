//! Which snapshots a retention policy keeps, by kopia's own rules (its `retention_policy.go`).
//!
//! A snapshot is kept when one of the six counts still has room for it and it isn't older than that count's
//! cutoff, measured from the newest complete snapshot. Pinned ones always stay, and a policy of all zeros
//! keeps everything.

use std::collections::{HashMap, HashSet};

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::Serialize;
use serde_json::{Value, json};

use crate::asked::Body;
use crate::listing::{Listing, Snapshot};
use crate::policy::Defined;

const HOUR: i64 = 3_600_000_000;
/// Snapshots that were cut short stay for a while: those younger than this, and the three newest.
const YOUNG: i64 = 4 * HOUR;
const FEWEST: usize = 3;

pub const KEEPS_ALL: &str = "All retention counts are 0. kopia keeps every snapshot, so nothing gets deleted.";

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Policy {
    pub latest: i64,
    pub hourly: i64,
    pub daily: i64,
    pub weekly: i64,
    pub monthly: i64,
    pub annual: i64,
}

/// Counts to try. One that is left out stays as it is in force, since kopia inherits each by itself.
#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Tried {
    latest: Option<i64>,
    hourly: Option<i64>,
    daily: Option<i64>,
    weekly: Option<i64>,
    monthly: Option<i64>,
    annual: Option<i64>,
}

impl Tried {
    pub fn asked(b: &mut Body) -> Tried {
        let counts = b.value.get("policy").cloned().unwrap_or_default();
        let count = |name: &str| counts.get(name).and_then(serde_json::Value::as_i64).map(|n| n.max(0));
        Tried { latest: count("latest"), hourly: count("hourly"), daily: count("daily"), weekly: count("weekly"), monthly: count("monthly"), annual: count("annual") }
    }

    /// All six are given, and nothing is to be kept by them, which means everything to kopia.
    pub fn is_all_zero(&self) -> bool {
        [self.latest, self.hourly, self.daily, self.weekly, self.monthly, self.annual].iter().all(|n| *n == Some(0))
    }

    pub fn over(&self, base: Policy) -> Policy {
        Policy {
            latest: self.latest.unwrap_or(base.latest),
            hourly: self.hourly.unwrap_or(base.hourly),
            daily: self.daily.unwrap_or(base.daily),
            weekly: self.weekly.unwrap_or(base.weekly),
            monthly: self.monthly.unwrap_or(base.monthly),
            annual: self.annual.unwrap_or(base.annual),
        }
    }
}

impl Policy {
    pub fn keeps_all(&self) -> bool {
        [self.latest, self.hourly, self.daily, self.weekly, self.monthly, self.annual].iter().all(|n| *n == 0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Count {
    Latest,
    Annual,
    Monthly,
    Weekly,
    Daily,
    Hourly,
}

impl Count {
    fn name(self) -> &'static str {
        match self {
            Count::Latest => "latest",
            Count::Annual => "annual",
            Count::Monthly => "monthly",
            Count::Weekly => "weekly",
            Count::Daily => "daily",
            Count::Hourly => "hourly",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Count::Latest => 1,
            Count::Hourly => 2,
            Count::Daily => 3,
            Count::Weekly => 4,
            Count::Monthly => 5,
            Count::Annual => 6,
        }
    }
}

/// The order kopia looks at the counts in. They share one list of periods, so the order matters: the first
/// week of a year and its January are both called "2026-01".
const ORDER: [Count; 6] = [Count::Latest, Count::Annual, Count::Monthly, Count::Weekly, Count::Daily, Count::Hourly];

/// Ids that stay, with the reasons kopia gives.
pub struct Kept {
    pub ids: HashSet<String>,
    pub reasons: HashMap<String, Vec<String>>,
}

pub fn kept(snapshots: &[Snapshot], policy: &Policy) -> Kept {
    let mut order: Vec<&Snapshot> = snapshots.iter().collect();
    order.sort_by(|a, b| (&b.start, &b.end).cmp(&(&a.start, &a.end)));

    let mut reasons: HashMap<String, Vec<(u8, String)>> = HashMap::new();
    for s in order.iter().filter(|s| s.is_pinned()) {
        reasons.entry(s.id.clone()).or_default().push((0, "pinned".into()));
    }
    let newest = order.iter().filter(|s| s.incomplete.is_empty()).filter_map(|s| s.started).max();
    let newest_any = order.iter().filter_map(|s| s.started).max();
    let limit = |c: Count| match c {
        Count::Latest if policy.keeps_all() => i64::MAX,
        Count::Latest => policy.latest,
        Count::Annual => policy.annual,
        Count::Monthly => policy.monthly,
        Count::Weekly => policy.weekly,
        Count::Daily => policy.daily,
        Count::Hourly => policy.hourly,
    };
    let cutoff: HashMap<Count, Option<i64>> = ORDER.iter().map(|c| (*c, newest.and_then(|t| oldest(*c, t, limit(*c))))).collect();

    let mut periods: HashSet<String> = HashSet::new();
    let mut taken: HashMap<Count, i64> = HashMap::new();
    for (i, s) in order.iter().enumerate() {
        let Some(at) = s.started.filter(|_| s.incomplete.is_empty()) else { continue };
        for count in ORDER {
            if limit(count) <= 0 || cutoff[&count].is_some_and(|c| at < c) {
                continue;
            }
            let period = period(count, at, i);
            let taken = taken.entry(count).or_default();
            if *taken >= limit(count) || !periods.insert(period) {
                continue;
            }
            *taken += 1;
            reasons.entry(s.id.clone()).or_default().push((count.rank(), format!("{}-{taken}", count.name())));
        }
    }
    if let Some(newest) = newest_any {
        for (i, s) in order.iter().enumerate() {
            match s.started.filter(|_| !s.incomplete.is_empty()) {
                Some(at) if newest - at < YOUNG || i < FEWEST => reasons.entry(s.id.clone()).or_default().push((99, "incomplete".into())),
                _ => break,
            }
        }
    }
    let reasons: HashMap<String, Vec<String>> = reasons
        .into_iter()
        .map(|(id, mut why)| {
            why.sort_by_key(|w| w.0);
            (id, why.into_iter().map(|w| w.1).collect())
        })
        .collect();
    Kept { ids: reasons.keys().cloned().collect(), reasons }
}

/// Which snapshots this keeps, compared with the reasons kopia itself gives in its list, for every source. That they
/// agree is what every preview of a retention change rests on.
pub fn compare(listing: &Listing, defined: &Defined) -> Value {
    let (mut checked, mut mismatches) = (0, vec![]);
    for source in listing.keys() {
        let snapshots = listing.get(source).unwrap_or_default();
        if snapshots.is_empty() {
            continue;
        }
        let ours = kept(snapshots, &crate::policy::all_counts(&crate::policy::applied(defined, source, None).policy)).ids;
        let theirs: HashSet<String> = snapshots.iter().filter(|s| !s.retention.is_empty() || s.is_pinned()).map(|s| s.id.clone()).collect();
        checked += 1;
        if ours != theirs {
            let mut dropped: Vec<&String> = theirs.difference(&ours).collect();
            let mut added: Vec<&String> = ours.difference(&theirs).collect();
            dropped.sort_unstable();
            added.sort_unstable();
            mismatches.push(json!({
                "source": source, "snapshots": snapshots.len(), "ours_keeps": ours.len(), "kopia_keeps": theirs.len(), "we_drop": dropped.len(), "we_keep": added.len(),
                "sample": dropped.iter().chain(&added).take(3).collect::<Vec<_>>(),
            }));
        }
    }
    json!({"ts": kopialens_state::now(), "checked": checked, "mismatches": mismatches, "failed": []})
}

fn utc(micros: i64) -> Option<DateTime> {
    Some(TimeZone::UTC.to_datetime(Timestamp::from_microsecond(micros).ok()?))
}

/// The oldest moment a count still reaches. `None`: any.
fn oldest(count: Count, newest: i64, n: i64) -> Option<i64> {
    let days = |n: i64| Some(newest - n.saturating_mul(24 * HOUR));
    match count {
        Count::Latest => None,
        Count::Hourly => Some(newest - n.saturating_mul(HOUR)),
        Count::Daily => days(n),
        Count::Weekly => days(n.saturating_mul(7)),
        Count::Monthly => back(newest, n),
        Count::Annual => back(newest, n.saturating_mul(12)),
    }
}

/// Some months back, where a day that month doesn't have runs on into the next: a month before 31 March is
/// 2 or 3 March.
fn back(from: i64, months: i64) -> Option<i64> {
    let t = utc(from)?;
    let month = t.year() as i64 * 12 + t.month() as i64 - 1 - months;
    let first = Date::new(i16::try_from(month.div_euclid(12)).ok()?, month.rem_euclid(12) as i8 + 1, 1).ok()?;
    let day = first.checked_add((t.day() as i64 - 1).days()).ok()?;
    Some(TimeZone::UTC.to_timestamp(day.to_datetime(t.time())).ok()?.as_microsecond())
}

fn period(count: Count, at: i64, place: usize) -> String {
    let Some(t) = utc(at) else { return place.to_string() };
    match count {
        Count::Latest => place.to_string(),
        Count::Annual => format!("{:04}", t.year()),
        Count::Monthly => format!("{:04}-{:02}", t.year(), t.month()),
        // Only weeks are counted on the computer's own clock
        Count::Weekly => {
            let week = Timestamp::from_microsecond(at).map(|t| TimeZone::system().to_datetime(t).date().iso_week_date());
            week.map_or_else(|_| place.to_string(), |w| format!("{:04}-{:02}", w.year(), w.week()))
        }
        Count::Daily => format!("{:04}-{:02}-{:02}", t.year(), t.month(), t.day()),
        Count::Hourly => format!("{:04}-{:02}-{:02} {:02}", t.year(), t.month(), t.day(), t.hour()),
    }
}
