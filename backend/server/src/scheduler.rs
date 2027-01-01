//! What the server does by itself: the index runs of the schedule, updates after deletes, and a little housekeeping.
//! It wakes once a minute to look at the clock, and does nothing at all when nothing is due.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use kopialens_state::now;
use kopialens_state::schedule::{Mode, Rules, number};
use kopialens_state::vault::Vault;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::activity::pause_state;
use crate::asked::Asked;
use crate::help::apart;
use crate::passes::{self, Trigger};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::touched::Question;
use crate::{Answer, App, Shared, backblaze, policies, sent, stats};

const TICK: Duration = Duration::from_secs(60);
/// How often something that waits for its turn is looked at.
const QUEUE: Duration = Duration::from_secs(10);
/// Seconds after which what kopia says about a repository is asked for again.
const DETAILS: f64 = crate::stats::FRESH_WHEN_SAME;
/// Starts of kopia in a day, for each repository, that are more than KopiaLens should need.
const MANY: usize = 100;
const STORAGES: Duration = Duration::from_secs(24 * 3600);
/// Logs of jobs that always stay, however old.
const NEWEST_LOGS: usize = 100;

// ---- updates that wait

/// Index runs that begin once nobody has deleted anything for a while, or as soon as another run is over.
#[derive(Default)]
pub struct Waiting(Mutex<Vec<(String, Wish)>>, Mutex<Looks>);

/// Looks for new backups while somebody uses KopiaLens.
#[derive(Default)]
struct Looks {
    /// When somebody asked an index something last.
    used: Option<Instant>,
    /// Repositories nobody has looked at since KopiaLens was opened.
    opened: HashSet<String>,
    /// When kopia was asked about each last.
    last: HashMap<String, f64>,
}

#[derive(Clone)]
struct Wish {
    asked: f64,
    due: f64,
    /// `first` for a new repository, `all` when somebody asked for every one of them, otherwise `delete`. Only the last
    /// is held back by a pause.
    reason: String,
    /// Who asked for all of them.
    by: String,
}

const ALL: &str = "all";

fn file(app: &App) -> PathBuf {
    app.own.data.join("reindex_pending.json")
}

pub fn delay(app: &App) -> f64 {
    number(&app.own.settings.get("reindex_after_delete_delay")).unwrap_or(300.0).trunc().max(0.0)
}

impl Waiting {
    fn all(&self) -> MutexGuard<'_, Vec<(String, Wish)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn looks(&self) -> MutexGuard<'_, Looks> {
        self.1.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(app: &App, all: &[(String, Wish)]) {
        let one = |w: &Wish| {
            let mut out = json!({"requested": w.asked, "due": w.due, "reason": w.reason});
            if !w.by.is_empty() {
                out["by"] = json!(w.by);
            }
            out
        };
        let kept: Map<String, Value> = all.iter().map(|(repo, w)| (repo.clone(), one(w))).collect();
        if !app.own.vault.write_json(&file(app), &Value::Object(kept)) {
            tracing::warn!("the index updates that wait couldn't be saved");
        }
    }

    fn change<T>(&self, app: &App, change: impl FnOnce(&mut Vec<(String, Wish)>) -> T) -> T {
        let mut all = self.all();
        let out = change(&mut all);
        Self::save(app, &all);
        out
    }

    fn load(&self, app: &App) {
        let kept = app.own.vault.read_json(&file(app)).unwrap_or_default();
        let read = |(repo, w): (&String, &Value)| {
            let reason = w["reason"].as_str().filter(|r| !r.is_empty()).unwrap_or("delete").to_owned();
            Some((repo.clone(), Wish { asked: w["requested"].as_f64()?, due: w["due"].as_f64()?, reason, by: w["by"].as_str().unwrap_or_default().to_owned() }))
        };
        *self.all() = kept.as_object().into_iter().flatten().filter_map(read).collect();
    }

    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    pub fn shown(&self) -> Vec<Value> {
        self.all().iter().map(|(repo, w)| json!({"repo": repo, "requested": w.asked, "due": w.due, "reason": w.reason})).collect()
    }
}

/// Asks for an index run. `wait`: seconds of quiet before it, or as many as the settings say.
pub fn request(app: &App, repo: &str, wait: Option<f64>, reason: &str) {
    let at = now();
    let wish = Wish { asked: at, due: at + wait.unwrap_or_else(|| delay(app)), reason: reason.to_owned(), by: String::new() };
    app.passes.waiting.change(app, |all| match all.iter_mut().find(|(r, _)| r == repo) {
        Some((_, before)) => *before = wish,
        None => all.push((repo.to_owned(), wish)),
    });
    app.passes.bell.ring();
}

/// Another change begins, so a run that waits already goes on waiting.
pub fn put_off(app: &App, repo: &str) {
    if app.passes.waiting.all().iter().any(|(r, _)| r == repo) {
        let due = now() + delay(app);
        app.passes.waiting.change(app, |all| all.iter_mut().filter(|(r, _)| r == repo).for_each(|(_, w)| w.due = w.due.max(due)));
    }
}

pub fn forget(app: &App, repo: &str) -> bool {
    app.passes.waiting.all().iter().any(|(r, _)| r == repo)
        && app.passes.waiting.change(app, |all| {
            all.retain(|(r, _)| r != repo);
            true
        })
}

/// Starts a run that waits, if its time has come or somebody (`asked_by`) asks for it now.
fn try_start(app: &Shared, repo: &str, asked_by: Option<&str>) -> Value {
    let is_asked = asked_by.is_some();
    let refused = |why: &str| json!({"started": false, "reason": why});
    let Some(wish) = app.passes.waiting.all().iter().find(|(r, _)| r == repo).map(|(_, w)| w.clone()) else { return refused("nothing queued") };
    if !app.passes.is_running(repo) && app.passes.last_start(repo).is_some_and(|t| t >= wish.asked) {
        forget(app, repo);
        return refused("already up to date");
    }
    if !is_asked && now() < wish.due {
        return refused("waiting");
    }
    if !is_asked && !matches!(wish.reason.as_str(), "first" | ALL) && pause_state(app)["paused"] == true {
        return refused("indexing is paused");
    }
    if let Some(why) = app.jobs.holds_index(repo) {
        return refused(why);
    }
    let trigger = match asked_by {
        _ if wish.reason == "first" => Trigger::First,
        Some(name) => Trigger::Somebody(name),
        None if wish.reason == ALL => Trigger::Somebody(&wish.by),
        None => Trigger::Deletes,
    };
    let answer = passes::start(app, repo, false, trigger);
    if answer["started"] == true {
        forget(app, repo);
        let why = match wish.reason.as_str() {
            "first" => "the first index run began",
            ALL => "an index run began because somebody asked for all of them",
            _ => "an index run began because of deletes",
        };
        tracing::info!("repository {repo}: {why}");
    }
    answer
}

fn work_off(app: &Shared) {
    let waiting: Vec<String> = app.passes.waiting.all().iter().map(|(r, _)| r.clone()).collect();
    for repo in waiting {
        if app.repos.list().get(&repo).is_none() {
            forget(app, &repo);
            continue;
        }
        try_start(app, &repo, None);
    }
}

// ---- new backups

/// After this long without a question to an index, the next one means that somebody opens KopiaLens.
const AWAY: Duration = Duration::from_secs(300);

/// Stands for the names of all snapshots kopia lists. `None`: it couldn't be asked.
fn names_now(app: &App, repo: &Repo) -> Option<String> {
    let repo = app.repo(&repo.id).ok()?;
    let reply = app.kopia.read(&repo, &["manifest", "list", "--json", "--filter=type:snapshot"]).ok().filter(|r| r.rc == 0)?;
    let all: Vec<Value> = serde_json::from_str(&reply.out).ok()?;
    let mut names: Vec<&str> = all.iter().filter_map(|m| m["id"].as_str()).collect();
    names.sort_unstable();
    let mut hash = Sha256::new();
    names.iter().for_each(|n| hash.update(n.as_bytes()));
    Some(format!("{}-{}", names.len(), hash.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect::<String>()))
}

fn rules(app: &App) -> Rules {
    Rules::of(|name| app.own.settings.get(name))
}

/// What a run that begins now will have seen. `None` where the schedule doesn't follow new backups.
pub fn names_to_follow(app: &App, repo: &Repo) -> Option<String> {
    matches!(rules(app).mode, Mode::Opened(..)).then(|| names_now(app, repo)).flatten()
}

/// Somebody has asked an index something. The first time after a while has kopia asked for new backups, behind the answer.
pub fn is_used(app: &App) {
    let before = app.passes.waiting.looks().used.replace(Instant::now());
    if before.is_some_and(|t| t.elapsed() < AWAY) || app.stand_in.is_some() || !matches!(rules(app).mode, Mode::Opened(..)) {
        return;
    }
    let all = scheduled(app).into_iter().map(|r| r.id).collect();
    app.passes.waiting.looks().opened = all;
    app.passes.bell.ring();
}

/// Indexes new backups while somebody uses KopiaLens. With nobody there, kopia isn't asked.
fn follow(app: &Shared) {
    {
        let mut looks = app.passes.waiting.looks();
        if looks.used.is_none_or(|t| t.elapsed() >= AWAY) {
            looks.opened.clear();
            return;
        }
    }
    let rules = rules(app);
    if !matches!(rules.mode, Mode::Opened(..)) || !may_run(app) {
        return;
    }
    let kept = passes::kept(app);
    for repo in scheduled(app) {
        let (was_opened, last_look) = {
            let looks = app.passes.waiting.looks();
            (looks.opened.contains(&repo.id), looks.last.get(&repo.id).copied())
        };
        let last = kept["nightly"][&repo.id].as_f64().unwrap_or(0.0).max(app.passes.last_start(&repo.id).unwrap_or(0.0));
        if app.jobs.holds_index(&repo.id).is_some() || !rules.looks(last, last_look, was_opened, now()) {
            continue;
        }
        let is_same = app.kopia.touches.is_same(&repo, Question::NewBackups, f64::INFINITY);
        let before = if is_same { None } else { app.kopia.touches.before(&repo, Question::NewBackups) };
        let names = if is_same { None } else { names_now(app, &repo) };
        {
            let mut looks = app.passes.waiting.looks();
            looks.last.insert(repo.id.clone(), now());
            looks.opened.remove(&repo.id);
        }
        if is_same {
            continue;
        }
        let is_known = names.as_ref().is_some_and(|n| kept["followed"][&repo.id] == n.as_str());
        app.kopia.touches.keep(&repo, Question::NewBackups, before.filter(|_| is_known));
        if is_known || names.is_none() {
            continue;
        }
        if passes::start(app, &repo.id, false, Trigger::New(now()))["started"] == true {
            tracing::info!("repository {}: an index run began because there are new backups", repo.id);
        }
        // The others get their turn when it is over
        return;
    }
}

// ---- the schedule

/// Repositories the schedule looks after, in their order.
fn scheduled(app: &App) -> Vec<Repo> {
    app.repos.list().all.iter().filter(|r| r.kind == "kopia" && !r.demo && !app.kopia.connection(r).is_through_server).cloned().collect()
}

/// Whether a run may begin by itself.
fn may_run(app: &App) -> bool {
    app.passes.running().is_none() && pause_state(app)["paused"] != true
}

/// Starts the run of the first repository that is due. The others get their turn when it is over.
fn tick(app: &Shared) {
    if !may_run(app) {
        return;
    }
    let rules = rules(app);
    let (kept, at, zone) = (passes::kept(app), now(), jiff::tz::TimeZone::system());
    for repo in scheduled(app).into_iter().filter(|r| app.jobs.holds_index(&r.id).is_none()) {
        let begun = kept["nightly"][&repo.id].as_f64().unwrap_or(0.0);
        let added = number(&repo.record["created"]).unwrap_or(0.0);
        if let Some(slot) = rules.due(begun.max(added), &kept["attempts"][&repo.id], at, &zone) {
            let answer = passes::start(app, &repo.id, false, Trigger::Nightly(slot));
            if answer["started"] == true {
                tracing::info!("repository {}: the index run of the schedule began", repo.id);
            }
            return;
        }
    }
}

// ---- housekeeping

/// Lets go of job logs that are older than somebody wants to keep them.
fn clean_logs(app: &App) {
    let days = number(&app.own.settings.get("log_cleanup_days")).unwrap_or(0.0);
    if days <= 0.0 {
        return;
    }
    let folder = std::fs::read_dir(app.own.data.join("logs").join("jobs"));
    let mut logs: Vec<(SystemTime, PathBuf)> =
        folder.into_iter().flatten().flatten().filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).and_then(|m| Some((m.modified().ok()?, e.path())))).collect();
    logs.sort_unstable_by(|a, b| b.cmp(a));
    let is_old = |t: &SystemTime| t.elapsed().is_ok_and(|e| e.as_secs_f64() > days * 86_400.0);
    let gone = logs.iter().skip(NEWEST_LOGS).filter(|(t, _)| is_old(t)).filter(|(_, p)| std::fs::remove_file(p).is_ok()).count();
    if gone > 0 {
        tracing::info!("removed {gone} job logs older than {days} days");
    }
}

/// kopia writes its own logs in the clear. Those of jobs that ended before theirs were encrypted are encrypted here.
fn seal_logs(app: &App) {
    if !app.own.vault.covers_files() || app.own.vault.is_shut() {
        return;
    }
    let open: Vec<PathBuf> = app.jobs.open_logs().iter().flat_map(|l| crate::jobs::kopia_logs(l)).collect();
    let files = std::fs::read_dir(app.own.data.join("logs").join("jobs")).into_iter().flatten().flatten().map(|e| e.path());
    let is_kopias = |p: &PathBuf| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains("-kopia-") && n.ends_with(".log"));
    for path in files.filter(is_kopias).filter(|p| !open.contains(p)) {
        if Vault::sealing(&path) != Some(kopialens_state::vault::Sealing::Encrypted) {
            app.own.vault.seal_lines(&path);
        }
    }
}

/// Whether kopia may be started for something nobody has asked for just now.
fn may_ask_kopia(app: &App, every: f64) -> bool {
    match app.own.settings.text("light_mode").as_str() {
        "off" => false,
        "always" => true,
        _ => app.indexes.since_last_question().is_some_and(|s| s.as_secs_f64() < every + 120.0),
    }
}

fn light(app: &Shared, every: f64) {
    clean_logs(app);
    seal_logs(app);
    app.own.backups.weekly();
    if app.own.vault.is_shut() {
        return;
    }
    if !app.is_demo {
        crate::backblaze::look(app);
        // Also where KopiaLens ran a repository's backups once and doesn't any more
        crate::engine::prune_history(app);
    }
    let may_ask = may_ask_kopia(app, every);
    let is_wished = app.own.settings.text("light_mode") == "always";
    for repo in scheduled(app) {
        if app.passes.is_running(&repo.id) {
            continue;
        }
        let Ok(repo) = app.repo(&repo.id) else { continue };
        if may_ask {
            // So that the next look at the times of the next backups is a current one. Where the repository's files tell
            // whether anything is new, the page that is opened next finds that out by itself
            if is_wished || !app.kopia.touches.can_tell(&repo) {
                app.read_listing(&repo);
            }
            if let Err(e) = policies::keep_current(app, &repo, DETAILS) {
                tracing::debug!("repository {}: the policies couldn't be read again: {}", repo.id, e.sentence());
            }
        }
        if stats::age(app, &repo).is_none_or(|age| age >= DETAILS) {
            stats::refresh(app, &repo);
        }
    }
    crate::memory::hand_back();
}

/// Says in the log how often kopia was started, so that nobody has to count when it becomes too much.
fn count_starts(app: &App) {
    let all = app.kopia.count_anew();
    let sum: usize = all.iter().map(|(_, n)| n).sum();
    let line = format!("kopia was asked {sum} times in the last day: {}", all.iter().map(|(what, n)| format!("{what} {n}")).collect::<Vec<_>>().join(", "));
    if sum > MANY * scheduled(app).len().max(1) {
        tracing::warn!("{line}");
    } else if sum > 0 {
        tracing::info!("{line}");
    }
}

/// Begins to look after everything that goes on by itself. Not while another server does.
pub fn begin(app: &Shared) {
    if app.stand_in.is_some() {
        return;
    }
    if !app.is_demo {
        passes::resume(app);
    }
    app.passes.waiting.load(app);
    let me = Arc::downgrade(app);
    let quiet = number(&app.own.settings.get("startup_delay")).unwrap_or(300.0).max(0.0);
    std::thread::spawn(move || {
        let begun = Instant::now();
        // Other programs start with the computer too, so the first turn waits
        let first = begun + Duration::from_secs_f64(quiet);
        let (mut next_tick, mut next_light, mut next_storages) = (first + TICK, first, begun + STORAGES);
        loop {
            let until = {
                let Some(app) = me.upgrade() else { return };
                let has_turns = !app.passes.waiting.is_empty() || !app.passes.waiting.looks().opened.is_empty();
                let queue = has_turns.then(|| Instant::now() + QUEUE);
                [Some(next_tick), Some(next_light), queue].into_iter().flatten().min().unwrap_or(next_tick)
            };
            let bell = me.upgrade().map(|a| a.passes.clone());
            let Some(passes) = bell else { return };
            passes.bell.wait(until.saturating_duration_since(Instant::now()));
            drop(passes);
            let Some(app) = me.upgrade() else { return };
            let turn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                work_off(&app);
                let at = Instant::now();
                if at >= next_light {
                    let every = number(&app.own.settings.get("light_interval")).unwrap_or(3600.0).max(60.0);
                    next_light = at + Duration::from_secs_f64(every);
                    light(&app, every);
                }
                if at >= next_tick {
                    next_tick = at + TICK;
                    if !app.is_demo && pause_state(&app)["paused"] != true {
                        crate::backblaze::tick(&app);
                    }
                    tick(&app);
                    crate::drives::tick(&app);
                    crate::recovery::look_after(&app);
                }
                follow(&app);
                if at >= next_storages && !app.is_demo {
                    next_storages = at + STORAGES;
                    count_starts(&app);
                    crate::connecting::look_at_storages(&app);
                }
            }));
            if turn.is_err() {
                tracing::error!("the scheduler met a fault and goes on");
            }
        }
    });
}

// ---- the routes

fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

pub async fn waiting(app: Shared, _: Asked) -> Answer {
    if app.stand_in.is_some() {
        // It keeps the list, and here only its file can be read
        app.passes.waiting.load(&app);
    }
    sent(json!({"pending": app.passes.waiting.shown(), "delay": delay(&app) as i64, "now": app.now()}))
}

pub async fn run_waiting(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    passes::needs_kopia(&app, &repo)?;
    let actor = asked.caller().actor;
    let work = move || {
        let begun = try_start(&app, &repo, Some(&actor));
        passes::note_token(&app, &actor, "index-start", &repo, begun["started"] == true);
        begun
    };
    sent(apart(work).await?)
}

/// Indexes every repository now, one after another. One that is being indexed already isn't taken again.
pub async fn index_all(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let actor = asked.caller().actor;
    let work = move || {
        let mut repos: Vec<Repo> = if app.is_showcase() { app.repos.list().all.iter().filter(|r| r.kind == "kopia").cloned().collect() } else { scheduled(&app) };
        repos.retain(|r| !app.passes.is_running(&r.id));
        let at = now();
        app.passes.waiting.change(&app, |all| {
            for repo in &repos {
                match all.iter_mut().find(|(r, _)| *r == repo.id) {
                    // A first run stays one, and only begins sooner
                    Some((_, before)) if before.reason == "first" => before.due = at,
                    Some((_, before)) => *before = Wish { asked: at, due: at, reason: ALL.into(), by: actor.clone() },
                    None => all.push((repo.id.clone(), Wish { asked: at, due: at, reason: ALL.into(), by: actor.clone() })),
                }
            }
        });
        // Backblaze's data is read by a reader of its own, beside kopia's
        let has_backblaze = !app.is_demo && app.repos.list().get(backblaze::ID).is_some();
        let reads_backblaze = has_backblaze && backblaze::start(&app, false);
        work_off(&app);
        repos.iter().for_each(|r| passes::note_token(&app, &actor, "index-start", &r.id, true));
        let queued: Vec<String> = repos.into_iter().map(|r| r.id).chain(reads_backblaze.then(|| backblaze::ID.to_owned())).collect();
        json!({"ok": true, "queued": queued})
    };
    sent(apart(work).await?)
}

/// Somebody stopped a run: the ones they asked for together with it don't begin either.
pub fn forget_all(app: &App) {
    if app.passes.waiting.all().iter().any(|(_, w)| w.reason == ALL) {
        app.passes.waiting.change(app, |all| all.retain(|(_, w)| w.reason != ALL));
    }
}

/// Indexes new repositories now, one after another.
pub async fn index_new(app: Shared, asked: Asked) -> Answer {
    ours(&app)?;
    let mut b = asked.body()?;
    let wished = b.texts_or_none("repos");
    b.checked()?;
    let list = app.repos.list();
    let known: Vec<&Repo> = wished.iter().filter_map(|id| list.get(id)).collect();
    if known.is_empty() {
        return Err(Refusal::bad("No repository to index."));
    }
    // One reached through a server has no index, and sample data comes with one
    let is_showcase = app.is_showcase();
    let wanted: Vec<String> = known.iter().filter(|r| !app.kopia.connection(r).is_through_server && (is_showcase || !r.demo)).map(|r| r.id.clone()).collect();
    // Backblaze's data is read by a reader of its own, beside kopia's
    let (for_backblaze, wanted): (Vec<String>, Vec<String>) = wanted.into_iter().partition(|id| !is_showcase && id == backblaze::ID);
    let reads_backblaze = !for_backblaze.is_empty() && backblaze::start(&app, false);
    let Some(first) = wanted.first().cloned() else { return sent(json!({"ok": true, "queued": for_backblaze, "started": reads_backblaze})) };
    let actor = asked.caller().actor;
    let work = move || {
        wanted.iter().for_each(|id| request(&app, id, Some(0.0), "first"));
        let begun = try_start(&app, &first, Some(&actor));
        // The schedule sees the wish at the same moment and may be quicker
        let queued: Vec<String> = for_backblaze.into_iter().chain(wanted).collect();
        json!({"ok": true, "queued": queued, "started": begun["started"] == true || app.passes.is_running(&first)})
    };
    sent(apart(work).await?)
}
