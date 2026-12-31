use oximd_core::{
    Bbox, BlockKind, BlockRole, HeadingSource, StructuredBlockRecord, StructuredPageRecord,
    weighted_median,
};

use super::BlockSemantics;
use super::bold_titles::{
    BOLD_TITLE_MAX_SPAN_GAP_EM, opens_like_a_title, opens_with_section_number,
};
use super::headings::{
    capitals_look_like_a_heading, caps_counts_lines, explicit_heading_level_hint,
    numbered_heading_depth, reads_like_a_title,
};
use crate::pipeline::prepare::list_items;
use crate::pipeline::prepare::text_normalization::squeeze_spaces;
use crate::pipeline::scans::pictures;

pub(crate) fn title_a_document_without_headings(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    if all_page_semantics
        .iter()
        .flatten()
        .any(|semantics| semantics.kind == BlockKind::Heading)
    {
        return;
    }
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let body_size = page_edges(page).map(|(_, _, body_size)| body_size);
        let words_after = |index: usize| -> Vec<usize> {
            page.iter()
                .skip(index + 1)
                .take(FALLBACK_LOOKAHEAD_BLOCKS)
                .map(|block| block.text.split_whitespace().count())
                .collect()
        };
        for (index, block) in page.iter().enumerate() {
            if !matches!(
                semantics[index].kind,
                BlockKind::Paragraph | BlockKind::List
            ) || block.raw_lines.len() > FALLBACK_MAX_LINES
                || pictures::is_figure_text(block)
                || list_items::is_an_item(block)
                || block.no_title.is_some()
            {
                continue;
            }
            let largest = block.line_sizes.iter().copied().fold(0.0, f64::max);
            let smaller_than_body =
                body_size.is_some_and(|body_size| largest < body_size * SMALLER_THAN_BODY);
            let larger_than_body =
                body_size.is_some_and(|body_size| largest >= body_size * FALLBACK_LARGER_THAN_BODY);
            let title = squeeze_spaces(&block.text);
            if smaller_than_body
                || !spans_run_contiguously(block)
                || !fallback_title(&title, &words_after(index), larger_than_body)
            {
                continue;
            }
            semantics[index] =
                BlockSemantics::heading(1, title, block.raw_lines.len(), HeadingSource::Fallback);
            return;
        }
    }
}

const TITLE_MAX_LINES: usize = 5;
const TITLE_MAX_WORDS: usize = 40;
const TITLE_MIN_LETTERS: usize = 4;
const TITLE_LARGER_THAN_BODY: f64 = 1.15;
const TITLE_BOLD_SHARE: f64 = 0.8;
const TITLE_SIZE_MATCH: f64 = 0.3;
const TITLE_TOP_SHARE: f64 = 0.5;

/// A cover can use the very same typewriter face as the listings inside.
/// The largest display on a sparse cover can be confirmed by the same
/// title printed again on the following title page, even with other line breaks.
pub(crate) fn confirm_cover_title(
    pages: &[StructuredPageRecord],
    kinds: &mut [Vec<BlockSemantics>],
    body_sizes: &[f64],
) {
    let Some(front) = pages.iter().position(|page| !page.is_empty()) else {
        return;
    };
    let cover = &pages[front];
    if cover
        .iter()
        .flat_map(|b| b.text.split_whitespace())
        .take(TITLE_MAX_WORDS + 1)
        .count()
        > TITLE_MAX_WORDS
    {
        return;
    }
    let Some((at, block)) = cover
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.largest_size().total_cmp(&b.largest_size()))
    else {
        return;
    };
    let size = block.largest_size();
    let title = squeeze_spaces(&block.text);
    if !reads_like_a_title(&title)
        || title.chars().filter(|c| c.is_alphabetic()).count() < TITLE_MIN_LETTERS
        || size < body_sizes.get(front).copied().unwrap_or_default() * TITLE_LARGER_THAN_BODY
        || cover
            .iter()
            .enumerate()
            .any(|(i, b)| i != at && b.largest_size() >= size)
        || !matches!(
            kinds[front][at].kind,
            BlockKind::Paragraph | BlockKind::Heading | BlockKind::Code
        )
        || kinds[front].iter().any(|s| {
            matches!(
                s.heading_source,
                Some(HeadingSource::Tag | HeadingSource::Outline)
            )
        })
    {
        return;
    }
    let Some((inner, repeated)) =
        pages
            .iter()
            .enumerate()
            .skip(front + 1)
            .take(2)
            .find_map(|(p, page)| {
                let body = body_sizes.get(p).copied().unwrap_or_default();
                page.iter()
                    .take(2)
                    .position(|b| {
                        b.largest_size() > body
                            && b.text.split_whitespace().eq(title.split_whitespace())
                    })
                    .map(|index| (p, index))
            })
    else {
        return;
    };
    if kinds[inner][repeated].kind == BlockKind::Code {
        kinds[inner][repeated] = BlockSemantics::default();
    }
    for other in &mut kinds[front] {
        if other.kind == BlockKind::Heading {
            *other = BlockSemantics::default();
        }
    }
    kinds[front][at] =
        BlockSemantics::heading(1, title, block.raw_lines.len(), HeadingSource::Title);
}

pub(crate) fn title_the_first_page(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let Some(page_index) = pages
        .iter()
        .position(|page| page.iter().any(|block| !block.text.trim().is_empty()))
    else {
        return;
    };
    let (page, semantics) = (&pages[page_index], &mut all_page_semantics[page_index]);
    let Some((_, _, body_size)) = page_edges(page) else {
        return;
    };
    let furniture = |index: usize| {
        semantics[index].kind == BlockKind::Furniture
            || page[index].role == Some(BlockRole::Furniture)
    };
    let mut front = Vec::new();
    for (index, block) in page.iter().enumerate() {
        let text = squeeze_spaces(&block.text);
        if text.is_empty() || furniture(index) {
            continue;
        }
        if opens_the_text(&text, semantics[index].kind) {
            break;
        }
        front.push(index);
    }
    let (top, bottom) = (0..page.len())
        .filter(|&index| !furniture(index))
        .filter_map(|index| page[index].bbox)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(top, bottom), bbox| {
            (top.min(bbox.1), bottom.max(bbox.3))
        });
    let heads_the_page = |block: &StructuredBlockRecord| {
        block
            .bbox
            .is_some_and(|bbox| bbox.1 <= top + (bottom - top) * TITLE_TOP_SHARE)
    };
    let mut title: Option<(usize, f64)> = None;
    for (at, &index) in front.iter().enumerate() {
        let block = &page[index];
        let size = block.largest_size();
        let lines = block
            .raw_lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .count();
        let letters = block.text.chars().filter(|ch| ch.is_alphabetic()).count();
        let set_apart =
            block.bold_share() >= TITLE_BOLD_SHARE || size >= body_size * TITLE_LARGER_THAN_BODY;
        let fits = matches!(
            semantics[index].kind,
            BlockKind::Paragraph | BlockKind::Heading
        ) && (1..=TITLE_MAX_LINES).contains(&lines)
            && letters >= TITLE_MIN_LETTERS
            && size >= body_size * SMALLER_THAN_BODY
            && set_apart
            && heads_the_page(block);
        if fits && title.is_none_or(|(_, largest)| size > largest + TITLE_SIZE_MATCH) {
            title = Some((at, size));
        }
    }
    let Some((at, size)) = title else {
        return;
    };
    let index = front[at];
    let bold = page[index].bold_share() >= TITLE_BOLD_SHARE;
    let mut parts = vec![index];
    for &next in &front[at + 1..] {
        let block = &page[next];
        let lines: usize = parts
            .iter()
            .chain([&next])
            .map(|&part| page[part].raw_lines.len())
            .sum();
        let words: usize = parts
            .iter()
            .chain([&next])
            .map(|&part| page[part].text.split_whitespace().count())
            .sum();
        let alike = (block.largest_size() - size).abs() <= TITLE_SIZE_MATCH
            && (block.bold_share() >= TITLE_BOLD_SHARE) == bold;
        let before = &page[parts[parts.len() - 1]];
        if !alike
            || lines > TITLE_MAX_LINES
            || words > TITLE_MAX_WORDS
            || !reads_unfinished(&before.text)
        {
            break;
        }
        parts.push(next);
    }
    let last = parts[parts.len() - 1];
    let running: usize = page
        .iter()
        .zip(semantics.iter())
        .skip(last + 1)
        .filter(|(_, semantics)| semantics.kind == BlockKind::Paragraph)
        .map(|(block, _)| block.text.split_whitespace().count())
        .sum();
    if running < TITLE_MAX_WORDS {
        return;
    }
    let heading_text = parts
        .iter()
        .map(|&part| squeeze_spaces(&page[part].text))
        .collect::<Vec<_>>()
        .join(" ");
    semantics[index] = BlockSemantics::heading(
        1,
        heading_text,
        page[index].raw_lines.len(),
        HeadingSource::Title,
    );
    for &part in &parts[1..] {
        semantics[part] = BlockSemantics::of_kind(BlockKind::Furniture);
    }
    for &other in front.iter().filter(|&&other| other > last) {
        let block = &page[other];
        let (letters, upper) = caps_counts_lines(&block.raw_lines);
        if semantics[other].kind == BlockKind::Heading
            && block.largest_size() < body_size * SMALLER_THAN_BODY
            && capitals_look_like_a_heading(letters, upper)
            && block.text.split_whitespace().count() > 1
        {
            semantics[other] = BlockSemantics::default();
        }
    }
}

const TEXT_OPENERS: [&str; 5] = [
    "abstract",
    "summary",
    "introduction",
    "keywords",
    "contents",
];

pub(super) fn opens_the_text(text: &str, kind: BlockKind) -> bool {
    let words = text.split_whitespace().count();
    let first = text.split_whitespace().next().unwrap_or_default();
    let label = first.trim_end_matches(['.', ':']);
    let run_in = label.len() < first.len() || words == 1;
    words > TITLE_MAX_WORDS
        || kind == BlockKind::Heading && opens_with_section_number(text)
        || run_in && TEXT_OPENERS.contains(&label.to_lowercase().as_str())
}

fn reads_unfinished(text: &str) -> bool {
    let text = text.trim_end();
    text.ends_with([',', ';', ':', '-', '\u{2013}', '\u{2014}'])
        || text
            .split_whitespace()
            .last()
            .is_some_and(|word| word.starts_with(char::is_lowercase))
}

const FALLBACK_LOOKAHEAD_BLOCKS: usize = 4;
const FALLBACK_MAX_LINES: usize = 2;
const FALLBACK_NUMBERED_MAX_CHARS: usize = 100;
const FALLBACK_NUMBERED_MAX_WORDS: usize = 16;
const FALLBACK_LARGER_THAN_BODY: f64 = 1.2;
const FALLBACK_CAPS_MAX_WORDS: usize = 8;
const FALLBACK_CAPS_MIN_WORDS_AFTER: usize = 6;
const FALLBACK_TITLE_MAX_WORDS: usize = 6;
const FALLBACK_TITLE_MIN_WORDS_AFTER: usize = 15;
const FALLBACK_TITLE_WORDS_RATIO: usize = 3;
const FALLBACK_MIN_WORD_LETTERS: usize = 4;

fn fallback_title(title: &str, words_after: &[usize], larger_than_body: bool) -> bool {
    let words: Vec<&str> = title.split_whitespace().collect();
    let math = title
        .chars()
        .any(|ch| ('\u{2200}'..='\u{22FF}').contains(&ch) || "=<>+".contains(ch));
    let equation_number = title
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .is_some_and(|(_, number)| {
            !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit())
        });
    if words.is_empty()
        || !opens_like_a_title(title)
        || title.contains('|')
        || title.ends_with([',', ';', ':', '-'])
        || math
        || equation_number
        || reads_as_figures(title)
    {
        return false;
    }
    let followed_by_text = words_after
        .iter()
        .any(|&count| count > FALLBACK_TITLE_MIN_WORDS_AFTER);
    if larger_than_body && followed_by_text && !title.ends_with(['!', '?']) {
        return title.chars().count() <= FALLBACK_NUMBERED_MAX_CHARS
            && words.len() <= FALLBACK_NUMBERED_MAX_WORDS;
    }
    let marked_number = words[0].ends_with(['.', ')']) && opens_with_section_number(title);
    if marked_number || explicit_heading_level_hint(title).is_some() {
        return title.chars().count() <= FALLBACK_NUMBERED_MAX_CHARS
            && words.len() <= FALLBACK_NUMBERED_MAX_WORDS
            && !title.ends_with(['.', '!', '?']);
    }
    if title.contains(':') {
        return false;
    }
    if words
        .last()
        .is_some_and(|word| word.chars().all(|ch| ch.is_ascii_digit()))
    {
        return false;
    }
    let letters = title.chars().filter(|ch| ch.is_alphabetic()).count();
    let upper = title.chars().filter(|ch| ch.is_uppercase()).count();
    if letters > 0 && upper == letters && words.len() <= FALLBACK_CAPS_MAX_WORDS {
        return words_after
            .iter()
            .any(|&count| count > FALLBACK_CAPS_MIN_WORDS_AFTER);
    }
    let title_case = words.iter().all(|word| {
        word.chars().filter(|ch| ch.is_alphabetic()).count() < FALLBACK_MIN_WORD_LETTERS
            || word.chars().next().is_some_and(|ch| !ch.is_lowercase())
    });
    title_case
        && words.len() <= FALLBACK_TITLE_MAX_WORDS
        && !title.ends_with(['!', '?'])
        && words_after.iter().any(|&count| {
            count > FALLBACK_TITLE_MIN_WORDS_AFTER
                || count >= words.len() * FALLBACK_TITLE_WORDS_RATIO
        })
}

pub(super) const SMALLER_THAN_BODY: f64 = 0.95;
pub(super) const MAX_PAGES_WITHOUT_REPEATS: usize = 4;
const EDGE_BAND_SHARE: f64 = 0.08;

pub(super) fn page_edges(page: &[StructuredBlockRecord]) -> Option<(f64, f64, f64)> {
    let boxes: Vec<Bbox> = page.iter().filter_map(|block| block.bbox).collect();
    let top = boxes
        .iter()
        .map(|bbox| bbox.1)
        .fold(f64::INFINITY, f64::min);
    let bottom = boxes
        .iter()
        .map(|bbox| bbox.3)
        .fold(f64::NEG_INFINITY, f64::max);
    let sizes: Vec<(f64, usize)> = page
        .iter()
        .flat_map(|block| block.lines.iter().flat_map(|line| &line.spans))
        .map(|span| (span.size, span.text.chars().count()))
        .filter(|&(size, chars)| size > 0.0 && chars > 0)
        .collect();
    if boxes.is_empty() || sizes.is_empty() || bottom <= top {
        return None;
    }
    let body_size = weighted_median(sizes)?;
    let band = (bottom - top) * EDGE_BAND_SHARE;
    Some((top + band, bottom - band, body_size))
}

pub(super) fn reads_as_figures(text: &str) -> bool {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if numbered_heading_depth(text).is_some() && words.len() > 1 {
        words.remove(0);
    }
    let figure = |word: &str| {
        word.chars().any(|ch| ch.is_ascii_digit())
            && word
                .chars()
                .all(|ch| !ch.is_alphabetic() || matches!(ch, 'x' | 'X'))
    };
    let whole = |word: &str| word.chars().all(|ch| ch.is_ascii_digit());
    let fractions = words
        .iter()
        .filter(|word| figure(word) && !whole(word))
        .count();
    let wholes = words.iter().filter(|word| whole(word)).count();
    let figures = fractions + if wholes >= 2 { wholes } else { 0 };
    words.iter().any(|word| word.contains('%')) || (figures > 0 && figures * 2 >= words.len())
}

pub(super) fn spans_run_contiguously(block: &StructuredBlockRecord) -> bool {
    heading_lines_run_contiguously(block, block.lines.len())
}

pub(super) fn heading_lines_run_contiguously(
    block: &StructuredBlockRecord,
    heading_lines: usize,
) -> bool {
    block.lines.iter().take(heading_lines.max(1)).all(|line| {
        line.spans
            .windows(2)
            .all(|pair| match (pair[0].bbox, pair[1].bbox) {
                (Some(left), Some(right)) => {
                    right.0 - left.2 <= pair[0].size.max(1.0) * BOLD_TITLE_MAX_SPAN_GAP_EM
                }
                _ => true,
            })
    })
}
