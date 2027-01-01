//! Snapshots shown as a folder or a drive. The list is kept on disk, so that mounts outlive a restart of the server.
//!
//! On Windows kopia serves the snapshot on this computer and connects a drive letter to it. It takes that connection
//! away only at Ctrl+C, which a program without a window never gets, so the letter is freed here. Elsewhere it mounts
//! into a folder under KopiaLens's own. A mount whose program has died leaves a dead folder, which is cleared as well.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use kopialens_index::source::Source;
use kopialens_state::audit::Entry;
use serde_json::{Value, json};
use sysinfo::{Pid, ProcessesToUpdate, UpdateKind};

use crate::asked::Asked;
use crate::help::apart;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::run::{self, Running, programs, whole_programs};
use crate::{Answer, App, Shared, folders, host, kopia, restoring, sent};

/// How long a mount may take to appear before the answer goes out without waiting any more.
const PATIENCE: Duration = Duration::from_secs(8);
const LIMIT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Mounts(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    is_read: bool,
    /// By process.
    all: BTreeMap<u32, Value>,
    running: HashMap<u32, Running>,
}

fn file(app: &App) -> PathBuf {
    app.own.data.join("mounts.json")
}

fn held(app: &App) -> MutexGuard<'_, Kept> {
    let mut kept = app.mounts.0.lock().unwrap_or_else(PoisonError::into_inner);
    if !std::mem::replace(&mut kept.is_read, true) {
        let saved = app.own.vault.read_json(&file(app)).unwrap_or_default();
        let own = saved.as_array().into_iter().flatten().filter_map(|m| Some((u32::try_from(m["pid"].as_u64()?).ok()?, m.clone())));
        kept.all.extend(own);
    }
    kept
}

fn save(app: &App, kept: &Kept) {
    if !app.own.vault.write_json(&file(app), &kept.all.values().cloned().collect()) {
        tracing::warn!("the list of mounts couldn't be saved");
    }
}

/// Whether a process is still one of ours: numbers are used again, so its command has to fit.
fn is_mount(id: u32) -> bool {
    let id = Pid::from_u32(id);
    let Some(mut system) = programs() else { return false };
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, whole_programs().with_cmd(UpdateKind::Always));
    system.process(id).is_some_and(|p| {
        let command = p.cmd().iter().map(|a| a.to_string_lossy().to_lowercase()).collect::<Vec<_>>();
        command.iter().any(|a| a.contains("kopia")) && command.iter().any(|a| a == "mount")
    })
}

fn is_alive(kept: &Kept, id: u32) -> bool {
    kept.running.get(&id).map_or_else(|| is_mount(id), |r| !r.is_over())
}

// ---- drive letters

fn said(program: &str, args: &[&str]) -> Option<run::Said> {
    run::finish(run::command(program, &args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>()), Some(LIMIT)).ok()
}

/// Letters connected to something, and what they are connected to, as `net use` lists them.
fn connected() -> Vec<(String, String)> {
    if !cfg!(windows) {
        return vec![];
    }
    let is_letter = |w: &str| w.len() == 2 && w.ends_with(':') && w.starts_with(|c: char| c.is_ascii_uppercase());
    let text = said("net", &["use"]).map(|s| s.out).unwrap_or_default();
    let of_line = |line: &str| {
        let mut words = line.split_whitespace().skip_while(|w| !is_letter(w));
        Some((words.next()?.to_owned(), words.next().unwrap_or_default().to_owned()))
    };
    text.lines().filter_map(of_line).collect()
}

fn free_letter() -> Option<String> {
    let taken = connected();
    ('E'..='Z').rev().map(|l| format!("{l}:")).find(|l| !Path::new(&format!("{l}\\")).exists() && !taken.iter().any(|(t, _)| t == l))
}

/// Frees a letter, if it leads to this computer itself.
fn free(place: &str) {
    let letter = place.trim().trim_end_matches('\\').to_uppercase();
    let is_ours = |to: &str| to.contains("127.0.0.1") || to.to_lowercase().contains("localhost");
    if letter.len() != 2 || !connected().iter().any(|(l, to)| *l == letter && is_ours(to)) {
        return;
    }
    match said("net", &["use", &letter, "/delete", "/y"]) {
        Some(s) if s.code == Some(0) => tracing::info!("drive {letter} is free again"),
        other => tracing::warn!("drive {letter} couldn't be freed: {}", other.map(|s| if s.err.trim().is_empty() { s.out } else { s.err }).unwrap_or_default().trim()),
    }
}

// ---- folders

#[cfg(unix)]
fn is_mounted(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |f: &Path| fs::metadata(f).ok().map(|m| m.dev());
    match (device(folder), folder.parent().and_then(device)) {
        (Some(own), Some(above)) => own != above,
        // A dead mount can't even be looked at
        (None, _) => fs::symlink_metadata(folder).is_ok(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn is_mounted(_: &Path) -> bool {
    false
}

/// Clears a folder of a mount that is over. Only one right below KopiaLens's own folder, and only if it is empty then.
fn clear(app: &App, place: &str) {
    let folder = Path::new(place);
    let is_ours = host::mount_folder(app).is_some_and(|root| folder.parent().and_then(|p| p.canonicalize().ok()) == Path::new(&root).canonicalize().ok());
    if !is_ours {
        return;
    }
    if cfg!(target_os = "macos") {
        if is_mounted(folder) {
            said("/sbin/umount", &["-f", place]);
        }
    } else if let Some(program) = host::unmounter() {
        // Also one that is dead or in use
        said(&program.display().to_string(), &["-u", "-z", place]);
    }
    let _ = fs::remove_dir(folder);
}

fn tidy(app: &App, mount: &Value) {
    let place = mount["mountpoint"].as_str().unwrap_or_default();
    if cfg!(windows) { free(place) } else { clear(app, place) }
}

fn new_place(app: &App, repo: &str, snapshot: &str) -> Option<String> {
    let Some(root) = host::mount_folder(app) else { return free_letter() };
    fs::create_dir_all(&root).ok()?;
    let base = Path::new(&root).join(format!("repo{repo}-{}", snapshot.chars().take(8).collect::<String>()));
    let is_free = |p: &Path| fs::symlink_metadata(p).is_err() || !is_mounted(p) && fs::read_dir(p).is_ok_and(|mut d| d.next().is_none());
    let names = std::iter::once(base.clone()).chain((2..1000).map(|n| PathBuf::from(format!("{}-{n}", base.display()))));
    names.into_iter().find(|p| is_free(p)).map(|p| p.display().to_string())
}

// ---- mounting

/// Starts a mount and waits until it is there. A program that ends first says why.
fn start(app: &App, actor: &str, repo: &Repo, snapshot: &str, place: &str, about: Value) -> Result<(u32, Vec<String>), String> {
    if repo.demo {
        return Err("Not available in the demo.".into());
    }
    let (can, missing) = host::mounting();
    if !can {
        return Err(missing.into());
    }
    if !cfg!(windows) {
        fs::create_dir_all(place).map_err(|e| e.to_string())?;
    }
    let mut command = kopia::whole(repo, &["mount", snapshot, place]).map_err(|e| e.sentence())?;
    if cfg!(target_os = "macos") && !Path::new("/Library/Filesystems/macfuse.fs").is_dir() {
        command.push("--webdav".into());
    }
    let folder = app.own.data.join("logs").join("jobs");
    let stamp = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y%m%d_%H%M%S").to_string();
    let log = folder.join(format!("mount_{stamp}.log"));
    let output = fs::create_dir_all(&folder).and_then(|()| fs::File::create(&log)).map_err(|e| e.to_string())?;
    let (program, args) = command.split_first().ok_or("no command")?;
    let args: Vec<String> = args.iter().cloned().chain(["--no-progress".to_owned()]).collect();
    let mut child = run::command(program, &args);
    child.stderr(output.try_clone().map_err(|e| e.to_string())?).stdout(output);
    let running = Running::started(&mut child).map_err(|e| format!("kopia could not be started: {e}"))?;
    let (begun, root) = (Instant::now(), PathBuf::from(if cfg!(windows) { format!("{}\\", place.trim_end_matches('\\')) } else { place.to_owned() }));
    while begun.elapsed() < PATIENCE && !running.is_over() && !(if cfg!(windows) { root.exists() } else { is_mounted(&root) }) {
        std::thread::sleep(Duration::from_millis(250));
    }
    if running.is_over() {
        let text = fs::read(&log).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if !cfg!(windows) {
            clear(app, place);
        }
        return Err(if lines.is_empty() { "kopia mount ended before the mount came up".into() } else { lines[lines.len().saturating_sub(3)..].join(" ") });
    }
    let id = running.id();
    let mut mount = json!({"repo": repo.id, "snapshot_id": snapshot, "mountpoint": place, "log": log, "pid": id, "started": kopialens_state::now()});
    if let (Some(mount), Value::Object(about)) = (mount.as_object_mut(), about) {
        mount.extend(about);
    }
    let mut kept = held(app);
    kept.all.insert(id, mount);
    kept.running.insert(id, running);
    save(app, &kept);
    drop(kept);
    app.own.audit.write(actor, Entry { event: "mount", action: "mount", repo: Some(&repo.id), summary: json!({"snapshot_id": snapshot, "mountpoint": place}), ..Entry::default() });
    Ok((id, command))
}

/// Mounts a snapshot, and shows a file or folder in it once it is there. Without a snapshot, the newest that holds it.
pub async fn open(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, source) = (b.needed("repo"), b.needed("source"));
    let (snapshot, path, place) = (b.text("snapshot_id"), b.text("full_path"), b.text("mountpoint"));
    b.checked()?;
    let (record, listing) = (app.repo(&repo)?, app.listing(&repo)?);
    let from = Source::new(&source, &app.repos.list().rules);
    let snapshot = match snapshot {
        Some(s) => s,
        None => restoring::newest_holding(&app, &repo, &from, path.as_deref().unwrap_or(&from.root)).await?,
    };
    let time = listing.get(&source).and_then(|all| all.iter().find(|s| s.id == snapshot)).map(|s| s.start.clone());
    let actor = asked.caller().actor;
    let answer = apart(move || {
        let place = place.or_else(|| new_place(&app, &record.id, &snapshot));
        let place = place.ok_or_else(|| Refusal::Said(StatusCode::CONFLICT, "no free drive letter for an auto mount; unmount something first".into()))?;
        let inside = path.as_deref().map(|path| {
            let below = path.strip_prefix(from.root.trim_end_matches(from.separator)).unwrap_or_default();
            let root = if place.ends_with(['\\', '/']) { place.clone() } else { format!("{place}{}", std::path::MAIN_SEPARATOR) };
            root + &below.split(from.separator).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(std::path::MAIN_SEPARATOR_STR)
        });
        let mut about = json!({"source": source, "path": path.unwrap_or_default(), "open": inside});
        if let Some(time) = time {
            about["snap_time"] = json!(time);
        }
        let (id, command) = start(&app, &actor, &record, &snapshot, &place, about).map_err(|e| Refusal::bad(format!("Mount failed: {e}")))?;
        if host::has_screen() {
            let (target, root) = (inside.clone().unwrap_or_else(|| place.clone()), place.clone());
            std::thread::spawn(move || {
                for _ in 0..60 {
                    if Path::new(&target).exists() {
                        folders::show(&target);
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                folders::show(&root);
            });
        }
        Ok::<_, Refusal>(json!({"pid": id, "command": command, "mountpoint": place, "shown": host::shown_mount(&app, &place), "opening": inside}))
    });
    sent(answer.await??)
}

// ---- the list

/// Mounts that are still there. What the others left behind is cleared.
fn active(app: &App) -> Vec<Value> {
    let mut kept = held(app);
    let dead: Vec<u32> = kept.all.keys().copied().filter(|id| !is_alive(&kept, *id)).collect();
    for id in &dead {
        kept.running.remove(id);
        if let Some(mount) = kept.all.remove(id) {
            tidy(app, &mount);
        }
    }
    if !dead.is_empty() {
        save(app, &kept);
    }
    let mut out: Vec<Value> = kept.all.values().cloned().collect();
    out.sort_by(|a, b| a["started"].as_f64().unwrap_or(0.0).total_cmp(&b["started"].as_f64().unwrap_or(0.0)));
    for mount in &mut out {
        mount["shown"] = json!(host::shown_mount(app, mount["mountpoint"].as_str().unwrap_or_default()));
    }
    out
}

/// Whether a snapshot of a repository is mounted.
pub fn has_any(app: &App, repo: &str) -> bool {
    active(app).iter().any(|m| m["repo"] == repo)
}

fn end(app: &App, id: u32) -> bool {
    let mut kept = held(app);
    let Some(mount) = kept.all.get(&id).cloned() else { return false };
    let running = kept.running.remove(&id);
    let is_over = || running.as_ref().map_or_else(|| !is_mount(id), Running::is_over);
    if !is_over() {
        match &running {
            Some(r) => drop(r.stop()),
            None => {
                let pid = Pid::from_u32(id);
                if let Some(mut system) = programs() {
                    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), false);
                    if let Some(p) = system.process(pid) {
                        // Windows knows only one way to end a program
                        p.kill_with(sysinfo::Signal::Term).unwrap_or_else(|| p.kill());
                    }
                }
            }
        }
        let asked = Instant::now();
        while !is_over() {
            if asked.elapsed() > Duration::from_secs(5) {
                if let Some(r) = &running {
                    r.kill();
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    tidy(app, &mount);
    kept.all.remove(&id);
    save(app, &kept);
    true
}

/// At the start: forgets mounts that ended while the server was away, and frees what they held.
pub fn look_after(app: &App) {
    if app.is_demo || !file(app).exists() {
        return;
    }
    let count = active(app).len();
    if count > 0 {
        tracing::info!("{count} mount(s) from before the start are still there");
    }
}

pub async fn list(app: Shared, _: Asked) -> Answer {
    sent(json!({"mounts": apart(move || active(&app)).await?}))
}

fn process(asked: &Asked) -> Result<u32, Refusal> {
    let mut b = asked.body()?;
    if b.value.get("pid").is_none() {
        b.needed("pid");
        b.checked()?;
    }
    let id = b.whole("pid");
    b.checked()?;
    Ok(u32::try_from(id).unwrap_or(0))
}

pub async fn unmount(app: Shared, asked: Asked) -> Answer {
    let id = process(&asked)?;
    sent(json!({"ok": apart(move || end(&app, id)).await?}))
}

/// Ends every mount and returns how many there were.
pub fn end_all(app: &App) -> usize {
    active(app).iter().filter_map(|m| u32::try_from(m["pid"].as_u64()?).ok()).filter(|id| end(app, *id)).count()
}

pub async fn unmount_all(app: Shared, _: Asked) -> Answer {
    sent(json!({"unmounted": apart(move || end_all(&app)).await?}))
}

/// Shows a mount again, at the place it was opened for.
pub async fn browse(app: Shared, asked: Asked) -> Answer {
    let id = process(&asked)?;
    let mount = held(&app).all.get(&id).cloned().ok_or_else(|| Refusal::missing("That mount is no longer running."))?;
    let target = [&mount["open"], &mount["mountpoint"]].into_iter().find_map(|t| t.as_str().filter(|t| !t.is_empty())).unwrap_or_default().to_owned();
    let shown = target.clone();
    apart(move || folders::show(&shown)).await?;
    sent(json!({"opening": target}))
}
