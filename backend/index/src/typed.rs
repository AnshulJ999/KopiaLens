//! What was typed into a search box, as conditions a file has to meet.

/// Every group has to hold, and a group holds when one of its conditions does. Without groups, every file fits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    pub groups: Vec<Vec<Condition>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    /// The file must not be like this.
    pub not: bool,
    pub what: What,
}

/// Ranges include both of their ends.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// A text anywhere in the path, with `*` for any run of characters.
    Path(String),
    /// The same in the file's own name.
    Name(String),
    /// One of these, in lower case and without the dot.
    Extension(Vec<String>),
    Size(u64, u64),
    Versions(u32, u32),
    /// The newest snapshot doesn't hold it any more.
    Deleted,
    /// Microseconds since 1970.
    LastSeen(i64, i64),
    FirstSeen(i64, i64),
    /// Its content stands at this many different paths.
    Paths(u32),
}

impl Typed {
    /// One text that stands somewhere in the path, whatever is in it.
    pub fn text(text: &str) -> Typed {
        if text.is_empty() {
            return Typed::default();
        }
        Typed { groups: vec![vec![Condition { not: false, what: What::Path(text.to_owned()) }]] }
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}
