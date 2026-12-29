use serde::{Deserialize, Serialize};

use crate::writes_without_spaces;

const MIN_WORDS_OF_A_SENTENCE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOutReason {
    PageNumber,
    NumberedEdge,
    RepeatedLine,
    RunningTitle,
    Margin,
    DetachedScript,
    Hidden,
}

impl LeftOutReason {
    pub fn explains_missing_words(self) -> bool {
        !matches!(self, Self::DetachedScript | Self::Hidden)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeftOutLine {
    pub page: usize,
    pub text: String,
    pub reason: LeftOutReason,
}

impl LeftOutLine {
    pub fn is_a_sentence(&self) -> bool {
        let is_a_word = |word: &&str| word.chars().filter(|ch| ch.is_alphabetic()).count() > 1;
        let words = self.text.split_whitespace().filter(is_a_word).count();
        let signs = self.text.chars();
        let signs = signs.filter(|&ch| writes_without_spaces(ch)).count();
        words.max(signs) >= MIN_WORDS_OF_A_SENTENCE
    }
}
