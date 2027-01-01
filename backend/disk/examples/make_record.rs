//! Makes a drive's record out of a table of files, for demos and tests that have no such drive.
//!
//!     make_record <job.json>
//!
//! The job names the `record` folder (which mustn't exist yet), the drive's `top`, its `settings` as the server keeps them,
//! the `groups` of folders that keep only their newest files, the times `at` of its snapshots (the oldest first), and the
//! `files`: lines of path below the top, size, date, the first and the last snapshot that hold it (0: still there), with
//! tabs between them. `repositories` are folders nobody looks into: each with its files and bytes.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

use kopialens_disk::groups::{kept, repositories};
use kopialens_disk::list::{Folders, List, REPOSITORY, Times};
use kopialens_disk::record::{Keep, Record, Update, Way};
use kopialens_index::column::{Column, NONE, Sizes};
use kopialens_index::text::Names;
use serde::Deserialize;

#[derive(Deserialize)]
struct Job {
    record: PathBuf,
    id: String,
    top: String,
    settings: serde_json::Value,
    groups: Vec<String>,
    at: Vec<i64>,
    files: PathBuf,
    #[serde(default)]
    repositories: Vec<(String, u64, u64)>,
}

struct Row<'a> {
    way: &'a str,
    size: u64,
    changed: i64,
    first: u32,
    last: u32,
}

#[derive(Default)]
struct Folder<'a> {
    below: BTreeMap<&'a str, usize>,
    files: Vec<(&'a str, u64, i64)>,
}

fn separator(top: &str) -> char {
    if top.contains('\\') { '\\' } else { '/' }
}

fn list<'a>(rows: impl Iterator<Item = &'a Row<'a>>, separator: char, closed: &'a [(String, u64, u64)]) -> List {
    let mut all = vec![Folder::default()];
    let enter = |all: &mut Vec<Folder<'a>>, way: &'a str| {
        way.split(separator).filter(|p| !p.is_empty()).fold(0, |at, name| {
            if let Some(known) = all[at].below.get(name) {
                return *known;
            }
            all.push(Folder::default());
            let new = all.len() - 1;
            all[at].below.insert(name, new);
            new
        })
    };
    for r in rows {
        let (folder, name) = r.way.rsplit_once(separator).unwrap_or(("", r.way));
        let at = enter(&mut all, folder);
        all[at].files.push((name, r.size, r.changed));
    }
    let closed: Vec<usize> = closed.iter().map(|c| enter(&mut all, &c.0)).collect();

    let mut words: Vec<&str> = all.iter().flat_map(|f| f.below.keys().copied().chain(f.files.iter().map(|x| x.0))).chain([""]).collect();
    words.sort_unstable();
    words.dedup();
    let mut names = Names::default();
    words.iter().for_each(|w| names.push(w));
    let number = |word: &str| words.binary_search(&word).unwrap_or(0) as u32;

    let mut f = Folders::default();
    let (mut name, mut size, mut changed, mut dates) = (vec![], vec![], vec![], vec![]);
    let mut open = vec![(0usize, NONE, "", false)];
    while let Some((at, above, called, is_done)) = open.pop() {
        if is_done {
            f.end[above as usize] = f.parent.len() as u32;
            continue;
        }
        let mine = f.parent.len() as u32;
        f.parent.push(above);
        f.name.push(number(called));
        f.end.push(mine + 1);
        f.first.push(name.len() as u32);
        f.id.push(u64::from(mine) + 5);
        f.state.push(if closed.contains(&at) { REPOSITORY } else { 0 });
        all[at].files.sort_unstable();
        all[at].files.dedup_by(|a, b| a.0 == b.0);
        for (word, bytes, date) in &all[at].files {
            name.push(number(word));
            size.push(*bytes);
            changed.push(*date);
        }
        dates.push(all[at].files.iter().map(|x| x.2).max().unwrap_or(0));
        open.push((at, mine, "", true));
        open.extend(all[at].below.iter().rev().map(|(word, folder)| (*folder, mine, *word, false)));
    }
    f.first.push(name.len() as u32);
    for i in (1..dates.len()).rev() {
        let above = f.parent[i] as usize;
        dates[above] = dates[above].max(dates[i]);
    }
    f.changed = Times::new(dates);
    let attributes = Column::new(vec![0; name.len()]);
    List { names, folders: f, name, size: Sizes::new(size), created: Times::new(changed.clone()), changed: Times::new(changed), attributes, ..List::default() }
}

fn parsed(line: &str) -> Option<Row<'_>> {
    let mut parts = line.rsplitn(5, '\t');
    let (last, first, changed, size) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(Row { way: parts.next()?, size, changed, first, last })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("the job's file is missing")?;
    let job: Job = serde_json::from_slice(&std::fs::read(path)?)?;
    if job.record.exists() {
        return Err(format!("{} is there already", job.record.display()).into());
    }
    let lines: Vec<String> = BufReader::new(std::fs::File::open(&job.files)?).lines().collect::<Result<_, _>>()?;
    let rows: Vec<Row> = lines.iter().filter_map(|l| parsed(l)).collect();
    if rows.len() != lines.len() {
        return Err(format!("{} lines can't be read", lines.len() - rows.len()).into());
    }
    let separator = separator(&job.top);
    let fold = separator == '\\';
    let mut record = Record::new(&job.record, job.id, job.top, separator, fold, None);
    let latest = |l: &List| {
        let kept = kept(l, &job.groups, &[], fold, true);
        let held = |f: u32| {
            let way = l.way(f).join("/");
            let known = job.repositories.iter().find(|r| r.0.replace(separator, "/") == way);
            let files = l.files_below(f);
            known.map_or_else(|| (way.clone(), files.len() as u64, files.map(|i| l.size.get(i)).sum()), |k| (way.clone(), k.1, k.2))
        };
        let tops = kept.tops.iter().map(|t| held(t.0)).collect();
        (kept.is_latest, tops)
    };
    let weights: Vec<_> = job.repositories.iter().map(|r| (r.0.replace(separator, "/"), r.1, r.2)).collect();
    let mut before: Option<List> = None;
    for (i, at) in job.at.iter().enumerate() {
        let number = i as u32 + 1;
        let mut new = list(rows.iter().filter(|r| r.first <= number && (r.last == 0 || r.last >= number)), separator, &job.repositories);
        new.check()?;
        debug_assert!(repositories(&new).is_empty());
        let was = before.as_ref().map(|b| latest(b).0).unwrap_or_default();
        let (is, held) = latest(&new);
        let update = Update {
            list: &mut new,
            before: before.as_ref(),
            forgets: (&was, &is),
            held,
            forget: None,
            settings: job.settings.clone(),
            repositories: weights.clone(),
            mark: serde_json::Value::Null,
            at: *at,
            is_whole: true,
            snapshot: Some(Way::Folders),
            needed: &[],
        };
        record.update(update, Keep::default())?;
        println!("snapshot {number}: {} files", new.files());
        before = Some(record.list()?);
    }
    record.tidy();
    Ok(())
}
