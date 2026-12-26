//! What a delete would touch and give back, before anything runs: the panel for picked files, and the plan for
//! folders and filters.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use kopialens_index::history::IdTexts;
use kopialens_index::index::Index;
use kopialens_index::matching::{FileRows, by_source, copies_outside, matching, named, sources_with, with_contents};
use kopialens_index::panel::versions;
use kopialens_index::price;
use kopialens_index::scope::Scope;
use kopialens_index::search::{Filter, Test, split_extensions};
use kopialens_index::source::{Source, separator_of};
use kopialens_index::text::Texts;
use kopialens_state::audit::Entry;
use serde_json::{Map, Value, json};

use crate::asked::{Asked, Body};
use crate::free;
use crate::fresh::Reader;
use crate::kopia::{self, Match};
use crate::licence::{Feature, allows};
use crate::listing::Listing;
use crate::panels::batch_of;
use crate::refusal::Refusal;
use crate::snapshots::{holding, sources_with_file};
use crate::{Answer, App, Shared, sent, times};

/// The most rows any list returns, even when all are asked for.
const ALL: usize = 1_000_000;
const LISTED: usize = 500;
/// Paths of identical copies whose snapshots are looked up.
const COPIES: usize = 20_000;
/// Files of the same name that are priced.
const PRICED: usize = 200_000;
/// Files of a plan listed in the panel.
const PREVIEWED: usize = 1000;
const GB: f64 = 1_000_000_000.0;

fn mask(index: &Index, sources: &[String]) -> Vec<bool> {
    index.sources.iter().map(|s| sources.contains(&s.key)).collect()
}

fn keys(index: &Index, sources: &[usize]) -> Vec<String> {
    sources.iter().map(|s| index.sources[*s].key.clone()).collect()
}

/// A file as the lists of a delete show it.
fn matched(index: &Index, f: &FileRows) -> Value {
    let sources: Vec<&str> = f.sources(index).collect();
    json!({"source": sources[0], "sources": sources, "full_path": f.path(index), "size": f.size, "physical": f.packed, "in_latest": f.latest})
}

fn computer(source: &str) -> String {
    Source::new(source, &Default::default()).host
}

/// Everything about picked files: who holds them, the objects of all their versions, and their names.
struct Picked {
    files: Vec<(String, String)>,
    /// Per file, the sources of the same user and computer that hold its path.
    holders: Vec<Vec<String>>,
    all_holders: Vec<String>,
    /// In the order the versions stand in the panel.
    objects: Vec<u32>,
    versions: usize,
    names: Vec<String>,
}

impl Picked {
    fn new(index: &Index, files: Vec<(String, String)>) -> Result<Picked, Refusal> {
        let who = |s: &str| s.split(':').next().unwrap_or_default().to_owned();
        let holders: Vec<Vec<String>> = files
            .iter()
            .map(|(source, path)| {
                let same: Vec<String> = sources_with_file(index, path).into_iter().filter(|h| who(h) == who(source)).collect();
                if same.is_empty() { vec![source.clone()] } else { same }
            })
            .collect();
        let (mut objects, mut seen, mut count) = (vec![], HashSet::new(), 0);
        for ((_, path), holders) in files.iter().zip(&holders) {
            for holder in holders {
                let Some(row) = index.find_source(holder).and_then(|s| index.find_row(s, path)) else { continue };
                for v in versions(index, row)? {
                    count += 1;
                    if seen.insert(v.object) {
                        objects.push(v.object);
                    }
                }
            }
        }
        let mut names: Vec<String> = vec![];
        for (source, path) in &files {
            let separator = Source::new(source, &Default::default()).separator;
            let name = path.trim_end_matches(separator).rsplit(separator).next().unwrap_or_default().to_owned();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let mut all_holders: Vec<String> = holders.iter().flatten().chain(files.iter().map(|f| &f.0)).cloned().collect();
        all_holders.sort_unstable();
        all_holders.dedup();
        Ok(Picked { files, holders, all_holders, objects, versions: count, names })
    }

    fn holds(&self, source: &str, path: &str) -> bool {
        let host = computer(source);
        self.files.iter().any(|(s, p)| p == path && computer(s) == host)
    }

    /// The sources a removal reaches: the ticked ones, else every one with the content, or with the paths.
    fn scope(&self, index: &Index, by: Match, ticked: &Option<Vec<String>>) -> Vec<String> {
        if let Some(ticked) = ticked {
            let mut out = ticked.clone();
            out.sort_unstable();
            out.dedup();
            return out;
        }
        let with_content = if by == Match::Content { keys(index, &sources_with(index, &self.objects)) } else { vec![] };
        if with_content.is_empty() { self.all_holders.clone() } else { with_content }
    }
}

struct Asks {
    repo: String,
    files: Vec<(String, String)>,
    by: Match,
    sources: Option<Vec<String>>,
}

/// Repository, files by source and path, the way of matching, and the ticked sources.
type AskedFiles = (String, Vec<(String, String)>, Option<Match>, Option<Vec<String>>);

/// How files are matched. `None`: a way there isn't.
fn asked_match(b: &mut Body) -> Option<Match> {
    match b.text("by").as_deref() {
        None | Some("object-id") => Some(Match::Content),
        Some("filename") => Some(Match::Name),
        _ => None,
    }
}

fn asked_files(b: &mut Body) -> AskedFiles {
    let repo = b.needed("repo");
    let files = b.files("files").into_iter().filter(|(s, p)| !s.is_empty() && !p.is_empty()).collect();
    let by = asked_match(b);
    // Only a missing list means every source: one that can't be read is refused, or it would reach further than asked
    let sources = if b.value["sources"].is_null() { None } else { Some(b.texts("sources")) };
    (repo, files, by, sources)
}

pub async fn plan(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, files, by, sources) = asked_files(&mut b);
    let method = b.text("method").unwrap_or_else(|| "remove".into());
    let copies = b.yes("copies");
    let cap = b.count("list_cap", 0);
    b.checked()?;
    if files.is_empty() {
        return Err(Refusal::bad("no files specified"));
    }
    let (Some(by), "remove" | "snapshots") = (by, method.as_str()) else { return Err(Refusal::bad("unknown method or match")) };
    if sources.as_ref().is_some_and(Vec::is_empty) {
        return Err(Refusal::bad(kopia::NO_SOURCE));
    }
    let of = app.repo(&repo)?;
    let asks = Asks { repo: repo.clone(), files, by, sources };
    let removes = method == "remove";
    let listing = if removes { None } else { Some(app.listing(&repo)?) };
    let mine = app.clone();
    let mut out = app
        .ask(&repo, move |index, stop| {
            let picked = Picked::new(index, asks.files.clone())?;
            let with_content = keys(index, &sources_with(index, &picked.objects));
            let mut candidates = picked.all_holders.clone();
            if removes || copies {
                candidates.extend(with_content.iter().cloned());
                candidates.sort_unstable();
                candidates.dedup();
            }
            let mut out = json!({
                "repo": asks.repo,
                "method": method,
                "by": if by == Match::Name { "filename" } else { "object-id" },
                "files": picked.files.iter().zip(&picked.holders).map(|((s, p), h)| json!({"source": s, "full_path": p, "holders": h})).collect::<Vec<_>>(),
                "holders": picked.all_holders,
                "content_sources": with_content,
                "candidates": candidates,
                "versions": picked.versions,
                "object_count": picked.objects.len(),
                "names": picked.names,
            });
            match &listing {
                None => removal(index, &of, &asks, &picked, if cap == 0 { LISTED } else { cap.min(ALL) }, &mut out)?,
                Some(listing) => whole_snapshots(&mut Reader::new(&mine, &of.id, index, stop)?, listing, &of, &asks, &picked, copies, candidates, &mut out)?,
            }
            Ok(out)
        })
        .await?;
    free::delete_plan(&app, &repo, &mut out);
    sent(out)
}

fn removal(index: &Index, repo: &crate::repos::Repo, asks: &Asks, picked: &Picked, cap: usize, out: &mut Value) -> Result<(), Refusal> {
    let scope = picked.scope(index, asks.by, &asks.sources);
    let reach = mask(index, &scope);
    let (mut found, items) = match asks.by {
        Match::Name => (named(index, &picked.names, &reach), picked.names.clone()),
        Match::Content => {
            let mut ids = IdTexts::contents(index)?;
            (with_contents(index, &picked.objects, Some(&reach)), picked.objects.iter().map(|o| ids.get(*o)).collect::<Result<_, _>>()?)
        }
    };
    let total = found.len();
    let marked = found.iter().filter(|f| picked.holds(f.sources(index).next().unwrap_or_default(), &f.path(index))).count();
    found.sort_unstable_by(|a, b| by_source(index, a, b));
    found.truncate(cap);
    let rows: Vec<Value> = found
        .iter()
        .map(|f| {
            let mut row = matched(index, f);
            row["selected"] = json!(picked.holds(f.sources(index).next().unwrap_or_default(), &f.path(index)));
            row
        })
        .collect();
    let commands = if items.is_empty() || scope.is_empty() { vec![] } else { kopia::remove_files(repo, asks.by, &items, Some(&scope), true, kopia::PASTED)? };
    out["scope"] = json!(scope);
    out["match_total"] = json!(total);
    out["other_count"] = json!(total - marked);
    out["capped"] = json!(total > rows.len());
    out["matches"] = json!(rows);
    out["command"] = json!(kopia::as_text(&commands));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn whole_snapshots(
    reader: &mut Reader,
    listing: &Listing,
    repo: &crate::repos::Repo,
    asks: &Asks,
    picked: &Picked,
    copies: bool,
    candidates: Vec<String>,
    out: &mut Value,
) -> Result<(), Refusal> {
    let index = reader.index();
    let mut scope = asks.sources.clone().unwrap_or(candidates);
    scope.sort_unstable();
    scope.dedup();
    let mut wanted: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    for ((_, path), holders) in picked.files.iter().zip(&picked.holders) {
        for holder in holders.iter().filter(|h| scope.contains(h)) {
            wanted.entry(holder.clone()).or_default().insert(path.clone());
        }
    }
    let mut capped = false;
    if copies && !picked.objects.is_empty() {
        let mut found = with_contents(index, &picked.objects, Some(&mask(index, &scope)));
        capped = found.len() > COPIES;
        found.sort_unstable_by(|a, b| by_source(index, a, b));
        for f in found.iter().take(COPIES) {
            wanted.entry(f.sources(index).next().unwrap_or_default().to_owned()).or_default().insert(f.path(index));
        }
    }
    let mut ids = IdTexts::contents(index)?;
    let own: HashSet<String> = picked.objects.iter().map(|o| ids.get(*o)).collect::<Result<_, _>>()?;

    struct Found {
        start: String,
        pinned: bool,
        retention: Vec<String>,
        source: String,
        paths: Vec<String>,
    }
    let (mut order, mut by_id): (Vec<String>, HashMap<String, Found>) = (vec![], HashMap::new());
    for (source, paths) in &wanted {
        let mut paths: Vec<&String> = paths.iter().collect();
        paths.sort_unstable();
        let Some(from) = index.find_source(source).map(|s| &index.sources[s]) else { continue };
        for path in paths {
            let held = holding(reader, listing, from, path)?;
            if let Some((_, why)) = held.unknown.first() {
                let these = crate::starting::counted(held.unknown.len(), "snapshot");
                let text = format!("KopiaLens can't look into {these} of {source}, so it can't tell which snapshots hold these files. Remove only the files instead. ({why})");
                return Err(Refusal::failed(text));
            }
            for h in held.holders {
                if !picked.holds(source, path) && !own.contains(&h.object) {
                    continue;
                }
                let found = by_id.entry(h.snapshot.id.clone()).or_insert_with(|| {
                    order.push(h.snapshot.id.clone());
                    Found { start: h.snapshot.start.clone(), pinned: h.snapshot.is_pinned(), retention: h.snapshot.retention.clone(), source: source.clone(), paths: vec![] }
                });
                if !found.paths.contains(path) {
                    found.paths.push(path.clone());
                }
            }
        }
    }
    order.sort_by(|a, b| by_id[b].start.cmp(&by_id[a].start));
    let snapshots: Vec<Value> = order
        .iter()
        .map(|id| {
            let f = &by_id[id];
            json!({"snapshot_id": id, "source": f.source, "start_time": f.start, "pinned": f.pinned, "retention": f.retention, "paths": f.paths})
        })
        .collect();
    let commands = if order.is_empty() { vec![] } else { kopia::delete_snapshots(repo, &order, true)? };
    out["scope"] = json!(scope);
    out["pinned_count"] = json!(by_id.values().filter(|f| f.pinned).count());
    out["retained_count"] = json!(by_id.values().filter(|f| !f.retention.is_empty()).count());
    out["snapshots"] = json!(snapshots);
    out["capped"] = json!(capped);
    out["command"] = json!(commands.iter().map(|c| c.join(" ")).collect::<Vec<_>>().join("\n"));
    Ok(())
}

/// What a removal gives back. By content, the picked files' objects leave every path that holds them. By name,
/// exactly the files of that name go, and an identical file under another name keeps its data.
fn removal_price(index: &Index, by: Match, scope: &[String], picked: &Picked) -> Value {
    let reach = mask(index, scope);
    if by == Match::Content {
        let p = price::objects(index, &picked.objects, Some(&reach));
        return json!({"freeable": p.freed, "physical": p.packed, "capped": false});
    }
    let mut found = named(index, &picked.names, &reach);
    let total = found.len();
    if total > PRICED {
        found.sort_unstable_by(|a, b| by_source(index, a, b));
        found.truncate(PRICED);
    }
    let rows: Vec<usize> = found.iter().flat_map(|f| f.rows.iter().copied()).collect();
    if rows.is_empty() {
        return json!({"freeable": 0, "physical": 0, "kept": 0, "kept_files": [], "kept_count": 0, "capped": false});
    }
    let p = price::files(index, &rows, true, true);
    let kept = copies_outside(index, &rows, None, true);
    json!({
        "freeable": p.freed,
        "physical": p.packed,
        "kept": p.kept,
        "kept_files": kept.iter().take(LISTED).map(|f| matched(index, f)).collect::<Vec<_>>(),
        "kept_count": kept.len(),
        "capped": total > found.len(),
    })
}

pub async fn stats(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, files, by, sources) = asked_files(&mut b);
    b.checked()?;
    if files.is_empty() {
        return Err(Refusal::bad("no files specified"));
    }
    let by = by.ok_or_else(|| Refusal::bad("unknown match"))?;
    let out = app
        .ask(&repo, move |index, _| {
            let picked = Picked::new(index, files)?;
            let of = |by: Match| removal_price(index, by, &picked.scope(index, by, &sources), &picked);
            let mut out = of(by);
            out["alt_freeable"] = of(if by == Match::Content { Match::Name } else { Match::Content })["freeable"].clone();
            Ok(out)
        })
        .await?;
    sent(out)
}

/// What a removal takes out, and from where.
pub struct Items {
    pub by: Match,
    pub all: Vec<String>,
    /// `None`: from every source.
    pub sources: Option<Vec<String>>,
    /// Where the list comes from, for the record: what was shown, or the filter.
    pub from: Option<&'static str>,
    /// The index is another one than when the list was shown.
    pub has_moved: bool,
}

/// The items of picked files.
pub async fn picked_items(app: &Shared, params: Value) -> Result<Items, Refusal> {
    let mut b = Body::of(params);
    if b.value["files"].as_array().is_none_or(Vec::is_empty) {
        b.value["files"] = json!([{"source": b.value["source"], "full_path": b.value["full_path"]}]);
    }
    let (repo, files, by, sources) = asked_files(&mut b);
    let everywhere = b.yes("everywhere");
    b.checked()?;
    if files.is_empty() {
        return Err(Refusal::bad("no files specified"));
    }
    if !everywhere && sources.as_ref().is_some_and(Vec::is_empty) {
        return Err(Refusal::bad(kopia::NO_SOURCE));
    }
    let Some(by) = by else { return Err(Refusal::bad("unknown method or match")) };
    app.ask(&repo, move |index, _| {
        let picked = Picked::new(index, files)?;
        let sources = (!everywhere).then(|| picked.scope(index, by, &sources));
        let all = match by {
            Match::Name => picked.names.clone(),
            Match::Content => id_texts(index, &picked.objects)?,
        };
        Ok(Items { by, all, sources, from: None, has_moved: false })
    })
    .await
}

/// Ids are read in the order they stand on disk, and listed as asked for.
fn id_texts(index: &Index, objects: &[u32]) -> Result<Vec<String>, Refusal> {
    let mut ids = IdTexts::contents(index)?;
    let mut order: Vec<usize> = (0..objects.len()).collect();
    order.sort_unstable_by_key(|i| objects[*i]);
    let mut texts = vec![String::new(); objects.len()];
    for i in order {
        texts[i] = ids.get(objects[i])?;
    }
    Ok(texts)
}

/// The items of a plan that is worked out again, for a dry run only.
pub async fn planned_items(app: &Shared, params: Value) -> Result<Items, Refusal> {
    let mut b = Body::of(params);
    let repo = b.needed("repo");
    let asks = plan_asks(&mut b, app.own.settings.count("remove_plan_cap", 200_000).max(1))?;
    app.ask(&repo, move |index, stop| {
        let t = targets(index, &asks, stop)?;
        let all = match asks.by {
            Match::Name => distinct_names(index, &t.files),
            Match::Content => id_texts(index, &distinct_objects(index, &t.files, asks.all_versions))?,
        };
        Ok(Items { by: asks.by, all, sources: (!asks.everywhere).then_some(t.sources), from: Some("filter"), has_moved: false })
    })
    .await
}

/// Every file of a plan as CSV, with how many there are. By name, also the files of those names outside the plan.
pub async fn list_of_plan(app: &Shared, params: Value) -> Result<(String, usize), Refusal> {
    let mut b = Body::of(params);
    let repo = b.needed("repo");
    let asks = plan_asks(&mut b, app.own.settings.count("remove_plan_cap", 200_000).max(1))?;
    let everywhere = reach(app, &repo, asks.everywhere)?;
    app.ask(&repo, move |index, stop| {
        let t = targets(index, &asks, stop)?;
        let mut out = String::from("Sources,Path,Logical,Physical,Why\n");
        let mut add = |f: &FileRows, why: &str| {
            let sources = f.sources(index).collect::<Vec<_>>().join("; ");
            crate::exports::csv_line(&mut out, [sources.as_str(), &f.path(index), &f.size.to_string(), &f.packed.to_string(), why]);
            // This list has always had plain line ends
            out.truncate(out.len() - 2);
            out.push('\n');
        };
        t.files.iter().for_each(|f| add(f, "selected"));
        let mut rows = t.files.len();
        if asks.by == Match::Name && !t.files.is_empty() {
            let planned: HashSet<usize> = t.files.iter().flat_map(|f| f.rows.iter().copied()).collect();
            let mut found = named(index, &distinct_names(index, &t.files), &mask(index, everywhere.as_ref().unwrap_or(&t.sources)));
            found.sort_unstable_by(|a, b| by_source(index, a, b));
            for f in found.iter().take(asks.most).filter(|f| !f.rows.iter().any(|r| planned.contains(r))) {
                add(f, "same file name");
                rows += 1;
            }
        }
        Ok((out, rows))
    })
    .await
}

/// A plan somebody was shown, kept for as long as its ticket is good.
pub struct Planned {
    created: std::time::Instant,
    repo: String,
    by: Match,
    /// Up to many thousand, so in one piece.
    items: Texts,
    sources: Option<Vec<String>>,
    index: u64,
    pub files: usize,
    pub size: u64,
    pub packed: u64,
    /// Files that weren't picked and go with them, because they have the same name or content.
    pub others: u64,
    /// Some of the files, for whoever has to approve it.
    pub sample: Vec<String>,
}

impl Planned {
    pub fn items(&self, index: Option<u64>) -> Items {
        Items {
            by: self.by,
            all: (0..self.items.len()).map(|i| self.items.get(i).to_owned()).collect(),
            sources: self.sources.clone(),
            from: Some("preview"),
            has_moved: index.is_some_and(|i| i != self.index),
        }
    }

    pub fn is_by_name(&self) -> bool {
        self.by == Match::Name
    }

    pub fn is_everywhere(&self) -> bool {
        self.sources.is_none()
    }

    /// How many sources it reaches. `None`: every one.
    pub fn reach(&self) -> Option<usize> {
        self.sources.as_ref().map(Vec::len)
    }
}

/// How long a plan can be carried out, and how many are kept. Older ones go when all of them take more than there is
/// room for; the one shown last always stays.
const GOOD_FOR: std::time::Duration = std::time::Duration::from_secs(3600);
const KEPT: usize = 20;
const ROOM: usize = 32 << 20;

/// Plans by ticket. A delete removes exactly what its plan listed, never what a filter finds later.
#[derive(Default)]
pub struct Removals(std::sync::Mutex<Vec<(String, std::sync::Arc<Planned>)>>);

impl Removals {
    fn keep(&self, ticket: String, plan: Planned) {
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        all.retain(|(_, p)| p.created.elapsed() < GOOD_FOR);
        all.push((ticket, std::sync::Arc::new(plan)));
        while all.len() > 1 && (all.len() > KEPT || all.iter().map(|(_, p)| p.items.bytes()).sum::<usize>() > ROOM) {
            all.remove(0);
        }
    }

    /// The plan of a ticket, if it is of this repository and still good.
    pub fn get(&self, ticket: &str, repo: &str) -> Option<std::sync::Arc<Planned>> {
        let all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        all.iter().find(|(t, p)| t == ticket && p.repo == repo && p.created.elapsed() < GOOD_FOR).map(|(_, p)| p.clone())
    }
}

/// The number of the index on disk, which a plan is compared with.
pub fn newest_index(app: &App, repo: &str) -> Option<u64> {
    app.indexes.number(repo)
}

// ---- the plan for folders and filters

/// What a plan was asked for.
#[derive(Clone)]
struct PlanAsks {
    filter: Filter,
    prefix: Option<String>,
    parts: Option<Vec<(Option<String>, String)>>,
    all_versions: bool,
    everywhere: bool,
    by: Match,
    /// How many of the largest files; `None` for as many as a plan can hold.
    largest: Option<usize>,
    listed: usize,
    most: usize,
    narrowed: bool,
}

fn plan_asks(b: &mut Body, most: usize) -> Result<PlanAsks, Refusal> {
    let number = |b: &mut Body, name: &str| if b.value[name].is_null() { 0.0 } else { b.number(name, 0.0) };
    let (min_gb, over_gb, max_gb) = (number(b, "min_gb"), number(b, "over_gb"), number(b, "max_gb"));
    let date = |b: &mut Body, name: &str| -> Result<Option<i64>, Refusal> {
        let Some(text) = b.text(name) else { return Ok(None) };
        times::read(&text).map(Some).ok_or_else(|| Refusal::bad(format!("{name}: {text:?} isn't a date")))
    };
    let (seen_from, seen_to, first_from) = (date(b, "date_from")?, date(b, "date_to")?, date(b, "first_from")?);
    let source = b.text("source");
    let sources = source.as_ref().map(|list| list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect());
    let filter = Filter {
        text: b.text("query").unwrap_or_default(),
        deleted_only: b.yes("deleted_only"),
        latest_only: false,
        min_size: ((if min_gb != 0.0 { min_gb } else { over_gb }) * GB) as u64,
        max_size: (max_gb * GB) as u64,
        sources,
        extensions: split_extensions(&b.text("ext").unwrap_or_default()),
        without_extensions: split_extensions(&b.text("ext_exclude").unwrap_or_default()),
        seen_from,
        seen_to,
        first_from,
        min_versions: b.count("min_versions", 0) as u32,
        at_paths: b.count("shared_min", 0) as u32,
    };
    let narrowed = !filter.text.is_empty()
        || filter.deleted_only
        || min_gb != 0.0
        || over_gb != 0.0
        || max_gb != 0.0
        || !filter.extensions.is_empty()
        || !filter.without_extensions.is_empty()
        || seen_from.is_some()
        || seen_to.is_some()
        || first_from.is_some()
        || filter.min_versions != 0
        || filter.at_paths != 0;
    let parts = (!b.value["parts"].is_null()).then(|| distinct_parts(b.objects("parts", |p| (p.text("source"), p.text("prefix").unwrap_or_default()))));
    let prefix = b.text("prefix");
    let none = |n: usize| (n > 0).then_some(n);
    let by = asked_match(b).ok_or_else(|| Refusal::bad("unknown method or match"))?;
    let asks = PlanAsks {
        filter,
        all_versions: b.yes("all_versions"),
        everywhere: b.yes("everywhere"),
        by,
        largest: none(b.count("cap", 0)),
        listed: none(b.count("extra_cap", 0)).unwrap_or(LISTED).min(ALL),
        most,
        narrowed,
        prefix,
        parts,
    };
    b.checked()?;
    let has_parts = asks.parts.as_ref().is_some_and(|p| !p.is_empty());
    if !asks.narrowed && source.is_none() && asks.prefix.is_none() && !has_parts {
        return Err(Refusal::bad("refusing to plan a delete with no filter - this would match the entire repo"));
    }
    Ok(asks)
}

/// Picked folders and files, each once; one inside another that is picked too is left out.
fn distinct_parts(parts: Vec<(Option<String>, String)>) -> Vec<(Option<String>, String)> {
    let mut clean: Vec<(Option<String>, String)> = vec![];
    for (source, path) in parts.into_iter().filter(|p| !p.1.is_empty()) {
        let base = path.trim_end_matches(separator_of(&path)).to_owned();
        let part = (source, if base.is_empty() { path } else { base });
        if !clean.contains(&part) {
            clean.push(part);
        }
    }
    let covers = |outer: &(Option<String>, String), inner: &(Option<String>, String)| {
        let separator = separator_of(&outer.1);
        if outer == inner || outer.0.is_some() && outer.0 != inner.0 || separator_of(&inner.1) != separator {
            return false;
        }
        let fold = |t: &str| if separator == '\\' { t.to_lowercase() } else { t.to_owned() };
        let (o, i) = (fold(&outer.1), fold(&inner.1));
        let o = o.trim_end_matches(separator);
        i == o || i.strip_prefix(o).is_some_and(|rest| rest.starts_with(separator))
    };
    clean.iter().filter(|p| !clean.iter().any(|o| covers(o, p))).cloned().collect()
}

/// The files a plan removes, and how many match in all.
struct Targets {
    files: Vec<FileRows>,
    total: usize,
    total_size: u64,
    total_packed: u64,
    /// Every source of any matching file.
    sources: Vec<String>,
}

fn targets_in(index: &Index, asks: &PlanAsks, source: Option<&String>, prefix: Option<&String>, most: usize, stop: &AtomicBool) -> Result<Targets, Refusal> {
    let mut filter = asks.filter.clone();
    if let Some(source) = source {
        filter.sources = Some(vec![source.clone()]);
    }
    let scope = prefix.map_or_else(|| Scope::top(index), |p| Scope::path(index, p));
    let mut files = matching(index, &scope, &Test::new(index, &filter), stop)?;
    let (total, total_size, total_packed) = (files.len(), files.iter().map(|f| f.size).sum(), files.iter().map(|f| f.packed).sum());
    // Only the sources of files in the plan: a removal reaches every source it names
    files.truncate(most);
    let mut found = vec![false; index.sources.len()];
    files.iter().flat_map(|f| &f.rows).for_each(|r| found[index.rows.source.get(*r) as usize] = true);
    let mut sources: Vec<String> = found.iter().enumerate().filter(|(_, f)| **f).map(|(s, _)| index.sources[s].key.clone()).collect();
    sources.sort_unstable();
    Ok(Targets { files, total, total_size, total_packed, sources })
}

fn too_many(total: usize, most: usize) -> Refusal {
    Refusal::bad(format!("{} files is more than one delete takes ({}). Delete fewer folders at once.", with_commas(total), with_commas(most)))
}

pub fn with_commas(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

fn targets(index: &Index, asks: &PlanAsks, stop: &AtomicBool) -> Result<Targets, Refusal> {
    let Some(parts) = &asks.parts else { return targets_in(index, asks, None, asks.prefix.as_ref(), asks.largest.unwrap_or(asks.most), stop) };
    let found = parts.iter().map(|(source, prefix)| targets_in(index, asks, source.as_ref(), Some(prefix), usize::MAX, stop)).collect::<Result<Vec<_>, _>>()?;
    let total: usize = found.iter().map(|t| t.total).sum();
    if total > asks.most {
        return Err(too_many(total, asks.most));
    }
    // A file reached through two parts is one file with the sources of both
    let mut rows: Vec<usize> = found.iter().flat_map(|t| &t.files).flat_map(|f| &f.rows).copied().collect();
    rows.sort_unstable();
    rows.dedup();
    let mut files = kopialens_index::matching::as_files(index, rows);
    files.sort_unstable_by(|a, b| kopialens_index::matching::largest_first(index, a, b));
    let mut sources: Vec<String> = found.into_iter().flat_map(|t| t.sources).collect();
    sources.sort_unstable();
    sources.dedup();
    Ok(Targets { total: files.len(), total_size: files.iter().map(|f| f.size).sum(), total_packed: files.iter().map(|f| f.packed).sum(), files, sources })
}

fn distinct_names(index: &Index, files: &[FileRows]) -> Vec<String> {
    let mut seen = HashSet::new();
    files.iter().map(|f| index.rows.name[f.rows[0]]).filter(|n| seen.insert(*n)).map(|n| index.names.get(n).to_owned()).collect()
}

/// The objects a plan removes, those of the largest files first.
fn distinct_objects(index: &Index, files: &[FileRows], all_versions: bool) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for row in files.iter().flat_map(|f| &f.rows) {
        let mine = if all_versions { index.contents_of(*row) } else { std::slice::from_ref(&index.rows.object[*row]) };
        out.extend(mine.iter().copied().filter(|o| seen.insert(*o)));
    }
    out
}

/// The plan's files by the folder one level below each picked one, by type, and by source.
fn grouped(index: &Index, files: &[FileRows], prefixes: &[String]) -> Value {
    let bases: Vec<(&str, char)> = prefixes.iter().filter(|p| !p.is_empty()).map(|p| (p.trim_end_matches(separator_of(p)), separator_of(p))).collect();
    let mut groups: [HashMap<String, [u64; 3]>; 3] = Default::default();
    let mut direct: HashSet<String> = HashSet::new();
    for f in files {
        let path = f.path(index);
        let mut folder = None;
        for (base, separator) in &bases {
            let is_below = if *separator == '\\' { path.get(..base.len()).is_some_and(|start| start.to_lowercase() == base.to_lowercase()) } else { path.starts_with(base) }
                && path[base.len()..].starts_with(*separator);
            if is_below {
                let rest = &path[base.len() + 1..];
                folder = Some(match rest.find(*separator).filter(|at| *at > 0) {
                    Some(at) => format!("{base}{separator}{}", &rest[..at]),
                    None => {
                        direct.insert(base.to_string());
                        base.to_string()
                    }
                });
                break;
            }
        }
        let folder = folder.unwrap_or_else(|| match path.rfind(separator_of(&path)).filter(|at| *at > 0) {
            Some(at) => path[..at].to_owned(),
            None => path.clone(),
        });
        let ext = kopialens_index::text::extension(index.names.folded(index.rows.name[f.rows[0]])).to_owned();
        let mut add = |group: usize, key: String| {
            let g = groups[group].entry(key).or_default();
            g[0] += 1;
            g[1] += f.size;
            g[2] += f.packed;
        };
        add(0, folder);
        add(1, ext);
        f.sources(index).for_each(|s| add(2, s.to_owned()));
    }
    let counts = (groups[0].len(), groups[1].len());
    let rows = |group: &HashMap<String, [u64; 3]>, name: &str, most: usize| -> Vec<Value> {
        let mut all: Vec<(&String, &[u64; 3])> = group.iter().collect();
        all.sort_by(|a, b| (b.1[2], b.1[1]).cmp(&(a.1[2], a.1[1])).then_with(|| a.0.cmp(b.0)));
        all.into_iter()
            .take(most)
            .map(|(key, g)| {
                let mut row = Map::new();
                row.insert(name.to_owned(), json!(key));
                row.insert("files".into(), json!(g[0]));
                row.insert("size".into(), json!(g[1]));
                row.insert("physical".into(), json!(g[2]));
                if name == "folder" {
                    row.insert("direct".into(), json!(direct.contains(key)));
                }
                Value::Object(row)
            })
            .collect()
    };
    json!({
        "folders": rows(&groups[0], "folder", 200),
        "types": rows(&groups[1], "ext", 100),
        "sources": rows(&groups[2], "source", 500),
        "folder_count": counts.0,
        "type_count": counts.1,
    })
}

/// The number of the index a plan rests on, which a delete compares before it runs.
pub fn generation(index: &Index) -> Value {
    match &index.manifest.made_from["generation"] {
        Value::Null => json!(index.manifest.generation),
        of_1x => of_1x.clone(),
    }
}

/// All sources a plan by name reaches: the ones with its files, or every one.
fn reach(app: &App, repo: &str, everywhere: bool) -> Result<Option<Vec<String>>, Refusal> {
    if !everywhere {
        return Ok(None);
    }
    Ok(Some(app.listing(repo)?.keys().into_iter().map(str::to_owned).collect()))
}

pub async fn remove_plan(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let asks = plan_asks(&mut b, app.own.settings.count("remove_plan_cap", 200_000).max(1))?;
    let of = app.repo(&repo)?;
    let everywhere = reach(&app, &repo, asks.everywhere)?;
    let (is_shown_whole, id) = (b.value.get("extra_cap").is_some_and(|c| !c.is_null()), repo.clone());
    let asked_for = json!({"by": b.value.get("by").cloned().unwrap_or(json!("object-id")), "query": b.text("query").unwrap_or_default(), "first_from": b.text("first_from")});
    let (out, plan) = app
        .ask(&repo, move |index, stop| {
            let t = targets(index, &asks, stop)?;
            let names = distinct_names(index, &t.files);
            let objects = distinct_objects(index, &t.files, asks.all_versions);
            let by = if asks.by == Match::Name { "filename" } else { "object-id" };
            let mut out = json!({
                "file_count": t.files.len(), "object_count": objects.len(), "name_count": names.len(), "item_count": 0, "by": by,
                "logical": t.files.iter().map(|f| f.size).sum::<u64>(), "physical": t.files.iter().map(|f| f.packed).sum::<u64>(),
                "total_file_count": t.total, "total_physical": t.total_packed, "total_logical": t.total_size, "capped": t.total > t.files.len(),
                "sources_scope": [], "everywhere": false, "sources_matched": t.sources, "batches": 0, "preview": [], "all_versions": asks.all_versions,
                "commit": "", "dry_run": "", "filename_match_total": null, "filename_extra_count": 0, "filename_extra": [], "filename_extra_capped": false,
                "filename_extra_logical": 0, "filename_extra_physical": 0,
            });
            if t.files.is_empty() {
                out["breakdown"] = grouped(index, &[], &[]);
                return Ok((out, None));
            }
            let items: Vec<String> = match asks.by {
                Match::Name => names.clone(),
                Match::Content => id_texts(index, &objects)?,
            };
            let scope = (!asks.everywhere).then(|| t.sources.clone());
            let commit = kopia::remove_files(&of, asks.by, &items, scope.as_deref(), true, kopia::PASTED)?;
            let dry = kopia::remove_files(&of, asks.by, &items, scope.as_deref(), false, kopia::PASTED)?;
            let prefixes: Vec<String> = asks.parts.as_ref().map_or_else(|| asks.prefix.iter().cloned().collect(), |p| p.iter().map(|p| p.1.clone()).collect());
            out["item_count"] = json!(items.len());
            out["sources_scope"] = json!(scope.clone().unwrap_or_default());
            out["everywhere"] = json!(asks.everywhere);
            out["batches"] = json!(commit.len());
            out["preview"] = t
                .files
                .iter()
                .take(PREVIEWED)
                .map(|f| {
                    let sources: Vec<&str> = f.sources(index).collect();
                    let name = index.rows.name[f.rows[0]];
                    json!({
                        "host": computer(sources[0]), "source": sources[0], "sources": sources, "full_path": f.path(index),
                        "ext": kopialens_index::text::extension(index.names.folded(name)), "size": f.size, "physical": f.packed,
                    })
                })
                .collect();
            out["breakdown"] = grouped(index, &t.files, &prefixes);
            out["commit"] = json!(kopia::as_text(&commit));
            out["dry_run"] = json!(kopia::as_text(&dry));
            for (field, zero) in [
                ("content_extra_count", json!(0)),
                ("content_extra", json!([])),
                ("content_extra_capped", json!(false)),
                ("content_extra_logical", json!(0)),
                ("content_extra_physical", json!(0)),
            ] {
                out[field] = zero;
            }
            let rows: Vec<usize> = t.files.iter().flat_map(|f| f.rows.iter().copied()).collect();
            let sum = |files: &[FileRows]| (files.iter().map(|f| f.size).sum::<u64>(), files.iter().map(|f| f.packed).sum::<u64>());
            if asks.by == Match::Name {
                // Every file of these names in the sources goes, also outside the picked folder
                let wide = mask(index, everywhere.as_ref().or(scope.as_ref()).unwrap_or(&vec![]));
                let mut found = named(index, &names, &wide);
                let (size, packed) = sum(&found);
                let total = found.len();
                found.sort_unstable_by(|a, b| by_source(index, a, b));
                found.truncate(asks.listed);
                let planned: HashSet<usize> = rows.iter().copied().collect();
                let extra: Vec<Value> = found.iter().filter(|f| !f.rows.iter().any(|r| planned.contains(r))).map(|f| matched(index, f)).collect();
                out["filename_match_total"] = json!(total);
                out["filename_extra_count"] = json!(total.saturating_sub(t.files.len()));
                out["filename_extra"] = json!(extra);
                out["filename_extra_capped"] = json!(total > found.len());
                out["filename_extra_logical"] = json!(size.saturating_sub(out["logical"].as_u64().unwrap_or(0)));
                out["filename_extra_physical"] = json!(packed.saturating_sub(out["physical"].as_u64().unwrap_or(0)));
            } else {
                let copies = copies_outside(index, &rows, scope.as_ref().map(|s| mask(index, s)).as_deref(), asks.all_versions);
                let (size, packed) = sum(&copies);
                out["content_extra_count"] = json!(copies.len());
                out["content_extra"] = copies.iter().take(asks.listed).map(|f| matched(index, f)).collect();
                out["content_extra_capped"] = json!(copies.len() > asks.listed);
                out["content_extra_logical"] = json!(size);
                out["content_extra_physical"] = json!(packed);
            }
            out["index_generation"] = generation(index);
            let plan = Planned {
                created: std::time::Instant::now(),
                repo: id,
                by: asks.by,
                items: items.iter().map(String::as_str).collect(),
                sources: scope,
                index: index.manifest.generation,
                files: t.files.len(),
                size: t.files.iter().map(|f| f.size).sum(),
                packed: t.files.iter().map(|f| f.packed).sum(),
                others: ["filename_extra_count", "content_extra_count"].iter().filter_map(|n| out[*n].as_u64()).sum(),
                sample: t.files.iter().take(10).map(|f| f.path(index)).collect(),
            };
            Ok((out, Some(plan)))
        })
        .await?;
    let mut out = out;
    if let Some(plan) = plan {
        // Reading a list again in full is no new plan
        if !is_shown_whole {
            let summary = json!({
                "items": plan.items.len(), "by": asked_for["by"], "batches": out["batches"], "sources": plan.sources.clone().unwrap_or_default(), "everywhere": plan.is_everywhere(),
                "query": asked_for["query"], "first_from": asked_for["first_from"],
            });
            app.own.audit.write(&asked.caller().actor, Entry { event: "generated", action: "remove-plan", repo: Some(&repo), summary, ..Entry::default() });
        }
        out["plan_token"] = Value::Null;
        if allows(&app, Feature::Remove, Some(&repo)) {
            let ticket = kopialens_state::random::hex(6);
            out["plan_token"] = json!(ticket);
            app.removals.keep(ticket, plan);
        }
    }
    free::removal_plan(&app, &repo, &mut out);
    sent(out)
}

fn detail(index: &Index, asks: &PlanAsks, everywhere: Option<&Vec<String>>, stop: &AtomicBool) -> Result<Value, Refusal> {
    let missing = json!({"found": false});
    let t = targets(index, asks, stop)?;
    if t.files.is_empty() {
        return Ok(missing);
    }
    if asks.by == Match::Name {
        let names = distinct_names(index, &t.files);
        let mut found = named(index, &names, &mask(index, everywhere.unwrap_or(&t.sources)));
        let total = found.len();
        found.sort_unstable_by(|a, b| kopialens_index::matching::largest_first(index, a, b));
        found.truncate(asks.most);
        let rows: Vec<usize> = found.iter().flat_map(|f| f.rows.iter().copied()).collect();
        let kept = copies_outside(index, &rows, None, true);
        let mut out = batch_of(index, &rows, true, true);
        out["capped"] = json!(total > found.len());
        out["scope"] = json!("filename");
        out["kept_files"] = kept.iter().take(LISTED).map(|f| matched(index, f)).collect();
        out["kept_count"] = json!(kept.len());
        return Ok(out);
    }
    // One whole folder of one source has its own price, which counts each file with its largest version
    if let (None, Some(prefix), [source]) = (&asks.parts, &asks.prefix, t.sources.as_slice())
        && t.total <= asks.largest.unwrap_or(asks.most)
        && !asks.narrowed
    {
        let filter = Filter { sources: Some(vec![source.clone()]), ..Default::default() };
        let p = price::folder(index, &Scope::path(index, prefix), &Test::new(index, &filter), asks.all_versions, stop)?;
        return Ok(json!({
            "logical": p.size, "physical": p.all.packed, "freeable": p.all.freed, "files": p.files, "shared": p.all.packed - p.all.freed,
            "objects": p.all.objects, "all_versions": asks.all_versions, "physical_newest": p.newest, "scope": "folder",
        }));
    }
    let rows: Vec<usize> = t.files.iter().flat_map(|f| f.rows.iter().copied()).collect();
    let mut out = batch_of(index, &rows, asks.all_versions, false);
    out["capped"] = json!(false);
    out["scope"] = json!("selection");
    Ok(out)
}

/// What the files of a plan take and give back, with the figure for the other way of matching beside it.
pub async fn remove_detail(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let asks = plan_asks(&mut b, app.own.settings.count("remove_plan_cap", 200_000).max(1))?;
    let everywhere = reach(&app, &repo, asks.everywhere)?;
    let out = app
        .ask(&repo, move |index, stop| {
            let mut out = detail(index, &asks, everywhere.as_ref(), stop)?;
            if out["found"] != json!(false) {
                let other = PlanAsks { by: if asks.by == Match::Name { Match::Content } else { Match::Name }, ..asks.clone() };
                out["alt_freeable"] = detail(index, &other, everywhere.as_ref(), stop).map(|d| d["freeable"].clone()).unwrap_or(Value::Null);
            }
            Ok(out)
        })
        .await?;
    sent(out)
}
