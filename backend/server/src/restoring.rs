//! What a restore would write: where each thing lands on this computer, and how that compares with what is
//! there already. Nothing here restores anything.

use std::collections::{HashMap, HashSet};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::http::{HeaderValue, header};
use axum::response::IntoResponse;
use kopialens_index::Error;
use kopialens_index::history::IdTexts;
use kopialens_index::holding::names_below;
use kopialens_index::panel::states;
use kopialens_index::source::Source;
use kopialens_state::audit::Entry;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::fresh::{Folder, Reader, Thing, portion};
use crate::listing::Listing;
use crate::refusal::Refusal;
use crate::snapshots::holding;
use crate::{Answer, App, Shared, sent, times};

/// Files compared for one preview. A full check has no limit.
const COMPARED: usize = 100_000;
const PATHS_SHOWN: usize = 200;
const PATHS_LISTED: usize = 5000;
const CHECKS_KEPT: usize = 10;
const ARCHIVES: [&str; 4] = [".zip", ".tar", ".tar.gz", ".tgz"];

struct Item {
    source: String,
    path: String,
    snapshot: Option<String>,
    content: Option<String>,
    /// The version the snapshot holds.
    is_version: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Folder,
    Original,
    Beside,
}

struct Plan {
    items: Vec<Item>,
    target: Target,
    mode: String,
    folder: String,
    delete_extra: bool,
    is_compared: bool,
    shown: usize,
}

impl Plan {
    fn asked(asked: &Asked) -> Result<(String, Plan), Refusal> {
        let mut b = asked.body()?;
        let repo = b.needed("repo");
        let mode = b.text("target_mode").unwrap_or_else(|| "folder".into());
        let folder = b.text("target").unwrap_or_default().trim().to_owned();
        let is_compared = b.value.get("preview").is_none() || b.yes("preview");
        let shown = b.count("paths_shown", PATHS_SHOWN).clamp(1, PATHS_LISTED);
        let delete_extra = b.map("options").get("delete_extra").is_some_and(kopialens_state::settings::truth);
        let items = b.objects("items", |b| Item {
            source: b.needed("source"),
            path: b.needed("full_path"),
            snapshot: b.text("snapshot_id"),
            content: b.text("content_id"),
            is_version: b.yes("version"),
        });
        b.checked()?;
        if items.is_empty() {
            return Err(Refusal::bad("nothing to restore"));
        }
        let target = match mode.as_str() {
            "folder" => Target::Folder,
            "original" => Target::Original,
            "beside" => Target::Beside,
            _ => return Err(Refusal::bad("unknown target")),
        };
        if target == Target::Folder && folder.is_empty() {
            return Err(Refusal::bad("Pick a destination folder."));
        }
        Ok((repo, Plan { items, target, mode, folder, delete_extra, is_compared, shown }))
    }
}

/// The thing in the repository that an item stands for.
struct Found {
    name: String,
    object: String,
    folder: Option<Folder>,
    size: u64,
    files: u64,
    changed: String,
    snapshot: String,
    snapshot_time: String,
    /// What kopia is told to restore: a place in a snapshot, which brings a file's time and rights along, or
    /// the bare object when no snapshot holds it any more.
    restored_from: String,
    /// Set for a version somebody picked: no snapshot holds it any more.
    is_expired: Option<bool>,
}

fn name_of(source: &Source, path: &str) -> String {
    path.trim_end_matches(source.separator).rsplit(source.separator).next().unwrap_or_default().to_owned()
}

fn resolve(reader: &mut Reader, listing: &Listing, source: &Source, item: &Item) -> Result<Found, Refusal> {
    let index = reader.index();
    let name = name_of(source, &item.path);
    let snapshots = listing.get(&source.key).unwrap_or_default();
    let place = |snapshot: &str| std::iter::once(snapshot).chain(names_below(source, &item.path).unwrap_or_default()).collect::<Vec<_>>().join("/");

    let row = index.find_source(&source.key).and_then(|s| index.find_row(s, &item.path));
    if item.content.is_some() || item.is_version && item.snapshot.is_some() {
        let mut ids = IdTexts::contents(index)?;
        let mut all = vec![];
        for v in row.map(|r| states(index, r)).transpose()?.unwrap_or_default() {
            all.push((index.snapshots.id[v.snapshot].clone(), ids.get(v.object)?, v.size, index.snapshots.start[v.snapshot]));
        }
        let of_snapshot = all.iter().find(|v| Some(&v.0) == item.snapshot.as_ref());
        if let Some(content) = item.content.clone().or_else(|| of_snapshot.map(|v| v.1.clone())) {
            // The same content can come back after a change: then the snapshot that was picked counts
            let same: Vec<_> = all.iter().filter(|v| v.1 == content).collect();
            let pick = same.iter().find(|v| Some(&v.0) == item.snapshot.as_ref()).or(same.first());
            let size = pick.map_or(0, |p| p.2);
            let (mut snapshot, mut time) = pick.map_or_else(|| (item.snapshot.clone().unwrap_or_default(), String::new()), |p| (p.0.clone(), times::iso(p.3)));
            let mut is_live = snapshots.iter().any(|s| s.id == snapshot);
            if !is_live && let Some(h) = holding(reader, listing, source, &item.path)?.holders.into_iter().find(|h| h.object == content) {
                (is_live, snapshot, time) = (true, h.snapshot.id, h.snapshot.start);
            }
            return Ok(Found {
                name,
                folder: None,
                size,
                files: 1,
                changed: String::new(),
                restored_from: if is_live { place(&snapshot) } else { content.clone() },
                object: content,
                snapshot,
                snapshot_time: time,
                is_expired: Some(!is_live),
            });
        }
    }
    if names_below(source, item.path.trim_end_matches(source.separator)).is_some_and(|n| n.is_empty()) {
        let newest = snapshots.iter().filter(|s| item.snapshot.as_ref().is_none_or(|i| *i == s.id)).max_by(|a, b| a.start.cmp(&b.start));
        let s = newest.ok_or_else(|| Refusal::missing("That snapshot no longer exists."))?;
        let root = source.root.trim_end_matches(source.separator);
        let plain = name.trim_end_matches(':');
        return Ok(Found {
            name: if plain.is_empty() { root.to_owned() } else { plain.to_owned() },
            object: s.root.clone().unwrap_or_default(),
            folder: Some(reader.roots(&source.key, &[s])?.remove(0)),
            size: s.root_size,
            files: s.files,
            changed: s.root_changed.clone(),
            snapshot: s.id.clone(),
            snapshot_time: s.start.clone(),
            restored_from: s.id.clone(),
            is_expired: None,
        });
    }
    let held = holding(reader, listing, source, &item.path)?;
    let is_asked = |id: &String| item.snapshot.as_ref().is_none_or(|i| i == id);
    let h = held.holders.into_iter().find(|h| is_asked(&h.snapshot.id)).ok_or_else(|| match held.unknown.iter().find(|(id, _)| is_asked(id)) {
        Some((_, why)) => Refusal::failed(why),
        None => Refusal::missing(format!("{name} is not in any current snapshot.")),
    })?;
    let (folder, files) = match h.entry.thing {
        Thing::Folder { at, files } => (Some(at), files),
        Thing::File { .. } => (None, 1),
    };
    Ok(Found {
        name,
        object: h.object,
        folder,
        size: h.entry.size,
        files,
        changed: h.entry.time.map(times::kopia).unwrap_or_default(),
        restored_from: place(&h.snapshot.id),
        snapshot: h.snapshot.id,
        snapshot_time: h.snapshot.start,
        is_expired: None,
    })
}

// ---- names and places on this computer

/// Whether a path from a backup can be one on this computer.
fn is_possible_here(path: &str) -> bool {
    if !cfg!(windows) {
        return path.starts_with('/');
    }
    let c: Vec<char> = path.chars().take(3).collect();
    let slash = |c: Option<&char>| matches!(c, Some('/' | '\\'));
    matches!(c.first(), Some(d) if d.is_ascii_alphabetic()) && c.get(1) == Some(&':') && slash(c.get(2)) || slash(c.first()) && slash(c.get(1)) && c.len() > 2 && !slash(c.get(2))
}

/// Whether this computer can't make a file of this name: a backup from another system can hold some that
/// Windows refuses.
fn is_refused_here(name: &str) -> bool {
    if !cfg!(windows) {
        return name.contains(['/', '\0']);
    }
    let first = name.split('.').next().unwrap_or_default().to_uppercase();
    let numbered = |of: &str| first.strip_prefix(of).is_some_and(|n| n.len() == 1 && n.chars().all(|c| ('1'..='9').contains(&c)));
    name.contains(|c: char| r#"<>:"/\|?*"#.contains(c) || (c as u32) < 32)
        || name.ends_with([' ', '.'])
        || matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT")
}

/// A name in two: `a.tar.gz` into `a.tar` and `.gz`. Dots at the beginning don't count.
fn split_name(name: &str) -> (&str, &str) {
    let dots = name.len() - name.trim_start_matches('.').len();
    name[dots..].rfind('.').map_or((name, ""), |at| name.split_at(dots + at))
}

fn joined(folder: &str, name: &str) -> String {
    let needs_one = !folder.ends_with(['/', '\\']) || !cfg!(windows) && !folder.ends_with('/');
    if needs_one { format!("{folder}{MAIN_SEPARATOR}{name}") } else { format!("{folder}{name}") }
}

/// Different names for several things that go into one folder.
fn names_in_one_folder(found: &[Found]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut one = |name: &str| {
        let count = seen.entry(name.to_lowercase()).or_insert(0);
        *count += 1;
        let (stem, extension) = split_name(name);
        if *count == 1 { name.to_owned() } else { format!("{stem} ({count}){extension}") }
    };
    found.iter().map(|f| one(&f.name)).collect()
}

/// A copy next to the original, with the snapshot's day in its name. `is_taken`: whether a path is there already.
fn beside(path: &str, snapshot_time: &str, separator: char, today: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let (folder, name) = path.trim_end_matches(separator).rsplit_once(separator).unwrap_or_default();
    let (stem, extension) = split_name(name);
    let day = times::day_here(snapshot_time).unwrap_or_else(|| today.to_owned());
    let mut out = format!("{folder}{separator}{stem} ({day}){extension}");
    let mut n = 2;
    while is_taken(&out) {
        out = format!("{folder}{separator}{stem} ({day} {n}){extension}");
        n += 1;
    }
    out
}

// ---- comparing

/// A full check somebody waits for.
pub struct Check {
    started: Instant,
    listed: AtomicU64,
    stop: AtomicBool,
    done: Mutex<Option<Result<Value, String>>>,
}

/// The full checks that were started last.
#[derive(Default)]
pub struct Checks(Mutex<HashMap<String, Arc<Check>>>);

#[derive(Default)]
struct Compared {
    new: u64,
    identical: u64,
    different: u64,
    extra: u64,
    listed: usize,
    different_paths: Vec<String>,
    extra_paths: Vec<String>,
    refused: Vec<String>,
    /// Folders kopia can't read. It restores nothing of them, and deletes nothing in them.
    unreadable: Vec<String>,
    is_cut_off: bool,
}

const STOPPED: &str = "stopped";

struct Comparing<'a> {
    out: Compared,
    target: &'a str,
    limit: usize,
    shown: usize,
    /// The paths a restore writes, when others are to be found.
    wanted: Option<HashSet<String>>,
    check: Option<&'a Check>,
    stop: &'a AtomicBool,
    /// A demo never looks at the real disk: nothing is there yet.
    is_demo: bool,
}

/// A path the way this system tells paths apart.
fn as_known_here(path: &str) -> String {
    if cfg!(windows) { path.replace('/', "\\").to_lowercase() } else { path.to_owned() }
}

impl Comparing<'_> {
    /// Compares one file. `false`: that was the last one that counts.
    fn file(&mut self, below: &str, size: u64, changed: Option<i64>) -> Result<bool, Refusal> {
        if self.out.listed >= self.limit {
            return Ok(false);
        }
        self.out.listed += 1;
        if let Some(check) = self.check {
            check.listed.fetch_add(1, Ordering::Relaxed);
        }
        if self.stop.load(Ordering::Relaxed) || self.check.is_some_and(|c| c.stop.load(Ordering::Relaxed)) {
            return Err(Refusal::failed(STOPPED));
        }
        let path = if below.is_empty() { self.target.to_owned() } else { joined(self.target, below) };
        if let Some(wanted) = &mut self.wanted {
            wanted.insert(as_known_here(&path));
        }
        let Some(there) = (!self.is_demo).then(|| std::fs::metadata(&path).ok()).flatten() else {
            self.out.new += 1;
            return Ok(true);
        };
        let seconds = |t: SystemTime| t.duration_since(UNIX_EPOCH).map_or_else(|e| -e.duration().as_secs_f64(), |d| d.as_secs_f64());
        let same_time = |wanted: i64| there.modified().is_ok_and(|t| (seconds(t) - wanted as f64 / 1e9).abs() < 2.0);
        if !there.is_dir() && there.len() == size && changed.is_none_or(same_time) {
            self.out.identical += 1;
        } else {
            self.out.different += 1;
            if self.out.different_paths.len() < self.shown {
                self.out.different_paths.push(path);
            }
        }
        Ok(true)
    }

    /// Goes through a folder of the backup level by level.
    fn folder(&mut self, reader: &mut Reader, folder: Folder) -> Result<(), Refusal> {
        let mut level = vec![(folder, String::new())];
        while !level.is_empty() {
            let (mut next, mut open) = (vec![], level.as_slice());
            while !open.is_empty() {
                let (some, later) = open.split_at(portion(open.iter().map(|l| &l.0)));
                reader.prepare(some.iter().map(|l| &l.0))?;
                for (folder, at) in some {
                    let entries = match reader.listed(folder)? {
                        Ok(entries) => entries,
                        // Without the list of the folder itself there is nothing to compare
                        Err(why) if at.is_empty() => return Err(Refusal::failed(why)),
                        Err(_) => {
                            self.out.unreadable.push(at.clone());
                            continue;
                        }
                    };
                    for e in entries {
                        let path = if at.is_empty() { e.name.clone() } else { format!("{at}{MAIN_SEPARATOR}{}", e.name) };
                        if is_refused_here(&e.name) {
                            self.out.refused.push(path.clone());
                        }
                        match e.thing {
                            Thing::Folder { at, .. } => next.push((at, path)),
                            Thing::File { .. } => {
                                if !self.file(&path, e.size, e.time)? {
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
                open = later;
            }
            level = next;
        }
        Ok(())
    }

    /// Files in the target that the backup doesn't have.
    fn find_extra(&mut self) -> Result<(), Refusal> {
        let Some(wanted) = self.wanted.take() else { return Ok(()) };
        let unreadable: HashSet<String> = self.out.unreadable.iter().map(|below| as_known_here(&joined(self.target, below))).collect();
        let mut open = vec![std::path::PathBuf::from(self.target)];
        while let Some(folder) = open.pop() {
            if self.check.is_some_and(|c| c.stop.load(Ordering::Relaxed)) {
                return Err(Refusal::failed(STOPPED));
            }
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                match entry.file_type() {
                    Ok(t) if t.is_dir() => {
                        if !unreadable.contains(&as_known_here(&entry.path().display().to_string())) {
                            open.push(entry.path());
                        }
                    }
                    _ => {
                        let path = entry.path().display().to_string();
                        if !wanted.contains(&as_known_here(&path)) {
                            self.out.extra += 1;
                            if self.out.extra_paths.len() < self.shown {
                                self.out.extra_paths.push(path);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

pub fn is_archive(target: &str) -> bool {
    ARCHIVES.iter().any(|a| target.to_lowercase().ends_with(a))
}

fn compare(reader: &mut Reader, found: &Found, target: &str, plan: &Plan, limit: usize, check: Option<&Check>, stop: &AtomicBool) -> Result<Value, Refusal> {
    let mut c = Comparing { out: Compared::default(), target, limit, shown: plan.shown, wanted: plan.delete_extra.then(HashSet::new), check, stop, is_demo: reader.app.is_demo };
    let archive = is_archive(target);
    if !archive {
        if is_refused_here(&found.name) {
            c.out.refused.push(target.to_owned());
        }
        match &found.folder {
            Some(folder) => c.folder(reader, folder.clone())?,
            None => {
                c.file("", found.size, times::read(&found.changed).map(|t| t * 1000))?;
            }
        }
        c.out.is_cut_off = c.out.listed >= limit;
        if !c.out.is_cut_off && !c.is_demo && found.folder.is_some() && Path::new(target).is_dir() {
            c.find_extra()?;
        }
    }
    let o = c.out;
    let refused = o.refused.len();
    let mut out = json!({
        "new": o.new,
        "identical": o.identical,
        "different": o.different,
        // Not looked for when the list was cut off
        "extra": if plan.delete_extra && o.is_cut_off { Value::Null } else { json!(o.extra) },
        "listed": o.listed,
        "bad_names": refused,
        "different_paths": o.different_paths,
        "extra_paths": o.extra_paths,
        "bad_paths": o.refused.into_iter().take(plan.shown).collect::<Vec<_>>(),
        "capped": o.is_cut_off,
    });
    if archive {
        out["archive"] = json!(true);
    }
    if !o.unreadable.is_empty() {
        out["unreadable"] = json!(o.unreadable.len());
        out["unreadable_paths"] = o.unreadable.into_iter().take(plan.shown).collect();
    }
    Ok(out)
}

/// A plan with everything it is worked out from.
struct Work {
    repo: String,
    plan: Plan,
    listing: Arc<Listing>,
    /// Each item's source.
    sources: Vec<Source>,
    today: String,
}

/// Everything about a plan. `check`: every file is compared, however many there are.
fn work_out(reader: &mut Reader, work: &Work, check: Option<&Check>, stop: &AtomicBool) -> Result<Value, Refusal> {
    let Work { repo, plan, listing, sources, today } = work;
    let found = plan.items.iter().zip(sources).map(|(i, s)| resolve(reader, listing, s, i)).collect::<Result<Vec<_>, _>>()?;
    if plan.target == Target::Beside && found.iter().any(|f| f.folder.is_some()) {
        return Err(Refusal::bad("Next to the original works for files only."));
    }
    let to_archive = plan.target == Target::Folder && is_archive(&plan.folder);
    if to_archive && found.len() > 1 {
        return Err(Refusal::bad("An archive target takes one item."));
    }
    let limit = if check.is_some() { usize::MAX } else { COMPARED };
    let is_demo = reader.app.is_demo;
    let is_there = |path: &str| !is_demo && Path::new(path).exists();
    let mut lines = vec![];
    for (((item, source), f), name) in plan.items.iter().zip(sources).zip(&found).zip(names_in_one_folder(&found)) {
        if plan.target != Target::Folder && !is_demo && !is_possible_here(&item.path) {
            return Err(Refusal::bad(format!("{} is not a path on this computer. Restore to a folder instead.", item.path)));
        }
        let target = match plan.target {
            Target::Original => item.path.clone(),
            Target::Beside => beside(&item.path, &f.snapshot_time, source.separator, today, is_there),
            Target::Folder if to_archive => plan.folder.clone(),
            Target::Folder => joined(&plan.folder, &name),
        };
        let mut line = json!({
            "name": f.name,
            "obj": f.object,
            "type": if f.folder.is_some() { "d" } else { "f" },
            "size": f.size,
            "files": f.files,
            "mtime": f.changed,
            "snapshot_id": f.snapshot,
            "snap_time": f.snapshot_time,
            "source_id": f.restored_from,
            "source": item.source,
            "full_path": item.path,
            "target": target,
            "target_exists": is_there(&target),
        });
        if let Some(is_expired) = f.is_expired {
            line["expired"] = json!(is_expired);
        }
        if (plan.is_compared || check.is_some())
            && let (Value::Object(line), Value::Object(more)) = (&mut line, compare(reader, f, &target, plan, limit, check, stop)?)
        {
            line.extend(more);
        }
        lines.push(line);
    }
    let sum = |name: &str| lines.iter().filter_map(|l| l[name].as_u64()).sum::<u64>();
    let mut totals = json!({
        "files": sum("files"),
        "size": sum("size"),
        "new": sum("new"),
        "identical": sum("identical"),
        "different": sum("different"),
        "extra": sum("extra"),
        "bad_names": sum("bad_names"),
        "capped": lines.iter().any(|l| l["capped"] == json!(true)),
        "extra_unchecked": lines.iter().any(|l| l.get("extra").is_some_and(Value::is_null)),
    });
    if sum("unreadable") > 0 {
        totals["unreadable"] = json!(sum("unreadable"));
    }
    Ok(json!({"repo": repo, "target_mode": plan.mode, "items": lines, "totals": totals, "full_check": check.is_some()}))
}

fn work_asked(app: &App, asked: &Asked) -> Result<Work, Refusal> {
    let (repo, plan) = Plan::asked(asked)?;
    let rules = &app.repos.list().rules;
    Ok(Work {
        listing: app.listing(&repo)?,
        sources: plan.items.iter().map(|i| Source::new(&i.source, rules)).collect(),
        today: crate::policies::local_time(app, None).map(|t| t.date().to_string()).unwrap_or_default(),
        repo,
        plan,
    })
}

pub async fn plan(app: Shared, asked: Asked) -> Answer {
    let work = work_asked(&app, &asked)?;
    let (repo, mine) = (work.repo.clone(), app.clone());
    let mut out = app.ask(&repo, move |index, stop| work_out(&mut Reader::new(&mine, &work.repo, index, stop)?, &work, None, stop)).await?;
    crate::free::restore_plan(&app, &repo, &mut out);
    sent(out)
}

/// The newest listed snapshot that holds a path.
pub async fn newest_holding(app: &Shared, repo: &str, source: &Source, path: &str) -> Result<String, Refusal> {
    let item = Item { source: source.key.clone(), path: path.to_owned(), snapshot: None, content: None, is_version: false };
    let (listing, source, mine, of) = (app.listing(repo)?, source.clone(), app.clone(), repo.to_owned());
    app.ask(repo, move |index, stop| Ok(resolve(&mut Reader::new(&mine, &of, index, stop)?, &listing, &source, &item)?.snapshot)).await
}

/// `attachment` with a name of any letters.
fn attached(name: &str) -> Result<HeaderValue, Refusal> {
    let plain: String = name
        .chars()
        .map(|c| {
            if c == '"' {
                '\''
            } else if c.is_ascii() && !c.is_ascii_control() {
                c
            } else {
                '?'
            }
        })
        .collect();
    let full: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    HeaderValue::from_str(&format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{full}")).map_err(|e| Refusal::failed(e.to_string()))
}

/// Where a folder is packed before it is downloaded.
fn downloads(app: &App) -> PathBuf {
    app.own.data.join("tmp").join("downloads")
}

/// Takes away what was being packed when the server was ended.
pub fn clear_downloads(app: &App) {
    let _ = std::fs::remove_dir_all(downloads(app));
}

/// A folder that goes with whatever uses it.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A file straight out of the repository, or a folder as a ZIP file.
pub async fn download(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, source, path) = (q.needed("repo"), q.needed("source"), q.needed("full_path"));
    let item = Item { source: source.clone(), path: path.clone(), snapshot: q.text("snapshot_id"), content: q.text("content_id"), is_version: q.yes("version") };
    q.checked()?;
    let record = app.repo(&repo)?;
    if record.demo {
        return Err(Refusal::bad("Not available in the demo."));
    }
    let (listing, from, mine, of) = (app.listing(&repo)?, Source::new(&source, &app.repos.list().rules), app.clone(), repo.clone());
    let found = app.ask(&repo, move |index, stop| resolve(&mut Reader::new(&mine, &of, index, stop)?, &listing, &from, &item)).await?;
    let is_folder = found.folder.is_some();
    let summary = json!({"path": path, "snapshot_id": found.snapshot, "type": if is_folder { "d" } else { "f" }});
    app.own.audit.write(&asked.caller().actor, Entry { event: "executed", action: "download", repo: Some(&repo), summary, ..Entry::default() });
    if !is_folder {
        let command = crate::kopia::whole(&record, &["show", &found.object])?;
        let mut kopia = crate::run::command(&command[0], &command[1..]);
        let mut child =
            kopia.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().map_err(|e| Refusal::failed(format!("kopia could not be started: {e}")))?;
        let output = child.stdout.take();
        let (pen, body) = crate::exports::written();
        tokio::task::spawn_blocking(move || {
            output.into_iter().for_each(|o| pen.copy(o));
            // Whoever reads may have gone away before the end
            let _ = child.kill();
            let _ = child.wait();
        });
        let mut response =
            ([(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")), (header::CONTENT_DISPOSITION, attached(&found.name)?)], body).into_response();
        if found.size > 0 {
            response.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(found.size));
        }
        return Ok(response);
    }
    let folder = Temporary(downloads(&app).join(kopialens_state::random::hex(16)));
    let name = format!("{}.zip", found.name);
    let file = folder.0.join(&name);
    std::fs::create_dir_all(&folder.0).map_err(|e| Refusal::failed(e.to_string()))?;
    let command = crate::kopia::whole(&record, &["restore", &found.restored_from, &file.display().to_string(), "--no-progress"])?;
    // The folder stays with kopia: whoever asked may go away, and Windows deletes no file that is being written
    let (reply, folder) = crate::help::apart(move || (crate::kopia::answer(&command, None), folder)).await?;
    let Some(ready) = std::fs::File::open(&file).ok().filter(|_| reply.rc == 0) else {
        let said: String = reply.err.trim().chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(Refusal::failed(if said.is_empty() { "could not build the zip".into() } else { said }));
    };
    let size = ready.metadata().map_or(0, |m| m.len());
    let (pen, body) = crate::exports::written();
    tokio::task::spawn_blocking(move || {
        pen.copy(ready);
        drop(folder);
    });
    let headers =
        [(header::CONTENT_TYPE, HeaderValue::from_static("application/zip")), (header::CONTENT_DISPOSITION, attached(&name)?), (header::CONTENT_LENGTH, HeaderValue::from(size))];
    Ok((headers, body).into_response())
}

/// Compares every file in the background; the page asks how far it is.
pub async fn start_check(app: Shared, asked: Asked) -> Answer {
    let work = work_asked(&app, &asked)?;
    let index = app.indexes.get(&work.repo).await?;
    let check = Arc::new(Check { started: Instant::now(), listed: AtomicU64::new(0), stop: AtomicBool::new(false), done: Mutex::default() });
    let id = app.new_token(12);
    {
        let mut checks = app.checks.0.lock().unwrap_or_else(PoisonError::into_inner);
        checks.insert(id.clone(), check.clone());
        while checks.len() > CHECKS_KEPT
            && let Some(oldest) = checks.iter().min_by_key(|(_, c)| c.started).map(|(id, _)| id.clone())
        {
            checks.remove(&oldest);
        }
    }
    let mine = app.clone();
    tokio::task::spawn_blocking(move || {
        let done = Reader::new(&mine, &work.repo, &index, &check.stop).and_then(|mut r| work_out(&mut r, &work, Some(&check), &check.stop)).map_err(|e| match e {
            Refusal::Index(Error::Cancelled) => STOPPED.to_owned(),
            other => other.sentence(),
        });
        let done = done.map(|mut plan| {
            crate::free::restore_plan(&app, &work.repo, &mut plan);
            plan
        });
        *check.done.lock().unwrap_or_else(PoisonError::into_inner) = Some(done);
        drop(index);
        mine.indexes.asked();
    });
    sent(json!({"check_id": id}))
}

/// The check's id in `/api/restore/check/<id>` or `/api/restore/check/<id>/stop`.
fn check_named(app: &App, asked: &Asked) -> Option<Arc<Check>> {
    let id = asked.parts.uri.path().strip_prefix("/api/restore/check/")?.split('/').next()?;
    app.checks.0.lock().unwrap_or_else(PoisonError::into_inner).get(id).cloned()
}

pub async fn check(app: Shared, asked: Asked) -> Answer {
    let check = check_named(&app, &asked).ok_or_else(|| Refusal::missing("That check has ended. Start it again."))?;
    let done = check.done.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let (state, error, plan) = match done {
        None => ("running", String::new(), Value::Null),
        Some(Ok(plan)) => ("done", String::new(), plan),
        Some(Err(e)) if e == STOPPED => ("stopped", String::new(), Value::Null),
        Some(Err(e)) => ("failed", e, Value::Null),
    };
    sent(json!({"state": state, "listed": check.listed.load(Ordering::Relaxed), "error": error, "plan": plan}))
}

pub async fn stop_check(app: Shared, asked: Asked) -> Answer {
    if let Some(check) = check_named(&app, &asked) {
        check.stop.store(true, Ordering::Relaxed);
    }
    sent(json!({"ok": true}))
}

/// A choice of the restore panel. One thing that can't be restored doesn't keep the others back, and a folder that is there
/// already gets what is missing in it, unless somebody wants it otherwise.
fn is_chosen(options: &Value, name: &str) -> bool {
    if options[name].is_null() { matches!(name, "ignore_errors" | "overwrite_directories") } else { kopialens_state::settings::truth(&options[name]) }
}

/// Whether files that are there already stay as they are, also when they differ.
pub fn keeps_existing(options: &Value) -> bool {
    is_chosen(options, "skip_existing") && !is_chosen(options, "overwrite_files")
}

/// kopia calls each file it keeps an error. So it is told to go on over errors then, and KopiaLens has to end the restore
/// at a real one.
pub fn has_to_be_stopped(options: &Value) -> bool {
    keeps_existing(options) && !is_chosen(options, "ignore_errors")
}

/// The restore of one item with the choices of its panel. kopia writes over what is there unless told not to.
pub fn command(repo: &crate::repos::Repo, from: &str, to: &str, options: &Value) -> Result<Vec<String>, Refusal> {
    // A choice, its flag, and whether the flag stands for yes or for no
    const FLAGS: [(&str, &str, bool); 11] = [
        ("skip_existing", "--skip-existing", true),
        ("ignore_errors", "--ignore-errors", true),
        ("write_files_atomically", "--write-files-atomically", true),
        ("write_sparse_files", "--write-sparse-files", true),
        ("delete_extra", "--delete-extra", true),
        ("restore_owners", "--skip-owners", false),
        ("restore_permissions", "--skip-permissions", false),
        ("restore_times", "--skip-times", false),
        ("overwrite_files", "--no-overwrite-files", false),
        ("overwrite_directories", "--no-overwrite-directories", false),
        ("overwrite_symlinks", "--no-overwrite-symlinks", false),
    ];
    let chosen = |name: &str| is_chosen(options, name) || name == "ignore_errors" && keeps_existing(options);
    let number = |name: &str| options[name].as_f64().or_else(|| options[name].as_str()?.trim().parse().ok());
    let mut out = crate::kopia::whole(repo, &["restore", from, to])?;
    out.extend(FLAGS.iter().filter(|(name, _, when)| chosen(name) == *when).map(|(_, flag, _)| (*flag).to_owned()));
    if options["ignore_permission_errors"] == false {
        out.push("--no-ignore-permission-errors".into());
    }
    if let Some(n) = number("parallel").filter(|n| *n >= 1.0) {
        out.extend(["--parallel".to_owned(), (n as u64).to_string()]);
    }
    if let Some(depth) = number("shallow") {
        out.push(format!("--shallow={}", depth as u64));
        if let Some(least) = number("shallow_minsize_kb").filter(|n| *n > 0.0) {
            out.push(format!("--shallow-minsize={}", ((least * 1024.0) as u64).min(i32::MAX as u64)));
        }
    }
    if chosen("zip_uncompressed") && to.to_lowercase().ends_with(".zip") {
        out.push("--mode=zip-nocompress".into());
    }
    Ok(out)
}
