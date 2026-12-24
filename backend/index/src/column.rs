//! Number columns that take only as many bytes as their largest value needs.

pub const NONE: u32 = u32::MAX;

pub enum Column {
    Byte(Vec<u8>),
    Short(Vec<u16>),
    Word(Vec<u32>),
}

impl Default for Column {
    fn default() -> Self {
        Column::Byte(vec![])
    }
}

impl Column {
    pub fn new(values: Vec<u32>) -> Self {
        match values.iter().max().copied().unwrap_or(0) {
            0..=0xFF => Column::Byte(values.into_iter().map(|v| v as u8).collect()),
            0x100..=0xFFFF => Column::Short(values.into_iter().map(|v| v as u16).collect()),
            _ => Column::Word(values),
        }
    }

    #[inline]
    pub fn get(&self, i: usize) -> u32 {
        match self {
            Column::Byte(v) => v[i] as u32,
            Column::Short(v) => v[i] as u32,
            Column::Word(v) => v[i],
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Column::Byte(v) => v.len(),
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
        self.iter().max()
    }

    pub fn bytes(&self) -> usize {
        match self {
            Column::Byte(v) => v.capacity(),
            Column::Short(v) => v.capacity() * 2,
            Column::Word(v) => v.capacity() * 4,
        }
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
