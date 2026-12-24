//! Churn: what brought new data in, by source, folder, and type of file.

use std::collections::{BTreeSet, HashMap};

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use kopialens_index::churn::{Grown, Now, now, since};
use kopialens_index::index::Index;
use kopialens_index::scope::Scope;
use kopialens_index::source::{PathRules, Source};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::listing::Listing;
use crate::panels::check_kopia;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent};

/// Lines per table at most.
const LINES: usize = 2000;

#[derive(Serialize, Clone)]
struct Line {
    #[serde(flatten)]
    key: Map<String, Value>,
    bytes: u64,
    versions: u64,
    files: u64,
    logical: u64,
    size_now: u64,
    physical_latest: u64,
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// The moment some days ago, on this computer's clock: as a number, and as a person writes it.
pub fn days_ago(app: &App, days: i64) -> (i64, String) {
    let now = Timestamp::from_microsecond((app.now() * 1e6) as i64).unwrap_or(Timestamp::UNIX_EPOCH);
    let here = TimeZone::system();
    let then = here.to_datetime(now).checked_sub(days.clamp(0, 100_000).days()).unwrap_or_else(|_| here.to_datetime(now));
    let text = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", then.year(), then.month(), then.day(), then.hour(), then.minute(), then.second());
    (here.to_timestamp(then).map_or(0, |t| t.as_microsecond()), text)
}

pub async fn churn(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let (days, depth, limit) = (q.whole("days", 30).max(1), q.whole("depth", 4).clamp(1, 20) as u32, q.whole("limit", 400).clamp(1, LINES as i64) as usize);
    let _ = q.yes("refresh");
    q.checked()?;
    check_kopia(&app, &repo)?;
    let (moment, cutoff) = days_ago(&app, days);
    let start = std::time::Instant::now();
    let (listing, rules) = (app.listing(&repo)?, app.repos.list().rules.clone());
    let mut out = app
        .ask(&repo, move |index, stop| {
            let churn = since(index, &Scope::top(index), moment, depth, stop)?;
            let held = now(index, depth, stop)?;
            let packed = crate::snapshots::packed_by_source(index, &listing)?;
            let mut total = Grown::default();
            let mut by_source: HashMap<u32, Grown> = HashMap::new();
            let mut by_folder: HashMap<u32, (Grown, BTreeSet<&str>)> = HashMap::new();
            let mut by_extension: HashMap<u32, Grown> = HashMap::new();
            // The largest part of each source: "C: grows, and most of it is Chrome"
            let mut largest: HashMap<u32, (u64, u32)> = HashMap::new();
            for p in &churn.parts {
                total.join(&p.grown);
                by_source.entry(p.source).or_default().join(&p.grown);
                by_extension.entry(p.extension).or_default().join(&p.grown);
                let folder = by_folder.entry(p.folder).or_default();
                folder.0.join(&p.grown);
                folder.1.insert(&index.sources[p.source as usize].key);
                let top = largest.entry(p.source).or_insert((p.grown.packed, p.folder));
                if p.grown.packed > top.0 || p.grown.packed == top.0 && p.folder != top.1 && index.shown_path(p.folder) < index.shown_path(top.1) {
                    *top = (p.grown.packed, p.folder);
                }
            }
            let inside = nested(&listing, index, &rules);
            let sources = lines(limit, by_source.into_iter().map(|(s, g)| (index.sources[s as usize].key.clone(), g, held.sources.get(&s).copied(), s)), "source", |key, s| {
                let (bytes, folder) = largest[&s];
                pairs([
                    ("top_folder", json!(index.shown_path(folder))),
                    ("top_folder_bytes", json!(bytes)),
                    ("nested_in", json!(inside.get(key))),
                    ("physical_all", json!(packed.get(key))),
                ])
            });
            let folders = lines(limit, by_folder.iter().map(|(f, (g, _))| (index.shown_path(*f), *g, held.folders.get(f).copied(), *f)), "folder", |_, f| {
                let of = &by_folder[&f].1;
                pairs([("sources", json!(of)), ("source_count", json!(of.len()))])
            });
            let all = &index.extensions().all;
            let types = lines(limit, by_extension.into_iter().map(|(e, g)| (all[e as usize].clone(), g, held.extensions.get(&e).copied(), e)), "ext", |_, _| Map::new());
            Ok(json!({
                "total_bytes": total.packed,
                "total_bytes_deduped": churn.distinct,
                "total_files": total.files,
                "total_versions": total.versions,
                "group_count": churn.parts.len(),
                "by_source": sources,
                "by_folder": folders,
                "by_ext": types,
            }))
        })
        .await?;
    for (field, value) in [
        ("repo", json!(repo)),
        ("days", json!(days)),
        ("depth", json!(depth)),
        ("cutoff", json!(cutoff)),
        ("computed_at", json!(app.now())),
        ("elapsed", json!(start.elapsed().as_secs_f64())),
        ("cached", json!(false)),
    ] {
        out[field] = value;
    }
    sent(out)
}

fn pairs<const N: usize>(of: [(&str, Value); N]) -> Map<String, Value> {
    of.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// The largest first, equal ones by name.
fn lines(limit: usize, all: impl Iterator<Item = (String, Grown, Option<Now>, u32)>, name: &str, mut more: impl FnMut(&str, u32) -> Map<String, Value>) -> Vec<Line> {
    let mut all: Vec<_> = all.collect();
    all.sort_by(|a, b| b.1.packed.cmp(&a.1.packed).then_with(|| a.0.cmp(&b.0)));
    all.truncate(limit);
    all.into_iter()
        .map(|(key, g, now, number)| {
            let (size, packed) = now.unwrap_or_default();
            let more = more(&key, number);
            Line { key: pairs([(name, json!(key))]), bytes: g.packed, versions: g.versions, files: g.files, logical: g.size, size_now: size, physical_latest: packed, more }
        })
        .collect()
}

/// The closest other source that contains each source: what is new in it shows in both.
fn nested(listing: &Listing, index: &Index, rules: &HashMap<String, PathRules>) -> HashMap<String, String> {
    let keys: BTreeSet<String> = listing.sources.iter().map(|(k, _)| k.clone()).chain(index.sources.iter().map(|s| s.key.clone())).collect();
    let all: Vec<(Source, String)> = keys
        .iter()
        .map(|k| {
            let s = Source::new(k, rules);
            let path = s.root.trim_end_matches(s.separator);
            let path = if s.case_sensitive { path.to_owned() } else { path.to_lowercase() };
            (s, path)
        })
        .collect();
    let mut out = HashMap::new();
    for (s, path) in &all {
        let around = all.iter().filter(|(o, outer)| {
            o.key != s.key && outer != path && o.separator == s.separator && path.strip_prefix(outer.as_str()).is_some_and(|rest| rest.starts_with(s.separator))
        });
        // Of several with the same path the first one in alphabetical order
        let mut best: Option<&(Source, String)> = None;
        for one in around {
            if best.is_none_or(|b| one.1.len() > b.1.len()) {
                best = Some(one);
            }
        }
        if let Some((o, _)) = best {
            out.insert(s.key.clone(), o.key.clone());
        }
    }
    out
}

/// New data of a folder and everything below it in the last days.
pub fn of_folder(app: &App, days: i64) -> impl Fn(&Index, &Scope, &std::sync::atomic::AtomicBool) -> Result<Value, Refusal> + use<> {
    let (moment, _) = days_ago(app, days);
    move |index, scope, stop| {
        let mut total = Grown::default();
        since(index, scope, moment, 1, stop)?.parts.iter().for_each(|p| total.join(&p.grown));
        Ok(json!({"bytes": total.packed, "files": total.files, "versions": total.versions, "days": days}))
    }
}
