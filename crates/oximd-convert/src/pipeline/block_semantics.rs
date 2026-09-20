use super::*;

mod code;
mod headings;
mod page_context;

pub(super) use code::*;
pub(super) use headings::*;
pub(super) use page_context::*;

#[derive(Clone, Debug, Default)]
pub(in crate::pipeline) struct BlockSemanticsNative {
    pub(in crate::pipeline) kind: BlockKind,
    pub(in crate::pipeline) heading_level: Option<usize>,
    pub(in crate::pipeline) heading_text: Option<String>,
    pub(in crate::pipeline) heading_line_count: usize,
    pub(in crate::pipeline) heading_source: Option<&'static str>,
}

fn looks_caption_block_native(text: &str, raw_lines: &[String]) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 320 || raw_lines.len() > 4 {
        return false;
    }
    if matches!(
        compact_heading_signal_text_native(normalized.to_ascii_lowercase().as_str()).as_str(),
        "tableofcontents" | "listoffigures" | "listoftables"
    ) {
        return false;
    }
    let word_count = normalized.split_whitespace().count();
    (3..=48).contains(&word_count) && STRUCT_CAPTION_RE.is_match(normalized.as_str())
}

fn looks_footnote_block_native(
    text: &str,
    raw_lines: &[String],
    avg_line_size: f64,
    page_body_size: f64,
) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 320 || raw_lines.len() > 4 {
        return false;
    }
    let small_text = avg_line_size <= page_body_size * 0.92;
    small_text && STRUCT_FOOTNOTE_RE.is_match(normalized.as_str())
}

pub(in crate::pipeline) fn is_list_block_native(raw_lines: &[String]) -> bool {
    let mut items: Vec<String> = Vec::new();
    for line in raw_lines.iter().map(|line| normalize_spaces(line)) {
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
    let letter_marker = items
        .first()
        .and_then(|item| item.chars().next())
        .is_some_and(char::is_alphabetic);
    !items.is_empty()
        && !(wraps && letter_marker)
        && items
            .iter()
            .all(|item| !looks_numbered_heading_normalized_native(item))
}

pub(in crate::pipeline) fn looks_like_sentence_native(text: &str) -> bool {
    text.split_whitespace().count() >= 8 && text.chars().any(|ch| ".!?;:".contains(ch))
}

fn is_furniture_like_native(text: &str) -> bool {
    looks_page_edge_marker_block(text)
}

pub(in crate::pipeline) fn block_is_all_bold_native(block: &StructuredBlockRecord) -> bool {
    let mut saw_alpha = false;
    for line in &block.lines {
        if line.text.trim().is_empty() {
            continue;
        }
        for span in &line.spans {
            if span.text.chars().any(|ch| ch.is_alphabetic()) {
                saw_alpha = true;
            }
            if span.text.trim().is_empty() {
                continue;
            }
            if !span.bold {
                return false;
            }
        }
    }
    saw_alpha
}

pub(in crate::pipeline) fn block_bold_ratio_native(block: &StructuredBlockRecord) -> f64 {
    let mut total = 0usize;
    let mut bold = 0usize;
    for line in &block.lines {
        for span in &line.spans {
            let span_alpha = span.text.chars().filter(|ch| ch.is_alphabetic()).count();
            total += span_alpha;
            if span.bold {
                bold += span_alpha;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        bold as f64 / total as f64
    }
}

pub(in crate::pipeline) fn is_numericish_block_native(block: &StructuredBlockRecord) -> bool {
    let text = normalize_spaces(block.text.as_str());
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

pub(in crate::pipeline) struct BlockClassificationInput<'a> {
    pub(in crate::pipeline) text: &'a str,
    pub(in crate::pipeline) raw_lines: &'a [String],
    pub(in crate::pipeline) line_sizes: &'a [f64],
    pub(in crate::pipeline) is_structural_table: bool,
    pub(in crate::pipeline) page_body_size: f64,
    pub(in crate::pipeline) profile_body_size: f64,
    pub(in crate::pipeline) profile_heading_sizes: &'a [f64],
    pub(in crate::pipeline) heading_size_ratio: f64,
    pub(in crate::pipeline) caps_to_headings: bool,
    pub(in crate::pipeline) page_index: usize,
}

pub(in crate::pipeline) fn classify_block_native(
    input: BlockClassificationInput<'_>,
) -> BlockSemanticsNative {
    let BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table,
        page_body_size,
        profile_body_size,
        profile_heading_sizes,
        heading_size_ratio,
        caps_to_headings,
        page_index,
    } = input;
    if is_structural_table {
        return BlockSemanticsNative {
            kind: BlockKind::Table,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }
    if raw_lines.is_empty() {
        return BlockSemanticsNative::default();
    }
    if looks_caption_block_native(text, raw_lines) {
        return BlockSemanticsNative {
            kind: BlockKind::Caption,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }

    let avg_line_size = average_positive_line_size(line_sizes, page_body_size);
    if looks_footnote_block_native(text, raw_lines, avg_line_size, page_body_size) {
        return BlockSemanticsNative {
            kind: BlockKind::Footnote,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }

    let mut caps_counts_cache: Option<(usize, usize)> = None;
    let likely_body_paragraph = page_index > 0
        && raw_lines.len() == 1
        && text.len() > 48
        && !is_list_block_native(raw_lines)
        && avg_line_size <= page_body_size.max(profile_body_size) * 1.08;

    if likely_body_paragraph {
        let text_trimmed = text.trim();
        let sentence_like = text_trimmed.len() > 48 && looks_like_sentence_native(text_trimmed);

        if sentence_like {
            let (caps_letters, caps_upper) = if caps_to_headings {
                *caps_counts_cache.get_or_insert_with(|| caps_counts_lines_native(raw_lines))
            } else {
                (0usize, 0usize)
            };

            let headingish_caps =
                caps_to_headings && caps_look_headingish(caps_letters, caps_upper);
            if !headingish_caps {
                return BlockSemanticsNative::default();
            }
        }
    }

    if is_furniture_like_native(text) {
        return BlockSemanticsNative {
            kind: BlockKind::Furniture,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }

    let heading_by_size = avg_line_size >= page_body_size * heading_size_ratio
        || avg_line_size >= profile_body_size * heading_size_ratio;

    let heading_by_caps = if caps_to_headings {
        let (caps_letters, caps_upper) =
            *caps_counts_cache.get_or_insert_with(|| caps_counts_lines_native(raw_lines));
        caps_look_headingish(caps_letters, caps_upper)
    } else {
        false
    };
    let heading_candidate = heading_line_group_native(raw_lines);
    let explicit_heading_level = heading_candidate
        .as_ref()
        .and_then(|candidate| explicit_heading_level_hint_native(candidate.joined_text.as_str()));
    let heading_candidate =
        if heading_by_size || heading_by_caps || explicit_heading_level.is_some() {
            heading_candidate
        } else {
            None
        };
    let heading_candidate = heading_candidate.and_then(|candidate| {
        (!should_suppress_heading_candidate_native(
            candidate.joined_text.as_str(),
            avg_line_size,
            page_body_size,
            explicit_heading_level,
            Some(page_index),
        ))
        .then_some(candidate)
    });
    if is_list_block_native(raw_lines) {
        return BlockSemanticsNative {
            kind: BlockKind::List,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }
    if let Some(candidate) = heading_candidate {
        let heading_level = explicit_heading_level.unwrap_or_else(|| {
            resolve_heading_level_native(avg_line_size, page_body_size, profile_heading_sizes)
        });
        let source =
            heading_source_for_explicit(explicit_heading_level, candidate.joined_text.as_str())
                .or(Some("style"));
        return BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(heading_level),
            heading_text: Some(candidate.joined_text),
            heading_line_count: candidate.lines.len(),
            heading_source: source,
        };
    }

    BlockSemanticsNative::default()
}

pub(in crate::pipeline) fn average_positive_line_size(line_sizes: &[f64], fallback: f64) -> f64 {
    let mut first = 0.0f64;
    let mut second = 0.0f64;
    let mut positive_count = 0usize;
    let mut many_sizes: Option<Vec<f64>> = None;

    for &size in line_sizes {
        if !(size.is_finite() && size > 0.0) {
            continue;
        }
        match positive_count {
            0 => first = size,
            1 => second = size,
            2 => {
                many_sizes = Some(vec![first, second, size]);
            }
            _ => {
                if let Some(sizes) = many_sizes.as_mut() {
                    sizes.push(size);
                }
            }
        }
        positive_count += 1;
    }

    match (positive_count, many_sizes) {
        (0, _) => fallback,
        (1, _) => first,
        (2, _) => 0.5 * (first + second),
        (_, Some(sizes)) => median_size(sizes),
        _ => fallback,
    }
}

pub(crate) fn benchmark_classify_block_native(
    text: &str,
    raw_lines: &[String],
    line_sizes: &[f64],
) -> (BlockKind, Option<usize>, usize) {
    let semantics = classify_block_native(BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table: false,
        page_body_size: 11.0,
        profile_body_size: 11.0,
        profile_heading_sizes: &[18.0, 14.0],
        heading_size_ratio: 1.18,
        caps_to_headings: true,
        page_index: 1,
    });
    (
        semantics.kind,
        semantics.heading_level,
        semantics.heading_line_count,
    )
}

pub(in crate::pipeline) fn annotate_table_related_semantics_native(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
) {
    if page.len() != page_semantics.len() {
        return;
    }

    for table_index in 0..page.len() {
        if !block_has_structural_table_native(&page[table_index]) {
            continue;
        }
        set_auxiliary_table_semantics(&mut page_semantics[table_index], BlockKind::Table);

        if table_index > 0 {
            let candidate_index = table_index - 1;
            let candidate = &page[candidate_index];
            if is_table_caption_candidate_native(candidate.text.as_str())
                && blocks_are_near_native(candidate, &page[table_index])
            {
                set_auxiliary_table_semantics(
                    &mut page_semantics[candidate_index],
                    BlockKind::Caption,
                );
            }
        }

        let scan_end = (table_index + 3).min(page.len());
        for candidate_index in (table_index + 1)..scan_end {
            let candidate = &page[candidate_index];
            if block_has_structural_table_native(candidate) {
                break;
            }
            if !blocks_are_near_native(&page[table_index], candidate) {
                continue;
            }
            if is_table_footnote_candidate_native(candidate.text.as_str()) {
                set_auxiliary_table_semantics(
                    &mut page_semantics[candidate_index],
                    BlockKind::Footnote,
                );
            } else if is_table_caption_candidate_native(candidate.text.as_str()) {
                set_auxiliary_table_semantics(
                    &mut page_semantics[candidate_index],
                    BlockKind::Caption,
                );
            }
        }
    }
}

pub(in crate::pipeline) fn block_has_structural_table_native(
    block: &StructuredBlockRecord,
) -> bool {
    block
        .table_grid
        .as_ref()
        .map(|grid| !grid.is_empty())
        .unwrap_or(false)
}

fn set_auxiliary_table_semantics(semantics: &mut BlockSemanticsNative, kind: BlockKind) {
    if kind != BlockKind::Table && semantics.kind == BlockKind::Table {
        return;
    }
    semantics.kind = kind;
    semantics.heading_level = None;
    semantics.heading_text = None;
    semantics.heading_line_count = 0;
    semantics.heading_source = None;
}

fn is_table_caption_candidate_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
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

fn is_table_footnote_candidate_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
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

pub(in crate::pipeline) fn blocks_are_near_native(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
) -> bool {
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
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn every_bullet_glyph_the_extraction_starts_an_item_with_makes_a_list() {
        for glyph in oximd_core::BULLET_GLYPHS {
            assert!(
                is_list_block_native(&lines(&[
                    &format!("{glyph} Solve compatibility problems"),
                    &format!("{glyph} Keep the build reproducible"),
                ])),
                "{glyph:?}"
            );
        }
    }

    #[test]
    fn a_list_item_may_wrap_onto_lines_without_a_marker() {
        assert!(is_list_block_native(&lines(&[
            "• The parser trims each field in most cases, in particular",
            "when reading headers.",
            "• Explicit trimming is needed otherwise.",
        ])));
        assert!(is_list_block_native(&lines(&[
            "2. Run the tests before you push, and fix every",
            "failure you find first.",
        ])));
        assert!(is_list_block_native(&lines(&["a) first", "b) second"])));
        assert!(!is_list_block_native(&lines(&[
            "J. Smith wrote the first version of the",
            "allocator in 1998.",
        ])));
        assert!(!is_list_block_native(&lines(&[
            "The allocator is described below",
            "• as a list of steps",
        ])));
    }

    #[test]
    fn section_numbers_count_their_levels_with_or_without_a_closing_dot() {
        assert_eq!(
            numbered_heading_depth_native("3. Impact on Operations"),
            Some(1)
        );
        assert_eq!(
            numbered_heading_depth_native("3.1 Status of Operations"),
            Some(2)
        );
        assert_eq!(
            numbered_heading_depth_native("3.1. Status of Operations"),
            Some(2)
        );
        assert_eq!(numbered_heading_depth_native("2.4.1. Sampling"), Some(3));
        assert_eq!(numbered_heading_depth_native("3.1.Status"), None);
    }

    fn block(cells: &[&str], bold: bool, gap: f64) -> StructuredBlockRecord {
        let mut x = 72.0;
        let spans: Vec<StructuredSpanRecord> = cells
            .iter()
            .map(|cell| {
                let width = cell.chars().count() as f64 * 5.0;
                let span = StructuredSpanRecord {
                    text: cell.to_string(),
                    size: 10.0,
                    bold,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: Some((x, 100.0, x + width, 110.0)),
                };
                x += width + gap;
                span
            })
            .collect();
        let text = cells.join(" ");
        StructuredBlockRecord {
            index: 0,
            text: text.clone(),
            raw_lines: vec![text.clone()],
            line_sizes: vec![10.0],
            lines: vec![StructuredLineRecord {
                text,
                spans,
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((72.0, 100.0, 400.0, 110.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    fn paragraph() -> BlockSemanticsNative {
        BlockSemanticsNative {
            kind: BlockKind::Paragraph,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        }
    }

    const BODY: &str =
        "The survey asked owners how their operations changed over the year and why.";

    fn promote(pages: Vec<StructuredPageRecord>) -> Vec<Vec<BlockSemanticsNative>> {
        let mut semantics: Vec<Vec<BlockSemanticsNative>> = pages
            .iter()
            .map(|page| page.iter().map(|_| paragraph()).collect())
            .collect();
        let contexts = vec![PageDocumentContextNative::default(); pages.len()];
        promote_standalone_bold_titles_native(&pages, &mut semantics, &contexts);
        semantics
    }

    #[test]
    fn a_bold_line_that_introduces_body_text_becomes_a_title() {
        let page = vec![
            block(&["Status of Business Operations"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        let semantics = promote(vec![page]);
        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("Status of Business Operations")
        );
        assert_eq!(semantics[0][1].kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_short_bold_label_ending_in_a_colon_titles_the_list_below() {
        let pages = vec![vec![
            block(&["Before you start:"], true, 2.0),
            block(&["1. Check the stage and the lamp."], false, 2.0),
            block(&["Operands:"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ]];
        let mut semantics: Vec<Vec<BlockSemanticsNative>> = vec![vec![paragraph(); 5]];
        semantics[0][1].kind = BlockKind::List;
        let contexts = vec![PageDocumentContextNative::default()];
        promote_standalone_bold_titles_native(&pages, &mut semantics, &contexts);
        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("Before you start:")
        );
        assert_eq!(semantics[0][2].kind, BlockKind::Paragraph);
    }

    #[test]
    fn chart_values_and_scattered_labels_are_not_titles() {
        let heading = |text: &str| BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(2),
            heading_text: Some(text.to_string()),
            heading_line_count: 1,
            heading_source: Some("style"),
        };
        let titles = [
            "AutoEncoder 0.735",
            "56% 36%",
            "Strongly Agree",
            "2.1 Diesel and Biodiesel Use",
            "Results for 2023",
            "Chapter 2",
        ];
        let page: Vec<StructuredBlockRecord> = titles
            .iter()
            .map(|title| {
                let gap = if *title == "Strongly Agree" {
                    40.0
                } else {
                    2.0
                };
                block(&title.split(' ').collect::<Vec<_>>(), true, gap)
            })
            .collect();
        let mut semantics = vec![
            titles
                .iter()
                .map(|title| heading(title))
                .collect::<Vec<_>>(),
        ];

        demote_chart_label_headings_native(&[page], &mut semantics);

        let kinds: Vec<BlockKind> = semantics[0]
            .iter()
            .map(|semantics| semantics.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::Paragraph,
                BlockKind::Paragraph,
                BlockKind::Paragraph,
                BlockKind::Heading,
                BlockKind::Heading,
                BlockKind::Heading,
            ]
        );
    }

    #[test]
    fn a_small_line_at_the_foot_of_the_page_is_no_title() {
        let placed = |text: &str, top: f64, size: f64| {
            let mut placed = block(&[text], false, 2.0);
            placed.bbox = Some((72.0, top, 400.0, top + size));
            placed.line_sizes = vec![size];
            for span in &mut placed.lines[0].spans {
                span.size = size;
            }
            placed
        };
        let page = vec![
            placed("Section Title", 60.0, 14.0),
            placed(BODY, 90.0, 10.0),
            placed(BODY, 400.0, 10.0),
            placed(BODY, 740.0, 10.0),
            placed("RUNNING FOOTER", 752.0, 7.0),
        ];
        let heading = || BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(1),
            heading_text: None,
            heading_line_count: 1,
            heading_source: Some("style"),
        };
        let mut semantics = vec![vec![
            heading(),
            paragraph(),
            paragraph(),
            paragraph(),
            heading(),
        ]];

        demote_chart_label_headings_native(&[page], &mut semantics);

        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
        assert_eq!(semantics[0][4].kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_document_without_headings_gets_its_title_line_as_one() {
        let pages = vec![vec![
            block(&["Turnout and Trust"], false, 2.0),
            block(&[BODY], false, 2.0),
            block(&["A Second Short Line"], false, 2.0),
            block(&[BODY], false, 2.0),
        ]];
        let mut semantics = vec![vec![paragraph(); 4]];

        title_a_document_without_headings_native(&pages, &mut semantics);

        let kinds: Vec<BlockKind> = semantics[0]
            .iter()
            .map(|semantics| semantics.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::Heading,
                BlockKind::Paragraph,
                BlockKind::Paragraph,
                BlockKind::Paragraph,
            ]
        );
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("Turnout and Trust")
        );
    }

    #[test]
    fn a_legend_set_smaller_than_the_body_is_no_fallback_title() {
        let sized = |text: &str, size: f64| {
            let mut sized = block(&[text], false, 2.0);
            sized.line_sizes = vec![size];
            for span in &mut sized.lines[0].spans {
                span.size = size;
            }
            sized
        };
        let pages = vec![vec![
            sized("Yes No", 7.0),
            sized(BODY, 10.0),
            sized(BODY, 10.0),
        ]];
        let mut semantics = vec![vec![paragraph(); 3]];

        title_a_document_without_headings_native(&pages, &mut semantics);

        assert!(
            semantics[0]
                .iter()
                .all(|semantics| semantics.kind == BlockKind::Paragraph)
        );
    }

    #[test]
    fn a_line_set_well_above_the_body_titles_a_document_without_headings() {
        let sized = |lines: &[&str], size: f64| {
            let mut sized = block(lines, false, 2.0);
            sized.line_sizes = vec![size; lines.len()];
            for line in &mut sized.lines {
                for span in &mut line.spans {
                    span.size = size;
                }
            }
            sized
        };
        let pages = vec![vec![
            sized(&[BODY], 9.0),
            sized(&["Step 4. Measuring the change in the sample."], 14.0),
            sized(&[BODY, BODY], 9.0),
        ]];
        let mut semantics = vec![vec![paragraph(); 3]];

        title_a_document_without_headings_native(&pages, &mut semantics);

        assert_eq!(semantics[0][1].kind, BlockKind::Heading);
    }

    #[test]
    fn a_document_with_headings_gets_no_extra_title() {
        let pages = vec![vec![
            block(&["Turnout and Trust"], false, 2.0),
            block(&[BODY], false, 2.0),
        ]];
        let mut semantics = vec![vec![paragraph(); 2]];
        semantics[0][1].kind = BlockKind::Heading;

        title_a_document_without_headings_native(&pages, &mut semantics);

        assert_eq!(semantics[0][0].kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_bold_margin_note_inside_a_sentence_stays_a_paragraph() {
        let page = vec![
            block(
                &["This part lists the checks that reveal hidden depen-"],
                false,
                2.0,
            ),
            block(&["Seeing"], true, 2.0),
            block(
                &["dencies in a project, which we later remove."],
                false,
                2.0,
            ),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert_eq!(promote(vec![page])[0][1].kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_bold_label_before_a_lettered_item_is_a_title() {
        let page = vec![
            block(&["Trash"], true, 2.0),
            block(
                &["m. Waste Segregation and Segregated Bins. The office sorts it."],
                false,
                2.0,
            ),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Heading);
    }

    fn listing(lines: &[&str]) -> StructuredBlockRecord {
        let records: Vec<StructuredLineRecord> = lines
            .iter()
            .map(|line| StructuredLineRecord {
                text: line.to_string(),
                spans: (!line.is_empty())
                    .then(|| StructuredSpanRecord {
                        text: line.to_string(),
                        size: 9.0,
                        bold: false,
                        italic: false,
                        is_monospace: true,
                        is_math: false,
                        bbox: Some((72.0, 100.0, 300.0, 109.0)),
                    })
                    .into_iter()
                    .collect(),
                math_kind: None,
                math_tex: None,
            })
            .collect();
        StructuredBlockRecord {
            index: 0,
            text: lines.join(
                "
",
            ),
            raw_lines: lines.iter().map(|line| line.to_string()).collect(),
            line_sizes: vec![9.0; lines.len()],
            lines: records,
            bbox: Some((72.0, 100.0, 300.0, 200.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    #[test]
    fn a_listing_with_blank_lines_stays_one_block() {
        let block = listing(&["void reset(int *n)", "{", "", "    *n = 0;", "}"]);
        let split = split_mixed_code_prose_block_native(&block, true);
        assert_eq!(split.len(), 1);
        assert_eq!(split[0].raw_lines, block.raw_lines);
    }

    #[test]
    fn a_plain_word_line_in_the_listing_font_stays_with_the_listing() {
        let block = listing(&["static void", "reset(int *n)", "{", "    *n = 0;", "}"]);
        assert_eq!(split_mixed_code_prose_block_native(&block, false).len(), 1);
    }

    #[test]
    fn a_bold_table_header_row_stays_a_paragraph() {
        let page = vec![
            block(&["Type", "Description", "Values"], true, 60.0),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Paragraph);
    }

    #[test]
    fn numbered_bold_lines_are_titles_even_one_paragraph_apart() {
        let page = vec![
            block(&["01 - Find Your Sources"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["02 - Prepare the Content"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["III. Review the Draft"], true, 2.0),
            block(&[BODY], false, 2.0),
        ];
        let semantics = promote(vec![page]);
        assert!(
            semantics[0]
                .iter()
                .step_by(2)
                .all(|semantics| semantics.kind == BlockKind::Heading)
        );
    }

    #[test]
    fn an_index_entry_ending_in_its_page_number_is_not_a_heading() {
        for entry in [".ASP.NET Core, 286", "WORM, 535", "IBM OS/360, 915-917"] {
            assert!(
                should_suppress_heading_candidate_native(entry, 9.0, 9.0, None, None),
                "{entry}"
            );
        }
        assert!(!should_suppress_heading_candidate_native(
            "Designing Reusable Classes",
            12.0,
            9.0,
            None,
            None
        ));
    }

    #[test]
    fn a_fragment_of_math_letters_is_not_a_heading_in_any_alphabet() {
        for fragment in ["E P", "E ℙ", "𝔼 ℙ", "𝒜 b", "-1 T T", "T −1 T"] {
            assert!(
                should_suppress_heading_candidate_native(fragment, 12.0, 9.0, None, None),
                "{fragment}"
            );
        }
    }

    #[test]
    fn a_lone_roman_numbered_bold_line_read_as_a_list_is_a_title() {
        let pages = vec![vec![
            block(&["I. Introduction"], true, 2.0),
            block(&[BODY], false, 2.0),
        ]];
        let mut semantics: Vec<Vec<BlockSemanticsNative>> = vec![vec![paragraph(), paragraph()]];
        semantics[0][0].kind = BlockKind::List;
        let contexts = vec![PageDocumentContextNative::default()];
        promote_standalone_bold_titles_native(&pages, &mut semantics, &contexts);
        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("I. Introduction")
        );
    }

    #[test]
    fn bold_lines_as_the_ordinary_texture_are_not_titles() {
        let page = vec![
            block(&["First Term Here"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["Second Term Here"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["Third Term Here"], true, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert!(
            promote(vec![page])
                .iter()
                .flatten()
                .all(|semantics| semantics.kind == BlockKind::Paragraph)
        );
    }
}
