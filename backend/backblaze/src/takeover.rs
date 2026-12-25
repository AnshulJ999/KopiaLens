//! Takes over what KopiaLens 1.x kept about Backblaze and nobody can work out again. Its list of files is simply made anew.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, Row};
use serde_json::Value;

use crate::history::{Days, Record, State, day_number};
use crate::read::names_in;

const DATABASE: &str = "kopialens_bz.sqlite";
/// Where 1.x put the history of other computers.
const ASIDE: &str = "bz-previous";

/// The databases of 1.x in a data folder, the best one first.
pub fn databases(data: &Path) -> Vec<PathBuf> {
    let aside = data.join(ASIDE);
    let mut out: Vec<PathBuf> = names_in(&aside).into_iter().filter(|n| n.ends_with(".sqlite")).map(|n| aside.join(n)).collect();
    out.push(data.join(DATABASE));
    out.reverse();
    out.retain(|p| p.is_file());
    out
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

fn rows<T>(db: &Connection, question: &str, read: impl FnMut(&Row) -> rusqlite::Result<T>) -> rusqlite::Result<Vec<T>> {
    db.prepare(question)?.query_map([], read)?.collect()
}

fn kept(db: &Connection, key: &str) -> Option<String> {
    db.query_row("SELECT v FROM kv WHERE k = ?", [key], |r| r.get(0)).ok()
}

/// Whose data a database holds.
pub fn computer(path: &Path) -> Option<String> {
    kept(&open(path).ok()?, "bz_computer")
}

/// The history a database holds. A part that can't be read is left out.
pub fn history(path: &Path) -> rusqlite::Result<(State, Days)> {
    let db = open(path)?;
    let whole = |r: &Row, at: usize| r.get::<_, Option<i64>>(at).map(|n| n.unwrap_or(0).max(0) as u64);
    let missing = |what: &str, e: rusqlite::Error| tracing::warn!("Backblaze's {what} couldn't be taken over: {e}");
    let mut state = State { ids: kept(&db, "fileids_total").and_then(|n| n.parse().ok()), ..Default::default() };

    let of_events =
        "SELECT ts, kind, max(files), max(bytes) FROM (SELECT ts, kind, files, bytes FROM events UNION ALL SELECT ts, kind, files, bytes FROM events_archive) GROUP BY ts, kind";
    match rows(&db, of_events, |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, whole(r, 2)?, whole(r, 3)?))) {
        Ok(all) => {
            for (at, kind, files, bytes) in all {
                match kind.as_str() {
                    "session_start" | "session_end" => {
                        state.sessions.insert(format!("{at}|{kind}"), (files, bytes));
                    }
                    // What was here called bytes are the failed uploads of that day
                    "upload_day" => {
                        state.uploads.insert(at, (files, bytes));
                    }
                    _ => {}
                }
            }
        }
        Err(e) => missing("backup runs", e),
    }
    match rows(&db, "SELECT day, src, files, bytes FROM backup_days", |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, whole(r, 2)?, whole(r, 3)?))) {
        Ok(all) => {
            for (day, record, files, bytes) in all {
                state.records.entry(record).or_default().days.insert(day, (files, bytes));
            }
        }
        Err(e) => missing("uploads per day", e),
    }
    match rows(&db, "SELECT source, mtime, size, extra FROM ingest", |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?, whole(r, 2)?, r.get::<_, Option<String>>(3)?))) {
        Ok(all) => {
            for (source, changed, size, extra) in all {
                if let Some(name) = source.strip_prefix("bzdone:") {
                    let listed: Value = extra.and_then(|e| serde_json::from_str(&e).ok()).unwrap_or_default();
                    let number = |name: &str| listed[name].as_u64().unwrap_or(0);
                    let days = state.records.remove(name).map(|r| r.days).unwrap_or_default();
                    // Without the count of files wanted again it is read once more
                    let changed = if listed["purged"].is_u64() { changed.unwrap_or(0.0) } else { 0.0 };
                    state
                        .records
                        .insert(name.to_owned(), Record { changed, size, files: number("files"), bytes: number("bytes"), purged: number("purged"), days, ..Record::default() });
                } else if let Some(name) = source.strip_prefix("bztransmit:") {
                    state.logs.insert(name.to_owned(), size);
                }
            }
        }
        Err(e) => missing("marks", e),
    }
    let list = |key: &str| kept(&db, key).and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok()).unwrap_or_default();
    (state.self_heals, state.repairs) = (list("selfheal_results"), list("bzdone_repairs"));
    (state.failed_checks, state.rollbacks) = (list("verify_failed"), list("bz_done_shrinks"));

    let mut days = Days::default();
    match rows(&db, "SELECT day, folder, files, bytes FROM folder_snapshots", |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, whole(r, 2)?, whole(r, 3)?))) {
        Ok(all) => days.add(all.into_iter().filter_map(|(day, folder, files, bytes)| Some((day_number(&day)?, folder, files, bytes))), 0),
        Err(e) => missing("folder sizes of earlier days", e),
    }
    Ok((state, days))
}
