//! Jobs that KopiaLens doesn't live to see the end of. Each real job stands in a small file for as long as it goes on.
//! What still stands there at the next start was cut off by a crash, the Task Manager, or a power cut. The kopia it had
//! started can go on without KopiaLens, so that one is waited for before the job goes on record.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use kopialens_state::now;
use serde_json::{Map, Value, json};
use sysinfo::{Pid, ProcessesToUpdate, System, UpdateKind};

use crate::jobs::{self, Job, kopia_logs};
use crate::run::{programs, whole_programs};
use crate::unfinished::Begun;
use crate::{App, Shared, starting};

const LOOK: Duration = Duration::from_secs(2);

/// One writer of the file at a time.
static TURN: Mutex<()> = Mutex::new(());

/// This server. A second one on the same data folder leaves its jobs alone.
static ME: LazyLock<Value> = LazyLock::new(|| {
    let id = std::process::id();
    json!({"pid": id, "started": started(id)})
});

/// When a process began, which tells it from a later one with the same number.
fn started(id: u32) -> Option<u64> {
    let (mut system, id) = (programs()?, Pid::from_u32(id));
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, whole_programs());
    system.process(id).map(sysinfo::Process::start_time)
}

fn file(app: &App) -> PathBuf {
    app.own.data.join("jobs_open.json")
}

fn change(app: &App, change: impl FnOnce(&mut Map<String, Value>)) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let file = file(app);
    let mut all = match app.own.vault.read_json(&file) {
        Some(Value::Object(all)) => all,
        // Encrypted, and nobody has given the key yet
        None if file.is_file() && app.own.vault.is_shut() => return,
        _ => Map::new(),
    };
    change(&mut all);
    if !all.is_empty() {
        app.own.vault.write_json(&file, &Value::Object(all));
    } else if file.is_file() {
        let _ = fs::remove_file(&file);
    }
}

/// Writes down that a job goes on, and how far it is.
pub fn note(app: &App, job: &Job) {
    if !job.repo.demo && !app.is_demo {
        let entry = json!({"server": *ME, "record": job.record(), "actor": job.actor(), "restoring": job.restoring().map(|b| b.as_json())});
        change(app, |all| drop(all.insert(job.id.clone(), entry)));
    }
}

/// The job is on record now.
pub fn strike(app: &App, id: &str) {
    if file(app).is_file() {
        change(app, |all| drop(all.shift_remove(id)));
    }
}

/// Puts the jobs on record that an earlier server left behind. Also after unlocking, when the file can be read at last.
pub fn take_up(app: &Shared) {
    if app.is_demo || app.stand_in.is_some() || !file(app).is_file() {
        return;
    }
    let mut left = vec![];
    change(app, |all| {
        for entry in all.values_mut() {
            let server = &entry["server"];
            let is_alive = server["pid"].as_u64().and_then(|id| started(id as u32)).is_some_and(|at| server["started"] == at);
            if !is_alive {
                entry["server"] = ME.clone();
                left.push(entry.clone());
            }
        }
    });
    for entry in left {
        let app = app.clone();
        std::thread::spawn(move || put_on_record(&app, &entry));
    }
}

fn put_on_record(app: &Shared, entry: &Value) {
    let id = entry["record"]["job_id"].as_str().unwrap_or_default();
    let Some(job) = Job::left(app, entry) else {
        tracing::warn!("job {id} was cut off when KopiaLens ended, and its repository isn't here any more");
        return strike(app, id);
    };
    tracing::warn!("job {id} ({} on repository {}) was cut off when KopiaLens ended", job.kind.name, job.repo.id);
    app.jobs.add(job.clone());
    // Maintenance that still goes on may have to keep the backups away
    app.engine.wake();
    let mut was_on = false;
    while let Some((system, process)) = kopia_of(id) {
        if !std::mem::replace(&mut was_on, true) {
            tracing::info!("job {id}: its kopia (process {process}) still works");
        }
        if job.is_stopping()
            && let Some(p) = system.process(process)
        {
            p.kill();
        }
        std::thread::sleep(LOOK);
    }
    let end = if was_on { now() } else { last_sign(job.log()).unwrap_or_else(now) };
    app.own.vault.append(job.log(), &format!("{} KopiaLens ended before this finished", jobs::clock()));
    if let Some(begun) = Begun::of(&entry["restoring"]) {
        // The last thing kopia says of a restore that came to its end
        let is_through = kopia_logs(job.log()).last().is_some_and(|log| app.own.vault.all_lines(log).iter().any(|l| l.contains(" Restored ")));
        job.clear_unfinished(app, &begun, is_through, |line| {
            app.own.vault.append(job.log(), &format!("{} {line}", jobs::clock()));
        });
    }
    job.cut_off(end);
    jobs::finish(app, &job, starting::afterwards);
}

/// The kopia a job started: the name of its log, which holds the job's id, stands in its command line.
fn kopia_of(job: &str) -> Option<(System, Pid)> {
    let mut system = programs()?;
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, whole_programs());
    let could: Vec<Pid> = system.processes().iter().filter(|(_, p)| p.name().to_string_lossy().to_lowercase().contains("kopia")).map(|(id, _)| *id).collect();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&could), false, whole_programs().with_cmd(UpdateKind::Always));
    let is_its = |id: &&Pid| system.process(**id).is_some_and(|p| p.cmd().iter().any(|word| word.to_string_lossy().contains(job)));
    let found = could.iter().find(is_its).copied()?;
    Some((system, found))
}

/// When a job or its kopia wrote something last.
fn last_sign(log: &Path) -> Option<f64> {
    let changed = |file: &PathBuf| Some(fs::metadata(file).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs_f64());
    kopia_logs(log).iter().chain([&log.to_owned()]).filter_map(changed).max_by(f64::total_cmp)
}
