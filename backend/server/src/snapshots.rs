//! Snapshots: the list with each one's figures, what is in them, which of them hold a path, and what
//! deleting some gives back.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::Arc;

use kopialens_index::browse::{largest_new, only_in};
use kopialens_index::holding::names_below;
use kopialens_index::index::Index;
use kopialens_index::reach::{Figures, Reached, given};
use kopialens_index::source::{PathRules, Source, separator_of};
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::free;
use crate::fresh::{At, Entry, Folder, Reader, Stand, Thing, standing};
use crate::kopia;
use crate::listing::{Listing, Snapshot};
use crate::panels::check_kopia;
use crate::policy::{self, Defined};
use crate::refusal::Refusal;
use crate::retention::{KEEPS_ALL, Tried, kept};
use crate::{Answer, App, Shared, sent, times};

const GB: f64 = 1_000_000_000.0;
/// Paths whose backups are looked up in every snapshot in one go.
const PATHS_LOOKED_UP: usize = 25;
const FOLDERS_COUNTED: usize = 100;

/// Each source's snapshots that are both listed and in the index, the newest first.
pub fn listed_in(index: &Index, listing: &Listing, sources: &[String]) -> Result<Vec<(usize, Vec<usize>)>, Refusal> {
    let mut out = vec![];
    for key in sources {
        let (Some(s), Some(listed)) = (index.find_source(key), listing.get(key)) else { continue };
        let there: HashSet<usize> = standing(index, key, listed)?.into_iter().flatten().filter(|s| s.is_itself).map(|s| s.at).collect();
        out.push((s, index.snapshots.of(s).filter(|i| there.contains(i)).collect()));
    }
    Ok(out)
}

/// What the snapshots list says about one snapshot.
#[derive(Clone, Copy)]
struct Own {
    figures: Figures,
    /// Newer snapshots, which the index doesn't have yet, may share what looks as if only this one held it.
    is_shared: bool,
}

impl Own {
    fn only_here(self) -> Option<u64> {
        (!self.is_shared).then_some(self.figures.only_here)
    }
}

/// Each source's listed snapshots by id, with their figures. Those the index doesn't know have none.
fn figures_of(index: &Index, listing: &Listing, sources: &[String]) -> Result<Vec<HashMap<String, Own>>, Refusal> {
    let lists = listed_in(index, listing, sources)?;
    let figures = index.figures(&lists)?;
    let by_place: HashMap<usize, Figures> = lists.iter().zip(&figures).flat_map(|((_, list), f)| list.iter().copied().zip(f.snapshots.iter().copied())).collect();
    let mut out = vec![];
    for key in sources {
        let listed = listing.get(key).unwrap_or_default();
        let stands = standing(index, key, listed)?;
        let shared: HashSet<usize> = stands.iter().flatten().filter(|s| !s.is_itself).map(|s| s.at).collect();
        let own = |(s, stand): (&Snapshot, Option<Stand>)| {
            let at = stand.filter(|s| s.is_itself)?.at;
            Some((s.id.clone(), Own { figures: *by_place.get(&at)?, is_shared: shared.contains(&at) }))
        };
        out.push(listed.iter().zip(stands).filter_map(own).collect());
    }
    Ok(out)
}

/// Bytes everything a source's snapshots hold takes, for every source.
pub fn packed_by_source(index: &Index, listing: &Listing) -> Result<HashMap<String, u64>, Refusal> {
    let keys: Vec<String> = listing.keys().into_iter().map(str::to_owned).collect();
    let lists = listed_in(index, listing, &keys)?;
    let figures = index.figures(&lists)?;
    Ok(lists.iter().zip(figures).map(|((s, _), f)| (index.sources[*s].key.clone(), f.packed)).collect())
}

/// Two decimals, as a number.
fn two_decimals(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

fn line(app: &App, source: &str, s: &Snapshot, own: Option<&Own>, with_ids: bool) -> Value {
    let packed = own.map_or(0, |o| o.figures.packed);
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
        "stopped": (!s.is_whole()).then_some(&s.incomplete),
        // Equal for equal snapshots, and says nothing else
        "same": s.root.as_ref().map(|r| format!("{:012x}", app.disguise.hash_one(r) >> 16)),
        "physical": (packed > 0).then_some(packed),
        "accum": (packed > 0).then(|| two_decimals(s.size as f64 / packed as f64)),
        "churn": own.map(|o| o.figures.brought_in),
        "reclaimable": own.and_then(|o| o.only_here()),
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
    let (key, folder, mine, of, begins) = (source.clone(), full.clone(), app.clone(), repo.clone(), snapshot.clone());
    let entries = app
        .ask(&repo, move |index, stop| {
            let mut reader = Reader::new(&mine, &of, index, stop)?;
            let mut at = reader.roots(&key, &[&begins])?.remove(0);
            for name in &names {
                match reader.find(&[at], &[name], !from.case_sensitive)?.remove(0) {
                    At::There(Entry { thing: Thing::Folder { at: folder, .. }, .. }) => at = folder,
                    At::Unknown(why) => return Err(Refusal::failed(why)),
                    _ => return Err(Refusal::missing(format!("{name} is not a folder in this snapshot."))),
                }
            }
            let mut lines: Vec<(bool, String, Value)> = vec![];
            for e in reader.entries(&at)? {
                let kind = match e.thing {
                    Thing::Folder { .. } => "d",
                    Thing::File { is_link: true, .. } => "s",
                    Thing::File { .. } => "f",
                };
                let full = format!("{folder}{separator}{}", e.name);
                lines.push((
                    kind != "d",
                    e.name.to_lowercase(),
                    json!({"name": e.name, "type": kind, "size": e.size, "files": e.is_folder().then(|| e.files()), "mtime": e.time.map(times::kopia).unwrap_or_default(), "full_path": full}),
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
        return sent(json!({"reclaim": 0, "reclaim_gb": 0.0, "delete_snapshots": 0, "sources": [], "exact": true, "bare": []}));
    }
    // Folders that lose their last backup that came to its end, or everything
    let bare: Vec<Value> = affected
        .iter()
        .filter_map(|source| {
            let (go, stay): (Vec<&Snapshot>, Vec<&Snapshot>) = listing.get(source)?.iter().partition(|s| ids.contains(&s.id));
            let is_bare = stay.is_empty() || go.iter().any(|s| s.is_whole()) && !stay.iter().any(|s| s.is_whole());
            is_bare.then(|| json!({"source": source, "stopped": stay.len()}))
        })
        .collect();
    let asks = affected.clone();
    let (freed, deleted, stay) = app
        .ask(&repo, move |index, _| {
            let (mut deleted, mut stay) = (vec![], vec![]);
            let mut count = (0, 0);
            for source in &asks {
                let listed = listing.get(source).unwrap_or_default();
                for (s, stand) in listed.iter().zip(standing(index, source, listed)?) {
                    let goes = ids.contains(&s.id);
                    *(if goes { &mut count.0 } else { &mut count.1 }) += 1;
                    (if goes { &mut deleted } else { &mut stay }).extend(stand.map(|s| s.at));
                }
            }
            let most = asks.len() as u32;
            let (gone, left) = (Reached::by(index, &deleted)?, Reached::by(index, &stay)?);
            Ok((given(index, &gone, Some(&left), |sources| sources <= most)?.freed, count.0, count.1))
        })
        .await?;
    sent(
        json!({"reclaim": freed, "reclaim_gb": freed as f64 / GB, "delete_snapshots": deleted, "kept_snapshots": stay, "sources": affected, "exact": affected.len() == 1, "bare": bare}),
    )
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
                    let listed = listing.get(&source).unwrap_or_default();
                    let stands = standing(index, &source, listed)?;
                    let (mut one, mut others) = (None, vec![]);
                    for (s, stand) in listed.iter().zip(&stands) {
                        if s.id == id {
                            one = *stand;
                        } else {
                            others.extend(stand.filter(|s| s.is_itself).map(|s| s.at));
                        }
                    }
                    // Of one since the last run it isn't known yet what only it holds
                    let Some(one) = one.filter(|s| s.is_itself).map(|s| s.at) else { return Ok((vec![], false)) };
                    // Newer ones may hold some of these too
                    let is_exact = !stands.iter().flatten().any(|s| !s.is_itself && s.at == one);
                    let files = only_in(index, one, &others, limit)?.into_iter().map(|(path, size)| json!({"full_path": path, "size": size}));
                    Ok((files.collect::<Vec<_>>(), is_exact))
                })
                .await?;
            return sent(json!({"exact": files.1, "files": files.0, "precise": true}));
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
    let tried = Tried::asked(&mut b);
    b.checked()?;
    let Some(source) = source else { return simulate_all(app, &repo, tried).await };
    let listing = app.listing(&repo)?;
    let source = listing.resolve(&source).map_err(Refusal::failed)?.to_owned();
    let all = listing.get(&source).unwrap_or_default().to_vec();
    let now = policy::applied(&*in_force(&app, &repo).await?, &source, None);
    let base = policy::all_counts(&now.policy);
    let policy = tried.over(base);
    let (keep, kept_now) = (kept(&all, &policy), kept(&all, &base).ids);
    let (key, ids, snapshots, list) = (source.clone(), keep.ids.clone(), all.clone(), listing.clone());
    let (given, alone) = app
        .ask(&repo, move |index, _| {
            let (mut stay, mut gone) = (vec![], vec![]);
            for (s, stand) in snapshots.iter().zip(standing(index, &key, &snapshots)?) {
                (if ids.contains(&s.id) { &mut stay } else { &mut gone }).extend(stand.map(|s| s.at));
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
                "kept_now": kept_now.contains(&s.id),
                "reasons": keep.reasons.get(&s.id).unwrap_or(&none),
                "frees": alone.get(&s.id).and_then(|o| o.only_here()),
                "pins": if s.pins.is_null() { json!([]) } else { s.pins.clone() },
                "description": s.description,
            })
        })
        .collect();
    let gone: Vec<&str> = all.iter().filter(|s| !keep.ids.contains(&s.id)).map(|s| s.id.as_str()).collect();
    sent(json!({
        "source": source,
        "snapshots": rows,
        // Nothing is worked out later: a snapshot without a figure gets one with the next index
        "frees_ready": true,
        "policy": policy,
        "in_force": base,
        "from": policy::counts_from(&now),
        "keep_now": kept_now.len(),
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
    let tried = Tried::asked(&mut b);
    b.checked()?;
    simulate_all(app, &repo, tried).await
}

/// Every policy as it is now, which asks kopia only when nobody has yet.
async fn in_force(app: &Shared, repo: &str) -> Result<Arc<Defined>, Refusal> {
    let (state, repo) = (app.clone(), app.repo(repo)?);
    tokio::task::spawn_blocking(move || crate::policies::defined(&state, &repo)).await.map_err(Refusal::crashed)?
}

/// The snapshots of a source that a policy lets go, and what that gives back by itself. The places of all snapshots in the
/// index go to the two lists, for what several sources give back together.
fn let_go(index: &Index, key: &str, snapshots: &[Snapshot], keep: &HashSet<String>, all_gone: &mut Vec<usize>, all_stay: &mut Vec<usize>) -> Result<u64, Refusal> {
    let (mut stay, mut gone) = (vec![], vec![]);
    for (s, stand) in snapshots.iter().zip(standing(index, key, snapshots)?).filter(|(s, _)| s.root.is_some()) {
        (if keep.contains(&s.id) { &mut stay } else { &mut gone }).extend(stand.map(|s| s.at));
    }
    let freed = if gone.is_empty() { 0 } else { given(index, &Reached::by(index, &gone)?, Some(&Reached::by(index, &stay)?), |sources| sources == 1)?.freed };
    all_stay.append(&mut stay);
    all_gone.append(&mut gone);
    Ok(freed)
}

fn together(index: &Index, gone: &[usize], stay: &[usize]) -> Result<u64, Refusal> {
    if gone.is_empty() { Ok(0) } else { Ok(given(index, &Reached::by(index, gone)?, Some(&Reached::by(index, stay)?), |_| true)?.freed) }
}

/// Snapshots that are named one by one in an answer.
const MOST_NAMED: usize = 5000;

/// What some changes of policies do to the snapshots there are, over every source they reach.
pub async fn retention_effect(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, writes, is_listed) = (b.needed("repo"), b.objects("writes", |w| (w.needed("target"), w.map("fields"))), b.yes("list"));
    b.checked()?;
    let (listing, before) = (app.listing(&repo)?, in_force(&app, &repo).await?);
    let mut after = (*before).clone();
    for (target, fields) in &writes {
        if let Some(other) = fields.keys().find(|f| !f.starts_with("retention.")) {
            return Err(Refusal::bad(format!("only retention can be tried here, not {other}")));
        }
        let key = if target == "global" { policy::GLOBAL } else { target };
        let edited = policy::edited(after.get(key), fields).map_err(Refusal::bad)?;
        after.insert(key.to_owned(), edited);
    }
    let answer = app
        .ask(&repo, move |index, stop| {
            let (mut rows, mut named, mut all_gone, mut all_stay) = (vec![], vec![], vec![], vec![]);
            for (key, snapshots) in &listing.sources {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(Refusal::Index(kopialens_index::Error::Cancelled));
                }
                let of = |defined: &Defined| policy::all_counts(&policy::applied(defined, key, None).policy);
                let (old, new) = (of(&before), of(&after));
                let keep = if old == new { HashSet::new() } else { kept(snapshots, &new).ids };
                if old == new {
                    // It still holds what it shares with the others
                    all_stay.extend(standing(index, key, snapshots)?.into_iter().flatten().map(|s| s.at));
                    continue;
                }
                let freed = let_go(index, key, snapshots, &keep, &mut all_gone, &mut all_stay)?;
                rows.push(json!({
                    "source": key, "total": snapshots.len(), "kept_before": kept(snapshots, &old).ids.len(), "kept_after": keep.len(), "delete": snapshots.len() - keep.len(),
                    "reclaim": freed, "pins": snapshots.iter().filter(|s| s.is_pinned()).count(), "before": old, "after": new,
                }));
                if is_listed {
                    let alone = figures_of(index, &listing, std::slice::from_ref(key))?.remove(0);
                    named.extend(snapshots.iter().filter(|s| !keep.contains(&s.id)).map(|s| {
                        let frees = alone.get(&s.id).and_then(|o| o.only_here());
                        json!({"id": s.id, "source": key, "start_time": s.start, "frees": frees, "description": s.description})
                    }));
                }
            }
            let (count, combined) = (named.len(), together(index, &all_gone, &all_stay)?);
            named.sort_by(|a, b| b["start_time"].as_str().cmp(&a["start_time"].as_str()));
            named.truncate(MOST_NAMED);
            Ok(json!({"rows": rows, "combined_reclaim": combined, "snapshots": is_listed.then_some(named), "is_whole": count <= MOST_NAMED}))
        })
        .await?;
    sent(answer)
}

/// The same counts tried on every source at once, each on top of what is in force there. Together they give back more than
/// each alone: contents that several sources share go when all of them let go.
async fn simulate_all(app: Shared, repo: &str, tried: Tried) -> Answer {
    let (listing, defined) = (app.listing(repo)?, in_force(&app, repo).await?);
    let (mut rows, combined) = app
        .ask(repo, move |index, stop| {
            let (mut rows, mut all_gone, mut all_stay) = (vec![], vec![], vec![]);
            for (key, snapshots) in &listing.sources {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(Refusal::Index(kopialens_index::Error::Cancelled));
                }
                let now = policy::applied(&defined, key, None);
                let base = policy::all_counts(&now.policy);
                let policy = tried.over(base);
                let keep = kept(snapshots, &policy);
                let freed = let_go(index, key, snapshots, &keep.ids, &mut all_gone, &mut all_stay)?;
                rows.push((
                    freed,
                    json!({
                        "source": key,
                        "in_force": base,
                        "from": policy::counts_from(&now),
                        "policy": policy,
                        "keep_now": kept(snapshots, &base).ids.len(),
                        "total_snapshots": snapshots.len(),
                        "keep_snapshots": keep.ids.len(),
                        "delete_snapshots": snapshots.len() - keep.ids.len(),
                        "reclaim": freed,
                        "reclaim_gb": freed as f64 / GB,
                        "pins": snapshots.iter().filter(|s| s.is_pinned()).count(),
                    }),
                ));
            }
            let combined = together(index, &all_gone, &all_stay)?;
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
        "policy": tried,
        "cached": false,
        "computed_at": app.now(),
        "note": tried.is_all_zero().then_some(KEEPS_ALL),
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
/// Rows of one comparison, the biggest first.
const MOST_DIFFERENCES: usize = 20_000;

/// "(size 9 -> 15)" and "(19 bytes)" at the end of a line, and what stands before.
fn sizes_at_end(line: &str) -> Option<(&str, u64, u64)> {
    let (before, inside) = line.strip_suffix(')')?.rsplit_once(" (")?;
    if let Some((old, new)) = inside.strip_prefix("size ").and_then(|s| s.split_once(" -> ")) {
        return Some((before, old.parse().ok()?, new.parse().ok()?));
    }
    let bytes = inside.strip_suffix(" bytes")?.parse().ok()?;
    Some((before, bytes, bytes))
}

/// What kopia says of two snapshots, as rows: files that came, went, and have other content now. Lines about folders and about
/// dates alone aren't of interest.
fn differences(said: &str) -> Value {
    let (mut rows, mut sums) = (vec![], [(0u64, 0u64); 3]);
    for line in said.lines() {
        let kind = ["added file ./", "removed file ./", "changed ./"].iter().position(|start| line.starts_with(start));
        let (Some(kind), Some((before, old, new))) = (kind, sizes_at_end(line)) else { continue };
        let path = match kind {
            0 => &before["added file ./".len()..],
            1 => &before["removed file ./".len()..],
            // The time of the change follows the name
            _ => before["changed ./".len()..].rsplit_once(" at ").map_or("", |(path, _)| path),
        };
        let sum = &mut sums[kind];
        (sum.0, sum.1) = (sum.0 + 1, sum.1 + new);
        let what = ["added", "removed", "changed"][kind];
        rows.push((new.max(old), json!({"path": path, "what": what, "before": (kind != 0).then_some(old), "after": (kind != 1).then_some(new)})));
    }
    let count = rows.len();
    rows.sort_by_key(|a| std::cmp::Reverse(a.0));
    rows.truncate(MOST_DIFFERENCES);
    json!({"items": rows.into_iter().map(|r| r.1).collect::<Vec<_>>(), "count": count, "added": sums[0], "removed": sums[1], "changed": sums[2]})
}

pub async fn difference(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let (run, as_rows) = (q.yes("run"), q.yes("rows"));
    q.checked()?;
    let (Some(a), Some(b)) = (q.text("id1"), q.text("id2")) else { return Err(Refusal::bad("id1 and id2 are required")) };
    let record = app.repo(&repo)?;
    let mut out = json!({"command": kopia::as_text(&[kopia::diff(&record, &a, &b)?])});
    if as_rows {
        let done = tokio::task::spawn_blocking(move || app.kopia.read(&record, &["diff", &a, &b])).await.map_err(Refusal::crashed)??;
        if done.rc != 0 {
            tracing::warn!("comparing two snapshots: {}", done.err.trim());
            return Err(Refusal::failed("Kopia couldn't compare these snapshots. The log has the details."));
        }
        out["rows"] = differences(&done.out);
    } else if run {
        let done = tokio::task::spawn_blocking(move || app.kopia.read(&record, &["diff", &a, &b])).await.map_err(Refusal::crashed)?;
        out["output"] = json!(match &done {
            Ok(reply) => if reply.out.is_empty() { &reply.err } else { &reply.out }.trim().to_owned(),
            Err(e) => format!("(diff failed: {})", e.sentence()),
        });
    }
    sent(out)
}

/// A path in a snapshot that holds it.
#[derive(Clone, Debug)]
pub struct Holder {
    pub snapshot: Snapshot,
    pub entry: Entry,
    /// kopia's id of the file or folder object.
    pub object: String,
}

/// The snapshots of a source that hold a path.
#[derive(Default)]
pub struct Holding {
    /// The newest first.
    pub holders: Vec<Holder>,
    /// The ids of those nobody can look into, each with the reason.
    pub unknown: Vec<(String, String)>,
}

/// Every snapshot of a source that holds a path.
pub fn holding(reader: &mut Reader, listing: &Listing, source: &Source, path: &str) -> Result<Holding, Refusal> {
    let mut all = Holding::default();
    let Some(names) = names_below(source, path).filter(|n| !n.is_empty()) else { return Ok(all) };
    let listed: Vec<&Snapshot> = listing.get(&source.key).unwrap_or_default().iter().filter(|s| s.root.is_some()).collect();
    let roots = reader.roots(&source.key, &listed)?;
    let found = reader.find(&roots, &names, !source.case_sensitive)?;
    for (snapshot, found) in listed.into_iter().zip(found) {
        match found {
            At::Nothing => {}
            At::There(entry) => all.holders.push(Holder { snapshot: snapshot.clone(), object: reader.id(&entry)?, entry }),
            At::Unknown(why) => all.unknown.push((snapshot.id.clone(), why)),
        }
    }
    all.holders.sort_by(|a, b| (&b.snapshot.start, &b.snapshot.id).cmp(&(&a.snapshot.start, &a.snapshot.id)));
    Ok(all)
}

/// The sources that hold a file at exactly this path, in alphabetical order.
pub fn sources_with_file(index: &Index, path: &str) -> Vec<String> {
    let mut out: Vec<String> = index.find_rows(path).map(|r| index.sources[index.rows.source.get(r) as usize].key.clone()).collect();
    out.sort_unstable();
    out
}

/// Sources whose folder is this one or above it.
fn covering(listing: &Listing, rules: &HashMap<String, PathRules>, path: &str) -> Vec<String> {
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
    let (listing, rules, mine, of) = (app.listing(&repo)?, app.repos.list().rules.clone(), app.clone(), repo.clone());
    let out = app
        .ask(&repo, move |index, stop| {
            let mut reader = Reader::new(&mine, &of, index, stop)?;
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
                    let from = Source::new(&source, &rules);
                    let is_own = is_folder && names_below(&from, &path).is_some_and(|n| n.is_empty());
                    let (count, latest) = if is_own {
                        let all = listing.get(&source).unwrap_or_default();
                        (all.len(), all.iter().map(|s| s.start.clone()).max())
                    } else {
                        let held = holding(&mut reader, &listing, &from, &path)?.holders;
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
    let (from, file, mine, of) = (Source::new(&source, &app.repos.list().rules), path.clone(), app.clone(), repo.clone());
    let Holding { holders: held, unknown } = app.ask(&repo, move |index, stop| holding(&mut Reader::new(&mine, &of, index, stop)?, &listing, &from, &file)).await?;
    let ids: Vec<String> = held.iter().map(|h| h.snapshot.id.clone()).collect();
    let items: Vec<Value> =
        held.iter().map(|h| json!({"id": h.snapshot.id, "retention": h.snapshot.retention, "pinned": h.snapshot.is_pinned(), "start_time": h.snapshot.start})).collect();
    let commands = kopia::delete_snapshots(&app.repo(&repo)?, &ids, false)?;
    let mut out = json!({"repo": repo, "source": source, "full_path": path, "snapshot_ids": ids, "items": items, "commands": commands, "executes": false});
    if !unknown.is_empty() {
        out["unknown"] = json!(unknown.len());
    }
    free::purge_plan(&app, &repo, &mut out);
    sent(out)
}

/// How many different states a folder was in: how many versions, in how many snapshots, of how many sources.
fn states(reader: &mut Reader, listing: &Listing, rules: &HashMap<String, PathRules>, path: &str, only: Option<&str>) -> Result<(usize, usize, usize), Refusal> {
    let mut different: HashSet<(bool, Folder)> = HashSet::new();
    let (mut held, mut used) = (0, 0);
    for (key, snapshots) in listing.sources.iter().filter(|(k, s)| !s.is_empty() && only.is_none_or(|o| o == k)) {
        let of = Source::new(key, rules);
        let Some(names) = names_below(&of, path) else { continue };
        used += 1;
        let listed: Vec<&Snapshot> = snapshots.iter().filter(|s| s.root.is_some()).collect();
        let roots = reader.roots(key, &listed)?;
        let found: Vec<Option<(bool, Folder)>> = if names.is_empty() {
            roots.into_iter().map(|r| Some((true, r))).collect()
        } else {
            let object = |found: At| if let At::There(e) = found { Some(e.object()) } else { None };
            reader.find(&roots, &names, !of.case_sensitive)?.into_iter().map(object).collect()
        };
        held += found.iter().flatten().count();
        different.extend(found.into_iter().flatten());
    }
    Ok((different.len(), held, used))
}

/// How many states the sources below a folder have had together. A drive that isn't backed up as a whole is such a folder.
fn states_below(listing: &Listing, rules: &HashMap<String, PathRules>, folder: &str) -> usize {
    let is_below = |key: &str| {
        let of = Source::new(key, rules);
        let fold = |t: &str| if of.case_sensitive { t.to_owned() } else { t.to_lowercase() };
        fold(&of.root).strip_prefix(fold(folder).trim_end_matches(of.separator)).is_some_and(|rest| rest.starts_with(of.separator))
    };
    let different = |snapshots: &[Snapshot]| snapshots.iter().filter_map(|s| s.root.as_deref()).collect::<HashSet<_>>().len();
    listing.sources.iter().filter(|(key, _)| is_below(key)).map(|(_, snapshots)| different(snapshots)).sum()
}

pub async fn folder_versions(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    check_kopia(&app, &repo)?;
    let Some(prefix) = q.text("prefix") else { return Err(Refusal::bad("prefix is required")) };
    let (path, source, listing) = (prefix.clone(), q.text("source"), app.listing(&repo)?);
    let (mine, of, rules) = (app.clone(), repo.clone(), app.repos.list().rules.clone());
    let (versions, snapshots, sources) = app.ask(&repo, move |index, stop| states(&mut Reader::new(&mine, &of, index, stop)?, &listing, &rules, &path, source.as_deref())).await?;
    sent(json!({"prefix": prefix, "folder_versions": versions, "snapshots": snapshots, "sources": sources}))
}

pub async fn versions_of_folders(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let mut seen = HashSet::new();
    let folders: Vec<String> = b.texts("folders").into_iter().filter(|f| !f.is_empty() && seen.insert(f.clone())).take(FOLDERS_COUNTED).collect();
    b.checked()?;
    let listing = app.listing(&repo)?;
    let (mine, of, rules) = (app.clone(), repo.clone(), app.repos.list().rules.clone());
    let versions = app
        .ask(&repo, move |index, stop| {
            let mut reader = Reader::new(&mine, &of, index, stop)?;
            let count = |f: String| {
                let (different, _, sources) = states(&mut reader, &listing, &rules, &f, None)?;
                let versions = if sources > 0 { different } else { states_below(&listing, &rules, &f) };
                Ok((f, versions))
            };
            folders.into_iter().map(count).collect::<Result<BTreeMap<String, usize>, Refusal>>()
        })
        .await?;
    sent(json!({"versions": versions}))
}
