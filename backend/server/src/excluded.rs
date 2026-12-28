//! What is on this computer but in none of its backups: each folder's size on disk beside what the newest snapshots
//! hold of it.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use kopialens_index::ignore::{Rule, leaves_out};
use kopialens_index::scope::{Per, Scope, children, total};
use kopialens_index::search::{Filter, Test};
use kopialens_index::source::{Source, separator_of};
use kopialens_index::text::lower;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::disk::{self, Entry, Provider};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, backblaze, computers, drive_lists, drives, everything, kopia, sent, times};

/// How long a listing is good for, so that going back and forth is immediate.
const FRESH: Duration = Duration::from_secs(120);
const KEPT: usize = 200;

#[derive(Default)]
pub struct Listings(Mutex<HashMap<String, (Instant, Value)>>);

impl Listings {
    /// Counting changes the disk's side of all of them, and so does another setting.
    pub fn forget(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }
}

/// Where to look for what a rule fits: the folders it names from the root on, a pattern for the name, and whether it
/// is about folders only.
fn places_of(rule: &str) -> (Vec<&str>, &str, bool) {
    let text = rule.trim();
    let names: Vec<&str> = text.split('/').filter(|n| !n.is_empty()).collect();
    let Some((last, above)) = names.split_last() else { return (vec![], "*", text.ends_with('/')) };
    let has = |n: &str, any: &str| n.contains(|c| any.contains(c));
    let name = if last.contains("**") || has(last, "[]{}\\") { "*" } else { last };
    let named = if text.starts_with('/') { above.iter().copied().take_while(|n| !has(n, "*?[]{}\\")).collect() } else { vec![] };
    (named, name, text.ends_with('/'))
}

/// What one rule of a source's list keeps out of it, as it lies on the disk now.
pub fn left_out_by(app: &App, source: &Source, list: &[String], which: usize, limit: usize) -> Value {
    const LOOKED_AT: usize = 20_000;
    let mut state = disk::status(app, false);
    if drive_lists::has(app, &source.root) {
        (state["provider"], state["available"], state["note"]) = (json!("list"), json!(true), json!(""));
    }
    let said = |note: &str| json!({"provider": state["provider"], "items": [], "total": 0, "bytes": 0, "capped": false, "note": note});
    if state["available"] != true {
        return said(state["note"].as_str().unwrap_or_default());
    }
    let rules = match list.iter().map(|r| Rule::new(r)).collect::<Result<Vec<_>, _>>() {
        Ok(rules) => rules,
        Err(e) => return said(&format!("This rule cannot be read: {e}")),
    };
    if rules[which].negated {
        return said("This rule brings files back into the backup rather than keeping them out.");
    }
    let (named, name, only_folders) = places_of(&list[which]);
    let base = format!("{}{}", source.root.trim_end_matches(source.separator), source.separator);
    let start = if named.is_empty() { source.root.clone() } else { format!("{base}{}", named.join(&source.separator.to_string())) };
    if !std::path::Path::new(&start).is_dir() {
        return said("Nothing at this location on disk.");
    }
    let (found, is_all) = disk::find(app, &start, &[name], only_folders, LOOKED_AT);
    let written = |p: &str| if source.case_sensitive { p.to_owned() } else { lower(p) };
    let (begins, skipped) = (written(&base), base.chars().count());
    let mut folders: HashMap<Vec<char>, bool> = HashMap::new();
    let mut hits: Vec<disk::Hit> = found
        .into_iter()
        .filter(|hit| {
            if !written(&hit.path).starts_with(&begins) {
                return false;
            }
            let path: Vec<char> = std::iter::once('/').chain(hit.path.chars().skip(skipped).map(|c| if c == source.separator { '/' } else { c })).collect();
            // Below a folder that is left out, that folder's rule is the one that counts
            let is_below = path.iter().enumerate().skip(1).filter(|(_, c)| **c == '/').any(|(i, _)| {
                let above = &path[..i];
                folders.get(above).copied().unwrap_or_else(|| {
                    let is_out = leaves_out(&rules, above, true).is_some();
                    folders.insert(above.to_vec(), is_out);
                    is_out
                })
            });
            !is_below && leaves_out(&rules, &path, hit.is_folder) == Some(which)
        })
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.size.unwrap_or(0)));
    let mut note = state["note"].as_str().unwrap_or_default().to_owned();
    if !is_all {
        note = format!("{note} The search stopped early; there may be more.").trim_start().to_owned();
    }
    let items: Vec<Value> = hits.iter().take(limit.max(1)).map(|h| json!({"path": h.path, "size": h.size, "is_dir": h.is_folder})).collect();
    json!({
        "provider": state["provider"], "items": items, "total": hits.len(), "bytes": hits.iter().filter_map(|h| h.size).sum::<u64>(),
        "capped": !is_all || hits.len() > limit, "note": note,
    })
}

/// Repositories that count as a backup. One for trying things out must not make a folder look safe.
fn counting(app: &App) -> Vec<Repo> {
    with_index(app).0
}

/// The same, and those of them that have no index yet, with their names.
pub fn with_index(app: &App) -> (Vec<Repo>, Vec<Value>) {
    let list = app.repos.list();
    let all = list.all.iter().filter(|r| r.kind == "kopia" && r.record.get("counts_as_backup").is_none_or(kopialens_state::settings::truth)).cloned();
    let (with, without): (Vec<Repo>, Vec<Repo>) = all.partition(|r| app.indexes.folder(&r.id).join("manifest.json").is_file() || app.indexes.waiting(&r.id).is_some());
    let name = |r: &Repo| json!({"repo": r.id, "name": r.record["name"], "part": "index", "why": null});
    (with, without.iter().map(name).collect())
}

/// The sources whose files these are: those of a computer, or all for an empty name. `None`: this computer's, by the
/// name the repository's snapshots know it under.
pub fn of_computer(app: &App, repo: &Repo, computer: Option<&str>) -> String {
    match computer {
        Some(name) => name.to_lowercase(),
        None => crate::policies::client_of(app, repo).ok().and_then(|c| c["host"].as_str().map(str::to_lowercase)).unwrap_or_default(),
    }
}

/// What the newest snapshots hold of something.
#[derive(Clone, Default)]
pub struct Backed {
    pub size: u64,
    pub files: u64,
    is_file: bool,
    last: Option<i64>,
    pub repos: BTreeSet<String>,
    /// Bytes and files Backblaze holds. They stand beside kopia's and are never added to them.
    in_backblaze: (u64, u64),
}

impl Backed {
    /// Adds to a line which repositories hold it, and since when.
    pub fn tell(&self, line: &mut Value) {
        line["repo"] = json!(self.repos.iter().cloned().collect::<Vec<_>>().join("+"));
        line["last_backed"] = json!(self.last.map(times::iso).unwrap_or_default());
        (line["bz_backed_bytes"], line["bz_backed_files"]) = (json!(self.in_backblaze.0), json!(self.in_backblaze.1));
    }
}

/// What kopia's repositories and Backblaze hold of a folder, by the name of what is directly in it.
pub fn beside(app: &App, path: &str, computer: Option<&str>, has_backblaze: bool) -> Result<HashMap<String, Backed>, Refusal> {
    let mut backed = backed_children(app, path, computer)?;
    if has_backblaze {
        for (name, files, bytes) in backblaze::backed_children(app, path).unwrap_or_default() {
            let one = backed.entry(name).or_default();
            one.repos.insert(backblaze::ID.into());
            one.in_backblaze = (bytes, files);
        }
    }
    Ok(backed)
}

/// Every file counts once, however many sources of a repository hold it.
fn held_by(index: &kopialens_index::index::Index, computer: &str) -> Filter {
    let sources = index.sources.iter().filter(|s| computer.is_empty() || s.host == computer).map(|s| s.key.clone()).collect();
    Filter { latest_only: true, sources: Some(sources), ..Filter::default() }
}

/// What the backups hold of a folder, by the name of what is directly in it.
pub fn backed_children(app: &App, folder: &str, computer: Option<&str>) -> Result<HashMap<String, Backed>, Refusal> {
    let is_folded = separator_of(folder) == '\\';
    let mut out: HashMap<String, Backed> = HashMap::new();
    for repo in counting(app) {
        let (path, computer) = (folder.to_owned(), of_computer(app, &repo, computer));
        let found = app.wait(app.ask(&repo.id, move |index, stop| {
            let filter = held_by(index, &computer);
            let all = children(index, &Scope::path(index, &path), &Test::new(index, &filter), Per::Path, stop)?;
            Ok(all.into_iter().map(|c| (c.name, c.is_folder, c.sum.files, c.sum.size, index.rows.dates[c.sum.last_seen as usize])).collect::<Vec<_>>())
        }))?;
        for (name, is_folder, files, size, last) in found {
            let one = out.entry(if is_folded { name.to_lowercase() } else { name }).or_default();
            one.size += size;
            one.files += files;
            one.is_file |= !is_folder;
            one.last = one.last.max(Some(last));
            one.repos.insert(repo.id.clone());
        }
    }
    Ok(out)
}

/// Bytes and files the newest snapshots hold below a path.
pub fn backed_below(app: &App, path: &str, computer: Option<&str>) -> Result<(u64, u64), Refusal> {
    let (mut size, mut files) = (0, 0);
    for repo in counting(app) {
        let (path, computer) = (path.to_owned(), of_computer(app, &repo, computer));
        let sum = app.wait(app.ask(&repo.id, move |index, stop| Ok(total(index, &Scope::path(index, &path), &Test::new(index, &held_by(index, &computer)), Per::Path, stop)?)))?;
        size += sum.size;
        files += sum.files;
    }
    Ok((size, files))
}

/// When the newest snapshot was taken, over all repositories, on this computer's clock like the times of its files. A file
/// changed since can't be in one yet.
fn newest(app: &App) -> Result<String, Refusal> {
    let mut out = String::new();
    for repo in counting(app) {
        let last = app.wait(app.ask(&repo.id, |index, _| Ok(index.snapshots.start.iter().max().copied())))?;
        out = out.max(last.map(times::here).unwrap_or_default());
    }
    Ok(out)
}

/// One line of the listing, and how many files its folder holds, where that is known.
fn line(entry: &Entry, backed: Option<&Backed>, newest: &str, tolerance: f64) -> Value {
    let nothing = Backed::default();
    let held = backed.unwrap_or(&nothing);
    let repos = held.repos.iter().cloned().collect::<Vec<_>>().join("+");
    let (on_disk, tenth) = (entry.size.unwrap_or(0), |n: f64| (n * 10.0).round() / 10.0);
    let mut out = json!({
        "name": entry.name, "is_dir": entry.is_folder, "disk_bytes": on_disk, "last_backed": held.last.map(times::iso).unwrap_or_default(), "repo": repos, "bz_backed_bytes": held.in_backblaze.0, "bz_backed_files": held.in_backblaze.1,
        "mtime": entry.changed, "total_size": on_disk,
    });
    if entry.is_folder {
        let missing = on_disk.saturating_sub(held.size);
        let share = if on_disk > 0 { missing as f64 / on_disk as f64 } else { 0.0 };
        let status = match (entry.size, entry.state) {
            (None, Some("counting")) => "counting",
            (None, Some("other_disk")) => "other_disk",
            (None, _) => "not_counted",
            (Some(0), _) => "empty",
            _ if held.size == 0 => "excluded",
            _ if share <= tolerance => "backed",
            _ => "partial",
        };
        let is_known = entry.size.is_some();
        out["backed_bytes"] = json!(held.size);
        out["excluded_bytes"] = json!(if is_known { missing } else { 0 });
        out["pct_excluded"] = json!(is_known.then(|| tenth(share * 100.0)));
        out["backed_files"] = json!(held.files);
        out["status"] = json!(status);
        out["counted_at"] = json!(entry.counted_at);
    } else {
        let changed: String = entry.changed.replace('T', " ").chars().take(19).collect();
        let status = if held.is_file {
            "backed"
        } else if !newest.is_empty() && changed.as_str() > newest {
            "new"
        } else {
            "excluded"
        };
        out["backed_bytes"] = json!(if held.is_file { on_disk } else { 0 });
        out["excluded_bytes"] = json!(if held.is_file { 0 } else { on_disk });
        out["pct_excluded"] = json!(if held.is_file { 0 } else { 100 });
        out["backed_files"] = json!(u8::from(held.is_file));
        out["status"] = json!(status);
    }
    out
}

/// Files in each folder, asked a few at a time: Everything answers each at once, but starting `es` takes a moment.
fn counts(app: &App, folder: &str, lines: &[Value], entries: &[Entry]) -> Vec<Option<u64>> {
    let asks_everything = disk::provider(app) == Some(Provider::Everything);
    let (separator, base) = (separator_of(folder), folder.trim_end_matches(separator_of(folder)));
    let out: Vec<Mutex<Option<u64>>> = entries.iter().map(|e| Mutex::new(e.files)).collect();
    let open: Vec<usize> = (0..entries.len())
        .filter(|i| asks_everything && entries[*i].is_folder && entries[*i].files.is_none() && !["counting", "not_counted", "other_disk"].iter().any(|s| lines[*i]["status"] == *s))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..open.len().min(16) {
            threads.spawn(|| {
                while let Some(i) = open.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let found = everything::count(app, &format!("{base}{separator}{}", entries[*i].name));
                    *out[*i].lock().unwrap_or_else(PoisonError::into_inner) = found;
                }
            });
        }
    });
    out.into_iter().map(|c| c.into_inner().unwrap_or_else(PoisonError::into_inner)).collect()
}

/// Only a developer's copy still offers to leave a repository out. In any other, nobody who once did could take it back.
pub fn count_all_again(app: &App) {
    if app.is_demo || app.stand_in.is_some() || crate::notes::is_included() {
        return;
    }
    let is_left_out = |r: &&Repo| !r.demo && r.record["sample"] != true && r.record.get("counts_as_backup").is_some_and(|c| !kopialens_state::settings::truth(c));
    for repo in app.repos.list().all.iter().filter(is_left_out) {
        if let Err(e) = app.repos.set(&repo.id, vec![("counts_as_backup", json!(true))]) {
            tracing::warn!("repository {}: it still doesn't count as a backup: {e}", repo.id);
        }
    }
}

fn listing(app: &App, folder: &str, tolerance: f64, drive: Option<&str>) -> Result<Value, Refusal> {
    if let Some(listed) = drive_lists::excluded(app, folder, drive)? {
        return Ok(listed);
    }
    if drives::choice(app).drives.iter().any(|d| !d.computer.is_empty() && Some(d.id.as_str()) == drive) {
        return Err(Refusal::missing("The list of this drive hasn't come in yet."));
    }
    let is_folded = separator_of(folder) == '\\';
    let key = format!("{tolerance} {}", if is_folded { folder.to_lowercase() } else { folder.to_owned() });
    if let Some((at, kept)) = app.excluded.0.lock().unwrap_or_else(PoisonError::into_inner).get(&key)
        && at.elapsed() < FRESH
    {
        return Ok(kept.clone());
    }
    let entries = disk::children(app, folder);
    // Another computer's files are compared with that computer's backups, by its own rules for names
    let elsewhere = disk::backed_up_as(app, folder);
    let (path, computer) = elsewhere.as_ref().map_or((folder, None), |(path, computer)| (path.as_str(), Some(computer.as_str())));
    let backed = beside(app, path, computer, elsewhere.is_none())?;
    let (newest, is_theirs_folded) = (newest(app)?, separator_of(path) == '\\');
    let name = |e: &Entry| if is_theirs_folded { e.name.to_lowercase() } else { e.name.clone() };
    let mut items: Vec<Value> = entries.iter().map(|e| line(e, backed.get(&name(e)), &newest, tolerance)).collect();
    let files = counts(app, folder, &items, &entries);
    for (item, count) in items.iter_mut().zip(files) {
        let all = if item["is_dir"] == true { count.unwrap_or(0) } else { 1 };
        item["total_files"] = json!(all);
        item["excluded_files"] = json!(all.saturating_sub(item["backed_files"].as_u64().unwrap_or(0)));
    }
    items.sort_by_cached_key(|i| (i["is_dir"] != true, std::cmp::Reverse(i["excluded_bytes"].as_u64()), i["name"].as_str().unwrap_or_default().to_lowercase()));
    let sum = |name: &str| items.iter().filter_map(|i| i[name].as_u64()).sum::<u64>();
    let with = |status: &str| items.iter().filter(|i| i["status"] == status).count();
    let oldest = items.iter().filter_map(|i| i["counted_at"].as_f64()).min_by(f64::total_cmp);
    let is_unknown = entries.is_empty() && disk::provider(app) == Some(Provider::Everything) && disk::is_not_indexed(folder);
    let out = json!({
        "folder": folder, "total_excluded": sum("excluded_bytes"), "total_backed": sum("backed_bytes"), "count": items.len(), "counting": with("counting"), "not_counted": with("not_counted"),
        "counted_at": oldest, "notes": app.disk.notes(folder), "not_indexed": is_unknown, "backed_up_as": elsewhere.map(|(path, computer)| json!({"path": path, "computer": computer})), "items": items,
    });
    if out["counting"] == 0 {
        let mut kept = app.excluded.0.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() >= KEPT {
            kept.retain(|_, (at, _)| at.elapsed() < FRESH);
        }
        kept.insert(key, (Instant::now(), out.clone()));
    }
    Ok(out)
}

/// Looking at the disk takes a moment, so it is done away from the threads that serve requests.
async fn apart<T: Send + 'static>(app: &Shared, work: impl FnOnce(&App) -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || work(&app)).await.map_err(|e| Refusal::failed(e.to_string()))?
}

/// What stands for a drive whose numbers aren't known.
fn without_numbers(state: &str) -> Value {
    json!({"total_size": null, "total_files": null, "state": state, "counting": state == "counting", "counted_at": null, "backed_bytes": 0, "backed_files": 0, "excluded_bytes": 0, "excluded_files": 0})
}

/// A drive by its list. `None`: it has none. One that is damaged keeps the others from nothing.
fn by_list(app: &App, id: &str) -> Result<Option<Value>, Refusal> {
    match drive_lists::whole(app, id) {
        Err(e) if drive_lists::is_damaged(&e) => Ok(Some(without_numbers("damaged"))),
        other => other,
    }
}

fn drive(app: &App, d: &disk::Drive) -> Result<Value, Refusal> {
    let elsewhere = d.place.as_ref().and_then(|_| disk::backed_up_as(app, &d.path));
    let choice = drives::choice(app);
    if let Some(chosen) = choice.ours().find(|c| c.path == d.path) {
        // While its first list is on its way there is nothing right to say yet, and Everything answers nothing else while it helps
        let is_coming = || drives::is_at_work(app, &chosen.id, drives::What::List).then(|| without_numbers("counting"));
        if let Some(mut out) = by_list(app, &chosen.id)?.or_else(is_coming) {
            let in_backblaze = if d.place.is_some() { (0, 0) } else { backblaze::backed_drive(app, &d.path) };
            for (name, value) in [
                ("path", json!(d.path)),
                ("used", json!(d.used)),
                ("drive", json!(chosen.id)),
                ("place", json!(d.place.is_some())),
                ("bz_backed_bytes", json!(in_backblaze.1)),
                ("bz_backed_files", json!(in_backblaze.0)),
                ("backed_up_as", elsewhere.map_or(Value::Null, |(path, computer)| json!({"path": path, "computer": computer}))),
            ] {
                out[name] = value;
            }
            return Ok(out);
        }
    }
    let is_waiting = everything::is_helping() && disk::provider(app) == Some(Provider::Everything);
    let (size, files, state, at) = if is_waiting { (None, None, "counting", None) } else { disk::drive(app, &d.path) };
    let (backed, backed_files) = match &elsewhere {
        Some((path, computer)) => backed_below(app, path, Some(computer))?,
        None => backed_below(app, &d.path, None)?,
    };
    let in_backblaze = if d.place.is_some() { (0, 0) } else { backblaze::backed_drive(app, &d.path) };
    Ok(json!({
        "path": d.path, "used": d.used, "total_size": size, "total_files": files, "counting": state == "counting", "state": state, "counted_at": at, "backed_bytes": backed,
        "backed_files": backed_files, "excluded_bytes": size.unwrap_or(0).saturating_sub(backed), "excluded_files": files.unwrap_or(0).saturating_sub(backed_files), "bz_backed_bytes": in_backblaze.1,
        "bz_backed_files": in_backblaze.0, "place": d.place.is_some(), "backed_up_as": elsewhere.map(|(path, computer)| json!({"path": path, "computer": computer})),
    }))
}

/// The drives of other computers, as their lists say.
fn drives_elsewhere(app: &App) -> Result<Vec<Value>, Refusal> {
    let choice = drives::choice(app);
    let one = |d: &drives::Chosen| {
        let computer = choice.computer(&d.id)?;
        let row = || {
            let mut out = by_list(app, &d.id)?.unwrap_or_else(|| without_numbers("not_counted"));
            for (name, value) in [
                ("path", json!(d.path)),
                ("used", computers::used(app, &computer.id, &d.id)),
                ("drive", json!(d.id)),
                ("place", json!(false)),
                ("computer", json!(computer)),
                ("here", json!(app.computers.is_here(&computer.id))),
                ("bz_backed_bytes", json!(0)),
                ("bz_backed_files", json!(0)),
                ("backed_up_as", Value::Null),
            ] {
                out[name] = value;
            }
            Ok(out)
        };
        Some(row())
    };
    choice.drives.iter().filter(|d| d.on).filter_map(one).collect()
}

/// Every drive with its real numbers.
pub async fn drives(app: Shared, _: Asked) -> Answer {
    let state = apart(&app, |app| Ok(disk::status(app, false))).await?;
    let has_lists = apart(&app, |app| Ok(drives::choice(app).set_up.is_some())).await?;
    let mut all =
        if state["available"] == true || has_lists { apart(&app, |app| disk::drives(app).iter().map(|d| drive(app, d)).collect::<Result<Vec<_>, _>>()).await? } else { vec![] };
    all.extend(apart(&app, drives_elsewhere).await?);
    let without = with_index(&app).1;
    sent(json!({"drives": all, "everything_ok": state["available"] == true || has_lists, "has_lists": has_lists, "without": without, "disk_lookup": state}))
}

pub async fn list(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (path, of) = (q.text_or("path", ""), q.text("drive"));
    q.checked()?;
    if path.is_empty() {
        return Err(Refusal::bad("path is required (use /excluded/drives for roots)"));
    }
    let tolerance = app.own.settings.get("excluded_tolerance").as_f64().filter(|t| *t != 0.0).unwrap_or(0.05);
    let mut out = apart(&app, move |app| listing(app, &path, tolerance, of.as_deref())).await?;
    out["scans"] = json!(app.disk.shown());
    sent(out)
}

/// Commands that would back a path up, one for each repository.
pub async fn commands(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let path = q.text_or("path", "");
    q.checked()?;
    if path.is_empty() {
        return Err(Refusal::bad("path is required"));
    }
    let list = app.repos.list();
    let one = |r: &Repo| -> Option<Value> {
        let command = kopia::whole(&app.repo(&r.id).ok()?, &["snapshot", "create", &path]).ok()?;
        Some(json!({"repo": r.id, "name": r.record["name"], "command": kopia::as_run(&[command])}))
    };
    sent(json!({"path": path, "commands": list.all.iter().filter(|r| r.kind == "kopia").filter_map(one).collect::<Vec<_>>()}))
}

// ---- the disk lookup

pub async fn status(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let is_new = q.yes("refresh");
    q.checked()?;
    sent(apart(&app, move |app| Ok(disk::status(app, is_new))).await?)
}

pub async fn count(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let path = b.needed("path").trim().to_owned();
    b.checked()?;
    if apart(&app, |app| Ok(disk::provider(app))).await? != Some(Provider::Scan) {
        return Err(Refusal::Said(StatusCode::CONFLICT, "The KopiaLens scanner is off.".into()));
    }
    if path.is_empty() {
        return Err(Refusal::bad("path is required"));
    }
    app.excluded.forget();
    sent(json!({"scan": apart(&app, move |app| Ok(disk::count(app, &path))).await?}))
}

pub async fn stop(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let id = b.whole("id");
    b.checked()?;
    app.excluded.forget();
    sent(json!({"stopped": app.disk.stop(id as u64)}))
}

/// Somebody left the page: what it asked for needn't go on. What was asked for by hand does.
pub async fn left(app: Shared, _: Asked) -> Answer {
    app.disk.left();
    sent(json!({"ok": true}))
}

/// Every computer the backups name.
pub async fn computers(app: Shared, _: Asked) -> Answer {
    let found = apart(&app, |app| {
        let list = app.repos.list();
        let listings: Vec<Arc<crate::listing::Listing>> = list.all.iter().filter(|r| r.kind == "kopia").filter_map(|r| app.listing(&r.id).ok()).collect();
        let host = |key: &str| key.split(':').next().and_then(|who| who.split_once('@')).map(|(_, h)| h.to_lowercase()).filter(|h| !h.is_empty());
        Ok(listings.iter().flat_map(|l| l.keys().into_iter().filter_map(host).collect::<Vec<_>>()).collect::<BTreeSet<String>>())
    });
    sent(json!({"computers": found.await?}))
}
