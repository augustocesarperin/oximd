use std::collections::{HashMap, HashSet};

use oximd_core::{
    BlockKind, BlockRole, HeadingSource, StructuredBlockRecord, StructuredPageRecord, bbox_union,
    is_bullet_glyph, number_blocks,
};
use oximd_pdf::PdfOutlineEntry;

use super::block_semantics::BlockSemantics;
use super::block_semantics::headings::{heading_key, heading_signal_chars};

const MIN_TITLE_KEY_CHARS: usize = 4;
const MAX_TITLE_LINES: usize = 3;
const MAX_LABEL_WORDS: usize = 3;

fn has_key(text: &str, key: &str) -> bool {
    heading_signal_chars(text).eq(key.chars())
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
        if number.contains(|ch: char| ch.is_ascii_digit()) && is_ordinal(number) {
            keys.push(heading_key(rest));
        }
    }
    let words: Vec<&str> = title.split_whitespace().collect();
    if let [label, number, rest @ ..] = words.as_slice()
        && !rest.is_empty()
        && label.chars().all(char::is_alphabetic)
        && is_ordinal(number)
    {
        keys.push(heading_key(&rest.join(" ")));
    }
    keys.retain(|key| key.chars().count() >= MIN_TITLE_KEY_CHARS);
    keys.dedup();
    keys
}

fn is_ordinal(word: &str) -> bool {
    let is_number = |word: &str| {
        word.starts_with(|ch: char| ch.is_ascii_digit())
            && word.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
    };
    let roman = word.chars().all(|ch| "IVXLC".contains(ch));
    let of_an_appendix = word
        .strip_prefix(|ch: char| ch.is_ascii_uppercase())
        .is_some_and(|rest| rest.is_empty() || rest.strip_prefix('.').is_some_and(is_number));
    is_number(word) || roman || of_an_appendix
}

pub(crate) fn join_labels_to_outline_titles(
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
                && has_key(&pair[0].text, &label_key)
                && has_key(&pair[1].text, title_key)
        }) else {
            continue;
        };
        let title = page.remove(at + 1);
        append_title(&mut page[at], title, separator);
        number_blocks(page);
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
        let size = first.largest_size();
        if !may_be_part_of_a_title(first) || size <= 0. || first.bbox.is_none() {
            continue;
        }
        let mut unread = key.chars();
        let mut letters = first.text.chars().filter(|ch| !ch.is_whitespace());
        if !letters.all(|ch| unread.next() == Some(ch)) {
            continue;
        }
        let mut printed = compact(&first.text);
        if printed.is_empty() || printed.len() >= key.len() {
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
                || (part.largest_size() - size).abs() > size * 0.1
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
                number_blocks(page);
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
            && has_key(&pair[1].text, &title_key)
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
    number_blocks(page);
    true
}

fn is_chapter_label(text: &str) -> bool {
    let words = text.split_whitespace().take(MAX_LABEL_WORDS + 1);
    let words: Vec<&str> = words.collect();
    (2..=MAX_LABEL_WORDS).contains(&words.len())
        && !text.contains(',')
        && words[0].starts_with(char::is_uppercase)
        && words[0].chars().all(char::is_alphabetic)
        && words
            .last()
            .is_some_and(|word| is_ordinal(word.trim_end_matches(['.', ':'])))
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
    block.table_grid.is_none() && block.role.is_none() && block.raw_lines.len() <= MAX_TITLE_LINES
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

pub(crate) fn split_blocks_at_outline_titles(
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
                .any(|block| keys.iter().any(|key| has_key(&block.text, key)))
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
        number_blocks(page);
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

pub(crate) fn apply_pdf_outline_heading_levels(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    outline: &[PdfOutlineEntry],
) -> usize {
    let mut applied = 0;
    let mut keys_of_pages: HashMap<usize, Vec<Vec<String>>> = HashMap::new();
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
        let block_keys = keys_of_pages
            .entry(page_index)
            .or_insert_with(|| blocks.iter().map(block_title_keys).collect());
        let find = |furniture_ok: bool| {
            keys.iter().find_map(|key| {
                blocks
                    .iter()
                    .zip(block_keys.iter())
                    .enumerate()
                    .filter(|(_, (block, block_key))| {
                        block_key.contains(key) && (furniture_ok || !is_furniture(block))
                    })
                    .max_by(|(a, (block_a, _)), (b, (block_b, _))| {
                        block_a
                            .largest_size()
                            .total_cmp(&block_b.largest_size())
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
        block_keys[at].clear();
        *block_semantics = BlockSemantics::heading(
            entry.level.clamp(1, 6),
            printed_title(&block.text, &entry.title),
            block.raw_lines.len().max(1),
            HeadingSource::Outline,
        );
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

fn is_furniture(block: &StructuredBlockRecord) -> bool {
    block.role == Some(BlockRole::Furniture)
}

fn block_title_keys(block: &StructuredBlockRecord) -> Vec<String> {
    if block.text.trim_start().starts_with(is_bullet_glyph) {
        return Vec::new();
    }
    if is_furniture(block) {
        return vec![heading_key(&block.text)];
    }
    title_keys(&block.raw_lines.join(" "))
}

pub(crate) fn late_demote_unanchored_prose_headings(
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
                || block_semantics.heading_source != Some(HeadingSource::Style)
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

pub(crate) fn late_demote_numbering_covered_by_bookmarks(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) -> usize {
    let mut demoted = 0;
    for (blocks, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let anchored: HashSet<String> = semantics
            .iter()
            .filter(|item| item.heading_source == Some(HeadingSource::Outline))
            .filter_map(|item| item.heading_text.as_deref().map(heading_key))
            .collect();
        if anchored.is_empty() {
            continue;
        }
        for (block, item) in blocks.iter().zip(semantics.iter_mut()) {
            if item.kind == BlockKind::Heading
                && item.heading_source == Some(HeadingSource::Numbering)
                && anchored.contains(&heading_key(&block.text))
            {
                demote(item);
                demoted += 1;
            }
        }
    }
    demoted
}

pub(crate) fn push_section(stack: &mut Vec<(usize, String)>, level: usize, title: String) {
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
mod tests;
