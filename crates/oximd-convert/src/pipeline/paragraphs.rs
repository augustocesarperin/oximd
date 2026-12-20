//! Makes every block of running text one paragraph, one entry or one item, by where its lines
//! break.
//!
//! The extraction parts blocks by the look of single lines and cannot tell a paragraph that goes on
//! from one that opens. Here the lines of the whole document are known: each block is parted before
//! the lines that open something and joined to the one above where its text goes on. Where the lines
//! leave it open the sentence has a say.

use oximd_core::{is_page_reference, number_blocks};
use oximd_layout::{Flow, Mark, TextLine, line_flow};

use super::block_semantics::{
    average_positive_line_size, have_bold_letters, may_be_led_by_a_title,
};
use super::code_in_sentences::holds_a_drawn_rule;
use super::line_shapes::text_line;
use super::list_items::mark_items;
use super::sentence_breaks::{SentenceBreak, sentence_break};
use super::structured_output::estimate_body_sizes_from_structured_document_records;
use super::table_processing::{heads_an_index_group, is_index_page, merge_adjacent_plain_blocks};
use super::{
    AdjacentFragmentMergeKind, StructuredBlockRecord, StructuredDocumentRecord,
    StructuredPageRecord, image_ocr,
};

const TITLE_MIN_SIZE_RATIO: f64 = 1.15;
const SAME_SIZE: f64 = 0.05;
const MIN_PAGE_ENTRIES: usize = 8;

#[derive(Clone, Copy)]
struct Sheet {
    is_index: bool,
    body_size: f64,
}

impl Sheet {
    fn of(page: &[StructuredBlockRecord], body_size: f64) -> Self {
        let lines = || page.iter().flat_map(|block| &block.raw_lines);
        let entries = lines().filter(|line| names_its_page(line)).count();
        Self {
            is_index: is_index_page(page)
                || entries >= MIN_PAGE_ENTRIES && 2 * entries >= lines().count(),
            body_size,
        }
    }

    fn closes_an_entry(self, line: &str) -> bool {
        self.is_index && names_its_page(line)
    }
}

fn names_its_page(line: &str) -> bool {
    line.trim_end()
        .rsplit_once(char::is_whitespace)
        .is_some_and(|(words, page)| is_page_reference(page) && words.contains(char::is_alphabetic))
}

fn is_drawn_to_a_rule(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let ends = [words.next(), words.next_back()];
    ends.into_iter().flatten().any(holds_a_drawn_rule)
}

pub(super) fn settle_paragraphs(pages: StructuredDocumentRecord) -> StructuredDocumentRecord {
    let body_sizes = estimate_body_sizes_from_structured_document_records(&pages);
    let texts: Vec<Vec<Option<Vec<TextLine>>>> = pages
        .iter()
        .map(|page| page.iter().map(running_text).collect())
        .collect();
    let in_order: Vec<Vec<TextLine>> = texts
        .iter()
        .map(|blocks| blocks.iter().flatten().flatten().cloned().collect())
        .collect();
    let flow = line_flow(&in_order);
    pages
        .into_iter()
        .zip(&texts)
        .zip(&flow)
        .zip(body_sizes)
        .map(|(((page, texts), flow), body_size)| {
            let sheet = Sheet::of(&page, body_size);
            let mut page = settle_page(page, texts, flow, sheet);
            mark_items(&mut page);
            page
        })
        .collect()
}

fn running_text(block: &StructuredBlockRecord) -> Option<Vec<TextLine>> {
    let is_text = block.table_grid.is_none()
        && block.left_out.is_none()
        && !image_ocr::is_figure_text(block)
        && !matches!(
            block.semantic_role.as_deref(),
            Some("math" | "furniture" | "table")
        )
        && block.lines.iter().all(|line| line.math_kind.is_none())
        && !block.raw_lines.iter().any(|line| is_drawn_to_a_rule(line));
    if !is_text || block.lines.is_empty() {
        return None;
    }
    block.lines.iter().map(text_line).collect()
}

pub(super) fn is_open_to_change(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none()
        && block.table_type.is_none()
        && block.raw_lines.len() == block.lines.len()
        && matches!(block.semantic_role.as_deref(), None | Some("paragraph"))
}

fn settle_page(
    page: StructuredPageRecord,
    texts: &[Option<Vec<TextLine>>],
    flow: &[Flow],
    sheet: Sheet,
) -> StructuredPageRecord {
    let mut settled: StructuredPageRecord = Vec::with_capacity(page.len());
    let mut lines_above = 0;
    let mut above_is_open = false;
    for (block, text) in page.into_iter().zip(texts) {
        let lines = text.as_deref().unwrap_or_default();
        let first_line = lines_above;
        lines_above += lines.len();
        if lines.is_empty() || !is_open_to_change(&block) {
            settled.push(block);
            above_is_open = false;
            continue;
        }
        let first_flow = if above_is_open && first_line > 0 {
            flow[first_line - 1]
        } else {
            Flow::Elsewhere
        };
        let inside = &flow[first_line..lines_above - 1];
        let mut parts = parted(block, lines, inside, sheet).into_iter();
        match (settled.last_mut(), parts.next()) {
            (Some(above), Some(first))
                if goes_on(above, &first, lines[0].mark, first_flow, sheet) =>
            {
                join(above, &first);
            }
            (_, first) => settled.extend(first),
        }
        settled.extend(parts);
        above_is_open = true;
    }
    number_blocks(&mut settled);
    settled
}

fn goes_on(
    above: &StructuredBlockRecord,
    below: &StructuredBlockRecord,
    mark: Mark,
    flow: Flow,
    sheet: Sheet,
) -> bool {
    let runs_on = mark == Mark::None
        && (above.raw_lines.last().zip(below.raw_lines.first()))
            .is_some_and(|(last, first)| sentence_break(last, first) == SentenceBreak::RunsOn);
    (flow == Flow::GoesOn || flow == Flow::MayGoOn && runs_on)
        && (runs_on || have_bold_letters(&above.lines) == have_bold_letters(&below.lines))
        && !(sheet.is_index && heads_an_index_group(above))
        && !above
            .raw_lines
            .last()
            .is_some_and(|line| sheet.closes_an_entry(line))
}

fn join(above: &mut StructuredBlockRecord, below: &StructuredBlockRecord) {
    let role = above.semantic_role.take();
    let is_part_of_a_text = above.is_part_of_a_text || below.is_part_of_a_text;
    *above = merge_adjacent_plain_blocks(above, below, AdjacentFragmentMergeKind::Continuation);
    above.semantic_role = role.filter(|role| below.semantic_role.as_ref() == Some(role));
    above.is_part_of_a_text = is_part_of_a_text;
}

/// A block parted before each line that opens something and after each entry of an index. Other
/// lines without a mark that open one after the other were each ended on purpose, as those of verse
/// or of an address, and stay together.
fn parted(
    mut block: StructuredBlockRecord,
    text: &[TextLine],
    flow: &[Flow],
    sheet: Sheet,
) -> Vec<StructuredBlockRecord> {
    let follows_an_entry = |line: usize| sheet.closes_an_entry(&block.raw_lines[line - 1]);
    let mut starts = vec![0];
    starts.extend((1..text.len()).filter(|&line| {
        follows_an_entry(line) || opens_something(&block, text, line, flow[line - 1], sheet)
    }));
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    let is_a_lone_line =
        |&(start, end): &(usize, usize)| end - start == 1 && text[start].mark == Mark::None;
    let pieces: Vec<(usize, usize)> = starts.iter().copied().zip(ends).collect();
    let cuts: Vec<usize> = pieces
        .windows(2)
        .filter(|pair| follows_an_entry(pair[1].0) || !pair.iter().all(is_a_lone_line))
        .map(|pair| pair[1].0)
        .collect();
    if cuts.is_empty() {
        return vec![block];
    }
    let is_led_by_a_title = may_be_led_by_a_title(&block);
    let role = block.semantic_role.clone();
    let mut parts: Vec<StructuredBlockRecord> = cuts
        .into_iter()
        .rev()
        .map(|line| block.split_off_lines(line))
        .collect();
    parts.push(block);
    for part in &mut parts {
        part.semantic_role.clone_from(&role);
    }
    parts.reverse();
    let is_part_of_a_text = parts_of_a_text(&parts);
    for (part, is_part_of_a_text) in parts.iter_mut().zip(is_part_of_a_text) {
        part.is_part_of_a_text = is_part_of_a_text;
    }
    parts[0].is_part_of_a_text &= !is_led_by_a_title;
    parts
}

fn parts_of_a_text(parts: &[StructuredBlockRecord]) -> Vec<bool> {
    let is_set_alike = |pair: &[StructuredBlockRecord]| {
        let [size, other] =
            [0, 1].map(|part| average_positive_line_size(&pair[part].line_sizes, 0.0));
        (size - other).abs() <= SAME_SIZE * size
            && have_bold_letters(&pair[0].lines) == have_bold_letters(&pair[1].lines)
    };
    let alike: Vec<bool> = parts.windows(2).map(is_set_alike).collect();
    let with_the_next = alike.iter().copied().chain([false]);
    let with_the_last = std::iter::once(false).chain(alike.iter().copied());
    with_the_next
        .zip(with_the_last)
        .map(|(next, last)| next || last)
        .collect()
}

fn opens_something(
    block: &StructuredBlockRecord,
    text: &[TextLine],
    line: usize,
    flow: Flow,
    sheet: Sheet,
) -> bool {
    let pair = line - 1..line + 1;
    let mark = text[line].mark;
    let sentence = sentence_break(&block.raw_lines[line - 1], &block.raw_lines[line]);
    let is_large = |line: &TextLine| {
        let size = line.sizes.first();
        size.is_some_and(|&size| size >= TITLE_MIN_SIZE_RATIO * sheet.body_size)
    };
    let is_of_a_title =
        || have_bold_letters(&block.lines[pair.clone()]) || text[pair.clone()].iter().all(is_large);
    match flow {
        Flow::Opens => {
            matches!(mark, Mark::Bullet | Mark::Number(_))
                || !is_of_a_title()
                    && (sheet.is_index || mark == Mark::Label || sentence != SentenceBreak::RunsOn)
        }
        Flow::MayOpen => sentence == SentenceBreak::Closed && !is_of_a_title(),
        _ => false,
    }
}
