//! Turns a 1.x index folder into a new one: `convert <old folder> <new folder> [<key of the old one, 32 characters>]`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use kopialens_index::table::Key;

fn main() -> kopialens_index::Result<()> {
    let given: Vec<String> = std::env::args().skip(1).collect();
    let (old, new, key) = match given.as_slice() {
        [old, new] => (old, new, None),
        [old, new, key] if key.len() == 32 => (old, new, key.as_bytes().try_into().ok().map(Key)),
        _ => {
            eprintln!("convert <old folder> <new folder> [<key of the old one, 32 characters>]");
            std::process::exit(2);
        }
    };
    let start = Instant::now();
    let (facts, ready) = kopialens_index::v1::read(Path::new(old), key.as_ref(), &HashMap::new())?;
    let read = start.elapsed();
    let manifest =
        kopialens_index::writing::save(Path::new(new), &facts, &ready, None, serde_json::json!({"version": 1, "generation": kopialens_index::v1::generation(Path::new(old))?}))?;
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
