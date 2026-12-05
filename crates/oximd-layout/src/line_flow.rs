//! Tells where the text of a column goes on from one line to the next and where something opens.
//!
//! A line ends because the next word had no room left on it, or because whoever set it ended it
//! there. After the first the text goes on; after the second a paragraph, an entry or an item opens.
//! A full line can close a paragraph as well: then the left edge of the next one tells, by whether
//! the other lines that start at that edge open something or go on.

mod column;
mod steps;

use std::ops::Range;

use column::Column;
use steps::UsualSteps;

const SAME_EDGE_EM: f64 = 0.6;
const SAME_SIZE: f64 = 0.1;
const LONG_WORD_EM: f64 = 12.0;
const LAST_CELL_MIN_GAP_EM: f64 = 2.0;
const LAST_CELL_MAX_WIDTH_EM: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mark {
    #[default]
    None,
    Label,
    Number(u32),
    Bullet,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Word {
    pub left: f64,
    pub right: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLine {
    pub words: Vec<Word>,
    pub baseline: f64,
    pub sizes: Vec<f64>,
    pub opening: f64,
    pub mark: Mark,
    pub right_to_left: bool,
    pub has_leader: bool,
}

impl TextLine {
    fn size(&self) -> f64 {
        self.sizes.first().copied().unwrap_or(1.0).max(1.0)
    }

    fn left(&self) -> f64 {
        self.words.first().map_or(0.0, |word| word.left)
    }

    fn right(&self) -> f64 {
        self.words
            .iter()
            .map(|word| word.right)
            .fold(self.left(), f64::max)
    }

    fn top(&self) -> f64 {
        self.baseline - self.size()
    }

    fn has_the_size_of(&self, other: &Self) -> bool {
        close_sizes(self.size(), other.size())
    }

    fn sizes_shared_with<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = f64> + 'a {
        let is_shared = |size: f64| other.sizes.iter().any(|&with| close_sizes(size, with));
        self.sizes
            .iter()
            .copied()
            .filter(move |&size| is_shared(size))
    }

    fn gaps(&self) -> impl DoubleEndedIterator<Item = (f64, &Word)> {
        self.words
            .windows(2)
            .map(|pair| (pair[1].left - pair[0].right, &pair[1]))
    }

    fn ends_in_a_long_word(&self) -> bool {
        self.words
            .last()
            .is_some_and(|word| word.right - word.left > LONG_WORD_EM * self.size())
    }

    fn closes_apart(&self) -> bool {
        let mut gaps = self.gaps().rev();
        self.has_leader
            || gaps.next().is_some_and(|(last, word)| {
                last >= LAST_CELL_MIN_GAP_EM * self.size()
                    && word.right - word.left <= LAST_CELL_MAX_WIDTH_EM * self.size()
                    && gaps.all(|(gap, _)| last > 2.0 * gap)
            })
    }

    fn mirrored(&self) -> Self {
        let words = self.words.iter().rev().map(|word| Word {
            left: -word.right,
            right: -word.left,
        });
        Self {
            words: words.collect(),
            ..self.clone()
        }
    }
}

fn close_sizes(size: f64, other: f64) -> bool {
    (size - other).abs() <= size * SAME_SIZE
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.1.min(b.1) - a.0.max(b.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    GoesOn,
    MayGoOn,
    MayOpen,
    Opens,
    Elsewhere,
}

pub fn line_flow(pages: &[Vec<TextLine>]) -> Vec<Vec<Flow>> {
    let mut flow: Vec<Vec<Flow>> = pages
        .iter()
        .map(|lines| vec![Flow::Elsewhere; lines.len().saturating_sub(1)])
        .collect();
    let mut columns: Vec<Column> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, lines)| {
            runs_in_one_column(lines)
                .into_iter()
                .map(move |run| Column::new(page, run, lines))
        })
        .collect();
    column::find_the_rows_of_numbers(&mut columns);
    let usual = UsualSteps::of(&columns);
    for column in &mut columns {
        column.part_in_stretches(&usual);
        column.take_the_measure();
        column.watch_the_edges();
    }
    for on_the_page in columns.chunk_by(|above, below| above.page == below.page) {
        for column in on_the_page {
            let decided = column.decide(on_the_page);
            flow[column.page][column.first_line..][..decided.len()].copy_from_slice(&decided);
        }
    }
    flow
}

fn runs_in_one_column(lines: &[TextLine]) -> Vec<Range<usize>> {
    let limits: Vec<f64> = lines
        .iter()
        .map(|line| start_of_the_text_beside(line, lines))
        .collect();
    let mut runs = Vec::new();
    let mut start = 0;
    let (mut left, mut right, mut limit) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY);
    for (index, line) in lines.iter().enumerate() {
        let size = line.size();
        let leaves_the_run = index > start && {
            let above = &lines[index - 1];
            line.baseline - above.baseline < 0.3 * size.max(above.size())
                || overlap((left, right), (line.left(), line.right())) <= 0.0
                || line.right() > limit + 0.5 * size
                || limits[index] < right - 0.5 * size
        };
        if leaves_the_run {
            runs.push(start..index);
            start = index;
            (left, right, limit) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY);
        }
        left = left.min(line.left());
        right = right.max(line.right());
        limit = limit.min(limits[index]);
    }
    if start < lines.len() {
        runs.push(start..lines.len());
    }
    runs
}

fn start_of_the_text_beside(line: &TextLine, on_the_page: &[TextLine]) -> f64 {
    on_the_page
        .iter()
        .filter(|other| {
            other.left() > line.right() - 0.2 * line.size()
                && overlap((line.top(), line.baseline), (other.top(), other.baseline))
                    > 0.3 * line.size().min(other.size())
        })
        .map(TextLine::left)
        .fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests;
