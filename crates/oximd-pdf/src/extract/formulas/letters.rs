use std::ops::Range;

use oximd_core::{is_binary_operator, is_relation};

use super::*;

const WORD_OF_THE_TEXT_MIN_LETTERS: usize = 3;
pub(super) const PRODUCT_MAX_LETTERS: usize = 3;
const ARGUMENTS_MAX_SIGNS: usize = 20;

pub(super) fn is_unknown_letter(ch: char) -> bool {
    matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{FFFD}')
}

pub(super) fn is_a_compound_hyphen(items: &[Item], row: &[usize], at: usize) -> bool {
    let Some(&[a, b, hyphen, c, d]) = at
        .checked_sub(2)
        .and_then(|from| row.get(from..from + 5))
        .and_then(|part| part.first_chunk::<5>())
    else {
        return false;
    };
    let face = |index: usize| {
        let letter = &items[index];
        (letter.family, letter.bold, letter.italic)
    };
    let glued = |a: usize, b: usize| items[b].x0 - items[a].x1 <= LETTER_GAP_EM * items[b].size;
    !items[hyphen].math
        && matches!(items[hyphen].plain.as_str(), "-" | "\u{2010}")
        && [a, b, c, d]
            .iter()
            .all(|&index| items[index].is_text_letter() && !items[index].mono)
        && [b, c, d].iter().all(|&index| face(index) == face(a))
        && [(a, b), (b, hyphen), (hyphen, c), (c, d)]
            .iter()
            .all(|&(a, b)| glued(a, b))
}

pub(super) fn mark_notes(items: &mut [Item], bars: &[Bar], body: f64) {
    let mut numbers = numbers_of(items);
    numbers.retain(|number| !stands_on_a_bar(items, number, bars));
    let value = |number: &Range<usize>| -> String {
        items[number.clone()]
            .iter()
            .map(|digit| digit.plain.as_str())
            .collect()
    };
    let raised: Vec<&Range<usize>> = numbers
        .iter()
        .filter(|number| is_raised(items, number))
        .collect();
    let mut marks: Vec<Range<usize>> = raised
        .iter()
        .filter(|mark| follows_a_sentence(items, mark))
        .map(|mark| (*mark).clone())
        .collect();
    let mut labels: Vec<Range<usize>> = Vec::new();
    for label in &numbers {
        if !opens_a_note(items, label, body) {
            continue;
        }
        let mut called = raised.iter().filter(|mark| value(mark) == value(label));
        if let (Some(&mark), None) = (called.next(), called.next())
            && !items[mark.start - 1].math
            && items[mark.start].base > items[label.start].base
        {
            marks.push(mark.clone());
        }
        labels.push(label.clone());
    }
    for mark in marks {
        let (base, size) = (items[mark.start - 1].base, items[mark.start - 1].size);
        for digit in &mut items[mark] {
            digit.kind = Kind::NoteMark;
            digit.base = base;
            digit.size = size;
        }
    }
    for digit in labels.into_iter().flatten() {
        items[digit].kind = Kind::NoteMark;
    }
}

fn stands_on_a_bar(items: &[Item], number: &Range<usize>, bars: &[Bar]) -> bool {
    let (first, last) = (&items[number.start], &items[number.end - 1]);
    bars.iter().any(|bar| {
        bar.x0 <= first.center()
            && bar.x1 >= last.center()
            && (0.0..=0.6 * first.size).contains(&(first.base - bar.y))
    })
}

fn follows_a_sentence(items: &[Item], mark: &Range<usize>) -> bool {
    let sign = items[mark.start - 1].plain.as_str();
    let last = &items[mark.end - 1];
    let is_followed = items.get(mark.end).is_some_and(|next| {
        matches!(next.kind, Kind::Letter | Kind::Digit)
            && (next.base - items[mark.start - 1].base).abs() <= 0.1 * next.size
            && (-0.1..=0.1).contains(&((next.x0 - last.x1) / next.size))
    });
    matches!(
        sign,
        "." | "," | ";" | ":" | "?" | "!" | "\"" | "\u{201D}" | "\u{2019}"
    ) && !is_followed
}

const NOTE_NUMBER_MAX_DIGITS: usize = 3;

fn numbers_of(items: &[Item]) -> Vec<Range<usize>> {
    let is_a_digit = |item: &Item| item.kind == Kind::Digit && !item.math && !item.mono;
    let mut numbers: Vec<Range<usize>> = Vec::new();
    for index in (0..items.len()).filter(|&index| is_a_digit(&items[index])) {
        match numbers.last_mut() {
            Some(number)
                if number.end == index
                    && items[index].size == items[index - 1].size
                    && is_on_the_row(&items[index - 1], &items[index])
                    && (-0.1..=LETTER_GAP_EM).contains(
                        &((items[index].x0 - items[index - 1].x1) / items[index].size),
                    ) =>
            {
                number.end += 1;
            }
            _ => numbers.push(index..index + 1),
        }
    }
    numbers.retain(|number| number.len() <= NOTE_NUMBER_MAX_DIGITS);
    numbers
}

fn is_raised(items: &[Item], number: &Range<usize>) -> bool {
    let Some(host) = number.start.checked_sub(1).map(|before| &items[before]) else {
        return false;
    };
    let mark = &items[number.start];
    mark.size <= SCRIPT_MAX_RATIO * host.size
        && (0.2..=0.6).contains(&((mark.base - host.base) / host.size))
        && (-0.1..=0.3).contains(&((mark.x0 - host.x1) / host.size))
}

fn opens_a_note(items: &[Item], number: &Range<usize>, body: f64) -> bool {
    let label = &items[number.start];
    let end = number.end
        + usize::from(
            items
                .get(number.end)
                .is_some_and(|sign| matches!(sign.plain.as_str(), "." | ")")),
        );
    let on_the_row = |item: &Item| (item.base - label.base).abs() <= 0.6 * item.size;
    let follows_text = items.iter().any(|before| {
        on_the_row(before) && (-0.1..=3.0).contains(&((label.x0 - before.x1) / before.size))
    });
    let opens_text = items.get(end..end + 2).is_some_and(|text| {
        text.iter().all(|letter| {
            letter.kind == Kind::Letter && letter.size < NOTE_MAX_RATIO * body && on_the_row(letter)
        }) && (0.0..=2.0).contains(&((text[0].x0 - items[end - 1].x1) / text[0].size))
    });
    !follows_text && opens_text
}

const NOTE_MAX_RATIO: f64 = 0.95;

pub(super) fn take_code_rows(items: &mut Vec<Item>) -> Vec<Item> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| {
        items[b]
            .base
            .total_cmp(&items[a].base)
            .then(items[a].x0.total_cmp(&items[b].x0))
    });
    let hangs_on = |script: &Item, host: &Item| {
        script.size <= SCRIPT_MAX_RATIO * host.size
            && (script.base - host.base).abs() <= 0.5 * host.size
            && (-0.1..=0.3).contains(&((script.x0 - host.x1) / host.size))
    };
    let mut in_code = vec![false; items.len()];
    for row in order.chunk_by(|&a, &b| is_on_the_row(&items[a], &items[b])) {
        let mut row = row.to_vec();
        row.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
        let goes_on =
            |&a: &usize, &b: &usize| items[b].x0 - items[a].x1 <= CODE_MAX_GAP_EM * items[b].size;
        for part in row.chunk_by(goes_on) {
            let is_written =
                |index: &&usize| matches!(items[**index].kind, Kind::Letter | Kind::Digit);
            let is_built = |index: &usize| {
                matches!(
                    items[*index].kind,
                    Kind::Operator | Kind::Integral | Kind::Radical | Kind::Piece(_)
                )
            };
            let is_code = |index: &usize| items[*index].mono;
            if part.iter().any(is_code)
                && !part.iter().any(is_built)
                && part.iter().filter(is_written).all(is_code)
                && !items
                    .iter()
                    .any(|host| !host.mono && hangs_on(&items[part[0]], host))
            {
                part.iter().for_each(|&index| in_code[index] = true);
            }
        }
    }
    let rows: Vec<usize> = (0..items.len()).filter(|&index| in_code[index]).collect();
    for index in (0..items.len()).filter(|&index| items[index].mono) {
        in_code[index] |= rows
            .iter()
            .any(|&host| hangs_on(&items[index], &items[host]));
    }
    let mut in_code = in_code.into_iter();
    let (code, kept) = std::mem::take(items)
        .into_iter()
        .partition(|_| in_code.next().unwrap_or(false));
    *items = kept;
    code
}

const CODE_MAX_GAP_EM: f64 = 3.0;

pub(super) fn drop_code(items: &mut Vec<Item>) {
    let stands_beside = |code: &Item, other: Option<&Item>, gap: f64, reach: f64| {
        other.is_some_and(|other| {
            other.math
                && (other.base - code.base).abs() <= 0.9 * code.size.max(other.size)
                && (-0.3..=reach).contains(&(gap / code.size))
        })
    };
    let goes_on = |a: &Item, b: &Item| {
        let gap = (b.x0 - a.x1) / b.size;
        a.mono == b.mono && (!a.mono || is_on_the_row(a, b) && gap <= LETTER_GAP_EM)
    };
    let mut kept = Vec::with_capacity(items.len());
    for run in items.chunk_by(goes_on) {
        let at = kept.len();
        let (first, last) = (&run[0], &run[run.len() - 1]);
        let before = at.checked_sub(1).map(|before| &items[before]);
        let after = items.get(at + run.len());
        let names_something = run
            .iter()
            .any(|item| matches!(item.kind, Kind::Letter | Kind::Digit));
        let gap_before = before.map_or(f64::INFINITY, |item| first.x0 - item.x1);
        let gap_after = after.map_or(f64::INFINITY, |item| item.x0 - last.x1);
        let is_kept = !first.mono
            || if names_something {
                stands_beside(first, before, gap_before, 0.3)
                    || stands_beside(last, after, gap_after, 0.3)
            } else {
                stands_beside(first, before, gap_before, RUN_MAX_GAP_EM)
                    && stands_beside(last, after, gap_after, RUN_MAX_GAP_EM)
            };
        kept.extend(std::iter::repeat_n(is_kept, run.len()));
    }
    let mut kept = kept.into_iter();
    items.retain(|_| kept.next().unwrap_or(true));
}

pub(super) fn mark_greek(items: &mut [Item]) {
    let is_of_a_text = |item: &Item| {
        !item.math
            && !item.mono
            && match item.first_char() {
                '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' => item.kind == Kind::Letter,
                letter => is_greek(letter),
            }
    };
    let words = glued_letters(items, is_of_a_text);
    let is_a_word = |word: &&Range<usize>| word.len() >= WORD_OF_THE_TEXT_MIN_LETTERS;
    let in_words: usize = words.iter().filter(is_a_word).map(Range::len).sum();
    let all: usize = words.iter().map(Range::len).sum();
    if 2 * in_words > all {
        return;
    }
    for word in words {
        if items[word.clone()]
            .iter()
            .all(|letter| is_greek(letter.first_char()))
        {
            items[word].iter_mut().for_each(|letter| letter.math = true);
        }
    }
}

pub(super) fn mark_borrowed(items: &mut [Item]) {
    let own = items
        .iter()
        .filter(|item| item.math && !item.bold && is_latin(item))
        .count();
    let words = glued_letters(items, |item| !item.math && is_latin(item));
    let variables: Vec<Range<usize>> = (0..words.len())
        .filter(|&at| {
            let word = &words[at];
            items[word.start].italic
                && word.len() <= PRODUCT_MAX_LETTERS
                && stands_in_upright_text(items, &words, at)
                && !is_a_part_of_a_word(items, &words, at)
                && !is_abbreviated(items, &words, at)
        })
        .map(|at| words[at].clone())
        .collect();
    let lone: Vec<usize> = variables
        .iter()
        .filter(|word| word.len() == 1)
        .map(|word| word.start)
        .collect();
    if lone.len() <= own {
        return;
    }
    for word in variables {
        let is_variable = match word.len() {
            1 => !is_a_list_mark(items, word.start),
            _ => {
                is_beside_a_sign_or_index(items, &word)
                    || is_an_argument(items, &word)
                    || is_divided(items, &word, &lone)
            }
        };
        if is_variable {
            items[word].iter_mut().for_each(|letter| letter.math = true);
        }
    }
}

fn is_divided(items: &[Item], word: &Range<usize>, lone: &[usize]) -> bool {
    let glued = |a: usize, b: usize| {
        is_on_the_row(&items[a], &items[b])
            && items[b].x0 - items[a].x1 <= THIN_SPACE_EM * items[b].size
    };
    let is_an_operand = |at: usize| {
        items[at].kind == Kind::Digit
            || matches!(items[at].plain.as_str(), "(" | ")")
            || lone.binary_search(&at).is_ok()
    };
    let by_what_follows = items.len() > word.end + 1
        && items[word.end].plain == "/"
        && glued(word.end - 1, word.end)
        && glued(word.end, word.end + 1)
        && is_an_operand(word.end + 1);
    let what_precedes = word.start >= 2
        && items[word.start - 1].plain == "/"
        && glued(word.start - 1, word.start)
        && glued(word.start - 2, word.start - 1)
        && is_an_operand(word.start - 2);
    by_what_follows || what_precedes
}

fn is_latin(item: &Item) -> bool {
    item.kind == Kind::Letter && !item.mono && item.plain.chars().all(|ch| ch.is_ascii_alphabetic())
}

fn glued_letters(items: &[Item], is_wanted: impl Fn(&Item) -> bool) -> Vec<Range<usize>> {
    let follows = |before: &Item, letter: &Item| {
        before.size == letter.size
            && before.family == letter.family
            && before.italic == letter.italic
            && is_on_the_row(before, letter)
            && (-0.1..=LETTER_GAP_EM).contains(&((letter.x0 - before.x1) / letter.size))
    };
    let mut words: Vec<Range<usize>> = Vec::new();
    for index in 0..items.len() {
        if !is_wanted(&items[index]) {
            continue;
        }
        match words.last_mut() {
            Some(word) if word.end == index && follows(&items[index - 1], &items[index]) => {
                word.end += 1;
            }
            _ => words.push(index..index + 1),
        }
    }
    words
}

fn is_on_the_row(a: &Item, b: &Item) -> bool {
    (a.base - b.base).abs() <= 0.05 * a.size.max(b.size)
}

fn stands_in_upright_text(items: &[Item], words: &[Range<usize>], at: usize) -> bool {
    let size = items[words[at].start].size;
    let is_of_the_text = |word: &&Range<usize>| {
        word.len() >= WORD_OF_THE_TEXT_MIN_LETTERS
            && items[word.start].size > SCRIPT_MAX_RATIO * size
    };
    let before = words[..at].iter().rev().find(is_of_the_text);
    let after = words[at + 1..].iter().find(is_of_the_text);
    let around: Vec<&Item> = [before, after]
        .into_iter()
        .flatten()
        .map(|word| &items[word.start])
        .collect();
    let letter = &items[words[at].start];
    let on_the_row: Vec<&Item> = around
        .iter()
        .copied()
        .filter(|item| is_on_the_row(item, letter))
        .collect();
    let decisive = if on_the_row.is_empty() {
        around
    } else {
        on_the_row
    };
    !decisive.is_empty() && decisive.iter().all(|item| !item.italic)
}

fn is_a_part_of_a_word(items: &[Item], words: &[Range<usize>], at: usize) -> bool {
    let is_glued = |before: &Range<usize>, after: &Range<usize>| {
        let (last, first) = (&items[before.end - 1], &items[after.start]);
        before.end == after.start
            && last.size == first.size
            && is_on_the_row(last, first)
            && first.x0 - last.x1 <= GLUED_EM * first.size
    };
    let is_a_word = |word: &&Range<usize>| word.len() >= WORD_OF_THE_TEXT_MIN_LETTERS;
    let before = at.checked_sub(1).map(|before| &words[before]);
    let after = words.get(at + 1);
    before
        .filter(is_a_word)
        .is_some_and(|before| is_glued(before, &words[at]))
        || after
            .filter(is_a_word)
            .is_some_and(|after| is_glued(&words[at], after))
}

fn is_abbreviated(items: &[Item], words: &[Range<usize>], at: usize) -> bool {
    let glued = |a: usize, b: usize| {
        (-0.1..=LETTER_GAP_EM).contains(&((items[b].x0 - items[a].x1) / items[b].size))
    };
    let go_on = |first: &Range<usize>, second: &Range<usize>| {
        let (letter, stop, next) = (first.start, first.end, second.start);
        first.len() == 1
            && second.len() == 1
            && next == stop + 1
            && items[stop].plain == "."
            && items[letter].italic == items[next].italic
            && is_on_the_row(&items[letter], &items[next])
            && glued(letter, stop)
            && glued(stop, next)
    };
    at > 0 && go_on(&words[at - 1], &words[at])
        || words
            .get(at + 1)
            .is_some_and(|next| go_on(&words[at], next))
}

fn is_a_list_mark(items: &[Item], at: usize) -> bool {
    let glued = |a: &Item, b: &Item| is_on_the_row(a, b) && b.x0 - a.x1 <= GLUED_EM * b.size;
    let (Some(open), Some(close)) = (
        at.checked_sub(1).map(|before| &items[before]),
        items.get(at + 1),
    ) else {
        return false;
    };
    let is_enclosed = open.plain == "("
        && close.plain == ")"
        && glued(open, &items[at])
        && glued(&items[at], close);
    let is_an_argument = at
        .checked_sub(2)
        .is_some_and(|before| items[before].kind != Kind::Digit && glued(&items[before], open));
    is_enclosed && !is_an_argument
}

fn is_an_argument(items: &[Item], word: &Range<usize>) -> bool {
    let glued = |a: &Item, b: &Item| is_on_the_row(a, b) && b.x0 - a.x1 <= GLUED_EM * b.size;
    let ends = items.get(word.end).is_some_and(|next| {
        matches!(next.plain.as_str(), ")" | ",") && glued(&items[word.end - 1], next)
    });
    let starts = word
        .start
        .checked_sub(1)
        .is_some_and(|before| matches!(items[before].plain.as_str(), "(" | ","));
    if !ends || !starts {
        return false;
    }
    let mut depth = 0;
    let open = (word.start.saturating_sub(ARGUMENTS_MAX_SIGNS)..word.start)
        .rev()
        .find(|&index| match items[index].plain.as_str() {
            ")" => {
                depth += 1;
                false
            }
            "(" => {
                depth -= 1;
                depth < 0
            }
            _ => false,
        });
    let Some([before, name]) = open
        .and_then(|open| open.checked_sub(2))
        .map(|from| &items[from..from + 2])
    else {
        return false;
    };
    is_latin(name)
        && open.is_some_and(|open| glued(name, &items[open]))
        && !(is_latin(before) && glued(before, name))
}

fn is_beside_a_sign_or_index(items: &[Item], word: &Range<usize>) -> bool {
    let (first, last) = (&items[word.start], &items[word.end - 1]);
    let is_joining = |item: &Item| {
        let sign = item.first_char();
        item.math && item.kind == Kind::Sign && (is_relation(sign) || is_binary_operator(sign))
    };
    let before = word.start.checked_sub(1).map(|before| &items[before]);
    let after = items.get(word.end);
    let follows_a_sign = before.is_some_and(|item| {
        is_joining(item)
            && is_on_the_row(item, first)
            && first.x0 - item.x1 <= OPERATOR_JOIN_GAP_EM * first.size
    });
    let goes_on = after.is_some_and(|item| {
        let gap = (item.x0 - last.x1) / last.size;
        let shift = (item.base - last.base).abs() / last.size;
        let is_an_index = item.size <= SCRIPT_MAX_RATIO * last.size
            && (0.08..=0.9).contains(&shift)
            && (-0.3..=0.3).contains(&gap);
        let is_a_sign =
            is_joining(item) && is_on_the_row(item, last) && gap <= OPERATOR_JOIN_GAP_EM;
        is_an_index || is_a_sign
    });
    follows_a_sign || goes_on
}
