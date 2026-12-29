//! What the Backblaze screens ask of the list of files.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Range;

use ahash::AHashMap;
use kopialens_index::search::{Best, split_extensions};
use kopialens_index::text::{Entered, Pattern, lower};
use kopialens_index::typed::{Condition, Typed, What};
use rayon::prelude::*;

use crate::files::Files;
use crate::rules::extension;

/// Which files are wanted. Everything left empty lets all through.
#[derive(Clone, Default, Debug)]
pub struct Filter {
    pub typed: Typed,
    pub drive: String,
    pub extensions: String,
    pub without_extensions: String,
    /// `Some(true)`: only what is backed up; `Some(false)`: only what is left out.
    pub is_backed_up: Option<bool>,
    pub min_size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Size,
    Name,
    Path,
    Drive,
    Extension,
}

impl Sort {
    pub fn named(name: &str) -> Sort {
        match name {
            "name" => Sort::Name,
            "path" => Sort::Path,
            "drive" => Sort::Drive,
            "ext" => Sort::Extension,
            _ => Sort::Size,
        }
    }
}

/// How many files and bytes are backed up and left out.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    pub files: u64,
    pub bytes: u64,
    pub left_out: u64,
    pub left_out_bytes: u64,
}

impl Sum {
    fn add(&mut self, size: u64, is_left_out: bool) {
        if is_left_out {
            self.left_out += 1;
            self.left_out_bytes += size;
        } else {
            self.files += 1;
            self.bytes += size;
        }
    }

    fn join(mut self, other: Sum) -> Sum {
        self.files += other.files;
        self.bytes += other.bytes;
        self.left_out += other.left_out;
        self.left_out_bytes += other.left_out_bytes;
        self
    }

    pub fn total(&self) -> u64 {
        self.files + self.left_out
    }

    pub fn state(&self) -> &'static str {
        match (self.files, self.left_out) {
            (0, _) => "excluded",
            (_, 0) => "backed",
            _ => "mixed",
        }
    }
}

/// Something directly in a folder.
pub struct Entry {
    pub name: String,
    pub is_folder: bool,
    pub sum: Sum,
    /// The rule that leaves the most of it out.
    pub rule: Option<String>,
}

/// A filter made ready for the files.
struct Test<'a> {
    files: &'a Files,
    typed: Vec<Vec<(&'a Condition, Option<Pattern>)>>,
    names: Option<Vec<bool>>,
    drives: Vec<bool>,
    filter: &'a Filter,
}

impl<'a> Test<'a> {
    fn new(files: &'a Files, filter: &'a Filter) -> Test<'a> {
        let (with, without) = (split_extensions(&filter.extensions), split_extensions(&filter.without_extensions));
        let names = (!with.is_empty() || !without.is_empty()).then(|| {
            let fits = |n: u32| {
                let e = extension(files.names.folded(n));
                (with.is_empty() || with.iter().any(|w| w == e)) && !without.iter().any(|w| w == e)
            };
            (0..files.names.len() as u32).into_par_iter().map(fits).collect()
        });
        let drives = files.drives.iter().map(|d| filter.drive.is_empty() || lower(&d.key) == lower(&filter.drive)).collect();
        let ready = |c: &'a Condition| (c, if let What::Path(text) | What::Name(text) = &c.what { Some(Pattern::new(text)) } else { None });
        Test { files, typed: filter.typed.groups.iter().map(|g| g.iter().map(ready).collect()).collect(), names, drives, filter }
    }

    fn folder(&self, folder: u32, mut found: impl FnMut(usize)) {
        let files = self.files;
        let all = files.files_in(folder);
        let top = files.tops.partition_point(|(t, _)| *t <= folder).saturating_sub(1);
        if all.is_empty() || !self.drives[files.tops[top].1 as usize] {
            return;
        }
        let path = if self.typed.is_empty() { String::new() } else { format!("{}{}", lower(&files.folder_path(folder)), files.separator) };
        // Texts anywhere in the path have read the folder's part of it once for all its files
        type Ready<'t> = (&'t Condition, Option<&'t Pattern>, Option<Entered<'t>>);
        fn entered<'t>(c: &Condition, pattern: Option<&'t Pattern>, path: &str) -> Option<Entered<'t>> {
            pattern.filter(|_| matches!(c.what, What::Path(_))).map(|p| p.enter(path))
        }
        let typed: Vec<Vec<Ready>> = self.typed.iter().map(|g| g.iter().map(|(c, p)| (*c, p.as_ref(), entered(c, p.as_ref(), &path))).collect()).collect();
        let mut buffer = vec![];
        for f in all {
            let (name, rule) = (files.name[f], files.rule.get(f));
            let fits = self.filter.is_backed_up.is_none_or(|b| b == (rule == 0))
                && self.names.as_ref().is_none_or(|ok| ok[name as usize])
                && files.size.get(f) >= self.filter.min_size
                && typed.iter().all(|g| {
                    g.iter().any(|(c, pattern, entered)| {
                        let folded = files.names.folded(name);
                        let is = match &c.what {
                            What::Path(_) => entered.as_ref().is_some_and(|e| e.matches(folded, &mut buffer)),
                            What::Name(_) => pattern.is_some_and(|p| p.matches(folded)),
                            What::Extension(all) => all.iter().any(|x| x == extension(folded)),
                            What::Size(least, most) => (*least..=*most).contains(&files.size.get(f)),
                            // Backblaze's lists know nothing of snapshots
                            _ => false,
                        };
                        is != c.not
                    })
                });
            if fits {
                found(f);
            }
        }
    }
}

struct Hit {
    file: usize,
    folder: u32,
    value: u64,
}

impl Files {
    /// All folders in runs of about as many files each.
    fn blocks(&self) -> Vec<Range<u32>> {
        let (folders, most) = (self.folders.parent.len() as u32, 32_768);
        let mut out = vec![];
        let mut from = 0;
        while from < folders {
            let limit = self.folders.first[from as usize] + most;
            let to = (self.folders.first.partition_point(|f| *f <= limit) as u32).saturating_sub(1).clamp(from + 1, folders);
            out.push(from..to);
            from = to;
        }
        out
    }

    fn sorted(&self) -> Vec<u32> {
        let mut texts: Vec<(String, u32)> = (0..self.folders.parent.len() as u32)
            .into_par_iter()
            .map(|f| {
                let mut path = lower(&self.folder_path(f));
                path.push(self.separator);
                (path, f)
            })
            .collect();
        texts.par_sort_unstable();
        let mut order = vec![0; texts.len()];
        texts.iter().enumerate().for_each(|(at, (_, f))| order[*f as usize] = at as u32);
        order
    }

    fn compare(&self, order: &[u32], a: &Hit, b: &Hit) -> Ordering {
        let name = |h: &Hit| self.names.folded(self.name[h.file]);
        if a.folder == b.folder {
            return name(a).cmp(name(b));
        }
        let is_in = |outer: u32, inner: u32| outer < inner && inner < self.folders.end[outer as usize];
        if is_in(a.folder, b.folder) || is_in(b.folder, a.folder) {
            return lower(&self.file_path(a.folder, a.file)).cmp(&lower(&self.file_path(b.folder, b.file)));
        }
        order[a.folder as usize].cmp(&order[b.folder as usize])
    }

    /// The files that fit, a part of them in order, and how many there are. Equal ones stand by their paths. A file comes
    /// with its folder.
    pub fn search(&self, filter: &Filter, sort: Sort, descending: bool, offset: usize, limit: usize) -> (u64, Vec<(u32, usize)>) {
        let test = Test::new(self, filter);
        let keep = offset.saturating_add(limit);
        // Before the work is shared out: a thread that waits here for the others would never end
        let order = self.order.get_or_init(|| self.sorted());
        let extensions = (sort == Sort::Extension).then(|| {
            let mut all: Vec<&str> = (0..self.names.len() as u32).into_par_iter().map(|n| extension(self.names.folded(n))).collect::<ahash::HashSet<_>>().into_iter().collect();
            all.sort_unstable();
            (0..self.names.len() as u32).into_par_iter().map(|n| all.partition_point(|e| *e < extension(self.names.folded(n))) as u32).collect::<Vec<_>>()
        });
        let mut keys: Vec<&str> = self.drives.iter().map(|d| d.key.as_str()).collect();
        keys.sort_unstable();
        let value = |folder: u32, file: usize| match sort {
            Sort::Size => self.size.get(file),
            Sort::Name => self.name[file] as u64,
            Sort::Path => 0,
            Sort::Drive => keys.partition_point(|k| *k < self.drive_of(folder).key.as_str()) as u64,
            Sort::Extension => extensions.as_ref().map_or(0, |e| e[self.name[file] as usize] as u64),
        };
        let compare = |a: &Hit, b: &Hit| {
            let by_path = || self.compare(order, a, b);
            let chosen = if sort == Sort::Path { by_path() } else { a.value.cmp(&b.value) };
            (if descending { chosen.reverse() } else { chosen }).then_with(by_path)
        };
        let parts: Vec<(u64, Vec<Hit>)> = self
            .blocks()
            .into_par_iter()
            .map(|block| {
                let (mut total, mut best) = (0, Best::new(keep));
                for folder in block {
                    test.folder(folder, |file| {
                        total += 1;
                        best.push(Hit { file, folder, value: value(folder, file) }, &compare);
                    });
                }
                (total, best.finish(&compare))
            })
            .collect();
        let total = parts.iter().map(|p| p.0).sum();
        let mut all = Best::new(keep);
        parts.into_iter().flat_map(|p| p.1).for_each(|h| all.push(h, &compare));
        (total, all.finish(&compare).into_iter().skip(offset).map(|h| (h.folder, h.file)).collect())
    }

    /// The one file with this path, whatever its case.
    pub fn file_at(&self, path: &str) -> Option<usize> {
        let (folder, name) = path.rsplit_once(self.separator)?;
        let name = lower(name);
        let folders = if folder.is_empty() { self.find("") } else { self.find(folder) };
        folders.into_iter().flat_map(|f| self.files_in(f)).find(|f| self.names.folded(self.name[*f]) == name)
    }

    fn sum(&self, files: Range<usize>) -> Sum {
        let part = |r: Range<usize>| {
            let mut sum = Sum::default();
            r.for_each(|f| sum.add(self.size.get(f), self.rule.get(f) != 0));
            sum
        };
        if files.len() < 100_000 {
            return part(files);
        }
        let starts: Vec<usize> = files.clone().step_by(65_536).collect();
        starts.into_par_iter().map(|from| part(from..files.end.min(from + 65_536))).reduce(Sum::default, Sum::join)
    }

    /// Everything below a path.
    pub fn below(&self, path: &str) -> Sum {
        let mounted = self.mounted_below(path);
        self.find(path).into_iter().chain(mounted).map(|f| self.sum(self.files_below(f))).fold(Sum::default(), Sum::join)
    }

    fn largest_rule(&self, files: Range<usize>) -> Option<String> {
        let mut by_rule: AHashMap<u32, (u64, u64)> = AHashMap::new();
        for f in files {
            let rule = self.rule.get(f);
            if rule != 0 {
                let sum = by_rule.entry(rule).or_default();
                *sum = (sum.0 + self.size.get(f), sum.1 + 1);
            }
        }
        let most = by_rule.into_iter().max_by_key(|(rule, sum)| (*sum, std::cmp::Reverse(*rule)))?;
        self.rules.get(most.0 as usize - 1).map(|r| r.0.clone())
    }

    /// What is directly in a folder: folders first, then by size. A drive mounted below shows as the folder it is in.
    pub fn children(&self, path: &str) -> Vec<Entry> {
        let mut folders: BTreeMap<String, (String, Vec<u32>)> = BTreeMap::new();
        let mut out = vec![];
        let found = self.find(path);
        for folder in &found {
            for sub in self.subfolders(*folder) {
                let name = self.folders.name[sub as usize];
                folders.entry(self.names.folded(name).to_owned()).or_insert_with(|| (self.names.get(name).to_owned(), vec![])).1.push(sub);
            }
            for f in self.files_in(*folder) {
                let mut sum = Sum::default();
                sum.add(self.size.get(f), self.rule.get(f) != 0);
                out.push(Entry { name: self.names.get(self.name[f]).to_owned(), is_folder: false, sum, rule: self.rule_of(f).map(str::to_owned) });
            }
        }
        // The top of one drive shows only that drive
        if !found.iter().any(|f| self.folders.parent[*f as usize] == kopialens_index::column::NONE) {
            let depth = path.trim_end_matches(self.separator).len() + 1;
            for top in self.mounted_below(path) {
                let name = self.names.get(self.folders.name[top as usize]);
                let name = name.get(depth..).and_then(|n| n.split(self.separator).next()).unwrap_or_default();
                folders.entry(lower(name)).or_insert_with(|| (name.to_owned(), vec![])).1.push(top);
            }
        }
        let folders: Vec<(String, Vec<u32>)> = folders.into_values().collect();
        out.par_extend(folders.into_par_iter().map(|(name, all)| Entry {
            name,
            is_folder: true,
            sum: all.iter().map(|f| self.sum(self.files_below(*f))).fold(Sum::default(), Sum::join),
            rule: all.iter().find_map(|f| self.largest_rule(self.files_below(*f))),
        }));
        out.sort_by_cached_key(|e| (!e.is_folder, std::cmp::Reverse(e.sum.bytes + e.sum.left_out_bytes), lower(&e.name)));
        out
    }

    /// The files that fit, added up per folder this many levels below its drive. A file that isn't that deep stands for
    /// itself. Folders in `together` count as one, however deep.
    pub fn groups(&self, filter: &Filter, depth: usize, together: &[String], min_files: u64, most: usize) -> Vec<(String, u64, u64)> {
        let test = Test::new(self, filter);
        let folders = self.folders.parent.len();
        let mut level = vec![0u32; folders];
        // The folder each one counts for, or its own number with the mark that its files stand for themselves
        let mut group: Vec<Result<u32, ()>> = Vec::with_capacity(folders);
        for f in 0..folders {
            let parent = self.folders.parent[f] as usize;
            level[f] = level.get(parent).map_or(0, |l| l + 1);
            group.push(match level[f] as usize {
                l if l < depth => Err(()),
                l if l == depth => Ok(f as u32),
                _ => group[parent],
            });
        }
        let mut merged: Vec<Option<usize>> = vec![None; folders];
        for (i, path) in together.iter().enumerate().rev() {
            for folder in self.find(path) {
                merged[folder as usize..self.folders.end[folder as usize] as usize].fill(Some(i));
            }
        }
        type Part = (AHashMap<Result<u32, usize>, (u64, u64)>, Vec<(u32, usize)>);
        let parts: Vec<Part> = self
            .blocks()
            .into_par_iter()
            .map(|block| {
                let mut out: Part = Default::default();
                for folder in block {
                    let to = merged[folder as usize].map(Err).or_else(|| group[folder as usize].ok().map(Ok));
                    test.folder(folder, |file| match to {
                        Some(to) => {
                            let sum = out.0.entry(to).or_default();
                            *sum = (sum.0 + 1, sum.1 + self.size.get(file));
                        }
                        None => out.1.push((folder, file)),
                    });
                }
                out
            })
            .collect();
        let mut sums: AHashMap<Result<u32, usize>, (u64, u64)> = AHashMap::new();
        let mut alone = vec![];
        for (part, files) in parts {
            for (to, (files, bytes)) in part {
                let sum = sums.entry(to).or_default();
                *sum = (sum.0 + files, sum.1 + bytes);
            }
            alone.extend(files);
        }
        let name = |to: Result<u32, usize>| to.map_or_else(|i| together[i].clone(), |f| self.folder_path(f));
        let mut out: Vec<(String, u64, u64)> = sums.into_iter().filter(|(_, s)| s.0 >= min_files).map(|(to, (files, bytes))| (name(to), files, bytes)).collect();
        if min_files <= 1 {
            // Only the largest can come into the list
            alone.sort_unstable_by_key(|(_, f)| std::cmp::Reverse(self.size.get(*f)));
            out.extend(alone.into_iter().take(most).map(|(folder, f)| (self.file_path(folder, f), 1, self.size.get(f))));
        }
        out.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        out.truncate(most);
        out
    }

    /// Folders whose names hold a text, with what is backed up of them: one that is left out in one place may be backed
    /// up in another. One inside another that fits already counts there.
    pub fn named(&self, text: &str, most: usize) -> Vec<(String, Sum)> {
        let text = text.trim();
        if text.trim_matches([' ', '*']).is_empty() {
            return vec![];
        }
        let pattern = Pattern::new(text);
        let mut out = vec![];
        let mut folder = 0;
        while (folder as usize) < self.folders.parent.len() {
            // Without the separator, or a text that ends with one would be found one folder too early
            let path = lower(&self.folder_path(folder));
            if pattern.matches(&path) || pattern.matches(&format!("{path}{}", self.separator)) {
                let sum = self.sum(self.files_below(folder));
                if sum.total() > 0 {
                    out.push((folder, sum));
                }
                folder = self.folders.end[folder as usize];
            } else {
                folder += 1;
            }
        }
        out.sort_by_key(|(folder, sum)| (std::cmp::Reverse(sum.bytes + sum.left_out_bytes), *folder));
        out.into_iter().take(most).map(|(folder, sum)| (self.folder_path(folder), sum)).collect()
    }

    /// Files and bytes that are backed up, per folder this many levels deep.
    pub fn backed_up_by_folder(&self, depth: usize) -> Vec<(String, u64, u64)> {
        self.groups(&Filter { is_backed_up: Some(true), ..Default::default() }, depth, &[], 1, usize::MAX)
    }
}
