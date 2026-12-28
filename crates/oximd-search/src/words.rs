use oximd_core::{plain_letters, writes_without_spaces};

const MIN_LETTERS_OF_A_STEM: usize = 3;

pub(super) fn each_word<'a>(text: &'a str, mut found: impl FnMut(usize, &'a str)) {
    let mut start = None;
    let mut ideograph_before = None;
    for (at, ch) in text.char_indices().chain([(text.len(), ' ')]) {
        let is_an_ideograph = writes_without_spaces(ch) && ch.is_alphabetic();
        if is_an_ideograph || !ch.is_alphanumeric() {
            if let Some(from) = start.take() {
                found(from, &text[from..at]);
            }
        } else {
            start.get_or_insert(at);
        }
        if let Some(from) = ideograph_before.take_if(|_| is_an_ideograph) {
            found(from, &text[from..at + ch.len_utf8()]);
        }
        ideograph_before = is_an_ideograph.then_some(at);
    }
}

pub(super) fn stem(word: &str) -> String {
    let mut stem = plain_letters(word);
    let mut drop_last = |is_an_ending: fn(&str) -> bool| {
        let is_long = stem.chars().nth(MIN_LETTERS_OF_A_STEM).is_some();
        (is_long && is_an_ending(&stem))
            .then(|| stem.pop())
            .is_some()
    };
    let is_a_plural = |word: &str| {
        word.ends_with('s') && !["ss", "us", "is"].iter().any(|end| word.ends_with(end))
    };
    drop_last(is_a_plural);
    drop_last(|word| word.ends_with('e'));
    drop_last(is_a_plural);
    let is_y_after_a_consonant = |word: &str| {
        let letter_before = word.chars().rev().nth(1);
        word.ends_with('y') && letter_before.is_some_and(|ch| !"aeiou".contains(ch))
    };
    if drop_last(is_y_after_a_consonant) {
        stem.push('i');
    }
    stem
}
