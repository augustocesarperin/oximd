use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use oximd_core::{
    Bbox, BlockKind, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, bbox_union,
};

const LINE_PITCH_EM: RangeInclusive<f64> = 0.8..=1.9;
const BLANK_LINE_STEPS: RangeInclusive<f64> = 1.3..=2.7;
const STEP_TOLERANCE: f64 = 0.15;
const SIZE_TOLERANCE: f64 = 0.15;
const DEFAULT_PITCH_EM: f64 = 1.2;
const SPREAD_SHARE: f64 = 0.25;

#[derive(Clone, Copy)]
struct PlacedLine {
    baseline: f64,
    size: f64,
}

impl PlacedLine {
    fn matches_size(self, other: Self) -> bool {
        (self.size - other.size).abs() <= self.size * SIZE_TOLERANCE
    }
}

struct ListingRhythm {
    pitch_em: f64,
    blank_steps: RangeInclusive<f64>,
}

impl ListingRhythm {
    fn of(pages: &[StructuredPageRecord]) -> Self {
        let listings = || pages.iter().flatten().filter(|block| is_listing(block));
        let pitches = listings().flat_map(|block| pitches_em(&placed_lines(block)));
        let mut rhythm = Self {
            pitch_em: median(pitches.collect()).unwrap_or(DEFAULT_PITCH_EM),
            blank_steps: 2.0..=2.0,
        };
        let within = listings().flat_map(|block| {
            let lines = placed_lines(block);
            let pitch = median(pitches_em(&lines)).unwrap_or(rhythm.pitch_em);
            lines
                .windows(2)
                .map(|pair| (pair[1].baseline - pair[0].baseline) / (pair[0].size * pitch))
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
        if !last.matches_size(first) {
            return None;
        }
        let mut pitches = pitches_em(&upper);
        pitches.extend(pitches_em(&lower));
        let pitch = median(pitches).unwrap_or(self.pitch_em) * last.size;
        Some((first.baseline - last.baseline) / pitch)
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
    block.table_grid.is_none() && block.semantic_role.as_deref() == Some("code")
}

fn is_beside(block: &StructuredBlockRecord, other: &StructuredBlockRecord) -> bool {
    matches!(
        (ink_box(block), ink_box(other)),
        (Some((left, _, right, _)), Some((start, _, end, _))) if left >= end || start >= right
    )
}

fn ink_box(block: &StructuredBlockRecord) -> Option<Bbox> {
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
                .max_by_key(|span| span.text.trim().len())?;
            Some(PlacedLine {
                baseline: main.bbox?.3,
                size: main.size,
            })
        })
        .collect()
}

fn pitches_em(lines: &[PlacedLine]) -> Vec<f64> {
    lines
        .windows(2)
        .map(|pair| (pair[1].baseline - pair[0].baseline) / pair[0].size)
        .filter(|pitch| LINE_PITCH_EM.contains(pitch))
        .collect()
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    let middle = values.len() / 2;
    (!values.is_empty()).then(|| *values.select_nth_unstable_by(middle, f64::total_cmp).1)
}

pub(super) fn rejoin_listings_split_at_blank_lines(pages: &mut [StructuredPageRecord]) {
    let rhythm = ListingRhythm::of(pages);
    for page in pages {
        let mut rejoined: StructuredPageRecord = Vec::with_capacity(page.len());
        for block in page.drain(..) {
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
        for (index, block) in rejoined.iter_mut().enumerate() {
            block.index = index;
        }
        *page = rejoined;
    }
}

fn append(above: &mut StructuredBlockRecord, below: StructuredBlockRecord, blank_lines: usize) {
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
    above.text = above.raw_lines.join("\n");
    above.bbox = above.bbox.zip(below.bbox).map(|(a, b)| bbox_union(a, b));
}

#[derive(Default)]
pub(super) struct ListingTurn {
    pub(super) continued: Option<(usize, Vec<StructuredLineRecord>)>,
    pub(super) taken: Option<usize>,
}

impl ListingTurn {
    pub(super) fn lines<'a>(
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

pub(super) fn listings_over_page_breaks(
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
mod tests {
    use super::*;
    use oximd_core::StructuredSpanRecord;

    fn block(role: &str, lines: &[(f64, f64, &str)]) -> StructuredBlockRecord {
        let records: Vec<StructuredLineRecord> = lines
            .iter()
            .map(|&(left, baseline, text)| StructuredLineRecord {
                text: text.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: text.to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: role == "code",
                    is_math: false,
                    bbox: Some((
                        left,
                        baseline - 10.0,
                        left + 6.0 * text.len() as f64,
                        baseline,
                    )),
                }],
                ..Default::default()
            })
            .collect();
        let raw_lines: Vec<String> = lines.iter().map(|(.., text)| text.to_string()).collect();
        StructuredBlockRecord {
            text: raw_lines.join("\n"),
            raw_lines,
            line_sizes: vec![10.0; lines.len()],
            bbox: records
                .iter()
                .filter_map(|line| line.spans[0].bbox)
                .reduce(bbox_union),
            lines: records,
            semantic_role: Some(role.to_string()),
            ..Default::default()
        }
    }

    fn two_routines(gap: f64) -> Vec<StructuredBlockRecord> {
        vec![
            block(
                "code",
                &[(72.0, 100.0, "read();"), (72.0, 112.0, "sort();")],
            ),
            block(
                "code",
                &[
                    (72.0, 112.0 + gap, "print();"),
                    (72.0, 124.0 + gap, "stop();"),
                ],
            ),
        ]
    }

    #[test]
    fn a_listing_is_joined_over_the_blank_lines_its_document_uses() {
        let mut half_lines = vec![two_routines(18.0), two_routines(18.0)];
        rejoin_listings_split_at_blank_lines(&mut half_lines);
        assert_eq!(half_lines[0].len(), 1);
        assert_eq!(
            half_lines[0][0].text,
            "read();\nsort();\n\nprint();\nstop();"
        );
        assert!(half_lines[0][0].lines_in_step());

        let mut whole_lines = vec![two_routines(24.0), two_routines(24.0), two_routines(18.0)];
        rejoin_listings_split_at_blank_lines(&mut whole_lines);
        let blocks: Vec<usize> = whole_lines.iter().map(Vec::len).collect();
        assert_eq!(blocks, [1, 1, 2]);
    }

    #[test]
    fn a_listing_is_joined_over_blank_lines_its_pages_stretch_apart() {
        let mut pages: Vec<StructuredPageRecord> =
            [16.8, 18.0, 19.2, 20.4, 21.6].map(two_routines).into();
        rejoin_listings_split_at_blank_lines(&mut pages);
        let blocks: Vec<usize> = pages.iter().map(Vec::len).collect();
        assert_eq!(blocks, [1, 1, 1, 1, 1]);
    }

    #[test]
    fn a_note_in_the_margin_does_not_split_the_listing_it_stands_beside() {
        let mut page = two_routines(12.0);
        page.insert(1, block("paragraph", &[(20.0, 112.0, "Beware")]));
        let mut pages = vec![page];
        rejoin_listings_split_at_blank_lines(&mut pages);
        let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
        assert_eq!(texts, ["read();\nsort();\nprint();\nstop();", "Beware"]);
    }

    #[test]
    fn a_listing_goes_on_over_the_page_at_its_own_indent() {
        let prose = |left: f64| block("paragraph", &[(left, 60.0, "The routine is short.")]);
        let pages = vec![
            vec![
                prose(50.0),
                block("code", &[(50.0, 700.0, "while (busy) {")]),
                block("furniture", &[(50.0, 760.0, "12")]),
            ],
            vec![
                block("code", &[(104.0, 80.0, "work();"), (80.0, 92.0, "}")]),
                prose(80.0),
            ],
        ];
        let kinds = [
            vec![BlockKind::Paragraph, BlockKind::Code, BlockKind::Furniture],
            vec![BlockKind::Code, BlockKind::Paragraph],
        ];

        let turns = listings_over_page_breaks(&pages, &kinds);

        assert_eq!(turns[1].taken, Some(0));
        let (listing, lines) = turns[0].continued.as_ref().unwrap();
        assert_eq!(*listing, 1);
        let lefts: Vec<f64> = lines
            .iter()
            .filter_map(|line| line.spans[0].bbox)
            .map(|(left, ..)| left)
            .collect();
        assert_eq!(lefts, [50.0, 74.0, 50.0]);
        assert!(lines[1].spans[0].bbox.unwrap().1 >= 700.0);
    }

    #[test]
    fn a_label_that_keeps_the_box_of_the_listing_it_was_split_from_still_stands_beside_it() {
        let mut label = block("paragraph", &[(20.0, 112.0, "Beware")]);
        label.bbox = Some((20.0, 90.0, 200.0, 112.0));
        let mut page = two_routines(12.0);
        page.insert(1, label);
        let mut pages = vec![page];
        rejoin_listings_split_at_blank_lines(&mut pages);
        assert_eq!(pages[0].len(), 2);
    }
}
