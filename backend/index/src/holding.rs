//! Which snapshots hold a path. A version's row in the index names only one of them, so this looks the path
//! up in every snapshot, from its root down.

use ahash::HashMap;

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
    Folder { entry: u32, folder: u32 },
    File { object: u32, is_link: bool, time: i64 },
}

/// Looks paths up in snapshots. Folders that didn't change between snapshots are looked at once.
pub struct Finder<'a> {
    index: &'a Index,
    history: &'a History,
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
                return Err(Error::NotHeld);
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
            return Err(Error::NotHeld);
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

/// What kopia wrote about a subfolder entry: its summary and its own time.
pub fn about_folder(index: &Index, entry: u32, folder: u32) -> Result<(Summary, i64)> {
    let summary = if folder == NONE { Summary::default() } else { Summaries::new(index)?.of(folder)? };
    Ok((summary, SubEntries::new(index)?.of(index, entry as usize)?.1))
}
