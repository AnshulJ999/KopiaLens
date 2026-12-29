//! A drive over time. Each file stands in the list once for every version it had, with the first and the last snapshot
//! that hold it, so a file that never changes takes no more room however many snapshots there are.
//!
//! The newest list has no end for its rows. What is over stands in a tree of its own, the past. The way from one state
//! of the list to the next is a tree as well: the rows that came, and those that went.
//!
//! All goes by paths, as in a backup: a folder that was moved is gone in one place and new in the other.

use std::ops::Range;

use kopialens_index::column::{Column, NONE, Sizes};
use kopialens_index::text::Names;

use crate::compare::same_names;
use crate::list::{Folders, List, Times};

/// A row that is about a folder: that it was there, and its date. Its size is the folder's own number.
pub const FOLDER_ROW: u32 = 1 << 31;
/// Where such a row has the folder's state.
const STATE: u32 = 28;
/// Stands for the last snapshot of a row that is still there.
pub const STILL: u32 = u32::MAX;
/// Stands for the last snapshot of a row that was in none.
const NEVER: u32 = 0;

/// The names of two lists together, and the number each name has there.
struct Joint {
    names: Names,
    a: Vec<u32>,
    b: Vec<u32>,
}

/// The new numbers of `count` names after some were put in at these places.
pub(crate) fn moved(count: usize, places: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(count);
    for (i, place) in places.iter().enumerate() {
        out.extend(out.len() as u32 + i as u32..*place);
    }
    out.extend(out.len() as u32 + places.len() as u32..(count + places.len()) as u32);
    out
}

impl Joint {
    fn new(a: &Names, b: &Names) -> Joint {
        let same = same_names(b, a);
        let new: Vec<&str> = same.iter().enumerate().filter(|(_, n)| **n == NONE).map(|(i, _)| b.get(i as u32)).collect();
        let (names, places) = a.with(&new);
        let (a, mut places) = (moved(a.len(), &places), places.into_iter());
        let b = same.into_iter().map(|n| if n == NONE { places.next().unwrap_or(0) } else { a[n as usize] }).collect();
        Joint { names, a, b }
    }
}

/// One row, wherever it comes from.
#[derive(Clone, Copy, Debug)]
struct Row {
    name: u32,
    size: u64,
    changed: i64,
    created: i64,
    attributes: u32,
    from: u32,
    until: u32,
}

impl Row {
    fn of(list: &List, numbers: &[u32], at: usize) -> Row {
        Row {
            name: numbers[list.name[at] as usize],
            size: list.size.get(at),
            changed: list.changed.get(at),
            created: list.created.get(at),
            attributes: list.attributes.get(at),
            from: at_or(&list.from, at, 1),
            until: at_or(&list.until, at, STILL),
        }
    }

    /// The row that tells of a folder.
    fn of_folder(list: &List, numbers: &[u32], folder: u32) -> Row {
        let (f, i) = (&list.folders, folder as usize);
        let state = u32::from(f.state[i] & 7) << STATE;
        Row { name: numbers[f.name[i] as usize], size: f.id[i], changed: f.changed.get(i), created: 0, attributes: FOLDER_ROW | state, from: at_or(&f.from, i, 1), until: STILL }
    }

    fn is_folder(&self) -> bool {
        self.attributes & FOLDER_ROW != 0
    }

    fn is_in(&self, snapshot: u32) -> bool {
        self.from <= snapshot && snapshot <= self.until
    }
}

fn at_or(column: &Column, at: usize, usual: u32) -> u32 {
    if column.is_empty() { usual } else { column.get(at) }
}

/// Makes a list from the top down. Folders of a thin one are only there when something in them is.
#[derive(Default)]
struct Growing {
    folders: Folders,
    dates: Vec<i64>,
    from: Vec<u32>,
    rows: Vec<Row>,
    /// The folders that are open, with their number once they are in the list.
    open: Vec<(Row, Option<u32>)>,
}

impl Growing {
    fn enter(&mut self, folder: Row, is_thin: bool) {
        self.open.push((folder, None));
        if !is_thin {
            self.settle();
        }
    }

    fn settle(&mut self) {
        for i in 0..self.open.len() {
            if self.open[i].1.is_some() {
                continue;
            }
            let (row, f) = (self.open[i].0, &mut self.folders);
            let number = f.parent.len() as u32;
            f.parent.push(if i == 0 { NONE } else { self.open[i - 1].1.unwrap_or(NONE) });
            f.name.push(row.name);
            f.end.push(number + 1);
            f.first.push(self.rows.len() as u32);
            f.id.push(row.size);
            f.state.push((row.attributes >> STATE & 7) as u8);
            self.dates.push(row.changed);
            self.from.push(row.from);
            self.open[i].1 = Some(number);
        }
    }

    fn row(&mut self, row: Row) {
        self.settle();
        self.rows.push(row);
    }

    fn leave(&mut self) {
        if let Some((_, Some(number))) = self.open.pop() {
            self.folders.end[number as usize] = self.folders.parent.len() as u32;
        }
    }

    fn done(mut self, names: Names) -> List {
        self.folders.first.push(self.rows.len() as u32);
        self.folders.changed = Times::new(self.dates);
        self.folders.from = Column::new(self.from);
        let rows = self.rows;
        List {
            names,
            folders: self.folders,
            name: rows.iter().map(|r| r.name).collect(),
            size: Sizes::new(rows.iter().map(|r| r.size).collect()),
            changed: Times::new(rows.iter().map(|r| r.changed).collect()),
            created: Times::new(rows.iter().map(|r| r.created).collect()),
            attributes: Column::new(rows.iter().map(|r| r.attributes).collect()),
            from: Column::new(rows.iter().map(|r| r.from).collect()),
            until: Column::new(rows.iter().map(|r| r.until).collect()),
        }
    }
}

/// The parts of a sorted range with the same name.
fn same_name<'a>(list: &'a List, numbers: &'a [u32], range: Range<usize>) -> impl Iterator<Item = (u32, Range<usize>)> + 'a {
    let mut at = range.start;
    std::iter::from_fn(move || {
        let name = *list.name.get(at).filter(|_| at < range.end)?;
        let from = at;
        while at < range.end && list.name[at] == name {
            at += 1;
        }
        Some((numbers[name as usize], from..at))
    })
}

/// A folder in two trees.
type Pair = (Option<u32>, Option<u32>);

/// Goes through two sorted lists side by side.
fn side_by_side<A, B>(a: impl Iterator<Item = (u32, A)>, b: impl Iterator<Item = (u32, B)>, mut each: impl FnMut(u32, Option<A>, Option<B>)) {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    loop {
        let next = match (a.peek(), b.peek()) {
            (None, None) => return,
            (Some(x), None) => x.0,
            (None, Some(y)) => y.0,
            (Some(x), Some(y)) => x.0.min(y.0),
        };
        let (x, y) = (a.next_if(|x| x.0 == next), b.next_if(|y| y.0 == next));
        each(next, x.map(|x| x.1), y.map(|y| y.1));
    }
}

fn named_folders<'a>(list: &'a List, numbers: &'a [u32], folder: Option<u32>) -> impl Iterator<Item = (u32, u32)> + 'a {
    folder.into_iter().flat_map(|f| list.subfolders(f)).map(|f| (numbers[list.folders.name[f as usize] as usize], f))
}

/// What two trees are put together for.
#[derive(Clone, Copy, PartialEq)]
enum For {
    /// A list and the changes since: the list as it is after them.
    Now,
    /// A list and its past: what one snapshot held.
    Snapshot(u32),
    /// Two trees of rows: all rows of both.
    All,
}

impl For {
    /// Of all rows with one name those that stay. `b`: the ones of the second tree.
    fn pick(self, a: &mut Vec<Row>, b: Vec<Row>) {
        match self {
            For::Now if b.is_empty() => {}
            For::Now => *a = b.into_iter().filter(|r| r.until == STILL).collect(),
            For::Snapshot(n) => {
                a.extend(b);
                a.retain(|r| r.is_in(n));
            }
            For::All => {
                a.extend(b);
                a.sort_by_key(|r| (r.until, r.from));
            }
        }
    }
}

fn merge(a: &List, b: &List, what: For) -> List {
    enum Step {
        Enter(Row, Option<u32>, Option<u32>),
        Leave,
    }
    let joint = Joint::new(&a.names, &b.names);
    let mut out = Growing::default();
    let top = Row::of_folder(a, &joint.a, 0);
    let mut open = vec![Step::Enter(top, Some(0), (!b.folders.parent.is_empty()).then_some(0))];
    while let Some(step) = open.pop() {
        let Step::Enter(row, in_a, in_b) = step else {
            out.leave();
            continue;
        };
        out.enter(row, what == For::All);
        let rows_of = |list: &List, folder: Option<u32>| folder.map_or(0..0, |f| list.files_in(f));
        // Rows about folders, which decide what is gone into next
        let mut about: Vec<(u32, Vec<Row>)> = vec![];
        side_by_side(same_name(a, &joint.a, rows_of(a, in_a)), same_name(b, &joint.b, rows_of(b, in_b)), |name, x, y| {
            let (mut mine, mut folders) = (vec![], vec![]);
            let mut theirs = vec![];
            for i in x.into_iter().flatten() {
                mine.push(Row::of(a, &joint.a, i));
            }
            for i in y.into_iter().flatten() {
                let row = Row::of(b, &joint.b, i);
                if row.is_folder() && what != For::All { folders.push(row) } else { theirs.push(row) }
            }
            what.pick(&mut mine, theirs);
            mine.into_iter().for_each(|r| out.row(r));
            if !folders.is_empty() {
                about.push((name, folders));
            }
        });
        // Folders of either tree, and those only a row tells of
        let mut next = vec![];
        let mut both: Vec<(u32, Pair)> = vec![];
        side_by_side(named_folders(a, &joint.a, in_a), named_folders(b, &joint.b, in_b), |name, x, y| both.push((name, (x, y))));
        side_by_side(both.into_iter(), about.into_iter(), |_, found, rows| {
            let (x, y) = found.unwrap_or_default();
            let mut row: Vec<Row> = x.map(|f| Row::of_folder(a, &joint.a, f)).into_iter().collect();
            if what == For::All {
                row.extend(y.filter(|_| row.is_empty()).map(|f| Row::of_folder(b, &joint.b, f)));
            } else {
                what.pick(&mut row, rows.unwrap_or_default());
            }
            if let Some(row) = row.first() {
                next.push(Step::Enter(*row, x, y));
            }
        });
        open.push(Step::Leave);
        open.extend(next.into_iter().rev());
    }
    out.done(joint.names)
}

/// The list after some changes.
pub fn after(list: &List, changes: &List) -> List {
    let mut out = merge(list, changes, For::Now);
    // Nothing in the list is over
    out.until = Column::default();
    out
}

/// What a snapshot held.
pub fn at(list: &List, past: &List, snapshot: u32) -> List {
    merge(list, past, For::Snapshot(snapshot))
}

/// The past with what some changes ended.
pub fn with_ended(past: &List, changes: &List) -> List {
    let ended = keep_rows(changes, |_, r| r.until != STILL && r.until != NEVER);
    if past.folders.parent.is_empty() { ended } else { merge(past, &ended, For::All) }
}

/// The past without the rows that no snapshot of these needs any more.
pub fn thinned(past: &List, kept: &[u32]) -> List {
    let mut kept = kept.to_vec();
    kept.sort_unstable();
    keep_rows(past, |_, r| kept.get(kept.partition_point(|k| *k < r.from)).is_some_and(|k| *k <= r.until))
}

/// The past without what lay in some of its folders.
pub fn forgotten(past: &List, folders: &[bool]) -> List {
    if past.folders.parent.is_empty() { List::default() } else { keep_rows(past, |folder, _| !folders[folder as usize]) }
}

/// What stays of a folder.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stays {
    Whole,
    /// Only the folder itself.
    Empty,
    Nothing,
}

/// A list with less in it.
pub fn pruned(list: &List, stays: impl Fn(u32) -> Stays) -> List {
    let same: Vec<u32> = (0..list.names.len() as u32).collect();
    let (mut out, mut end, mut folder) = (Growing::default(), vec![], 0);
    while (folder as usize) < list.folders.parent.len() {
        while end.last().is_some_and(|e| *e <= folder) {
            end.pop();
            out.leave();
        }
        let what = if folder == 0 { Stays::Whole } else { stays(folder) };
        let after = list.folders.end[folder as usize];
        if what != Stays::Nothing {
            out.enter(Row::of_folder(list, &same, folder), false);
        }
        match what {
            Stays::Whole => {
                list.files_in(folder).for_each(|i| out.row(Row::of(list, &same, i)));
                end.push(after);
                folder += 1;
            }
            Stays::Empty => {
                out.leave();
                folder = after;
            }
            Stays::Nothing => folder = after,
        }
    }
    end.iter().for_each(|_| out.leave());
    let mut out = fit(out.done(Names::default()), &list.names);
    if list.until.is_empty() {
        out.until = Column::default();
    }
    out
}

/// A tree with some of its rows, and only the names and folders these need.
fn keep_rows(tree: &List, keep: impl Fn(u32, &Row) -> bool) -> List {
    let same: Vec<u32> = (0..tree.names.len() as u32).collect();
    let mut out = Growing::default();
    let mut end = vec![];
    for folder in 0..tree.folders.parent.len() as u32 {
        while end.last().is_some_and(|e| *e <= folder) {
            end.pop();
            out.leave();
        }
        end.push(tree.folders.end[folder as usize]);
        out.enter(Row::of_folder(tree, &same, folder), folder != 0);
        tree.files_in(folder).map(|i| Row::of(tree, &same, i)).filter(|r| keep(folder, r)).for_each(|r| out.row(r));
    }
    end.iter().for_each(|_| out.leave());
    fit(out.done(Names::default()), &tree.names)
}

/// Gives a list only the names it uses. Its numbers are those of `names`.
fn fit(mut list: List, names: &Names) -> List {
    let mut number = vec![NONE; names.len()];
    list.name.iter().chain(&list.folders.name).for_each(|n| number[*n as usize] = 0);
    let mut own = Names::default();
    for (i, n) in number.iter_mut().enumerate().filter(|(_, n)| **n == 0) {
        *n = own.len() as u32;
        own.push(names.get(i as u32));
    }
    own.shrink();
    list.name.iter_mut().chain(&mut list.folders.name).for_each(|n| *n = number[*n as usize]);
    list.names = own;
    list
}

/// The same list with only the names that are still used.
pub fn tidied(mut list: List) -> List {
    let names = std::mem::take(&mut list.names);
    fit(list, &names)
}

/// What is different between two lists: rows that are only in the second have no end, those only in the first have one. A
/// file that changed stands there twice.
pub fn between(old: &List, new: &List) -> List {
    // Higher than any number the rows have already
    const LAST: u32 = STILL - 2;
    let (all, ..) = compared(old, new, LAST, (&[], &[]));
    // Where only an attribute changed there is one row, and nothing went
    keep_rows(&all, |_, r| r.until != STILL || r.from > LAST)
}

/// Compares a list with the one before it, gives each row of it the first snapshot that holds its version, and returns
/// what changed.
///
/// `last`: the number of the newest snapshot. `forgets`: folders, of the old and the new list, whose earlier files aren't
/// kept.
pub fn changes(old: &List, new: &mut List, last: u32, forgets: (&[bool], &[bool])) -> List {
    let (out, from, folders_from) = compared(old, new, last, forgets);
    new.from = Column::new(from);
    new.folders.from = Column::new(folders_from);
    out
}

/// The rows that changed, and the first snapshot of each file and folder of the new list.
fn compared(old: &List, new: &List, last: u32, forgets: (&[bool], &[bool])) -> (List, Vec<u32>, Vec<u32>) {
    let joint = Joint::new(&old.names, &new.names);
    let next = last + 1;
    let (mut from, mut folders_from) = (vec![next; new.files()], vec![next; new.folders.parent.len()]);
    let mut out = Growing::default();
    let does_forget = |f: Pair| f.0.is_some_and(|f| forgets.0.get(f as usize) == Some(&true)) || f.1.is_some_and(|f| forgets.1.get(f as usize) == Some(&true));
    let over = |mut row: Row, is_forgotten: bool| {
        row.until = if row.from <= last && !is_forgotten { last } else { NEVER };
        row
    };
    let mut open: Vec<Option<Pair>> = vec![Some((Some(0), Some(0)))];
    folders_from[0] = at_or(&old.folders.from, 0, 1);
    while let Some(step) = open.pop() {
        let Some((was, is)) = step else {
            out.leave();
            continue;
        };
        let here = is.map(|f| Row::of_folder(new, &joint.b, f)).or(was.map(|f| Row::of_folder(old, &joint.a, f)));
        let Some(here) = here else { continue };
        out.enter(here, true);
        let is_forgotten = does_forget((was, is));
        let mut rows: Vec<Row> = vec![];
        let rows_of = |list: &List, folder: Option<u32>| folder.map_or(0..0, |f| list.files_in(f));
        side_by_side(same_name(old, &joint.a, rows_of(old, was)), same_name(new, &joint.b, rows_of(new, is)), |_, x, y| {
            let (x, y) = (x.unwrap_or(0..0), y.unwrap_or(0..0));
            // Names that aren't proper text can be equal here. Then all of them count as one
            let pairs: Vec<(Row, Row)> = x.clone().zip(y.clone()).map(|(i, j)| (Row::of(old, &joint.a, i), Row::of(new, &joint.b, j))).collect();
            if x.len() == y.len() && pairs.iter().all(|(o, n)| o.size == n.size && o.changed == n.changed) {
                y.clone().zip(&pairs).for_each(|(j, (o, _))| from[j] = o.from);
                if pairs.iter().any(|(o, n)| o.created != n.created || o.attributes != n.attributes) {
                    rows.extend(pairs.iter().map(|(o, n)| Row { from: o.from, until: STILL, ..*n }));
                }
                return;
            }
            rows.extend(x.map(|i| over(Row::of(old, &joint.a, i), is_forgotten)));
            rows.extend(y.map(|j| Row { from: next, until: STILL, ..Row::of(new, &joint.b, j) }));
        });
        let mut below = vec![];
        side_by_side(named_folders(old, &joint.a, was), named_folders(new, &joint.b, is), |_, x, y| {
            let (o, n) = (x.map(|f| Row::of_folder(old, &joint.a, f)), y.map(|f| Row { from: next, ..Row::of_folder(new, &joint.b, f) }));
            match (o, n) {
                (Some(o), Some(n)) if o.changed == n.changed => {
                    folders_from[y.unwrap_or(0) as usize] = o.from;
                    if o.size != n.size || o.attributes != n.attributes {
                        rows.push(Row { from: o.from, ..n });
                    }
                }
                (o, n) => {
                    rows.extend(o.map(|o| over(o, does_forget((x, y)) && is_forgotten)));
                    rows.extend(n);
                }
            }
            below.push(Some((x, y)));
        });
        rows.sort_by_key(|r| (r.name, r.until));
        rows.into_iter().for_each(|r| out.row(r));
        open.push(None);
        open.extend(below.into_iter().rev());
    }
    (fit(out.done(Names::default()), &joint.names), from, folders_from)
}
