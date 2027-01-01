//! Whether anything was written to a repository since kopia was asked about it. Whatever kopia saves adds a file to the
//! repository's index. So where a repository is a folder, the names of those files tell, and kopia needn't start.

use std::collections::HashMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::coexist::{connection_file, read_connection};
use crate::repos::Repo;

/// kopia goes by its own list of the index files for this long, unless its connection says longer. Until then it can still
/// answer as before a change.
const REMEMBERED: Duration = Duration::from_secs(30);
const MARGIN: Duration = Duration::from_secs(15);
/// Files this old count as seen by kopia at once, also where the storage's clock is some minutes off.
const LONG_AGO: Duration = Duration::from_secs(600);

/// What kopia was asked.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Question {
    Snapshots,
    Policies,
    NewBackups,
    Maintenance,
    Facts,
}

impl Question {
    /// Whether the answer also depends on what kopia keeps beside the index.
    fn is_about_more(self) -> bool {
        matches!(self, Question::Maintenance | Question::Facts)
    }
}

/// The repository's files at one moment.
struct Look {
    index: u64,
    whole: u64,
    /// How long until kopia has certainly seen them all, too.
    settles_in: Duration,
    /// How long ago the newest of them was written, by this computer's clock: of the index, and of all.
    index_age: Duration,
    whole_age: Duration,
}

impl Look {
    fn of(&self, question: Question) -> (u64, Duration) {
        if question.is_about_more() { (self.whole, self.whole_age) } else { (self.index, self.index_age) }
    }
}

/// Path below the repository, size, and time of change.
type Files = Vec<(String, u64, Option<SystemTime>)>;

#[derive(Default)]
pub struct Touches {
    /// The index each repository had at the last look, and since when.
    seen: Mutex<HashMap<String, (u64, Instant)>>,
    /// What a repository was like when kopia gave an answer that is still kept.
    answered: Mutex<HashMap<(String, Question), u64>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn storage(repo: &Repo) -> Option<Value> {
    let connection = read_connection(&connection_file(repo));
    (connection["storage"]["type"] == "filesystem" && !repo.demo).then_some(connection)
}

/// When a file came here. A program that copies a repository can give its files their old dates.
fn came(about: &fs::Metadata) -> Option<SystemTime> {
    about.modified().ok().max(about.created().ok())
}

fn collect(folder: &Path, below: &str, files: &mut Files) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = format!("{below}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), &format!("{name}/"), files)?;
        } else {
            let about = entry.metadata()?;
            files.push((name, about.len(), came(&about)));
        }
    }
    Ok(())
}

/// The files of kopia's index, and those it keeps beside it: when maintenance ran, and the repository's own settings.
fn files_of(root: &Path) -> std::io::Result<(Files, Files)> {
    let (mut index, mut beside) = (vec![], vec![]);
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // `n` in repositories of the older format
        let into = match () {
            () if name.starts_with(['x', 'n']) => &mut index,
            () if name.starts_with("kopia.") && !name.contains(".tmp.") => &mut beside,
            () => continue,
        };
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), &format!("{name}/"), into)?;
        } else {
            let about = entry.metadata()?;
            into.push((name, about.len(), came(&about)));
        }
    }
    index.sort_unstable();
    beside.sort_unstable();
    Ok((index, beside))
}

impl Touches {
    /// Whether a repository's files can tell.
    pub fn can_tell(&self, repo: &Repo) -> bool {
        storage(repo).is_some()
    }

    /// `None`: only kopia can tell.
    fn look(&self, repo: &Repo) -> Option<Look> {
        let connection = storage(repo)?;
        let (index, beside) = files_of(Path::new(connection["storage"]["config"]["path"].as_str()?)).ok()?;
        let newest = index.iter().filter_map(|f| f.2).max()?;
        let mut hasher = DefaultHasher::new();
        index.iter().for_each(|(name, size, _)| (name, size).hash(&mut hasher));
        let marked = hasher.finish();
        beside.hash(&mut hasher);

        let known_for = {
            let mut seen = held(&self.seen);
            let of = seen.entry(repo.id.clone()).or_insert_with(|| (marked, Instant::now()));
            if of.0 != marked {
                *of = (marked, Instant::now());
            }
            of.1.elapsed()
        };
        let wait = REMEMBERED.max(Duration::from_secs(connection["caching"]["maxListCacheDuration"].as_u64().unwrap_or(0))) + MARGIN;
        let index_age = newest.elapsed().unwrap_or_default();
        let whole_age = beside.iter().filter_map(|f| f.2).max().map_or(index_age, |t| t.elapsed().unwrap_or_default().min(index_age));
        let settles_in = if index_age > LONG_AGO.max(wait) { Duration::ZERO } else { wait.saturating_sub(known_for) };
        Some(Look { index: marked, whole: hasher.finish(), settles_in, index_age, whole_age })
    }

    /// What to keep with the answer kopia gives next. `None` where that couldn't be relied on later.
    pub fn before(&self, repo: &Repo, question: Question) -> Option<u64> {
        self.look(repo).filter(|l| l.settles_in.is_zero()).map(|l| l.of(question).0)
    }

    /// Notes what the repository was like before kopia was asked.
    pub fn keep(&self, repo: &Repo, question: Question, before: Option<u64>) {
        let (mut all, key) = (held(&self.answered), (repo.id.clone(), question));
        match before {
            Some(mark) => drop(all.insert(key, mark)),
            None => drop(all.remove(&key)),
        }
    }

    /// Whether kopia would answer what it did so many seconds ago.
    pub fn is_same(&self, repo: &Repo, question: Question, ago: f64) -> bool {
        let Some((mark, age)) = self.look(repo).map(|l| l.of(question)) else { return false };
        let before = held(&self.answered).get(&(repo.id.clone(), question)).copied();
        if let Some(before) = before {
            return before == mark;
        }
        // Nothing was noted with that answer, as after a start. But the newest file was there long before it
        let is_older = age.as_secs_f64() > ago + LONG_AGO.as_secs_f64();
        if is_older {
            self.keep(repo, question, Some(mark));
        }
        is_older
    }

    /// Waits until kopia sees what was written just now, so that it is asked once and not twice. For threads nobody waits for.
    pub fn settle(&self, repo: &Repo) {
        const TURNS: usize = 3;
        for _ in 0..TURNS {
            match self.look(repo) {
                Some(look) if !look.settles_in.is_zero() => std::thread::sleep(look.settles_in + Duration::from_millis(100)),
                _ => return,
            }
        }
    }
}
