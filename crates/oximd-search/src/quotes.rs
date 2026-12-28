use std::cmp::Reverse;
use std::collections::HashMap;
use std::io;
use std::iter;
use std::ops::Range;
use std::rc::Rc;

use oximd_core::{plain_letters, writes_without_spaces};

use crate::document::Document;
use crate::index::{Found, Index, Text, Version};
use crate::pictures;
use crate::search::passage_with;
use crate::words::{each_word, stem};

const SIGNS_THAT_COUNT: &str = "%<>=+±×÷≤≥≠≈€£";
const TAGS: [&str; 5] = ["<br>", "<sup>", "</sup>", "<sub>", "</sub>"];
const SIGNS_OF_WORDS_LEFT_OUT: [&str; 2] = ["...", "…"];
const MAX_WORDS_LOOKED_UP: usize = 12;
const MAX_TEXTS_READ: usize = 5;

#[derive(Debug)]
pub(super) struct Checked {
    pub(super) is_word_for_word: bool,
    pub(super) name: String,
    pub(super) line: usize,
    pub(super) page: Option<usize>,
    pub(super) titles: String,
    pub(super) as_it_stands: String,
}

type Places = Vec<Option<Range<usize>>>;

#[derive(Default)]
struct Letters {
    letters: String,
    words: Vec<(usize, Range<usize>)>,
}

struct Near {
    text: usize,
    shared: usize,
    in_step: usize,
    words: Range<usize>,
}

struct LookedUp {
    stems: Vec<String>,
    places: Vec<Vec<usize>>,
    words: usize,
}

fn marks_in(text: &str) -> Vec<Range<usize>> {
    let pictures = pictures::links_in(text).into_iter().map(|link| link.range);
    let mut marks: Vec<Range<usize>> = pictures.collect();
    for (at, _) in text.match_indices(['<', '>', '[', ']']) {
        let rest = &text[at..];
        let up_to = |end: &str| rest.find(end).map(|found| found + end.len());
        let length = if rest.starts_with("<!--") {
            up_to("-->")
        } else if rest.starts_with("[^") {
            up_to("]")
        } else if let Some(target) = rest.strip_prefix("](") {
            pictures::end_of_target(target).map(|end| "](".len() + end + ")".len())
        } else if rest.starts_with('>') {
            let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
            let opens_a_line = text[line..at].chars().all(|ch| matches!(ch, ' ' | '>'));
            opens_a_line.then_some(1)
        } else {
            let tag = TAGS.iter().find(|tag| rest.starts_with(**tag));
            tag.map(|tag| tag.len())
        };
        marks.extend(length.map(|length| at..at + length));
    }
    marks.sort_unstable_by_key(|mark| mark.start);
    marks
}

impl Letters {
    fn of(text: &str) -> Self {
        let mut all = Self::default();
        let mut from = 0;
        for mark in marks_in(text)
            .into_iter()
            .chain(iter::once(text.len()..text.len()))
        {
            if mark.start >= from {
                all.add(text, from..mark.start);
            }
            from = from.max(mark.end);
        }
        all
    }

    fn add(&mut self, text: &str, piece: Range<usize>) {
        let mut word: Option<usize> = None;
        let mut before = None;
        let mut chars = text[piece.clone()].char_indices().peekable();
        while let Some((at, ch)) = chars.next() {
            let at = piece.start + at;
            let next = chars.peek().map(|&(_, next)| next);
            let is_a_digit = |ch: Option<char>| ch.is_some_and(|ch| ch.is_ascii_digit());
            let is_in_a_number = matches!(ch, '.' | ',') && is_a_digit(before) && is_a_digit(next);
            let stands_alone = SIGNS_THAT_COUNT.contains(ch) || writes_without_spaces(ch);
            if stands_alone || !(ch.is_alphanumeric() || is_in_a_number) {
                if let Some(start) = word.take() {
                    self.push(text, start..at);
                }
            } else {
                word.get_or_insert(at);
            }
            if stands_alone {
                self.push(text, at..at + ch.len_utf8());
            }
            before = Some(ch);
        }
        if let Some(start) = word {
            self.push(text, start..piece.end);
        }
    }

    fn push(&mut self, text: &str, word: Range<usize>) {
        let start = self.letters.len();
        for ch in text[word.clone()].chars() {
            if ch.is_alphanumeric() && !ch.is_ascii() {
                let letters = plain_letters(ch.encode_utf8(&mut [0; 4]));
                self.letters.push_str(&letters);
            } else {
                self.letters.push(ch.to_ascii_lowercase());
            }
        }
        if self.letters.len() > start {
            self.words.push((start, word));
        }
    }

    fn find(&self, quote: &Self) -> Option<Range<usize>> {
        let word_at = |letter: usize| {
            let known = self.words.binary_search_by_key(&letter, |word| word.0).ok();
            known.or_else(|| (letter == self.letters.len()).then_some(self.words.len()))
        };
        let mut from = 0;
        while let Some(found) = self.letters[from..].find(&quote.letters) {
            let start = from + found;
            let end = start + quote.letters.len();
            if let (Some(first), Some(after)) = (word_at(start), word_at(end)) {
                return Some(self.words[first].1.start..self.words[after - 1].1.end);
            }
            from = start + self.letters[start..].chars().next()?.len_utf8();
        }
        None
    }
}

fn pieces_of(quote: &str) -> Vec<&str> {
    let mut pieces = vec![quote];
    for sign in SIGNS_OF_WORDS_LEFT_OUT {
        pieces = pieces.iter().flat_map(|piece| piece.split(sign)).collect();
    }
    pieces.retain(|piece| !Letters::of(piece).words.is_empty());
    pieces
}

impl LookedUp {
    fn of(quote: &str, index: &Index) -> Self {
        let mut places: HashMap<String, Vec<usize>> = HashMap::new();
        let mut words = 0;
        each_word(quote, |_, word| {
            places.entry(stem(word)).or_default().push(words);
            words += 1;
        });
        let mut rarest: Vec<(String, Vec<usize>)> = places.into_iter().collect();
        rarest.sort_by_cached_key(|(stem, _)| (index.bytes_about(stem), stem.clone()));
        rarest.truncate(MAX_WORDS_LOOKED_UP);
        let (stems, places) = rarest.into_iter().unzip();
        Self {
            stems,
            places,
            words,
        }
    }

    fn nearest_in(&self, text: usize, found: &[Found]) -> Option<Near> {
        let span = self.words + self.words / 2;
        let mut counts = vec![0; self.stems.len()];
        let mut shared = 0;
        let mut first = 0;
        let mut best: Option<Near> = None;
        for (last, it) in found.iter().enumerate() {
            counts[it.word] += 1;
            shared += usize::from(counts[it.word] == 1);
            while it.place - found[first].place >= span {
                counts[found[first].word] -= 1;
                shared -= usize::from(counts[found[first].word] == 0);
                first += 1;
            }
            let of_the_best = best.as_ref().map_or(0, |best| best.shared);
            if shared < of_the_best {
                continue;
            }
            let near = Near {
                text,
                shared,
                in_step: self.in_step(&found[first..=last]),
                words: found[first].place..it.place,
            };
            if best.as_ref().is_none_or(|best| near.rank() > best.rank()) {
                best = Some(near);
            }
        }
        best
    }

    fn in_step(&self, found: &[Found]) -> usize {
        let mut starts: Vec<usize> = found
            .iter()
            .flat_map(|it| {
                let places = self.places[it.word].iter();
                places.map(|place| it.place + self.words - place)
            })
            .collect();
        starts.sort_unstable();
        let runs = starts.chunk_by(|one, other| one == other).map(<[_]>::len);
        runs.max().unwrap_or_default()
    }

    fn nearest(&self, index: &Index) -> io::Result<Vec<Near>> {
        let mut near = index.in_each_text_with(&self.stems, |number, _, found| {
            self.nearest_in(number, &found).into_iter().collect()
        })?;
        near.sort_by_key(|near| Reverse(near.rank()));
        Ok(near)
    }
}

impl Near {
    fn rank(&self) -> (usize, usize) {
        (self.shared, self.in_step)
    }
}

fn start_of_word(document: &Document, text: &Text, word: usize) -> usize {
    let after = text.parts.partition_point(|part| part.words.start <= word);
    let Some(part) = after.checked_sub(1).map(|at| &text.parts[at]) else {
        return 0;
    };
    let mut start = part.range.start;
    let mut number = part.words.start;
    each_word(document.text(part.range.clone()), |at, _| {
        if number == word {
            start = part.range.start + at;
        }
        number += 1;
    });
    start
}

pub(super) fn check(
    index: &Index,
    read: impl Fn(&Version) -> Option<Rc<Document>>,
    quote: &str,
) -> io::Result<Vec<Option<Checked>>> {
    let pieces = pieces_of(quote);
    let Some(longest) = pieces.iter().max_by_key(|piece| piece.len()) else {
        return Ok(Vec::new());
    };
    let letters: Vec<Letters> = pieces.iter().map(|piece| Letters::of(piece)).collect();
    let mut best: Option<(usize, Rc<Document>, Places)> = None;
    let exact = |places: &[Option<Range<usize>>]| places.iter().flatten().count();
    let near = LookedUp::of(longest, index).nearest(index)?;
    let most_shared = near.first().map_or(0, |near| near.shared);
    let nearest = near
        .iter()
        .take_while(|near| near.shared + 1 >= most_shared);
    for near in nearest.take(MAX_TEXTS_READ) {
        let text = &index.texts()[near.text];
        let Some(document) = read(&text.version).filter(|document| text.is_of(document)) else {
            continue;
        };
        let whole = Letters::of(document.text(document.whole()));
        let places: Places = letters.iter().map(|piece| whole.find(piece)).collect();
        let count = exact(&places);
        if best.as_ref().is_none_or(|(.., best)| count > exact(best)) {
            best = Some((near.text, document, places));
        }
        if count == pieces.len() {
            break;
        }
    }
    let Some((number, document, places)) = best else {
        return Ok(pieces.iter().map(|_| None).collect());
    };
    let text = &index.texts()[number];
    let checked = pieces.iter().zip(places).map(|(piece, place)| {
        if let Some(place) = place {
            let as_it_stands = document.text(place.clone()).to_owned();
            return Ok(Some(Checked {
                is_word_for_word: true,
                ..Checked::at(text, &document, place.start, as_it_stands)
            }));
        }
        let looked_up = LookedUp::of(piece, index);
        let near = looked_up.nearest(index)?;
        let near = near.iter().find(|near| near.text == number);
        let near = near.filter(|near| near.shared * 2 >= looked_up.stems.len());
        Ok(near.map(|near| {
            let [start, end] =
                [near.words.start, near.words.end].map(|word| start_of_word(&document, text, word));
            let (start, passage) = passage_with(piece, &document, start..end);
            Checked::at(text, &document, start, passage)
        }))
    });
    checked.collect()
}

impl Checked {
    fn at(text: &Text, document: &Document, start: usize, as_it_stands: String) -> Self {
        Self {
            is_word_for_word: false,
            name: text.version.name.clone(),
            line: document.line_at(start),
            page: document.page_at(start),
            titles: document.path(document.section_at(start)),
            as_it_stands,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked_in(texts: &[&str], quote: &str) -> Vec<Option<Checked>> {
        let documents: Vec<Rc<Document>> = texts
            .iter()
            .map(|text| Rc::new(Document::new((*text).to_owned())))
            .collect();
        let version = |at: usize| Version {
            name: at.to_string(),
            ..Version::default()
        };
        let indexes: Vec<Index> = (0..)
            .zip(&documents)
            .map(|(at, document)| Index::of(version(at), document))
            .collect();
        let index = Index::merged(&indexes, |_| true).unwrap();
        let read = |version: &Version| {
            let at: usize = version.name.parse().ok()?;
            documents.get(at).cloned()
        };
        check(&index, read, quote).unwrap()
    }

    fn is_word_for_word(text: &str, quote: &str) -> bool {
        let checked = checked_in(&[text], quote);
        assert_eq!(checked.len(), 1, "{quote}");
        checked[0].as_ref().is_some_and(|it| it.is_word_for_word)
    }

    #[test]
    fn a_quote_is_known_whatever_marks_and_line_ends_stand_in_it() {
        let text = "<!-- page 7 -->\n\n# Locks\n\nA *lock* is \u{201c}held\u{201d}[^3] by one\n\
                    ![](a.png)\n\n<!-- page 8 -->\n\n[thread](https://a.b/c) at a time.\n";
        let quote = "a lock is \"held\" by one thread at a time";
        let checked = checked_in(&[text], quote);
        let place = checked[0].as_ref().unwrap();
        assert!(place.is_word_for_word);
        assert_eq!((place.line, place.page), (5, Some(7)));
        assert_eq!(place.titles, "Locks");
        assert!(is_word_for_word(text, "one **thread**[^9] at"));
        assert!(is_word_for_word(
            "> No lock\n> is fair.\n",
            "No lock is fair."
        ));
    }

    #[test]
    fn a_changed_word_number_or_sign_is_not_word_for_word() {
        let text = "It grew by 1.5% when x \\< 40 held.\n";
        assert!(is_word_for_word(text, "It grew by 1.5% when x < 40 held"));
        for changed in [
            "It fell by 1.5% when x < 40 held",
            "It grew by 15% when x < 40 held",
            "It grew by 1.5 when x < 40 held",
            "It grew by 1.5% when x > 40 held",
            "It grew by 1.5% when x < 4 held",
        ] {
            assert!(!is_word_for_word(text, changed), "{changed}");
        }
    }

    #[test]
    fn a_quote_opens_and_ends_with_whole_words() {
        let text = "This is an art; the start is hard.\n";
        assert!(!is_word_for_word(text, "his is an art"));
        assert!(!is_word_for_word(text, "the star"));
        assert!(is_word_for_word(text, "start is"));
        assert!(is_word_for_word(
            "\u{9501}\u{5b9a}\u{4e86}\u{5b83}",
            "\u{5b9a}\u{4e86}"
        ));
    }

    #[test]
    fn what_is_near_is_shown_as_it_stands() {
        let text = "# One\n\nNothing of note.\n\n# Two\n\nStrive to write good programs, \
                    not fast ones.\n\nThe end of it.\n";
        let checked = checked_in(
            &[text],
            "Strive to write good programs rather than fast ones",
        );
        let near = checked[0].as_ref().unwrap();
        assert!(!near.is_word_for_word);
        assert_eq!((near.line, near.titles.as_str()), (7, "Two"));
        assert_eq!(
            near.as_it_stands,
            "Strive to write good programs, not fast ones."
        );
        assert!(checked_in(&[text], "Saws and planes are kept in dry sheds")[0].is_none());
    }

    #[test]
    fn a_quote_with_words_left_out_is_checked_piece_by_piece() {
        let text = "The rule is simple, says the book: make each class private.\n";
        let checked = checked_in(&[text], "The rule is simple [...] make each class public…");
        let exact: Vec<bool> = checked
            .iter()
            .map(|it| it.as_ref().is_some_and(|it| it.is_word_for_word))
            .collect();
        assert_eq!(exact, [true, false]);
        assert!(checked_in(&[text], "... !").is_empty());
    }

    #[test]
    fn the_text_that_has_the_quote_is_found_among_many() {
        let near = "What is it? It is what is left.\n";
        let texts = [
            near,
            near,
            near,
            near,
            near,
            near,
            "So it is what it is.\n",
            near,
        ];
        let checked = checked_in(&texts, "It is what it is");
        let place = checked[0].as_ref().unwrap();
        assert!(place.is_word_for_word);
        assert_eq!(place.name, "6");
    }
}
