//! Search: files, folders ranked by what is in them, and both in one list.

use std::cmp::Ordering;
use std::sync::atomic::AtomicBool;

use axum::http::{HeaderValue, header};
use kopialens_index::groups::{By, Group, Levels, Wanted, group};
use kopialens_index::index::Index;
use kopialens_index::merged::{Merged, by_content, by_file};
use kopialens_index::search::{Filter, Page, Sort, Space, copies, files, split_extensions};
use kopialens_index::source::separator_of;
use serde::Serialize;
use serde_json::{Value, json};

use crate::asked::{Asked, Query};
use crate::refusal::Refusal;
use crate::{Answer, Shared, exports, sent, times, typed};

const GB: f64 = 1_000_000_000.0;
/// How far a list over all repositories can be paged: each of them has to return everything before it.
const ALL_REPOS_DEPTH: usize = 20_000;
const FOLDERS_IN_A_LIST: usize = 500;

#[derive(Clone, Copy, PartialEq)]
enum Rows {
    /// One per file and source.
    Each,
    ByFile,
    ByContent,
}

/// What the Search page asked for, the repository and the page aside.
#[derive(Clone)]
struct Question {
    filter: Filter,
    rows: Rows,
    /// The column as it was named.
    sort: String,
    descending: bool,
    check_disk: bool,
}

impl Question {
    fn column(&self) -> Sort {
        Sort::named(&self.sort).unwrap_or(Sort::Size)
    }

    fn page(&self, offset: usize, limit: usize) -> Page {
        Page { sort: self.column(), descending: self.descending, offset, limit }
    }
}

fn date(q: &Query, name: &str) -> Result<Option<i64>, Refusal> {
    q.text(name).map(|text| filter_date(name, &text)).transpose()
}

/// A date of a filter. A range that ends on a day includes that day.
pub fn filter_date(name: &str, text: &str) -> Result<i64, Refusal> {
    let read = if name == "date_to" { times::read_end(text) } else { times::read(text) };
    read.ok_or_else(|| Refusal::bad(format!("{name}: {text:?} isn't a date")))
}

/// Which files are meant. `min_gb`, `max_gb`: what their sizes are called, since a list of folders has sizes of its own.
fn filter(q: &mut Query, min_gb: &str, max_gb: &str) -> Result<Filter, Refusal> {
    let bytes = |gb: f64| (gb * GB) as u64;
    let (over_gb, min_gb, max_gb) = (q.number("over_gb", 0.0), q.number(min_gb, 0.0), q.number(max_gb, 0.0));
    Ok(Filter {
        typed: typed::conditions(&q.text_or("q", ""), q.text("words").as_deref(), typed::KOPIA)?,
        deleted_only: q.yes("deleted_only"),
        latest_only: false,
        min_size: if min_gb != 0.0 { bytes(min_gb) } else { bytes(over_gb) },
        max_size: bytes(max_gb),
        sources: q.text("source").map(|list| list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()),
        extensions: split_extensions(&q.text_or("ext", "")),
        without_extensions: split_extensions(&q.text_or("ext_exclude", "")),
        min_versions: q.count("min_versions", 0) as u32,
        at_paths: q.count("shared_min", 0) as u32,
        seen_from: date(q, "date_from")?,
        seen_to: date(q, "date_to")?,
        first_from: date(q, "first_from")?,
    })
}

/// What the server understood of the text, for the page's filters to stay in step with it.
fn understood(q: &Query) -> Value {
    typed::understood(&q.text_or("q", ""), q.text("words").as_deref(), typed::KOPIA)
}

fn question(q: &mut Query) -> Result<Question, Refusal> {
    let (largest, dedupe) = (q.yes("largest"), q.yes("dedupe"));
    let mut filter = filter(q, "min_gb", "max_gb")?;
    if largest && filter.min_size == 0 {
        filter.min_size = 1;
    }
    Ok(Question {
        filter,
        rows: match (dedupe, q.text_or("dedupe_by", "path").as_str()) {
            (false, _) => Rows::Each,
            (true, "content") => Rows::ByContent,
            (true, _) => Rows::ByFile,
        },
        sort: q.text_or("sort", "size"),
        descending: !q.text_or("dir", "desc").eq_ignore_ascii_case("asc"),
        check_disk: q.yes("confirm_exists"),
    })
}

#[derive(Serialize, Clone)]
struct FileLine {
    source: String,
    full_path: String,
    name: String,
    ext: String,
    size: u64,
    physical: u64,
    exclusive: Option<u64>,
    versions: u32,
    first_seen: String,
    last_seen: String,
    in_latest: bool,
    copies: u32,
    sources: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_disk: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repo: Option<String>,
    /// There when the list is sorted by it; null when a piece list is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    stored_all_versions: Option<Option<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frees_all_versions: Option<Option<u64>>,
    #[serde(skip)]
    first: i64,
    #[serde(skip)]
    last: i64,
}

struct Found {
    lines: Vec<FileLine>,
    total: u64,
}

/// One page of rows, and how many there are. `true`: the row's copies aren't counted yet.
fn rows_of(index: &Index, q: &Question, page: Page, stop: &AtomicBool) -> Result<(u64, Vec<(Merged, bool)>), Refusal> {
    Ok(match q.rows {
        Rows::Each => {
            let hits = files(index, &q.filter, page, stop)?;
            (hits.total, hits.rows.into_iter().map(|r| (Merged::of(index, r), true)).collect())
        }
        Rows::ByFile => {
            let hits = by_file(index, &q.filter, page, stop)?;
            (hits.total, hits.rows.into_iter().map(|m| (m, true)).collect())
        }
        Rows::ByContent => {
            let hits = by_content(index, &q.filter, page, stop)?;
            (hits.total, hits.rows.into_iter().map(|m| (m, false)).collect())
        }
    })
}

fn find(index: &Index, q: &Question, offset: usize, limit: usize, stop: &AtomicBool) -> Result<Found, Refusal> {
    let page = q.page(offset, limit);
    let (total, rows) = rows_of(index, q, page, stop)?;
    let sort = page.sort;
    let space = Space::for_sort(index, sort);
    // Copies are counted over the whole repository, except where the rows already are contents
    let objects: Vec<u32> = rows.iter().filter(|r| r.1).map(|r| index.rows.object[r.0.row]).collect();
    let copies = if objects.is_empty() { Default::default() } else { copies(index, &objects) };
    let lines = rows
        .into_iter()
        .map(|(m, count)| {
            let name = index.rows.name[m.row];
            let folded = index.names.folded(name);
            let (first, last) = (index.rows.dates[m.first_seen as usize], index.rows.dates[m.last_seen as usize]);
            let (paths, sources) = if count { copies.get(&index.rows.object[m.row]).copied().unwrap_or((1, 1)) } else { (m.paths, m.sources) };
            FileLine {
                source: index.sources[index.rows.source.get(m.row) as usize].key.clone(),
                full_path: index.file_path(m.folder, name),
                name: index.names.get(name).to_owned(),
                ext: kopialens_index::text::extension(folded).to_owned(),
                size: m.size,
                physical: m.packed,
                exclusive: None,
                versions: m.versions,
                first_seen: times::iso(first),
                last_seen: times::iso(last),
                in_latest: m.latest,
                copies: paths,
                sources,
                on_disk: None,
                repo: None,
                stored_all_versions: (sort == Sort::Stored).then(|| m.space.or_else(|| space.of(m.folder, m.row))),
                frees_all_versions: (sort == Sort::Freed).then(|| m.space.or_else(|| space.of(m.folder, m.row))),
                first,
                last,
            }
        })
        .collect();
    Ok(Found { lines, total })
}

/// What a list sorted by a file's space says about itself. It covers every file, so it is always there.
fn about_ranks(index: &Index, sort: &str) -> Value {
    let is_space = matches!(sort, "stored" | "frees");
    json!({"available": is_space, "kind": is_space.then_some(sort), "count": if is_space { index.rows.name.len() } else { 0 }})
}

pub async fn search(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let (limit, offset) = (q.count("limit", 500), q.count("offset", 0));
    let question = question(&mut q);
    q.checked()?;
    let question = question?;
    let check_disk = question.check_disk && !app.is_demo && app.repos.list().get(&repo).is_some_and(|r| !r.demo);
    let (mut found, ranked) = app.ask(&repo, move |index, stop| Ok((find(index, &question, offset, limit, stop)?, about_ranks(index, &question.sort)))).await?;
    if check_disk {
        found.lines.iter_mut().for_each(|l| l.on_disk = Some(std::path::Path::new(&l.full_path).exists()));
    }
    sent(json!({"results": found.lines, "total": found.total, "offset": offset, "limit": limit, "ranked": ranked, "typed": understood(&q)}))
}

/// The whole list as a CSV file, written while it is being sent.
pub async fn export(app: Shared, asked: Asked) -> Answer {
    const LINES: usize = 2_000_000;
    const AT_ONCE: usize = 5000;
    const HEADER: [&str; 13] =
        ["Path", "Size", "Physical (latest)", "Src", "Stored (all versions)", "Frees (all versions)", "Ext", "Versions", "Copies", "Last seen", "First seen", "On disk", "Source"];
    let mut q = asked.query();
    let repo = q.needed("repo");
    let question = question(&mut q);
    q.checked()?;
    let mut question = question?;
    if question.sort == "name" {
        question.sort = "full_path".into();
    }
    let record = app.repo(&repo)?;
    let now = crate::policies::local_time(&app, None).unwrap_or_default();
    let name = exports::name_from_page(&q.text_or("filename", ""), "csv").unwrap_or_else(|| exports::name("search", &q.text_or("q", ""), &record.label(), "csv", now));
    let index = app.indexes.get(&repo).await?;
    let (pen, body) = exports::written();
    tokio::task::spawn_blocking(move || {
        let index = &*index;
        let mut text = String::new();
        exports::csv_line(&mut text, HEADER);
        if !pen.write(std::mem::take(&mut text)) {
            return;
        }
        let rows = match rows_of(index, &question, question.page(0, LINES), &AtomicBool::new(false)) {
            Ok(rows) => rows.1,
            Err(e) => return tracing::error!("a list couldn't be exported: {e:?}"),
        };
        let objects: Vec<u32> = rows.iter().map(|r| index.rows.object[r.0.row]).collect();
        let copies = if question.rows == Rows::ByContent { Default::default() } else { copies(index, &objects) };
        let (stored, freed) = (Space::for_sort(index, Sort::Stored), Space::for_sort(index, Sort::Freed));
        for part in rows.chunks(AT_ONCE) {
            for (m, _) in part {
                let (paths, sources) = copies.get(&index.rows.object[m.row]).copied().unwrap_or((m.paths, m.sources));
                let number = |n: Option<u64>| n.map(|n| n.to_string()).unwrap_or_default();
                let name = index.rows.name[m.row];
                let date = |place: u32| times::here(index.rows.dates[place as usize]);
                let fields = [
                    index.file_path(m.folder, name),
                    m.size.to_string(),
                    m.packed.to_string(),
                    sources.to_string(),
                    number(stored.of(m.folder, m.row)),
                    number(freed.of(m.folder, m.row)),
                    kopialens_index::text::extension(index.names.folded(name)).to_owned(),
                    m.versions.to_string(),
                    paths.to_string(),
                    date(m.last_seen),
                    date(m.first_seen),
                    if m.latest { "yes" } else { "deleted" }.to_owned(),
                    index.sources[index.rows.source.get(m.row) as usize].key.clone(),
                ];
                exports::csv_line(&mut text, fields.iter().map(String::as_str));
            }
            if !pen.write(std::mem::take(&mut text)) {
                return;
            }
        }
    });
    let mut response = axum::response::Response::new(body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

/// One list over every repository. Each returns everything up to the page's end, so it can't go on for ever.
pub async fn all_repos(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (limit, offset) = (q.count("limit", 500), q.count("offset", 0));
    let question = question(&mut q);
    q.checked()?;
    let mut question = question?;
    question.filter.sources = None;
    question.check_disk = false;
    if offset + limit > ALL_REPOS_DEPTH {
        return Err(Refusal::bad("Across all repositories, results stop at 20,000. Narrow the search to see more."));
    }
    if Sort::named(&question.sort).is_none_or(|s| matches!(s, Sort::Stored | Sort::Freed)) {
        question.sort = "physical".into();
    }
    let (mut lines, mut total, mut searched, mut skipped) = (vec![], 0, vec![], vec![]);
    for repo in app.repos.list().all.iter().filter(|r| r.kind == "kopia") {
        let mine = question.clone();
        match app.ask(&repo.id, move |index, stop| find(index, &mine, 0, offset + limit, stop)).await {
            Ok(found) => {
                total += found.total;
                lines.extend(found.lines.into_iter().map(|l| FileLine { repo: Some(repo.id.clone()), ..l }));
                searched.push(repo.id.clone());
            }
            Err(Refusal::NotOurs) => return Err(Refusal::NotOurs),
            Err(Refusal::Index(e)) => {
                let reason = match e {
                    kopialens_index::Error::NoIndex => "NoIndex".to_owned(),
                    kopialens_index::Error::Locked => "StoreLocked".to_owned(),
                    other => other.to_string(),
                };
                skipped.push(json!({"repo": repo.id, "reason": reason}));
            }
            Err(other) => return Err(other),
        }
    }
    let sort = question.column();
    lines.sort_by(|a, b| {
        let chosen = compare(a, b, sort);
        (if question.descending { chosen.reverse() } else { chosen }).then_with(|| a.full_path.cmp(&b.full_path))
    });
    let page: Vec<FileLine> = lines.into_iter().skip(offset).take(limit).collect();
    sent(
        json!({"results": page, "total": total, "offset": offset, "limit": limit, "sort": question.sort, "searched": searched, "skipped": skipped, "max_depth": ALL_REPOS_DEPTH, "typed": understood(&q)}),
    )
}

fn compare(a: &FileLine, b: &FileLine, sort: Sort) -> Ordering {
    match sort {
        Sort::Size => a.size.cmp(&b.size),
        Sort::Physical => a.physical.cmp(&b.physical),
        Sort::Path => a.full_path.cmp(&b.full_path),
        Sort::Name => a.name.cmp(&b.name),
        Sort::Extension => a.ext.cmp(&b.ext),
        Sort::Versions => a.versions.cmp(&b.versions),
        Sort::LastSeen => a.last.cmp(&b.last),
        Sort::FirstSeen => a.first.cmp(&b.first),
        Sort::Latest => a.in_latest.cmp(&b.in_latest),
        Sort::Source => a.source.cmp(&b.source),
        // Not offered over all repositories
        Sort::Stored | Sort::Freed => Ordering::Equal,
    }
}

/// Which folders a list asks for.
struct Folders {
    depth: i64,
    mode: String,
    wanted: Wanted,
}

fn folders_asked(q: &mut Query, min_gb: &str, min_files: &str) -> Folders {
    let depth = q.whole("depth", 3);
    let min_packed = (q.number(min_gb, 0.0) * GB) as u64;
    let min_files = q.count(min_files, 0) as u64;
    let min_depth = q.whole("min_depth", 0);
    let loose = q.yes("loose");
    let mode = match q.text_or("mode", "deepest").as_str() {
        known @ ("nested" | "own") => known.to_owned(),
        _ => "deepest".to_owned(),
    };
    let levels = match mode.as_str() {
        "nested" => Levels::Nested,
        "own" => Levels::Own,
        _ => Levels::Deepest { loose },
    };
    let level = |n: i64| u32::try_from(n.max(1)).unwrap_or(u32::MAX);
    let wanted = Wanted { levels, from: level(min_depth), to: level(depth), min_packed, min_files, by: By::Packed, descending: true, limit: FOLDERS_IN_A_LIST };
    Folders { depth: depth.max(1), mode, wanted }
}

/// The source filter of folder lists is a single one, taken as it is written.
fn for_folders(q: &Query, filter: Filter) -> Filter {
    Filter { sources: q.text("source").map(|s| vec![s]), ..filter }
}

#[derive(Serialize)]
struct FolderLine {
    folder: String,
    loose: bool,
    phys: u64,
    logical: u64,
    files: u64,
    deleted_files: u64,
    last_seen: String,
    first_seen: String,
    excl: u64,
    sources: u32,
    source: Option<String>,
    physical: Option<u64>,
    /// What is missing, the page asks for row by row: the first two for a very large folder, and the versions.
    physical_all: Option<u64>,
    /// When the folder alone goes, and when the identical copies elsewhere go too.
    freeable: Option<u64>,
    freeable_with_copies: Option<u64>,
    folder_versions: Option<u64>,
}

fn folder_line(index: &Index, g: &Group) -> FolderLine {
    FolderLine {
        folder: index.shown_path(g.folder),
        loose: g.loose,
        phys: g.sum.packed,
        logical: g.sum.size,
        files: g.sum.files,
        deleted_files: g.sum.deleted,
        last_seen: times::iso(index.rows.dates[g.sum.last_seen as usize]),
        first_seen: times::iso(index.rows.dates[g.sum.first_seen as usize]),
        excl: 0,
        sources: g.sources,
        source: g.source.map(|s| index.sources[s].key.clone()),
        physical: Some(g.packed),
        physical_all: g.stored,
        freeable: g.freed.map(|f| f.alone),
        freeable_with_copies: g.freed.map(|f| f.with_copies),
        folder_versions: None,
    }
}

pub async fn folders(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let filter = filter(&mut q, "file_min_gb", "file_max_gb");
    let mut asks = folders_asked(&mut q, "min_gb", "min_files");
    asks.wanted.limit = q.count("limit", 500);
    asks.wanted.by = match q.text_or("sort", "physical").as_str() {
        "logical" => By::Size,
        "files" => By::Files,
        _ => By::Packed,
    };
    asks.wanted.descending = q.text_or("direction", "desc") != "asc";
    q.checked()?;
    let filter = for_folders(&q, filter?);
    let wanted = asks.wanted;
    let rows = app.ask(&repo, move |index, stop| Ok(group(index, &filter, &wanted, stop)?.iter().map(|g| folder_line(index, g)).collect::<Vec<_>>())).await?;
    sent(json!({"rows": rows, "depth": asks.depth, "mode": asks.mode, "typed": understood(&q)}))
}

#[derive(Serialize)]
struct FolderInList {
    kind: &'static str,
    full_path: String,
    name: String,
    loose: bool,
    size: u64,
    physical: Option<u64>,
    files: u64,
    deleted_files: u64,
    last_seen: String,
    first_seen: String,
    sources: u32,
    source: Option<String>,
    stored_all_versions: Option<u64>,
    frees_all_versions: Option<u64>,
    frees_with_copies: Option<u64>,
    versions: Option<u64>,
    #[serde(skip)]
    first: i64,
    #[serde(skip)]
    last: i64,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Line {
    File(FileLine),
    Folder(FolderInList),
}

enum Place<'a> {
    Number(u64),
    Text(&'a str),
    Moment(i64),
}

impl Line {
    fn last(&self) -> i64 {
        match self {
            Line::File(f) => f.last,
            Line::Folder(f) => f.last,
        }
    }

    /// The value it is placed by.
    fn value(&self, sort: Sort) -> Option<Place<'_>> {
        Some(match self {
            Line::File(f) => match sort {
                Sort::Size => Place::Number(f.size),
                Sort::Physical => Place::Number(f.physical),
                Sort::Versions => Place::Number(f.versions as u64),
                Sort::Path => Place::Text(&f.full_path),
                Sort::Name => Place::Text(&f.name),
                Sort::Source => Place::Text(&f.source),
                Sort::LastSeen => Place::Moment(f.last),
                Sort::FirstSeen => Place::Moment(f.first),
                Sort::Stored => Place::Number(f.stored_all_versions??),
                Sort::Freed => Place::Number(f.frees_all_versions??),
                Sort::Extension | Sort::Latest => return None,
            },
            Line::Folder(f) => match sort {
                Sort::Size => Place::Number(f.size),
                Sort::Physical => Place::Number(f.physical?),
                Sort::Path => Place::Text(&f.full_path),
                Sort::Name => Place::Text(&f.name),
                Sort::Source => Place::Text(f.source.as_deref()?),
                Sort::LastSeen => Place::Moment(f.last),
                Sort::FirstSeen => Place::Moment(f.first),
                Sort::Stored => Place::Number(f.stored_all_versions?),
                Sort::Freed => Place::Number(f.frees_all_versions?),
                Sort::Versions | Sort::Extension | Sort::Latest => return None,
            },
        })
    }
}

/// By value with the empty ones last, then by last backup, newest first. Lines equal in both stay as they are.
fn place(a: &Line, b: &Line, sort: Sort, descending: bool) -> Ordering {
    let turned = |o: Ordering| if descending { o.reverse() } else { o };
    let chosen = match (a.value(sort), b.value(sort)) {
        (Some(Place::Number(x)), Some(Place::Number(y))) => turned(x.cmp(&y)),
        (Some(Place::Text(x)), Some(Place::Text(y))) => turned(x.cmp(y)),
        (Some(Place::Moment(x)), Some(Place::Moment(y))) => turned(x.cmp(&y)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => Ordering::Equal,
    };
    chosen.then(b.last().cmp(&a.last()))
}

fn last_name(path: &str) -> &str {
    let separator = separator_of(path);
    path.trim_end_matches(separator).rsplit(separator).next().unwrap_or_default()
}

/// Files and folders in one list. Files page as in a search; each folder is put on the page its place falls on.
pub async fn mixed(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let mut asks = folders_asked(&mut q, "folder_min_gb", "folder_min_files");
    let (limit, offset) = (q.count("limit", 500), q.count("offset", 0));
    let question = question(&mut q);
    q.checked()?;
    let question = question?;
    let filter = for_folders(&q, question.filter.clone());
    let descending = q.text_or("dir", "desc") != "asc";
    asks.wanted.by = match question.sort.as_str() {
        "size" => By::Size,
        "stored" => By::Stored,
        "frees" => By::Freed,
        _ => By::Packed,
    };
    asks.wanted.descending = descending;

    let (lines, total, folders) = app
        .ask(&repo, move |index, stop| {
            // Folders have no place in the other columns: they stand before all files
            let placed = matches!(
                question.column(),
                Sort::Size | Sort::Physical | Sort::Path | Sort::Name | Sort::LastSeen | Sort::FirstSeen | Sort::Source | Sort::Versions | Sort::Stored | Sort::Freed
            ) && Sort::named(&question.sort).is_some();
            let before = placed && offset > 0;
            let mut found = if before { find(index, &question, offset - 1, limit + 1, stop)? } else { find(index, &question, offset, limit, stop)? };
            let previous = (before && !found.lines.is_empty()).then(|| Line::File(found.lines.remove(0)));
            let groups = group(index, &filter, &asks.wanted, stop)?;
            let count = groups.len();
            let folders = groups.iter().map(|g| {
                let l = folder_line(index, g);
                Line::Folder(FolderInList {
                    kind: "folder",
                    name: last_name(&l.folder).to_owned(),
                    full_path: l.folder,
                    loose: l.loose,
                    size: l.logical,
                    physical: l.physical,
                    files: l.files,
                    deleted_files: l.deleted_files,
                    last_seen: l.last_seen,
                    first_seen: l.first_seen,
                    sources: l.sources,
                    source: l.source,
                    stored_all_versions: l.physical_all,
                    frees_all_versions: l.freeable,
                    frees_with_copies: l.freeable_with_copies,
                    versions: None,
                    first: index.rows.dates[g.sum.first_seen as usize],
                    last: index.rows.dates[g.sum.last_seen as usize],
                })
            });
            let files: Vec<Line> = found.lines.into_iter().map(Line::File).collect();
            let sort = question.column();
            if !placed {
                let mut all: Vec<Line> = if offset == 0 { folders.collect() } else { vec![] };
                all.extend(files);
                return Ok((all, found.total, count));
            }
            // Each page takes the folders from the file before it up to its last file, so that every folder is on one page
            let is_last_page = (offset + files.len()) as u64 >= found.total;
            let mine: Vec<Line> = folders
                .filter(|f| {
                    previous.as_ref().is_none_or(|p| place(f, p, sort, descending).is_ge()) && (is_last_page || files.last().is_none_or(|l| place(f, l, sort, descending).is_lt()))
                })
                .collect();
            let mut all = files;
            all.extend(mine);
            all.sort_by(|a, b| place(a, b, sort, descending));
            Ok((all, found.total, count))
        })
        .await?;
    sent(json!({"results": lines, "total": total, "folders": folders, "offset": offset, "limit": limit, "typed": understood(&q)}))
}
