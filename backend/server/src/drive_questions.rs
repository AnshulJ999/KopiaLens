//! More questions that need the list of a drive beside the backups: what Backblaze has of it, what is only in the backups any
//! more, and what of an earlier time no backup holds. The pages about restoring a whole drive are made from these.

use std::sync::Arc;

use ahash::AHashMap;
use kopialens_backblaze::files::Files;
use kopialens_disk::compare::{State, gone};
use kopialens_disk::groups::Setting;
use kopialens_disk::list::List;
use kopialens_index::column::NONE;
use kopialens_index::index::Index;
use kopialens_index::source::separator_of;
use kopialens_index::text::lower;
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::drive_lists::{self, Loaded};
use crate::help::apart;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, backblaze, drives, excluded, sent};

/// Entries of one folder, and paths of one question.
const MOST: usize = 20_000;

/// What Backblaze says of a file.
const NOT_THERE: u8 = 0;
pub const BACKED_UP: u8 = 1;
const LEFT_OUT: u8 = 2;
/// It has the file with another size.
pub const OTHER_SIZE: u8 = 3;

/// What Backblaze has of each file of a list, whose top is at a path.
pub fn in_backblaze(list: &List, top: &str, theirs: &Files) -> Vec<u8> {
    beside(list, top, theirs, false)
}

/// The same, which also tells a file it has with another size.
pub fn with_sizes(list: &List, top: &str, theirs: &Files) -> Vec<u8> {
    beside(list, top, theirs, true)
}

fn beside(list: &List, top: &str, theirs: &Files, sizes: bool) -> Vec<u8> {
    let mut place = vec![NONE; list.folders.parent.len()];
    place[0] = theirs.find(top).first().copied().unwrap_or(NONE);
    let mut at = 0;
    while (at as usize) < place.len() {
        let there = place[at as usize];
        if there == NONE {
            at = list.folders.end[at as usize];
            continue;
        }
        let by_name: AHashMap<&str, u32> = theirs.subfolders(there).map(|f| (theirs.names.folded(theirs.folders.name[f as usize]), f)).collect();
        if !by_name.is_empty() {
            for sub in list.subfolders(at) {
                place[sub as usize] = by_name.get(list.names.folded(list.folders.name[sub as usize])).copied().unwrap_or(NONE);
            }
        }
        at += 1;
    }
    let of_folder = |folder: u32| {
        let there = place[folder as usize];
        let by_name: AHashMap<&str, usize> = if there == NONE { AHashMap::new() } else { theirs.files_in(there).map(|f| (theirs.names.folded(theirs.name[f]), f)).collect() };
        let of = |file: usize| match by_name.get(list.names.folded(list.name[file])) {
            None => NOT_THERE,
            Some(f) if theirs.rule.get(*f) != 0 => LEFT_OUT,
            Some(f) if sizes && theirs.size.get(*f) != list.size.get(file) => OTHER_SIZE,
            Some(_) => BACKED_UP,
        };
        list.files_in(folder).map(of).collect::<Vec<u8>>()
    };
    (0..place.len() as u32).into_par_iter().flat_map_iter(of_folder).collect()
}

/// Files and bytes.
type Sum = (u64, u64);

fn sum_of(list: &List, files: std::ops::Range<usize>, fits: impl Fn(usize) -> bool) -> Sum {
    files.filter(|f| fits(*f)).fold((0, 0), |a, f| (a.0 + 1, a.1 + list.size.get(f)))
}

/// What is directly in a folder, each with whatever `about` tells of the files in it.
fn children(list: &List, at: u32, about: impl Fn(std::ops::Range<usize>) -> Value) -> (Vec<Value>, usize) {
    let mut items: Vec<Value> = list.subfolders(at).map(|f| json!({"name": list.folder_name(f), "is_dir": true, "sums": about(list.files_below(f))})).collect();
    items.extend(list.files_in(at).map(|f| json!({"name": list.names.get(list.name[f]), "is_dir": false, "changed": list.changed.get(f), "sums": about(f..f + 1)})));
    let count = items.len();
    items.truncate(MOST);
    (items, count)
}

pub fn way(path: &str) -> impl Iterator<Item = &str> + Clone {
    path.split('/').filter(|p| !p.is_empty())
}

/// What no backup holds of a drive as it was at a snapshot (0: the newest list), folder by folder. A drive that is gone is
/// still answered for: that is what its list is kept for.
pub async fn lost(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (id, path, number) = (q.needed("drive"), q.text_or("path", ""), q.whole("snapshot", 0) as u32);
    q.checked()?;
    let work = move || {
        let l = drive_lists::get(&app, &id)?.ok_or_else(|| Refusal::missing("This drive has no list."))?;
        let (list, compared) = drive_lists::against_all(&app, &l, number)?;
        let list = list.list(&l);
        // Its records are this computer's
        let files = if l.computer.is_none() { backblaze::files_here(&app) } else { None };
        let theirs = files.map(|files| in_backblaze(list, &l.top, &files)).unwrap_or_default();
        let at = list.find(way(&path), l.manifest.fold).ok_or_else(|| Refusal::missing("This folder wasn't there then."))?;
        let in_kopia = |f: usize| matches!(compared.state(f), State::BackedUp | State::Changed);
        let in_theirs = |f: usize| theirs.get(f) == Some(&BACKED_UP);
        let about = |files: std::ops::Range<usize>| {
            json!({
                "all": sum_of(list, files.clone(), |_| true), "kopia": sum_of(list, files.clone(), in_kopia), "backblaze": sum_of(list, files.clone(), |f| in_theirs(f) && !in_kopia(f)),
                "nowhere": sum_of(list, files, |f| !in_kopia(f) && !in_theirs(f) && compared.state(f) != State::Repository),
            })
        };
        let (items, count) = children(list, at, about);
        Ok::<_, Refusal>(json!({"drive": id, "path": path, "snapshot": number, "sums": about(list.files_below(at)), "items": items, "count": count, "without": compared.without}))
    };
    sent(apart(work).await??)
}

/// Why something isn't backed up: each repository with the backed-up folders it lies in, and the rule that leaves it out of
/// each. Without any such folder it is in no backup at all.
pub async fn why(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (path, is_folder, drive) = (q.needed("path"), q.yes("is_folder"), q.text("drive"));
    q.checked()?;
    let work = move || {
        let (l, _) = drive_lists::within(&app, &path, drive.as_deref())?.ok_or_else(|| Refusal::missing("This folder isn't on a drive that has a list."))?;
        let sides = drive_lists::sides(&app, &l)?;
        Ok::<_, Refusal>(json!({"path": path, "repos": sides.why(&l.inside_backups(&path), is_folder), "without": sides.without}))
    };
    sent(apart(work).await??)
}

/// A folder on the disk beside what Backblaze has of it.
pub async fn beside_backblaze(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let path = q.needed("path");
    q.checked()?;
    let work = move || {
        let (l, names) = drive_lists::of_path(&app, &path)?.ok_or_else(|| Refusal::missing("This folder isn't on a drive that has a list."))?;
        let files = backblaze::files_here(&app).ok_or_else(|| Refusal::missing("Backblaze doesn't back up this computer."))?;
        let list = &l.list;
        let at = list.find(names, l.manifest.fold).ok_or_else(|| Refusal::missing("This folder isn't in the list."))?;
        let theirs = in_backblaze(list, &l.top, &files);
        let about = |files: std::ops::Range<usize>| {
            let of = |what: u8| sum_of(list, files.clone(), |f| theirs[f] == what);
            json!({"backed_up": of(BACKED_UP), "left_out": of(LEFT_OUT), "not_there": of(NOT_THERE)})
        };
        let (items, count) = children(list, at, about);
        Ok::<_, Refusal>(json!({"path": path, "at": l.manifest.fresh, "sums": about(list.files_below(at)), "items": items, "count": count}))
    };
    sent(apart(work).await??)
}

/// Files that the newest backups hold and the drive doesn't any more, by what is directly in a folder. One answer for each
/// repository, since two of them can hold the same file.
pub async fn only_backed_up(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (path, drive) = (q.needed("path"), q.text("drive"));
    q.checked()?;
    let work = move || {
        let (l, _) = drive_lists::within(&app, &path, drive.as_deref())?.ok_or_else(|| Refusal::missing("This folder isn't on a drive that has a list."))?;
        let choice = drives::choice(&app);
        let skipped: Vec<String> = choice.drive(&l.id).into_iter().flat_map(|d| &d.folders).filter(|f| f.1 == Setting::Skip).map(|f| lower(&f.0)).collect();
        let sides = drive_lists::sides(&app, &l)?;
        let repos: Vec<Value> = sides
            .each(|repo, side| {
                let rows = gone(&l.list, side, &skipped);
                let (index, inside) = (side.index, l.inside_backups(&path));
                let of = |range: std::ops::Range<usize>| {
                    let some = &rows[rows.partition_point(|r| (*r as usize) < range.start)..rows.partition_point(|r| (*r as usize) < range.end)];
                    (some.len() as u64, some.iter().map(|r| index.size(*r as usize)).sum::<u64>())
                };
                let folders: Vec<u32> = index.find_folder(&inside).into_iter().map(|f| f.path).collect();
                let (mut items, mut all) = (vec![], (0, 0));
                for folder in folders {
                    let sum = of(index.files_under(folder));
                    all = (all.0 + sum.0, all.1 + sum.1);
                    for sub in index.subfolders(folder) {
                        let sum = of(index.files_under(sub));
                        if sum.0 > 0 {
                            items.push(json!({"name": index.names.get(index.paths.name[sub as usize]), "is_dir": true, "files": sum.0, "bytes": sum.1}));
                        }
                    }
                    let here = index.files_in(folder);
                    let from = rows.partition_point(|r| (*r as usize) < here.start);
                    for row in rows[from..].iter().map(|r| *r as usize).take_while(|r| *r < here.end) {
                        items.push(json!({"name": index.names.get(index.rows.name[row]), "is_dir": false, "files": 1, "bytes": index.size(row)}));
                    }
                }
                let count = items.len();
                items.truncate(MOST);
                json!({"repo": repo, "files": all.0, "bytes": all.1, "items": items, "count": count})
            })
            .collect();
        Ok::<_, Refusal>(json!({"path": path, "at": l.manifest.fresh, "repos": repos, "without": sides.without}))
    };
    sent(apart(work).await??)
}

/// How many files of a kind, and some of them.
#[derive(Default)]
struct Named(u64, Vec<String>);

impl Named {
    fn add(&mut self, path: String) {
        self.0 += 1;
        if self.1.len() < 200 {
            self.1.push(path);
        }
    }

    fn shown(&self) -> Value {
        json!({"files": self.0, "some": self.1})
    }
}

/// The newest row of each name in a folder, by the name as the folder's system compares it. `fits`: which rows count.
fn newest_rows(index: &Index, folder: u32, fold: bool, fits: impl Fn(&usize) -> bool) -> AHashMap<String, usize> {
    let mut out: AHashMap<String, usize> = AHashMap::new();
    for row in index.files_in(folder).filter(fits) {
        let name = index.names.get(index.rows.name[row]);
        let best = out.entry(if fold { lower(name) } else { name.to_owned() }).or_insert(row);
        let when = |r: usize| (index.rows.latest[r], index.last_seen(r));
        if when(row) > when(*best) {
            *best = row;
        }
    }
    out
}

/// A restored folder beside the one it came from, as one repository knows both: files with the same content are one there.
/// `None`: it doesn't hold both. `computer`: whose backups count, as another one can have folders of the same names.
fn restored_beside(index: &Index, path: &str, restored: &str, computer: &str) -> Option<Value> {
    let is_ours = |row: &usize| computer.is_empty() || index.sources[index.rows.source.get(*row) as usize].host == computer;
    let folder = |p: &str| index.find_folder(p).into_iter().map(|f| f.path).find(|f| index.files_under(*f).any(|r| is_ours(&r)));
    let mut open = vec![(folder(path)?, Some(folder(restored)?), String::new())];
    let fold = separator_of(path) == '\\';
    let name_of = |f: u32| index.names.get(index.paths.name[f as usize]);
    let key = |n: &str| if fold { lower(n) } else { n.to_owned() };
    let (mut same, mut extra, mut at) = (0u64, 0u64, 0i64);
    let (mut older, mut different, mut missing) = (Named::default(), Named::default(), Named::default());
    while let Some((from, to, way)) = open.pop() {
        let mut there = to.map(|t| newest_rows(index, t, fold, is_ours)).unwrap_or_default();
        there.retain(|_, row| index.rows.latest[*row] != 0);
        for (name, row) in newest_rows(index, from, fold, is_ours) {
            let shown = || format!("{way}{}", index.names.get(index.rows.name[row]));
            match there.remove(&name) {
                Some(other) => {
                    at = at.max(index.last_seen(other));
                    match index.rows.object[other] {
                        content if content == index.rows.object[row] => same += 1,
                        content if index.contents_of(row).contains(&content) => older.add(shown()),
                        _ => different.add(shown()),
                    }
                }
                // One that was deleted before the last backup isn't missed
                None if index.rows.latest[row] != 0 => missing.add(shown()),
                None => {}
            }
        }
        extra += there.len() as u64;
        let mut subs: AHashMap<String, u32> = to.into_iter().flat_map(|t| index.subfolders(t)).map(|f| (key(name_of(f)), f)).collect();
        for sub in index.subfolders(from) {
            open.push((sub, subs.remove(&key(name_of(sub))), format!("{way}{}/", name_of(sub))));
        }
        let is_latest = |f: &u32| index.files_under(*f).filter(|r| index.rows.latest[*r] != 0 && is_ours(r)).count() as u64;
        extra += subs.values().map(is_latest).sum::<u64>();
    }
    Some(json!({"at": at, "same": same, "older": older.shown(), "different": different.shown(), "missing": missing.shown(), "extra": extra}))
}

/// Proves a restore without reading a file: once kopia has backed up the restored folder too, both are compared by the
/// contents the repository knows. A file as an earlier snapshot had it is told apart from one that is damaged.
pub async fn check_by_backup(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (path, restored) = (q.needed("path"), q.needed("restored"));
    q.checked()?;
    let work = move || {
        let mut repos = vec![];
        for repo in excluded::with_index(&app).0 {
            let (a, b, computer) = (path.clone(), restored.clone(), excluded::of_computer(&app, &repo, None));
            let found = app.wait(app.ask(&repo.id, move |index, _| Ok(restored_beside(index, &a, &b, &computer))))?;
            if let Some(mut found) = found {
                (found["repo"], found["name"]) = (json!(repo.id), repo.record["name"].clone());
                repos.push(found);
            }
        }
        Ok::<_, Refusal>(json!({"path": path, "restored": restored, "repos": repos}))
    };
    sent(apart(work).await??)
}

/// Whether files and folders are still on the disk, as far as the lists know: `null` for one that no list covers.
pub async fn presence(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let paths = b.texts("paths");
    b.checked()?;
    if paths.len() > MOST {
        return Err(Refusal::bad(format!("Ask for at most {MOST} paths at a time.")));
    }
    let work = move || {
        let one = |path: &String| -> Result<Value, Refusal> {
            let Some((l, mut names)) = drive_lists::of_path(&app, path)? else { return Ok(Value::Null) };
            let list = &l.list;
            if let Some(folder) = list.find(names.iter().copied(), l.manifest.fold) {
                return Ok(json!({"there": true, "is_dir": true, "changed": list.folders.changed.get(folder as usize), "at": l.manifest.fresh}));
            }
            let file = names.pop().and_then(|name| {
                let folder = list.find(names, l.manifest.fold)?;
                let folded = lower(name);
                let is_it = |f: &usize| if l.manifest.fold { list.names.folded(list.name[*f]) == folded } else { list.names.get(list.name[*f]) == name };
                list.files_in(folder).find(is_it)
            });
            Ok(match file {
                Some(f) => json!({"there": true, "is_dir": false, "bytes": list.size.get(f), "changed": list.changed.get(f), "at": l.manifest.fresh}),
                None => json!({"there": false, "at": l.manifest.fresh}),
            })
        };
        paths.iter().map(one).collect::<Result<Vec<_>, _>>().map(|all| json!({"paths": all}))
    };
    sent(apart(work).await??)
}

/// Files of a drive that Backblaze's own list doesn't name any more, each with the rule that leaves it out, for its index.
pub fn for_backblaze(app: &App, mount: &str) -> Option<Arc<Loaded>> {
    let choice = drives::choice(app);
    let is_it = |path: &str| drives::way_below(path, mount).is_some_and(|w| w.is_empty()) && drives::way_below(mount, path).is_some();
    let drive = choice.ours().find(|d| is_it(&d.path))?;
    drive_lists::get(app, &drive.id).ok().flatten()
}
