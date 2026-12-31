pub(crate) mod bold_titles;
pub(crate) mod code;
pub(crate) mod document_title;
pub(crate) mod heading_levels;
pub(crate) mod headings;
pub(crate) mod labels;
pub(crate) mod page_context;

use std::cell::OnceCell;
use std::sync::LazyLock;

use oximd_core::{
    BlockKind, BlockRole, HeadingSource, StructuredBlockRecord, StructuredLineRecord,
    StructuredPageRecord, StructuredSpanRecord, number_blocks, starts_with_list_marker,
};
use regex::Regex;

use crate::pipeline::prepare::page_furniture::looks_page_edge_marker_block;
use crate::pipeline::prepare::text_normalization::squeeze_spaces;
use headings::{
    capitals_look_like_a_heading, caps_counts_lines, explicit_heading_level_hint, heading_key,
    heading_line_group, heading_of, looks_numbered_heading_normalized,
    should_suppress_heading_candidate,
};

static STRUCT_CAPTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^(?i:fig(?:ure)?\.?|table|listing|example|algorithm|diagram|code)\s+[A-Za-z]?\d+(?:[\.-]\d+)*[A-Za-z]?(?:\s*[:\.-]\s+.+|\s+[\p{Lu}\p{N}\p{Pi}\p{Ps}"'].*)"#,
    )
    .unwrap()
});

static STRUCT_FOOTNOTE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\[\d{1,3}\]|\d{1,3}|[*†‡])\s+\S+").unwrap());

#[derive(Clone, Debug, Default)]
pub(crate) struct BlockSemantics {
    pub(crate) kind: BlockKind,
    pub(crate) heading_level: Option<usize>,
    pub(crate) heading_text: Option<String>,
    pub(crate) heading_line_count: usize,
    pub(crate) heading_source: Option<HeadingSource>,
}

impl BlockSemantics {
    pub(crate) fn of_kind(kind: BlockKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    pub(crate) fn heading(
        level: usize,
        text: String,
        line_count: usize,
        source: HeadingSource,
    ) -> Self {
        Self {
            kind: BlockKind::Heading,
            heading_level: Some(level),
            heading_text: Some(text),
            heading_line_count: line_count,
            heading_source: Some(source),
        }
    }
}

pub(crate) fn separate_caption_lines(page: &mut StructuredPageRecord) {
    let mut split = false;
    for index in (0..page.len()).rev() {
        let block = &page[index];
        if block.lines.len() < 2
            || block.raw_lines.len() != block.lines.len()
            || block.table_grid.is_some()
            || !matches!(block.role, None | Some(BlockRole::Paragraph))
            || !oximd_core::has_caption_label(&block.text)
        {
            continue;
        }
        let cut = block.lines.windows(2).take(4).position(|pair| {
            let Some((a, b)) = pair[0].bbox().zip(pair[1].bbox()) else {
                return false;
            };
            let gap = b.1 - a.3;
            let height = (a.3 - a.1).min(b.3 - b.1);
            let center_shift = (a.0 + a.2 - b.0 - b.2).abs() / 2.;
            let width_shift = (a.2 - a.0 - b.2 + b.0).abs();
            height > 0.
                && gap >= height * 0.45
                && (center_shift > height || width_shift > height * 2.)
        });
        if let Some(at) = cut {
            let rest = page[index].split_off_lines(at + 1);
            page.insert(index + 1, rest);
            split = true;
        }
    }
    for index in (1..page.len()).rev() {
        if finishes_caption(&page[index - 1], &page[index]) {
            let last = page.remove(index);
            let caption = &mut page[index - 1];
            caption.bbox = caption
                .bbox
                .zip(last.bbox)
                .map(|(a, b)| oximd_core::bbox_union(a, b));
            caption.raw_lines.extend(last.raw_lines);
            caption.lines.extend(last.lines);
            caption.line_sizes.extend(last.line_sizes);
            caption.text = caption.raw_lines.join("\n");
            split = true;
        }
    }
    if split {
        number_blocks(page);
    }
}

fn finishes_caption(caption: &StructuredBlockRecord, last: &StructuredBlockRecord) -> bool {
    if !caption.text.trim_end().ends_with(':')
        || !oximd_core::has_caption_label(&caption.text)
        || caption.lines.len() >= 4
        || last.lines.len() != 1
        || last.raw_lines.len() != 1
        || last.text.trim().is_empty()
        || last.table_grid.is_some()
        || !matches!(last.role, None | Some(BlockRole::Paragraph))
        || is_table_footnote_candidate(&last.text)
        || oximd_core::has_caption_label(&last.text)
    {
        return false;
    }
    let Some((a, b)) = caption.bbox.zip(last.bbox) else {
        return false;
    };
    let size = b.3 - b.1;
    let gap = b.1 - a.3;
    size > 0.0
        && gap >= 0.0
        && gap < size
        && (a.0 + a.2 - b.0 - b.2).abs() < size
        && b.2 - b.0 < a.2 - a.0
        && (median_line_size(&caption.line_sizes, 0.) - size).abs() < size * 0.15
}

fn looks_caption_block(text: &str, raw_lines: &[String]) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 320 || raw_lines.len() > 4 {
        return false;
    }
    if matches!(
        heading_key(normalized.to_ascii_lowercase().as_str()).as_str(),
        "tableofcontents" | "listoffigures" | "listoftables"
    ) {
        return false;
    }
    let word_count = normalized.split_whitespace().count();
    (3..=48).contains(&word_count)
        && (STRUCT_CAPTION_RE.is_match(normalized.as_str())
            || oximd_core::has_caption_label(&normalized))
}

fn is_small_text(avg_line_size: f64, page_body_size: f64) -> bool {
    avg_line_size <= page_body_size * 0.92
}

fn looks_footnote_block(text: &str, raw_lines: &[String]) -> bool {
    let normalized = squeeze_spaces(text);
    normalized.chars().count() <= 320
        && raw_lines.len() <= 4
        && STRUCT_FOOTNOTE_RE.is_match(normalized.as_str())
}

fn opens_with_an_item_number(text: &str) -> bool {
    oximd_core::split_list_marker(text.trim_start())
        .is_some_and(|(marker, _)| marker.starts_with(char::is_numeric))
}

pub(crate) fn is_list_block(raw_lines: &[String]) -> bool {
    let mut items: Vec<String> = Vec::new();
    for line in raw_lines.iter().map(|line| squeeze_spaces(line)) {
        match items.last_mut() {
            Some(item) if !starts_with_list_marker(&line) => {
                item.push(' ');
                item.push_str(&line);
            }
            None if !starts_with_list_marker(&line) => return false,
            _ => items.push(line),
        }
    }
    let wraps = items.len() < raw_lines.len();
    let Some(first) = items.first() else {
        return false;
    };
    let starts_with_a_letter = first.starts_with(char::is_alphabetic);
    !(wraps && starts_with_a_letter)
        && items
            .iter()
            .all(|item| !looks_numbered_heading_normalized(item))
}

pub(crate) fn looks_like_sentence(text: &str) -> bool {
    text.split_whitespace().count() >= 8 && text.chars().any(|ch| ".!?;:".contains(ch))
}

pub(crate) fn block_is_all_bold(block: &StructuredBlockRecord) -> bool {
    let spans = block.lines.iter().flat_map(|line| &line.spans);
    are_all_bold(spans.filter(|span| !span.text.trim().is_empty()))
}

pub(crate) fn have_bold_letters(lines: &[StructuredLineRecord]) -> bool {
    let spans = lines.iter().flat_map(|line| &line.spans);
    are_all_bold(spans.filter(|span| span.text.contains(char::is_alphabetic)))
}

/// A word in the code font keeps its own weight inside a bold title, so it does not count, unless
/// it is the value of a label (`Default: true`).
fn are_all_bold<'a>(spans: impl Iterator<Item = &'a StructuredSpanRecord>) -> bool {
    let spans: Vec<&StructuredSpanRecord> = spans.collect();
    let all_bold = spans.iter().all(|span| span.bold);
    let bold_around_code = || {
        let labels = |pair: &[&StructuredSpanRecord]| {
            pair[0].bold && !pair[1].bold && pair[0].text.trim_end().ends_with(':')
        };
        spans.iter().all(|span| span.bold || span.is_monospace) && !spans.windows(2).any(labels)
    };
    let has_words = |span: &&StructuredSpanRecord| {
        span.bold && (all_bold || !span.is_monospace) && span.text.chars().any(char::is_alphabetic)
    };
    (all_bold || bold_around_code()) && spans.iter().any(has_words)
}

const HEADING_SIZE_RATIO: f64 = 1.15;

pub(crate) fn block_is_mostly_numeric(block: &StructuredBlockRecord) -> bool {
    let text = squeeze_spaces(block.text.as_str());
    if text.is_empty() || text.chars().count() > 16 {
        return false;
    }
    let stripped: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    if stripped.is_empty() {
        return false;
    }
    stripped.chars().all(|ch| {
        ch.is_ascii_digit() || matches!(ch, 'i' | 'v' | 'x' | 'I' | 'V' | 'X' | '.' | ')' | '(')
    })
}

pub(crate) struct BlockClassificationInput<'a> {
    pub(crate) text: &'a str,
    pub(crate) raw_lines: &'a [String],
    pub(crate) line_sizes: &'a [f64],
    pub(crate) is_structural_table: bool,
    pub(crate) page_body_size: f64,
    pub(crate) profile_body_size: f64,
    pub(crate) profile_heading_sizes: &'a [f64],
    pub(crate) page_index: usize,
}

pub(crate) fn classify_block(input: BlockClassificationInput<'_>) -> BlockSemantics {
    let BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table,
        page_body_size,
        profile_body_size,
        profile_heading_sizes,
        page_index,
    } = input;
    if is_structural_table {
        return BlockSemantics::of_kind(BlockKind::Table);
    }
    if raw_lines.is_empty() {
        return BlockSemantics::default();
    }
    if looks_caption_block(text, raw_lines) {
        return BlockSemantics::of_kind(BlockKind::Caption);
    }
    let avg_line_size = median_line_size(line_sizes, page_body_size);
    let small_text = is_small_text(avg_line_size, page_body_size);
    if small_text && looks_footnote_block(text, raw_lines) {
        return BlockSemantics::of_kind(BlockKind::Footnote);
    }
    let caps_counts = OnceCell::new();
    let set_in_heading_capitals = || {
        let &(letters, upper) = caps_counts.get_or_init(|| caps_counts_lines(raw_lines));
        capitals_look_like_a_heading(letters, upper)
    };
    if small_text && opens_with_an_item_number(text) && !set_in_heading_capitals() {
        return BlockSemantics::of_kind(BlockKind::List);
    }
    let body_size = page_body_size.max(profile_body_size);
    if reads_as_a_body_sentence(text, raw_lines, page_index, avg_line_size, body_size)
        && !set_in_heading_capitals()
    {
        return BlockSemantics::default();
    }
    if looks_page_edge_marker_block(text) {
        return BlockSemantics::default();
    }
    let heading_by_size = avg_line_size >= page_body_size * HEADING_SIZE_RATIO
        || avg_line_size >= profile_body_size * HEADING_SIZE_RATIO;
    let heading_by_caps = set_in_heading_capitals();
    let heading_candidate = heading_line_group(raw_lines);
    let explicit_heading_level = heading_candidate
        .as_ref()
        .and_then(|candidate| explicit_heading_level_hint(candidate.joined_text.as_str()));
    let heading_candidate = heading_candidate
        .filter(|_| heading_by_size || heading_by_caps || explicit_heading_level.is_some())
        .filter(|candidate| {
            !should_suppress_heading_candidate(
                candidate.joined_text.as_str(),
                avg_line_size,
                page_body_size,
                explicit_heading_level,
            )
        });
    if is_list_block(raw_lines) {
        return BlockSemantics::of_kind(BlockKind::List);
    }
    let Some(candidate) = heading_candidate else {
        return BlockSemantics::default();
    };
    heading_of(
        candidate,
        explicit_heading_level,
        avg_line_size,
        page_body_size,
        profile_heading_sizes,
    )
}

fn reads_as_a_body_sentence(
    text: &str,
    raw_lines: &[String],
    page_index: usize,
    avg_line_size: f64,
    body_size: f64,
) -> bool {
    let trimmed = text.trim();
    page_index > 0
        && raw_lines.len() == 1
        && !is_list_block(raw_lines)
        && avg_line_size <= body_size * 1.08
        && trimmed.len() > 48
        && looks_like_sentence(trimmed)
}

pub(crate) fn median_line_size(line_sizes: &[f64], fallback: f64) -> f64 {
    let printed = line_sizes
        .iter()
        .copied()
        .filter(|size| size.is_finite() && *size > 0.0);
    oximd_core::median(printed).unwrap_or(fallback)
}

pub(crate) fn annotate_table_related_semantics(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemantics],
) {
    if page.len() != page_semantics.len() {
        return;
    }

    for table_index in 0..page.len() {
        if table_index > 0
            && page_semantics[table_index - 1].kind == BlockKind::Caption
            && matches!(
                page_semantics[table_index].kind,
                BlockKind::Heading | BlockKind::Paragraph
            )
        {
            let caption = &page[table_index - 1];
            let credit = &page[table_index];
            if is_table_footnote_candidate(&credit.text)
                && blocks_are_near(caption, credit)
                && median_line_size(&credit.line_sizes, 0.0)
                    <= median_line_size(&caption.line_sizes, 0.0)
            {
                settle_text_beside_a_table(&mut page_semantics[table_index], BlockKind::Footnote);
            }
        }
        if !block_has_structural_table(&page[table_index]) {
            continue;
        }
        page_semantics[table_index] = BlockSemantics::of_kind(BlockKind::Table);

        if table_index > 0 {
            let candidate_index = table_index - 1;
            let candidate = &page[candidate_index];
            if is_table_caption_candidate(candidate.text.as_str())
                && blocks_are_near(candidate, &page[table_index])
            {
                settle_text_beside_a_table(
                    &mut page_semantics[candidate_index],
                    BlockKind::Caption,
                );
            }
        }

        let scan_end = (table_index + 3).min(page.len());
        for candidate_index in (table_index + 1)..scan_end {
            let candidate = &page[candidate_index];
            if block_has_structural_table(candidate) {
                break;
            }
            if !blocks_are_near(&page[table_index], candidate) {
                continue;
            }
            if is_table_footnote_candidate(candidate.text.as_str()) {
                settle_text_beside_a_table(
                    &mut page_semantics[candidate_index],
                    BlockKind::Footnote,
                );
            } else if is_table_caption_candidate(candidate.text.as_str()) {
                settle_text_beside_a_table(
                    &mut page_semantics[candidate_index],
                    BlockKind::Caption,
                );
            }
        }
    }
}

pub(crate) fn block_has_structural_table(block: &StructuredBlockRecord) -> bool {
    block
        .table_grid
        .as_ref()
        .map(|grid| !grid.is_empty())
        .unwrap_or(false)
}

fn settle_text_beside_a_table(semantics: &mut BlockSemantics, kind: BlockKind) {
    if semantics.kind != BlockKind::Table {
        *semantics = BlockSemantics::of_kind(kind);
    }
}

fn is_table_caption_candidate(text: &str) -> bool {
    let normalized = squeeze_spaces(text);
    let lower = normalized.to_ascii_lowercase();
    let trimmed = lower.trim();
    if !(4..=220).contains(&trimmed.len()) {
        return false;
    }
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(|ch: char| matches!(ch, '.' | ':' | '-' | '#'));
    matches!(
        first,
        "table"
            | "tab"
            | "figure"
            | "fig"
            | "exhibit"
            | "chart"
            | "graph"
            | "tabela"
            | "quadro"
            | "figura"
            | "imagem"
            | "grafico"
            | "gráfico"
    )
}

fn is_table_footnote_candidate(text: &str) -> bool {
    let normalized = squeeze_spaces(text);
    let lower = normalized.to_ascii_lowercase();
    let trimmed = lower.trim();
    if trimmed.is_empty() || trimmed.len() > 260 {
        return false;
    }
    trimmed.starts_with("note:")
        || trimmed.starts_with("notes:")
        || trimmed.starts_with("source:")
        || trimmed.starts_with("sources:")
        || trimmed.starts_with("legend:")
        || trimmed.starts_with("caption:")
        || trimmed.starts_with("nota:")
        || trimmed.starts_with("notas:")
        || trimmed.starts_with("fonte:")
        || trimmed.starts_with("obs:")
        || trimmed.starts_with("* ")
}

pub(crate) fn blocks_are_near(left: &StructuredBlockRecord, right: &StructuredBlockRecord) -> bool {
    let Some((left_x0, left_y0, left_x1, left_y1)) = left.bbox else {
        return true;
    };
    let Some((right_x0, right_y0, right_x1, right_y1)) = right.bbox else {
        return true;
    };
    let vertical_gap = if left_y1 < right_y0 {
        right_y0 - left_y1
    } else if right_y1 < left_y0 {
        left_y0 - right_y1
    } else {
        0.0
    };
    if vertical_gap > 96.0 {
        return false;
    }

    let overlap = left_x1.min(right_x1) - left_x0.max(right_x0);
    let left_width = (left_x1 - left_x0).max(1.0);
    let right_width = (right_x1 - right_x0).max(1.0);
    overlap > 0.0 && overlap / left_width.min(right_width) >= 0.18
}

#[cfg(test)]
mod tests;
