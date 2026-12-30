//! What has to change in a repository's policies so that something they leave out is backed up, in one folder only or
//! wherever a rule applies, and what that adds. The drive is compared once more with the changed policies, so the figures
//! follow kopia's own reading of the rules, and a change that does nothing shows as one.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use kopialens_disk::compare::{Limit, State};
use kopialens_index::ignore::escaped;
use rayon::prelude::*;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::drive_lists::{self, Comparison, Loaded};
use crate::help::apart;
use crate::layers::{Known, below};
use crate::policy::{self, Defined, GLOBAL, applied, changed_rules};
use crate::refusal::Refusal;
use crate::{Answer, Shared, sent};

/// Kopia reads 0 as "not set", which would go on inheriting the limit.
const NO_LIMIT: u64 = 1_000_000_000_000_000;
const MOST_NAMED: usize = 3;

/// What changes in one policy.
#[derive(Default)]
struct Edit {
    add: Vec<String>,
    remove: Vec<String>,
    fields: Map<String, Value>,
    /// The policy whose rules it gets as its own.
    copies: Option<String>,
}

impl Edit {
    fn add(&mut self, rule: String) {
        if !self.add.contains(&rule) {
            self.add.push(rule);
        }
    }

    fn remove(&mut self, rule: &str) {
        if !self.remove.iter().any(|r| r == rule) {
            self.remove.push(rule.to_owned());
        }
    }
}

type Edits = BTreeMap<String, Edit>;

fn place(way: &[&str]) -> String {
    way.iter().map(|name| format!("/{}", escaped(name, false, false))).collect()
}

/// The rule that takes back in, below one folder only, what another one leaves out there. `way`: the names from where the
/// other rule begins to that folder. `None`: it leaves out the folder itself, or one above it.
fn exception(rule: &str, way: &[&str]) -> Option<String> {
    let at = place(way);
    // A name counts at any depth, a rule with a slash inside begins at its folder
    if !rule.trim_end_matches('/').contains('/') {
        return Some(format!("!{at}/**/{rule}"));
    }
    let parts: Vec<&str> = rule.strip_prefix('/').unwrap_or(rule).split('/').collect();
    let from = parts.iter().enumerate().position(|(i, part)| i == way.len() || *part == "**")?;
    let rest = parts[from..].join("/");
    (!rest.is_empty()).then(|| format!("!{at}/{rest}"))
}

fn names(way: &str) -> Vec<&str> {
    way.split('/').filter(|n| !n.is_empty()).collect()
}

/// The way from one folder to another below it, both given from the same start.
fn way_from<'a>(outer: &str, inner: &'a str) -> Option<&'a str> {
    if outer.is_empty() {
        return Some(inner);
    }
    inner.strip_prefix(outer).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(|rest| rest.trim_start_matches('/'))
}

fn with(defined: &Defined, edits: &Edits) -> Result<Defined, String> {
    let mut out = defined.clone();
    for (target, edit) in edits {
        let own = defined.get(target);
        let mut draft = policy::edited(own, &edit.fields)?;
        let current = own.map(|p| policy::texts(p, "files.ignore")).unwrap_or_default();
        policy::put(&mut draft, "files.ignore", json!(changed_rules(&current, &edit.add, &edit.remove, None)?));
        out.insert(target.clone(), draft);
    }
    Ok(out)
}

/// The files of a folder in a list, or the one file a path names, and whether it is a folder.
fn files_of(l: &Loaded, way: &[&str]) -> Option<(Range<usize>, bool)> {
    let list = &l.list;
    if let Some(folder) = list.find(way.iter().copied(), l.fold()) {
        return Some((list.files_below(folder), true));
    }
    let (name, above) = way.split_last()?;
    let folder = list.find(above.iter().copied(), l.fold())?;
    let is_it = |f: &usize| {
        let n = list.names.get(list.name[*f]);
        n == *name || l.fold() && n.to_lowercase() == name.to_lowercase()
    };
    list.files_in(folder).find(is_it).map(|f| (f..f + 1, false))
}

/// Whether a file is left out for one of the reasons that are to go.
fn is_picked(c: &Comparison, file: usize, rules: &[String], limits: &[String]) -> bool {
    match (c.rule_of(file), c.limit_of(file)) {
        (Some(rule), _) => rules.iter().any(|r| r == rule),
        (_, Some(Limit::TooLarge)) => limits.iter().any(|l| l == "too_large"),
        (_, Some(Limit::Cache)) => limits.iter().any(|l| l == "cache"),
        _ => false,
    }
}

/// `only_here`: nothing outside of the folder may change.
pub async fn plan(app: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let (path, repo, only_here, drive) = (b.needed("path"), b.needed("repo"), b.yes("only_here"), b.text("drive"));
    let (rules, limits) = (b.texts_or_none("rules"), b.texts_or_none("limits"));
    b.checked()?;
    let work = move || {
        let (l, way) = drive_lists::within(&app, &path, drive.as_deref())?.ok_or_else(|| Refusal::missing("This folder isn't on a drive that has a list."))?;
        let (files, is_folder) = files_of(&l, &way).ok_or_else(|| Refusal::missing("This isn't in the list of the drive. Scan it again."))?;
        // Another repository may leave the same files out, or have them already: only this one counts
        let alone = || -> Result<_, Refusal> {
            let mut sides = drive_lists::sides(&app, &l)?;
            sides.all.retain(|b| b.repo.id == repo);
            Ok(sides)
        };
        let before = drive_lists::work_out(&l, &l.list, alone()?, false);
        let mut sides = alone()?;
        let inside = l.inside_backups(&path);
        let one = sides.all.first_mut().ok_or_else(|| Refusal::missing("This repository has no index yet."))?;

        // The closest backup that holds it decides
        let ours = one.index.sources.iter().filter(|s| one.computer.is_empty() || s.host == one.computer);
        let holding = ours.filter_map(|s| Some((s, below(&inside, &s.root, s.separator, !s.case_sensitive)?))).max_by_key(|(s, _)| s.root.len());
        let Some((source, here)) = holding else { return Ok::<_, Refusal>(json!({"source": null, "writes": []})) };
        let whose = source.key.strip_suffix(source.root.as_str()).unwrap_or_default();
        let defined = one.book.defined.clone();
        let known = Known::default();
        let view = one.book.view(&known);
        let as_source = one.book.source(&source.key);
        let left_out_by = if here.is_empty() { None } else { view.why_left_out(&source.key, &here, is_folder) };

        let mut edits = Edits::new();
        for rule in &rules {
            for (owner, from) in view.holding(&as_source, rule) {
                let edit = |edits: &mut Edits, change: &dyn Fn(&mut Edit)| change(edits.entry(owner.clone()).or_default());
                let is_inside = !here.is_empty() && !from.is_empty() && way_from(&here, &from).is_some();
                match way_from(&from, &here) {
                    _ if !only_here || is_inside => edit(&mut edits, &|e| e.remove(rule)),
                    // The whole backup, whose rules come from a policy others follow too: it gets the list without them
                    Some("") if from.is_empty() && owner != source.key => {
                        let kept = policy::texts(defined.get(&owner).unwrap_or(&Value::Null), "files.ignore").into_iter().filter(|r| !rules.contains(r));
                        let own = edits.entry(source.key.clone()).or_default();
                        kept.for_each(|r| own.add(r));
                        own.copies = Some(owner.clone());
                    }
                    Some("") => edit(&mut edits, &|e| e.remove(rule)),
                    Some(way) => {
                        let way = names(way);
                        let back = if is_folder { exception(rule, &way) } else { Some(format!("!{}", place(&way))) };
                        let Some(back) = back else {
                            edit(&mut edits, &|e| e.remove(rule));
                            continue;
                        };
                        // kopia never looks into a folder that is left out, so each one on the way has to be let in first
                        let folders = if is_folder { way.len() } else { way.len() - 1 };
                        for depth in 1..=folders {
                            let folder = way[..depth].join("/");
                            let below = if from.is_empty() { folder } else { format!("{from}/{folder}") };
                            if view.why_left_out(&source.key, &below, true).is_some() {
                                edit(&mut edits, &|e| e.add(format!("!{}/", place(&way[..depth]))));
                            }
                        }
                        edit(&mut edits, &|e| e.add(back.clone()));
                    }
                    // It stands in another folder
                    None => {}
                }
            }
        }
        for limit in &limits {
            let (field, value) = if limit == "cache" { ("files.ignoreCacheDirs", json!(false)) } else { ("files.maxFileSize", json!(NO_LIMIT)) };
            let folder = if is_folder { inside.as_str() } else { inside.rsplit_once(source.separator).map_or(inside.as_str(), |(above, _)| above) };
            let target = if only_here { format!("{whose}{folder}") } else { applied(&defined, &source.key, None).origin(field).to_owned() };
            edits.entry(target).or_default().fields.insert(field.into(), value);
        }

        let mut others: Vec<String> = edits.keys().flat_map(|t| view.reach(t)).map(|r| r.source).filter(|s| *s != source.key).collect();
        others.sort_unstable();
        others.dedup();
        let named = |t: &str| if t == GLOBAL { "global".to_owned() } else { t.to_owned() };
        let writes: Vec<Value> =
            edits.iter().map(|(t, e)| json!({"target": named(t), "add": e.add, "remove": e.remove, "fields": e.fields, "copies": e.copies.as_deref().map(named)})).collect();
        let key = source.key.clone();
        let changed = with(&defined, &edits).map_err(Refusal::bad)?;
        one.book = one.book.with(changed);
        let after = drive_lists::work_out(&l, &l.list, sides, false);

        let list = &l.list;
        let is_out = |c: &Comparison, f: usize| c.state(f) == State::LeftOut;
        let sum = |fits: &(dyn Fn(usize) -> bool + Sync)| {
            let add = |a: (u64, u64), b: (u64, u64)| (a.0 + b.0, a.1 + b.1);
            (0..list.files()).into_par_iter().filter(|f| fits(*f)).map(|f| (1, list.size.get(f))).reduce(|| (0, 0), add)
        };
        let comes = |f: usize| is_out(&before, f) && !is_out(&after, f);
        let goes = sum(&|f| !is_out(&before, f) && is_out(&after, f));
        if goes.0 > 0 {
            tracing::error!("bringing back {rules:?} in {path} would leave out {} other files", goes.0);
            return Err(Refusal::failed("KopiaLens found no change of the rules that adds these files and nothing else. Change the policy by hand."));
        }
        // Whatever else keeps some of it out, for the page to name
        let still = |f: &usize| is_out(&after, *f) && is_picked(&before, *f, &rules, &limits);
        let mut reasons: Vec<(&str, Option<&str>)> = files
            .clone()
            .filter(still)
            .map(|f| match (after.rule_of(f), after.limit_of(f)) {
                (Some(rule), _) => ("rule", Some(rule)),
                (_, Some(Limit::TooLarge)) => ("too_large", None),
                _ => ("cache", None),
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        reasons.truncate(MOST_NAMED);
        let stays_for: Vec<Value> = reasons.into_iter().map(|(kind, rule)| json!({"kind": kind, "rule": rule})).collect();
        Ok(json!({
            "stays_for": stays_for, "source": key, "left_out_by": left_out_by, "writes": writes,
            "added": sum(&|f| files.contains(&f) && comes(f)), "elsewhere": sum(&|f| !files.contains(&f) && comes(f)),
            "stays": sum(&|f| files.contains(&f) && still(&f)), "others": others.len(),
        }))
    };
    sent(apart(work).await??)
}

#[cfg(test)]
mod tests {
    use super::exception;

    #[test]
    fn an_exception_reaches_one_folder() {
        let of = |rule: &str, way: &[&str]| exception(rule, way).unwrap_or_default();
        assert_eq!(of("*.log", &["Work"]), "!/Work/**/*.log");
        assert_eq!(of("out/", &["Work", "a [1]"]), "!/Work/a \\[1\\]/**/out/");
        assert_eq!(of("/Work/cache/**", &["Work"]), "!/Work/cache/**");
        assert_eq!(of("*/*/*/*", &["Work"]), "!/Work/*/*/*");
        assert_eq!(of("**/tmp/x", &["Work"]), "!/Work/**/tmp/x");
        assert_eq!(exception("/Work", &["Work"]), None);
        assert_eq!(exception("/Work/", &["Work"]), None);
        assert_eq!(exception("/Work/a", &["Work", "a", "b"]), None);
    }
}
