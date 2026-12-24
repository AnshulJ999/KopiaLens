//! The Tree: what is in a folder, over all snapshots, in the newest ones, or in a single one.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use kopialens_index::browse::{Changes, Listed, What, by_size, changed, flat, listing as entries_in, time_of, walk_down};
use kopialens_index::column::NONE;
use kopialens_index::history::IdTexts;
use kopialens_index::index::Index;
use kopialens_index::scope::{Child, Per, Scope, Sum, children};
use kopialens_index::search::{Filter, Test, split_extensions};
use serde::Serialize;
use serde_json::json;

use crate::asked::Asked;
use crate::listing::{Listing, Snapshot};
use crate::refusal::Refusal;
use crate::{Answer, Shared, sent, times};

const GB: u64 = 1_000_000_000;
const FLAT_FILES: usize = 20_000;

/// A line of the Tree. Which fields it has depends on the view.
#[derive(Serialize, Default)]
struct Line {
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    path: String,
    name: String,
    size: u64,
    physical: Option<u64>,
    files: u64,
    modified: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    versions: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_seen: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_id: Option<String>,
    #[serde(skip)]
    content: Option<u32>,
}

fn kind(is_folder: bool) -> &'static str {
    if is_folder { "folder" } else { "file" }
}

struct Asks {
    source: String,
    snapshot: Option<String>,
    prefix: String,
    mode: String,
    dedupe: bool,
    deleted_only: bool,
    over_gb: bool,
    ext: String,
    ext_exclude: String,
    flat: bool,
    week: Option<String>,
}

pub async fn tree(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let asks = Asks {
        source: q.text("source").unwrap_or_default(),
        snapshot: q.text("snapshot_id"),
        prefix: q.text_or("prefix", ""),
        mode: q.text_or("mode", "full"),
        dedupe: q.yes("dedupe"),
        deleted_only: q.yes("deleted_only"),
        over_gb: q.yes("over_gb"),
        ext: q.text_or("ext", ""),
        ext_exclude: q.text_or("ext_exclude", ""),
        flat: q.yes("flat"),
        week: q.text("week"),
    };
    q.checked()?;
    if asks.source.is_empty() {
        return Err(Refusal::bad("source is required"));
    }
    if asks.mode == "reclaimable" {
        return Err(Refusal::NotOurs);
    }
    let listing = app.listing(&repo)?;
    let (mut lines, mode) = app.ask(&repo, move |index, stop| lines(index, &listing, &asks, stop)).await?;
    if crate::free::hides_ids(&app, &repo) {
        lines.iter_mut().for_each(|l| l.content_id = None);
    }
    sent(json!({"children": lines, "mode": mode}))
}

fn lines(index: &Index, listing: &Listing, a: &Asks, stop: &AtomicBool) -> Result<(Vec<Line>, String), Refusal> {
    let everywhere = a.source == "*ALL*";
    let mode = if a.flat && !everywhere { "flat".to_owned() } else { a.mode.clone() };
    let filter = |latest_only: bool| Filter {
        sources: (!everywhere).then(|| vec![a.source.clone()]),
        deleted_only: a.deleted_only,
        latest_only,
        min_size: if a.over_gb { GB } else { 0 },
        extensions: split_extensions(&a.ext),
        without_extensions: split_extensions(&a.ext_exclude),
        ..Default::default()
    };
    let mut lines = if everywhere && a.week.is_some() {
        after_filter(of_changes(index, a, &in_week(index, listing, a.week.as_deref().unwrap_or_default())?, None, stop)?, a)
    } else if a.flat {
        flat_files(index, a, &filter(false), stop)?
    } else if everywhere && a.mode == "changed" {
        after_filter(of_changes(index, a, &newest_snapshots(index, listing), None, stop)?, a)
    } else if everywhere || a.mode == "all" {
        let (scope, filter) = (Scope::folder(index, &a.prefix), filter(everywhere && a.mode != "all"));
        let per = if everywhere { Per::Path } else { Per::Source };
        let mut all = children(index, &scope, &Test::new(index, &filter), per, stop)?;
        all.sort_unstable_by(by_size);
        all.into_iter().map(|c| of_sum(index, &scope, c)).collect()
    } else {
        let Some(snapshot) = &a.snapshot else { return Err(Refusal::bad("snapshot_id is required")) };
        after_filter(one_snapshot(index, listing, a, snapshot, stop)?, a)
    };
    if a.dedupe {
        let mut seen = HashSet::new();
        lines.retain(|l| l.kind == "folder" || l.content.is_none_or(|c| seen.insert(c)));
    }
    Ok((lines, mode))
}

fn path_of(scope: &Scope, name: &str) -> String {
    match scope.separator {
        Some(separator) => format!("{}{separator}{name}", scope.base),
        None => name.to_owned(),
    }
}

fn of_sum(index: &Index, scope: &Scope, c: Child<Sum>) -> Line {
    let seen = times::plain(index.rows.dates[c.sum.last_seen as usize]);
    Line {
        path: path_of(scope, &c.name),
        size: c.sum.size,
        physical: Some(c.sum.packed),
        files: c.sum.files,
        modified: seen.clone(),
        versions: Some((!c.is_folder).then_some(c.sum.most_versions)),
        last_seen: Some(seen),
        kind: kind(c.is_folder),
        name: c.name,
        ..Default::default()
    }
}

fn of_changes(index: &Index, a: &Asks, wanted: &[bool], source: Option<usize>, stop: &AtomicBool) -> Result<Vec<Line>, Refusal> {
    let scope = Scope::folder(index, &a.prefix);
    let line = |c: Child<Changes>| Line {
        path: path_of(&scope, &c.name),
        size: c.sum.size,
        physical: Some(c.sum.packed),
        files: c.sum.files,
        modified: time_of(c.sum.time).map(|t| times::plain(t.div_euclid(1000))).unwrap_or_default(),
        versions: Some((!c.is_folder).then_some(c.sum.most_versions)),
        last_seen: Some(times::plain(index.rows.dates[c.sum.last_seen as usize])),
        kind: kind(c.is_folder),
        name: c.name,
        ..Default::default()
    };
    Ok(changed(index, &scope, wanted, source, stop)?.into_iter().map(line).collect())
}

/// The newest listed snapshot of each source. One the index doesn't know yet has nothing to show.
fn newest_snapshots(index: &Index, listing: &Listing) -> Vec<bool> {
    let newest = |s: &[Snapshot]| s.iter().rev().max_by(|a, b| a.start.cmp(&b.start)).map(|s| s.id.clone());
    let ids: HashSet<String> = listing.sources.iter().filter_map(|(_, s)| newest(s)).collect();
    index.snapshots.id.iter().map(|id| ids.contains(id)).collect()
}

/// The snapshots taken in the seven days that end with this one.
fn in_week(index: &Index, listing: &Listing, day: &str) -> Result<Vec<bool>, Refusal> {
    let (from, to) = times::week_ending(day).ok_or_else(|| Refusal::failed(format!("Invalid isoformat string: '{day}'")))?;
    let ids: HashSet<&str> = listing.sources.iter().flat_map(|(_, s)| s).filter(|s| s.started.is_some_and(|t| (from..=to).contains(&t))).map(|s| s.id.as_str()).collect();
    Ok(index.snapshots.id.iter().map(|id| ids.contains(id.as_str())).collect())
}

fn flat_files(index: &Index, a: &Asks, filter: &Filter, stop: &AtomicBool) -> Result<Vec<Line>, Refusal> {
    let scope = Scope::path(index, &a.prefix);
    let mut ids = IdTexts::contents(index)?;
    let rows = flat(index, &scope, &Test::new(index, filter), FLAT_FILES, stop)?;
    let mut out = Vec::with_capacity(rows.len());
    // Ids are read in the order they stand on disk
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_unstable_by_key(|i| index.rows.object[rows[*i]]);
    let mut texts = vec![String::new(); rows.len()];
    for i in order {
        texts[i] = ids.get(index.rows.object[rows[i]])?;
    }
    for (row, id) in rows.into_iter().zip(texts) {
        let path = index.row_path(row);
        out.push(Line {
            source: Some(index.sources[index.rows.source.get(row) as usize].key.clone()),
            name: path.clone(),
            path,
            size: index.size(row),
            physical: Some(index.packed(row)),
            files: 1,
            modified: times::plain(index.last_seen(row)),
            kind: "file",
            content_id: Some(id),
            content: Some(index.rows.object[row]),
            ..Default::default()
        });
    }
    Ok(out)
}

fn one_snapshot(index: &Index, listing: &Listing, a: &Asks, snapshot: &str, stop: &AtomicBool) -> Result<Vec<Line>, Refusal> {
    let source = index.find_source(&a.source);
    let found = source.and_then(|s| index.snapshots.of(s).find(|i| index.snapshots.id[*i] == snapshot));
    let is_listed = listing.get(&a.source).is_some_and(|s| s.iter().any(|s| s.id == snapshot && s.root.is_some()));
    if a.mode != "changed" && !is_listed {
        return Err(Refusal::missing("snapshot root not found"));
    }
    let (Some(source), Some(found)) = (source, found) else { return if is_listed && a.mode != "changed" { Err(Refusal::NotOurs) } else { Ok(vec![]) } };
    if a.mode == "changed" {
        let mut wanted = vec![false; index.snapshots.id.len()];
        wanted[found] = true;
        return of_changes(index, a, &wanted, Some(source), stop);
    }
    let root = index.snapshots.root[found];
    if root == NONE {
        return Err(Refusal::NotOurs);
    }
    let from = &index.sources[source];
    let below = a.prefix.strip_prefix(from.root.as_str()).unwrap_or(&a.prefix);
    let Some(folder) = walk_down(index, root, below.split(from.separator).filter(|n| !n.is_empty()))? else { return Ok(vec![]) };

    let base = a.prefix.trim_end_matches(from.separator);
    let (mut contents, mut folders) = (IdTexts::contents(index)?, IdTexts::folders(index)?);
    let mut out = vec![];
    for Listed { name, time, what, .. } in entries_in(index, folder)? {
        let name = index.names.get(name).to_owned();
        let path = if a.prefix.is_empty() { name.clone() } else { format!("{base}{}{name}", from.separator) };
        let modified = time_of(time).map(times::kopia).unwrap_or_default();
        out.push(match what {
            What::Folder { folder: NONE, .. } => return Err(Refusal::NotOurs),
            What::Folder { folder, summary } => Line {
                path,
                name,
                size: summary.size.max(0) as u64,
                physical: None,
                files: summary.files.max(0) as u64,
                modified,
                kind: "folder",
                content_id: Some(folders.get(folder)?),
                ..Default::default()
            },
            What::File { is_link: true, .. } => continue,
            What::File { object, .. } => Line {
                path,
                name,
                size: index.contents.size[object as usize],
                physical: Some(index.object_packed[object as usize]),
                files: 1,
                modified,
                kind: "file",
                content_id: Some(contents.get(object)?),
                content: Some(object),
                ..Default::default()
            },
        });
    }
    Ok(out)
}

/// In the views of single snapshots the filters are for files only: folders stay, to go on through.
fn after_filter(lines: Vec<Line>, a: &Asks) -> Vec<Line> {
    let (only, without) = (extensions(&a.ext), extensions(&a.ext_exclude));
    if !a.over_gb && only.is_none() && without.is_none() {
        return lines;
    }
    let fits = |l: &Line| {
        let ext = l.name.rfind('.').filter(|at| *at > 0).map(|at| l.name[at + 1..].to_lowercase()).unwrap_or_default();
        !(a.over_gb && l.size < GB) && only.as_ref().is_none_or(|e| e.is_empty() || e.contains(&ext)) && !without.as_ref().is_some_and(|e| e.contains(&ext))
    };
    lines.into_iter().filter(|l| l.kind == "folder" || fits(l)).collect()
}

fn extensions(list: &str) -> Option<HashSet<String>> {
    (!list.is_empty()).then(|| list.split(',').filter(|e| !e.trim().is_empty()).map(|e| e.to_lowercase().trim_start_matches('.').to_owned()).collect())
}
