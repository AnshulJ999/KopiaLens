//! Compares two indexes of one repository by what they say, not by their numbers: `same <index folder> <index folder>`.
//! Every file of every source with its sizes, dates, and versions, every stored content with who uses it, and every
//! folder object with what it lists.

use std::collections::HashMap;
use std::path::Path;

use kopialens_index::column::NONE;
use kopialens_index::history::{FileLists, IdTexts, SubEntries, Summaries};
use kopialens_index::index::Index;
use kopialens_index::store::Store;

/// What is said about each thing, by a number for its name and one for the words. The words themselves are kept only for
/// the names that are wanted, or two large indexes wouldn't fit beside each other.
struct Said {
    all: HashMap<u64, u64>,
    texts: HashMap<u64, (String, String)>,
    wanted: Vec<u64>,
}

fn number(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl Said {
    fn insert(&mut self, name: String, words: String) {
        let n = number(&name);
        self.all.insert(n, number(&words));
        if self.wanted.contains(&n) {
            self.texts.insert(n, (name, words));
        }
    }
}

fn told(folder: &str, wanted: &[Vec<u64>; 4]) -> kopialens_index::Result<[Said; 4]> {
    let said = |i: usize| Said { all: HashMap::new(), texts: HashMap::new(), wanted: wanted[i].clone() };
    let index = Index::load(Store::open(Path::new(folder), None)?, &HashMap::new())?;
    let (mut ids, mut folder_ids) = (IdTexts::contents(&index)?, IdTexts::folders(&index)?);
    let contents: Vec<String> = (0..index.contents.packed.len() as u32).map(|c| ids.get(c)).collect::<Result<_, _>>()?;
    let history = index.history()?;
    let folders: Vec<String> = (0..history.len() as u32).map(|f| folder_ids.get(f)).collect::<Result<_, _>>()?;
    let there = index.first_there()?;

    let mut files = said(0);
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
    let mut stored = said(1);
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
    let mut tree = said(2);
    for (f, id) in folders.iter().enumerate() {
        // kopia writes the size of a folder itself in some lists and leaves it out in others, and nothing reads it
        let summary = kopialens_index::model::Summary { own_size: -1, ..summaries.of(f as u32)? };
        let mut said = format!("packed {} sources {} {summary:?}", packed[f], sources[f]);
        for e in history.subs_of(f as u32) {
            let sub = history.sub_folder[e];
            said += &format!(" [{} {} {:?}]", index.names.get(history.sub_name[e]), if sub == NONE { "?" } else { &folders[sub as usize] }, entries.of(&index, e)?);
        }
        lists.of(f as u32, |e| said += &format!(" ({} {} {} {})", index.names.get(e.name), contents[e.object as usize], e.kind, e.time))?;
        tree.insert(id.clone(), said);
    }
    let mut snapshots = said(3);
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
    let nothing = Default::default();
    let (one_said, other_said) = std::thread::scope(|s| {
        let other = s.spawn(|| told(other, &nothing));
        (told(one, &nothing), other.join().expect("the comparison broke off"))
    });
    let (a, b) = (one_said?, other_said?);
    let mut examples: [Vec<u64>; 4] = Default::default();
    let mut is_same = true;
    for (i, what) in ["files at paths", "contents", "folder objects", "snapshots"].iter().enumerate() {
        let (a, b) = (&a[i].all, &b[i].all);
        let differ: Vec<u64> = a.iter().filter(|(k, v)| b.get(k).is_some_and(|w| w != *v)).map(|(k, _)| *k).collect();
        let only_a: Vec<u64> = a.keys().filter(|k| !b.contains_key(k)).copied().collect();
        let only_b: Vec<u64> = b.keys().filter(|k| !a.contains_key(k)).copied().collect();
        println!("{what}: {} and {}, {} differ, {} only in the first, {} only in the second", a.len(), b.len(), differ.len(), only_a.len(), only_b.len());
        is_same &= differ.is_empty() && only_a.is_empty() && only_b.is_empty();
        examples[i] = [&differ[..differ.len().min(4)], &only_a[..only_a.len().min(3)], &only_b[..only_b.len().min(3)]].concat();
    }
    if !is_same {
        let (a, b) = (told(one, &examples)?, told(other, &examples)?);
        let short = |s: Option<&(String, String)>| s.map_or("-".to_owned(), |s| s.1.chars().take(420).collect());
        for (i, k) in examples.iter().enumerate().flat_map(|(i, e)| e.iter().map(move |k| (i, k))) {
            let (x, y) = (a[i].texts.get(k), b[i].texts.get(k));
            println!("  {}\n    {}\n    {}", x.or(y).map_or("", |t| &t.0), short(x), short(y));
        }
    }
    std::process::exit(if is_same { 0 } else { 1 })
}
