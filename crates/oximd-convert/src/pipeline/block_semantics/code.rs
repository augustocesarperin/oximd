use super::*;

pub(in crate::pipeline) fn annotate_code_related_semantics_native(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
    code_font_known: bool,
) {
    if page.len() != page_semantics.len() {
        return;
    }
    let code_flags = code_block_flags(page, code_font_known);
    for (semantics, is_code) in page_semantics.iter_mut().zip(code_flags) {
        if is_code && matches!(semantics.kind, BlockKind::Paragraph | BlockKind::Furniture) {
            set_auxiliary_code_semantics(semantics);
        }
    }
}

fn code_block_flags(page: &StructuredPageRecord, code_font_known: bool) -> Vec<bool> {
    let prose_by_font: Vec<bool> = page
        .iter()
        .map(|block| {
            crate::pipeline::image_ocr::is_figure_text(block)
                || set_in_prose_font(block, code_font_known)
        })
        .collect();
    let primary: Vec<bool> = page
        .iter()
        .zip(&prose_by_font)
        .map(|(block, &prose)| {
            !prose
                && (set_in_code_font(block, code_font_known)
                    || block_is_primary_code_semantic_candidate_native(block))
        })
        .collect();
    (0..page.len())
        .map(|index| {
            !prose_by_font[index]
                && (primary[index]
                    || block_is_code_semantic_continuation_native(page, index, &primary))
        })
        .collect()
}

fn block_is_primary_code_semantic_candidate_native(block: &StructuredBlockRecord) -> bool {
    if block.table_grid.is_some() {
        return false;
    }
    let lines = block_lines_for_code_analysis_native(block);
    if lines.is_empty() {
        return false;
    }
    let stats = block_code_fragment_stats(block, lines.as_slice(), block_monospace_ratio(block));
    if stats.non_empty < 2 || stats.is_obviously_prose() {
        return false;
    }
    (stats.structural_lines >= 2 && (stats.code_lines >= 2 || stats.strong_lines > 0))
        || (stats.is_codeish() && stats.structural_lines > 0 && stats.monospace_ratio >= 0.45)
        || (stats.is_codeish() && stats.continuation_lines > 0 && stats.monospace_ratio >= 0.72)
}

fn block_is_code_semantic_continuation_native(
    page: &StructuredPageRecord,
    index: usize,
    primary_code_flags: &[bool],
) -> bool {
    let Some(block) = page.get(index) else {
        return false;
    };
    let lines = block_lines_for_code_analysis_native(block);
    if lines.is_empty() {
        return false;
    }
    let stats = block_code_fragment_stats(block, lines.as_slice(), block_monospace_ratio(block));
    if stats.is_obviously_prose() {
        return false;
    }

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
        .is_some_and(|neighbor| blocks_are_near_native(&page[neighbor], block));
    let next_is_code = primary_code_flags.get(index + 1).copied().unwrap_or(false)
        && page
            .get(index + 1)
            .is_some_and(|neighbor| blocks_are_near_native(block, neighbor));

    previous_is_code || next_is_code
}

fn block_lines_for_code_analysis_native(block: &StructuredBlockRecord) -> Vec<String> {
    if block.raw_lines.is_empty() {
        block
            .text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        block.raw_lines.clone()
    }
}

fn set_auxiliary_code_semantics(semantics: &mut BlockSemanticsNative) {
    semantics.kind = BlockKind::Code;
    semantics.heading_level = None;
    semantics.heading_text = None;
    semantics.heading_line_count = 0;
    semantics.heading_source = None;
}

#[derive(Clone)]
struct PreRepairLineSourceNative {
    raw: String,
    line: StructuredLineRecord,
    size: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreRepairLineRoleNative {
    Prose,
    Code,
}

#[derive(Clone, Copy)]
struct PreRepairLineClassificationNative {
    role: PreRepairLineRoleNative,
    anchor: bool,
    monospace_ratio: f64,
}

pub(in crate::pipeline) fn annotate_pre_repair_semantic_roles_native(
    pages: &[StructuredPageRecord],
) -> Vec<StructuredPageRecord> {
    let code_font_known = document_sets_code_in_monospace(pages);
    pages
        .par_iter()
        .map(|page| {
            let mut split_page = Vec::with_capacity(page.len());
            for block in page {
                split_page.extend(split_mixed_code_prose_block_native(block, code_font_known));
            }
            annotate_pre_repair_page_semantic_roles_native(&mut split_page, code_font_known);
            for (index, block) in split_page.iter_mut().enumerate() {
                block.index = index;
            }
            split_page
        })
        .collect()
}

pub(in crate::pipeline) fn apply_materialized_semantic_role_native(
    block: &StructuredBlockRecord,
    semantics: &mut BlockSemanticsNative,
) {
    match block.semantic_role.as_deref() {
        Some("furniture") => {
            semantics.kind = BlockKind::Furniture;
            semantics.heading_level = None;
            semantics.heading_text = None;
            semantics.heading_line_count = 0;
            semantics.heading_source = None;
        }
        Some("table") if block_has_structural_table_native(block) => {
            set_auxiliary_table_semantics(semantics, BlockKind::Table);
        }
        Some("code") => set_auxiliary_code_semantics(semantics),
        Some(crate::pipeline::image_ocr::FIGURE_TEXT_ROLE) => {
            semantics.kind = BlockKind::Paragraph;
            semantics.heading_level = None;
            semantics.heading_text = None;
            semantics.heading_line_count = 0;
            semantics.heading_source = None;
        }
        Some("math") => {
            semantics.kind = BlockKind::Math;
            semantics.heading_level = None;
            semantics.heading_text = None;
            semantics.heading_line_count = 0;
            semantics.heading_source = None;
        }
        _ => {}
    }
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

pub(in crate::pipeline) fn document_writes_in_monospace(pages: &[StructuredPageRecord]) -> bool {
    let monospace: usize = pages
        .iter()
        .flatten()
        .map(|block| monospace_char_counts(block).0)
        .sum();
    monospace >= MIN_CODE_FONT_CHARS
}

pub(in crate::pipeline) fn document_sets_code_in_monospace(pages: &[StructuredPageRecord]) -> bool {
    let (monospace, total) = pages
        .iter()
        .flatten()
        .map(monospace_char_counts)
        .fold((0, 0), |sum, counts| (sum.0 + counts.0, sum.1 + counts.1));
    monospace >= MIN_CODE_FONT_CHARS
        && (monospace as f64) < total as f64 * PROSE_MAX_MONOSPACE_RATIO
}

const CODE_FONT_MIN_RATIO: f64 = 0.9;

fn set_in_code_font(block: &StructuredBlockRecord, code_font_known: bool) -> bool {
    let (monospace, total) = monospace_char_counts(block);
    code_font_known
        && block.table_grid.is_none()
        && total > 0
        && monospace as f64 >= total as f64 * CODE_FONT_MIN_RATIO
}

pub(in crate::pipeline) fn set_in_prose_font(
    block: &StructuredBlockRecord,
    code_font_known: bool,
) -> bool {
    let (monospace, total) = monospace_char_counts(block);
    code_font_known && total > 0 && (monospace as f64) < total as f64 * PROSE_MAX_MONOSPACE_RATIO
}

fn annotate_pre_repair_page_semantic_roles_native(
    page: &mut StructuredPageRecord,
    code_font_known: bool,
) {
    let code_flags = code_block_flags(page, code_font_known);

    for index in 0..page.len() {
        if block_has_structural_table_native(&page[index]) {
            page[index].semantic_role = Some("table".to_string());
            continue;
        }
        if block_has_math_semantic_role_native(&page[index]) {
            page[index].semantic_role = Some("math".to_string());
            continue;
        }
        if code_flags[index] {
            page[index].semantic_role = Some("code".to_string());
        }
    }
}

fn block_has_math_semantic_role_native(block: &StructuredBlockRecord) -> bool {
    matches!(block.semantic_role.as_deref(), Some("math"))
        || block
            .lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
}

pub(super) fn split_mixed_code_prose_block_native(
    block: &StructuredBlockRecord,
    code_font_known: bool,
) -> Vec<StructuredBlockRecord> {
    if block_has_structural_table_native(block)
        || block_has_math_semantic_role_native(block)
        || matches!(
            block.semantic_role.as_deref(),
            Some("code" | "table" | "math")
        )
    {
        return vec![block.clone()];
    }

    let sources = pre_repair_line_sources_native(block);
    if sources.len() < 2 {
        return vec![block.clone()];
    }

    let evidence = if code_font_known {
        CodeFontEvidence::Document
    } else if sources
        .iter()
        .any(|source| source.line.spans.iter().any(|span| span.is_monospace))
    {
        CodeFontEvidence::Block
    } else {
        CodeFontEvidence::None
    };
    let mut classifications: Vec<PreRepairLineClassificationNative> = sources
        .iter()
        .map(|source| classify_pre_repair_line_native(source, evidence))
        .collect();
    promote_adjacent_terminal_output_lines_native(classifications.as_mut_slice(), &sources);
    blank_lines_take_their_neighbours_role(classifications.as_mut_slice(), &sources);

    let code_lines = classifications
        .iter()
        .filter(|classification| classification.role == PreRepairLineRoleNative::Code)
        .count();
    let prose_lines = classifications.len().saturating_sub(code_lines);
    let has_code_anchor = classifications.iter().any(|classification| {
        classification.role == PreRepairLineRoleNative::Code && classification.anchor
    });
    if code_lines == 0 || prose_lines == 0 || !has_code_anchor {
        return vec![block.clone()];
    }

    let mut split = Vec::new();
    let mut run_start = 0usize;
    let mut run_role = classifications[0].role;
    for index in 1..classifications.len() {
        let next_role = classifications[index].role;
        if next_role == run_role {
            continue;
        }
        split.extend(build_pre_repair_split_block_native(
            block,
            &sources[run_start..index],
            run_role,
        ));
        run_start = index;
        run_role = next_role;
    }
    split.extend(build_pre_repair_split_block_native(
        block,
        &sources[run_start..],
        run_role,
    ));

    if split.len() <= 1 {
        vec![block.clone()]
    } else {
        split
    }
}

fn pre_repair_line_sources_native(block: &StructuredBlockRecord) -> Vec<PreRepairLineSourceNative> {
    let fallback_size = average_positive_line_size(block.line_sizes.as_slice(), 11.0);
    if !block.lines.is_empty() && block.lines.len() == block.raw_lines.len() {
        return block
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| PreRepairLineSourceNative {
                raw: block.raw_lines[index].clone(),
                line: line.clone(),
                size: block
                    .line_sizes
                    .get(index)
                    .copied()
                    .unwrap_or(fallback_size),
            })
            .collect();
    }
    if block.lines.len() > 1 {
        return block
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| PreRepairLineSourceNative {
                raw: line.text.clone(),
                line: line.clone(),
                size: block
                    .line_sizes
                    .get(index)
                    .copied()
                    .unwrap_or(fallback_size),
            })
            .collect();
    }

    let raw_lines: Vec<String> = if block.raw_lines.len() > 1 {
        block.raw_lines.clone()
    } else {
        block.text.lines().map(str::to_string).collect()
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
            PreRepairLineSourceNative {
                line: StructuredLineRecord {
                    text: raw.clone(),
                    spans: vec![StructuredSpanRecord {
                        text: raw.clone(),
                        size,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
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

fn classify_pre_repair_line_native(
    source: &PreRepairLineSourceNative,
    evidence: CodeFontEvidence,
) -> PreRepairLineClassificationNative {
    let trimmed = source.raw.trim();
    if trimmed.is_empty() {
        return PreRepairLineClassificationNative {
            role: PreRepairLineRoleNative::Prose,
            anchor: false,
            monospace_ratio: 0.0,
        };
    }

    let monospace_ratio = line_monospace_ratio_native(&source.line);
    let (is_code, is_strong) = code_line_flags_native(source.raw.as_str(), monospace_ratio);
    let structural = has_structural_code_signal_native(trimmed);
    let set_in_prose_font =
        evidence != CodeFontEvidence::None && monospace_ratio < PROSE_MAX_MONOSPACE_RATIO;
    let set_in_code_font =
        evidence != CodeFontEvidence::None && monospace_ratio >= CODE_FONT_MIN_RATIO;
    if (is_code || set_in_code_font) && !set_in_prose_font {
        return PreRepairLineClassificationNative {
            role: PreRepairLineRoleNative::Code,
            anchor: is_strong || structural || monospace_ratio >= 0.6,
            monospace_ratio,
        };
    }

    PreRepairLineClassificationNative {
        role: PreRepairLineRoleNative::Prose,
        anchor: false,
        monospace_ratio,
    }
}

fn promote_adjacent_terminal_output_lines_native(
    classifications: &mut [PreRepairLineClassificationNative],
    sources: &[PreRepairLineSourceNative],
) {
    if classifications.len() != sources.len() {
        return;
    }
    let anchors: Vec<bool> = classifications
        .iter()
        .map(|classification| {
            classification.role == PreRepairLineRoleNative::Code && classification.anchor
        })
        .collect();

    for index in 0..classifications.len() {
        if classifications[index].role == PreRepairLineRoleNative::Code {
            continue;
        }
        if classifications[index].monospace_ratio < 0.72 {
            continue;
        }
        let trimmed = sources[index].raw.trim();
        if trimmed.is_empty() || looks_like_sentence_native(trimmed) {
            continue;
        }
        let adjacent_code_anchor = index
            .checked_sub(1)
            .and_then(|left| anchors.get(left))
            .copied()
            .unwrap_or(false)
            || anchors.get(index + 1).copied().unwrap_or(false);
        if adjacent_code_anchor {
            classifications[index].role = PreRepairLineRoleNative::Code;
        }
    }
}

fn blank_lines_take_their_neighbours_role(
    classifications: &mut [PreRepairLineClassificationNative],
    sources: &[PreRepairLineSourceNative],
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

fn build_pre_repair_split_block_native(
    original: &StructuredBlockRecord,
    sources: &[PreRepairLineSourceNative],
    role: PreRepairLineRoleNative,
) -> Option<StructuredBlockRecord> {
    let first = sources
        .iter()
        .position(|source| !source.raw.trim().is_empty())?;
    let last = sources
        .iter()
        .rposition(|source| !source.raw.trim().is_empty())?;
    let sources = &sources[first..=last];
    let raw_lines: Vec<String> = sources.iter().map(|source| source.raw.clone()).collect();
    let lines: Vec<StructuredLineRecord> = sources
        .iter()
        .map(|source| {
            let mut line = source.line.clone();
            line.text = source.raw.clone();
            line
        })
        .collect();
    let line_sizes: Vec<f64> = sources.iter().map(|source| source.size).collect();
    let text = raw_lines.join("\n");
    let semantic_role = match role {
        PreRepairLineRoleNative::Code => Some("code".to_string()),
        PreRepairLineRoleNative::Prose => original
            .semantic_role
            .clone()
            .or_else(|| Some("paragraph".to_string())),
    };

    Some(StructuredBlockRecord {
        index: original.index,
        text,
        raw_lines,
        line_sizes,
        lines,
        bbox: original.bbox,
        table_grid: None,
        table_type: None,
        table_score: original.table_score,
        semantic_role,
    })
}
