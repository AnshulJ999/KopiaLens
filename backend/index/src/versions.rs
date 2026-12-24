//! Earlier versions of an index: some stay beside the current one, and a copy can lie in another folder. When the
//! current one is damaged, the newest good one takes its place.

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::store::{MANIFEST, Manifest, Store};
use crate::table::Key;

const FOLDER: &str = "versions";
/// How a table file begins and ends, in the clear and encrypted.
const MARKS: [&[u8; 4]; 2] = [b"PAR1", b"PARE"];

/// An earlier version that was kept.
pub struct Kept {
    pub manifest: Manifest,
    /// When it was the newest, in seconds since 1970.
    pub published: Option<f64>,
    file: PathBuf,
}

fn seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn read(file: &Path) -> Option<(Manifest, Value)> {
    let whole: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some((serde_json::from_value(whole.clone()).ok()?, whole))
}

/// How often putting a file in place is tried again, each time for some seconds.
const TRIES: usize = 10;

/// Puts a file in place in one step, so that nobody meets half of it. While another program reads the old one, Windows
/// refuses that. A long run hangs on it, so it waits up to a minute.
pub fn write(file: &Path, content: &[u8]) -> Result<()> {
    let new = file.with_extension("new");
    std::fs::write(&new, content).map_err(|e| Error::file(&new, e))?;
    let mut tries = 0;
    loop {
        match kopialens_files::replace(&new, file) {
            Err(e) if kopialens_files::is_in_use(&e) && tries < TRIES => {
                tries += 1;
                tracing::warn!("{} is in use by another program: trying again", file.display());
            }
            done => return done.map_err(|e| Error::file(file, e)),
        }
    }
}

/// The kept versions, the newest first.
pub fn kept(folder: &Path) -> Vec<Kept> {
    let files = std::fs::read_dir(folder.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<Kept> = files
        .filter(|f| f.extension().is_some_and(|e| e == "json"))
        .filter_map(|file| read(&file).map(|(manifest, whole)| Kept { manifest, published: whole["kept"]["published_at"].as_f64(), file }))
        .collect();
    all.sort_by_key(|k| std::cmp::Reverse(k.manifest.generation));
    all
}

/// Files a version names that aren't there or aren't whole.
pub fn problems(folder: &Path, manifest: &Manifest) -> Vec<String> {
    let is_whole = |path: &Path| -> std::io::Result<bool> {
        let mut file = std::fs::File::open(path)?;
        let (mut head, mut tail) = ([0; 4], [0; 4]);
        file.read_exact(&mut head)?;
        file.seek(SeekFrom::End(-4))?;
        file.read_exact(&mut tail)?;
        Ok(MARKS.contains(&&head) && MARKS.contains(&&tail))
    };
    let looked = manifest.tables.values().flatten().map(|f| (f, is_whole(&folder.join(f))));
    looked
        .filter_map(|(f, found)| match found {
            Ok(true) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(format!("{f}: missing")),
            _ => Some(format!("{f}: damaged")),
        })
        .collect()
}

/// Reads everything there is. For telling a damaged index from a fault that lies elsewhere.
pub fn is_readable(folder: &Path, key: Option<Key>) -> bool {
    let Ok(store) = Store::open(folder, key) else { return false };
    store.manifest.tables.keys().all(|name| store.table(name).and_then(|t| t.read_through()).is_ok())
}

/// Notes the current version, so that it stays when the next one takes its place. A damaged one is no way back.
pub fn keep(folder: &Path) -> Result<()> {
    let file = folder.join(MANIFEST);
    let Some((manifest, mut whole)) = read(&file) else { return Ok(()) };
    if let Some(problem) = problems(folder, &manifest).first() {
        tracing::warn!("the current version of the index is damaged, so it isn't kept: {problem}");
        return Ok(());
    }
    let published = std::fs::metadata(&file).and_then(|m| m.modified()).map(seconds).ok();
    whole["kept"] = json!({"at": seconds(SystemTime::now()), "published_at": published});
    let versions = folder.join(FOLDER);
    std::fs::create_dir_all(&versions).map_err(|e| Error::file(&versions, e))?;
    write(&versions.join(format!("g{}.json", manifest.generation)), &serde_json::to_vec(&whole)?)
}

/// Lets go of all but the newest few. Their tables go with the next [`tidy`](crate::store::tidy).
pub fn trim(folder: &Path, count: usize) {
    let current = read(&folder.join(MANIFEST)).map(|(m, _)| m.generation);
    let (doubles, others): (Vec<Kept>, Vec<Kept>) = kept(folder).into_iter().partition(|k| Some(k.manifest.generation) == current);
    doubles.iter().chain(others.iter().skip(count)).for_each(remove);
}

pub fn remove(version: &Kept) {
    if let Err(e) = std::fs::remove_file(&version.file) {
        tracing::warn!("{} couldn't be removed: {e}", version.file.display());
    }
}

/// Puts a kept version back in place with other tables, after they were written anew.
pub fn replace(version: &Kept, manifest: &Manifest) -> Result<()> {
    let Some((_, mut whole)) = read(&version.file) else { return Ok(()) };
    let kept = whole["kept"].take();
    let mut new = serde_json::to_value(manifest)?;
    new["kept"] = kept;
    write(&version.file, &serde_json::to_vec(&new)?)
}

/// Every table file that some version needs.
pub fn named(folder: &Path) -> HashSet<PathBuf> {
    let current = read(&folder.join(MANIFEST)).map(|(m, _)| m);
    let all = current.into_iter().chain(kept(folder).into_iter().map(|k| k.manifest));
    all.flat_map(|m| m.tables.into_values().flatten()).map(|f| folder.join(f)).collect()
}

/// A number no version of this index ever had, so that no file is written over.
pub fn next(folder: &Path) -> u64 {
    let of_files = std::fs::read_dir(folder.join("tables")).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let digits: String = name.strip_suffix(".parquet")?.rsplit('-').next()?.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    });
    let of_versions = kept(folder).into_iter().map(|k| k.manifest.generation);
    let current = read(&folder.join(MANIFEST)).map(|(m, _)| m.generation);
    of_files.chain(of_versions).chain(current).max().unwrap_or(0) + 1
}

/// Takes a damaged index out of the way, so that the next one begins from nothing.
pub fn set_aside(folder: &Path) {
    let aside = folder.join(format!("manifest.damaged-{}.json", seconds(SystemTime::now()) as u64));
    if let Err(e) = kopialens_files::replace(&folder.join(MANIFEST), &aside) {
        tracing::warn!("{} couldn't be set aside: {e}", folder.join(MANIFEST).display());
    }
}

/// A version that took the place of a damaged one.
#[derive(Debug)]
pub struct Recovered {
    pub from_copy: bool,
    pub generation: u64,
    /// When it was made, in seconds since 1970.
    pub made: Option<f64>,
}

/// Puts the newest good version in the place of the current one: a kept one, or else the copy in another folder.
/// The manifest that was damaged stays beside it. `None`: there is nothing to go back to.
pub fn recover(folder: &Path, copy: Option<&Path>) -> Result<Option<Recovered>> {
    let current = read(&folder.join(MANIFEST)).map(|(m, _)| m.generation);
    let beside = kept(folder).into_iter().filter(|k| Some(k.manifest.generation) != current).map(|k| (false, k.manifest, k.published));
    let elsewhere = copy.and_then(|c| read(&c.join(MANIFEST))).map(|(m, whole)| (true, m, whole["backup"]["at"].as_f64()));
    for (from_copy, mut manifest, made) in beside.chain(elsewhere) {
        if let Some(copy) = copy.filter(|_| from_copy) {
            let files: Vec<&String> = manifest.tables.values().flatten().collect();
            if let Err(e) = files.iter().try_for_each(|f| fetch(&copy.join(f), &folder.join(f))) {
                tracing::warn!("the index couldn't be copied back from {}: {e}", copy.display());
                continue;
            }
        }
        if let Some(problem) = problems(folder, &manifest).first() {
            tracing::warn!("version {} of the index can't be used either: {problem}", manifest.generation);
            continue;
        }
        manifest.generation = next(folder);
        let file = folder.join(MANIFEST);
        if file.exists() {
            let aside = folder.join(format!("manifest.damaged-{}.json", seconds(SystemTime::now()) as u64));
            kopialens_files::replace(&file, &aside).map_err(|e| Error::file(&aside, e))?;
        }
        write(&file, &serde_json::to_vec_pretty(&manifest)?)?;
        return Ok(Some(Recovered { from_copy, generation: manifest.generation, made }));
    }
    Ok(None)
}

fn fetch(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = to.with_extension("part");
    std::fs::copy(from, &part)?;
    kopialens_files::replace(&part, to)
}

/// What a copy to another folder came to.
#[derive(Debug, Default)]
pub struct Copied {
    pub generation: u64,
    pub encrypted: bool,
    pub files: usize,
    pub new_files: usize,
    pub bytes: u64,
}

/// Brings the copy in another folder up to date. `owner` tells whose it is: a copy of another repository isn't
/// written over.
pub fn copy(folder: &Path, to: &Path, repo: &str, owner: &str) -> std::result::Result<Copied, String> {
    let said = |e: &dyn std::fmt::Display| e.to_string();
    let Some((manifest, mut whole)) = read(&folder.join(MANIFEST)) else { return Err("there is no index yet".into()) };
    if let Some(problem) = problems(folder, &manifest).first() {
        return Err(format!("the current index failed its check, so it was not copied ({problem})"));
    }
    std::fs::create_dir_all(to).map_err(|e| said(&e))?;
    let there: Value = std::fs::read(to.join(MANIFEST)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    if !owner.is_empty() && there["backup"]["unique_id"].as_str().is_some_and(|id| !id.is_empty() && id != owner) {
        return Err("this folder holds another repository's index copy - pick another folder".into());
    }
    let mut out = Copied { generation: manifest.generation, encrypted: manifest.encrypted, ..Default::default() };
    let files: HashSet<&String> = manifest.tables.values().flatten().collect();
    for file in &files {
        let (from, there) = (folder.join(file), to.join(file));
        let size = std::fs::metadata(&from).map_err(|e| said(&e))?.len();
        (out.files, out.bytes) = (out.files + 1, out.bytes + size);
        if std::fs::metadata(&there).is_ok_and(|m| m.len() == size) {
            continue;
        }
        fetch(&from, &there).map_err(|e| said(&e))?;
        out.new_files += 1;
    }
    whole["backup"] = json!({"at": seconds(SystemTime::now()), "repo": repo, "unique_id": owner});
    write(&to.join(MANIFEST), &serde_json::to_vec(&whole).map_err(|e| said(&e))?).map_err(|e| said(&e))?;
    // Tables of earlier copies, and what KopiaLens 1.x had here
    let wanted: HashSet<PathBuf> = files.iter().map(|f| to.join(f)).collect();
    remove_others(&to.join("tables"), &wanted);
    remove_others(&to.join("pool"), &wanted);
    Ok(out)
}

fn remove_others(folder: &Path, wanted: &HashSet<PathBuf>) {
    for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        if path.is_dir() {
            remove_others(&path, wanted);
        } else if path.extension().is_some_and(|e| e == "parquet" || e == "part") && !wanted.contains(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
}
