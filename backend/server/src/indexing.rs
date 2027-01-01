//! One index run. It is a process of its own, so that it can go on when the server ends, and so that all the memory it
//! needed is gone when it is done. Everything it reads comes from kopia, by commands and requests that only read.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use kopialens_index::Error as IndexError;
use kopialens_index::gather::{AllSizes, Gathered, Part, Sizes, pieces, time};
use kopialens_index::grow::{Base, Grown, Stored, Taken, assemble};
use kopialens_index::source::PathRules;
use kopialens_index::store::{Store, tidy};
use kopialens_index::table::Key;
use kopialens_index::versions;
use kopialens_index::writing::Writing;
use kopialens_state::{now, variable};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::kopia::Kopia;
use crate::listing::{Listing, Listings};
use crate::own::Own;
use crate::programs::Finder;
use crate::reporting::Reporter;
use crate::repos::{Repo, Repos};
use crate::temporary::{self, Failed, Temporary, Wish};
use crate::{coexist, index_copies, logging, run, web};

/// Folder objects per command, where no server can be used.
const PER_CALL: usize = 800;
/// Folder objects one thread takes from a level at a time.
const PER_TURN: usize = 64;
/// Objects kopia can't read that one command may step over before the rest is given up.
const MOST_SKIPS: usize = 50;
/// Seconds between two looks at a repository that can't be reached.
const FIRST_WAIT: u64 = 15;
const LONGEST_WAIT: u64 = 300;
/// Index files read by one command. A nightly run meets some hundred new ones.
const FILES_PER_CALL: usize = 100;
/// From this share of a repository's index files on, the list of all sizes is quicker than reading the new ones.
const MANY: u64 = 4;
/// Seconds back in which index files are looked through once more. A snapshot that was still being taken when an
/// earlier run saw them had put its contents there, though nobody asked for those yet.
const RECENT: [f64; 2] = [26.0 * 3600.0, 8.0 * 86_400.0];
/// Deeper than any real folder.
const DEEPEST: usize = 512;
/// How often what was read is saved on the way.
const SAVE_EVERY: Duration = Duration::from_secs(15 * 60);
/// Fewer folder objects than this are read again rather than saved.
const WORTH_SAVING: usize = 2000;
/// Where a run that couldn't finish leaves what it has.
pub const UNFINISHED: &str = "unfinished";
/// How often kopia's server may end during one run before separate commands take over.
const MOST_SERVERS: usize = 4;
/// How often a run that lacks the repository's password looks whether somebody has typed it since.
const LOOK_FOR_PASSWORD: Duration = Duration::from_secs(10);
/// How often one object is asked for when the connection to kopia's server breaks.
const MOST_TRIES: u64 = 6;
/// For this long nobody asks again whether the repository is there.
const SURE_FOR: Duration = Duration::from_secs(3);

/// Why a run ended early.
#[derive(Debug)]
pub enum Ended {
    /// Somebody asked it to stop.
    Stopped,
    /// The repository stayed out of reach.
    GaveUp(String),
    /// Reading the current index failed.
    Damaged(String),
    Failed(String),
}

impl From<IndexError> for Ended {
    fn from(e: IndexError) -> Self {
        if e.is_damage() { Ended::Damaged(e.to_string()) } else { Ended::Failed(e.to_string()) }
    }
}

/// The folder objects that were asked for, as far as they were read.
enum Read {
    /// All of them. These ones kopia couldn't give.
    All(Vec<u32>),
    /// It is time to save.
    SoFar,
}

type Done<T> = Result<T, Ended>;

/// How folder objects are read: through one kopia that stays open, or by a command for every batch where that can't be.
struct Way {
    server: RwLock<Option<Arc<Temporary>>>,
    /// Servers started so far.
    started: AtomicUsize,
    /// No server could be started for want of the password. With the time somebody looked for it last.
    lacks_password: AtomicBool,
    asked: Mutex<Instant>,
    /// Requests, and commands, side by side.
    requests: usize,
    commands: usize,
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
    /// When the repository was there for the last time. Only one thread at a time finds that out.
    seen: Mutex<Option<Instant>>,
    reporter: Arc<Reporter>,
    /// The key of the index, and whether what is written is encrypted with it.
    key: Option<Key>,
    is_encrypted: bool,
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
        let mut seen = locked(&self.seen);
        if seen.is_some_and(|at| at.elapsed() < SURE_FOR) {
            return Ok(false);
        }
        let is_there = || self.kopia.read(&self.repo, &["repository", "status", "--json"]).is_ok_and(|r| r.rc == 0);
        if is_there() {
            *seen = Some(Instant::now());
            return Ok(false);
        }
        let limit = Duration::from_secs(self.own.settings.count("index_wait_unreachable", 1800).max(60) as u64);
        let (begun, mut pause) = (Instant::now(), FIRST_WAIT);
        tracing::warn!("the repository can't be reached: waiting for it");
        self.reporter.waits(Some(now()));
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
                self.reporter.waits(None);
                *seen = Some(Instant::now());
                return Ok(true);
            }
            pause = (pause * 2).min(LONGEST_WAIT);
        }
    }

    /// The content of objects, each handed over with its place in the list. One kopia can't read comes as an error with
    /// kopia's words; it is never taken for an empty one.
    fn objects(&self, ids: &[String], mut each: impl FnMut(usize, Result<&str, String>)) -> Done<()> {
        let (mut at, mut tries) = (0, 0);
        while let Some(id) = ids.get(at) {
            self.check()?;
            let Some(server) = self.server() else { break };
            match server.client.text(&format!("/api/v1/objects/{id}")) {
                Ok(text) => each(at, Ok(&text)),
                // kopia knows of no such object, and wouldn't a second time
                Err(e @ web::Error::Refused(404, _)) => each(at, Err(e.to_string())),
                Err(_) if self.has_ended(&server) || self.was_away()? => continue,
                // A connection that broke says nothing about the object. A server that was just ended still seems to run
                // for a moment.
                Err(web::Error::Transport(_) | web::Error::Unreadable(_)) if tries < MOST_TRIES => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(100 * tries));
                    continue;
                }
                Err(e) => each(at, Err(e.to_string())),
            }
            (at, tries) = (at + 1, 0);
        }
        let (split, whole): (Vec<usize>, Vec<usize>) = (at..ids.len()).partition(|i| ids[*i].starts_with('I'));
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

    fn server(&self) -> Option<Arc<Temporary>> {
        let now = self.way.server.read().unwrap_or_else(PoisonError::into_inner).clone();
        if now.is_none() && self.way.lacks_password.load(Ordering::Acquire) { self.with_new_password() } else { now }
    }

    /// A server after all, if somebody has typed the password since the run began.
    fn with_new_password(&self) -> Option<Arc<Temporary>> {
        let mut asked = self.way.asked.try_lock().ok()?;
        if asked.elapsed() < LOOK_FOR_PASSWORD {
            return None;
        }
        *asked = Instant::now();
        temporary::saved_password(&coexist::connection_file(&self.repo))?;
        let (server, lacks_password) = serve(&self.repo, self.way.requests, &self.reporter);
        self.way.lacks_password.store(lacks_password, Ordering::Release);
        if server.is_some() {
            tracing::info!("the password is there now: going on through one kopia that stays open");
        }
        self.way.server.write().unwrap_or_else(PoisonError::into_inner).clone_from(&server);
        server
    }

    /// Whether this server is over: somebody ended it, or it crashed. Another one stands in its place then, or none, and
    /// commands do the rest.
    fn has_ended(&self, server: &Arc<Temporary>) -> bool {
        if !server.is_over() {
            return false;
        }
        let mut now = self.way.server.write().unwrap_or_else(PoisonError::into_inner);
        if now.as_ref().is_some_and(|n| Arc::ptr_eq(n, server)) {
            *now = None;
            if self.way.started.fetch_add(1, Ordering::Relaxed) < MOST_SERVERS {
                tracing::warn!("kopia's server ended in the middle of the run: starting another one");
                *now = serve(&self.repo, self.way.requests, &self.reporter).0;
            } else {
                say_slow(&self.reporter, "server", "kopia's server ended several times");
            }
        }
        true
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
        if self.server().is_some() { self.way.requests } else { self.way.commands }
    }

    /// Reads all of these folder objects, whatever they list that isn't known yet, and so on down.
    fn tree(&self, g: &mut Gathered, base: Option<&Base>, mut level: Vec<u32>) -> Done<Read> {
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
        let begun = Instant::now();
        let is_time_to_save = || begun.elapsed() > SAVE_EVERY;
        while !level.is_empty() {
            if is_time_to_save() {
                return Ok(Read::SoFar);
            }
            depth += 1;
            if depth > DEEPEST {
                return Err(Ended::Failed(format!("folders lie deeper than {DEEPEST} levels")));
            }
            let ids: Vec<String> = level.iter().map(|f| g.folder_text(*f)).collect();
            let turn = if self.server().is_some() { PER_TURN } else { PER_CALL };
            let (next, read) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let shared = Mutex::new((&mut *g, &mut queued, Vec::<u32>::new(), &mut unread));
            let ended: Mutex<Option<Ended>> = Mutex::new(None);
            std::thread::scope(|threads| {
                for _ in 0..self.at_once().min(level.len().div_ceil(turn)) {
                    threads.spawn(|| {
                        while locked(&ended).is_none() && !is_time_to_save() {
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
                            self.reporter.folders(depth, level.len(), sum, to - from);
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
            if next.into_inner() < level.len() {
                return Ok(Read::SoFar);
            }
            level = shared.into_inner().unwrap_or_else(PoisonError::into_inner).2;
        }
        Ok(Read::All(unread))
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

    /// The pieces of some split objects, each with its place. Those with a single list are asked for together, since every
    /// question can be a start of kopia.
    fn lists_of(&self, ids: &[String], some: &[usize]) -> Done<Vec<(usize, Option<Vec<String>>)>> {
        if let [one] = some
            && split_levels(&ids[*one]) > 1
        {
            return Ok(vec![(*one, self.pieces_of(&ids[*one])?)]);
        }
        let tops: Vec<String> = some.iter().map(|i| ids[*i][1..].to_owned()).collect();
        let mut out = vec![];
        self.objects(&tops, |n, text| {
            let list = match text.and_then(|t| pieces(t).map_err(|e| e.to_string())) {
                Ok(more) => Some(std::iter::once(tops[n].clone()).chain(more).collect()),
                Err(why) => {
                    tracing::warn!("the pieces of {} couldn't be read: {why}", ids[some[n]]);
                    None
                }
            };
            out.push((some[n], list));
        })?;
        Ok(out)
    }

    /// Lists the pieces of every split object that is new, and of those whose list couldn't be read before.
    fn split_objects(&self, g: &mut Gathered, base: Option<&Base>) -> Done<()> {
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
        let (deep, plain): (Vec<usize>, Vec<usize>) = (0..ids.len()).partition(|i| split_levels(&ids[*i]) > 1);
        let turns: Vec<&[usize]> = plain.chunks(if self.server().is_some() { PER_TURN } else { PER_CALL }).chain(deep.chunks(1)).collect();
        let (next, read, lists) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(vec![None; ids.len()]));
        let ended: Mutex<Option<Ended>> = Mutex::new(None);
        std::thread::scope(|threads| {
            for _ in 0..self.at_once().min(turns.len()) {
                threads.spawn(|| {
                    while locked(&ended).is_none() {
                        let Some(some) = turns.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                        match self.lists_of(&ids, some) {
                            Ok(found) => {
                                let mut lists = locked(&lists);
                                found.into_iter().for_each(|(i, list)| lists[i] = list);
                            }
                            Err(e) => {
                                locked(&ended).get_or_insert(e);
                            }
                        }
                        self.reporter.pieces(ids.len(), read.fetch_add(some.len(), Ordering::Relaxed) + some.len());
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

    /// Reads the sizes that stand in these index files.
    fn inspect(&self, files: &[&IndexFile], sizes: &mut Sizes) -> Done<()> {
        let batches: Vec<&[&IndexFile]> = files.chunks(FILES_PER_CALL).collect();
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
            reply.out.lines().for_each(|line| sizes.take_record(line));
        }
        self.check()
    }

    /// The stored sizes of everything new. kopia writes them into index files of its own with every backup, so only the
    /// ones no run has read yet are read, and the list of the whole repository only when that isn't enough. `all`: that
    /// list, if it was read already. Returns the names of all index files there are now.
    fn sizes(&self, g: &Gathered, base: Option<&Base>, again: &(Vec<u32>, Vec<u32>), known: &HashSet<String>, all: Option<AllSizes>) -> Done<(Stored, Vec<String>)> {
        let reply = self.ask(&["index", "list", "--json"])?;
        let files: Vec<IndexFile> = if reply.rc == 0 { serde_json::from_str(&reply.out).unwrap_or_default() } else { vec![] };
        let mut sizes = Sizes::of(g, base);
        sizes.ask_again(&again.0, &again.1);
        if let Some(all) = &all {
            sizes.take(all);
        }
        let bytes = |files: &[&IndexFile]| files.iter().map(|f| f.length).sum::<u64>();
        let whole: u64 = files.iter().map(|f| f.length).sum();
        let (mut looked, started): (HashSet<&str>, f64) = (HashSet::new(), now());
        let new = (!known.is_empty()).then_some(None);
        for span in new.into_iter().chain(RECENT.map(Some)) {
            if span.is_some() && sizes.missing() == 0 {
                break;
            }
            let is_wanted = |f: &&IndexFile| match span {
                None => !known.contains(&f.id),
                Some(span) => time(&f.timestamp).is_none_or(|t| started - t as f64 / 1e9 < span),
            };
            let some: Vec<&IndexFile> = files.iter().filter(|f| !looked.contains(f.id.as_str())).filter(is_wanted).collect();
            if bytes(&some) * MANY >= whole {
                break;
            }
            looked.extend(some.iter().map(|f| f.id.as_str()));
            self.inspect(&some, &mut sizes)?;
        }
        if sizes.missing() > 0 && all.is_none() {
            tracing::info!("{} stored sizes are still needed after {} index files: reading the whole list", sizes.missing(), looked.len());
            self.whole_list(|id, size| sizes.set(id, size))?;
        }
        if sizes.missing() > 0 {
            tracing::warn!("{} stored sizes aren't in kopia's list; they count as nothing until a later run finds them", sizes.missing());
        }
        let stored = Stored { of_content: sizes.of_content, of_folder: sizes.of_folder };
        Ok((stored, files.into_iter().map(|f| f.id).collect()))
    }

    /// kopia's list of every content with its stored size.
    fn whole_list(&self, mut each: impl FnMut(&str, u64)) -> Done<()> {
        let failed = |e: std::io::Error| Ended::Failed(format!("kopia couldn't be started: {e}"));
        let (program, args) = self.repo.start.split_first().ok_or_else(|| Ended::Failed("kopia was not found".into()))?;
        let args: Vec<String> = args.iter().cloned().chain(["content", "list", "-l", "--no-progress"].map(str::to_owned)).collect();
        let mut kopia = run::command(program, &args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
        let out = kopia.stdout.take().ok_or_else(|| Ended::Failed("kopia says nothing".into()))?;
        let (mut lines, mut line, mut count) = (BufReader::with_capacity(1 << 20, out), String::new(), 0u64);
        while lines.read_line(&mut line).is_ok_and(|n| n > 0) {
            let mut words = line.split_ascii_whitespace();
            let id = words.next().unwrap_or_default();
            // The place in its pack and the size stand together, as "9020304+1016"
            let size = words.find_map(|w| w.split_once('+').filter(|(a, _)| a.bytes().all(|b| b.is_ascii_digit())).and_then(|(_, b)| b.parse().ok()));
            if let Some(size) = size {
                each(id, size);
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

    fn open(&self, folder: &Path) -> Done<Option<Store>> {
        match Store::open(folder, self.key.clone()) {
            Ok(store) => Ok(Some(store)),
            Err(IndexError::NoIndex) => Ok(None),
            // Encryption was started over while this index was still being written: its key is gone for good
            Err(IndexError::Locked) if !self.own.vault.is_set_up() => {
                tracing::warn!("the index is encrypted, but no encryption is set up any more: it is made again");
                versions::set_aside(folder);
                Ok(None)
            }
            Err(IndexError::Format { found, expected }) if found < expected => {
                tracing::warn!("the index has an older format ({found}) and is made again");
                Ok(None)
            }
            Err(e @ IndexError::Format { .. }) => {
                Err(Ended::Failed(format!("{e}: it was written by a newer KopiaLens, so it stays as it is. Update KopiaLens, or make the whole index again")))
            }
            Err(e) => Err(e.into()),
        }
    }

    fn writing_key(&self) -> Option<&Key> {
        self.key.as_ref().filter(|_| self.is_encrypted)
    }

    /// Saves what was read as an index of its own, where everything that wasn't read yet is noted as missing.
    fn put_aside(&self, base: Option<Base>, g: Gathered, taken: &[Taken], is_from_scratch: bool) -> Done<()> {
        let stored = Stored { of_content: vec![], of_folder: vec![] };
        let folder = self.folder.join(UNFINISHED);
        let done = assemble(base, None, g, taken.to_vec(), stored, &self.rules(), Writing::begin(&folder, self.writing_key())?)?;
        let folders = done.grown.folders;
        done.publish(json!({"version": 2, "is_from_scratch": is_from_scratch}))?;
        tidy(&folder);
        tracing::info!("saved what was read so far: {folders} folders");
        Ok(())
    }

    fn rules(&self) -> HashMap<String, PathRules> {
        self.repos.list().rules.clone()
    }

    fn forget_unfinished(&self) {
        let folder = self.folder.join(UNFINISHED);
        if folder.exists()
            && let Err(e) = std::fs::remove_dir_all(&folder)
        {
            tracing::warn!("{} couldn't be removed: {e}", folder.display());
        }
    }

    /// What an earlier run read before it was ended, if this one can go on from there.
    fn unfinished(&self, is_from_scratch: bool) -> Option<Store> {
        let store = Store::open(&self.folder.join(UNFINISHED), self.key.clone()).ok()?;
        if is_from_scratch && store.manifest.made_from["is_from_scratch"] != true {
            return None;
        }
        tracing::info!("going on from where an earlier run was ended");
        Some(store)
    }

    /// Makes the next index and puts it in the place of the current one.
    pub fn index(&self, is_from_scratch: bool, keep: usize) -> Done<Grown> {
        self.reporter.phase("tree sync");
        // Kept for the server, so that it needn't ask kopia for the same
        let listing = Listings::kept(&self.own.data, self.own.vault.clone()).read_marked(&self.kopia, &self.repo).map_err(|e| Ended::Failed(e.sentence()))?;
        // Only somebody who asks for the whole index again gives up one that a newer version wrote
        if is_from_scratch && matches!(Store::open(&self.folder, self.key.clone()), Err(IndexError::Format { found, expected }) if found > expected) {
            tracing::warn!("the index of a newer KopiaLens is set aside");
            versions::set_aside(&self.folder);
        }
        let current = self.open(&self.folder)?;
        if let Some(store) = &current
            && listing.sources.is_empty()
            && !store.sources()?.is_empty()
        {
            return Err(Ended::Failed("kopia lists no snapshots, although the index holds some. The repository is most likely out of reach, so the index stays as it is.".into()));
        }
        self.reporter.listing(&listing, current.as_ref().map(Store::snapshots).transpose()?.map(|s| s.id).unwrap_or_default());
        let mut known_files = HashSet::new();
        let (mut base, mut before) = match (self.unfinished(is_from_scratch), current) {
            (Some(unfinished), current) => (Some(Base::open(unfinished)?), current),
            (None, current) if is_from_scratch => (None, current),
            (None, Some(current)) => {
                let files = current.manifest.made_from["index_files"].as_array().into_iter().flatten();
                known_files = files.filter_map(|f| f.as_str().map(str::to_owned)).collect();
                (Some(Base::open(current)?), None)
            }
            (None, None) => (None, None),
        };
        std::thread::scope(|threads| {
            // Most sizes will be needed, and kopia's list of them takes about as long as reading the folders
            let all = known_files.is_empty().then(|| {
                threads.spawn(|| {
                    let mut all = AllSizes::default();
                    self.whole_list(|id, size| all.add(id, size)).map(|()| all)
                })
            });
            let (mut g, taken) = loop {
                let (mut g, taken, asked) = self.begin(&listing, base.as_ref())?;
                let read = self.tree(&mut g, base.as_ref(), asked);
                let is_worth_it = g.read.len() >= WORTH_SAVING;
                match read {
                    Ok(Read::All(unread)) => {
                        if !unread.is_empty() {
                            let names: Vec<String> = unread.iter().take(5).map(|f| g.folder_text(*f)).collect();
                            self.reporter.unread(unread.len(), names);
                            tracing::warn!("{} folder object(s) couldn't be read: the index is incomplete below them", unread.len());
                        }
                        break (g, taken);
                    }
                    Ok(Read::SoFar) => {
                        // The dates come from the current index as long as this one isn't whole
                        before = match before.take() {
                            Some(b) => Some(b),
                            None => self.open(&self.folder)?,
                        };
                        self.put_aside(base.take(), g, &taken, is_from_scratch)?;
                        base = self.open(&self.folder.join(UNFINISHED))?.map(Base::open).transpose()?;
                    }
                    Err(e) => {
                        if is_worth_it {
                            self.reporter.phase("writing");
                            self.put_aside(base.take(), g, &taken, is_from_scratch)?;
                        }
                        return Err(e);
                    }
                }
            };
            let rest = || -> Done<(Stored, Vec<String>)> {
                self.split_objects(&mut g, base.as_ref())?;
                self.reporter.phase("maps");
                let again = base.as_ref().map(|b| b.without_size(&mut g)).transpose()?.unwrap_or_default();
                // In the usual night these are few, and kopia doesn't know them: nothing is read for them alone
                let again = if known_files.is_empty() { again } else { Default::default() };
                let all = all.map(|t| t.join().unwrap_or_else(|_| Err(Ended::Failed("reading the stored sizes broke off".into())))).transpose()?;
                let found = self.sizes(&g, base.as_ref(), &again, &known_files, all)?;
                self.check()?;
                Ok(found)
            };
            let (stored, files) = match rest() {
                Ok(found) => found,
                Err(e) => {
                    if g.read.len() >= WORTH_SAVING {
                        self.reporter.phase("writing");
                        self.put_aside(base.take(), g, &taken, is_from_scratch)?;
                    }
                    return Err(e);
                }
            };
            self.reporter.phase("rebuilding sources");
            // From here on it takes seconds, so a stop comes too late
            let writing = Writing::begin(&self.folder, self.writing_key())?;
            let done = assemble(base.take(), before.take(), g, taken, stored, &self.rules(), writing)?;
            self.reporter.phase("writing");
            if keep > 0 {
                versions::keep(&self.folder)?;
            }
            let grown = done.grown.clone();
            let manifest = done.publish(json!({"version": 2, "index_files": files}))?;
            versions::trim(&self.folder, keep);
            self.forget_unfinished();
            tracing::info!(
                "published version {}: {} files, {} folders, {} entries; {} folders dropped, {} earlier dates kept",
                manifest.generation,
                grown.rows,
                grown.folders,
                grown.entries,
                grown.dropped,
                grown.earlier
            );
            Ok(grown)
        })
    }

    /// The snapshots of a listing, and the folder objects to begin with: their roots, and those kopia couldn't give before.
    fn begin(&self, listing: &Listing, base: Option<&Base>) -> Done<(Gathered, Vec<Taken>, Vec<u32>)> {
        let mut g = match base {
            Some(b) => Gathered::new(b.store.manifest.letters.clone(), b.width()),
            None => Gathered::new(vec![], 0),
        };
        let (mut taken, mut asked) = (vec![], vec![]);
        for (source, snapshots) in &listing.sources {
            for s in snapshots {
                let root = s.root.as_deref().filter(|r| !r.is_empty()).map(|r| g.folder(r)).transpose()?;
                asked.extend(root);
                taken.push(Taken { source: source.clone(), id: s.id.clone(), start: s.started.unwrap_or(0), root });
            }
        }
        for unread in base.iter().flat_map(|b| &b.unread) {
            asked.push(g.folder(&unread.id)?);
        }
        asked.sort_unstable();
        asked.dedup();
        Ok((g, taken, asked))
    }
}

/// One of kopia's index files, as `kopia index list` shows it.
#[derive(Deserialize)]
struct IndexFile {
    id: String,
    length: u64,
    #[serde(default)]
    timestamp: String,
}

/// Requests side by side: `wished` in the settings, or what this computer can take.
fn server_threads(wished: usize) -> usize {
    if wished > 0 { wished.min(32) } else { std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(4, 16) }
}

/// `--index <repository> [--full]`, with the data folder in the environment. The key of an encrypted index comes as one
/// line of text. Ends with one line of JSON that says how it went, which is also left in a file: whoever started this
/// may be gone by then.
pub fn main(args: &[String]) -> ExitCode {
    let Some((id, data)) = args.first().zip(std::env::var_os("KOPIALENS_DATA_DIR")) else {
        eprintln!("--index <repository> [--full], with KOPIALENS_DATA_DIR set");
        return ExitCode::from(2);
    };
    let (data, is_full) = (PathBuf::from(data), args.iter().any(|a| a == "--full"));
    // Reading and unpacking waits for kopia most of the time; the rest should leave the computer usable
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).max(2);
    let _ = rayon::ThreadPoolBuilder::new().num_threads(threads).build_global();
    let own = Own::new(&data);
    if variable("KOPIALENS_KEY_STDIN").is_some() {
        let mut key = String::new();
        let _ = std::io::stdin().read_line(&mut key);
        own.vault.adopt(key.trim());
    }
    let vault = own.vault.clone();
    logging::write_run(&own, &log_file(&data, id), id, is_full);
    let trigger = variable("KOPIALENS_INDEX_TRIGGER").unwrap_or_else(|| "manual".into());
    let reporter = Reporter::begin(&data, id, &trigger, is_full);
    let mut summary = json!({"repo": id, "ok": true, "full": is_full, "stages": {}, "errors": {}, "skipped": [], "by": 2});
    if own.vault.covers_index() && own.vault.key().is_none() {
        tracing::error!("the index is encrypted and locked: no key is there, so nothing is indexed");
        summary["ok"] = json!(false);
        summary["skipped"] = json!(true);
        summary["reason"] = json!(LOCKED);
    } else {
        work(id, &data, own, is_full, &reporter, &mut summary);
    }
    let (seconds, more) = reporter.end(&mut summary);
    for (name, value) in [("elapsed", json!(seconds)), ("pid", json!(std::process::id())), ("finished", json!(now())), ("trigger", json!(trigger))] {
        summary[name] = value;
    }
    reporter.record(&data, &summary, &more);
    vault.write_json(&result_file(&data, id), &summary);
    println!("{summary}");
    if summary["ok"] == true { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

pub const LOCKED: &str = "the index is encrypted and locked - unlock KopiaLens to run the index";

pub fn log_file(data: &Path, repo: &str) -> PathBuf {
    data.join("logs").join("indexing").join(format!("index_worker_repo{repo}.log"))
}

pub fn result_file(data: &Path, repo: &str) -> PathBuf {
    data.join(format!("index_result_repo{repo}.json"))
}

/// Its presence asks a run to save what it has and to end.
pub fn stop_file(data: &Path, repo: &str) -> PathBuf {
    data.join(format!("index_stop_repo{repo}.flag"))
}

fn work(id: &str, data: &Path, own: Own, is_from_scratch: bool, reporter: &Arc<Reporter>, summary: &mut Value) {
    let begun = Instant::now();
    tracing::info!("stage: index");
    let done = prepared(id, data, own, reporter).and_then(|run| {
        let keep = run.own.settings.count("index_keep_versions", 1).min(3);
        let copy = index_copies::place(&run.own, id);
        let mut is_from_scratch = is_from_scratch;
        let mut tried = 0;
        let grown = loop {
            // Only a file that can't be read back is damage; anything else would come again
            let is_damaged = |folder: &Path| folder.join("manifest.json").exists() && !versions::is_readable(folder, run.key.clone());
            match run.index(is_from_scratch, keep) {
                Err(Ended::Damaged(why)) if tried < 3 && is_damaged(&run.folder.join(UNFINISHED)) => {
                    tried += 1;
                    tracing::warn!("what an earlier run had saved is damaged ({why}) and is read again");
                    run.forget_unfinished();
                }
                Err(Ended::Damaged(why)) if tried < 3 && is_damaged(&run.folder) => {
                    tried += 1;
                    match versions::recover(&run.folder, copy.as_deref()).map_err(|e| Ended::Failed(e.to_string()))? {
                        Some(from) => index_copies::note_recovery(&run.own, id, &why, &from),
                        None => {
                            tracing::error!("the index is damaged ({why}) and there is nothing to go back to: it is made again from kopia");
                            versions::set_aside(&run.folder);
                            is_from_scratch = true;
                        }
                    }
                }
                other => break other?,
            }
        };
        if copy.is_some() {
            let copied = index_copies::sync(&run.own, &run.repo);
            if copied["ok"] == false {
                summary["backup_copy"] = copied["error"].clone();
            }
        }
        Ok(grown)
    });
    let seconds = (begun.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    match done {
        Ok(grown) => {
            summary["stages"]["index"] = json!(seconds);
            reporter.outcome(&grown);
        }
        Err(e) => {
            summary["ok"] = json!(false);
            match e {
                Ended::Stopped => {
                    tracing::info!("stopped on request; what was read is saved");
                    summary["stopped"] = json!(true);
                    summary["reason"] = json!("stopped - the next run continues from here");
                }
                Ended::GaveUp(why) => {
                    tracing::warn!("gave up waiting for the repository; what was read is saved");
                    summary["errors"]["index"] = json!(format!("{why} - progress is saved; the next run continues from here"));
                }
                Ended::Damaged(why) | Ended::Failed(why) => {
                    tracing::error!("the index run failed: {why}");
                    summary["errors"]["index"] = json!(why.chars().take(500).collect::<String>());
                }
            }
        }
    }
}

/// Tells that the run goes by separate commands from here on, and why.
fn say_slow(reporter: &Reporter, kind: &str, why: &str) {
    tracing::warn!("reading by separate kopia commands, which takes many times as long: {why}");
    reporter.slow(json!({"why": kind, "said": why}));
}

/// A kopia server for reading, and whether only the password is missing. Without one the repository is read by commands.
fn serve(repo: &Repo, at_once: usize, reporter: &Reporter) -> (Option<Arc<Temporary>>, bool) {
    /// One that fails sooner than this gets a second chance.
    const SOON: Duration = Duration::from_secs(60);
    let wish = Wish { name: temporary::FOR_READING, only_reads: true, shares_cache: true, at_once, password: None };
    let begun = Instant::now();
    let mut answer = Temporary::start(repo, &wish);
    if matches!(answer, Err(Failed::Said(_))) && begun.elapsed() < SOON {
        std::thread::sleep(Duration::from_secs(2));
        answer = Temporary::start(repo, &wish);
    }
    match answer {
        Ok(server) => {
            reporter.slow(Value::Null);
            (Some(Arc::new(server)), false)
        }
        Err(Failed::NeedsPassword) => {
            say_slow(reporter, "password", "no saved password was found that opens the repository");
            (None, true)
        }
        Err(Failed::Said(why)) => {
            say_slow(reporter, "server", &why);
            (None, false)
        }
    }
}

fn prepared(id: &str, data: &Path, own: Own, reporter: &Arc<Reporter>) -> Done<Run> {
    let repos = Arc::new(Repos::new(&own.config, own.backups.clone()));
    let kopia = Kopia::new(data, Arc::new(Finder::default()), own.settings.clone());
    let mut repo = repos.list().get(id).cloned().ok_or_else(|| Ended::Failed(format!("unknown repository {id}")))?;
    repo.start = kopia.start(&repo).map_err(|e| Ended::Failed(e.sentence()))?;
    let wished = own.settings.count("index_kopia_parallel", 0);
    let requests = server_threads(wished);
    let (server, lacks_password) = serve(&repo, requests, reporter);
    let way = Way {
        server: RwLock::new(server),
        started: AtomicUsize::new(1),
        lacks_password: AtomicBool::new(lacks_password),
        asked: Mutex::new(Instant::now()),
        requests,
        commands: if wished > 0 { wished.min(16) } else { 4 },
    };
    let key = own.vault.key().map(Key);
    Ok(Run {
        is_encrypted: own.vault.covers_index(),
        key,
        folder: data.join("engine").join(format!("repo{id}")),
        stop: stop_file(data, id),
        own,
        repo,
        repos,
        kopia,
        way,
        is_stopped: AtomicBool::new(false),
        looked: Mutex::new(Instant::now()),
        seen: Mutex::default(),
        reporter: reporter.clone(),
    })
}
