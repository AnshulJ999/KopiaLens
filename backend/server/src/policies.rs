//! The Policies tab and the exclusion panels: what every policy says, what a change would do, and what
//! rules keep out of the backups. Nothing here changes a policy.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::http::StatusCode;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use kopialens_index::Error;
use kopialens_index::history::IdTexts;
use kopialens_index::ignore::{self, Kept, Matcher, Rule, quoted};
use kopialens_index::index::Index;
use kopialens_index::matching::latest_called;
use kopialens_index::scope::Scope;
use kopialens_index::source::Source;
use kopialens_index::text::lower;
use kopialens_state::audit::Entry;
use serde_json::{Map, Value, json};

use crate::asked::{Asked, Body};
use crate::cron;
use crate::kopia;
use crate::layers::{Book, IgnoreFile, Known, Origin, Reach, is_in, rules_in, who};
use crate::listing::Listing;
use crate::policy::{self, Defined, GLOBAL, above, applied, changed_rules, counts, edited, faults, is_unset, splitters, summary, texts};
use crate::policy_fields::FIELDS;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::retention::kept;
use crate::targets::{Shape, Wanted, targets, variants};
use crate::touched::Question;
use crate::{Answer, App, Shared, disk, sent, times};

/// Rules priced in one request that a person waits for.
const RULES_PRICED: usize = 32;
const EXAMPLES: usize = 5000;
const SOURCES_SHOWN: usize = 200;

/// Seconds the policies are good for. Older ones are still shown, while kopia is asked again.
const FRESH: f64 = 3600.0;

#[derive(Default)]
pub struct Policies {
    /// With the time they were read.
    defined: Mutex<HashMap<String, (f64, Arc<Defined>)>>,
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    files: Mutex<HashMap<String, Found>>,
    /// How often each repository's policies have changed. An answer of kopia's from before a change isn't kept after it.
    changes: Mutex<HashMap<String, u64>>,
}

/// The ignore files of one index, for the names that were looked for.
struct Found {
    index: Weak<Index>,
    names: Vec<String>,
    files: Arc<Vec<IgnoreFile>>,
}

impl Policies {
    /// One write at a time per repository.
    fn turn(&self, repo: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner).entry(repo.to_owned()).or_default().clone()
    }

    /// The next question reads the policies from kopia again.
    pub fn forget(&self, app: &App, repo: &Repo) {
        let mut changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        *changes.entry(repo.id.clone()).or_default() += 1;
        app.saved.forget(&saved_name(repo));
        let repo = &repo.id;
        self.defined.lock().unwrap_or_else(PoisonError::into_inner).remove(repo);
        self.files.lock().unwrap_or_else(PoisonError::into_inner).remove(repo);
    }

    /// Every policy of a repository, as kopia exports them.
    fn defined(&self, app: &App, repo: &Repo) -> Result<Arc<Defined>, Refusal> {
        if let Some((at, known)) = self.defined.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id) {
            if !repo.demo && app.now() - at > FRESH {
                app.behind(format!("policies {}", repo.id), repo, |app, repo| {
                    app.kopia.touches.settle(repo);
                    let _ = keep_current(app, repo, 0.0);
                });
            }
            return Ok(known.clone());
        }
        match self.saved(app, repo) {
            Some((_, all)) => Ok(all),
            None => self.read(app, repo).map(|(all, _)| all),
        }
    }

    /// What was read before the last start, and when.
    fn saved(&self, app: &App, repo: &Repo) -> Option<(f64, Arc<Defined>)> {
        let (at, kept) = app.saved.get(&saved_name(repo)).filter(|_| !repo.demo)?;
        let all = Arc::new(serde_json::from_value::<Defined>(kept).ok()?);
        self.defined.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone(), (at, all.clone()));
        Some((at, all))
    }

    /// What is known, however old it is, and when it was read. Never starts kopia.
    fn known(&self, app: &App, repo: &Repo) -> Option<(f64, Arc<Defined>)> {
        let known = self.defined.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).cloned();
        known.or_else(|| self.saved(app, repo))
    }

    /// Asks kopia. What it can't export now doesn't replace what is known. With the export as kopia wrote it.
    fn read(&self, app: &App, repo: &Repo) -> Result<(Arc<Defined>, String), Refusal> {
        let before = self.changes.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id).copied();
        let mark = app.kopia.touches.before(repo, Question::Policies);
        let reply = app.kopia.read(repo, &["policy", "export"])?;
        if reply.rc != 0 && !repo.demo {
            return Err(Refusal::failed(format!("kopia couldn't export the policies: {}", crate::web::last_words(&reply.err))));
        }
        let all: Defined = if reply.rc == 0 { serde_json::from_str(&reply.out).map_err(|e| Refusal::failed(e.to_string()))? } else { Defined::new() };
        let all = Arc::new(all);
        let changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        if changes.get(&repo.id).copied() == before {
            if !repo.demo {
                app.saved.put(&saved_name(repo), &json!(*all));
            }
            self.defined.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone(), (app.now(), all.clone()));
            app.kopia.touches.keep(repo, Question::Policies, mark);
        }
        Ok((all, reply.out))
    }
}

/// Reads the policies again if they can have changed, but not more often than after `every` seconds: each backup changes a
/// repository, and hardly ever its policies.
pub fn keep_current(app: &App, repo: &Repo, every: f64) -> Result<(), Refusal> {
    let known = app.policies.known(app, repo);
    if known.as_ref().is_some_and(|(at, _)| app.kopia.touches.is_same(repo, Question::Policies, app.now() - at)) {
        if let Some(known) = app.policies.defined.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&repo.id) {
            known.0 = app.now();
        }
        return Ok(());
    }
    if known.is_some_and(|(at, _)| app.now() - at < every) {
        return Ok(());
    }
    app.policies.read(app, repo).map(drop)
}

fn saved_name(repo: &Repo) -> String {
    format!("policies_repo{}", repo.id)
}

pub fn defined(app: &App, repo: &Repo) -> Result<Arc<Defined>, Refusal> {
    app.policies.defined(app, repo)
}

/// The same from kopia, whatever is known already, and its export as it wrote it.
pub fn read_again(app: &App, repo: &Repo) -> Result<(Arc<Defined>, String), Refusal> {
    app.policies.read(app, repo)
}

/// The ignore files in the newest snapshots, with their rules.
async fn ignore_files(app: &Shared, repo: &Repo, defined: &Defined) -> Result<Arc<Vec<IgnoreFile>>, Refusal> {
    let index = match app.indexes.get(&repo.id).await {
        Err(Refusal::Index(Error::NoIndex)) => return Ok(Arc::default()),
        other => other?,
    };
    let names = Book::names_of_files(defined);
    if let Some(found) = app.policies.files.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id)
        && std::ptr::eq(found.index.as_ptr(), Arc::as_ptr(&index))
        && found.names == names
    {
        return Ok(found.files.clone());
    }
    let (state, record, folded, of) = (app.clone(), repo.clone(), names.iter().map(|n| lower(n)).collect::<Vec<_>>(), index.clone());
    let files = tokio::task::spawn_blocking(move || read_ignore_files(&state, &record, &of, &folded)).await.map_err(Refusal::crashed)??;
    let files = Arc::new(files);
    app.policies.files.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone(), Found { index: Arc::downgrade(&index), names, files: files.clone() });
    Ok(files)
}

/// Reads the ignore files a new index brought and looks for others on this computer's disk, so that no page has to wait
/// for them.
pub fn read_new_ignore_files(app: &Shared, repo: &Repo, defined: &Defined) -> Result<(), Refusal> {
    let all = app.handle.block_on(ignore_files(app, repo, defined))?;
    if repo.demo {
        return Ok(());
    }
    let index = app.handle.block_on(app.indexes.get(&repo.id))?;
    let (before, backed_up): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|f| f.is_on_disk);
    let now = on_this_disk(app, repo, &index, &Book::names_of_files(defined), &backed_up, &before);
    if now != before {
        app.saved.put(&on_disk_name(repo), &json!(now));
        app.policies.files.lock().unwrap_or_else(PoisonError::into_inner).remove(&repo.id);
    }
    Ok(())
}

/// The same for indexes of an earlier version that were taken over, since no run follows them soon.
pub fn read_ignore_files_of(app: &Shared, taken: &[String]) {
    for repo in taken.iter().filter_map(|id| app.repo(id).ok()).filter(|r| !r.demo) {
        if let Err(e) = read_again(app, &repo).and_then(|(defined, _)| read_new_ignore_files(app, &repo, &defined)) {
            tracing::warn!("repository {}: its ignore files weren't read: {}", repo.id, e.sentence());
        }
    }
}

fn on_disk_name(repo: &Repo) -> String {
    format!("ignore_files_on_disk_repo{}", repo.id)
}

/// No file with rules is larger.
const LARGEST_FILE: u64 = 4 << 20;
/// Files of one name that are looked for below one folder.
const MOST_OF_A_NAME: usize = 1000;

/// Ignore files in this computer's own sources that the backups don't hold. Everything and the lists of drives are always
/// asked, KopiaLens's own scanner only when somebody chose that, since it goes through every folder. Where a drive that is
/// searched doesn't answer in time, what was known before still counts.
fn on_this_disk(app: &App, repo: &Repo, index: &Index, names: &[String], backed_up: &[IgnoreFile], before: &[IgnoreFile]) -> Vec<IgnoreFile> {
    let is_allowed = match disk::provider(app) {
        Some(disk::Provider::Everything) => true,
        Some(disk::Provider::Scan) => app.own.settings.get("disk_ignore_search") == json!(true),
        None => false,
    };
    let may = |root: &str| is_allowed || crate::drive_lists::has(app, root);
    let here = client_of(app, repo).ok().and_then(|c| c["host"].as_str().map(str::to_lowercase)).filter(|h| !h.is_empty());
    let Some(here) = here.filter(|_| !names.is_empty()) else { return vec![] };
    let there = crate::host::folders_there(index.sources.iter().filter(|s| s.host == here).map(|s| s.root.clone()));
    let ours: Vec<&Source> = index.sources.iter().filter(|s| s.host == here && there.get(&s.root) == Some(&true)).collect();
    let silent: Vec<&Source> = index.sources.iter().filter(|s| s.host == here && !there.contains_key(&s.root) && may(&s.root)).collect();
    let holds = |s: &Source, path: &str| is_in(path, &s.root, s.separator, !s.case_sensitive);
    // One inside another is searched with it
    let mut tops: Vec<&Source> = vec![];
    for s in &ours {
        if !tops.iter().any(|t| holds(t, &s.root)) {
            tops.retain(|t| !holds(s, &t.root));
            tops.push(s);
        }
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut out: Vec<IgnoreFile> = before.iter().filter(|f| silent.iter().any(|s| s.key == f.source)).cloned().collect();
    for top in tops.into_iter().filter(|t| may(&t.root)) {
        let (found, is_all) = disk::find(app, &top.root, &names, false, MOST_OF_A_NAME * names.len());
        if !is_all {
            tracing::warn!("repository {}: not all of {} was searched for ignore files, so some may be missing", repo.id, top.root);
        }
        for path in found.into_iter().filter(|h| !h.is_folder).map(|h| h.path) {
            let name = path.rsplit(top.separator).next().unwrap_or_default().to_owned();
            let fits = |s: &&&Source| holds(s, &path) && names.iter().any(|n| if s.case_sensitive { *n == name } else { lower(n) == lower(&name) });
            let mut of: Vec<&&Source> = ours.iter().filter(fits).collect();
            of.retain(|s| !backed_up.iter().any(|f| f.source == s.key && f.path == path));
            if of.is_empty() {
                continue;
            }
            let (rules, error) = match rules_on_disk(&path) {
                Ok(rules) => (rules, None),
                Err(why) => (vec![], Some(why)),
            };
            out.extend(of.iter().map(|s| IgnoreFile {
                source: s.key.clone(),
                path: path.clone(),
                name: name.clone(),
                rules: rules.clone(),
                error: error.clone(),
                is_on_disk: true,
            }));
        }
    }
    out.sort_by(|a: &IgnoreFile, b| (&a.source, &a.path).cmp(&(&b.source, &b.path)));
    out
}

fn rules_on_disk(path: &str) -> Result<Vec<String>, String> {
    let about = std::fs::metadata(path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "not readable".into() } else { e.to_string() })?;
    if about.len() > LARGEST_FILE {
        return Err("file too large to be an ignore file".into());
    }
    std::fs::read(path).map(|text| rules_in(&String::from_utf8_lossy(&text))).map_err(|e| e.to_string())
}

fn read_ignore_files(app: &App, repo: &Repo, index: &Index, names: &[String]) -> Result<Vec<IgnoreFile>, Refusal> {
    let mut ids = IdTexts::contents(index)?;
    // What a content holds never changes, so kopia is asked once for each
    let name = format!("ignore_files_repo{}", repo.id);
    let kept: HashMap<String, Vec<String>> = app.saved.get(&name).and_then(|(_, all)| serde_json::from_value(all).ok()).unwrap_or_default();
    let mut used: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Many of them are the same few files
    let mut read: HashMap<u32, Result<Vec<String>, String>> = HashMap::new();
    let mut out = vec![];
    for row in latest_called(index, names) {
        let object = index.rows.object[row];
        let rules = match read.get(&object) {
            Some(rules) => rules.clone(),
            None => {
                let id = ids.get(object)?;
                let rules = match kept.get(&id) {
                    Some(rules) => Ok(rules.clone()),
                    None => {
                        let reply = app.kopia.read(repo, &["show", &id])?;
                        if reply.rc == 0 { Ok(rules_in(&reply.out)) } else { Err(format!("kopia show failed (rc={})", reply.rc)) }
                    }
                };
                if let Ok(rules) = &rules {
                    used.insert(id, rules.clone());
                }
                read.insert(object, rules.clone());
                rules
            }
        };
        out.push(IgnoreFile {
            source: index.sources[index.rows.source.get(row) as usize].key.clone(),
            path: index.row_path(row),
            name: index.names.get(index.rows.name[row]).to_owned(),
            error: rules.as_ref().err().cloned(),
            rules: rules.unwrap_or_default(),
            is_on_disk: false,
        });
    }
    if !repo.demo {
        let on_disk: Vec<IgnoreFile> = app.saved.get(&on_disk_name(repo)).and_then(|(_, all)| serde_json::from_value(all).ok()).unwrap_or_default();
        let missing: Vec<IgnoreFile> = on_disk.into_iter().filter(|f| !out.iter().any(|o| o.source == f.source && o.path == f.path)).collect();
        out.extend(missing);
    }
    out.sort_by(|a, b| (&a.source, &a.path).cmp(&(&b.source, &b.path)));
    if !repo.demo && (used.len() != kept.len() || used.keys().any(|id| !kept.contains_key(id))) {
        app.saved.put(&name, &json!(used));
    }
    Ok(out)
}

pub fn check(app: &App, repo: &str) -> Result<Repo, Refusal> {
    match app.repos.list().get(repo) {
        Some(r) if r.kind == "kopia" => app.repo(&r.id),
        Some(_) => Err(Refusal::bad("the Backblaze repo has no kopia policies")),
        None => Err(Refusal::bad(format!("unknown repo: {repo}"))),
    }
}

pub async fn book(app: &Shared, repo: &Repo) -> Result<Book, Refusal> {
    let defined = defined(app, repo)?;
    let files = ignore_files(app, repo, &defined).await?;
    Ok(Book::new(defined, &app.listing(&repo.id)?.keys(), files, app.repos.list().rules.clone()))
}

/// The same for what is compared with the index. It doesn't wait for a storage that can't be reached: until a list of the
/// snapshots was read, the folders of the index stand for those of the list.
pub async fn book_of_index(app: &Shared, repo: &Repo, index: &Index) -> Result<Book, Refusal> {
    let defined = defined(app, repo)?;
    let files = ignore_files(app, repo, &defined).await?;
    let rules = app.repos.list().rules.clone();
    if let Some(listing) = app.listings.known(&repo.id) {
        return Ok(Book::new(defined, &listing.keys(), files, rules));
    }
    let keys: Vec<&str> = index.sources.iter().map(|s| s.key.as_str()).collect();
    Ok(Book::new(defined, &keys, files, rules))
}

/// Work that needs no index, away from the threads that serve requests.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work).await.map_err(Refusal::crashed)?
}

/// Pages say `global`, kopia `(global)`.
fn key_of(target: &str) -> &str {
    if target == "global" { GLOBAL } else { target }
}

fn needs_target(target: &str, text: &str) -> Result<(), Refusal> {
    if target.is_empty() { Err(Refusal::bad(text)) } else { Ok(()) }
}

// ---- what rules keep out

/// One rule's price over some sources.
#[derive(Clone, Default)]
struct Priced {
    rule: String,
    files: u64,
    size: u64,
    folders: u64,
    examples: Vec<(String, u64)>,
    error: Option<String>,
    negated: bool,
}

struct Prices {
    rules: Vec<Priced>,
    /// Per place the rules reach, what each keeps out there, in the order of `rules`.
    places: Vec<(Reach, Vec<Kept>)>,
    in_order: bool,
}

impl Prices {
    /// Prices a list of rules wherever it reaches.
    fn of(index: &Index, reach: &[Reach], written: &[String], examples: usize, stop: &AtomicBool) -> Result<Prices, Refusal> {
        let mut rules: Vec<Priced> = vec![];
        let mut read: Vec<Rule> = vec![];
        // A rule written twice does nothing more
        for rule in written {
            if rules.iter().any(|r| r.rule == *rule) {
                continue;
            }
            let mut priced = Priced { rule: rule.clone(), ..Default::default() };
            match Rule::new(rule) {
                Ok(r) => {
                    priced.negated = r.negated;
                    read.push(r);
                }
                Err(e) => priced.error = Some(e),
            }
            rules.push(priced);
        }
        let in_order = !reach.is_empty() && ignore::in_order(&read);
        let scopes: Vec<Option<(u32, usize, Scope)>> = reach
            .iter()
            .map(|place| {
                let source = index.find_source(&place.source)?;
                let folder = place.anchor.as_deref().unwrap_or(&index.sources[source].root);
                Some((source as u32, folder.chars().count(), Scope::folder(index, folder)))
            })
            .collect();
        let files = scopes.iter().flatten().flat_map(|(_, _, s)| &s.areas).map(|a| index.files_under(a.folders.start).len()).sum();
        let matcher = Matcher::new(index, &read, files);
        let mut places = vec![];
        for (place, scope) in reach.iter().zip(&scopes) {
            let kept = match scope {
                Some((source, below, scope)) => matcher.price(*source, scope, *below, examples, stop)?,
                None => vec![Kept::default(); read.len()],
            };
            let mut kept = kept.into_iter();
            let kept: Vec<Kept> = rules.iter().map(|r| if r.error.is_none() { kept.next().unwrap_or_default() } else { Kept::default() }).collect();
            for (rule, k) in rules.iter_mut().zip(&kept) {
                rule.files += k.files;
                rule.size += k.size;
                rule.folders += k.folders;
                rule.examples.extend(k.examples.iter().map(|(folder, name, size)| (index.file_path(*folder, *name), *size)));
            }
            places.push((place.clone(), kept));
        }
        for rule in &mut rules {
            rule.examples.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            rule.examples.truncate(examples);
        }
        Ok(Prices { rules, places, in_order })
    }

    fn sent_rules(&self, limit: usize) -> Vec<Value> {
        let line = |r: &Priced| {
            json!({
                "pattern": r.rule, "files": r.files, "bytes": r.size, "dirs": r.folders,
                "examples": r.examples.iter().map(|(path, size)| json!({"path": path, "size": size})).collect::<Vec<_>>(),
                "error": r.error, "negated": r.negated, "total_examples": r.files, "capped": r.files > limit as u64,
            })
        };
        self.rules.iter().map(line).collect()
    }

    fn sent_places(&self) -> Vec<Value> {
        let line = |(place, kept): &(Reach, Vec<Kept>)| {
            let by_rule: Map<String, Value> = self
                .rules
                .iter()
                .zip(kept)
                .filter(|(r, _)| r.error.is_none())
                .map(|(r, k)| (r.rule.clone(), json!({"files": k.files, "bytes": k.size, "dirs": k.folders})))
                .collect();
            json!({"source": place.source, "anchor": place.anchor, "layer": place.layer, "results": by_rule})
        };
        self.places.iter().map(line).collect()
    }
}

/// The sources a list reaches, all of them and by how it reaches them.
fn sent_reach(reach: &[Reach]) -> Value {
    let of = |wanted: Option<bool>| {
        let mut out: Vec<&str> = vec![];
        for r in reach.iter().filter(|r| wanted.is_none_or(|w| w == (r.layer == "root"))) {
            if !out.contains(&r.source.as_str()) {
                out.push(&r.source);
            }
        }
        out
    };
    json!({"sources": of(None), "layers": {"root": of(Some(true)), "folder": of(Some(false))}})
}

pub async fn price(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, target, rules, limit) = (b.needed("repo"), b.needed("target"), b.texts_or_none("patterns"), b.count("limit", 10).min(EXAMPLES));
    b.checked()?;
    let record = check(&app, &repo)?;
    needs_target(&target, "target is required")?;
    if rules.is_empty() {
        return sent(json!({"target": target, "scope": {"sources": [], "layers": {"root": [], "folder": []}, "inheriting_global": 0}, "results": [], "breakdown": []}));
    }
    if rules.len() > RULES_PRICED {
        return Err(Refusal::bad(format!(
            "live pricing is capped at {RULES_PRICED} patterns per request ({} given) - read GET /api/policies/stored-prices?repo={repo}&target=... for whole-policy numbers",
            rules.len()
        )));
    }
    let book = book(&app, &record).await?;
    let out = app
        .ask(&repo, move |index, stop| {
            let reach = book.view(&Known::default()).reach(key_of(&target));
            let prices = Prices::of(index, &reach, &rules, limit, stop)?;
            let mut scope = sent_reach(&reach);
            scope["inheriting_global"] = json!(if target == GLOBAL { reach.len() } else { 0 });
            Ok(json!({"scope": scope, "results": prices.sent_rules(limit), "breakdown": prices.sent_places(), "slow_path": prices.in_order, "target": target}))
        })
        .await?;
    sent(out)
}

/// What each of a policy's own rules keeps out.
pub async fn all_prices(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let (record, target) = (check(&app, &repo)?, q.text_or("target", ""));
    needs_target(&target, "target is required ('global' or a source key)")?;
    let (book, now) = (book(&app, &record).await?, app.now());
    let out = app
        .ask(&repo, move |index, stop| {
            let known = Known::default();
            let (view, key) = (book.view(&known), key_of(&target));
            let (rules, reach) = (view.own(key), view.reach(key));
            if rules.is_empty() || reach.is_empty() {
                return Ok(json!({"target": target, "stored": true, "ts": now, "results": [], "scope": {"sources": [], "layers": {}}, "breakdown": [], "repo": record.id}));
            }
            let mut prices = Prices::of(index, &reach, rules, 0, stop)?;
            prices.places.iter_mut().for_each(|(_, kept)| {
                let mut ok = prices.rules.iter().map(|r| r.error.is_none());
                kept.retain(|_| ok.next().unwrap_or(false));
            });
            prices.rules.retain(|r| r.error.is_none());
            let results: Vec<Value> = prices
                .sent_rules(0)
                .into_iter()
                .map(|mut r| {
                    r["capped"] = json!(false);
                    r
                })
                .collect();
            Ok(json!({"target": target, "stored": true, "ts": now, "results": results, "scope": sent_reach(&reach), "breakdown": prices.sent_places(), "repo": record.id}))
        })
        .await?;
    sent(out)
}

/// The files one rule keeps out of one source.
pub async fn preview(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, target, rule) = (b.needed("repo"), b.needed("target"), b.needed("pattern"));
    let (source, mode) = (b.text("source"), b.text("mode").unwrap_or_else(|| "index".into()));
    let limit = b.count("limit", 500).clamp(1, 2000);
    let given = if b.value["rules"].is_null() { None } else { Some(b.texts("rules")) };
    b.checked()?;
    let record = check(&app, &repo)?;
    let book = book(&app, &record).await?;
    let reach = book.view(&Known::default()).reach(key_of(&target));
    let place = reach.iter().find(|r| Some(&r.source) == source.as_ref()).or(reach.first()).cloned();
    let mut out = json!({
        "target": target, "pattern": rule, "mode": mode, "scope": reach.iter().map(|r| &r.source).collect::<Vec<_>>(),
        "source": place.as_ref().map(|p| &p.source), "items": [], "total": 0, "bytes": 0, "capped": false, "note": "",
    });
    let Some(place) = place else {
        out["note"] = json!("No backup uses this policy's rules.");
        return sent(out);
    };
    if mode != "index" {
        let client = client_of(&app, &record)?;
        let (user, host) = who(&place.source).split_once('@').unwrap_or_default();
        let is_same = |a: &str, b: &Value| a.to_lowercase() == b.as_str().unwrap_or_default().to_lowercase();
        let note = match () {
            _ if place.anchor.is_some() => "Disk preview runs from the backups that use this policy's rules directly.".into(),
            _ if record.demo => "Sample data isn't on this computer's disk.".into(),
            _ if client["host"] != "" && !(is_same(host, &client["host"]) && is_same(user, &client["user"])) => {
                format!("This backup belongs to {user}@{host}. Its disk is not on this computer.")
            }
            _ => String::new(),
        };
        if !note.is_empty() {
            out["note"] = json!(note);
            return sent(out);
        }
        let mut list = given.unwrap_or_else(|| book.view(&Known::default()).root(&place.source).rules.to_vec());
        if !list.contains(&rule) {
            list.push(rule.clone());
        }
        let which = list.iter().position(|r| *r == rule).unwrap_or(0);
        let from = book.source(&place.source);
        let found = tokio::task::spawn_blocking(move || crate::excluded::left_out_by(&app, &from, &list, which, limit)).await.map_err(Refusal::crashed)?;
        if let (Some(out), Value::Object(found)) = (out.as_object_mut(), found) {
            out.extend(found);
        }
        return sent(out);
    }
    let limit = limit.min(500);
    let found = app.ask(&repo, move |index, stop| Prices::of(index, &[place], &[rule], limit, stop)).await?;
    let found = &found.rules[0];
    out["items"] = found.examples.iter().map(|(path, size)| json!({"path": path, "size": size, "is_dir": false})).collect();
    for (name, value) in
        [("total", json!(found.files)), ("bytes", json!(found.size)), ("dirs", json!(found.folders)), ("capped", json!(found.files > limit as u64)), ("error", json!(found.error))]
    {
        out[name] = value;
    }
    sent(out)
}

/// The ignore files below a policy's folder, with their rules and what those keep out.
pub async fn files_with_rules(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let (record, target) = (check(&app, &repo)?, q.text("target"));
    let (book, now) = (book(&app, &record).await?, app.now());
    let out = app
        .ask(&repo, move |index, stop| {
            let known = Known::default();
            let view = book.view(&known);
            let wanted = target.as_deref().filter(|t| !matches!(*t, "global" | GLOBAL));
            let mut lines = vec![];
            for file in book.files.iter() {
                if let Some(target) = wanted {
                    let folder = target.split_once(':').map_or("", |(_, f)| f);
                    let fold = !folder.starts_with('/');
                    if who(&file.source) != who(target) || !is_in(file.folder(), folder, if fold { '\\' } else { '/' }, fold) {
                        continue;
                    }
                }
                let reach: Vec<Reach> = book.reach_of_folder(file.folder(), who(&file.source)).into_iter().filter(|r| view.reads(&r.source, file)).collect();
                let is_priced = !file.rules.is_empty() && !reach.is_empty() && file.error.is_none();
                let prices = if is_priced { Prices::of(index, &reach, &file.rules, 0, stop)? } else { Prices { rules: vec![], places: vec![], in_order: false } };
                let total = |of: fn(&Priced) -> u64| prices.rules.iter().map(of).sum::<u64>();
                let by_source: Vec<Value> = prices
                    .places
                    .iter()
                    .map(|(p, kept)| json!({"source": p.source, "anchor": p.anchor, "files": kept.iter().map(|k| k.files).sum::<u64>(), "bytes": kept.iter().map(|k| k.size).sum::<u64>()}))
                    .collect();
                lines.push(json!({
                    "path": file.path, "name": file.name, "folder": file.folder(), "source": file.source, "from": if file.is_on_disk { "disk" } else { "index" },
                    "readable": file.error.is_none(), "error": file.error, "rules": file.rules, "rule_count": file.rules.len(),
                    "in_effect": !reach.is_empty(), "files": total(|r| r.files), "bytes": total(|r| r.size), "dirs": total(|r| r.folders),
                    "by_source": by_source, "priced": is_priced, "ts": now,
                }));
            }
            Ok(json!({"repo": record.id, "target": wanted, "stored": true, "ts": now, "count": lines.len(), "files": lines, "stopped_early": [], "budget_hit": false}))
        })
        .await?;
    sent(out)
}

// ---- leaving something out

pub async fn path_status(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    let is_folder = q.yes("is_folder");
    q.checked()?;
    let record = check(&app, &repo)?;
    let (Some(source), Some(path)) = (q.text("source"), q.text("path")) else { return Err(Refusal::bad("source and path are required")) };
    let book = book(&app, &record).await?;
    let out = apart(move || {
        let known = Known::default();
        let (view, of) = (book.view(&known), book.source(&source));
        let below = crate::layers::below(&path, &of.root, of.separator, !of.case_sensitive)
            .ok_or_else(|| Refusal::bad(format!("path {} is not under source {}", quoted(&path), quoted(&source))))?;
        let (root, why) = (view.root(&source), view.why_left_out(&source, &below, is_folder));
        let owner = if root.origin == Origin::Global { Some("global".into()) } else { root.owner };
        Ok(json!({"source": source, "origin": root.origin.name(), "owner": owner, "rule_count": root.rules.len(), "excluded": why.is_some(), "why": why}))
    })
    .await?;
    sent(out)
}

pub async fn exclusion_targets(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, path, source) = (b.needed("repo"), b.needed("path"), b.text("source"));
    let (kind, level, place, name) = (b.text("shape"), b.count("level", 0), b.text("where"), b.text("leaf"));
    let (is_folder, priced, suggest) = (b.yes("is_folder"), b.yes("price"), b.yes("suggest"));
    b.checked()?;
    let record = check(&app, &repo)?;
    let shape = Shape::new(kind.as_deref().unwrap_or("exact"), level as i64, place.as_deref().unwrap_or("any"), name)?;
    let book = book(&app, &record).await?;
    let work = move |index: Option<(&Index, &AtomicBool)>| {
        let known = Known::default();
        let wanted = Wanted { path: &path, source: source.as_deref(), is_folder, shape, suggest };
        let mut one = |source: &str, rule: &str| {
            let Some((index, stop)) = index else { return Ok(None) };
            let place = Reach { source: source.into(), anchor: None, layer: "root" };
            let found = Prices::of(index, &[place], &[rule.into()], 0, stop)?;
            Ok(found.rules.first().filter(|r| r.error.is_none()).map(|r| (r.files, r.size)))
        };
        targets(book.view(&known), &record.id, &wanted, if priced { Some(&mut one) } else { None })
    };
    sent(if priced { app.ask(&repo, move |index, stop| work(Some((index, stop)))).await? } else { apart(move || work(None)).await? })
}

pub async fn exclusion_variants(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, path, source, is_folder) = (b.needed("repo"), b.needed("path"), b.text("source"), b.yes("is_folder"));
    b.checked()?;
    let record = check(&app, &repo)?;
    let book = book(&app, &record).await?;
    sent(apart(move || variants(book.view(&Known::default()), &record.id, &path, source.as_deref(), is_folder)).await?)
}

// ---- policies as they are

pub async fn overview(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let record = check(&app, &repo)?;
    let book = book(&app, &record).await?;
    let out = apart(move || {
        let known = Known::default();
        let (view, defined) = (book.view(&known), &book.defined);
        let global = defined.get(GLOBAL).filter(|g| g.as_object().is_some_and(|g| !g.is_empty()));
        let nothing = json!({"schedule": "inherited", "retention": "inherited", "ignore": [], "compression": "none"});
        let live: HashSet<&str> = book.sources.iter().map(|s| s.key.as_str()).collect();
        let mut keys: Vec<&str> = live.iter().copied().chain(defined.keys().map(String::as_str).filter(|k| *k != GLOBAL && !live.contains(k))).collect();
        keys.sort_unstable();
        let flag = |p: Option<&Value>, name: &str| p.and_then(|p| policy::get(p, name)).is_some_and(|v| *v == Value::Bool(true));
        let sources: Vec<Value> = keys
            .into_iter()
            .map(|key| {
                let (own, root) = (defined.get(key), view.root(key));
                let whole = live.contains(key).then(|| applied(defined, key, None).policy);
                let shown = whole.as_ref().or(own);
                json!({
                    "source": key,
                    "root": key.split_once(':').map_or(key, |(_, p)| p),
                    "defined": own.is_some_and(|p| p.as_object().is_some_and(|p| !p.is_empty())),
                    "has_own_rules": !view.own(key).is_empty(),
                    "rule_count": view.own(key).len(),
                    "effective_origin": root.origin.name(),
                    "effective_origin_target": root.owner,
                    "effective_rule_count": shown.map_or(0, |p| texts(p, "files.ignore").len()),
                    "global_shadowed": root.origin == Origin::Own,
                    "no_parent_ignore": flag(own, "files.noParentIgnore") || flag(whole.as_ref(), "files.noParentIgnore"),
                    "no_parent_dot_files": flag(own, "files.noParentDotFiles") || flag(whole.as_ref(), "files.noParentDotFiles"),
                    "summarized": shown.map(summary),
                })
            })
            .collect();
        Ok(json!({
            "repo": record.id,
            "stale": false,
            "global": {
                "target": "global",
                "defined": global.is_some(),
                "rule_count": view.own(GLOBAL).len(),
                "no_parent_ignore": flag(global, "files.noParentIgnore"),
                "summarized": global.map_or(nothing, summary),
            },
            "sources": sources,
            "others": [],
        }))
    })
    .await?;
    sent(out)
}

/// One target's policy, its own and what applies, with the rules it uses.
pub async fn detail(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let (record, target) = (check(&app, &repo)?, q.text_or("target", ""));
    needs_target(&target, "target is required ('global' or a source key)")?;
    let book = book(&app, &record).await?;
    let known = Known::default();
    let (view, key) = (book.view(&known), key_of(&target));
    let own = book.defined.get(key).cloned().unwrap_or_else(|| json!({}));
    let is_global = target == "global";
    let applies = if is_global {
        own.clone()
    } else if book.sources.iter().any(|s| s.key == target) || own.as_object().is_none_or(Map::is_empty) {
        applied(&book.defined, key, None).policy
    } else {
        json!({})
    };
    let root = view.root(key);
    let inherited = if is_global || !matches!(root.origin, Origin::Global | Origin::Inherited) { None } else { Some(root) };
    let from = inherited.as_ref().map(|r| if r.origin == Origin::Global { "global".to_owned() } else { r.owner.clone().unwrap_or_default() });
    let shown = [&applies, &own].into_iter().find(|p| p.as_object().is_some_and(|p| !p.is_empty()));
    sent(json!({
        "repo": repo,
        "target": target,
        "is_global": is_global,
        "defined": own,
        "effective": applies,
        "rules": {"own": view.own(key), "inherited": inherited.as_ref().map_or(&[][..], |r| r.rules), "inherited_origin": from, "inherited_active": inherited.is_some()},
        "summarized": shown.map(summary),
        "stale": false,
    }))
}

/// Who this computer is for the repository.
pub fn client_of(app: &App, repo: &Repo) -> Result<Value, Refusal> {
    let mut of = Value::Null;
    if repo.demo {
        let reply = app.kopia.read(repo, &["repository", "status", "--json"])?;
        of = serde_json::from_str::<Value>(&reply.out).unwrap_or_default()["clientOptions"].take();
    } else {
        // The connection's file has it, so kopia needn't start
        let connection = crate::coexist::read_connection(&crate::coexist::connection_file(repo));
        for name in ["username", "hostname", "enableActions"] {
            of[name] = connection[name].clone();
        }
    }
    let mut out = json!({"user": of["username"].as_str().unwrap_or_default(), "host": of["hostname"].as_str().unwrap_or_default(), "enable_actions": of["enableActions"].as_bool() == Some(true)});
    if !app.own.reach.is_desktop {
        out["server_allows_scripts"] = json!(app.own.reach.allows_scripts());
    }
    Ok(out)
}

pub async fn client(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let record = check(&app, &repo)?;
    sent(client_of(&app, &record)?)
}

pub async fn fields(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let record = check(&app, &repo)?;
    sent(json!({"fields": FIELDS.as_slice(), "compressors": policy::COMPRESSORS, "splitters": splitters(), "client": client_of(&app, &record)?}))
}

/// What applies to one folder of a source.
pub async fn of_folder(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    crate::panels::check_kopia(&app, &repo)?;
    let (Some(source), Some(prefix)) = (q.text("source"), q.text("prefix")) else { return Err(Refusal::bad("source and prefix are required")) };
    let defined = defined(&app, &app.repo(&repo)?)?;
    let policy = applied(&defined, &format!("{}:{prefix}", who(&source)), None).policy;
    sent(json!({"prefix": prefix, "source": source, "policy": summary(&policy), "found": true}))
}

/// What applies to each source.
pub fn applied_to_all(app: &App, repo: &str) -> Result<HashMap<String, Value>, Refusal> {
    let defined = defined(app, &app.repo(repo)?)?;
    Ok(app.listing(repo)?.keys().into_iter().map(|k| (k.to_owned(), applied(&defined, k, None).policy)).collect())
}

/// The same for the sources of a list, from what is known. Never starts kopia.
pub fn known_to_apply(app: &App, repo: &Repo, listing: &Listing) -> HashMap<String, Value> {
    let Some((_, defined)) = app.policies.known(app, repo) else { return HashMap::new() };
    listing.keys().into_iter().map(|k| (k.to_owned(), applied(&defined, k, None).policy)).collect()
}

/// Every source's policy in short.
pub fn summaries(app: &App, repo: &str) -> Result<HashMap<String, Value>, Refusal> {
    Ok(applied_to_all(app, repo)?.into_iter().map(|(k, p)| (k, summary(&p))).collect())
}

// ---- changes, tried out

struct Changes {
    add: Vec<String>,
    remove: Vec<String>,
    delete: bool,
    fields: Map<String, Value>,
    order: Option<Vec<String>>,
}

impl Changes {
    fn asked(b: &mut Body) -> Changes {
        let unique = |list: Vec<String>| {
            let mut out: Vec<String> = vec![];
            list.into_iter().for_each(|r| {
                if !out.contains(&r) {
                    out.push(r);
                }
            });
            out
        };
        let has_order = b.value.get("order").is_some_and(|o| !o.is_null());
        Changes {
            add: unique(b.texts_or_none("add")),
            remove: unique(b.texts_or_none("remove")),
            delete: b.yes("delete_policy"),
            fields: b.map("fields"),
            order: has_order.then(|| b.texts_or_none("order")),
        }
    }

    /// The policy as it would be saved.
    fn draft(&self, defined: &Defined, key: &str) -> Result<Value, String> {
        let own = defined.get(key);
        let mut out = edited(own, &self.fields)?;
        let current = own.map(|p| texts(p, "files.ignore")).unwrap_or_default();
        let rules = changed_rules(&current, &self.add, &self.remove, self.order.as_deref())?;
        let mut files = out["files"].as_object().cloned().unwrap_or_default();
        if rules.is_empty() {
            files.shift_remove("ignore");
        } else {
            files.insert("ignore".into(), json!(rules));
        }
        out["files"] = Value::Object(files);
        Ok(out)
    }

    fn touch_retention(&self) -> bool {
        self.fields.keys().any(|f| f.starts_with("retention."))
    }
}

/// A moment on this computer's clock; now, when none is given.
pub fn local_time(app: &App, micros: Option<i64>) -> Option<DateTime> {
    let t = Timestamp::from_microsecond(micros.unwrap_or((app.now() * 1e6) as i64)).ok()?;
    Some(TimeZone::system().to_datetime(t))
}

/// Sources that would keep another number of snapshots.
fn retention_impact(listing: &Listing, before: &Defined, after: &Defined, key: &str) -> Vec<Value> {
    let mut out = vec![];
    for source in listing.keys() {
        let counts_there = |defined: &Defined| above(defined, source, None).iter().any(|(k, _)| k == key);
        if !counts_there(after) && !counts_there(before) {
            continue;
        }
        let of = |defined: &Defined| counts(&applied(defined, source, None).policy);
        let (b, a) = (of(before), of(after));
        let all = listing.get(source).unwrap_or_default();
        let stay = |p: Option<crate::retention::Policy>| p.map_or(all.len(), |p| kept(all, &p).ids.len());
        if a != b && stay(a) != stay(b) {
            out.push(json!({"source": source, "total": all.len(), "kept_before": stay(b), "kept_after": stay(a)}));
        }
        if out.len() >= SOURCES_SHOWN {
            break;
        }
    }
    out
}

/// What applies to a target before and after some changes, and where each value comes from.
pub async fn resolve(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, target, impact) = (b.needed("repo"), b.needed("target"), b.yes("impact"));
    let changes = b.part("changes", false, Changes::asked);
    b.checked()?;
    let record = check(&app, &repo)?;
    let (defined, listing) = (defined(&app, &record)?, app.listing(&repo)?);
    let now = local_time(&app, None).ok_or_else(|| Refusal::failed("the clock can't be read"))?;
    let key = key_of(&target).to_owned();
    let last = listing.get(&key).and_then(|s| s.iter().filter_map(|s| s.started).max()).and_then(|t| local_time(&app, Some(t)));
    // kopia takes a folder that was never backed up for one whose backup was missed, so it may start at once
    let is_folder = key.split_once(':').is_some_and(|(_, path)| !path.is_empty());
    let last = last.or_else(|| is_folder.then(|| DateTime::constant(1, 1, 1, 0, 0, 0, 0)));
    let out = apart(move || {
        let draft = changes.draft(&defined, &key).map_err(Refusal::bad)?;
        let (before, after) = (applied(&defined, &key, None), applied(&defined, &key, Some(&draft)));
        let lines: Vec<Value> = texts(&draft, "scheduling.cron")
            .iter()
            .map(|line| {
                let error = faults(&key, &json!({"scheduling": {"cron": [line]}})).into_iter().find(|e| e.contains("Cron")).unwrap_or_default();
                let mut next = vec![];
                let mut at = now;
                while error.is_empty()
                    && next.len() < 3
                    && let Some(t) = cron::next(line, at)
                {
                    next.push(times::clock(t));
                    at = t;
                }
                json!({"line": line, "error": error, "meaning": cron::meaning(line), "next": next})
            })
            .collect();
        let next = |p: &Value| cron::next_backups(&p["scheduling"], last, now, 5).into_iter().map(times::clock).collect::<Vec<_>>();
        let none = json!({});
        let mut keys: Vec<&str> = listing.keys().into_iter().chain(defined.keys().map(String::as_str).filter(|k| *k != GLOBAL)).collect();
        keys.sort_unstable();
        keys.dedup();
        let mut out = json!({
            "target": key,
            "exists": defined.contains_key(&key),
            "chain": above(&defined, &key, None).into_iter().map(|(k, _)| k).collect::<Vec<_>>(),
            "global_defined": defined.get(GLOBAL).unwrap_or(&none),
            "cron": lines,
            "defined": defined.get(&key).unwrap_or(&none),
            "draft": draft,
            "effective": after.policy,
            "definition": after.from,
            "effective_before": before.policy,
            "definition_before": before.from,
            "errors": faults(&key, &draft),
            "next_snapshots": next(&after.policy),
            "next_snapshots_before": next(&before.policy),
            "inheritors": keys.into_iter().filter(|k| *k != key && above(&defined, k, None).iter().any(|(a, _)| *a == key)).collect::<Vec<_>>(),
        });
        if impact && changes.touch_retention() {
            let mut changed = (*defined).clone();
            changed.insert(key.clone(), draft);
            out["retention_impact"] = json!(retention_impact(&listing, &defined, &changed, &key));
        }
        Ok(out)
    })
    .await?;
    sent(out)
}

/// For several targets at once: what each has today for some fields, and from where.
pub async fn multi_plan(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, asked_for, fields) = (b.needed("repo"), b.texts("targets"), b.map("fields"));
    b.checked()?;
    let record = check(&app, &repo)?;
    let defined = defined(&app, &record)?;
    let all: Vec<(&str, policy::Applied)> = asked_for.iter().map(|t| key_of(t)).map(|k| (k, applied(&defined, k, None))).collect();
    let mut plans = vec![];
    for (path, value) in &fields {
        let field = policy::field(path).filter(|_| !path.starts_with("files.ignore")).ok_or_else(|| Refusal::bad(format!("field cannot be edited here: {path}")))?;
        let mut from: Vec<Option<&str>> = vec![];
        let lines: Vec<Value> = all
            .iter()
            .map(|(key, applied)| {
                let own = defined.get(*key).and_then(|p| policy::get(p, path));
                let (now, inherits) = (policy::get(&applied.policy, path), is_unset(field, own));
                from.push(inherits.then(|| applied.origin(path)));
                // Taking a plain field out changes nothing while a policy above has it
                let no_effect = field.kind == "plain" && is_unset(field, Some(value)) && inherits && !is_unset(field, now);
                json!({"target": key, "own": own, "effective": now, "from": applied.origin(path), "inherits": inherits, "creates_policy": !defined.contains_key(*key), "no_effect": no_effect})
            })
            .collect();
        let common = from.first().copied().flatten().filter(|first| from.iter().all(|f| *f == Some(first)));
        plans.push(json!({"field": path, "value": value, "rows": lines, "common_parent": common}));
    }
    sent(json!({"plans": plans}))
}

/// `['a', 'b']`
fn listed(rules: &[&String]) -> String {
    format!("[{}]", rules.iter().map(|r| quoted(r)).collect::<Vec<_>>().join(", "))
}

/// Everything a save would change, without saving.
/// Each changed field with what holds for its target now and afterwards. `None` when the changes can't be tried out.
pub fn field_changes(app: &App, repo: &str, target: &str, changes: &Value) -> Option<Vec<(String, Value, Value)>> {
    let record = check(app, repo).ok()?;
    let mut body = Body::of(changes.as_object()?.clone().into());
    let changes = Changes::asked(&mut body);
    body.checked().ok()?;
    let (key, defined) = (key_of(target), defined(app, &record).ok()?);
    let current = defined.get(key).map(|p| texts(p, "files.ignore")).unwrap_or_default();
    if changes.remove.iter().any(|r| changes.add.contains(r) || !current.contains(r)) {
        return None;
    }
    let draft = changes.draft(&defined, key).ok()?;
    let (before, after) = (applied(&defined, key, None).policy, applied(&defined, key, Some(&draft)).policy);
    let of = |policy: &Value, path: &str| policy::get(policy, path).cloned().unwrap_or(Value::Null);
    Some(changes.fields.keys().map(|path| (path.clone(), of(&before, path), of(&after, path))).collect())
}

/// Whether changes of a policy keep fewer snapshots than before, or take the policy away. What can't be compared
/// counts as fewer.
pub fn lowers_retention(app: &App, repo: &str, target: &str, changes: &Value) -> bool {
    let Some(sent) = changes.as_object() else { return true };
    if sent.get("delete_policy").is_some_and(kopialens_state::settings::truth) {
        return true;
    }
    let is_kept = |path: &str| path.starts_with("retention.");
    if !sent.get("fields").and_then(Value::as_object).is_some_and(|f| f.keys().any(|p| is_kept(p))) {
        return false;
    }
    let Some(lines) = field_changes(app, repo, target, changes) else { return true };
    lines.iter().filter(|(path, _, _)| is_kept(path)).any(|(_, before, after)| after.as_f64().is_some_and(|new| before.as_f64().is_none_or(|old| new < old)))
}

pub async fn diff(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, target) = (b.needed("repo"), b.needed("target"));
    let is_priced = b.value.get("price").is_none() || b.yes("price");
    let changes = b.part("changes", true, Changes::asked);
    b.checked()?;
    let record = check(&app, &repo)?;
    needs_target(&target, "target is required")?;
    sent(difference(&app, &record, &target, &changes, is_priced).await?)
}

/// What some changes do to a policy: its rules and values before and after, what is wrong with them, and what they cost.
async fn difference(app: &Shared, record: &Repo, target: &str, changes: &Changes, is_priced: bool) -> Result<Value, Refusal> {
    let repo = record.id.clone();
    let (key, defined) = (key_of(target).to_owned(), defined(app, record)?);
    let current = defined.get(&key).map(|p| texts(p, "files.ignore")).unwrap_or_default();
    let is_global = key == GLOBAL;

    let resulting = if changes.delete {
        if !changes.add.is_empty() || !changes.remove.is_empty() || !changes.fields.is_empty() || changes.order.is_some() {
            return Err(Refusal::bad("delete_policy cannot be combined with other changes"));
        }
        if defined.get(&key).is_none_or(|p| p.as_object().is_none_or(Map::is_empty)) {
            return Err(Refusal::bad("target has no defined policy to delete"));
        }
        vec![]
    } else {
        let mut both: Vec<&String> = changes.add.iter().filter(|r| changes.remove.contains(r)).collect();
        both.sort_unstable();
        if !both.is_empty() {
            return Err(Refusal::bad(format!("patterns both added and removed: {}", listed(&both))));
        }
        let missing: Vec<&String> = changes.remove.iter().filter(|r| !current.contains(r)).collect();
        if !missing.is_empty() {
            return Err(Refusal::bad(if is_global {
                format!("patterns not defined by the global policy: {}", listed(&missing))
            } else {
                format!(
                    "patterns not defined by this target's own policy: {}. Rules inherited from the global policy are removed there (or by defining own rules first), not on the source.",
                    listed(&missing)
                )
            }));
        }
        changed_rules(&current, &changes.add, &changes.remove, changes.order.as_deref()).map_err(Refusal::bad)?
    };
    let has_rules = !changes.add.is_empty() || !changes.remove.is_empty();
    let is_reordered = !changes.delete && changes.order.is_some() && changed_rules(&current, &changes.add, &changes.remove, None).is_ok_and(|r| r != resulting);

    let mut prices: BTreeMap<String, Value> = BTreeMap::new();
    if is_priced && has_rules && !changes.delete {
        let rules: Vec<String> = changes.add.iter().chain(&changes.remove).cloned().collect();
        let (of, book) = (key.clone(), book(app, record).await?);
        prices = app
            .ask(&repo, move |index, stop| {
                let reach = book.view(&Known::default()).reach(&of);
                let lines = Prices::of(index, &reach, &rules, EXAMPLES, stop)?.sent_rules(EXAMPLES);
                Ok(if reach.is_empty() { BTreeMap::new() } else { rules.into_iter().zip(lines).collect() })
            })
            .await?;
    }
    let (mut lines, mut errors, mut impact) = (vec![], vec![], vec![]);
    if !changes.fields.is_empty() && !changes.delete {
        let draft = changes.draft(&defined, &key).map_err(Refusal::bad)?;
        let (before, after) = (applied(&defined, &key, None), applied(&defined, &key, Some(&draft)));
        let own = defined.get(&key).cloned().unwrap_or_default();
        for path in changes.fields.keys() {
            lines.push(json!({
                "field": path,
                "before": policy::get(&own, path),
                "after": policy::get(&draft, path),
                "effective_before": policy::get(&before.policy, path),
                "from_before": before.origin(path),
                "effective_after": policy::get(&after.policy, path),
                "from_after": after.origin(path),
            }));
        }
        errors = faults(&key, &draft);
        if is_priced && changes.touch_retention() {
            let mut changed = (*defined).clone();
            changed.insert(key.clone(), draft);
            impact = retention_impact(&*app.listing(&repo)?, &defined, &changed, &key);
        }
    }
    let of_target = (!is_global).then_some(target);
    let command = if changes.delete {
        kopia::as_text(&[kopia::delete_policy(record, of_target)?])
    } else if !changes.fields.is_empty() || is_reordered || !has_rules {
        // The whole policy is written from a file then, which nobody could paste
        String::new()
    } else {
        kopia::as_text(&[kopia::set_rules(record, of_target, &changes.add, &changes.remove)?])
    };
    let priced = |rules: &[String]| rules.iter().map(|r| prices.get(r).cloned().unwrap_or_default()).collect::<Vec<_>>();
    let is_new = !changes.delete && (has_rules || !changes.fields.is_empty() || is_reordered) && !defined.contains_key(&key);
    Ok(json!({
        "repo": repo,
        "target": target,
        "current_rules": current,
        "resulting_rules": resulting,
        "added": changes.add,
        "removed": changes.remove,
        "order_changed": is_reordered,
        "field_changes": lines,
        "errors": errors,
        "retention_impact": impact,
        "impact": {"added": priced(&changes.add), "removed": priced(&changes.remove)},
        "will_create_policy": is_new,
        "command": command,
        "backup_dir": app.shown_folder(&["policy-backups", &format!("repo{repo}")]),
    }))
}

// ---- saving

/// Changes to one policy, as a job saves them.
pub struct Write {
    pub target: String,
    changes: Changes,
}

impl Write {
    /// Refuses what can't be read: saved without it, a policy would let back in what a delete after it takes out.
    pub fn of(asked: &Value) -> Result<Write, Refusal> {
        let mut body = Body::of(asked.clone());
        let out = Write { target: body.needed("target"), changes: Changes::asked(&mut body) };
        body.checked()?;
        Ok(out)
    }
}

/// What became of a saved policy.
pub struct Saved {
    pub code: i32,
    pub output: String,
    pub command: Vec<String>,
    pub copy: Value,
    pub difference: Value,
    /// The rules kopia has now.
    pub stored: Vec<String>,
    /// They, and every changed value, are what was asked for.
    pub matches: bool,
}

impl Saved {
    pub fn is_ok(&self) -> bool {
        self.code == 0
    }
}

/// Makes a copy of all policies, saves one, and reads it back. Without a copy that can be read nothing is saved.
/// `say` gets a line for every step.
pub async fn save(app: &Shared, repo: &str, write: &Write, actor: &str, say: &(dyn Fn(&str) + Sync)) -> Result<Saved, Refusal> {
    let record = check(app, repo)?;
    let turn = app.policies.turn(repo);
    // Each write replaces the whole policy, so two at a time would lose one of them
    let _turn = turn.lock().await;
    let is_global = key_of(&write.target) == GLOBAL;
    let (key, changes) = (key_of(&write.target).to_owned(), &write.changes);
    app.policies.forget(app, &record);
    let mut difference = difference(app, &record, &write.target, changes, false).await?;
    if let Some(errors) = difference["errors"].as_array().filter(|e| !e.is_empty()) {
        let errors: Vec<&str> = errors.iter().filter_map(Value::as_str).collect();
        return Err(Refusal::bad(format!("Kopia would refuse this policy: {}", errors.join(" "))));
    }
    if let Some(d) = difference.as_object_mut() {
        d.shift_remove("impact");
    }
    let before = defined(app, &record)?;

    say("Backing up policies");
    let (state, of) = (app.clone(), record.clone());
    let copy = apart(move || crate::policy_copies::make(&state, &of, "pre-write"))
        .await
        .map_err(|e| Refusal::failed(format!("pre-write policy backup failed; write refused (fail-closed): {}", e.sentence())))?;
    let name = copy["name"].as_str().unwrap_or_default().to_owned();
    say(format!("Backup {name}").trim_end());

    let label = if is_global { "Global" } else { &write.target };
    let target = (!is_global).then(|| write.target.clone());
    let (count, new) = (|name: &str| difference[name].as_array().map_or(0, Vec::len), difference["order_changed"] == true);
    let mut summary = json!({"target": if is_global { "global" } else { &write.target }});
    let (action, draft) = if changes.delete {
        say(&format!("Deleting the policy for {label}"));
        summary["delete"] = json!(true);
        ("policy-delete", None)
    } else {
        if !changes.fields.is_empty() {
            say(&format!("Writing {} to {label}", crate::starting::counted(changes.fields.len(), "setting")));
        }
        if count("added") + count("removed") > 0 || new {
            say(&format!("Writing {} rules to {label} (+{} -{}{})", count("resulting_rules"), count("added"), count("removed"), if new { ", new order" } else { "" }));
        }
        (summary["add"], summary["remove"]) = (json!(count("added")), json!(count("removed")));
        ("policy-set", Some(changes.draft(&before, &key).map_err(Refusal::bad)?))
    };
    summary["backup"] = json!(name);
    let (state, of, written, who) = (app.clone(), record.clone(), draft.clone().map(|d| json!({key.clone(): d})), actor.to_owned());
    let (code, output, command) = apart(move || {
        let start = std::time::Instant::now();
        let (reply, command) = match written {
            None => run_write(&state, &of, kopia::delete_policy(&of, target.as_deref())?)?,
            // Setting single rules would sort the list; a policy read from a file keeps its order
            Some(policy) => crate::policy_copies::with_file(&state, "policy_write_", policy.to_string().as_bytes(), |file| {
                run_write(&state, &of, kopia::import_policies(&of, file, Some(target.as_deref()), false)?)
            })?,
        };
        let entry = Entry { event: "executed", action, repo: Some(&of.id), summary, code: Some(i64::from(reply.rc)), seconds: Some(start.elapsed().as_secs_f64()), log_file: None };
        state.own.audit.write(&who, entry);
        Ok((reply.rc, format!("{}\n{}", reply.out, reply.err).trim().to_owned(), command))
    })
    .await?;

    app.policies.forget(app, &record);
    say("Re-reading from kopia");
    let now = defined(app, &record)?.get(&key).cloned().unwrap_or_default();
    let stored = texts(&now, "files.ignore");
    let holds = draft.as_ref().is_none_or(|d| changes.fields.keys().all(|f| policy::get(&now, f) == policy::get(d, f)));
    let matches = code == 0 && json!(stored) == difference["resulting_rules"] && holds;
    Ok(Saved { code, output, command, copy, difference, stored, matches })
}

/// Runs a command that changes policies. With a sample it is only played.
pub fn run_write(app: &Shared, repo: &Repo, command: Vec<String>) -> Result<(kopia::Reply, Vec<String>), Refusal> {
    let whole = [command, vec!["--no-progress".to_owned()]].concat();
    if repo.demo {
        let what = whole.iter().skip_while(|a| *a != "policy").nth(1).cloned().unwrap_or_default();
        let note = if app.sample_shows("job_note") { "Demo: nothing was changed." } else { "" };
        return Ok((kopia::Reply { rc: 0, out: format!("Policy {what}: done."), err: note.into() }, whole));
    }
    tracing::info!("EXECUTING {} repo={}", whole.iter().skip(repo.start.len()).take(2).cloned().collect::<Vec<_>>().join(" "), repo.id);
    Ok((kopia::answer(&whole, app.kopia.limit()), whole))
}

/// Saves a policy after a person confirmed it.
pub async fn save_one(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (repo, target, confirmed) = (b.needed("repo"), b.needed("target"), b.yes("confirmed"));
    let changes = b.part("changes", true, Changes::asked);
    b.checked()?;
    check(&app, &repo)?;
    if !confirmed {
        return Err(Refusal::Said(StatusCode::UNPROCESSABLE_ENTITY, "confirmed=false - the confirm dialog must run first".into()));
    }
    needs_target(&target, "target is required")?;
    let saved = save(&app, &repo, &Write { target, changes }, &asked.caller().actor, &|_| {}).await?;
    let output: Vec<char> = saved.output.chars().collect();
    sent(json!({
        "ok": saved.is_ok(), "returncode": saved.code, "output_tail": output[output.len().saturating_sub(4000)..].iter().collect::<String>(), "command": kopia::as_text(&[saved.command]),
        "backup": saved.copy, "diff": saved.difference, "stored_rules": saved.stored, "stored_matches": saved.matches,
    }))
}
