use super::*;

const MIN_INDEX_LINES: usize = 3;
const INDEX_REFERENCED_SHARE: (usize, usize) = (3, 5);
const MAX_PAGE_REFERENCE_DIGITS: usize = 4;
const INDEX_ENTRY_INDENT_EM: f64 = 0.5;

pub(super) fn side_text(spans: &[&TextSpanOut]) -> String {
    let word_gaps = WordGaps::for_spans(dominant_line_style(spans).size, spans);
    let mut text = String::new();
    for (at, span) in spans.iter().enumerate() {
        if at > 0 && word_gaps.separates(span.x - span_end(spans[at - 1]), &text, &span.text) {
            text.push(' ');
        }
        text.push_str(&span.text);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn ends_in_a_page_number(text: &str) -> bool {
    let Some(last) = text.split_whitespace().next_back() else {
        return false;
    };
    let reference = last.trim_end_matches([',', '.', ';']);
    let parts: Vec<&str> = reference.split(['-', '\u{2013}']).collect();
    parts.len() <= 2
        && parts.iter().all(|part| {
            (1..=MAX_PAGE_REFERENCE_DIGITS).contains(&part.len())
                && part.chars().all(|ch| ch.is_ascii_digit())
        })
        && text.chars().any(char::is_alphabetic)
}

pub(super) fn reads_as_index(lines: &[&[&TextSpanOut]], size: f64) -> bool {
    if lines.len() < MIN_INDEX_LINES {
        return false;
    }
    let texts: Vec<String> = lines.iter().map(|spans| side_text(spans)).collect();
    let referenced = texts
        .iter()
        .filter(|text| ends_in_a_page_number(text))
        .count();
    let multi_digit = texts
        .iter()
        .filter(|text| ends_in_a_page_number(text))
        .filter(|text| {
            text.trim_end_matches([',', '.', ';'])
                .rsplit(|ch: char| !ch.is_ascii_digit())
                .next()
                .is_some_and(|digits| digits.len() >= 2)
        })
        .count();
    let after_comma = texts
        .iter()
        .filter(|text| {
            text.rsplit_once(", ")
                .is_some_and(|(_, tail)| tail.starts_with(|ch: char| ch.is_ascii_digit()))
        })
        .count();
    let margin = lines
        .iter()
        .map(|spans| side_extent(spans).0)
        .fold(f64::INFINITY, f64::min);
    let entries: Vec<String> = lines
        .iter()
        .zip(&texts)
        .filter(|(spans, _)| side_extent(spans).0 <= margin + size * INDEX_ENTRY_INDENT_EM)
        .filter_map(|(_, text)| {
            text.split(|ch: char| !ch.is_alphanumeric())
                .find(|word| word.chars().any(char::is_alphabetic))
                .map(str::to_lowercase)
        })
        .collect();
    let pairs = entries.len().saturating_sub(1);
    let ascending = entries.windows(2).filter(|pair| pair[0] <= pair[1]).count();
    let (share, of) = INDEX_REFERENCED_SHARE;
    referenced * of >= lines.len() * share
        && multi_digit * 2 >= referenced
        && after_comma * 3 >= lines.len()
        && pairs >= 2
        && ascending * 10 >= pairs * 7
}
