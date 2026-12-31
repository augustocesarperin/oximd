use oximd_core::{
    BlockKind, Division, StructuredBlockRecord, StructuredPageRecord, is_back_matter_title,
    is_contents_title, is_front_matter_title, opening_division,
};
use oximd_markdown::{STRUCT_ISBN_RE, STRUCT_URLISH_RE};

use super::headings::{
    PageHeadingScale, looks_numbered_heading_normalized, normalize_leading_mixed_heading_block,
};
use super::{BlockSemantics, is_small_text, looks_like_sentence, median_line_size};
use crate::pipeline::compile::footnote_links::is_called_from_above;
use crate::pipeline::compile::structural_toc::{
    is_page_label, structured_block_is_front_matter_page_label, structured_block_is_toc_heading,
    structured_block_toc_entry_score,
};
use crate::pipeline::prepare::tables::positioned_tables::block_lines;
use crate::pipeline::prepare::text_normalization::squeeze_spaces;

#[derive(Clone, Copy, Default)]
pub(crate) struct PageDocumentContext {
    pub(crate) probable_toc: bool,
    pub(crate) probable_front_matter: bool,
}

fn count_dot_leader_runs(text: &str) -> usize {
    let mut runs = 0usize;
    let mut current = 0usize;
    for ch in text.chars() {
        if ch == '.' {
            current += 1;
        } else {
            if current >= 4 {
                runs += 1;
            }
            current = 0;
        }
    }
    if current >= 4 {
        runs += 1;
    }
    runs
}

pub(crate) fn looks_dense_toc_line(text: &str) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    let pageish_hits = normalized
        .split_whitespace()
        .filter(|token| {
            let label: String = token.chars().filter(char::is_ascii_alphanumeric).collect();
            is_page_label(&label)
        })
        .count();
    let dot_runs = count_dot_leader_runs(text);
    dot_runs >= 3 || (dot_runs >= 2 && pageish_hits >= 2)
}

pub(crate) fn looks_like_contents_line(text: &str) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    if looks_dense_toc_line(normalized.as_str()) {
        return true;
    }
    if normalized.chars().count() > 90 {
        return false;
    }
    if STRUCT_URLISH_RE.is_match(&normalized)
        || STRUCT_ISBN_RE.is_match(&normalized)
        || normalized.contains('|')
    {
        return false;
    }
    let words = normalized.split_whitespace().count();
    if is_contents_title(&normalized)
        || opening_division(&normalized).is_some_and(|division| division != Division::Section)
        || is_front_matter_title(&normalized)
        || looks_numbered_heading_normalized(&normalized)
    {
        return true;
    }
    if looks_like_sentence(&normalized) {
        return false;
    }
    (normalized.chars().any(|ch| ch.is_ascii_digit()) && words <= 14) || words <= 4
}

pub(crate) fn looks_fused_toc_block(block: &StructuredBlockRecord) -> bool {
    let lines = block_lines(block);
    if lines.len() < 4 {
        return false;
    }

    let first = squeeze_spaces(&lines[0]);
    if !is_contents_title(&first) {
        return false;
    }

    let tail = &lines[1..];
    let contents_lines = tail
        .iter()
        .filter(|line| looks_like_contents_line(line))
        .count();
    let sentence_like_lines = tail
        .iter()
        .filter(|line| !looks_like_contents_line(line) && looks_like_sentence(line))
        .count();
    let short_lines = tail
        .iter()
        .filter(|line| squeeze_spaces(line).chars().count() <= 90)
        .count();

    contents_lines >= 3
        && short_lines * 2 >= tail.len().max(1)
        && sentence_like_lines * 4 <= tail.len().max(1)
}

const TOC_MIN_ENTRIES: usize = 5;

fn is_probable_toc_page(page: &StructuredPageRecord) -> bool {
    let mut lines = 0usize;
    let mut references = Vec::new();
    for line in page.iter().flat_map(|block| &block.raw_lines) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        lines += 1;
        references.extend(oximd_markdown::page_reference(line));
    }
    let climbing = references
        .windows(2)
        .filter(|pair| pair[0] <= pair[1])
        .count();
    references.len() >= TOC_MIN_ENTRIES
        && references.len() * 2 >= lines
        && climbing * 3 >= (references.len() - 1) * 2
}

fn is_probable_front_matter_page(
    page_index: usize,
    page: &StructuredPageRecord,
    semantics: &[BlockSemantics],
) -> bool {
    if page_index == 0 || page_index > 10 || page.is_empty() || page.len() != semantics.len() {
        return false;
    }
    if page.len() > 8 {
        return false;
    }
    if semantics.iter().any(|semantics| {
        matches!(
            semantics.kind,
            BlockKind::Table | BlockKind::List | BlockKind::Code
        )
    }) {
        return false;
    }
    let mut total_chars = 0usize;
    let mut short_blocks = 0usize;
    let mut sentence_blocks = 0usize;
    let mut front_heading = false;
    for (block, semantics) in page.iter().zip(semantics.iter()) {
        let text = squeeze_spaces(block.text.as_str());
        if text.is_empty() {
            continue;
        }
        let char_count = text.chars().count();
        total_chars += char_count;
        if char_count <= 90 {
            short_blocks += 1;
        }
        if looks_like_sentence(text.as_str()) {
            sentence_blocks += 1;
        }
        if semantics.kind == BlockKind::Heading {
            front_heading |= is_front_matter_title(&text)
                || is_contents_title(&text)
                || is_back_matter_title(&text);
        }
    }
    total_chars <= 320
        && short_blocks * 2 >= page.len().max(1)
        && sentence_blocks <= 4
        && (front_heading || total_chars <= 240)
}

fn numbered_run_in(block: &StructuredBlockRecord, body: f64) -> bool {
    if block.lines.len() < 2 || oximd_core::has_caption_label(&block.text) {
        return false;
    }
    let spans = &block.lines[0].spans;
    let n = spans.iter().take_while(|s| s.bold).count();
    n > 0
        && spans[n - 1].text.trim_end().ends_with('.')
        && spans[..n]
            .iter()
            .any(|s| s.text.bytes().any(|c| c.is_ascii_digit()))
        && spans[n..].iter().any(|s| {
            !s.bold && !s.text.trim().is_empty() && s.size >= body * 0.92 && s.size <= body * 1.08
        })
}

pub(crate) fn normalize_page_semantics_for_document_context(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemantics],
    scale: PageHeadingScale,
) {
    for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
        if semantics.kind == BlockKind::Caption
            && block.role.is_none()
            && numbered_run_in(block, scale.page_body_size)
        {
            *semantics = BlockSemantics::default();
        } else if let Some(normalized) =
            normalize_leading_mixed_heading_block(block, semantics, scale)
        {
            *semantics = normalized;
        }
    }
    mark_notes_at_the_foot_of_the_page(page, page_semantics, scale.page_body_size);
}

fn mark_notes_at_the_foot_of_the_page(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemantics],
    page_body_size: f64,
) {
    let is_small = |block: &StructuredBlockRecord| {
        let size = median_line_size(&block.line_sizes, page_body_size);
        is_small_text(size, page_body_size)
    };
    for (index, block) in page.iter().enumerate() {
        let semantics = &mut page_semantics[index];
        if matches!(
            semantics.kind,
            BlockKind::Paragraph | BlockKind::List | BlockKind::Heading
        ) && is_small(block)
            && is_called_from_above(&page[..index], block)
        {
            *semantics = BlockSemantics::of_kind(BlockKind::Footnote);
        }
    }
    let lowest_body_top = page
        .iter()
        .zip(page_semantics.iter())
        .filter(|(block, semantics)| {
            matches!(semantics.kind, BlockKind::Paragraph | BlockKind::List) && !is_small(block)
        })
        .filter_map(|(block, _)| block.bbox.map(|bbox| bbox.1))
        .reduce(f64::max);
    let Some(lowest_body_top) = lowest_body_top else {
        return;
    };
    let mut after_a_note = false;
    for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
        let below_the_body = block.bbox.is_some_and(|bbox| bbox.1 > lowest_body_top);
        let opens_a_note =
            opens_with_a_note_mark(&block.text) && block.text.contains(['.', '!', '?', ';', ':']);
        if semantics.kind == BlockKind::Paragraph
            && below_the_body
            && is_small(block)
            && (opens_a_note || after_a_note)
        {
            *semantics = BlockSemantics::of_kind(BlockKind::Footnote);
        }
        after_a_note = semantics.kind == BlockKind::Footnote;
    }
}

pub(crate) fn page_document_context(
    page_index: usize,
    page: &StructuredPageRecord,
    page_semantics: &[BlockSemantics],
) -> PageDocumentContext {
    PageDocumentContext {
        probable_toc: is_probable_toc_page(page),
        probable_front_matter: is_probable_front_matter_page(page_index, page, page_semantics),
    }
}

pub(crate) fn page_has_explicit_toc_cluster(
    page_index: usize,
    page: &StructuredPageRecord,
) -> bool {
    if page_index > 16 || page.len() < 3 {
        return false;
    }
    let mut seen_heading = false;
    let mut entry_score = 0usize;
    for block in page {
        if structured_block_is_toc_heading(block) {
            seen_heading = true;
            continue;
        }
        if !seen_heading {
            continue;
        }
        let score = structured_block_toc_entry_score(block);
        if score == 0 {
            if entry_score == 0 && structured_block_is_front_matter_page_label(block) {
                continue;
            }
            break;
        }
        entry_score += score;
        if entry_score >= 2 {
            return true;
        }
    }
    false
}

fn opens_with_a_note_mark(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let (Some(mark), Some(word)) = (words.next(), words.next()) else {
        return false;
    };
    let number = mark
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(mark);
    let numbered = (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    (numbered || matches!(mark, "*" | "†" | "‡"))
        && word.starts_with(|ch: char| ch.is_alphabetic() || matches!(ch, '"' | '“' | '‘'))
}
