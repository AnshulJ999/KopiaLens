//! What kopia tells about a repository as a whole: its settings, what it stores, its maintenance, and what is wrong
//! with it. Asking takes several kopia commands, so the last answer is kept, also over a restart.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use fancy_regex::{Captures, Regex};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use kopialens_index::index::Index;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::coexist::{self, identity_check};
use crate::deletes::with_commas;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::storage_file::{self, Storage};
use crate::touched::Question;
use crate::{Answer, App, Shared, kopia, sent};

/// Seconds an answer is good for. An older one is still shown, while a new one is fetched.
const FRESH: f64 = 3600.0;
/// And where nothing was written to the repository since, or a page only shows a few of the figures beside others. Longer than
/// from one nightly index run to the next, which reads them anyway.
pub const FRESH_WHEN_SAME: f64 = 26.0 * 3600.0;
/// How long the drive gets to say how full it is.
const DRIVE_LIMIT: Duration = Duration::from_millis(500);
/// Sizes are noted once an hour, for 90 days.
const SAMPLE: f64 = 3600.0;
const SAMPLES: usize = 24 * 90;
const DAY: f64 = 86400.0;
/// Days without maintenance that are nothing to worry about.
const WEEK: f64 = 7.0;
/// Seconds until it is worth looking again whether anything changed.
const LOOKED: f64 = 60.0;
const MAINTENANCE_LIMIT: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Stats {
    /// The output of the last `blob stats` somebody asked for.
    blobs: Mutex<HashMap<String, String>>,
    refreshing: Mutex<HashSet<String>>,
    /// When each repository was last compared with the answer that is kept.
    looked: Mutex<HashMap<String, f64>>,
    /// Two repositories read at once must not lose each other's sizes.
    growing: Mutex<()>,
}

impl Stats {
    pub fn keep_blobs(&self, repo: &str, text: String) {
        let text = if text.is_empty() { "(empty)".to_owned() } else { text };
        self.blobs.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.to_owned(), text);
    }
}

fn read(app: &App, repo: &Repo, args: &[&str]) -> Option<Value> {
    let reply = app.kopia.read(repo, args).ok()?;
    serde_json::from_str(&reply.out).ok()
}

fn text(app: &App, repo: &Repo, args: &[&str]) -> String {
    match app.kopia.read(repo, args) {
        Ok(r) => (if r.out.is_empty() { r.err } else { r.out }).trim().to_owned(),
        Err(e) => format!("(error running {}: {})", args.join(" "), e.sentence()),
    }
}

fn maintenance_name(repo: &Repo) -> String {
    format!("maintenance_repo{}", repo.id)
}

/// Who and where the repository is, as kopia says.
pub fn status(app: &App, repo: &Repo) -> Option<Value> {
    read(app, repo, &["repository", "status", "--json"])
}

/// Stands for everything that answer comes from, apart from the room on the drive. `None`: not all of it lies in files here.
fn settings_mark(repo: &Repo) -> Option<u64> {
    let folder = storage_file::folder(repo).filter(|_| !repo.demo && storage_file::of(repo) == Storage::Folder)?;
    let about = |name: &str| fs::metadata(folder.join(name)).ok().map(|m| (m.len(), m.modified().ok()));
    let mut hasher = DefaultHasher::new();
    (fs::read(coexist::connection_file(repo)).ok()?, about("kopia.repository.f")?, about("kopia.blobcfg.f")).hash(&mut hasher);
    Some(hasher.finish())
}

/// The kept answer of `status` with the room there is now, if kopia would say the same again.
fn status_from_before(repo: &Repo, kept: &Value, mark: Option<u64>) -> Option<Value> {
    let mut status = kept["repository_status"].clone();
    if !status.is_object() || mark? != kept["status_of"].as_u64()? {
        return None;
    }
    let (all, free) = crate::host::space(&storage_file::folder(repo)?)?;
    status["volume"] = json!({"capacity": all, "available": free});
    Some(status)
}

fn is_of_full_run(task: &str) -> bool {
    task.starts_with("full-") || task == "snapshot-gc" || task == "extend-blob-retention-time"
}

/// Whether a full run may have ended since these facts were read that a page would want to know of: one was due, or none
/// was seen for so long that the page warns. Quick runs come every hour and change nothing a page about many repositories shows.
/// `ran`: when maintenance last did something, where that can be told. It may have been the full run that was late already.
fn is_full_run_awaited(info: &Value, read: f64, now: f64, ran: Option<f64>) -> bool {
    let at = |value: &Value| moment(value).map(|t| t.as_microsecond() as f64 / 1e6);
    let is_new = |due: f64| due >= read || ran.is_some_and(|ran| ran > read);
    let is_due = info["full"]["enabled"] != false && at(&info["schedule"]["nextFullMaintenance"]).is_some_and(|due| due <= now && is_new(due));
    let full = info["schedule"]["runs"].as_object().into_iter().flatten().filter(|(task, _)| is_of_full_run(task));
    let last = full.flat_map(|(_, runs)| runs.as_array().into_iter().flatten()).filter_map(|r| at(&r["start"])).fold(f64::NEG_INFINITY, f64::max);
    is_due || now - last > WEEK * DAY
}

/// When maintenance last did something in a repository that is a folder: kopia writes this file anew at each run.
fn last_written(folder: &Path) -> Option<f64> {
    let written = fs::metadata(folder.join("kopia.maintenance.f")).ok()?.modified().ok()?;
    Some(written.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64())
}

/// Brings facts that were read a while ago up to the quick run that came since. `every`: seconds between two.
fn with_later_quick_run(card: &mut Value, ran: f64, every: f64) {
    let text = |at: f64| Timestamp::from_second(at as i64).map_or(Value::Null, |t| json!(t.to_string()));
    (card["last_quick"], card["last_quick_success"], card["last_run"]) = (text(ran), json!(true), text(ran));
    card["next_quick"] = text(ran + every);
}

/// Reads kopia's maintenance facts now, and keeps them for the screens that only show them.
pub fn read_maintenance(app: &App, repo: &Repo) -> Value {
    let before = app.kopia.touches.before(repo, Question::Maintenance);
    let reply = app.kopia.read_within(repo, &["maintenance", "info", "--json"], Some(MAINTENANCE_LIMIT));
    let info = reply.ok().filter(|r| r.rc == 0).and_then(|r| serde_json::from_str(&r.out).ok());
    app.kopia.touches.keep(repo, Question::Maintenance, before.filter(|_| info.is_some()));
    let info = info.unwrap_or(json!({}));
    app.saved.put(&maintenance_name(repo), &info);
    info
}

/// Reads them again if they can have changed.
pub fn look_at_maintenance(app: &Shared, repo: &Repo) {
    let name = maintenance_name(repo);
    // One that counts as old by itself was given before a maintenance run
    let ago = app.saved.get(&name).filter(|(at, _)| *at > 0.0).map(|(at, _)| app.now() - at);
    if ago.is_some_and(|ago| app.kopia.touches.is_same(repo, Question::Maintenance, ago)) {
        app.saved.renew(&name);
    } else {
        read_maintenance(app, repo);
    }
}

/// `1.5 TB` in bytes, or a plain number of them.
fn size(text: &str) -> u64 {
    let digits = |c: char| c.is_ascii_digit() || c == '.';
    let Some(start) = text.find(digits) else { return 0 };
    let rest = &text[start..];
    let (number, unit) = rest.split_at(rest.find(|c| !digits(c)).unwrap_or(rest.len()));
    let power = ["b", "kb", "mb", "gb", "tb", "pb"].iter().rposition(|u| unit.trim_start().to_lowercase().starts_with(u));
    (number.parse::<f64>().unwrap_or(0.0) * 1000f64.powi(power.unwrap_or(0) as i32)) as u64
}

fn shown_size(n: u64) -> String {
    for (unit, one) in [("TB", 1e12), ("GB", 1e9), ("MB", 1e6), ("KB", 1e3)] {
        let v = n as f64 / one;
        if v >= 1.0 {
            return if v < 10.0 { format!("{v:.2} {unit}") } else { format!("{v:.0} {unit}") };
        }
    }
    format!("{n} B")
}

/// A size as kopia writes it: `1.1 TB`, `352.6 KB`, `3 MB`.
fn in_kopias_words(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 900.0 {
            return format!("{} {unit}", format!("{v:.1}").trim_end_matches('0').trim_end_matches('.'));
        }
        v /= 1000.0;
    }
    format!("{} TB", format!("{v:.1}").trim_end_matches('0').trim_end_matches('.'))
}

/// `content stats --raw` as kopia would have written it without: asking twice takes twice as long.
fn readable(exact: &str) -> String {
    static SIZE: LazyLock<Regex> = LazyLock::new(|| crate::diagnostics::pattern(r"(Total Bytes: |Total Packed: |size: |packed: |Average: |between |and |\(total )(\d+)"));
    let shown = |found: &Captures<str>| format!("{}{}", &found[1], found[2].parse().map_or_else(|_| found[2].to_owned(), in_kopias_words));
    SIZE.replace_all(exact, shown).into_owned()
}

fn after<'a>(text: &'a str, label: &str) -> &'a str {
    text.lines().find_map(|l| l.split_once(label)).map_or("", |(_, rest)| rest)
}

fn contents(text: &str) -> Value {
    let percent = text.split_once("compression ").and_then(|(_, rest)| rest.trim_start().split_once('%')).and_then(|(n, _)| n.trim().parse::<f64>().ok());
    // Without compression kopia names one size only
    let (all, packed) = (size(after(text, "Total Bytes:")), size(after(text, "Total Packed:")));
    json!({
        "count": after(text, "Count:").split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0), "total_bytes": all,
        "packed_bytes": if packed > 0 { packed } else { all }, "compression_pct": percent,
    })
}

/// A command for exactly this repository. Without its connection it would reach kopia's usual one.
fn command(repo: &Repo, args: &[&str]) -> Value {
    kopia::whole(repo, args).map_or(Value::Null, |c| json!(kopia::as_run(&[c])))
}

struct Run {
    start: Timestamp,
    end: Timestamp,
    has_worked: bool,
    is_full: bool,
}

pub fn moment(value: &Value) -> Option<Timestamp> {
    value.as_str()?.parse().ok()
}

/// As kopia wrote it: with its own offset, in whole seconds.
fn as_written(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let (head, tail) = text.split_at_checked(19)?;
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    Some(format!("{head}{}", if tail == "Z" { "+00:00" } else { tail }))
}

/// The maintenance card, and what is wrong with the maintenance.
fn maintenance(app: &App, repo: &Repo, info: &Value, status: &Value) -> (Value, Vec<Value>) {
    let mut health = vec![];
    let schedule = &info["schedule"];
    let is_on = |kind: &str| info[kind].get("enabled").is_none_or(kopialens_state::settings::truth);
    let is_enabled = is_on("full");
    let mut card = json!({
        "owner": info.get("owner"), "full_enabled": is_enabled, "quick_enabled": is_on("quick"), "next_full": schedule.get("nextFullMaintenance"), "next_quick": schedule.get("nextQuickMaintenance"),
        "last_run": null, "last_run_success": null,
    });
    // kopia doesn't say which kind a run was. Some tasks belong to a full one only, and what else ran around the same
    // time belongs to it as well; the rest was quick.
    let mut runs: Vec<(Run, &Value)> = vec![];
    for (task, list) in schedule["runs"].as_object().into_iter().flatten() {
        let is_full = is_of_full_run(task);
        for run in list.as_array().into_iter().flatten() {
            let Some(start) = moment(&run["start"]) else { continue };
            runs.push((Run { start, end: moment(&run["end"]).unwrap_or(start), has_worked: run["success"] == true, is_full }, &run["start"]));
        }
    }
    let pad = jiff::SignedDuration::from_mins(30);
    let full: Vec<(Timestamp, Timestamp)> = runs.iter().filter(|(r, _)| r.is_full).map(|(r, _)| (r.start - pad, r.end + pad)).collect();
    let mut latest: HashMap<&str, (&Run, &Value)> = HashMap::new();
    for (run, written) in &runs {
        let is_in_full = run.is_full || full.iter().any(|(from, to)| (*from..=*to).contains(&run.start));
        for key in ["any", if is_in_full { "full" } else { "quick" }] {
            // A shared task doesn't tell when the full run was
            if (key != "full" || run.is_full) && latest.get(key).is_none_or(|(l, _)| run.start > l.start) {
                latest.insert(key, (run, written));
            }
        }
    }
    for (key, field) in [("any", "last_run"), ("quick", "last_quick"), ("full", "last_full")] {
        let found = latest.get(key);
        card[field] = json!(found.and_then(|(_, written)| as_written(written)));
        card[format!("{field}_success")] = json!(found.map(|(r, _)| r.has_worked));
    }

    // Only the owner's computer ever runs maintenance, and nobody notices when that isn't this one
    let client = &status["clientOptions"];
    let me = client["hostname"].as_str().filter(|h| !h.is_empty()).map(|h| format!("{}@{h}", client["username"].as_str().unwrap_or_default())).unwrap_or_default();
    let owner = info["owner"].as_str().unwrap_or_default();
    let is_ours = owner.is_empty() || me.is_empty() || owner == me;
    card["owner_match"] = json!(is_ours);
    if !is_ours {
        health.push(json!({
            "id": "maintenance-owner", "status": "warn", "title": "This connection can't run maintenance",
            "detail": format!("Owner is '{owner}', this connection is '{me}'. Garbage collection never runs from here - deleted data keeps consuming space until it is fixed."),
            "fix_command": command(repo, &["maintenance", "info"]),
        }));
    }
    match identity_check(app, repo) {
        Some(names) if names.is_to_connect => health.push(json!({
            "id": "identity-case", "status": "warn", "title": "Snapshots here use a different spelling of this computer's name",
            "detail": format!("Snapshots were made as {}; this connection is {}. A snapshot from here starts a separate history. Fix it under Who runs backups in Sources.", names.suggested, names.current),
            "fix_command": command(repo, &["repository", "set-client", &format!("--hostname={}", names.host), &format!("--username={}", names.user)]),
        })),
        Some(coexist::Names { merge_from: Some(from), suggested, .. }) => health.push(json!({
            "id": "identity-case", "status": "warn", "title": "Snapshots here are stored under two spellings of this computer's name",
            "detail": format!("{from} and {suggested} each have their own histories. Merge them under Who runs backups in Sources."),
        })),
        _ => {}
    }
    let age = |kind: &str| latest.get(kind).map(|(r, _)| ((app.now() - r.start.as_microsecond() as f64 / 1e6) / DAY * 10.0).round() / 10.0);
    card["last_run_age_days"] = json!(age("any"));
    // Only a full run frees space, whoever starts it: a script can do what the schedule doesn't
    let why = if is_enabled {
        "Only a full run frees the space of deleted data. A gap this long usually means that the computer that owns the maintenance was off."
    } else {
        "Only a full run frees the space of deleted data. Scheduled full runs are switched off in kopia, so somebody has to start them."
    };
    let found = match (age("any"), age("full")) {
        (None, _) => {
            Some(("maintenance-never", "Maintenance has never run on this repository".to_owned(), "No maintenance runs are recorded. The space of deleted data isn't freed."))
        }
        (Some(days), _) if days > WEEK => Some((
            "maintenance-stale",
            format!("Last maintenance ran {} days ago", days.floor()),
            "Quick maintenance normally runs about every hour. A gap this long usually means that the computer that owns it was off, or that its schedule is switched off.",
        )),
        (_, Some(days)) if days > WEEK => Some(("maintenance-full-late", format!("No full maintenance for {} days", days.floor()), why)),
        // Where it is switched on, the first one is still to come
        (_, None) if !is_enabled => Some(("maintenance-full-late", "Full maintenance has never run on this repository".to_owned(), why)),
        _ => None,
    };
    if let Some((id, title, detail)) = found {
        health.push(json!({"id": id, "status": "warn", "title": title, "detail": detail, "fix_command": command(repo, &["maintenance", "run", "--full"])}));
    }
    (card, health)
}

/// How much there is of the index: its size on disk and what it holds.
fn index_facts(app: &App, repo: &Repo) -> (Value, u64) {
    let folder = app.own.data.join("engine").join(format!("repo{}", repo.id));
    let count = |index: &Index| (crate::deletes::generation(index), index.rows.name.len(), index.rows.all_versions() as u64);
    let Ok((number, files, versions)) = app.wait(app.ask(&repo.id, move |index, _| Ok(count(index)))) else {
        return (json!([{"id": "index-missing", "status": "warn", "title": "No index yet", "detail": "This repo has not been indexed. Run an index to populate it."}]), 0);
    };
    let all = json!([{
        "id": "index-size", "status": "ok", "title": format!("Index: {}", shown_size(folder_size(&folder))), "tip": format!("Index generation {number}"),
        "detail": format!("{} paths, {} file versions.", with_commas(files), with_commas(versions as usize)), "paths": files, "versions": versions,
    }]);
    (all, versions)
}

fn folder_size(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|e| e.metadata().map_or(0, |m| if m.is_dir() { folder_size(&e.path()) } else { m.len() })).sum()
}

/// What the last indexing found when it compared KopiaLens's own retention with kopia's.
fn retention_check(app: &App, repo: &Repo) -> Value {
    let kept = app.saved.get(&format!("retention_repo{}", repo.id)).map(|(_, v)| v).filter(|v| v.as_object().is_some_and(|v| !v.is_empty()));
    let Some(kept) = kept else { return json!({"status": "none", "checked": 0, "mismatches": 0, "failed": 0, "at": null, "detail": []}) };
    let count = |name: &str| kept[name].as_array().map_or(0, Vec::len);
    let at = kept["ts"].as_f64().and_then(|t| Timestamp::from_microsecond((t * 1e6) as i64).ok());
    let detail: Vec<String> = kept["mismatches"]
        .as_array()
        .into_iter()
        .flatten()
        .take(5)
        .map(|m| format!("{}: {} kept by kopia that we drop, {} we keep that kopia drops", m["source"].as_str().unwrap_or_default(), m["we_drop"], m["we_keep"]))
        .collect();
    json!({
        "status": if count("mismatches") > 0 { "mismatch" } else if count("failed") > 0 { "failed" } else { "ok" }, "checked": kept["checked"].as_u64().unwrap_or(0),
        "mismatches": count("mismatches"), "failed": count("failed"), "at": at.map(|t| TimeZone::system().to_datetime(t).strftime("%Y-%m-%d %H:%M:%S").to_string()), "detail": detail,
    })
}

/// Notes the size once an hour and returns all that were noted: time, bytes, and whether they are exact. Those of earlier
/// versions are what kopia had rounded to two digits.
fn growth(app: &App, repo: &Repo, packed: u64, is_exact: bool) -> Vec<(f64, f64, bool)> {
    let file = app.own.data.join("repo_size_history.json");
    let _turn = app.stats.growing.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = app.own.vault.read_json(&file).filter(Value::is_object).unwrap_or(json!({}));
    let mut samples: Vec<Value> = all[&repo.id].as_array().cloned().unwrap_or_default();
    let now = app.now();
    if samples.last().is_none_or(|s| now - s[0].as_f64().unwrap_or(0.0) >= SAMPLE) {
        samples.push(if is_exact { json!([now.round() as i64, packed, 1]) } else { json!([now.round() as i64, packed]) });
        samples.drain(..samples.len().saturating_sub(SAMPLES));
        all[&repo.id] = json!(samples);
        app.own.vault.write_json(&file, &all);
    }
    samples.iter().map(|s| (s[0].as_f64().unwrap_or(0.0), s[1].as_f64().unwrap_or(0.0), s[2] == 1)).collect()
}

/// The size that was noted last.
pub fn last_size(app: &App, repo: &Repo) -> Option<u64> {
    let all = app.own.vault.read_json(&app.own.data.join("repo_size_history.json"))?;
    all[&repo.id].as_array()?.last()?[1].as_f64().map(|b| b as u64)
}

/// The repository's settings one by one.
fn details(status: &Value) -> Value {
    let (client, content) = (&status["clientOptions"], &status["contentFormat"]);
    let word = |of: &Value, name: &str| of[name].as_str().unwrap_or_default().to_owned();
    let ecc = word(content, "ecc");
    json!({
        "config_file": word(status, "configFile"), "description": word(client, "description"), "connected_as": format!("{}@{}", word(client, "username"), word(client, "hostname")).trim_matches('@'),
        "read_only": client["readOnly"] == true, "scripts": client["enableActions"] == true, "encryption": word(content, "encryption"), "hash": word(content, "hash"),
        "splitter": word(&status["objectFormat"], "splitter"), "ecc": if ecc.is_empty() { String::new() } else { format!("{ecc} ({}% overhead)", content["eccOverheadPercent"]) },
        "format_version": content.get("version"), "index_version": content.get("indexVersion"), "max_pack_size": content.get("maxPackSize"), "epochs": content["epochParameters"]["Enabled"] == true,
    })
}

/// Puts maintenance facts that were read later than the rest into an answer. What `maintenance` finds stands first.
fn with_later_maintenance(app: &App, repo: &Repo, info: &Value, out: &mut Value) {
    if !out["repository_status"].is_object() || !out["parsed"].is_object() {
        return;
    }
    let (card, mut health) = maintenance(app, repo, info, &out["repository_status"]);
    out["parsed"]["maintenance"] = card;
    let is_other = |h: &Value| h["id"].as_str().is_some_and(|id| !id.starts_with("maintenance-") && id != "identity-case");
    health.extend(out["health"].take().as_array().into_iter().flatten().filter(|h| is_other(h)).cloned());
    out["health"] = json!(health);
}

/// Asks kopia and keeps the answer. `is_asked`: somebody wants all of it anew. Otherwise what can't have changed, and how
/// large the cache is, stay as they were.
fn compute(app: &App, repo: &Repo, is_asked: bool) -> Value {
    let before = app.kopia.touches.before(repo, Question::Facts);
    let kept = app.saved.get(&name(repo)).map(|(_, kept)| kept).filter(|_| !is_asked).unwrap_or_default();
    let mark = settings_mark(repo);
    let status = status_from_before(repo, &kept, mark).or_else(|| status(app, repo).filter(Value::is_object));
    let (cache, cache_at) =
        if kept["cache_at"].is_number() { (kept["cache_info"].clone(), kept["cache_at"].clone()) } else { (json!(text(app, repo, &["cache", "info"])), json!(app.now())) };
    let info = read_maintenance(app, repo);
    let has_info = info.as_object().is_some_and(|i| !i.is_empty());
    // Kopia's usual words are rounded to two digits, which hides how a large repository grows. A sample has only those.
    let exact = (!repo.demo).then(|| text(app, repo, &["content", "stats", "--raw"]));
    let content_stats = exact.as_deref().map_or_else(|| text(app, repo, &["content", "stats"]), readable);
    let content = contents(exact.as_deref().unwrap_or(&content_stats));
    let mut out = json!({
        "repo": repo.id, "repository_status": status.clone().unwrap_or_else(|| json!(text(app, repo, &["repository", "status"]))), "content_stats": content_stats,
        "cache_info": cache, "cache_at": cache_at, "status_of": mark.filter(|_| status.is_some()), "maintenance": if has_info { info.clone() } else { json!(text(app, repo, &["maintenance", "info"])) },
    });
    let (card, mut health) = maintenance(app, repo, &info, status.as_ref().unwrap_or(&Value::Null));
    let mut parsed = Map::new();
    if let Some(status) = &status {
        let (storage, volume) = (&status["storage"], &status["volume"]);
        for (name, value) in [
            ("unique_id", json!(status["uniqueIDHex"].as_str().unwrap_or_default().chars().take(16).collect::<String>())),
            ("storage_type", storage["type"].clone()),
            ("storage_path", storage["config"]["path"].clone()),
            ("capacity", volume["capacity"].clone()),
            ("available", volume["available"].clone()),
            ("content", content.clone()),
            ("maintenance", card),
            ("details", details(status)),
        ] {
            parsed.insert(name.into(), value);
        }
        if let (Some(free), Some(all)) = (volume["available"].as_f64(), volume["capacity"].as_f64().filter(|c| *c > 0.0))
            && free / all < 0.10
        {
            health.push(json!({
                "id": "disk-space", "status": "warn", "title": format!("Storage volume is {:.0} GB from full", free / 1e9), "detail": "Backups and maintenance both fail on a full volume.", "fix_command": null,
            }));
        }
    }
    let (index, versions) = index_facts(app, repo);
    health.extend(index.as_array().into_iter().flatten().filter(|h| h["status"] == "warn").cloned());
    parsed.insert("duckdb_health".into(), index);
    parsed.insert("index".into(), json!({"file_versions": versions}));
    let check = retention_check(app, repo);
    if check["status"] == "mismatch" {
        let some: Vec<&str> = check["detail"].as_array().into_iter().flatten().filter_map(Value::as_str).take(3).collect();
        health.push(json!({
            "id": "retention-mismatch", "status": "warn", "title": format!("Retention check: {} of {} sources disagree with kopia", check["mismatches"], check["checked"]),
            "detail": format!("The simulator and the delete panel's keep counts come from KopiaLens's retention replica, so a disagreement means those numbers can be wrong. {}", some.join("; ")), "fix_command": null,
        }));
    }
    parsed.insert("retention_check".into(), check);
    if let Some(packed) = content["packed_bytes"].as_u64().filter(|p| *p > 0) {
        let samples = growth(app, repo, packed, exact.is_some());
        parsed.insert("growth".into(), samples.iter().map(|s| json!([s.0 as i64, s.1 as i64])).collect());
        // Only once the first exact size is about a week old: next to a rounded one it would show growth that never was
        let week: Vec<_> = samples.iter().filter(|s| (s.2 || repo.demo) && s.0 >= app.now() - 7.0 * DAY).collect();
        if let [first, .., last] = week[..]
            && (repo.demo || first.0 <= app.now() - 6.0 * DAY)
        {
            let more = last.1 - first.1;
            parsed.insert("growth_7d".into(), json!(more as i64));
            if more > 50e9 {
                health.push(json!({
                    "id": "growth", "status": "info", "title": format!("Repository grew {:+.0} GB in 7 days", more / 1e9),
                    "detail": "Growth itself is normal; rapid growth with no new backups usually means GC is not running (see maintenance checks).", "fix_command": null,
                }));
            }
        }
    }
    out["parsed"] = Value::Object(parsed);
    out["health"] = json!(health);
    out["audit_size"] = json!(fs::metadata(app.own.data.join("audit.jsonl")).map_or(0, |m| m.len()));
    app.kopia.touches.keep(repo, Question::Facts, before.filter(|_| status.is_some()));
    app.saved.put(&name(repo), &out);
    out
}

fn name(repo: &Repo) -> String {
    format!("stats_repo{}", repo.id)
}

/// Seconds since kopia was asked last. `None`: never.
pub fn age(app: &App, repo: &Repo) -> Option<f64> {
    app.saved.get(&name(repo)).map(|(at, _)| app.now() - at)
}

/// Asks kopia again in the background, unless that is under way.
pub fn refresh(app: &Shared, repo: &Repo) {
    refresh_if(app, repo, |_, _| true);
}

fn refresh_if(app: &Shared, repo: &Repo, is_needed: fn(&App, &Repo) -> bool) {
    if !app.stats.refreshing.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone()) {
        return;
    }
    let (app, repo) = (app.clone(), repo.clone());
    std::thread::spawn(move || {
        if is_needed(&app, &repo) {
            compute(&app, &repo, false);
        }
        app.stats.looked.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone(), app.now());
        app.stats.refreshing.lock().unwrap_or_else(PoisonError::into_inner).remove(&repo.id);
    });
}

pub async fn stats(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, is_new, is_beside_others) = (q.needed("repo"), q.yes("refresh"), q.yes("kept"));
    q.checked()?;
    let repo = app.repo(&repo)?;
    let kept = if is_new { None } else { app.saved.get(&name(&repo)) };
    let (at, mut out) = match kept {
        Some(kept) => kept,
        None => {
            let (state, of) = (app.clone(), repo.clone());
            (app.now(), tokio::task::spawn_blocking(move || compute(&state, &of, is_new)).await.map_err(Refusal::crashed)?)
        }
    };
    let is_looked_at = app.stats.looked.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).is_some_and(|t| app.now() - t < LOOKED);
    if !is_looked_at && app.now() - at > if is_beside_others { FRESH_WHEN_SAME } else { FRESH } {
        refresh_if(&app, &repo, |app, repo| age(app, repo).is_none_or(|age| age > FRESH_WHEN_SAME || !app.kopia.touches.is_same(repo, Question::Facts, age)));
    }
    let is_being_read = || app.stats.refreshing.lock().unwrap_or_else(PoisonError::into_inner).contains(&repo.id);
    // Only the page about this repository shows the cache, and only as kopia writes it
    let cache_name = format!("cache {}", repo.id);
    if !is_beside_others && !repo.demo && out["cache_at"].as_f64().is_some_and(|read| app.now() - read > FRESH) && !is_being_read() {
        app.behind(cache_name.clone(), &repo, |app, repo| {
            let said = text(app, repo, &["cache", "info"]);
            app.saved.amend(&name(repo), |kept| (kept["cache_info"], kept["cache_at"]) = (json!(said), json!(app.now())));
        });
    }
    if let Some(out) = out.as_object_mut() {
        out.retain(|name, _| !["cache_at", "status_of"].contains(&name.as_str()));
    }
    // The drive tells how full it is, and when maintenance ran, without kopia
    let (mut space, mut ran) = (None, None);
    if let Some(path) = out["parsed"]["storage_path"].as_str().filter(|_| !repo.demo && out["parsed"]["storage_type"] == "filesystem").map(str::to_owned) {
        let look = tokio::task::spawn_blocking(move || (crate::host::space(Path::new(&path)), last_written(Path::new(&path))));
        (space, ran) = tokio::time::timeout(DRIVE_LIMIT, look).await.ok().and_then(Result::ok).unwrap_or_default();
    }
    let facts = app.saved.get(&maintenance_name(&repo));
    if is_beside_others && !repo.demo {
        let is_good = |(read, info): &(f64, Value)| {
            let age = app.now() - read;
            age <= FRESH || age <= FRESH_WHEN_SAME && !(app.kopia.touches.can_tell(&repo) && is_full_run_awaited(info, *read, app.now(), ran))
        };
        if !facts.as_ref().is_some_and(is_good) {
            app.look_again(&repo);
        }
    }
    let (read, every) = facts.as_ref().map_or((at, 0.0), |(read, info)| (*read, info["quick"]["interval"].as_f64().unwrap_or(0.0) / 1e9));
    if let Some((_, info)) = facts.filter(|(read, info)| *read > at && info.as_object().is_some_and(|i| !i.is_empty())) {
        let (state, of) = (app.clone(), repo.clone());
        out = tokio::task::spawn_blocking(move || {
            with_later_maintenance(&state, &of, &info, &mut out);
            out
        })
        .await
        .map_err(|e| Refusal::failed(e.to_string()))?;
    }
    out["refreshing"] = json!(is_being_read() || app.is_behind(&cache_name) || app.is_behind(&format!("maintenance {}", repo.id)));
    if let Some(cut_off) = app.passwords.check(&repo) {
        let others = out["health"].take();
        out["health"] = std::iter::once(cut_off).chain(others.as_array().cloned().unwrap_or_default()).collect();
    }
    if let Some(details) = out.get_mut("parsed").and_then(|p| p.get_mut("details")).and_then(Value::as_object_mut) {
        // Any app can change these, and the file is quickly read
        let file = coexist::connection_file(&repo);
        details.insert("limits".into(), crate::limits::of(&coexist::read_connection(&file)));
        details.insert("shared_with".into(), json!(crate::connecting::shared_with(&file).filter(|_| !repo.demo)));
    }
    if let Some((all, free)) = space {
        (out["parsed"]["capacity"], out["parsed"]["available"]) = (json!(all), json!(free));
    }
    if let Some(ran) = ran.filter(|ran| *ran > read + 1.0 && every > 0.0 && out["parsed"]["maintenance"]["quick_enabled"] == true) {
        with_later_quick_run(&mut out["parsed"]["maintenance"], ran, every);
    }
    if out["parsed"].is_object() {
        out["parsed"]["last_check"] = json!(crate::jobs::last_check(&app, &repo.id));
    }
    out["blob_stats"] = json!(app.stats.blobs.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id));
    // A demo's clock stands still, usually long before the real one that answers are kept with
    out["computed_at"] = json!(if repo.demo { at.min(app.now()) } else { at });
    sent(out)
}
