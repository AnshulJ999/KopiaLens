//! Which folders of a drive keep only their newest files: temporary ones, caches, and others that come back by themselves,
//! and what somebody chose for a folder of their own.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use kopialens_index::ignore::{ByName, Needs, Rule};
use serde::{Deserialize, Serialize};

use crate::list::List;

/// What is kept of a folder's files.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    /// Every file of every snapshot.
    Full,
    /// Every file of the newest snapshot. Of earlier ones only how many there were, and their size.
    Latest,
    /// Nothing: the folder isn't read.
    Skip,
}

/// Groups of folders whose earlier files usually aren't kept. The lists are those of New backup.
pub const GROUPS: [&str; 5] = ["temp", "caches", "dev", "system", REPOSITORIES];
/// Folders that are kopia repositories. No rule names them: a file in them does.
pub const REPOSITORIES: &str = "repositories";
/// It stands at the top of every kopia repository in a folder.
pub(crate) const OF_REPOSITORY: &str = "kopia.repository.f";

#[derive(Deserialize)]
struct Ready {
    rules: BTreeMap<String, Vec<String>>,
}

static READY: LazyLock<BTreeMap<String, Ready>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../frontend-v2/src/screens/newbackup/ready.json")).unwrap_or_else(|e| unreachable!("ready.json: {e}")));

const SYSTEM: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "linux"
};

/// What each folder of a list is kept as.
pub struct Kept {
    /// Folders whose earlier files aren't kept.
    pub is_latest: Vec<bool>,
    /// The topmost of them, each with the group it belongs to. `None`: somebody chose it.
    pub tops: Vec<(u32, Option<&'static str>)>,
}

/// `groups`: the ones that keep only their newest files. `own`: folders somebody chose something for, as the names that
/// lead to them; the choice nearest to a folder counts. `is_drive`: the list begins at the top of a drive, where the
/// system's own folders are.
pub fn kept(list: &List, groups: &[String], own: &[(Vec<String>, Setting)], fold: bool, is_drive: bool) -> Kept {
    let (mut rules, mut group_of) = (vec![], vec![]);
    for (g, group) in GROUPS.iter().enumerate().filter(|(_, g)| groups.iter().any(|x| x == *g)) {
        for text in READY.get(*group).and_then(|r| r.rules.get(SYSTEM)).into_iter().flatten().filter(|_| is_drive || *group != "system") {
            if let Some(rule) = Rule::new(text).ok().filter(|r| r.is_for_folders() && !r.negated) {
                rules.push(Arc::new(rule));
                group_of.push(g);
            }
        }
    }
    let by_name = ByName::new(&list.names, &rules);
    let has_repositories = groups.iter().any(|g| g == REPOSITORIES);
    let marker = list.names.find(OF_REPOSITORY).filter(|_| has_repositories);
    let chosen: BTreeMap<u32, Setting> = own.iter().filter_map(|(way, setting)| Some((list.find(way.iter().map(String::as_str), fold)?, *setting))).collect();

    let count = list.folders.parent.len();
    let mut out = Kept { is_latest: vec![false; count], tops: vec![] };
    for folder in 0..count as u32 {
        let i = folder as usize;
        let above = if folder == 0 { false } else { out.is_latest[list.folders.parent[i] as usize] };
        let mut group = None;
        let is_latest = match chosen.get(&folder) {
            Some(setting) => *setting != Setting::Full,
            None if above => true,
            None => {
                let found = by_name.of(list.folders.name[i]).iter().find(|r| {
                    let rule = &rules[**r as usize];
                    rule.needs() == Needs::Name || rule.fits_path(&path(list, folder))
                });
                group = found.map(|r| GROUPS[group_of[*r as usize]]);
                if group.is_none() && marker.is_some_and(|m| list.name[list.files_in(folder)].binary_search(&m).is_ok()) {
                    group = Some(REPOSITORIES);
                }
                group.is_some()
            }
        };
        out.is_latest[i] = is_latest;
        if is_latest && !above {
            out.tops.push((folder, group));
        }
    }
    out
}

/// Whether a folder in a repository can be one of kopia's. It makes them from the first letters of its files' names.
pub fn is_kopias(name: &str) -> bool {
    (1..=3).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The files of a repository: those at its top and those in kopia's folders, but not what else lies there.
pub fn files_of_repository(list: &List, folder: u32) -> Vec<std::ops::Range<usize>> {
    let kopias = list.subfolders(folder).filter(|f| is_kopias(list.folder_name(*f))).map(|f| list.files_below(f));
    std::iter::once(list.files_in(folder)).chain(kopias).collect()
}

/// The topmost folders that are kopia repositories.
pub fn repositories(list: &List) -> Vec<u32> {
    let Some(marker) = list.names.find(OF_REPOSITORY) else { return vec![] };
    let (mut out, mut folder) = (vec![], 0);
    while (folder as usize) < list.folders.parent.len() {
        if list.name[list.files_in(folder)].binary_search(&marker).is_ok() {
            out.push(folder);
            folder = list.folders.end[folder as usize];
        } else {
            folder += 1;
        }
    }
    out
}

/// A folder's path below the top as kopia's rules see it.
fn path(list: &List, folder: u32) -> Vec<char> {
    list.way(folder).into_iter().flat_map(|name| std::iter::once('/').chain(name.chars())).collect()
}
