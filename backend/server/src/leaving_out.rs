//! What exclusion rules leave out of a folder on this computer, before anything was backed up.
//!
//! The index knows only folders that have a backup. Here the disk is asked, with one search for all rules at once, and
//! every find is put under the lists of rules it belongs to. A list's folders often lie inside another's (a cache in a
//! temporary folder), so the answer is in parts: how much is left out by exactly these lists. The parts whose lists are
//! switched on add up to what is left out, whichever those are.

use std::collections::HashSet;
use std::path::{MAIN_SEPARATOR, Path};

use kopialens_index::ignore::{self, Rule, in_order};
use serde_json::{Map, Value, json};

use crate::disk::{self, Hit, Provider};
use crate::{App, drive_lists, everything};

/// Lists in one question. Which of them a find belongs to is kept in the bits of one number.
pub const LISTS: usize = 50;
pub const RULES: usize = 2000;
/// Finds read from one search, the biggest first.
const MOST: usize = 20_000;
/// The same from a drive's list, which needs no search.
const MOST_LISTED: usize = 2_000_000;
/// Letters of one search, so that the command line holds it.
const SEARCH: usize = 8000;
const EXAMPLES: usize = 40;

/// `X/**` leaves out all that is in X, so X is looked for, in one piece. A rule with a slash in its middle starts at the
/// backed-up folder; it still has to when that slash is gone.
fn in_one_piece(rule: &str) -> String {
    for end in ["/**", "/*"] {
        if let Some(head) = rule.strip_suffix(end).filter(|h| !h.trim_matches(['/', '*']).is_empty()) {
            return if head.contains('/') { format!("{head}/") } else { format!("/{head}/") };
        }
    }
    rule.to_owned()
}

/// The last part of a rule.
fn last_part(rule: &str) -> &str {
    rule.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

fn plain(c: char, out: &mut String) {
    if "()[]{}?*+-|^$\\.&~# \t\n\r\u{b}\u{c}".contains(c) {
        out.push('\\');
    }
    out.push(c);
}

/// The last part of a rule as a regular expression for a file or folder name. `None`: it says nothing about the name.
fn as_expression(rule: &str) -> Option<String> {
    let name: Vec<char> = last_part(rule).chars().collect();
    if name.iter().all(|c| *c == '*') {
        return None;
    }
    let (mut out, mut i) = (String::new(), 0);
    while let Some(&c) = name.get(i) {
        let end = (c == '[').then(|| name.iter().skip(i + 2).position(|x| *x == ']').map(|p| p + i + 2)).flatten();
        match (c, name.get(i + 1), end) {
            ('\\', Some(next), _) => {
                plain(*next, &mut out);
                i += 1;
            }
            (_, _, Some(end)) => {
                let inside: String = name[i + 1..end].iter().collect();
                out.extend(["[", &inside.replacen('!', "^", 1), "]"]);
                i = end;
            }
            ('*', ..) => out.push_str(".*"),
            ('?', ..) => out.push('.'),
            _ => plain(c, &mut out),
        }
        i += 1;
    }
    Some(out)
}

/// One list of rules, as kopia reads them.
#[derive(Default)]
struct List {
    id: String,
    /// Rules kopia couldn't read either.
    unread: Vec<String>,
    /// What to search for, as written.
    names: Vec<String>,
    /// The same as regular expressions: names of folders, and of files where a rule means those too.
    folder_names: Vec<String>,
    file_names: Vec<String>,
    /// Every rule can be searched for.
    is_whole: bool,
    all: Vec<Rule>,
    /// The ones that can be searched for.
    plain: Vec<Rule>,
}

impl List {
    fn new(id: String, written: &[String]) -> List {
        let mut list = List { id, is_whole: true, ..List::default() };
        for rule in written {
            let text = in_one_piece(rule.trim());
            let Ok(read) = Rule::new(&text) else {
                list.unread.push(rule.clone());
                continue;
            };
            list.all.push(read.clone());
            // One that takes back in, or that no search can express
            let Some(name) = as_expression(&text).filter(|_| !in_order(std::slice::from_ref(&read))) else {
                list.is_whole = false;
                continue;
            };
            list.folder_names.push(name.clone());
            if !text.ends_with('/') {
                list.file_names.push(name);
            }
            list.names.push(last_part(&text).to_owned());
            list.plain.push(read);
        }
        list
    }

    fn leaves_out(&self, path: &[char], is_folder: bool) -> bool {
        let is_named = self.plain.iter().any(|r| r.answers(path, is_folder));
        is_named && (!self.all.iter().any(|r| r.negated) || ignore::leaves_out(&self.all, path, is_folder).is_some())
    }
}

fn once<'a>(names: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    names.map(String::as_str).filter(|n| seen.insert(*n)).collect()
}

/// The names in as few searches as a command line has room for.
fn together(names: &[&str]) -> Vec<String> {
    let (mut out, mut size): (Vec<Vec<&str>>, usize) = (vec![], SEARCH);
    for name in names {
        let length = name.chars().count();
        if size + length >= SEARCH {
            out.push(vec![]);
            size = 0;
        }
        if let Some(last) = out.last_mut() {
            last.push(name);
        }
        size += length + 1;
    }
    out.into_iter().map(|names| format!("^({})$", names.join("|"))).collect()
}

/// Everything below a folder with a name that one of the rules asks for, and whether that is all.
fn search(app: &App, root: &str, lists: &[List]) -> (Vec<Hit>, bool) {
    if drive_lists::has(app, root) {
        return disk::find(app, root, &once(lists.iter().flat_map(|l| &l.names)), false, MOST_LISTED);
    }
    if disk::provider(app) != Some(Provider::Everything) {
        return disk::find(app, root, &once(lists.iter().flat_map(|l| &l.names)), false, MOST);
    }
    let folders = together(&once(lists.iter().flat_map(|l| &l.folder_names))).into_iter().map(|n| (n, true));
    let files = together(&once(lists.iter().flat_map(|l| &l.file_names))).into_iter().map(|n| (n, false));
    let asks: Vec<(String, bool)> = folders.chain(files).collect();
    let mut found: Vec<Vec<Hit>> = vec![];
    // Two at once: more only make Everything's own work slower
    for both in asks.chunks(2) {
        std::thread::scope(|threads| {
            let running: Vec<_> = both.iter().map(|(names, is_folder)| threads.spawn(move || everything::find_named(app, root, names, *is_folder, MOST))).collect();
            found.extend(running.into_iter().map(|r| r.join().unwrap_or_default()));
        });
    }
    let is_all = found.iter().all(|f| f.len() < MOST);
    let mut seen = HashSet::new();
    (found.into_iter().flatten().filter(|h| seen.insert(h.path.clone())).collect(), is_all)
}

fn folded(path: &str) -> String {
    if cfg!(windows) { path.to_lowercase() } else { path.to_owned() }
}

/// A find that a list leaves out and nothing above it already did.
struct Found {
    row: Hit,
    /// The lists that leave out this very find, and those with the ones above it.
    own: u64,
    lists: u64,
    /// Bytes of finds inside it, which are counted there.
    inner: u64,
    within: String,
}

/// How big a folder is and what each list of rules leaves out of it.
///
/// `parts`: bytes by the exact set of lists they fall under. `found`: for each list, how many files and folders its rules
/// name, and the biggest. `complete` is false when there was more than one search returns, or a rule that can't be
/// searched for. `sized` is false where the disk lookup doesn't know how big a folder is.
pub fn measure(app: &App, path: &str, asked: Vec<(String, Vec<String>)>, is_sample: bool) -> Value {
    let mut status = disk::status_for(app, is_sample);
    let is_listed = drive_lists::has(app, path);
    if is_listed {
        (status["provider"], status["available"], status["note"]) = (json!("list"), json!(true), json!(""));
    }
    let mut lists: Vec<List> = vec![];
    for (id, rules) in asked {
        let new = List::new(id, &rules);
        match lists.iter_mut().find(|l| l.id == new.id) {
            Some(before) => *before = new,
            None => lists.push(new),
        }
    }
    let unread: Vec<&String> = lists.iter().flat_map(|l| &l.unread).collect();
    let mut out = json!({
        "provider": status["provider"], "available": status["available"], "note": status["note"], "size": null, "files": null, "complete": true, "sized": true,
        "parts": [], "found": {}, "unread": unread,
    });
    if status["available"] != true {
        return out;
    }
    // A demo's folders are only in its lists, and nothing else is looked at for it
    if app.is_demo && !is_listed {
        return out;
    }
    if !(is_sample && is_listed) && !Path::new(path).is_dir() {
        out["size"] = json!(std::fs::metadata(path).map_or(0, |m| m.len()));
        out["files"] = json!(1);
        return out;
    }
    let (size, files) = disk::whole(app, path);
    (out["size"], out["files"]) = (json!(size), json!(files));

    let base = path.trim_end_matches(MAIN_SEPARATOR);
    let start = folded(&format!("{base}{MAIN_SEPARATOR}"));
    let (rows, is_all) = search(app, path, &lists);
    let mut rows: Vec<(String, Hit)> = rows.into_iter().map(|h| (folded(&h.path), h)).filter(|(full, _)| full.starts_with(&start)).collect();
    // A folder comes right before all that is in it
    rows.sort_by(|a, b| a.0.split(MAIN_SEPARATOR).cmp(b.0.split(MAIN_SEPARATOR)));

    let mut finds: Vec<Found> = vec![];
    // The finds the row looked at lies in, the innermost last
    let mut above: Vec<usize> = vec![];
    let mut is_sized = true;
    for (full, row) in rows {
        while above.last().is_some_and(|i| !full.starts_with(&finds[*i].within)) {
            above.pop();
        }
        let below: Vec<char> = std::iter::once('/').chain(row.path.chars().skip(base.chars().count() + 1).map(|c| if c == MAIN_SEPARATOR { '/' } else { c })).collect();
        let own = lists.iter().enumerate().filter(|(_, l)| l.leaves_out(&below, row.is_folder)).fold(0_u64, |all, (i, _)| all | 1 << i);
        let known = above.last().map_or(0, |i| finds[*i].lists);
        if own & !known == 0 {
            continue;
        }
        is_sized &= row.size.is_some();
        if let Some(i) = above.last() {
            finds[*i].inner += row.size.unwrap_or(0);
        }
        if row.is_folder {
            above.push(finds.len());
        }
        finds.push(Found { own: own & !known, lists: known | own, inner: 0, within: format!("{full}{MAIN_SEPARATOR}"), row });
    }

    let mut parts: Vec<(u64, u64)> = vec![];
    for find in &finds {
        let bytes = find.row.size.unwrap_or(0).saturating_sub(find.inner);
        match parts.iter_mut().find(|(lists, _)| *lists == find.lists) {
            Some((_, sum)) => *sum += bytes,
            None => parts.push((find.lists, bytes)),
        }
    }
    let names_of = |set: u64| {
        let mut names: Vec<&str> = lists.iter().enumerate().filter(|(i, _)| set & 1 << i != 0).map(|(_, l)| l.id.as_str()).collect();
        names.sort_unstable();
        names
    };
    let mut found = Map::new();
    for (i, list) in lists.iter().enumerate() {
        let mut mine: Vec<&Hit> = finds.iter().filter(|f| f.own & 1 << i != 0).map(|f| &f.row).collect();
        let count = mine.len();
        mine.sort_by_key(|h| std::cmp::Reverse(h.size.unwrap_or(0)));
        let examples: Vec<Value> = mine.iter().take(EXAMPLES).map(|h| json!({"path": h.path, "size": h.size, "is_dir": h.is_folder})).collect();
        found.insert(list.id.clone(), json!({"count": count, "examples": examples}));
    }
    out["sized"] = json!(is_sized);
    out["complete"] = json!(is_all && lists.iter().all(|l| l.is_whole));
    out["parts"] = parts.into_iter().map(|(set, bytes)| json!({"lists": names_of(set), "bytes": bytes})).collect();
    out["found"] = Value::Object(found);
    out
}
