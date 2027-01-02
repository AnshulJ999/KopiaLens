//! What is on this computer right now: a path looked up on its disk, a folder somebody wants to back up, and what there
//! is to pick from.

use std::path::Path;
use std::sync::LazyLock;

use jiff::Timestamp;
use kopialens_index::holding::names_below;
use kopialens_index::source::Source;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::layers::is_in;
use crate::policies::{client_of, defined};
use crate::policy::{GLOBAL, above, applied, get, texts, whole};
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, disk, leaving_out, own_folders, sent, times};

/// This computer's name in small letters.
pub fn name() -> &'static str {
    static NAME: LazyLock<String> = LazyLock::new(|| gethostname::gethostname().to_string_lossy().to_lowercase());
    &NAME
}

/// A path of a source as it is on this computer's disk, if the source is one of this computer's.
pub async fn on_disk(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (key, path) = (q.needed("source"), q.needed("path"));
    q.checked()?;
    let source = Source::new(&key, &app.repos.list().rules);
    if source.host.is_empty() || source.host != name() || names_below(&source, &path).is_none() {
        return sent(json!({"checked": false}));
    }
    let found = match std::fs::metadata(&path) {
        Ok(found) => found,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return sent(json!({"checked": true, "exists": false})),
        Err(e) => return sent(json!({"checked": true, "exists": null, "error": e.to_string()})),
    };
    let changed = found.modified().ok().and_then(|t| Timestamp::try_from(t).ok()).map(|t| times::iso(t.as_microsecond()));
    sent(json!({"checked": true, "exists": true, "is_dir": found.is_dir(), "size": found.len(), "mtime": changed}))
}

fn needs_kopia(app: &App, repo: &str) -> Result<Repo, Refusal> {
    app.repos.list().get(repo).filter(|r| r.kind == "kopia").cloned().ok_or_else(|| Refusal::missing(format!("unknown repository: {repo}")))
}

/// The path in full, without a separator at its end.
fn in_full(path: &str) -> Option<String> {
    if !Path::new(path).is_absolute() {
        return None;
    }
    let full = std::path::absolute(path).ok()?.display().to_string();
    let trimmed = full.trim_end_matches(std::path::MAIN_SEPARATOR);
    // A drive and `/` keep theirs
    Some(if trimmed.is_empty() || trimmed.ends_with(':') { full } else { trimmed.to_owned() })
}

/// Where a new backup of a folder would go, and the policy it would get.
pub async fn new_snapshot(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, path) = (q.needed("repo"), q.needed("path"));
    q.checked()?;
    let record = needs_kopia(&app, &repo)?;
    let typed = path.trim().trim_matches('"').to_owned();
    if typed.is_empty() {
        return Err(Refusal::bad("Enter a folder path."));
    }
    let Some(path) = in_full(&typed) else { return sent(json!({"ok": false, "error": "Enter a full path."})) };
    let client = client_of(&app, &record)?;
    let of = |name: &str| client[name].as_str().unwrap_or_default().to_owned();
    let (user, host) = (of("user"), of("host"));
    if host.is_empty() {
        return sent(json!({"ok": false, "error": "Couldn't read this computer's connection to the repository."}));
    }
    // Sample data never looks at the real disk: what it has backed up counts as being there, and so does every folder above it
    let exists = if record.demo {
        let rules = &app.repos.list().rules;
        let sources = app.listing(&repo)?.keys().into_iter().map(|k| Source::new(k, rules)).collect::<Vec<_>>();
        sources.iter().any(|s| is_in(&path, &s.root, s.separator, true) || is_in(&s.root, &path, s.separator, true))
    } else {
        Path::new(&path).exists()
    };
    if !exists {
        return sent(json!({"ok": false, "path": path, "error": "That path doesn't exist on this computer."}));
    }
    let source = format!("{user}@{host}:{path}");
    let defined = defined(&app, &record)?;
    let policy = applied(&defined, &source, None).policy;
    let nearest = above(&defined, &source, None).into_iter().map(|(k, _)| k).find(|k| defined.contains_key(k)).filter(|k| k != GLOBAL);
    let keeps: serde_json::Map<String, Value> = ["Latest", "Hourly", "Daily", "Weekly", "Monthly", "Annual"]
        .iter()
        .map(|n| (n.to_lowercase(), whole(&policy, &format!("retention.keep{n}"))))
        .filter(|(_, n)| *n != 0)
        .map(|(name, n)| (name, json!(n)))
        .collect();
    let at = |t: &Value| format!("{}:{:02}", t["hour"].as_i64().unwrap_or(0), t["min"].as_i64().unwrap_or(0));
    sent(json!({
        "ok": true,
        "path": path,
        "kind": if record.demo || Path::new(&path).is_dir() { "dir" } else { "file" },
        "source": source,
        "identity": format!("{user}@{host}"),
        "snapshots": app.listing(&repo)?.get(&source).map_or(0, <[_]>::len),
        "policy": {
            "own": defined.contains_key(&source),
            "from": nearest.unwrap_or_else(|| "global".into()),
            "interval": whole(&policy, "scheduling.intervalSeconds"),
            "times": get(&policy, "scheduling.timeOfDay").and_then(Value::as_array).map(|t| t.iter().map(at).collect::<Vec<_>>()).unwrap_or_default(),
            "cron": texts(&policy, "scheduling.cron"),
            "manual": get(&policy, "scheduling.manual").is_some_and(|v| *v == Value::Bool(true)),
            "retention": keeps,
            "rules": texts(&policy, "files.ignore").len(),
        },
    }))
}

/// Whether a question is about sample data, for which this computer's disk is never looked at.
fn is_sample(app: &App, repo: &str) -> bool {
    app.is_demo || app.repos.list().get(repo).is_some_and(|r| r.demo)
}

/// The user's own folders and this computer's drives.
pub async fn places(app: Shared, asked: Asked) -> Answer {
    if is_sample(&app, &asked.query().text_or("repo", "")) {
        return sent(json!({"home": "", "folders": [], "drives": []}));
    }
    let look = move || {
        let mut out = own_folders::found();
        out["drives"] = disk::all_own_drives(&app).into();
        out
    };
    sent(apart(look).await?)
}

/// How big a folder is, and what lists of exclusion rules would leave out of it, read from the disk with the rules as
/// they would be written for that folder.
pub async fn measure(app: Shared, asked: Asked) -> Answer {
    let is_sample = is_sample(&app, &asked.query().text_or("repo", ""));
    let mut b = asked.body()?;
    let typed = b.needed("path");
    let lists = if b.value.get("lists").is_none() {
        vec![]
    } else {
        b.objects("lists", |l| {
            l.at_most("rules", leaving_out::RULES);
            (l.needed("id"), l.texts("rules"))
        })
    };
    b.at_most("lists", leaving_out::LISTS);
    b.checked()?;
    let path = in_full(typed.trim().trim_matches('"')).filter(|p| is_sample || Path::new(p).exists()).ok_or_else(|| Refusal::missing("That folder doesn't exist."))?;
    sent(apart(move || leaving_out::measure(&app, &path, lists, is_sample)).await?)
}

/// What goes when a source is deleted.
pub async fn source_facts(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, source) = (q.needed("repo"), q.needed("source"));
    q.checked()?;
    let record = needs_kopia(&app, &repo)?;
    let listing = app.listing(&repo)?;
    let snapshots = listing.get(&source).ok_or_else(|| Refusal::missing("That source has no snapshots in this repository."))?;
    let pinned = snapshots.iter().filter(|s| s.is_pinned()).count();
    sent(json!({"source": source, "snapshots": snapshots.len(), "pinned": pinned, "has_policy": defined(&app, &record)?.contains_key(&source)}))
}
