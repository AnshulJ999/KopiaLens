//! The file panel, the folder panel, and the panel for several files.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use kopialens_index::browse::{by_extension, per_source, time_of};
use kopialens_index::history::IdTexts;
use kopialens_index::index::Index;
use kopialens_index::panel::{FilePrice, Other, batch, breakdown, by_path, versions, whole};
use kopialens_index::price::{FolderPrice, Holding, folder, frees, stored};
use kopialens_index::scope::{Per, Scope, Sum, children, total};
use kopialens_index::search::{Filter, Test, split_extensions};
use kopialens_index::source::Source;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::asked::{Asked, Body};
use crate::free;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent, times};

const PIECES_LISTED: usize = 200;
const FILES_LISTED: usize = 10;
/// Up to this many other files are priced together with the one that is looked at.
const FEW: usize = 50;
const MOST_LISTED: usize = 1_000_000;
const ROWS_PRICED: usize = 200;

fn no_file() -> Refusal {
    Refusal::bad("source and full_path are required")
}

/// Refuses ids that aren't a kopia repository.
pub fn check_kopia(app: &App, repo: &str) -> Result<(), Refusal> {
    match app.repos.list().get(repo) {
        None => Err(Refusal::bad(format!("unknown repo '{repo}'"))),
        Some(r) if r.kind != "kopia" => Err(Refusal::bad(format!("repo '{repo}' is not a kopia repo"))),
        Some(_) => Ok(()),
    }
}

fn row_of(index: &Index, source: &str, path: &str) -> Option<usize> {
    index.find_row(index.find_source(source)?, path)
}

fn source_name(index: &Index, row: usize) -> &str {
    &index.sources[index.rows.source.get(row) as usize].key
}

pub async fn file_versions(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let (Some(source), Some(path)) = (q.text("source"), q.text("full_path")) else { return Err(no_file()) };
    let (lines, contents) = app
        .ask(&repo, move |index, _| {
            let Some(row) = row_of(index, &source, &path) else { return Ok((vec![], 0)) };
            let mut ids = IdTexts::contents(index)?;
            let all = versions(index, row)?;
            let count = all.len();
            let mut lines = Vec::with_capacity(count);
            for v in all {
                lines.push(json!({
                    "snapshot_id": index.snapshots.id[v.snapshot],
                    "start_time": times::iso(index.snapshots.start[v.snapshot]),
                    "size": v.size,
                    "mtime": time_of(v.time).map(|t| times::iso(t.div_euclid(1000))),
                    "content_id": ids.get(v.object)?,
                }));
            }
            Ok((lines, count))
        })
        .await?;
    let mut out = json!({"versions": lines, "contents": contents});
    free::versions(&app, &repo, &mut out);
    sent(out)
}

pub async fn file_detail(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let others_cap = q.count("others_cap", 500).clamp(1, MOST_LISTED);
    q.checked()?;
    let (Some(source), Some(path)) = (q.text("source"), q.text("full_path")) else { return Err(no_file()) };
    let mut out = app.ask(&repo, move |index, _| detail(index, &source, &path, others_cap)).await?;
    free::detail(&app, &repo, &mut out);
    sent(out)
}

fn detail(index: &Index, source: &str, path: &str, others_cap: usize) -> Result<Value, Refusal> {
    let Some(price) = row_of(index, source, path).map(|row| FilePrice::of(index, row)).transpose()?.flatten() else { return Ok(json!({"found": false})) };
    let mut ids = IdTexts::contents(index)?;
    let pieces = price.newest_contents(&mut |c| ids.get(c))?;
    let newest = price.versions[0];

    let own: Vec<usize> = price.rows.clone();
    let mut same = price.same_content();
    let (instances, locations) = if same.is_empty() {
        (1, own.iter().filter(|r| index.contents_of(**r).binary_search(&newest.object).is_ok()).count().max(1))
    } else {
        let mut files: Vec<_> = same.iter().map(|r| whole(index, *r)).collect();
        files.sort_unstable();
        files.dedup();
        let mut sources: Vec<u32> = same.iter().map(|r| index.rows.source.get(*r)).collect();
        sources.sort_unstable();
        sources.dedup();
        (files.len(), sources.len())
    };
    same.retain(|r| !own.contains(r));
    let has_others = !same.is_empty();
    same.sort_by(|a, b| by_path(index, *a, *b));
    same.truncate(others_cap);
    let (all, freed) = (price.packed(), price.freed());

    let mut listed = Vec::with_capacity(price.versions.len());
    for v in &price.versions {
        listed.push(
            json!({"snapshot_id": index.snapshots.id[v.snapshot], "start_time": times::iso(index.snapshots.start[v.snapshot]), "size": v.size, "content_id": ids.get(v.object)?}),
        );
    }
    Ok(json!({
        "found": true,
        "source": source,
        "full_path": path,
        "content_id": ids.get(newest.object)?,
        "versions": listed,
        "logical": newest.size,
        "physical": pieces.iter().map(|p| p.0.packed).sum::<u64>(),
        "physical_all_versions": all,
        "freeable": freed,
        "shared": all - freed,
        "chunks": pieces.iter().take(PIECES_LISTED).map(|(u, id)| json!({"cid": id, "packed": u.packed, "refs": index.contents.sources.get(u.content as usize), "exclusive": u.is_freed})).collect::<Vec<_>>(),
        "chunk_count": pieces.len(),
        "other_paths": same.iter().map(|r| json!({"source": source_name(index, *r), "full_path": index.row_path(*r)})).collect::<Vec<_>>(),
        "holders": own.iter().map(|r| source_name(index, *r)).collect::<Vec<_>>(),
        "locations": locations,
        "instances": instances,
        "reclaim_everywhere": if has_others { price.everywhere().freed } else { freed },
    }))
}

pub async fn storage(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let (Some(source), Some(path)) = (q.text("source"), q.text("full_path")) else { return Err(no_file()) };
    let mut body = app
        .ask(&repo, move |index, _| {
            let Some(price) = row_of(index, &source, &path).map(|row| FilePrice::of(index, row)).transpose()?.flatten() else { return Ok(json!({"found": false})) };
            let b = breakdown(&price, FEW)?;
            let mut ids = IdTexts::contents(index)?;
            let named = |o: &Other| json!({"source": source_name(index, o.row), "full_path": index.row_path(o.row)});
            let sharing = |o: &Other| json!({"source": source_name(index, o.row), "full_path": index.row_path(o.row), "bytes": o.shared});
            let mut pieces = Map::new();
            for (i, (u, id)) in price.newest_contents(&mut |c| ids.get(c))?.into_iter().take(PIECES_LISTED).enumerate() {
                let Some((rows, copied)) = b.users.get(&u.content) else { continue };
                let mut piece = json!({"files": rows.iter().map(|r| index.row_path(*r)).collect::<Vec<_>>(), "n": i + 1});
                if *copied {
                    piece["copy"] = Value::Bool(true);
                }
                pieces.insert(id, piece);
            }
            Ok(json!({
                "found": true,
                "all_versions": b.packed,
                "frees": b.freed,
                "copies": {"bytes": b.copied, "count": b.copies.len(), "paths": b.copies.iter().take(FILES_LISTED).map(named).collect::<Vec<_>>()},
                "shared": {"bytes": b.shared, "count": b.sharers.len(), "files": b.sharers.iter().take(FILES_LISTED).map(sharing).collect::<Vec<_>>()},
                "unmatched": b.unmatched,
                "together": b.together.map(|(files, p)| json!({"files": files, "physical": p.packed, "frees": p.freed})),
                "pieces": pieces,
            }))
        })
        .await?;
    free::breakdown(&app, &repo, &mut body);
    sent(body)
}

/// What all versions of the files on screen take, and what removing each file gives back.
pub async fn space_of_rows(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let mut wanted = b.files("rows");
    b.checked()?;
    wanted.truncate(ROWS_PRICED);
    let rows = app
        .ask(&repo, move |index, _| {
            let found: Vec<Option<usize>> = wanted.iter().map(|(source, path)| row_of(index, source, path)).collect();
            // A file is every row of its path on that computer, whether or not this source holds it
            let files: Vec<Vec<usize>> = wanted
                .iter()
                .map(|(source, path)| {
                    let computer = kopialens_index::source::Source::new(source, &Default::default()).host;
                    index.find_rows(path).filter(|r| index.sources[index.rows.source.get(*r) as usize].host == computer).collect()
                })
                .collect();
            let mut objects: Vec<u32> = files.iter().flatten().flat_map(|r| index.contents_of(*r)).copied().collect();
            objects.sort_unstable();
            objects.dedup();
            let held = Holding::of_some(index, &objects);
            Ok(wanted
                .iter()
                .zip(found.into_iter().zip(files))
                .map(|((source, path), (row, file))| {
                    let freed = if file.is_empty() { None } else { frees(index, &file, |o| held.get(&o).copied().unwrap_or(0)) };
                    json!({"source": source, "full_path": path, "stored": row.and_then(|r| stored(index, r)), "frees": freed})
                })
                .collect::<Vec<_>>())
        })
        .await?;
    sent(json!({"rows": rows}))
}

#[derive(Serialize)]
struct FolderSpace {
    prefix: String,
    source: Option<String>,
    logical: u64,
    physical: u64,
    physical_newest: u64,
    /// When this folder alone goes, and when the identical copies elsewhere go too.
    freeable: u64,
    freeable_with_copies: u64,
    shared: u64,
    files: u64,
    objects: u64,
    all_versions: bool,
    stale: bool,
    cached: bool,
    computed_at: f64,
    elapsed: f64,
}

fn only_source(source: &Option<String>) -> Filter {
    Filter { sources: source.clone().map(|s| vec![s]), ..Default::default() }
}

fn folder_price(index: &Index, scope: &Scope, filter: &Filter, stop: &AtomicBool) -> Result<FolderPrice, Refusal> {
    let price = folder(index, scope, &Test::new(index, filter), true, stop)?;
    if price.all.unknown > 0 {
        tracing::warn!("{} file object(s) of a folder have no list of pieces; their bytes aren't counted until the next index run", price.all.unknown);
    }
    Ok(price)
}

pub async fn folder_detail(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, prefix, source) = (b.needed("repo"), b.needed("prefix"), b.text("source"));
    b.checked()?;
    check_kopia(&app, &repo)?;
    if prefix.is_empty() {
        return Err(Refusal::bad("prefix is required"));
    }
    let start = Instant::now();
    let (path, filter) = (prefix.clone(), only_source(&source));
    let p = app.ask(&repo, move |index, stop| folder_price(index, &Scope::path(index, &path), &filter, stop)).await?;
    sent(FolderSpace {
        prefix,
        source,
        logical: p.size,
        physical: p.all.packed,
        physical_newest: p.newest,
        freeable: p.all.freed,
        freeable_with_copies: p.all.freed_with_copies,
        shared: p.all.packed - p.all.freed,
        files: p.files,
        objects: p.all.objects,
        all_versions: true,
        stale: false,
        cached: false,
        computed_at: app.now(),
        elapsed: (start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
    })
}

/// The exact numbers of one folder line in Search, over the files the line stands for.
pub async fn folder_values(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, path) = (b.needed("repo"), b.needed("folder"));
    let loose = b.yes("loose");
    let bytes = |b: &mut crate::asked::Body, name: &str| if b.value[name].is_null() { 0 } else { (b.number(name, 0.0) * 1e9) as u64 };
    let date = |b: &mut crate::asked::Body, name: &str| b.text(name).map(|text| crate::search::filter_date(name, &text)).transpose();
    let (over, min, max) = (bytes(&mut b, "over_gb"), bytes(&mut b, "file_min_gb"), bytes(&mut b, "file_max_gb"));
    let filter = Filter {
        typed: crate::typed::conditions(&b.text("q").unwrap_or_default(), b.text("words").as_deref(), crate::typed::KOPIA)?,
        deleted_only: b.yes("deleted_only"),
        min_size: if min > 0 { min } else { over },
        max_size: max,
        extensions: split_extensions(&b.text("ext").unwrap_or_default()),
        without_extensions: split_extensions(&b.text("ext_exclude").unwrap_or_default()),
        seen_from: date(&mut b, "date_from")?,
        seen_to: date(&mut b, "date_to")?,
        first_from: date(&mut b, "first_from")?,
        min_versions: b.count("min_versions", 0) as u32,
        at_paths: b.count("shared_min", 0) as u32,
        ..only_source(&b.text("source"))
    };
    b.checked()?;
    let asks = path.clone();
    let p = app
        .ask(&repo, move |index, stop| {
            let scope = if loose { Scope::directly_in(index, &asks) } else { Scope::path(index, &asks) };
            folder_price(index, &scope, &filter, stop)
        })
        .await?;
    sent(
        json!({"folder": path, "loose": loose, "physical": p.newest, "physical_all": p.all.packed, "freeable": p.all.freed, "freeable_with_copies": p.all.freed_with_copies, "files": p.files, "logical": p.size}),
    )
}

/// Sources by how they relate to a folder: whether each one backs up all of it or begins inside it, and how
/// many sources hold the files at its root.
fn relations(app: &App, listing: &crate::listing::Listing, folder: &str) -> HashMap<String, (bool, usize)> {
    let rules = app.repos.list().rules.clone();
    let all: Vec<(Source, String)> = listing
        .keys()
        .into_iter()
        .map(|k| {
            let s = Source::new(k, &rules);
            let root = s.root.trim_end_matches(s.separator).to_owned();
            let root = if s.case_sensitive { root } else { root.to_lowercase() };
            (s, root)
        })
        .collect();
    let folder = folder.trim_end_matches(kopialens_index::source::separator_of(folder));
    let is_in = |path: &str, root: &str, separator: char| path.strip_prefix(root).is_some_and(|rest| rest.starts_with(separator));
    all.iter()
        .map(|(s, root)| {
            let path = if s.case_sensitive { folder.to_owned() } else { folder.to_lowercase() };
            let around = all.iter().filter(|(o, outer)| o.key != s.key && o.separator == s.separator && is_in(root, outer, s.separator)).count();
            (s.key.clone(), (path == *root || is_in(&path, root, s.separator), 1 + around))
        })
        .collect()
}

pub async fn folder_summary(app: Shared, asked: Asked) -> Answer {
    const CHILDREN: usize = 5;
    const TYPES: usize = 8;
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    check_kopia(&app, &repo)?;
    let Some(prefix) = q.text("prefix") else { return Err(Refusal::bad("prefix is required")) };
    let related = relations(&app, &*app.listing(&repo)?, &prefix);
    let policies = crate::policies::summaries(&app, &repo)?;
    let grown = crate::churn::of_folder(&app, 30);
    let (path, only) = (prefix.clone(), q.text("source"));
    let out = app
        .ask(&repo, move |index, stop| {
            let (scope, filter) = (Scope::path(index, &path), only_source(&only));
            let test = Test::new(index, &filter);
            let date = |place: u32| index.rows.dates.get(place as usize).copied();
            let all = total(index, &scope, &test, Per::Computer, stop)?;
            let by_source = per_source(index, &scope, stop)?;
            let sources: Vec<Value> = by_source
                .iter()
                .map(|(s, sum)| {
                    let key = &index.sources[*s].key;
                    let (covers, overlap) = related.get(key).copied().unwrap_or((false, 1));
                    json!({
                        "source": key,
                        "files": sum.files,
                        "physical": sum.packed,
                        "logical": sum.size,
                        "first_seen": date(sum.first_seen).map(times::iso),
                        "last_seen": date(sum.last_seen).map(times::iso),
                        "deleted_files": sum.deleted,
                        "relation": if covers { "covers" } else { "inside" },
                        "overlap": overlap,
                        "policy": policies.get(key),
                    })
                })
                .collect();
            let mut below = children(index, &scope, &test, Per::Computer, stop)?;
            below.sort_unstable_by(|a, b| b.sum.packed.cmp(&a.sum.packed).then_with(|| a.name.cmp(&b.name)));
            let mut types = by_extension(index, &scope, &test, stop)?;
            let rest = if types.len() > TYPES { types.split_off(TYPES - 1) } else { vec![] };
            let kind = |name: Option<&str>, files: u64, packed: u64, size: u64| json!({"ext": name, "files": files, "physical": packed, "logical": size});
            let mut kinds: Vec<Value> = types.iter().map(|(name, s)| kind(Some(name), s.files, s.packed, s.size)).collect();
            if !rest.is_empty() {
                let add = |of: fn(&Sum) -> u64| rest.iter().map(|(_, s)| of(s)).sum::<u64>();
                kinds.push(kind(None, add(|s| s.files), add(|s| s.packed), add(|s| s.size)));
            }
            let covers = sources.iter().filter(|s| s["relation"] == "covers").count();
            Ok(json!({
                "prefix": path,
                "files": all.files,
                "physical": all.packed,
                "logical": all.size,
                "first_seen": if all.files > 0 { date(all.first_seen).map(times::iso) } else { None },
                "last_seen": if all.files > 0 { date(all.last_seen).map(times::iso) } else { None },
                "deleted_files": all.deleted,
                "versions": all.versions,
                "source_count": by_source.iter().filter(|(s, _)| only.as_ref().is_none_or(|o| *o == index.sources[*s].key)).count(),
                "children": below.iter().take(CHILDREN).map(|c| json!({"child": c.name, "physical": c.sum.packed, "files": c.sum.files, "is_folder": c.is_folder})).collect::<Vec<_>>(),
                "file_types": kinds,
                "last_30_days": grown(index, &scope, stop)?,
                "covers": covers,
                "sub_policies": sources.len() - covers,
                "max_overlap": sources.iter().filter_map(|s| s["overlap"].as_u64()).max().unwrap_or(0),
                // Only a folder that several sources back up as a whole comes back after a delete in one
                "multi_source": covers > 1,
                "sources": sources,
            }))
        })
        .await?;
    sent(out)
}

pub async fn folder_contents(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let limit = q.count("limit", 500).clamp(1, 2000);
    q.checked()?;
    check_kopia(&app, &repo)?;
    let Some(prefix) = q.text("prefix") else { return Err(Refusal::bad("prefix is required")) };
    let (path, filter) = (prefix.clone(), only_source(&q.text("source")));
    let rows = app
        .ask(&repo, move |index, stop| {
            let mut all = children(index, &Scope::folder(index, &path), &Test::new(index, &filter), Per::Computer, stop)?;
            all.sort_unstable_by(|a, b| (b.is_folder, b.sum.packed).cmp(&(a.is_folder, a.sum.packed)).then_with(|| a.name.cmp(&b.name)));
            all.truncate(limit);
            let by_rank: HashMap<u32, usize> = index.source_rank.iter().enumerate().map(|(s, rank)| (*rank, s)).collect();
            Ok(all
                .into_iter()
                .map(|c| {
                    json!({
                        "child": c.name,
                        "is_folder": c.is_folder,
                        "files": c.sum.files,
                        "physical": c.sum.packed,
                        "logical": c.sum.size,
                        "versions": c.sum.versions,
                        "last_seen": times::iso(index.rows.dates[c.sum.last_seen as usize]),
                        "deleted_files": c.sum.deleted,
                        "source": by_rank.get(&c.sum.source_rank).map(|s| index.sources[*s].key.clone()),
                    })
                })
                .collect::<Vec<_>>())
        })
        .await?;
    sent(json!({"prefix": prefix, "rows": rows}))
}

fn all_versions(b: &mut Body) -> bool {
    b.value.get("all_versions").is_none() || b.yes("all_versions")
}

pub async fn batch_detail(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let repo = b.needed("repo");
    let files = b.files("files");
    let all = all_versions(&mut b);
    b.checked()?;
    if files.is_empty() {
        return Err(Refusal::bad("no files specified"));
    }
    sent(app.ask(&repo, move |index, _| Ok(batch_of(index, &rows_of(index, &files), all, false))).await?)
}

/// The rows of files named by source and path, each once. Unknown ones are left out.
pub fn rows_of(index: &Index, files: &[(String, String)]) -> Vec<usize> {
    let mut rows: Vec<usize> = files.iter().filter_map(|(source, path)| row_of(index, source, path)).collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

pub fn batch_of(index: &Index, rows: &[usize], all_versions: bool, keep_copies: bool) -> Value {
    if rows.is_empty() {
        return json!({"found": false});
    }
    let b = batch(index, rows, all_versions, keep_copies);
    let mut out = json!({
        "found": true,
        "files": b.files,
        "distinct_content": b.contents,
        "sources": b.sources.iter().map(|s| index.sources[*s].key.as_str()).collect::<Vec<_>>(),
        "source_count": b.sources.len(),
        "versions": b.versions,
        "chunk_count": b.price.contents,
        "logical": b.size,
        "physical": b.price.packed,
        "freeable": b.price.freed,
        "shared": b.price.packed - b.price.freed,
        "all_versions": all_versions,
    });
    if keep_copies {
        out["kept"] = json!(b.price.kept);
    }
    out
}
