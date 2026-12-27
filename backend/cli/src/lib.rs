//! `klens`, the KopiaLens command line for scripts and AI agents: a client of the API like any other. Answers go to
//! the output as JSON, progress and problems to the error output.
//!
//! Exit codes: 0 done, 1 failed, 2 wrong usage, 3 refused or denied, 4 left waiting for approval.

mod client;
mod login;
mod shown;

use std::ffi::OsString;
use std::io::{IsTerminal, stdin};

use clap::{Args, CommandFactory, Parser, Subcommand};
use serde_json::{Map, Value, json};

use client::{Client, Failed, quoted};

/// The version of the API these commands were written for, as `/health` names it.
const API: u64 = 1;
const USUAL: &str = "http://127.0.0.1:7123";

/// The KopiaLens command line.
#[derive(Parser)]
#[command(name = "klens", bin_name = "klens", infer_long_args = true, disable_help_subcommand = true)]
struct Line {
    /// KopiaLens address (default: saved, KOPIALENS_URL, or http://127.0.0.1:7123)
    #[arg(long, global = true)]
    url: Option<String>,
    /// API token (default: KOPIALENS_TOKEN, or the one saved by login)
    #[arg(long, global = true)]
    token: Option<String>,
    /// Print lists as a table instead of JSON
    #[arg(long, global = true)]
    table: bool,
    /// Send this approved request id with the request
    #[arg(long, global = true, value_name = "ID")]
    approval: Option<String>,
    /// Don't wait when a request needs approval
    #[arg(long, global = true)]
    no_wait: bool,
    /// Accept any HTTPS certificate (KopiaLens's own one on this computer is always accepted)
    #[arg(long, global = true)]
    insecure: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

/// Which files, for a search and for a plan.
#[derive(Args)]
struct Which {
    /// Only this backed-up folder
    #[arg(long)]
    source: Option<String>,
    /// Only these extensions, for example iso,zip
    #[arg(long)]
    ext: Option<String>,
    /// Only files over this size
    #[arg(long)]
    over_gb: Option<f64>,
    /// Only files no longer on disk
    #[arg(long)]
    deleted: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Save an API token for this KopiaLens
    Login {
        /// The token (asked for when left out)
        #[arg(value_name = "TOKEN")]
        secret: Option<String>,
    },
    /// Forget the saved token
    Logout,
    /// This klens and the KopiaLens it talks to
    Version,
    /// Server, repositories and backups
    Status,
    /// The connected repositories
    Repos,
    /// The backed-up folders of a repository
    Sources {
        /// Repository number, as in KopiaLens
        repo: String,
    },
    /// Search the files in a repository's backups
    Search {
        /// Repository number, as in KopiaLens
        repo: String,
        /// A name or pattern, for example *.iso
        query: Option<String>,
        /// Largest files first
        #[arg(long)]
        largest: bool,
        #[command(flatten)]
        which: Which,
        #[arg(long, default_value_t = 100)]
        limit: i64,
    },
    /// One file: sizes, versions, sharing and what removing it frees
    File {
        /// Repository number, as in KopiaLens
        repo: String,
        /// The backed-up folder the file is in
        source: String,
        /// The file's full path
        path: String,
    },
    /// A folder's totals
    Folder {
        /// Repository number, as in KopiaLens
        repo: String,
        /// The folder path
        prefix: Option<String>,
        /// The backed-up folder
        #[arg(long)]
        source: Option<String>,
    },
    /// A folder's contents
    Ls {
        /// Repository number, as in KopiaLens
        repo: String,
        /// The folder path
        prefix: Option<String>,
        /// The backed-up folder
        #[arg(long)]
        source: Option<String>,
        #[arg(long, default_value_t = 500)]
        limit: i64,
    },
    /// A repository's snapshots
    Snapshots {
        /// Repository number, as in KopiaLens
        repo: String,
        /// Only this backed-up folder
        #[arg(long)]
        source: Option<String>,
    },
    /// Index status; --build starts an index run
    Index {
        /// Repository number, as in KopiaLens
        repo: String,
        /// Start an index run
        #[arg(long)]
        build: bool,
        /// With --build: rebuild from scratch
        #[arg(long)]
        full: bool,
    },
    /// Take a snapshot now (when KopiaLens runs the backups)
    Snapshot {
        /// Repository number, as in KopiaLens
        repo: String,
        /// The backed-up folder
        source: String,
    },
    /// Preview removing files from the backups (prints a plan id)
    Plan {
        /// Repository number, as in KopiaLens
        repo: String,
        /// A name or pattern
        #[arg(long)]
        query: Option<String>,
        /// A folder path
        #[arg(long)]
        prefix: Option<String>,
        #[command(flatten)]
        which: Which,
        /// Every backed-up folder, not only the matched ones
        #[arg(long)]
        everywhere: bool,
        /// Every version, not only the current one
        #[arg(long)]
        all_versions: bool,
    },
    /// Ask kopia what a plan would remove (changes nothing)
    DryRun {
        /// Repository number, as in KopiaLens
        repo: String,
        /// The plan id from klens plan
        plan: String,
        /// Start the job and return
        #[arg(long)]
        no_follow: bool,
    },
    /// Remove a plan's files from the backups
    Run {
        /// Repository number, as in KopiaLens
        repo: String,
        /// The plan id from klens plan
        plan: String,
        /// Start the job and return
        #[arg(long)]
        no_follow: bool,
        /// Confirm the removal
        #[arg(long)]
        yes: bool,
    },
    /// Delete snapshots by id
    DeleteSnapshots {
        /// Repository number, as in KopiaLens
        repo: String,
        /// Snapshot ids
        #[arg(required = true)]
        ids: Vec<String>,
        /// Show what would be deleted
        #[arg(long)]
        dry_run: bool,
        /// Confirm the deletion
        #[arg(long)]
        yes: bool,
        /// Start the job and return
        #[arg(long)]
        no_follow: bool,
    },
    /// Recent jobs
    Jobs,
    /// One job's status
    Job {
        job_id: String,
        /// Follow it to the end
        #[arg(long)]
        wait: bool,
    },
    /// The KopiaLens log
    Logs {
        #[arg(long, default_value_t = 200)]
        limit: i64,
        /// Only this level and above, for example warning
        #[arg(long)]
        level: Option<String>,
    },
    /// The KopiaLens docs: the list of pages, or one page
    Docs {
        /// A page, for example cli or api
        page: Option<String>,
    },
    /// The status of an approval request
    Approval { id: String },
    /// Send the file lists of this computer's drives to a KopiaLens on another computer
    Helper {
        #[command(subcommand)]
        what: HelperAsked,
    },
    /// Call any API route, for example: klens api GET /api/repos
    Api {
        method: String,
        path: String,
        /// JSON body
        #[arg(long)]
        data: Option<String>,
        /// key=value (repeatable)
        #[arg(long)]
        query: Vec<String>,
    },
}

/// What somebody wants of the helper, which is part of the server program.
#[derive(Subcommand)]
pub enum HelperAsked {
    /// Join a KopiaLens with the code it shows under Excluded, Add a computer
    Join {
        /// Its address, for example http://192.168.1.10:7123
        address: String,
        /// The code
        code: String,
    },
    /// Whether this computer sends its lists, and where
    Status,
    /// Send lists until this command is stopped
    Run,
    /// Stop sending lists. Those that were sent stay there
    Leave,
}

type Answer = Result<Value, Failed>;

fn wrong(text: impl Into<String>) -> Failed {
    Failed::new(text, Failed::USAGE)
}

fn flag(is_set: bool) -> Option<String> {
    is_set.then(|| "true".into())
}

fn start(client: &mut Client, kind: &str, repo: &str, params: &Value, follows: bool) -> Answer {
    let job = client.post("/api/jobs/start", &json!({"kind": kind, "repo": repo, "params": params}))?;
    if follows { client.follow(&job) } else { Ok(job) }
}

fn pages(docs: &Value) -> Value {
    let page = |slug: &Value, group: &Value| json!({"page": slug, "title": docs["pages"][slug.as_str().unwrap_or_default()].get("title").unwrap_or(slug), "group": group["title"]});
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    list(&docs["groups"]).iter().flat_map(|g| list(&g["pages"]).into_iter().map(|p| page(&p, g)).collect::<Vec<_>>()).collect()
}

fn work(client: &mut Client, command: Command) -> Answer {
    match command {
        // These are done before anything is asked
        Command::Login { .. } | Command::Logout | Command::Version | Command::Helper { .. } => Ok(Value::Null),
        Command::Status => {
            let health = client.get("/health", &[])?;
            let (repos, backups) = (client.get("/api/repos", &[])?, client.get("/api/engine/status", &[])?);
            Ok(json!({"url": client.url, "version": health["version"], "api": health["api"], "repos": repos, "backups": backups}))
        }
        Command::Repos => client.get("/api/repos", &[]),
        Command::Sources { repo } => client.get("/api/sources", &[("repo", Some(repo))]),
        Command::Search { repo, query, largest, which, limit } => client.get(
            "/api/search",
            &[
                ("repo", Some(repo)),
                ("q", query),
                ("largest", flag(largest)),
                ("source", which.source),
                ("ext", which.ext),
                ("limit", Some(limit.to_string())),
                ("deleted_only", flag(which.deleted)),
                ("over_gb", which.over_gb.map(|g| g.to_string())),
            ],
        ),
        Command::File { repo, source, path } => client.get("/api/search/detail", &[("repo", Some(repo)), ("source", Some(source)), ("full_path", Some(path))]),
        Command::Folder { repo, prefix, source } => client.get("/api/folder/summary", &[("repo", Some(repo)), ("prefix", prefix), ("source", source)]),
        Command::Ls { repo, prefix, source, limit } => {
            client.get("/api/folder/contents", &[("repo", Some(repo)), ("prefix", prefix), ("source", source), ("limit", Some(limit.to_string()))])
        }
        Command::Snapshots { repo, source } => client.get("/api/snapshots", &[("repo", Some(repo)), ("source", source)]),
        Command::Index { repo, build: true, full } => client.ask("POST", "/api/index/build", &[("repo", Some(repo)), ("full", flag(full))], None),
        Command::Index { repo, .. } => client.get("/api/index/status", &[("repo", Some(repo))]),
        Command::Snapshot { repo, source } => client.post("/api/engine/snapshot", &json!({"repo": repo, "source": source})),
        Command::Plan { repo, query, prefix, which, everywhere, all_versions } => {
            const KEPT: [&str; 11] = [
                "plan_token",
                "file_count",
                "item_count",
                "logical",
                "physical",
                "total_file_count",
                "sources_matched",
                "everywhere",
                "filename_extra_count",
                "content_extra_count",
                "preview",
            ];
            let body = json!({
                "repo": repo, "query": query.unwrap_or_default(), "prefix": prefix, "source": which.source, "ext": which.ext, "deleted_only": which.deleted,
                "over_gb": which.over_gb.unwrap_or(0.0), "everywhere": everywhere, "all_versions": all_versions,
            });
            let plan = client.post("/api/actions/remove-plan", &body)?;
            if plan["plan_token"].as_str().is_none_or(str::is_empty) {
                return Err(Failed::new("Removing files needs KopiaLens Pro, so there's no plan to run.", Failed::REFUSED));
            }
            Ok(KEPT.iter().map(|name| ((*name).to_owned(), plan[*name].clone())).collect::<Map<_, _>>().into())
        }
        Command::DryRun { repo, plan, no_follow } => start(client, "remove_files", &repo, &json!({"form": "plan", "plan_token": plan, "dry": true}), !no_follow),
        Command::Run { yes: false, .. } => Err(wrong("This removes data from your backups. Run it again with --yes.")),
        Command::Run { repo, plan, no_follow, .. } => start(client, "remove_files", &repo, &json!({"form": "plan", "plan_token": plan, "dry": false}), !no_follow),
        Command::DeleteSnapshots { dry_run: false, yes: false, .. } => Err(wrong("This deletes snapshots. Run it again with --yes, or try --dry-run first.")),
        Command::DeleteSnapshots { repo, ids, dry_run, no_follow, .. } => start(client, "snapshot_delete", &repo, &json!({"snapshot_ids": ids, "dry": dry_run}), !no_follow),
        Command::Jobs => client.get("/api/jobs/list", &[]),
        Command::Job { job_id, wait } => {
            let job = client.get("/api/jobs/status", &[("job_id", Some(job_id))])?;
            if wait { client.follow(&job) } else { Ok(job) }
        }
        Command::Logs { limit, level } => client.get("/api/logs/app", &[("limit", Some(limit.to_string())), ("level", level)]),
        Command::Docs { page: Some(page) } => {
            let page = if page.ends_with(".md") { page } else { format!("{page}.md") };
            client.get("/api/help/docs/file", &[("path", Some(page))])
        }
        Command::Docs { page: None } => Ok(pages(&client.get("/api/help/docs", &[])?)),
        Command::Approval { id } => client.get(&format!("/api/approvals/{}", quoted(&id)), &[]),
        Command::Api { method, path, data, query } => {
            let body = data.map(|d| serde_json::from_str::<Value>(&d)).transpose().map_err(|e| wrong(format!("--data isn't JSON: {e}")))?;
            let pair = |q: &'_ String| q.split_once('=').map(|(name, value)| (name.to_owned(), value.to_owned())).ok_or_else(|| wrong(format!("--query needs key=value, not {q}")));
            let pairs = query.iter().map(pair).collect::<Result<Vec<_>, _>>()?;
            let pairs: Vec<(&str, Option<String>)> = pairs.iter().map(|(name, value)| (name.as_str(), Some(value.clone()))).collect();
            let path = if path.starts_with('/') { path } else { format!("/{path}") };
            client.ask(&method.to_uppercase(), &path, &pairs, body.as_ref())
        }
    }
}

fn sign_in(client: &mut Client, secret: Option<String>) -> Answer {
    let token = match secret {
        Some(token) => token,
        None if stdin().is_terminal() => rpassword::prompt_password("API token: ").unwrap_or_default(),
        None => stdin().lines().next().and_then(Result::ok).unwrap_or_default(),
    };
    let token = token.trim();
    if !token.starts_with("kl_") {
        return Err(wrong("That isn't a KopiaLens API token (they start with kl_). Create one in Settings > API tokens."));
    }
    client.token = Some(token.to_owned());
    client.get("/api/repos", &[])?;
    let place = login::store(&client.url, Some(token))?;
    login::remember_address(&client.url)?;
    Ok(json!({"ok": true, "url": client.url, "saved_in": place}))
}

/// Says so when this KopiaLens speaks another version of the API. Some commands may still work.
fn compare_versions(client: &mut Client) {
    let Ok(health) = client.get("/health", &[]) else { return };
    if health["api"] != API {
        let theirs = if health["api"].is_null() { "no API version".to_owned() } else { health["api"].to_string() };
        let version = health["version"].as_str().unwrap_or_default();
        shown::note(&format!("Note: this klens speaks API {API}; KopiaLens {version} at {} reports {theirs}. Some commands may not work.", client.url));
    }
}

fn run(line: Line, command: Command, version: &str) -> Result<u8, Failed> {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let saved = || login::kept()["url"].as_str().filter(|u| !u.is_empty()).map(str::to_owned);
    let is_chosen = line.url.is_some();
    let url = line.url.or_else(|| set("KOPIALENS_URL")).or_else(saved).unwrap_or_else(|| USUAL.into()).trim_end_matches('/').to_owned();
    if matches!(command, Command::Logout) {
        shown::answer(&json!({"ok": true, "forgotten_from": login::store(&url, None)?}), false);
        return Ok(0);
    }
    let mut client = Client { is_usual: url == USUAL && !is_chosen, url, token: None, approval: line.approval, waits: !line.no_wait, is_insecure: line.insecure };
    if let Command::Login { secret } = command {
        shown::answer(&sign_in(&mut client, secret)?, false);
        return Ok(0);
    }
    client.token = line.token.or_else(|| set("KOPIALENS_TOKEN")).or_else(|| login::token(&client.url));
    if matches!(command, Command::Version) {
        let health = client.get("/health", &[])?;
        shown::answer(&json!({"klens": version, "api": API, "kopialens": health["version"], "kopialens_api": health["api"], "url": client.url}), false);
        return Ok(0);
    }
    compare_versions(&mut client);
    let answer = work(&mut client, command)?;
    shown::answer(&answer, line.table);
    Ok(u8::from(["failed", "stopped", "interrupted"].iter().any(|s| answer["state"] == *s)))
}

/// Runs one command. `version` is KopiaLens's own; `helper` does what is asked of the helper.
pub fn main(args: impl Iterator<Item = OsString>, version: &str, helper: &dyn Fn(HelperAsked) -> Result<Value, String>) -> u8 {
    let mut line = match Line::try_parse_from(std::iter::once("klens".into()).chain(args)) {
        Ok(line) => line,
        Err(e) => {
            let _ = e.print();
            return u8::try_from(e.exit_code()).unwrap_or(Failed::USAGE);
        }
    };
    let Some(command) = line.command.take() else {
        let _ = Line::command().print_help();
        return 0;
    };
    if let Command::Helper { what } = command {
        return match helper(what) {
            Ok(answer) => {
                shown::answer(&answer, line.table);
                0
            }
            Err(e) => {
                shown::note(&format!("klens: {e}"));
                1
            }
        };
    }
    run(line, command, version).unwrap_or_else(|e| {
        shown::note(&format!("klens: {}", e.text));
        e.code
    })
}
