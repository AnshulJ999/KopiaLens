//! Backblaze's side of KopiaLens: when its data is read again, and the questions of its screens.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use axum::http::{HeaderValue, header};
use axum::response::IntoResponse;
use kopialens_backblaze::build::{Builder, is_cut_short, left_out, mark};
use kopialens_backblaze::files::{self, Drive, Files, Manifest};
use kopialens_backblaze::history::{Days, Seen, State, day_number};
use kopialens_backblaze::place::{Access, BLOCKED_ON_A_MAC, Place, Volume, Volumes, usual};
use kopialens_backblaze::questions::{Entry, Filter, Sort};
use kopialens_backblaze::read;
use kopialens_backblaze::rules::{Rules, made};
use kopialens_backblaze::{reports, takeover};
use kopialens_disk::list::List;
use kopialens_index::table::Key;
use kopialens_state::schedule::number;
use kopialens_state::vault::{Sealing, Vault};
use serde_json::{Value, json};

use crate::asked::{Asked, Query};
use crate::help::apart;
use crate::memory::hand_back;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, drive_questions, excluded, exports, sent};

pub const ID: &str = "bz";
/// How long the list of files stays in memory after the last question.
const IDLE: Duration = Duration::from_secs(3 * 60);
/// Seconds that lie at least between two readings of Backblaze's lists.
const SHORTEST_GAP: f64 = 300.0;
const USUAL_GAP: f64 = 6.0 * 3600.0;
const NAMED: usize = 300;
const LOCKED: &str = "the Backblaze store is encrypted and locked - unlock KopiaLens";
/// How long a change of the encryption level waits for a reading to end.
const PATIENCE: Duration = Duration::from_secs(600);
/// How long the badge of the repository waits for Backblaze's folder before it shows what was seen last.
const GLANCE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Backblaze {
    /// What is kept about the computer whose data is read now.
    kept: Mutex<Option<Kept>>,
    loaded: Mutex<Option<(PathBuf, SystemTime, Arc<Files>)>>,
    asked: Mutex<Option<Instant>>,
    is_watched: AtomicBool,
    /// Somebody works on the index. Two at once would write files of the same names.
    is_building: AtomicBool,
    /// It has to be read once more when this reading ends, as when another folder was chosen meanwhile.
    is_queued: AtomicBool,
    is_looking: AtomicBool,
    work: Mutex<Work>,
    seen: Mutex<Glance>,
    is_seen: Condvar,
}

/// What every open page shows and asks for again and again.
#[derive(Clone, Default)]
struct Badge {
    last_build: Option<f64>,
    last_look: Option<f64>,
    is_changed: bool,
    last_scan: Option<f64>,
    waits_for_scan: bool,
    computer: String,
}

/// The badge as it was seen last. The folder can lie on another computer that is off, and then only one thread waits.
#[derive(Default)]
struct Glance {
    badge: Badge,
    /// When somebody began to look, as long as that goes on.
    since: Option<Instant>,
    /// Counts the folders that were chosen: what comes of an earlier one doesn't count any more.
    turn: u64,
}

/// Keeps others from working on the index while this value lives.
pub struct Held<'a>(&'a AtomicBool);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Kept {
    computer: String,
    state: State,
    /// The history of 1.x, until the first index holds it.
    days: Option<Days>,
}

#[derive(Default, Clone)]
struct Work {
    progress: Value,
    last_run: f64,
    last_error: Option<String>,
    tried: f64,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One of the settings of Backblaze.
fn setting(app: &App, name: &str) -> Value {
    app.own.settings.all()["backblaze"][name].clone()
}

fn together(app: &App) -> Vec<String> {
    setting(app, "collapse_prefixes").as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_owned)).collect()
}

/// The folder the data is read from: the chosen one, or where Backblaze keeps it. Sample data never looks outside.
pub fn place(app: &App) -> Place {
    let chosen = setting(app, "bzdata_path").as_str().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).map(PathBuf::from);
    if app.is_demo {
        let own = &app.own.data;
        return Place(chosen.filter(|p| p.starts_with(own)).unwrap_or_else(|| own.join("bzdata")));
    }
    Place(chosen.or_else(usual).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData\Backblaze\bzdata")))
}

fn is_of_this_computer(app: &App, place: &Place) -> bool {
    let setting = setting(app, "computer");
    let setting = setting.as_str().unwrap_or("auto");
    if app.is_demo && setting == "auto" {
        return true;
    }
    place.is_of_this_computer(setting, &gethostname::gethostname().to_string_lossy())
}

/// The data's own drives stand for this computer's, so its figures can stand beside the disk's.
fn counts_here(app: &App) -> Option<Place> {
    let is_there = app.repos.list().get(ID).is_some();
    Some(place(app)).filter(|p| is_there && p.exists() && is_of_this_computer(app, p))
}

/// Backblaze's data folder where it is this computer's own, whether or not somebody added it to KopiaLens.
pub fn of_this_drive(app: &App) -> Option<PathBuf> {
    Some(place(app)).filter(|p| !app.is_demo && p.exists() && is_of_this_computer(app, p)).map(|p| p.0)
}

/// The computer's name as a part of file names.
fn safe(computer: &str) -> String {
    let name: String = computer.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if name.is_empty() { "computer".into() } else { name }
}

fn folder(app: &App, computer: &str) -> PathBuf {
    app.own.data.join("engine").join("bz").join(safe(computer))
}

fn state_file(app: &App, computer: &str) -> PathBuf {
    app.own.data.join(format!("backblaze_{}.json", safe(computer)))
}

fn key(app: &App) -> Option<Key> {
    app.own.vault.key().map(Key)
}

impl Backblaze {
    /// Works with what is kept about this computer, and saves it when `change` says so.
    fn with<T>(&self, app: &App, place: &Place, change: impl FnOnce(&mut Kept) -> (T, bool)) -> T {
        let computer = place.computer();
        let mut kept = locked(&self.kept);
        let (vault, file) = (&app.own.vault, state_file(app, &computer));
        // What can't be read now must not be taken for nothing, and later be saved over what is there
        if !vault.is_open() && (vault.is_shut() || Vault::sealing(&file) == Some(Sealing::Encrypted)) {
            *kept = None;
            return change(&mut Kept { computer, state: State::default(), days: None }).0;
        }
        if kept.as_ref().is_none_or(|k| k.computer != computer) {
            let saved = app.own.vault.read_json(&file).and_then(|v| serde_json::from_value(v).inspect_err(|e| tracing::warn!("{}: {e}", file.display())).ok());
            if saved.is_none() && file.is_file() {
                let aside = file.with_extension("json.damaged");
                tracing::error!("{} can't be read and is kept as {}", file.display(), aside.display());
                let _ = std::fs::rename(&file, aside);
            }
            *kept = Some(match saved {
                Some(state) => Kept { computer: computer.clone(), state, days: None },
                None => from_before(app, &computer),
            });
        }
        let Some(one) = kept.as_mut() else { unreachable!("it was just read") };
        let (out, is_new) = change(one);
        // What came from 1.x isn't saved before the index that belongs to it is there
        if is_new && one.days.is_none() {
            let saved = serde_json::to_value(&one.state).is_ok_and(|v| app.own.vault.write_json(&state_file(app, &computer), &v));
            if !saved {
                tracing::warn!("what is known about Backblaze couldn't be saved");
            }
        }
        out
    }

    fn state(&self, app: &App, place: &Place) -> State {
        self.with(app, place, |k| (k.state.clone(), false))
    }

    /// Forgets what is in memory, as when the folder or the key changed.
    pub fn forget(&self) {
        {
            let mut seen = locked(&self.seen);
            *seen = Glance { turn: seen.turn + 1, ..Glance::default() };
        }
        *locked(&self.kept) = None;
        *locked(&self.loaded) = None;
    }

    pub fn is_building(&self) -> bool {
        self.is_building.load(Ordering::Acquire)
    }

    fn is_free_for_me(&self) -> bool {
        !self.is_building.swap(true, Ordering::AcqRel)
    }

    /// `None`: somebody else works on the index.
    pub fn hold(&self) -> Option<Held<'_>> {
        self.is_free_for_me().then(|| Held(&self.is_building))
    }

    fn hold_patiently(&self) -> Option<Held<'_>> {
        let begun = Instant::now();
        loop {
            let held = self.hold();
            if held.is_some() || begun.elapsed() > PATIENCE {
                return held;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The list of files. An empty one as long as there is none.
    fn files(&self, app: &App, place: &Place) -> Result<Arc<Files>, Refusal> {
        let folder = folder(app, &place.computer());
        // The time first: a new index that comes in between is then read again instead of being missed
        let at = files::written(&folder).unwrap_or(SystemTime::UNIX_EPOCH);
        let Some(about) = Manifest::read(&folder) else { return Ok(Arc::default()) };
        // Whoever comes second waits for the one that loads it
        let mut loaded = locked(&self.loaded);
        if let Some((path, when, files)) = loaded.as_ref().filter(|(path, when, _)| *path == folder && *when == at) {
            let _ = (path, when);
            return Ok(files.clone());
        }
        let begun = Instant::now();
        let files = Arc::new(Files::load(&folder, &about, key(app).as_ref())?);
        tracing::info!("loaded Backblaze's file list in {} ms, {} MB", begun.elapsed().as_millis(), files.bytes() / 1_000_000);
        *loaded = Some((folder, at, files.clone()));
        Ok(files)
    }

    /// Lets go of the list once nobody has asked for a while.
    fn watch(app: &Shared) {
        let me = &app.backblaze;
        *locked(&me.asked) = Some(Instant::now());
        app.indexes.asked();
        if me.is_watched.swap(true, Ordering::AcqRel) {
            return;
        }
        let app = Arc::downgrade(app);
        tokio::spawn(async move {
            loop {
                let Some(app) = app.upgrade() else { return };
                let since = locked(&app.backblaze.asked).map_or(IDLE, |a| a.elapsed());
                let Some(rest) = IDLE.checked_sub(since).filter(|r| !r.is_zero()) else {
                    *locked(&app.backblaze.loaded) = None;
                    app.backblaze.is_watched.store(false, Ordering::Release);
                    let _ = tokio::task::spawn_blocking(hand_back).await;
                    return;
                };
                drop(app);
                tokio::time::sleep(rest).await;
            }
        });
    }
}

fn from_before(app: &App, computer: &str) -> Kept {
    let is_ours = |path: &&PathBuf| takeover::computer(path).is_some_and(|c| c == computer.to_lowercase());
    let found = takeover::databases(&app.own.data);
    let history = found
        .iter()
        .find(is_ours)
        .and_then(|path| takeover::history(path).inspect_err(|e| tracing::warn!("{} couldn't be read, so the history in it isn't taken over: {e}", path.display())).ok());
    let (state, days) = history.unwrap_or_default();
    if !days.day.is_empty() {
        tracing::info!("took over {} rows of Backblaze's history from an earlier version", days.day.len());
    }
    Kept { computer: computer.to_owned(), state, days: Some(days) }
}

// ---- reading it again

/// Whether something changed since the files were read. Only looks at the dates of Backblaze's lists, and through those
/// that were written since.
fn has_changed(place: &Place, state: &mut State) -> bool {
    let volumes = place.volumes();
    let mut out = !state.rules.is_empty() && state.rules != Rules::read(place, volumes.is_mac).mark();
    for v in volumes.all.iter().filter(|v| !is_cut_short(&v.list)) {
        let Some((changed, size)) = read::state(&v.list) else { continue };
        let Some(seen) = state.lists.get_mut(&v.key) else {
            out = true;
            continue;
        };
        if (seen.changed, seen.size) == (changed, size) {
            continue;
        }
        match mark(&v.list) {
            Ok(now) if now == seen.mark => (seen.changed, seen.size) = (changed, size),
            Ok(_) => out = true,
            // The next look tries again
            Err(e) => tracing::warn!("Backblaze's list of {} couldn't be read: {e}", v.label),
        }
    }
    out
}

/// Reads everything that is new and puts the list of files together again.
/// Newer versions of Backblaze don't write down any more what they leave out, but their rules can still be read.
fn add_left_out(builder: &mut Builder, volume: &Volume, rules: &Rules, list: &List) {
    use rayon::prelude::*;
    let separator = volume.separator().to_string();
    let path = |folder: u32| volume.root() + &list.way(folder).join(&separator);
    let of_folder = |folder: u32| {
        let mut rule = left_out(rules, volume, &path(folder));
        list.files_in(folder).map(|f| rule(list.names.get(list.name[f]))).collect::<Vec<u32>>()
    };
    let all: Vec<Vec<u32>> = (0..list.folders.parent.len() as u32).into_par_iter().map(of_folder).collect();
    for (folder, numbers) in all.iter().enumerate().filter(|(_, n)| n.iter().any(|n| *n != 0)) {
        let files = list.files_in(folder as u32).zip(numbers).map(|(f, rule)| (list.names.get(list.name[f]), list.size.get(f), *rule));
        builder.add(volume, &path(folder as u32), files);
    }
}

/// Backblaze's files, where it backs up this computer.
pub fn files_here(app: &App) -> Option<Arc<Files>> {
    let place = counts_here(app)?;
    let files = app.backblaze.files(app, &place).ok();
    if let Some(app) = app.me() {
        Backblaze::watch(&app);
    }
    files.filter(|f| !f.name.is_empty())
}

fn build(app: &App, is_forced: bool) -> Result<(), String> {
    let (me, place) = (&app.backblaze, place(app));
    match place.access() {
        Access::Open => {}
        Access::Missing => return Err(format!("bzdata not found at {}", place.0.display())),
        Access::Blocked => {
            let how = if cfg!(target_os = "macos") { format!("; on a Mac, {BLOCKED_ON_A_MAC}") } else { String::new() };
            return Err(format!("KopiaLens can't open Backblaze's data folder ({}): permission denied{how}", place.0.display()));
        }
    }
    let (is_covered, key) = (app.own.vault.covers_files(), key(app));
    if is_covered && key.is_none() {
        return Err(LOCKED.into());
    }
    let (at, begun) = (app.now(), Instant::now());
    let computer = place.computer();
    let folder = folder(app, &computer);
    let volumes = place.volumes();
    let rules = Rules::read(&place, volumes.is_mac);
    let (mut state, days) = me.with(app, &place, |k| ((k.state.clone(), k.days.clone()), false));

    let old = Manifest::read(&folder);
    if key.is_none() && old.as_ref().is_some_and(|o| o.encrypted) {
        return Err(LOCKED.into());
    }
    let before = old.as_ref().and_then(|about| Files::load(&folder, about, key.as_ref()).inspect_err(|e| tracing::warn!("Backblaze's index is made anew: {e}")).ok());
    let is_same = !is_forced && before.is_some() && state.rules == rules.mark();
    let (mut read_again, mut seen) = (vec![], BTreeMap::new());
    for v in volumes.all.iter().filter(|v| !is_cut_short(&v.list)) {
        let Some((changed, size)) = read::state(&v.list) else { continue };
        let known = state.lists.get(&v.key).filter(|_| is_same && before.as_ref().is_some_and(|b| b.drives.iter().any(|d| d.key == v.key)));
        let marked = match known {
            Some(k) if (k.changed, k.size) == (changed, size) => k.mark.clone(),
            _ => mark(&v.list).unwrap_or_default(),
        };
        let is_listed = is_of_this_computer(app, &place) && drive_questions::for_backblaze(app, &v.mount).is_some();
        if known.is_none_or(|k| k.mark != marked || marked.is_empty() || is_listed && !k.has_left_out) {
            read_again.push(v);
        }
        seen.insert(v.key.clone(), Seen { changed, size, mark: marked, has_left_out: is_listed });
    }
    if !read_again.is_empty() || before.is_none() {
        let sizes: Vec<u64> = read_again.iter().map(|v| seen[&v.key].size).collect();
        let all = sizes.iter().sum::<u64>().max(1);
        let tell = |i: usize, bytes: u64| {
            let share = (sizes[..i].iter().sum::<u64>() + bytes) as f64 / all as f64;
            locked(&me.work).progress = json!({"drive": read_again[i].label, "at": i + 1, "of": sizes.len(), "share": (share * 1e4).round() / 1e4});
        };
        let mut builder = Builder::new(&rules, volumes.separator());
        for (i, v) in read_again.iter().enumerate() {
            tell(i, 0);
            builder.read(v, &rules, |bytes| tell(i, bytes)).map_err(|e| e.to_string())?;
            if let Some(l) = drive_questions::for_backblaze(app, &v.mount).filter(|_| seen[&v.key].has_left_out) {
                add_left_out(&mut builder, v, &rules, &l.list);
            }
        }
        locked(&me.work).progress = json!({"drive": null, "at": null, "of": null, "share": 1.0});
        // A drive whose list is the same, was cut short, or is gone keeps what is known
        if let Some(before) = &before {
            before.drives.iter().filter(|d| read_again.iter().all(|v| v.key != d.key)).for_each(|d| builder.keep(before, &d.key));
        }
        let files = builder.finish();
        // The index has them, if there is one; before that only an earlier version does
        let of_index =
            old.as_ref().and_then(|about| files::days(&folder, about, key.as_ref()).inspect_err(|e| tracing::warn!("the folder sizes of earlier days can't be read: {e}")).ok());
        let mut days = of_index.or(days).unwrap_or_default();
        if let Some(today) = day_number(&read::day(at)).filter(|t| !days.has(*t)) {
            let keep = number(&setting(app, "history_days")).unwrap_or(90.0).max(0.0) as u32;
            days.add(files.backed_up_by_folder(2).into_iter().map(|(folder, files, bytes)| (today, folder, files, bytes)), today.saturating_sub(keep));
        }
        files.save(&folder, &days, at, key.as_ref().filter(|_| is_covered)).map_err(|e| e.to_string())?;
        files::tidy(&folder);
        state.last_build = Some(at);
        tracing::info!("read Backblaze's lists of {} drive(s): {} files in {:.1} s", read_again.len(), files.name.len(), begun.elapsed().as_secs_f64());
    }
    if is_forced || state.ids.is_none() {
        state.ids = reports::all_ids(&place);
    }
    reports::note(&place, &mut state, at);
    (state.lists, state.rules) = (seen, rules.mark());
    (state.is_changed, state.last_look) = (false, Some(at));
    state.waits_for_scan = volumes.all.iter().all(|v| is_cut_short(&v.list));
    me.with(app, &place, |k| {
        *k = Kept { computer: k.computer.clone(), state, days: None };
        ((), true)
    });
    Ok(())
}

/// Reads it again behind the answer. `false`: that is going on already.
pub fn start(app: &Shared, is_forced: bool) -> bool {
    if !app.backblaze.is_free_for_me() {
        return false;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let me = &app.backblaze;
        let held = Held(&me.is_building);
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&app, is_forced))).unwrap_or_else(|_| Err("reading Backblaze's data broke off".into()));
        let mut work = locked(&me.work);
        work.tried = app.now();
        work.progress = Value::Null;
        match done {
            Ok(()) => (work.last_run, work.last_error) = (app.now(), None),
            Err(why) => {
                tracing::error!("Backblaze: {why}");
                work.last_error = Some(why);
            }
        }
        drop(work);
        drop(held);
        hand_back();
        if me.is_queued.swap(false, Ordering::AcqRel) {
            start(&app, false);
        }
    });
    true
}

/// Makes up for a reading that was refused only because the key wasn't there yet.
pub fn unlocked(app: &Shared) {
    let was_refused = locked(&app.backblaze.work).last_error.take_if(|why| why == LOCKED).is_some();
    if was_refused {
        start(app, false);
    }
}

/// Whether Backblaze belongs to this install and may be read without anybody asking.
fn is_automatic(app: &App) -> bool {
    setting(app, "updates") != "off" && app.repos.list().get(ID).is_some()
}

/// A cheap look for something new, once an hour. It also copies what Backblaze will lock or forget. Nobody waits for it:
/// the folder can lie on another computer.
pub fn look(app: &Shared) {
    if !is_automatic(app) || app.backblaze.is_looking.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| look_through(&app))).is_err() {
            tracing::error!("the look at Backblaze's data broke off");
        }
        app.backblaze.is_looking.store(false, Ordering::Release);
        hand_back();
    });
}

fn look_through(app: &App) {
    let (me, place) = (&app.backblaze, place(app));
    if me.is_building() || place.access() != Access::Open || app.own.vault.is_shut() {
        return;
    }
    let (at, before) = (app.now(), me.state(app, &place));
    let mut state = before.clone();
    reports::note(&place, &mut state, at);
    state.is_changed |= has_changed(&place, &mut state) || state.last_build.is_none();
    state.last_look = Some(at);
    me.with(app, &place, |k| {
        // A reading that began meanwhile notes all of this itself
        let is_current = !me.is_building() && (k.state.last_build, k.state.last_look) == (before.last_build, before.last_look);
        if is_current {
            k.state = state;
        }
        ((), is_current)
    });
}

/// Reads the lists again when something new was seen, but not too often.
pub fn tick(app: &Shared) {
    if !is_automatic(app) || app.backblaze.is_building() {
        return;
    }
    let seen = badge(app);
    let gap = number(&setting(app, "bz_reindex_min_gap")).unwrap_or(USUAL_GAP).max(SHORTEST_GAP);
    let retry = number(&app.own.settings.get("index_retry_delay")).unwrap_or(900.0).max(60.0);
    let (at, tried) = (app.now(), locked(&app.backblaze.work).tried);
    if seen.is_changed && seen.last_build.is_none_or(|b| at - b >= gap) && at - tried >= retry {
        start(app, false);
    }
}

/// Makes the first index, also of sample data. Nothing else at the start waits for it.
pub fn begin(app: &Shared) {
    if app.repos.list().get(ID).is_none() || app.own.vault.is_shut() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let place = place(&app);
        if place.access() == Access::Open && Manifest::read(&folder(&app, &place.computer())).is_none() {
            start(&app, false);
        }
    });
}

// ---- for other parts of the server

fn look_at_badge(app: &App) -> Badge {
    let place = place(app);
    let state = app.backblaze.state(app, &place);
    Badge {
        last_build: state.last_build,
        last_look: state.last_look,
        is_changed: state.is_changed,
        last_scan: place.newest_scan(),
        waits_for_scan: state.waits_for_scan,
        computer: place.computer(),
    }
}

fn badge(app: &Shared) -> Badge {
    let me = &app.backblaze;
    let mut seen = locked(&me.seen);
    if seen.since.is_none() {
        seen.since = Some(Instant::now());
        let (app, turn) = (app.clone(), seen.turn);
        std::thread::spawn(move || {
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| look_at_badge(&app)));
            let mut seen = locked(&app.backblaze.seen);
            if seen.turn == turn {
                seen.since = None;
                if let Ok(badge) = found {
                    seen.badge = badge;
                }
                app.backblaze.is_seen.notify_all();
            }
        });
    }
    let left = GLANCE.saturating_sub(seen.since.map_or(GLANCE, |s| s.elapsed()));
    let (seen, _) = me.is_seen.wait_timeout_while(seen, left, |s| s.since.is_some()).unwrap_or_else(PoisonError::into_inner);
    seen.badge.clone()
}

/// What the badge of the repository says about how current it is.
pub fn freshness(app: &Shared, row: &mut Value) {
    let seen = badge(app);
    row["running"] = json!(app.backblaze.is_building());
    row["last_index"] = json!(seen.last_build);
    row["last_check_ts"] = json!(seen.last_look);
    row["pending"] = json!(seen.is_changed);
    row["last_scan"] = json!(seen.last_scan);
    row["waiting_for_scan"] = json!(seen.waits_for_scan);
    row["computer"] = json!(seen.computer);
}

/// Files and bytes that are backed up of everything directly in a folder, by its name (in lower case where a computer
/// doesn't tell case apart). `None`: another computer's data says nothing about this one's disks.
pub fn backed_children(app: &App, path: &str) -> Option<Vec<(String, u64, u64)>> {
    let place = counts_here(app)?;
    let files = app.backblaze.files(app, &place).ok()?;
    // The list goes again when nobody asks any more
    app.me().iter().for_each(Backblaze::watch);
    let name = |e: &Entry| if files.separator == '\\' { e.name.to_lowercase() } else { e.name.clone() };
    Some(files.children(path).iter().filter(|e| e.sum.files > 0).map(|e| (name(e), e.sum.files, e.sum.bytes)).collect())
}

/// The same for a whole drive.
pub fn backed_drive(app: &App, path: &str) -> (u64, u64) {
    let Some(place) = counts_here(app) else { return (0, 0) };
    let wanted = |root: &str| root.trim_end_matches(['\\', '/']).eq_ignore_ascii_case(path.trim_end_matches(['\\', '/']));
    let volumes = place.volumes();
    let drives = drives(app, &place).unwrap_or_default();
    let found = volumes.all.iter().find(|v| wanted(&v.root())).and_then(|v| drives.iter().find(|d| d.key == v.key));
    found.map_or((0, 0), |d| (d.files, d.bytes))
}

pub fn for_report(app: &App) -> Vec<String> {
    let place = place(app);
    let indexed: Vec<String> = drives(app, &place).unwrap_or_default().into_iter().map(|d| d.key).collect();
    reports::for_report(&place, &app.backblaze.state(app, &place), &indexed, app.now())
}

fn all_folders(app: &App) -> Vec<PathBuf> {
    std::fs::read_dir(app.own.data.join("engine").join("bz")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| Manifest::read(p).is_some()).collect()
}

/// The indexes that are encrypted, for starting over.
pub fn encrypted_folders(app: &App) -> Vec<PathBuf> {
    all_folders(app).into_iter().filter(|p| Manifest::read(p).is_some_and(|m| m.encrypted)).collect()
}

/// What an earlier version kept and nothing reads any more: its list of files, and each database whose history was taken
/// over. One of a computer that wasn't read since stays, or its history would be lost.
pub fn left_over(app: &App) -> Vec<PathBuf> {
    let data = &app.own.data;
    let mut out: Vec<PathBuf> = Some(data.join("bz")).filter(|p| p.is_dir() && !all_folders(app).is_empty()).into_iter().collect();
    for database in takeover::databases(data) {
        if takeover::computer(&database).is_some_and(|c| state_file(app, &c).is_file()) {
            let beside = |end: &str| PathBuf::from(format!("{}{end}", database.display()));
            out.extend(["-wal", "-shm"].map(beside).into_iter().filter(|p| p.is_file()));
            out.push(database);
        }
    }
    out
}

/// Whether an index is encrypted that shouldn't be, or the other way round.
pub fn is_pending(app: &App, encrypted: bool) -> bool {
    all_folders(app).iter().filter_map(|p| Manifest::read(p)).any(|m| m.encrypted != encrypted)
}

/// How the index stands against what the level asks.
pub fn sealing(app: &App) -> Value {
    let about = Manifest::read(&folder(app, &place(app).computer()));
    let is_pending = is_pending(app, app.own.vault.covers_files());
    json!({"repo": ID, "generation": about.as_ref().map(|a| a.generation), "encrypted": about.as_ref().is_some_and(|a| a.encrypted), "pending": is_pending, "exists": about.is_some()})
}

/// Encrypts or decrypts the indexes, once nobody reads into them. How many tables were rewritten.
pub fn seal(app: &App, key: &Key, encrypted: bool) -> Result<usize, String> {
    if !app.backblaze.is_building() && !is_pending(app, encrypted) {
        return Ok(0);
    }
    let Some(_held) = app.backblaze.hold_patiently() else { return Err("Backblaze's data is still being read".into()) };
    let mut count = 0;
    for folder in all_folders(app) {
        if let Some(n) = files::reseal(&folder, key, encrypted).map_err(|e| e.to_string())? {
            count += n;
            files::tidy(&folder);
        }
    }
    *locked(&app.backblaze.loaded) = None;
    Ok(count)
}

// ---- the routes

/// The place, if its data can be reached. An install without Backblaze is nothing unusual.
fn there(app: &App) -> Result<Place, Refusal> {
    let place = place(app);
    if place.exists() {
        return Ok(place);
    }
    Err(Refusal::missing(format!("Can't reach the Backblaze data folder {}. Check that it's there, or set it in Settings > Backblaze.", place.0.display())))
}

/// Answers a question away from the threads that serve requests.
async fn asked<T: Send + 'static>(app: &Shared, work: impl FnOnce(&App, &Place) -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
    let mine = app.clone();
    let out = apart(move || there(&mine).and_then(|place| work(&mine, &place))).await?;
    Backblaze::watch(app);
    out
}

fn drives(app: &App, place: &Place) -> Result<Vec<Drive>, Refusal> {
    let folder = folder(app, &place.computer());
    Ok(Manifest::read(&folder).map(|about| files::drives(&folder, &about, key(app).as_ref())).transpose()?.unwrap_or_default())
}

/// A drive's name and where it begins, also of one that is no longer there.
fn shown(volumes: &Volumes, key: &str) -> (String, String) {
    volumes.get(key).map_or_else(|| (format!("{key}:"), format!("{key}:\\")), |v| (v.label.clone(), v.root()))
}

/// In the order of the drives, those that are gone last.
fn in_order(mut drives: Vec<Drive>, volumes: &Volumes) -> Vec<Drive> {
    drives.sort_by_key(|d| (volumes.all.iter().position(|v| v.key == d.key).unwrap_or(usize::MAX), d.key.clone()));
    drives.retain(|d| d.total > 0);
    drives
}

pub async fn status(app: Shared, _: Asked) -> Answer {
    let work = move || {
        let (me, place, now) = (&app.backblaze, place(&app), locked(&app.backblaze.work).clone());
        let state = me.state(&app, &place);
        let is_building = me.is_building();
        let mut out = json!({
            "building": is_building, "progress": if is_building { now.progress } else { Value::Null }, "available": place.exists(), "last_run": now.last_run, "last_error": now.last_error,
            "last_check_ts": state.last_look, "last_reindex_ts": state.last_build, "pending": state.is_changed, "waiting_for_scan": state.waits_for_scan,
            "folder_change_pending": is_building && state.last_build.is_none(), "last_scan": place.newest_scan(), "computer": place.computer(),
            "rebuild_queued": me.is_queued.load(Ordering::Acquire),
        });
        match drives(&app, &place) {
            Ok(all) => {
                let volumes = place.volumes();
                let all = in_order(all, &volumes);
                let row = |d: &Drive| {
                    let (label, root) = shown(&volumes, &d.key);
                    json!({"drive": d.key, "total": d.total, "backed": d.files, "label": label, "root": root})
                };
                out["built"] = json!(!all.is_empty());
                out["drives"] = all.iter().map(row).collect();
                out["total_files"] = json!(all.iter().map(|d| d.total).sum::<u64>());
                out["backed_files"] = json!(all.iter().map(|d| d.files).sum::<u64>());
                out["cached_at"] = json!(state.last_build);
                out["remaining"] = reports::remaining(&place);
                out["platform"] = json!(volumes.platform());
                out["sep"] = json!(volumes.separator());
                out["this_computer"] = json!(is_of_this_computer(&app, &place));
            }
            Err(e) => out["error"] = json!(e.sentence()),
        }
        out
    };
    sent(apart(work).await?)
}

pub async fn refresh(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let is_forced = q.yes("force");
    q.checked()?;
    let mine = app.clone();
    apart(move || there(&mine)).await??;
    sent(if start(&app, is_forced) { json!({"started": true}) } else { json!({"started": false, "reason": "already running"}) })
}

fn overview_of(app: &App, place: &Place) -> Result<Value, Refusal> {
    let volumes = place.volumes();
    let ((files, bytes), by_drive) = reports::totals(place);
    let waiting = reports::waiting_by_drive(place, &volumes);
    let row = |d: &Drive| {
        let (label, root) = shown(&volumes, &d.key);
        let theirs = volumes.get(&d.key).and_then(|v| by_drive.get(&v.guid));
        json!({
            "drive": d.key, "total": d.total, "backed_files": d.files, "backed_bytes": d.bytes, "excluded_files": d.left_out, "excluded_bytes": d.left_out_bytes,
            "auth_files": theirs.map(|t| t.0), "auth_bytes": theirs.map(|t| t.1), "diff": theirs.map(|t| d.files as i64 - t.0), "queue_files": waiting.get(&d.key).copied().unwrap_or(0),
            "label": label, "root": root,
        })
    };
    let rows: Vec<Value> = in_order(drives(app, place)?, &volumes).iter().map(row).collect();
    Ok(json!({"rows": rows, "auth_grand_files": files, "auth_grand_bytes": bytes, "cached_at": app.backblaze.state(app, place).last_build}))
}

pub async fn overview(app: Shared, _: Asked) -> Answer {
    sent(asked(&app, overview_of).await?)
}

pub async fn stats(app: Shared, _: Asked) -> Answer {
    sent(asked(&app, |app, place| Ok(reports::stats(place, &app.backblaze.state(app, place)))).await?)
}

pub async fn churn(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let (top, depth, is_together) = (q.count("top", 200), q.count("depth", 2), q.text("collapse").is_none() || q.yes("collapse"));
    q.checked()?;
    let work = move |app: &App, place: &Place| {
        let (total, folders) = reports::new_files(place, depth, &if is_together { together(app) } else { vec![] });
        let (files, volumes) = (app.backblaze.files(app, place)?, place.volumes());
        let index = folder(app, &place.computer());
        let days = Manifest::read(&index).map(|about| files::days(&index, &about, key(app).as_ref())).transpose()?.unwrap_or_default();
        let share = |count: u64| format!("{:.1}", 100.0 * count as f64 / total.max(1) as f64).parse::<f64>().unwrap_or(0.0);
        let row = |(folder, count): (String, u64)| {
            let sum = files.below(&folder);
            let state = if sum.total() == 0 {
                "gone"
            } else if sum.files > 0 {
                "active"
            } else {
                "excluded"
            };
            let before = days.is_more_than_one().then(|| days.first_files(&folder)).flatten();
            json!({
                "count": count, "pct": share(count), "drive": volumes.key_for(&folder), "status": state, "backed_now": sum.files, "bytes_now": sum.bytes,
                "delta": before.map(|b| sum.files as i64 - i64::from(b)), "folder": folder,
            })
        };
        Ok(json!({"total_recent": total.max(1), "rows": folders.into_iter().take(top).map(row).collect::<Vec<_>>(), "depth": depth}))
    };
    sent(asked(&app, work).await?)
}

fn filter(q: &mut Query, state: &str) -> Result<Filter, Refusal> {
    let is_backed_up = match q.text_or("status", state).as_str() {
        "backed" => Some(true),
        "excluded" => Some(false),
        _ => None,
    };
    Ok(Filter {
        typed: crate::typed::conditions(&q.text_or("q", ""), q.text("words").as_deref(), crate::typed::BACKBLAZE)?,
        drive: q.text_or("drive", ""),
        extensions: q.text_or("ext", ""),
        without_extensions: q.text_or("ext_exclude", ""),
        is_backed_up,
        min_size: 0,
    })
}

fn wanted(q: &mut Query) -> Result<(Filter, Sort, bool), Refusal> {
    let filter = Filter { min_size: q.whole("min_size", 0).max(0) as u64, ..filter(q, "all")? };
    Ok((filter, Sort::named(&q.text_or("sort", "size")), !q.text_or("direction", "desc").eq_ignore_ascii_case("asc")))
}

pub async fn search(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let (filter, sort, descending) = wanted(&mut q)?;
    let typed = crate::typed::understood(&q.text_or("q", ""), q.text("words").as_deref(), crate::typed::BACKBLAZE);
    let (limit, offset) = (q.count("limit", 500), q.count("offset", 0));
    q.checked()?;
    let work = move |app: &App, place: &Place| {
        let files = app.backblaze.files(app, place)?;
        let (total, found) = files.search(&filter, sort, descending, offset, limit);
        let row = |(folder, file): &(u32, usize)| {
            let name = files.name[*file];
            json!({
                "drive": files.drive_of(*folder).key, "full_path": files.file_path(*folder, *file), "name": files.names.get(name), "size": files.size.get(*file),
                "ext": kopialens_backblaze::rules::extension(files.names.folded(name)), "excluded": u8::from(files.rule.get(*file) != 0), "excl_rule": files.rule_of(*file),
            })
        };
        Ok(json!({"total": total, "rows": found.iter().map(row).collect::<Vec<_>>(), "typed": typed}))
    };
    sent(asked(&app, work).await?)
}

pub async fn path_status(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let path = q.needed("path");
    q.checked()?;
    if path.is_empty() {
        return Err(Refusal::bad("path is required"));
    }
    let work = move |app: &App, place: &Place| {
        let files = app.backblaze.files(app, place)?;
        Ok(match files.file_at(&path) {
            Some(file) => json!({"found": true, "excluded": files.rule.get(file) != 0, "rule": files.rule_of(file), "size": files.size.get(file)}),
            None => json!({"found": false}),
        })
    };
    sent(asked(&app, work).await?)
}

pub async fn export(app: Shared, request: Asked) -> Answer {
    const AT_ONCE: usize = 5000;
    let mut q = request.query();
    let (filter, sort, descending) = wanted(&mut q)?;
    let name = q.text_or("filename", "");
    q.checked()?;
    let name = exports::name_from_page(&name, "csv").unwrap_or_else(|| exports::name("search", &q.text_or("q", ""), "BZ", "csv", exports::today(&app)));
    let files = asked(&app, |app, place| app.backblaze.files(app, place)).await?;
    let (pen, body) = exports::written();
    tokio::task::spawn_blocking(move || {
        let mut text = String::new();
        exports::csv_line(&mut text, ["drive", "full_path", "name", "ext", "size", "excluded", "excl_rule"]);
        let (_, found) = files.search(&filter, sort, descending, 0, usize::MAX);
        for part in found.chunks(AT_ONCE) {
            for (folder, file) in part {
                let name = files.name[*file];
                let (path, size) = (files.file_path(*folder, *file), files.size.get(*file).to_string());
                let is_left_out = if files.rule.get(*file) != 0 { "1" } else { "0" };
                let fields = [&files.drive_of(*folder).key, &path, files.names.get(name), kopialens_backblaze::rules::extension(files.names.folded(name)), &size, is_left_out];
                exports::csv_line(&mut text, fields.into_iter().chain([files.rule_of(*file).unwrap_or_default()]));
            }
            if !pen.write(std::mem::take(&mut text)) {
                return;
            }
        }
        pen.write(text);
    });
    let named = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(|e| Refusal::failed(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8")), (header::CONTENT_DISPOSITION, named)], body).into_response())
}

pub async fn groups(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let filter = filter(&mut q, "backed")?;
    let (depth, min_files, top) = (q.count("depth", 2), q.count("min_files", 1), q.count("top", 300));
    let is_together = q.text("collapse").is_none() || q.yes("collapse");
    q.checked()?;
    let work = move |app: &App, place: &Place| {
        let found = app.backblaze.files(app, place)?.groups(&filter, depth, &if is_together { together(app) } else { vec![] }, min_files as u64, top);
        Ok(json!({"depth": depth, "rows": found.iter().map(|(folder, files, bytes)| json!({"folder": folder, "files": files, "bytes": bytes})).collect::<Vec<_>>()}))
    };
    sent(asked(&app, work).await?)
}

fn entries(app: &App, place: &Place, path: &str) -> Result<Vec<Value>, Refusal> {
    let one = |e: &Entry| {
        json!({
            "name": e.name, "is_dir": e.is_folder, "total_files": e.sum.total(), "backed_files": e.sum.files, "backed_bytes": e.sum.bytes, "excluded_files": e.sum.left_out,
            "excluded_bytes": e.sum.left_out_bytes, "total_bytes": e.sum.bytes + e.sum.left_out_bytes, "status": e.sum.state(), "excl_rule": e.rule,
        })
    };
    Ok(app.backblaze.files(app, place)?.children(path).iter().map(one).collect())
}

fn prefix(request: &Asked) -> Result<String, Refusal> {
    let mut q = request.query();
    let prefix = q.needed("prefix");
    q.checked()?;
    Ok(prefix)
}

pub async fn folder_of(app: Shared, request: Asked) -> Answer {
    let prefix = prefix(&request)?;
    sent(asked(&app, move |app, place| Ok(json!({"children": entries(app, place, &prefix)?, "prefix": prefix}))).await?)
}

pub async fn covered(app: Shared, request: Asked) -> Answer {
    let prefix = prefix(&request)?;
    let work = move |app: &App, place: &Place| {
        let items = entries(app, place, &prefix)?;
        Ok(json!({"prefix": prefix, "count": items.len(), "items": items}))
    };
    sent(asked(&app, work).await?)
}

pub async fn covered_drives(app: Shared, _: Asked) -> Answer {
    let work = |app: &App, place: &Place| {
        let mut all = overview_of(app, place)?;
        let (is_here, volumes) = (is_of_this_computer(app, place), place.volumes());
        let of_kopia = |root: &str| excluded::backed_below(app, root, (!volumes.is_mac).then_some("")).unwrap_or_default();
        let mut row = |r: Value| {
            let root = r["root"].as_str().unwrap_or_default().to_owned();
            let (mut bytes, mut files) = if is_here { of_kopia(&root) } else { (0, 0) };
            // What is on a drive mounted inside this one counts there only
            for inner in volumes.all.iter().filter(|v| is_here && v.root() != root && v.root().starts_with(&root)) {
                let (b, f) = of_kopia(&inner.mount);
                (bytes, files) = (bytes.saturating_sub(b), files.saturating_sub(f));
            }
            json!({
                "drive": r["drive"], "label": r["label"], "path": root, "total_files": r["total"], "backed_files": r["backed_files"], "backed_bytes": r["backed_bytes"],
                "excluded_files": r["excluded_files"], "excluded_bytes": r["excluded_bytes"], "auth_files": r["auth_files"], "diff": r["diff"], "kopia_backed_files": files, "kopia_backed_bytes": bytes,
            })
        };
        let rows: Vec<Value> = all["rows"].as_array_mut().map(std::mem::take).unwrap_or_default().into_iter().map(&mut row).collect();
        Ok(json!({"drives": rows, "grand_files": all["auth_grand_files"], "grand_bytes": all["auth_grand_bytes"], "cross_check": is_here}))
    };
    sent(asked(&app, work).await?)
}

/// What kopia's backups hold of a folder, to stand beside Backblaze's figures.
pub async fn kopia_coverage(app: Shared, request: Asked) -> Answer {
    let prefix = prefix(&request)?;
    let work = move |app: &App| {
        let is_here = is_of_this_computer(app, &place(app));
        let found = if is_here { excluded::backed_children(app, &prefix, None).unwrap_or_default() } else { Default::default() };
        let all: serde_json::Map<String, Value> = found.into_iter().map(|(name, b)| (name, json!({"bytes": b.size, "files": b.files, "repos": b.repos}))).collect();
        json!({"prefix": prefix, "coverage": all})
    };
    let mine = app.clone();
    sent(apart(move || work(&mine)).await?)
}

pub async fn exclusions(app: Shared, _: Asked) -> Answer {
    let work = |app: &App, place: &Place| {
        let rules = Rules::read(place, place.volumes().is_mac);
        let index = folder(app, &place.computer());
        let mut impact = Manifest::read(&index).map(|about| files::rules(&index, &about, key(app).as_ref())).transpose()?.unwrap_or_default();
        impact.retain(|r| r.1 > 0);
        impact.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        let is_idle = |f: &&String| !impact.iter().any(|(rule, ..)| rule.strip_prefix("folder:") == Some(f.as_str()));
        Ok(json!({
            "layers": {"folders": rules.folders(), "extensions": rules.extensions(), "editable_count": rules.editable(), "mandatory_count": rules.mandatory},
            "impact": impact.iter().map(|(rule, files, bytes)| json!({"rule": rule, "files": files, "bytes": bytes})).collect::<Vec<_>>(),
            "dormant_folders": rules.folders().iter().filter(is_idle).collect::<Vec<_>>(),
        }))
    };
    sent(asked(&app, work).await?)
}

pub async fn make_rule(app: Shared, request: Asked) -> Answer {
    let body = request.body()?.value;
    let text = |name: &str, other: &str| body.get(name).map_or(other.to_owned(), |v| v.as_str().map_or_else(|| v.to_string(), str::to_owned));
    let is_mac = apart(move || place(&app).volumes().is_mac).await?;
    sent(made(&text("kind", "folder"), &text("value", ""), is_mac))
}

pub async fn named(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let text = q.needed("q");
    q.checked()?;
    let work = move |app: &App, place: &Place| {
        let found = app.backblaze.files(app, place)?.named(&text, NAMED);
        let row = |(folder, sum): &(String, kopialens_backblaze::questions::Sum)| {
            json!({
                "folder": folder, "backed_files": sum.files, "backed_bytes": sum.bytes, "excluded_files": sum.left_out, "excluded_bytes": sum.left_out_bytes, "status": sum.state(),
                "total_files": sum.total(), "total_bytes": sum.bytes + sum.left_out_bytes,
            })
        };
        Ok(json!({"query": text, "rows": found.iter().map(row).collect::<Vec<_>>()}))
    };
    sent(asked(&app, work).await?)
}

pub async fn queue(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let (depth, is_together) = (q.count("depth", 1), q.text("collapse").is_none() || q.yes("collapse"));
    q.checked()?;
    sent(asked(&app, move |app, place| Ok(reports::queue(place, depth, &if is_together { together(app) } else { vec![] }))).await?)
}

pub async fn sessions(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let limit = q.count("limit", 400);
    q.checked()?;
    sent(asked(&app, move |app, place| Ok(reports::sessions(&app.backblaze.state(app, place), limit, app.now()))).await?)
}

pub async fn health(app: Shared, _: Asked) -> Answer {
    let work = |app: &App, place: &Place| {
        let (overview, volumes, at) = (overview_of(app, place)?, place.volumes(), app.now());
        let drives = overview["rows"].as_array().cloned().unwrap_or_default();
        let is_empty = |d: &&Value| d["auth_files"] == 0 || d["total"] == 0;
        let empty = |d: &Value| format!("Backblaze has no files of {}. If it should back that drive up, look whether the drive is connected and selected in Backblaze's settings.", d["label"].as_str().unwrap_or_default());
        let mut issues: Vec<String> = drives.iter().filter(is_empty).map(empty).collect();
        issues.extend(reports::issues(&volumes));
        let (state, backed) = (app.backblaze.state(app, place), drives.iter().filter_map(|d| d["backed_files"].as_u64()).sum());
        Ok(json!({
            "ok": issues.is_empty(), "issues": issues, "notices": reports::notices(place, &state, at), "left": reports::left(&state, backed, at), "drives": drives, "remaining": reports::remaining(place),
            "version": reports::version(place, &volumes),
        }))
    };
    sent(asked(&app, work).await?)
}

/// The folders files left the backup from on a day.
pub async fn left(app: Shared, request: Asked) -> Answer {
    let mut q = request.query();
    let day = q.needed("day");
    q.checked()?;
    sent(asked(&app, move |_, place| Ok(reports::left_from(place, &day, 500))).await?)
}

// ---- setting it up

fn set_up(app: &App) -> Value {
    let place = place(app);
    let state = if app.is_demo { Access::Missing } else { place.access() };
    let (is_found, volumes) = (state == Access::Open, place.volumes());
    let when = |is: bool, text: String| if is { text } else { String::new() };
    let path = place.0.display().to_string();
    json!({
        "found": is_found, "path": when(is_found, path.clone()), "blocked": state == Access::Blocked, "blocked_path": when(state == Access::Blocked, path), "host_mac": cfg!(target_os = "macos"),
        "added": app.repos.list().get(ID).is_some(), "drives": if is_found { volumes.all.len() } else { 0 }, "default": usual().map(|p| p.display().to_string()).unwrap_or_default(),
        "computer": when(is_found, place.computer()), "this_computer": !is_found || is_of_this_computer(app, &place), "platform": when(is_found, volumes.platform().into()),
    })
}

/// While another server keeps the repositories and the settings of Backblaze, it is asked.
fn ours(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

pub async fn found(app: Shared, _: Asked) -> Answer {
    ours(&app)?;
    sent(apart(move || set_up(&app)).await?)
}

/// After the folder was changed: what is in memory belongs to the old one, and the new one's files are read at once.
pub fn follow(app: &Shared, before: &Place) {
    if place(app) == *before {
        return;
    }
    app.backblaze.forget();
    if app.repos.list().get(ID).is_some() && place(app).exists() && !start(app, false) {
        app.backblaze.is_queued.store(true, Ordering::Release);
    }
}

pub async fn choose_folder(app: Shared, request: Asked) -> Answer {
    ours(&app)?;
    let mut b = request.body()?;
    let path = b.needed("path").trim().trim_matches('"').to_owned();
    b.checked()?;
    if path.is_empty() {
        return Err(Refusal::bad("Enter the Backblaze data folder."));
    }
    let work = move || {
        let (given, inside) = (Path::new(&path).to_path_buf(), Path::new(&path).join("bzdata"));
        let access = |p: &Path| Place(p.to_path_buf()).access();
        let chosen = match (access(&given), access(&inside)) {
            (Access::Open, _) => given,
            (_, Access::Open) => inside,
            (Access::Blocked, _) | (_, Access::Blocked) => {
                let how = if cfg!(target_os = "macos") { format!(" On a Mac, also {BLOCKED_ON_A_MAC}.") } else { String::new() };
                return Err(Refusal::bad(format!("KopiaLens can't open that folder. Check that this account can read it.{how}")));
            }
            _ => return Err(Refusal::bad("That folder isn't Backblaze's data folder. Choose the bzdata folder, the one that holds bzfilelists.")),
        };
        let before = place(&app);
        let new = json!({"backblaze": {"bzdata_path": chosen.display().to_string()}});
        app.own.settings.save(new.as_object().cloned().unwrap_or_default())?;
        follow(&app, &before);
        Ok(set_up(&app))
    };
    sent(apart(work).await??)
}

pub async fn add(app: Shared, request: Asked) -> Answer {
    ours(&app)?;
    let b = request.body()?;
    let is_wanted = b.value.get("index").is_none_or(|v| v != false);
    let work = move || {
        let state = set_up(&app);
        if state["found"] != true && state["added"] != true {
            return Err(Refusal::bad("Backblaze wasn't found on this computer."));
        }
        let record = app.repos.change(|all| {
            let list = all["repos"].as_array_mut().ok_or("the repository list can't be read")?;
            if let Some(known) = list.iter().find(|r| r["id"] == ID) {
                return Ok(known.clone());
            }
            let new = json!({"id": ID, "kind": "backblaze", "name": "Backblaze Personal Backup", "short_name": "BZ", "counts_as_backup": true, "source": "detected", "created": app.now()});
            list.push(new.clone());
            Ok(new)
        });
        record.map_err(|e| Refusal::bad(format!("Couldn't save the repository list: {e}")))?;
        let is_started = is_wanted && start(&app, false);
        let repo = app.repos.list().get(ID).map(|r| crate::overview::repository(&app, r)).unwrap_or_default();
        Ok(json!({"ok": true, "repo": repo, "drives": state["drives"], "started": is_started}))
    };
    sent(apart(work).await??)
}
