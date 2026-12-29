//! Starting, following, and stopping jobs, and the list of tasks they are part of.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use axum::http::StatusCode;
use kopialens_state::permissions::can_rehearse;
use serde_json::{Map, Value, json};

use crate::asked::{Asked, Body};
use crate::jobs::{Job, Kind, OnServer, Order, State, Step, kopia_logs, merged};
use crate::kopia::{self, Match};
use crate::licence::{Feature, require};
use crate::policies::Write;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, deletes, engine, playback, sent};

/// Bytes of kopia's own log sent at once.
const CHUNK: u64 = 2 * 1024 * 1024;

fn refused(text: impl Into<String>) -> Refusal {
    Refusal::Said(StatusCode::CONFLICT, text.into())
}

/// `1 backup`, `3 backups`.
pub fn counted(n: usize, one: &str) -> String {
    format!("{} {one}{}", deletes::with_commas(n), if n == 1 { "" } else { "s" })
}

fn text(params: &Value, name: &str) -> String {
    params[name].as_str().unwrap_or_default().trim().to_owned()
}

fn texts(params: &Value, name: &str) -> Vec<String> {
    params[name].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned).collect()
}

fn yes(params: &Value, name: &str) -> bool {
    kopialens_state::settings::truth(&params[name])
}

/// What a job consists of.
struct Made {
    steps: Vec<Step>,
    detail: Value,
    label: String,
}

impl Made {
    fn new(repo: &Repo, commands: Vec<Vec<String>>, detail: Value, label: String) -> Made {
        Made { steps: commands.into_iter().map(|c| Step::Kopia(kopia::without_start(repo, c))).collect(), detail, label }
    }
}

/// kopia's builders refuse impossible values; for a job that is one more reason not to start.
fn built<T>(made: Result<T, Refusal>) -> Result<T, Refusal> {
    made.map_err(|e| match e {
        Refusal::Said(StatusCode::BAD_REQUEST, text) => refused(text),
        other => other,
    })
}

fn removal(repo: &Repo, items: &deletes::Items, dry: bool) -> Result<Made, Refusal> {
    let commands = built(kopia::remove_files(repo, items.by, &items.all, items.sources.as_deref(), !dry, kopia::RUN))?;
    let reach = items.sources.as_ref().map_or_else(|| "everywhere".to_owned(), |s| counted(s.len(), "source"));
    let label = format!("{} - {reach}{}", counted(items.all.len(), if items.by == Match::Name { "name" } else { "version" }), if dry { " - dry run" } else { "" });
    let mut detail = json!({"items": items.all.len(), "dry": dry});
    if let Some(from) = items.from {
        detail["resolved"] = json!(from);
    }
    if items.has_moved {
        detail["index_changed"] = json!(true);
        detail["note"] = json!("The index changed since your preview. Removing exactly the files you approved - nothing else.");
    }
    Ok(Made::new(repo, commands, detail, label))
}

async fn remove_files(app: &Shared, repo: &Repo, params: &Value, dry: bool) -> Result<Made, Refusal> {
    let mut asked = params.clone();
    asked["repo"] = json!(repo.id);
    let items = if params["form"] == "plan" {
        match app.removals.get(params["plan_token"].as_str().unwrap_or_default(), &repo.id) {
            // Exactly the list that was shown, also when the index has moved on since
            Some(plan) => plan.items(deletes::newest_index(app, &repo.id)),
            None if !dry => return Err(refused("That preview is out of date. The list has been refreshed, so review it and delete again.")),
            None => deletes::planned_items(app, asked).await?,
        }
    } else {
        deletes::picked_items(app, asked).await?
    };
    if items.all.is_empty() {
        return Err(refused(if items.from.is_none() && items.by == Match::Content { "no content objects found" } else { "no matching files" }));
    }
    removal(repo, &items, dry)
}

fn prune(repo: &Repo, params: &Value, dry: bool) -> Result<Made, Refusal> {
    let items = params["items"].as_array().cloned().unwrap_or_default();
    let mut versions = vec![];
    // Where the folder is the source's own, whole snapshots go instead
    let mut whole = vec![];
    for item in &items {
        match item["obj"].as_str().filter(|o| !o.is_empty()) {
            Some(object) => versions.push((object.to_owned(), texts(item, "snapshot_ids"))),
            None => whole.extend(texts(item, "snapshot_ids")),
        }
    }
    let mut commands = built(kopia::prune(repo, &versions, !dry))?;
    if !whole.is_empty() {
        commands.extend(deletion_commands(repo, &whole, dry)?);
    }
    let snapshots: usize = items.iter().map(|i| i["snapshot_ids"].as_array().map_or(0, Vec::len)).sum();
    let detail = json!({"versions": items.len(), "path": text(params, "full_path"), "snapshots": snapshots, "dry": dry});
    let label = format!("{} from {}{}", counted(items.len(), "version"), counted(snapshots, "snapshot"), if dry { " - dry run" } else { "" });
    Ok(Made::new(repo, commands, detail, label))
}

/// Without `--delete` at its end kopia only says what it would delete.
fn deletion_commands(repo: &Repo, ids: &[String], dry: bool) -> Result<Vec<Vec<String>>, Refusal> {
    let mut commands = kopia::delete_snapshots(repo, ids, true)?;
    if dry {
        commands.iter_mut().for_each(|c| {
            c.pop();
        });
    }
    Ok(commands)
}

fn delete_snapshots(repo: &Repo, params: &Value, dry: bool) -> Result<Made, Refusal> {
    let ids = texts(params, "snapshot_ids");
    if ids.is_empty() {
        return Err(refused("snapshot_ids is empty"));
    }
    let label = counted(ids.len(), "snapshot") + if dry { " - dry run" } else { "" };
    let mut detail = json!({"snapshots": ids.len(), "dry": dry});
    // Each of them has a newer copy, and without that one it is to stay
    if yes(params, "beside_newer") {
        detail["beside_newer"] = json!(true);
    }
    Ok(Made::new(repo, deletion_commands(repo, &ids, dry)?, detail, label))
}

fn maintenance(app: &App, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let is_full = params.get("full").is_none_or(kopialens_state::settings::truth);
    let safety = if params["safety"] == "none" { "none" } else { "full" };
    let mut command = kopia::whole(repo, &["maintenance", "run"])?;
    command.extend(is_full.then(|| "--full".to_owned()));
    command.extend((safety == "none").then(|| "--safety=none".to_owned()));
    let mut detail = json!({"full": is_full, "safety": safety, "dry": false, "measure_path": null, "size_before": null});
    if let Some((path, size)) = app.own_folder(repo).and_then(|path| Some((path.clone(), app.folder_size(&path)?))) {
        detail["measure_path"] = json!(path);
        detail["size_before"] = json!(size);
    }
    let label = format!("{} maintenance{}", if is_full { "full" } else { "quick" }, if safety == "none" { ", safety none" } else { "" });
    Ok(Made::new(repo, vec![command], detail, label))
}

fn restore(app: &App, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    // A name may end in a blank, except on Windows
    let as_given = |v: &Value, name: &str| v[name].as_str().filter(|t| !t.trim().is_empty()).unwrap_or_default().to_owned();
    let mut items: Vec<(String, String)> = vec![];
    if let Some(all) = params["items"].as_array() {
        for item in all {
            let (from, to) = (as_given(item, "source_id"), as_given(item, "target"));
            if from.is_empty() || to.is_empty() {
                return Err(refused("restore needs a source and a target for every item"));
            }
            let from = app.hidden.find(&from).ok_or_else(|| refused("This restore preview has expired. Preview it again."))?;
            items.push((from, to));
        }
        if items.is_empty() {
            return Err(refused("restore needs a source and a target for every item"));
        }
    } else {
        items.push((as_given(params, "source_id"), as_given(params, "target")));
        if items[0].0.is_empty() || items[0].1.is_empty() {
            return Err(refused("restore needs source_id and target"));
        }
    }
    if !repo.demo {
        // kopia makes a missing folder, but not the one a single file is to stand in
        for (_, target) in &items {
            let parent = Path::new(target.trim_end_matches(['\\', '/'])).parent().filter(|p| !p.as_os_str().is_empty() && !p.is_dir());
            if let Some(parent) = parent {
                fs::create_dir_all(parent).map_err(|e| refused(format!("cannot create {}: {e}", parent.display())))?;
            }
        }
    }
    let commands = items.iter().map(|(from, to)| crate::restoring::command(repo, from, to, &params["options"])).collect::<Result<Vec<_>, _>>()?;
    let target = Some(text(params, "label_target")).filter(|t| !t.is_empty()).unwrap_or_else(|| items[0].1.clone());
    let mut detail = json!({"source_id": items[0].0, "target": target, "items": items.len(), "dry": false});
    if crate::restoring::has_to_be_stopped(&params["options"]) {
        detail["stops_at_errors"] = json!(true);
    }
    Ok(Made::new(repo, commands, detail, format!("to {target}")))
}

fn is_here(app: &App, repo: &Repo, path: &str) -> Result<bool, Refusal> {
    // A sample never looks at this computer's disk
    Ok(if repo.demo { playback::knows(&*app.listing(&repo.id)?, path) } else { Path::new(path).exists() })
}

fn create_snapshot(app: &App, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let source = text(params, "source");
    let client = crate::policies::client_of(app, repo)?;
    let (user, host) = (client["user"].as_str().unwrap_or_default(), client["host"].as_str().unwrap_or_default());
    if source.is_empty() || host.is_empty() {
        return Err(refused("this repository's client identity could not be read"));
    }
    let (who, path) = source.split_once(':').unwrap_or((&source, ""));
    let (their_user, their_host) = who.split_once('@').unwrap_or((who, ""));
    if their_user.to_lowercase() != user.to_lowercase() || their_host.to_lowercase() != host.to_lowercase() {
        return Err(refused(format!("{their_user}@{their_host} is another computer; snapshots run on the computer they back up")));
    }
    if !is_here(app, repo, path)? {
        return Err(refused(format!("{path} is not on this computer")));
    }
    let command = built(kopia::create_snapshot(repo, path, &text(params, "description")))?;
    let mut made = Made::new(repo, vec![command], json!({"path": path, "dry": false}), path.to_owned());
    if yes(params, "via_server") && crate::engine::makes_backups(app, repo) {
        through_server(&mut made, || OnServer::Snapshot { source: source.clone(), is_first: yes(params, "first") });
    }
    Ok(made)
}

/// Leaves the work to KopiaLens's own kopia server, and the command for when it can't.
fn through_server(made: &mut Made, what: impl Fn() -> OnServer) {
    made.steps = std::mem::take(&mut made.steps).into_iter().map(|s| if let Step::Kopia(command) = s { Step::Server(what(), command) } else { s }).collect();
}

fn estimate(app: &App, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let path = text(params, "path");
    if path.is_empty() || !is_here(app, repo, &path)? {
        return Err(refused(format!("{} is not on this computer", if path.is_empty() { "That path" } else { &path })));
    }
    let mut made = Made::new(repo, vec![built(kopia::estimate(repo, &path))?], json!({"path": path, "dry": false}), path.clone());
    // The server counts while it looks; the command line only names folders
    if app.engine.running(&repo.id).is_some() {
        through_server(&mut made, || OnServer::Estimate(path.clone()));
    }
    Ok(made)
}

fn delete_source(app: &App, repo: &Repo, params: &Value, dry: bool) -> Result<Made, Refusal> {
    let source = params["source"].as_str().unwrap_or_default();
    if app.listing(&repo.id)?.get(source).is_none() {
        return Err(refused("That source has no snapshots in this repository."));
    }
    let with_policy = yes(params, "delete_policy");
    let label = format!("{source}{}{}", if with_policy { " and its policy" } else { "" }, if dry { " - dry run" } else { "" });
    Ok(Made::new(repo, built(kopia::delete_source(repo, source, with_policy, dry))?, json!({"source": source, "policy": with_policy, "dry": dry}), label))
}

/// Only the very names the check suggested: nothing else is to be moved.
fn move_history(app: &App, repo: &Repo, params: &Value, dry: bool) -> Result<Made, Refusal> {
    let names = crate::coexist::identity_check(app, repo).and_then(|n| Some((n.merge_from?, n.suggested)));
    let Some((from, to)) = names.filter(|(from, to)| params["src"] == from.as_str() && params["dst"] == to.as_str()) else {
        return Err(refused("Nothing to merge: the snapshot names match now."));
    };
    let label = format!("{from} -> {to}{}", if dry { " - dry run" } else { "" });
    Ok(Made::new(repo, vec![built(kopia::move_history(repo, &from, &to, dry))?], json!({"src": from, "dst": to, "dry": dry}), label))
}

fn verify(app: &App, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let sources = texts(params, "sources");
    let percent = match &params["percent"] {
        Value::Null => 0.0,
        value => value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).ok_or_else(|| refused("percent must be a number"))?,
    };
    if !(0.0..=100.0).contains(&percent) {
        return Err(refused("percent must be between 0 and 100"));
    }
    if app.jobs.runs("snapshot_verify", Some(&repo.id)) {
        return Err(refused("a verify is already running for this repository"));
    }
    let what = if sources.is_empty() { "all sources".to_owned() } else { counted(sources.len(), "source") };
    let label = if percent > 0.0 { format!("{what}, reading {percent}% of files") } else { what };
    Ok(Made::new(repo, vec![built(kopia::verify(repo, &sources, percent))?], json!({"sources": sources.len(), "percent": percent, "dry": false}), label))
}

fn pin(repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let ids = texts(params, "snapshot_ids");
    if ids.is_empty() {
        return Err(refused("no snapshots selected"));
    }
    let name = if params["pin_name"].as_str().is_none_or(str::is_empty) { "do-not-delete".to_owned() } else { text(params, "pin_name") };
    let old = text(params, "rename_from");
    if name.is_empty() || name.chars().count() > 100 || [&name, &old].iter().any(|n| n.contains(['\n', '\r', ','])) {
        return Err(refused("Pin names can't be empty or contain commas."));
    }
    let (old, remove) = (if old == name { String::new() } else { old }, yes(params, "remove"));
    let command = built(kopia::pin(repo, &ids, remove, &name, Some(old.as_str()).filter(|o| !o.is_empty())))?;
    let count = counted(ids.len(), "snapshot");
    let label = match (&*old, remove) {
        ("", true) => format!("unpin {count}"),
        ("", false) => format!("pin {count}"),
        _ => format!("rename pin {old} -> {name} on {count}"),
    };
    Ok(Made::new(repo, vec![command], json!({"snapshots": ids.len(), "remove": remove, "dry": false, "pin": name, "rename_from": old}), label))
}

async fn save_policies(app: &Shared, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let writes: Vec<&Value> = params["writes"].as_array().into_iter().flatten().filter(|w| yes(w, "target")).collect();
    if writes.is_empty() {
        return Err(refused("no changes to save"));
    }
    let mut steps: Vec<Step> = writes.iter().map(|w| Write::of(w).map(Step::SavePolicy)).collect::<Result<_, _>>()?;
    let count = steps.len();
    let mut detail = json!({"writes": count, "dry": false, "then": null});
    let mut label = format!("{count} polic{}", if count == 1 { "y" } else { "ies" });
    let then = &params["then"];
    if yes(params, "then") {
        let inner = &then["params"];
        let made = match then["kind"].as_str() {
            Some("remove_files") => Box::pin(remove_files(app, repo, inner, yes(inner, "dry"))).await?,
            Some("snapshot_delete") => delete_snapshots(repo, inner, yes(inner, "dry"))?,
            _ => return Err(refused("unknown delete step")),
        };
        steps.extend(made.steps);
        detail["then"] = then["kind"].clone();
        detail["then_detail"] = made.detail;
        label.push_str(", then delete");
    }
    Ok(Made { steps, detail, label })
}

async fn make(app: &Shared, kind: &Kind, repo: &Repo, params: &Value) -> Result<Made, Refusal> {
    let dry = yes(params, "dry");
    match kind.name {
        "remove_files" => remove_files(app, repo, params, dry).await,
        "prune_versions" => prune(repo, params, dry),
        "snapshot_delete" => delete_snapshots(repo, params, dry),
        "maintenance" => maintenance(app, repo, params),
        "restore" => restore(app, repo, params),
        "snapshot_create" => create_snapshot(app, repo, params),
        "snapshot_estimate" => estimate(app, repo, params),
        "source_delete" => delete_source(app, repo, params, dry),
        "snapshot_verify" => verify(app, repo, params),
        "move_history" => {
            // Asks kopia who owns the maintenance if nobody knows yet
            let (state, repo, params) = (app.clone(), repo.clone(), params.clone());
            tokio::task::spawn_blocking(move || move_history(&state, &repo, &params, dry)).await.map_err(|e| Refusal::failed(e.to_string()))?
        }
        "snapshot_pin" => pin(repo, params),
        "policy_write" => save_policies(app, repo, params).await,
        "blob_stats" if app.jobs.runs("blob_stats", Some(&repo.id)) => Err(refused("blob stats is already running for this repository")),
        "blob_stats" => Ok(Made::new(repo, vec![kopia::whole(repo, &["blob", "stats"])?], json!({"dry": false}), "blob stats".into())),
        _ => Err(Refusal::NotOurs),
    }
}

/// Pro is asked for before anything else, for a dry run too: its output lists the plan.
fn require_pro(app: &App, kind: &str, repo: &str, params: &Value) -> Result<(), Refusal> {
    // Exact items, folders, and typed rules are Free
    const SMART: [&str; 3] = ["name", "extension", "similar"];
    match kind {
        "remove_files" => require(app, Feature::Remove, repo),
        "prune_versions" => require(app, Feature::Prune, repo),
        "policy_write" => {
            // Fewer snapshots to keep, and deleting those: each of the two is Free
            let is_retention = |w: &Value| !yes(w, "add") && !yes(w, "remove") && w["fields"].as_object().is_some_and(|f| f.keys().all(|k| k.starts_with("retention.")));
            let is_free = params["then"]["kind"] == "snapshot_delete" && params["writes"].as_array().is_some_and(|all| all.iter().all(is_retention));
            if yes(params, "then") && !is_free {
                require(app, Feature::ExcludeDelete, repo)?;
            }
            if params["shape"].as_str().is_some_and(|s| SMART.contains(&s)) { require(app, Feature::ExcludeSmart, repo) } else { Ok(()) }
        }
        _ => Ok(()),
    }
}

pub async fn start(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (name, repo, label) = (b.needed("kind"), b.needed("repo"), b.text("label"));
    let params = Value::Object(b.map("params"));
    b.checked()?;
    let kind = Kind::named(&name).ok_or_else(|| refused(format!("unknown job kind: {name}")))?;
    if yes(&params, "dry") && !can_rehearse(&name) {
        return Err(refused(format!("{name} has no dry run.")));
    }
    require_pro(&app, &name, &repo, &params)?;
    let record = match app.repos.list().get(&repo) {
        None => return Err(refused(format!("unknown repo: {repo}"))),
        Some(r) if r.kind != "kopia" => return Err(refused(format!("repo '{repo}' is not a kopia repo - refusing to build a kopia command"))),
        Some(_) => app.repo(&repo)?,
    };
    let made = make(&app, kind, &record, &params).await?;
    let also_deletes = kind.name == "policy_write" && yes(&params, "then");
    let order = Order {
        kind,
        repo: record,
        dry: yes(&made.detail, "dry"),
        steps: made.steps,
        label: label.unwrap_or(made.label),
        also_deletes,
        detail: made.detail,
        actor: asked.caller().actor,
    };
    app.checkin.note(kind.name);
    let job = app.jobs.start(&app, order, afterwards).map_err(refused)?;
    sent(app.jobs.followed(&app, &job.id, 0))
}

fn not_restored(count: u64) -> String {
    format!("{} couldn't be restored.", counted(count as usize, "item"))
}

/// Without an index KopiaLens shows nothing of a repository, however many backups it has. So its first backup is followed
/// by the first index; of several started together, the last one is.
fn index_the_first(app: &Shared, repo: &Repo) {
    let is_indexed = crate::passes::kept(app)["success"][&repo.id].as_f64().is_some_and(|at| at != 0.0);
    let is_off = app.own.settings.text("index_mode") == "off";
    if !(repo.demo || is_indexed || is_off || app.stand_in.is_some() || app.jobs.runs("snapshot_create", Some(&repo.id))) {
        crate::scheduler::request(app, &repo.id, Some(0.0), "first");
    }
}

/// What the end of a job changes elsewhere: the list of snapshots, the policies, and the index.
pub fn afterwards(app: &Shared, job: &Arc<Job>) {
    tell_others(app, job);
    job.settle();
    // What kopia's server did itself it knows already, and reading everything anew has it plan a folder that still waits for
    // its first backup a second time
    let shown = job.shown(app);
    let changes = shown["mutating"] == true || matches!(job.kind.name, "snapshot_create" | "snapshot_pin" | "policy_write");
    if changes && shown["dry"] != true && shown["server_task"].is_null() && !shown["started"].is_null() {
        app.engine.refresh(&job.repo.id);
    }
}

fn tell_others(app: &Shared, job: &Arc<Job>) {
    const DELETES: [&str; 5] = ["remove_files", "snapshot_delete", "prune_versions", "source_delete", "move_history"];
    let (state, repo) = (job.state(), &job.repo);
    let shown = job.shown(app);
    let is_real = shown["dry"] != true;
    if state == State::Failed && is_real {
        let (title, body) = (shown["kind_label"].as_str().unwrap_or("A KopiaLens job"), shown["error"].as_str().or(shown["label"].as_str()).unwrap_or_default());
        crate::web::tell(app, &format!("{title} failed"), &body.chars().take(300).collect::<String>(), "error");
    }
    if state == State::Done
        && let Some(count) = shown["not_restored"]["count"].as_u64()
    {
        crate::web::tell(app, "Restoring finished", &not_restored(count), "warn");
    }
    // It never got its turn, so nothing has changed
    if shown["started"].is_null() {
        return;
    }

    match job.kind.name {
        "blob_stats" if state == State::Done => app.stats.keep_blobs(&repo.id, job.output().join("\n")),
        "snapshot_create" | "snapshot_pin" if state == State::Done => {
            app.forget_listing(&repo.id);
            if job.kind.name == "snapshot_create" {
                index_the_first(app, repo);
            }
        }
        "maintenance" => crate::stats::refresh(app, repo),
        _ => {}
    }
    if !is_real || shown["mutating"] != true || shown["held"] == true || shown["removed_nothing"] == true {
        return;
    }
    let what = if job.kind.name == "policy_write" { job.then() } else { job.kind.name.to_owned() };
    if DELETES.contains(&what.as_str()) {
        app.forget_listing(&repo.id);
        // Only after that, or the list from before the delete would be taken for a new one
        crate::returned::note(app, repo, job.took_away());
        // A sample's delete was only played, so there is nothing to catch up with
        if !repo.demo && app.stand_in.is_none() {
            crate::scheduler::request(app, &repo.id, None, "delete");
        }
    }
}

pub async fn status(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (id, after) = (q.needed("job_id"), q.count("after", 0));
    q.checked()?;
    sent(app.jobs.followed(&app, &id, after).ok_or_else(|| Refusal::missing(format!("unknown job: {id}")))?)
}

pub async fn stop(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let id = b.needed("job_id");
    b.checked()?;
    sent(app.jobs.stop(&id).ok_or_else(|| Refusal::missing(format!("unknown job: {id}")))?)
}

pub async fn list(app: Shared, _: Asked) -> Answer {
    sent(json!({"jobs": merged(&app)}))
}

// ---- tasks: KopiaLens's jobs and what its own kopia servers did

fn as_task(job: &Value) -> Value {
    let word = |name: &str| job[name].as_str().unwrap_or_default().to_owned();
    let state = word("state");
    let is_in_vain = job["removed_nothing"] == true;
    let status = match state.as_str() {
        "done" if job["errors"].as_u64().unwrap_or(0) > 0 || is_in_vain => "warning",
        "done" => "success",
        "stopped" => "canceled",
        other => other,
    };
    let first = |a: &str, b: &str| if kopialens_state::settings::truth(&job[a]) { job[a].clone() } else { job[b].clone() };
    let error = Some(word("error")).filter(|e| !e.is_empty()).or_else(|| job["not_restored"]["count"].as_u64().map(not_restored));
    let error = error.or_else(|| is_in_vain.then(|| "Nothing was removed.".to_owned())).unwrap_or_default();
    let mut out = json!({
        "id": format!("job:{}", word("job_id")), "repo": word("repo"), "origin": "kopialens", "kind": Kind::named(&word("kind")).map_or_else(|| word("kind_label"), |k| k.task.to_owned()),
        "description": word("label") + if job["dry"] == true { " (dry run)" } else { "" }, "source": "", "status": status, "start": first("started", "created"), "end": job["finished"],
        "error": error, "progress": word("progress_text"), "counters": if job["counters"].is_object() { job["counters"].clone() } else { json!({}) }, "done": job["done"], "total": job["total"],
    });
    for name in ["in_line", "storage_silent_since"] {
        if let Some(value) = job.get(name) {
            out[name] = value.clone();
        }
    }
    out
}

/// Finished without an error in next to no time: a planned backup that found nothing to do.
pub fn is_routine(task: &Value, seconds: f64) -> bool {
    let has_errors = task["counters"].as_object().into_iter().flatten().any(|(name, c)| name.to_lowercase().contains("error") && kopialens_state::settings::truth(&c["value"]));
    let time = |name: &str| task[name].as_f64().filter(|t| *t != 0.0);
    task["status"] == "success" && !kopialens_state::settings::truth(&task["error"]) && !has_errors && time("start").zip(time("end")).is_some_and(|(s, e)| e - s < seconds)
}

pub async fn tasks(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (repo, limit) = (q.text_or("repo", "all"), q.count("limit", 1000));
    q.checked()?;
    let mut by_id: Map<String, Value> =
        engine::history(&app, limit * 2).into_iter().chain(engine::live_tasks(&app)).map(|t| (t["id"].as_str().unwrap_or_default().to_owned(), t)).collect();
    let live = app.jobs.list();
    // A job that followed a server's task is that task
    for job in app.jobs.past(&app, limit).iter().filter(|j| !kopialens_state::settings::truth(&j["detail"]["server_task"])) {
        by_id.insert(format!("job:{}", job["job_id"].as_str().unwrap_or_default()), as_task(job));
    }
    for job in live.iter().rev() {
        by_id.insert(format!("job:{}", job.id), as_task(&job.shown(&app)));
    }
    let mut rows: Vec<Value> =
        by_id.into_iter().map(|(_, t)| t).filter(|t| repo == "all" || t["repo"].as_str().map_or_else(|| t["repo"].to_string(), str::to_owned) == repo).collect();
    let start = |t: &Value| t["start"].as_f64().unwrap_or(0.0);
    rows.sort_by(|a, b| start(b).total_cmp(&start(a)));
    let number = |name: &str, usual: f64| app.own.settings.get(name).as_f64().unwrap_or(usual);
    let routine = number("task_routine_seconds", 1.0);
    rows.iter_mut().for_each(|t| t["routine"] = json!(is_routine(t, routine)));
    let running = rows.iter().filter(|t| t["status"] == "running").count();
    rows.truncate(limit);
    sent(json!({"tasks": rows, "running": running, "history_days": number("task_history_days", 90.0) as i64, "routine_seconds": routine}))
}

/// A task's id: `job:<id>`, or `engine:<repository>:<run>.<id>`.
enum Task<'a> {
    Job(&'a str),
    /// Repository, run, and the server's own number for it.
    Server(&'a str, &'a str, &'a str),
}

fn read_id(id: &str) -> Result<Task<'_>, Refusal> {
    let unknown = || Refusal::missing(format!("unknown task: {id}"));
    match id.split(':').collect::<Vec<_>>()[..] {
        ["job", job] => Ok(Task::Job(job)),
        ["engine", repo, rest] => rest.split_once('.').map(|(run, task)| Task::Server(repo, run, task)).ok_or_else(unknown),
        _ => Err(unknown()),
    }
}

/// kopia's own log of a job from a place on, over all its files: the lines, the next place, and whether the start
/// was left out.
fn kopia_log(app: &App, log: &Path, after: u64) -> (Vec<String>, u64, bool) {
    let files: Vec<(std::path::PathBuf, u64)> = kopia_logs(log).into_iter().filter_map(|f| Some((f.clone(), fs::metadata(f).ok()?.len()))).collect();
    let all: u64 = files.iter().map(|f| f.1).sum();
    let is_cut = after == 0 && all > CHUNK;
    let from = if is_cut { all - CHUNK } else { after };
    let (mut content, mut place) = (vec![], 0);
    for (file, size) in files {
        let room = CHUNK - content.len() as u64;
        if from < place + size && room > 0 {
            let read = || -> std::io::Result<Vec<u8>> {
                let mut file = fs::File::open(&file)?;
                file.seek(SeekFrom::Start(from.saturating_sub(place)))?;
                let mut part = vec![];
                file.take(room).read_to_end(&mut part)?;
                Ok(part)
            };
            content.extend(read().unwrap_or_default());
        }
        place += size;
    }
    let Some(end) = content.iter().rposition(|b| *b == b'\n') else { return (vec![], from, is_cut) };
    let whole = String::from_utf8_lossy(&content[..end]).into_owned();
    // The first line was cut in its middle
    let lines = whole.split('\n').skip(usize::from(is_cut)).map(|l| l.trim_end_matches('\r'));
    (lines.filter_map(|l| app.own.vault.opened_line(l)).collect(), from + end as u64 + 1, is_cut)
}

pub async fn task(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (id, after, wants_kopia) = (q.needed("id"), q.count("after", 0), q.text_or("log", "") == "kopia");
    q.checked()?;
    match read_id(&id)? {
        Task::Job(job) => {
            let found = app.jobs.followed(&app, job, if wants_kopia { usize::MAX } else { after }).ok_or_else(|| Refusal::missing("unknown task"))?;
            let log = app.jobs.get(job).map(|j| j.log().to_owned()).or_else(|| {
                let record = app.jobs.past(&app, 1000).into_iter().find(|r| r["job_id"] == job)?;
                crate::jobs::log_of(&app, record["log_path"].as_str()?, "jobs")
            });
            let mut out = as_task(&found);
            let has_kopia_log = log.as_deref().is_some_and(|l| !kopia_logs(l).is_empty());
            for (name, value) in [
                ("lines", found["lines"].clone()),
                ("cursor", found["cursor"].clone()),
                ("job_id", json!(job)),
                ("commands", found["commands_text"].clone()),
                ("log_path", found["log_path"].clone()),
                ("kopia_log", json!(has_kopia_log)),
            ] {
                out[name] = value;
            }
            if wants_kopia {
                let (lines, cursor, is_cut) = log.as_deref().map(|l| kopia_log(&app, l, after as u64)).unwrap_or_default();
                (out["lines"], out["cursor"], out["skipped_earlier"]) = (json!(lines), json!(cursor), json!(is_cut));
            }
            sent(out)
        }
        Task::Server(repo, run, task) => {
            let (state, repo, run, task) = (app.clone(), repo.to_owned(), run.to_owned(), task.to_owned());
            let live = tokio::task::spawn_blocking(move || engine::live_task(&state, &repo, &run, &task)).await.map_err(|e| Refusal::failed(e.to_string()))?;
            if let Some((mut out, lines)) = live {
                (out["lines"], out["cursor"]) = (json!(lines.get(after..).unwrap_or_default()), json!(lines.len()));
                return sent(out);
            }
            let mut out = engine::history(&app, 2000).into_iter().find(|t| t["id"] == id.as_str()).ok_or_else(|| Refusal::missing("unknown task"))?;
            let log = crate::jobs::log_of(&app, out["log_path"].as_str().unwrap_or_default(), "engine");
            let lines = log.map(|l| app.own.vault.all_lines(&l)).unwrap_or_default();
            if let Some(path) = out["log_path"].as_str() {
                out["log_path"] = json!(app.shown_text(path));
            }
            (out["lines"], out["cursor"]) = (json!(lines.get(after..).unwrap_or_default()), json!(lines.len()));
            sent(out)
        }
    }
}

pub async fn cancel(app: Shared, asked: Asked) -> Answer {
    let mut b: Body = asked.body()?;
    let id = b.needed("id");
    b.checked()?;
    match read_id(&id)? {
        Task::Job(job) => sent(app.jobs.stop(job).ok_or_else(|| Refusal::missing(format!("unknown job: {job}")))?),
        Task::Server(repo, run, task) => {
            let (state, repo, run, task) = (app.clone(), repo.to_owned(), run.to_owned(), task.to_owned());
            let ok = tokio::task::spawn_blocking(move || engine::cancel_task(&state, &repo, &run, &task)).await.map_err(|e| Refusal::failed(e.to_string()))??;
            sent(json!({"ok": ok}))
        }
    }
}
