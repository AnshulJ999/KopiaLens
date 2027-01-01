//! What Backblaze writes about its own work: how much is backed up, what waits to be uploaded, its backup runs, and what
//! went wrong. Read where it stands, each time it is asked for.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use ahash::{AHashMap, AHashSet};
use kopialens_index::text::lower;
use serde_json::{Map, Value, json};

use crate::history::{Record, State};
use crate::place::{Place, Volumes};
use crate::read::{attribute, day, digits, like, local, moment, names_in, number, state, text, whole_attribute};

/// How much of the end of Backblaze's list of all files it ever saw is looked at for new ones.
const RECENT: u64 = 30 * 1024 * 1024;
const LOG_END: u64 = 2 * 1024 * 1024;
/// A record that shrinks by less was only tidied up.
const ROLLBACK: u64 = 1_000_000_000;
/// Older signs of trouble aren't shown any more.
const SHOWN_DAYS: f64 = 60.0;
const KEEP: usize = 20;
/// From how many files on it is worth saying that they left the backup on one day: a twentieth of them all, within these.
const MANY_GONE: std::ops::RangeInclusive<u64> = 1_000..=20_000;
/// Backblaze finds files in their new place some days before it lets go of the old one, or right after.
const MOVES_WITHIN: (f64, f64) = (3.0, 1.0);

fn lines(path: &Path, from: u64) -> Vec<String> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(from))?;
        let mut all = vec![];
        file.read_to_end(&mut all)?;
        Ok(all)
    };
    let all = read().unwrap_or_default();
    all.split(|b| *b == b'\n').map(|l| String::from_utf8_lossy(l.strip_suffix(b"\r").unwrap_or(l)).into_owned()).filter(|l| !l.is_empty()).collect()
}

// ---- totals

/// All files and bytes Backblaze has chosen, and those of each drive by its number.
pub fn totals(place: &Place) -> ((i64, i64), AHashMap<String, (i64, i64)>) {
    let about = text(&place.report("bzstat_totalbackup.xml"));
    let all = number(&about, "totnumfilesforbackup").zip(number(&about, "totnumbytesforbackup")).unwrap_or((0, 0));
    let one = |(at, _): (usize, _)| {
        let element = about[at..].split('>').next()?;
        let sums = number(element, "pervol_sel_for_backup_numfiles").zip(number(element, "pervol_sel_for_backup_numbytes"))?;
        Some((attribute(element, "bzVolumeGuid")?.to_owned(), sums))
    };
    (all, about.match_indices("bzVolumeGuid=\"").filter_map(one).collect())
}

/// What is left to upload, in Backblaze's own words.
pub fn remaining(place: &Place) -> Value {
    let about = text(&place.report("bzstat_remainingbackup.xml"));
    let names = [("remaining_files", "remainingnumfilesforbackup"), ("remaining_bytes", "remainingnumbytesforbackup")];
    Value::Object(names.iter().filter_map(|(name, theirs)| Some(((*name).to_owned(), json!(digits(&about, theirs)?)))).collect())
}

fn remaining_number(place: &Place, name: &str) -> i64 {
    remaining(place)[name].as_str().and_then(|n| n.parse().ok()).unwrap_or(0)
}

pub fn stats(place: &Place, state: &State) -> Value {
    let ((files, bytes), _) = totals(place);
    let kinds = text(&place.at(&["bzfilelists", "filestats.xml"]));
    let names = ["docs", "spreadsheets", "presentations", "financial", "pict", "music", "video", "email", "zips", "browserfavorites", "other", "everything"];
    let kind = |name: &&str| Some(((*name).to_owned(), json!({"num": number(&kinds, &format!("{name}num"))?, "bytes": number(&kinds, &format!("{name}totbytes"))?})));
    let done = text(&place.report("bzstat_lastbackupcompleted.xml"));
    let done: Map<String, Value> = ["localdatetime", "gmt_millis"].iter().filter_map(|n| Some(((*n).to_owned(), json!(digits(&done, n)?)))).collect();
    let about = text(&place.at(&["overviewstatus.xml"]));
    let overview = about.lines().find(|l| !l.is_empty()).map_or(json!({}), |l| json!({"status": l}));
    let history = text(&place.report("zbytes_history.xml"));
    let step = |(at, _): (usize, _)| {
        let element = history[at..].split('>').next()?;
        Some(json!({
            "date_time": digits(element, "date_time_written_gmt")?, "rollback": attribute(element, "last_rollback_instr")?, "z_lines": number(element, "num_z_lines")?,
            "z_bytes": number(element, "tot_bytes_on_z_lines")?,
        }))
    };
    json!({
        "grand_files": files, "grand_bytes": bytes, "filestats": names.iter().filter_map(kind).collect::<Map<_, _>>(), "remaining": remaining(place), "last_completed": done,
        "overview": overview, "zbytes_history": history.match_indices("date_time_written_gmt=\"").filter_map(step).take(120).collect::<Vec<_>>(), "fileids_total": state.ids,
    })
}

// ---- the queue

fn queue_files(place: &Place) -> Vec<(String, f64, u64)> {
    like(&place.at(&["bzbackup", "bzdatacenter"]), "bz_todo_", ".dat")
}

/// The files that wait to be uploaded: path and size.
pub fn waiting(place: &Place) -> Vec<(String, u64)> {
    let folder = place.at(&["bzbackup", "bzdatacenter"]);
    let one = |line: String| {
        let parts: Vec<&str> = line.split('\t').collect();
        (parts.len() >= 6).then(|| (parts[5].to_owned(), parts[4].parse().unwrap_or(0)))
    };
    queue_files(place).iter().flat_map(|(name, ..)| lines(&folder.join(name), 0)).filter_map(one).collect()
}

/// How a path counts in a list of folders: with one of those that count as a whole, or as a folder this deep.
fn counts_for(path: &str, volumes: &Volumes, depth: usize, together: &[(String, String)]) -> String {
    let folded = lower(path);
    let is_in = |t: &str| folded.strip_prefix(t).is_some_and(|rest| rest.is_empty() || rest.starts_with(volumes.separator()));
    together.iter().find(|(folded, _)| is_in(folded)).map_or_else(|| volumes.folder_at(path, depth), |(_, written)| written.clone())
}

fn in_lower_case(paths: &[String]) -> Vec<(String, String)> {
    paths.iter().map(|p| (lower(p), p.clone())).collect()
}

pub fn queue(place: &Place, depth: usize, together: &[String]) -> Value {
    let (volumes, together) = (place.volumes(), in_lower_case(together));
    let all = waiting(place);
    // Files and bytes
    let mut drives: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut folders: AHashMap<String, (u64, u64)> = AHashMap::default();
    for (path, size) in &all {
        for sum in [drives.entry(volumes.key_for(path)).or_default(), folders.entry(counts_for(path, &volumes, depth, &together)).or_default()] {
            *sum = (sum.0 + 1, sum.1 + size);
        }
    }
    let mut folders: Vec<_> = folders.into_iter().collect();
    folders.sort_by(|a, b| b.1.1.cmp(&a.1.1).then_with(|| a.0.cmp(&b.0)));
    let written = queue_files(place).iter().map(|f| f.1).max_by(f64::total_cmp);
    json!({
        "total_files": all.len(), "total_bytes": all.iter().map(|f| f.1).sum::<u64>(),
        "by_drive": drives.iter().map(|(drive, (files, bytes))| json!({"drive": drive, "files": files, "bytes": bytes})).collect::<Vec<_>>(),
        "by_folder": folders.iter().take(150).map(|(folder, (files, bytes))| json!({"folder": folder, "files": files, "bytes": bytes})).collect::<Vec<_>>(),
        "updated": written, "has_list": written.is_some(), "left_files": remaining_number(place, "remaining_files"), "left_bytes": remaining_number(place, "remaining_bytes"),
    })
}

pub fn waiting_by_drive(place: &Place, volumes: &Volumes) -> AHashMap<String, u64> {
    let mut out = AHashMap::new();
    waiting(place).iter().for_each(|(path, _)| *out.entry(volumes.key_for(path)).or_default() += 1);
    out
}

// ---- new files

/// Folders by how many files Backblaze saw in them for the first time lately, the most first, and how many there are.
pub fn new_files(place: &Place, depth: usize, together: &[String]) -> (u64, Vec<(String, u64)>) {
    let list = place.at(&["bzbackup", "bzfileids.dat"]);
    let Some((_, size)) = state(&list) else { return (0, vec![]) };
    let from = size.saturating_sub(RECENT);
    let (volumes, together) = (place.volumes(), in_lower_case(together));
    let mut counts: AHashMap<String, (u64, usize)> = AHashMap::new();
    let mut total = 0;
    // Where it begins in the middle, the first line may not be whole
    for line in lines(&list, from).iter().skip(usize::from(from > 0)) {
        let Some((_, path)) = line.split_once('\t') else { continue };
        let next = counts.len();
        counts.entry(counts_for(path, &volumes, depth, &together)).or_insert((0, next)).0 += 1;
        total += 1;
    }
    let mut out: Vec<(String, (u64, usize))> = counts.into_iter().collect();
    out.sort_unstable_by_key(|(_, (count, first))| (std::cmp::Reverse(*count), *first));
    (total, out.into_iter().map(|(folder, (count, _))| (folder, count)).collect())
}

/// How many files Backblaze ever saw. Reads its whole list.
pub fn all_ids(place: &Place) -> Option<u64> {
    let mut list = BufReader::with_capacity(1 << 20, File::open(place.at(&["bzbackup", "bzfileids.dat"])).ok()?);
    let (mut count, mut is_open) = (0, false);
    loop {
        let block = list.fill_buf().ok()?;
        let Some(last) = block.last() else { break };
        is_open = *last != b'\n';
        count += block.iter().filter(|b| **b == b'\n').count() as u64;
        let n = block.len();
        list.consume(n);
    }
    Some(count + u64::from(is_open))
}

// ---- backup runs and uploads

/// `END_BACKUP: Backed up 12 FILES / 34 MB`
fn uploaded(text: &str) -> Option<(u64, u64)> {
    let upper = text.to_uppercase();
    let rest = &upper[upper.find("END_BACKUP:")? + 11..];
    let rest = rest.trim_start().strip_prefix("BACKED UP")?.trim_start();
    let (files, rest) = rest.split_once("FILES")?;
    let (megabytes, _) = rest.trim_start().strip_prefix('/')?.split_once("MB")?;
    Some((files.trim().parse().ok()?, megabytes.trim().parse::<u64>().ok()? * 1_000_000))
}

/// Copies what Backblaze will lock or forget: the backup runs in today's log, the uploads per day, its records of
/// finished uploads, and the results in its transmit log.
pub fn note(place: &Place, state: &mut State, at: f64) {
    let logs = place.at(&["bzlogs", "bzreports_eventlog"]);
    for name in names_in(&logs).iter().filter(|n| n.ends_with(".log")) {
        for line in lines(&logs.join(name), 0) {
            let line = line.trim();
            let Some(time) = line.get(..19).filter(|t| moment(t).is_some()) else { continue };
            let Some(what) = line[19..].trim_start().strip_prefix('-').map(str::trim_start) else { continue };
            if what.to_uppercase().starts_with("STARTBACKUP") {
                state.sessions.entry(format!("{time}|session_start")).or_default();
            } else if let Some(sum) = uploaded(what) {
                state.sessions.insert(format!("{time}|session_end"), sum);
            }
        }
    }
    let about = text(&place.report("bzstat_upload_success.xml"));
    for (from, _) in about.match_indices("date_gmt=\"") {
        let element = about[from..].split('>').next().unwrap_or_default();
        let failed = ["num_upload_fail_CvtTooBusy", "num_upload_fail_CvtNoRoom", "num_upload_fail_UnknownReason"].iter().map(|n| number(element, n)).sum::<Option<i64>>();
        if let (Some(day), Some(good), Some(failed)) = (digits(element, "date_gmt"), number(element, "num_upload_success"), failed) {
            state.uploads.insert(day.to_owned(), (good as u64, failed as u64));
        }
    }
    note_records(place, state, at);
    note_log(place, state);
}

/// One line per upload Backblaze has finished, 14 fields: `5`, what happened, ..., the time (3), ..., the file's number in
/// hex (6), the piece (7), ..., the size (12), and the path. What happened: `+` uploaded, `=` backed up without an upload
/// since Backblaze had that content already, `-` deleted, `x` left out from now on. A small file is one piece, `k0`. A large
/// one has a line for each of its pieces, and at last one with `!` and its whole size. Lines that begin with `#` only fill the
/// record up, or were taken back.
fn read_record(path: &Path) -> Option<Record> {
    const FIELDS: usize = 14;
    let list = BufReader::with_capacity(1 << 20, File::open(path).ok()?);
    let (mut out, mut purged) = (Record { is_sized: true, is_counted: true, ..Record::default() }, AHashSet::new());
    for line in list.split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches('\r');
        if line.starts_with('#') {
            if let Some(path) = line.rsplit('\t').next().filter(|p| p.contains("_purge_")) {
                // The number behind it is of the upload, not of the file
                let at = path.rfind("_purge_").filter(|at| path[at + 7..].chars().all(|c| c.is_alphanumeric() || c == '_'));
                purged.insert(at.map_or(path, |at| &path[..at]).to_owned());
            }
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < FIELDS || parts[0] != "5" {
            continue;
        }
        let (Some(day), Ok(size)) = (parts[3].get(..8).filter(|d| d.bytes().all(|b| b.is_ascii_digit())), parts[12].parse::<u64>()) else { continue };
        // A day of removals only is known as well, with nothing in it
        let day = format!("{}-{}-{}", &day[..4], &day[4..6], &day[6..8]);
        if parts[1] == "-" {
            *out.gone.entry(day.clone()).or_default() += 1;
        } else if parts[1] == "=" && parts[7].starts_with("k0") {
            *out.known.entry(day.clone()).or_default() += 1;
        }
        let (sum, new) = (out.days.entry(day.clone()).or_default(), out.uploaded.entry(day).or_default());
        if parts[1] == "!" || matches!(parts[1], "+" | "=") && parts[7].starts_with("k0") {
            *sum = (sum.0 + 1, sum.1 + size);
            (out.files, out.bytes) = (out.files + 1, out.bytes + size);
        }
        if parts[1] == "+" {
            *new += size;
        }
    }
    out.purged = purged.len() as u64;
    Some(out)
}

fn note_records(place: &Place, state: &mut State, at: f64) {
    let folder = place.at(&["bzbackup", "bzdatacenter"]);
    if !std::mem::replace(&mut state.is_sized, true) {
        state.rollbacks.iter_mut().for_each(|r| r["lost_bytes"] = json!(0));
    }
    for (name, changed, size) in like(&folder, "bz_done_", ".dat") {
        let before = state.records.get(&name);
        if before.is_some_and(|b| b.is_sized && b.is_counted && (b.changed - changed).abs() < 1e-3 && b.size == size) {
            continue;
        }
        let Some(mut now) = read_record(&folder.join(&name)) else { continue };
        (now.changed, now.size) = (changed, size);
        if let Some(before) = before.filter(|b| size < b.size) {
            let lost = if before.is_sized { (before.files.saturating_sub(now.files), before.bytes.saturating_sub(now.bytes)) } else { (0, 0) };
            tracing::info!("Backblaze's record {name} got smaller: {} -> {size} bytes, {} files no longer listed", before.size, lost.0);
            state.rollbacks.push(json!({"file": name, "at": at, "old_size": before.size, "new_size": size, "lost_bytes": lost.1, "lost_files": lost.0}));
            keep_newest(&mut state.rollbacks);
        }
        // After Backblaze has put a record back to an older state it lists less than was uploaded, so the larger sum counts
        for (before, (day, sum)) in before.iter().filter(|b| b.is_sized).flat_map(|b| b.days.iter().map(move |d| (b, d))) {
            if now.days.get(day).is_none_or(|n| sum.1 > n.1) {
                now.days.insert(day.clone(), *sum);
                now.uploaded.insert(day.clone(), before.uploaded.get(day).copied().unwrap_or(sum.1));
            }
        }
        state.records.insert(name, now);
    }
}

fn keep_newest(list: &mut Vec<Value>) {
    list.drain(..list.len().saturating_sub(KEEP));
}

/// Results of Backblaze's checks of itself, from where its log was read last.
fn note_log(place: &Place, state: &mut State) {
    const CHECKED: &str = "SelfHealBzDoneFiles - ";
    let folder = place.at(&["bzlogs", "bztransmit"]);
    let found = |list: &mut Vec<Value>, more: Vec<Value>| {
        let mut all: BTreeMap<(String, String), Value> = BTreeMap::new();
        let key = |v: &Value| (v["ts"].as_str().unwrap_or_default().to_owned(), v["result"].as_str().unwrap_or_default().to_owned());
        list.drain(..).chain(more).for_each(|v| drop(all.insert(key(&v), v)));
        *list = all.into_values().collect();
        keep_newest(list);
    };
    for (name, _, size) in like(&folder, "bztransmit", ".log") {
        // One that got shorter was begun again
        let from = state.logs.get(&name).copied().filter(|n| *n <= size).unwrap_or(0);
        if from == size {
            continue;
        }
        let (mut heals, mut repairs, mut failed) = (vec![], vec![], vec![]);
        let cut = |t: &str, n: usize| t.chars().take(n).collect::<String>();
        for line in lines(&folder.join(&name), from) {
            let line = line.trim();
            if let Some((_, result)) = line.split_once(CHECKED) {
                heals.push(json!({"ts": cut(line, 19), "result": cut(result, 300)}));
            } else if line.contains("_DownloadOne_bzdone") && line.contains("placed bz_done file") {
                repairs.push(json!({"ts": cut(line, 19)}));
            } else if let Some(at) = line.find("<verify_failed ") {
                failed.push(json!({"ts": cut(line, 19), "result": cut(&line[at..], 300)}));
            }
        }
        found(&mut state.self_heals, heals);
        found(&mut state.repairs, repairs);
        found(&mut state.failed_checks, failed);
        state.logs.insert(name, size);
    }
}

/// What the records say per day about files that left the backup, or that came without an upload.
fn per_day(state: &State, of: fn(&Record) -> &BTreeMap<String, u64>) -> BTreeMap<&str, u64> {
    let mut all = BTreeMap::new();
    for (day, files) in state.records.values().flat_map(of) {
        *all.entry(day.as_str()).or_default() += files;
    }
    all
}

/// Days of the last weeks on which very many files left the backup, the newest first. Files that only went to another folder
/// are found there without an upload, so about as many of those around that day say that nothing is lost. `backed`: the files
/// in the backup.
pub fn left(state: &State, backed: u64, at: f64) -> Vec<Value> {
    const DAY: f64 = 86_400.0;
    let (gone, known) = (per_day(state, |r| &r.gone), per_day(state, |r| &r.known));
    let least = (backed / 20).clamp(*MANY_GONE.start(), *MANY_GONE.end());
    let since = |days: f64| day(at - days * DAY);
    let one = |(on, files): (&&str, &u64)| {
        let noon = moment(&format!("{on} 12:00:00"))?;
        let (from, to) = (day(noon - MOVES_WITHIN.0 * DAY), day(noon + MOVES_WITHIN.1 * DAY));
        let found: u64 = known.range(from.as_str()..=to.as_str()).map(|(_, n)| n).sum();
        let is_moved = found * 5 >= files * 4;
        let lost = files.saturating_sub(found);
        let is_worth_it = if is_moved { *on >= since(14.0).as_str() } else { lost >= least };
        is_worth_it.then(|| json!({"day": on, "files": if is_moved { *files } else { lost }, "is_moved": is_moved, "is_about": !is_moved && found > 0}))
    };
    gone.range(since(30.0).as_str()..).filter(|(_, n)| **n >= least).rev().filter_map(one).take(3).collect()
}

/// The folders whose files left the backup on a day, those with the most first.
pub fn left_from(place: &Place, on: &str, most: usize) -> Value {
    let wanted: String = on.chars().filter(char::is_ascii_digit).collect();
    let folder = place.at(&["bzbackup", "bzdatacenter"]);
    let began = moment(&format!("{on} 00:00:00")).unwrap_or(0.0) - 86_400.0;
    let mut folders: ahash::AHashMap<String, u64> = ahash::AHashMap::new();
    let mut files = 0u64;
    for (name, changed, _) in like(&folder, "bz_done_", ".dat") {
        let Some(file) = Some(name).filter(|_| changed >= began).and_then(|n| File::open(folder.join(n)).ok()) else { continue };
        for line in BufReader::with_capacity(1 << 20, file).split(b'\n').map_while(Result::ok).filter(|l| l.starts_with(b"5\t-\t")) {
            let line = String::from_utf8_lossy(&line);
            let parts: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
            if parts.len() < 14 || parts[3].get(..8) != Some(wanted.as_str()) {
                continue;
            }
            files += 1;
            let at = parts[13].rfind(['\\', '/']).unwrap_or(0);
            *folders.entry(parts[13][..at].to_owned()).or_default() += 1;
        }
    }
    let count = folders.len();
    let mut folders: Vec<(String, u64)> = folders.into_iter().collect();
    folders.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    folders.truncate(most);
    json!({"files": files, "count": count, "folders": folders.iter().map(|(f, n)| json!({"folder": f, "files": n})).collect::<Vec<_>>()})
}

pub fn sessions(state: &State, limit: usize, at: f64) -> Value {
    // An end belongs to the start before it. Backblaze writes one only for runs that uploaded something
    let (mut runs, mut started) = (vec![], None);
    for (key, (files, bytes)) in &state.sessions {
        let Some((time, kind)) = key.split_once('|') else { continue };
        if kind == "session_start" {
            started = Some(time);
        } else {
            runs.push(json!({"started": started.take().unwrap_or(time), "ended": time, "files": files, "bytes": bytes}));
        }
    }
    runs.reverse();
    runs.truncate(limit);
    let mut days: BTreeMap<&str, (u64, u64, u64)> = BTreeMap::new();
    // One of an earlier version that Backblaze has let go of since can't be read again, and its sizes are wrong
    for (record, (day, sum)) in state.records.values().filter(|r| r.is_sized).flat_map(|r| r.days.iter().map(move |d| (r, d))).filter(|(_, (_, sum))| sum.0 > 0) {
        let all = days.entry(day).or_default();
        *all = (all.0 + sum.0, all.1 + sum.1, all.2 + record.uploaded.get(day).copied().unwrap_or(sum.1));
    }
    let gone = per_day(state, |r| &r.gone);
    for day in gone.keys() {
        days.entry(day).or_default();
    }
    let since = day(at - 30.0 * 86_400.0);
    let lately = days.range(since.as_str()..).fold((0, 0, 0), |a, (_, b)| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
    json!({
        "runs": runs, "uploads": state.uploads.iter().rev().take(limit).map(|(d, (good, bad))| json!({"date": d, "success": good, "fail": bad})).collect::<Vec<_>>(),
        "backup_days": days.iter().rev().take(limit).map(|(d, (files, bytes, new))| json!({"day": d, "files": files, "bytes": bytes, "uploaded": new, "gone": gone.get(d).copied().unwrap_or(0)})).collect::<Vec<_>>(),
        "last_30d": {"files": lately.0, "bytes": lately.1, "uploaded": lately.2},
    })
}

// ---- health

fn parts(version: &str) -> Vec<u64> {
    version.split('.').map(str::parse).collect::<Result<_, _>>().unwrap_or_default()
}

/// The version behind a word in Backblaze's newest log that names one.
fn version_in(folder: &Path, word: &str) -> Option<String> {
    let mut logs = like(folder, "", ".log");
    logs.sort_by(|a, b| b.1.total_cmp(&a.1));
    logs.iter().find_map(|(name, _, size)| {
        let end = lines(&folder.join(name), size.saturating_sub(LOG_END)).join("\n");
        let read = |(at, _): (usize, &str)| {
            let is_start = !end[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
            let version: String = end[at + word.len()..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let version = version.split('.').take(4).collect::<Vec<_>>().join(".");
            (is_start && parts(&version).len() == 4).then_some(version)
        };
        end.match_indices(word).filter_map(read).last()
    })
}

pub fn version(place: &Place, volumes: &Volumes) -> Value {
    let logs = |name: &str| place.at(&["bzlogs", name]);
    let installed = version_in(&logs("bzfilelist"), "version=").or_else(|| version_in(&logs("bzbui"), "running version: ")).unwrap_or_default();
    let about = text(&place.at(&["bzupdates", "clientversion.xml"]));
    let release = about.find("<release").and_then(|at| about[at..].split('>').next()).unwrap_or_default();
    let newest =
        whole_attribute(release, if volumes.is_mac { "mac_version" } else { "win32_version" }).filter(|v| v.bytes().all(|b| b.is_ascii_digit() || b == b'.')).unwrap_or_default();
    let (a, b) = (parts(&installed), parts(newest));
    json!({"installed": installed, "newest": newest, "platform": volumes.platform(), "outdated": !a.is_empty() && !b.is_empty() && a < b})
}

/// When Backblaze replaced its record with an older one from its server and queued the files again, by its own report.
fn sent_again(place: &Place, at: f64) -> Vec<(f64, String, String)> {
    let path = place.report("bzlist_bzdone_retransmit.txt");
    let Some((changed, _)) = state(&path) else { return vec![] };
    let one = |line: &String| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let time = |t: &str| {
            let digits = t.len() == 14 && t.bytes().all(|b| b.is_ascii_digit());
            let text = digits.then(|| format!("{}-{}-{}T{}:{}:{}Z", &t[..4], &t[4..6], &t[6..8], &t[8..10], &t[10..12], &t[12..14]))?;
            Some(text.parse::<jiff::Timestamp>().ok()?.as_second() as f64)
        };
        match words.as_slice() {
            [when, file, why, ..] if time(when).is_some() && why.starts_with("wrong_size") => (time(when).unwrap_or(changed), (*file).to_owned(), (*why).to_owned()),
            _ => (changed, String::new(), String::new()),
        }
    };
    lines(&path, 0).iter().filter(|l| l.contains("wrong_size")).map(one).filter(|e| e.0 >= at - SHOWN_DAYS * 86_400.0).collect()
}

fn purged(state: &State, at: f64) -> Option<(u64, f64)> {
    let recent = state.records.values().filter(|r| r.purged > 0 && r.changed >= at - SHOWN_DAYS * 86_400.0);
    let sum = recent.fold((0, 0.0f64), |a, r| (a.0 + r.purged, a.1.max(r.changed)));
    (sum.0 > 0).then_some(sum)
}

/// A number with a comma after every three digits.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let parts: Vec<&str> = digits.as_bytes().rchunks(3).rev().map(|p| std::str::from_utf8(p).unwrap_or_default()).collect();
    parts.join(",")
}

fn gigabytes(bytes: u64) -> String {
    let text = format!("{:.1}", bytes as f64 / 1e9);
    let (whole, part) = text.split_once('.').unwrap_or((&text, "0"));
    format!("{}.{part} GB", grouped(whole.parse().unwrap_or(0)))
}

/// What is worth knowing about Backblaze's own troubles. Each needs evidence Backblaze wrote itself.
pub fn notices(place: &Place, state: &State, at: f64) -> Vec<Value> {
    let since = at - SHOWN_DAYS * 86_400.0;
    let rollbacks: Vec<(f64, u64)> =
        state.rollbacks.iter().map(|r| (r["at"].as_f64().unwrap_or(0.0), r["lost_bytes"].as_u64().unwrap_or(0))).filter(|(at, lost)| *at >= since && *lost >= ROLLBACK).collect();
    let (mut events, mut source): (Vec<f64>, &str) = (sent_again(place, at).iter().map(|e| e.0).collect(), "Backblaze's own report");
    if events.is_empty() {
        let first = day(since);
        events = state.repairs.iter().filter_map(|r| r["ts"].as_str()).filter(|t| t.get(..10).is_some_and(|d| d >= first.as_str())).map(|t| moment(t).unwrap_or(at)).collect();
        source = "Backblaze's log";
    }
    let note = |id: &str, text: String| json!({"id": id, "level": "info", "text": text});
    let mut out = vec![];
    if let Some(last) = events.iter().copied().max_by(f64::total_cmp) {
        let times = if events.len() == 1 { "once".to_owned() } else { format!("{} times", events.len()) };
        let mut text = format!("Backblaze lost track of files it had already uploaded and queued them again: {times}, last on {} ({source}).", day(last));
        if let Some(most) = rollbacks.iter().map(|r| r.1).max() {
            text += &format!(" Up to {} went back in the queue at once.", gigabytes(most));
        }
        out.push(note("retransmit", text));
    } else {
        let one = |(i, (at, lost)): (usize, &(f64, u64))| {
            let text = format!("Backblaze rolled back its upload record on {}: {} of uploads are no longer listed, so those files may upload again.", day(*at), gigabytes(*lost));
            note(&format!("bz_done_shrink_{i}"), text)
        };
        out.extend(rollbacks.iter().enumerate().map(one));
    }
    if let Some((files, last)) = purged(state, at) {
        let s = if files == 1 { "" } else { "s" };
        out.push(note("purged", format!("Backblaze's server asked it to upload {} file{s} again, last on {}.", grouped(files), day(last))));
    }
    out
}

/// Drives whose last scan broke off.
pub fn issues(volumes: &Volumes) -> Vec<String> {
    volumes.all.iter().filter(|v| crate::build::is_cut_short(&v.list)).map(|v| format!("Backblaze's last scan of {} broke off before it was done. Its next scan usually puts that right.", v.label)).collect()
}

// ---- for the report about problems

fn without_paths(text: &str) -> String {
    let begins = |t: &str| {
        let is_letter = t.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && t.get(1..3) == Some(":\\");
        is_letter || ["/Users/", "/Volumes/", "/home/"].iter().any(|p| t.starts_with(p))
    };
    let (mut out, mut rest) = (String::new(), text);
    while let Some(c) = rest.chars().next() {
        if begins(rest) {
            out.push_str("<path>");
            rest = rest.find(|c: char| c.is_whitespace() || c == '"' || c == '\'').map_or("", |at| &rest[at..]);
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The state of the drives, the queue, and Backblaze's own troubles, without a single path.
pub fn for_report(place: &Place, kept: &State, indexed: &[String], at: f64) -> Vec<String> {
    if !place.exists() {
        return vec!["  Backblaze data folder not found".into()];
    }
    let volumes = place.volumes();
    let mut out = vec![];
    for (i, v) in volumes.all.iter().enumerate() {
        let size = state(&v.list).map_or("missing".to_owned(), |(_, size)| format!("{size} bytes"));
        // A Mac's drives have names their owner gave them
        let name = match (volumes.is_mac, v.mount.as_str()) {
            (false, _) => format!("Drive {}", v.key),
            (true, "/") => "Startup disk".into(),
            _ => format!("External drive {}", i + 1),
        };
        let scan = if crate::build::is_cut_short(&v.list) { "aborted scan" } else { "ok" };
        out.push(format!("  {name}: filelist {size}, {scan}, {}", if indexed.contains(&v.key) { "in the index" } else { "not in the index" }));
    }
    let version = version(place, &volumes);
    let shown = |v: &Value| v.as_str().filter(|v| !v.is_empty()).unwrap_or("unknown").to_owned();
    out.push(format!("  Backblaze version: {} (newest {})", shown(&version["installed"]), shown(&version["newest"])));
    let queue = queue_files(place);
    out.push(match queue.iter().map(|f| f.1).max_by(f64::total_cmp) {
        Some(written) => {
            format!("  Upload queue file: {} file(s), {} bytes, written {} min ago", queue.len(), queue.iter().map(|f| f.2).sum::<u64>(), ((at - written) / 60.0) as i64)
        }
        None => "  Upload queue file: none".into(),
    });
    let left = remaining(place);
    out.push(format!("  Backblaze reports left: {} files, {} bytes", shown(&left["remaining_files"]), shown(&left["remaining_bytes"])));
    let events = sent_again(place, at);
    out.push(if events.is_empty() { "  Retransmit report: none".into() } else { format!("  Retransmit report: {} recent wrong_size line(s)", events.len()) });
    let last = |all: &[Value], n: usize| all[all.len().saturating_sub(n)..].to_vec();
    out.extend(events[events.len().saturating_sub(5)..].iter().map(|(at, file, why)| format!("    {} {file} {why}", local(*at).date())));
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    out.extend(last(&kept.rollbacks, 5).iter().map(|r| {
        format!(
            "  Upload record got smaller: {} {} -> {} bytes, {} files / {} bytes no longer listed",
            text(&r["file"]),
            r["old_size"],
            r["new_size"],
            r["lost_files"],
            r["lost_bytes"]
        )
    }));
    out.extend(purged(kept, at).map(|(files, last)| format!("  Purged lines: {files} file(s), last record change {}", day(last))));
    out.extend(last(&kept.repairs, 5).iter().map(|r| format!("  Upload record replaced by the server's copy: {}", text(&r["ts"]))));
    out.extend(last(&kept.failed_checks, 5).iter().map(|r| format!("  Check failed {}: {}", text(&r["ts"]), without_paths(&text(&r["result"])))));
    out.extend(last(&kept.self_heals, 10).iter().map(|r| format!("  Self-heal {}: {}", text(&r["ts"]), without_paths(&text(&r["result"])))));
    out
}
