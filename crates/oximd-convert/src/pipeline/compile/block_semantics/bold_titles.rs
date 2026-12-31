use oximd_core::{BlockKind, HeadingSource, StructuredBlockRecord, StructuredPageRecord};
use oximd_markdown::holds_a_link_isbn_or_price;

use super::document_title::spans_run_contiguously;
use super::headings::{explicit_heading_level_hint, heading_line_group};
use super::page_context::PageDocumentContext;
use super::{BlockSemantics, block_is_all_bold};
use crate::pipeline::prepare::list_items;
use crate::pipeline::prepare::text_normalization::squeeze_spaces;

const BOLD_TITLE_MAX_LINES: usize = 2;

const BOLD_TITLE_MAX_WORDS: usize = 12;

const BOLD_LABEL_MAX_WORDS: usize = 6;

const BOLD_TITLE_MIN_LETTERS: usize = 3;

pub(super) const BOLD_TITLE_MAX_SPAN_GAP_EM: f64 = 1.5;

pub(crate) fn promote_standalone_bold_titles(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) {
    let mut candidates: Vec<(usize, usize, String)> = Vec::new();
    let mut body_paragraphs = 0usize;
    for (page_index, (page, semantics)) in pages.iter().zip(all_page_semantics.iter()).enumerate() {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        for (index, (block, block_semantics)) in page.iter().zip(semantics).enumerate() {
            let lone_numbered_item = block_semantics.kind == BlockKind::List
                && !list_items::is_an_item(block)
                && block.raw_lines.len() == 1
                && opens_with_section_number(block.text.trim());
            let all_bold = block_is_all_bold(block);
            if !all_bold && matches!(block_semantics.kind, BlockKind::Paragraph | BlockKind::List) {
                body_paragraphs += 1;
            }
            if (block_semantics.kind != BlockKind::Paragraph && !lone_numbered_item)
                || !all_bold
                || block.no_title.is_some()
            {
                continue;
            }
            let introduces_body = page
                .get(index + 1)
                .zip(semantics.get(index + 1))
                .is_some_and(|(next, next_semantics)| {
                    matches!(next_semantics.kind, BlockKind::Paragraph | BlockKind::List)
                        && !block_is_all_bold(next)
                        && !continues_a_sentence(&next.text)
                });
            let breaks_a_word = index
                .checked_sub(1)
                .and_then(|previous| page.get(previous))
                .is_some_and(|previous| previous.text.trim_end().ends_with('-'));
            if breaks_a_word {
                continue;
            }
            let introduces_a_list = semantics
                .get(index + 1)
                .is_some_and(|next| next.kind == BlockKind::List);
            if let Some(title) = introduces_body
                .then(|| standalone_bold_title_text(block, introduces_a_list))
                .flatten()
            {
                candidates.push((page_index, index, title));
            }
        }
    }
    let unnumbered = candidates
        .iter()
        .filter(|(_, _, title)| !opens_with_section_number(title))
        .count();
    if unnumbered * 2 > body_paragraphs {
        candidates.retain(|(_, _, title)| opens_with_section_number(title));
    }
    if candidates.is_empty() {
        return;
    }

    let deepest_level = all_page_semantics
        .iter()
        .flatten()
        .filter(|semantics| semantics.kind == BlockKind::Heading)
        .filter_map(|semantics| semantics.heading_level)
        .max()
        .unwrap_or(1);

    for (page_index, index, title) in candidates {
        let line_count = pages[page_index][index].raw_lines.len();
        let (level, source) = match explicit_heading_level_hint(&title) {
            Some(level) => (level, HeadingSource::Numbering),
            None => (deepest_level + 1, HeadingSource::Style),
        };
        all_page_semantics[page_index][index] =
            BlockSemantics::heading(level, title, line_count, source);
    }
}

pub(super) fn opens_with_section_number(title: &str) -> bool {
    let Some((token, rest)) = title.split_once(char::is_whitespace) else {
        return false;
    };
    let number = token.trim_end_matches(['.', ')', ':', '-']);
    let arabic = !number.is_empty()
        && number
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let lettered = number.len() == 1 && number.bytes().all(|b| b.is_ascii_uppercase());
    let roman = token.ends_with(['.', ')']) && (lettered || is_section_numeral(number));
    (arabic || roman)
        && rest
            .trim_start_matches(['-', '\u{2013}', ':', ' '])
            .starts_with(char::is_uppercase)
}

const LAST_ROMAN_SECTION: u32 = 399;

fn is_section_numeral(number: &str) -> bool {
    number.bytes().all(|b| b.is_ascii_uppercase())
        && oximd_core::roman_numeral_value(number).is_some_and(|value| value <= LAST_ROMAN_SECTION)
}

fn continues_a_sentence(text: &str) -> bool {
    let word: String = text
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .chars()
        .take_while(|ch| ch.is_alphabetic())
        .collect();
    word.chars().count() >= 2 && word.starts_with(char::is_lowercase)
}

fn standalone_bold_title_text(
    block: &StructuredBlockRecord,
    introduces_a_list: bool,
) -> Option<String> {
    if block.table_grid.is_some()
        || block.raw_lines.is_empty()
        || block.raw_lines.len() > BOLD_TITLE_MAX_LINES
        || !spans_run_contiguously(block)
    {
        return None;
    }
    let title = match heading_line_group(&block.raw_lines) {
        Some(group) => group.joined_text,
        None => numbered_title_line(block)?,
    };
    let words = title
        .split_whitespace()
        .filter(|word| word.contains(char::is_alphanumeric))
        .count();
    let letters = title.chars().filter(|ch| ch.is_alphabetic()).count();
    let labels_a_list = introduces_a_list && words <= BOLD_LABEL_MAX_WORDS;
    let left_open = title.ends_with(['.', ',', ';']) || (title.ends_with(':') && !labels_a_list);
    (words <= BOLD_TITLE_MAX_WORDS
        && letters >= BOLD_TITLE_MIN_LETTERS
        && (opens_like_a_title(&title) || opens_with_code(block))
        && !left_open)
        .then_some(title)
}

pub(super) fn opens_like_a_title(title: &str) -> bool {
    title
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase() || ch.is_ascii_digit())
}

fn opens_with_code(block: &StructuredBlockRecord) -> bool {
    let mut spans = block.lines.iter().flat_map(|line| &line.spans);
    spans
        .find(|span| !span.text.trim().is_empty())
        .is_some_and(|span| span.is_monospace)
}

fn numbered_title_line(block: &StructuredBlockRecord) -> Option<String> {
    let [line] = block.raw_lines.as_slice() else {
        return None;
    };
    let line = squeeze_spaces(line);
    let plain_title = !line.ends_with(['?', '!'])
        && !line.contains('|')
        && line.split_whitespace().count() <= 14
        && !holds_a_link_isbn_or_price(&line);
    (opens_with_section_number(&line) && plain_title).then_some(line)
}
