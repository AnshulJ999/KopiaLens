//! What each drive comes to beside the backups, for pages that show it among other things. Working it out means loading the
//! whole list of a drive, so the last figures are kept, also over a restart, and new ones are made behind an answer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kopialens_disk::compare::State;
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::drive_questions::{BACKED_UP, in_backblaze};
use crate::help::apart;
use crate::missing::Aside;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, backblaze, drive_lists, drives, excluded, sent};

/// What these figures count as missing changed, so ones that were kept by the name before are made again.
const NAME: &str = "drive_sums_2";
/// Seconds that figures are good for although a backup or a scan has run since.
const GOOD_FOR: f64 = 1800.0;
/// Between two drives, so that the computer isn't kept busy for a figure in the background.
const BREATH: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Sums {
    is_busy: AtomicBool,
}

/// Whoever holds it makes the figures. It is given back also when that work ends in a fault.
struct Making<'a>(&'a AtomicBool);

impl Drop for Making<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// What the figures of a drive are made from. `None`: it has no list.
fn made_from(app: &App, id: &str, indexes: &Value) -> Option<Value> {
    drives::manifest(app, id).map(|m| json!([m.generation, indexes]))
}

fn indexes(app: &App) -> Value {
    excluded::with_index(app).0.iter().map(|r| json!([r.id, app.indexes.number(&r.id)])).collect()
}

/// What would be gone with a drive: here every snapshot counts, not only the newest.
fn lost_with(app: &App, id: &str) -> Result<Option<Value>, Refusal> {
    let was_open = drive_lists::is_open(app, id);
    let Some(l) = drive_lists::get(app, id)? else { return Ok(None) };
    let (which, compared) = drive_lists::against_all(app, &l, 0)?;
    let list = which.list(&l);
    let files = if l.computer.is_none() { backblaze::files_here(app) } else { None };
    let theirs = files.map(|files| in_backblaze(list, &l.top, &files)).unwrap_or_default();
    let add = |a: (u64, u64), b: (u64, u64)| (a.0 + b.0, a.1 + b.1);
    let of = |fits: &(dyn Fn(usize) -> bool + Sync)| (0..list.files()).into_par_iter().filter(|f| fits(*f)).map(|f| (1, list.size.get(f))).reduce(|| (0, 0), add);
    let is_held = |f: usize| matches!(compared.state(f), State::BackedUp | State::Changed);
    let is_apart = |f: usize| !is_held(f) && compared.state(f) != State::Repository;
    let has = |f: usize| theirs.get(f) == Some(&BACKED_UP);
    let out = json!({
        "at": l.manifest.fresh, "all": of(&|_| true), "kopia": of(&is_held), "backblaze": of(&|f| !is_held(f) && has(f)), "nowhere": of(&|f| is_apart(f) && !has(f)), "has_backblaze": !theirs.is_empty(),
    });
    drop((which, compared, l));
    if !was_open {
        drive_lists::let_go(app, id);
    }
    Ok(Some(out))
}

/// What would come back of each drive, as it was worked out last. Newer figures are made behind the answer.
pub async fn lost(app: Shared, _: Asked) -> Answer {
    let work = move || answer(&app, &LOST);
    sent(apart(work).await?)
}

/// Figures of all drives that are kept under a name, and how they are made.
struct Figures {
    name: &'static str,
    make: fn(&App, &str) -> Result<Option<Value>, Refusal>,
}
const STATES: Figures = Figures { name: NAME, make: work_out };
const LOST: Figures = Figures { name: "drive_lost", make: lost_with };

fn work_out(app: &App, id: &str) -> Result<Option<Value>, Refusal> {
    let was_open = drive_lists::is_open(app, id);
    let Some(l) = drive_lists::get(app, id)? else { return Ok(None) };
    let (compared, states) = drive_lists::states(app, &l)?;
    // Backblaze's records are this computer's
    let files = if l.computer.is_none() { backblaze::files_here(app) } else { None };
    let theirs = files.map(|files| in_backblaze(&l.list, &l.top, &files)).unwrap_or_default();
    let add = |a: (u64, u64), b: (u64, u64)| (a.0 + b.0, a.1 + b.1);
    let of = |fits: &(dyn Fn(usize) -> bool + Sync)| (0..l.list.files()).into_par_iter().filter(|f| fits(*f)).map(|f| (1, l.list.size.get(f))).reduce(|| (0, 0), add);
    let is_apart = |f: usize| !matches!(compared.state(f), State::BackedUp | State::Changed | State::Repository);
    let has = |f: usize| theirs.get(f) == Some(&BACKED_UP);
    let aside = Aside::of(app, id).sum(&l, &compared);
    let out = json!({"at": l.manifest.fresh, "states": states, "aside": aside, "backblaze": of(&|f| is_apart(f) && has(f)), "nowhere": of(&|f| is_apart(f) && !has(f)), "has_backblaze": !theirs.is_empty()});
    drop((l, compared));
    if !was_open {
        drive_lists::let_go(app, id);
    }
    Ok(Some(out))
}

/// Makes the figures of some drives anew, one after the other.
fn renew(app: Shared, of: &'static Figures, some: Vec<(String, Value)>) {
    if app.drives.sums.is_busy.swap(true, Ordering::AcqRel) {
        return;
    }
    // Backblaze's list is let go of by a task, which needs the server's runtime
    tokio::task::spawn_blocking(move || {
        let _making = Making(&app.drives.sums.is_busy);
        for (id, from) in some {
            let made = (of.make)(&app, &id);
            let mut all = kept_as(&app, of.name);
            all[&id] = match made {
                Ok(sums) => json!({"from": from, "tried": app.now(), "sums": sums}),
                Err(e) => {
                    tracing::warn!("the figures of drive {id} weren't made: {}", e.sentence());
                    // The older ones stay, and the next try is no sooner than for any other drive
                    json!({"from": all[&id]["from"], "tried": app.now(), "sums": all[&id]["sums"]})
                }
            };
            app.saved.put(of.name, &all);
            std::thread::sleep(BREATH);
        }
    });
}

fn kept_as(app: &App, name: &str) -> Value {
    app.saved.get(name).map(|(_, v)| v).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

pub fn kept(app: &App) -> Value {
    kept_as(app, NAME)
}

/// Somebody put files of a drive aside: its figures say so at once.
pub fn with_aside(app: &App, id: &str, aside: (u64, u64)) {
    let mut all = kept(app);
    if all[id]["sums"].is_object() {
        all[id]["sums"]["aside"] = json!(aside);
        app.saved.put(NAME, &all);
    }
}

/// Files in one answer, the biggest first.
const SHOWN: usize = 5000;

/// The files of all drives whose newest state is in no backup: new since the last one, or changed. Drives without any, by
/// their last figures, aren't read. For the missing ones see `missing.rs`.
pub async fn files(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (name, only) = (q.needed("state"), q.text("drive"));
    q.checked()?;
    let wanted = match name.as_str() {
        "new" => State::New,
        "changed" => State::Changed,
        _ => return Err(Refusal::bad("state is one of new, changed")),
    };
    let work = move || {
        let (choice, known) = (drives::choice(&app), kept(&app));
        let (mut out, mut count, mut bytes) = (vec![], 0, 0);
        for d in choice.drives.iter().filter(|d| d.on && only.as_ref().is_none_or(|o| *o == d.id)) {
            let sums = &known[&d.id]["sums"];
            if sums.is_object() && sums["states"][&name][0].as_u64().unwrap_or(0) == 0 {
                continue;
            }
            let was_open = drive_lists::is_open(&app, &d.id);
            let Some(l) = drive_lists::get(&app, &d.id)? else { continue };
            let compared = drive_lists::compared(&app, &l)?;
            let list = &l.list;
            let mut here: Vec<(u64, usize)> = (0..list.files()).into_par_iter().filter(|f| compared.state(*f) == wanted).map(|f| (list.size.get(f), f)).collect();
            (count, bytes) = (count + here.len(), bytes + here.iter().map(|f| f.0).sum::<u64>());
            here.par_sort_unstable_by(|a, b| b.cmp(a));
            here.truncate(SHOWN);
            let computer = l.computer.as_ref().map(|c| c.name.as_str());
            out.extend(here.into_iter().map(|(size, f)| (size, json!({"path": l.path_of(f), "bytes": size, "changed": list.changed.get(f), "drive": d.id, "computer": computer}))));
            drop((l, compared));
            if !was_open {
                drive_lists::let_go(&app, &d.id);
            }
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.0));
        out.truncate(SHOWN);
        Ok::<_, Refusal>(json!({"files": out.into_iter().map(|f| f.1).collect::<Vec<_>>(), "count": count, "bytes": bytes}))
    };
    sent(apart(work).await??)
}

/// The figures of every drive with a list, by its id, as they were made last.
pub async fn sums(app: Shared, _: Asked) -> Answer {
    let work = move || answer(&app, &STATES);
    sent(apart(work).await?)
}

fn answer(app: &Shared, of: &'static Figures) -> Value {
    let choice = drives::choice(app);
    let (all, indexes) = (kept_as(app, of.name), indexes(app));
    let (mut out, mut old) = (json!({}), vec![]);
    for d in choice.drives.iter().filter(|d| d.on) {
        let Some(from) = made_from(app, &d.id, &indexes) else { continue };
        let known = &all[&d.id];
        let is_old = known["from"] != from && known["tried"].as_f64().is_none_or(|t| app.now() - t > GOOD_FOR);
        if known["sums"].is_object() {
            out[&d.id] = known["sums"].clone();
        }
        if is_old {
            old.push((d.id.clone(), from));
        }
    }
    let is_making = !old.is_empty() || app.drives.sums.is_busy.load(Ordering::Acquire);
    if !old.is_empty() {
        renew(app.clone(), of, old);
    }
    json!({"set_up": choice.set_up.is_some(), "drives": out, "refreshing": is_making})
}
