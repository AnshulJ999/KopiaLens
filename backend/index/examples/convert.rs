//! Turns a 1.x index folder into a new one: `convert <old folder> <new folder>`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

fn main() -> kopialens_index::Result<()> {
    let folders: Vec<String> = std::env::args().skip(1).collect();
    let [old, new] = folders.as_slice() else {
        eprintln!("convert <old folder> <new folder>");
        std::process::exit(2);
    };
    let start = Instant::now();
    let (facts, ready) = kopialens_index::v1::read(Path::new(old), None, &HashMap::new())?;
    let read = start.elapsed();
    let manifest =
        kopialens_index::store::save(Path::new(new), &facts, &ready, None, serde_json::json!({"version": 1, "generation": kopialens_index::v1::generation(Path::new(old))?}))?;
    let size: u64 = manifest.tables.values().flatten().filter_map(|f| std::fs::metadata(Path::new(new).join(f)).ok()).map(|m| m.len()).sum();
    println!(
        "read in {:.1} s, saved in {:.1} s, {:.1} MB; {} folders, {} files, {} paths, {} places, {} rows, {} earlier dates",
        read.as_secs_f64(),
        (start.elapsed() - read).as_secs_f64(),
        size as f64 / 1e6,
        facts.folders.len(),
        facts.folders.file_name.len(),
        ready.paths.parent.len(),
        ready.places.len(),
        ready.rows.name.len(),
        facts.earlier.len()
    );
    Ok(())
}
