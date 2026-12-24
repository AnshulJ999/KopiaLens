//! Makes an index again from what an index holds, as if kopia had said it: `refeed <index folder> <new folder> [days]`.
//! With days, first an index without the snapshots of the last days, and then the next one on top of it, as a run at
//! night does. First dates of files whose snapshots are gone come from the index given.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use kopialens_index::Result;
use kopialens_index::column::NONE;
use kopialens_index::gather::{Gathered, Part, Sizes};
use kopialens_index::grow::{Base, Stored, Taken, assemble};
use kopialens_index::history::{FileLists, IdTexts, SubEntries, Summaries};
use kopialens_index::index::Index;
use kopialens_index::model::{LINK, MODES, NO_TIME};
use kopialens_index::store::{Store, save};
use rayon::prelude::*;

const BLOCK: usize = 2000;

fn written(time: i64) -> String {
    let (seconds, rest) = (time.div_euclid(1_000_000_000), time.rem_euclid(1_000_000_000));
    let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    let part = if rest == 0 { String::new() } else { format!(".{rest:09}").trim_end_matches('0').to_owned() };
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}{part}Z", second / 3600, second / 60 % 60, second % 60)
}

/// Folder objects as `kopia content show` prints them.
fn lines(index: &Index, ids: &[String], folder_ids: &[String], folders: std::ops::Range<usize>) -> Result<Vec<String>> {
    let history = index.history()?;
    let (mut lists, mut entries, mut summaries) = (FileLists::new(index)?, SubEntries::new(index)?, Summaries::new(index)?);
    let text = |t: &str| serde_json::Value::from(t).to_string();
    let mut out = vec![];
    for f in folders {
        let mut line = String::from("{\"stream\":\"kopia:directory\",\"entries\":[");
        let common = |line: &mut String, name: u32, kind: char, mode: u8, time: i64| {
            let _ = write!(line, "{{\"name\":{},\"type\":\"{kind}\"", text(index.names.get(name)));
            if let Some(mode) = MODES.get(mode as usize) {
                let _ = write!(line, ",\"mode\":\"{mode}\"");
            }
            if time != NO_TIME {
                let _ = write!(line, ",\"mtime\":\"{}\"", written(time));
            }
        };
        for e in history.subs_of(f as u32) {
            let (mode, time) = entries.of(index, e)?;
            common(&mut line, history.sub_name[e], 'd', mode, time);
            let sub = history.sub_folder[e];
            if sub != NONE {
                let s = summaries.of(sub)?;
                let _ = write!(line, ",\"obj\":\"{}\",\"summ\":{{", folder_ids[sub as usize]);
                let fields = [("size", s.size), ("files", s.files), ("symlinks", s.symlinks), ("dirs", s.dirs), ("numFailed", s.failed), ("numIgnoredErrors", s.ignored)];
                for (name, value) in fields.iter().filter(|f| f.1 >= 0) {
                    let _ = write!(line, "\"{name}\":{value},");
                }
                if s.newest != NO_TIME {
                    let _ = write!(line, "\"maxTime\":\"{}\",", written(s.newest));
                }
                line.truncate(line.trim_end_matches(',').len());
                line.push('}');
                if s.own_size >= 0 {
                    let _ = write!(line, ",\"size\":{}", s.own_size);
                }
            }
            line.push_str("},");
        }
        lists.of(f as u32, |e| {
            common(&mut line, e.name, if e.is_link() { 's' } else { 'f' }, e.kind & !LINK, e.time);
            let _ = write!(line, ",\"size\":{},\"obj\":\"{}\"}},", index.contents.size.get(e.object as usize), ids[e.object as usize]);
        })?;
        line.truncate(line.trim_end_matches(',').len());
        line.push_str("]}");
        out.push(line);
    }
    Ok(out)
}

struct All {
    index: Index,
    ids: Vec<String>,
    folder_ids: Vec<String>,
    folder_packed: Vec<u32>,
}

impl All {
    /// One run: everything kopia would be asked for on top of `base`, for the snapshots before `until`.
    fn run(&self, base: Option<Base>, before: Option<Store>, until: i64, to: &Path) -> Result<()> {
        let begun = Instant::now();
        let mut g = base.as_ref().map_or_else(|| Gathered::new(vec![], 0), |b| Gathered::new(b.store.manifest.letters.clone(), b.width()));
        let (mut listing, snapshots) = (vec![], &self.index.snapshots);
        for (s, source) in self.index.sources.iter().enumerate() {
            for i in snapshots.of(s).filter(|i| snapshots.start[*i] < until) {
                let root = Some(snapshots.root[i]).filter(|r| *r != NONE).map(|r| g.folder(&self.folder_ids[r as usize])).transpose()?;
                listing.push(Taken { source: source.key.clone(), id: snapshots.id[i].clone(), start: snapshots.start[i], root });
            }
        }
        let folders = self.folder_ids.len();
        let mut is_new = vec![true; folders];
        if let Some(b) = &base {
            for (f, id) in self.folder_ids.iter().enumerate() {
                let n = g.folder(id)?;
                is_new[f] = !b.has_folder(&g, n);
            }
        }
        let (mut read, mut took, mut bytes) = (0.0, 0.0, 0);
        for from in (0..folders).step_by(BLOCK * 16) {
            let blocks: Vec<usize> = (from..folders.min(from + BLOCK * 16)).step_by(BLOCK).collect();
            let texts: Vec<Vec<(usize, String)>> = blocks
                .par_iter()
                .map(|b| {
                    let range = *b..folders.min(b + BLOCK);
                    if !is_new[range.clone()].iter().any(|n| *n) {
                        return Ok(vec![]);
                    }
                    Ok(range.clone().zip(lines(&self.index, &self.ids, &self.folder_ids, range)?).filter(|(f, _)| is_new[*f]).collect())
                })
                .collect::<Result<_>>()?;
            bytes += texts.iter().flatten().map(|t| t.1.len()).sum::<usize>();
            let start = Instant::now();
            let parts: Vec<Part> = texts
                .par_iter()
                .map(|texts| {
                    let mut part = Part::default();
                    texts.iter().try_for_each(|(_, line)| part.read(line)).map(|()| part)
                })
                .collect::<Result<_>>()?;
            read += start.elapsed().as_secs_f64();
            let start = Instant::now();
            for (part, texts) in parts.iter().zip(&texts) {
                let asked: Vec<u32> = texts.iter().map(|(f, _)| g.folder(&self.folder_ids[*f])).collect::<Result<_>>()?;
                g.take(&asked, part, |_| ())?;
            }
            took += start.elapsed().as_secs_f64();
        }
        let splits = &self.index.contents.splits;
        for i in 0..splits.object.len() {
            let is_folder = i >= splits.first_folder as usize;
            let id = &if is_folder { &self.folder_ids } else { &self.ids }[splits.object[i] as usize];
            let object = if is_folder { g.folder(id)? } else { g.content(id)? };
            let pieces: Vec<String> = splits.pieces(i).iter().map(|p| self.ids[*p as usize].clone()).collect();
            if !pieces.is_empty() {
                g.take_pieces(is_folder, object, &pieces)?;
            }
        }
        let mut sizes = Sizes::of(&g, base.as_ref());
        self.ids.iter().zip(&self.index.contents.packed).for_each(|(id, p)| sizes.set(id, u64::from(*p)));
        self.folder_ids.iter().zip(&self.folder_packed).for_each(|(id, p)| sizes.set(id, u64::from(*p)));
        let missing = sizes.missing();
        let stored = Stored { of_content: sizes.of_content, of_folder: sizes.of_folder };
        println!(
            "{:.1} s to say it again ({} MB); of that {read:.2} s reading it, {took:.2} s joining it; {missing} sizes missing",
            begun.elapsed().as_secs_f64(),
            bytes / 1_000_000
        );
        let begun = Instant::now();
        let (facts, ready, grown) = assemble(base, before, g, listing, stored, &HashMap::new())?;
        let put = begun.elapsed().as_secs_f64();
        save(to, &facts, &ready, None, serde_json::json!({"version": 2}))?;
        println!("{put:.2} s to put it together, {:.2} s to save it: {grown:?}", begun.elapsed().as_secs_f64() - put);
        Ok(())
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (from, to) = (Path::new(&args[0]), Path::new(&args[1]));
    let index = Index::load(Store::open(from, None)?, &HashMap::new())?;
    let (mut contents, mut folders) = (IdTexts::contents(&index)?, IdTexts::folders(&index)?);
    let count = index.history()?.len();
    let ids = (0..index.contents.packed.len() as u32).map(|c| contents.get(c)).collect::<Result<_>>()?;
    let folder_ids = (0..count as u32).map(|f| folders.get(f)).collect::<Result<_>>()?;
    drop((contents, folders));
    let folder_packed = index.store.u32s("folders", "packed")?;
    let all = All { index, ids, folder_ids, folder_packed };
    let days: Option<i64> = args.get(2).and_then(|d| d.parse().ok());
    let newest = all.index.snapshots.start.iter().max().copied().unwrap_or(0);
    let cut = days.map_or(i64::MAX, |d| newest - d * 86_400_000_000);
    all.run(None, Some(Store::open(from, None)?), cut, to)?;
    if days.is_some() {
        all.run(Some(Base::open(Store::open(to, None)?)?), None, i64::MAX, to)?;
    }
    Ok(())
}
