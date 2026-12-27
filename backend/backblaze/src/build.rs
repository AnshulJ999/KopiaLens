//! Makes the list of all files from what Backblaze's scans wrote down.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use ahash::{AHashMap, AHashSet, RandomState};
use kopialens_index::column::{Column, NONE, Sizes};
use kopialens_index::gather::Words;
use kopialens_index::text::{Names, Texts, lower};
use kopialens_index::{Error, Result};
use rayon::prelude::*;
use sha2::{Digest, Sha256};

use crate::files::{Drive, Files, Folders};
use crate::place::Volume;
use crate::rules::Rules;

/// Bytes of a list one thread takes at a time, and how many such blocks are held at once.
const BLOCK: usize = 8 << 20;
const BLOCKS: usize = 8;

/// A scan that broke off left only the first line of its list. One that finished names the folders after it, however
/// few files the drive has.
pub fn is_cut_short(list: &Path) -> bool {
    let rest = || -> std::io::Result<Vec<u8>> {
        let mut list = BufReader::new(File::open(list)?);
        list.read_until(b'\n', &mut vec![])?;
        let mut rest = vec![];
        list.take(4096).read_to_end(&mut rest)?;
        Ok(rest)
    };
    rest().map_or(true, |r| r.trim_ascii().is_empty())
}

/// Tells one content of a list from another. The first line doesn't count: every scan writes a new time into it.
pub fn mark(list: &Path) -> std::io::Result<String> {
    let mut list = BufReader::with_capacity(1 << 20, File::open(list)?);
    list.read_until(b'\n', &mut vec![])?;
    let (mut hash, mut block) = (Sha256::new(), vec![0; 1 << 20]);
    loop {
        match list.read(&mut block)? {
            0 => break,
            n => hash.update(&block[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Lines one thread read: runs of files in the same folder.
#[derive(Default)]
struct Part {
    folders: Texts,
    counts: Vec<u32>,
    names: Texts,
    sizes: Vec<u64>,
    rules: Vec<u32>,
}

/// `f`, the time, the size, and the path, with tabs between them. Every other line is a remark or a link.
fn read_block(block: &[u8], volume: &Volume, rules: &Rules) -> Part {
    let mut out = Part::default();
    let (separator, root) = (volume.separator(), lower(&volume.root()));
    let prefix = if separator == '/' { volume.mount.trim_end_matches('/') } else { "" };
    let mount = lower(&volume.mount);
    let mut folder_now = String::new();
    let mut folded = String::new();
    for line in block.split(|b| *b == b'\n') {
        let Some(line) = line.strip_suffix(b"\r").unwrap_or(line).strip_prefix(b"f\t") else { continue };
        let mut parts = line.split(|b| *b == b'\t').skip(1);
        let (Some(size), Some(path)) = (parts.next(), parts.next()) else { continue };
        let size = std::str::from_utf8(size).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let mut path = String::from_utf8_lossy(path);
        // A Mac's list may count from the drive instead of from the top
        if !prefix.is_empty() && path.starts_with('/') && !lower(&path).starts_with(&root) {
            path = format!("{prefix}{path}").into();
        }
        let (folder, name) = path.rsplit_once(separator).unwrap_or(("", &path));
        if out.counts.is_empty() || folder != folder_now {
            folder_now.clear();
            folder_now.push_str(folder);
            folded = lower(folder);
            folded.push(separator);
            out.folders.push(folder);
            out.counts.push(0);
        }
        let keep = folded.len();
        folded.push_str(&lower(name));
        out.rules.push(rules.of(&folded, &folded[keep..], &mount));
        folded.truncate(keep);
        out.names.push(name);
        out.sizes.push(size);
        if let Some(count) = out.counts.last_mut() {
            *count += 1;
        }
    }
    out
}

/// For the names in a folder the number of the rule that leaves each out, 0 for none.
pub fn left_out<'a>(rules: &'a Rules, volume: &'a Volume, folder: &str) -> impl FnMut(&str) -> u32 + 'a {
    let (mut folded, mount) = (lower(folder), lower(&volume.mount));
    if !folded.ends_with(volume.separator()) {
        folded.push(volume.separator());
    }
    let keep = folded.len();
    move |name| {
        folded.truncate(keep);
        folded.push_str(&lower(name));
        rules.of(&folded, &folded[keep..], &mount)
    }
}

/// Puts the files of all drives together.
pub struct Builder {
    words: Words,
    parent: Vec<u32>,
    name: Vec<u32>,
    drive: Vec<u32>,
    below: AHashMap<(u32, u64), u32>,
    files: Vec<(u32, u32, u64, u32)>,
    seen: AHashSet<(u32, u64)>,
    hasher: RandomState,
    drives: Vec<String>,
    rules: Vec<String>,
    separator: char,
}

impl Builder {
    pub fn new(rules: &Rules, separator: char) -> Builder {
        Builder {
            words: Words::default(),
            parent: vec![],
            name: vec![],
            drive: vec![],
            below: AHashMap::new(),
            files: vec![],
            seen: AHashSet::new(),
            hasher: RandomState::with_seeds(1, 2, 3, 4),
            drives: vec![],
            rules: rules.names.clone(),
            separator,
        }
    }

    fn child(&mut self, parent: u32, name: &str, drive: u32) -> u32 {
        // Tops of different drives are told apart by the drive
        let above = if parent == NONE { NONE - 1 - drive } else { parent };
        let key = (above, self.hasher.hash_one(lower(name)));
        if let Some(folder) = self.below.get(&key) {
            return *folder;
        }
        let folder = self.parent.len() as u32;
        self.below.insert(key, folder);
        self.parent.push(parent);
        self.name.push(self.words.number(name));
        self.drive.push(drive);
        folder
    }

    fn folder(&mut self, path: &str, top: &str, drive: u32) -> u32 {
        let is_on_it = path.get(..top.len()).is_some_and(|p| lower(p) == lower(top)) && (path.len() == top.len() || path[top.len()..].starts_with(self.separator));
        let (first, rest) =
            if is_on_it { (top, path[top.len()..].strip_prefix(self.separator)) } else { path.split_once(self.separator).map_or((path, None), |(a, b)| (a, Some(b))) };
        let start = self.child(NONE, first, drive);
        rest.map_or(start, |rest| rest.split(self.separator).fold(start, |at, part| self.child(at, part, drive)))
    }

    fn file(&mut self, folder: u32, name: &str, size: u64, rule: u32) {
        // Backblaze can list a file twice; it counts once, whatever its case
        if self.seen.insert((folder, self.hasher.hash_one(lower(name)))) {
            let name = self.words.number(name);
            self.files.push((folder, name, size, rule));
        }
    }

    fn new_drive(&mut self, key: &str) -> u32 {
        self.drives.push(key.to_owned());
        self.drives.len() as u32 - 1
    }

    /// Reads a drive's list. `tell` hears how many bytes are read.
    pub fn read(&mut self, volume: &Volume, rules: &Rules, mut tell: impl FnMut(u64)) -> Result<()> {
        let failed = |e| Error::file(&volume.list, e);
        let mut list = File::open(&volume.list).map_err(failed)?;
        let drive = self.new_drive(&volume.key);
        let (root, mut rest, mut done, mut is_open) = (volume.root(), vec![], 0u64, true);
        let top = root.trim_end_matches(self.separator).to_owned();
        while is_open {
            let mut blocks: Vec<Vec<u8>> = vec![];
            while is_open && blocks.len() < BLOCKS {
                let mut block = std::mem::take(&mut rest);
                let before = block.len();
                let n = (&mut list).take(BLOCK as u64).read_to_end(&mut block).map_err(failed)?;
                done += n as u64;
                is_open = n == BLOCK;
                // A line that isn't whole goes to the next block
                if is_open {
                    let cut = block.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
                    rest = block.split_off(cut);
                }
                debug_assert!(block.len() + rest.len() == before + n);
                blocks.push(block);
            }
            let parts: Vec<Part> = blocks.par_iter().map(|b| read_block(b, volume, rules)).collect();
            for part in parts {
                let mut at = 0;
                for (i, count) in part.counts.iter().enumerate() {
                    let folder = self.folder(part.folders.get(i), &top, drive);
                    for f in at..at + *count as usize {
                        self.file(folder, part.names.get(f), part.sizes[f], part.rules[f]);
                    }
                    at += *count as usize;
                }
            }
            tell(done);
        }
        Ok(())
    }

    /// Adds the files of a folder that a rule leaves out, as long as Backblaze's list doesn't have them. Newer versions of
    /// Backblaze only write down what they back up. `files`: each with its size and the number from [`left_out`].
    pub fn add<'a>(&mut self, volume: &Volume, folder: &str, files: impl Iterator<Item = (&'a str, u64, u32)>) {
        let Some(drive) = self.drives.iter().position(|d| *d == volume.key) else { return };
        let (root, mut at) = (volume.root(), None);
        let top = root.trim_end_matches(self.separator).to_owned();
        for (name, size, rule) in files.filter(|f| f.2 != 0) {
            let folder = *at.get_or_insert_with(|| self.folder(folder.trim_end_matches(self.separator), &top, drive as u32));
            self.file(folder, name, size, rule);
        }
    }

    /// Takes a drive over from an index, as when its list hasn't changed or can't be used.
    pub fn keep(&mut self, from: &Files, key: &str) {
        let Some(old) = from.drives.iter().position(|d| d.key == key) else { return };
        let drive = self.new_drive(key);
        let numbers: Vec<u32> = std::iter::once(0)
            .chain(from.rules.iter().map(|(name, ..)| {
                let at = self.rules.iter().position(|r| r == name).unwrap_or_else(|| {
                    self.rules.push(name.clone());
                    self.rules.len() - 1
                });
                at as u32 + 1
            }))
            .collect();
        for (top, _) in from.tops.iter().filter(|(_, d)| *d as usize == old) {
            let mut now: AHashMap<u32, u32> = AHashMap::new();
            for folder in *top..from.folders.end[*top as usize] {
                let above = now.get(&from.folders.parent[folder as usize]).copied().unwrap_or(NONE);
                let mine = self.child(above, from.names.get(from.folders.name[folder as usize]), drive);
                now.insert(folder, mine);
                for f in from.files_in(folder) {
                    self.file(mine, from.names.get(from.name[f]), from.size.get(f), numbers[from.rule.get(f) as usize]);
                }
            }
        }
    }

    pub fn finish(self) -> Files {
        // Names in order
        let texts = &self.words.texts;
        let mut order: Vec<u32> = (0..texts.len() as u32).collect();
        order.par_sort_unstable_by(|a, b| texts.get(*a as usize).cmp(texts.get(*b as usize)));
        let (mut names, mut rank) = (Names::default(), vec![0u32; order.len()]);
        for (at, n) in order.iter().enumerate() {
            rank[*n as usize] = at as u32;
            names.push(texts.get(*n as usize));
        }
        names.shrink();

        // Folders, each before what is in it, and side by side in the order of their names
        let count = self.parent.len();
        let mut sorted: Vec<u32> = (0..count as u32).collect();
        sorted.par_sort_unstable_by_key(|f| (self.parent[*f as usize], self.drive[*f as usize], rank[self.name[*f as usize] as usize]));
        let children = |parent: u32| {
            let from = sorted.partition_point(|f| self.parent[*f as usize] < parent);
            let to = sorted.partition_point(|f| self.parent[*f as usize] <= parent);
            &sorted[from..to]
        };
        let mut folders = Folders { end: vec![0; count], ..Default::default() };
        let (mut place, mut tops) = (vec![NONE; count], vec![]);
        let mut open: Vec<(u32, bool)> = children(NONE).iter().rev().map(|f| (*f, false)).collect();
        while let Some((f, is_done)) = open.pop() {
            if is_done {
                folders.end[place[f as usize] as usize] = folders.parent.len() as u32;
                continue;
            }
            let mine = folders.parent.len() as u32;
            place[f as usize] = mine;
            let parent = self.parent[f as usize];
            if parent == NONE {
                tops.push((mine, self.drive[f as usize]));
            }
            folders.parent.push(if parent == NONE { NONE } else { place[parent as usize] });
            folders.name.push(rank[self.name[f as usize] as usize]);
            open.push((f, true));
            open.extend(children(f).iter().rev().map(|c| (*c, false)));
        }

        let mut files = self.files;
        files.par_iter_mut().for_each(|f| (f.0, f.1) = (place[f.0 as usize], rank[f.1 as usize]));
        files.par_sort_unstable_by_key(|f| (f.0, f.1));
        folders.first = vec![0; count + 1];
        files.iter().for_each(|f| folders.first[f.0 as usize + 1] += 1);
        (1..=count).for_each(|i| folders.first[i] += folders.first[i - 1]);

        let mut drives: Vec<Drive> = self.drives.into_iter().map(|key| Drive { key, ..Default::default() }).collect();
        let mut rules: Vec<(String, u64, u64)> = self.rules.into_iter().map(|r| (r, 0, 0)).collect();
        let mut top = 0;
        for (folder, _, size, rule) in &files {
            while tops.get(top + 1).is_some_and(|(t, _)| t <= folder) {
                top += 1;
            }
            let drive = &mut drives[tops[top].1 as usize];
            drive.total += 1;
            if *rule == 0 {
                drive.files += 1;
                drive.bytes += size;
            } else {
                drive.left_out += 1;
                drive.left_out_bytes += size;
                let rule = &mut rules[*rule as usize - 1];
                rule.1 += 1;
                rule.2 += size;
            }
        }
        Files {
            names,
            folders,
            name: files.iter().map(|f| f.1).collect(),
            size: Sizes::new(files.iter().map(|f| f.2).collect()),
            rule: Column::new(files.iter().map(|f| f.3).collect()),
            rules,
            tops,
            drives,
            separator: self.separator,
            order: Default::default(),
        }
    }
}
