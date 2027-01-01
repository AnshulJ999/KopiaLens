//! The record of everything KopiaLens changed, or handed out to be changed. Lines are only ever added. Losing one
//! is better than failing the action it belongs to.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::settings::truth;
use crate::vault::Vault;

/// The filters of the log, in the order they are shown.
pub const GROUPS: [&str; 4] = ["changes", "snapshots", "previews", "failed"];
const MOST: usize = 100_000;

pub struct Audit {
    file: PathBuf,
    vault: Arc<Vault>,
}

/// One entry. What isn't known stays `null`.
#[derive(Default)]
pub struct Entry<'a> {
    pub event: &'a str,
    pub action: &'a str,
    pub repo: Option<&'a str>,
    pub summary: Value,
    pub code: Option<i64>,
    pub seconds: Option<f64>,
    pub log_file: Option<&'a str>,
}

/// Kinds that aren't written any more, or that another line tells better.
fn is_retired(entry: &Value) -> bool {
    match entry["action"].as_str() {
        Some("engine-start" | "engine-stop" | "unmount") => true,
        Some("policy-write") => !truth(&entry["summary"]["then"]),
        Some("policy-backup") => matches!(entry["summary"]["trigger"].as_str(), Some("nightly" | "pre-write" | "pre-restore")),
        _ => false,
    }
}

fn group(entry: &Value) -> &'static str {
    match entry["action"].as_str() {
        _ if entry["summary"]["dry"] == true => "previews",
        Some("remove-plan" | "snapshot-estimate" | "snapshot-verify" | "blob-stats") => "previews",
        Some("snapshot-create") => "snapshots",
        _ => "changes",
    }
}

fn has_failed(entry: &Value) -> bool {
    let errors = &entry["summary"]["errors"];
    let errors = errors.as_f64().or_else(|| errors.as_str().and_then(|t| t.trim().parse().ok())).unwrap_or(0.0);
    !entry["rc"].is_null() && entry["rc"].as_f64() != Some(0.0) || errors > 0.0
}

impl Audit {
    pub fn new(data: &Path, vault: Arc<Vault>) -> Self {
        Audit { file: data.join("audit.jsonl"), vault }
    }

    /// Writes an entry down, with who did it.
    pub fn write(&self, actor: &str, entry: Entry) {
        let time = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()).strftime("%Y-%m-%dT%H:%M:%S").to_string();
        let line = json!({
            "ts": time, "event": entry.event, "action": entry.action, "repo": entry.repo,
            "summary": if entry.summary.is_null() { json!({}) } else { entry.summary }, "rc": entry.code,
            "duration_s": entry.seconds.map(|s| (s * 10.0).round() / 10.0), "log_file": entry.log_file, "actor": actor,
        });
        if !self.vault.append(&self.file, &line.to_string()) {
            tracing::warn!("the audit log wasn't written ({} {})", entry.event, entry.action);
        }
    }

    /// The last entries as they are, the oldest first.
    pub fn last(&self, count: usize) -> Vec<Value> {
        let damaged = |line: &str| json!({"ts": null, "event": "corrupt", "action": line.chars().take(80).collect::<String>()});
        self.vault.last_lines(&self.file, count).iter().map(|l| serde_json::from_str(l).unwrap_or_else(|_| damaged(l))).collect()
    }

    /// The last `limit` entries that pass, the oldest first. `groups` empty: all of them.
    pub fn view(&self, limit: usize, repo: &str, groups: &[&str], only_changes: bool) -> Vec<Value> {
        let passes = |e: &Value| {
            let in_groups = |e: &Value| groups.contains(&group(e)) || groups.contains(&"failed") && has_failed(e);
            !is_retired(e) && (repo.is_empty() || e["repo"] == repo) && if groups.is_empty() { !only_changes || group(e) == "changes" } else { in_groups(e) }
        };
        let mut window = limit;
        loop {
            let last = self.last(window);
            let read = last.len();
            let rows: Vec<Value> = last.into_iter().filter(passes).collect();
            if rows.len() >= limit || read < window || window >= MOST {
                return rows[rows.len().saturating_sub(limit)..].to_vec();
            }
            window *= 4;
        }
    }

    /// How many entries each filter has.
    pub fn counts(&self, repo: &str) -> Value {
        let mut out = json!({"changes": 0, "snapshots": 0, "previews": 0, "failed": 0});
        for entry in self.last(MOST).iter().filter(|e| !is_retired(e) && (repo.is_empty() || e["repo"] == repo)) {
            for name in [group(entry)].into_iter().chain(has_failed(entry).then_some("failed")) {
                out[name] = json!(out[name].as_u64().unwrap_or(0) + 1);
            }
        }
        out
    }

    pub fn bytes(&self) -> u64 {
        fs::metadata(&self.file).map_or(0, |m| m.len())
    }
}
