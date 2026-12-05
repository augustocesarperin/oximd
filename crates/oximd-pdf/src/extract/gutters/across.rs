use super::follow::Gutter;
use super::sides::{MIN_WORDED_LETTERS, Piece, quantile, usual_size};
use super::*;

const OWN_PACE_RATIO: f64 = 1.5;
const USUAL_GAP_SHARE: f64 = 0.7;
const USUAL_WORD_GAP_EM: f64 = 0.3;
const WORD_GAPS_EM: (f64, f64) = (0.1, 1.0);
const EDGE_MIN_SHARE: f64 = 0.1;
const EDGE_SLACK_PT: f64 = 0.01;

pub(super) fn split_at_lines(rows: &[Row], gutter: Gutter) -> Vec<Gutter> {
    let cuts = || gutter.rows().map(|at| (at, gutter.cut(rows, at)));
    let starts: Vec<f64> = cuts()
        .filter_map(|(_, (_, right))| right.first())
        .map(|span| span.ink_x)
        .collect();
    let both: Vec<Across> = cuts()
        .filter_map(|(at, (left, right))| Across::of(at, left, right))
        .collect();
    if both.is_empty() {
        return vec![gutter];
    }
    let size = usual_size(
        both.iter()
            .flat_map(|across| across.left.iter().chain(across.right)),
    );
    let edge = side_edge(starts, size);
    let usual = quantile(both.iter().map(Across::gap).collect(), 0.5);
    let mut parts = Vec::new();
    let mut start = gutter.rows().start;
    let crossed = both
        .iter()
        .filter(|across| across.goes_on(edge, usual, size))
        .map(|across| across.at)
        .chain([gutter.rows().end]);
    for end in crossed {
        if end - start >= MIN_COLUMN_ROWS {
            parts.push(gutter.part(start..end));
        }
        start = end + 1;
    }
    parts
}

struct Across<'r, 's> {
    at: usize,
    left: Piece<'r, 's>,
    right: Piece<'r, 's>,
    left_end: f64,
    right_start: f64,
}

impl<'r, 's> Across<'r, 's> {
    fn of(at: usize, left: Piece<'r, 's>, right: Piece<'r, 's>) -> Option<Self> {
        Some(Self {
            at,
            left,
            right,
            left_end: ink_end(left.last()?),
            right_start: right.first()?.ink_x,
        })
    }

    fn gap(&self) -> f64 {
        self.right_start - self.left_end
    }

    fn goes_on(&self, edge: f64, usual: f64, size: f64) -> bool {
        let inside = edge - COLUMN_MARGIN_TOLERANCE_EM * size;
        let ordinary = (OWN_PACE_RATIO * self.word_gap(size)).min(USUAL_GAP_SHARE * usual);
        (self.right_start < inside || self.left_end > inside)
            && self.gap() <= ordinary
            && letters(self.left).min(letters(self.right)) >= MIN_WORDED_LETTERS
    }

    fn word_gap(&self, size: f64) -> f64 {
        let (narrowest, widest) = (WORD_GAPS_EM.0 * size, WORD_GAPS_EM.1 * size);
        let mut gaps: Vec<f64> = [self.left, self.right]
            .into_iter()
            .flat_map(|side| side.windows(2))
            .map(|pair| pair[1].ink_x - ink_end(pair[0]))
            .filter(|&gap| narrowest < gap && gap < widest)
            .collect();
        gaps.sort_unstable_by(f64::total_cmp);
        gaps.get(gaps.len() / 2)
            .copied()
            .unwrap_or(USUAL_WORD_GAP_EM * size)
    }
}

fn side_edge(mut starts: Vec<f64>, size: f64) -> f64 {
    starts.sort_unstable_by(f64::total_cmp);
    let least = (EDGE_MIN_SHARE * starts.len() as f64).max(MIN_COLUMN_ROWS as f64);
    let shared_by = |edge: f64| {
        let from = starts.partition_point(|start| start - edge < -EDGE_SLACK_PT);
        let to = starts.partition_point(|start| start - edge <= COLUMN_MARGIN_TOLERANCE_EM * size);
        to.saturating_sub(from) as f64
    };
    starts
        .iter()
        .copied()
        .find(|&edge| shared_by(edge) >= least)
        .or_else(|| starts.first().copied())
        .unwrap_or(0.0)
}
