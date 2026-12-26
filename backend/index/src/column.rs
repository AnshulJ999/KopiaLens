//! Number columns that take only as many bytes as most of their values need.

pub const NONE: u32 = u32::MAX;

pub enum Column {
    Byte(Vec<u8>),
    /// Nearly all fit into a byte. The others are marked and kept beside it, by their places.
    Mostly(Vec<u8>, Vec<(u32, u32)>),
    Short(Vec<u16>),
    Word(Vec<u32>),
}

/// Stands for a value that is kept elsewhere.
const LARGER: u8 = u8::MAX;

impl Default for Column {
    fn default() -> Self {
        Column::Byte(vec![])
    }
}

impl Column {
    pub fn new(values: Vec<u32>) -> Self {
        let largest = values.iter().max().copied().unwrap_or(0);
        if largest <= 0xFF {
            return Column::Byte(values.into_iter().map(|v| v as u8).collect());
        }
        let width = if largest <= 0xFFFF { 2 } else { 4 };
        let larger = values.iter().filter(|v| **v >= LARGER as u32).count();
        if larger * 16 < values.len() * (width - 1) {
            let others = values.iter().enumerate().filter(|(_, v)| **v >= LARGER as u32).map(|(i, v)| (i as u32, *v)).collect();
            return Column::Mostly(values.into_iter().map(|v| v.min(LARGER as u32) as u8).collect(), others);
        }
        if width == 2 { Column::Short(values.into_iter().map(|v| v as u16).collect()) } else { Column::Word(values) }
    }

    #[inline]
    pub fn get(&self, i: usize) -> u32 {
        match self {
            Column::Byte(v) => v[i] as u32,
            Column::Mostly(v, _) if v[i] != LARGER => v[i] as u32,
            Column::Mostly(_, others) => others.binary_search_by_key(&(i as u32), |o| o.0).map_or(LARGER as u32, |at| others[at].1),
            Column::Short(v) => v[i] as u32,
            Column::Word(v) => v[i],
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Column::Byte(v) | Column::Mostly(v, _) => v.len(),
            Column::Short(v) => v.len(),
            Column::Word(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.len()).map(|i| self.get(i))
    }

    pub fn max(&self) -> Option<u32> {
        match self {
            Column::Byte(v) => v.iter().max().map(|v| *v as u32),
            Column::Mostly(v, others) => others.iter().map(|o| o.1).max().or_else(|| v.iter().max().map(|v| *v as u32)),
            Column::Short(v) => v.iter().max().map(|v| *v as u32),
            Column::Word(v) => v.iter().max().copied(),
        }
    }

    pub fn bytes(&self) -> usize {
        match self {
            Column::Byte(v) => v.capacity(),
            Column::Mostly(v, others) => v.capacity() + others.capacity() * 8,
            Column::Short(v) => v.capacity() * 2,
            Column::Word(v) => v.capacity() * 4,
        }
    }
}

/// Sizes in bytes. Nearly all are below 4 GB; the others are kept beside them, by their places.
#[derive(Default)]
pub struct Sizes {
    small: Vec<u32>,
    large: Vec<(u32, u64)>,
}

impl Sizes {
    pub fn new(values: Vec<u64>) -> Self {
        let large = values.iter().enumerate().filter(|(_, v)| **v >= u32::MAX as u64).map(|(i, v)| (i as u32, *v)).collect();
        Sizes { small: values.into_iter().map(|v| u32::try_from(v).unwrap_or(u32::MAX)).collect(), large }
    }

    /// 0 where there is no such place.
    #[inline]
    pub fn get(&self, i: usize) -> u64 {
        match self.small.get(i) {
            Some(&u32::MAX) => self.large.binary_search_by_key(&(i as u32), |l| l.0).map_or(u32::MAX as u64, |at| self.large[at].1),
            Some(v) => *v as u64,
            None => 0,
        }
    }

    pub fn len(&self) -> usize {
        self.small.len()
    }

    pub fn is_empty(&self) -> bool {
        self.small.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = u64> + '_ {
        (0..self.len()).map(|i| self.get(i))
    }

    pub fn bytes(&self) -> usize {
        self.small.capacity() * 4 + self.large.capacity() * 16
    }
}

/// A yes for some places of many, each with its number among them.
#[derive(Default)]
pub struct Marks {
    words: Vec<u64>,
    /// How many there are before each word.
    before: Vec<u32>,
}

impl Marks {
    /// `places` are sorted, each once.
    pub fn new(len: usize, places: &[u32]) -> Self {
        let mut words = vec![0u64; len.div_ceil(64)];
        for p in places {
            if let Some(word) = words.get_mut(*p as usize / 64) {
                *word |= 1 << (p % 64);
            }
        }
        let mut sum = 0;
        let before = words
            .iter()
            .map(|w| {
                let here = sum;
                sum += w.count_ones();
                here
            })
            .collect();
        Marks { words, before }
    }

    #[inline]
    pub fn number(&self, place: usize) -> Option<usize> {
        let (word, bit) = (self.words[place / 64], place % 64);
        (word >> bit & 1 != 0).then(|| self.before[place / 64] as usize + (word & ((1 << bit) - 1)).count_ones() as usize)
    }

    pub fn bytes(&self) -> usize {
        self.words.capacity() * 8 + self.before.capacity() * 4
    }
}

/// Makes room for more values. A list of hundreds of megabytes grows by a quarter here, where it would double by itself.
pub fn make_room<T>(list: &mut Vec<T>, more: usize) {
    if list.capacity() - list.len() < more {
        list.reserve_exact(more.max(list.len() / 4));
    }
}

/// Counts per item turned into where each item's part begins: one entry more than there are items.
pub fn starts(counts: impl ExactSizeIterator<Item = u32>) -> Vec<u32> {
    let mut out = Vec::with_capacity(counts.len() + 1);
    let mut at = 0u32;
    out.push(0);
    for n in counts {
        at += n;
        out.push(at);
    }
    out
}

pub fn counts(starts: &[u32]) -> Vec<u32> {
    starts.windows(2).map(|w| w[1] - w[0]).collect()
}
