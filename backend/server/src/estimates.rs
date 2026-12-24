//! How large a first index gets and how long it takes, from the list of snapshots alone. Always as ranges: how much
//! changed between the snapshots, which decides how much there is to read, can't be seen in the list.
//!
//! Fitted on two real repositories of 21 million entries each, on local disks: 1.07 million folders took 1,220 seconds
//! of processor time, 0.42 million took 540.

use serde_json::{Map, Value, json};

use crate::listing::{Listing, Snapshot};

/// Entries and folders read for each one in a source's newest snapshot.
const ENTRIES: [f64; 2] = [6.0, 12.0];
const FOLDERS: [f64; 2] = [1.8, 3.2];
/// Bytes on disk for each entry.
const BYTES: [u64; 2] = [5, 11];
/// Processor seconds, kopia's among them, for a million entries and a million folders.
const WORK: [f64; 2] = [20.0, 720.0];
const FIXED: f64 = 4.0;
/// How far the time can be off, most of it for storage that isn't on this computer.
const SPREAD: [f64; 2] = [0.7, 1.6];
/// More processors than this don't make it any faster.
const MOST: f64 = 11.0;
/// What each step of a run takes of it.
const STEPS: [(&str, f64); 2] = [("index", 0.97), ("policies", 0.03)];

/// Each source's newest snapshot.
pub fn newest(listing: &Listing) -> impl Iterator<Item = &Snapshot> {
    // Several can share a start time, when kopia saved an unfinished one on the way
    listing.sources.iter().filter_map(|(_, snapshots)| snapshots.iter().max_by_key(|s| (&s.start, s.incomplete.is_empty())))
}

pub fn of(listing: &Listing) -> Value {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    let all = |of: fn(&Snapshot) -> u64| -> Vec<u64> { listing.sources.iter().map(|(_, s)| s.iter().map(of).sum()).collect() };
    let newest: Vec<&Snapshot> = newest(listing).collect();
    // Never more than all snapshots together, which matters where a source has only a few
    let sum = |of: fn(&Snapshot) -> u64, factor: f64| -> u64 { newest.iter().zip(all(of)).map(|(s, all)| all.min((of(s) as f64 * factor) as u64)).sum() };
    let entries = ENTRIES.map(|f| sum(|s| s.files + s.dirs, f));
    let folders = FOLDERS.map(|f| sum(|s| s.dirs, f));
    let speed = (processors as f64 * 0.9).clamp(1.0, MOST);
    let seconds = [0, 1].map(|i| (FIXED + (WORK[0] * entries[i] as f64 + WORK[1] * folders[i] as f64) / 1e6 / speed) * SPREAD[i]);
    let middle = (seconds[0] * seconds[1]).sqrt();
    let steps: Map<String, Value> = STEPS.iter().map(|(name, share)| ((*name).to_owned(), json!((middle * share * 10.0).round_ties_even() / 10.0))).collect();
    let bytes = [0, 1].map(|i| 1_000_000 + entries[i] * BYTES[i]);
    let seconds = seconds.map(|s| s.round_ties_even() as u64);
    json!({"entries": entries, "folders": folders, "exact": false, "bytes": bytes, "seconds": seconds, "stage_seconds": steps})
}
