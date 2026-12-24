//! Which snapshots hold a path. A version's row in the index names only one of them, so this looks the path
//! up in every snapshot, from its root down.

use std::collections::hash_map::Entry;
use std::sync::Arc;

use ahash::{HashMap, HashSet};

use crate::column::NONE;
use crate::error::{Error, Result};
use crate::history::{FileLists, History, SubEntries, Summaries};
use crate::index::Index;
use crate::model::Summary;
use crate::source::Source;
use crate::text::lower;

/// The names on the way from a source's own folder to a path. `None`: the path isn't in the source.
/// Empty: it is the source's own folder.
pub fn names_below<'a>(source: &Source, path: &'a str) -> Option<Vec<&'a str>> {
    let root = source.root.trim_end_matches(source.separator);
    let rest = if source.case_sensitive { path.strip_prefix(root)? } else { strip_folded(path, root)? };
    Some(rest.split(source.separator).filter(|n| !n.is_empty()).collect())
}

fn strip_folded<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let mut rest = path.chars();
    for expected in root.chars().map(crate::text::lower_char) {
        if crate::text::lower_char(rest.next()?) != expected {
            return None;
        }
    }
    Some(rest.as_str())
}

/// What stands at a path in one snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    Folder {
        entry: u32,
        folder: u32,
    },
    File {
        object: u32,
        is_link: bool,
        time: i64,
    },
    /// A folder on the way couldn't be read when the index was made, so nobody knows.
    Unknown,
}

/// Looks paths up in snapshots. Folders that didn't change between snapshots are looked at once.
pub struct Finder<'a> {
    index: &'a Index,
    history: Arc<History>,
    lists: FileLists<'a>,
    /// Folder object and position in the path, to what stands there.
    subs: HashMap<(u32, usize), Option<(u32, u32)>>,
    ends: HashMap<u32, Option<Held>>,
}

impl<'a> Finder<'a> {
    pub fn new(index: &'a Index) -> Result<Self> {
        Ok(Finder { index, history: index.history()?, lists: FileLists::new(index)?, subs: HashMap::default(), ends: HashMap::default() })
    }

    /// The same path in several snapshots, given by their root folders. A name that differs only in case is
    /// taken when no exact one is there and the source doesn't tell case apart.
    pub fn find(&mut self, roots: &[u32], names: &[&str], any_case: bool) -> Result<Vec<Option<Held>>> {
        self.subs.clear();
        self.ends.clear();
        let wanted: Vec<(Option<u32>, String)> = names.iter().map(|n| (self.index.names.find(n), lower(n))).collect();
        roots.iter().map(|root| self.one(*root, &wanted, any_case)).collect()
    }

    fn one(&mut self, root: u32, names: &[(Option<u32>, String)], any_case: bool) -> Result<Option<Held>> {
        let Some((last, above)) = names.split_last() else { return Ok(None) };
        let mut at = root;
        for (i, name) in above.iter().enumerate() {
            if at == NONE {
                return Ok(Some(Held::Unknown));
            }
            let next = match self.subs.get(&(at, i)) {
                Some(known) => *known,
                None => {
                    // A file of that name would hide a folder that differs in case; it can't be gone through
                    let found = match self.sub(at, name, false) {
                        None if any_case && self.file(at, name, false)?.is_none() => self.sub(at, name, true),
                        found => found,
                    };
                    self.subs.insert((at, i), found);
                    found
                }
            };
            let Some((_, folder)) = next else { return Ok(None) };
            at = folder;
        }
        if at == NONE {
            return Ok(Some(Held::Unknown));
        }
        if let Some(known) = self.ends.get(&at) {
            return Ok(*known);
        }
        let mut found = None;
        for any in [false, true] {
            if found.is_none() && (!any || any_case) {
                found = match self.sub(at, last, any) {
                    Some((entry, folder)) => Some(Held::Folder { entry, folder }),
                    None => self.file(at, last, any)?,
                };
            }
        }
        self.ends.insert(at, found);
        Ok(found)
    }

    fn sub(&self, folder: u32, (id, folded): &(Option<u32>, String), any_case: bool) -> Option<(u32, u32)> {
        let entry =
            if any_case { self.history.subs_of(folder).find(|e| self.index.names.folded(self.history.sub_name[*e]) == folded) } else { self.history.find_sub(folder, (*id)?) }?;
        Some((entry as u32, self.history.sub_folder[entry]))
    }

    fn file(&mut self, folder: u32, (id, folded): &(Option<u32>, String), any_case: bool) -> Result<Option<Held>> {
        let mut found = None;
        if any_case {
            let names = &self.index.names;
            self.lists.of(folder, |e| {
                if found.is_none() && names.folded(e.name) == folded {
                    found = Some(e);
                }
            })?;
        } else if let Some(id) = id {
            found = self.lists.find(folder, *id)?;
        }
        Ok(found.map(|e| Held::File { object: e.object, is_link: e.is_link(), time: e.time }))
    }
}

/// Every snapshot that holds one of some rows with a wanted name or content: the snapshot and the file's path.
pub fn places(index: &Index, rows: &[usize], names: &HashSet<u32>, objects: &HashSet<u32>) -> Result<Vec<(usize, String)>> {
    let mut folders: Vec<(usize, u32)> = rows.iter().map(|r| (index.rows.source.get(*r) as usize, index.folder_of(*r))).collect();
    folders.sort_unstable();
    folders.dedup();
    let (mut finder, mut lists, mut out) = (Finder::new(index)?, FileLists::new(index)?, vec![]);
    for (source, path) in folders {
        let (key, text) = (&index.sources[source], index.folder_path(path));
        let Some(below) = names_below(key, &text) else { continue };
        let snapshots: Vec<usize> = index.snapshots.of(source).filter(|s| index.snapshots.root[*s] != NONE).collect();
        let roots: Vec<u32> = snapshots.iter().map(|s| index.snapshots.root[*s]).collect();
        let held: Vec<Option<u32>> = if below.is_empty() {
            roots.into_iter().map(Some).collect()
        } else {
            let folder = |h: Option<Held>| match h {
                Some(Held::Folder { folder, .. }) if folder != NONE => Ok(Some(folder)),
                Some(Held::Unknown) => Err(Error::NotHeld),
                _ => Ok(None),
            };
            finder.find(&roots, &below, !key.case_sensitive)?.into_iter().map(folder).collect::<Result<_>>()?
        };
        let mut found: HashMap<u32, Vec<u32>> = HashMap::default();
        for (snapshot, folder) in snapshots.into_iter().zip(held) {
            let Some(folder) = folder else { continue };
            let wanted = match found.entry(folder) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(new) => {
                    let mut wanted = vec![];
                    lists.of(folder, |e| {
                        if names.contains(&e.name) || objects.contains(&e.object) {
                            wanted.push(e.name);
                        }
                    })?;
                    new.insert(wanted)
                }
            };
            out.extend(wanted.iter().map(|name| (snapshot, index.file_path(path, *name))));
        }
    }
    Ok(out)
}

/// What kopia wrote about a subfolder entry: its summary and its own time.
pub fn about_folder(index: &Index, entry: u32, folder: u32) -> Result<(Summary, i64)> {
    let summary = if folder == NONE { Summary::default() } else { Summaries::new(index)?.of(folder)? };
    Ok((summary, SubEntries::new(index)?.of(index, entry as usize)?.1))
}
