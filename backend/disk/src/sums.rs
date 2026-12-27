//! What folders that keep only their newest files held in each snapshot: how many files, and how much.

use std::path::Path;

use arrow_array::types::{UInt32Type, UInt64Type};
use kopialens_index::Result;
use kopialens_index::table::{Key, Table, Written, write};

use crate::history::STILL;

/// A folder as the names that lead to it, with `/` between them, its files, and their bytes.
pub type Held = (String, u64, u64);

/// One row for each time a folder's size stayed the same.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Sums {
    rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    held: Held,
    from: u32,
    until: u32,
}

impl Sums {
    /// Takes over what the folders hold in a new snapshot. `last`: the one before it.
    pub fn after(&self, mut now: Vec<Held>, last: u32, snapshot: u32) -> Sums {
        now.sort_unstable();
        let mut rows = self.rows.clone();
        for row in rows.iter_mut().filter(|r| r.until == STILL) {
            match now.binary_search(&row.held) {
                Ok(same) => {
                    now.remove(same);
                }
                Err(_) => row.until = last,
            }
        }
        rows.extend(now.into_iter().map(|held| Row { held, from: snapshot, until: STILL }));
        rows.sort_by(|a, b| (&a.held.0, a.from).cmp(&(&b.held.0, b.from)));
        Sums { rows }
    }

    /// Without the rows that no snapshot of these needs.
    pub fn thinned(mut self, kept: &[u32]) -> Sums {
        self.rows.retain(|r| kept.iter().any(|k| r.from <= *k && *k <= r.until));
        self
    }

    pub fn at(&self, snapshot: u32) -> impl Iterator<Item = &Held> {
        self.rows.iter().filter(move |r| r.from <= snapshot && snapshot <= r.until).map(|r| &r.held)
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn save(&self, path: &Path, key: Option<&Key>) -> Result<u64> {
        let r = &self.rows;
        let columns = [
            Written::texts("path", |i| r[i].held.0.as_str()),
            Written::u64s("files", |i| r[i].held.1),
            Written::u64s("bytes", |i| r[i].held.2),
            Written::u32s("from", |i| r[i].from),
            Written::u32s("until", |i| r[i].until),
        ];
        write(path, r.len(), &columns, key)
    }

    pub fn load(path: &Path, key: Option<&Key>) -> Result<Sums> {
        let table = Table::open(path, key)?;
        let (files, bytes) = (table.numbers::<UInt64Type>("files", 0)?, table.numbers::<UInt64Type>("bytes", 0)?);
        let (from, until) = (table.numbers::<UInt32Type>("from", 0)?, table.numbers::<UInt32Type>("until", 0)?);
        let rows = table.texts("path")?.into_iter().enumerate().map(|(i, path)| Row { held: (path, files[i], bytes[i]), from: from[i], until: until[i] });
        Ok(Sums { rows: rows.collect() })
    }
}
