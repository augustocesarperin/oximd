use std::collections::{HashMap, HashSet};

use oximd_core::{BlockKind, StructuredBlockRecord};
use oximd_pdf::PdfOutlineEntry;

use super::block_semantics::{BlockSemanticsNative, compact_heading_signal_text_native};

fn heading_key(text: &str) -> String {
    compact_heading_signal_text_native(text)
}

fn demote(semantics: &mut BlockSemanticsNative) {
    semantics.kind = BlockKind::Paragraph;
    semantics.heading_level = None;
    semantics.heading_text = None;
    semantics.heading_line_count = 0;
    semantics.heading_source = None;
}

pub(super) fn apply_pdf_outline_heading_levels(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
    outline: &[PdfOutlineEntry],
) -> usize {
    let mut applied = 0;
    for entry in outline {
        let Some(page_index) = entry.page.and_then(|page| page.checked_sub(1)) else {
            continue;
        };
        let (Some(blocks), Some(semantics)) = (
            pages.get(page_index),
            all_page_semantics.get_mut(page_index),
        ) else {
            continue;
        };
        let key = heading_key(&entry.title);
        if key.is_empty() {
            continue;
        }
        for (block, block_semantics) in blocks.iter().zip(semantics.iter_mut()) {
            if heading_key(&block.text) != key {
                continue;
            }
            block_semantics.kind = BlockKind::Heading;
            block_semantics.heading_level = Some(entry.level.clamp(1, 6));
            block_semantics.heading_text =
                Some(block.text.split_whitespace().collect::<Vec<_>>().join(" "));
            block_semantics.heading_line_count = block.raw_lines.len().max(1);
            block_semantics.heading_source = Some("outline");
            applied += 1;
            break;
        }
    }
    applied
}

pub(super) fn late_demote_unanchored_prose_headings(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
    page_body_sizes: &[f64],
) -> usize {
    let mut demoted = 0;
    for (page_index, (blocks, semantics)) in
        pages.iter().zip(all_page_semantics.iter_mut()).enumerate()
    {
        let Some(body_size) = page_body_sizes.get(page_index).copied() else {
            continue;
        };
        if !body_size.is_finite() || body_size <= 0.0 {
            continue;
        }
        for (block, block_semantics) in blocks.iter().zip(semantics.iter_mut()) {
            if block_semantics.kind != BlockKind::Heading
                || block_semantics.heading_source != Some("style")
            {
                continue;
            }
            let longest_line = block
                .raw_lines
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(0);
            let measured_size = block
                .line_sizes
                .iter()
                .copied()
                .filter(|size| size.is_finite())
                .fold(0.0_f64, f64::max);
            if measured_size <= body_size * 1.05
                && (longest_line > 140 || block_semantics.heading_line_count > 3)
            {
                demote(block_semantics);
                demoted += 1;
            }
        }
    }
    demoted
}

pub(super) fn late_demote_numbering_covered_by_bookmarks(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) -> usize {
    let mut demoted = 0;
    for (blocks, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let anchored: HashSet<String> = semantics
            .iter()
            .filter(|item| item.heading_source == Some("outline"))
            .filter_map(|item| item.heading_text.as_deref().map(heading_key))
            .collect();
        if anchored.is_empty() {
            continue;
        }
        for (block, item) in blocks.iter().zip(semantics.iter_mut()) {
            if item.kind == BlockKind::Heading
                && item.heading_source == Some("numbering")
                && anchored.contains(&heading_key(&block.text))
            {
                demote(item);
                demoted += 1;
            }
        }
    }
    demoted
}

pub(super) fn late_demote_furniture_style_headings(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) -> usize {
    let mut occurrences: HashMap<String, HashSet<usize>> = HashMap::new();
    for (page_index, (blocks, semantics)) in pages.iter().zip(all_page_semantics.iter()).enumerate()
    {
        for (block, item) in blocks.iter().zip(semantics.iter()) {
            if item.kind == BlockKind::Heading
                && item.heading_source == Some("style")
                && block
                    .bbox
                    .is_some_and(|(_, y0, _, _)| (0.0..=72.0).contains(&y0))
            {
                occurrences
                    .entry(heading_key(&block.text))
                    .or_default()
                    .insert(page_index);
            }
        }
    }
    let mut demoted = 0;
    for (blocks, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        for (block, item) in blocks.iter().zip(semantics.iter_mut()) {
            if item.kind == BlockKind::Heading
                && item.heading_source == Some("style")
                && block
                    .bbox
                    .is_some_and(|(_, y0, _, _)| (0.0..=72.0).contains(&y0))
                && occurrences
                    .get(&heading_key(&block.text))
                    .is_some_and(|pages| pages.len() >= 3)
            {
                demote(item);
                demoted += 1;
            }
        }
    }
    demoted
}

pub(super) fn push_numbered_aware_section(
    stack: &mut Vec<(usize, String, Option<String>)>,
    level: usize,
    title: String,
    _outline: &[PdfOutlineEntry],
) {
    let level = level.clamp(1, 6);
    while stack
        .last()
        .is_some_and(|(current_level, _, _)| *current_level >= level)
    {
        stack.pop();
    }
    stack.push((level, title, None));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: text.to_string(),
            raw_lines: text.lines().map(str::to_string).collect(),
            line_sizes: vec![10.0; text.lines().count()],
            lines: Vec::new(),
            bbox: None,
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

    #[test]
    fn bookmarks_set_the_level_but_the_page_keeps_its_wording() {
        let pages = vec![vec![
            block("Some body text."),
            block(
                "6.8 Performing a Nonlocal Goto:
setjmp() and longjmp()",
            ),
        ]];
        let mut semantics = vec![vec![paragraph(), paragraph()]];
        let outline = [PdfOutlineEntry {
            title: "6.8 Performing a Nonlocal Goto: setjmp() and long jmp()".to_string(),
            level: 2,
            page: Some(1),
        }];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        let heading = &semantics[0][1];
        assert_eq!(heading.kind, BlockKind::Heading);
        assert_eq!(heading.heading_level, Some(2));
        assert_eq!(
            heading.heading_text.as_deref(),
            Some("6.8 Performing a Nonlocal Goto: setjmp() and longjmp()")
        );
        assert_eq!(semantics[0][0].kind, BlockKind::Paragraph);
    }
}
