const VALUES: usize = 128;
const WORDS_IN_A_ROW: u32 = 5;
const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

/// A few numbers drawn from the words of a text and their order: the share of them that two texts
/// have in common is about the share of the text itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sketch(pub(super) Vec<u32>);

pub(super) struct Sketcher {
    last_words: u64,
    seen: u32,
    lowest: Vec<u32>,
}

pub(super) fn hash_of(word: &str) -> u64 {
    word.bytes().fold(MULTIPLIER, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

impl Default for Sketcher {
    fn default() -> Self {
        Self {
            last_words: 0,
            seen: 0,
            lowest: vec![u32::MAX; VALUES],
        }
    }
}

impl Sketcher {
    pub(super) fn add(&mut self, hash_of_word: u64) {
        let bits = u64::BITS / WORDS_IN_A_ROW;
        let word = hash_of_word.wrapping_mul(MULTIPLIER) >> (u64::BITS - bits);
        self.last_words = (self.last_words << bits | word) & ((1 << (bits * WORDS_IN_A_ROW)) - 1);
        self.seen += 1;
        if self.seen < WORDS_IN_A_ROW {
            return;
        }
        let mut mixed = self.last_words.wrapping_mul(MULTIPLIER);
        mixed = (mixed ^ (mixed >> 32)).wrapping_mul(MULTIPLIER);
        mixed ^= mixed >> 29;
        let lowest = &mut self.lowest[mixed as usize % VALUES];
        *lowest = (*lowest).min((mixed >> 32) as u32);
    }

    pub(super) fn finish(self) -> Sketch {
        Sketch(self.lowest)
    }
}

impl Sketch {
    pub(super) fn likeness(&self, other: &Self) -> f32 {
        let pairs = || self.0.iter().zip(&other.0);
        let filled = pairs().filter(|&(one, two)| *one.min(two) < u32::MAX);
        let same = pairs().filter(|&(one, two)| one == two && *one < u32::MAX);
        same.count() as f32 / filled.count().max(1) as f32
    }
}
