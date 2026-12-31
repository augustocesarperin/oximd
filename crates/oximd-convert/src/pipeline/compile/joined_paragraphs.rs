use std::collections::HashMap;

use oximd_core::{Bbox, BlockKind, StructuredLineOut, StructuredLineRecord, StructuredSpanOut};
use oximd_markdown::Vocabulary;
use oximd_pdf::ExportedImage;

use super::page_markdown::MARGIN_LINE_MAX_CHARS;
use crate::pipeline::prepare::text_frame::TextFrame;

pub(super) struct RenderedBlock {
    pub(super) kind: BlockKind,
    pub(super) figure_text: bool,
    pub(super) opens_a_caption: bool,
    pub(super) source: Option<usize>,
    pub(super) bbox: Option<Bbox>,
    pub(super) type_sizes: Option<(f64, f64)>,
    pub(super) lines: Vec<String>,
}

const NOTE_MAX_SIZE_RATIO: f64 = 0.85;
const RUN_OF_TEXT_MIN_LETTERS: usize = 25;
const SAME_SIZE_TOLERANCE: f64 = 0.05;
const COMMON_SIZE_MIN_SHARE: f64 = 0.3;

pub(super) fn type_sizes<'a, L>(lines: impl IntoIterator<Item = L>) -> Option<(f64, f64)>
where
    L: Iterator<Item = (f64, &'a str)>,
{
    let mut runs: Vec<(f64, usize)> = Vec::new();
    for (size, text) in lines.into_iter().flatten() {
        let letters = text.chars().filter(|ch| ch.is_alphabetic()).count();
        match runs.last_mut() {
            Some((run, count)) if (*run - size).abs() <= SAME_SIZE_TOLERANCE => *count += letters,
            _ => runs.push((size, letters)),
        }
    }
    let of_runs = |min_letters: usize| {
        runs.iter()
            .filter(move |&&(_, letters)| letters >= min_letters)
            .map(|&(size, _)| size)
    };
    let largest = of_runs(2).reduce(f64::max)?;
    let smallest = of_runs(RUN_OF_TEXT_MIN_LETTERS).reduce(f64::min);
    Some((smallest.unwrap_or(largest), largest))
}

pub(super) fn placed_spans(line: &StructuredLineOut) -> impl Iterator<Item = (f64, &str)> {
    let spans = line.spans.iter().filter(|span| span.bbox.is_some());
    spans.map(|span| (span.size, span.text.as_str()))
}

pub(super) fn placed_record_spans(
    line: &StructuredLineRecord,
) -> impl Iterator<Item = (f64, &str)> {
    let spans = line.spans.iter().filter(|span| span.bbox.is_some());
    spans.map(|span| (span.size, span.text.as_str()))
}

fn has_a_common_size(pages: &[Vec<RenderedBlock>]) -> bool {
    let mut letters_by_size: HashMap<i64, usize> = HashMap::new();
    for block in pages.iter().flatten() {
        if let Some((_, size)) = block.type_sizes {
            let letters: usize = block.lines.iter().map(|line| line.chars().count()).sum();
            *letters_by_size
                .entry((size / (2.0 * SAME_SIZE_TOLERANCE)).round() as i64)
                .or_default() += letters;
        }
    }
    let all: usize = letters_by_size.values().sum();
    let commonest = letters_by_size.values().max().copied().unwrap_or_default();
    commonest as f64 >= all as f64 * COMMON_SIZE_MIN_SHARE
}

impl RenderedBlock {
    pub(super) fn image(image: &ExportedImage) -> Self {
        Self {
            kind: BlockKind::Paragraph,
            figure_text: false,
            opens_a_caption: false,
            source: None,
            bbox: Some(image.bbox),
            type_sizes: None,
            lines: vec![
                format!("![]({})", crate::formats::asset_destination(&image.path)),
                String::new(),
            ],
        }
    }

    pub(super) fn follows_image(&self, (left, top, right, _): Bbox) -> bool {
        self.bbox
            .is_some_and(|(x0, y0, x1, y1)| (y0 + y1) / 2.0 > top && x0 < right && x1 > left)
    }

    fn sits_beside(&self, other: &Self) -> bool {
        matches!(
            (self.bbox, other.bbox),
            (Some((x0, _, x1, _)), Some((left, _, right, _))) if x1 <= left || x0 >= right
        )
    }

    fn is_a_listing_between(&self, above: &Self, below: &Self) -> bool {
        let (Some((_, _, _, end)), Some((_, top, _, bottom)), Some((_, start, _, _))) =
            (above.bbox, self.bbox, below.bbox)
        else {
            return false;
        };
        let middle = (top + bottom) / 2.0;
        self.kind == BlockKind::Code
            && self.has_text()
            && (end..=start).contains(&middle)
            && !self.sits_beside(above)
            && !self.sits_beside(below)
    }

    fn is_a_note_to(&self, text: &Self) -> bool {
        let (Some((_, note)), Some((body, _))) = (self.type_sizes, text.type_sizes) else {
            return false;
        };
        let mut words = self.lines.iter().flat_map(|line| line.split_whitespace());
        note < body
            && words.nth(1).is_some()
            && (note < body * NOTE_MAX_SIZE_RATIO || self.is_rights_notice())
    }

    fn is_in_other_type_than(&self, text: &Self) -> bool {
        let is_below = |(_, largest): (f64, f64), (smallest, _): (f64, f64)| {
            largest < smallest * (1.0 - SAME_SIZE_TOLERANCE)
        };
        matches!(
            (self.type_sizes, text.type_sizes),
            (Some(own), Some(other)) if is_below(own, other) || is_below(other, own)
        )
    }

    fn is_an_item_smaller_than(&self, text: &Self) -> bool {
        let (Some((_, item)), Some((body, _))) = (self.type_sizes, text.type_sizes) else {
            return false;
        };
        self.kind == BlockKind::List && item < body * (1.0 - SAME_SIZE_TOLERANCE)
    }

    pub(super) fn is_an_item_under(&self, above: &Self) -> bool {
        let is_item = |line: &str| !split_item_marker(line).0.is_empty();
        self.kind == BlockKind::List
            && above.kind == BlockKind::List
            && self.written_lines().next().is_some_and(is_item)
            && above.written_lines().next_back().is_some_and(is_item)
    }

    fn written_lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.lines
            .iter()
            .flat_map(|line| line.split('\n'))
            .filter(|line| !line.is_empty())
    }

    fn is_rights_notice(&self) -> bool {
        self.lines.first().is_some_and(|line| {
            let start = line.trim_start_matches([' ', '*', '_']);
            start.starts_with('©')
                || start
                    .split_once('©')
                    .is_some_and(|(label, _)| label.trim_end().eq_ignore_ascii_case("copyright"))
        })
    }

    fn holds_prose(&self) -> bool {
        !matches!(self.kind, BlockKind::Table | BlockKind::Math)
            && !self.figure_text
            && !self
                .lines
                .first()
                .is_some_and(|line| oximd_markdown::is_email_line(line))
    }

    pub(super) fn has_text(&self) -> bool {
        self.lines
            .iter()
            .any(|line| !line.trim().is_empty() && !line.starts_with("```"))
    }

    fn is_single_short_line(&self) -> bool {
        let mut text = self.lines.iter().filter(|line| !line.is_empty());
        matches!(
            (text.next(), text.next()),
            (Some(line), None) if line.chars().count() <= MARGIN_LINE_MAX_CHARS
        )
    }

    fn opening_line(&self) -> Option<usize> {
        if !self.holds_prose() {
            return None;
        }
        self.lines
            .iter()
            .position(|line| !line.is_empty())
            .filter(|&index| !self.lines[index].starts_with("```"))
    }

    fn join_own_lines(&mut self, vocabulary: &Vocabulary) {
        if !self.holds_prose() || self.lines.iter().any(|line| line.starts_with("```")) {
            return;
        }
        let mut joined: Vec<String> = Vec::with_capacity(self.lines.len());
        for line in self.lines.drain(..) {
            let after_blank = joined.last().is_some_and(String::is_empty);
            let previous = joined.iter_mut().rev().find(|line| !line.is_empty());
            if let (true, false, Some(previous)) = (after_blank, line.is_empty(), previous)
                && append_continuation(previous, &line, vocabulary)
            {
                while joined.last().is_some_and(String::is_empty) {
                    joined.pop();
                }
                continue;
            }
            joined.push(line);
        }
        self.lines = joined;
    }

    fn take_continuation(&mut self, tail: &str, vocabulary: &Vocabulary) -> bool {
        self.holds_prose()
            && self
                .lines
                .iter_mut()
                .rev()
                .find(|line| !line.is_empty())
                .is_some_and(|line| append_continuation(line, tail, vocabulary))
    }
}

fn append_continuation(line: &mut String, tail: &str, vocabulary: &Vocabulary) -> bool {
    let (earlier, last) = line.rsplit_once('\n').unwrap_or(("", line.as_str()));
    let (marker, body) = split_item_marker(last);
    if is_short_item(marker, body) {
        return false;
    }
    let Some(joined) = oximd_markdown::join_paragraph_continuation(body, tail, vocabulary) else {
        return false;
    };
    *line = if earlier.is_empty() {
        format!("{marker}{joined}")
    } else {
        format!("{earlier}\n{marker}{joined}")
    };
    true
}

fn split_item_marker(line: &str) -> (&str, &str) {
    let indent = line.len() - line.trim_start().len();
    match oximd_core::split_list_marker(&line[indent..]) {
        Some((marker, _)) => line.split_at(indent + marker.len()),
        None => ("", line),
    }
}

fn is_short_item(marker: &str, body: &str) -> bool {
    let numbered = marker
        .trim_start()
        .starts_with(|ch: char| ch.is_ascii_digit());
    !marker.is_empty() && !numbered && body.chars().count() < OPEN_ITEM_MIN_CHARS
}

const OPEN_ITEM_MIN_CHARS: usize = 35;

pub(super) fn join_paragraph_continuations(pages: &mut [Vec<RenderedBlock>]) {
    join_with_sources(pages, |_, _| {});
}

pub(super) fn join_with_sources(
    pages: &mut [Vec<RenderedBlock>],
    mut on_join: impl FnMut((usize, usize), (usize, usize)),
) {
    let placed: Vec<Vec<(Bbox, usize)>> = pages
        .iter()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|block| block.kind == BlockKind::Paragraph)
                .filter_map(|block| {
                    let chars = block.lines.iter().map(|line| line.chars().count()).sum();
                    Some((block.bbox?, chars))
                })
                .collect()
        })
        .collect();
    let frames = TextFrame::of_spread(&placed);
    let vocabulary = Vocabulary::of_lines(
        pages
            .iter()
            .flatten()
            .filter(|block| block.kind == BlockKind::Paragraph)
            .flat_map(|block| &block.lines)
            .map(String::as_str),
    );
    pages
        .iter_mut()
        .flatten()
        .for_each(|block| block.join_own_lines(&vocabulary));
    if !has_a_common_size(pages) {
        for block in pages.iter_mut().flatten() {
            block.type_sizes = None;
        }
    }
    let positions: Vec<(usize, usize)> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, blocks)| {
            blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| block.has_text())
                .map(move |(index, _)| (page, index))
        })
        .collect();
    let mut waiting: Vec<(usize, usize)> = Vec::new();
    for (slot, &(page, index)) in positions.iter().enumerate() {
        let at_page_edge = [slot.wrapping_sub(1), slot + 1]
            .into_iter()
            .any(|neighbour| {
                positions
                    .get(neighbour)
                    .is_none_or(|&(other, _)| other != page)
            });
        let block = &pages[page][index];
        if block.kind == BlockKind::Table
            && slot > 0
            && positions[slot - 1].0 + 1 == page
            && waiting.last().is_some_and(|&(from, at)| {
                from + 1 == page
                    && pages[from][at]
                        .lines
                        .iter()
                        .rev()
                        .find(|l| !l.is_empty())
                        .is_some_and(|l| l.ends_with('-'))
            })
            && positions.get(slot + 1).is_some_and(|&(p, i)| {
                p == page
                    && pages[p][i].kind == BlockKind::Caption
                    && pages[p][i].lines.first().is_some_and(|s| {
                        oximd_core::has_table_caption_label(s.trim_start_matches('*'))
                    })
            })
        {
            continue;
        }
        let label_beside_text = block.is_single_short_line()
            && waiting.last().is_some_and(|&(from, at)| {
                let earlier = &pages[from][at];
                from == page
                    && block.sits_beside(earlier)
                    && matches!((block.bbox, earlier.bbox),
                        (Some((_, _, _, bottom)), Some((_, top, _, _))) if bottom >= top)
            })
            && positions
                .get(slot + 1)
                .is_none_or(|&(next, at)| page != next || block.sits_beside(&pages[page][at]));
        let in_the_margin = matches!(
            (&frames[page % 2], block.bbox),
            (Some(frame), Some(bbox)) if frame.leaves_out(bbox)
        );
        if matches!(block.kind, BlockKind::Caption | BlockKind::Footnote)
            || block.figure_text
            || label_beside_text
            || in_the_margin
        {
            continue;
        }
        let follows_a_caption = slot.checked_sub(1).is_some_and(|above| {
            let (above_page, at) = positions[above];
            above_page == page && pages[page][at].kind == BlockKind::Caption
        });
        let is_of_a_caption = |block: &RenderedBlock, earlier: &RenderedBlock| {
            block.opens_a_caption || follows_a_caption && block.is_in_other_type_than(earlier)
        };
        let margin_line = at_page_edge && block.is_single_short_line();
        let still_waiting: Vec<(usize, usize)> = waiting
            .iter()
            .copied()
            .filter(|&(from, at)| {
                let earlier = &pages[from][at];
                let cut_note = page > from && earlier.is_a_note_to(block);
                page <= from + 1
                    && (margin_line
                        || cut_note
                        || is_of_a_caption(block, earlier)
                        || block.is_a_note_to(earlier))
            })
            .collect();
        if let Some(opening) = block.opening_line() {
            let tail = block.lines[opening].clone();
            let joined = waiting
                .iter()
                .rev()
                .copied()
                .find(|&(target_page, target_index)| {
                    let (block, earlier) = (&pages[page][index], &pages[target_page][target_index]);
                    let leads_to_a_listing = target_page == page
                        && pages[page][target_index..index]
                            .iter()
                            .any(|listing| listing.is_a_listing_between(earlier, block));
                    !leads_to_a_listing
                        && !is_of_a_caption(block, earlier)
                        && !block.is_a_note_to(earlier)
                        && !earlier.is_a_note_to(block)
                        && !earlier.is_an_item_smaller_than(block)
                        && pages[target_page][target_index].take_continuation(&tail, &vocabulary)
                });
            if let Some(target) = joined {
                on_join(target, (page, index));
                let block = &mut pages[page][index];
                block.lines.drain(..=opening);
                if block.lines.iter().all(String::is_empty) {
                    block.lines.clear();
                    continue;
                }
            }
        }
        waiting = still_waiting;
        waiting.push((page, index));
    }
}

pub(super) fn style_runs(spans: impl Iterator<Item = StructuredSpanOut>) -> Vec<StructuredSpanOut> {
    let mut runs: Vec<StructuredSpanOut> = Vec::new();
    for span in spans {
        match runs.last_mut() {
            Some(run)
                if run.size == span.size && run.bold == span.bold && run.italic == span.italic =>
            {
                run.text.push_str(&span.text);
                run.bbox = match (run.bbox.take(), span.bbox) {
                    (Some(a), Some(b)) => Some(vec![
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ]),
                    (a, b) => a.or(b),
                };
            }
            _ => runs.push(span),
        }
    }
    runs
}
