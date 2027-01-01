//! A list on disk, as tables like those of a backup index.

use std::path::Path;

use arrow_array::types::{Int64Type, UInt8Type, UInt32Type, UInt64Type};
use kopialens_index::column::{Column, Sizes, starts};
use kopialens_index::table::{Key, Table, Written, write};
use kopialens_index::{Error, Result};
use rayon::prelude::*;

use crate::history::STILL;
use crate::list::{Folders, List, Times};

pub const TABLES: [&str; 3] = ["names", "folders", "files"];
/// The number of the first snapshot.
const FIRST: u32 = 1;

/// Writes the tables of a list into a folder. The bytes they take.
pub fn save(list: &List, folder: &Path, key: Option<&Key>) -> Result<u64> {
    std::fs::create_dir_all(folder).map_err(|e| Error::file(folder, e))?;
    let f = &list.folders;
    let or = |column: &Column, i: usize, usual: u32| if column.is_empty() { usual } else { column.get(i) };
    let tables: Vec<(&str, usize, Vec<Written>)> = vec![
        ("names", list.names.len(), vec![Written::texts("name", |i| list.names.get(i as u32))]),
        (
            "folders",
            f.parent.len(),
            vec![
                Written::u32s("parent", |i| f.parent[i]),
                Written::u32s("name", |i| f.name[i]),
                Written::u32s("end", |i| f.end[i]),
                Written::u32s("files", |i| f.first[i + 1] - f.first[i]),
                Written::u64s("id", |i| f.id[i]),
                Written::i64s("changed", |i| f.changed.get(i)),
                Written::u8s("state", |i| f.state[i]),
                Written::u32s("from", |i| or(&f.from, i, FIRST)),
            ],
        ),
        (
            "files",
            list.files(),
            vec![
                Written::u32s("name", |i| list.name[i]),
                Written::u64s("size", |i| list.size.get(i)),
                Written::i64s("changed", |i| list.changed.get(i)),
                Written::i64s("created", |i| list.created.get(i)),
                Written::u32s("attributes", |i| list.attributes.get(i)),
                Written::u32s("from", |i| or(&list.from, i, FIRST)),
                Written::u32s("until", |i| or(&list.until, i, STILL)),
            ],
        ),
    ];
    let sizes: Vec<Result<u64>> = tables.into_par_iter().with_max_len(1).map(|(name, rows, columns)| write(&folder.join(format!("{name}.parquet")), rows, &columns, key)).collect();
    sizes.into_iter().sum()
}

pub fn load(folder: &Path, key: Option<&Key>) -> Result<List> {
    let open = |table: &str| Table::open(&folder.join(format!("{table}.parquet")), key);
    let (of_folders, of_files) = (open("folders")?, open("files")?);
    let words = |t: &Table, column: &str| t.numbers::<UInt32Type>(column, 0);
    let times = |t: &Table, column: &str| Ok::<_, Error>(Times::new(t.numbers::<Int64Type>(column, 0)?));
    let folders = || {
        Ok::<_, Error>(Folders {
            parent: words(&of_folders, "parent")?,
            name: words(&of_folders, "name")?,
            end: words(&of_folders, "end")?,
            first: starts(words(&of_folders, "files")?.into_iter()),
            id: of_folders.numbers::<UInt64Type>("id", 0)?,
            changed: times(&of_folders, "changed")?,
            state: of_folders.numbers::<UInt8Type>("state", 0)?,
            from: Column::new(words(&of_folders, "from")?),
        })
    };
    let ((names, folders), ((name, size), (changed, (created, attributes)))) = rayon::join(
        || rayon::join(|| open("names")?.names("name"), folders),
        || {
            rayon::join(
                || rayon::join(|| words(&of_files, "name"), || Ok::<_, Error>(Sizes::new(of_files.numbers::<UInt64Type>("size", 0)?))),
                || rayon::join(|| times(&of_files, "changed"), || rayon::join(|| times(&of_files, "created"), || Ok::<_, Error>(Column::new(words(&of_files, "attributes")?)))),
            )
        },
    );
    let (from, until) = (words(&of_files, "from")?, words(&of_files, "until")?);
    let until = if until.iter().all(|u| *u == STILL) { vec![] } else { until };
    let list = List {
        names: names?,
        folders: folders?,
        name: name?,
        size: size?,
        changed: changed?,
        created: created?,
        attributes: attributes?,
        from: Column::new(from),
        until: Column::new(until),
    };
    list.check()?;
    Ok(list)
}
