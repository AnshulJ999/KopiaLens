//! The Dashboard's table: every source with its space, its files, and its next backup.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::Instant;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use kopialens_index::column::NONE;
use kopialens_index::index::Index;
use kopialens_index::reach::{Reached, given};
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::cron::{next_and_missed, next_backup};
use crate::layers::who;
use crate::listing::{Listing, Snapshot, last_whole, stopped};
use crate::panels::check_kopia;
use crate::policies::local_time;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::snapshots::listed_in;
use crate::{Answer, App, Shared, sent, times};

/// A missed backup counts as overdue after this many microseconds.
const GRACE: i64 = 15 * 60 * 1_000_000;
/// Seconds between two looks for backups another app made, while a page shows them: where the repository's files tell, and
/// where only kopia can.
const LOOKS: (f64, f64) = (300.0, 1800.0);
/// And before it is said that one is late.
const LOOK_WHEN_LATE: f64 = 60.0;
/// Below this many bytes a ratio says nothing.
const TINY: u64 = 1_000_000;

pub async fn sources(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, is_asked_anew) = (q.needed("repo"), q.yes("force"));
    q.checked()?;
    check_kopia(&app, &repo)?;
    if is_asked_anew {
        app.forget_listing(&repo);
    }
    sent(json!({"sources": app.listing(&repo)?.keys()}))
}

fn as_moment(t: DateTime) -> Option<i64> {
    TimeZone::system().to_timestamp(t).ok().map(|t| t.as_microsecond())
}

/// When a source is backed up next, and whether its last turn passed without a backup.
struct Due {
    next: Option<DateTime>,
    missed: Option<DateTime>,
    /// Its computer was backed up after that, so this source had nothing new.
    is_quiet: bool,
    is_overdue: bool,
}

/// A source's space, its files now, and all its files.
type Space = (u64, u64, u64, u64, u64);

/// `packed`, given back alone, the newest snapshot's, files now, and files ever, by source; and everything together.
fn space(index: &Index, lists: &[(usize, Vec<usize>)]) -> Result<(HashMap<String, Space>, u64), Refusal> {
    use rayon::prelude::*;
    let figures = index.figures(lists)?;
    let count = index.sources.len();
    let files = (0..index.rows.name.len())
        .into_par_iter()
        .with_min_len(65_536)
        .fold(
            || vec![(0u64, 0u64); count],
            |mut sums, row| {
                let sum = &mut sums[index.rows.source.get(row) as usize];
                sum.0 += (index.rows.latest[row] != 0) as u64;
                sum.1 += 1;
                sums
            },
        )
        .reduce(|| vec![(0, 0); count], |a, b| a.iter().zip(b).map(|(a, b)| (a.0 + b.0, a.1 + b.1)).collect());
    let held: Vec<usize> = lists.iter().flat_map(|l| &l.1).copied().filter(|s| index.snapshots.root[*s] != NONE).collect();
    let all = given(index, &Reached::by(index, &held)?, None, |_| true)?.freed;
    let by_source = lists.iter().zip(figures).map(|((s, _), f)| (index.sources[*s].key.clone(), (f.packed, f.alone, f.newest, files[*s].0, files[*s].1))).collect();
    Ok((by_source, all))
}

/// When a source's last backup that came to its end did so.
fn last_moment(snapshots: &[Snapshot]) -> Option<i64> {
    last_whole(snapshots).and_then(|s| times::read(s.ended()))
}

/// When each source's next backup is due, and which didn't come.
struct Plans<'a> {
    app: &'a App,
    policies: &'a HashMap<String, Value>,
    /// The newest snapshot of each user and computer.
    newest: HashMap<&'a str, i64>,
    now: DateTime,
    /// The same in microseconds since 1970.
    moment: i64,
}

impl<'a> Plans<'a> {
    /// `at`: the moment they are worked out for, in seconds since 1970.
    fn new(app: &'a App, listing: &'a Listing, policies: &'a HashMap<String, Value>, at: f64) -> Option<Self> {
        let moment = (at * 1e6) as i64;
        let now = local_time(app, Some(moment))?;
        let mut newest: HashMap<&str, i64> = HashMap::new();
        for (key, snapshots) in &listing.sources {
            let at = newest.entry(who(key)).or_insert(i64::MIN);
            *at = (*at).max(last_moment(snapshots).unwrap_or(i64::MIN));
        }
        Some(Plans { app, policies, newest, now, moment })
    }

    fn due(&self, key: &str, snapshots: &[Snapshot]) -> Due {
        let (nothing, now) = (Value::Null, self.now);
        let schedule = self.policies.get(key).and_then(|p| p.get("scheduling")).unwrap_or(&nothing);
        // One that never came to its end has been waited for since the first try
        let last = last_whole(snapshots).or(snapshots.first()).and_then(|s| s.started).and_then(|t| local_time(self.app, Some(t))).unwrap_or(now);
        let (next, slot) = next_and_missed(schedule, last, now);
        let slot = slot.and_then(|s| Some((s, as_moment(s)?)));
        let missed = slot.filter(|(_, at)| last_moment(snapshots).is_none_or(|l| l < *at) && next_backup(schedule, now, now).is_some());
        let was_tried = |at: i64| snapshots.iter().any(|s| !s.is_whole() && times::read(s.ended()).is_some_and(|t| t >= at));
        let is_quiet = missed.is_some_and(|(_, at)| self.newest.get(who(key)).is_some_and(|n| *n >= at) && !was_tried(at));
        Due { next, missed: missed.map(|m| m.0), is_quiet, is_overdue: !is_quiet && missed.is_some_and(|(_, at)| at < self.moment - GRACE) }
    }
}

/// What the list of snapshots tells about backups another app runs: the newest, who made it, and whether one is overdue.
/// From memory, as pages ask for this all the time. A list that grows old is read again behind the answer.
pub fn evidence(app: &App, repo: &Repo) -> Value {
    let Some((listing, true_at)) = app.dated_listing(repo) else { return json!({}) };
    let newest = listing.sources.iter().filter_map(|(key, s)| Some((last_whole(s)?.ended(), who(key)))).max();
    let policies = crate::policies::known_to_apply(app, repo, &listing);
    let is_late = |at: f64| Plans::new(app, &listing, &policies, at).is_some_and(|plans| listing.sources.iter().any(|(key, snapshots)| plans.due(key, snapshots).is_overdue));
    let is_overdue = is_late(true_at);
    let every = match () {
        () if !is_overdue && is_late(app.now()) => LOOK_WHEN_LATE,
        () if app.kopia.touches.can_tell(repo) => LOOKS.0,
        () => LOOKS.1,
    };
    app.follow_others(repo, every);
    json!({"known": true, "last_snapshot": newest.map(|n| n.0), "by": newest.map_or("", |n| n.1), "overdue": is_overdue})
}

pub async fn dashboard(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let _ = q.yes("refresh");
    q.checked()?;
    check_kopia(&app, &repo)?;
    let start = Instant::now();
    app.listing(&repo)?;
    let (listing, true_at) = app.dated_listing(&app.repo(&repo)?).ok_or_else(|| Refusal::failed("the snapshots aren't known"))?;
    let policies = crate::policies::applied_to_all(&app, &repo)?;

    let asks = listing.clone();
    let (by_source, everything) = app
        .ask(&repo, move |index, _| {
            let keys: Vec<String> = asks.keys().into_iter().map(str::to_owned).collect();
            space(index, &listed_in(index, &asks, &keys)?)
        })
        .await?;

    // A backup that was going on when the list was read isn't one that stopped too early
    let read_at = (true_at * 1e6) as i64;
    let plans = |at: f64| Plans::new(&app, &listing, &policies, at).ok_or_else(|| Refusal::failed("the clock can't be read"));
    let (now, known) = (plans(app.now())?, plans(true_at)?);
    // A backup that seems late now can have been made since the list was read. The page asks again until that is known
    let is_open = listing.sources.iter().any(|(key, snapshots)| now.due(key, snapshots).is_overdue && !known.due(key, snapshots).is_overdue);
    let ratio = |a: u64, b: u64, ok: bool| if ok { json!(a as f64 / b as f64) } else { json!(0) };
    let shown = |t: Option<DateTime>| t.map(times::clock);

    let mut lines: Vec<(&String, &Vec<Snapshot>, Space)> =
        listing.sources.iter().map(|(key, snapshots)| (key, snapshots, by_source.get(key).copied().unwrap_or_default())).collect();
    lines.sort_by(|a, b| b.2.0.cmp(&a.2.0).then_with(|| a.0.cmp(b.0)));
    let rows: Vec<Value> = lines
        .into_iter()
        .enumerate()
        .map(|(rank, (key, snapshots, (packed, alone, latest, files_now, files_ever)))| {
            let sum: u64 = snapshots.iter().map(|s| s.size).sum();
            let days: Vec<&str> = snapshots.iter().filter(|s| !s.start.is_empty()).map(|s| s.start.get(..10).unwrap_or(&s.start)).collect();
            let (next, due) = (now.due(key, snapshots).next, known.due(key, snapshots));
            json!({
                "rank": rank,
                "source": key,
                "snaps": snapshots.len(),
                "logical_latest": snapshots.last().map_or(0, |s| s.size),
                "logical_sum": sum,
                "physical": packed,
                "physical_latest": latest,
                "accum": ratio(packed, latest, latest > TINY),
                "repo_pct": ratio(100 * packed, everything, everything > 0),
                "freeable": alone,
                "dedup": ratio(sum, packed, packed > 0),
                "pins": snapshots.iter().filter(|s| s.is_pinned()).count(),
                "first": days.first().unwrap_or(&"?"),
                "last": days.last().unwrap_or(&"?"),
                "first_time": snapshots.first().map(|s| s.start.as_str()).unwrap_or_default(),
                "last_time": snapshots.last().map(Snapshot::ended).unwrap_or_default(),
                "stopped": stopped(snapshots, read_at).map(|s| s.shown()),
                "next_snapshot": shown(next),
                "status": null,
                "files_latest": files_now,
                "files_distinct": files_ever,
                "missed_at": shown(due.missed),
                "quiet": due.is_quiet,
                "overdue": due.is_overdue,
            })
        })
        .collect();
    // Tells the page whether anything it shows could have changed
    let mut mark = app.disguise.build_hasher();
    listing.sources.iter().flat_map(|(_, s)| s).for_each(|s| mark.write(s.id.as_bytes()));
    let mark: u64 = <RandomState as BuildHasher>::Hasher::finish(&mark);
    let mut out = json!({
        "rows": rows,
        "elapsed": start.elapsed().as_secs_f64(),
        "union_total": everything,
        "cached": false,
        "hash": format!("{mark:016x}"),
        "computed_at": app.now(),
    });
    if is_open {
        out["stale"] = json!(true);
    }
    sent(out)
}
