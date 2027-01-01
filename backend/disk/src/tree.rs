//! Puts what a walk found and what stayed of the old list together into a new list.

use ahash::{AHashMap, AHashSet};
use kopialens_index::column::{Column, NONE, Sizes};
use kopialens_index::text::Names;
use rayon::prelude::*;

use crate::list::{Folders, List, Times};
use crate::walk::{Content, Met, Part};

/// All names in order, and how to find the number of one.
struct Numbers<'a> {
    names: Names,
    fresh: AHashMap<&'a str, u32>,
    /// The new number of each name of the old list. Empty: all stayed the same.
    moved: Vec<u32>,
}

impl<'a> Numbers<'a> {
    fn new(parts: &'a [Part], old: Option<&List>) -> Self {
        let mut found: AHashSet<&str> = parts
            .par_iter()
            .map(|p| (0..p.names.len()).map(|i| p.names.get(i)).chain((0..p.folder_names.len()).map(|i| p.folder_names.get(i))).collect::<AHashSet<&str>>())
            .reduce(AHashSet::new, |a, b| {
                let (mut large, small) = if a.len() > b.len() { (a, b) } else { (b, a) };
                large.extend(small);
                large
            });
        let mut fresh = AHashMap::new();
        let Some(old) = old else {
            let mut sorted: Vec<&str> = found.drain().collect();
            sorted.par_sort_unstable();
            let mut names = Names::default();
            sorted.iter().for_each(|n| names.push(n));
            names.shrink();
            fresh.extend(sorted.into_iter().enumerate().map(|(i, n)| (n, i as u32)));
            return Numbers { names, fresh, moved: vec![] };
        };
        let mut new = vec![];
        for name in found {
            match old.names.find(name) {
                Some(number) => {
                    fresh.insert(name, number);
                }
                None => new.push(name),
            }
        }
        new.sort_unstable();
        let (names, places) = old.names.with(&new);
        // The names before the place where a new one stands keep their numbers, the others move on by one each time
        let mut moved = vec![];
        if !new.is_empty() {
            moved = crate::history::moved(old.names.len(), &places);
            fresh.values_mut().for_each(|n| *n = moved[*n as usize]);
            fresh.extend(new.into_iter().zip(places));
        }
        Numbers { names, fresh, moved }
    }

    #[inline]
    fn of_old(&self, number: u32) -> u32 {
        self.moved.get(number as usize).copied().unwrap_or(number)
    }

    #[inline]
    fn of(&self, name: &str) -> u32 {
        self.fresh.get(name).copied().unwrap_or(0)
    }
}

/// `count`: how many folders were met.
pub(crate) fn put_together(parts: &[Part], count: usize, old: Option<&List>) -> List {
    let numbers = Numbers::new(parts, old);
    let mut met: Vec<Option<(&Met, usize, u32)>> = vec![None; count];
    for (p, part) in parts.iter().enumerate() {
        for (i, m) in part.met.iter().enumerate() {
            met[m.number as usize] = Some((m, p, numbers.of(part.folder_names.get(i))));
        }
    }

    // The folders in each folder, in the order of their names
    let mut sorted: Vec<(u32, u32, u32)> = met.iter().flatten().filter(|(m, ..)| m.parent != NONE).map(|(m, _, name)| (m.parent, *name, m.number)).collect();
    sorted.par_sort_unstable();
    let mut starts = vec![0u32; count + 1];
    sorted.iter().for_each(|s| starts[s.0 as usize + 1] += 1);
    (1..=count).for_each(|i| starts[i] += starts[i - 1]);

    let mut f = Folders::default();
    let (mut name, mut size, mut changed, mut created, mut attributes) = (vec![], vec![], vec![], vec![], vec![]);
    let mut dates = vec![];
    let mut files: Vec<(u32, usize)> = vec![];
    // A folder to begin with the number of the one above, or one to end
    let mut open: Vec<(u32, u32, bool)> = vec![(0, NONE, false)];
    while let Some((number, above, is_done)) = open.pop() {
        if is_done {
            f.end[above as usize] = f.parent.len() as u32;
            continue;
        }
        let Some((m, part, called)) = met[number as usize] else { continue };
        let mine = f.parent.len() as u32;
        f.parent.push(above);
        f.name.push(called);
        f.end.push(mine + 1);
        f.first.push(name.len() as u32);
        f.id.push(m.id);
        f.state.push(m.state);
        dates.push(m.changed);
        let mut keep = |range: std::ops::Range<usize>, old: &List| {
            for i in range {
                name.push(numbers.of_old(old.name[i]));
                size.push(old.size.get(i));
                changed.push(old.changed.get(i));
                created.push(old.created.get(i));
                attributes.push(old.attributes.get(i));
            }
        };
        match (m.content, old) {
            (Content::Files(from), Some(old)) => keep(old.files_in(from), old),
            (Content::All(from), Some(old)) => {
                let (of, start) = (&old.folders, f.first[mine as usize]);
                keep(old.files_below(from), old);
                let end = of.end[from as usize];
                f.end[mine as usize] = mine + end - from;
                for i in from as usize + 1..end as usize {
                    f.parent.push(of.parent[i] - from + mine);
                    f.name.push(numbers.of_old(of.name[i]));
                    f.end.push(of.end[i] - from + mine);
                    f.first.push(of.first[i] - of.first[from as usize] + start);
                    f.id.push(of.id[i]);
                    f.state.push(of.state[i]);
                    dates.push(of.changed.get(i));
                }
            }
            _ => {
                let part = &parts[part];
                files.clear();
                files.extend((m.first..m.first + m.files).map(|i| (numbers.of(part.names.get(i)), i)));
                files.sort_unstable();
                for (n, i) in &files {
                    name.push(*n);
                    size.push(part.size[*i]);
                    changed.push(part.changed[*i]);
                    created.push(part.created[*i]);
                    attributes.push(part.attributes[*i]);
                }
            }
        }
        let below = &sorted[starts[number as usize] as usize..starts[number as usize + 1] as usize];
        if !below.is_empty() {
            open.push((number, mine, true));
            open.extend(below.iter().rev().map(|s| (s.2, mine, false)));
        }
    }
    f.first.push(name.len() as u32);
    f.changed = Times::new(dates);
    List {
        names: numbers.names,
        folders: f,
        name,
        size: Sizes::new(size),
        changed: Times::new(changed),
        created: Times::new(created),
        attributes: Column::new(attributes),
        ..List::default()
    }
}
