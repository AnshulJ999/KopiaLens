//! Files a restore had begun and not finished when it ended early. kopia writes straight to the final name: it makes the
//! file as large as it will be at once, then fills it from its beginning to its end. Left there, such a file looks
//! complete, and the next restore keeps it as one that was there already. So it is taken away again.
//!
//! One that took the place of a file of the user's is only named. It can't be told for sure from a file they work on
//! themselves, such as a disk image that ends in zeros and is as large as the one in the backup.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::Shared;
use crate::fresh::{At, Reader, size_of_file};
use crate::not_restored::is_gone;
use crate::refusal::Refusal;
use crate::restoring::is_archive;

/// Some file systems only keep every second one.
const ROUNDED: Duration = Duration::from_secs(2);
/// So many bytes at the end of a file tell whether that was written. Files that are whole rarely end in as many zeros.
const END: u64 = 64;
/// The shortest number kopia adds to a name for a file it only puts in place when it is whole.
const DIGITS: usize = 5;
/// Files that are named when nobody can say whether they are whole.
const NAMED: usize = 10;

/// One command of a restore while it runs.
#[derive(Clone, Debug)]
pub struct Begun {
    from: String,
    to: PathBuf,
    /// Seconds since 1970.
    at: f64,
    /// Nothing was at the target yet, so all that is there now is new.
    was_empty: bool,
    /// Files get their names when they are whole.
    is_atomic: bool,
}

/// A file that was written to since and may lack something.
struct Found {
    path: PathBuf,
    size: u64,
    lacks_end: bool,
    /// The restore made it. Otherwise one of its name was there before.
    is_new: bool,
}

/// What became of the files that weren't finished.
#[derive(Default)]
pub struct Cleared {
    pub removed: usize,
    /// Files that took another one's place and are still there.
    pub replaced: Vec<PathBuf>,
}

/// The name a temporary file is made for.
fn made_for(name: &str) -> Option<&str> {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (name.len() - base.len() >= DIGITS && !base.is_empty()).then_some(base)
}

/// Whether nothing was written to the end of a file yet.
fn lacks_its_end(path: &Path, size: u64) -> bool {
    let end = || -> io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        let mut end = vec![0; size.min(END) as usize];
        file.seek(SeekFrom::Start(size - end.len() as u64))?;
        file.read_exact(&mut end)?;
        Ok(end)
    };
    end().is_ok_and(|end| end.iter().all(|byte| *byte == 0))
}

impl Begun {
    /// `args`: `restore <from> <to>` and its flags.
    pub fn now(args: &[String]) -> Option<Begun> {
        let (from, to) = args.get(1).zip(args.get(2))?;
        let was_empty = fs::read_dir(to).map_or_else(|_| !Path::new(to).exists(), |mut all| all.next().is_none());
        let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
        Some(Begun { from: from.clone(), to: to.into(), at, was_empty, is_atomic: args.iter().any(|a| a == "--write-files-atomically") })
    }

    pub fn as_json(&self) -> Value {
        json!({"from": self.from, "to": self.to, "at": self.at, "was_empty": self.was_empty, "is_atomic": self.is_atomic})
    }

    pub fn of(noted: &Value) -> Option<Begun> {
        Some(Begun {
            from: noted["from"].as_str()?.to_owned(),
            to: noted["to"].as_str()?.into(),
            at: noted["at"].as_f64()?,
            was_empty: noted["was_empty"] == true,
            is_atomic: noted["is_atomic"] == true,
        })
    }

    fn since(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs_f64(self.at)
    }

    /// Whether a file was written to since. Whole ones mostly have the backup's date.
    fn is_touched(&self, about: &Metadata) -> bool {
        about.is_file() && about.modified().is_ok_and(|t| t + ROUNDED >= self.since())
    }

    /// Whether a file was made since. What was there before was made earlier. Not every file system can say when a file was
    /// made, and Windows gives one that is made anew under a name it has just seen the date of the one before.
    fn is_new(&self, about: &Metadata) -> bool {
        about.created().map_or(self.was_empty, |t| t >= self.since())
    }

    /// The file at a path, if it was written to since and may be unfinished.
    fn look_at(&self, path: PathBuf, about: &Metadata) -> Option<Found> {
        if !self.is_touched(about) {
            return None;
        }
        let (size, is_new) = (about.len(), self.is_new(about));
        // With names given only to whole files, none takes another one's place before it is whole
        if !is_new && (self.is_atomic || size == 0) {
            return None;
        }
        let lacks_end = lacks_its_end(&path, size);
        let is_temporary = || self.is_atomic && path.file_name().is_some_and(|n| made_for(&n.to_string_lossy()).is_some());
        (lacks_end || is_temporary()).then_some(Found { path, size, lacks_end, is_new })
    }

    fn below_target(&self) -> Vec<Found> {
        let (mut out, mut open) = (vec![], vec![self.to.clone()]);
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                match entry.metadata() {
                    Ok(about) if about.is_dir() => open.push(entry.path()),
                    Ok(about) => out.extend(self.look_at(entry.path(), &about)),
                    Err(_) => {}
                }
            }
        }
        out
    }

    /// The single file that was to be made, or the one kopia made on the way to it.
    fn the_file(&self) -> Vec<Found> {
        let at = |path: PathBuf| fs::metadata(&path).ok().and_then(|about| self.look_at(path, &about));
        let Some((folder, name)) = self.to.parent().zip(self.to.file_name()).filter(|_| self.is_atomic) else { return at(self.to.clone()).into_iter().collect() };
        let name = name.to_string_lossy();
        let is_its = |path: &PathBuf| path.file_name().is_some_and(|n| made_for(&n.to_string_lossy()) == Some(&*name));
        fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(is_its).filter_map(at).collect()
    }

    /// Which of these the backup says were being written. `size_of`: how large the file at a path in it is.
    fn sure(&self, found: &[Found], mut size_of: impl FnMut(&[&str]) -> Result<Option<u64>, Refusal>) -> Result<Vec<PathBuf>, Refusal> {
        let mut out = vec![];
        for file in found {
            let Ok(below) = file.path.strip_prefix(&self.to) else { continue };
            let names: Vec<_> = below.iter().map(|n| n.to_string_lossy()).collect();
            let mut names: Vec<&str> = names.iter().map(|n| &**n).collect();
            // One that is just made isn't enlarged yet
            let mut is_unfinished = file.lacks_end && size_of(&names)?.is_some_and(|size| size > 0 && (file.size == size || file.size == 0 && file.is_new));
            if !is_unfinished
                && self.is_atomic
                && let Some(name) = names.last_mut()
                && let Some(base) = made_for(name)
            {
                *name = base;
                is_unfinished = size_of(&names)?.is_some_and(|size| file.size <= size);
            }
            if is_unfinished {
                out.push(file.path.clone());
            }
        }
        Ok(out)
    }
}

/// Asks the index, or kopia where there is none, which of these files were being written.
fn compared(app: &Shared, repo: &str, begun: &Begun, found: Vec<Found>) -> Result<Vec<PathBuf>, Refusal> {
    let mut names = begun.from.split('/').filter(|n| !n.is_empty()).map(str::to_owned);
    let first = names.next().unwrap_or_default();
    let start: Vec<String> = names.collect();
    // A snapshot's id, or already the one of its folder
    let roots: HashMap<String, String> = match app.listing(repo) {
        Ok(listing) => listing.keys().iter().filter_map(|k| listing.get(k)).flatten().filter_map(|s| Some((s.id.clone(), s.root.clone()?))).collect(),
        Err(_) => HashMap::new(),
    };
    let root = roots.get(&first).cloned().unwrap_or(first);
    let any_case = cfg!(windows);
    let found = std::sync::Arc::new(found);
    let by_index = {
        let (state, name, begun, start, root, found) = (app.clone(), repo.to_owned(), begun.clone(), start.clone(), root.clone(), found.clone());
        app.wait(app.ask(repo, move |index, stop| {
            let mut reader = Reader::new(&state, &name, index, stop)?;
            let root = [reader.at(&root)?];
            begun.sure(&found, |names| {
                let path: Vec<&str> = start.iter().map(String::as_str).chain(names.iter().copied()).collect();
                match reader.find(&root, &path, any_case)?.pop() {
                    Some(At::There(entry)) if !entry.is_folder() => Ok(Some(entry.size)),
                    Some(At::Unknown(why)) => Err(Refusal::failed(why)),
                    _ => Ok(None),
                }
            })
        }))
    };
    match by_index {
        Err(Refusal::Index(_)) => begun.sure(&found, |names| {
            let path: Vec<&str> = start.iter().map(String::as_str).chain(names.iter().copied()).collect();
            size_of_file(app, repo, &root, &path, any_case)
        }),
        done => done,
    }
}

/// Takes away what a command of a restore left unfinished, and finds the files it was replacing. `is_through`: it came to its
/// end, though it may have left out something. `kept`: files kopia said it left alone. An error says which files may be
/// incomplete, and why nobody can tell.
pub fn remove(app: &Shared, repo: &str, begun: &Begun, is_through: bool, kept: &HashSet<PathBuf>) -> Result<Cleared, String> {
    let (files, mut replaced) = if is_archive(&begun.to.to_string_lossy()) {
        // One that isn't whole can't be opened
        let is_cut_off = !is_through && fs::metadata(&begun.to).is_ok_and(|about| begun.is_touched(&about) && begun.is_new(&about));
        (if is_cut_off { vec![begun.to.clone()] } else { vec![] }, vec![])
    } else if begun.to.is_dir() {
        let mut found = begun.below_target();
        found.retain(|f| f.is_new || !kept.contains(&f.path));
        let replaced: HashSet<PathBuf> = found.iter().filter(|f| !f.is_new).map(|f| f.path.clone()).collect();
        let mut named: Vec<String> = found.iter().take(NAMED).map(|f| f.path.display().to_string()).collect();
        if found.len() > NAMED {
            named.push(format!("and {} more", found.len() - NAMED));
        }
        let sure = if found.is_empty() { vec![] } else { compared(app, repo, begun, found).map_err(|why| format!("{} ({})", named.join(", "), why.sentence()))? };
        sure.into_iter().partition(|path| !replaced.contains(path))
    } else if is_gone(&begun.to) {
        return Err("the destination can't be reached".into());
    } else {
        let (new, others): (Vec<_>, Vec<_>) = begun.the_file().into_iter().partition(|f| f.is_new);
        let paths = |some: Vec<Found>| some.into_iter().map(|f| f.path).collect::<Vec<_>>();
        (paths(new), if kept.is_empty() { paths(others) } else { vec![] })
    };
    replaced.sort_unstable();
    Ok(Cleared { removed: files.iter().filter(|f| fs::remove_file(f).is_ok()).count(), replaced })
}
