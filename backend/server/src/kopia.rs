//! kopia: what it answered, and the commands KopiaLens shows for it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;

use crate::refusal::Refusal;
use crate::repos::Repo;

/// Shown in the commands of sample repositories instead of a real file.
const SAMPLE_CONFIG: &str = if cfg!(windows) { r"C:\Users\demo\AppData\Roaming\kopia\repository.config" } else { "/home/demo/.config/kopia/repository.config" };
/// Snapshot ids per command.
const IDS_PER_COMMAND: usize = 200;
/// A command line no longer than this can be pasted into any terminal.
const LINE: usize = 8000;
const OPERATORS: &str = "&|<>^()";

#[derive(Deserialize, Clone)]
pub struct Reply {
    #[serde(default)]
    pub rc: i32,
    #[serde(default)]
    pub out: String,
    #[serde(default)]
    pub err: String,
}

/// Recorded answers by command.
type Answers = HashMap<Vec<String>, Reply>;

/// Runs kopia, or plays it for the sample repositories from their recorded answers.
pub struct Kopia {
    data: PathBuf,
    samples: Mutex<HashMap<String, Arc<Answers>>>,
}

/// Where kopia keeps its connections when nobody says otherwise.
fn usual_folder() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let folder = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".config")))
    };
    folder.map(|f| f.join("kopia"))
}

/// What a connection's file says about the connection itself. The file also holds credentials, which are left alone.
#[derive(Clone, Debug, Default)]
pub struct Connection {
    pub is_read_only: bool,
    /// It goes through a kopia server, which gives out less than the storage itself.
    pub is_through_server: bool,
    /// That server's address.
    pub server: String,
}

impl Kopia {
    /// Of a repository without kopia behind it, or whose file can't be read, nothing is known.
    pub fn connection(&self, repo: &Repo) -> Connection {
        let file = repo.config_file.as_deref().filter(|f| !f.is_empty()).map(PathBuf::from).or_else(|| Some(usual_folder()?.join("repository.config")));
        let Some(file) = file.filter(|_| !repo.demo && repo.kind == "kopia") else { return Connection::default() };
        let all = std::fs::read(file).ok().and_then(|t| kopialens_state::document::read_json(&t)).unwrap_or_default();
        Connection {
            is_read_only: all["readonly"] == true,
            is_through_server: all["apiServer"].is_object(),
            server: all["apiServer"]["url"].as_str().unwrap_or_default().to_owned(),
        }
    }

    pub fn new(data: &Path) -> Self {
        Kopia { data: data.to_path_buf(), samples: Mutex::default() }
    }

    /// The answer to a command that only reads.
    pub fn read(&self, repo: &Repo, args: &[&str]) -> Result<Reply, Refusal> {
        if !repo.demo {
            return Err(Refusal::NotOurs);
        }
        let answers = self.sample(&repo.id)?;
        let key: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        Ok(answers.get(&key).cloned().unwrap_or(Reply { rc: 1, out: String::new(), err: "Not available in the demo.".into() }))
    }

    fn sample(&self, repo: &str) -> Result<Arc<Answers>, Refusal> {
        let mut samples = self.samples.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = samples.get(repo) {
            return Ok(known.clone());
        }
        let path = self.data.join(format!("demo_replies_repo{repo}.json"));
        let text = std::fs::read(&path).map_err(|_| Refusal::NotOurs)?;
        let raw: HashMap<String, Reply> = serde_json::from_slice(&text).map_err(|_| Refusal::NotOurs)?;
        let answers: Arc<Answers> = Arc::new(raw.into_iter().filter_map(|(k, v)| Some((serde_json::from_str(&k).ok()?, v))).collect());
        samples.insert(repo.to_owned(), Arc::clone(&answers));
        Ok(answers)
    }
}

/// The start of every command for a repository.
fn base(repo: &Repo) -> Result<Vec<String>, Refusal> {
    if !repo.demo {
        return Err(Refusal::NotOurs);
    }
    Ok(vec!["kopia".into(), "--config-file".into(), SAMPLE_CONFIG.into()])
}

/// Deletes whole snapshots, one command each, or as many as fit in a few.
pub fn delete_snapshots(repo: &Repo, ids: &[String], together: bool) -> Result<Vec<Vec<String>>, Refusal> {
    let mut start = base(repo)?;
    start.extend(["snapshot".into(), "delete".into()]);
    Ok(ids.chunks(if together { IDS_PER_COMMAND } else { 1 }).map(|some| start.iter().chain(some).cloned().chain(["--delete".to_owned()]).collect()).collect())
}

pub fn diff(repo: &Repo, a: &str, b: &str) -> Result<Vec<String>, Refusal> {
    let mut out = base(repo)?;
    out.extend(["diff".into(), a.into(), b.into()]);
    Ok(out)
}

/// The end of a policy command: a target, or `None` for the global policy.
fn for_target(target: Option<&str>) -> Result<String, Refusal> {
    match target {
        None => Ok("--global".into()),
        Some(t) if t.is_empty() || t.contains(['\n', '\r']) => Err(Refusal::bad("invalid target")),
        Some(t) => Ok(t.to_owned()),
    }
}

/// Changes a policy's exclusion rules.
pub fn set_rules(repo: &Repo, target: Option<&str>, add: &[String], remove: &[String]) -> Result<Vec<String>, Refusal> {
    let mut out = base(repo)?;
    out.extend(["policy".into(), "set".into(), for_target(target)?]);
    out.extend(remove.iter().flat_map(|r| ["--remove-ignore".to_owned(), r.clone()]));
    out.extend(add.iter().flat_map(|r| ["--add-ignore".to_owned(), r.clone()]));
    Ok(out)
}

/// Deletes a whole policy, never snapshots.
pub fn delete_policy(repo: &Repo, target: Option<&str>) -> Result<Vec<String>, Refusal> {
    let mut out = base(repo)?;
    out.extend(["policy".into(), "delete".into(), for_target(target)?]);
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Match {
    Content,
    Name,
}

impl Match {
    pub fn flag(self) -> &'static str {
        match self {
            Match::Content => "--object-id",
            Match::Name => "--filename",
        }
    }
}

/// kopia matches file names with wildcards on every system, so those characters are escaped.
fn as_pattern(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Takes contents or file names out of all snapshots of some sources (all when `None`), in as many commands
/// as short lines need.
pub fn remove_files(repo: &Repo, by: Match, items: &[String], sources: Option<&[String]>, commit: bool) -> Result<Vec<Vec<String>>, Refusal> {
    let mut start = base(repo)?;
    start.extend(["snapshot", "fix", "remove-files"].map(String::from));
    let mut end: Vec<String> = sources.unwrap_or_default().iter().flat_map(|s| ["--source".to_owned(), s.clone()]).collect();
    if commit {
        end.push("--commit".into());
    }
    let length = |a: &str| batch_length(a).unwrap_or(a.chars().count());
    let fixed: usize = start.iter().chain(&end).map(|a| length(a) + 1).sum::<usize>() + 16;
    let room = LINE.saturating_sub(fixed).max(2000);

    let (mut out, mut line, mut used): (Vec<Vec<String>>, Vec<String>, usize) = (vec![], vec![], 0);
    let mut finish = |line: &mut Vec<String>| {
        if !line.is_empty() {
            out.push(start.iter().cloned().chain(line.drain(..)).chain(end.iter().cloned()).collect());
        }
    };
    for item in items {
        let item = if by == Match::Name { as_pattern(item) } else { item.clone() };
        let more = by.flag().len() + 1 + length(&item) + 1;
        if !line.is_empty() && used + more > room {
            finish(&mut line);
            used = 0;
        }
        line.extend([by.flag().to_owned(), item]);
        used += more;
    }
    finish(&mut line);
    Ok(out)
}

/// How long an argument gets in a batch file, where quotes, backslashes, and `%` need doubling. `None`: a
/// batch file can't carry it.
fn batch_length(a: &str) -> Option<usize> {
    if a.contains(['\n', '\r']) {
        return None;
    }
    let percents = a.matches('%').count();
    if !a.is_empty() && !a.contains([' ', '\t', '"']) && !a.contains(|c| OPERATORS.contains(c)) {
        return Some(a.chars().count() + percents);
    }
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        let times = if c == '"' { 2 * slashes + 1 } else { slashes };
        quoted.extend(std::iter::repeat_n('\\', times));
        quoted.push(c);
        slashes = 0;
    }
    quoted.extend(std::iter::repeat_n('\\', 2 * slashes));
    quoted.push('"');
    let (mut inside, mut carets) = (false, 0);
    for c in quoted.chars() {
        if c == '"' {
            inside = !inside;
        } else if !inside && OPERATORS.contains(c) {
            carets += 1;
        }
    }
    Some(quoted.chars().count() + carets + percents)
}

/// How a command begins that is only shown: with the plain name, as kopia's own guide writes it.
pub fn for_screen(repo: &Repo) -> Vec<String> {
    let connection = if repo.demo { Some(SAMPLE_CONFIG.to_owned()) } else { repo.config_file.clone().filter(|f| !f.is_empty()) };
    ["kopia".to_owned()].into_iter().chain(connection.into_iter().flat_map(|c| ["--config-file".to_owned(), c])).collect()
}

/// Commands as they can be pasted, one per line.
pub fn as_text(commands: &[Vec<String>]) -> String {
    let word = |a: &String| if a.is_empty() || a.contains(' ') { format!("\"{a}\"") } else { a.clone() };
    commands.iter().map(|c| c.iter().map(word).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}
