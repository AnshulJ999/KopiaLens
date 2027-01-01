//! Which exclusion rules reach which files.
//!
//! A source takes its list from one policy: its own, else the nearest one above it that has rules, else the
//! user's, the computer's, or the global one. Lists replace each other and are never put together. On the way
//! down kopia adds, for everything below a folder, the rules of a policy on that folder and those in its
//! ignore files, whose names (`.kopiaignore`) the nearest policy sets as well. A deeper list can take back in
//! what one above it left out.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kopialens_index::ignore::Rule;
use kopialens_index::source::{PathRules, Source, separator_of};
use kopialens_index::text::lower;
use serde_json::{Value, json};

use crate::policy::{Defined, GLOBAL, texts};

const USUAL_NAME: &str = ".kopiaignore";
/// Stands for anything inside a folder.
const PROBE: &str = "__kl_probe__";

/// A file with rules, as the newest snapshot of a source holds it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IgnoreFile {
    pub source: String,
    pub path: String,
    pub name: String,
    pub rules: Vec<String>,
    /// Why its rules couldn't be read.
    pub error: Option<String>,
    /// It lies on this computer's disk and is itself left out of the backups. kopia reads it all the same.
    pub is_on_disk: bool,
}

impl IgnoreFile {
    pub fn folder(&self) -> &str {
        self.path.rsplit_once(separator_of(&self.path)).map_or(&self.path, |(folder, _)| folder)
    }
}

/// The rules in the text of an ignore file.
pub fn rules_in(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(str::to_owned).collect()
}

#[derive(Default)]
struct Lists {
    rules: Vec<String>,
    /// Names of ignore files.
    names: Vec<String>,
}

/// Everything that decides which files a repository's backups leave out.
pub struct Book {
    pub defined: Arc<Defined>,
    /// The sources kopia lists, in alphabetical order.
    pub sources: Vec<Source>,
    pub files: Arc<Vec<IgnoreFile>>,
    path_rules: HashMap<String, PathRules>,
    lists: HashMap<String, Lists>,
}

/// Another list in the place of one target's own, to see what a change would do.
type Instead<'a> = Option<(&'a str, &'a [String])>;

/// A book with one list exchanged, or as it is.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub book: &'a Book,
    instead: Instead<'a>,
    known: &'a Known,
}

/// Rules that have been read already, by their text. `None`: kopia wouldn't take it.
pub type Known = RefCell<HashMap<String, Option<Arc<Rule>>>>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Origin {
    Own,
    Inherited,
    Global,
    None,
}

impl Origin {
    pub fn name(self) -> &'static str {
        match self {
            Origin::Own => "own",
            Origin::Inherited => "inherited",
            Origin::Global => "global",
            Origin::None => "none",
        }
    }
}

/// Where a source's list comes from.
pub struct Root<'a> {
    pub origin: Origin,
    pub owner: Option<String>,
    pub rules: &'a [String],
}

#[derive(Clone, Copy, PartialEq)]
enum From {
    Root,
    Policy,
    File,
}

impl From {
    fn name(self) -> &'static str {
        match self {
            From::Root => "root",
            From::Policy => "policy",
            From::File => "ignore_file",
        }
    }
}

struct Layer<'a> {
    from: From,
    owner: Option<String>,
    /// The folder it begins at, in full and below the source.
    anchor: String,
    below: String,
    file: Option<&'a IgnoreFile>,
    rules: &'a [String],
}

/// Where a list of rules applies: to a whole source, or from a folder in it on.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    pub source: String,
    pub anchor: Option<String>,
    pub layer: &'static str,
}

// ---- paths

pub fn who(key: &str) -> &str {
    key.split(':').next().unwrap_or(key)
}

/// A path with `/` between names, none at its end, and in lower case where case doesn't count.
fn plain(path: &str, separator: char, fold: bool) -> String {
    let path = path.replace(separator, "/");
    let path = path.trim_end_matches('/');
    if fold { lower(path) } else { path.to_owned() }
}

/// Whether a path is a folder or lies in it.
pub fn is_in(path: &str, folder: &str, separator: char, fold: bool) -> bool {
    let (path, folder) = (plain(path, separator, fold), plain(folder, separator, fold));
    folder.is_empty() || path.strip_prefix(&folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The same, but not for the folder itself.
fn is_below(path: &str, folder: &str, separator: char, fold: bool) -> bool {
    is_in(path, folder, separator, fold) && plain(path, separator, fold) != plain(folder, separator, fold)
}

/// The rest of a path below a folder with `/` between names, as it is written. `None` when it isn't in it.
pub fn below(path: &str, folder: &str, separator: char, fold: bool) -> Option<String> {
    if !is_in(path, folder, separator, fold) {
        return None;
    }
    let skip = plain(folder, separator, fold).chars().count() + 1;
    Some(path.replace(separator, "/").trim_end_matches('/').chars().skip(skip).collect())
}

impl Book {
    pub fn new(defined: Arc<Defined>, keys: &[&str], files: Arc<Vec<IgnoreFile>>, path_rules: HashMap<String, PathRules>) -> Book {
        let lists = defined.iter().map(|(k, p)| (k.clone(), Lists { rules: texts(p, "files.ignore"), names: texts(p, "files.ignoreDotFiles") })).collect();
        let sources = keys.iter().map(|k| Source::new(k, &path_rules)).collect();
        Book { defined, sources, files, path_rules, lists }
    }

    pub fn source(&self, key: &str) -> Source {
        Source::new(key, &self.path_rules)
    }

    /// The same with other policies.
    pub fn with(&self, defined: Defined) -> Book {
        let keys: Vec<&str> = self.sources.iter().map(|s| s.key.as_str()).collect();
        Book::new(Arc::new(defined), &keys, self.files.clone(), self.path_rules.clone())
    }

    pub fn view<'a>(&'a self, known: &'a Known) -> View<'a> {
        View { book: self, instead: None, known }
    }

    /// Every name of ignore files that some policy sets, and the usual one.
    pub fn names_of_files(defined: &Defined) -> Vec<String> {
        let names: BTreeSet<String> = defined.values().flat_map(|p| texts(p, "files.ignoreDotFiles")).filter(|n| !n.is_empty()).chain([USUAL_NAME.to_owned()]).collect();
        names.into_iter().collect()
    }

    /// Sources of one user and computer that contain a folder.
    fn walking_through<'a>(&'a self, folder: &'a str, whose: &'a str, or_at: bool) -> impl Iterator<Item = &'a Source> {
        self.sources.iter().filter(move |s| {
            let fold = !s.case_sensitive;
            who(&s.key) == whose && if or_at { is_in(folder, &s.root, s.separator, fold) } else { is_below(folder, &s.root, s.separator, fold) }
        })
    }

    /// Everything a rule in this folder's own list or ignore file reaches.
    pub fn reach_of_folder(&self, folder: &str, whose: &str) -> Vec<Reach> {
        self.walking_through(folder, whose, true).map(|s| Reach { source: s.key.clone(), anchor: Some(folder.to_owned()), layer: From::File.name() }).collect()
    }
}

/// The targets a source could inherit from, the nearest first and without the global one.
fn chain(source: &str) -> Vec<String> {
    let Some((whose, path)) = source.split_once(':') else { return vec![] };
    let separator = separator_of(path);
    let trimmed = path.trim_end_matches(separator);
    let mut out = vec![];
    if trimmed.contains(separator) {
        let mut at = trimmed;
        while let Some((parent, _)) = at.rsplit_once(separator)
            && !parent.is_empty()
            && parent != separator.to_string()
        {
            // A drive is `C:\` in a policy's name, never `C:`
            if !(parent.chars().count() == 2 && parent.ends_with(':')) {
                out.push(format!("{whose}:{parent}"));
            }
            at = parent;
        }
        if separator == '/' {
            out.push(format!("{whose}:/"));
        } else if trimmed.chars().nth(1) == Some(':') {
            out.push(format!("{whose}:{}{separator}", trimmed.chars().take(2).collect::<String>()));
        }
    }
    out.push(whose.to_owned());
    if let Some((_, host)) = whose.split_once('@').filter(|(_, h)| !h.is_empty()) {
        out.push(format!("@{host}"));
    }
    out
}

impl<'a> View<'a> {
    /// The same with other rules for one target.
    pub fn with(self, target: &'a str, rules: &'a [String]) -> View<'a> {
        View { instead: Some((target, rules)), ..self }
    }

    pub fn own(&self, target: &str) -> &'a [String] {
        match self.instead {
            Some((t, rules)) if t == target => rules,
            _ => self.book.lists.get(target).map_or(&[], |l| l.rules.as_slice()),
        }
    }

    fn names(&self, target: &str) -> &'a [String] {
        self.book.lists.get(target).map_or(&[], |l| l.names.as_slice())
    }

    fn targets(&self) -> impl Iterator<Item = &'a str> {
        let more = self.instead.map(|i| i.0).filter(|t| !self.book.lists.contains_key(*t));
        self.book.defined.keys().map(String::as_str).chain(more)
    }

    pub fn root(&self, source: &str) -> Root<'a> {
        let own = self.own(source);
        if !own.is_empty() {
            return Root { origin: Origin::Own, owner: Some(source.to_owned()), rules: own };
        }
        if let Some(owner) = chain(source).into_iter().find(|t| !self.own(t).is_empty()) {
            return Root { origin: Origin::Inherited, rules: self.own(&owner), owner: Some(owner) };
        }
        match self.own(GLOBAL) {
            [] => Root { origin: Origin::None, owner: None, rules: &[] },
            rules => Root { origin: Origin::Global, owner: Some(GLOBAL.to_owned()), rules },
        }
    }

    /// The names of ignore files kopia looks for in a folder of a source.
    fn names_at(&self, source: &Source, folder: &str) -> Vec<String> {
        let nearest = std::iter::once(source.key.clone()).chain(chain(&source.key)).chain([GLOBAL.to_owned()]).map(|t| self.names(&t)).find(|n| !n.is_empty());
        let mut names = nearest.map_or_else(|| vec![USUAL_NAME.to_owned()], <[String]>::to_vec);
        let (separator, fold) = (source.separator, !source.case_sensitive);
        let Some(path) = below(folder, &source.root, separator, fold).filter(|p| !p.is_empty()) else { return names };
        let own = who(&source.key);
        let targets: HashMap<String, &str> = self.targets().filter_map(|t| t.split_once(':').filter(|(w, _)| *w == own).map(|(_, p)| (plain(p, separator, fold), t))).collect();
        let mut at = source.root.trim_end_matches(['\\', '/']).to_owned();
        for name in path.split('/').filter(|n| !n.is_empty()) {
            at.push(separator);
            at.push_str(name);
            // Any policy there replaces the names, one that sets none leaves none
            if let Some(target) = targets.get(&plain(&at, separator, fold)) {
                names = self.names(target).to_vec();
            }
        }
        names
    }

    /// Whether kopia reads an ignore file on its way through a source.
    pub fn reads(&self, source: &str, file: &IgnoreFile) -> bool {
        let source = self.book.source(source);
        self.names_at(&source, file.folder()).iter().any(|n| if source.case_sensitive { *n == file.name } else { lower(n) == lower(&file.name) })
    }

    /// Every list that applies somewhere in a source, in the order kopia meets them.
    fn layers(&self, source: &Source) -> Vec<Layer<'a>> {
        let root = self.root(&source.key);
        let (separator, fold, whose) = (source.separator, !source.case_sensitive, who(&source.key));
        let mut out = vec![Layer { from: From::Root, owner: root.owner, anchor: source.root.clone(), below: String::new(), file: None, rules: root.rules }];
        for target in self.targets() {
            let Some((w, folder)) = target.split_once(':') else { continue };
            let rules = self.own(target);
            if w != whose || rules.is_empty() || !is_below(folder, &source.root, separator, fold) {
                continue;
            }
            let below = below(folder, &source.root, separator, fold).unwrap_or_default();
            out.push(Layer { from: From::Policy, owner: Some(target.to_owned()), anchor: folder.to_owned(), below, file: None, rules });
        }
        let mut seen = HashSet::new();
        for file in self.book.files.iter().filter(|f| who(&f.source) == whose && f.error.is_none() && !f.rules.is_empty()) {
            // One file found through two sources is one list
            if is_in(&file.path, &source.root, separator, fold) && !seen.contains(&plain(&file.path, separator, fold)) && self.reads(&source.key, file) {
                seen.insert(plain(&file.path, separator, fold));
                let below = below(file.folder(), &source.root, separator, fold).unwrap_or_default();
                out.push(Layer { from: From::File, owner: None, anchor: file.folder().to_owned(), below, file: Some(file), rules: &file.rules });
            }
        }
        out.sort_by_cached_key(|l| (l.below.split('/').filter(|n| !n.is_empty()).count(), l.from == From::File, plain(&l.below, '/', fold)));
        out
    }

    /// The same as plain lists: each with the way from the source to the folder it begins at, `/` between names.
    pub fn lists_in(&self, source: &Source) -> Vec<(String, &'a [String])> {
        self.layers(source).into_iter().map(|l| (l.below, l.rules)).collect()
    }

    /// The policies whose lists have a rule that counts in a source, each with the way from the source to where it begins.
    pub fn holding(&self, source: &Source, rule: &str) -> Vec<(String, String)> {
        let has = |l: &Layer| l.file.is_none() && l.rules.iter().any(|r| r == rule);
        self.layers(source).into_iter().filter(has).filter_map(|l| Some((l.owner?, l.below))).collect()
    }

    /// The rule that leaves a folder out, as it is written.
    pub fn rule_against(&self, source: &Source, folder: &str) -> Option<&'a str> {
        self.why(&self.layers(source), folder, true).map(|((_, rule), _)| rule)
    }

    pub fn rule(&self, text: &str) -> Option<Arc<Rule>> {
        if let Some(known) = self.known.borrow().get(text) {
            return known.clone();
        }
        let rule = Rule::new(text).ok().map(Arc::new);
        self.known.borrow_mut().insert(text.to_owned(), rule.clone());
        rule
    }

    /// The rule that leaves one thing out, going by the lists of the folders above it. What those folders'
    /// own rules say about themselves is another question.
    fn rule_for(&self, layers: &[Layer<'a>], item: &str, is_folder: bool) -> Option<(usize, &'a str)> {
        let parent = item.rsplit_once('/').map_or("", |(p, _)| p);
        let text: Vec<char> = std::iter::once('/').chain(item.chars()).collect();
        let mut out = None;
        for (i, layer) in layers.iter().enumerate() {
            let reaches = layer.below.is_empty() || parent.strip_prefix(&layer.below).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            if !reaches {
                continue;
            }
            // Each list sees paths as they are below its own folder
            let from = if layer.below.is_empty() { 0 } else { layer.below.chars().count() + 1 };
            for written in layer.rules {
                let Some(rule) = self.rule(written).filter(|r| r.negated == out.is_some()) else { continue };
                let is_out = rule.answers(&text[from..], is_folder);
                if is_out != out.is_some() {
                    out = is_out.then_some((i, written.as_str()));
                }
            }
        }
        out
    }

    /// The rule that keeps a path out of a source, and the folder above it that is left out, if it is that.
    /// A folder counts as left out as well when everything inside it is.
    fn why(&self, layers: &[Layer<'a>], path: &str, is_folder: bool) -> Option<((usize, &'a str), Option<String>)> {
        let names: Vec<&str> = path.split('/').filter(|n| !n.is_empty()).collect();
        for i in 1..names.len() {
            let above = names[..i].join("/");
            if let Some(rule) = self.rule_for(layers, &above, true) {
                return Some((rule, Some(above)));
            }
        }
        if names.is_empty() {
            return is_folder.then(|| self.rule_for(layers, PROBE, false)).flatten().map(|r| (r, None));
        }
        let item = names.join("/");
        let found =
            if is_folder { self.rule_for(layers, &item, true).or_else(|| self.rule_for(layers, &format!("{item}/{PROBE}"), false)) } else { self.rule_for(layers, &item, false) };
        found.map(|r| (r, None))
    }

    pub fn leaves_out(&self, source: &str, path: &str, is_folder: bool) -> bool {
        self.why(&self.layers(&self.book.source(source)), path, is_folder).is_some()
    }

    /// The same with the rule that does it, as it is sent.
    pub fn why_left_out(&self, source: &str, path: &str, is_folder: bool) -> Option<Value> {
        let layers = self.layers(&self.book.source(source));
        let ((layer, rule), via) = self.why(&layers, path, is_folder)?;
        let layer = &layers[layer];
        let mut out = json!({
            "rule": rule,
            "kind": layer.from.name(),
            "owner": layer.owner,
            "anchor": layer.anchor,
            "name": layer.file.map(|f| &f.name),
            "path": layer.file.map(|f| &f.path),
        });
        if let Some(via) = via {
            out["via"] = json!(via);
        }
        Some(out)
    }

    /// Everything a change to a target's rules reaches: the sources that take their list from it, and those
    /// whose backup comes through its folder.
    pub fn reach(&self, target: &str) -> Vec<Reach> {
        let is_global = target == GLOBAL;
        let mut out: Vec<Reach> = self
            .book
            .sources
            .iter()
            .filter(|s| {
                let root = self.root(&s.key);
                s.key == target || root.owner.as_deref() == Some(target) && (is_global || root.origin != Origin::Global)
            })
            .map(|s| Reach { source: s.key.clone(), anchor: None, layer: From::Root.name() })
            .collect();
        if let Some((whose, folder)) = target.split_once(':').filter(|_| !is_global) {
            let through: Vec<Reach> = self
                .book
                .walking_through(folder, whose, false)
                .filter(|s| !out.iter().any(|r| r.source == s.key))
                .map(|s| Reach { source: s.key.clone(), anchor: Some(folder.to_owned()), layer: From::Policy.name() })
                .collect();
            out.extend(through);
        }
        out
    }
}
