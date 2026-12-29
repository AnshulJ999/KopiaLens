//! KopiaLens in a small role: on a computer that belongs to another KopiaLens, it makes the lists of the drives and sends them
//! there. It has no page, opens no port, and never changes a file.
//!
//! It is this very program, started with `--helper`, with a data folder of its own in `<data>/helper`. The lists are made
//! exactly as on the server; only what somebody chose comes from there ([`crate::computers`] is the other side).

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kopialens_cli::HelperAsked;
use kopialens_disk::sent::{self, Returning, Stamp};
use kopialens_index::table::Key;
use kopialens_state::{now, random};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::computers::{JOIN, PATIENCE, TALK};
use crate::drives::{self, Choice, What, Wish, Work};
use crate::helper_key::{self, Keys, Word};
use crate::link::{Link, Problem, Trust, cleaned};
use crate::own::Own;
use crate::repos::Repos;
use crate::run::{self, Running};
use crate::{App, Shared, home, logging};

const PLACE: &str = "server.json";
const STATE: &str = "state.json";
const LOCK: &str = "helper.lock";
/// Between two questions while something is being read here.
const BUSY: Duration = Duration::from_secs(3);
/// The same while the key is missing.
const LOCKED: Duration = Duration::from_secs(10);
/// How often the helper looks whether its key came or went.
const KEYS_EVERY: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_secs(60);
const FIRST_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);
/// How often new fingerprints are sent while more are being made.
const PRINTS_EVERY: Duration = Duration::from_secs(600);
/// A file goes in pieces of this size.
const PIECE: usize = 16 << 20;
const FOR_A_FILE: Duration = Duration::from_secs(600);
const FOR_AN_ANSWER: Duration = Duration::from_secs(120);

/// The helper's own data folder.
pub fn folder(data: &Path) -> PathBuf {
    data.join("helper")
}

/// The KopiaLens this computer belongs to.
#[derive(Clone, Serialize, Deserialize)]
struct Place {
    address: String,
    token: String,
    trust: Trust,
    name: String,
    joined: f64,
}

impl Place {
    fn read(folder: &Path) -> Option<Place> {
        serde_json::from_slice(&fs::read(folder.join(PLACE)).ok()?).ok()
    }

    fn link(&self) -> Link {
        Link { address: self.address.clone(), token: Some(self.token.clone()), trust: self.trust.clone() }
    }
}

/// Writes something nobody else on this computer is to read.
pub fn save(file: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        }
    }
    kopialens_state::files::save(file, &serde_json::to_vec_pretty(value)?)
}

/// This computer's name as kopia writes it into snapshots.
fn host() -> String {
    let whole = gethostname::gethostname().to_string_lossy().to_lowercase();
    whole.split('.').next().unwrap_or(&whole).to_owned()
}

// ---- joining and leaving

/// Joins another KopiaLens with the code it shows.
pub fn join(folder: &Path, address: &str, code: &str) -> Result<Value, String> {
    let address = cleaned(address).ok_or("Enter the address as you open it in a browser, for example http://10.0.0.5:7123.")?;
    let (trust, answer) = Link::first(&address, JOIN, &json!({"code": code, "host": host(), "talk": TALK})).map_err(|e| match e {
        Problem::Refused(404 | 405, _) => "The KopiaLens at this address is too old for this. Update it first.".to_owned(),
        other => other.to_string(),
    })?;
    let (Some(token), Some(name)) = (answer["token"].as_str(), answer["name"].as_str()) else { return Err(Problem::Strange.to_string()) };
    let place = Place { address: address.clone(), token: token.to_owned(), trust, name: name.to_owned(), joined: now() };
    save(&folder.join(PLACE), &place).map_err(|e| format!("The connection couldn't be saved: {e}"))?;
    let _ = fs::remove_file(folder.join(STATE));
    Ok(json!({"address": address, "name": name, "certificate": matches!(place.trust, Trust::Certificate(_))}))
}

/// Ends it, tells the other side, and removes what the helper kept here. The lists stay on the other side.
fn end(folder: &Path) -> Result<(), String> {
    if let Some(place) = Place::read(folder) {
        // The other side may be gone for good
        if let Err(e) = place.link().ask("/api/helper/leave", &json!({}), Duration::from_secs(10)) {
            tracing::info!("{} wasn't told that this computer left: {e}", place.address);
        }
    }
    // Without this file a helper that still runs ends by itself
    match fs::remove_file(folder.join(PLACE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    let begun = Instant::now();
    while is_running(folder) && begun.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(200));
    }
    if !is_running(folder) {
        helper_key::forget(folder);
        let _ = fs::remove_dir_all(folder);
    }
    Ok(())
}

fn is_running(folder: &Path) -> bool {
    fs::File::open(folder.join(LOCK)).is_ok_and(|f| f.try_lock().is_err())
}

fn told(folder: &Path) -> Value {
    let Some(place) = Place::read(folder) else { return json!({"joined": false}) };
    let state: Value = fs::read(folder.join(STATE)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    json!({"joined": true, "address": place.address, "name": place.name, "since": place.joined, "running": is_running(folder), "at": state["at"], "error": state["error"], "locked": state["locked"] == true})
}

// ---- in the server of a computer that is itself a helper

/// The helper that this server started, and what it was told of the key last.
#[derive(Default)]
pub struct Child(Mutex<Option<(Running, std::process::ChildStdin, Option<Word>)>>);

impl Child {
    fn stop(&self) {
        if let Some((child, ..)) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            child.kill();
        }
    }
}

pub fn shown(app: &App) -> Value {
    told(&folder(&app.own.data))
}

pub fn leave(app: &App) -> Result<(), String> {
    app.helper.stop();
    end(&folder(&app.own.data))
}

/// Tells the helper which key its lists are locked with, whenever that changes.
pub fn tell(app: &App) {
    let word = Word::of(&app.own.vault);
    if let Some((_, input, last)) = app.helper.0.lock().unwrap_or_else(PoisonError::into_inner).as_mut()
        && last.as_ref() != Some(&word)
    {
        match writeln!(input, "{}", word.line()) {
            Ok(()) => *last = Some(word),
            Err(e) => tracing::debug!("the helper doesn't listen: {e}"),
        }
    }
}

/// Starts the helper where this computer is one and it doesn't run. It ends with this server.
pub fn look_after(app: &App) {
    let own = folder(&app.own.data);
    if app.is_helper || app.is_demo || app.stand_in.is_some() || !own.join(PLACE).is_file() {
        return;
    }
    if is_running(&own) {
        return tell(app);
    }
    let Ok(program) = std::env::current_exe() else { return };
    let mut command = run::command_behind(&program.display().to_string(), &["--helper".to_owned(), "--with-server".to_owned()]);
    command.env("KOPIALENS_DATA_DIR", &app.own.data).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            let input = child.stdin.take();
            *app.helper.0.lock().unwrap_or_else(PoisonError::into_inner) = input.map(|i| (Running::of(child), i, None));
            tell(app);
        }
        Err(e) => tracing::warn!("the helper couldn't be started: {e}"),
    }
}

// ---- the helper itself

pub fn main(is_with_server: bool) -> ExitCode {
    logging::begin();
    let own = match home::data() {
        Ok(data) => folder(&data),
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let Some(place) = Place::read(&own) else {
        tracing::error!("this computer doesn't belong to another KopiaLens. Join one with: klens helper join <address> <code>");
        return ExitCode::from(2);
    };
    // One at a time, whoever starts it
    let lock = fs::File::create(own.join(LOCK));
    if lock.as_ref().is_ok_and(|f| f.try_lock().is_err()) {
        tracing::info!("the helper is running already");
        return ExitCode::SUCCESS;
    }
    let keys = Keys::new(&own, is_with_server);
    let runtime = match tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let _inside = runtime.enter();
    let state = Own::of_helper(&own);
    state.vault.wait_for_key();
    logging::write_files(&state);
    let repos = Arc::new(Repos::new(&state.config, state.backups.clone()));
    let app = crate::made(state, repos, None, None, true);
    tracing::info!("helping {}: this computer is called {} there", place.address, place.name);
    {
        let (app, data) = (app.clone(), own.parent().unwrap_or(&own).to_owned());
        keys.settle(&app);
        std::thread::spawn(move || {
            // The other side is asked first: it may have lists that this computer has lost
            let mut last = Instant::now();
            loop {
                std::thread::sleep(KEYS_EVERY);
                let is_open = keys.settle(&app);
                if !is_open && keys.is_waiting_for_ours() && is_server_up(&data) {
                    // The key is only ever unlocked there, and that one hands it to a helper of its own
                    tracing::info!("KopiaLens runs on this computer and goes on with the lists itself");
                    std::process::exit(0);
                }
                if last.elapsed() < TICK {
                    continue;
                }
                last = Instant::now();
                if is_open && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drives::tick(&app))).is_err() {
                    tracing::error!("looking for lists that are due failed");
                }
            }
        });
    }
    let mut talk = Talk { app, folder: own, choice: String::new(), done: vec![], checks: HashMap::new(), prints: HashMap::new(), there: HashMap::new() };
    talk.run();
    drop(lock);
    ExitCode::SUCCESS
}

struct Talk {
    app: Shared,
    folder: PathBuf,
    /// Tells which choice was taken over last.
    choice: String,
    /// Orders that were carried out.
    done: Vec<u64>,
    checks: HashMap<u64, Arc<Work>>,
    /// When a drive's record was sent last.
    prints: HashMap<String, Instant>,
    /// The state the other side has of each drive's record, as far as this computer knows.
    there: HashMap<String, Stamp>,
}

impl Talk {
    /// Goes on until this computer leaves.
    fn run(&mut self) {
        let mut pause = FIRST_PAUSE;
        while let Some(place) = Place::read(&self.folder) {
            match self.once(&place.link()) {
                Ok(()) => {
                    pause = FIRST_PAUSE;
                    self.note(None);
                }
                Err(e) => {
                    self.note(Some(&e));
                    // The first one is worth a line, the same one again isn't
                    if pause == FIRST_PAUSE {
                        tracing::warn!("{}: {e}", place.address);
                    }
                    let is_out = matches!(e, Problem::Refused(401, _) | Problem::OtherCertificate);
                    self.rest(if is_out { LONGEST_PAUSE } else { pause });
                    pause = (pause * 2).min(LONGEST_PAUSE);
                }
            }
        }
        tracing::info!("this computer isn't a helper any more");
    }

    /// Waits, but not longer than this computer belongs to a KopiaLens.
    fn rest(&self, time: Duration) {
        let until = Instant::now() + time;
        while Instant::now() < until && self.folder.join(PLACE).is_file() {
            std::thread::sleep(Duration::from_secs(1).min(time));
        }
    }

    fn note(&self, problem: Option<&Problem>) {
        let before: Value = fs::read(self.folder.join(STATE)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let at = if problem.is_none() { json!(now()) } else { before["at"].clone() };
        // Not written every few seconds only for the time
        let is_locked = !self.app.own.vault.is_open();
        let is_same = before["error"].as_str().map(str::to_owned) == problem.map(ToString::to_string) && before["locked"] == is_locked;
        if !(is_same && now() - before["at"].as_f64().unwrap_or(0.0) < 300.0) && self.folder.join(PLACE).is_file() {
            let _ = save(&self.folder.join(STATE), &json!({"at": at, "error": problem.map(ToString::to_string), "locked": is_locked}));
        }
    }

    /// One question, and what follows from the answer.
    fn once(&mut self, link: &Link) -> Result<(), Problem> {
        let app = self.app.clone();
        let is_open = app.own.vault.is_open();
        let is_busy = !drives::at_work(&app).is_empty() || !self.checks.is_empty();
        let losses = app.drives.losses();
        let checks: Vec<Value> = self.checks.iter().map(|(id, w)| w.told(*id)).collect();
        let over: Vec<u64> = self.checks.iter().filter(|(_, w)| w.is_over()).map(|(id, _)| *id).collect();
        let said = json!({
            "talk": TALK, "version": crate::version::VERSION, "system": crate::shell::platform(), "state": drives::state(&app), "choice": self.choice, "done": self.done, "checks": checks,
            // What was finished since goes out at once
            "wait": if !is_open || is_busy || self.has_news() { 0 } else { PATIENCE.as_secs() },
        });
        let answer = link.ask("/api/helper/hello", &said, PATIENCE + Duration::from_secs(30))?;
        self.done.clear();
        // What was told of a check that is over needn't be told again
        self.checks.retain(|id, _| !over.contains(id));
        if answer["talk"].as_u64() != Some(TALK) {
            return Err(Problem::Refused(0, "The two KopiaLens versions don't fit together. Update both.".into()));
        }
        // What is asked for waits until the lists can be read
        if !is_open {
            self.rest(LOCKED);
            return Ok(());
        }
        let choice: Choice = serde_json::from_value(answer["choice"].clone()).map_err(|_| Problem::Strange)?;
        let theirs: HashMap<String, Stamp> =
            answer["records"].as_array().into_iter().flatten().filter_map(|r| Some((r["drive"].as_str()?.to_owned(), serde_json::from_value(r.clone()).ok()?))).collect();
        // Before anything is read here: a drive whose earlier lists the other side has goes on with them
        for drive in choice.drives.iter().filter(|d| d.on) {
            if let Some(kept) = theirs.get(&drive.id)
                && self.is_behind(&drive.id, kept)
            {
                self.take_back(link, &drive.id)?;
            }
        }
        app.drives.have_asked(losses);
        if answer["choice_id"] != self.choice.as_str() {
            if let Err(e) = drives::adopt(&app, choice.clone()) {
                tracing::warn!("what was chosen for this computer's drives can't be followed: {}", e.sentence());
            }
            self.choice = answer["choice_id"].as_str().unwrap_or_default().to_owned();
        }
        for order in answer["orders"].as_array().into_iter().flatten() {
            let id = order["id"].as_u64().unwrap_or(0);
            self.follow(id, &order["what"]);
            self.done.push(id);
        }
        for drive in choice.drives.iter().filter(|d| d.on) {
            self.send(link, &drive.id, theirs.get(&drive.id))?;
        }
        if is_busy {
            self.rest(BUSY);
        }
        Ok(())
    }

    fn key(&self) -> Option<Key> {
        self.app.own.vault.key().map(Key)
    }

    fn has_news(&self) -> bool {
        let choice = drives::choice(&self.app);
        let is_new = |id: &str| sent::stamp_here(&drives::folder(&self.app, id)).ok().flatten().is_some_and(|ours| self.there.get(id) != Some(&ours));
        choice.ours().any(|d| is_new(&d.id))
    }

    /// Whether the other side knows more of a drive's past than this computer does.
    fn is_behind(&self, drive: &str, theirs: &Stamp) -> bool {
        if drives::is_at_work(&self.app, drive, What::List) {
            return false;
        }
        match sent::stamp_here(&drives::folder(&self.app, drive)) {
            Ok(None) => true,
            Ok(Some(ours)) => ours.origin == theirs.origin && ours.generation < theirs.generation,
            Err(_) => false,
        }
    }

    fn take_back(&self, link: &Link, drive: &str) -> Result<(), Problem> {
        let failed = |e: kopialens_index::Error| Problem::Unreachable(e.to_string());
        let name = crate::link::quoted(drive);
        let record = match link.ask(&format!("/api/helper/record?drive={name}"), &json!({}), FOR_AN_ANSWER) {
            // It can't be read there any more, so a new one begins
            Err(Problem::Refused(500, why)) => {
                tracing::warn!("the earlier lists of drive {drive} can't be had back: {why}");
                return Ok(());
            }
            other => other?,
        };
        let once = Key(crate::link::bytes_of(record["key"].as_str().unwrap_or_default()).ok_or(Problem::Strange)?);
        let returning = Returning::begin(&drives::folder(&self.app, drive), self.key()).map_err(failed)?;
        for file in record["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let content = link.fetch(&format!("/api/helper/record/file?drive={name}&name={}", crate::link::quoted(file)), FOR_A_FILE)?;
            returning.take(file, content, &once).map_err(failed)?;
        }
        returning.finish(record["manifest"].as_str().unwrap_or_default().as_bytes()).map_err(failed)?;
        crate::drive_lists::forget(&self.app, drive);
        tracing::info!("took back the earlier lists of drive {drive}");
        Ok(())
    }

    /// Sends what the other side lacks of a drive's record.
    fn send(&mut self, link: &Link, drive: &str, theirs: Option<&Stamp>) -> Result<(), Problem> {
        let app = &self.app;
        let is_on = |what: What| drives::is_at_work(app, drive, what);
        if is_on(What::List) || is_on(What::Take) || is_on(What::Read) && self.prints.get(drive).is_some_and(|t| t.elapsed() < PRINTS_EVERY) {
            return Ok(());
        }
        let folder = drives::folder(app, drive);
        let ours = match sent::stamp_here(&folder) {
            Ok(Some(ours)) if Some(&ours) != theirs => ours,
            Ok(Some(ours)) => {
                self.there.insert(drive.to_owned(), ours);
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.prints.insert(drive.to_owned(), Instant::now());
        let failed = |e: kopialens_index::Error| Problem::Unreachable(e.to_string());
        // Nothing of it goes while it is being sent
        let _turn = app.drives.lists.hold();
        let (manifest, files) = sent::offer(&folder).map_err(failed)?;
        // The other side has a key of its own and never hears this one's
        let (once, key) = (Key(random::bytes::<32>()), self.key());
        let text: String = once.0.iter().map(|b| format!("{b:02x}")).collect();
        let answer = link.ask("/api/helper/offer", &json!({"drive": drive, "manifest": String::from_utf8_lossy(&manifest), "files": files, "key": text}), FOR_AN_ANSWER)?;
        let missing: Vec<&str> = answer["missing"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let (name, mut bytes) = (crate::link::quoted(drive), 0);
        for file in &missing {
            if !files.iter().any(|f| f.name == *file) {
                return Err(Problem::Strange);
            }
            let content = sent::for_the_way(&folder, file, key.as_ref(), &once).map_err(failed)?;
            let size = content.len();
            bytes += size;
            for (i, piece) in content.chunks(PIECE).enumerate() {
                let at = i * PIECE;
                link.send(&format!("/api/helper/file?drive={name}&name={}&at={at}&size={size}", crate::link::quoted(file)), piece.to_vec(), FOR_A_FILE)?;
            }
        }
        tracing::info!("sent the list of drive {drive}, state {}: {} of {} files, {} KB", ours.generation, missing.len(), files.len(), bytes / 1000);
        self.there.insert(drive.to_owned(), ours);
        Ok(())
    }

    fn follow(&mut self, id: u64, what: &Value) {
        let app = &self.app;
        let drive = what["drive"].as_str().unwrap_or_default();
        let done = match what["do"].as_str() {
            Some("list") => drives::make_list(app, drive, if what["whole"] == true { Wish::Whole } else { Wish::Snapshot }).map(drop),
            Some("refresh") => drives::make_list(app, drive, Wish::Refresh).map(drop),
            Some("trust") => drives::trust_in(app, drive, what["snapshot"].as_u64().unwrap_or(0) as u32),
            Some("stop") => {
                drives::stop_one(app, what["id"].as_u64().unwrap_or(0));
                Ok(())
            }
            Some("stop_check") => {
                if let Some(work) = self.checks.get(&what["id"].as_u64().unwrap_or(0)) {
                    work.stop();
                }
                Ok(())
            }
            Some("check") => {
                let snapshot = what["snapshot"].as_u64().map(|n| n as u32);
                let begun = drives::check_folder(app, drive, snapshot, what["from"].as_str().unwrap_or_default(), what["restored"].as_str().unwrap_or_default());
                let work = begun.unwrap_or_else(|e| Work::failed(drive, &e.sentence()));
                self.checks.insert(id, work);
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = done {
            tracing::warn!("drive {drive}: {}", e.sentence());
        }
    }
}

// ---- on the command line

/// `klens helper ...`
pub fn command(asked: HelperAsked) -> Result<Value, String> {
    let data = home::data()?;
    let own = folder(&data);
    match asked {
        HelperAsked::Join { address, code } => {
            let mut out = join(&own, &address, &code)?;
            out["next"] = json!(begin(&data));
            Ok(out)
        }
        HelperAsked::Status => Ok(told(&own)),
        HelperAsked::Run => {
            if Place::read(&own).is_none() {
                return Err("This computer doesn't belong to another KopiaLens. Join one with: klens helper join <address> <code>".into());
            }
            // It has said by itself what went wrong
            let _ = main(false);
            Ok(told(&own))
        }
        HelperAsked::Leave => {
            #[cfg(target_os = "linux")]
            unit::remove();
            end(&own)?;
            Ok(json!({"joined": false}))
        }
    }
}

/// Whether the KopiaLens with this data folder runs.
fn is_server_up(data: &Path) -> bool {
    let server: Value = fs::read(data.join("server.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    server["port"].as_u64().is_some_and(|p| crate::door::is_taken(p as u16))
}

/// Has the helper run from now on, and says how.
fn begin(data: &Path) -> String {
    if is_server_up(data) {
        return "KopiaLens on this computer sends the lists while it runs. Turn on Start at logon in its tray menu.".into();
    }
    #[cfg(target_os = "linux")]
    if unit::add(data) {
        return "The helper runs now, and starts whenever you sign in (systemd user service kopialens-helper).".into();
    }
    if cfg!(target_os = "linux") {
        "Keep `klens helper run` running to send the lists.".into()
    } else {
        "Start KopiaLens on this computer: it sends the lists while it runs.".into()
    }
}

#[cfg(target_os = "linux")]
mod unit {
    use std::path::{Path, PathBuf};

    use crate::run;

    const NAME: &str = "kopialens-helper.service";

    fn file() -> Option<PathBuf> {
        let config = kopialens_state::variable("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".config")));
        config.map(|c| c.join("systemd").join("user").join(NAME))
    }

    fn systemctl(args: &[&str]) -> bool {
        let args: Vec<String> = std::iter::once("--user").chain(args.iter().copied()).map(str::to_owned).collect();
        run::finish(run::command("systemctl", &args), Some(std::time::Duration::from_secs(20))).is_ok_and(|s| s.code == Some(0))
    }

    /// A service of this account, without admin rights. Whether it runs now.
    pub fn add(data: &Path) -> bool {
        let (Some(file), Ok(program)) = (file(), std::env::current_exe()) else { return false };
        if !systemctl(&["show-environment"]) {
            return false;
        }
        let quoted = |t: String| t.replace('%', "%%").replace('"', "\\\"");
        let text = format!(
            "[Unit]\nDescription=KopiaLens Helper\n\n[Service]\nExecStart=\"{}\" --helper\nEnvironment=\"KOPIALENS_DATA_DIR={}\"\nNice=5\nRestart=on-failure\nRestartSec=60\n\n[Install]\nWantedBy=default.target\n",
            quoted(program.display().to_string()),
            quoted(data.display().to_string())
        );
        let is_written = file.parent().is_some_and(|f| std::fs::create_dir_all(f).is_ok()) && std::fs::write(&file, text).is_ok();
        is_written && systemctl(&["daemon-reload"]) && systemctl(&["enable", NAME]) && systemctl(&["restart", NAME])
    }

    pub fn remove() {
        if let Some(file) = file().filter(|f| f.is_file()) {
            systemctl(&["disable", "--now", NAME]);
            let _ = std::fs::remove_file(file);
            systemctl(&["daemon-reload"]);
        }
    }
}
