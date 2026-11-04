use std::collections::{HashMap, HashSet};

use oximd_core::{
    BlockKind, StructuredBlockRecord, StructuredPageRecord, bbox_union, is_bullet_glyph,
};
use oximd_pdf::PdfOutlineEntry;

use super::block_semantics::{BlockSemantics, compact_heading_signal_text};

const MIN_TITLE_KEY_CHARS: usize = 4;
const MAX_TITLE_LINES: usize = 3;
const MAX_LABEL_WORDS: usize = 3;

fn heading_key(text: &str) -> String {
    compact_heading_signal_text(text)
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
    let words: Vec<&str> = title.split_whitespace().collect();
    if let [label, number, rest @ ..] = words.as_slice() {
        if !rest.is_empty() && label.chars().all(char::is_alphabetic) && is_ordinal(number) {
            keys.push(heading_key(&rest.join(" ")));
        }
    }
    keys.retain(|key| key.chars().count() >= MIN_TITLE_KEY_CHARS);
    keys.dedup();
    keys
}

fn largest_line(block: &StructuredBlockRecord) -> f64 {
    block.line_sizes.iter().copied().fold(0.0, f64::max)
}

fn is_ordinal(word: &str) -> bool {
    let digits = word.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && word.starts_with(|ch: char| ch.is_ascii_digit());
    let roman = word.chars().all(|ch| "IVXLC".contains(ch));
    let letter = word.len() == 1 && word.chars().all(|ch| ch.is_ascii_uppercase());
    digits || roman || letter
}

pub(super) fn join_labels_to_outline_titles(
    pages: &mut [StructuredPageRecord],
    outline: &[PdfOutlineEntry],
) -> usize {
    let mut joined = 0;
    for entry in outline {
        let Some(page) = entry
            .page
            .and_then(|page| page.checked_sub(1))
            .and_then(|index| pages.get_mut(index))
        else {
            continue;
        };
        if join_wrapped_title(page, &entry.title) {
            joined += 1;
            continue;
        }
        let Some((label, separator)) = label_of_title(&entry.title) else {
            joined += usize::from(join_chapter_label(page, &entry.title));
            continue;
        };
        let label_key = heading_key(label);
        let whole = heading_key(&entry.title);
        let Some(title_key) = whole.strip_prefix(&label_key).filter(|key| !key.is_empty()) else {
            continue;
        };
        let Some(at) = page.windows(2).position(|pair| {
            pair.iter().all(may_be_part_of_a_title)
                && heading_key(&pair[0].text) == label_key
                && heading_key(&pair[1].text) == title_key
        }) else {
            continue;
        };
        let title = page.remove(at + 1);
        append_title(&mut page[at], title, separator);
        renumber(page);
        joined += 1;
    }
    joined
}

/// Join stacked lines only when the bookmark confirms the entire printed
/// string, punctuation included. A matching prefix in another column is not enough.
fn join_wrapped_title(page: &mut StructuredPageRecord, title: &str) -> bool {
    let compact = |s: &str| s.split_whitespace().collect::<String>();
    let key = compact(title);
    if key.chars().count() < MIN_TITLE_KEY_CHARS {
        return false;
    }
    for at in 0..page.len().saturating_sub(1) {
        let first = &page[at];
        let size = largest_line(first);
        if !may_be_part_of_a_title(first) || size <= 0. || first.bbox.is_none() {
            continue;
        }
        let mut printed = compact(&first.text);
        if printed.is_empty() || printed.len() >= key.len() || !key.starts_with(&printed) {
            continue;
        }
        let mut lines = first.raw_lines.len();
        for next in at + 1..(at + MAX_TITLE_LINES).min(page.len()) {
            let part = &page[next];
            lines += part.raw_lines.len();
            let (Some(a), Some(b)) = (page[next - 1].bbox, part.bbox) else {
                break;
            };
            if lines > MAX_TITLE_LINES
                || !may_be_part_of_a_title(part)
                || (largest_line(part) - size).abs() > size * 0.1
                || b.0 >= a.2
                || b.2 <= a.0
                || b.1 <= a.1
                || b.1 - a.3 > size
            {
                break;
            }
            printed.extend(part.text.split_whitespace());
            if printed == key {
                for _ in at..next {
                    let following = page.remove(at + 1);
                    append_title(&mut page[at], following, "");
                }
                renumber(page);
                return true;
            }
            if !key.starts_with(&printed) {
                break;
            }
        }
    }
    false
}

fn join_chapter_label(page: &mut StructuredPageRecord, title: &str) -> bool {
    let title_key = heading_key(title);
    if title_key.chars().count() < MIN_TITLE_KEY_CHARS {
        return false;
    }
    let Some(at) = page.windows(2).position(|pair| {
        pair.iter().all(may_be_part_of_a_title)
            && is_chapter_label(&pair[0].text)
            && heading_key(&pair[1].text) == title_key
    }) else {
        return false;
    };
    let title = page.remove(at + 1);
    let separator = if page[at].text.trim_end().ends_with(['.', ':']) {
        ""
    } else {
        ":"
    };
    append_title(&mut page[at], title, separator);
    renumber(page);
    true
}

fn is_chapter_label(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    (2..=MAX_LABEL_WORDS).contains(&words.len())
        && !text.contains(',')
        && words[0].starts_with(char::is_uppercase)
        && words[0].chars().all(char::is_alphabetic)
        && words
            .last()
            .is_some_and(|word| is_ordinal(word.trim_end_matches(['.', ':'])))
}

fn renumber(page: &mut StructuredPageRecord) {
    for (index, block) in page.iter_mut().enumerate() {
        block.index = index;
    }
}

fn label_of_title(title: &str) -> Option<(&str, &str)> {
    let title = title.trim();
    let is_label = |label: &str| {
        let words: Vec<&str> = label.split_whitespace().collect();
        words.len() <= MAX_LABEL_WORDS && words.last().is_some_and(|word| is_ordinal(word))
    };
    let punctuated = [". ", ": "]
        .iter()
        .filter_map(|separator| title.find(separator))
        .min()
        .map(|end| (&title[..end], &title[end..=end]));
    let spaced = title
        .match_indices(char::is_whitespace)
        .nth(1)
        .map(|(end, _)| (&title[..end], ""));
    [punctuated, spaced]
        .into_iter()
        .flatten()
        .find(|(label, _)| is_label(label))
}

fn may_be_part_of_a_title(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none()
        && block.semantic_role.is_none()
        && block.raw_lines.len() <= MAX_TITLE_LINES
}

fn append_title(label: &mut StructuredBlockRecord, title: StructuredBlockRecord, separator: &str) {
    if !label.text.trim_end().ends_with(separator) {
        if let Some(line) = label.raw_lines.last_mut() {
            line.push_str(separator);
        }
        if let Some(line) = label.lines.last_mut() {
            line.text.push_str(separator);
            if let Some(span) = line.spans.last_mut() {
                span.text.push_str(separator);
            }
        }
    }
    label.raw_lines.extend(title.raw_lines);
    label.line_sizes.extend(title.line_sizes);
    label.lines.extend(title.lines);
    label.text = label.raw_lines.join("\n");
    label.bbox = label.bbox.into_iter().chain(title.bbox).reduce(bbox_union);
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
        let Some((position, title_lines)) = keys.iter().find_map(|key| {
            page.iter().enumerate().find_map(|(position, block)| {
                leading_title_lines(block, std::slice::from_ref(key)).map(|n| (position, n))
            })
        }) else {
            continue;
        };
        let body = page[position].split_off_lines(title_lines);
        page.insert(position + 1, body);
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

fn demote(semantics: &mut BlockSemantics) {
    *semantics = BlockSemantics::default();
}

pub(super) fn apply_pdf_outline_heading_levels(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemantics>],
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
        let block_keys: Vec<Vec<String>> = blocks.iter().map(block_title_keys).collect();
        let is_furniture =
            |block: &StructuredBlockRecord| block.semantic_role.as_deref() == Some("furniture");
        let find = |furniture_ok: bool| {
            keys.iter().find_map(|key| {
                blocks
                    .iter()
                    .zip(&block_keys)
                    .enumerate()
                    .filter(|(_, (block, block_key))| {
                        block_key.contains(key) && (furniture_ok || !is_furniture(block))
                    })
                    .max_by(|(a, (block_a, _)), (b, (block_b, _))| {
                        largest_line(block_a)
                            .total_cmp(&largest_line(block_b))
                            .then(b.cmp(a))
                    })
                    .map(|(at, _)| at)
            })
        };
        let Some(at) = find(false).or_else(|| find(true)) else {
            continue;
        };
        let (Some(block), Some(block_semantics)) = (blocks.get(at), semantics.get_mut(at)) else {
            continue;
        };
        block_semantics.kind = BlockKind::Heading;
        block_semantics.heading_level = Some(entry.level.clamp(1, 6));
        block_semantics.heading_text = Some(printed_title(&block.text, &entry.title));
        block_semantics.heading_line_count = block.raw_lines.len().max(1);
        block_semantics.heading_source = Some("outline");
        applied += 1;
    }
    applied
}

/// Accept missing spaces from a bookmark only if every printed character and
/// existing word boundary survives, and the bookmark is not letter-spaced.
fn printed_title(text: &str, bookmark: &str) -> String {
    let printed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = bookmark.split_whitespace().collect::<Vec<_>>();
    if words.len() <= printed.split_whitespace().count()
        || words
            .windows(2)
            .any(|pair| pair.iter().all(|word| word.chars().count() == 1))
    {
        return printed;
    }
    let mut proposed = words.iter();
    for token in printed.split_whitespace() {
        let mut rest = token;
        while !rest.is_empty() {
            let Some(after) = proposed.next().and_then(|word| rest.strip_prefix(word)) else {
                return printed;
            };
            if !after.is_empty() && !token.chars().all(char::is_alphabetic) {
                return printed;
            }
            rest = after;
        }
    }
    if proposed.next().is_none() {
        words.join(" ")
    } else {
        printed
    }
}

fn block_title_keys(block: &StructuredBlockRecord) -> Vec<String> {
    if block.text.trim_start().starts_with(is_bullet_glyph) {
        return Vec::new();
    }
    let mut keys = vec![heading_key(&block.text)];
    if let [label, rest @ ..] = block.raw_lines.as_slice() {
        if !rest.is_empty() && is_chapter_label(label) {
            keys.push(heading_key(&rest.join(" ")));
        }
    }
    keys
}

pub(super) fn late_demote_unanchored_prose_headings(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemantics>],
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
    all_page_semantics: &mut [Vec<BlockSemantics>],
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
    all_page_semantics: &mut [Vec<BlockSemantics>],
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

    fn paragraph() -> BlockSemantics {
        BlockSemantics::of_kind(BlockKind::Paragraph)
    }

    #[test]
    fn a_bookmark_can_confirm_a_title_wrapped_across_blocks() {
        let mut first = block("3.2 Bounds for the");
        first.bbox = Some((20., 50., 175., 60.));
        let mut second = block("Next Iteration");
        second.bbox = Some((40., 62., 155., 72.));
        let mut pages = vec![vec![
            first.clone(),
            second.clone(),
            block("We now show why."),
        ]];
        let outline = [entry("3.2 Bounds for the Next Iteration", 2)];
        assert_eq!(join_labels_to_outline_titles(&mut pages, &outline), 1);
        assert_eq!(pages[0].len(), 2);
        assert_eq!(pages[0][0].bbox, Some((20., 50., 175., 72.)));
        let mut semantics = vec![vec![paragraph(), paragraph()]];
        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("3.2 Bounds for the Next Iteration")
        );

        second.bbox = Some((220., 50., 335., 60.));
        assert_eq!(
            join_labels_to_outline_titles(&mut [vec![first.clone(), second.clone()]], &outline),
            0
        );
        second.bbox = Some((40., 62., 155., 72.));
        second.semantic_role = Some("code".into());
        assert_eq!(
            join_labels_to_outline_titles(&mut [vec![first, second]], &outline),
            0
        );
    }

    #[test]
    fn a_matching_bookmark_can_restore_missing_word_boundaries_only() {
        for (printed, bookmark, expected) in [
            (
                "1.2 Nameof the File",
                "1.2 Name of\u{a0}the File",
                "1.2 Name of the File",
            ),
            (
                "1.2 Name of the File",
                "1.2 Nameof the File",
                "1.2 Name of the File",
            ),
            ("2.2 Re-entry", "2.2 Re Entry", "2.2 Re-entry"),
            ("2.3 Use HTTP", "2.3 Use H T T P", "2.3 Use HTTP"),
        ] {
            let pages = vec![vec![block(printed)]];
            let mut kinds = vec![vec![paragraph()]];
            let n = apply_pdf_outline_heading_levels(&pages, &mut kinds, &[entry(bookmark, 2)]);
            assert_eq!(n, 1);
            assert_eq!(kinds[0][0].heading_text.as_deref(), Some(expected));
        }
    }

    #[test]
    fn a_label_printed_beside_its_title_joins_it_when_the_bookmark_names_both() {
        let mut label = block("Topic 2");
        label.line_sizes = vec![9.0];
        let mut pages = vec![vec![
            block("The first topic ends here."),
            label,
            block("The Page That Lost Its Header"),
            block("One of the habits of a careful reader is checking each page."),
        ]];
        let outline = [entry("Topic 2. The Page That Lost Its Header", 2)];

        assert_eq!(join_labels_to_outline_titles(&mut pages, &outline), 1);

        let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "The first topic ends here.",
                "Topic 2.\nThe Page That Lost Its Header",
                "One of the habits of a careful reader is checking each page.",
            ]
        );
        assert_eq!(pages[0][1].raw_lines.len(), 2);
        assert_eq!(pages[0][1].line_sizes, [9.0, 10.0]);
        let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert_eq!(
            semantics[0][1].heading_text.as_deref(),
            Some("Topic 2. The Page That Lost Its Header")
        );
    }

    #[test]
    fn a_chapter_label_above_a_title_bookmarked_without_it_joins_the_title() {
        let mut pages = vec![vec![
            block("Chapter 2"),
            block("Pages, blocks and\nlines"),
            block("One of the first things a converter does is read the page."),
        ]];
        let outline = [entry("Pages, blocks and lines", 1)];

        assert_eq!(join_labels_to_outline_titles(&mut pages, &outline), 1);

        assert_eq!(pages[0][0].text, "Chapter 2:\nPages, blocks and\nlines");
        let mut semantics = vec![vec![paragraph(), paragraph()]];
        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("Chapter 2: Pages, blocks and lines")
        );
    }

    #[test]
    fn a_section_number_or_an_index_entry_above_a_bookmarked_title_is_no_chapter_label() {
        for (label, title) in [
            ("2.1", "Reading the page"),
            ("listed methods, 290", "C"),
            ("Index entries 12", "C"),
        ] {
            let blocks = || vec![vec![block(label), block(title)]];
            let mut pages = blocks();

            assert_eq!(
                join_labels_to_outline_titles(&mut pages, &[entry(title, 2)]),
                0
            );
            assert_eq!(pages, blocks());
        }
    }

    #[test]
    fn a_line_above_a_title_that_is_not_its_label_stays_apart() {
        let blocks = || {
            vec![vec![
                block("Case Study"),
                block("Reading with Care"),
                block("Chapter 3"),
                block("Pages and Columns"),
            ]]
        };
        for title in ["Reading with Care", "Chapter 2: Pages and Columns"] {
            let mut pages = blocks();

            assert_eq!(
                join_labels_to_outline_titles(&mut pages, &[entry(title, 2)]),
                0
            );
            assert_eq!(pages, blocks());
        }
    }

    #[test]
    fn bookmarks_set_the_level_but_the_page_keeps_its_wording() {
        let pages = vec![vec![
            block("Some body text."),
            block(
                "6.8 Reading a Nested Table:
rows() and cells()",
            ),
        ]];
        let mut semantics = vec![vec![paragraph(), paragraph()]];
        let outline = [PdfOutlineEntry {
            title: "6.8 Reading a Nested Table: rows() and ce lls()".to_string(),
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
            Some("6.8 Reading a Nested Table: rows() and cells()")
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
    fn a_bookmark_names_the_heading_and_not_the_running_head_above_it() {
        let mut running_head = block("Case Study");
        running_head.semantic_role = Some("furniture".to_string());
        let pages = vec![vec![
            running_head,
            block("The aim of a page layout."),
            block("Case Study"),
        ]];
        let mut furniture = paragraph();
        furniture.kind = BlockKind::Furniture;
        let mut semantics = vec![vec![furniture, paragraph(), paragraph()]];
        let outline = [entry("Case Study", 2)];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert!(semantics[0][0].kind == BlockKind::Furniture);
        assert!(semantics[0][2].kind == BlockKind::Heading);
        assert_eq!(semantics[0][2].heading_level, Some(2));
    }

    #[test]
    fn a_bookmark_with_a_chapter_label_names_the_title_without_the_label() {
        let pages = vec![vec![
            block("What Is Layout and Structure?"),
            block("There is a lot of doubt about what layout means."),
        ]];
        let mut semantics = vec![vec![paragraph(), paragraph()]];
        let outline = [entry("Chapter 1 What Is Layout and Structure?", 2)];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert_eq!(semantics[0][0].heading_level, Some(2));
    }

    #[test]
    fn a_bookmark_prefers_its_whole_title_to_the_title_without_a_label() {
        let pages = vec![vec![block("Changes"), block("Version 2 Changes")]];
        let mut semantics = vec![vec![paragraph(), paragraph()]];
        let outline = [entry("Version 2 Changes", 2)];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert!(semantics[0][0].kind == BlockKind::Paragraph);
        assert_eq!(semantics[0][1].heading_level, Some(2));
    }

    #[test]
    fn a_bookmark_names_the_largest_block_that_carries_its_title() {
        let mut tab = block("Reading with Care");
        tab.line_sizes = vec![8.0];
        let mut title = block("Reading with Care");
        title.line_sizes = vec![26.0];
        let pages = vec![vec![tab, title, block("A page can be read in two ways.")]];
        let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
        let outline = [entry("Chapter 2 Reading with Care", 2)];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert!(semantics[0][0].kind == BlockKind::Paragraph);
        assert_eq!(semantics[0][1].heading_level, Some(2));
    }

    #[test]
    fn a_bookmarked_heading_taken_for_a_running_head_is_still_the_heading() {
        let mut heading = block("Conclusion");
        heading.semantic_role = Some("furniture".to_string());
        let pages = vec![vec![heading, block("A good layout leaves room to grow.")]];
        let mut furniture = paragraph();
        furniture.kind = BlockKind::Furniture;
        let mut semantics = vec![vec![furniture, paragraph()]];
        let outline = [entry("Conclusion", 2)];

        assert_eq!(
            apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
            1
        );
        assert!(semantics[0][0].kind == BlockKind::Heading);
        assert_eq!(semantics[0][0].heading_level, Some(2));
    }

    #[test]
    fn a_block_led_by_the_whole_bookmarked_title_is_split_before_one_led_by_part_of_it() {
        let mut pages = vec![vec![
            block("Changes\nThe first change is small."),
            block("Version 2 Changes\nThe second release changed more."),
        ]];
        let outline = [entry("Version 2 Changes", 1)];

        assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
        let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Changes\nThe first change is small.",
                "Version 2 Changes",
                "The second release changed more."
            ]
        );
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
    fn a_title_with_letters_of_a_math_alphabet_matches_its_plain_bookmark() {
        let mut pages = vec![vec![block(
            "3. Graded modules over ℂ[z1, . . . , zm]
Let θ ∈ ℳ(ℰ, ℰ∗) be a multiplier for Hilbert spaces.",
        )]];
        let outline = [entry("3. Graded modules over C[z1, …, zm]", 1)];

        assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
        assert_eq!(pages[0][0].text, "3. Graded modules over ℂ[z1, . . . , zm]");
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
            title_keys("6.8 Reading a Nested Table: rows()"),
            ["68readinganestedtablerows", "readinganestedtablerows"]
        );
    }
}
