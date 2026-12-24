//! One index run. It is a process of its own, so that it can go on when the server ends, and so that all the memory it
//! needed is gone when it is done. Everything it reads comes from kopia, by commands and requests that only read.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kopialens_index::Error as IndexError;
use kopialens_index::gather::{Gathered, Part, Sizes, pieces};
use kopialens_index::grow::{Base, Grown, Stored, Taken, assemble};
use kopialens_index::store::{Store, save};
use kopialens_index::table::Key;
use serde::Deserialize;
use serde_json::json;

use crate::kopia::Kopia;
use crate::listing::Listings;
use crate::own::Own;
use crate::programs::Finder;
use crate::repos::{Repo, Repos};
use crate::run;
use crate::temporary::{Failed, Temporary, Wish};

/// What it calls itself towards kopia.
const NAME: &str = "kopialens-read";
/// Folder objects per command, where no server can be used.
const PER_CALL: usize = 800;
/// Folder objects one thread takes from a level at a time.
const PER_TURN: usize = 64;
/// Objects kopia can't read that one command may step over before the rest is given up.
const MOST_SKIPS: usize = 50;
/// Seconds between two looks at a repository that can't be reached.
const FIRST_WAIT: u64 = 15;
const LONGEST_WAIT: u64 = 300;
/// Index files read by one command.
const FILES_PER_CALL: usize = 25;
/// From this share of a repository's index files on, the list of all sizes is quicker than reading the new ones.
const MANY: u64 = 4;
/// Deeper than any real folder.
const DEEPEST: usize = 512;

/// Why a run ended early.
#[derive(Debug)]
pub enum Ended {
    /// Somebody asked it to stop.
    Stopped,
    /// The repository stayed out of reach.
    GaveUp(String),
    Failed(String),
}

impl From<IndexError> for Ended {
    fn from(e: IndexError) -> Self {
        Ended::Failed(e.to_string())
    }
}

type Done<T> = Result<T, Ended>;

/// How folder objects are read.
enum Way {
    /// One kopia that stays open.
    Server(Box<Temporary>),
    /// A command for every batch, this many side by side.
    Commands(usize),
}

pub struct Run {
    own: Own,
    repo: Repo,
    repos: Arc<Repos>,
    kopia: Kopia,
    way: Way,
    /// Where the index lies.
    folder: PathBuf,
    /// Its presence asks the run to stop.
    stop: PathBuf,
    is_stopped: AtomicBool,
    looked: Mutex<Instant>,
    /// Only one thread finds out whether the repository is there.
    away: Mutex<()>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn split_levels(id: &str) -> usize {
    id.bytes().take_while(|b| *b == b'I').count()
}

impl Run {
    fn is_stopped(&self) -> bool {
        const EVERY: Duration = Duration::from_millis(500);
        if let Ok(mut looked) = self.looked.try_lock()
            && looked.elapsed() > EVERY
        {
            *looked = Instant::now();
            if self.stop.exists() {
                self.is_stopped.store(true, Ordering::Release);
            }
        }
        self.is_stopped.load(Ordering::Acquire)
    }

    fn check(&self) -> Done<()> {
        if self.is_stopped() { Err(Ended::Stopped) } else { Ok(()) }
    }

    /// After a failure that may not be the object's own fault: waits while the repository can't be reached. `true`: it
    /// was away and is back, so the same thing is worth asking for again.
    fn was_away(&self) -> Done<bool> {
        let _turn = locked(&self.away);
        let is_there = || self.kopia.read(&self.repo, &["repository", "status", "--json"]).is_ok_and(|r| r.rc == 0);
        if is_there() {
            return Ok(false);
        }
        let limit = Duration::from_secs(self.own.settings.count("index_wait_unreachable", 1800).max(60) as u64);
        let (begun, mut pause) = (Instant::now(), FIRST_WAIT);
        tracing::warn!("the repository can't be reached: waiting for it");
        loop {
            if begun.elapsed() >= limit {
                return Err(Ended::GaveUp(format!("the repository couldn't be reached for {} min", begun.elapsed().as_secs() / 60)));
            }
            let until = Instant::now() + Duration::from_secs(pause);
            while Instant::now() < until {
                self.check()?;
                std::thread::sleep(Duration::from_millis(500));
            }
            if is_there() {
                tracing::info!("the repository is back after {} s", begun.elapsed().as_secs());
                return Ok(true);
            }
            pause = (pause * 2).min(LONGEST_WAIT);
        }
    }

    /// The content of objects, each handed over with its place in the list. One kopia can't read comes as an error with
    /// kopia's words; it is never taken for an empty one.
    fn objects(&self, ids: &[String], mut each: impl FnMut(usize, Result<&str, String>)) -> Done<()> {
        match &self.way {
            Way::Server(server) => {
                for (i, id) in ids.iter().enumerate() {
                    self.check()?;
                    let mut answer = server.client.text(&format!("/api/v1/objects/{id}"));
                    while answer.is_err() && self.was_away()? {
                        answer = server.client.text(&format!("/api/v1/objects/{id}"));
                    }
                    each(i, answer.as_deref().map_err(ToString::to_string));
                }
                Ok(())
            }
            Way::Commands(_) => {
                let (split, whole): (Vec<usize>, Vec<usize>) = (0..ids.len()).partition(|i| ids[*i].starts_with('I'));
                for i in split {
                    self.check()?;
                    let mut reply = self.ask(&["show", &ids[i]])?;
                    while reply.rc != 0 && self.was_away()? {
                        reply = self.ask(&["show", &ids[i]])?;
                    }
                    each(i, if reply.rc == 0 { Ok(&reply.out) } else { Err(reply.err.trim().chars().take(200).collect()) });
                }
                whole.chunks(PER_CALL).try_for_each(|some| self.batch(ids, some, &mut each))
            }
        }
    }

    fn ask(&self, args: &[&str]) -> Done<crate::kopia::Reply> {
        self.kopia.read(&self.repo, args).map_err(|e| Ended::Failed(e.sentence()))
    }

    /// One `content show` for many objects. The answer holds no ids: a line's place says whose it is. kopia stops at the
    /// first object it can't read, so what is behind it is asked for again.
    fn batch(&self, ids: &[String], some: &[usize], each: &mut impl FnMut(usize, Result<&str, String>)) -> Done<()> {
        let (mut open, mut skips, mut is_sure) = (some, 0, false);
        while !open.is_empty() {
            self.check()?;
            let args: Vec<&str> = ["content", "show"].into_iter().chain(open.iter().map(|i| ids[*i].as_str())).collect();
            let reply = self.ask(&args)?;
            let mut answered = 0;
            for line in reply.out.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()).take(open.len()) {
                each(open[answered], Ok(line));
                answered += 1;
            }
            if answered == open.len() {
                break;
            }
            if answered == 0 && !is_sure {
                if self.was_away()? {
                    continue;
                }
                is_sure = true;
            }
            let why: String = reply.err.trim().chars().take(200).collect();
            each(open[answered], Err(why.clone()));
            open = &open[answered + 1..];
            skips += 1;
            if skips >= MOST_SKIPS {
                open.iter().for_each(|i| each(*i, Err(why.clone())));
                break;
            }
        }
        Ok(())
    }

    fn at_once(&self) -> usize {
        match &self.way {
            Way::Server(_) => server_threads(),
            Way::Commands(n) => *n,
        }
    }

    /// Reads all of these folder objects, whatever they list that isn't known yet, and so on down.
    fn tree(&self, g: &mut Gathered, base: Option<&Base>, mut level: Vec<u32>, tell: &(impl Fn(Step) + Sync)) -> Done<Vec<u32>> {
        let mut queued: Vec<bool> = vec![];
        let is_new = |g: &Gathered, queued: &mut Vec<bool>, f: u32| {
            if queued.len() <= f as usize {
                queued.resize(f as usize + 1, false);
            }
            !std::mem::replace(&mut queued[f as usize], true) && !g.is_read(f) && !base.is_some_and(|b| b.has_folder(g, f))
        };
        level.retain(|f| is_new(g, &mut queued, *f));
        let mut unread = vec![];
        let mut depth = 0;
        while !level.is_empty() {
            depth += 1;
            if depth > DEEPEST {
                return Err(Ended::Failed(format!("folders lie deeper than {DEEPEST} levels")));
            }
            let ids: Vec<String> = level.iter().map(|f| g.folder_text(*f)).collect();
            let turn = if matches!(self.way, Way::Server(_)) { PER_TURN } else { PER_CALL };
            let (next, read) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let shared = Mutex::new((&mut *g, &mut queued, Vec::<u32>::new(), &mut unread));
            let ended: Mutex<Option<Ended>> = Mutex::new(None);
            std::thread::scope(|threads| {
                for _ in 0..self.at_once().min(level.len().div_ceil(turn)) {
                    threads.spawn(|| {
                        while locked(&ended).is_none() {
                            let from = next.fetch_add(turn, Ordering::Relaxed);
                            if from >= level.len() {
                                break;
                            }
                            let to = (from + turn).min(level.len());
                            let (mut part, mut good, mut bad) = (Part::default(), vec![], vec![]);
                            let done = self.objects(&ids[from..to], |i, answer| {
                                let read = answer.and_then(|text| part.read(text.trim_end()).map_err(|e| e.to_string()));
                                match read {
                                    Ok(()) => good.push(level[from + i]),
                                    Err(why) => bad.push((level[from + i], why)),
                                }
                            });
                            let mut all = locked(&shared);
                            let (g, queued, below, unread) = &mut *all;
                            let mut found = vec![];
                            let taken = g.take(&good, &part, |f| found.push(f));
                            below.extend(found.into_iter().filter(|f| is_new(g, queued, *f)));
                            for (folder, why) in bad {
                                tracing::warn!("kopia couldn't read the folder object {}: {why}. It stays unread, and the next run asks again", g.folder_text(folder));
                                unread.push(folder);
                            }
                            drop(all);
                            let sum = read.fetch_add(to - from, Ordering::Relaxed) + to - from;
                            tell(Step::Folders { level: depth, of: level.len(), read: sum });
                            if let Err(e) = done.and(taken.map_err(Ended::from)) {
                                locked(&ended).get_or_insert(e);
                            }
                        }
                    });
                }
            });
            if let Some(e) = ended.into_inner().unwrap_or_else(PoisonError::into_inner) {
                return Err(e);
            }
            level = shared.into_inner().unwrap_or_else(PoisonError::into_inner).2;
        }
        Ok(unread)
    }

    /// The pieces of a split object: the content that lists them first, then those, through as many lists as there are.
    fn pieces_of(&self, id: &str) -> Done<Option<Vec<String>>> {
        let levels = split_levels(id);
        let top = &id[levels..];
        let mut out = vec![top.to_owned()];
        for level in 0..levels {
            let mut found = None;
            self.objects(&[format!("{}{top}", "I".repeat(level))], |_, text| found = Some(text.and_then(|t| pieces(t).map_err(|e| e.to_string()))))?;
            match found {
                Some(Ok(more)) => out.extend(more),
                other => {
                    tracing::warn!("the pieces of {id} couldn't be read: {}", other.and_then(Result::err).unwrap_or_default());
                    return Ok(None);
                }
            }
        }
        Ok(Some(out))
    }

    /// Lists the pieces of every split object that is new, and of those whose list couldn't be read before.
    fn split_objects(&self, g: &mut Gathered, base: Option<&Base>, tell: &(impl Fn(Step) + Sync)) -> Done<()> {
        let mut wanted: Vec<(bool, u32)> = vec![];
        for n in 0..g.contents.len() as u32 {
            if g.is_split(&g.contents.ids, n) && !base.is_some_and(|b| b.has_content(g, n)) {
                wanted.push((false, n));
            }
        }
        wanted.extend(g.read.iter().filter(|f| g.is_split(&g.folders.ids, **f)).map(|f| (true, *f)));
        for (is_folder, id) in base.map(Base::without_pieces).transpose()?.unwrap_or_default() {
            wanted.push((is_folder, if is_folder { g.folder(&id)? } else { g.content(&id)? }));
        }
        let ids: Vec<String> = wanted.iter().map(|(is_folder, n)| if *is_folder { g.folder_text(*n) } else { g.content_text(*n) }).collect();
        let (next, read, lists) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(vec![None; ids.len()]));
        let ended: Mutex<Option<Ended>> = Mutex::new(None);
        std::thread::scope(|threads| {
            for _ in 0..self.at_once().min(ids.len()) {
                threads.spawn(|| {
                    while locked(&ended).is_none() {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(id) = ids.get(i) else { break };
                        match self.pieces_of(id) {
                            Ok(list) => locked(&lists)[i] = list,
                            Err(e) => {
                                locked(&ended).get_or_insert(e);
                            }
                        }
                        tell(Step::Pieces { of: ids.len(), read: read.fetch_add(1, Ordering::Relaxed) + 1 });
                    }
                });
            }
        });
        if let Some(e) = ended.into_inner().unwrap_or_else(PoisonError::into_inner) {
            return Err(e);
        }
        for ((is_folder, n), list) in wanted.into_iter().zip(lists.into_inner().unwrap_or_else(PoisonError::into_inner)) {
            if let Some(list) = list {
                g.take_pieces(is_folder, n, &list)?;
            }
        }
        Ok(())
    }

    /// The stored sizes of everything new. kopia writes them into index files of its own with every backup, so only the
    /// ones no run has read yet are read, and the list of the whole repository only when that isn't enough. Returns the
    /// names of all index files there are now.
    fn sizes(&self, g: &Gathered, known_files: &HashSet<String>) -> Done<(Stored, Vec<String>)> {
        #[derive(Deserialize)]
        struct IndexFile {
            id: String,
            length: u64,
        }
        let reply = self.ask(&["index", "list", "--json"])?;
        let files: Vec<IndexFile> = if reply.rc == 0 { serde_json::from_str(&reply.out).unwrap_or_default() } else { vec![] };
        let mut sizes = Sizes::of(g);
        let new: Vec<&IndexFile> = files.iter().filter(|f| !known_files.contains(&f.id)).collect();
        let bytes = |files: &[&IndexFile]| files.iter().map(|f| f.length).sum::<u64>();
        let all: Vec<&IndexFile> = files.iter().collect();
        let is_little = !known_files.is_empty() && bytes(&new) * MANY < bytes(&all);
        if is_little && !new.is_empty() {
            let batches: Vec<&[&IndexFile]> = new.chunks(FILES_PER_CALL).collect();
            let (next, replies) = (AtomicUsize::new(0), Mutex::new(vec![]));
            std::thread::scope(|threads| {
                for _ in 0..batches.len().min(8) {
                    threads.spawn(|| {
                        while let Some(some) = batches.get(next.fetch_add(1, Ordering::Relaxed)) {
                            let args: Vec<&str> = ["index", "inspect"].into_iter().chain(some.iter().map(|f| f.id.as_str())).collect();
                            let reply = self.ask(&args);
                            locked(&replies).push(reply);
                        }
                    });
                }
            });
            for reply in replies.into_inner().unwrap_or_else(PoisonError::into_inner) {
                let reply = reply?;
                if reply.rc != 0 {
                    tracing::warn!("kopia couldn't read some index files: {}", reply.err.trim().chars().take(200).collect::<String>());
                }
                for line in reply.out.lines() {
                    // Date, time, and zone, the index file, the content, whether it was made or deleted, ..., its size
                    let mut words = line.split_ascii_whitespace();
                    if let (Some(id), Some(size)) = (words.nth(4), words.last().and_then(|w| w.parse().ok())) {
                        sizes.set(id, size);
                    }
                }
            }
        }
        self.check()?;
        let missing = sizes.missing();
        if missing > 0 {
            tracing::info!("{missing} stored size(s) are still needed after {} new index file(s): reading the whole list", if is_little { new.len() } else { 0 });
            self.all_sizes(&mut sizes)?;
            if sizes.missing() > 0 {
                tracing::warn!("{} stored size(s) aren't in kopia's list; they count as nothing until a later run finds them", sizes.missing());
            }
        }
        let stored = Stored { of_content: sizes.of_content, of_folder: sizes.of_folder };
        Ok((stored, files.into_iter().map(|f| f.id).collect()))
    }

    fn all_sizes(&self, sizes: &mut Sizes) -> Done<()> {
        let failed = |e: std::io::Error| Ended::Failed(format!("kopia couldn't be started: {e}"));
        let (program, args) = self.repo.start.split_first().ok_or_else(|| Ended::Failed("kopia was not found".into()))?;
        let args: Vec<String> = args.iter().cloned().chain(["content", "list", "-l", "--no-progress"].map(str::to_owned)).collect();
        let mut kopia = run::command(program, &args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
        let (mut lines, mut line, mut count) =
            (BufReader::with_capacity(1 << 20, kopia.stdout.take().ok_or_else(|| Ended::Failed("kopia says nothing".into()))?), String::new(), 0u64);
        while lines.read_line(&mut line).is_ok_and(|n| n > 0) {
            let id = line.split_ascii_whitespace().next().unwrap_or_default();
            // The place in its pack and the size stand together, as "9020304+1016"
            let size =
                line.split_ascii_whitespace().skip(1).find_map(|w| w.split_once('+').filter(|(a, _)| a.bytes().all(|b| b.is_ascii_digit())).and_then(|(_, b)| b.parse().ok()));
            if let Some(size) = size {
                sizes.set(id, size);
                count += 1;
            }
            line.clear();
            if count % 65_536 == 0 && self.is_stopped() {
                let _ = kopia.kill();
                break;
            }
        }
        let status = kopia.wait().map_err(failed)?;
        self.check()?;
        if !status.success() || count == 0 {
            return Err(Ended::Failed("kopia's list of stored sizes came back empty or cut short".into()));
        }
        Ok(())
    }

    /// Makes the next index and puts it in the place of the current one.
    pub fn index(&self, is_from_scratch: bool, key: Option<&Key>, tell: &(impl Fn(Step) + Sync)) -> Done<Grown> {
        tell(Step::Phase("tree sync"));
        let listing = Listings::default().read(&self.kopia, &self.repo).map_err(|e| Ended::Failed(e.sentence()))?;
        let current = match Store::open(&self.folder, key.cloned()) {
            Ok(store) => Some(store),
            Err(IndexError::NoIndex | IndexError::Format { .. }) => None,
            Err(e) => return Err(e.into()),
        };
        if let Some(store) = &current
            && listing.sources.is_empty()
            && !store.sources()?.is_empty()
        {
            return Err(Ended::Failed("kopia lists no snapshots, although the index holds some. The repository is most likely out of reach, so the index stays as it is.".into()));
        }
        let known_files: HashSet<String> = match &current {
            Some(s) if !is_from_scratch => s.manifest.made_from["index_files"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_owned)).collect(),
            _ => HashSet::new(),
        };
        let (base, before) = if is_from_scratch { (None, current) } else { (current.map(Base::open).transpose()?, None) };
        let mut g = match &base {
            Some(b) => Gathered::new(b.store.manifest.letters.clone(), b.width()),
            None => Gathered::new(vec![], 0),
        };
        let (mut taken, mut roots) = (vec![], vec![]);
        for (source, snapshots) in &listing.sources {
            for s in snapshots {
                let root = s.root.as_deref().filter(|r| !r.is_empty()).map(|r| g.folder(r)).transpose()?;
                roots.extend(root);
                taken.push(Taken { source: source.clone(), id: s.id.clone(), start: s.started.unwrap_or(0), root });
            }
        }
        if let Some(b) = &base {
            for (_, id) in &b.unread {
                roots.push(g.folder(id)?);
            }
        }
        roots.sort_unstable();
        roots.dedup();
        let unread = self.tree(&mut g, base.as_ref(), roots, tell)?;
        if !unread.is_empty() {
            tracing::warn!("{} folder object(s) couldn't be read: the index is incomplete below them", unread.len());
        }
        self.split_objects(&mut g, base.as_ref(), tell)?;
        tell(Step::Phase("maps"));
        let (stored, files) = self.sizes(&g, &known_files)?;
        self.check()?;
        tell(Step::Phase("rebuilding sources"));
        let rules: HashMap<_, _> = self.repos.list().rules.clone();
        let (facts, ready, grown) = assemble(base, before, g, taken, stored, &rules)?;
        self.check()?;
        tell(Step::Phase("writing"));
        save(&self.folder, &facts, &ready, key, json!({"version": 2, "index_files": files}))?;
        Ok(grown)
    }
}

/// What a run is doing, for whoever watches it.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    Phase(&'static str),
    Folders { level: usize, of: usize, read: usize },
    Pieces { of: usize, read: usize },
}

fn server_threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(4, 16)
}

/// `--index <repository> [--full]`, with the data folder in the environment.
pub fn main(args: &[String]) -> ExitCode {
    let Some((id, data)) = args.first().zip(std::env::var_os("KOPIALENS_DATA_DIR")) else {
        eprintln!("--index <repository> [--full], with KOPIALENS_DATA_DIR set");
        return ExitCode::from(2);
    };
    let data = PathBuf::from(data);
    match work(id, &data, args.iter().any(|a| a == "--full")) {
        Ok(grown) => {
            println!("{grown:?}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e:?}");
            ExitCode::FAILURE
        }
    }
}

fn work(id: &str, data: &Path, is_from_scratch: bool) -> Done<Grown> {
    let own = Own::new(data);
    let repos = Arc::new(Repos::new(&own.config, own.backups.clone()));
    let programs = Arc::new(Finder::default());
    let kopia = Kopia::new(data, programs, own.settings.clone());
    let mut repo = repos.list().get(id).cloned().ok_or_else(|| Ended::Failed(format!("unknown repository {id}")))?;
    repo.start = kopia.start(&repo).map_err(|e| Ended::Failed(e.sentence()))?;
    let begun = Instant::now();
    let wish = Wish { name: NAME, only_reads: true, shares_cache: true, at_once: server_threads(), password: None };
    let way = match Temporary::start(&repo, &wish) {
        Ok(server) => Way::Server(Box::new(server)),
        Err(why) => {
            let why = match why {
                Failed::NeedsPassword => "no saved password".to_owned(),
                Failed::Said(why) => why,
            };
            let at_once = own.settings.count("index_kopia_parallel", 0);
            tracing::info!("reading by separate kopia commands, as no server can be used: {why}");
            Way::Commands(if at_once > 0 { at_once.min(16) } else { 4 })
        }
    };
    let stop = data.join(format!("index_stop_repo{id}.flag"));
    let folder = data.join("engine").join(format!("repo{id}"));
    let run = Run { own, repo, repos, kopia, way, folder, stop, is_stopped: AtomicBool::new(false), looked: Mutex::new(begun), away: Mutex::default() };
    let last = Mutex::new((Instant::now(), "start"));
    let tell = |step: Step| {
        if let Step::Phase(name) = step {
            let mut last = locked(&last);
            eprintln!("{:>8.2} s  {}", last.0.elapsed().as_secs_f64(), last.1);
            *last = (Instant::now(), name);
        }
    };
    let grown = run.index(is_from_scratch, None, &tell)?;
    let last = locked(&last);
    eprintln!("{:>8.2} s  {}\n{:>8.2} s  in all", last.0.elapsed().as_secs_f64(), last.1, begun.elapsed().as_secs_f64());
    Ok(grown)
}
