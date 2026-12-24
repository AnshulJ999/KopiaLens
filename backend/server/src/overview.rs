//! What the page asks for first: the repositories, the settings, how current each index is, encryption, and how far
//! setting up has come.

use std::fs;

use kopialens_state::now;
use kopialens_state::settings::truth;
use kopialens_state::vault::Level;
use serde_json::{Map, Value, json};

use crate::activity::{is_setup_needed, pause_state};
use crate::asked::Asked;
use crate::gate::cookie;
use crate::host::in_container;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::{Answer, App, Shared, sent};

/// The layout of the data folder this version writes.
const FORMAT: i64 = 5;

/// What the sample copy says about itself. `None` for a real one.
pub fn sample(app: &App) -> Option<Value> {
    app.is_demo.then(|| app.own.vault.read_json(&app.own.data.join("demo.json"))).flatten()
}

// ---- repositories

/// Whether a field of a storage's connection is a credential. Names nobody has seen before count if they look like one.
fn is_credential(name: &str) -> bool {
    const PLAIN: [&str; 5] = ["credentialsfile", "serviceaccountcredentialsfile", "keyfile", "accesskeyid", "keyid"];
    const SECRET: [&str; 5] = ["key", "clientcertificate", "embeddedconfig", "rcloneenv", "storagekey"];
    let name = name.to_lowercase();
    !PLAIN.contains(&name.as_str())
        && (SECRET.contains(&name.as_str()) || ["secret", "password", "token", "credential", "keydata", "storagekey", "sas"].iter().any(|w| name.contains(w)))
}

fn without_credentials(value: &Value) -> Value {
    match value {
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), if is_credential(k) { json!("***") } else { without_credentials(v) })).collect::<Map<_, _>>().into(),
        Value::Array(list) => list
            .iter()
            .map(|v| match v {
                // Such as `SOME_TOKEN=...` in a list of variables
                Value::String(t) if t.split_once('=').is_some_and(|(name, _)| is_credential(name)) => json!("***"),
                other => without_credentials(other),
            })
            .collect(),
        other => other.clone(),
    }
}

fn storage_kind(storage: &str) -> &'static str {
    match storage {
        "filesystem" => "local",
        "sftp" | "webdav" | "rclone" => "network",
        "s3" | "b2" | "gcs" | "azureBlob" | "gdrive" => "cloud",
        "server" => "server",
        _ => "unknown",
    }
}

fn described(app: &App, repo: &Repo, sample: Option<&Value>) -> Value {
    let (all, connection) = (&repo.record, app.kopia.connection(repo));
    let mut storage = all["storage"].clone();
    if storage["type"].as_str().is_none_or(str::is_empty) && connection.is_through_server {
        // kopia doesn't name the storage behind a server, so its address stands for it
        storage = json!({"type": "server", "config": {"url": connection.server}});
    }
    let kind = storage["type"].as_str().unwrap_or_default();
    let config = if storage["config"].is_object() { without_credentials(&storage["config"]) } else { json!({}) };
    let text = |name: &str| all[name].as_str().unwrap_or_default();
    let is_shown_as_sample = repo.demo && sample.is_none_or(|s| s.get("show").is_none());
    let mut out = json!({
        "id": repo.id, "name": if text("name").is_empty() { &repo.id } else { text("name") }, "short_name": text("short_name"), "kind": repo.kind,
        "config_file": text("config_file"), "source": if text("source").is_empty() { "connected" } else { text("source") },
        "counts_as_backup": all.get("counts_as_backup").cloned().unwrap_or(json!(true)), "unique_id": text("unique_id"),
        "storage": {
            "type": kind, "kind": storage_kind(kind), "config": config, "capacity": all.get("capacity").filter(|c| truth(c)).cloned().unwrap_or(json!({})),
            "captured_at": all.get("status_at").filter(|t| truth(t)).cloned().unwrap_or(json!(0)),
        },
        "via_server": connection.is_through_server, "kopia_readonly": connection.is_read_only, "demo": is_shown_as_sample, "sample": truth(&all["sample"]),
    });
    if repo.demo && !is_shown_as_sample {
        out["demo_badge"] = json!(sample.is_some_and(|s| s["show"]["badge"] == true));
    }
    out
}

/// Settings with everything that could be a secret left out. Saving them sends single values, so nothing is lost by it.
fn without_secrets(value: &Value) -> Value {
    const SECRET: [&str; 6] = ["password", "password_hash", "secret", "token", "api_key", "api_key_hash"];
    match value {
        Value::Object(map) => map.iter().filter(|(k, _)| !SECRET.contains(&k.to_lowercase().as_str())).map(|(k, v)| (k.clone(), without_secrets(v))).collect::<Map<_, _>>().into(),
        Value::Array(list) => list.iter().map(without_secrets).collect(),
        other => other.clone(),
    }
}

/// The version of the data folder, and whether a newer KopiaLens wrote it.
fn data_format(app: &App) -> Value {
    let kept = fs::read(app.own.data.join("data_version.json")).ok().and_then(|t| kopialens_state::document::read_json(&t));
    let version = kept.as_ref().and_then(|v| v["version"].as_i64());
    let is_newer = version.is_some_and(|v| v > FORMAT);
    let detail = format!(
        "This data folder was written by a newer KopiaLens (version {}; this app writes {FORMAT}). Nothing will be migrated and the version stamp is left untouched; use the newer app, or point KopiaLens at a different data folder.",
        version.unwrap_or_default()
    );
    json!({
        "version": version.unwrap_or(1), "app_version": FORMAT, "unversioned": version.is_none(), "newer": is_newer, "pending": [], "running": false, "last": null, "error": "",
        "detail": if is_newer { detail } else { String::new() },
    })
}

/// The channel updates come from: the one chosen, else the one this version belongs to.
fn channel(app: &App) -> &'static str {
    let version = |text: &str| -> Vec<u64> { text.split(['-', '+']).next().unwrap_or_default().split('.').map(|n| n.parse().unwrap_or(0)).collect() };
    let own = env!("CARGO_PKG_VERSION");
    match app.own.settings.chosen("update_channel").as_ref().and_then(Value::as_str) {
        Some("stable") => "stable",
        Some("beta") => "beta",
        _ => {
            let known = app.own.vault.read_json(&app.own.data.join("checkin.json")).unwrap_or_default();
            let is_ahead = known["update_info"]["stable"].as_str().is_some_and(|stable| version(own) > version(stable));
            if own.contains('-') || is_ahead { "beta" } else { "stable" }
        }
    }
}

pub async fn repos(app: Shared, _: Asked) -> Answer {
    const SMALLEST: u64 = 512;
    const LARGEST: u64 = 3072;
    let mut settings = app.own.settings.all();
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    let memory = {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        system.cgroup_limits().map_or(system.total_memory(), |c| c.total_memory.min(system.total_memory()))
    };
    let automatic = (memory / (1 << 20) / 8).clamp(SMALLEST, LARGEST);
    let own = &mut settings["kopialens"];
    // The hash signs cookies, so it never leaves this computer
    if let Some(own) = own.as_object_mut() {
        own.shift_remove("auth_password_hash");
    }
    own["auth_protected"] = json!(app.own.accounts.needed());
    own["update_channel"] = json!(channel(&app));
    own["memory_auto"] = json!(if automatic.is_multiple_of(1024) { format!("{}GB", automatic / 1024) } else { format!("{automatic}MB") });
    own["threads_auto"] = json!((processors / 2).min(automatic / 256).max(1));
    own["threads_worker"] = json!(processors.min(4).min(automatic / 256).max(1));
    own["cpu_count"] = json!(processors);
    let order: Vec<String> = own["repo_order"].as_array().into_iter().flatten().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect();
    let (list, sample) = (app.repos.list(), sample(&app));
    let mut repos: Vec<&Repo> = list.all.iter().collect();
    repos.sort_by_key(|r| order.iter().position(|id| *id == r.id).unwrap_or(order.len()));
    sent(json!({
        "repos": repos.into_iter().map(|r| described(&app, r, sample.as_ref())).collect::<Vec<_>>(),
        "kopia": app.programs.shown(&app.own.settings, app.is_demo),
        "data": data_format(&app),
        "settings": without_secrets(&settings),
    }))
}

// ---- setting up

pub async fn setup(app: Shared, asked: Asked) -> Answer {
    let (own, first_run) = (&app.own, app.own.first_run());
    let is_open = !first_run.needs_code() || own.is_setup_cookie(cookie(&asked.parts.headers, &own.cookie("setup")));
    let is_addon = kopialens_state::variable("KOPIALENS_HA_INGRESS").is_some();
    let chosen = |name: &str| own.settings.chosen(name).unwrap_or(Value::Null);
    let mut out = json!({
        "needed": is_setup_needed(&app), "first_run": first_run.shown(), "setup_unlocked": is_open, "profile": own.reach.profile(), "ingress": is_addon,
        "docker": in_container(), "setup_skipped": truth(&chosen("setup_skipped")),
    });
    // Until setting up is open, nothing about the repositories is told
    if is_open {
        let one_of = |name: &str, known: &[&str]| chosen(name).as_str().filter(|v| known.contains(v)).unwrap_or_default().to_owned();
        let (list, sample) = (app.repos.list(), sample(&app));
        let more = json!({
            "rerun": truth(&chosen("setup_rerun")), "resume_step": one_of("setup_step", &["connect", "protect", "start", "summary"]), "kopia_user": one_of("kopia_user", &["yes", "no"]),
            "protection_chosen": own.accounts.decided(), "has_account": own.accounts.any(), "encryption_level": if own.vault.is_set_up() { own.vault.level() } else { Level::Off }.name(),
            "kopia": app.programs.shown(&own.settings, app.is_demo), "index_mode": own.settings.get("index_mode"), "index_time": own.settings.get("index_time"),
            "index_time_set": own.settings.chosen("index_time").is_some(), "allowed_hosts": own.settings.get("allowed_hosts"),
            "repos": list.all.iter().map(|r| { let mut d = described(&app, r, sample.as_ref()); if let Some(d) = d.as_object_mut() { d.shift_remove("demo_badge"); } d["demo"] = json!(r.demo); d }).collect::<Vec<_>>(),
        });
        if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
            out.extend(more);
        }
    }
    sent(out)
}

// ---- how current each index is

/// While another server runs the indexing, only it knows how far that is.
fn runs_indexing(app: &App) -> Result<(), Refusal> {
    if app.stand_in.is_some() { Err(Refusal::NotOurs) } else { Ok(()) }
}

pub async fn freshness(app: Shared, _: Asked) -> Answer {
    runs_indexing(&app)?;
    let kept = app.own.vault.read_json(&app.own.data.join("bg_worker_state.json")).unwrap_or_default();
    let is_showcase = sample(&app).is_some_and(|s| s.get("show").is_some());
    let time = |v: &Value| v.as_f64().filter(|t| *t != 0.0);
    let repos: Vec<Value> = app
        .repos
        .list()
        .all
        .iter()
        .map(|r| {
            let error = &kept["errors"][&r.id];
            let (mut last, mut tried) = (time(&kept["success"][&r.id]), time(&kept["nightly"][&r.id]));
            if is_showcase {
                // Its clock starts anew each time, so times saved earlier would read wrong
                (last, tried) = (Some(app.started_at() - 7200.0), Some(app.started_at() - 7200.0));
            }
            let mut row = json!({
                "repo": r.id, "name": r.record["name"].as_str().unwrap_or(&r.id), "kind": r.kind, "via_server": app.kopia.connection(r).is_through_server, "last_index": last,
                "last_attempt": tried, "running": false, "started": null, "elapsed": null, "error": error["reason"], "error_at": error["at"],
            });
            if is_showcase || r.kind == "backblaze" {
                row["pending"] = json!(false);
            }
            row
        })
        .collect();
    sent(json!({"repos": repos, "now": app.now(), "pause": pause_state(&app)}))
}

/// When a repository's index was written, on this computer's clock.
fn written(app: &App, repo: &str) -> Option<String> {
    let file = app.own.data.join("engine").join(format!("repo{repo}")).join("manifest.json");
    let at = jiff::Timestamp::try_from(fs::metadata(file).and_then(|m| m.modified()).ok()?).ok()?;
    Some(jiff::tz::TimeZone::system().to_datetime(at).strftime("%Y-%m-%d %H:%M:%S%.6f").to_string())
}

pub async fn index_status(app: Shared, asked: Asked) -> Answer {
    let mut q = asked.query();
    let repo = q.needed("repo");
    q.checked()?;
    let record = app.repos.list().get(&repo).cloned().ok_or_else(|| Refusal::bad(format!("unknown repo '{repo}'")))?;
    if record.kind != "kopia" {
        return Err(Refusal::bad(format!("repo '{repo}' is not a kopia repo (use /api/backblaze/*)")));
    }
    runs_indexing(&app)?;
    if app.kopia.connection(&record).is_through_server {
        return sent(json!({"repo": repo, "via_server": true, "never_indexed": false, "building": false}));
    }
    let listing = app.listing(&repo)?;
    let total: usize = listing.keys().iter().filter_map(|k| listing.get(k)).map(<[_]>::len).sum();
    let known = app.ask(&repo, move |index, _| {
        // Only those kopia still lists: one that was deleted since doesn't count
        let known: std::collections::HashSet<&str> = index.snapshots.id.iter().map(String::as_str).collect();
        let held = listing.keys().iter().filter_map(|k| listing.get(k)).flatten().filter(|s| known.contains(s.id.as_str())).count();
        let versions: usize = (0..index.rows.name.len()).map(|row| index.rows.versions.get(row) as usize).sum();
        Ok((held, versions))
    });
    match known.await {
        Ok((held, versions)) => sent(json!({
            "repo": repo, "snapshots": total, "indexed_snapshots": held, "missing_snapshots": total - held, "files": versions, "last_indexed_at": written(&app, &repo), "never_indexed": false,
            "building": false, "error": null,
        })),
        Err(Refusal::Index(kopialens_index::Error::NoIndex)) => sent(json!({
            "repo": repo, "snapshots": total, "indexed_snapshots": 0, "missing_snapshots": total, "files": 0, "last_indexed_at": null, "never_indexed": true, "building": false, "error": null,
        })),
        Err(e) => Err(e),
    }
}

// ---- encryption

pub async fn encryption(app: Shared, _: Asked) -> Answer {
    // Whether the files stand as the level asks is known to whoever rewrites them
    runs_indexing(&app)?;
    let vault = &app.own.vault;
    let level = vault.level();
    let state = |repo: &str| -> (Value, bool) {
        let file = app.own.data.join("engine").join(format!("repo{repo}")).join("manifest.json");
        let manifest = fs::read(file).ok().and_then(|t| kopialens_state::document::read_json(&t));
        manifest.map_or((Value::Null, level != Level::Off), |m| (m["made_from"]["generation"].clone(), truth(&m["encrypted"])))
    };
    let list = app.repos.list();
    let repos: Vec<Value> = list
        .all
        .iter()
        .filter(|r| r.kind == "kopia")
        .map(|r| {
            let (generation, is_encrypted) = state(&r.id);
            json!({"repo": r.id, "generation": generation, "encrypted": is_encrypted, "pending": !generation.is_null() && is_encrypted != (level != Level::Off)})
        })
        .collect();
    let pending: Vec<&Value> = repos.iter().filter(|r| r["pending"] == true).map(|r| &r["repo"]).collect();
    sent(json!({
        "configured": vault.is_set_up(), "level": level.name(), "enabled": vault.covers_index(), "unlocked": vault.is_open(), "remembered": false, "remember_state": "off",
        "has_recovery": vault.has_recovery(), "pending": pending, "repos": repos, "backblaze": {"repo": "bz", "generation": null, "encrypted": false, "pending": false, "exists": false},
        "files_pending": 0, "set_aside": [],
    }))
}

// ---- about

pub async fn about(app: Shared, _: Asked) -> Answer {
    let version = data_format(&app)["version"].clone();
    let folder = app.shown_folder(&[]);
    let config = if app.is_demo { folder.clone() } else { app.own.config.display().to_string() };
    sent(json!({
        "notices": false, "version": env!("CARGO_PKG_VERSION"), "commit": option_env!("KOPIALENS_COMMIT").unwrap_or_default(), "profile": app.own.reach.profile(), "data_dir": folder,
        "config_dir": config, "data_format": version, "kopia": app.programs.shown(&app.own.settings, app.is_demo), "python": "",
        "os": format!("{} {}", sysinfo::System::name().unwrap_or_default(), sysinfo::System::os_version().unwrap_or_default().split(' ').next().unwrap_or_default()).trim(),
        "compiled": !cfg!(debug_assertions), "platform": if cfg!(windows) { "win32" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" },
        "certificates": "the system default",
    }))
}

impl App {
    /// When this server started, on the clock it shows.
    pub fn started_at(&self) -> f64 {
        self.now() - if self.has_own_clock() { 0.0 } else { now() - self.own.started.at }
    }
}
