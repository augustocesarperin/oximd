//! Weighs whether a gutter parts columns of text.
//!
//! Two columns are two texts set on their own: their lines do not stand on the same baselines, or
//! the lines of both end because the next word did not fit. The cells of a table stand on the same
//! baselines and do not wrap at a common edge. Words set side by side in a type whose letters are
//! all as wide are one text, laid out with blanks, unless their baselines or frames tell them apart.

use super::follow::Gutter;
use super::sides::{
    MIN_WORDED_LETTERS, Piece, common_start, neighbours, next_to_the_gutter, quantile, usual_size,
    word_count, wrapped_lines,
};
use super::*;

const COLUMN_MIN_EM: f64 = 8.0;
const NOTES_MIN_EM: f64 = 3.0;
const NOTES_MAX_SHARE: f64 = 0.3;
const NOTES_MAX_SIZE_RATIO: f64 = 0.9;
const NOTES_MIN_APART_ROWS: usize = 2;
const NOTE_MIN_WORDS: usize = 3;
const SAME_SIZE_SHARE: f64 = 0.1;
const MIN_TEXT_ROWS: usize = 5;
const MIN_APART_ROWS: usize = 5;
const MIN_APART_SHARE: f64 = 0.3;
const MIN_WRAPPED_SHARE: f64 = 0.6;
const LONG_GUTTER_ROWS: usize = 12;
const EVEN_EDGE_SHARE: f64 = 0.9;
const WIDE_GUTTER_EM: f64 = 1.0;
const FRAMED_GUTTER_MIN_EM: f64 = 0.5;
const FRAME_MIN_LINES: usize = 3;
const FRAME_INSET_EM: f64 = 2.0;
const NARROW_ROWS_SHARE: f64 = 0.25;
const STRAY_LINES_SHARE: f64 = 0.1;
const SAME_PLACE_EM: f64 = 0.5;

#[derive(Clone, Copy, Default)]
struct SideTally {
    worded: usize,
    text: usize,
    wrapped: usize,
    followed: usize,
}

impl SideTally {
    fn plus(self, other: Self) -> Self {
        Self {
            worded: self.worded + other.worded,
            text: self.text + other.text,
            wrapped: self.wrapped + other.wrapped,
            followed: self.followed + other.followed,
        }
    }

    fn wraps(&self) -> bool {
        self.followed > 0 && self.wrapped as f64 >= MIN_WRAPPED_SHARE * self.followed as f64
    }

    fn is_wrapped_text(&self) -> bool {
        self.text >= MIN_TEXT_ROWS && self.wraps()
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Tally {
    left: SideTally,
    right: SideTally,
    pub(super) level: usize,
    pub(super) apart: usize,
}

impl Tally {
    fn plus(self, other: Self) -> Self {
        Self {
            left: self.left.plus(other.left),
            right: self.right.plus(other.right),
            level: self.level + other.level,
            apart: self.apart + other.apart,
        }
    }

    fn is_mostly_apart(&self) -> bool {
        self.apart as f64 >= MIN_APART_SHARE * (self.apart + self.level) as f64
    }

    fn stands_apart(&self) -> bool {
        self.left.worded.min(self.right.worded) >= MIN_TEXT_ROWS && self.apart >= MIN_APART_ROWS
    }

    fn wraps_on_both_sides(&self, clear: bool) -> bool {
        clear
            && self.level + self.apart >= MIN_TEXT_ROWS
            && self.left.is_wrapped_text()
            && self.right.is_wrapped_text()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Facts {
    pub(super) size: f64,
    starts: [f64; 2],
    clear: bool,
    pub(super) tally: Tally,
}

impl Facts {
    fn at_the_place_of(&self, other: &Self) -> bool {
        self.starts
            .iter()
            .zip(other.starts)
            .all(|(start, other)| (start - other).abs() <= SAME_PLACE_EM * self.size)
            && (self.size - other.size).abs() <= SAME_SIZE_SHARE * self.size
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    Columns,
    Notes { on_the_left: bool },
    Unproved,
}

pub(super) struct Candidate {
    pub(super) gutter: Gutter,
    pub(super) facts: Facts,
    pub(super) verdict: Verdict,
}

struct Side<'a, 's> {
    lines: Vec<Piece<'a, 's>>,
    band: Band,
    heights: (f64, f64),
    size: f64,
    start: f64,
    aligned: usize,
    tally: SideTally,
}

impl<'a, 's> Side<'a, 's> {
    fn of(whole: &[Piece<'a, 's>], size: f64, on_the_left: bool) -> Self {
        let starts = || {
            whole
                .iter()
                .filter_map(|line| line.first())
                .map(|s| s.ink_x)
        };
        let ends = || whole.iter().map(|line| side_extent(line).1);
        let band = if on_the_left {
            Band {
                left: starts().fold(f64::INFINITY, f64::min),
                right: quantile(ends().collect(), 1.0 - STRAY_LINES_SHARE),
            }
        } else {
            Band {
                left: quantile(starts().collect(), STRAY_LINES_SHARE),
                right: ends().fold(f64::NEG_INFINITY, f64::max),
            }
        };
        let height = |line: Option<&Piece>| line.and_then(|line| line.first()).map_or(0.0, |s| s.y);
        let lines: Vec<Piece> = whole
            .iter()
            .map(|&line| next_to_the_gutter(line, size, on_the_left))
            .collect();
        let (start, aligned) = common_start(&lines, size);
        let with_letters = |least| lines.iter().filter(|line| letters(line) >= least).count();
        let (wrapped, followed) = wrapped_lines(&lines, size);
        Self {
            band,
            heights: (height(whole.last()), height(whole.first())),
            size: usual_size(lines.iter().copied().flatten()),
            start,
            aligned,
            tally: SideTally {
                worded: with_letters(MIN_WORDED_LETTERS),
                text: with_letters(MIN_TEXT_LETTERS),
                wrapped,
                followed,
            },
            lines,
        }
    }

    fn is_a_margin_of(&self, text: &Self, width: f64) -> bool {
        self.band.width() > 0.0
            && self.band.width() <= NOTES_MAX_SHARE * width
            && self.size <= NOTES_MAX_SIZE_RATIO * text.size
            && self.tally.worded >= MIN_COLUMN_ROWS
    }

    fn is_typed(&self) -> bool {
        let spans = || self.lines.iter().copied().flatten().copied();
        let typed: usize = spans()
            .filter(|span| span.monospace)
            .map(visible_chars)
            .sum();
        typed * 2 >= spans().map(visible_chars).sum::<usize>()
    }

    fn holds_phrases(&self) -> bool {
        let phrases = self
            .lines
            .iter()
            .filter(|line| word_count(line) >= NOTE_MIN_WORDS)
            .count();
        phrases >= MIN_COLUMN_ROWS && self.tally.wraps()
    }
}

pub(super) fn weigh(rows: &[Row], gutter: Gutter, drawn: &DrawnLines) -> Option<Candidate> {
    let cuts: Vec<(Piece, Piece)> = gutter.rows().map(|at| gutter.cut(rows, at)).collect();
    let filled = |line: &Piece| !line.is_empty();
    let left: Vec<Piece> = cuts.iter().map(|cut| cut.0).filter(filled).collect();
    let right: Vec<Piece> = cuts.iter().map(|cut| cut.1).filter(filled).collect();
    if left.len().min(right.len()) < MIN_COLUMN_ROWS {
        return None;
    }
    let size = usual_size(left.iter().chain(&right).copied().flatten());
    let (level, apart) = neighbours(&left, &right, size);
    let left = Side::of(&left, size, true);
    let right = Side::of(&right, size, false);
    let gaps = gutter.gaps().iter().map(|gap| gap.width()).collect();
    let gap = quantile(gaps, NARROW_ROWS_SHARE) / size;
    let facts = Facts {
        size,
        starts: [left.start, right.start],
        clear: gap >= WIDE_GUTTER_EM
            || level + apart >= LONG_GUTTER_ROWS
            || right.aligned as f64 >= EVEN_EDGE_SHARE * right.lines.len() as f64,
        tally: Tally {
            left: left.tally,
            right: right.tally,
            level,
            apart,
        },
    };
    let width = right.band.right - left.band.left;
    let in_a_margin = (left.is_a_margin_of(&right, width) || right.is_a_margin_of(&left, width))
        && !goes_on_in_one_type(&cuts, size);
    let least = if in_a_margin {
        NOTES_MIN_EM
    } else {
        COLUMN_MIN_EM
    };
    if left.band.width().min(right.band.width()) < least * size {
        return None;
    }
    let typed = left.is_typed() && right.is_typed();
    let proved =
        if facts.tally.stands_apart() || !typed && facts.tally.wraps_on_both_sides(facts.clear) {
            Some(Verdict::Columns)
        } else {
            notes_beside(&left, &right, &facts).filter(|_| in_a_margin && !typed)
        };
    let verdict = match proved {
        None if gap >= FRAMED_GUTTER_MIN_EM && are_framed(&left, &right, size, drawn) => {
            Verdict::Columns
        }
        _ if left.aligned.min(right.aligned) < MIN_COLUMN_ROWS => return None,
        None if typed => return None,
        proved => proved.unwrap_or(Verdict::Unproved),
    };
    Some(Candidate {
        gutter,
        facts,
        verdict,
    })
}

fn goes_on_in_one_type(cuts: &[(Piece, Piece)], size: f64) -> bool {
    let (mut level, mut alike) = (0, 0);
    for (left, right) in cuts {
        let (Some(before), Some(after)) = (left.last(), right.first()) else {
            continue;
        };
        if (before.y - after.y).abs() <= LEVEL_MAX_EM * size {
            level += 1;
            alike += usize::from(
                (before.family, before.bold, before.italic)
                    == (after.family, after.bold, after.italic)
                    && (before.size - after.size).abs() < SAME_SIZE_SHARE * before.size,
            );
        }
    }
    alike * 3 > level
}

fn notes_beside(left: &Side, right: &Side, facts: &Facts) -> Option<Verdict> {
    let on_the_left = left.size <= right.size;
    let notes = if on_the_left { left } else { right };
    let apart = facts.tally.apart >= NOTES_MIN_APART_ROWS && facts.tally.is_mostly_apart();
    (apart || notes.holds_phrases()).then_some(Verdict::Notes { on_the_left })
}

fn are_framed(left: &Side, right: &Side, size: f64, drawn: &DrawnLines) -> bool {
    let heights = (
        left.heights.0.min(right.heights.0) - FRAME_INSET_EM * size,
        left.heights.1.max(right.heights.1) + FRAME_INSET_EM * size,
    );
    let framed = |side: &Side| drawn.framing(heights, side.band, size) >= FRAME_MIN_LINES;
    let (left_framed, right_framed) = (framed(left), framed(right));
    left_framed && (right_framed || right.tally.is_wrapped_text())
        || right_framed && left.tally.is_wrapped_text()
}

pub(super) fn prove_together(candidates: &mut [Candidate], proved: &[Facts]) {
    let mut by_start: Vec<usize> = (0..candidates.len()).collect();
    by_start.sort_by_key(|&at| candidates[at].gutter.rows().start);
    let holds = |at: &usize| {
        let facts = &candidates[*at].facts;
        let goes_on = proved.iter().any(|other| facts.at_the_place_of(other));
        goes_on && facts.tally.left.text.min(facts.tally.right.text) >= 1
            || proves_with_its_mates(*at, &by_start, candidates)
    };
    let unproved = (0..candidates.len()).filter(|&at| candidates[at].verdict == Verdict::Unproved);
    for at in unproved.filter(holds).collect::<Vec<_>>() {
        candidates[at].verdict = Verdict::Columns;
    }
}

fn proves_with_its_mates(at: usize, by_start: &[usize], candidates: &[Candidate]) -> bool {
    let mut mates = vec![&candidates[at]];
    for &other in by_start.iter().filter(|&&other| other != at) {
        let other = &candidates[other];
        let rows = other.gutter.rows();
        let clear_of = |mate: &&Candidate| {
            let taken = mate.gutter.rows();
            rows.end <= taken.start || rows.start >= taken.end
        };
        if candidates[at].facts.at_the_place_of(&other.facts) && mates.iter().all(clear_of) {
            mates.push(other);
        }
    }
    let tally = mates
        .iter()
        .fold(Tally::default(), |sum, mate| sum.plus(mate.facts.tally));
    let clear = mates.iter().all(|mate| mate.facts.clear);
    mates.len() > 1
        && (tally.stands_apart() && tally.is_mostly_apart() || tally.wraps_on_both_sides(clear))
}
