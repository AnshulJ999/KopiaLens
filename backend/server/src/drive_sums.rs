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
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, backblaze, drive_lists, drives, excluded, sent};

const NAME: &str = "drive_sums";
/// Seconds that figures are good for although a backup or a scan has run since.
const GOOD_FOR: f64 = 1800.0;
/// Between two drives, so that the computer isn't kept busy for a figure in the background.
const BREATH: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Sums {
    is_busy: AtomicBool,
}

/// What the figures of a drive are made from. `None`: it has no list.
fn made_from(app: &App, id: &str, indexes: &Value) -> Option<Value> {
    drives::manifest(app, id).map(|m| json!([m.generation, indexes]))
}

fn indexes(app: &App) -> Value {
    excluded::with_index(app).0.iter().map(|r| json!([r.id, app.indexes.number(&r.id)])).collect()
}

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
    let out = json!({"at": l.manifest.fresh, "states": states, "backblaze": of(&|f| is_apart(f) && has(f)), "nowhere": of(&|f| is_apart(f) && !has(f)), "has_backblaze": !theirs.is_empty()});
    drop((l, compared));
    if !was_open {
        drive_lists::let_go(app, id);
    }
    Ok(Some(out))
}

/// Makes the figures of some drives anew, one after the other.
fn renew(app: Shared, some: Vec<(String, Value)>) {
    if app.drives.sums.is_busy.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        for (id, from) in some {
            match work_out(&app, &id) {
                Ok(sums) => {
                    let mut all = kept(&app);
                    all[&id] = json!({"from": from, "tried": app.now(), "sums": sums});
                    app.saved.put(NAME, &all);
                }
                Err(e) => tracing::debug!("the figures of drive {id} weren't made: {}", e.sentence()),
            }
            std::thread::sleep(BREATH);
        }
        app.drives.sums.is_busy.store(false, Ordering::Release);
    });
}

fn kept(app: &App) -> Value {
    app.saved.get(NAME).map(|(_, v)| v).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// The figures of every drive with a list, by its id, as they were made last.
pub async fn sums(app: Shared, _: Asked) -> Answer {
    let work = move || {
        let choice = drives::choice(&app);
        let (all, indexes) = (kept(&app), indexes(&app));
        let (mut out, mut old) = (json!({}), vec![]);
        for d in choice.drives.iter().filter(|d| d.on) {
            let Some(from) = made_from(&app, &d.id, &indexes) else { continue };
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
            renew(app.clone(), old);
        }
        json!({"set_up": choice.set_up.is_some(), "drives": out, "refreshing": is_making})
    };
    sent(apart(work).await?)
}
