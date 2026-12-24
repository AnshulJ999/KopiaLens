//! Compares two indexes of one repository by what they say, not by their numbers: `same <index folder> <index folder>`.
//! Every file of every source with its sizes, dates, and versions, every stored content with who uses it, and every
//! folder object with what it lists.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use kopialens_index::column::NONE;
use kopialens_index::history::{FileLists, IdTexts, SubEntries, Summaries};
use kopialens_index::index::Index;
use kopialens_index::store::Store;

type Said = BTreeMap<String, String>;

fn told(folder: &str) -> kopialens_index::Result<[Said; 4]> {
    let index = Index::load(Store::open(Path::new(folder), None)?, &HashMap::new())?;
    let (mut ids, mut folder_ids) = (IdTexts::contents(&index)?, IdTexts::folders(&index)?);
    let contents: Vec<String> = (0..index.contents.packed.len() as u32).map(|c| ids.get(c)).collect::<Result<_, _>>()?;
    let history = index.history()?;
    let folders: Vec<String> = (0..history.len() as u32).map(|f| folder_ids.get(f)).collect::<Result<_, _>>()?;
    let there = index.first_there()?;

    let mut files = Said::new();
    for path in 0..index.path_count() as u32 {
        for row in index.files_in(path) {
            let versions: Vec<String> = index
                .contents_of(row)
                .iter()
                .enumerate()
                .map(|(i, o)| format!("{} since {}", contents[*o as usize], index.rows.dates[there.get(&index.rows, row, i) as usize]))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let said = format!(
                "size {} packed {} versions {} first {} last {} latest {} newest {} of {versions:?}",
                index.size(row),
                index.packed(row),
                index.rows.versions.get(row),
                index.first_seen(row),
                index.last_seen(row),
                index.rows.latest[row],
                contents[index.rows.object[row] as usize]
            );
            files.insert(format!("{} | {}", index.sources[index.rows.source.get(row) as usize].key, index.row_path(row)), said);
        }
    }
    let mut stored = Said::new();
    for (c, id) in contents.iter().enumerate() {
        let mut pieces: Vec<&str> = index.contents.splits.of_file(c as u32).unwrap_or_default().iter().map(|p| contents[*p as usize].as_str()).collect();
        pieces.sort_unstable();
        stored.insert(
            id.clone(),
            format!(
                "size {} packed {} sources {} pairs {} pieces {pieces:?}",
                index.contents.size.get(c),
                index.contents.packed[c],
                index.contents.sources.get(c),
                index.contents.pairs.get(c)
            ),
        );
    }
    let (packed, sources) = (index.store.u32s("folders", "packed")?, index.store.u32s("folders", "sources")?);
    let (mut lists, mut entries, mut summaries) = (FileLists::new(&index)?, SubEntries::new(&index)?, Summaries::new(&index)?);
    let mut tree = Said::new();
    for (f, id) in folders.iter().enumerate() {
        let mut said = format!("packed {} sources {} {:?}", packed[f], sources[f], summaries.of(f as u32)?);
        for e in history.subs_of(f as u32) {
            let sub = history.sub_folder[e];
            said += &format!(" [{} {} {:?}]", index.names.get(history.sub_name[e]), if sub == NONE { "?" } else { &folders[sub as usize] }, entries.of(&index, e)?);
        }
        lists.of(f as u32, |e| said += &format!(" ({} {} {} {})", index.names.get(e.name), contents[e.object as usize], e.kind, e.time))?;
        tree.insert(id.clone(), said);
    }
    let mut snapshots = Said::new();
    for (s, source) in index.sources.iter().enumerate() {
        for i in index.snapshots.of(s) {
            let root = index.snapshots.root[i];
            snapshots.insert(index.snapshots.id[i].clone(), format!("{} {} {}", source.key, index.snapshots.start[i], if root == NONE { "?" } else { &folders[root as usize] }));
        }
    }
    Ok([files, stored, tree, snapshots])
}

fn main() -> kopialens_index::Result<()> {
    let folders: Vec<String> = std::env::args().skip(1).collect();
    let [one, other] = folders.as_slice() else {
        eprintln!("same <index folder> <index folder>");
        std::process::exit(2);
    };
    let (one, other) = (told(one)?, told(other)?);
    let mut is_same = true;
    for ((what, a), b) in ["files at paths", "contents", "folder objects", "snapshots"].iter().zip(&one).zip(&other) {
        let (mut only_a, mut only_b, mut differ) = (vec![], vec![], vec![]);
        a.iter().for_each(|(k, v)| match b.get(k) {
            None => only_a.push((k, v)),
            Some(w) if w != v => differ.push((k, v, w)),
            _ => {}
        });
        b.iter().filter(|(k, _)| !a.contains_key(*k)).for_each(|(k, v)| only_b.push((k, v)));
        println!("{what}: {} and {}, {} differ, {} only in the first, {} only in the second", a.len(), b.len(), differ.len(), only_a.len(), only_b.len());
        is_same &= differ.is_empty() && only_a.is_empty() && only_b.is_empty();
        let short = |s: &str| s.chars().take(420).collect::<String>();
        differ.iter().take(4).for_each(|(k, v, w)| println!("  {k}\n    {}\n    {}", short(v), short(w)));
        only_a.iter().take(3).for_each(|(k, v)| println!("  only in the first: {k}  {}", short(v)));
        only_b.iter().take(3).for_each(|(k, v)| println!("  only in the second: {k}  {}", short(v)));
    }
    std::process::exit(if is_same { 0 } else { 1 })
}
