//! Snapshots: the list with each one's figures, what is in them, which of them hold a path, and what
//! deleting some gives back.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;

use kopialens_index::browse::{Listed, What, largest_new, listing, only_in, time_of};
use kopialens_index::column::NONE;
use kopialens_index::history::IdTexts;
use kopialens_index::holding::{Finder, Held, about_folder, names_below};
use kopialens_index::index::Index;
use kopialens_index::reach::{Figures, Reached, given};
use kopialens_index::source::{Source, separator_of};
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::free;
use crate::kopia;
use crate::listing::{Listing, Snapshot, in_index};
use crate::panels::check_kopia;
use crate::refusal::Refusal;
use crate::retention::{KEEPS_ALL, Policy, kept};
use crate::{Answer, App, Shared, sent, times};

const GB: f64 = 1_000_000_000.0;
/// Paths whose backups are looked up in every snapshot in one go.
const PATHS_LOOKED_UP: usize = 25;
const FOLDERS_COUNTED: usize = 100;

/// Each source's snapshots that are both listed and in the index, the newest first.
pub fn listed_in(index: &Index, listing: &Listing, sources: &[String]) -> Vec<(usize, Vec<usize>)> {
    let of = |key: &String| {
        let s = index.find_source(key)?;
        let listed: HashSet<&str> = listing.get(key)?.iter().map(|s| s.id.as_str()).collect();
        Some((s, index.snapshots.of(s).filter(|i| listed.contains(index.snapshots.id[*i].as_str())).collect()))
    };
    sources.iter().filter_map(of).collect()
}

/// Each source's listed snapshots by id, with their figures. Those the index doesn't know have none.
fn figures_of(index: &Index, listing: &Listing, sources: &[String]) -> Result<Vec<HashMap<String, Figures>>, Refusal> {
    let lists = listed_in(index, listing, sources);
    let figures = index.figures(&lists)?;
    let ids = |list: &[usize]| list.iter().map(|i| index.snapshots.id[*i].clone()).collect::<Vec<_>>();
    let mut by_source: HashMap<usize, HashMap<String, Figures>> =
        lists.iter().zip(figures).map(|((s, list), f)| (*s, ids(list).into_iter().zip(f.snapshots.iter().copied()).collect())).collect();
    Ok(sources.iter().map(|key| index.find_source(key).and_then(|s| by_source.remove(&s)).unwrap_or_default()).collect())
}

/// Bytes everything a source's snapshots hold takes, for every source.
pub fn packed_by_source(index: &Index, listing: &Listing) -> Result<HashMap<String, u64>, Refusal> {
    let keys: Vec<String> = listing.keys().into_iter().map(str::to_owned).collect();
    let lists = listed_in(index, listing, &keys);
    let figures = index.figures(&lists)?;
    Ok(lists.iter().zip(figures).map(|((s, _), f)| (index.sources[*s].key.clone(), f.packed)).collect())
}

/// Two decimals, as a number.
fn two_decimals(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

fn line(app: &App, source: &str, s: &Snapshot, figures: Option<&Figures>, with_ids: bool) -> Value {
    let packed = figures.map_or(0, |f| f.packed);
    let mut out = json!({
        "id": s.id,
        "source": source,
        "start_time": s.start,
        "end_time": s.end,
        "logical": s.size,
        "files": s.files,
        "dirs": s.dirs,
        "pins": s.pins,
        "retention": s.retention,
        "description": s.description,
        // Equal for equal snapshots, and says nothing else
        "same": s.root.as_ref().map(|r| format!("{:012x}", app.disguise.hash_one(r) >> 16)),
        "physical": (packed > 0).then_some(packed),
        "accum": (packed > 0).then(|| two_decimals(s.size as f64 / packed as f64)),
        "churn": figures.map(|f| f.brought_in),
        "reclaimable": figures.map(|f| f.only_here),
    });
    if with_ids {
        out["root"] = json!(s.root);
    }
    out
}

pub async fn snapshots(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let source = q.text("source");
    let place = q.text("source_index").map(|_| q.whole("source_index", 0));
    q.checked()?;
    let listing = app.listing(&repo)?;
    let everywhere = source.as_deref() == Some("*ALL*");
    let keys: Vec<String> = if everywhere {
        listing.keys().into_iter().map(str::to_owned).collect()
    } else if let Some(place) = place {
        let keys = listing.keys();
        vec![usize::try_from(place).ok().and_then(|p| keys.get(p)).ok_or_else(|| Refusal::bad("list index out of range"))?.to_string()]
    } else {
        let source = source.ok_or_else(|| Refusal::bad("need source or source_index"))?;
        vec![listing.resolve(&source).map_err(Refusal::bad)?.to_owned()]
    };
    let (asks, list) = (keys.clone(), listing.clone());
    let figures = app.ask(&repo, move |index, _| figures_of(index, &list, &asks)).await;
    // Before the first index the list still shows, without the figures
    let figures = match figures {
        Err(Refusal::Index(kopialens_index::Error::NoIndex)) => vec![HashMap::new(); keys.len()],
        other => other?,
    };
    let with_ids = !free::hides_ids(&app, &repo);
    let mut lines = vec![];
    let (mut analyzed, mut fresh) = (false, true);
    for (key, figures) in keys.iter().zip(&figures) {
        analyzed |= !figures.is_empty();
        for s in listing.get(key).unwrap_or_default() {
            fresh &= figures.is_empty() || figures.contains_key(&s.id);
            lines.push(line(&app, key, s, figures.get(&s.id), with_ids));
        }
    }
    if everywhere {
        return sent(json!({"source": "*ALL*", "snapshots": lines, "analyzed": analyzed, "analysis_fresh": fresh, "analyzing": false, "all_sources": true}));
    }
    sent(json!({"source": keys[0], "snapshots": lines, "analyzed": analyzed, "analysis_fresh": analyzed && fresh, "analyzing": false}))
}

/// The figures of every snapshot are worked out with each answer, so there is nothing to start any more. The page may
/// still ask for it, and finds it done.
pub async fn analyze(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, source) = (q.needed("repo"), q.text("source"));
    q.checked()?;
    let source = source.ok_or_else(|| Refusal::bad("source is required"))?;
    let listing = app.listing(&repo)?;
    sent(json!({"started": true, "source": listing.resolve(&source).map_err(Refusal::bad)?}))
}

pub async fn analyze_all(_: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    sent(json!({"started": true, "repo": repo}))
}

pub async fn analysis(_: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    sent(json!({"repo": repo, "analyzing_all": false, "last_run": null}))
}

/// One folder of one snapshot.
pub async fn browse(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, source, id) = (q.needed("repo"), q.needed("source"), q.needed("snapshot_id"));
    let path = q.text_or("path", "");
    q.checked()?;
    let list = app.listing(&repo)?;
    let Some(snapshot) = list.get(&source).and_then(|s| s.iter().find(|s| s.id == id)).cloned() else { return Err(Refusal::missing("That snapshot no longer exists.")) };
    let rules = app.repos.list().rules.clone();
    let from = Source::new(&source, &rules);
    let separator = from.separator;
    let root = from.root.trim_end_matches(separator).to_owned();
    let asked_for = if path.is_empty() { &root } else { &path };
    let full = Some(asked_for.trim_end_matches(separator)).filter(|p| !p.is_empty()).unwrap_or(&root).to_owned();
    let names: Vec<String> = names_below(&from, &full).ok_or_else(|| Refusal::bad("That folder is not inside this snapshot's source."))?.into_iter().map(str::to_owned).collect();

    let mut crumbs = vec![json!({"name": if root.is_empty() { separator.to_string() } else { root.clone() }, "path": root})];
    let mut at = root.clone();
    for name in &names {
        at.push(separator);
        at.push_str(name);
        crumbs.push(json!({"name": name, "path": at}));
    }
    let (key, folder) = (source.clone(), full.clone());
    let entries = app
        .ask(&repo, move |index, _| {
            let mut at = index.snapshots.root[in_index(index, &key, &id)?];
            let mut finder = Finder::new(index)?;
            for name in &names {
                match finder.find(&[at], &[name], !from.case_sensitive)?[0] {
                    Some(Held::Folder { folder, .. }) => at = folder,
                    _ => return Err(Refusal::missing(format!("{name} is not a folder in this snapshot."))),
                }
            }
            if at == NONE {
                return Err(Refusal::NotOurs);
            }
            let mut lines: Vec<(bool, String, Value)> = vec![];
            for Listed { name, time, what, .. } in listing(index, at)? {
                let name = index.names.get(name);
                let (kind, size, files) = match what {
                    What::Folder { summary, .. } => ("d", summary.size.max(0) as u64, Some(summary.files.max(0) as u64)),
                    What::File { object, is_link } => (if is_link { "s" } else { "f" }, index.contents.size.get(object as usize), None),
                };
                let full = format!("{folder}{separator}{name}");
                lines.push((
                    kind != "d",
                    name.to_lowercase(),
                    json!({"name": name, "type": kind, "size": size, "files": files, "mtime": time_of(time).map(times::kopia).unwrap_or_default(), "full_path": full}),
                ));
            }
            lines.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
            Ok(lines.into_iter().map(|l| l.2).collect::<Vec<_>>())
        })
        .await?;
    sent(json!({"source": source, "snapshot_id": snapshot.id, "start_time": snapshot.start, "path": full, "crumbs": crumbs, "entries": entries}))
}

/// What deleting some snapshots together gives back: what only they hold.
pub async fn set_reclaim(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let ids: HashSet<String> = b.texts("snapshot_ids").into_iter().collect();
    b.checked()?;
    if ids.is_empty() {
        return Err(Refusal::bad("snapshot_ids is empty"));
    }
    let listing = app.listing(&repo)?;
    let mut affected: Vec<String> = listing.sources.iter().filter(|(_, s)| s.iter().any(|s| ids.contains(&s.id))).map(|(k, _)| k.clone()).collect();
    affected.sort_unstable();
    if affected.is_empty() {
        return sent(json!({"reclaim": 0, "reclaim_gb": 0.0, "delete_snapshots": 0, "sources": [], "exact": true}));
    }
    let asks = affected.clone();
    let (freed, deleted, stay) = app
        .ask(&repo, move |index, _| {
            let (mut deleted, mut stay) = (vec![], vec![]);
            for source in &asks {
                for s in listing.get(source).unwrap_or_default() {
                    (if ids.contains(&s.id) { &mut deleted } else { &mut stay }).push(in_index(index, source, &s.id)?);
                }
            }
            let most = asks.len() as u32;
            let (gone, left) = (Reached::by(index, &deleted)?, Reached::by(index, &stay)?);
            Ok((given(index, &gone, Some(&left), |sources| sources <= most)?.freed, deleted.len(), stay.len()))
        })
        .await?;
    sent(json!({"reclaim": freed, "reclaim_gb": freed as f64 / GB, "delete_snapshots": deleted, "kept_snapshots": stay, "sources": affected, "exact": affected.len() == 1}))
}

/// The largest files that came with some snapshots, or, exactly, those that go with a single one.
pub async fn delete_preview(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let ids: Vec<String> = q.text_or("ids", "").split(',').filter(|i| !i.is_empty()).map(str::to_owned).collect();
    let precise = q.yes("precise");
    let limit = q.count("limit", 60);
    q.checked()?;
    if precise && let [id] = ids.as_slice() {
        let listing = app.listing(&repo)?;
        let of = listing.sources.iter().find(|(_, s)| s.iter().any(|s| s.id == *id)).map(|(k, _)| k.clone());
        if let Some(source) = of {
            let id = id.clone();
            let files = app
                .ask(&repo, move |index, _| {
                    let one = in_index(index, &source, &id)?;
                    let others = listing.get(&source).unwrap_or_default().iter().filter(|s| s.id != id && s.root.is_some());
                    let others = others.map(|s| in_index(index, &source, &s.id)).collect::<Result<Vec<_>, _>>()?;
                    Ok(only_in(index, one, &others, limit)?.into_iter().map(|(path, size)| json!({"full_path": path, "size": size})).collect::<Vec<_>>())
                })
                .await?;
            return sent(json!({"files": files, "precise": true, "exact": true}));
        }
    }
    let files = app
        .ask(&repo, move |index, stop| {
            let mut wanted = vec![false; index.snapshots.id.len()];
            let mut any = false;
            for (i, id) in index.snapshots.id.iter().enumerate() {
                wanted[i] = ids.contains(id);
                any |= wanted[i];
            }
            if !any {
                return Ok(vec![]);
            }
            let found = largest_new(index, &wanted, precise, limit, stop)?;
            Ok(found.into_iter().map(|f| json!({"full_path": index.file_path(f.folder, f.name), "source": index.sources[f.source as usize].key, "size": f.size})).collect())
        })
        .await?;
    sent(json!({"files": files, "precise": precise, "exact": false}))
}

/// What a retention policy would keep and delete of one source's snapshots.
pub async fn simulate(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let source = b.text("source");
    let policy = Policy::asked(&mut b);
    b.checked()?;
    let Some(source) = source else { return simulate_all(app, &repo, policy).await };
    let listing = app.listing(&repo)?;
    let source = listing.resolve(&source).map_err(Refusal::failed)?.to_owned();
    let all = listing.get(&source).unwrap_or_default().to_vec();
    let keep = kept(&all, &policy);
    let (key, ids, snapshots, list) = (source.clone(), keep.ids.clone(), all.clone(), listing.clone());
    let (given, alone) = app
        .ask(&repo, move |index, _| {
            let (mut stay, mut gone) = (vec![], vec![]);
            for s in &snapshots {
                (if ids.contains(&s.id) { &mut stay } else { &mut gone }).push(in_index(index, &key, &s.id)?);
            }
            let (left, deleted) = (Reached::by(index, &stay)?, Reached::by(index, &gone)?);
            Ok((given(index, &deleted, Some(&left), |sources| sources == 1)?, figures_of(index, &list, std::slice::from_ref(&key))?.remove(0)))
        })
        .await?;
    let none: Vec<String> = vec![];
    let rows: Vec<Value> = all
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "start_time": s.start,
                "kept": keep.ids.contains(&s.id),
                "reasons": keep.reasons.get(&s.id).unwrap_or(&none),
                "frees": alone.get(&s.id).map(|f| f.only_here),
                "pins": if s.pins.is_null() { json!([]) } else { s.pins.clone() },
                "description": s.description,
            })
        })
        .collect();
    let gone: Vec<&str> = all.iter().filter(|s| !keep.ids.contains(&s.id)).map(|s| s.id.as_str()).collect();
    sent(json!({
        "source": source,
        "snapshots": rows,
        "frees_ready": all.iter().all(|s| alone.contains_key(&s.id)),
        "policy": policy,
        "total_snapshots": all.len(),
        "keep_snapshots": all.len() - gone.len(),
        "delete_snapshots": gone.len(),
        "reclaim": given.freed,
        "reclaim_gb": given.freed as f64 / GB,
        "pinned_by_other_sources": given.held_elsewhere,
        "pinned_by_other_sources_gb": given.held_elsewhere as f64 / GB,
        "delete_ids": gone,
        "reasons": keep.reasons,
        "note": policy.keeps_all().then_some(KEEPS_ALL),
    }))
}

pub async fn simulate_every_source(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let policy = Policy::asked(&mut b);
    b.checked()?;
    simulate_all(app, &repo, policy).await
}

/// The same policy for every source at once. Together they give back more than each alone: contents that
/// several sources share go when all of them let go.
async fn simulate_all(app: Shared, repo: &str, policy: Policy) -> Answer {
    let listing = app.listing(repo)?;
    let (mut rows, combined) = app
        .ask(repo, move |index, stop| {
            let (mut rows, mut all_gone, mut all_stay) = (vec![], vec![], vec![]);
            for (key, snapshots) in &listing.sources {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(Refusal::Index(kopialens_index::Error::Cancelled));
                }
                let keep = kept(snapshots, &policy);
                let (mut stay, mut gone) = (vec![], vec![]);
                for s in snapshots.iter().filter(|s| s.root.is_some()) {
                    (if keep.ids.contains(&s.id) { &mut stay } else { &mut gone }).push(in_index(index, key, &s.id)?);
                }
                let freed = if gone.is_empty() { 0 } else { given(index, &Reached::by(index, &gone)?, Some(&Reached::by(index, &stay)?), |sources| sources == 1)?.freed };
                rows.push((
                    freed,
                    json!({
                        "source": key,
                        "total_snapshots": snapshots.len(),
                        "keep_snapshots": keep.ids.len(),
                        "delete_snapshots": snapshots.len() - keep.ids.len(),
                        "reclaim": freed,
                        "reclaim_gb": freed as f64 / GB,
                        "pins": snapshots.iter().filter(|s| s.is_pinned()).count(),
                    }),
                ));
                all_stay.append(&mut stay);
                all_gone.append(&mut gone);
            }
            let combined = if all_gone.is_empty() { 0 } else { given(index, &Reached::by(index, &all_gone)?, Some(&Reached::by(index, &all_stay)?), |_| true)?.freed };
            Ok((rows, combined))
        })
        .await?;
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1["source"].as_str().cmp(&b.1["source"].as_str())));
    let alone: u64 = rows.iter().map(|r| r.0).sum();
    let shared = combined as i64 - alone as i64;
    sent(json!({
        "rows": rows.into_iter().map(|r| r.1).collect::<Vec<_>>(),
        "combined_reclaim": combined,
        "combined_reclaim_gb": combined as f64 / GB,
        "sum_per_source": alone,
        "shared_between_sources": shared,
        "shared_between_sources_gb": shared as f64 / GB,
        "policy": policy,
        "cached": false,
        "computed_at": app.now(),
        "note": policy.keeps_all().then_some(KEEPS_ALL),
    }))
}

/// How our own reading of a source's retention compares with the reasons kopia gives itself.
pub async fn validate(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let Some(source) = q.text("source") else { return Err(Refusal::bad("source is required")) };
    let listing = app.listing(&repo)?;
    let source = listing.resolve(&source).map_err(Refusal::failed)?;
    let snapshots = listing.get(source).unwrap_or_default();
    let policies = crate::policies::applied_to_all(&app, &repo)?;
    let policy = policies.get(source).map(crate::policy::all_counts).unwrap_or_default();
    let ours = kept(snapshots, &policy).ids;
    let theirs: HashSet<String> = snapshots.iter().filter(|s| !s.retention.is_empty() || s.is_pinned()).map(|s| s.id.clone()).collect();
    let only = |a: &HashSet<String>, b: &HashSet<String>| {
        let mut out: Vec<String> = a.difference(b).cloned().collect();
        out.sort_unstable();
        out
    };
    let (only_ours, only_theirs) = (only(&ours, &theirs), only(&theirs, &ours));
    sent(json!({
        "source": source,
        "ok": only_ours.is_empty() && only_theirs.is_empty() && !theirs.is_empty(),
        "policy": policy,
        "snapshots": snapshots.len(),
        "replica_keeps": ours.len(),
        "kopia_keeps": theirs.len(),
        "agree": ours.intersection(&theirs).count(),
        "replica_only": only_ours,
        "kopia_only": only_theirs,
    }))
}

/// The command that shows what changed between two snapshots.
pub async fn difference(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let run = q.yes("run");
    q.checked()?;
    let (Some(a), Some(b)) = (q.text("id1"), q.text("id2")) else { return Err(Refusal::bad("id1 and id2 are required")) };
    if run {
        return Err(Refusal::NotOurs);
    }
    sent(json!({"command": kopia::as_text(&[kopia::diff(&app.repo(&repo)?, &a, &b)?])}))
}

/// A path in a snapshot that holds it.
#[derive(Clone, Debug)]
pub struct Holder {
    pub snapshot: Snapshot,
    pub held: Held,
    /// kopia's id of the file or folder object.
    pub object: String,
    pub size: u64,
    pub files: u64,
}

/// Every snapshot of a source that holds a path, the newest first.
pub fn holding(index: &Index, listing: &Listing, source: &str, path: &str) -> Result<Vec<Holder>, Refusal> {
    let snapshots = listing.get(source).unwrap_or_default();
    let Some(s) = index.find_source(source) else { return if snapshots.is_empty() { Ok(vec![]) } else { Err(Refusal::NotOurs) } };
    let of = &index.sources[s];
    let Some(names) = names_below(of, path).filter(|n| !n.is_empty()) else { return Ok(vec![]) };
    let listed: Vec<&Snapshot> = snapshots.iter().filter(|s| s.root.is_some()).collect();
    let roots = listed.iter().map(|s| Ok(index.snapshots.root[in_index(index, source, &s.id)?])).collect::<Result<Vec<u32>, Refusal>>()?;
    let found = Finder::new(index)?.find(&roots, &names, !of.case_sensitive)?;
    let (mut contents, mut folders) = (IdTexts::contents(index)?, IdTexts::folders(index)?);
    let mut known: HashMap<(bool, u32), (String, u64, u64)> = HashMap::new();
    let mut out = vec![];
    for (snapshot, held) in listed.into_iter().zip(found) {
        let Some(held) = held else { continue };
        let key = match held {
            Held::Folder { folder, .. } => (true, folder),
            Held::File { object, .. } => (false, object),
        };
        let (object, size, files) = match known.get(&key) {
            Some(k) => k.clone(),
            None => {
                let about = match held {
                    Held::Folder { folder: NONE, .. } => return Err(Refusal::NotOurs),
                    Held::Folder { entry, folder } => {
                        let (summary, _) = about_folder(index, entry, folder)?;
                        (folders.get(folder)?, summary.size.max(0) as u64, summary.files.max(0) as u64)
                    }
                    Held::File { object, .. } => (contents.get(object)?, index.contents.size.get(object as usize), 0),
                };
                known.insert(key, about.clone());
                about
            }
        };
        out.push(Holder { snapshot: snapshot.clone(), held, object, size, files });
    }
    out.sort_by(|a, b| (&b.snapshot.start, &b.snapshot.id).cmp(&(&a.snapshot.start, &a.snapshot.id)));
    Ok(out)
}

/// The sources that hold a file at exactly this path, in alphabetical order.
pub fn sources_with_file(index: &Index, path: &str) -> Vec<String> {
    let mut out: Vec<String> = index.find_rows(path).map(|r| index.sources[index.rows.source.get(r) as usize].key.clone()).collect();
    out.sort_unstable();
    out
}

/// Sources whose folder is this one or above it.
fn covering(listing: &Listing, rules: &HashMap<String, kopialens_index::source::PathRules>, path: &str) -> Vec<String> {
    let folder = path.trim_end_matches(separator_of(path));
    let mut out: Vec<String> = listing.sources.iter().filter(|(key, _)| names_below_whole(&Source::new(key, rules), folder)).map(|(k, _)| k.clone()).collect();
    out.sort_unstable();
    out
}

/// Whether a folder is a source's own or lies in it. Unlike [`names_below`] it doesn't take `C:\Users2` for
/// a folder in `C:\Users`.
fn names_below_whole(source: &Source, folder: &str) -> bool {
    let root = source.root.trim_end_matches(source.separator);
    let fold = |t: &str| if source.case_sensitive { t.to_owned() } else { t.to_lowercase() };
    let (folder, root) = (fold(folder), fold(root));
    folder == root || folder.strip_prefix(&root).is_some_and(|rest| rest.starts_with(source.separator))
}

/// Which backups hold each of these paths.
pub async fn holders(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let mut seen = HashSet::new();
    let paths: Vec<String> = b.texts("full_paths").into_iter().filter(|p| !p.is_empty() && seen.insert(p.clone())).collect();
    let (detail, folders) = (b.yes("detail"), b.yes("folders"));
    b.checked()?;
    if paths.is_empty() || detail && paths.len() > PATHS_LOOKED_UP {
        let empty: BTreeMap<&String, [u8; 0]> = paths.iter().map(|p| (p, [])).collect();
        return sent(json!({"paths": empty, "capped": !paths.is_empty()}));
    }
    let (listing, rules) = (app.listing(&repo)?, app.repos.list().rules.clone());
    let out = app
        .ask(&repo, move |index, _| {
            let mut out = serde_json::Map::new();
            for path in paths {
                let mut sources = sources_with_file(index, &path);
                let is_folder = folders && sources.is_empty();
                if is_folder {
                    sources = covering(&listing, &rules, &path);
                }
                let mut lines = vec![];
                for source in sources {
                    if !detail {
                        lines.push(json!({"source": source}));
                        continue;
                    }
                    let is_own = is_folder && index.find_source(&source).is_some_and(|s| names_below(&index.sources[s], &path).is_some_and(|n| n.is_empty()));
                    let (count, latest) = if is_own {
                        let all = listing.get(&source).unwrap_or_default();
                        (all.len(), all.iter().map(|s| s.start.clone()).max())
                    } else {
                        let held = holding(index, &listing, &source, &path)?;
                        (held.len(), held.first().map(|h| h.snapshot.start.clone()))
                    };
                    if !is_folder || count > 0 {
                        lines.push(json!({"source": source, "snapshots": count, "latest": latest}));
                    }
                }
                out.insert(path, Value::Array(lines));
            }
            Ok(out)
        })
        .await?;
    sent(json!({"paths": out, "capped": false}))
}

/// Every snapshot that holds a file, with the commands that would delete them.
pub async fn purge_plan(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let (Some(source), Some(path)) = (q.text("source"), q.text("full_path")) else { return Err(Refusal::bad("source and full_path are required")) };
    let listing = app.listing(&repo)?;
    let (key, file) = (source.clone(), path.clone());
    let held = app.ask(&repo, move |index, _| holding(index, &listing, &key, &file)).await?;
    let ids: Vec<String> = held.iter().map(|h| h.snapshot.id.clone()).collect();
    let items: Vec<Value> =
        held.iter().map(|h| json!({"id": h.snapshot.id, "retention": h.snapshot.retention, "pinned": h.snapshot.is_pinned(), "start_time": h.snapshot.start})).collect();
    let commands = kopia::delete_snapshots(&app.repo(&repo)?, &ids, false)?;
    let mut out = json!({"repo": repo, "source": source, "full_path": path, "snapshot_ids": ids, "items": items, "commands": commands, "executes": false});
    free::purge_plan(&app, &repo, &mut out);
    sent(out)
}

/// How many different states a folder was in: how many versions, in how many snapshots, of how many sources.
fn states(index: &Index, listing: &Listing, path: &str, only: Option<&str>) -> Result<(usize, usize, usize), Refusal> {
    let mut different: HashSet<(bool, u32)> = HashSet::new();
    let (mut held, mut used) = (0, 0);
    for (key, snapshots) in listing.sources.iter().filter(|(k, s)| !s.is_empty() && only.is_none_or(|o| o == k)) {
        let Some(s) = index.find_source(key) else { continue };
        let of = &index.sources[s];
        let Some(names) = names_below(of, path) else { continue };
        used += 1;
        let listed: Vec<&Snapshot> = snapshots.iter().filter(|s| s.root.is_some()).collect();
        let roots = listed.iter().map(|s| Ok(index.snapshots.root[in_index(index, key, &s.id)?])).collect::<Result<Vec<u32>, Refusal>>()?;
        let found: Vec<Option<(bool, u32)>> = if names.is_empty() {
            roots.iter().map(|r| Some((true, *r))).collect()
        } else {
            let what = |h: Held| match h {
                Held::Folder { folder, .. } => (true, folder),
                Held::File { object, .. } => (false, object),
            };
            Finder::new(index)?.find(&roots, &names, !of.case_sensitive)?.into_iter().map(|h| h.map(what)).collect()
        };
        held += found.iter().flatten().count();
        different.extend(found.into_iter().flatten());
    }
    Ok((different.len(), held, used))
}

pub async fn folder_versions(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    check_kopia(&app, &repo)?;
    let Some(prefix) = q.text("prefix") else { return Err(Refusal::bad("prefix is required")) };
    let (path, source, listing) = (prefix.clone(), q.text("source"), app.listing(&repo)?);
    let (versions, snapshots, sources) = app.ask(&repo, move |index, _| states(index, &listing, &path, source.as_deref())).await?;
    sent(json!({"prefix": prefix, "folder_versions": versions, "snapshots": snapshots, "sources": sources}))
}

pub async fn versions_of_folders(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let mut seen = HashSet::new();
    let folders: Vec<String> = b.texts("folders").into_iter().filter(|f| !f.is_empty() && seen.insert(f.clone())).take(FOLDERS_COUNTED).collect();
    b.checked()?;
    let listing = app.listing(&repo)?;
    let versions = app
        .ask(&repo, move |index, _| folders.into_iter().map(|f| Ok((f.clone(), states(index, &listing, &f, None)?.0))).collect::<Result<BTreeMap<String, usize>, Refusal>>())
        .await?;
    sent(json!({"versions": versions}))
}
