//! Prune versions: the versions of a file, or the snapshots that hold a folder, with what removing each gives
//! back, and the price of ticking several.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use axum::http::StatusCode;
use kopialens_index::browse::per_source;
use kopialens_index::column::NONE;
use kopialens_index::history::IdTexts;
use kopialens_index::holding::{Held, names_below};
use kopialens_index::index::Index;
use kopialens_index::outliers::outliers;
use kopialens_index::panel::Whole;
use kopialens_index::prune::{Part, Plan};
use kopialens_index::scope::Scope;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::free;
use crate::listing::{Listing, Snapshot, in_index};
use crate::refusal::Refusal;
use crate::snapshots::{Holder, holding, sources_with_file};
use crate::{Answer, Shared, sent, times};

const KEPT_PLANS: usize = 8;
/// Older plans go when all of them take more than this. The one shown last always stays.
const ROOM_FOR_PLANS: usize = 32 << 20;

/// Old versions of big files that would give back the most.
pub async fn suggestions(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let limit = q.count("limit", 100).min(1000);
    q.checked()?;
    let rows = app
        .ask(&repo, move |index, stop| {
            let mut ids = IdTexts::contents(index)?;
            let mut out = vec![];
            for o in outliers(index, limit, stop)? {
                out.push(json!({
                    "source": index.sources[index.rows.source.get(o.row) as usize].key,
                    "full_path": index.file_path(o.folder, index.rows.name[o.row]),
                    "obj": ids.get(o.object)?,
                    "first": times::plain(o.first),
                    "size": o.size,
                    "versions": o.versions,
                    "frees": o.freed,
                }));
            }
            Ok(out)
        })
        .await?;
    let mut out = json!({"ready": true, "rows": rows});
    free::suggestions(&app, &repo, &mut out);
    sent(out)
}

/// Plans shown lately, so that ticks are priced against what is on screen.
#[derive(Default)]
pub struct Plans(Mutex<VecDeque<(String, Arc<Shown>)>>);

struct Shown {
    repo: String,
    plan: Plan,
    rows: Vec<Row>,
    stored: u64,
}

impl Plans {
    fn keep(&self, token: String, shown: Shown) {
        let mut plans = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        plans.push_back((token, Arc::new(shown)));
        while plans.len() > 1 && (plans.len() > KEPT_PLANS || plans.iter().map(|p| p.1.plan.bytes()).sum::<usize>() > ROOM_FOR_PLANS) {
            plans.pop_front();
        }
    }

    fn get(&self, token: &str) -> Option<Arc<Shown>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|p| p.0 == token).map(|p| p.1.clone())
    }
}

/// What can be ticked: one version with every snapshot that holds it, or one snapshot of a folder.
struct Row {
    object: String,
    size: u64,
    files: Option<u64>,
    /// With each one's source, the oldest first. `true`: the folder is the source's own, so that the snapshot
    /// itself would go.
    snapshots: Vec<(String, Snapshot, bool)>,
}

/// The sources of one user and computer that hold a path, whether it is a folder, and the other sources.
fn holders_of(index: &Index, source: Option<&str>, path: &str) -> (Vec<String>, bool, Vec<String>) {
    let who = |s: &str| s.split(':').next().unwrap_or_default().to_owned();
    let files = sources_with_file(index, path);
    let is_folder = files.is_empty();
    let all: Vec<String> = if is_folder {
        let scope = Scope::path(index, path);
        // The source that takes the most comes first, and decides the computer when none was asked for
        let never = std::sync::atomic::AtomicBool::new(false);
        per_source(index, &scope, &never).unwrap_or_default().into_iter().map(|(s, _)| index.sources[s].key.clone()).collect()
    } else {
        files
    };
    let Some(first) = all.first().cloned() else { return (vec![], is_folder, vec![]) };
    let me = source.map_or_else(|| who(&first), who);
    let (mut mine, mut others): (Vec<String>, Vec<String>) = all.into_iter().partition(|s| who(s) == me);
    if let Some(source) = source.filter(|s| !is_folder && !mine.iter().any(|m| m == s)) {
        mine.push(source.to_owned());
    }
    mine.sort_unstable();
    others.sort_unstable();
    (mine, is_folder, others)
}

fn part(source: u32, held: Held) -> (u32, Part) {
    match held {
        Held::Folder { folder, .. } => (source, Part::Folder(folder)),
        Held::File { object, .. } => (source, Part::File(object)),
    }
}

pub async fn plan(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, path, source) = (b.needed("repo"), b.needed("full_path"), b.text("source"));
    b.checked()?;
    if path.is_empty() {
        return Err(Refusal::bad("full_path is required"));
    }
    let listing = app.listing(&repo)?;
    let index = app.indexes.get(&repo).await?;
    let target = path.clone();
    let made = tokio::task::spawn_blocking(move || work_out(&index, &listing, source.as_deref(), &target)).await.map_err(|e| Refusal::failed(e.to_string()))??;
    let Some(made) = made else { return sent(json!({"found": false})) };
    let token = app.new_token(32);
    let alone = made.plan.alone();
    let stored = made.plan.stored();
    let rows: Vec<Value> = made
        .rows
        .iter()
        .zip(&alone)
        .enumerate()
        .map(|(i, (r, frees))| {
            let retention: BTreeSet<&String> = r.snapshots.iter().flat_map(|s| &s.1.retention).collect();
            json!({
                "id": i,
                "obj": r.object,
                "size": r.size,
                "files": r.files,
                "frees": frees,
                "first": r.snapshots[0].1.start,
                "last": r.snapshots[r.snapshots.len() - 1].1.start,
                "pinned": r.snapshots.iter().any(|s| s.1.is_pinned()),
                "retention": retention,
                "elsewhere": made.elsewhere[i],
                "whole_snapshot": r.snapshots.iter().any(|s| s.2),
                "unreadable": false,
                "since_index": false,
                "snapshots": r.snapshots.iter().map(|(source, s, _)| json!({"id": s.id, "source": source, "start_time": s.start, "pinned": s.is_pinned()})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut answer = json!({
        "found": true, "token": token, "kind": if made.is_folder { "folder" } else { "file" }, "full_path": path,
        "holders": made.holders, "other_machines": made.others, "stored": stored, "unknown": made.plan.unknown, "rows": rows,
    });
    free::prune_plan(&app, &repo, &mut answer);
    app.plans.keep(token, Shown { repo, plan: made.plan, rows: made.rows, stored });
    sent(answer)
}

struct Made {
    is_folder: bool,
    holders: Vec<String>,
    others: Vec<String>,
    rows: Vec<Row>,
    elsewhere: Vec<bool>,
    plan: Plan,
}

fn work_out(index: &Index, listing: &Listing, source: Option<&str>, path: &str) -> Result<Option<Made>, Refusal> {
    let (holders, is_folder, others) = holders_of(index, source, path);
    if holders.is_empty() {
        return Ok(None);
    }
    // Every snapshot that holds it, with what stands there
    let mut found: Vec<(String, Holder, bool)> = vec![];
    for holder in &holders {
        let s = index.find_source(holder);
        let is_own = is_folder && s.is_some_and(|s| names_below(&index.sources[s], path).is_some_and(|n| n.is_empty()));
        if is_own {
            for snapshot in listing.get(holder).unwrap_or_default().iter().filter(|s| s.root.is_some()) {
                let folder = index.snapshots.root[in_index(index, holder, &snapshot.id)?];
                if folder == NONE {
                    return Err(Refusal::NotOurs);
                }
                let about = kopialens_index::history::Summaries::new(index)?.of(folder)?;
                let held = Held::Folder { entry: 0, folder };
                let object = snapshot.root.clone().unwrap_or_default();
                found.push((holder.clone(), Holder { snapshot: snapshot.clone(), held, object, size: about.size.max(0) as u64, files: about.files.max(0) as u64 }, true));
            }
            continue;
        }
        let held = holding(index, listing, holder, path)?.into_iter().filter(|h| match h.held {
            Held::Folder { .. } => is_folder,
            Held::File { .. } => !is_folder,
        });
        found.extend(held.map(|h| (holder.clone(), h, false)));
    }
    if found.is_empty() {
        return Ok(None);
    }
    let number = |source: &str| index.find_source(source).unwrap_or_default() as u32;
    found.sort_by(|a, b| (&a.1.snapshot.start, &a.1.snapshot.id).cmp(&(&b.1.snapshot.start, &b.1.snapshot.id)));
    let (mut rows, mut parts): (Vec<Row>, Vec<Vec<(u32, Part)>>) = (vec![], vec![]);
    let mut place: HashMap<String, usize> = HashMap::new();
    for (source, h, is_own) in found {
        let what = part(number(&source), h.held);
        let known = if is_folder { None } else { place.get(&h.object).copied() };
        match known {
            Some(i) => {
                rows[i].snapshots.push((source, h.snapshot, is_own));
                if !parts[i].contains(&what) {
                    parts[i].push(what);
                }
            }
            None => {
                place.insert(h.object.clone(), rows.len());
                rows.push(Row { object: h.object, size: h.size, files: is_folder.then_some(h.files), snapshots: vec![(source, h.snapshot, is_own)] });
                parts.push(vec![what]);
            }
        }
    }
    let inside: Vec<bool> = index.sources.iter().map(|s| holders.contains(&s.key)).collect();
    let scope = if is_folder { Scope::path(index, path) } else { exactly(index, path) };
    let plan = Plan::new(index, &parts, &scope, &inside)?;
    let elsewhere = parts.iter().map(|p| p.iter().any(|(_, part)| matches!(part, Part::File(o) if plan.is_elsewhere(*o)))).collect();
    Ok(Some(Made { is_folder, holders, others, rows, elsewhere, plan }))
}

/// The one file at a path, as it is written.
fn exactly(index: &Index, path: &str) -> Scope {
    let mut scope = Scope::path(index, path);
    let wanted: HashSet<Whole> = index.find_rows(path).map(|r| kopialens_index::panel::whole(index, r)).collect();
    scope.areas.retain(|a| wanted.iter().any(|w| a.folders.contains(&w.0)));
    scope
}

/// What removing the ticked rows gives back, and what would run.
pub async fn price(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let token = b.needed("token");
    let ticked: BTreeSet<usize> = b.value["remove"].as_array().map(|r| r.iter().filter_map(Value::as_u64).map(|n| n as usize).collect()).unwrap_or_default();
    b.checked()?;
    let Some(shown) = app.plans.get(&token) else { return Err(Refusal::Said(StatusCode::GONE, "This plan is out of date. Open Prune versions again.".into())) };
    let ticked: Vec<usize> = ticked.into_iter().filter(|i| *i < shown.rows.len()).collect();
    let frees = shown.plan.freed(&ticked);
    // One entry per object with exactly the snapshots it goes from; whole snapshots are deleted instead
    let mut order: Vec<Option<String>> = vec![];
    let mut ids: HashMap<Option<String>, Vec<String>> = HashMap::new();
    for i in &ticked {
        for (_, s, is_own) in &shown.rows[*i].snapshots {
            let key = (!is_own).then(|| shown.rows[*i].object.clone());
            if !ids.contains_key(&key) {
                order.push(key.clone());
            }
            ids.entry(key).or_default().push(s.id.clone());
        }
    }
    let commands: Vec<Value> = order.iter().map(|o| json!({"obj": o, "snapshot_ids": ids[o]})).collect();
    tracing::debug!("priced {} row(s) of a plan in repository {}", ticked.len(), shown.repo);
    let mut out = json!({
        "frees": frees, "unknown": shown.plan.unknown, "uncertain": false, "remove": ticked.len(), "keep": shown.rows.len() - ticked.len(),
        "stays": shown.stored - frees, "snapshots": ticked.iter().map(|i| shown.rows[*i].snapshots.len()).sum::<usize>(), "commands": commands,
    });
    free::prune_price(&app, &shown.repo, &mut out);
    sent(out)
}
