use std::collections::{HashMap, HashSet};

use oximd_core::{BlockKind, StructuredBlockRecord, StructuredPageRecord, is_bullet_glyph};
use oximd_pdf::PdfOutlineEntry;

use super::block_semantics::{BlockSemanticsNative, compact_heading_signal_text_native};

const MIN_TITLE_KEY_CHARS: usize = 4;
const MAX_TITLE_LINES: usize = 3;
const MAX_LABEL_WORDS: usize = 3;

fn heading_key(text: &str) -> String {
    compact_heading_signal_text_native(text)
}

fn title_keys(title: &str) -> Vec<String> {
    let mut keys = vec![heading_key(title)];
    let label_end = [". ", ": "].iter().filter_map(|sep| title.find(sep)).min();
    if let Some(end) = label_end {
        let label: Vec<&str> = title[..end].split_whitespace().collect();
        if label.len() <= MAX_LABEL_WORDS && label.last().is_some_and(|word| is_ordinal(word)) {
            keys.push(heading_key(&title[end + 2..]));
        }
    }
    if let Some((number, rest)) = title.trim_start().split_once(' ') {
        let number = number.trim_end_matches(['.', ':']);
        if number.starts_with(|ch: char| ch.is_ascii_digit()) && is_ordinal(number) {
            keys.push(heading_key(rest));
        }
    }
    keys.retain(|key| key.chars().count() >= MIN_TITLE_KEY_CHARS);
    keys.dedup();
    keys
}

fn is_ordinal(word: &str) -> bool {
    let digits = word.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && word.starts_with(|ch: char| ch.is_ascii_digit());
    let roman = word.chars().all(|ch| "IVXLC".contains(ch));
    let letter = word.len() == 1 && word.chars().all(|ch| ch.is_ascii_uppercase());
    digits || roman || letter
}

pub(super) fn split_blocks_at_outline_titles(
    pages: &mut [StructuredPageRecord],
    outline: &[PdfOutlineEntry],
) -> usize {
    let mut split = 0;
    for entry in outline {
        let Some(page) = entry
            .page
            .and_then(|page| page.checked_sub(1))
            .and_then(|index| pages.get_mut(index))
        else {
            continue;
        };
        let keys = title_keys(&entry.title);
        if keys.is_empty()
            || page
                .iter()
                .any(|block| keys.contains(&heading_key(&block.text)))
        {
            continue;
        }
        let Some((position, title_lines)) = page
            .iter()
            .enumerate()
            .find_map(|(position, block)| leading_title_lines(block, &keys).map(|n| (position, n)))
        else {
            continue;
        };
        let body = page.remove(position);
        let (title, body) = split_block_lines(body, title_lines);
        page.insert(position, body);
        page.insert(position, title);
        for (index, block) in page.iter_mut().enumerate() {
            block.index = index;
        }
        split += 1;
    }
    split
}

fn leading_title_lines(block: &StructuredBlockRecord, keys: &[String]) -> Option<usize> {
    let line_count = block.raw_lines.len();
    let parallel = |len: usize| len == line_count || len == 0;
    if block.table_grid.is_some()
        || line_count < 2
        || !parallel(block.lines.len())
        || !parallel(block.line_sizes.len())
    {
        return None;
    }
    let mut joined = String::new();
    for (count, line) in block
        .raw_lines
        .iter()
        .take(MAX_TITLE_LINES.min(line_count - 1))
        .enumerate()
    {
        joined.push_str(&heading_key(line));
        if keys.contains(&joined) {
            return Some(count + 1);
        }
        if !keys.iter().any(|key| key.starts_with(joined.as_str())) {
            return None;
        }
    }
    None
}

fn split_block_lines(
    mut body: StructuredBlockRecord,
    at: usize,
) -> (StructuredBlockRecord, StructuredBlockRecord) {
    let drain = |items: usize| at.min(items);
    let raw_lines: Vec<String> = body.raw_lines.drain(..at).collect();
    let line_sizes = body
        .line_sizes
        .drain(..drain(body.line_sizes.len()))
        .collect();
    let lines = body.lines.drain(..drain(body.lines.len())).collect();
    let mut title = StructuredBlockRecord {
        index: body.index,
        text: raw_lines.join(
            "
",
        ),
        raw_lines,
        line_sizes,
        lines,
        bbox: body.bbox,
        ..Default::default()
    };
    body.text = body.raw_lines.join(
        "
",
    );
    title.bbox = lines_bbox(&title).or(title.bbox);
    body.bbox = lines_bbox(&body).or(body.bbox);
    (title, body)
}

fn lines_bbox(block: &StructuredBlockRecord) -> Option<(f64, f64, f64, f64)> {
    block
        .lines
        .iter()
        .flat_map(|line| line.spans.iter().filter_map(|span| span.bbox))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

fn demote(semantics: &mut BlockSemanticsNative) {
    *semantics = BlockSemanticsNative::default();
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
        let keys = title_keys(&entry.title);
        if keys.is_empty() {
            continue;
        }
        for (block, block_semantics) in blocks.iter().zip(semantics.iter_mut()) {
            let list_item = block.text.trim_start().starts_with(is_bullet_glyph);
            if list_item || !keys.contains(&heading_key(&block.text)) {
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

pub(super) fn push_section(stack: &mut Vec<(usize, String)>, level: usize, title: String) {
    let level = level.clamp(1, 6);
    while stack
        .last()
        .is_some_and(|(current_level, _)| *current_level >= level)
    {
        stack.pop();
    }
    stack.push((level, title));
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

    #[test]
    fn a_list_item_that_repeats_a_bookmarked_title_is_not_the_heading() {
        let pages = vec![vec![
            block("\u{2022} Fork-join parallelism"),
            block("\u{2022} Channels"),
            block("Fork-Join Parallelism"),
        ]];
        let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
        let outline = [entry("Fork-Join Parallelism", 2)];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        let kinds: Vec<BlockKind> = semantics[0]
            .iter()
            .map(|semantics| semantics.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                BlockKind::Paragraph,
                BlockKind::Paragraph,
                BlockKind::Heading
            ]
        );
    }

    fn entry(title: &str, level: usize) -> PdfOutlineEntry {
        PdfOutlineEntry {
            title: title.to_string(),
            level,
            page: Some(1),
        }
    }

    #[test]
    fn a_bookmarked_title_on_the_first_lines_of_a_block_becomes_its_own_block() {
        let mut pages = vec![vec![
            block("Some body text."),
            block(
                "Working with Widgets
Written by A. Author
The body goes on here.",
            ),
        ]];
        let outline = [entry("Chapter 2. Working with Widgets", 1)];

        assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
        let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Some body text.",
                "Working with Widgets",
                "Written by A. Author
The body goes on here."
            ]
        );
        assert_eq!(
            pages[0].iter().map(|block| block.index).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    #[test]
    fn a_title_split_over_two_lines_is_kept_together() {
        let mut pages = vec![vec![block(
            "Moving Data Between
Two Stores
First sentence.",
        )]];
        let outline = [entry("12.4 Moving Data Between Two Stores", 2)];

        assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
        assert_eq!(
            pages[0][0].text,
            "Moving Data Between
Two Stores"
        );
        assert_eq!(pages[0][1].text, "First sentence.");
    }

    #[test]
    fn a_title_that_only_appears_inside_a_block_does_not_split_it() {
        let original = "We now turn to
Working with Widgets
in detail.";
        let mut pages = vec![vec![block(original)]];
        let outline = [entry("Working with Widgets", 1)];

        assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 0);
        assert_eq!(pages[0].len(), 1);
        assert_eq!(pages[0][0].text, original);
    }

    #[test]
    fn a_long_lead_before_a_colon_is_part_of_the_title() {
        assert_eq!(
            title_keys("Chapter 6: Testing"),
            ["chapter6testing", "testing"]
        );
        assert_eq!(
            title_keys("2: Fundamental Concepts"),
            ["2fundamentalconcepts", "fundamentalconcepts"]
        );
        assert_eq!(
            title_keys("Appendix A. Support Scripts"),
            ["appendixasupportscripts", "supportscripts"]
        );
        assert_eq!(
            title_keys("6.8 Performing a Nonlocal Goto: setjmp()"),
            [
                "68performinganonlocalgotosetjmp",
                "performinganonlocalgotosetjmp"
            ]
        );
    }
}
