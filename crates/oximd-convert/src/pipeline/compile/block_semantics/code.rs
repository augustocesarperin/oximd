use std::borrow::Cow;
use std::cell::OnceCell;

use oximd_core::{
    BlockKind, BlockRole, StructuredBlockRecord, StructuredDocumentRecord, StructuredLineRecord,
    StructuredPageRecord, StructuredSpanRecord, number_blocks, trim_closing_marks,
};
use oximd_markdown::{CodeLineSignals, code_line_signals, take_in_notation_beside_code};
use rayon::prelude::*;

use super::{
    BlockSemantics, block_has_structural_table, blocks_are_near, looks_like_sentence,
    median_line_size,
};
use crate::pipeline::compile::{footnote_links, listings};
use crate::pipeline::prepare::code_in_sentences::ProseLayout;
use crate::pipeline::prepare::tables::page_fragments::{CodeFragmentStats, block_code_stats};
use crate::pipeline::scans::pictures;

pub(crate) fn annotate_code_related_semantics(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemantics],
    code_font_known: bool,
) {
    if page.len() != page_semantics.len() {
        return;
    }
    let code_flags = code_block_flags(page, code_font_known);
    for (semantics, is_code) in page_semantics.iter_mut().zip(code_flags) {
        if is_code && matches!(semantics.kind, BlockKind::Paragraph | BlockKind::Furniture) {
            *semantics = BlockSemantics::of_kind(BlockKind::Code);
        }
    }
}

fn code_block_flags(page: &StructuredPageRecord, code_font_known: bool) -> Vec<bool> {
    let layout = ProseLayout::of(page);
    let prose_by_font: Vec<bool> = page
        .iter()
        .map(|block| {
            pictures::is_figure_text(block)
                || oximd_markdown::is_email_line(&block.text)
                || matches!(block.lines.as_slice(), [line] if oximd_markdown::is_web_reference(line))
                || set_in_prose_font(block, code_font_known)
                || holds_formulas(block)
                || is_set_as_a_paragraph(block, code_font_known, &layout)
                || holds_code_only_in_sentences(block, code_font_known, &layout)
                || is_an_item_in_code(block, &layout)
        })
        .collect();
    let stats: Vec<OnceCell<Option<CodeFragmentStats>>> =
        page.iter().map(|_| OnceCell::new()).collect();
    let stats_of = |index: usize| {
        stats[index]
            .get_or_init(|| block_code_stats(&page[index]))
            .as_ref()
    };
    let primary: Vec<bool> = page
        .iter()
        .enumerate()
        .map(|(index, block)| {
            !prose_by_font[index]
                && (set_in_code_font(block, code_font_known)
                    || (block.table_grid.is_none()
                        && stats_of(index).is_some_and(is_primary_code_candidate)))
        })
        .collect();
    let mut flags: Vec<bool> = (0..page.len())
        .map(|index| {
            !prose_by_font[index]
                && (primary[index]
                    || stats_of(index)
                        .is_some_and(|stats| continues_code(page, index, stats, &primary)))
        })
        .collect();
    carry_to_neighbours(&mut flags, |index, beside| {
        holds_only_remarks(&page[index]) && stand_together(&page[index], &page[beside])
    });
    flags
}

fn carry_to_neighbours(flags: &mut [bool], takes_it_from: impl Fn(usize, usize) -> bool) {
    for index in 1..flags.len() {
        flags[index] = flags[index] || flags[index - 1] && takes_it_from(index, index - 1);
    }
    for index in (1..flags.len()).rev() {
        flags[index - 1] = flags[index - 1] || flags[index] && takes_it_from(index - 1, index);
    }
}

fn holds_only_remarks(block: &StructuredBlockRecord) -> bool {
    let mut written = block
        .lines
        .iter()
        .filter(|line| !line.text.trim().is_empty())
        .peekable();
    block.table_grid.is_none()
        && written.peek().is_some()
        && written.all(oximd_markdown::holds_a_remark)
}

fn stand_together(block: &StructuredBlockRecord, other: &StructuredBlockRecord) -> bool {
    let size = median_line_size(&block.line_sizes, 0.0);
    blocks_are_near(block, other)
        && block
            .bbox
            .zip(other.bbox)
            .is_some_and(|(a, b)| (a.1 - b.3).max(b.1 - a.3) <= size * REMARK_MAX_GAP_EM)
}

fn is_set_as_a_paragraph(
    block: &StructuredBlockRecord,
    code_font_known: bool,
    prose: &ProseLayout,
) -> bool {
    let holds_a_code_font = code_font_known || monospace_char_counts(block).0 > 0;
    let opens_with_text = |line: &StructuredLineRecord| {
        let ratio = oximd_markdown::line_monospace_ratio(line);
        if holds_a_code_font {
            !oximd_markdown::holds_a_remark(line)
                && (ratio < PROSE_MAX_MONOSPACE_RATIO || oximd_markdown::quotes_code_inline(line))
        } else {
            !code_line_signals(&line.text, ratio).is_code
        }
    };
    block.table_grid.is_none()
        && block.lines.first().is_some_and(opens_with_text)
        && prose.runs_on_over(&block.lines)
}

fn is_an_item_in_code(block: &StructuredBlockRecord, prose: &ProseLayout) -> bool {
    block.table_grid.is_none()
        && block.lines.first().is_some_and(opens_an_item_in_code)
        && (block.lines.len() == 1 || prose.runs_on_over(&block.lines))
}

fn opens_an_item_in_code(line: &StructuredLineRecord) -> bool {
    let Some((sign, rest)) = line.spans.split_first() else {
        return false;
    };
    let is_a_bullet = sign
        .text
        .strip_prefix(oximd_core::is_list_marker_glyph)
        .is_some_and(|after| after.trim().is_empty());
    let mut code = rest
        .iter()
        .filter(|span| !span.text.trim().is_empty())
        .peekable();
    !sign.is_monospace
        && is_a_bullet
        && code.peek().is_some_and(|code| !share_a_grid(sign, code))
        && code.all(|span| span.is_monospace)
}

fn share_a_grid(span: &StructuredSpanRecord, other: &StructuredSpanRecord) -> bool {
    let advance = |span: &StructuredSpanRecord| {
        let (left, _, right, _) = span.bbox?;
        Some((right - left) / span.text.chars().count() as f64)
    };
    advance(span)
        .zip(advance(other))
        .is_some_and(|(one, other)| (one - other).abs() <= other * GRID_TOLERANCE)
}

fn holds_code_only_in_sentences(
    block: &StructuredBlockRecord,
    code_font_known: bool,
    prose: &ProseLayout,
) -> bool {
    let sources = pre_repair_line_sources(block);
    let mut lines = judge_lines(&sources, CodeFontEvidence::of(&sources, code_font_known));
    let is_code = |line: &PreRepairLineClassification| line.role == PreRepairLineRole::Code;
    lines.iter().any(is_code) && {
        keep_code_in_its_sentence(&mut lines, &sources, prose);
        !lines.iter().any(is_code)
    }
}

fn is_primary_code_candidate(stats: &CodeFragmentStats) -> bool {
    if stats.non_empty < 2 || stats.is_obviously_prose() {
        return false;
    }
    (stats.structural_lines >= 2 && (stats.code_lines >= 2 || stats.strong_lines > 0))
        || (stats.looks_like_code() && stats.structural_lines > 0 && stats.monospace_ratio >= 0.45)
        || (stats.looks_like_code()
            && stats.continuation_lines > 0
            && stats.monospace_ratio >= 0.72)
}

fn continues_code(
    page: &StructuredPageRecord,
    index: usize,
    stats: &CodeFragmentStats,
    primary_code_flags: &[bool],
) -> bool {
    if stats.is_obviously_prose() {
        return false;
    }
    let block = &page[index];

    let continuation_like = stats.code_lines > 0
        || stats.continuation_lines > 0
        || stats.first_line_continuation
        || stats.ends_with_code_joiner
        || (stats.non_empty <= 2 && stats.monospace_ratio >= 0.72);
    if !continuation_like {
        return false;
    }

    let previous_is_code = index
        .checked_sub(1)
        .filter(|neighbor| primary_code_flags.get(*neighbor).copied().unwrap_or(false))
        .is_some_and(|neighbor| blocks_are_near(&page[neighbor], block));
    let next_is_code = primary_code_flags.get(index + 1).copied().unwrap_or(false)
        && page
            .get(index + 1)
            .is_some_and(|neighbor| blocks_are_near(block, neighbor));

    previous_is_code || next_is_code
}

struct PreRepairLineSource<'a> {
    raw: &'a str,
    line: Cow<'a, StructuredLineRecord>,
    size: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreRepairLineRole {
    Prose,
    Code,
}

#[derive(Clone, Copy)]
struct PreRepairLineClassification {
    role: PreRepairLineRole,
    anchor: bool,
    monospace_ratio: f64,
}

pub(crate) fn annotate_pre_repair_semantic_roles(
    pages: StructuredDocumentRecord,
) -> Vec<StructuredPageRecord> {
    let code_font_known = document_sets_code_in_monospace(&pages);
    pages
        .into_par_iter()
        .map(|mut page| {
            listings::group_typeset_algorithms(&mut page);
            let prose = ProseLayout::of(&page);
            let page = prose.join_sentences(page);
            let mut split_page = Vec::with_capacity(page.len());
            for block in page {
                split_page.extend(split_mixed_code_prose_block(block, code_font_known, &prose));
            }
            annotate_pre_repair_page_semantic_roles(&mut split_page, code_font_known);
            number_blocks(&mut split_page);
            split_page
        })
        .collect()
}

pub(crate) fn apply_materialized_semantic_role(
    block: &StructuredBlockRecord,
    semantics: &mut BlockSemantics,
) {
    if block.no_title.is_some() && semantics.kind == BlockKind::Heading {
        *semantics = BlockSemantics::default();
    }
    let kind = match block.role {
        Some(BlockRole::Furniture) => BlockKind::Furniture,
        Some(BlockRole::Table) if block_has_structural_table(block) => BlockKind::Table,
        Some(BlockRole::Code) => BlockKind::Code,
        Some(BlockRole::Caption) => BlockKind::Caption,
        Some(BlockRole::Footnote) => BlockKind::Footnote,
        Some(BlockRole::Math) => BlockKind::Math,
        Some(BlockRole::List) => BlockKind::List,
        Some(BlockRole::FigureText) => BlockKind::Paragraph,
        _ => return,
    };
    *semantics = BlockSemantics::of_kind(kind);
}

const MIN_CODE_FONT_CHARS: usize = 200;

fn monospace_char_counts(block: &StructuredBlockRecord) -> (usize, usize) {
    block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .fold((0, 0), |(monospace, total), span| {
            let count = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
            let monospace = monospace + if span.is_monospace { count } else { 0 };
            (monospace, total + count)
        })
}

pub(crate) fn document_writes_in_monospace(pages: &[StructuredPageRecord]) -> bool {
    let monospace: usize = pages
        .iter()
        .flatten()
        .map(|block| monospace_char_counts(block).0)
        .sum();
    monospace >= MIN_CODE_FONT_CHARS
}

pub(crate) fn document_sets_code_in_monospace(pages: &[StructuredPageRecord]) -> bool {
    let (monospace, total) = pages
        .iter()
        .flatten()
        .map(monospace_char_counts)
        .fold((0, 0), |sum, counts| (sum.0 + counts.0, sum.1 + counts.1));
    monospace >= MIN_CODE_FONT_CHARS
        && (monospace as f64) < total as f64 * PROSE_MAX_MONOSPACE_RATIO
}

const CODE_FONT_MIN_RATIO: f64 = 0.9;
const GRID_TOLERANCE: f64 = 0.02;
const REMARK_MAX_GAP_EM: f64 = 1.6;

fn set_in_code_font(block: &StructuredBlockRecord, code_font_known: bool) -> bool {
    code_font_known && block.table_grid.is_none() && oximd_markdown::set_in_code_font(&block.lines)
}

fn holds_formulas(block: &StructuredBlockRecord) -> bool {
    let mut spans = block.lines.iter().flat_map(|line| &line.spans);
    spans.any(|span| span.tex.is_some()) && monospace_char_counts(block).0 == 0
}

fn set_in_prose_font(block: &StructuredBlockRecord, code_font_known: bool) -> bool {
    let (monospace, total) = monospace_char_counts(block);
    (code_font_known || monospace > 0)
        && total > 0
        && ((monospace as f64) < total as f64 * PROSE_MAX_MONOSPACE_RATIO
            || is_a_sentence_quoting_code(block))
}

fn is_a_sentence_quoting_code(block: &StructuredBlockRecord) -> bool {
    let mut spans = block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| !span.text.trim().is_empty());
    let (Some(first), Some(last)) = (spans.next(), spans.next_back()) else {
        return false;
    };
    let opens = first.text.trim_start().starts_with(char::is_alphabetic);
    let closes = last
        .text
        .trim_end()
        .trim_end_matches(['.', ',', ':', ';', '!', '?'])
        .ends_with(char::is_alphabetic)
        || trim_closing_marks(&last.text).ends_with(['.', ':', '!', '?']);
    !first.is_monospace
        && !last.is_monospace
        && opens
        && closes
        && block
            .lines
            .iter()
            .filter(|line| line.spans.iter().any(|span| !span.text.trim().is_empty()))
            .all(oximd_markdown::quotes_code_inline)
}

fn annotate_pre_repair_page_semantic_roles(page: &mut StructuredPageRecord, code_font_known: bool) {
    let code_flags = code_block_flags(page, code_font_known);

    for index in 0..page.len() {
        if block_has_structural_table(&page[index]) {
            page[index].role = Some(BlockRole::Table);
            continue;
        }
        if block_has_math_semantic_role(&page[index]) {
            let is_note = page[index].role == Some(BlockRole::Footnote)
                || footnote_links::starts_with_cited_label(&page[..index], &page[index]);
            page[index].role = Some(if is_note {
                BlockRole::Footnote
            } else {
                BlockRole::Math
            });
            continue;
        }
        if code_flags[index] {
            page[index].role = Some(BlockRole::Code);
        }
    }
}

fn block_has_math_semantic_role(block: &StructuredBlockRecord) -> bool {
    matches!(block.role, Some(BlockRole::Math))
        || block
            .lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
}

pub(super) fn split_mixed_code_prose_block(
    block: StructuredBlockRecord,
    code_font_known: bool,
    prose: &ProseLayout,
) -> Vec<StructuredBlockRecord> {
    if block_has_structural_table(&block)
        || block_has_math_semantic_role(&block)
        || holds_formulas(&block)
        || is_an_item_in_code(&block, prose)
        || (block.lines.len() <= 1 && block.raw_lines.len() <= 1 && !block.text.contains('\n'))
        || matches!(
            block.role,
            Some(BlockRole::Code | BlockRole::Table | BlockRole::Math)
        )
    {
        return vec![block];
    }

    let sources = pre_repair_line_sources(&block);
    if sources.len() < 2 {
        return vec![block];
    }

    let evidence = CodeFontEvidence::of(&sources, code_font_known);
    let mut classifications = judge_lines(&sources, evidence);
    keep_code_in_its_sentence(&mut classifications, &sources, prose);

    let code_lines = classifications
        .iter()
        .filter(|classification| classification.role == PreRepairLineRole::Code)
        .count();
    let prose_lines = classifications.len().saturating_sub(code_lines);
    let has_code_anchor = classifications.iter().any(|classification| {
        classification.role == PreRepairLineRole::Code && classification.anchor
    });
    if code_lines == 0 || prose_lines == 0 || !has_code_anchor {
        return vec![block];
    }

    let mut split = Vec::new();
    let mut run_start = 0usize;
    let mut run_role = classifications[0].role;
    for index in 1..classifications.len() {
        let next_role = classifications[index].role;
        if next_role == run_role {
            continue;
        }
        split.extend(build_pre_repair_split_block(
            &block,
            &sources[run_start..index],
            run_role,
        ));
        run_start = index;
        run_role = next_role;
    }
    split.extend(build_pre_repair_split_block(
        &block,
        &sources[run_start..],
        run_role,
    ));

    if split.len() <= 1 { vec![block] } else { split }
}

fn judge_lines(
    sources: &[PreRepairLineSource],
    evidence: CodeFontEvidence,
) -> Vec<PreRepairLineClassification> {
    let mut lines = classify_pre_repair_lines(sources, evidence);
    promote_adjacent_terminal_output_lines(&mut lines, sources);
    if evidence != CodeFontEvidence::None {
        take_in_remarks_beside_code(&mut lines, sources);
    }
    blank_lines_take_their_neighbours_role(&mut lines, sources);
    lines
}

fn pre_repair_line_sources(block: &StructuredBlockRecord) -> Vec<PreRepairLineSource<'_>> {
    let fallback_size = median_line_size(block.line_sizes.as_slice(), 11.0);
    if block.lines.len() > 1 {
        let aligned = block.lines.len() == block.raw_lines.len();
        return block
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| PreRepairLineSource {
                raw: if aligned {
                    &block.raw_lines[index]
                } else {
                    &line.text
                },
                line: Cow::Borrowed(line),
                size: block
                    .line_sizes
                    .get(index)
                    .copied()
                    .unwrap_or(fallback_size),
            })
            .collect();
    }

    let raw_lines: Vec<&str> = if block.raw_lines.len() > 1 {
        block.raw_lines.iter().map(String::as_str).collect()
    } else {
        block.text.lines().collect()
    };
    raw_lines
        .into_iter()
        .enumerate()
        .map(|(index, raw)| {
            let size = block
                .line_sizes
                .get(index)
                .copied()
                .unwrap_or(fallback_size);
            PreRepairLineSource {
                line: Cow::Owned(StructuredLineRecord::plain(raw, size)),
                raw,
                size,
            }
        })
        .collect()
}

const PROSE_MAX_MONOSPACE_RATIO: f64 = 0.5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeFontEvidence {
    None,
    Block,
    Document,
}

impl CodeFontEvidence {
    fn of(sources: &[PreRepairLineSource], code_font_known: bool) -> Self {
        let in_the_block = || {
            sources
                .iter()
                .any(|source| source.line.spans.iter().any(|span| span.is_monospace))
        };
        if code_font_known {
            Self::Document
        } else if in_the_block() {
            Self::Block
        } else {
            Self::None
        }
    }
}

fn classify_pre_repair_lines(
    sources: &[PreRepairLineSource],
    evidence: CodeFontEvidence,
) -> Vec<PreRepairLineClassification> {
    let ratios: Vec<f64> = sources
        .iter()
        .map(|source| oximd_markdown::line_monospace_ratio(&source.line))
        .collect();
    let in_prose_font = |source: &PreRepairLineSource, ratio: f64| {
        oximd_markdown::is_email_line(source.raw)
            || evidence != CodeFontEvidence::None
                && (ratio < PROSE_MAX_MONOSPACE_RATIO
                    || oximd_markdown::quotes_code_inline(&source.line))
    };
    let mut signals: Vec<CodeLineSignals> = sources
        .iter()
        .zip(&ratios)
        .map(|(source, &ratio)| {
            if source.raw.trim().is_empty() || in_prose_font(source, ratio) {
                CodeLineSignals::default()
            } else {
                code_line_signals(source.raw, ratio)
            }
        })
        .collect();
    take_in_notation_beside_code(&mut signals);
    sources
        .iter()
        .zip(ratios)
        .zip(signals)
        .map(|((source, monospace_ratio), signals)| {
            let set_in_code_font = evidence != CodeFontEvidence::None
                && monospace_ratio >= CODE_FONT_MIN_RATIO
                && !source.raw.trim().is_empty()
                && !in_prose_font(source, monospace_ratio);
            let is_code = signals.is_code || set_in_code_font;
            PreRepairLineClassification {
                role: if is_code {
                    PreRepairLineRole::Code
                } else {
                    PreRepairLineRole::Prose
                },
                anchor: is_code
                    && (signals.is_strong || signals.structural || monospace_ratio >= 0.6),
                monospace_ratio,
            }
        })
        .collect()
}

fn promote_adjacent_terminal_output_lines(
    classifications: &mut [PreRepairLineClassification],
    sources: &[PreRepairLineSource],
) {
    if classifications.len() != sources.len() {
        return;
    }
    let anchors: Vec<bool> = classifications
        .iter()
        .map(|classification| {
            classification.role == PreRepairLineRole::Code && classification.anchor
        })
        .collect();

    for index in 0..classifications.len() {
        if classifications[index].role == PreRepairLineRole::Code {
            continue;
        }
        if classifications[index].monospace_ratio < 0.72 {
            continue;
        }
        let trimmed = sources[index].raw.trim();
        if trimmed.is_empty() || looks_like_sentence(trimmed) {
            continue;
        }
        let adjacent_code_anchor = index
            .checked_sub(1)
            .and_then(|left| anchors.get(left))
            .copied()
            .unwrap_or(false)
            || anchors.get(index + 1).copied().unwrap_or(false);
        if adjacent_code_anchor {
            classifications[index].role = PreRepairLineRole::Code;
        }
    }
}

fn take_in_remarks_beside_code(
    lines: &mut [PreRepairLineClassification],
    sources: &[PreRepairLineSource],
) {
    let mut code: Vec<bool> = lines
        .iter()
        .map(|line| line.role == PreRepairLineRole::Code)
        .collect();
    carry_to_neighbours(&mut code, |index, _| {
        oximd_markdown::holds_a_remark(&sources[index].line)
    });
    for (line, code) in lines.iter_mut().zip(code) {
        if code {
            line.role = PreRepairLineRole::Code;
        }
    }
}

fn blank_lines_take_their_neighbours_role(
    classifications: &mut [PreRepairLineClassification],
    sources: &[PreRepairLineSource],
) {
    let is_blank = |index: usize| sources[index].raw.trim().is_empty();
    let mut previous = None;
    for index in 0..classifications.len().min(sources.len()) {
        if !is_blank(index) {
            previous = Some(classifications[index].role);
            continue;
        }
        let next = (index + 1..sources.len())
            .find(|&later| !is_blank(later))
            .map(|later| classifications[later].role);
        if let Some(role) = previous.or(next) {
            classifications[index].role = role;
        }
    }
}

fn keep_code_in_its_sentence(
    classifications: &mut [PreRepairLineClassification],
    sources: &[PreRepairLineSource],
    prose: &ProseLayout,
) {
    let lines: Vec<&StructuredLineRecord> = sources.iter().map(|source| &*source.line).collect();
    let mut paragraph = 0;
    let mut index = 0;
    while index < lines.len() {
        let code = classifications[index..]
            .iter()
            .take_while(|line| line.role == PreRepairLineRole::Code)
            .count();
        if code == 0 {
            index += 1;
            if sources[index - 1].raw.trim().is_empty() {
                paragraph = index;
            }
            continue;
        }
        let of_the_sentence =
            prose.lines_of_the_sentence(&lines[paragraph..index], &lines[index..index + code]);
        for line in &mut classifications[index..index + of_the_sentence] {
            line.role = PreRepairLineRole::Prose;
        }
        index += code;
        if of_the_sentence < code {
            paragraph = index;
        }
    }
}

fn build_pre_repair_split_block(
    original: &StructuredBlockRecord,
    sources: &[PreRepairLineSource],
    role: PreRepairLineRole,
) -> Option<StructuredBlockRecord> {
    let first = sources
        .iter()
        .position(|source| !source.raw.trim().is_empty())?;
    let last = sources
        .iter()
        .rposition(|source| !source.raw.trim().is_empty())?;
    let sources = &sources[first..=last];
    let raw_lines: Vec<String> = sources
        .iter()
        .map(|source| source.raw.to_string())
        .collect();
    let lines: Vec<StructuredLineRecord> = sources
        .iter()
        .map(|source| {
            let mut line = source.line.as_ref().clone();
            source.raw.clone_into(&mut line.text);
            line
        })
        .collect();
    let line_sizes: Vec<f64> = sources.iter().map(|source| source.size).collect();
    let text = raw_lines.join("\n");
    let role = match role {
        PreRepairLineRole::Code => BlockRole::Code,
        PreRepairLineRole::Prose => original.role.unwrap_or(BlockRole::Paragraph),
    };

    let mut part = StructuredBlockRecord {
        index: original.index,
        text,
        raw_lines,
        line_sizes,
        lines,
        bbox: original.bbox,
        table_score: original.table_score,
        role: Some(role),
        left_out: original.left_out,
        ..Default::default()
    };
    part.bbox = listings::ink_box(&part);
    Some(part)
}
