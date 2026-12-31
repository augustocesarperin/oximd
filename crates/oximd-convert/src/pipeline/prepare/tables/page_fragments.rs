use std::borrow::Cow;

use oximd_core::{
    Bbox, BlockRole, NoTitle, StructuredBlockRecord, StructuredDocumentRecord,
    StructuredLineRecord, StructuredPageRecord, bbox_union, number_blocks,
};
use oximd_markdown::{CodeLineSignals, code_line_signals, take_in_notation_beside_code};
use rayon::prelude::*;

use super::positioned_tables::{block_lines, rebuild_plain_block_text};
use crate::pipeline::compile::block_semantics::headings::{
    looks_like_heading_line_normalized, looks_numbered_heading_normalized,
};
use crate::pipeline::compile::block_semantics::{
    is_list_block, looks_like_sentence, median_line_size,
};
use crate::pipeline::prepare::reading_order::reorder_structured_page_for_reading;
use crate::pipeline::prepare::text_normalization::squeeze_spaces;
use crate::pipeline::scans::pictures;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdjacentFragmentMergeKind {
    Heading,
    Code,
    Continuation,
}

#[derive(Default)]
pub(crate) struct CodeFragmentStats {
    pub(crate) non_empty: usize,
    pub(crate) code_lines: usize,
    pub(crate) strong_lines: usize,
    pub(crate) continuation_lines: usize,
    pub(crate) prose_lines: usize,
    pub(crate) structural_lines: usize,
    pub(crate) monospace_ratio: f64,
    pub(crate) first_indent: usize,
    pub(crate) first_line_continuation: bool,
    pub(crate) ends_with_code_joiner: bool,
}

impl CodeFragmentStats {
    pub(crate) fn looks_like_code(&self) -> bool {
        self.strong_lines > 0
            || self.code_lines >= 2
            || (self.code_lines >= 1 && self.monospace_ratio >= 0.55)
            || (self.continuation_lines > 0 && self.monospace_ratio >= 0.75)
    }

    pub(crate) fn is_obviously_prose(&self) -> bool {
        self.non_empty > 0
            && self.code_lines == 0
            && self.strong_lines == 0
            && self.continuation_lines == 0
            && self.prose_lines >= self.non_empty.min(2)
    }
}

#[derive(Clone, Copy)]
struct FragmentMergeContext<'a> {
    left: &'a StructuredBlockRecord,
    right: &'a StructuredBlockRecord,
    left_lines: &'a [String],
    right_lines: &'a [String],
    left_monospace_ratio: f64,
    right_monospace_ratio: f64,
    vertical_gap: f64,
    left_edge_delta: f64,
    overlap_ratio: f64,
    left_size: f64,
    right_size: f64,
}

const MIN_INDEX_PAGE_ENTRIES: usize = 8;

pub(crate) fn closes_an_index_entry(block: &StructuredBlockRecord) -> bool {
    block_lines(block)
        .last()
        .is_some_and(|line| oximd_core::ends_with_page_reference(line))
}

pub(crate) fn heads_an_index_group(block: &StructuredBlockRecord) -> bool {
    is_one_letter(block.text.trim())
}

fn is_one_letter(text: &str) -> bool {
    let mut letters = text.chars();
    letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none()
}

pub(crate) fn is_index_page(page: &[StructuredBlockRecord]) -> bool {
    let entries = page
        .iter()
        .filter(|block| closes_an_index_entry(block))
        .count();
    entries >= MIN_INDEX_PAGE_ENTRIES && entries * 5 >= page.len() * 3
}

pub(crate) fn assemble_document_page_fragments(
    pages: StructuredDocumentRecord,
) -> StructuredDocumentRecord {
    pages
        .into_par_iter()
        .map(|page| {
            let before = page.len();
            let assembled = assemble_adjacent_page_fragments(page);
            if assembled.len() == before {
                assembled
            } else {
                reorder_structured_page_for_reading(assembled)
            }
        })
        .collect()
}

pub(crate) fn assemble_adjacent_page_fragments(
    mut page: StructuredPageRecord,
) -> StructuredPageRecord {
    if page.len() < 2 {
        number_blocks(&mut page);
        return page;
    }

    let index_page = is_index_page(&page);

    let mut merged = Vec::with_capacity(page.len());
    let mut blocks = page.into_iter().peekable();
    while let Some(mut current) = blocks.next() {
        while let Some(next) = blocks.peek() {
            if index_page && (closes_an_index_entry(&current) || heads_an_index_group(&current)) {
                break;
            }
            let Some(kind) = classify_adjacent_fragment_merge(&current, next) else {
                break;
            };
            current = merge_adjacent_plain_blocks(&current, next, kind);
            blocks.next();
        }
        merged.push(current);
    }

    number_blocks(&mut merged);
    merged
}

pub(crate) fn classify_adjacent_fragment_merge(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
) -> Option<AdjacentFragmentMergeKind> {
    let protected = |block: &StructuredBlockRecord| match block.role {
        Some(BlockRole::Furniture) => true,
        Some(BlockRole::Code) => block
            .raw_lines
            .first()
            .is_some_and(|s| oximd_markdown::is_logic_clause(s)),
        _ => false,
    };
    if left.table_grid.is_some()
        || right.table_grid.is_some()
        || left.table_type.is_some()
        || right.table_type.is_some()
        || protected(left)
        || protected(right)
    {
        return None;
    }

    let (vertical_gap, left_edge_delta, overlap_ratio) = adjacent_fragment_geometry(left, right)?;

    let left_size = median_line_size(left.line_sizes.as_slice(), 10.0);
    let right_size = median_line_size(right.line_sizes.as_slice(), left_size);
    let size_ratio = left_size.min(right_size) / left_size.max(right_size).max(1.0);
    if size_ratio < 0.78 {
        return None;
    }

    let gap_limit = (left_size.max(right_size) * 0.9).clamp(8.0, 22.0);
    if vertical_gap > gap_limit {
        return None;
    }
    if overlap_ratio < 0.28 && left_edge_delta > 32.0 {
        return None;
    }

    let left_lines = block_lines(left);
    let right_lines = block_lines(right);
    if left_lines.is_empty() || right_lines.is_empty() {
        return None;
    }

    let left_monospace_ratio = block_monospace_ratio(left);
    let right_monospace_ratio = block_monospace_ratio(right);
    let merge_context = FragmentMergeContext {
        left,
        right,
        left_lines: left_lines.as_slice(),
        right_lines: right_lines.as_slice(),
        left_monospace_ratio,
        right_monospace_ratio,
        vertical_gap,
        left_edge_delta,
        overlap_ratio,
        left_size,
        right_size,
    };
    if should_merge_code_fragments(&merge_context) {
        return Some(AdjacentFragmentMergeKind::Code);
    }
    if left_monospace_ratio >= 0.55 || right_monospace_ratio >= 0.55 {
        return None;
    }

    should_merge_heading_fragments(left, right, left_lines.as_slice(), right_lines.as_slice())
        .then_some(AdjacentFragmentMergeKind::Heading)
}

pub(crate) fn adjacent_fragment_geometry(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
) -> Option<(f64, f64, f64)> {
    let (left_x0, _left_y0, left_x1, left_y1) = left.bbox?;
    let (right_x0, right_y0, right_x1, right_y1) = right.bbox?;
    let raw_vertical_gap = right_y0 - left_y1;
    let same_row_overlap = left_y1.min(right_y1) - _left_y0.max(right_y0);
    if raw_vertical_gap < -4.0 && same_row_overlap < -4.0 {
        return None;
    }
    let vertical_gap = raw_vertical_gap.max(0.0);

    let left_width = (left_x1 - left_x0).max(1.0);
    let right_width = (right_x1 - right_x0).max(1.0);
    let overlap = (left_x1.min(right_x1) - left_x0.max(right_x0)).max(0.0);
    let overlap_ratio = overlap / left_width.min(right_width);
    Some((vertical_gap, (left_x0 - right_x0).abs(), overlap_ratio))
}

pub(crate) fn block_monospace_ratio(block: &StructuredBlockRecord) -> f64 {
    let mut total = 0usize;
    let mut monospace = 0usize;
    for line in &block.lines {
        for span in &line.spans {
            total += 1;
            if span.is_monospace {
                monospace += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        monospace as f64 / total as f64
    }
}

pub(crate) fn line_ends_with_code_joiner(text: &str) -> bool {
    let trimmed = text.trim_end();
    trimmed.ends_with('(')
        || trimmed.ends_with('[')
        || trimmed.ends_with('{')
        || trimmed.ends_with(',')
        || trimmed.ends_with('\\')
        || trimmed.ends_with("::")
        || trimmed.ends_with("=>")
        || trimmed.ends_with("->")
}

pub(crate) fn block_reads_as_code(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none()
        && block_code_stats(block)
            .is_some_and(|stats| stats.looks_like_code() && !stats.is_obviously_prose())
}

pub(crate) fn block_code_stats(block: &StructuredBlockRecord) -> Option<CodeFragmentStats> {
    let lines: Cow<'_, [String]> = if block.raw_lines.is_empty() {
        Cow::Owned(
            block
                .text
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect(),
        )
    } else {
        Cow::Borrowed(block.raw_lines.as_slice())
    };
    (!lines.is_empty())
        .then(|| block_code_fragment_stats(block, &lines, block_monospace_ratio(block)))
}

pub(crate) fn block_code_fragment_stats(
    block: &StructuredBlockRecord,
    lines: &[String],
    monospace_ratio: f64,
) -> CodeFragmentStats {
    let mut stats = CodeFragmentStats {
        monospace_ratio,
        ..CodeFragmentStats::default()
    };
    let mut first_indent = None;
    let mut last_non_empty = None::<&str>;
    let mut signals: Vec<CodeLineSignals> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let ratio = block
                .lines
                .get(index)
                .map(oximd_markdown::line_monospace_ratio)
                .filter(|ratio| *ratio > 0.0)
                .unwrap_or(monospace_ratio);
            code_line_signals(line, ratio)
        })
        .collect();
    take_in_notation_beside_code(&mut signals);

    for (line, signals) in lines.iter().zip(signals) {
        let raw = line.as_str();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        stats.non_empty += 1;
        if first_indent.is_none() {
            stats.first_line_continuation =
                oximd_markdown::looks_like_code_continuation_line(trimmed);
            first_indent = Some(raw.chars().take_while(|ch| ch.is_whitespace()).count());
        }

        let continuation = oximd_markdown::looks_like_code_continuation_line(raw);
        if signals.is_code {
            stats.code_lines += 1;
        }
        if signals.is_strong {
            stats.strong_lines += 1;
        }
        if signals.structural {
            stats.structural_lines += 1;
        }
        if continuation {
            stats.continuation_lines += 1;
        }
        if !signals.is_code && !continuation && looks_like_sentence(trimmed) {
            stats.prose_lines += 1;
        }
        last_non_empty = Some(trimmed);
    }

    stats.first_indent = first_indent.unwrap_or(0);
    stats.ends_with_code_joiner = last_non_empty
        .map(line_ends_with_code_joiner)
        .unwrap_or(false);
    stats
}

pub(crate) fn normalized_block_joined_text(lines: &[String]) -> String {
    squeeze_spaces(&lines.join(" "))
}

pub(crate) fn looks_short_heading_fragment(text: &str) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 64 || normalized.contains('.') {
        return false;
    }
    let words = normalized.split_whitespace().count();
    if words == 0 || words > 8 {
        return false;
    }
    looks_like_heading_line_normalized(&normalized)
        || looks_numbered_heading_normalized(&normalized)
}

pub(crate) fn should_merge_heading_fragments(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
    left_lines: &[String],
    right_lines: &[String],
) -> bool {
    if left_lines.len() + right_lines.len() > 3 || holds_a_formula(left) || holds_a_formula(right) {
        return false;
    }

    let left_joined = normalized_block_joined_text(left_lines);
    let right_joined = normalized_block_joined_text(right_lines);
    let merged = squeeze_spaces(&format!("{left_joined} {right_joined}"));
    if merged.is_empty() || merged.chars().count() > 120 {
        return false;
    }

    let left_sentence_like = looks_like_sentence(left.text.trim());
    let right_sentence_like = looks_like_sentence(right.text.trim());
    if left_sentence_like || right_sentence_like {
        return false;
    }

    if looks_letter_spaced_heading_run(merged.as_str())
        || looks_letter_spaced_heading_run(right_joined.as_str())
    {
        let collapsed = collapse_spaced_letter_tokens(merged.as_str());
        return reads_as_heading(collapsed.as_str())
            || looks_numbered_heading_normalized(collapsed.as_str())
            || reads_as_heading(merged.as_str());
    }

    if !looks_short_heading_fragment(&left_joined) || !looks_short_heading_fragment(&right_joined) {
        return false;
    }

    looks_like_heading_line_normalized(&merged) || looks_numbered_heading_normalized(&merged)
}

fn holds_a_formula(block: &StructuredBlockRecord) -> bool {
    let mut spans = block.lines.iter().flat_map(|line| &line.spans);
    spans.any(|span| span.tex.is_some())
}

pub(crate) fn looks_letter_spaced_heading_run(text: &str) -> bool {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() < 2 {
        return false;
    }
    let letters = tokens.iter().filter(|token| is_one_letter(token)).count();
    letters >= 2 && letters * 2 >= tokens.len()
}

pub(crate) fn collapse_spaced_letter_tokens(text: &str) -> String {
    let mut out = String::new();
    let mut after_a_letter = false;
    for token in text.split_whitespace() {
        let is_letter = is_one_letter(token);
        if !out.is_empty() && !(is_letter && after_a_letter) {
            out.push(' ');
        }
        out.push_str(token);
        after_a_letter = is_letter;
    }
    out
}

fn should_merge_code_fragments(context: &FragmentMergeContext<'_>) -> bool {
    let FragmentMergeContext {
        left,
        right,
        left_lines,
        right_lines,
        left_monospace_ratio,
        right_monospace_ratio,
        vertical_gap,
        left_edge_delta,
        overlap_ratio,
        left_size,
        right_size,
    } = *context;
    let left_stats = block_code_fragment_stats(left, left_lines, left_monospace_ratio);
    let right_stats = block_code_fragment_stats(right, right_lines, right_monospace_ratio);
    if left_stats.non_empty == 0 || right_stats.non_empty == 0 {
        return false;
    }
    if left_stats.is_obviously_prose() || right_stats.is_obviously_prose() {
        return false;
    }

    let code_signal_present = left_monospace_ratio >= 0.35
        || right_monospace_ratio >= 0.35
        || left_stats.strong_lines > 0
        || right_stats.strong_lines > 0
        || left_stats.structural_lines > 0
        || right_stats.structural_lines > 0;
    if !code_signal_present {
        return false;
    }

    let max_gap = (left_size.max(right_size) * 1.15).clamp(8.0, 24.0);
    if vertical_gap > max_gap {
        return false;
    }

    let indent_delta = left_stats.first_indent.abs_diff(right_stats.first_indent);
    let left_x0 = left.bbox.map(|bbox| bbox.0).unwrap_or(0.0);
    let right_x0 = right.bbox.map(|bbox| bbox.0).unwrap_or(left_x0);
    let same_code_region = overlap_ratio >= 0.45
        || left_edge_delta <= 30.0
        || (indent_delta <= 8 && right_x0 + 2.0 >= left_x0 - 24.0);
    if !same_code_region {
        return false;
    }

    let left_code_like = left_stats.looks_like_code();
    let right_code_like = right_stats.looks_like_code();
    let right_continuation =
        right_stats.first_line_continuation || right_stats.continuation_lines > 0;
    if !(left_code_like && (right_code_like || right_continuation || right_monospace_ratio >= 0.75)
        || (left_stats.ends_with_code_joiner && (right_code_like || right_continuation)))
    {
        return false;
    }

    let merged = squeeze_spaces(&format!(
        "{} {}",
        normalized_block_joined_text(left_lines),
        normalized_block_joined_text(right_lines)
    ));
    !merged.is_empty() && !looks_numbered_heading_normalized(&merged) && !is_list_block(&[merged])
}

pub(crate) fn merged_bbox(left: Option<Bbox>, right: Option<Bbox>) -> Option<Bbox> {
    left.into_iter().chain(right).reduce(bbox_union)
}

pub(crate) fn block_line_sizes_for_merge(
    block: &StructuredBlockRecord,
    line_count: usize,
) -> Vec<f64> {
    if line_count == 0 {
        return Vec::new();
    }
    if block.line_sizes.len() == line_count {
        return block.line_sizes.clone();
    }
    let size = median_line_size(block.line_sizes.as_slice(), 10.0);
    vec![size; line_count]
}

pub(crate) fn merge_adjacent_plain_blocks(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
    kind: AdjacentFragmentMergeKind,
) -> StructuredBlockRecord {
    let left_lines = block_lines(left);
    let right_lines = block_lines(right);
    let no_title = if left.no_title == right.no_title {
        left.no_title
    } else {
        Some(NoTitle::PartOfAText)
    };
    let role = (pictures::is_figure_text(left) && pictures::is_figure_text(right))
        .then_some(BlockRole::FigureText);
    if matches!(kind, AdjacentFragmentMergeKind::Heading)
        && left_lines.len() <= 1
        && right_lines.len() <= 1
    {
        let merged_text = squeeze_spaces(&format!(
            "{} {}",
            left_lines.first().map(String::as_str).unwrap_or_default(),
            right_lines.first().map(String::as_str).unwrap_or_default()
        ));
        let fused = if looks_letter_spaced_heading_run(merged_text.as_str()) {
            collapse_spaced_letter_tokens(merged_text.as_str())
        } else {
            merged_text
        };
        let size = median_line_size(
            &[
                median_line_size(left.line_sizes.as_slice(), 10.0),
                median_line_size(right.line_sizes.as_slice(), 10.0),
            ],
            10.0,
        );
        let mut block = rebuild_plain_block_text(left, fused);
        block.line_sizes = vec![size];
        block.no_title = no_title;
        block.role = role;
        if let Some(bbox) = merged_bbox(left.bbox, right.bbox) {
            block.bbox = Some(bbox);
        }
        return block;
    }
    let mut raw_lines = left_lines.clone();
    raw_lines.extend(right_lines.clone());

    let mut line_sizes = block_line_sizes_for_merge(left, left_lines.len());
    line_sizes.extend(block_line_sizes_for_merge(right, right_lines.len()));

    let mut lines = left.lines.clone();
    lines.extend(right.lines.clone());
    if lines.is_empty() {
        let fallback_size = median_line_size(line_sizes.as_slice(), 10.0);
        lines = raw_lines
            .iter()
            .map(|line| StructuredLineRecord::plain(line, fallback_size))
            .collect();
    }

    StructuredBlockRecord {
        index: left.index,
        text: raw_lines.join("\n"),
        raw_lines,
        line_sizes,
        lines,
        bbox: merged_bbox(left.bbox, right.bbox),
        table_score: left.table_score.max(right.table_score),
        no_title,
        role,
        ..Default::default()
    }
}

fn reads_as_heading(text: &str) -> bool {
    let unquoted = text.trim_end_matches(['"', '\'', '”', '’', ')', ']', '*']);
    !unquoted.ends_with(['?', '？']) && looks_like_heading_line_normalized(text)
}
