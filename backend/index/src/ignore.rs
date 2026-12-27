//! kopia's ignore rules, matched exactly as kopia does (its `internal/wcmatch` and `fs/ignorefs`), and what
//! each rule keeps out of a source.
//!
//! A path is relative to the folder the rules belong to, begins with `/`, and has `/` between names. Upper and
//! lower case differ on every system. A rule without a `/` matches at any depth, one with a `/` in the middle
//! only from the top; `a/**` matches what is below `a` but not `a`; `a**b` is the same as `a*b`; a `/` at the
//! end stands for folders only; `!` takes a path back in.

use std::sync::atomic::AtomicBool;

use rayon::prelude::*;
use unicode_general_category::{GeneralCategory as Kind, get_general_category};

use crate::column::NONE;
use crate::error::Result;
use crate::index::Index;
use crate::scope::{Area, Scope};
use crate::search::Best;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    /// `?`: one character that isn't `/`.
    One,
    Separator,
    /// `*`, or `**` when it spans folders.
    Star {
        spans: bool,
    },
    Char(char),
    Set {
        items: Vec<Item>,
        negated: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Item {
    Char(char),
    Range(char, char),
    Class(Class),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    Alnum,
    Alpha,
    Ascii,
    Blank,
    Control,
    Digit,
    Graph,
    Lower,
    Print,
    Punct,
    Space,
    Upper,
    Hex,
}

impl Class {
    fn named(name: &str) -> Option<Class> {
        Some(match name {
            "alnum" => Class::Alnum,
            "alpha" => Class::Alpha,
            "ascii" => Class::Ascii,
            "blank" => Class::Blank,
            "cntrl" => Class::Control,
            "digit" => Class::Digit,
            "graph" => Class::Graph,
            "lower" => Class::Lower,
            "print" => Class::Print,
            "punct" => Class::Punct,
            "space" => Class::Space,
            "upper" => Class::Upper,
            "xdigit" => Class::Hex,
            _ => return None,
        })
    }

    fn has(self, c: char) -> bool {
        use Kind::*;
        let kind = get_general_category(c);
        let letter = matches!(kind, UppercaseLetter | LowercaseLetter | TitlecaseLetter | ModifierLetter | OtherLetter);
        let mark = matches!(kind, NonspacingMark | SpacingMark | EnclosingMark);
        let number = matches!(kind, DecimalNumber | LetterNumber | OtherNumber);
        let punctuation = matches!(kind, ConnectorPunctuation | DashPunctuation | OpenPunctuation | ClosePunctuation | InitialPunctuation | FinalPunctuation | OtherPunctuation);
        let symbol = matches!(kind, MathSymbol | CurrencySymbol | ModifierSymbol | OtherSymbol);
        let visible = letter || mark || number || punctuation || symbol;
        match self {
            Class::Alnum => letter || number,
            Class::Alpha => letter,
            Class::Ascii => c.is_ascii(),
            Class::Blank => kind == SpaceSeparator || c == '\t',
            Class::Control => kind == Control,
            Class::Digit => kind == DecimalNumber,
            Class::Graph => visible || kind == SpaceSeparator,
            Class::Lower => kind == LowercaseLetter,
            Class::Print => visible || c == ' ',
            Class::Punct => punctuation || symbol,
            Class::Space => c.is_whitespace(),
            Class::Upper => kind == UppercaseLetter,
            Class::Hex => c.is_ascii_hexdigit(),
        }
    }
}

impl Item {
    fn has(&self, c: char) -> bool {
        match self {
            Item::Char(own) => c == *own,
            Item::Range(from, to) => (*from..=*to).contains(&c),
            Item::Class(class) => class.has(c),
        }
    }
}

/// Reads a rule character by character.
struct Reader {
    text: Vec<char>,
    at: usize,
}

impl Reader {
    fn peek(&self, by: isize) -> Option<char> {
        usize::try_from(self.at as isize + by).ok().and_then(|i| self.text.get(i)).copied()
    }

    fn read(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.at += 1;
        Some(c)
    }

    fn is_done(&self) -> bool {
        self.at >= self.text.len()
    }

    /// How far ahead the next one of these is.
    fn find(&self, c: char) -> Option<usize> {
        self.text.get(self.at..)?.iter().position(|x| *x == c)
    }
}

#[derive(Clone, Debug)]
pub struct Rule {
    tokens: Vec<Token>,
    folders_only: bool,
    pub negated: bool,
    /// Set when a file's or folder's own name decides: where the tokens for the name begin.
    by_name: Option<usize>,
}

/// A text in quotes, as messages show it.
pub fn quoted(text: &str) -> String {
    let mark = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(mark);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == mark => out.extend(['\\', c]),
            c => out.push(c),
        }
    }
    out.push(mark);
    out
}

impl Rule {
    /// Fails with a sentence for the person when kopia wouldn't take the rule.
    pub fn new(written: &str) -> std::result::Result<Rule, String> {
        let chars: Vec<char> = written.chars().collect();
        // A blank at the end counts only when it is escaped
        let text = if chars.len() > 2 && chars[chars.len() - 2] != '\\' { written.trim() } else { written };
        let bad = |what: &str| format!("invalid pattern {}: {what}", quoted(text));
        let mut r = Reader { text: text.chars().collect(), at: 0 };
        while r.peek(0).is_some_and(char::is_whitespace) {
            r.at += 1;
        }
        let negated = r.peek(0) == Some('!');
        if negated {
            r.at += 1;
        }
        let is_rooted = r.peek(0) == Some('/');
        let mut tokens = vec![];
        if !is_rooted && text != "**" && !text.is_empty() {
            let is_last = |i: usize| i as isize == r.text.len() as isize - 1 - r.at as isize;
            if r.find('/').is_none_or(is_last) {
                tokens.extend([Token::Star { spans: true }, Token::Separator]);
            } else {
                tokens.push(Token::Separator);
            }
        }
        let folders_only = r.text.last() == Some(&'/');
        if folders_only {
            r.text.pop();
        }
        while let Some(c) = r.read() {
            tokens.push(match c {
                '\\' => Token::Char(r.read().ok_or_else(|| bad("end of line found after '\\'"))?),
                '?' => Token::One,
                '/' => Token::Separator,
                '*' => {
                    let before = r.peek(-2);
                    let many = r.peek(0) == Some('*');
                    while r.peek(0) == Some('*') {
                        r.at += 1;
                    }
                    let alone = before.is_none() || before == Some('/') && (r.peek(0) == Some('/') || r.is_done());
                    Token::Star { spans: many && alone }
                }
                '[' => set(&mut r).map_err(|e| bad(&e))?,
                c => Token::Char(c),
            });
        }
        // `name` and `**/name` say the same
        let from = match tokens.as_slice() {
            [Token::Star { spans: true }, Token::Separator, ..] => Some(2),
            [Token::Separator, Token::Star { spans: true }, Token::Separator, ..] => Some(3),
            _ => None,
        };
        let by_name = from.filter(|from| tokens[*from..].iter().all(stays_in_name));
        Ok(Rule { tokens, folders_only, negated, by_name })
    }

    /// kopia's answer for one path (`/a/b`). For a rule with `!` a "no" means: take it back in.
    pub fn answers(&self, path: &[char], is_folder: bool) -> bool {
        self.says(path, last_name(path), is_folder)
    }

    pub fn is_for_folders(&self) -> bool {
        self.folders_only
    }

    /// Whether the rule's text fits a path (`/a/b`), whatever kind of thing it is.
    pub fn fits_path(&self, path: &[char]) -> bool {
        self.fits(path, last_name(path))
    }

    /// Rules that only make sense in their order, or in a way only the full matching gets right.
    fn needs_order(&self) -> bool {
        let has_class = |t: &Token| matches!(t, Token::Set { items, .. } if items.is_empty() || items.iter().any(|i| matches!(i, Item::Class(_))));
        self.negated || self.tokens.is_empty() || self.tokens.iter().any(has_class)
    }

    /// Whether the rule's text fits, whatever kind of thing it is. `name`: the last part of the path.
    fn fits(&self, path: &[char], name: &[char]) -> bool {
        match self.by_name {
            Some(from) => run(&self.tokens[from..], name) == Outcome::Yes,
            None => run(&self.tokens, path) == Outcome::Yes,
        }
    }

    /// Of a rule for everything below some folders (`x/**`) the part that is about these folders.
    fn folder_part(&self) -> Option<&[Token]> {
        self.tokens.strip_suffix(&[Token::Separator, Token::Star { spans: true }])
    }

    /// The part of the rule that the last name of a path has to fit, or the folder's name for a rule about what is below
    /// it. `None` where that can't be told.
    fn name_part(&self) -> Option<&[Token]> {
        let tokens = self.folder_part().unwrap_or(&self.tokens);
        let from = self.by_name.or_else(|| tokens.iter().rposition(|t| *t == Token::Separator).map(|i| i + 1))?;
        Some(&tokens[from..]).filter(|part| !part.is_empty() && part.iter().all(stays_in_name))
    }

    pub fn needs(&self) -> Needs {
        match () {
            () if self.by_name.is_some() => Needs::Name,
            () if self.name_part().is_none() => Needs::Path,
            () if self.folder_part().is_some() => Needs::FolderAbove,
            () => Needs::NameAndPath,
        }
    }

    /// For [`Needs::FolderAbove`]: whether the rule fits everything below a folder.
    pub fn fits_all_below(&self, folder: &[char]) -> bool {
        self.folder_part().is_some_and(|part| run(part, folder) == Outcome::Yes)
    }

    /// The text everything these parts of a rule fit begins with, and whether that is all there is to them.
    fn beginning(tokens: &[Token]) -> (Vec<char>, bool) {
        let plain = |t: &Token| match t {
            Token::Char(c) => Some(*c),
            Token::Separator => Some('/'),
            _ => None,
        };
        let text: Vec<char> = tokens.iter().map_while(plain).collect();
        let is_all = text.len() == tokens.len();
        (text, is_all)
    }

    /// The character everything these parts fit ends with, when it is always the same.
    fn end(tokens: &[Token]) -> Option<char> {
        match tokens.last() {
            Some(Token::Char(c)) => Some(*c),
            _ => None,
        }
    }

    fn says(&self, path: &[char], name: &[char], is_folder: bool) -> bool {
        if self.folders_only && !is_folder {
            return self.negated;
        }
        self.fits(path, name) != self.negated
    }
}

/// Whether a part of a rule never fits a `/`.
fn stays_in_name(token: &Token) -> bool {
    match token {
        Token::One | Token::Star { spans: false } => true,
        Token::Char(c) => *c != '/',
        Token::Separator | Token::Star { spans: true } => false,
        Token::Set { items, negated } => !negated && !items.iter().any(|i| i.has('/')),
    }
}

fn last_name(path: &[char]) -> &[char] {
    &path[path.iter().rposition(|c| *c == '/').map_or(0, |i| i + 1)..]
}

/// The rule of a list that leaves a path (`/a/b`) out. Once it is out, only rules with `!` are asked, and the others
/// again once it is back in.
pub fn leaves_out(rules: &[Rule], path: &[char], is_folder: bool) -> Option<usize> {
    let mut out = None;
    for (i, rule) in rules.iter().enumerate().filter(|(_, r)| !r.folders_only || is_folder) {
        if rule.negated == out.is_some() && rule.fits(path, last_name(path)) {
            out = (!rule.negated).then_some(i);
        }
    }
    out
}

/// Whether a list has to be gone through in its order, so that a path counts for one rule only.
pub fn in_order(rules: &[Rule]) -> bool {
    rules.iter().any(Rule::needs_order)
}

/// A name as rule text that matches exactly that name. `start` and `end`: whether the piece stands at that
/// end of the rule, where blanks, `!`, and `#` have a meaning of their own.
pub fn escaped(name: &str, start: bool, end: bool) -> String {
    let count = name.chars().count();
    let lead = if start { count - name.trim_start().chars().count() } else { 0 };
    let trail = if end { count - name.trim_end().chars().count() } else { 0 };
    let mut out = String::with_capacity(name.len());
    for (i, c) in name.chars().enumerate() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']') || start && i == 0 && matches!(c, '!' | '#') || c.is_whitespace() && (i < lead || i >= count - trail) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A pattern for names like this one: runs of digits become `*`, and several with only separators between
/// them become one (`ws-2026-09-21.log`: `ws-*.log`). Without digits the `*` stands before the extension.
pub fn similar(name: &str, is_folder: bool) -> String {
    let has_extension = !is_folder && name.trim_start_matches('.').contains('.');
    let (stem, extension) = name.rfind('.').filter(|_| has_extension).map_or((name, ""), |at| name.split_at(at));
    // Texts with a `*` between each two
    let mut parts: Vec<String> = vec![String::new()];
    let mut in_number = false;
    for c in stem.chars() {
        if get_general_category(c) == Kind::DecimalNumber {
            if !in_number {
                parts.push(String::new());
            }
            in_number = true;
        } else {
            in_number = false;
            if let Some(last) = parts.last_mut() {
                last.push(c);
            }
        }
    }
    if parts.len() == 1 {
        return format!("{}*{}", escaped(stem, true, false), escaped(extension, false, true));
    }
    let last = parts.len() - 1;
    let is_joint = |i: usize| i > 0 && i < last && parts[i].chars().all(|c| matches!(c, '-' | '_' | '.' | ':' | ' '));
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate().filter(|(i, _)| !is_joint(*i)) {
        if i > 0 {
            out.push('*');
        }
        out.push_str(&escaped(part, i == 0, i == last && extension.is_empty()));
    }
    out + &escaped(extension, false, true)
}

fn set(r: &mut Reader) -> std::result::Result<Token, String> {
    let unfinished = || "unterminated sequence, expected ']'".to_owned();
    let cut_off = || "end of line found after '\\'".to_owned();
    let mut c = r.read();
    let negated = c == Some('!');
    if negated {
        c = r.read();
    }
    let mut items = vec![];
    while let Some(mut first) = c.filter(|c| *c != ']') {
        if first == '\\' {
            first = r.read().ok_or_else(cut_off)?;
        }
        if r.peek(0) == Some('-') && r.peek(1).is_some_and(|c| c != ']') {
            r.at += 1;
            let mut last = r.read().ok_or_else(unfinished)?;
            if last == '\\' {
                last = r.read().ok_or_else(cut_off)?;
            }
            items.push(Item::Range(first, last));
        } else if first == '[' && r.peek(0) == Some(':') {
            let end = r.find(']').ok_or_else(unfinished)?;
            // Where this compares a distance with a place, it does so because kopia does
            if end as isize - 1 <= r.at as isize || r.peek(end as isize - 1) != Some(':') {
                items.push(Item::Char(first));
            } else {
                let name: String = r.text[r.at + 1..r.at + end - 1].iter().collect::<String>().to_lowercase();
                r.at += end + 1;
                items.push(Item::Class(Class::named(&name).ok_or_else(|| format!("unrecognized class [:{name}:]"))?));
            }
        } else {
            items.push(Item::Char(first));
        }
        c = r.read();
    }
    if c != Some(']') {
        return Err(unfinished());
    }
    Ok(Token::Set { items, negated })
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Yes,
    No,
    /// The text ended too early: trying further on is no use.
    Stop,
    /// A `*` met a `/`: only a `**` before it can go on.
    StopAtFolder,
}

fn run(tokens: &[Token], text: &[char]) -> Outcome {
    // One before the beginning is possible for a moment, as in kopia
    let mut at: isize = 0;
    let peek = |at: isize| usize::try_from(at).ok().and_then(|i| text.get(i)).copied();
    let rest = |at: isize| &text[usize::try_from(at).unwrap_or(0).min(text.len())..];
    for (i, token) in tokens.iter().enumerate() {
        let mut c = peek(at);
        let is_done = at >= text.len() as isize;
        if is_done && !matches!(token, Token::Star { .. }) {
            return Outcome::Stop;
        }
        match token {
            Token::Char(own) if c != Some(*own) => return Outcome::No,
            Token::Separator if c != Some('/') => return Outcome::No,
            Token::One if c == Some('/') => return Outcome::No,
            Token::Set { items, negated } if items.iter().any(|item| c.is_some_and(|c| item.has(c))) == *negated => return Outcome::No,
            Token::Star { spans } => {
                let Some(next) = tokens.get(i + 1) else {
                    return if !spans && rest(at).contains(&'/') { Outcome::No } else { Outcome::Yes };
                };
                let before_folder = *next == Token::Separator;
                if *spans && before_folder && i + 2 < tokens.len() && run(&tokens[i + 2..], rest(at)) == Outcome::Yes {
                    return Outcome::Yes;
                }
                if !spans && before_folder {
                    let Some(ahead) = rest(at).iter().position(|c| *c == '/') else { return Outcome::No };
                    at += ahead as isize - 1;
                } else {
                    while at < text.len() as isize {
                        match run(&tokens[i + 1..], rest(at)) {
                            Outcome::No if !spans && c == Some('/') => return Outcome::StopAtFolder,
                            Outcome::No => {}
                            Outcome::StopAtFolder if *spans => {}
                            other => return other,
                        }
                        c = peek(at);
                        at += 1;
                    }
                    return Outcome::Stop;
                }
            }
            _ => {}
        }
        if peek(at).is_some() {
            at += 1;
        }
    }
    if at >= text.len() as isize { Outcome::Yes } else { Outcome::No }
}

/// What a rule keeps out of a source as it is backed up now.
#[derive(Clone, Default, Debug)]
pub struct Kept {
    pub files: u64,
    pub size: u64,
    pub folders: u64,
    /// The biggest files, by folder and name, with their sizes.
    pub examples: Vec<(u32, u32, u64)>,
}

/// Some rules, one bit each.
type Bits = [u64];

fn set_bit(bits: &mut Bits, i: usize) {
    bits[i / 64] |= 1 << (i % 64);
}

fn has_bit(bits: &Bits, i: usize) -> bool {
    bits[i / 64] >> (i % 64) & 1 != 0
}

/// The places of the bits that are set, in order.
fn each_bit(bits: &Bits) -> impl Iterator<Item = usize> {
    bits.iter().enumerate().flat_map(|(word, bits)| {
        let mut rest = *bits;
        std::iter::from_fn(move || {
            (rest != 0).then(|| {
                let at = rest.trailing_zeros() as usize;
                rest &= rest - 1;
                word * 64 + at
            })
        })
    })
}

/// Which rules fit which name. Most rules are about names, and most names stand in many places, so each
/// name is looked at once.
enum Names {
    /// Per name a set of rules, by its place in `sets`. The first set is empty.
    Known { of_name: Vec<u32>, sets: Vec<u64> },
    /// Too few files to go through all names.
    Each,
}

/// A rule that has to be tried on names: its place, its part about the name, and the characters that begins and ends with.
type Tried<'r> = (usize, &'r [Token], Option<char>, Option<char>);

/// Per name the place of its set of rules, and the sets, `words` numbers each. The first set is empty.
/// `about_names`: the rules to look at.
fn look_at_names<'r>(names: &crate::text::Names, rule: &(dyn Fn(usize) -> &'r Rule + Sync), about_names: &[usize], words: usize) -> (Vec<u32>, Vec<u64>) {
    let mut found: ahash::HashMap<u32, Vec<u64>> = Default::default();
    let mut open: Vec<Tried> = vec![];
    for (i, part) in about_names.iter().filter_map(|i| Some((i, rule(*i).name_part()?))) {
        let (text, is_all) = Rule::beginning(part);
        if !is_all {
            open.push((*i, part, text.first().copied(), Rule::end(part)));
        } else if let Some(name) = names.find(&text.into_iter().collect::<String>()) {
            set_bit(found.entry(name).or_insert_with(|| vec![0; words]), *i);
        }
    }
    if !open.is_empty() {
        let more: Vec<(u32, usize)> = (0..names.len() as u32)
            .into_par_iter()
            .with_min_len(16_384)
            .fold(
                || (vec![], vec![]),
                |(mut out, mut text): (Vec<(u32, usize)>, Vec<char>), name| {
                    text.clear();
                    text.extend(names.get(name).chars());
                    let fits = |end: &Option<char>, c: Option<&char>| end.is_none() || end.as_ref() == c;
                    out.extend(open.iter().filter(|(_, part, a, z)| fits(a, text.first()) && fits(z, text.last()) && run(part, &text) == Outcome::Yes).map(|o| (name, o.0)));
                    (out, text)
                },
            )
            .map(|(out, _)| out)
            .reduce(Vec::new, |mut a, mut b| {
                a.append(&mut b);
                a
            });
        for (name, i) in more {
            set_bit(found.entry(name).or_insert_with(|| vec![0; words]), i);
        }
    }
    let (mut of_name, mut sets) = (vec![0u32; names.len()], vec![0u64; words]);
    let mut place: ahash::HashMap<Vec<u64>, u32> = Default::default();
    for (name, bits) in found {
        of_name[name as usize] = *place.entry(bits).or_insert_with_key(|bits| {
            sets.extend(bits);
            (sets.len() / words - 1) as u32
        });
    }
    (of_name, sets)
}

/// What has to be looked at to tell whether a rule fits, the cheapest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Needs {
    /// The name, which [`ByName`] knows.
    Name,
    /// The name, and where that fits the path as well.
    NameAndPath,
    /// The name and the path of the folders above: the rule is about everything below a folder.
    FolderAbove,
    /// The path, always.
    Path,
}

/// Which of many rules fit which name. A rule about a path is here where its last part fits, one about everything below a
/// folder where that folder's name does.
pub struct ByName {
    of_name: Vec<u32>,
    sets: Vec<Vec<u32>>,
}

impl ByName {
    pub fn new(names: &crate::text::Names, rules: &[std::sync::Arc<Rule>]) -> ByName {
        let words = rules.len().div_ceil(64).max(1);
        let all: Vec<usize> = (0..rules.len()).collect();
        let (of_name, sets) = look_at_names(names, &|i| &rules[i], &all, words);
        ByName { of_name, sets: sets.chunks(words).map(|bits| each_bit(bits).map(|i| i as u32).collect()).collect() }
    }

    /// The places of the rules that fit, in order.
    #[inline]
    pub fn of(&self, name: u32) -> &[u32] {
        &self.sets[self.of_name[name as usize] as usize]
    }
}

/// A rule about more than a name, in its parts between the `/`, so that it can be followed down the folders.
struct PathRule {
    rule: usize,
    parts: Vec<Part>,
}

enum Part {
    /// `**`: any number of folders, or everything when it stands last.
    Any,
    /// Exactly one name, by its number. `None`: nothing in the index is called that.
    Name(Option<u32>),
    Pattern(Vec<Token>),
}

impl PathRule {
    /// `None` for the few rules that have to see the whole path: those with a part that can fit a `/`.
    fn new(index: &Index, rule: usize, rules: &[Rule]) -> Option<PathRule> {
        let tokens = rules[rule].tokens.strip_prefix(&[Token::Separator])?;
        let parts: Vec<Part> = tokens
            .split(|t| *t == Token::Separator)
            .map(|part| match part {
                [Token::Star { spans: true }] => Some(Part::Any),
                _ if !part.iter().all(stays_in_name) => None,
                _ => {
                    let text: Option<String> = part.iter().map(|t| if let Token::Char(c) = t { Some(*c) } else { None }).collect();
                    Some(text.map_or_else(|| Part::Pattern(part.to_vec()), |t| Part::Name(index.names.find(&t))))
                }
            })
            .collect::<Option<_>>()?;
        (parts.len() <= 64).then_some(PathRule { rule, parts })
    }

    fn fits(&self, part: usize, index: &Index, name: u32, text: &mut Vec<char>) -> bool {
        match &self.parts[part] {
            Part::Any => true,
            Part::Name(wanted) => *wanted == Some(name),
            Part::Pattern(tokens) => {
                text.clear();
                text.extend(index.names.get(name).chars());
                run(tokens, text) == Outcome::Yes
            }
        }
    }

    /// The parts that can come next once `part` is reached: a `**` may stand for no folder at all.
    fn open(&self, part: usize) -> u64 {
        let mut open = 1 << part;
        let mut at = part;
        while matches!(self.parts[at], Part::Any) && at + 1 < self.parts.len() {
            at += 1;
            open |= 1 << at;
        }
        open
    }

    /// Follows the rule down from its own folder, wherever it can still fit. `folders`: those it fits.
    /// `files`: folders whose files fit when their name fits the last part. What lies below a folder that
    /// fits is out with it, and is only looked at when `all` is set.
    fn walk(&self, index: &Index, from: u32, all: bool, folders: &mut Vec<u32>, files: &mut Vec<u32>) {
        let last = self.parts.len() - 1;
        let mut text = vec![];
        let mut open = vec![(from, self.open(0))];
        while let Some((folder, states)) = open.pop() {
            if states >> last & 1 != 0 {
                files.push(folder);
            }
            for below in index.subfolders(folder) {
                let name = index.paths.name[below as usize];
                let (mut next, mut fits) = (0u64, false);
                for part in each_bit(&[states]) {
                    if !self.fits(part, index, name, &mut text) {
                        continue;
                    }
                    fits |= part == last;
                    if matches!(self.parts[part], Part::Any) {
                        next |= self.open(part);
                    } else if part < last {
                        next |= self.open(part + 1);
                    }
                }
                if fits {
                    folders.push(below);
                }
                if next != 0 && (all || !fits) {
                    open.push((below, next));
                }
            }
        }
    }
}

/// A list of rules made ready for one index. Without a `!` in the list each rule counts all it matches, also
/// what another rule matches too. With one, the rules work in their order, and each path counts for the rule
/// that keeps it out.
pub struct Matcher<'a> {
    index: &'a Index,
    rules: &'a [Rule],
    words: usize,
    in_order: bool,
    about_names: Vec<usize>,
    about_paths: Vec<PathRule>,
    /// Rules that have to see the whole path.
    whole_paths: Vec<usize>,
    names: Names,
}

/// What the rules say about the folders of one area, by their place in it.
struct Folders {
    from: u32,
    /// The rules that keep each folder out, those above it included, `words` numbers per folder.
    bits: Vec<u64>,
    /// In order: the rule that keeps it out, [`NONE`] if none does.
    who: Vec<u32>,
    /// Folders with files that may fit a rule about a path, with that rule's place, in order.
    files: Vec<(u32, u32)>,
}

impl<'a> Matcher<'a> {
    /// `files`: about how many files will be asked about.
    pub fn new(index: &'a Index, rules: &'a [Rule], files: usize) -> Self {
        let about_names: Vec<usize> = (0..rules.len()).filter(|i| rules[*i].by_name.is_some()).collect();
        let (mut about_paths, mut whole_paths) = (vec![], vec![]);
        for rule in (0..rules.len()).filter(|i| rules[*i].by_name.is_none()) {
            match PathRule::new(index, rule, rules) {
                Some(r) => about_paths.push(r),
                None => whole_paths.push(rule),
            }
        }
        let mut out = Matcher { index, rules, words: rules.len().div_ceil(64).max(1), in_order: in_order(rules), about_names, about_paths, whole_paths, names: Names::Each };
        if files > index.names.len() / 8 {
            out.names = out.look_at_names();
        }
        out
    }

    fn look_at_names(&self) -> Names {
        let (of_name, sets) = look_at_names(&self.index.names, &|i| &self.rules[i], &self.about_names, self.words);
        Names::Known { of_name, sets }
    }

    /// Adds the rules that fit a name.
    fn add_name(&self, name: u32, bits: &mut Bits, text: &mut Vec<char>) {
        match &self.names {
            Names::Known { of_name, sets } => {
                let at = of_name[name as usize] as usize * self.words;
                bits.iter_mut().zip(&sets[at..]).for_each(|(a, b)| *a |= b);
            }
            Names::Each => {
                text.clear();
                text.extend(self.index.names.get(name).chars());
                self.about_names.iter().filter(|i| self.rules[**i].fits(&[], text)).for_each(|i| set_bit(bits, *i));
            }
        }
    }

    /// The folder's path below the rules' own folder, as kopia sees it.
    fn seen(&self, folder: u32, below: usize) -> Vec<char> {
        let separator = self.index.separator(folder);
        let path = self.index.folder_path(folder);
        let rest: String = path.chars().skip(below).collect();
        std::iter::once('/').chain(rest.trim_start_matches(separator).chars().map(|c| if c == separator { '/' } else { c })).collect()
    }

    /// Goes through the rules that fit in their order: once a path is out only those with `!` count, and the
    /// other way round. The rule that put it out last, if it stays out.
    fn decide(&self, fitting: &Bits, is_folder: bool) -> u32 {
        let mut out = NONE;
        for i in each_bit(fitting) {
            let rule = &self.rules[i];
            if (out != NONE) == rule.negated && (is_folder || !rule.folders_only) {
                out = if rule.negated { NONE } else { i as u32 };
            }
        }
        out
    }

    fn folders(&self, source: u32, area: &Area, below: usize, kept: &mut [Kept]) -> Folders {
        let (index, words, from) = (self.index, self.words, area.folders.start);
        let count = area.folders.len();
        let mut bits = vec![0u64; count * words];
        let mut holds: Vec<bool> = vec![false; count];
        bits.par_chunks_mut(words).zip(holds.par_iter_mut()).enumerate().with_min_len(1024).for_each_init(Vec::new, |text, (i, (bits, holds))| {
            let folder = from + i as u32;
            *holds = index.files_in(folder).any(|r| index.rows.source.get(r) == source);
            // The rules' own folder isn't judged
            if i == 0 {
                return;
            }
            self.add_name(index.paths.name[folder as usize], bits, text);
            if !self.whole_paths.is_empty() {
                let path = self.seen(folder, below);
                self.whole_paths.iter().filter(|r| self.rules[**r].fits(&path, &[])).for_each(|r| set_bit(bits, *r));
            }
        });
        let walked: Vec<(Vec<u32>, Vec<u32>)> = self
            .about_paths
            .par_iter()
            .map(|p| {
                let (mut folders, mut files) = (vec![], vec![]);
                p.walk(index, from, self.in_order, &mut folders, &mut files);
                (folders, files)
            })
            .collect();
        let mut files: Vec<(u32, u32)> = vec![];
        for (place, (folders, with_files)) in walked.into_iter().enumerate() {
            for folder in folders {
                let i = (folder - from) as usize;
                set_bit(&mut bits[i * words..(i + 1) * words], self.about_paths[place].rule);
            }
            files.extend(with_files.into_iter().map(|f| (f, place as u32)));
        }
        files.par_sort_unstable();

        let mut who = vec![];
        if self.in_order {
            who.resize(count, NONE);
        }
        let above = |i: usize| (index.paths.parent[from as usize + i] - from) as usize;
        for i in (1..count).rev() {
            if holds[i] {
                holds[above(i)] = true;
            }
        }
        // What each folder inherits from those above it
        let mut inherited = vec![0u64; words];
        for i in 1..count {
            let own = i * words..(i + 1) * words;
            if self.in_order {
                let alone = self.decide(&bits[own], true);
                if alone != NONE && holds[i] {
                    kept[alone as usize].folders += 1;
                }
                let up = who[above(i)];
                who[i] = if up != NONE { up } else { alone };
                continue;
            }
            inherited.copy_from_slice(&bits[above(i) * words..(above(i) + 1) * words]);
            if holds[i] {
                each_bit(&bits[own.clone()]).filter(|r| !self.rules[*r].folders_only && !has_bit(&inherited, *r)).for_each(|r| kept[r].folders += 1);
                each_bit(&inherited).for_each(|r| kept[r].folders += 1);
            }
            bits[own].iter_mut().zip(&inherited).for_each(|(a, b)| *a |= b);
        }
        Folders { from, bits, who, files }
    }

    /// Prices the rules for a source, or for one folder in it that has its own rules (`scope`; the text of a
    /// path begins `below` characters into it). In the order of the rules.
    pub fn price(&self, source: u32, scope: &Scope, below: usize, examples: usize, stop: &AtomicBool) -> Result<Vec<Kept>> {
        type Found = (u32, u32, u64);
        let (index, rules, words) = (self.index, self.rules, self.words);
        if examples > 0 {
            index.path_order();
        }
        let mut out = vec![Kept::default(); rules.len()];
        let folders: Vec<Folders> = scope.areas.iter().filter(|a| a.file.is_none()).map(|a| self.folders(source, a, below, &mut out)).collect();
        let order = |a: &Found, b: &Found| b.2.cmp(&a.2).then_with(|| index.compare_paths((a.0, a.1), (b.0, b.1)));

        let parts = scope.blocks(index, stop, |area, block| {
            let mut sums: Vec<(u64, u64, Option<Best<Found>>)> = rules.iter().map(|_| (0, 0, None)).collect();
            let (mut bits, mut text, mut path) = (vec![0u64; words], vec![], vec![]);
            let Some(of) = folders.iter().find(|f| f.from == area.folders.start) else { return sums };
            for folder in block {
                let at = (folder - of.from) as usize;
                let from_above = &of.bits[at * words..(at + 1) * words];
                let possible = &of.files[of.files.partition_point(|f| f.0 < folder)..];
                let possible = &possible[..possible.partition_point(|f| f.0 == folder)];
                let mut length = 0;
                for row in index.files_in(folder).filter(|r| index.rows.source.get(*r) == source && index.rows.latest[*r] != 0 && area.holds(index, *r)) {
                    let name = index.rows.name[row];
                    let mut add = |rule: usize| {
                        let size = index.size(row);
                        let sum = &mut sums[rule];
                        sum.0 += 1;
                        sum.1 += size;
                        if examples > 0 {
                            sum.2.get_or_insert_with(|| Best::new(examples)).push((folder, name, size), &order);
                        }
                    };
                    if self.in_order && of.who[at] != NONE {
                        add(of.who[at] as usize);
                        continue;
                    }
                    bits.fill(0);
                    self.add_name(name, &mut bits, &mut text);
                    for (_, place) in possible {
                        let rule = &self.about_paths[*place as usize];
                        if rule.fits(rule.parts.len() - 1, index, name, &mut text) {
                            set_bit(&mut bits, rule.rule);
                        }
                    }
                    if !self.whole_paths.is_empty() {
                        if length == 0 {
                            path = self.seen(folder, below);
                            if path.len() > 1 {
                                path.push('/');
                            }
                            length = path.len();
                        }
                        path.truncate(length);
                        path.extend(index.names.get(name).chars());
                        self.whole_paths.iter().filter(|r| rules[**r].fits(&path, &[])).for_each(|r| set_bit(&mut bits, *r));
                    }
                    if self.in_order {
                        let rule = self.decide(&bits, false);
                        if rule != NONE {
                            add(rule as usize);
                        }
                        continue;
                    }
                    each_bit(&bits).filter(|r| !rules[*r].folders_only && !has_bit(from_above, *r)).for_each(&mut add);
                    each_bit(from_above).for_each(add);
                }
            }
            sums
        })?;
        let mut best: Vec<Best<Found>> = rules.iter().map(|_| Best::new(examples)).collect();
        for part in parts {
            for (r, (files, size, found)) in part.into_iter().enumerate() {
                out[r].files += files;
                out[r].size += size;
                found.into_iter().flat_map(|f| f.finish(&order)).for_each(|f| best[r].push(f, &order));
            }
        }
        for (kept, best) in out.iter_mut().zip(best) {
            kept.examples = best.finish(&order);
        }
        Ok(out)
    }
}
