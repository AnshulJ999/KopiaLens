//! Names and the text a person searches for.

use memchr::memmem;
use unicode_normalization::UnicodeNormalization;

/// One character in lower case. Always a single character, whatever its neighbours are, so that a part
/// of a text can be compared with the same part of another.
pub fn lower_char(c: char) -> char {
    let mut mapped = c.to_lowercase();
    match (mapped.next(), mapped.next()) {
        (Some(one), None) => one,
        // The one character with a longer lower-case form is the dotted capital I
        _ => 'i',
    }
}

pub fn lower(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.chars().map(lower_char).collect()
}

/// Many texts one after another in one buffer.
#[derive(Default, Clone)]
pub struct Texts {
    text: String,
    ends: Vec<u32>,
}

impl Texts {
    pub fn with_capacity(texts: usize, bytes: usize) -> Self {
        Texts { text: String::with_capacity(bytes), ends: Vec::with_capacity(texts) }
    }

    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.ends.push(self.text.len() as u32);
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn truncate(&mut self, texts: usize) {
        if texts < self.ends.len() {
            self.ends.truncate(texts);
            self.text.truncate(self.ends.last().map_or(0, |e| *e as usize));
        }
    }

    pub fn get(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.text[start..self.ends[i] as usize]
    }

    pub fn append(&mut self, other: &Texts) {
        let base = self.text.len() as u32;
        self.text.push_str(&other.text);
        self.ends.extend(other.ends.iter().map(|e| e + base));
    }

    /// Takes over some texts of another list that stand side by side.
    pub fn push_some(&mut self, other: &Texts, some: std::ops::Range<usize>) {
        if some.is_empty() {
            return;
        }
        let from = if some.start == 0 { 0 } else { other.ends[some.start - 1] as usize };
        let base = self.text.len();
        self.text.push_str(&other.text[from..other.ends[some.end - 1] as usize]);
        self.ends.extend(other.ends[some].iter().map(|e| (*e as usize - from + base) as u32));
    }

    pub fn text_bytes(&self) -> usize {
        self.text.len()
    }

    pub fn bytes(&self) -> usize {
        self.text.capacity() + self.ends.capacity() * 4
    }

    pub fn shrink(&mut self) {
        self.text.shrink_to_fit();
        self.ends.shrink_to_fit();
    }
}

impl<'a> FromIterator<&'a str> for Texts {
    fn from_iter<I: IntoIterator<Item = &'a str>>(texts: I) -> Self {
        let mut out = Texts::default();
        texts.into_iter().for_each(|t| out.push(t));
        out.shrink();
        out
    }
}

/// Every different file and folder name once, sorted, each in lower case for searching and as it was
/// written where that differs. A name's number is therefore also its place in the alphabet.
#[derive(Default)]
pub struct Names {
    folded: Texts,
    written: Texts,
    written_ids: Vec<u32>,
}

impl Names {
    pub fn push(&mut self, name: &str) {
        let folded = lower(name);
        if folded != name {
            self.written_ids.push(self.folded.len() as u32);
            self.written.push(name);
        }
        self.folded.push(&folded);
    }

    pub fn with_room_for(parts: &[Names]) -> Names {
        let room = |of: fn(&Names) -> &Texts| Texts::with_capacity(parts.iter().map(|p| of(p).len()).sum(), parts.iter().map(|p| of(p).text_bytes()).sum());
        Names { folded: room(|n| &n.folded), written: room(|n| &n.written), written_ids: Vec::with_capacity(parts.iter().map(|p| p.written_ids.len()).sum()) }
    }

    pub fn append(&mut self, other: &Names) {
        let base = self.folded.len() as u32;
        self.folded.append(&other.folded);
        self.written.append(&other.written);
        self.written_ids.extend(other.written_ids.iter().map(|i| i + base));
    }

    /// The same names with some new ones among them, and the number each new one got. `new` is sorted, and none of it
    /// is there yet.
    pub fn with(&self, new: &[&str]) -> (Names, Vec<u32>) {
        let more: usize = new.iter().map(|n| n.len()).sum();
        let mut out = Names {
            folded: Texts::with_capacity(self.len() + new.len(), self.folded.text_bytes() + more),
            written: Texts::with_capacity(self.written.len(), self.written.text_bytes()),
            written_ids: Vec::with_capacity(self.written_ids.len()),
        };
        let mut places = Vec::with_capacity(new.len());
        let (mut done, mut written) = (0usize, 0usize);
        let mut keep_up_to = |out: &mut Names, end: usize| {
            let moved = (out.len() - done) as u32;
            out.folded.push_some(&self.folded, done..end);
            let last = written + self.written_ids[written..].partition_point(|i| (*i as usize) < end);
            out.written.push_some(&self.written, written..last);
            out.written_ids.extend(self.written_ids[written..last].iter().map(|i| i + moved));
            (done, written) = (end, last);
        };
        for name in new {
            keep_up_to(&mut out, self.place_for(name) as usize);
            places.push(out.len() as u32);
            out.push(name);
        }
        keep_up_to(&mut out, self.len());
        (out, places)
    }

    pub fn len(&self) -> usize {
        self.folded.len()
    }

    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }

    pub fn get(&self, id: u32) -> &str {
        match self.written_ids.binary_search(&id) {
            Ok(at) => self.written.get(at),
            Err(_) => self.folded.get(id as usize),
        }
    }

    pub fn folded(&self, id: u32) -> &str {
        self.folded.get(id as usize)
    }

    /// The number of a name, exactly as written.
    pub fn find(&self, name: &str) -> Option<u32> {
        let at = self.place_for(name);
        (at < self.len() as u32 && self.get(at) == name).then_some(at)
    }

    /// How many names come before this one.
    pub fn place_for(&self, name: &str) -> u32 {
        let (mut low, mut high) = (0u32, self.len() as u32);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.get(middle) < name {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    pub fn bytes(&self) -> usize {
        self.folded.bytes() + self.written.bytes() + self.written_ids.capacity() * 4
    }

    pub fn shrink(&mut self) {
        self.folded.shrink();
        self.written.shrink();
        self.written_ids.shrink_to_fit();
    }
}

/// The part of a file name after its last dot, in lower case; empty without a dot.
pub fn extension(folded: &str) -> &str {
    folded.rfind('.').map_or("", |at| &folded[at + 1..])
}

/// What was typed into a search box: found anywhere in a path, in either case, with `*` for any run of
/// characters. Names from a Mac may be stored composed or decomposed, so both forms are looked for.
pub struct Pattern {
    forms: Vec<Vec<memmem::Finder<'static>>>,
}

impl Pattern {
    pub fn new(typed: &str) -> Self {
        let mut forms = vec![typed.nfc().collect::<String>()];
        let decomposed = typed.nfd().collect::<String>();
        if decomposed != forms[0] {
            forms.push(decomposed);
        }
        let forms = forms
            .iter()
            .map(|form| {
                let form = lower(form);
                form.split('*').filter(|part| !part.is_empty()).map(|part| memmem::Finder::new(part).into_owned()).collect()
            })
            .collect();
        Pattern { forms }
    }

    /// Whether a match can begin in a folder's path and end in the name behind it.
    pub fn spans(&self, separators: &[char]) -> bool {
        self.forms.iter().any(|parts| parts.len() > 1 || parts.iter().any(|p| p.needle().iter().any(|b| separators.contains(&(*b as char)))))
    }

    /// Whether a text already in lower case contains it.
    pub fn matches(&self, folded: &str) -> bool {
        self.forms.iter().any(|parts| rest_matches(parts, folded.as_bytes()))
    }

    /// Reads a folder's path with its separator at the end, once for all the names in it.
    pub fn enter(&self, folded_folder: &str) -> Entered<'_> {
        let text = folded_folder.as_bytes();
        let mut open = Vec::with_capacity(self.forms.len());
        for parts in &self.forms {
            let (mut done, mut at) = (0, 0);
            while let Some(part) = parts.get(done) {
                let Some(found) = part.find(&text[at..]) else { break };
                at += found + part.needle().len();
                done += 1;
            }
            if done == parts.len() {
                return Entered { all: true, open: vec![] };
            }
            // The next part may start in the folder's last characters and end in the name
            let keep = parts[done].needle().len() - 1;
            open.push((&parts[done..], text[at.max(text.len().saturating_sub(keep))..].to_vec()));
        }
        Entered { all: false, open }
    }
}

/// How far a pattern got inside a folder's path.
pub struct Entered<'a> {
    pub all: bool,
    open: Vec<(&'a [memmem::Finder<'static>], Vec<u8>)>,
}

impl Entered<'_> {
    pub fn matches(&self, folded_name: &str, buffer: &mut Vec<u8>) -> bool {
        self.all
            || self.open.iter().any(|(parts, tail)| {
                buffer.clear();
                buffer.extend_from_slice(tail);
                buffer.extend_from_slice(folded_name.as_bytes());
                rest_matches(parts, buffer)
            })
    }
}

fn rest_matches(parts: &[memmem::Finder<'static>], text: &[u8]) -> bool {
    let mut at = 0;
    parts.iter().all(|part| match part.find(&text[at..]) {
        Some(found) => {
            at += found + part.needle().len();
            true
        }
        None => false,
    })
}
