//! Parts the text of a page into its columns.
//!
//! A gutter is a clear stretch between words that runs down through the rows. One is taken at a
//! time, the longest of those that part columns, and the same is done again above it, on its
//! left, on its right and below it. There the rows are made anew, so that lines of two columns
//! never share one, however close their baselines are.

use super::*;

mod across;
mod blanks;
mod drawn_lines;
mod evidence;
mod follow;
mod sides;

pub(super) use drawn_lines::DrawnLines;
use evidence::{Candidate, Facts, Verdict};
use follow::Band;
use sides::{quantile, usual_size};

const MAX_DEPTH: usize = 6;
const MIN_COLUMN_ROWS: usize = 3;
pub(super) const COLUMN_MARGIN_TOLERANCE_EM: f64 = 0.25;
const LEVEL_MAX_EM: f64 = 0.08;
const NEIGHBOUR_MAX_EM: f64 = 1.0;
const HEAD_GAP_EM: f64 = 3.0;
const HEAD_GAP_STEPS: f64 = 1.5;

pub(super) struct Region<'s> {
    pub(super) rows: Vec<Row<'s>>,
    pub(super) index: bool,
}

#[derive(Default)]
pub(super) struct PageLayout<'s> {
    pub(super) regions: Vec<Region<'s>>,
    pub(super) ornaments: Vec<&'s TextSpanOut>,
}

impl<'s> PageLayout<'s> {
    pub(super) fn of(spans: &[&'s TextSpanOut], body: f64, drawn: &DrawnLines) -> Self {
        let (blanks, ink): (Vec<_>, Vec<_>) = spans
            .iter()
            .copied()
            .partition(|span| span.text.trim().is_empty());
        let mut layout = Self::default();
        layout.part(ink, &Sheet { body, drawn }, &[], false, 0);
        blanks::put_back(&mut layout.regions, blanks);
        layout
    }

    fn part(
        &mut self,
        spans: Vec<&'s TextSpanOut>,
        sheet: &Sheet,
        proved: &[Facts],
        index: bool,
        depth: usize,
    ) {
        if spans.is_empty() {
            return;
        }
        let rows = strict_rows(spans, sheet.body, &mut self.ornaments);
        let columns = (depth <= MAX_DEPTH && rows.len() >= MIN_COLUMN_ROWS)
            .then(|| sheet.columns_of(&rows, proved))
            .flatten();
        let Some(Columns {
            above,
            left,
            right,
            below,
            are_an_index,
            proved,
        }) = columns
        else {
            self.regions.push(Region { rows, index });
            return;
        };
        let mut part = |spans, index| self.part(spans, sheet, &proved, index, depth + 1);
        part(above, index);
        part(left, index || are_an_index);
        part(right, index || are_an_index);
        part(below, index);
    }
}

struct Columns<'s> {
    above: Vec<&'s TextSpanOut>,
    left: Vec<&'s TextSpanOut>,
    right: Vec<&'s TextSpanOut>,
    below: Vec<&'s TextSpanOut>,
    are_an_index: bool,
    proved: Vec<Facts>,
}

impl Columns<'_> {
    fn join_the_text_beside_notes(&mut self, on_the_left: bool) {
        if on_the_left {
            self.right.append(&mut self.below);
        } else {
            self.above.append(&mut self.left);
        }
    }
}

struct Sheet<'a> {
    body: f64,
    drawn: &'a DrawnLines,
}

impl Sheet<'_> {
    fn columns_of<'s>(&self, rows: &[Row<'s>], proved: &[Facts]) -> Option<Columns<'s>> {
        let mut candidates: Vec<Candidate> = follow::gutters(rows, self.body, self.drawn)
            .into_iter()
            .flat_map(|gutter| across::split_at_lines(rows, gutter))
            .filter_map(|gutter| evidence::weigh(rows, gutter, self.drawn))
            .collect();
        evidence::prove_together(&mut candidates, proved);
        candidates.retain(|candidate| candidate.verdict != Verdict::Unproved);
        let best = candidates.iter().rev().max_by_key(|candidate| {
            let pairs = candidate.facts.tally.pairs;
            (candidate.gutter.rows().len(), pairs.apart, pairs.level)
        })?;
        let parted = rows_parted(rows, best);
        let (left, right): (Vec<_>, Vec<_>) =
            parted.clone().map(|at| best.gutter.cut(rows, at)).unzip();
        let is_index = |side: &[&[&TextSpanOut]]| {
            let lines: Vec<_> = side
                .iter()
                .copied()
                .filter(|line| !line.is_empty())
                .collect();
            reads_as_index(&lines, best.facts.size)
        };
        let spans_of =
            |rows: &[Row<'s>]| rows.iter().flat_map(|(_, spans)| spans).copied().collect();
        let mut columns = Columns {
            above: spans_of(&rows[..parted.start]),
            below: spans_of(&rows[parted.end..]),
            are_an_index: is_index(&left) && is_index(&right),
            left: left.concat(),
            right: right.concat(),
            proved: proved
                .iter()
                .copied()
                .chain(candidates.iter().map(|candidate| candidate.facts))
                .collect(),
        };
        if let Verdict::Notes { on_the_left } = best.verdict {
            columns.join_the_text_beside_notes(on_the_left);
        }
        Some(columns)
    }
}

fn rows_parted(rows: &[Row], candidate: &Candidate) -> std::ops::Range<usize> {
    let std::ops::Range { mut start, mut end } = candidate.gutter.rows();
    if let Verdict::Notes { on_the_left } = candidate.verdict {
        let has_a_note = |&at: &usize| {
            let (left, right) = candidate.gutter.cut(rows, at);
            let notes = if on_the_left { left } else { right };
            !notes.is_empty()
        };
        let first = (start..end).find(has_a_note).unwrap_or(start);
        let last = (start..end).rev().find(has_a_note).unwrap_or(first);
        return first..last + 1;
    }
    let step = |above: usize| (rows[above].0 - rows[above + 1].0).abs();
    let usual = quantile((start..end - 1).map(step).collect(), 0.5);
    let set_off = |above: usize| {
        let size = usual_size(&rows[above].1).max(usual_size(&rows[above + 1].1));
        step(above) > (HEAD_GAP_EM * size).max(HEAD_GAP_STEPS * usual)
    };
    while end - start > 1 && set_off(start) {
        start += 1;
    }
    while end - start > 1 && set_off(end - 2) {
        end -= 1;
    }
    start..end
}
