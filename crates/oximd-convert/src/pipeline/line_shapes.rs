use oximd_core::{
    StructuredLineRecord, StructuredSpanRecord, split_list_marker, writes_without_spaces,
};
use oximd_layout::{Mark, TextLine, Word};

const LETTER_GAP_EM: f64 = 0.12;
const LEADER_MIN_DOTS: usize = 4;
const ITEM_NUMBER_MAX_DIGITS: usize = 3;
const ROMAN_NUMBER_MAX_LETTERS: usize = 5;
const SIZE_TOLERANCE: f64 = 0.05;
const ICON_MIN_SIZE_RATIO: f64 = 1.6;
const LONE_SIGNS: [&str; 8] = ["-", "\u{2013}", "\u{2014}", "*", "o", "+", "O", "0"];

struct PlacedWord {
    text: String,
    left: f64,
    right: f64,
}

pub(super) fn text_line(line: &StructuredLineRecord) -> Option<TextLine> {
    let (spans, text) = without_an_icon(line);
    let words = placed_words(spans);
    let first = words.first()?;
    let opening = if first.text.starts_with(writes_without_spaces) {
        (first.right - first.left) / first.text.chars().count() as f64
    } else {
        first.right - first.left
    };
    let sizes = by_share_of_the_line(spans, |size, _| size);
    let baseline = by_share_of_the_line(spans, |_, bottom| bottom);
    let mut placed: Vec<Word> = words
        .iter()
        .map(|word| Word {
            left: word.left,
            right: word.right,
        })
        .collect();
    placed.sort_by(|a, b| a.left.total_cmp(&b.left));
    Some(TextLine {
        words: placed,
        baseline: *baseline.first()?,
        sizes,
        opening,
        mark: mark_of(&words, text),
        right_to_left: is_right_to_left(text),
        has_leader: leads_to_its_last_word(text),
    })
}

pub(super) fn without_an_icon(line: &StructuredLineRecord) -> (&[StructuredSpanRecord], &str) {
    let text = line.text.trim_start();
    let blank = line.spans.iter().take_while(|span| is_blank(span)).count();
    let beside = line.spans.get(blank + 1..).unwrap_or_default();
    let icon = line
        .spans
        .get(blank)
        .filter(|sign| is_an_icon(sign, beside));
    match icon.and_then(|icon| text.strip_prefix(icon.text.trim())) {
        Some(text) => (beside, text.trim_start()),
        None => (&line.spans, text),
    }
}

fn is_blank(span: &StructuredSpanRecord) -> bool {
    span.text.trim().is_empty()
}

fn is_an_icon(span: &StructuredSpanRecord, beside: &[StructuredSpanRecord]) -> bool {
    let sizes = beside.iter().filter(|span| !is_blank(span));
    !span.text.contains(char::is_alphanumeric)
        && sizes
            .map(|span| span.size)
            .reduce(f64::max)
            .is_some_and(|size| span.size >= ICON_MIN_SIZE_RATIO * size)
}

fn placed_words(spans: &[StructuredSpanRecord]) -> Vec<PlacedWord> {
    let mut words: Vec<PlacedWord> = Vec::new();
    let mut in_a_word = false;
    for span in spans {
        let Some((left, _, right, _)) = span.bbox else {
            continue;
        };
        let width = (right - left) / span.text.chars().count().max(1) as f64;
        for (at, ch) in span.text.chars().enumerate() {
            if ch.is_whitespace() {
                in_a_word = false;
                continue;
            }
            let start = left + width * at as f64;
            let end = start + width;
            let touched = words.last_mut().filter(|word| {
                let gap = (start - word.right).max(word.left - end);
                in_a_word && gap < LETTER_GAP_EM * span.size
            });
            match touched {
                Some(word) => {
                    word.text.push(ch);
                    word.left = word.left.min(start);
                    word.right = word.right.max(end);
                }
                None => words.push(PlacedWord {
                    text: ch.to_string(),
                    left: start,
                    right: end,
                }),
            }
            in_a_word = true;
        }
    }
    words
}

fn by_share_of_the_line(
    spans: &[StructuredSpanRecord],
    measure: impl Fn(f64, f64) -> f64,
) -> Vec<f64> {
    let mut found: Vec<(f64, usize)> = Vec::new();
    for span in spans {
        let letters = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
        let Some((.., bottom)) = span.bbox.filter(|_| letters > 0) else {
            continue;
        };
        let value = measure(span.size, bottom);
        match found
            .iter_mut()
            .find(|(other, _)| (other - value).abs() < SIZE_TOLERANCE)
        {
            Some((_, count)) => *count += letters,
            None => found.push((value, letters)),
        }
    }
    found.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    found.into_iter().map(|(value, _)| value).collect()
}

fn mark_of(words: &[PlacedWord], text: &str) -> Mark {
    let Some(first) = words.first() else {
        return Mark::None;
    };
    let opens_with_a_lone_sign = words.len() > 1 && LONE_SIGNS.contains(&first.text.as_str());
    if let Some((number, _)) = item_number(text) {
        Mark::Number(number)
    } else if opens_with_an_item_sign(text) {
        Mark::Bullet
    } else if opens_with_a_reference(text) {
        Mark::None
    } else if opens_with_a_lone_sign
        || is_an_item_label(&first.text)
        || split_list_marker(text).is_some()
    {
        Mark::Label
    } else {
        Mark::None
    }
}

pub(super) fn item_number(text: &str) -> Option<(u32, char)> {
    let inside = text.strip_prefix(['(', '[']).unwrap_or(text);
    let after = inside.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let digits = &inside[..inside.len() - after.len()];
    let closing = after.chars().next()?;
    let is_an_item = digits.len() <= ITEM_NUMBER_MAX_DIGITS
        && matches!(closing, '.' | ')' | ']' | ':')
        && !after[1..].starts_with(|ch: char| ch.is_ascii_digit())
        && !opens_with_a_reference(text);
    Some((digits.parse().ok().filter(|_| is_an_item)?, closing))
}

fn opens_with_a_reference(text: &str) -> bool {
    let is_circled = |ch: char| matches!(ch, '\u{2460}'..='\u{24FF}' | '\u{2776}'..='\u{2793}');
    let after = text.strip_prefix(is_circled).or_else(|| {
        text.strip_prefix(['(', '['])
            .map(|inside| inside.trim_start_matches(|ch: char| ch.is_ascii_digit()))
            .and_then(|after| after.strip_prefix([')', ']']))
    });
    after.is_some_and(|after| {
        after.starts_with(|ch: char| !ch.is_alphanumeric() && !ch.is_whitespace() && ch != ':')
    })
}

fn opens_with_an_item_sign(text: &str) -> bool {
    let mut chars = text.chars();
    let (Some(first), next) = (chars.next(), chars.next()) else {
        return false;
    };
    let is_private = matches!(first, '\u{e000}'..='\u{f8ff}');
    is_item_sign(first) && !(is_private && next.is_some_and(|ch| !ch.is_whitespace()))
}

fn is_item_sign(ch: char) -> bool {
    oximd_core::is_list_marker_glyph(ch)
        || matches!(
            u32::from(ch),
            0x203A | 0xBB | 0x2190..=0x21FF | 0x2219 | 0x22A0 | 0x25A0..=0x2775 | 0x2794..=0x27BF | 0x2B00..=0x2BFF
        )
}

fn is_an_item_label(word: &str) -> bool {
    let inner = word.trim_matches(['(', ')', '[', ']', '.', ':']);
    let is_a_short_number = |part: &str| {
        (1..=ITEM_NUMBER_MAX_DIGITS).contains(&part.len())
            && part.chars().all(|ch| ch.is_ascii_digit())
    };
    !inner.is_empty()
        && inner.len() < word.len()
        && (inner.chars().count() == 1 && inner.chars().all(char::is_alphabetic)
            || inner.len() <= ROMAN_NUMBER_MAX_LETTERS
                && inner.chars().all(|ch| "ivxlcIVXLC".contains(ch))
            || inner.split('.').all(is_a_short_number))
}

fn leads_to_its_last_word(text: &str) -> bool {
    let is_dot = |ch: char| matches!(ch, '.' | '\u{b7}' | '_' | '\u{2026}');
    let text = text.trim_end();
    let last = text.trim_end_matches(|ch: char| !ch.is_whitespace() && !is_dot(ch));
    let dots = last
        .chars()
        .rev()
        .take_while(|&ch| ch.is_whitespace() || is_dot(ch));
    let count: usize = dots
        .map(|ch| match ch {
            '\u{2026}' => 3,
            ch if ch.is_whitespace() => 0,
            _ => 1,
        })
        .sum();
    count >= LEADER_MIN_DOTS
}

fn is_right_to_left(text: &str) -> bool {
    let is_turned =
        |ch: &char| matches!(u32::from(*ch), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF);
    let letters = || text.chars().filter(|ch| ch.is_alphabetic());
    letters().filter(is_turned).count() * 2 > letters().count()
}
