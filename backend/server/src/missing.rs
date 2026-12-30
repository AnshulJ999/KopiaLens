//! Files that should be in the last backup of their folder and aren't: by the backup that lacks them, with what is known of
//! the reason, and which of them somebody has put aside.

use std::collections::{BTreeMap, HashMap, HashSet};

use base64::prelude::{BASE64_STANDARD, Engine as _};
use kopialens_disk::compare::State;
use kopialens_disk::list::List;
use rayon::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::asked::Asked;
use crate::drive_lists::{self, Comparison, Loaded};
use crate::drive_questions::{BACKED_UP, in_backblaze};
use crate::help::apart;
use crate::listing::{self, Snapshot};
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, backblaze, drive_sums, drives, sent};

/// Files in one answer, the biggest first.
const SHOWN: usize = 5000;
type Sum = (u64, u64);

fn add(a: Sum, b: Sum) -> Sum {
    (a.0 + b.0, a.1 + b.1)
}

// ---- what somebody put aside

/// Files of a drive that somebody said are fine without a backup, by a number made from their way on the drive.
pub struct Aside(HashSet<u64>);

/// The way of a folder on its drive, as the numbers are made from it.
fn way_of(l: &Loaded, list: &List, folder: u32) -> String {
    let way = list.way(folder).join("/");
    if l.fold() { way.to_lowercase() } else { way }
}

fn number(l: &Loaded, way: &str, name: &str) -> u64 {
    let mut hash = Sha256::new();
    hash.update(way.as_bytes());
    hash.update(b"/");
    hash.update(if l.fold() { name.to_lowercase() } else { name.to_owned() });
    u64::from_le_bytes(hash.finalize()[..8].try_into().unwrap_or_default())
}

fn numbers(kept: &Value) -> HashSet<u64> {
    let raw = kept.as_str().and_then(|t| BASE64_STANDARD.decode(t).ok()).unwrap_or_default();
    raw.as_chunks().0.iter().copied().map(u64::from_le_bytes).collect()
}

impl Aside {
    pub fn of(app: &App, drive: &str) -> Self {
        Aside(numbers(&app.own.aside.read()["files"][drive]))
    }

    /// Those of some files that were put aside, in their order.
    fn among(&self, l: &Loaded, files: &[usize]) -> Vec<bool> {
        if self.0.is_empty() {
            return vec![false; files.len()];
        }
        let list = &l.list;
        let mut ways: HashMap<u32, String> = HashMap::new();
        files
            .iter()
            .map(|f| {
                let folder = list.folder_of(*f);
                let way = ways.entry(folder).or_insert_with(|| way_of(l, list, folder));
                self.0.contains(&number(l, way, list.names.get(list.name[*f])))
            })
            .collect()
    }

    /// Files and bytes that were put aside, of all that a drive lacks in its backups.
    pub fn sum(&self, l: &Loaded, compared: &Comparison) -> Sum {
        if self.0.is_empty() {
            return (0, 0);
        }
        let files = all_missing(l, compared);
        files.iter().zip(self.among(l, &files)).filter(|(_, is)| *is).fold((0, 0), |a, (f, _)| add(a, (1, l.list.size.get(*f))))
    }
}

fn all_missing(l: &Loaded, compared: &Comparison) -> Vec<usize> {
    (0..l.list.files()).into_par_iter().filter(|f| compared.state(*f) == State::Missed).collect()
}

// ---- which backup lacks them

/// Does something with each drive that lacks files in its backups, by its last figures.
fn each<T>(app: &App, only: Option<&str>, mut work: impl FnMut(&Loaded, &Comparison) -> Result<T, Refusal>) -> Result<Vec<T>, Refusal> {
    let (choice, known) = (drives::choice(app), drive_sums::kept(app));
    let mut out = vec![];
    for d in choice.drives.iter().filter(|d| d.on && only.is_none_or(|o| *o == d.id)) {
        let sums = &known[&d.id]["sums"];
        if sums.is_object() && sums["states"]["missed"][0].as_u64().unwrap_or(0) == 0 {
            continue;
        }
        let was_open = drive_lists::is_open(app, &d.id);
        let Some(l) = drive_lists::get(app, &d.id)? else { continue };
        let compared = drive_lists::compared(app, &l)?;
        out.push(work(&l, &compared)?);
        drop((l, compared));
        if !was_open {
            drive_lists::let_go(app, &d.id);
        }
    }
    Ok(out)
}

/// What Backblaze has of each file of a drive. Its records are this computer's. Empty: it isn't used here.
fn theirs(app: &App, l: &Loaded) -> Vec<u8> {
    let files = if l.computer.is_none() { backblaze::files_here(app) } else { None };
    files.map(|files| in_backblaze(&l.list, &l.top, &files)).unwrap_or_default()
}

/// What is certain about why files are missing from a folder's last backup. `files`: how many. `read_at`: when the snapshots
/// were listed, in microseconds since 1970.
fn why(snapshots: &[Snapshot], files: u64, read_at: i64) -> Value {
    if let Some(stopped) = listing::stopped(snapshots, read_at) {
        let mut out = stopped.shown();
        out["kind"] = json!("stopped");
        return out;
    }
    let Some(last) = snapshots.last() else { return Value::Null };
    let removed = last.files_when_made.saturating_sub(last.files);
    if removed >= files && last.size > last.root_size {
        return json!({"kind": "removed", "start": last.start, "files": removed});
    }
    // A single unreadable file explains nothing about hundreds of others
    if last.unread > 0 && last.unread * 2 >= files { json!({"kind": "skipped", "start": last.start, "files": last.unread}) } else { Value::Null }
}

#[derive(Default)]
struct Group {
    all: Sum,
    aside: Sum,
    /// Of those that weren't put aside.
    backblaze: Sum,
}

/// The files by the backup that lacks them.
pub async fn groups(app: Shared, asked: Asked) -> Answer {
    asked.query().checked()?;
    let work = move || {
        let of_drives = each(&app, None, |l, compared| {
            let (files, theirs, aside) = (all_missing(l, compared), theirs(&app, l), Aside::of(&app, &l.id));
            let mut groups: BTreeMap<usize, Group> = BTreeMap::new();
            for (f, is_aside) in files.iter().zip(aside.among(l, &files)) {
                let Some(source) = compared.missed_by(*f) else { continue };
                let (g, one) = (groups.entry(source).or_default(), (1, l.list.size.get(*f)));
                if is_aside {
                    g.aside = add(g.aside, one);
                    continue;
                }
                g.all = add(g.all, one);
                if theirs.get(*f) == Some(&BACKED_UP) {
                    g.backblaze = add(g.backblaze, one);
                }
            }
            let computer = l.computer.as_ref().map(|c| c.name.as_str());
            let shown = |(source, g): (usize, Group)| {
                let of = &compared.sources[source];
                let listing = app.listing(&of.repo).and_then(|_| app.repo(&of.repo)).ok().and_then(|repo| app.dated_listing(&repo));
                let snapshots = listing.as_ref().and_then(|(l, _)| l.get(&of.source)).unwrap_or_default();
                let read_at = listing.as_ref().map_or(0, |(_, at)| (at * 1e6) as i64);
                json!({
                    "drive": l.id, "computer": computer, "repo": of.repo, "source": of.source, "path": l.path(of.folder), "files": g.all.0, "bytes": g.all.1, "aside": g.aside,
                    "backblaze": if theirs.is_empty() { Value::Null } else { json!(g.backblaze) }, "why": why(snapshots, g.all.0 + g.aside.0, read_at),
                    "last": snapshots.iter().rev().find(|s| s.is_whole()).map(Snapshot::ended),
                })
            };
            Ok(groups.into_iter().map(shown).collect::<Vec<Value>>())
        })?;
        let mut all: Vec<Value> = of_drives.into_iter().flatten().collect();
        all.sort_by_key(|g| std::cmp::Reverse((g["bytes"].as_u64(), g["files"].as_u64())));
        Ok::<_, Refusal>(json!({"groups": all}))
    };
    sent(apart(work).await??)
}

/// The files themselves, the biggest first: of one backup, or all. `aside`: those that were put aside, and not the others.
pub async fn files(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (drive, repo, source, wants_aside) = (q.text("drive"), q.text("repo"), q.text("source"), q.yes("aside"));
    q.checked()?;
    let work = move || {
        let of_drives = each(&app, drive.as_deref(), |l, compared| {
            let list = &l.list;
            let mut files = all_missing(l, compared);
            files.retain(|f| compared.missed_by(*f).is_some_and(|s| compared.sources[s].is(repo.as_deref(), source.as_deref())));
            let is_aside = Aside::of(&app, &l.id).among(l, &files);
            let mut files: Vec<usize> = files.into_iter().zip(is_aside).filter(|(_, is)| *is == wants_aside).map(|(f, _)| f).collect();
            let sum = files.iter().fold((0, 0), |a, f| add(a, (1, list.size.get(*f))));
            files.sort_unstable_by_key(|f| (std::cmp::Reverse(list.size.get(*f)), *f));
            files.truncate(SHOWN);
            let theirs = theirs(&app, l);
            let computer = l.computer.as_ref().map(|c| c.name.as_str());
            let shown = |f: usize| {
                let of = compared.missed_by(f).map(|s| &compared.sources[s]);
                json!({
                    "path": l.path_of(f), "bytes": list.size.get(f), "changed": list.changed.get(f), "drive": l.id, "computer": computer, "repo": of.map(|o| &o.repo), "source": of.map(|o| &o.source),
                    "backblaze": theirs.get(f).map(|t| *t == BACKED_UP),
                })
            };
            Ok((sum, files.into_iter().map(shown).collect::<Vec<Value>>()))
        })?;
        let sum = of_drives.iter().fold((0, 0), |a, (s, _)| add(a, *s));
        let mut all: Vec<Value> = of_drives.into_iter().flat_map(|(_, f)| f).collect();
        all.sort_by_key(|f| std::cmp::Reverse(f["bytes"].as_u64()));
        all.truncate(SHOWN);
        Ok::<_, Refusal>(json!({"files": all, "count": sum.0, "bytes": sum.1}))
    };
    sent(apart(work).await??)
}

/// One backup's files, or some of them.
struct Chosen {
    drive: String,
    repo: String,
    source: String,
    paths: Vec<String>,
}

/// Puts files aside, or takes them back. Only these files: another one that is missing later is news.
pub async fn put_aside(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let is_on = b.yes("aside");
    let chosen = b.objects("items", |i| Chosen { drive: i.needed("drive"), repo: i.needed("repo"), source: i.needed("source"), paths: i.texts_or_none("paths") });
    b.checked()?;
    let work = move || {
        let mut by_drive: BTreeMap<&str, Vec<&Chosen>> = BTreeMap::new();
        chosen.iter().for_each(|c| by_drive.entry(&c.drive).or_default().push(c));
        let mut sum = (0, 0);
        for (drive, some) in by_drive {
            let l = drive_lists::get(&app, drive)?.ok_or_else(|| Refusal::missing("This drive has no list."))?;
            let compared = drive_lists::compared(&app, &l)?;
            let list = &l.list;
            let wanted: Vec<(HashSet<&str>, &Chosen)> = some.iter().map(|c| (c.paths.iter().map(String::as_str).collect(), *c)).collect();
            let is_meant = |f: usize| {
                let Some(of) = compared.missed_by(f).map(|s| &compared.sources[s]) else { return false };
                wanted.iter().any(|(paths, c)| of.repo == c.repo && of.source == c.source && (paths.is_empty() || paths.contains(l.path_of(f).as_str())))
            };
            let files: Vec<usize> = all_missing(&l, &compared).into_iter().filter(|f| is_meant(*f)).collect();
            let numbers_of: Vec<u64> = files.iter().map(|f| number(&l, &way_of(&l, list, list.folder_of(*f)), list.names.get(list.name[*f]))).collect();
            app.own.aside.change(|kept| {
                let mut all = numbers(&kept["files"][drive]);
                for n in &numbers_of {
                    if is_on {
                        all.insert(*n);
                    } else {
                        all.remove(n);
                    }
                }
                let mut all: Vec<u64> = all.into_iter().collect();
                all.sort_unstable();
                kept["files"][drive] = json!(BASE64_STANDARD.encode(all.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>()));
                Ok::<_, Refusal>(())
            })?;
            sum = files.iter().fold(sum, |a, f| add(a, (1, list.size.get(*f))));
            drive_sums::with_aside(&app, drive, Aside::of(&app, drive).sum(&l, &compared));
        }
        Ok::<_, Refusal>(json!({"files": sum.0, "bytes": sum.1}))
    };
    sent(apart(work).await??)
}
