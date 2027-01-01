//! Reads what was typed into a search box: words, "exact phrases", -without, OR, and filters such as `ext:iso` or
//! `size:>1gb`. Nothing that was typed is wrong: what can't be read as a filter is looked for as text.

use std::ops::Range;

use jiff::Timestamp;
use kopialens_index::search::split_extensions;
use kopialens_index::typed::{Condition, Typed, What};
use serde::Serialize;
use serde_json::{Value, json};

use crate::refusal::Refusal;
use crate::times;

/// The filters each kind of repository knows. Any other `name:value` is text, such as a path with its drive.
pub const KOPIA: &[&str] = &["ext", "size", "versions", "copies", "is", "name", "seen", "first"];
pub const BACKBLAZE: &[&str] = &["ext", "size", "name"];

/// What several words beside each other mean.
#[derive(Clone, Copy, PartialEq)]
enum Words {
    /// Each of them stands somewhere, in any order.
    Any,
    /// They are one text.
    Together,
}

/// A filter as it was understood, and where it stands in what was typed, counted as JavaScript counts.
#[derive(Serialize)]
struct Filter {
    name: &'static str,
    not: bool,
    from: usize,
    to: usize,
    /// What stands behind the colon.
    text: String,
    least: Value,
    most: Value,
}

#[derive(Default)]
struct Read {
    typed: Typed,
    filters: Vec<Filter>,
    unread: Vec<String>,
}

/// The conditions in a search text. Without `words`, the whole of it is one text and nothing in it has a meaning.
pub fn conditions(text: &str, words: Option<&str>, known: &[&'static str]) -> Result<Typed, Refusal> {
    Ok(match words_of(words)? {
        Some(words) => read(text, words, known).typed,
        None => Typed::text(text),
    })
}

/// What was understood, for the page to show; null without `words`.
pub fn understood(text: &str, words: Option<&str>, known: &[&'static str]) -> Value {
    match words_of(words) {
        Ok(Some(words)) => {
            let read = read(text, words, known);
            json!({"filters": read.filters, "unread": read.unread})
        }
        _ => Value::Null,
    }
}

fn words_of(name: Option<&str>) -> Result<Option<Words>, Refusal> {
    match name {
        None | Some("") => Ok(None),
        Some("any") => Ok(Some(Words::Any)),
        Some("together") => Ok(Some(Words::Together)),
        Some(other) => Err(Refusal::bad(format!("words: {other:?} is neither \"any\" nor \"together\""))),
    }
}

/// The parts between spaces. A space inside quotes doesn't part anything, and a quote that isn't closed goes to the end.
fn parts(text: &str) -> Vec<Range<usize>> {
    let (mut out, mut start, mut is_quoted) = (vec![], None, false);
    for (at, c) in text.char_indices() {
        if c.is_whitespace() && !is_quoted {
            if let Some(start) = start.take() {
                out.push(start..at);
            }
            continue;
        }
        start.get_or_insert(at);
        is_quoted ^= c == '"';
    }
    out.extend(start.map(|s| s..text.len()));
    out
}

enum Part {
    Or,
    /// A plain word, which may belong together with the ones beside it.
    Word,
    Condition(Condition),
    Nothing,
}

fn read(text: &str, words: Words, known: &[&'static str]) -> Read {
    let mut out = Read::default();
    let mut found: Vec<(Part, Range<usize>, Option<Filter>)> = vec![];
    for place in parts(text) {
        let (part, filter) = part(text, &place, known, &mut out.unread);
        // Words that belong together are one text, with whatever stands between them
        if words == Words::Together
            && matches!(part, Part::Word)
            && let Some((Part::Word, before, _)) = found.last_mut()
        {
            before.end = place.end;
            continue;
        }
        if !matches!(part, Part::Nothing) {
            found.push((part, place, filter));
        }
    }
    let mut filters: Vec<Vec<Filter>> = vec![];
    let mut is_other = false;
    for (part, place, filter) in found {
        let condition = match part {
            Part::Or => {
                is_other = true;
                continue;
            }
            Part::Condition(c) => c,
            _ => Condition { not: false, what: What::Path(text[place].replace('"', "")) },
        };
        match (out.typed.groups.last_mut(), filters.last_mut()) {
            (Some(group), Some(said)) if is_other => {
                group.push(condition);
                said.extend(filter);
            }
            _ => {
                out.typed.groups.push(vec![condition]);
                filters.push(filter.into_iter().collect());
            }
        }
        is_other = false;
    }
    // One that is only one of several ways to fit is no filter of the whole list
    out.filters = filters.into_iter().zip(&out.typed.groups).filter(|(_, group)| group.len() == 1).flat_map(|(said, _)| said).collect();
    out
}

fn part(text: &str, place: &Range<usize>, known: &[&'static str], unread: &mut Vec<String>) -> (Part, Option<Filter>) {
    let raw = &text[place.clone()];
    if raw == "OR" {
        return (Part::Or, None);
    }
    let (not, rest) = match raw.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest),
        _ => (false, raw),
    };
    let condition = |what: What| Part::Condition(Condition { not, what });
    if let Some(phrase) = rest.strip_prefix('"')
        && phrase.strip_suffix('"').unwrap_or(phrase).find('"').is_none()
    {
        let phrase = phrase.strip_suffix('"').unwrap_or(phrase);
        return (if phrase.trim().is_empty() { Part::Nothing } else { condition(What::Path(phrase.to_owned())) }, None);
    }
    if let Some((name, value)) = rest.split_once(':')
        && let Some(&name) = known.iter().find(|k| k.eq_ignore_ascii_case(name))
    {
        let value = value.replace('"', "");
        if let Some((what, least, most)) = filter(name, value.trim()) {
            let at = |byte: usize| text[..byte].encode_utf16().count();
            return (condition(what), Some(Filter { name, not, from: at(place.start), to: at(place.end), text: value.trim().to_owned(), least, most }));
        }
        // Looked for as it stands, also with a minus, so that a slip never makes a list longer
        unread.push(raw.to_owned());
        return (Part::Condition(Condition { not: false, what: What::Path(raw.replace('"', "")) }), None);
    }
    // Known where kopia's files are searched, and only text here
    if rest.split_once(':').is_some_and(|(name, _)| KOPIA.iter().any(|k| k.eq_ignore_ascii_case(name))) {
        unread.push(raw.to_owned());
    }
    if not { (condition(What::Path(rest.replace('"', ""))), None) } else { (Part::Word, None) }
}

/// The condition behind a filter's name, and its two ends where it is a range.
fn filter(name: &str, value: &str) -> Option<(What, Value, Value)> {
    if value.is_empty() {
        return None;
    }
    let plain = |what: What| Some((what, Value::Null, Value::Null));
    match name {
        "ext" => {
            let all = split_extensions(value);
            if all.is_empty() { None } else { plain(What::Extension(all)) }
        }
        "name" => plain(What::Name(value.to_owned())),
        "is" if value.eq_ignore_ascii_case("deleted") => plain(What::Deleted),
        "size" => {
            let (least, most) = range(value, bytes, false)?;
            Some((What::Size(least.unwrap_or(0), most.unwrap_or(u64::MAX)), json!(least), json!(most)))
        }
        "versions" => {
            let (least, most) = range(value, |t| t.parse::<u32>().ok(), true)?;
            Some((What::Versions(least.unwrap_or(0), most.unwrap_or(u32::MAX)), json!(least), json!(most)))
        }
        "copies" => match range(value, |t| t.parse::<u32>().ok(), true)? {
            (Some(least), None) => Some((What::Paths(least), json!(least), Value::Null)),
            _ => None,
        },
        "seen" | "first" => {
            let (from, to) = days(value)?;
            let day = |t: Option<i64>| json!(t.map(|t| times::here(t).chars().take(10).collect::<String>()));
            let ends = (from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX));
            Some((if name == "seen" { What::LastSeen(ends.0, ends.1) } else { What::FirstSeen(ends.0, ends.1) }, day(from), day(to)))
        }
        _ => None,
    }
}

trait Step: Copy {
    fn next(self) -> Self;
    fn previous(self) -> Self;
}

impl Step for u32 {
    fn next(self) -> u32 {
        self.saturating_add(1)
    }
    fn previous(self) -> u32 {
        self.saturating_sub(1)
    }
}

impl Step for u64 {
    fn next(self) -> u64 {
        self.saturating_add(1)
    }
    fn previous(self) -> u64 {
        self.saturating_sub(1)
    }
}

/// `>5`, `>=5`, `<5`, `<=5`, `2..5`, `2..`, `..5`, and `5` for at least 5. For sizes, `>` and `>=` mean the same.
fn range<T: Step>(text: &str, number: impl Fn(&str) -> Option<T>, is_exact: bool) -> Option<(Option<T>, Option<T>)> {
    let read = |t: &str| number(t.trim());
    if let Some((from, to)) = text.split_once("..") {
        let end = |t: &str| if t.trim().is_empty() { Some(None) } else { read(t).map(Some) };
        let ends = (end(from)?, end(to)?);
        return (ends.0.is_some() || ends.1.is_some()).then_some(ends);
    }
    if let Some(t) = text.strip_prefix(">=") {
        return Some((Some(read(t)?), None));
    }
    if let Some(t) = text.strip_prefix("<=") {
        return Some((None, Some(read(t)?)));
    }
    if let Some(t) = text.strip_prefix('>') {
        let n = read(t)?;
        return Some((Some(if is_exact { n.next() } else { n }), None));
    }
    if let Some(t) = text.strip_prefix('<') {
        return Some((None, Some(read(t)?.previous())));
    }
    Some((Some(read(text)?), None))
}

/// `1.5gb`, `200 MB`, `900k`; without a unit, bytes.
fn bytes(text: &str) -> Option<u64> {
    let at = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let unit = match text[at..].trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "k" | "kb" => 1e3,
        "m" | "mb" => 1e6,
        "g" | "gb" => 1e9,
        "t" | "tb" => 1e12,
        _ => return None,
    };
    Some((text[..at].parse::<f64>().ok()? * unit).round() as u64)
}

/// A range of days: `2026`, `2026-05`, or `2026-05-01` for all of it, with the signs of a range, or `7d` for the last 7 days.
fn days(text: &str) -> Option<(Option<i64>, Option<i64>)> {
    if let Some(ago) = ago(text) {
        return Some((Some(Timestamp::now().as_microsecond().checked_sub(ago)?), None));
    }
    if let Some((from, to)) = text.split_once("..") {
        let end = |t: &str, last: bool| if t.trim().is_empty() { Some(None) } else { span(t.trim()).map(|s| Some(if last { s.1 } else { s.0 })) };
        let ends = (end(from, false)?, end(to, true)?);
        return (ends.0.is_some() || ends.1.is_some()).then_some(ends);
    }
    if let Some(t) = text.strip_prefix(">=") {
        return Some((Some(span(t.trim())?.0), None));
    }
    if let Some(t) = text.strip_prefix("<=") {
        return Some((None, Some(span(t.trim())?.1)));
    }
    if let Some(t) = text.strip_prefix('>') {
        return Some((Some(span(t.trim())?.1 + 1), None));
    }
    if let Some(t) = text.strip_prefix('<') {
        return Some((None, Some(span(t.trim())?.0 - 1)));
    }
    span(text).map(|(from, to)| (Some(from), Some(to)))
}

/// `12h`, `7d`, `2w`, `3m`, `1y`, in microseconds.
fn ago(text: &str) -> Option<i64> {
    let unit = text.chars().last()?;
    let hours = match unit.to_ascii_lowercase() {
        'h' => 1,
        'd' => 24,
        'w' => 24 * 7,
        'm' => 24 * 30,
        'y' => 24 * 365,
        _ => return None,
    };
    text[..text.len() - unit.len_utf8()].parse::<u32>().ok().and_then(|n| i64::from(n).checked_mul(hours * 3_600_000_000))
}

/// The first and the last moment of a day, a month, or a year, on this computer's clock.
fn span(text: &str) -> Option<(i64, i64)> {
    let mut numbers = text.split('-').map(|n| n.parse::<i16>().ok());
    let (year, month, day) = (numbers.next()??, numbers.next(), numbers.next());
    if numbers.next().is_some() || !(1970..=9998).contains(&year) {
        return None;
    }
    let first = |year: i16, month: i8, day: i8| jiff::civil::Date::new(year, month, day).ok();
    let small = |n: Option<Option<i16>>| n.map(|n| i8::try_from(n?).ok());
    let (from, to) = match (small(month), small(day)) {
        (None, _) => (first(year, 1, 1)?, first(year, 12, 31)?),
        (Some(month), None) => {
            let from = first(year, month?, 1)?;
            (from, from.last_of_month())
        }
        (Some(month), Some(day)) => {
            let day = first(year, month?, day?)?;
            (day, day)
        }
    };
    Some((times::read(&from.to_string())?, times::read_end(&to.to_string())?))
}
