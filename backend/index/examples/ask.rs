//! Loads an index and times a few questions: `ask <index folder> <text>...`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use kopialens_index::index::Index;
use kopialens_index::search::{Filter, Page, Sort, files};
use kopialens_index::store::Store;
use kopialens_index::typed::Typed;

fn main() -> kopialens_index::Result<()> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let start = Instant::now();
    let index = Index::load(Store::open(Path::new(&words[0]), None)?, &HashMap::new())?;
    println!("loaded in {:.0} ms, {} MB", start.elapsed().as_secs_f64() * 1e3, index.bytes() / 1_000_000);
    let never = AtomicBool::new(false);
    for text in &words[1..] {
        for sort in [Sort::Size, Sort::Path] {
            let filter = Filter { typed: Typed::text(text), ..Default::default() };
            let page = Page { sort, descending: sort == Sort::Size, offset: 0, limit: 500 };
            let mut best = f64::MAX;
            let mut hits = files(&index, &filter, page, &never)?;
            for _ in 0..5 {
                let start = Instant::now();
                hits = files(&index, &filter, page, &never)?;
                best = best.min(start.elapsed().as_secs_f64() * 1e3);
            }
            println!("{text:?} by {sort:?}: {best:.1} ms, {} found, first {:?}", hits.total, hits.rows.first().map(|r| index.row_path(*r)));
        }
    }
    Ok(())
}
