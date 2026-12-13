use super::follow::gaps_between_spans;
use super::*;

pub(super) const MIN_WORDED_LETTERS: usize = 5;
const MIN_SIZE_PT: f64 = 0.5;
const PILE_MIN_SHARE: f64 = 0.5;
const RIGHT_EDGE_SHARE: f64 = 0.8;
const NEXT_LINE_MAX_EM: f64 = 2.2;
const BLANK_EM: f64 = 0.25;
const FULL_LINE_SLACK_EM: f64 = 0.1;

pub(super) type Piece<'a, 's> = &'a [&'s TextSpanOut];

pub(super) fn word_count(piece: Piece) -> usize {
    let mut words = 0;
    let mut open: Option<f64> = None;
    for span in piece {
        let goes_on = open.is_some_and(|end| span.ink_x - end < span.size * WORD_GAP_EM)
            && !span.text.starts_with(char::is_whitespace);
        let written = span.text.split_whitespace().count();
        words += written.saturating_sub(usize::from(goes_on));
        open = (!span.text.ends_with(char::is_whitespace)).then(|| ink_end(span));
    }
    words
}

pub(super) fn usual_size<'a, 's: 'a>(spans: impl IntoIterator<Item = &'a &'s TextSpanOut>) -> f64 {
    let mut sizes: Vec<(f64, (usize, usize))> = Vec::new();
    for span in spans {
        let tenths = (span.size * 10.0).round_ties_even();
        let chars = visible_chars(span);
        match sizes.iter_mut().find(|(size, _)| *size == tenths) {
            Some((_, (total, count))) => {
                *total += chars;
                *count += 1;
            }
            None => sizes.push((tenths, (chars, 1))),
        }
    }
    sizes
        .iter()
        .rev()
        .max_by_key(|(_, weight)| *weight)
        .map_or(MIN_SIZE_PT, |(tenths, _)| (tenths / 10.0).max(MIN_SIZE_PT))
}

pub(super) fn quantile(mut values: Vec<f64>, share: f64) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let at = (share * values.len().saturating_sub(1) as f64) as usize;
    values.get(at).copied().unwrap_or(0.0)
}

pub(super) fn next_to_the_gutter<'a, 's>(
    line: Piece<'a, 's>,
    size: f64,
    on_the_left: bool,
) -> Piece<'a, 's> {
    let mut breaks = gaps_between_spans(line, size).map(|(at, _)| at);
    if on_the_left {
        &line[breaks.last().unwrap_or(0)..]
    } else {
        &line[..breaks.next().unwrap_or(line.len())]
    }
}

pub(super) fn common_start(lines: &[Piece], size: f64) -> (f64, usize) {
    let mut starts: Vec<f64> = lines
        .iter()
        .filter_map(|line| line.first())
        .map(|span| span.ink_x)
        .collect();
    starts.sort_unstable_by(f64::total_cmp);
    let slack = COLUMN_MARGIN_TOLERANCE_EM * size;
    let shared_by = |place: f64| {
        let from = starts.partition_point(|start| place - start > slack);
        let to = starts.partition_point(|start| start - place <= slack);
        to.saturating_sub(from)
    };
    starts
        .iter()
        .rev()
        .map(|&start| (start, shared_by(start)))
        .max_by_key(|&(_, count)| count)
        .unwrap_or((0.0, 0))
}

fn piles<'a, 's>(lines: &[Piece<'a, 's>]) -> Vec<Vec<Piece<'a, 's>>> {
    let mut piles: Vec<((f64, f64), Vec<Piece>)> = Vec::new();
    for &line in lines {
        let (Some(first), Some(last)) = (line.first(), line.last()) else {
            continue;
        };
        let (left, right) = (first.ink_x, ink_end(last));
        let holds = |&(pile_left, pile_right): &(f64, f64)| {
            pile_right.min(right) - pile_left.max(left)
                >= PILE_MIN_SHARE * (pile_right - pile_left).min(right - left)
        };
        match piles.iter_mut().find(|(extent, _)| holds(extent)) {
            Some((extent, pile)) => {
                *extent = (extent.0.min(left), extent.1.max(right));
                pile.push(line);
            }
            None => piles.push(((left, right), vec![line])),
        }
    }
    piles.into_iter().map(|(_, pile)| pile).collect()
}

pub(super) fn wrapped_lines(lines: &[Piece], size: f64) -> (usize, usize) {
    let (mut wrapped, mut followed) = (0, 0);
    for pile in piles(lines) {
        let ends = pile.iter().map(|line| end_of(line)).collect();
        let right = quantile(ends, RIGHT_EDGE_SHARE);
        for pair in pile.windows(2) {
            let step = pair[0][0].y - pair[1][0].y;
            if step > NEXT_LINE_MAX_EM * size || letters(pair[0]) < MIN_TEXT_LETTERS {
                continue;
            }
            followed += 1;
            let needed = end_of(pair[0]) + BLANK_EM * size + first_word_width(pair[1]);
            wrapped += usize::from(needed > right - FULL_LINE_SLACK_EM * size);
        }
    }
    (wrapped, followed)
}

fn end_of(line: Piece) -> f64 {
    line.last().map_or(f64::NEG_INFINITY, |span| ink_end(span))
}

#[derive(Clone, Copy, Default)]
pub(super) struct Pairs {
    pub(super) level: usize,
    pub(super) apart: usize,
}

impl Pairs {
    pub(super) fn of(left: &[Piece], right: &[Piece], size: f64) -> Self {
        let heights = |lines: &[Piece]| -> Vec<f64> {
            let mut heights: Vec<f64> = lines.iter().map(|line| baseline_of(line, 0.0)).collect();
            heights.sort_unstable_by(f64::total_cmp);
            heights
        };
        let (left, right) = (heights(left), heights(right));
        let is_near = |y: f64, other: f64| y < other && other - y <= NEXT_LINE_MAX_EM * size;
        let opens = |heights: &[f64], y: f64| !heights.iter().any(|&other| is_near(y, other));
        let ends = |heights: &[f64], y: f64| !heights.iter().any(|&other| is_near(other, y));
        let mut found = Self::default();
        let mut labels = 0;
        for &y in &left {
            let other = nearest(&right, y);
            let distance = (other - y).abs();
            if distance <= LEVEL_MAX_EM * size {
                found.level += 1;
            } else if distance <= NEIGHBOUR_MAX_EM * size
                && (nearest(&left, other) - other).abs() > LEVEL_MAX_EM * size
            {
                let is_label = opens(&left, y)
                    && opens(&right, other)
                    && (ends(&left, y) || ends(&right, other));
                labels += usize::from(is_label);
                found.apart += usize::from(!is_label);
            }
        }
        let entries = [&left, &right].map(|side| side.iter().filter(|&&y| opens(side, y)).count());
        let rows = found.level + labels;
        if rows * 2 > entries[0].max(entries[1]) && rows > found.apart * 2 {
            found.level = rows;
        } else {
            found.apart += labels;
        }
        found
    }

    pub(super) fn plus(self, other: Self) -> Self {
        Self {
            level: self.level + other.level,
            apart: self.apart + other.apart,
        }
    }

    pub(super) fn all(self) -> usize {
        self.level + self.apart
    }
}

fn nearest(heights: &[f64], y: f64) -> f64 {
    let at = heights.partition_point(|&height| height < y);
    [at.checked_sub(1), Some(at)]
        .into_iter()
        .flatten()
        .filter_map(|at| heights.get(at).copied())
        .min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()))
        .unwrap_or(f64::INFINITY)
}
