//! kopia: what it answered, and the commands KopiaLens shows for it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use kopialens_state::settings::Settings;
use serde::Deserialize;

use crate::coexist::{connection_file, read_connection};
use crate::programs::Finder;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::run;
use crate::touched::Touches;

/// Shown in the commands of sample repositories instead of a real file.
const SAMPLE_CONFIG: &str = if cfg!(windows) { r"C:\Users\demo\AppData\Roaming\kopia\repository.config" } else { "/home/demo/.config/kopia/repository.config" };
/// Snapshot ids per command.
const IDS_PER_COMMAND: usize = 200;
/// A command line no longer than this can be pasted into any terminal.
pub const PASTED: usize = 8000;
/// The longest that can be run directly.
pub const RUN: usize = 32000;
/// The code of an answer that took too long.
pub const LATE: i32 = -9;
pub const NOT_FOUND: &str = "kopia was not found. Install Kopia or KopiaUI, or set the path to the kopia program in Settings (see the Kopia setup section).";
/// Commands that only read, by their first words. Nothing else goes through `Kopia::read`.
const READ_ONLY: [&[&str]; 20] = [
    &["index", "list"],
    &["index", "inspect"],
    &["repository", "status"],
    &["content", "list"],
    &["content", "show"],
    &["content", "stats"],
    &["snapshot", "list"],
    &["diff"],
    &["ls"],
    &["list"],
    &["policy", "list"],
    &["policy", "show"],
    &["policy", "export"],
    &["blob", "list"],
    &["blob", "stats"],
    &["manifest", "list"],
    &["manifest", "show"],
    &["maintenance", "info"],
    &["cache", "info"],
    &["show"],
];
const OPERATORS: &str = "&|<>^()";

#[derive(Deserialize, Clone, Default)]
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
    programs: Arc<Finder>,
    settings: Arc<Settings>,
    samples: Mutex<HashMap<String, Arc<Answers>>>,
    pub touches: Touches,
    /// How often it was asked each question since somebody counted last.
    asked: Mutex<BTreeMap<String, usize>>,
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
        if repo.demo || repo.kind != "kopia" {
            return Connection::default();
        }
        let all = read_connection(&connection_file(repo));
        Connection {
            is_read_only: all["readonly"] == true,
            is_through_server: all["apiServer"].is_object(),
            server: all["apiServer"]["url"].as_str().unwrap_or_default().to_owned(),
        }
    }

    pub fn new(data: &Path, programs: Arc<Finder>, settings: Arc<Settings>) -> Self {
        Kopia { data: data.to_path_buf(), programs, settings, samples: Mutex::default(), touches: Touches::default(), asked: Mutex::default() }
    }

    /// How often it was started to answer each question, the most frequent first. The count begins anew.
    pub fn count_anew(&self) -> Vec<(String, usize)> {
        let mut all: Vec<_> = std::mem::take(&mut *self.asked.lock().unwrap_or_else(PoisonError::into_inner)).into_iter().collect();
        all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        all
    }

    /// How every command for a repository begins: the program, and the file with its connection. A repository of
    /// another kind has none, as such a command would reach kopia's usual repository instead.
    pub fn start(&self, repo: &Repo) -> Result<Vec<String>, Refusal> {
        if repo.kind != "kopia" {
            return Err(Refusal::bad(format!("repo '{}' is not a kopia repo - refusing to build a kopia command", repo.id)));
        }
        if repo.demo {
            return Ok(vec!["kopia".into(), "--config-file".into(), SAMPLE_CONFIG.into()]);
        }
        let program = self.programs.find(&self.settings).map_or_else(|| "kopia".into(), |f| f.path.display().to_string());
        let connection = repo.config_file.clone().filter(|f| !f.is_empty());
        Ok([program].into_iter().chain(connection.into_iter().flat_map(|c| ["--config-file".to_owned(), c])).collect())
    }

    /// How long one answer may take. `None`: as long as it likes.
    pub fn limit(&self) -> Option<Duration> {
        let seconds = self.settings.get("kopia_timeout").as_f64().unwrap_or(3600.0);
        (seconds > 0.0).then(|| Duration::from_secs_f64(seconds))
    }

    /// The answer to a command that only reads.
    pub fn read(&self, repo: &Repo, args: &[&str]) -> Result<Reply, Refusal> {
        self.read_within(repo, args, self.limit())
    }

    pub fn read_within(&self, repo: &Repo, args: &[&str], limit: Option<Duration>) -> Result<Reply, Refusal> {
        let words: Vec<&str> = args.iter().copied().filter(|a| !a.starts_with('-')).collect();
        if !READ_ONLY.iter().any(|known| words.starts_with(known)) {
            return Err(Refusal::failed(format!("REFUSED non-readonly kopia command: {}", words.iter().take(2).copied().collect::<Vec<_>>().join(" "))));
        }
        if !repo.demo {
            *self.asked.lock().unwrap_or_else(PoisonError::into_inner).entry(words.iter().take(2).copied().collect::<Vec<_>>().join(" ")).or_default() += 1;
            let args: Vec<String> = args.iter().map(|a| a.to_string()).chain(["--no-progress".to_owned()]).collect();
            let start = self.start(repo)?;
            let mut reply = answer(&[start.clone(), args.clone()].concat(), limit);
            if reply.rc != 0
                && let Some(out) = status_without_room(&args, &reply.err, &connection_file(repo), |show| answer(&[start, show].concat(), limit).out)
            {
                reply = Reply { rc: 0, out, err: String::new() };
            }
            return Ok(reply);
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

/// kopia's `repository status` ends with an error on servers that can't say how much room they have, some for SFTP, although it
/// has opened the repository. This is what it would have said, as far as the connection's file knows it. `show`: kopia's own
/// file in the storage.
pub fn status_without_room(args: &[String], err: &str, file: &Path, show: impl FnOnce(Vec<String>) -> String) -> Option<String> {
    let is_asked = args.starts_with(&["repository".to_owned(), "status".to_owned()]) && args.iter().any(|a| a == "--json");
    if !is_asked || !err.contains("storage volume capacity") {
        return None;
    }
    let unique = crate::storage_file::unique_of(show(["blob", "show", "kopia.repository"].map(str::to_owned).to_vec()).as_bytes())?;
    let connection = read_connection(file);
    let mut options = connection.as_object()?.clone();
    let storage = options.shift_remove("storage")?;
    options.shift_remove("caching");
    Some(serde_json::json!({"configFile": file, "uniqueIDHex": unique, "clientOptions": options, "storage": storage}).to_string())
}

/// The folder of the connection that sample data shows.
pub fn sample_folder() -> String {
    SAMPLE_CONFIG.rsplit_once(['\\', '/']).map_or(String::new(), |(folder, _)| folder.to_owned())
}

/// Runs a whole command to its end. One that can't be started or takes too long is an answer too.
pub fn answer(command: &[String], limit: Option<Duration>) -> Reply {
    let Some((program, args)) = command.split_first() else { return Reply::default() };
    let shown = || command.iter().take(4).cloned().collect::<Vec<_>>().join(" ");
    // kopia may have to wait for a drive or a network, and other requests go on meanwhile
    match tokio::task::block_in_place(|| run::finish(run::command(program, args), limit)) {
        Ok(said) if said.is_late => {
            let seconds = limit.unwrap_or_default().as_secs();
            tracing::error!("kopia timed out after {seconds}s: {}", shown());
            Reply { rc: LATE, out: said.out, err: format!("kopia timed out after {seconds}s") }
        }
        Ok(said) => Reply { rc: said.code.unwrap_or(1), out: said.out, err: said.err },
        Err(e) => {
            tracing::error!("kopia could not be started ({program}): {e}");
            Reply { rc: 1, out: String::new(), err: format!("{NOT_FOUND} ({e})") }
        }
    }
}

/// The start of every command for a repository, as `App::repo` found it.
fn base(repo: &Repo) -> Result<Vec<String>, Refusal> {
    if repo.start.is_empty() { Err(Refusal::NotOurs) } else { Ok(repo.start.clone()) }
}

/// A command for a repository from its first word on.
pub fn whole(repo: &Repo, args: &[&str]) -> Result<Vec<String>, Refusal> {
    let mut out = base(repo)?;
    out.extend(args.iter().map(|a| a.to_string()));
    Ok(out)
}

/// The same command without its start, as it is handed to `Kopia` again.
pub fn without_start(repo: &Repo, command: Vec<String>) -> Vec<String> {
    match command.strip_prefix(repo.start.as_slice()) {
        Some(rest) => rest.to_vec(),
        None => command,
    }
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

/// A flag with something people type behind it. What begins with a dash stands in one piece with it, or kopia takes it for
/// a flag of its own.
fn flagged(flag: &str, value: &str) -> Vec<String> {
    if value.starts_with('-') { vec![format!("{flag}={value}")] } else { vec![flag.to_owned(), value.to_owned()] }
}

/// Changes a policy's exclusion rules.
pub fn set_rules(repo: &Repo, target: Option<&str>, add: &[String], remove: &[String]) -> Result<Vec<String>, Refusal> {
    let mut out = base(repo)?;
    out.extend(["policy".into(), "set".into(), for_target(target)?]);
    out.extend(remove.iter().flat_map(|r| flagged("--remove-ignore", r)));
    out.extend(add.iter().flat_map(|r| flagged("--add-ignore", r)));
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

/// What is said to a removal from no source at all.
pub const NO_SOURCE: &str = "pick at least one backup";

/// Takes contents or file names out of all snapshots of some sources (all when `None`), in as many commands
/// as short lines need. An empty list is refused: without a source in the command kopia goes through all of them.
pub fn remove_files(repo: &Repo, by: Match, items: &[String], sources: Option<&[String]>, commit: bool, longest: usize) -> Result<Vec<Vec<String>>, Refusal> {
    if sources.is_some_and(<[String]>::is_empty) {
        return Err(Refusal::bad(NO_SOURCE));
    }
    let mut start = base(repo)?;
    start.extend(["snapshot", "fix", "remove-files"].map(String::from));
    let mut end: Vec<String> = sources.unwrap_or_default().iter().flat_map(|s| ["--source".to_owned(), s.clone()]).collect();
    if commit {
        end.push("--commit".into());
    }
    let length = |a: &str| batch_length(a).unwrap_or(a.chars().count());
    let fixed: usize = start.iter().chain(&end).map(|a| length(a) + 1).sum::<usize>() + 16;
    let room = longest.saturating_sub(fixed).max(2000);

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
        line.extend(flagged(by.flag(), &item));
        used += more;
    }
    finish(&mut line);
    Ok(out)
}

fn batch_length(a: &str) -> Option<usize> {
    batch_word(a).map(|w| w.chars().count())
}

/// An argument as a line of a batch file has it, where quotes, backslashes, and `%` need doubling, and operators
/// outside of quotes a caret. `None`: a batch file can't carry it.
pub fn batch_word(a: &str) -> Option<String> {
    if a.contains(['\n', '\r']) {
        return None;
    }
    if !a.is_empty() && !a.contains([' ', '\t', '"']) && !a.contains(|c| OPERATORS.contains(c)) {
        return Some(a.replace('%', "%%"));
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
    let (mut inside, mut out) = (false, String::with_capacity(quoted.len()));
    for c in quoted.chars() {
        if c == '"' {
            inside = !inside;
        } else if !inside && OPERATORS.contains(c) {
            out.push('^');
        }
        out.push(c);
    }
    Some(out.replace('%', "%%"))
}

fn is_plain(text: &str) -> bool {
    !text.is_empty() && !text.contains(['\n', '\r'])
}

fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Takes single versions out of exactly the snapshots they are to leave. kopia applies every object of a command to
/// every snapshot of it, so two objects never share one.
pub fn prune(repo: &Repo, items: &[(String, Vec<String>)], commit: bool) -> Result<Vec<Vec<String>>, Refusal> {
    let mut out = vec![];
    for (object, snapshots) in items {
        if !is_id(object) || snapshots.is_empty() || !snapshots.iter().all(|s| is_id(s)) {
            return Err(Refusal::bad("prune: bad object or snapshot id"));
        }
        let start = whole(repo, &["snapshot", "fix", "remove-files", "--object-id", object])?;
        let end: &[String] = if commit { &["--commit".to_owned()] } else { &[] };
        let fixed: usize = start.iter().chain(end).map(|a| a.len() + 1).sum();
        let each = "--manifest-id".len() + 1 + snapshots.iter().map(String::len).max().unwrap_or(0) + 1;
        let some = (RUN.saturating_sub(fixed + 16) / each).max(1);
        for ids in snapshots.chunks(some) {
            let ids = ids.iter().flat_map(|s| ["--manifest-id".to_owned(), s.clone()]);
            out.push(start.iter().cloned().chain(ids).chain(end.iter().cloned()).collect());
        }
    }
    Ok(out)
}

/// Pins snapshots, so that retention leaves them alone, or takes the pin away. A pin is a name; `instead_of` is one
/// that goes when it comes.
pub fn pin(repo: &Repo, ids: &[String], remove: bool, name: &str, instead_of: Option<&str>) -> Result<Vec<String>, Refusal> {
    if [name].into_iter().chain(instead_of).any(|n| n.contains(['\n', '\r', ','])) {
        return Err(Refusal::bad("invalid pin name"));
    }
    let mut out = whole(repo, &["snapshot", "pin"])?;
    out.extend(ids.iter().cloned());
    out.extend(flagged(if remove { "--remove" } else { "--add" }, name));
    out.extend(instead_of.filter(|n| !remove && !n.is_empty()).into_iter().flat_map(|n| flagged("--remove", n)));
    Ok(out)
}

/// Takes a snapshot of a folder, as this computer's kopia user and under its policy.
pub fn create_snapshot(repo: &Repo, path: &str, description: &str) -> Result<Vec<String>, Refusal> {
    if !is_plain(path) {
        return Err(Refusal::bad("invalid snapshot path"));
    }
    let mut out = whole(repo, &["snapshot", "create", path])?;
    if !description.is_empty() {
        out.extend(flagged("--description", &description.chars().take(1000).collect::<String>()));
    }
    Ok(out)
}

/// How much a snapshot of a folder would hold. Only reads this computer's disk.
pub fn estimate(repo: &Repo, path: &str) -> Result<Vec<String>, Refusal> {
    if !is_plain(path) {
        return Err(Refusal::bad("invalid path"));
    }
    whole(repo, &["snapshot", "estimate", path, "--max-examples-per-bucket=3"])
}

/// Checks that the folders of all snapshots can be read back, and a share of the files as well.
pub fn verify(repo: &Repo, sources: &[String], percent: f64) -> Result<Vec<String>, Refusal> {
    let mut out = whole(repo, &["snapshot", "verify"])?;
    for source in sources {
        if !is_plain(source) {
            return Err(Refusal::bad("invalid source"));
        }
        out.extend(["--sources".to_owned(), source.clone()]);
    }
    if percent > 0.0 {
        out.push(format!("--verify-files-percent={}", percent.min(100.0)));
    }
    Ok(out)
}

/// Gives snapshots made under one name of a computer to its other name.
pub fn move_history(repo: &Repo, from: &str, to: &str, dry: bool) -> Result<Vec<String>, Refusal> {
    if [from, to].iter().any(|n| !is_plain(n) || !n.contains('@') || n.contains(':')) {
        return Err(Refusal::bad("invalid user@host"));
    }
    whole(repo, &[&["snapshot", "move-history"][..], if dry { &["--dry-run"] } else { &[] }, &[from, to]].concat())
}

/// Deletes all snapshots of a source and, if asked, its policy. A dry one only lists them.
pub fn delete_source(repo: &Repo, source: &str, with_policy: bool, dry: bool) -> Result<Vec<Vec<String>>, Refusal> {
    if !is_plain(source) || !source.contains(':') {
        return Err(Refusal::bad("invalid source"));
    }
    let snapshots = whole(repo, &[&["snapshot", "delete", source, "--all-snapshots-for-source"][..], if dry { &[] } else { &["--delete"] }].concat())?;
    let policy = whole(repo, &[&["policy", "delete", source][..], if dry { &["--dry-run"] } else { &[] }].concat())?;
    Ok(if with_policy { vec![snapshots, policy] } else { vec![snapshots] })
}

/// Reads policies from a file, one of them or all. `mirror` also deletes those that aren't in it.
pub fn import_policies(repo: &Repo, file: &str, target: Option<Option<&str>>, mirror: bool) -> Result<Vec<String>, Refusal> {
    let mut out = whole(repo, &["policy", "import", "--from-file", file])?;
    if let Some(target) = target {
        out.push(for_target(target)?);
    }
    if mirror {
        out.push("--delete-other-policies".into());
    }
    Ok(out)
}

/// In a container kopia and its connection exist only inside, so a command somebody runs from outside goes through
/// `docker exec`, as the user KopiaLens runs as.
pub fn docker_prefix(container: &str) -> Vec<String> {
    #[cfg(unix)]
    if crate::host::in_container() {
        use std::os::unix::fs::MetadataExt;
        if let Ok(me) = std::fs::metadata("/proc/self") {
            return ["docker", "exec", "-u", &format!("{}:{}", me.uid(), me.gid()), container].map(str::to_owned).to_vec();
        }
    }
    let _ = container;
    vec![]
}

static OUTSIDE: LazyLock<String> = LazyLock::new(|| docker_prefix("kopialens").iter().map(|w| format!("{w} ")).collect());

/// How a command begins that is only shown: with the plain name, as kopia's own guide writes it.
pub fn for_screen(repo: &Repo) -> Vec<String> {
    let connection = if repo.demo { Some(SAMPLE_CONFIG.to_owned()) } else { repo.config_file.clone().filter(|f| !f.is_empty()) };
    ["kopia".to_owned()].into_iter().chain(connection.into_iter().flat_map(|c| ["--config-file".to_owned(), c])).collect()
}

/// Commands as they can be pasted, one per line.
pub fn as_text(commands: &[Vec<String>]) -> String {
    let word = |a: &String| if a.is_empty() || a.contains(' ') { format!("\"{a}\"") } else { a.clone() };
    commands.iter().map(|c| OUTSIDE.clone() + &c.iter().map(word).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

/// The same for a job's own list, which runs inside.
pub fn as_run(commands: &[Vec<String>]) -> String {
    let word = |a: &String| if a.is_empty() || a.contains(' ') { format!("\"{a}\"") } else { a.clone() };
    commands.iter().map(|c| c.iter().map(word).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}
