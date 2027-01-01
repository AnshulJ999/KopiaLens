//! kopia's policies: what each target defines, and what applies to one once everything above it is merged in,
//! by kopia's own rules (its `snapshot/policy`). A policy stays the JSON kopia writes, so that nothing in it
//! is lost when it is written back.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::{Map, Value, json};

use crate::cron::{self, Cron};
use crate::policy_fields::{FIELDS, Field};
use crate::retention;

pub const GLOBAL: &str = "(global)";

/// Policies by target: `user@host:path`, `user@host`, `@host`, or [`GLOBAL`].
pub type Defined = BTreeMap<String, Value>;

pub const COMPRESSORS: [&str; 17] = [
    "none",
    "zstd",
    "zstd-fastest",
    "zstd-better-compression",
    "s2-default",
    "s2-better",
    "s2-parallel-4",
    "s2-parallel-8",
    "gzip",
    "gzip-best-speed",
    "gzip-best-compression",
    "pgzip",
    "pgzip-best-speed",
    "pgzip-best-compression",
    "deflate-best-speed",
    "deflate-default",
    "deflate-best-compression",
];

pub fn splitters() -> Vec<String> {
    let sizes = ["128K", "256K", "512K", "1M", "2M", "4M", "8M"];
    let kinds = [("FIXED", ""), ("DYNAMIC", "-BUZHASH"), ("DYNAMIC", "-RABINKARP")];
    kinds.iter().flat_map(|(kind, end)| sizes.iter().map(move |size| format!("{kind}-{size}{end}"))).collect()
}

/// What kopia uses where no policy says anything.
static DEFAULTS: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "retention": {"keepLatest": 10, "keepHourly": 48, "keepDaily": 7, "keepWeekly": 4, "keepMonthly": 24, "keepAnnual": 3, "ignoreIdenticalSnapshots": false},
        "files": {"ignoreDotFiles": [".kopiaignore"]},
        "errorHandling": {"ignoreFileErrors": false, "ignoreDirectoryErrors": false, "ignoreUnknownTypes": true},
        "scheduling": {"runMissed": true},
        "compression": {"compressorName": "none"},
        "metadataCompression": {"compressorName": "zstd-fastest"},
        "splitter": {},
        "actions": {},
        "osSnapshots": {"volumeShadowCopy": {"enable": 0}},
        "logging": {"directories": {"snapshotted": 5, "ignored": 5}, "entries": {"snapshotted": 0, "ignored": 5, "cacheHit": 0, "cacheMiss": 0}},
        "upload": {"maxParallelSnapshots": 1, "parallelUploadAboveSize": 2_i64 << 30},
    })
});

/// Fields where any value counts, zero and false included.
const OPTIONAL: &[&str] = &[
    "retention.keepLatest",
    "retention.keepHourly",
    "retention.keepDaily",
    "retention.keepWeekly",
    "retention.keepMonthly",
    "retention.keepAnnual",
    "retention.ignoreIdenticalSnapshots",
    "files.ignoreCacheDirs",
    "files.oneFileSystem",
    "errorHandling.ignoreFileErrors",
    "errorHandling.ignoreDirectoryErrors",
    "errorHandling.ignoreUnknownTypes",
    "scheduling.runMissed",
    "upload.maxParallelSnapshots",
    "upload.maxParallelFileReads",
    "upload.parallelUploadAboveSize",
    "actions.beforeSnapshotRoot",
    "actions.afterSnapshotRoot",
    "osSnapshots.volumeShadowCopy.enable",
    "logging.directories.snapshotted",
    "logging.directories.ignored",
    "logging.entries.snapshotted",
    "logging.entries.ignored",
    "logging.entries.cacheHit",
    "logging.entries.cacheMiss",
];

/// Fields where zero, false, and empty count as not set.
const PLAIN: &[&str] = &[
    "files.ignore",
    "files.noParentIgnore",
    "files.ignoreDotFiles",
    "files.noParentDotFiles",
    "files.maxFileSize",
    "scheduling.intervalSeconds",
    "scheduling.cron",
    "scheduling.manual",
    "compression.compressorName",
    "compression.minSize",
    "compression.maxSize",
    "metadataCompression.compressorName",
    "splitter.algorithm",
];

/// Lists that add up on the way, until a policy with the flag beside them says to stop.
const JOINED: [(&str, &str); 2] = [("compression.onlyCompress", "compression.noParentOnlyCompress"), ("compression.neverCompress", "compression.noParentNeverCompress")];

/// The value at a dotted path, if there is one.
pub fn get<'a>(policy: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(policy, |at, part| at.get(part)).filter(|v| !v.is_null())
}

pub fn put(policy: &mut Value, path: &str, value: Value) {
    let mut at = policy;
    for part in path.split('.') {
        if !at.is_object() {
            *at = json!({});
        }
        at = &mut at[part];
    }
    *at = value;
}

fn take_out(policy: &mut Value, path: &str) {
    let (above, last) = path.rsplit_once('.').map_or((None, path), |(above, last)| (Some(above), last));
    let holder = match above {
        None => Some(policy),
        Some(above) => above.split('.').try_fold(policy, |at, part| at.get_mut(part)),
    };
    if let Some(Value::Object(map)) = holder {
        map.shift_remove(last);
    }
}

/// Whether a value says anything: not zero, false, or empty.
fn says(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(t)) => !t.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn list<'a>(policy: &'a Value, path: &str) -> &'a [Value] {
    get(policy, path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

pub fn texts(policy: &Value, path: &str) -> Vec<String> {
    list(policy, path).iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

pub fn whole(policy: &Value, path: &str) -> i64 {
    get(policy, path).and_then(Value::as_i64).unwrap_or(0)
}

// ---- targets

/// A target's user, computer, and path; three empty texts for the global policy.
pub fn parts(target: &str) -> (&str, &str, &str) {
    if matches!(target, GLOBAL | "global" | "") {
        return ("", "", "");
    }
    let (who, path) = target.split_once(':').unwrap_or((target, ""));
    let (user, host) = who.split_once('@').unwrap_or((who, ""));
    (user, host, path)
}

fn target_of(user: &str, host: &str, path: &str) -> String {
    match (user, host, path) {
        ("", "", "") => GLOBAL.to_owned(),
        (_, _, "") => format!("{user}@{host}"),
        _ => format!("{user}@{host}:{path}"),
    }
}

/// kopia's way up a path, whichever system it comes from: `C:\a` leads to `C:\`, and that to itself.
fn parent(path: &str) -> String {
    let b = path.as_bytes();
    let has_drive = b.len() >= 3 && b[1] == b':' && matches!(b[2], b'/' | b'\\');
    let (drive, mut rest) = path.split_at(if has_drive { 2 } else { 0 });
    let mut last = rest.rfind(['/', '\\']);
    if let Some(at) = last.filter(|at| *at != 0 && at + 1 == rest.len()) {
        rest = &rest[..at];
        last = rest.rfind(['/', '\\']);
    }
    match last {
        None => path.to_owned(),
        Some(at) => format!("{drive}{}", &rest[..at.max(1)]),
    }
}

/// The policies that count for a target, its own first and then each one further up. Its own is there even
/// when it defines nothing. `draft` stands in for the target's own.
pub fn above<'a>(defined: &'a Defined, target: &str, draft: Option<&'a Value>) -> Vec<(String, &'a Value)> {
    static NOTHING: Value = Value::Null;
    let (user, host, path) = parts(target);
    let own = target_of(user, host, path);
    let of = |key: &str| if key == own && draft.is_some() { draft } else { defined.get(key) };
    let mut out: Vec<(String, &Value)> = vec![];
    let mut add = |key: String| {
        if let Some(policy) = of(&key) {
            out.push((key, policy));
        }
    };
    if !path.is_empty() {
        let mut at = path.to_owned();
        loop {
            add(target_of(user, host, &at));
            let up = parent(&at);
            if up == at {
                break;
            }
            at = up;
        }
    }
    [target_of(user, host, ""), target_of("", host, ""), GLOBAL.to_owned()].into_iter().for_each(&mut add);
    if out.first().is_none_or(|(key, _)| *key != own) {
        out.insert(0, (own, &NOTHING));
    }
    out
}

/// What applies to a target, and which target each value comes from. A field that isn't named there was set
/// by nobody.
pub struct Applied {
    pub policy: Value,
    pub from: BTreeMap<&'static str, String>,
}

impl Applied {
    pub fn origin(&self, path: &str) -> &str {
        self.from.get(path).map_or(GLOBAL, String::as_str)
    }

    fn add(&mut self, policy: &Value, target: &str) {
        for path in OPTIONAL {
            if let (None, Some(value)) = (get(&self.policy, path), get(policy, path)) {
                self.set(path, value.clone(), target);
            }
        }
        for path in PLAIN {
            let value = get(policy, path);
            if let (false, true, Some(value)) = (says(get(&self.policy, path)), says(value), value) {
                self.set(path, value.clone(), target);
            }
        }
        for (path, stop) in JOINED {
            if says(get(&self.policy, stop)) {
                continue;
            }
            let theirs = texts(policy, path);
            if !theirs.is_empty() {
                self.from.insert(path, target.to_owned());
            }
            let mut all: Vec<String> = texts(&self.policy, path).into_iter().chain(theirs).collect();
            all.sort_unstable();
            all.dedup();
            if all.is_empty() {
                take_out(&mut self.policy, path)
            } else {
                put(&mut self.policy, path, json!(all))
            }
            if says(get(policy, stop)) {
                put(&mut self.policy, stop, json!(true));
            }
        }
        const TIMES: &str = "scheduling.timeOfDay";
        const OWN_TIMES: &str = "scheduling.noParentTimeOfDay";
        let theirs = list(policy, TIMES);
        if !theirs.is_empty() {
            self.from.insert(TIMES, target.to_owned());
            if !says(get(&self.policy, OWN_TIMES)) {
                let mut all: Vec<(i64, i64)> = theirs.iter().chain(list(&self.policy, TIMES)).map(time_of_day).collect();
                all.sort_unstable();
                all.dedup();
                put(&mut self.policy, TIMES, all.into_iter().map(|(hour, min)| json!({"hour": hour, "min": min})).collect());
            }
        }
        if says(get(policy, OWN_TIMES)) {
            put(&mut self.policy, OWN_TIMES, json!(true));
        }
    }

    fn set(&mut self, path: &'static str, value: Value, target: &str) {
        put(&mut self.policy, path, value);
        self.from.insert(path, target.to_owned());
    }
}

fn time_of_day(t: &Value) -> (i64, i64) {
    (t["hour"].as_i64().unwrap_or(0), t["min"].as_i64().unwrap_or(0))
}

pub fn applied(defined: &Defined, target: &str, draft: Option<&Value>) -> Applied {
    let mut out = Applied { policy: json!({}), from: BTreeMap::new() };
    let all = above(defined, target, draft);
    for (key, policy) in &all {
        out.add(policy, key);
        if says(policy.get("noParent")) {
            return out;
        }
    }
    out.add(&DEFAULTS, GLOBAL);
    // Scripts for a folder are never inherited
    for path in ["actions.beforeFolder", "actions.afterFolder"] {
        match all.first().and_then(|(_, own)| get(own, path)) {
            Some(value) => put(&mut out.policy, path, value.clone()),
            None => take_out(&mut out.policy, path),
        }
    }
    out
}

// ---- as a person reads it

fn interval(seconds: i64) -> String {
    match seconds {
        86_400 => "daily".into(),
        s if s % 86_400 == 0 => format!("every {}d", s / 86_400),
        s if s % 3600 == 0 => format!("every {}h", s / 3600),
        s if s % 60 == 0 => format!("every {}m", s / 60),
        s => format!("every {s}s"),
    }
}

fn schedule(policy: &Value) -> String {
    if !says(get(policy, "scheduling")) {
        return "inherited".into();
    }
    if says(get(policy, "scheduling.manual")) {
        return "manual only".into();
    }
    let mut parts = vec![];
    let every = whole(policy, "scheduling.intervalSeconds");
    if every != 0 {
        parts.push(interval(every));
    }
    parts.extend(list(policy, "scheduling.timeOfDay").iter().map(time_of_day).map(|(hour, min)| format!("{hour:02}:{min:02}")));
    parts.extend(texts(policy, "scheduling.cron").iter().map(|line| cron::without_comment(line)).filter(|line| !line.is_empty()).map(|line| format!("cron {line}")));
    if parts.is_empty() { "no schedule".into() } else { parts.join(" + ") }
}

fn retention(policy: &Value) -> String {
    if !says(get(policy, "retention")) {
        return "inherited".into();
    }
    let counts = [("keepLatest", "latest"), ("keepHourly", "hourly"), ("keepDaily", "daily"), ("keepWeekly", "weekly"), ("keepMonthly", "monthly"), ("keepAnnual", "yearly")];
    let parts: Vec<String> =
        counts.iter().map(|(field, name)| (whole(policy, &format!("retention.{field}")), name)).filter(|(n, _)| *n != 0).map(|(n, name)| format!("{n} {name}")).collect();
    if parts.is_empty() { "no retention".into() } else { parts.join(", ") }
}

/// A policy in a few words and lists.
pub fn summary(policy: &Value) -> Value {
    json!({
        "schedule": schedule(policy),
        "retention": retention(policy),
        "ignore": texts(policy, "files.ignore"),
        "ignore_dot_files": texts(policy, "files.ignoreDotFiles"),
        "ignore_cache_dirs": says(get(policy, "files.ignoreCacheDirs")),
        "max_file_size": get(policy, "files.maxFileSize"),
        "compression": get(policy, "compression.compressorName").filter(|c| says(Some(c))).unwrap_or(&json!("none")),
        "ignore_identical": says(get(policy, "retention.ignoreIdenticalSnapshots")),
    })
}

/// The counts for deciding which snapshots stay. `None`: none are set, and kopia keeps everything.
pub fn counts(policy: &Value) -> Option<retention::Policy> {
    Some(all_counts(policy)).filter(|c| !c.keeps_all())
}

pub fn all_counts(policy: &Value) -> retention::Policy {
    let n = |field: &str| whole(policy, &format!("retention.{field}"));
    retention::Policy { latest: n("keepLatest"), hourly: n("keepHourly"), daily: n("keepDaily"), weekly: n("keepWeekly"), monthly: n("keepMonthly"), annual: n("keepAnnual") }
}

/// The policy that each count of the retention in force comes from.
pub fn counts_from(applied: &Applied) -> Value {
    let from = |field: &str| applied.origin(field).to_owned();
    json!({
        "latest": from("retention.keepLatest"), "hourly": from("retention.keepHourly"), "daily": from("retention.keepDaily"), "weekly": from("retention.keepWeekly"),
        "monthly": from("retention.keepMonthly"), "annual": from("retention.keepAnnual"),
    })
}

// ---- editing

pub fn field(path: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.path == path)
}

/// Whether a value leaves a field unset.
pub fn is_unset(field: &Field, value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(v) => field.kind == "plain" && !says(Some(v)),
    }
}

/// The policy with some fields changed; null or an empty list takes one out.
pub fn edited(policy: Option<&Value>, fields: &Map<String, Value>) -> Result<Value, String> {
    let mut out = policy.cloned().unwrap_or_else(|| json!({}));
    for (path, value) in fields {
        let field = field(path).ok_or_else(|| format!("unknown policy field: {path}"))?;
        let nothing = value.is_null() || value.as_array().is_some_and(Vec::is_empty) || *value == Value::Bool(false) && field.kind == "plain";
        if nothing { take_out(&mut out, path) } else { put(&mut out, path, value.clone()) }
    }
    Ok(out)
}

/// The rules a change leaves: the removed ones taken out in place and the new ones at the end, or all of
/// them in the order given, which has to name the same rules.
pub fn changed_rules(current: &[String], add: &[String], remove: &[String], order: Option<&[String]>) -> Result<Vec<String>, String> {
    let mut rules: Vec<String> = current.iter().filter(|r| !remove.contains(r)).cloned().collect();
    for rule in add {
        if !rules.contains(rule) {
            rules.push(rule.clone());
        }
    }
    let Some(order) = order else { return Ok(rules) };
    let mut ordered: Vec<String> = vec![];
    for rule in order {
        if !ordered.contains(rule) {
            ordered.push(rule.clone());
        }
    }
    let sorted = |list: &[String]| {
        let mut list = list.to_vec();
        list.sort_unstable();
        list
    };
    if sorted(&ordered) == sorted(&rules) { Ok(ordered) } else { Err("the rule order doesn't match the rules being saved".into()) }
}

/// What kopia would refuse in a policy.
pub fn faults(target: &str, policy: &Value) -> Vec<String> {
    let mut out = vec![];
    let schedule = &policy["scheduling"];
    if says(schedule.get("manual")) && schedule.as_object().is_some_and(|s| s.iter().any(|(name, v)| name != "manual" && says(Some(v)))) {
        out.push("Manual only can't be combined with other schedule settings.".into());
    }
    for line in texts(policy, "scheduling.cron") {
        let text = cron::without_comment(&line);
        if let Some(e) = Some(text).filter(|t| !t.is_empty()).and_then(|t| Cron::new(t).err()) {
            out.push(format!("Cron line \"{line}\" is not valid: {e}."));
        }
    }
    for t in list(policy, "scheduling.timeOfDay") {
        let (hour, min) = (t["hour"].as_i64(), t["min"].as_i64());
        if !hour.is_some_and(|h| (0..24).contains(&h)) || !min.is_some_and(|m| (0..60).contains(&m)) {
            let shown = |n: Option<i64>| n.map_or("None".to_owned(), |n| n.to_string());
            out.push(format!("Time of day {}:{} is not valid.", shown(hour), shown(min)));
        }
    }
    let (_, _, path) = parts(target);
    if !path.is_empty() && get(policy, "upload.maxParallelSnapshots").is_some() {
        out.push("Snapshots at the same time can only be set on Global, a user or a computer policy.".into());
    }
    let is_root = matches!(path, "/" | "\\") || path.get(1..2) == Some(":") && matches!(&path[2..], "" | "\\" | "/");
    if path.ends_with(['/', '\\']) && !is_root {
        out.push("A policy path cannot end with a slash.".into());
    }
    out
}
