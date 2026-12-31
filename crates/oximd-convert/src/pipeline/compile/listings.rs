mod algorithms;
mod logic;

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use oximd_core::{
    Bbox, BlockKind, BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    bbox_union, number_blocks,
};

pub(crate) use algorithms::group_typeset_algorithms;
pub(crate) use logic::separate_clauses;

const LINE_PITCH_EM: RangeInclusive<f64> = 0.8..=1.9;
const BLANK_LINE_STEPS: RangeInclusive<f64> = 1.3..=2.7;
const STEP_TOLERANCE: f64 = 0.15;
const GRID_TOLERANCE: f64 = 0.02;
const SIZE_TOLERANCE: f64 = 0.15;
const CODE_SIZE_TOLERANCE: f64 = 0.05;
const DEFAULT_PITCH_EM: f64 = 1.2;
const SPREAD_SHARE: f64 = 0.25;

#[derive(Clone, Copy)]
struct PlacedLine {
    baseline: f64,
    /// None where a remark set in the text font fills the line, which does not tell the size of the
    /// listing.
    size: Option<f64>,
    in_code_font: bool,
}

impl PlacedLine {
    fn matches_size(self, other: Self) -> bool {
        let tolerance = if self.in_code_font || other.in_code_font {
            CODE_SIZE_TOLERANCE
        } else {
            SIZE_TOLERANCE
        };
        self.size
            .zip(other.size)
            .is_none_or(|(one, another)| (one - another).abs() <= one * tolerance)
    }
}

struct ListingRhythm {
    pitch_em: f64,
    blank_steps: RangeInclusive<f64>,
}

impl ListingRhythm {
    fn of(pages: &[StructuredPageRecord]) -> Self {
        let listings = || pages.iter().flatten().filter(|block| is_listing(block));
        let pitches = listings().flat_map(|block| {
            line_steps(&placed_lines(block))
                .map(|(step, size)| step / size)
                .collect::<Vec<f64>>()
        });
        let mut rhythm = Self {
            pitch_em: median(pitches.collect()).unwrap_or(DEFAULT_PITCH_EM),
            blank_steps: 2.0..=2.0,
        };
        let within = listings().flat_map(|block| {
            let lines = placed_lines(block);
            let pitch = median(line_steps(&lines).map(|(step, _)| step).collect());
            lines
                .windows(2)
                .filter_map(|pair| {
                    let pitch = pitch.or_else(|| Some(pair[0].size? * rhythm.pitch_em))?;
                    Some((pair[1].baseline - pair[0].baseline) / pitch)
                })
                .collect::<Vec<f64>>()
        });
        let between = pages
            .iter()
            .flat_map(|page| page.windows(2))
            .filter_map(|pair| rhythm.steps_between(&pair[0], &pair[1]));
        let mut seen: BTreeMap<i64, usize> = BTreeMap::new();
        for steps in within.chain(between) {
            if BLANK_LINE_STEPS.contains(&steps) {
                *seen.entry((steps * 10.0).round() as i64).or_default() += 1;
            }
        }
        if let Some((&mode, &times)) = seen.iter().max_by_key(|&(_, times)| *times) {
            let common = |tenths: i64| {
                seen.get(&tenths)
                    .is_some_and(|&count| count as f64 >= times as f64 * SPREAD_SHARE)
            };
            let (mut low, mut high) = (mode, mode);
            while common(low - 1) {
                low -= 1;
            }
            while common(high + 1) {
                high += 1;
            }
            rhythm.blank_steps = low as f64 / 10.0..=high as f64 / 10.0;
        }
        rhythm
    }

    fn steps_between(
        &self,
        above: &StructuredBlockRecord,
        below: &StructuredBlockRecord,
    ) -> Option<f64> {
        if !is_listing(above) || !is_listing(below) {
            return None;
        }
        if is_beside(above, below) {
            return None;
        }
        let (upper, lower) = (placed_lines(above), placed_lines(below));
        let (last, first) = (*upper.last()?, *lower.first()?);
        let own_steps = line_steps(&upper).chain(line_steps(&lower));
        let own_pitch = median(own_steps.map(|(step, _)| step).collect());
        let pitch = own_pitch.or_else(|| Some(last.size.or(first.size)? * self.pitch_em))?;
        let steps = (first.baseline - last.baseline) / pitch;
        let is_on_the_next_line = last.in_code_font
            && first.in_code_font
            && own_pitch.is_some()
            && (steps - 1.0).abs() <= GRID_TOLERANCE;
        (is_on_the_next_line || last.matches_size(first)).then_some(steps)
    }

    fn blank_lines_in(&self, steps: f64) -> Option<usize> {
        let (low, high) = (*self.blank_steps.start(), *self.blank_steps.end());
        [(1.0, 1.0, 0), (low, high, 1), (2.0, 2.0, 1), (3.0, 3.0, 2)]
            .into_iter()
            .find(|&(low, high, _)| steps >= low - STEP_TOLERANCE && steps <= high + STEP_TOLERANCE)
            .map(|(.., blank)| blank)
    }
}

fn is_listing(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none() && block.role == Some(BlockRole::Code)
}

fn source_path(line: &StructuredLineRecord) -> bool {
    let text = line.text.trim();
    let Some((domain, path)) = text.split_once('/') else {
        return false;
    };
    domain.contains('.')
        && !path.is_empty()
        && !text.contains(char::is_whitespace)
        && domain
            .split('.')
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        && !line.spans.is_empty()
        && line.spans.iter().all(|s| s.italic)
}

pub(crate) fn separate_source_paths(page: &mut StructuredPageRecord) {
    let mut updated = false;
    for i in (0..page.len()).rev() {
        let block = &page[i];
        if block.table_grid.is_some()
            || !block.lines.first().is_some_and(source_path)
            || block.raw_lines.len() != block.lines.len()
        {
            continue;
        }
        let Some(code) = block
            .lines
            .get(1)
            .or_else(|| page.get(i + 1)?.lines.first())
        else {
            continue;
        };
        if !code.spans.iter().any(|s| s.is_monospace && !s.italic) {
            continue;
        }
        if block.lines.len() > 1 {
            let tail = page[i].split_off_lines(1);
            page.insert(i + 1, tail);
            updated = true;
        }
        page[i].role = Some(BlockRole::ListingSource);
    }
    if updated {
        number_blocks(page);
    }
}

fn is_beside(block: &StructuredBlockRecord, other: &StructuredBlockRecord) -> bool {
    matches!(
        (ink_box(block), ink_box(other)),
        (Some((left, _, right, _)), Some((start, _, end, _))) if left >= end || start >= right
    )
}

pub(crate) fn ink_box(block: &StructuredBlockRecord) -> Option<Bbox> {
    block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| !span.text.trim().is_empty())
        .filter_map(|span| span.bbox)
        .reduce(bbox_union)
        .or(block.bbox)
}

fn placed_lines(block: &StructuredBlockRecord) -> Vec<PlacedLine> {
    block
        .lines
        .iter()
        .filter_map(|line| {
            let main = line
                .spans
                .iter()
                .filter(|span| span.bbox.is_some() && !span.text.trim().is_empty())
                .max_by_key(|span| (span.is_monospace, span.text.trim().len()))?;
            let is_remark = !main.is_monospace && oximd_markdown::holds_a_remark(line);
            Some(PlacedLine {
                baseline: main.bbox?.3,
                size: (!is_remark).then_some(main.size),
                in_code_font: main.is_monospace || is_remark,
            })
        })
        .collect()
}

fn line_steps(lines: &[PlacedLine]) -> impl Iterator<Item = (f64, f64)> + '_ {
    lines
        .windows(2)
        .filter(|pair| pair[0].matches_size(pair[1]))
        .filter_map(|pair| {
            let size = pair[0].size.or(pair[1].size)?;
            Some((pair[1].baseline - pair[0].baseline, size))
        })
        .filter(|(step, size)| LINE_PITCH_EM.contains(&(step / size)))
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    let middle = values.len() / 2;
    (!values.is_empty()).then(|| *values.select_nth_unstable_by(middle, f64::total_cmp).1)
}

struct NumberedLine<'a> {
    number: u32,
    body: &'a str,
    left: f64,
    baseline: f64,
    size: f64,
}

fn numbered_line(line: &StructuredLineRecord) -> Option<NumberedLine<'_>> {
    let (label, body) = line.text.trim().split_once(char::is_whitespace)?;
    let first = line.spans.first()?;
    let (left, _, _, baseline) = first.bbox?;
    Some(NumberedLine {
        number: label.parse().ok()?,
        body: body.trim_start(),
        left,
        baseline,
        size: first.size,
    })
}

fn numbered_closers(above: &StructuredBlockRecord, below: &StructuredBlockRecord) -> usize {
    if !is_listing(above)
        || below.table_grid.is_some()
        || !matches!(below.role, None | Some(BlockRole::Paragraph))
        || below.lines.len() != below.raw_lines.len()
    {
        return 0;
    }
    let [.., a, b] = above.lines.as_slice() else {
        return 0;
    };
    let (Some(prev), Some(last)) = (numbered_line(a), numbered_line(b)) else {
        return 0;
    };
    let pitch = last.baseline - prev.baseline;
    if prev.number.checked_add(1) != Some(last.number)
        || (last.left - prev.left).abs() >= last.size
        || !LINE_PITCH_EM.contains(&(pitch / last.size))
    {
        return 0;
    }
    let mut number = last.number;
    let mut baseline = last.baseline;
    for next in below.lines.iter().map_while(numbered_line) {
        if number.checked_add(1) != Some(next.number)
            || (last.left - next.left).abs() >= last.size
            || !(0.7..=1.4).contains(&((next.baseline - baseline) / pitch))
            || !next.body.starts_with(['}', ']', ')', '>'])
            || !next
                .body
                .chars()
                .all(|ch| ch.is_whitespace() || "}])>;,".contains(ch))
        {
            break;
        }
        number = next.number;
        baseline = next.baseline;
    }
    (number - last.number) as usize
}

pub(crate) fn rejoin_listings_split_at_blank_lines(pages: &mut [StructuredPageRecord]) {
    let rhythm = ListingRhythm::of(pages);
    for page in pages {
        let mut rejoined: StructuredPageRecord = Vec::with_capacity(page.len());
        for mut block in page.drain(..) {
            if !is_listing(&block) {
                if let Some(above) = rejoined.last_mut() {
                    let count = numbered_closers(above, &block);
                    if count > 0 {
                        let rest =
                            (block.lines.len() > count).then(|| block.split_off_lines(count));
                        append(above, block, 0);
                        rejoined.extend(rest);
                        continue;
                    }
                }
                rejoined.push(block);
                continue;
            }
            let above = rejoined
                .iter_mut()
                .rev()
                .find(|above| !is_beside(above, &block));
            let blank_lines = above
                .as_deref()
                .and_then(|above| rhythm.steps_between(above, &block))
                .and_then(|steps| rhythm.blank_lines_in(steps));
            match (blank_lines, above) {
                (Some(blank_lines), Some(above)) => append(above, block, blank_lines),
                _ => rejoined.push(block),
            }
        }
        number_blocks(&mut rejoined);
        *page = rejoined;
    }
}

fn append(above: &mut StructuredBlockRecord, below: StructuredBlockRecord, blank_lines: usize) {
    append_lines(above, below, blank_lines);
    above.text = above.raw_lines.join("\n");
}

fn append_lines(
    above: &mut StructuredBlockRecord,
    below: StructuredBlockRecord,
    blank_lines: usize,
) {
    let size = above.line_sizes.last().copied().unwrap_or_default();
    above
        .raw_lines
        .extend(std::iter::repeat_n(String::new(), blank_lines));
    above
        .line_sizes
        .extend(std::iter::repeat_n(size, blank_lines));
    above.lines.extend(std::iter::repeat_n(
        StructuredLineRecord::default(),
        blank_lines,
    ));
    above.raw_lines.extend(below.raw_lines);
    above.line_sizes.extend(below.line_sizes);
    above.lines.extend(below.lines);
    above.bbox = above.bbox.zip(below.bbox).map(|(a, b)| bbox_union(a, b));
}

pub(crate) fn join_scanned_code(page: StructuredPageRecord) -> StructuredPageRecord {
    if !page.iter().any(|b| b.text.contains('{')) {
        return page;
    }
    let mut blocks = page.into_iter();
    let mut result = Vec::with_capacity(blocks.len());
    while let Some(mut first) = blocks.next() {
        if let Some(count) = scanned_body(&first, blocks.as_slice()) {
            for next in blocks.by_ref().take(count) {
                append_lines(&mut first, next, 0);
            }
            first.text = first.raw_lines.join("\n");
            first.role = Some(BlockRole::Code);
        }
        first.index = result.len();
        result.push(first);
    }
    result
}

fn scanned_body(first: &StructuredBlockRecord, rest: &[StructuredBlockRecord]) -> Option<usize> {
    if !first.text.contains('{') {
        return None;
    }
    let mut levels = Vec::new();
    let mut previous = None;
    let mut statements = 0;
    let mut anchor = false;
    for (index, block) in std::iter::once(first).chain(rest).enumerate() {
        if block.table_grid.is_some()
            || block.raw_lines.len() != block.lines.len()
            || block.lines.is_empty()
        {
            return None;
        }
        for (n, line) in block.lines.iter().enumerate() {
            let text = line.text.trim();
            let span = line.spans.first()?;
            let (left, _, _, baseline) = span.bbox?;
            let em = span.size;
            if let Some(y) = previous
                && !(0.4..=2.5).contains(&((baseline - y) / em))
            {
                return None;
            }
            previous = Some(baseline);
            let signal = oximd_markdown::code_line_signals(text, 0.);
            anchor |= signal.is_strong && signal.structural;
            if text.starts_with('}') {
                let margin: f64 = levels.pop()?;
                if (margin - left).abs() > em {
                    return None;
                }
                if levels.is_empty() && !text.ends_with('{') {
                    return (anchor
                        && statements >= 2
                        && n + 1 == block.lines.len()
                        && matches!(text, "}" | "};"))
                    .then_some(index);
                }
            }
            if text.ends_with('{') {
                levels.push(left);
            } else if text.ends_with(';') {
                statements += 1;
            } else if !(signal.is_code || signal.notation || text.ends_with("*/")) {
                return None;
            }
        }
        if levels.is_empty() {
            return None;
        }
    }
    None
}

#[derive(Default)]
pub(crate) struct ListingTurn {
    pub(crate) continued: Option<(usize, Vec<StructuredLineRecord>)>,
    pub(crate) taken: Option<usize>,
}

impl ListingTurn {
    pub(crate) fn lines<'a>(
        &'a self,
        item: usize,
        block: &'a StructuredBlockRecord,
    ) -> &'a [StructuredLineRecord] {
        self.continued
            .as_ref()
            .filter(|(index, _)| *index == item)
            .map_or(&block.lines, |(_, lines)| lines.as_slice())
    }
}

pub(crate) fn listings_over_page_breaks(
    pages: &[StructuredPageRecord],
    kinds: &[Vec<BlockKind>],
) -> Vec<ListingTurn> {
    let mut turns: Vec<ListingTurn> = pages.iter().map(|_| ListingTurn::default()).collect();
    let margins = [0, 1].map(|side| usual_left_edge(pages, kinds, side));
    for next in (1..pages.len().min(kinds.len())).rev() {
        let page = next - 1;
        let printed = |page: usize| {
            pages[page]
                .iter()
                .zip(&kinds[page])
                .enumerate()
                .filter(|(_, (block, kind))| {
                    !matches!(kind, BlockKind::Furniture | BlockKind::Footnote)
                        && (block.table_grid.is_some() || !block.text.trim().is_empty())
                })
                .map(|(index, (block, kind))| (index, block, *kind))
        };
        let (Some((last, above, BlockKind::Code)), Some((first, below, BlockKind::Code))) =
            (printed(page).next_back(), printed(next).next())
        else {
            continue;
        };
        let (Some(above_box), Some(below_box)) = (above.bbox, below.bbox) else {
            continue;
        };
        let same_size = placed_lines(above)
            .last()
            .zip(placed_lines(below).first())
            .is_some_and(|(last, first)| last.matches_size(*first));
        if !same_size {
            continue;
        }
        let mut lines = below.lines.clone();
        if turns[next]
            .continued
            .as_ref()
            .is_some_and(|(listing, _)| *listing == first)
        {
            lines.extend(
                turns[next]
                    .continued
                    .take()
                    .into_iter()
                    .flat_map(|(_, rest)| rest),
            );
        }
        let across = match (margins[page % 2], margins[next % 2]) {
            (Some(here), Some(there)) => here - there,
            _ => 0.0,
        };
        move_lines(&mut lines, across, above_box.3 - below_box.1);
        turns[next].taken = Some(first);
        turns[page].continued = Some((last, lines));
    }
    for (page, turn) in pages.iter().zip(&mut turns) {
        if let Some((start, rest)) = turn.continued.as_mut() {
            let mut lines = page[*start].lines.clone();
            lines.append(rest);
            *rest = lines;
        }
    }
    turns
}

fn move_lines(lines: &mut [StructuredLineRecord], across: f64, down: f64) {
    for (x0, y0, x1, y1) in lines
        .iter_mut()
        .flat_map(|line| &mut line.spans)
        .filter_map(|span| span.bbox.as_mut())
    {
        *x0 += across;
        *x1 += across;
        *y0 += down;
        *y1 += down;
    }
}

fn usual_left_edge(
    pages: &[StructuredPageRecord],
    kinds: &[Vec<BlockKind>],
    side: usize,
) -> Option<f64> {
    let mut chars_at: BTreeMap<i64, usize> = BTreeMap::new();
    for (page, kinds) in pages.iter().zip(kinds).skip(side).step_by(2) {
        for (block, _) in page
            .iter()
            .zip(kinds)
            .filter(|(_, kind)| **kind == BlockKind::Paragraph)
        {
            if let Some((left, ..)) = block.bbox {
                *chars_at.entry(left.round() as i64).or_default() += block.text.len();
            }
        }
    }
    chars_at
        .into_iter()
        .max_by_key(|&(_, chars)| chars)
        .map(|(left, _)| left as f64)
}

#[cfg(test)]
mod tests;
