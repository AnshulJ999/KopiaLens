//! Other computers whose drives this KopiaLens shows. On each of them runs the helper ([`crate::helper`]), which makes the
//! lists there and sends them here. It asks what to do, since nobody can knock at a computer behind a firewall: its question
//! waits here until there is something to say.
//!
//! A computer joins with a code that somebody reads off this KopiaLens. From then on it has a token of its own, which opens
//! nothing but the routes in this file that begin with `/api/helper/`.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use axum::response::IntoResponse;
use kopialens_disk::sent::{self, Incoming, Part, Stamp};
use kopialens_index::table::Key;
use kopialens_state::accounts::{digest, equal};
use kopialens_state::audit::Entry;
use kopialens_state::document::Document;
use kopialens_state::{now, random};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::asked::Asked;
use crate::drives::{self, Choice};
use crate::help::apart;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, drive_lists, helper, home, host, sent};

pub const PREFIX: &str = "kh_";
/// How the two sides talk. A helper from another time is told to be updated.
pub const TALK: u64 = 1;
/// Seconds a code is good for, and how often somebody may be wrong about it.
const CODE_TIME: f64 = 900.0;
const TRIES: u32 = 10;
/// How long a question of the helper waits for something to say.
pub const PATIENCE: Duration = Duration::from_secs(50);
/// A computer that hasn't asked for this long is away.
const SILENT: Duration = Duration::from_secs(120);
const LARGEST_FILE: usize = 1 << 30;
const MOST_COMPUTERS: usize = 100;

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A computer as the pages name it. Its drives have its id at the beginning of theirs.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Computer {
    pub id: String,
    pub name: String,
    /// What kopia calls it in the backups.
    pub host: String,
}

struct Code {
    text: String,
    until: f64,
    wrong: u32,
}

/// What a computer said last, and what it is to do.
#[derive(Default)]
struct Live {
    heard: Option<(Instant, f64)>,
    said: Value,
    orders: Vec<(u64, Value)>,
    /// Locks what is given back to it.
    once: Option<[u8; 32]>,
}

pub struct Computers {
    /// The hash of each computer's token.
    known: Document,
    code: Mutex<Option<Code>>,
    live: Mutex<HashMap<String, Live>>,
    /// Rung when there is something to tell.
    pub bell: Notify,
    /// Records on their way, by drive, each with the part of a file that came already.
    incoming: Mutex<HashMap<String, (Incoming, Vec<u8>)>>,
}

impl Computers {
    pub fn new(folder: &Path) -> Computers {
        Computers {
            known: Document::new(folder.join("helpers.json"), None, |v| v["helpers"].is_array()),
            code: Mutex::default(),
            live: Mutex::default(),
            bell: Notify::new(),
            incoming: Mutex::default(),
        }
    }

    /// The computer that has this token.
    pub fn of(&self, secret: &str) -> Option<String> {
        let (hash, all) = (digest(secret), self.known.read());
        let found = all["helpers"].as_array()?.iter().find(|h| equal(h["hash"].as_str().unwrap_or_default(), &hash))?;
        found["id"].as_str().map(str::to_owned)
    }

    fn has(&self, id: &str) -> bool {
        self.known.read()["helpers"].as_array().is_some_and(|all| all.iter().any(|h| h["id"] == id))
    }

    fn keep(&self, id: &str, entry: Option<Value>) -> kopialens_state::Result<()> {
        self.known.change(|all| {
            if !all["helpers"].is_array() {
                *all = json!({"version": 1, "helpers": []});
            }
            if let Some(list) = all["helpers"].as_array_mut() {
                list.retain(|h| h["id"] != id);
                list.extend(entry);
            }
            Ok(())
        })
    }

    pub fn is_here(&self, id: &str) -> bool {
        held(&self.live).get(id).and_then(|l| l.heard).is_some_and(|h| h.0.elapsed() < SILENT)
    }

    fn heard(&self, id: &str) {
        held(&self.live).entry(id.to_owned()).or_default().heard = Some((Instant::now(), now()));
    }

    /// What a computer said of its drives last.
    fn said(&self, id: &str) -> Value {
        held(&self.live).get(id).map(|l| l.said.clone()).unwrap_or_default()
    }

    /// Has a computer do something as soon as it asks.
    fn order(&self, id: &str, number: u64, what: Value) {
        held(&self.live).entry(id.to_owned()).or_default().orders.push((number, what));
        self.bell.notify_waiters();
    }

    fn withdraw(&self, id: &str, number: u64) {
        held(&self.live).entry(id.to_owned()).or_default().orders.retain(|o| o.0 != number);
    }
}

/// The routes a helper uses. The first one is open to whoever has a code.
pub const JOIN: &str = "/api/helper/join";
pub fn is_route(path: &str) -> bool {
    [JOIN, "/api/helper/hello", "/api/helper/offer", "/api/helper/file", "/api/helper/record", "/api/helper/record/file", "/api/helper/leave"].contains(&path)
}

/// The name of a drive on its own computer.
fn own_id<'a>(computer: &str, drive: &'a str) -> &'a str {
    drive.strip_prefix(computer).and_then(|rest| rest.strip_prefix('-')).unwrap_or(drive)
}

fn id_here(computer: &str, drive: &str) -> String {
    format!("{computer}-{drive}")
}

/// Whether a drive's own name can be part of a folder's name.
fn is_volume(id: &str) -> bool {
    (1..=80).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// ---- for the pages

/// The computers with their drives, each drive in the shape of this computer's own.
pub fn shown(app: &App, choice: &Choice) -> Vec<Value> {
    let one = |c: &Computer| {
        let (said, is_here) = (app.computers.said(&c.id), app.computers.is_here(&c.id));
        let state = &said["state"];
        let mut drives: Vec<Value> = vec![];
        for theirs in state["drives"].as_array().into_iter().flatten() {
            let (Some(id), Some(path)) = (theirs["id"].as_str(), theirs["path"].as_str()) else { continue };
            let mut about = theirs.clone();
            (about["here"], about["is_far"]) = (json!(is_here && theirs["here"] == true), json!(true));
            drives.push(drives::shown(app, choice, &id_here(&c.id, id), path, &about));
        }
        let is_silent = |d: &&drives::Chosen| d.computer == c.id && !drives.iter().any(|s| s["id"] == d.id.as_str());
        let others: Vec<Value> = choice.drives.iter().filter(is_silent).map(|d| drives::shown(app, choice, &d.id, &d.path, &json!({"here": false}))).collect();
        drives.extend(others);
        let mut work: Vec<Value> = state["work"].as_array().filter(|_| is_here).cloned().unwrap_or_default();
        for w in &mut work {
            w["drive"] = json!(id_here(&c.id, w["drive"].as_str().unwrap_or_default()));
        }
        let live = held(&app.computers.live);
        let heard = live.get(&c.id).and_then(|l| l.heard).map(|h| h.1);
        // What it hasn't heard of yet
        let waiting = live.get(&c.id).into_iter().flat_map(|l| &l.orders).filter(|o| o.1["do"] == "list");
        work.extend(waiting.map(|(id, o)| json!({"id": id, "drive": id_here(&c.id, o["drive"].as_str().unwrap_or_default()), "what": "list", "state": "waiting", "seconds": 0})));
        json!({
            "id": c.id, "name": c.name, "host": c.host, "here": is_here, "joined": app.computers.has(&c.id), "heard": heard, "system": said["system"], "version": said["version"],
            "is_old": said.is_object() && said["talk"].as_u64() != Some(TALK), "locked": is_here && state["locked"] == true, "drives": drives, "work": work,
        })
    };
    choice.computers.iter().map(one).collect()
}

/// Where a drive of another computer lies there, as it said last.
pub fn path_of(app: &App, computer: &str, drive: &str) -> Option<String> {
    let said = app.computers.said(computer);
    let found = said["state"]["drives"].as_array()?.iter().find(|d| d["id"] == own_id(computer, drive))?;
    found["path"].as_str().map(str::to_owned)
}

pub fn used(app: &App, computer: &str, drive: &str) -> Value {
    let said = app.computers.said(computer);
    said["state"]["drives"].as_array().into_iter().flatten().find(|d| d["id"] == own_id(computer, drive)).map(|d| d["used"].clone()).unwrap_or_default()
}

/// Has a drive's own computer do something with it. The same thing isn't asked for twice.
pub fn order(app: &App, computer: &str, drive: &str, mut what: Value) {
    what["drive"] = json!(own_id(computer, drive));
    let is_asked = held(&app.computers.live).get(computer).is_some_and(|l| l.orders.iter().any(|o| o.1 == what));
    if !is_asked {
        app.computers.order(computer, app.drives.new_id(), what);
    }
}

/// Has a restored folder compared where it lies.
pub fn check(app: &App, computer: &str, drive: &str, mut what: Value) -> Result<Value, Refusal> {
    let work = app.drives.elsewhere(drive);
    (what["do"], what["drive"]) = (json!("check"), json!(own_id(computer, drive)));
    app.computers.order(computer, work.id(), what);
    Ok(json!({"id": work.id()}))
}

pub fn stop(app: &App, computer: &str, number: u64, is_check: bool) {
    app.computers.withdraw(computer, number);
    app.computers.order(computer, app.drives.new_id(), json!({"do": if is_check { "stop_check" } else { "stop" }, "id": number}));
}

/// Every computer, the code that is open, and whether this one is itself a helper of another KopiaLens.
pub async fn list(app: Shared, _: Asked) -> Answer {
    let work = move || {
        let choice = drives::choice(&app);
        let is_open = held(&app.computers.code).as_ref().filter(|c| c.until > now()).map(|c| json!({"until": c.until}));
        json!({"computers": shown(&app, &choice), "code": is_open, "this": helper::shown(&app)})
    };
    sent(apart(work).await?)
}

/// Makes a code that one computer can join with.
pub async fn new_code(app: Shared, asked: Asked) -> Answer {
    if app.is_demo || app.stand_in.is_some() {
        return Err(Refusal::bad("Sample data has no other computers."));
    }
    let text = random::letters(b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789", 8);
    let until = now() + CODE_TIME;
    *held(&app.computers.code) = Some(Code { text: text.clone(), until, wrong: 0 });
    app.own.audit.write(&asked.caller().actor, Entry { event: "executed", action: "computer-code", ..Entry::default() });
    let started = &app.own.started;
    let is_reachable = started.access != kopialens_state::reach::Access::Window && !kopialens_state::reach::is_here(&started.bind) && started.bind != "localhost";
    let address = if is_reachable { own_address(&app) } else { None };
    sent(json!({"code": format!("{}-{}", &text[..4], &text[4..]), "until": until, "reachable": is_reachable, "https": started.certificate.is_some(), "address": address}))
}

/// Where the other computers of this network find this KopiaLens. A container only knows an address that nobody outside can use.
fn own_address(app: &App) -> Option<String> {
    let started = &app.own.started;
    let bound = started.bind.parse::<IpAddr>().ok().filter(|ip| !ip.is_unspecified());
    // Nothing is sent: the system only picks the network card it would use
    let ip = bound.or_else(|| {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        Some(socket.local_addr().ok()?.ip())
    })?;
    if host::in_container() || ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    let scheme = if started.certificate.is_some() { "https" } else { "http" };
    Some(format!("{scheme}://{}", SocketAddr::new(ip, home::port(&app.own))))
}

/// Gives a computer another name, or says what the backups call it.
pub async fn edit(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (id, name, host) = (b.needed("id"), b.text("name"), b.text("host"));
    b.checked()?;
    let clean = |t: Option<String>| t.map(|t| t.trim().chars().filter(|c| !c.is_control()).take(80).collect::<String>()).filter(|t| !t.is_empty());
    let (name, host) = (clean(name), clean(host));
    let work = move || {
        let mut is_known = false;
        drives::choose(&app, |c| {
            if let Some(computer) = c.computers.iter_mut().find(|c| c.id == id) {
                is_known = true;
                computer.name = name.unwrap_or(std::mem::take(&mut computer.name));
                computer.host = host.map_or(std::mem::take(&mut computer.host), |h| h.to_lowercase());
            }
        })?;
        app.drives.lists.close_all();
        if is_known { Ok(json!({"computers": shown(&app, &drives::choice(&app))})) } else { Err(unknown()) }
    };
    sent(apart(work).await??)
}

fn unknown() -> Refusal {
    Refusal::missing("KopiaLens doesn't know this computer.")
}

/// Shuts a computer out. Its lists stay unless they are to go as well.
pub async fn remove(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (id, with_lists) = (b.needed("id"), b.yes("lists"));
    b.checked()?;
    let actor = asked.caller().actor;
    let work = move || {
        let choice = drives::choice(&app);
        let computer = choice.computers.iter().find(|c| c.id == id).ok_or_else(unknown)?;
        app.computers.keep(&id, None)?;
        held(&app.computers.live).remove(&id);
        app.computers.bell.notify_waiters();
        let theirs: Vec<&String> = choice.drives.iter().filter(|d| d.computer == id).map(|d| &d.id).collect();
        let is_empty = theirs.iter().all(|d| drives::manifest(&app, d).is_none());
        if with_lists || is_empty {
            let _turn = app.drives.lists.hold();
            for drive in &theirs {
                held(&app.computers.incoming).remove(*drive);
                match std::fs::remove_dir_all(drives::folder(&app, drive)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(Refusal::failed(e.to_string())),
                    _ => {}
                }
            }
            drop(_turn);
            theirs.iter().for_each(|d| drive_lists::forget(&app, d));
            drives::choose(&app, |c| {
                c.drives.retain(|d| d.computer != id);
                c.computers.retain(|c| c.id != id);
            })?;
        }
        app.own.audit.write(&actor, Entry { event: "executed", action: "computer-remove", summary: json!({"name": computer.name, "lists": with_lists}), ..Entry::default() });
        Ok::<_, Refusal>(json!({"computers": shown(&app, &drives::choice(&app))}))
    };
    sent(apart(work).await??)
}

/// Makes this computer a helper of another KopiaLens.
pub async fn join_other(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (address, code) = (b.needed("address"), b.needed("code"));
    b.checked()?;
    let actor = asked.caller().actor;
    let work = move || {
        if app.is_demo {
            return Err(Refusal::bad("Sample data isn't on this computer's disk."));
        }
        let joined = helper::join(&helper::folder(&app.own.data), &address, &code).map_err(Refusal::bad)?;
        app.own.audit.write(&actor, Entry { event: "executed", action: "helper-join", summary: json!({"address": joined["address"]}), ..Entry::default() });
        helper::look_after(&app);
        Ok(helper::shown(&app))
    };
    sent(apart(work).await??)
}

pub async fn leave_other(app: Shared, asked: Asked) -> Answer {
    let actor = asked.caller().actor;
    let work = move || {
        helper::leave(&app).map_err(Refusal::failed)?;
        app.own.audit.write(&actor, Entry { event: "executed", action: "helper-leave", ..Entry::default() });
        Ok::<_, Refusal>(helper::shown(&app))
    };
    sent(apart(work).await??)
}

// ---- for the helpers

fn refused(status: StatusCode, text: &str) -> Refusal {
    Refusal::Said(status, text.into())
}

/// The first request of a new computer: the code against a token.
pub async fn join(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (code, host, talk) = (b.needed("code"), b.needed("host"), b.value["talk"].as_u64());
    b.checked()?;
    let address = asked.caller().address;
    let work = move || {
        let accounts = &app.own.accounts;
        if accounts.wait(&address) > 0.0 {
            return Err(refused(StatusCode::TOO_MANY_REQUESTS, "Too many wrong codes. Wait a few minutes and try again."));
        }
        let given: String = code.to_uppercase().chars().filter(char::is_ascii_alphanumeric).collect();
        let is_right = {
            let mut open = held(&app.computers.code);
            let is_right = open.as_ref().is_some_and(|c| c.until > now() && equal(&c.text, &given));
            // It works once, and nobody may go on guessing
            let is_used_up = is_right
                || open.as_mut().is_some_and(|c| {
                    c.wrong += 1;
                    c.wrong >= TRIES
                });
            // An older helper may try again after an update
            if is_used_up && !(is_right && talk != Some(TALK)) {
                *open = None;
            }
            is_right
        };
        if !is_right {
            accounts.failed(&address);
            return Err(refused(StatusCode::FORBIDDEN, "This code isn't right, or its time is over. Get a new one in KopiaLens under Excluded, Add a computer."));
        }
        accounts.succeeded(&address);
        if talk != Some(TALK) {
            return Err(refused(StatusCode::CONFLICT, "The two KopiaLens versions don't fit together. Update both and try again."));
        }
        let host: String = host.trim().chars().filter(|c| !c.is_control()).take(80).collect();
        let kept = drives::choice(&app).computers.clone();
        if host.is_empty() || kept.len() >= MOST_COMPUTERS {
            return Err(Refusal::bad("This computer can't be added."));
        }
        // By its name, so that a computer that was set up anew goes on with its lists. One that is here right now is another
        let name_of = |n: usize| if n == 1 { host.clone() } else { format!("{host} ({n})") };
        let id_of = |n: usize| digest(&format!("computer:{}", name_of(n).to_lowercase()))[..10].to_owned();
        let number = (1..).find(|n| !app.computers.is_here(&id_of(*n))).unwrap_or(1);
        let (id, token) = (id_of(number), format!("{PREFIX}{}", random::url_text::<32>()));
        app.computers.keep(&id, Some(json!({"id": id, "hash": digest(&token), "joined": now()})))?;
        let computer = Computer { id: id.clone(), name: name_of(number), host: host.to_lowercase() };
        let name = kept.iter().find(|c| c.id == id).map_or_else(|| computer.name.clone(), |c| c.name.clone());
        if !kept.iter().any(|c| c.id == id) {
            drives::choose(&app, |c| c.computers.push(computer))?;
        }
        tracing::info!("the computer {name:?} was added and will send the lists of its drives");
        app.own.audit.write("KopiaLens", Entry { event: "executed", action: "computer-add", summary: json!({"name": name, "address": address}), ..Entry::default() });
        Ok(json!({"id": id, "name": name, "token": token, "version": crate::version::VERSION}))
    };
    sent(apart(work).await??)
}

fn who(asked: &Asked) -> Result<String, Refusal> {
    asked.caller().helper.ok_or(Refusal::NotOurs)
}

/// What this KopiaLens has of a drive of a computer.
#[derive(Serialize)]
struct Kept {
    drive: String,
    #[serde(flatten)]
    stamp: Stamp,
}

fn answer_for(app: &App, id: &str) -> Value {
    let mut choice = Choice::clone(&drives::choice(app));
    choice.drives.retain(|d| d.computer == id);
    choice.computers.clear();
    // Nobody waits for a quick first list there
    choice.everything = false;
    let records: Vec<Kept> =
        choice.drives.iter().filter_map(|d| Some(Kept { drive: own_id(id, &d.id).to_owned(), stamp: sent::stamp_received(&drives::folder(app, &d.id))? })).collect();
    for drive in &mut choice.drives {
        (drive.id, drive.computer) = (own_id(id, &drive.id).to_owned(), String::new());
    }
    let choice = json!(choice);
    let orders: Vec<Value> = held(&app.computers.live).get(id).into_iter().flat_map(|l| &l.orders).map(|(number, what)| json!({"id": number, "what": what})).collect();
    json!({"choice_id": digest(&choice.to_string())[..16], "choice": choice, "orders": orders, "records": records, "talk": TALK, "version": crate::version::VERSION})
}

fn take_in(app: &App, id: &str, said: Value) {
    let done: Vec<u64> = said["done"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    for check in said["checks"].as_array().into_iter().flatten() {
        app.drives.report(check["id"].as_u64().unwrap_or(0), check);
    }
    app.computers.heard(id);
    let mut live = held(&app.computers.live);
    let live = live.entry(id.to_owned()).or_default();
    live.orders.retain(|o| !done.contains(&o.0));
    live.said = said;
}

/// A computer tells how its drives stand and asks what to do. The answer waits for a while when there is nothing new.
pub async fn hello(app: Shared, asked: Asked) -> Answer {
    let id = who(&asked)?;
    let said = asked.body()?.value;
    let has = said["choice"].as_str().unwrap_or_default().to_owned();
    let patience = Duration::from_secs_f64(said["wait"].as_f64().unwrap_or(0.0).clamp(0.0, PATIENCE.as_secs_f64()));
    let (own, computer) = (app.clone(), id.clone());
    apart(move || take_in(&own, &computer, said)).await?;
    let until = tokio::time::Instant::now() + patience;
    loop {
        // Listened for before looking, so that nothing is missed in between
        let bell = app.computers.bell.notified();
        tokio::pin!(bell);
        bell.as_mut().enable();
        let (own, computer) = (app.clone(), id.clone());
        let answer = apart(move || own.computers.has(&computer).then(|| answer_for(&own, &computer))).await?;
        let answer = answer.ok_or_else(|| refused(StatusCode::UNAUTHORIZED, "This computer was removed from KopiaLens."))?;
        app.computers.heard(&id);
        let is_news = answer["choice_id"] != has.as_str() || answer["orders"].as_array().is_some_and(|o| !o.is_empty());
        if is_news || tokio::time::Instant::now() >= until {
            return sent(answer);
        }
        let _ = tokio::time::timeout_at(until, bell).await;
    }
}

/// The key that records are to be locked with here, if they are.
fn key(app: &App) -> Result<Option<Key>, Refusal> {
    if !app.own.vault.covers_index() {
        return Ok(None);
    }
    app.own.vault.key().map(|k| Some(Key(k))).ok_or(Refusal::Index(kopialens_index::Error::Locked))
}

fn chosen(app: &App, computer: &str, drive: &str) -> Result<String, Refusal> {
    let id = id_here(computer, drive);
    let is_wanted = is_volume(drive) && drives::choice(app).drive(&id).is_some_and(|d| d.on && d.computer == computer);
    if is_wanted { Ok(id) } else { Err(Refusal::missing("Nobody wants the list of this drive.")) }
}

fn offer_again() -> Refusal {
    refused(StatusCode::CONFLICT, "Offer this list again.")
}

/// Puts a record in its place once nothing of it is missing.
fn finish(app: &App, id: &str, all: &mut HashMap<String, (Incoming, Vec<u8>)>) -> Result<Vec<String>, Refusal> {
    let missing: Vec<String> = all.get(id).map(|(i, _)| i.missing().iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
    if missing.is_empty()
        && let Some((incoming, _)) = all.remove(id)
    {
        // The one there is may just be copied to another disk
        let _still = drives::keep_still(app, id).ok_or_else(offer_again)?;
        let before = drives::manifest(app, id).map(|m| m.generation);
        {
            let _turn = app.drives.lists.hold();
            incoming.finish()?;
        }
        // More fingerprints alone change nothing that is shown
        if let Some(new) = drives::manifest(app, id).filter(|m| Some(m.generation) != before) {
            tracing::info!("a new list of drive {id} came in: {} files", new.snapshots.last().map_or(0, |s| s.files));
            drive_lists::is_new(app, id);
        }
    }
    Ok(missing)
}

/// A computer has a new record of a drive. The answer names the files that are missing here.
pub async fn offer(app: Shared, asked: Asked) -> Answer {
    #[derive(Deserialize)]
    struct Offer {
        drive: String,
        manifest: String,
        files: Vec<Part>,
        /// What its files are locked with on their way.
        key: String,
    }
    let computer = who(&asked)?;
    let offer: Offer = serde_json::from_slice(&asked.body).map_err(|e| Refusal::bad(e.to_string()))?;
    let work = move || {
        app.computers.heard(&computer);
        let id = chosen(&app, &computer, &offer.drive)?;
        let once = crate::link::bytes_of(&offer.key).map(Key).ok_or_else(|| Refusal::bad("The key isn't one."))?;
        let mut all = held(&app.computers.incoming);
        let incoming = Incoming::begin(&drives::folder(&app, &id), offer.manifest.as_bytes(), offer.files, once, key(&app)?)?;
        all.insert(id.clone(), (incoming, vec![]));
        Ok::<_, Refusal>(json!({"missing": finish(&app, &id, &mut all)?}))
    };
    sent(apart(work).await??)
}

/// A piece of one of these files. The last piece of the last file makes the record count.
pub async fn file(app: Shared, asked: Asked) -> Answer {
    let computer = who(&asked)?;
    let mut q = asked.query();
    let (drive, name, at, size) = (q.needed("drive"), q.needed("name"), q.count("at", 0), q.count("size", 0));
    q.checked()?;
    if size > LARGEST_FILE {
        return Err(Refusal::bad("This list is too large."));
    }
    let content = asked.body.clone();
    let work = move || {
        app.computers.heard(&computer);
        let id = chosen(&app, &computer, &drive)?;
        let mut all = held(&app.computers.incoming);
        let (incoming, room) = all.get_mut(&id).filter(|i| i.0.has(&name)).ok_or_else(offer_again)?;
        if at == 0 {
            *room = Vec::with_capacity(size);
        }
        if room.len() != at || at + content.len() > size {
            return Err(offer_again());
        }
        room.extend_from_slice(&content);
        if room.len() < size {
            return Ok(json!({"more": true}));
        }
        incoming.take(&name, std::mem::take(room))?;
        Ok::<_, Refusal>(json!({"missing": finish(&app, &id, &mut all)?}))
    };
    sent(apart(work).await??)
}

/// Gives a computer the record of one of its drives back, after it lost its own.
pub async fn record(app: Shared, asked: Asked) -> Answer {
    let computer = who(&asked)?;
    let mut q = asked.query();
    let drive = q.needed("drive");
    q.checked()?;
    let work = move || {
        let id = chosen(&app, &computer, &drive)?;
        key(&app)?;
        let (manifest, files) = sent::names(&drives::folder(&app, &id))?;
        let once = random::bytes::<32>();
        held(&app.computers.live).entry(computer).or_default().once = Some(once);
        let once: String = once.iter().map(|b| format!("{b:02x}")).collect();
        Ok::<_, Refusal>(json!({"manifest": String::from_utf8_lossy(&manifest), "files": files, "key": once}))
    };
    sent(apart(work).await??)
}

pub async fn record_file(app: Shared, asked: Asked) -> Answer {
    let computer = who(&asked)?;
    let mut q = asked.query();
    let (drive, name) = (q.needed("drive"), q.needed("name"));
    q.checked()?;
    let work = move || {
        app.computers.heard(&computer);
        let id = chosen(&app, &computer, &drive)?;
        let once = held(&app.computers.live).get(&computer).and_then(|l| l.once).ok_or_else(|| Refusal::bad("Ask for the list first."))?;
        let key = drives::key(&app, &id)?;
        let _turn = app.drives.lists.hold();
        Ok::<_, Refusal>(sent::for_the_way(&drives::folder(&app, &id), &name, key.as_ref(), &Key(once))?)
    };
    Ok(apart(work).await??.into_response())
}

/// A computer doesn't want to be a helper any more. Its lists stay.
pub async fn left(app: Shared, asked: Asked) -> Answer {
    let id = who(&asked)?;
    let work = move || {
        app.computers.keep(&id, None)?;
        held(&app.computers.live).remove(&id);
        app.own.audit.write("KopiaLens", Entry { event: "executed", action: "computer-left", summary: json!({"id": id}), ..Entry::default() });
        Ok::<_, Refusal>(json!({"ok": true}))
    };
    sent(apart(work).await??)
}
