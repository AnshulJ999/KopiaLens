//! What a person sees of a request that waits for their approval: one line, the facts with real values, and for a
//! deletion some of what would go.

use kopialens_state::approvals::{Described, Sent};
use kopialens_state::permissions::{Mode, policy_changes};
use kopialens_state::reach::Access;
use serde_json::{Value, json};

use crate::App;
use crate::jobs::Kind;
use crate::policies::field_changes;

fn with_commas(n: usize) -> String {
    let digits = n.to_string();
    let first = digits.len() % 3;
    let mut out = digits[..first].to_owned();
    for i in (first..digits.len()).step_by(3) {
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&digits[i..i + 3]);
    }
    out
}

fn counted(n: usize, word: &str) -> String {
    format!("{} {word}{}", with_commas(n), if n == 1 { "" } else { "s" })
}

fn plain(value: &Value) -> String {
    match value {
        Value::Null => "not set".into(),
        Value::String(t) if t.is_empty() => "not set".into(),
        Value::String(t) => t.clone(),
        Value::Bool(on) => if *on { "on" } else { "off" }.into(),
        Value::Array(list) if list.is_empty() => "none".into(),
        Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn change(before: &Value, after: &Value) -> String {
    format!("{} → {}", plain(before), plain(after))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The repository a request is about.
fn repo_of<'a>(sent: &Sent<'a>) -> Option<&'a str> {
    if (sent.method, sent.route) == ("DELETE", "/api/setup/repos/{repo}") {
        return sent.path.trim_end_matches('/').rsplit('/').next();
    }
    sent.body["repo"].as_str().or_else(|| sent.query.get("repo").map(String::as_str)).filter(|r| !r.is_empty())
}

trait Fact {
    fn fact(&mut self, name: impl Into<String>, value: impl Into<String>);
}

impl Fact for Described {
    fn fact(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.facts.push([name.into(), value.into()]);
    }
}

fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{value:.0} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

fn deletion(app: &App, repo: &str, kind: &str, params: &Value, place: &str, out: &mut Described) {
    match kind {
        "remove_files" => {
            let Some(plan) = app.removals.get(text(&params["plan_token"]), repo) else {
                out.label = format!("Remove files from the backups in {place}");
                return out.fact("Plan", "expired or not found: the removal will be refused");
            };
            out.label = format!("Remove {} from the backups in {place}", counted(plan.files, "file"));
            out.detail = format!("Frees about {} of backup storage.", size(plan.packed));
            out.fact("Files", with_commas(plan.files));
            out.fact("Frees", format!("{} of backup storage", size(plan.packed)));
            out.fact("File data", size(plan.size));
            out.fact("Backed-up folders", plan.reach().map_or_else(|| "every one".into(), |n| counted(n, "folder")));
            if plan.others > 0 {
                out.fact("Also removed with them", format!("{} (same name or same content)", counted(plan.others as usize, "other file")));
            }
            out.sample = plan.sample.iter().map(|p| json!(p)).collect();
            out.sample_total = plan.files as u64;
        }
        "snapshot_delete" => {
            let ids = params["snapshot_ids"].as_array().cloned().unwrap_or_default();
            out.label = format!("Delete {} from {place}", counted(ids.len(), "snapshot"));
            out.fact("Snapshots", with_commas(ids.len()));
            out.sample_total = ids.len() as u64;
            out.sample = ids.into_iter().take(10).collect();
        }
        "prune_versions" => out.label = format!("Prune old file versions in {place}"),
        _ => {
            let source = text(&params["source"]);
            out.label = format!("Delete every snapshot of {} in {place}", if source.is_empty() { "a source" } else { source });
            out.fact("Source", source);
        }
    }
}

fn policies(app: &App, repo: &str, writes: &[Value], out: &mut Described) {
    for write in writes {
        let (target, changes) = (plain(&write["target"]), policy_changes(write));
        if kopialens_state::settings::truth(&changes["delete_policy"]) {
            out.fact(target, "the whole policy is removed (it falls back to its parent's)");
            continue;
        }
        match field_changes(app, repo, &target, &changes) {
            None => out.fact(target, "couldn't read the current policy"),
            Some(lines) => lines.iter().for_each(|(path, before, after)| out.fact(format!("{target}: {}", path.rsplit('.').next().unwrap_or(path)), change(before, after))),
        }
    }
}

/// Remote access in the words of its screen.
fn remote_access(app: &App, body: &Value, out: &mut Described) {
    const NAMES: [(&str, &str); 7] = [
        ("access", "Who can open KopiaLens"),
        ("access_addresses", "Allowed addresses"),
        ("https", "HTTPS"),
        ("https_cert", "Certificate file"),
        ("https_key", "Key file"),
        ("trusted_proxies", "Trusted proxy addresses"),
        ("allowed_hosts", "Hostnames"),
    ];
    let reach = &app.own.reach;
    let said = |name: &str, value: &Value| match (name, value.as_str()) {
        ("access", Some("window")) => json!("This window only"),
        ("access", Some("computer")) => json!("This computer"),
        ("access", Some("addresses")) => json!("These addresses"),
        ("access", Some("network")) => json!("Anyone on the network"),
        ("https", Some("auto")) => json!("Certificate made by KopiaLens"),
        ("https", Some("files")) => json!("My own certificate files"),
        _ => value.clone(),
    };
    for (name, label) in NAMES.iter().filter(|(name, _)| !body[*name].is_null()) {
        let now = match *name {
            "access" => json!(Access::name(reach.access())),
            "access_addresses" => json!(reach.addresses()),
            "https" => json!(reach.https()),
            "trusted_proxies" => json!(reach.proxies()),
            "allowed_hosts" => json!(reach.hosts()),
            other => app.own.settings.chosen(other).unwrap_or(Value::Null),
        };
        out.fact(*label, change(&said(name, &now), &said(name, &body[*name])));
    }
}

pub fn described(app: &App, sent: &Sent) -> Described {
    let (body, repo) = (sent.body, repo_of(sent));
    let place = repo.map(|id| app.repos.list().get(id).map_or_else(|| format!("repo {id}"), |r| r.called())).unwrap_or_default();
    let mut out = Described { label: format!("{} {}", sent.method, sent.route), ..Described::default() };
    if !place.is_empty() {
        out.fact("Repository", place.clone());
    }
    let of = |value: &Value, other: &str| if text(value).is_empty() { other.to_owned() } else { text(value).to_owned() };
    match (sent.method, sent.route) {
        ("POST", "/api/jobs/start") => {
            let (kind, params, repo) = (text(&body["kind"]), &body["params"], repo.unwrap_or_default());
            let writes = params["writes"].as_array().cloned().unwrap_or_default();
            match kind {
                "remove_files" | "snapshot_delete" | "prune_versions" | "source_delete" => deletion(app, repo, kind, params, &place, &mut out),
                "policy_write" if !text(&params["then"]["kind"]).is_empty() => {
                    deletion(app, repo, text(&params["then"]["kind"]), &params["then"]["params"], &place, &mut out);
                    let mut rest = out.label.chars();
                    let first = rest.next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
                    out.label = format!("Save policies, then: {first}{}", rest.as_str());
                    policies(app, repo, &writes, &mut out);
                }
                "policy_write" => {
                    out.label = format!("Save policies in {place} that lower retention or remove a policy");
                    policies(app, repo, &writes, &mut out);
                }
                _ => out.label = format!("Start \"{}\" in {place}", Kind::named(kind).map_or(kind, |k| k.label)),
            }
        }
        ("POST", "/api/policies/save") => {
            out.label = format!("Save a policy for {} in {place} that lowers retention or removes the policy", plain(&body["target"]));
            policies(app, repo.unwrap_or_default(), &[json!({"target": body["target"], "changes": body["changes"]})], &mut out);
        }
        ("POST", "/api/write-mode") => {
            let target = if place.is_empty() { "every repository" } else { &place };
            let new = Mode::named(text(&body["mode"])).unwrap_or_else(|| app.app_mode());
            out.label = format!("Set the write mode of {target} to {}", new.label());
            out.fact("Write mode", format!("{} → {}", app.mode(repo).label(), new.label()));
            out.needs_password = new == Mode::Full;
        }
        ("POST", "/api/settings") => {
            let own = body["kopialens"].as_object().filter(|o| !o.is_empty());
            let mut names: Vec<&String> = own.or(body.as_object()).map(|o| o.keys().collect()).unwrap_or_default();
            names.sort_unstable();
            out.label = format!("Change settings: {}", names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", "));
            if let Some(own) = own {
                names.iter().for_each(|name| out.fact(name.as_str(), change(&app.own.settings.get(name), &own[name.as_str()])));
            }
        }
        ("POST", "/api/account/enabled") => {
            out.label = "Turn sign-in off".into();
            out.fact("Sign-in", "on → off");
        }
        ("POST", "/api/access") => {
            out.label = "Change remote access".into();
            remote_access(app, body, &mut out);
        }
        ("POST", "/api/encryption/level") => {
            out.label = format!("Lower index encryption to {}", plain(&body["level"]));
            out.fact("Index encryption", change(&json!(app.own.vault.level().name()), &body["level"]));
        }
        ("POST", "/api/engine/source-pause") => {
            out.fact("Source", text(&body["source"]));
            out.label = format!("Pause backups of {}", of(&body["source"], "a source"));
        }
        ("DELETE", "/api/setup/repos/{repo}") => out.label = format!("Remove {} from KopiaLens", if place.is_empty() { "a repository" } else { &place }),
        ("POST", "/api/policies/restore") => out.label = format!("Restore the policies of {place} from a backup"),
        (_, route) if route.starts_with("/api/devnotes/") => out.label = "Change review notes".into(),
        (method, route) => {
            if let Some((_, label)) = PLAIN.iter().find(|(key, _)| key.split_once(' ') == Some((method, route))) {
                out.label = (*label).into();
            }
        }
    }
    out
}

const PLAIN: [(&str, &str); 16] = [
    ("POST /api/repository/limits", "Change the speed limits of a repository"),
    ("POST /api/actions/remove-files", "Remove files from the backups"),
    ("POST /api/actions/remove-bat", "Create a script that removes files from the backups"),
    ("POST /api/actions/snapshot-delete", "Delete snapshots"),
    ("POST /api/client/scripts", "Allow snapshot scripts (kopia runs commands on this computer)"),
    ("POST /api/engine/pause", "Pause all backups"),
    ("POST /api/config-backups/import/apply", "Import a settings backup"),
    ("POST /api/config-backups/{backup_id}/restore", "Restore a settings backup"),
    ("POST /api/notify/profile/delete", "Delete a notification profile"),
    ("POST /api/setup/kopia", "Change the kopia program KopiaLens runs"),
    ("DELETE /api/licence", "Remove the licence"),
    ("POST /api/encryption/remember", "Remember the encryption password on this computer"),
    ("POST /api/encryption/reset", "Reset index encryption"),
    ("POST /api/account/username", "Change the account name"),
    ("POST /api/account/sign-out-all", "Sign everyone out"),
    ("POST /api/setup/repos/{repo}/take-connection", "Take over the connection of another app"),
];
