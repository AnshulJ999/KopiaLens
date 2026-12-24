//! Leaving a file or folder out of the backups: which policies could take a rule for it, what the rule would
//! be in each, and which backups would then leave it out. Every choice is tried out on the rules as they
//! would be after it, the way kopia goes through them.

use std::collections::HashSet;

use kopialens_index::ignore::{escaped, similar};
use kopialens_index::source::{Source, separator_of};
use serde_json::{Value, json};

use crate::layers::{Origin, View, below, is_in, who};
use crate::policy::GLOBAL;
use crate::refusal::Refusal;

const SHAPES: [&str; 5] = ["exact", "name", "extension", "similar", "parent"];
const PLACES: [&str; 3] = ["any", "here", "under"];
const HIGHEST: usize = 64;

/// What a rule should fit.
#[derive(Clone, Debug)]
pub struct Shape {
    /// The path itself, its name, its extension, names like it, or its parent folder.
    pub kind: String,
    /// Folders up from the path.
    pub level: usize,
    /// Where a rule for a name holds: anywhere, in the path's own folder, or under the one `level` up.
    pub place: String,
    /// The pattern for similar names, when it isn't the suggested one.
    pub name: Option<String>,
}

impl Shape {
    pub fn new(kind: &str, level: i64, place: &str, name: Option<String>) -> Result<Shape, Refusal> {
        let one_of = |all: &[&str]| format!("({})", all.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(", "));
        if !SHAPES.contains(&kind) {
            return Err(Refusal::bad(format!("unknown shape '{kind}' (expected one of {})", one_of(&SHAPES))));
        }
        if !PLACES.contains(&place) {
            return Err(Refusal::bad(format!("unknown scope '{place}' (expected one of {})", one_of(&PLACES))));
        }
        Ok(Shape { kind: kind.into(), level: usize::try_from(level).unwrap_or(0).min(HIGHEST), place: place.into(), name })
    }

    fn plain(kind: &str) -> Shape {
        Shape { kind: kind.into(), level: 0, place: "any".into(), name: None }
    }

    /// The rule as it stands in a policy, for a path given below the folder that policy belongs to. `None`:
    /// there is no such rule there.
    fn rule(&self, path: &str, is_folder: bool) -> Result<Option<String>, Refusal> {
        let names: Vec<&str> = path.split('/').filter(|n| !n.is_empty()).collect();
        let parts: Vec<String> = names.iter().map(|n| escaped(n, true, true)).collect();
        let above = |levels: usize| parts[..parts.len() - levels].iter().map(|p| format!("/{p}")).collect::<String>();
        let level = match self.kind.as_str() {
            "parent" if names.len() < 2 => return Ok(None),
            "parent" => Some(1),
            "exact" => Some(self.level),
            _ => None,
        };
        if let Some(level) = level {
            return Ok(match level {
                0 if names.is_empty() => is_folder.then(|| "/**".to_owned()),
                0 => Some(above(0) + if is_folder { "/**" } else { "" }),
                _ if level > names.len() => None,
                _ => Some(above(level) + "/**"),
            });
        }
        let Some(name) = names.last() else { return Ok(None) };
        let mut rule = match self.kind.as_str() {
            "name" => escaped(name, true, true),
            "extension" => match name.trim_start_matches('.').contains('.').then(|| name.rsplit_once('.')).flatten() {
                Some((_, extension)) if !is_folder => format!("*.{}", escaped(extension, true, true)),
                _ => return Ok(None),
            },
            _ => {
                let own = self.name.as_deref().unwrap_or("").trim().trim_matches('/');
                let rule = if own.is_empty() { similar(name, is_folder) } else { own.to_owned() };
                if rule.contains('/') {
                    return Err(Refusal::bad("a name pattern cannot contain /"));
                }
                rule
            }
        };
        if is_folder {
            // Only folders, at any depth: with `/**` at its end the rule would hold at the top alone
            rule.push('/');
        }
        Ok(match self.place.as_str() {
            "any" => Some(rule),
            "here" => Some(format!("{}/{rule}", above(1))),
            _ => {
                let level = self.level.max(1);
                (level <= names.len()).then(|| format!("{}/**/{rule}", above(level)))
            }
        })
    }
}

/// How a policy comes into question.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    /// Backups that hold the path take their rules from it.
    Owner,
    /// A source without any rules so far.
    Start,
    /// A policy with rules on a folder on the way to the path.
    Folder,
    Global,
    /// A source that would get its own list, beginning with a copy of the one it inherits.
    Child,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Start => "start",
            Role::Folder => "folder",
            Role::Global => "global",
            Role::Child => "child",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Role::Owner | Role::Start | Role::Folder => 0,
            Role::Global => 1,
            Role::Child => 2,
        }
    }
}

/// A source that holds the path.
struct Holder<'a> {
    source: &'a Source,
    /// The path below the source.
    path: String,
    origin: Origin,
    owner: Option<String>,
    rules: &'a [String],
    is_out: bool,
}

impl Holder<'_> {
    fn owner_shown(&self) -> Option<&str> {
        if self.origin == Origin::Global { Some("global") } else { self.owner.as_deref() }
    }
}

struct Target {
    key: String,
    role: Role,
    inherits_from: Option<String>,
    copied: Vec<String>,
    own_rules: usize,
    is_new: bool,
    rules: Vec<String>,
    /// The sources' folders each rule is written for, when the policy covers several.
    roots: Vec<Vec<String>>,
    /// Per holder: whether it leaves the path out afterwards.
    covered: Vec<bool>,
    protects: usize,
    is_smart: bool,
    impact: Value,
}

impl Target {
    fn shown(&self) -> &str {
        if self.key == GLOBAL { "global" } else { &self.key }
    }

    /// The deepest policy on a path first, then those of a user or a computer, then the global one.
    fn depth(&self) -> (u8, usize) {
        match self.key.split_once(':') {
            _ if self.key == GLOBAL => (0, 0),
            None => (1, 0),
            Some((_, path)) => (2, path.split(separator_of(path)).filter(|p| !p.is_empty()).count()),
        }
    }
}

fn text_of(path: &str, folder: &str) -> Refusal {
    Refusal::bad(format!("path '{path}' is not under '{folder}'"))
}

struct Tried<'a> {
    holders: Vec<Holder<'a>>,
    targets: Vec<Target>,
}

impl Tried<'_> {
    /// Sources that leave the path out once the suggested policies have the rule.
    fn covered(&self) -> usize {
        (0..self.holders.len()).filter(|i| self.holders[*i].is_out || self.targets.iter().any(|t| t.is_smart && t.covered[*i])).count()
    }
}

fn try_out<'a>(view: View<'a>, path: &str, covering: &[&'a Source], source: Option<&str>, is_folder: bool, shape: &Shape) -> Result<Tried<'a>, Refusal> {
    let holders = covering
        .iter()
        .map(|s| {
            let root = view.root(&s.key);
            let below = below(path, &s.root, s.separator, !s.case_sensitive).ok_or_else(|| text_of(path, &s.root))?;
            Ok(Holder { source: s, is_out: view.leaves_out(&s.key, &below, is_folder), path: below, origin: root.origin, owner: root.owner, rules: root.rules })
        })
        .collect::<Result<Vec<Holder>, Refusal>>()?;
    let anchor = holders.iter().find(|h| Some(h.source.key.as_str()) == source).unwrap_or(&holders[0]);

    let mut found: Vec<(String, Role, Option<&Holder>)> = vec![];
    let add = |found: &mut Vec<(String, Role, Option<&Holder<'a>>)>, key: &str, role: Role| {
        if !found.iter().any(|(k, _, _)| k == key) {
            found.push((key.to_owned(), role, None));
        }
    };
    for h in &holders {
        match &h.owner {
            Some(owner) => add(&mut found, owner, Role::Owner),
            None => add(&mut found, &h.source.key, Role::Start),
        }
    }
    for h in &holders {
        if !found.iter().any(|(k, _, _)| *k == h.source.key) {
            found.push((h.source.key.clone(), Role::Child, Some(h)));
        }
    }
    for key in view.book.defined.keys() {
        let policy = view.book.source(key);
        let (separator, fold) = (policy.separator, !policy.case_sensitive);
        let is_on_the_way = key.contains(':')
            && !view.own(key).is_empty()
            && holders.iter().any(|h| who(&h.source.key) == who(key))
            && is_in(path, &policy.root, separator, fold)
            && holders.iter().any(|h| is_in(&policy.root, &h.source.root, separator, fold) && !is_in(&h.source.root, &policy.root, separator, fold));
        if is_on_the_way {
            add(&mut found, key, Role::Folder);
        }
    }
    add(&mut found, GLOBAL, Role::Global);

    let mut targets = vec![];
    for (key, role, inherits) in found {
        let is_path = key.contains(':') && key != GLOBAL;
        let (mut rules, mut roots): (Vec<String>, Vec<Vec<String>>) = (vec![], vec![]);
        if is_path {
            let policy = view.book.source(&key);
            let below = below(path, &policy.root, policy.separator, !policy.case_sensitive).ok_or_else(|| text_of(path, &policy.root))?;
            rules.extend(shape.rule(&below, is_folder)?);
        } else {
            // Rules of these begin at each source's own folder, so one with a path in it differs between them
            let mut users: Vec<&Holder> = holders.iter().filter(|h| h.owner.as_deref() == Some(&key)).collect();
            if users.is_empty() {
                users.push(anchor);
            }
            for user in users {
                let Some(rule) = shape.rule(&user.path, is_folder)? else { continue };
                let at = rules.iter().position(|r| *r == rule).unwrap_or_else(|| {
                    rules.push(rule);
                    roots.push(vec![]);
                    rules.len() - 1
                });
                roots[at].push(user.source.root.clone());
            }
        }
        let own = view.own(&key);
        let copied: &[String] = inherits.map_or(&[], |h| h.rules);
        let list: Vec<String> = if role == Role::Child { copied } else { own }.iter().chain(&rules).cloned().collect();
        let covered: Vec<bool> = holders.iter().map(|h| !rules.is_empty() && (h.is_out || view.with(&key, &list).leaves_out(&h.source.key, &h.path, is_folder))).collect();
        let protects = holders.iter().zip(&covered).filter(|(h, covered)| **covered && !h.is_out).count();
        targets.push(Target {
            role,
            inherits_from: inherits.and_then(|h| h.owner_shown()).map(str::to_owned),
            copied: copied.to_vec(),
            own_rules: own.len(),
            is_new: matches!(role, Role::Start | Role::Child) || is_path && !view.book.defined.contains_key(&key),
            is_smart: matches!(role, Role::Owner | Role::Start) && protects > 0,
            key,
            rules,
            roots,
            covered,
            protects,
            impact: Value::Null,
        });
    }
    // One change is enough when one policy covers every source that still holds the path
    let open: Vec<usize> = (0..holders.len()).filter(|i| !holders[*i].is_out).collect();
    let mut best: Option<usize> = None;
    for (i, t) in targets.iter().enumerate() {
        let does_it_all = !open.is_empty() && !t.rules.is_empty() && t.role.rank() == 0 && open.iter().all(|o| t.covered[*o]);
        if does_it_all && best.is_none_or(|b| t.depth() > targets[b].depth()) {
            best = Some(i);
        }
    }
    if let Some(best) = best {
        targets.iter_mut().enumerate().for_each(|(i, t)| t.is_smart = i == best);
    }
    Ok(Tried { holders, targets })
}

/// Files and bytes a rule keeps out of a source. `None`: kopia wouldn't take the rule.
pub type Price<'a> = &'a mut dyn FnMut(&str, &str) -> Result<Option<(u64, u64)>, Refusal>;

pub struct Wanted<'a> {
    pub path: &'a str,
    /// The source somebody looks at the path in.
    pub source: Option<&'a str>,
    pub is_folder: bool,
    pub shape: Shape,
    /// Also find the shape whose suggested policies cover the most sources.
    pub suggest: bool,
}

/// The last part of a path.
fn name_of(path: &str) -> &str {
    let separator = separator_of(path);
    let name = path.trim_end_matches(separator).rsplit(separator).next().unwrap_or(path);
    if name.is_empty() { path } else { name }
}

/// The path and each folder above it up to the source's own.
fn levels(source: &Source, path: &str, is_folder: bool) -> Vec<Value> {
    let below = below(path, &source.root, source.separator, !source.case_sensitive).unwrap_or_default();
    let names: Vec<&str> = below.split('/').filter(|n| !n.is_empty()).collect();
    let root = source.root.split(source.separator).rfind(|n| !n.is_empty()).unwrap_or(&source.root);
    (0..=names.len())
        .map(|k| {
            let is_root = k == names.len();
            json!({"level": k, "name": if is_root { root } else { names[names.len() - 1 - k] }, "folder": k > 0 || is_folder, "root": is_root})
        })
        .collect()
}

/// Every policy that could take the rule, the suggested ones first.
pub fn targets(view: View, repo: &str, wanted: &Wanted, price: Option<Price>) -> Result<Value, Refusal> {
    let Wanted { path, source, is_folder, shape, .. } = wanted;
    if path.trim().is_empty() {
        return Err(Refusal::bad("path is required"));
    }
    let covering: Vec<&Source> =
        view.book.sources.iter().filter(|s| source.is_none_or(|own| who(own) == who(&s.key)) && is_in(path, &s.root, s.separator, !s.case_sensitive)).collect();
    let Some(first) = covering.first() else {
        return Ok(json!({
            "repo": repo, "path": path, "shape": shape.kind, "sources": [], "targets": [], "note": "no configured source contains this path",
            "smart_shape": null, "levels": [], "similar_default": null, "sep": null,
        }));
    };
    let looked_at = covering.iter().find(|s| Some(s.key.as_str()) == *source).unwrap_or(first);
    let mut tried = try_out(view, path, &covering, *source, *is_folder, shape)?;

    let mut smart_shape = Value::Null;
    if wanted.suggest {
        let mut best = (tried.covered(), shape.kind.as_str());
        for other in ["exact", "name"] {
            if other == shape.kind {
                continue;
            }
            let covered = try_out(view, path, &covering, *source, *is_folder, &Shape::plain(other))?.covered();
            if covered > best.0 || covered == best.0 && other == "exact" && best.1 != "exact" {
                best = (covered, other);
            }
        }
        smart_shape = json!(best.1);
    }
    if let Some(price) = price {
        for t in tried.targets.iter_mut() {
            let Some(rule) = t.rules.first() else { continue };
            let (mut by_source, mut files, mut bytes) = (vec![], 0, 0);
            for (h, _) in tried.holders.iter().zip(&t.covered).filter(|(h, covered)| **covered && !h.is_out) {
                let Some((f, b)) = price(&h.source.key, rule)? else { continue };
                by_source.push(json!({"source": h.source.key, "files": f, "bytes": b}));
                files += f;
                bytes += b;
            }
            t.impact = json!({"files": files, "bytes": bytes, "by_source": by_source});
        }
    }
    tried.targets.sort_by(|a, b| (!a.is_smart, a.role.rank(), b.protects, a.shown()).cmp(&(!b.is_smart, b.role.rank(), a.protects, b.shown())));

    let holders = &tried.holders;
    let targets: Vec<Value> = tried
        .targets
        .iter()
        .map(|t| {
            let covers: Vec<Value> = holders
                .iter()
                .zip(&t.covered)
                .map(|(h, covered)| json!({"source": h.source.key, "root": h.source.root, "rel_path": h.path, "matches": covered, "already_excluded": h.is_out}))
                .collect();
            let roots: Vec<Value> = if t.rules.len() > 1 { t.rules.iter().zip(&t.roots).map(|(rule, roots)| json!({"pattern": rule, "roots": roots})).collect() } else { vec![] };
            json!({
                "target": t.shown(),
                "role": t.role.name(),
                "is_global": t.key == GLOBAL,
                "existing_rule_count": t.own_rules,
                "will_create_policy": t.is_new,
                "inherits_from": t.inherits_from,
                "inherited_rules": t.copied,
                "uses_count": holders.iter().filter(|h| h.owner.as_deref() == Some(&t.key)).count(),
                "pattern": t.rules.first(),
                "patterns": t.rules,
                "pattern_roots": roots,
                "pattern_anchored": t.rules.iter().any(|r| r.starts_with('/')),
                "covers": covers,
                "protects": t.protects,
                "smart": t.is_smart,
                "impact": t.impact,
            })
        })
        .collect();
    let sources: Vec<Value> =
        holders.iter().map(|h| json!({"source": h.source.key, "root": h.source.root, "origin": h.origin.name(), "owner": h.owner, "already_excluded": h.is_out})).collect();
    Ok(json!({
        "repo": repo,
        "path": path,
        "shape": shape.kind,
        "sources": sources,
        "targets": targets,
        "smart_shape": smart_shape,
        "levels": levels(looked_at, path, *is_folder),
        "similar_default": similar(name_of(path), *is_folder),
        "sep": looked_at.separator,
    }))
}

/// Ready-made rules for the panels, each as it would be written into the policy suggested for it.
pub fn variants(view: View, repo: &str, path: &str, source: Option<&str>, is_folder: bool) -> Result<Value, Refusal> {
    let folder = [
        ("This folder", "exact", 0, "any"),
        ("Same folder name anywhere", "name", 0, "any"),
        ("Similar folder names anywhere", "similar", 0, "any"),
        ("Its parent folder", "exact", 1, "any"),
    ];
    let file = [
        ("This file", "exact", 0, "any"),
        ("Same name anywhere", "name", 0, "any"),
        ("Same extension anywhere", "extension", 0, "any"),
        ("Same extension in this folder", "extension", 0, "here"),
        ("Similar names anywhere", "similar", 0, "any"),
        ("Its folder", "exact", 1, "any"),
    ];
    let mut lines: Vec<Value> = vec![];
    let mut seen = HashSet::new();
    for (label, kind, level, place) in if is_folder { folder.as_slice() } else { file.as_slice() } {
        let shape = Shape { kind: (*kind).into(), level: *level, place: (*place).into(), name: None };
        let out = targets(view, repo, &Wanted { path, source, is_folder, shape, suggest: false }, None)?;
        let all = out["targets"].as_array().map_or(&[][..], Vec::as_slice);
        let usable: Vec<&Value> = all.iter().filter(|t| t["patterns"].as_array().is_some_and(|p| !p.is_empty())).collect();
        let suggested: Vec<&&Value> = usable.iter().filter(|t| t["smart"] == json!(true)).collect();
        let Some(pick) = suggested.first().copied().or(usable.first()) else { continue };
        // The same rule as an earlier line says nothing new
        if !seen.insert(pick["patterns"].to_string()) {
            continue;
        }
        lines.push(json!({
            "label": label,
            "spec": {"shape": kind, "level": level, "where": place, "leaf": null},
            "target": pick["target"],
            "patterns": pick["patterns"],
            "more_targets": suggested.len().max(1) - 1,
            "already_excluded": out["sources"].as_array().is_some_and(|s| s.iter().all(|s| s["already_excluded"] == json!(true))),
        }));
    }
    Ok(json!({"repo": repo, "path": path, "variants": lines}))
}
