//! Tries lists out on real folders and real indexes.
//!
//!   proof scan <folder> [threads] [folder to save it in]       time, files, memory; PROOF_WALK=order,calm,closed as on hard disks
//!   proof fresh <empty folder> [rounds]                        a list kept fresh by the journal against a new one
//!   proof history <empty folder> [rounds]                      each earlier snapshot against what was there then
//!   proof record <empty folder> <another> [days] [locked]      the same with all of it on disk, one snapshot a day
//!   proof groups <saved list>                                  the folders that keep only their newest files
//!   proof table <drive> <folder on it>                         the file table against reading that folder
//!   proof drive <drive> [threads]                              the same on a drive in use
//!   proof follow <drive> <seconds> [wide]                      updates a list all the time and tells of large losses;
//!                                                              wide: reads the folders above and some others as well
//!   proof twice <drive> <saved list>                           reads the folders again whose number stands for several
//!   proof memory <saved list>                                  stops for a line of input at each step
//!   proof compare <saved list, named after its drive> <rules file or -> <index folder>...
//!   proof job                                                  does what the first line on stdin says, see `job.rs`
//!   proof closed <folder> [threads]                            the folders that weren't entered, and why
//!   proof show <record> <snapshot or 0> <key or ->             a snapshot, or the newest list, as JSON

fn main() {
    if let Err(e) = tries::main() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

mod tries {
    use std::collections::{BTreeMap, HashMap};
    use std::error::Error;

    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use kopialens_disk::compare::{Covered, Layer, STATES, Side, compare};
    use kopialens_disk::list::List;
    use kopialens_disk::read::id_of;
    use kopialens_disk::walk::{Seen, Walk, refresh, whole};
    use kopialens_index::ignore::Rule;
    use kopialens_index::index::Index;
    use kopialens_index::store::Store;

    type Any<T> = Result<T, Box<dyn Error>>;
    type Numbers = ahash::AHashSet<u64>;

    #[cfg(windows)]
    mod changes {
        use super::*;
        pub use kopialens_disk::windows::{Journal, Mark};

        pub fn open(top: &Path) -> Any<Journal> {
            Ok(Journal::open(&volume(top))?)
        }
        pub fn now(journal: &Journal) -> Any<Mark> {
            Ok(journal.now()?)
        }
        pub fn since(journal: &Journal, mark: &Mark, _top: &Path, _list: &List) -> Any<(Numbers, Mark)> {
            Ok(journal.since(mark)?.ok_or("the journal was too short")?)
        }
        pub fn volume(path: &Path) -> std::ffi::OsString {
            let letter = path.to_string_lossy().chars().next().unwrap_or('C');
            format!(r"\\.\{letter}:").into()
        }
        pub fn open_files(mark: &Mark) -> usize {
            mark.open.len()
        }
    }

    #[cfg(target_os = "macos")]
    mod changes {
        use super::*;
        pub use kopialens_disk::mac::{Journal, Mark};

        pub fn open(top: &Path) -> Any<Journal> {
            Ok(Journal::open(top)?)
        }
        pub fn now(journal: &Journal) -> Any<Mark> {
            Ok(journal.now())
        }
        pub fn since(journal: &Journal, mark: &Mark, top: &Path, list: &List) -> Any<(Numbers, Mark)> {
            use kopialens_disk::walk::{numbers_of, silent};
            let (changed, next) = journal.since(mark)?.ok_or("the history doesn't tell")?;
            let mut numbers = numbers_of(list, top, changed.iter().map(|c| (c.0.as_path(), c.1)));
            // In the small folders of a try every file is new, and looking at all of them again would prove nothing
            numbers.extend(silent(list, if list.files() > 100_000 { mark.at - 86_400 } else { i64::MAX }));
            Ok((numbers, next))
        }
        pub fn open_files(_mark: &Mark) -> usize {
            0
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    mod changes {
        use super::*;
        pub struct Journal;
        pub struct Mark;

        pub fn open(_top: &Path) -> Any<Journal> {
            Err("this system keeps no history of changes".into())
        }
        pub fn now(_journal: &Journal) -> Any<Mark> {
            Ok(Mark)
        }
        pub fn since(_journal: &Journal, _mark: &Mark, _top: &Path, _list: &List) -> Any<(Numbers, Mark)> {
            Ok((Numbers::new(), Mark))
        }
        pub fn open_files(_mark: &Mark) -> usize {
            0
        }
    }

    fn walk<'a>(threads: usize, stop: &'a AtomicBool, seen: &'a Seen) -> Walk<'a> {
        let way = std::env::var("PROOF_WALK").unwrap_or_default();
        Walk {
            threads,
            in_order: way.contains("order"),
            is_calm: way.contains("calm"),
            skip: &|_| false,
            closes: if way.contains("closed") { &|_| true } else { &|_| false },
            stop,
            seen,
            knows_moved: cfg!(windows),
        }
    }

    fn scan(top: &Path, threads: usize) -> Any<(List, Seen)> {
        let (seen, stop) = (Seen::default(), AtomicBool::new(false));
        let list = whole(top, id_of(top)?, None, &walk(threads, &stop, &seen))?;
        list.check()?;
        Ok((list, seen))
    }

    fn kept_fresh(top: &Path, old: &List, changed: &ahash::AHashSet<u64>, threads: usize) -> Any<(List, u64)> {
        let (seen, stop) = (Seen::default(), AtomicBool::new(false));
        let list = refresh(top, old, changed, &walk(threads, &stop, &seen))?;
        list.check()?;
        Ok((list, seen.folders.load(Ordering::Relaxed)))
    }

    /// Every file and folder of a list as text. That a file has several names is left out: where the system tells only of the
    /// folder a new name was made in, the first name's row learns of it at the next whole look.
    fn lines(list: &List) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for folder in 0..list.folders.parent.len() as u32 {
            let way = list.way(folder).join("\\");
            for f in list.files_in(folder) {
                let attributes = list.attributes.get(f) & !kopialens_disk::read::SEVERAL_NAMES;
                let about = format!("{} bytes, changed {}, made {}, attributes {attributes:x}", list.size.get(f), list.changed.get(f), list.created.get(f));
                out.insert(format!("{way}\\{}", list.names.get(list.name[f])), about);
            }
            let i = folder as usize;
            out.insert(format!("{way}\\"), format!("folder {:x}, changed {}, state {}", list.folders.id[i], list.folders.changed.get(i), list.folders.state[i]));
        }
        out
    }

    fn differences(a: &List, b: &List) -> Vec<String> {
        let (a, b) = (lines(a), lines(b));
        let mut out: Vec<String> = a.iter().filter(|(k, v)| b.get(*k) != Some(v)).map(|(k, v)| format!("{k}: kept fresh {v}; new {}", b.get(k).map_or("nothing", |v| v))).collect();
        out.extend(b.iter().filter(|(k, _)| !a.contains_key(*k)).map(|(k, v)| format!("{k}: kept fresh nothing; new {v}")));
        out
    }

    /// Numbers that look random and are the same every time.
    struct Dice(u64);
    impl Dice {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    fn all_below(top: &Path) -> Any<(Vec<PathBuf>, Vec<PathBuf>)> {
        let (mut folders, mut files, mut open) = (vec![], vec![], vec![top.to_path_buf()]);
        while let Some(f) = open.pop() {
            for e in fs::read_dir(&f)? {
                let e = e?;
                if e.file_type()?.is_dir() {
                    open.push(e.path());
                    folders.push(e.path());
                } else if !e.file_name().to_string_lossy().starts_with("._") {
                    // Where a file system has no place for them, macOS keeps a file's attributes in such a file beside it,
                    // which comes and goes with that one
                    files.push(e.path());
                }
            }
        }
        Ok((folders, files))
    }

    /// Files that have or had a second name, as a list names them. A Mac tells of a change to one only for one of its names, so
    /// the others wait for the next whole look.
    #[derive(Default)]
    struct Linked {
        numbers: std::collections::HashSet<u64>,
        ways: std::collections::HashSet<String>,
    }

    impl Linked {
        #[cfg(target_os = "macos")]
        fn look(&mut self, top: &Path) -> Any<()> {
            use std::os::unix::fs::MetadataExt;
            for file in all_below(top)?.1 {
                let Ok(about) = fs::symlink_metadata(&file) else { continue };
                if about.nlink() > 1 {
                    self.numbers.insert(about.ino());
                }
                if self.numbers.contains(&about.ino()) {
                    self.ways.insert(file.strip_prefix(top)?.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\\"));
                }
            }
            Ok(())
        }

        #[cfg(not(target_os = "macos"))]
        #[allow(clippy::unnecessary_wraps)]
        fn look(&mut self, _top: &Path) -> Any<()> {
            self.numbers.clear();
            Ok(())
        }

        fn has(&self, difference: &str) -> bool {
            difference.split_once(": kept fresh").is_some_and(|(way, _)| self.ways.contains(way.trim_start_matches('\\')))
        }
    }

    fn fresh(top: &Path, rounds: usize) -> Any<()> {
        let (inside, outside) = (top.join("inside"), top.join("outside"));
        let journal = changes::open(&inside.canonicalize().unwrap_or(inside.clone())).or_else(|_| changes::open(top))?;
        for (place, n) in [(&inside, 40), (&outside, 6)] {
            for a in 0..n {
                let folder = place.join(format!("Folder {a}")).join("deep").join(format!("er {}", a % 7));
                fs::create_dir_all(&folder)?;
                for f in 0..12 {
                    fs::write(folder.join(format!("file {f}.txt")), vec![b'x'; f * 100 + a])?;
                    fs::write(place.join(format!("Folder {a}")).join(format!("{f} ünï “{a}”.dat")), b"abc")?;
                }
            }
        }
        let mut mark = changes::now(&journal)?;
        let mut list = scan(&inside, 8)?.0;
        let (mut dice, mut kinds, mut bad, mut read) = (Dice(0x9E37_79B9_7F4A_7C15), BTreeMap::<&str, usize>::new(), 0, 0);
        let (mut linked, mut of_linked) = (Linked::default(), 0);
        let began = Instant::now();
        for round in 0..rounds {
            linked.look(&inside)?;
            if round % 10 == 0 {
                println!("round {round} after {:.1} s", began.elapsed().as_secs_f64());
            }
            for step in 0..1 + dice.below(25) {
                let (folders, files) = all_below(&inside)?;
                let folder = folders[dice.below(folders.len())].clone();
                let file = files[dice.below(files.len())].clone();
                let new = format!("n{round}-{step}");
                let what = [
                    "make",
                    "change",
                    "grow",
                    "rename",
                    "case",
                    "move",
                    "delete",
                    "link",
                    "move folder",
                    "rename folder",
                    "delete folder",
                    "bring in",
                    "take out",
                    "again",
                    "through a link",
                ][dice.below(15)];
                let done = match what {
                    "make" => fs::write(folder.join(&new), &new),
                    "change" => fs::write(&file, format!("changed {new}")),
                    "grow" => fs::OpenOptions::new().append(true).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, &[b'g'; 5000])),
                    "rename" => fs::rename(&file, file.with_file_name(&new)),
                    "case" => fs::rename(&file, file.with_file_name(file.file_name().unwrap_or_default().to_string_lossy().to_uppercase())),
                    "move" => fs::rename(&file, folder.join(format!("moved {new}"))),
                    "delete" => fs::remove_file(&file),
                    "link" => fs::hard_link(&file, folder.join(format!("link {new}"))),
                    "move folder" => {
                        let to = folders[dice.below(folders.len())].clone();
                        if to.starts_with(&folder) { Ok(()) } else { fs::rename(&folder, to.join(format!("tree {new}"))) }
                    }
                    "rename folder" => fs::rename(&folder, folder.with_file_name(format!("Renamed {new}"))),
                    "delete folder" => {
                        if folders.len() > 60 && folder.components().count() > inside.components().count() + 1 {
                            fs::remove_dir_all(&folder)
                        } else {
                            Ok(())
                        }
                    }
                    "bring in" => match all_below(&outside)?.0.into_iter().find(|f| f.parent() == Some(&outside)) {
                        Some(f) => fs::rename(f, folder.join(format!("brought {new}"))),
                        None => Ok(()),
                    },
                    "take out" => {
                        if folders.len() > 60 && folder.parent() != Some(&inside) {
                            fs::rename(&folder, outside.join(format!("taken {new}")))
                        } else {
                            Ok(())
                        }
                    }
                    // Deleted and made again under the same name
                    "again" => fs::remove_file(&file).and_then(|_| fs::write(&file, b"again")),
                    _ => {
                        let other = folder.join(format!("second {new}"));
                        fs::hard_link(&file, &other).and_then(|_| fs::write(&other, format!("written through the other name {new}")))
                    }
                };
                match done {
                    // A file system without hard links
                    Err(e) if what.contains("link") && matches!(e.raw_os_error(), Some(1 | 45 | 95)) => continue,
                    // macOS sometimes lists a file on exFAT that it then can't open by that name
                    Err(e) if cfg!(target_os = "macos") && e.kind() == std::io::ErrorKind::NotFound => {
                        println!("round {round}, {what}: {} was listed and can't be found", file.display());
                        continue;
                    }
                    other => other.map_err(|e| format!("{what}: {e}"))?,
                }
                *kinds.entry(what).or_default() += 1;
            }
            // A Mac writes its history a little later. So every other look comes at once and isn't judged, and the one after
            // it waits and shows that nothing got lost.
            let is_judged = !cfg!(target_os = "macos") || round % 2 == 1;
            if cfg!(target_os = "macos") && is_judged {
                std::thread::sleep(std::time::Duration::from_millis(2500));
            }
            let (changed, next) = changes::since(&journal, &mark, &inside, &list)?;
            let (now, folders) = kept_fresh(&inside, &list, &changed, 8)?;
            linked.look(&inside)?;
            let mut wrong = if is_judged { differences(&now, &scan(&inside, 8)?.0) } else { vec![] };
            of_linked += wrong.iter().filter(|w| linked.has(w)).count();
            wrong.retain(|w| !linked.has(w));
            bad += usize::from(!wrong.is_empty());
            wrong.iter().take(4).for_each(|w| println!("round {round}: {w}"));
            (list, mark, read) = (now, next, read + folders);
        }
        println!(
            "{rounds} rounds, {bad} with differences, {of_linked} times a file with several names; {} files and {} folders at the end; {read} folders read again in all; {kinds:?}",
            list.files(),
            list.folders.parent.len()
        );
        if bad > 0 { Err("not the same".into()) } else { Ok(()) }
    }

    /// The files with size and date, and the folders with theirs, as text.
    fn plain_lines(list: &List) -> Vec<String> {
        let mut out = vec![];
        for folder in 0..list.folders.parent.len() as u32 {
            let way = list.way(folder).join("\\");
            // The date of the topmost folder isn't kept for earlier snapshots
            out.push(if folder == 0 { "\\".into() } else { format!("{way}\\ {}", list.folders.changed.get(folder as usize)) });
            out.extend(list.files_in(folder).map(|f| format!("{way}\\{} {} {}", list.names.get(list.name[f]), list.size.get(f), list.changed.get(f))));
        }
        out
    }

    fn history(top: &Path, rounds: usize) -> Any<()> {
        use kopialens_disk::history::{after, at, changes, thinned, tidied, with_ended};
        let mut dice = Dice(0xD1B5_4A32_D192_ED03);
        for a in 0..25 {
            let folder = top.join(format!("Folder {a}")).join("deep");
            fs::create_dir_all(&folder)?;
            fs::create_dir_all(top.join(format!("empty {a}")))?;
            (0..10).try_for_each(|f| fs::write(folder.join(format!("file {f}.txt")), vec![b'x'; f * 10 + a]))?;
        }
        let mut list = scan(top, 4)?.0;
        let (mut past, mut truth, mut base, mut since) = (List::default(), vec![plain_lines(&list)], None::<List>, vec![]);
        let (mut rows, mut wrong) = (0, 0);
        for round in 1..=rounds as u32 {
            for step in 0..1 + dice.below(12) {
                let (folders, files) = all_below(top)?;
                let (folder, new) = (folders[dice.below(folders.len())].clone(), format!("n{round}-{step}"));
                let Some(file) = files.get(dice.below(files.len())).cloned() else { continue };
                let (kind, stamp) = (dice.below(9), std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + dice.below(9_000_000) as u64));
                match kind {
                    0 | 1 => fs::write(folder.join(&new), &new)?,
                    2 | 3 => {
                        fs::write(&file, format!("changed {new}"))?;
                        fs::File::options().write(true).open(&file)?.set_modified(stamp)?;
                    }
                    4 => fs::remove_file(&file)?,
                    5 => fs::create_dir_all(folder.join(format!("empty {new}")))?,
                    6 if folders.len() > 30 => fs::remove_dir_all(&folder)?,
                    7 => fs::rename(&folder, folder.with_file_name(format!("Renamed {new}")))?,
                    // A folder where a file was, and the other way round
                    _ => {
                        fs::remove_file(&file)?;
                        fs::create_dir(&file)?;
                    }
                }
            }
            let mut next = scan(top, 4)?.0;
            let some = changes(&list, &mut next, round, (&[], &[]));
            next.check()?;
            some.check()?;
            past = with_ended(&past, &some);
            past.check()?;
            rows += some.files();
            since.push(some);
            // Loading: the base, and all changes since put on top
            if dice.below(6) == 0 {
                (base, since) = (None, vec![]);
            }
            let again = match &base {
                Some(b) => since.iter().fold(tidied(at(b, &List::default(), u32::MAX - 1)), |l, c| after(&l, c)),
                None => tidied(at(&next, &List::default(), u32::MAX - 1)),
            };
            if base.is_none() {
                base = Some(tidied(at(&next, &List::default(), u32::MAX - 1)));
                since.clear();
            }
            again.check()?;
            let same = plain_lines(&again) == plain_lines(&next) && (0..next.files()).all(|f| again.from.get(f) == next.from.get(f));
            truth.push(plain_lines(&next));
            list = next;
            let bad: Vec<usize> = (0..truth.len()).filter(|n| plain_lines(&at(&list, &past, *n as u32 + 1)) != truth[*n]).collect();
            if !bad.is_empty() || !same {
                wrong += 1;
                println!("round {round}: snapshots {bad:?} are wrong, loading again is {}", if same { "right" } else { "wrong" });
                if let Some(n) = bad.first() {
                    let (mine, theirs) = (plain_lines(&at(&list, &past, *n as u32 + 1)), &truth[*n]);
                    mine.iter().filter(|l| !theirs.contains(l)).take(3).for_each(|l| println!("   too much: {l}"));
                    theirs.iter().filter(|l| !mine.contains(l)).take(3).for_each(|l| println!("   missing: {l}"));
                }
            }
            if wrong > 3 {
                break;
            }
        }
        // Every third snapshot stays
        let kept: Vec<u32> = (1..=truth.len() as u32).filter(|n| n % 3 == 0 || *n == truth.len() as u32).collect();
        let less = thinned(&past, &kept);
        less.check()?;
        let bad = kept.iter().filter(|n| plain_lines(&at(&list, &less, **n)) != truth[**n as usize - 1]).count();
        println!(
            "{} snapshots, {wrong} rounds with something wrong; {rows} rows of changes, {} in the past, {} after thinning to {} snapshots, {bad} of these wrong; {} files",
            truth.len(),
            past.files(),
            less.files(),
            kept.len(),
            list.files()
        );
        if wrong + bad > 0 { Err("not the same".into()) } else { Ok(()) }
    }

    fn record(top: &Path, at: &Path, days: usize, is_locked: bool) -> Any<()> {
        use kopialens_disk::record::{Keep, Record, Update, Way};
        use kopialens_index::table::Key;
        let key = || is_locked.then_some(Key([7; 32]));
        let (mut dice, keep, start) = (Dice(0xA076_1D64_78BD_642F), Keep::default(), 1_750_000_000i64);
        let fill = |from: usize| {
            (from..from + 300).try_for_each(|f| {
                fs::create_dir_all(top.join(format!("d{}", f % 17))).and_then(|_| fs::write(top.join(format!("d{}", f % 17)).join(format!("f{f}")), vec![b'y'; f]))
            })
        };
        fill(0)?;
        let mut record = Record::new(at, "volume".into(), top.display().to_string(), '\\', true, key());
        let (mut before, mut truth, mut wrong, mut most) = (None::<List>, std::collections::HashMap::<u32, Vec<String>>::new(), 0, 0);
        for day in 0..days as i64 {
            if day > 0 {
                for _ in 0..dice.below(14) {
                    let files = all_below(top)?.1;
                    let file = files[dice.below(files.len())].clone();
                    match dice.below(4) {
                        0 => fs::remove_file(&file)?,
                        1 => fs::rename(&file, file.with_file_name(format!("r{day}-{}", dice.below(999))))?,
                        2 => fs::write(&file, vec![b'z'; dice.below(4000)])?,
                        _ => fs::write(file.with_file_name(format!("n{day}-{}", dice.below(999))), b"new")?,
                    }
                }
            }
            // One day nearly everything is gone, and the next day it is back
            let (is_bad_day, aside) = (day == days as i64 / 2, top.with_extension("aside"));
            if is_bad_day {
                fs::create_dir_all(&aside)?;
                for n in 0..15 {
                    fs::rename(top.join(format!("d{n}")), aside.join(format!("d{n}")))?;
                }
            }
            let mut list = scan(top, 4)?.0;
            let is_snapshot = day % 4 != 2;
            let update = Update {
                before: before.as_ref(),
                forgets: (&[], &[]),
                held: vec![],
                forget: None,
                settings: serde_json::Value::Null,
                repositories: vec![],
                mark: serde_json::json!(day),
                at: start + day * 86_400,
                is_whole: true,
                snapshot: is_snapshot.then_some(Way::Folders),
                needed: &[],
                list: &mut list,
            };
            record.update(update, keep)?;
            record.tidy();
            if is_snapshot {
                truth.insert(record.manifest.last, plain_lines(&list));
            }
            let newest = record.manifest.snapshots.last().map(|s| s.is_doubted);
            if is_bad_day {
                (0..15).try_for_each(|n| fs::rename(aside.join(format!("d{n}")), top.join(format!("d{n}"))))?;
                println!("the day most was gone: doubted {newest:?}");
            }
            record = Record::open(at, key())?.ok_or("nothing was saved")?;
            let loaded = record.list()?;
            let is_same = plain_lines(&loaded) == plain_lines(&list);
            let bad: Vec<u32> =
                record.manifest.snapshots.iter().map(|s| s.number).filter(|n| record.snapshot(*n, &loaded).is_ok_and(|s| Some(&plain_lines(&s.list)) != truth.get(n))).collect();
            most = most.max(record.manifest.bytes);
            if !is_same || !bad.is_empty() {
                wrong += 1;
                println!("day {day}: the list is {}, snapshots {bad:?} are wrong", if is_same { "right" } else { "wrong" });
            }
            if wrong > 3 {
                break;
            }
            before = Some(loaded);
        }
        let numbers = |r: &Record| r.manifest.snapshots.iter().map(|s| ((s.at - start) / 86_400, s.number)).collect::<Vec<_>>();
        println!("snapshots by day and number: {:?}", numbers(&record));
        let was = record.list()?;
        let turned = record.reseal(&Key([7; 32]), !is_locked)?;
        record.tidy();
        let first = fs::read_dir(at.join("trees"))?.flatten().next().map(|t| fs::read(t.path().join("names.parquet"))).transpose()?.unwrap_or_default();
        let other = Record::open(at, (!is_locked).then_some(Key([7; 32])))?.ok_or("nothing is left")?;
        let is_same = plain_lines(&other.list()?) == plain_lines(&was)
            && other.manifest.snapshots.iter().all(|s| other.snapshot(s.number, &was).is_ok_and(|l| Some(&plain_lines(&l.list)) == truth.get(&s.number)));
        println!(
            "{days} days, {wrong} wrong; {} KB at most; turned round: {turned}, begins with {:?}, still the same: {is_same}; without the key: {}",
            most >> 10,
            String::from_utf8_lossy(&first[..4]),
            Record::open(at, None).map_or_else(|e| e.to_string(), |_| "opens".into())
        );
        if wrong > 0 || !is_same { Err("not the same".into()) } else { Ok(()) }
    }

    fn show(record: &Path, snapshot: u32, key: &str) -> Any<()> {
        use kopialens_disk::record::Record;
        let key = (key != "-").then_some(kopialens_index::table::Key([7; 32]));
        let record = Record::open(record, key)?.ok_or("nothing is there")?;
        let newest = record.list()?;
        let (list, held) = if snapshot == 0 { (newest, vec![]) } else { record.snapshot(snapshot, &newest).map(|s| (s.list, s.held))? };
        let way = |f: u32, name: &str| list.way(f).into_iter().chain([name]).filter(|n| !n.is_empty()).collect::<Vec<_>>().join("/");
        let (mut files, mut folders) = (serde_json::Map::new(), vec![]);
        for folder in 0..list.folders.parent.len() as u32 {
            list.files_in(folder).for_each(|f| {
                files.insert(way(folder, list.names.get(list.name[f])), serde_json::json!([list.size.get(f), list.changed.get(f)]));
            });
            folders.extend((folder > 0).then(|| way(folder, "")));
        }
        let held: Vec<_> = held.iter().map(|h| (way(h.0, ""), h.1, h.2)).collect();
        let snapshots: Vec<u32> = record.manifest.snapshots.iter().map(|s| s.number).collect();
        println!("{}", serde_json::json!({"files": files, "folders": folders, "held": held, "snapshots": snapshots}));
        Ok(())
    }

    fn groups(saved: &Path) -> Any<()> {
        use kopialens_disk::groups::{GROUPS, Setting, kept};
        let list = kopialens_disk::store::load(saved, None)?;
        let all: Vec<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        let way = |p: &str| p.split('\\').map(str::to_owned).collect::<Vec<_>>();
        let t = Instant::now();
        let own = [(way("Windows\\System32\\drivers"), Setting::Full), (way("Users\\Public"), Setting::Latest)];
        let out = kept(&list, &all, &own, true, true);
        println!(
            "{:.3} s; {} topmost folders, {} files of {} keep only their newest version",
            t.elapsed().as_secs_f64(),
            out.tops.len(),
            (0..list.folders.id.len() as u32).filter(|f| out.is_latest[*f as usize]).map(|f| list.files_in(f).len()).sum::<usize>(),
            list.files()
        );
        for group in GROUPS.iter().map(|g| Some(*g)).chain([None]) {
            let mine: Vec<u32> = out.tops.iter().filter(|t| t.1 == group).map(|t| t.0).collect();
            let files: usize = mine.iter().map(|f| list.files_below(*f).len()).sum();
            let mut largest = mine.clone();
            largest.sort_by_key(|f| std::cmp::Reverse(list.files_below(*f).len()));
            println!("  {group:?}: {} folders, {files} files: {}", mine.len(), largest.iter().take(5).map(|f| list.way(*f).join("\\")).collect::<Vec<_>>().join(" | "));
        }
        let is_latest = |p: &str| list.find(p.split('\\'), true).map(|f| out.is_latest[f as usize]);
        println!(
            "  drivers {:?}, System32 {:?}, AppData\\Roaming {:?}, Program Files {:?}",
            is_latest("Windows\\System32\\drivers"),
            is_latest("Windows\\System32"),
            is_latest("Users\\Default\\AppData\\Roaming"),
            is_latest("Program Files")
        );
        Ok(())
    }

    #[cfg(windows)]
    fn table(top: &Path, folder: &str) -> Any<()> {
        let (t, seen, stop) = (Instant::now(), Seen::default(), AtomicBool::new(false));
        let list = kopialens_disk::file_table::read(&changes::volume(top), &walk(4, &stop, &seen))?;
        list.check()?;
        println!(
            "table: {:.1} s, {} files, {} folders, {:.3} TB, {:.0} MB",
            t.elapsed().as_secs_f64(),
            list.files(),
            list.folders.id.len(),
            seen.bytes.load(Ordering::Relaxed) as f64 / 1e12,
            list.bytes() as f64 / 1e6
        );
        for f in list.subfolders(0) {
            println!("   {} files in {}", list.files_below(f).len(), list.folder_name(f));
        }
        for folder in folder.split('|').filter(|f| !f.is_empty()) {
            let t = Instant::now();
            let read = scan(&top.join(folder), 2)?.0;
            let at = list.find(folder.split('\\'), true).ok_or("the table doesn't know this folder")?;
            let from = list.way(at).join("\\") + "\\";
            let mine: Vec<String> = lines(&list).into_iter().filter_map(|(k, v)| Some(format!("{}: {v}", k.strip_prefix(&from)?))).collect();
            let theirs: std::collections::HashSet<String> = lines(&read).into_iter().map(|(k, v)| format!("{}: {v}", k.trim_start_matches('\\'))).collect();
            let more: Vec<&String> = mine.iter().filter(|l| !theirs.contains(*l)).collect();
            let own: std::collections::HashSet<&String> = mine.iter().collect();
            let less: Vec<&String> = theirs.iter().filter(|l| !own.contains(l)).collect();
            println!("{folder}: {} lines in the table, {} by reading in {:.1} s, {} and {} differ", mine.len(), theirs.len(), t.elapsed().as_secs_f64(), more.len(), less.len());
            more.iter().take(4).for_each(|l| println!("   table: {l}"));
            less.iter().take(4).for_each(|l| println!("   read:  {l}"));
        }
        Ok(())
    }

    fn drive(top: &Path, threads: usize) -> Any<()> {
        let journal = changes::open(top)?;
        let (mark, t) = (changes::now(&journal)?, Instant::now());
        let old = scan(top, threads)?.0;
        println!("first {:.2} s, {} files, {} folders", t.elapsed().as_secs_f64(), old.files(), old.folders.parent.len());
        std::thread::sleep(std::time::Duration::from_secs(8));
        let mut now = old;
        let mut mark = mark;
        for _ in 0..2 {
            let t = Instant::now();
            let (changed, next) = changes::since(&journal, &mark, top, &now)?;
            let asked = t.elapsed();
            let (list, folders) = kept_fresh(top, &now, &changed, threads)?;
            println!("fresh in {:.3} s, {:.3} s of it for the journal; {} folders changed, {folders} read", t.elapsed().as_secs_f64(), asked.as_secs_f64(), changed.len());
            println!("  {} files and {} folders became {} and {}", now.files(), now.folders.id.len(), list.files(), list.folders.id.len());
            gone(&now, &list, &changed);
            (now, mark) = (list, next);
        }
        let new = scan(top, threads)?.0;
        // What changed while the drive was read again belongs to neither list
        println!("{} files open for writing", changes::open_files(&mark));
        let (changed, _) = changes::since(&journal, &mark, top, &now)?;
        let busy: std::collections::HashSet<String> = [&now, &new]
            .iter()
            .flat_map(|l| (0..l.folders.id.len()).filter(|i| changed.contains(&l.folders.id[*i])).map(|i| format!("{}\\", l.way(i as u32).join("\\"))).collect::<Vec<_>>())
            .collect();
        // Only what lies directly in such a folder is left out, and the folder's own line
        let is_busy = |line: &str| {
            let path = line.split(": kept fresh").next().unwrap_or(line);
            let folder = path.strip_suffix('\\').unwrap_or(path).rsplit_once('\\').map_or("\\".to_owned(), |(f, _)| format!("{f}\\"));
            busy.contains(&folder) || busy.contains(path)
        };
        let wrong: Vec<String> = differences(&now, &new).into_iter().filter(|w| !is_busy(w)).collect();
        println!("{} differences outside of the {} folders that changed meanwhile", wrong.len(), busy.len());
        wrong.iter().take(12).for_each(|w| println!("  {w}"));
        Ok(())
    }

    fn follow(top: &Path, seconds: u64, is_wide: bool) -> Any<()> {
        let mut dice = Dice(0x2545_F491_4F6C_DD1D);
        let journal = changes::open(top)?;
        let mut mark = changes::now(&journal)?;
        let mut now = scan(top, 16)?.0;
        println!("{} files, {} folders", now.files(), now.folders.id.len());
        let (start, mut rounds, mut losses, mut slowest, mut failed) = (Instant::now(), 0, 0, 0.0f64, 0);
        while start.elapsed().as_secs() < seconds {
            let t = Instant::now();
            let (mut changed, next) = changes::since(&journal, &mark, top, &now)?;
            if is_wide {
                let f = &now.folders;
                changed.extend((0..200).map(|_| f.id[dice.below(f.id.len())]));
                for i in (1..f.id.len()).rev().filter(|i| f.parent[*i] != u32::MAX) {
                    if changed.contains(&f.id[i]) {
                        changed.insert(f.id[f.parent[i] as usize]);
                    }
                }
            }
            let list = kept_fresh(top, &now, &changed, 16)?.0;
            slowest = slowest.max(t.elapsed().as_secs_f64());
            rounds += 1;
            let was: std::collections::HashMap<u64, u8> = now.folders.id.iter().copied().zip(now.folders.state.iter().copied()).collect();
            for f in (0..list.folders.id.len()).filter(|f| list.folders.state[*f] != 0 && was.get(&list.folders.id[*f]) == Some(&0)) {
                failed += 1;
                let e = fs::read_dir(top.join(list.way(f as u32).join("\\"))).err();
                println!("  round {rounds}: couldn't be read any more: {} (now: {e:?})", list.way(f as u32).join("\\"));
            }
            if list.files() + 500 < now.files() {
                losses += 1;
                println!("  round {rounds}: {} files became {}, {} folders changed", now.files(), list.files(), changed.len());
                gone(&now, &list, &changed);
            }
            (now, mark) = (list, next);
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        println!(
            "{rounds} updates, the slowest {slowest:.3} s, {losses} large losses, {failed} folders that couldn't be read; {} files, {} open",
            now.files(),
            changes::open_files(&mark)
        );
        Ok(())
    }

    /// The topmost folders one list has and the next one doesn't.
    fn gone(now: &List, list: &List, changed: &ahash::AHashSet<u64>) {
        let ids: std::collections::HashMap<u64, u32> = list.folders.id.iter().enumerate().map(|(i, id)| (*id, i as u32)).collect();
        let (mut shown, mut i) = (0, 0u32);
        while (i as usize) < now.folders.id.len() && shown < 12 {
            if ids.contains_key(&now.folders.id[i as usize]) {
                i += 1;
                continue;
            }
            let up = now.folders.parent[i as usize];
            let after = ids.get(&now.folders.id[up as usize]).copied();
            println!(
                "  gone: {} ({:x}), {} files below; its parent {:x} changed {}, state {:?}, has {:?} files and {:?} folders now, had {} and {}",
                now.way(i).join("\\"),
                now.folders.id[i as usize],
                now.files_below(i).len(),
                now.folders.id[up as usize],
                changed.contains(&now.folders.id[up as usize]),
                after.map(|a| list.folders.state[a as usize]),
                after.map(|a| list.files_in(a).len()),
                after.map(|a| list.subfolders(a).count()),
                now.files_in(up).len(),
                now.subfolders(up).count()
            );
            shown += 1;
            i = now.folders.end[i as usize];
        }
    }

    fn against(top: &Path, rules: &str, folders: &[String]) -> Any<()> {
        let texts: Vec<String> = if rules == "-" { vec![] } else { fs::read_to_string(rules)?.lines().map(str::to_owned).collect() };
        let t = Instant::now();
        let list = kopialens_disk::store::load(top, None)?;
        println!("loaded in {:.3} s: {} files, {} folders, {:.0} MB in memory", t.elapsed().as_secs_f64(), list.files(), list.folders.parent.len(), list.bytes() as f64 / 1e6);
        let drive = format!("{}:", top.file_name().unwrap_or_default().to_string_lossy());
        let indexes: Vec<Index> = folders.iter().map(|f| Index::load(Store::open(Path::new(f), None)?, &HashMap::new())).collect::<kopialens_index::Result<_>>()?;
        let t = Instant::now();
        let known: Vec<Arc<Rule>> = texts.iter().filter_map(|r| Some(Arc::new(Rule::new(r).ok()?))).collect();
        let every: Vec<u32> = (0..known.len() as u32).collect();
        let sides: Vec<Side> = indexes
            .iter()
            .map(|index| {
                let covered = index.sources.iter().enumerate().filter_map(|(s, source)| {
                    let way = source.root.strip_prefix(&drive)?;
                    let folder = list.find(way.split('\\'), true)?;
                    let newest = index.snapshots.start[index.snapshots.of(s).next()?] / 1_000_000;
                    Some(Covered { folder, way: vec![], out: None, newest, layers: vec![Layer { folder, from: 0, rules: every.clone() }], limits: vec![] })
                });
                Side {
                    index,
                    tops: index.find_parts('\\', &drive).iter().map(|f| f.path).collect(),
                    counts: vec![true; index.sources.len()],
                    covered: covered.collect(),
                    any_snapshot: false,
                }
            })
            .collect();
        sides.iter().for_each(|s| println!("{} rows, {} sources on this drive, {} rules", s.index.rows.name.len(), s.covered.len(), known.len()));
        println!("ready in {:.3} s", t.elapsed().as_secs_f64());
        for _ in 0..3 {
            let t = Instant::now();
            let all = compare(&list, &known, &sides, &|_| 0, i64::MAX);
            let took = t.elapsed();
            let t = Instant::now();
            let sums = all.sums(&list, 0..list.files());
            println!("compared in {:.3} s, summed up in {:.4} s", took.as_secs_f64(), t.elapsed().as_secs_f64());
            STATES.iter().zip(sums).for_each(|(s, n)| print!("  {s:?} {} ({:.1} GB)", n.files, n.bytes as f64 / 1e9));
            println!();
        }
        literally(&list, &known, &sides, &compare(&list, &known, &sides, &|_| 0, i64::MAX))
    }

    /// Works some files out one by one, as kopia goes through its rules, and compares.
    fn literally(list: &List, rules: &[Arc<Rule>], sides: &[Side], all: &kopialens_disk::compare::Compared) -> Any<()> {
        use kopialens_disk::compare::State;
        use rayon::prelude::*;
        let rules: Vec<Rule> = rules.iter().map(|r| r.as_ref().clone()).collect();
        let (t, some) = (Instant::now(), (0..list.files()).into_par_iter().step_by(97));
        let wrong: Vec<String> = some
            .filter(|f| all.state(*f) > State::Changed)
            .filter_map(|f| {
                let folder = list.folder_of(f);
                let mut best = (State::Nowhere, None);
                for covered in sides.iter().flat_map(|s| &s.covered).filter(|c| c.folder <= folder && folder < list.folders.end[c.folder as usize]) {
                    let way = list.way(folder)[list.way(covered.folder).len()..].iter().map(|n| n.to_string()).chain([list.names.get(list.name[f]).to_owned()]).collect::<Vec<_>>();
                    let out = (1..=way.len()).find_map(|n| {
                        let path: Vec<char> = way[..n].iter().flat_map(|p| std::iter::once('/').chain(p.chars())).collect();
                        kopialens_index::ignore::leaves_out(&rules, &path, n < way.len())
                    });
                    let is_new = list.changed.get(f).max(list.created.get(f)) > covered.newest;
                    let now = match out {
                        Some(rule) => (State::LeftOut, Some(rule as u32)),
                        None => (if is_new { State::New } else { State::Missed }, None),
                    };
                    let rank = |a: (State, Option<u32>)| (a.0, a.1.unwrap_or(u32::MAX));
                    best = if rank(now) < rank(best) { now } else { best };
                }
                let mine = (all.state(f), all.rule(f));
                (mine != best).then(|| format!("{}\\{}: {mine:?}, one by one {best:?}", list.way(folder).join("\\"), list.names.get(list.name[f])))
            })
            .collect();
        println!("{} of a sample of {} files come out different one by one ({:.1} s)", wrong.len(), list.files() / 97, t.elapsed().as_secs_f64());
        wrong.iter().take(8).for_each(|w| println!("  {w}"));
        if wrong.is_empty() { Ok(()) } else { Err("not the same".into()) }
    }

    pub fn main() -> Any<()> {
        let given: Vec<String> = std::env::args().skip(1).collect();
        let threads = |i: usize| given.get(i).and_then(|t| t.parse().ok()).unwrap_or(16);
        match given.first().map(String::as_str) {
            Some("scan") => {
                let t = Instant::now();
                let (list, seen) = scan(Path::new(&given[1]), threads(2))?;
                println!(
                    "{:.2} s; {} files, {} folders, {} names, {:.1} GB, {} unreadable; {:.0} MB in memory ({:.0} of it names)",
                    t.elapsed().as_secs_f64(),
                    list.files(),
                    list.folders.parent.len(),
                    list.names.len(),
                    seen.bytes.load(Ordering::Relaxed) as f64 / 1e9,
                    seen.unreadable.load(Ordering::Relaxed),
                    list.bytes() as f64 / 1e6,
                    list.names.bytes() as f64 / 1e6
                );
                if let Some(to) = given.get(3) {
                    let t = Instant::now();
                    let size = kopialens_disk::store::save(&list, Path::new(to), None)?;
                    println!("saved in {:.2} s, {:.1} MB", t.elapsed().as_secs_f64(), size as f64 / 1e6);
                }
                Ok(())
            }
            Some("fresh") => fresh(Path::new(&given[1]), given.get(2).and_then(|r| r.parse().ok()).unwrap_or(60)),
            Some("history") => history(Path::new(&given[1]), given.get(2).and_then(|r| r.parse().ok()).unwrap_or(40)),
            Some("record") => record(Path::new(&given[1]), Path::new(&given[2]), given.get(3).and_then(|r| r.parse().ok()).unwrap_or(60), given.len() > 4),
            Some("groups") => groups(Path::new(&given[1])),
            Some("closed") => {
                let list = scan(Path::new(&given[1]), threads(2))?.0;
                let f = &list.folders;
                (0..f.id.len()).filter(|i| f.state[*i] != 0).for_each(|i| println!("{} /{}", f.state[i], list.way(i as u32).join("/")));
                Ok(())
            }
            Some("job") => std::process::exit(kopialens_disk::job::main()),
            Some("show") => show(Path::new(&given[1]), given[2].parse()?, &given[3]),
            #[cfg(windows)]
            Some("table") => table(Path::new(&given[1]), given.get(2).map_or("", String::as_str)),
            Some("drive") => drive(Path::new(&given[1]), threads(2)),
            Some("compare") => against(Path::new(&given[1]), &given[2], &given[3..]),
            Some("follow") => follow(Path::new(&given[1]), given.get(2).and_then(|s| s.parse().ok()).unwrap_or(25), given.len() > 3),
            Some("twice") => {
                let old = kopialens_disk::store::load(Path::new(&given[2]), None)?;
                let mut ids: Vec<(u64, u32)> = old.folders.id.iter().enumerate().map(|(i, id)| (*id, i as u32)).collect();
                ids.sort_unstable();
                let twice: Vec<u32> = ids.chunk_by(|a, b| a.0 == b.0).filter(|c| c.len() > 1).flatten().map(|f| f.1).collect();
                let changed = twice.iter().flat_map(|f| [*f, old.folders.parent[*f as usize]]).map(|f| old.folders.id[f as usize]).collect();
                let (now, read) = kept_fresh(Path::new(&given[1]), &old, &changed, 16)?;
                println!(
                    "{} folders in {} places, {read} read again: {} files and {} folders became {} and {}",
                    twice.len(),
                    ids.len(),
                    old.files(),
                    old.folders.id.len(),
                    now.files(),
                    now.folders.id.len()
                );
                twice.iter().take(6).for_each(|f| println!("  {:x} {}", old.folders.id[*f as usize], old.way(*f).join("\\")));
                Ok(())
            }
            Some("memory") => {
                let step = |text: &str| {
                    println!("{text}");
                    let _ = std::io::stdin().read_line(&mut String::new());
                };
                step("before");
                for round in 1..=3 {
                    let list = kopialens_disk::store::load(Path::new(&given[1]), None)?;
                    step(&format!("loaded, {} files, says {} MB", list.files(), list.bytes() / 1_000_000));
                    drop(list);
                    step(&format!("let go, round {round}"));
                }
                Ok(())
            }
            _ => Err("proof scan | fresh | drive | memory | compare".into()),
        }
    }
}
