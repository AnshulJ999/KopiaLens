//! What kopia would say if it ran on sample data. Nothing is changed anywhere: every line is worked out from the
//! sample's own index, in the words kopia uses.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use kopialens_index::column::NONE;
use kopialens_index::history::{IdTexts, Summaries};
use kopialens_index::holding::{Finder, Held, places};
use kopialens_index::index::Index;
use kopialens_index::matching::{named, with_contents};
use kopialens_index::scope::{Per, Scope, total};
use kopialens_index::search::{Filter, Test};

use crate::refusal::Refusal;
use crate::run::From;
use crate::times;

/// A replay takes no longer than this in all, and no line longer than a fraction of a second.
const LONGEST: Duration = Duration::from_secs(4);
const SLOWEST: Duration = Duration::from_millis(200);
/// kopia fills its data blobs to about this size.
const BLOB: u64 = 20_000_000;

type Lines = Vec<(From, String)>;

/// The pause after each of so many lines.
pub fn pace(lines: usize) -> Duration {
    (LONGEST / lines.max(1) as u32).min(SLOWEST)
}

/// Whether a sample has backed up a path, so that a snapshot of it can be played.
pub fn knows(listing: &crate::listing::Listing, path: &str) -> bool {
    let fold = |t: &str| t.trim_end_matches(['\\', '/']).to_lowercase();
    let path = fold(path);
    listing.keys().iter().any(|key| {
        let root = fold(key.split_once(':').map_or("", |(_, root)| root));
        path.strip_prefix(root.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
    })
}

fn values<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    let in_one_piece = args.iter().filter_map(|a| a.strip_prefix(flag)?.strip_prefix('='));
    args.windows(2).filter(|w| w[0] == flag).map(|w| w[1].as_str()).chain(in_one_piece).collect()
}

/// The words of a command that belong to no flag, after its first ones.
fn words(args: &[String], skip: usize) -> Vec<&str> {
    const ALONE: [&str; 5] = ["--delete", "--commit", "--full", "--add", "--remove"];
    let (mut out, mut i) = (vec![], skip);
    while let Some(a) = args.get(i) {
        if a.starts_with('-') {
            i += if a.contains('=') || ALONE.contains(&a.as_str()) { 1 } else { 2 };
        } else {
            out.push(a.as_str());
            i += 1;
        }
    }
    out
}

/// As kopia writes sizes: `72 B`, `8.5 KB`, `1 KB`.
pub fn bytes(n: f64) -> String {
    let (mut n, mut unit) = (n, 0);
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    while n >= 1000.0 && unit < UNITS.len() - 1 {
        n /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{} B", n as u64);
    }
    format!("{} {}", format!("{n:.1}").trim_end_matches('0').trim_end_matches('.'), UNITS[unit])
}

/// The same with one place after the point in any case.
fn bytes_exactly(n: f64) -> String {
    let text = bytes(n);
    match text.split_once(' ') {
        Some((number, unit)) if unit != "B" && !number.contains('.') => format!("{number}.0 {unit}"),
        _ => text,
    }
}

/// A share of a whole, rounded down as whole numbers are divided.
fn part(whole: u64, i: u64, of: u64) -> u64 {
    whole * i / of
}

struct Sample<'a> {
    index: &'a Index,
    out: Lines,
}

impl Sample<'_> {
    fn say(&mut self, text: impl Into<String>) {
        self.out.push((From::Output, text.into()));
    }

    fn note(&mut self, text: impl Into<String>) {
        self.out.push((From::Errors, text.into()));
    }

    fn source_of(&self, snapshot: usize) -> &str {
        let first = &self.index.snapshots.first;
        let source = first.partition_point(|f| *f as usize <= snapshot) - 1;
        &self.index.sources[source].key
    }

    fn time_of(&self, snapshot: usize) -> String {
        times::plain(self.index.snapshots.start[snapshot]).chars().take(19).collect()
    }

    /// The snapshots of some ids, the oldest first.
    fn snapshots(&self, ids: &[&str]) -> Vec<usize> {
        let wanted: HashSet<&str> = ids.iter().copied().collect();
        let mut out: Vec<usize> = (0..self.index.snapshots.id.len()).filter(|s| wanted.contains(self.index.snapshots.id[*s].as_str())).collect();
        out.sort_by_key(|s| self.index.snapshots.start[*s]);
        out
    }

    fn remove_files(&mut self, args: &[String]) -> Result<(), Refusal> {
        let index = self.index;
        let sources = values(args, "--source");
        let reach: Vec<bool> = index.sources.iter().map(|s| sources.is_empty() || sources.contains(&s.key.as_str())).collect();
        let names: Vec<String> = values(args, "--filename").into_iter().map(unescaped).collect();
        let ids: HashSet<String> = values(args, "--object-id").into_iter().map(str::to_owned).collect();
        let objects = if ids.is_empty() { vec![] } else { IdTexts::contents(index)?.numbers(index.contents.size.len(), &ids)? };
        let mut rows: Vec<usize> = named(index, &names, &reach).into_iter().chain(with_contents(index, &objects, Some(&reach))).flat_map(|f| f.rows).collect();
        rows.sort_unstable();
        rows.dedup();
        let names = names.iter().filter_map(|n| index.names.find(n)).collect();
        let mut found = places(index, &rows, &names, &objects.iter().copied().collect())?;
        found.sort_unstable_by(|a, b| (index.snapshots.start[a.0], &a.1, a.0).cmp(&(index.snapshots.start[b.0], &b.1, b.0)));
        found.dedup();
        let mut seen = HashSet::new();
        for (snapshot, path) in found {
            if seen.insert(snapshot) {
                self.note(format!("Processing snapshot {} at {}", self.source_of(snapshot), self.time_of(snapshot)));
            }
            self.note(format!("  will remove file {path}"));
        }
        let n = seen.len();
        self.note(if args.iter().any(|a| a == "--commit") {
            format!("Fixed and committed {n} snapshots.")
        } else {
            format!("Fixed {n} snapshots, but snapshot manifests were not updated. Pass --commit to update snapshots.")
        });
        Ok(())
    }

    /// Files, folders, and bytes of what a restore names: a snapshot with a path in it, or an object.
    fn restored(&self, what: &str) -> Result<(u64, u64, u64), Refusal> {
        let index = self.index;
        let (first, path) = what.split_once('/').unwrap_or((what, ""));
        let of_folder = |folder: u32| -> Result<_, Refusal> {
            if folder == NONE {
                return Ok((0, 0, 0));
            }
            let s = Summaries::new(index)?.of(folder)?;
            Ok((s.files.max(0) as u64, s.dirs.max(0) as u64, s.size.max(0) as u64))
        };
        if let Some(snapshot) = index.snapshots.id.iter().position(|id| id == first) {
            let root = index.snapshots.root[snapshot];
            let names: Vec<&str> = path.split('/').filter(|n| !n.is_empty()).collect();
            if names.is_empty() || root == NONE {
                return of_folder(root);
            }
            return match Finder::new(index)?.find(&[root], &names, false)?.first() {
                Some(Some(Held::Folder { folder, .. })) => of_folder(*folder),
                Some(Some(Held::File { object, .. })) => Ok((1, 0, index.contents.size.get(*object as usize))),
                _ => Ok((0, 0, 0)),
            };
        }
        let wanted = HashSet::from([first.to_owned()]);
        if let Some(object) = IdTexts::contents(index)?.numbers(index.contents.size.len(), &wanted)?.first() {
            return Ok((1, 0, index.contents.size.get(*object as usize)));
        }
        match IdTexts::folders(index)?.numbers(index.history()?.len(), &wanted)?.first() {
            Some(folder) => of_folder(*folder),
            None => Ok((0, 0, 0)),
        }
    }

    /// Files and bytes at or below a path in the newest snapshots.
    fn below(&self, path: &str) -> Result<(u64, u64), Refusal> {
        let filter = Filter { latest_only: true, ..Filter::default() };
        let sum = total(self.index, &Scope::path(self.index, path), &Test::new(self.index, &filter), Per::Source, &AtomicBool::new(false))?;
        Ok((sum.files, sum.size))
    }

    /// Stored bytes and the number of snapshots.
    fn stored(&self) -> (u64, u64) {
        (self.index.contents.packed.iter().map(|p| u64::from(*p)).sum(), self.index.snapshots.id.len() as u64)
    }

    /// As many full blobs as the data needs, and the small ones every repository has beside them.
    fn blob_stats(&mut self) {
        let (stored, snapshots) = self.stored();
        let blobs = stored.div_ceil(BLOB).max(1);
        let small = [(4, 18), (20, 430), (snapshots.max(10), 2_000), (blobs / 14 + 1, 70_000), (1, 320_000), ((blobs / 36).max(1), 6_000_000)];
        let all: Vec<(u64, u64)> = small.into_iter().chain([(blobs, stored / blobs)]).collect();
        let (count, sum) = all.iter().fold((0, 0), |s, b| (s.0 + b.0, s.1 + b.0 * b.1));
        self.say(format!("Count: {count}"));
        self.say(format!("Total: {}", bytes(sum as f64)));
        self.say(format!("Average: {}", bytes((sum / count) as f64)));
        self.say("Histogram:");
        self.say("");
        let mut low = 0;
        for high in (1..=8).map(|e| 10u64.pow(e)) {
            let here = all.iter().filter(|b| (low..high).contains(&b.1)).fold((0, 0), |s, b| (s.0 + b.0, s.1 + b.0 * b.1));
            self.say(format!("{:9} between {} and {} (total {})", here.0, bytes(low as f64), bytes(high as f64), bytes(here.1 as f64)));
            low = high;
        }
    }

    fn play(&mut self, args: &[String]) -> Result<(), Refusal> {
        let word = |i: usize| args.get(i).map_or("", String::as_str);
        let has = |flag: &str| args.iter().any(|a| a == flag);
        match (word(0), word(1)) {
            ("snapshot", "delete") => {
                let verb = if has("--delete") { "Deleting" } else { "Would delete" };
                for s in self.snapshots(&words(args, 2)) {
                    self.say(format!("{verb} snapshot {} of {} at {}", self.index.snapshots.id[s], self.source_of(s), self.time_of(s)));
                }
                if !has("--delete") {
                    self.say("Pass --delete to actually delete the snapshots.");
                }
            }
            ("snapshot", "fix") => self.remove_files(args)?,
            ("maintenance", "run") => {
                let mode = if has("--full") { "full" } else { "quick" };
                self.note(format!("Running {mode} maintenance..."));
                for step in [
                    "Looking for active contents...",
                    "Looking for unreferenced contents...",
                    "Rewriting contents from short packs...",
                    "Looking for unreferenced blobs...",
                    "Compacting indexes...",
                ] {
                    self.note(step);
                }
                self.note(format!("Finished {mode} maintenance."));
            }
            ("restore", _) => {
                let words = words(args, 1);
                let (files, folders, size) = self.restored(words.first().unwrap_or(&""))?;
                self.note(format!("Restoring to local filesystem ({}) with parallelism=8...", words.get(1).unwrap_or(&"")));
                let whole = bytes_exactly(size as f64);
                for i in 1..=4 {
                    self.note(format!("Processed {} ({}) of {files} ({whole}).", part(files, i, 4), bytes_exactly(size as f64 * i as f64 / 4.0)));
                }
                self.note(format!("Restored {files} files, {folders} directories and 0 symbolic links ({whole})."));
            }
            ("snapshot", "pin") => {
                let mut ids = words(args, 2);
                // The last word is the pin's name
                ids.pop();
                let done = if has("--remove") { "Removed pin from" } else { "Pinned" };
                for s in self.snapshots(&ids) {
                    self.say(format!("{done} snapshot {} of {}", self.index.snapshots.id[s], self.source_of(s)));
                }
            }
            ("snapshot", "create") => {
                let path = words(args, 2).first().copied().unwrap_or_default();
                let (files, size) = self.below(path)?;
                self.note(format!("Snapshotting {path} ..."));
                self.note(format!(" * 0 hashing, {files} hashed ({}), 0 cached (0 B), uploaded 0 B, estimating...", bytes(size as f64)));
                self.note("Created snapshot.");
            }
            ("snapshot", "estimate") => {
                let (files, size) = self.below(words(args, 2).first().copied().unwrap_or_default())?;
                self.note("Analyzing . ...");
                self.say(format!("Snapshot includes {files} file(s), total size {}", bytes(size as f64)));
                self.say("Snapshot excludes no files.");
                self.say("Snapshot excludes no directories.");
            }
            ("snapshot", "verify") => {
                let (stored, snapshots) = self.stored();
                let percent: f64 = args.iter().find_map(|a| a.strip_prefix("--verify-files-percent=")?.parse().ok()).unwrap_or(0.0);
                let blobs = (stored / BLOB).max(1) + snapshots * 2;
                let objects = (snapshots * 40).max(blobs * 3);
                let files = (objects as f64 * percent / 100.0) as u64;
                let read = stored as f64 * percent / 100.0;
                self.note("Listing blobs...");
                for n in (10_000..blobs).step_by(10_000) {
                    self.note(format!("  {n} blobs..."));
                }
                self.note(format!("Listed {blobs} blobs."));
                for i in 0..3 {
                    let third = i as f64 / 3.0;
                    self.note(format!("Processed {} objects ({}). Read {} files ({}).", part(objects, i, 3), bytes(stored as f64 * third), part(files, i, 3), bytes(read * third)));
                }
                self.note(format!("Finished processing {objects} objects ({}). Read {files} files ({}).", bytes(stored as f64), bytes(read)));
            }
            ("blob", "stats") => self.blob_stats(),
            ("policy", what) => self.say(format!("Policy {}: done.", if what.is_empty() { "write" } else { what })),
            _ => self.say(format!("kopia {}: done.", args.iter().take(3).cloned().collect::<Vec<_>>().join(" "))),
        }
        Ok(())
    }
}

/// A file name as it was before kopia's wildcards in it were escaped.
fn unescaped(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut letters = pattern.chars();
    while let Some(c) = letters.next() {
        out.push(if c == '\\' { letters.next().unwrap_or(c) } else { c });
    }
    out
}

/// Every line of one command. `with_note`: the last one says that nothing was changed.
pub fn lines(index: &Index, args: &[String], with_note: bool) -> Result<Lines, Refusal> {
    let mut sample = Sample { index, out: vec![] };
    sample.play(args)?;
    if with_note {
        sample.note("Demo: nothing was changed.");
    }
    tracing::info!("played for sample data: kopia {}", args.iter().take(3).cloned().collect::<Vec<_>>().join(" "));
    Ok(sample.out)
}
