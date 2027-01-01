//! What KopiaLens remembers about how it is used: settings, table layouts, copies of its configuration, and the
//! audit log.

use std::collections::{BTreeSet, HashMap};
use std::io::{Cursor, Read};
use std::sync::Mutex;
use std::sync::PoisonError;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use kopialens_state::audit::{Entry, GROUPS as LOG_GROUPS};
use kopialens_state::backups::{Files, GROUPS, KEEP, group_of, with_secret_of};
use kopialens_state::document::read_json;
use kopialens_state::settings::ELSEWHERE;
use kopialens_state::{now, random};
use serde_json::{Map, Value, json};

use crate::asked::{Asked, Body};
use crate::logging;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, sent};

// ---- settings

pub async fn defaults(app: Shared, _: Asked) -> Answer {
    sent(app.own.settings.defaults())
}

pub async fn save(app: Shared, asked: Asked) -> Answer {
    let body = asked.body()?;
    let Value::Object(given) = body.value else {
        return Err(Refusal::Wrong(vec![json!({"type": "dict_type", "loc": ["body"], "msg": "Input should be a valid dictionary", "input": body.value})]));
    };
    let copy = given.get("kopialens").and_then(|k| k["index_backup_dir"].as_str()).map(str::trim);
    if let Some(folder) = copy.filter(|f| !f.is_empty() && *f != app.own.settings.text("index_backup_dir")) {
        crate::index_copies::check_folder(&app, folder).await?;
    }
    let (before, settings) = (crate::backblaze::place(&app), app.own.settings.all());
    let all = app.own.settings.save(given)?;
    note_changes(&app, &asked.caller().actor, &settings);
    // What was listed may depend on who looks at the disk, and where
    app.excluded.forget();
    logging::follow_settings(&app.own);
    crate::help::apart(move || crate::backblaze::follow(&app, &before)).await?;
    sent(all)
}

/// What the page remembers by itself, and how it looks. People change these all day without thinking of it as a setting.
#[rustfmt::skip]
const PASSING: [&str; 75] = [
    "audit_groups", "audit_hide_routine", "bz_churn_collapse", "bz_churn_depth", "bz_queue_collapse", "bz_queue_depth", "bz_sessions_layout", "bz_tree_drive", "churn_days", "churn_default",
    "churn_depth", "churn_view", "columns", "dark_theme", "dashboard_page_size", "delete_top_n", "density", "density_pct", "density_space", "docs_view", "file_icons", "font", "font_name", "group_depth",
    "group_depth_mode", "group_loose", "group_min_depth", "header_search_only", "hide_overdue", "last_panel", "last_repo", "light_theme", "logo", "own_themes", "owner_filter_by_repo", "page_size", "panel_layout",
    "policy_folded", "policy_layout", "policy_leave", "recent", "repo_chip_click", "repo_labels", "repo_order", "repo_status", "retention_chip_color", "retention_chips", "search_dedupe",
    "search_dir", "search_kind", "search_sort", "search_words", "show_beta_badge", "show_pro_badge", "sim_policy_by_repo", "snap_source", "snap_source_by_repo", "sort_arrows", "sources_view", "start_page", "tab_motion", "tab_order", "table_align", "tables",
    "task_hide_routine", "task_view", "theme", "theme_changes", "time_format", "tree_dedupe", "tree_mode", "tree_source_by_repo", "tree_up_row", "tree_view", "window",
];

/// Writes down which settings aren't as they were `before`, and who changed them. A token's changes all count. Values stand
/// there only where they are short and no secret.
pub fn note_changes(app: &App, actor: &str, before: &Value) {
    const LONGEST: usize = 100;
    let (then, now) = (flat(before), flat(&app.own.settings.all()));
    let is_short = |v: &Value| match v {
        Value::String(text) => text.chars().count() <= LONGEST,
        Value::Array(_) | Value::Object(_) => false,
        _ => true,
    };
    let change = |path: &String| {
        let (name, from, to) = (path.rsplit('.').next().unwrap_or(path), then.get(path).unwrap_or(&Value::Null), now.get(path).unwrap_or(&Value::Null));
        if from == to || !actor.starts_with("token:") && PASSING.contains(&name) {
            return None;
        }
        Some(if !is_secret(name) && is_short(from) && is_short(to) { json!({"name": name, "from": from, "to": to}) } else { json!({"name": name}) })
    };
    let changes: Vec<Value> = then.keys().chain(now.keys()).collect::<BTreeSet<_>>().into_iter().filter_map(change).collect();
    if !changes.is_empty() {
        app.own.audit.write(actor, Entry { event: "executed", action: "settings", summary: json!({"changes": changes}), ..Entry::default() });
    }
}

pub async fn layouts(app: Shared, _: Asked) -> Answer {
    let mut all = app.own.settings.chosen("tables").and_then(|t| t.as_object().cloned()).unwrap_or_default();
    all.extend(app.own.layouts.read()["tables"].as_object().cloned().unwrap_or_default());
    sent(all)
}

pub async fn save_layout(app: Shared, asked: Asked) -> Answer {
    let body = asked.body()?.value;
    let Some(table) = body["id"].as_str().filter(|t| !t.is_empty()) else { return sent(json!({"ok": false})) };
    app.own.layouts.change(|all| -> Result<(), kopialens_state::Error> {
        if !all["tables"].is_object() {
            all["tables"] = json!({});
        }
        all["tables"][table] = body["config"].clone();
        Ok(())
    })?;
    sent(json!({"ok": true}))
}

// ---- the audit log

pub async fn audit(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let (limit, repo) = (q.whole("limit", 200).clamp(1, 2000), q.text_or("repo", ""));
    let (groups, only_changes) = (q.text_or("groups", ""), q.yes("hide_routine"));
    q.checked()?;
    let view = tokio::task::spawn_blocking(move || {
        let chosen: Vec<&str> = groups.split(',').filter(|g| LOG_GROUPS.contains(g)).collect();
        let audit = &app.own.audit;
        json!({"records": audit.view(limit as usize, &repo, &chosen, only_changes), "size": audit.bytes(), "counts": audit.counts(&repo)})
    });
    sent(view.await.map_err(|e| Refusal::failed(e.to_string()))?)
}

// ---- copies of the configuration

/// An imported file waits here until it is applied.
#[derive(Default)]
pub struct Imports(Mutex<HashMap<String, (f64, Files)>>);

const IMPORT_TIME: f64 = 1800.0;
const MOST_IMPORTS: usize = 5;
const LARGEST_IMPORT: usize = 60 << 20;
const LARGEST_FILE: u64 = 20 << 20;

fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    ["password", "secret", "hash", "token"].iter().any(|w| name.contains(w)) || name.ends_with("key")
}

/// `settings.json` as `block.name` -> value.
fn flat(all: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (name, value) in all.as_object().into_iter().flatten() {
        match value {
            Value::Object(block) => out.extend(block.iter().map(|(k, v)| (format!("{name}.{k}"), v.clone()))),
            _ => {
                out.insert(name.clone(), value.clone());
            }
        }
    }
    out
}

fn by_id(all: &Value) -> Vec<(String, Value)> {
    let id = |r: &Value| r["id"].as_str().map(str::to_owned).unwrap_or_else(|| r["id"].to_string());
    all["repos"].as_array().map(|l| l.iter().filter(|r| r.is_object()).map(|r| (id(r), r.clone())).collect()).unwrap_or_default()
}

/// Fields of a repository's record that putting a copy back can change, and whether that takes care.
const RECORD_FIELDS: [(&str, bool); 8] = [
    ("name", false),
    ("short_name", false),
    ("kind", false),
    ("config_file", true),
    ("counts_as_backup", false),
    ("write_mode", true),
    ("engine", true),
    ("engine_moved_from", true),
];

fn names(accounts: &Value) -> Vec<String> {
    let mut out: Vec<String> =
        accounts["users"].as_array().map(|l| l.iter().filter(|u| u.is_object()).map(|u| u["username"].as_str().unwrap_or("None").to_owned()).collect()).unwrap_or_default();
    out.sort_unstable();
    out
}

fn settings_changes(now: &Value, then: &Value, items: &mut Vec<Value>) {
    let (now, then) = (flat(now), flat(then));
    let shown = |name: &str, value: Option<&Value>| match value {
        None | Some(Value::Null) => Value::Null,
        Some(_) if is_secret(name) => json!("(hidden)"),
        Some(value) => value.clone(),
    };
    for path in now.keys().chain(then.keys()).collect::<BTreeSet<_>>() {
        let (a, b) = (now.get(path).filter(|v| !v.is_null()), then.get(path).filter(|v| !v.is_null()));
        if a != b {
            let name = path.rsplit('.').next().unwrap_or(path);
            let takes_care = is_secret(name) || ELSEWHERE.iter().any(|(n, _)| *n == name);
            items.push(json!({"risky": takes_care, "now": shown(name, a), "backup": shown(name, b), "id": format!("settings:{path}"), "group": "settings", "kind": "setting", "label": path}));
        }
    }
}

fn repository_changes(now: &Value, then: &Value, items: &mut Vec<Value>) {
    let (now, then) = (by_id(now), by_id(then));
    let of = |list: &[(String, Value)], id: &str| list.iter().find(|(i, _)| i == id).map(|(_, r)| r.clone());
    let mut ids: Vec<&String> = now.iter().chain(&then).map(|(id, _)| id).collect();
    ids.sort_unstable_by_key(|id| (id.parse::<u64>().is_err(), id.parse::<u64>().unwrap_or(0), (*id).clone()));
    ids.dedup();
    for id in ids {
        let (a, b) = (of(&now, id), of(&then, id));
        let label = b.as_ref().or(a.as_ref()).and_then(|r| r["name"].as_str()).filter(|n| !n.is_empty()).unwrap_or(id).to_owned();
        let whole = |what: &str| json!({"risky": false, "now": null, "backup": null, "id": format!("repos:{id}:{what}"), "group": "repos", "kind": format!("repo-{what}"), "label": label, "repo": id});
        match (a, b) {
            (None, _) => items.push(whole("added")),
            (_, None) => items.push(whole("removed")),
            (Some(a), Some(b)) => {
                for (field, takes_care) in RECORD_FIELDS.iter().filter(|(f, _)| a[*f] != b[*f]) {
                    items.push(json!({
                        "risky": takes_care, "now": a[*field], "backup": b[*field], "id": format!("repos:{id}:{field}"), "group": "repos", "kind": "repo-field",
                        "label": field, "repo": id, "repo_name": label,
                    }));
                }
            }
        }
    }
}

/// What putting files back would change, one by one.
fn changes(app: &App, files: &Files, groups: &[String]) -> Value {
    let mut items: Vec<Value> = vec![];
    let json_of = |content: Option<&[u8]>| content.and_then(read_json).unwrap_or(Value::Null);
    for (name, content) in files.iter().filter(|(n, _)| group_of(n).is_some_and(|g| groups.iter().any(|c| c == g))) {
        let current = app.own.backups.current(name);
        let (now, then) = (json_of(current.as_deref()), json_of(Some(content)));
        match name.as_str() {
            "settings.json" if then.is_object() => settings_changes(&now, &then, &mut items),
            "ui_state.json" if then.is_object() => {
                let empty = Map::new();
                let (a, b) = (now["tables"].as_object().unwrap_or(&empty), then["tables"].as_object().unwrap_or(&empty));
                let count = a.keys().chain(b.keys()).collect::<BTreeSet<_>>().into_iter().filter(|k| a.get(*k) != b.get(*k)).count();
                if count > 0 {
                    items.push(json!({"risky": false, "now": null, "backup": count, "id": "ui_state", "group": "settings", "kind": "file", "label": "Table layouts"}));
                }
            }
            "drives.json" if then.is_object() && now != then => {
                items.push(json!({"risky": false, "now": null, "backup": null, "id": "drives", "group": "settings", "kind": "file", "label": "Drives in Excluded"}));
            }
            "set-aside.json" if then.is_object() && now != then => {
                items.push(
                    json!({"risky": false, "now": null, "backup": null, "id": "set-aside", "group": "settings", "kind": "file", "label": "Files that are fine without a backup"}),
                );
            }
            "repos.json" if then.is_object() => repository_changes(&now, &then, &mut items),
            "users.json" => {
                let is_same = current.as_deref().is_some_and(|c| with_secret_of(c, None) == with_secret_of(content, None));
                if !is_same {
                    items.push(json!({"risky": true, "now": names(&now), "backup": names(&then), "id": "accounts", "group": "accounts", "kind": "file", "label": "Sign-in accounts and passwords"}));
                }
            }
            _ if group_of(name) == Some("keys") && !items.iter().any(|i| i["id"] == "keys") => {
                items.push(json!({"risky": true, "now": null, "backup": null, "id": "keys", "group": "keys", "kind": "file", "label": "Encryption key files"}));
            }
            _ => {}
        }
    }
    let risky: Vec<Value> = items.iter().filter(|i| i["risky"] == true).map(|i| i["id"].clone()).collect();
    json!({"items": items, "risky": risky})
}

/// The files with what is to stay set back to how it is now.
fn with_kept(app: &App, mut files: Files, keep: &[String]) -> Files {
    let keeps = |id: &str| keep.iter().any(|k| k == id);
    if keeps("accounts") {
        files.remove("users.json");
    }
    if keeps("keys") {
        files.retain(|name, _| group_of(name) != Some("keys"));
    }
    let own = |name: &str| app.own.backups.current(name).and_then(|c| read_json(&c)).unwrap_or(Value::Null);
    let kept: Vec<&str> = keep.iter().filter_map(|k| k.strip_prefix("settings:")).collect();
    if let Some(mut then) = files.get("settings.json").and_then(|c| read_json(c)).filter(|_| !kept.is_empty()) {
        let now = flat(&own("settings.json"));
        for path in kept {
            let (block, name) = path.rsplit_once('.').unwrap_or(("", path));
            let place = if block.is_empty() {
                &mut then
            } else {
                if !then[block].is_object() {
                    then[block] = json!({});
                }
                &mut then[block]
            };
            if let Some(place) = place.as_object_mut() {
                match now.get(path) {
                    Some(value) => place.insert(name.to_owned(), value.clone()),
                    None => place.shift_remove(name),
                };
            }
        }
        files.insert("settings.json".into(), serde_json::to_vec_pretty(&then).unwrap_or_default());
    }
    if let Some(mut then) = files.get("repos.json").and_then(|c| read_json(c)).filter(|_| keep.iter().any(|k| k.starts_with("repos:"))) {
        let now = by_id(&own("repos.json"));
        for record in then["repos"].as_array_mut().into_iter().flatten() {
            let id = record["id"].as_str().map(str::to_owned).unwrap_or_else(|| record["id"].to_string());
            let Some((_, own)) = now.iter().find(|(i, _)| *i == id) else { continue };
            for (field, _) in RECORD_FIELDS.iter().filter(|(f, _)| keeps(&format!("repos:{id}:{f}"))) {
                if let Some(record) = record.as_object_mut() {
                    match own.get(*field) {
                        Some(value) => record.insert((*field).to_owned(), value.clone()),
                        None => record.shift_remove(*field),
                    };
                }
            }
        }
        files.insert("repos.json".into(), serde_json::to_vec_pretty(&then).unwrap_or_default());
    }
    files
}

fn chosen_groups(b: &mut Body) -> Result<Vec<String>, Refusal> {
    let groups = if b.value.get("groups").is_some() { b.texts("groups") } else { vec!["settings".into(), "repos".into()] };
    known(groups)
}

fn known(groups: Vec<String>) -> Result<Vec<String>, Refusal> {
    if groups.is_empty() || groups.iter().any(|g| !GROUPS.contains(&g.as_str())) { Err(Refusal::bad("choose what to restore")) } else { Ok(groups) }
}

pub async fn backups(app: Shared, _: Asked) -> Answer {
    let keep: Map<String, Value> = KEEP.iter().map(|(kind, n)| ((*kind).to_owned(), json!(n))).collect();
    sent(json!({"backups": app.own.backups.list(), "notices": app.own.backups.notices(), "keep": keep, "groups": GROUPS}))
}

pub async fn back_up(app: Shared, _: Asked) -> Answer {
    sent(app.own.backups.create("manual", "").ok_or_else(|| Refusal::failed("The backup could not be written; see the app log."))?)
}

pub async fn preview(app: Shared, asked: Asked) -> Answer {
    let groups = asked.query().text_or("groups", "settings,repos,accounts,keys");
    let groups: Vec<String> = groups.split(',').filter(|g| GROUPS.contains(g)).map(str::to_owned).collect();
    let files = app.own.backups.files(&asked.part("backup_id"))?;
    sent(changes(&app, &files, &groups))
}

/// The list of repositories is still the other server's to write.
fn is_ours(app: &App, groups: &[String]) -> Result<(), Refusal> {
    if app.stand_in.is_some() && groups.iter().any(|g| g == "repos") { Err(Refusal::NotOurs) } else { Ok(()) }
}

pub async fn restore(app: Shared, asked: Asked) -> Answer {
    let id = asked.part("backup_id");
    let mut b = asked.body()?;
    let (groups, keep) = (chosen_groups(&mut b), b.texts_or_none("keep"));
    b.checked()?;
    let groups = groups?;
    is_ours(&app, &groups)?;
    let files = with_kept(&app, app.own.backups.files(&id)?, &keep);
    let (restored, safety) = app.own.backups.put_back(&files, &groups, &format!("before restoring {id}"))?;
    app.own.audit.write(&asked.caller().actor, Entry { event: "config", action: "restore", summary: json!({"backup": id, "files": restored, "kept": keep}), ..Entry::default() });
    sent(json!({"restored": restored, "safety": safety, "restart_needed": true}))
}

pub async fn export(app: Shared, asked: Asked) -> Answer {
    let groups = known(asked.query().text_or("groups", "settings,repos").split(',').filter(|g| !g.is_empty()).map(str::to_owned).collect())?;
    let files = app.own.backups.to_export(&groups)?;
    let mut sorted = groups.clone();
    sorted.sort_unstable();
    let about = json!({"app": "KopiaLens", "version": app.own.backups.version(), "at": now(), "groups": sorted, "files": files.keys().collect::<Vec<_>>()});
    let about = serde_json::to_vec_pretty(&about).unwrap_or_default();
    let all = files.iter().map(|(name, content)| (name.as_str(), content.as_slice())).chain([("manifest.json", about.as_slice())]);
    let packed = crate::exports::packed(all).map_err(|e| Refusal::failed(e.to_string()))?;
    app.own.audit.write(&asked.caller().actor, Entry { event: "config", action: "export", summary: json!({"groups": groups}), ..Entry::default() });
    let stamp = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y-%m-%d-%H%M").to_string();
    let name = HeaderValue::from_str(&format!("attachment; filename=\"kopialens-config-backup-{stamp}.zip\"")).map_err(|e| Refusal::failed(e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("application/zip")), (header::CONTENT_DISPOSITION, name)], packed).into_response())
}

/// Reads an exported file. Nothing but our own files in it, none in a folder, none damaged.
fn unpacked(content: &[u8]) -> Result<(Value, Files), String> {
    const NOT_OURS: &str = "not a KopiaLens settings export";
    let mut zip = zip::ZipArchive::new(Cursor::new(content)).map_err(|_| NOT_OURS)?;
    let (mut about, mut files) = (None, Files::new());
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|_| NOT_OURS)?;
        let name = file.name().map_err(|_| NOT_OURS)?.into_owned();
        if name != "manifest.json" {
            if name.contains(['/', '\\']) || group_of(&name).is_none() {
                return Err(format!("unexpected file in the export: {name}"));
            }
            if file.size() > LARGEST_FILE {
                return Err(format!("{name} is too large"));
            }
        }
        let mut content = vec![];
        // The size a file claims to have needn't be true
        file.by_ref().take(LARGEST_FILE + 1).read_to_end(&mut content).map_err(|_| NOT_OURS)?;
        if content.len() as u64 > LARGEST_FILE {
            return Err(format!("{name} is too large"));
        }
        if name == "manifest.json" {
            about = Some(read_json(&content).ok_or("the export's manifest is damaged")?);
        } else {
            files.insert(name, content);
        }
    }
    let about = about.ok_or(NOT_OURS)?;
    let damaged: Vec<&str> =
        files.iter().filter(|(n, c)| if n.ends_with(".json") { !read_json(c).is_some_and(|v| v.is_object()) } else { c.is_empty() }).map(|(n, _)| n.as_str()).collect();
    if damaged.is_empty() { Ok((about, files)) } else { Err(format!("damaged in the export: {}", damaged.join(", "))) }
}

pub async fn import(app: Shared, asked: Asked) -> Answer {
    if asked.body.len() > LARGEST_IMPORT {
        return Err(Refusal::Said(StatusCode::PAYLOAD_TOO_LARGE, "That file is too large to be a settings export.".into()));
    }
    let (about, files) = unpacked(&asked.body).map_err(Refusal::bad)?;
    let groups: Vec<String> = files.keys().filter_map(|n| group_of(n)).collect::<BTreeSet<_>>().into_iter().map(str::to_owned).collect();
    let plan = changes(&app, &files, &groups);
    let ticket = random::url_text::<16>();
    let mut waiting = app.imports.0.lock().unwrap_or_else(PoisonError::into_inner);
    waiting.retain(|_, (at, _)| now() - *at <= IMPORT_TIME);
    while waiting.len() >= MOST_IMPORTS {
        let oldest = waiting.iter().min_by(|a, b| a.1.0.total_cmp(&b.1.0)).map(|(ticket, _)| ticket.clone());
        oldest.and_then(|ticket| waiting.remove(&ticket));
    }
    waiting.insert(ticket.clone(), (now(), files));
    sent(json!({"token": ticket, "version": about["version"].as_str().unwrap_or_default(), "exported_at": about["at"], "groups": groups, "plan": plan}))
}

pub async fn apply_import(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (ticket, groups, keep) = (b.needed("token"), chosen_groups(&mut b), b.texts_or_none("keep"));
    b.checked()?;
    let groups = groups?;
    if groups.iter().any(|g| g == "repos") && app.stand_in.is_some() {
        return Err(Refusal::Said(StatusCode::CONFLICT, "Importing repositories isn't possible in this preview.".into()));
    }
    let files = app.imports.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&ticket);
    let (_, files) = files.ok_or_else(|| Refusal::bad("this import has expired; choose the file again"))?;
    let (restored, safety) = app.own.backups.put_back(&with_kept(&app, files, &keep), &groups, "before an import")?;
    app.own.audit.write(&asked.caller().actor, Entry { event: "config", action: "import", summary: json!({"files": restored, "kept": keep}), ..Entry::default() });
    sent(json!({"restored": restored, "safety": safety, "restart_needed": true}))
}

pub async fn dismiss(app: Shared, asked: Asked) -> Answer {
    app.own.backups.dismiss(&asked.part("notice_id"));
    sent(json!({"ok": true}))
}
