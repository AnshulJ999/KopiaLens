//! The snapshots kopia lists for a repository. This is the truth about which snapshots exist; the index
//! can be a night behind.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kopialens_index::index::Index;
use serde::Deserialize;
use serde_json::Value;

use crate::kopia::Kopia;
use crate::refusal::Refusal;
use crate::repos::Repo;
use crate::times;

const FRESH: Duration = Duration::from_secs(45);

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub id: String,
    /// As kopia writes them.
    pub start: String,
    pub end: String,
    /// Microseconds since 1970.
    pub started: Option<i64>,
    pub size: u64,
    pub files: u64,
    pub dirs: u64,
    /// kopia's own list, or null.
    pub pins: Value,
    pub retention: Vec<String>,
    pub description: String,
    /// The source's folder in this snapshot.
    pub root: Option<String>,
    /// The size and the time kopia wrote for that folder.
    pub root_size: u64,
    pub root_changed: String,
    /// Why it was cut short, or empty.
    pub incomplete: String,
}

impl Snapshot {
    pub fn is_pinned(&self) -> bool {
        self.pins.as_array().is_some_and(|p| !p.is_empty())
    }
}

/// Every source with its snapshots, the oldest first.
#[derive(Default)]
pub struct Listing {
    pub sources: Vec<(String, Vec<Snapshot>)>,
}

impl Listing {
    pub fn get(&self, source: &str) -> Option<&[Snapshot]> {
        self.sources.iter().find(|(key, _)| key == source).map(|(_, s)| s.as_slice())
    }

    /// Source keys in alphabetical order.
    pub fn keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.sources.iter().map(|(k, _)| k.as_str()).collect();
        keys.sort_unstable();
        keys
    }

    /// The source somebody means: by its exact key, by one that differs only in case or a separator at the
    /// end, or by the only one that contains the text.
    pub fn resolve(&self, asked: &str) -> Result<&str, String> {
        let keys = self.keys();
        if let Some(exact) = keys.iter().find(|k| **k == asked) {
            return Ok(exact);
        }
        let plain = |s: &str| s.trim_end_matches(['\\', '/']).to_lowercase();
        let wanted = plain(asked);
        if let [one] = keys.iter().filter(|k| plain(k) == wanted).collect::<Vec<_>>()[..] {
            return Ok(one);
        }
        let part = asked.to_lowercase();
        let hits: Vec<&&str> = keys.iter().filter(|k| k.to_lowercase().contains(&part)).collect();
        match hits[..] {
            [one] => Ok(one),
            _ => Err(format!("'{asked}' matched {} sources; be exact or use source_index", hits.len())),
        }
    }
}

/// Where a listed snapshot is in the index. One the index doesn't know, or whose folder kopia couldn't read
/// then, can't be answered from it.
pub fn in_index(index: &Index, source: &str, id: &str) -> Result<usize, Refusal> {
    let source = index.find_source(source).ok_or(Refusal::NotOurs)?;
    index.snapshots.of(source).find(|i| index.snapshots.id[*i] == id).ok_or(Refusal::NotOurs)
}

#[derive(Default)]
pub struct Listings {
    known: Mutex<HashMap<String, (Instant, Arc<Listing>)>>,
}

impl Listings {
    pub fn get(&self, kopia: &Kopia, repo: &Repo) -> Result<Arc<Listing>, Refusal> {
        if let Some((at, listing)) = self.known.lock().unwrap_or_else(PoisonError::into_inner).get(&repo.id)
            && (repo.demo || at.elapsed() < FRESH)
        {
            return Ok(listing.clone());
        }
        let reply = kopia.read(repo, &["snapshot", "list", "--json"])?;
        if reply.rc != 0 {
            return Err(Refusal::failed(reply.err.trim().chars().take(300).collect::<String>()));
        }
        let listing = Arc::new(parse(&reply.out).map_err(|e| Refusal::failed(e.to_string()))?);
        self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(repo.id.clone(), (Instant::now(), listing.clone()));
        Ok(listing)
    }
}

fn parse(text: &str) -> serde_json::Result<Listing> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Origin {
        host: String,
        #[serde(rename = "userName")]
        user: String,
        path: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Stats {
        #[serde(rename = "totalSize")]
        size: u64,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Summary {
        files: u64,
        dirs: u64,
        size: u64,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Root {
        obj: Option<String>,
        summ: Option<Summary>,
        mtime: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        id: String,
        source: Origin,
        #[serde(default)]
        start_time: String,
        #[serde(default)]
        end_time: String,
        #[serde(default)]
        stats: Stats,
        #[serde(default)]
        root_entry: Root,
        #[serde(default)]
        pins: Value,
        #[serde(default)]
        retention_reason: Option<Vec<String>>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        incomplete: Option<String>,
    }
    let entries: Vec<Entry> = if text.trim().is_empty() { vec![] } else { serde_json::from_str(text)? };
    let mut out = Listing::default();
    let mut place: HashMap<String, usize> = HashMap::new();
    for e in entries {
        let key = format!("{}@{}:{}", e.source.user, e.source.host, e.source.path);
        let at = *place.entry(key.clone()).or_insert_with(|| {
            out.sources.push((key, vec![]));
            out.sources.len() - 1
        });
        let about = e.root_entry.summ.unwrap_or_default();
        out.sources[at].1.push(Snapshot {
            id: e.id,
            started: times::read(&e.start_time),
            start: e.start_time,
            end: e.end_time,
            size: e.stats.size,
            files: about.files,
            dirs: about.dirs,
            pins: e.pins,
            retention: e.retention_reason.unwrap_or_default(),
            description: e.description.unwrap_or_default(),
            root: e.root_entry.obj.filter(|o| !o.is_empty()),
            root_size: about.size,
            root_changed: e.root_entry.mtime.unwrap_or_default(),
            incomplete: e.incomplete.unwrap_or_default(),
        });
    }
    out.sources.iter_mut().for_each(|(_, s)| s.sort_by(|a, b| a.end.cmp(&b.end)));
    Ok(out)
}
