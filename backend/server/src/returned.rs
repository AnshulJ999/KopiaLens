//! Snapshots that come back after a delete. kopia saves what it changes as a new record and marks the old one as deleted.
//! When it tidies up its records while another kopia that began earlier still works, those marks can get lost, and the old
//! snapshots are listed again. So the ids each delete took away are kept for a while and compared with every list kopia
//! gives anyway. What is back is only told: the user decides.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use kopialens_state::now;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::listing::Listing;
use crate::repos::Repo;
use crate::starting::counted;
use crate::{App, engine};

/// How long a kopia that began before a delete may go on.
const KEPT: f64 = 30.0 * 86400.0;
/// The oldest deletes are forgotten above this many ids.
const MOST: usize = 50_000;
/// How the notices of this module are called, before the repository's number.
const FILES: &str = "files-back-";
const SNAPSHOTS: &str = "snapshots-back-";

/// Ids a delete took away, each with the one that took its place; `None` where the whole snapshot was deleted.
pub type Gone = Vec<(String, Option<String>)>;

/// One writer at a time, and the list each repository was compared with last.
#[derive(Default)]
pub struct Returned {
    compared: Mutex<HashMap<String, u64>>,
}

#[derive(Serialize, Deserialize)]
struct Delete {
    at: f64,
    ids: HashMap<String, Option<String>>,
}

/// What is kept for a repository.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    deletes: Vec<Delete>,
    /// Snapshots that are back: those that were replaced, and those that were deleted.
    files: Vec<String>,
    snapshots: Vec<String>,
    /// Ids the user was told of, and those that aren't to be shown any more.
    told: HashSet<String>,
    dismissed: HashSet<String>,
}

fn file(app: &App, repo: &str) -> PathBuf {
    app.own.data.join(format!("gone_repo{repo}.json"))
}

/// Nothing when it is encrypted and nobody has given the key yet.
fn read(app: &App, repo: &str) -> Option<Kept> {
    let file = file(app, repo);
    let kept = app.own.vault.read_json(&file).and_then(|v| serde_json::from_value(v).ok());
    if kept.is_none() && file.is_file() && app.own.vault.is_shut() { None } else { Some(kept.unwrap_or_default()) }
}

fn save(app: &App, repo: &str, kept: &Kept) {
    app.own.vault.write_json(&file(app, repo), &json!(kept));
}

/// Reads one line of a delete: what it replaced or took away.
pub fn in_line(line: &str) -> Option<(String, Option<String>)> {
    if let Some((_, ids)) = line.split_once(" replaced manifest from ") {
        let (old, new) = ids.trim().split_once(" to ")?;
        return Some((old.to_owned(), Some(new.to_owned())));
    }
    let id = line.trim_start().strip_prefix("Deleting snapshot ")?.split(' ').next()?;
    Some((id.to_owned(), None))
}

/// Keeps what a delete took away. The list from before it must have been forgotten already.
pub fn note(app: &App, repo: &Repo, gone: Gone) {
    if gone.is_empty() || repo.demo {
        return;
    }
    let _turn = app.returned.compared.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut kept) = read(app, &repo.id) else { return };
    let ids: HashMap<String, Option<String>> = gone.into_iter().collect();
    // Deleted again, so it would be news if they came back once more
    let is_other = |id: &String| !ids.contains_key(id);
    kept.files.retain(is_other);
    kept.snapshots.retain(is_other);
    kept.told.retain(is_other);
    kept.dismissed.retain(is_other);
    kept.deletes.push(Delete { at: now(), ids });
    kept.deletes.retain(|d| d.at > now() - KEPT);
    let mut count: usize = kept.deletes.iter().map(|d| d.ids.len()).sum();
    while count > MOST && kept.deletes.len() > 1 {
        count -= kept.deletes.remove(0).ids.len();
    }
    save(app, &repo.id, &kept);
}

/// The ids in a list that a delete had taken away: those that were replaced, and those of deleted snapshots. One that was
/// replaced only counts beside a newer record of the same snapshot, or removing it would take the last one there is.
fn back(listing: &Listing, gone: &HashMap<&str, Option<&str>>) -> (Vec<String>, Vec<String>) {
    let was_deleted = |id: &str| {
        let mut at = id;
        for _ in 0..gone.len() {
            match gone.get(at) {
                Some(Some(new)) => at = new,
                Some(None) => return true,
                None => return false,
            }
        }
        false
    };
    let (mut files, mut snapshots) = (vec![], vec![]);
    for (_, all) in &listing.sources {
        let (old, current): (Vec<_>, Vec<_>) = all.iter().partition(|s| gone.contains_key(s.id.as_str()));
        let current: HashSet<(&str, &str)> = current.iter().map(|s| (s.start.as_str(), s.end.as_str())).collect();
        for s in old {
            if current.contains(&(s.start.as_str(), s.end.as_str())) {
                files.push(s.id.clone());
            } else if was_deleted(&s.id) {
                snapshots.push(s.id.clone());
            }
        }
    }
    (files, snapshots)
}

/// Which of these snapshots have no newer record beside them that would stay: removing one of them would take the last there
/// is. Asked again right before a delete, since retention or another program can have changed something after the notice.
pub fn last_ones(app: &App, repo: &str, listing: &Listing, picked: &HashSet<String>) -> Vec<String> {
    let kept = read(app, repo).unwrap_or_default();
    let gone: HashSet<&String> = kept.deletes.iter().flat_map(|d| d.ids.keys()).collect();
    let mut out = vec![];
    for (_, all) in &listing.sources {
        let (old, others): (Vec<_>, Vec<_>) = all.iter().partition(|s| picked.contains(&s.id));
        let stays: HashSet<(&str, &str)> = others.iter().filter(|s| !gone.contains(&s.id)).map(|s| (s.start.as_str(), s.end.as_str())).collect();
        out.extend(old.iter().filter(|s| !stays.contains(&(s.start.as_str(), s.end.as_str()))).map(|s| s.id.clone()));
    }
    out
}

/// Whether there is a list that nothing was compared with yet.
pub fn is_due(app: &App, repo: &Repo) -> bool {
    let Some((_, number)) = app.listings.settled(&repo.id) else { return false };
    let was_compared = || app.returned.compared.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).is_some_and(|last| *last >= number);
    !repo.demo && app.stand_in.is_none() && file(app, &repo.id).is_file() && !was_compared()
}

/// Compares what deletes took away with kopia's list, if that is newer than the last delete, and tells what is back.
pub fn look(app: &App, repo: &Repo) {
    if repo.demo || app.stand_in.is_some() || !file(app, &repo.id).is_file() {
        return;
    }
    let Some((listing, number)) = app.listings.settled(&repo.id) else { return };
    let mut compared = app.returned.compared.lock().unwrap_or_else(PoisonError::into_inner);
    if compared.get(&repo.id).is_some_and(|last| *last >= number) {
        return;
    }
    // A delete that ended since the list was taken has made it old
    if app.listings.settled(&repo.id).is_none_or(|(_, now)| now != number) {
        return;
    }
    let Some(mut kept) = read(app, &repo.id) else { return };
    compared.insert(repo.id.clone(), number);
    let gone: HashMap<&str, Option<&str>> = kept.deletes.iter().flat_map(|d| &d.ids).map(|(old, new)| (old.as_str(), new.as_deref())).collect();
    let (files, snapshots) = back(&listing, &gone);
    if files == kept.files && snapshots == kept.snapshots {
        return;
    }
    let is_new = |id: &&String| !kept.told.contains(*id);
    let (new_files, new_snapshots) = (files.iter().filter(is_new).count(), snapshots.iter().filter(is_new).count());
    kept.told.extend(files.iter().chain(&snapshots).cloned());
    (kept.files, kept.snapshots) = (files, snapshots);
    save(app, &repo.id, &kept);
    drop(compared);
    const WHY: &str = "This can happen when a backup runs during a delete. You can remove them in KopiaLens.";
    if new_files > 0 {
        let what = format!("{} as they were before you deleted files from them. {WHY}", counted(new_files, "snapshot") + if new_files == 1 { " is back" } else { " are back" });
        engine::alert(app, Some(&repo.id), "warn", &format!("Deleted files are back in {}", repo.called()), &what);
    }
    if new_snapshots > 0 {
        let title = format!("{} {} back in {}", counted(new_snapshots, "deleted snapshot"), if new_snapshots == 1 { "is" } else { "are" }, repo.called());
        engine::alert(app, Some(&repo.id), "warn", &title, WHY);
    }
}

/// What the page shows about it: one notice for each kind and repository.
pub fn notices(app: &App) -> Vec<Value> {
    let mut out = vec![];
    for repo in app.repos.list().all.iter().filter(|r| !r.demo && file(app, &r.id).is_file()) {
        let kept = read(app, &repo.id).unwrap_or_default();
        for (name, ids) in [(FILES, &kept.files), (SNAPSHOTS, &kept.snapshots)] {
            let open: Vec<&String> = ids.iter().filter(|id| !kept.dismissed.contains(*id)).collect();
            if !open.is_empty() {
                out.push(json!({"id": format!("{name}{}", repo.id), "repo": repo.id, "kind": name.trim_end_matches('-'), "snapshots": open}));
            }
        }
    }
    out
}

/// Puts one of these notices away. Whether it was one.
pub fn dismiss(app: &App, notice: &str) -> bool {
    let Some((name, repo)) = [FILES, SNAPSHOTS].into_iter().find_map(|name| Some((name, notice.strip_prefix(name)?))) else { return false };
    if app.repos.list().get(repo).is_none() {
        return true;
    }
    let _turn = app.returned.compared.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(mut kept) = read(app, repo) {
        let ids = if name == FILES { kept.files.clone() } else { kept.snapshots.clone() };
        kept.dismissed.extend(ids);
        save(app, repo, &kept);
    }
    true
}
