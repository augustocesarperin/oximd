use std::ops::Range;

use super::steps::{Step, UsualSteps, is_wider};
use super::{Flow, Mark, SAME_EDGE_EM, TextLine};

const SAME_END_EM: f64 = 0.15;
const WORD_SPACE_EM: f64 = 0.25;
const RAGGED_SLACK_EM: f64 = 1.5;
const TAB_MIN_GAP_EM: f64 = 1.0;
const TAB_TOLERANCE_EM: f64 = 0.3;
const LONGEST_INDENT_EM: f64 = 8.0;
const LEAST_STEP_EM: f64 = 0.8;
const FORMULA_STEP: f64 = 1.45;
const MEASURE_MIN_LINES: usize = 3;
const OWN_WIDTH_MIN_LINES: usize = 4;
const EDGE_MIN_LINES: usize = 3;
const TIMES_MORE_THAN_CHANCE: f64 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    Full,
    Unsure,
    Early,
}

#[derive(Clone, Copy, Default)]
struct Measure {
    right: f64,
    is_flush: bool,
    is_full: bool,
}

struct SharedEnd {
    right: f64,
    lines: usize,
    just_short: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Along,
    Deeper,
    Out,
}

#[derive(Clone, Copy)]
struct Arrival {
    way: Way,
    after_a_full_line: bool,
}

struct Line {
    text: TextLine,
    starts_with_others: bool,
    follows_a_number: bool,
    step: f64,
    usual_step: Option<f64>,
    stands_off: bool,
    stretch: usize,
    measure: Measure,
    arrival: Option<Arrival>,
}

pub(super) struct Column {
    pub(super) page: usize,
    pub(super) first_line: usize,
    lines: Vec<Line>,
    left: f64,
    right: f64,
}

pub(super) fn find_the_rows_of_numbers(columns: &mut [Column]) {
    let mut rows: Vec<(f64, u32)> = Vec::new();
    for column in columns {
        for line in &mut column.lines {
            let Mark::Number(number) = line.text.mark else {
                continue;
            };
            let edge = line.text.left() - column.left;
            let tolerance = SAME_EDGE_EM * line.text.size();
            let row = rows
                .iter_mut()
                .rev()
                .find(|(other, _)| (other - edge).abs() <= tolerance);
            match row {
                Some(row) => {
                    line.follows_a_number = row.1.checked_add(1) == Some(number);
                    *row = (edge, number);
                }
                None => rows.push((edge, number)),
            }
        }
    }
}

impl Column {
    pub(super) fn new(page: usize, run: Range<usize>, on_the_page: &[TextLine]) -> Self {
        let lines = &on_the_page[run.clone()];
        let from_right = lines.iter().filter(|line| line.right_to_left).count() * 2 > lines.len();
        let as_read = |line: &TextLine| {
            if from_right {
                line.mirrored()
            } else {
                line.clone()
            }
        };
        let starts: Vec<f64> = on_the_page
            .iter()
            .map(|line| as_read(line).left())
            .collect();
        let lines: Vec<Line> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let start = starts[run.start + index];
                let near = |other: &&f64| (**other - start).abs() <= SAME_END_EM * line.size();
                Line {
                    text: as_read(line),
                    starts_with_others: starts.iter().filter(near).count() >= EDGE_MIN_LINES,
                    follows_a_number: false,
                    step: lines
                        .get(index + 1)
                        .map_or(0.0, |next| (next.baseline - line.baseline) / line.size()),
                    usual_step: None,
                    stands_off: false,
                    stretch: 0,
                    measure: Measure::default(),
                    arrival: None,
                }
            })
            .collect();
        let texts = || lines.iter().map(|line| &line.text);
        Self {
            page,
            first_line: run.start,
            left: texts().map(TextLine::left).fold(f64::INFINITY, f64::min),
            right: texts()
                .map(TextLine::right)
                .fold(f64::NEG_INFINITY, f64::max),
            lines,
        }
    }

    fn text(&self, line: usize) -> &TextLine {
        &self.lines[line].text
    }

    fn pairs(&self) -> Range<usize> {
        0..self.lines.len().saturating_sub(1)
    }

    pub(super) fn steps(&self) -> impl Iterator<Item = Step> + '_ {
        self.pairs().filter_map(|line| {
            let (this, next) = (self.text(line), self.text(line + 1));
            let ems = self.lines[line].step;
            (this.has_the_size_of(next) && ems > LEAST_STEP_EM).then(|| Step {
                size: this.size(),
                ems,
                is_inside: self.way_to_the_next(line) == Way::Along
                    && self.has_no_room_for_the_next(line, self.widest(line)),
            })
        })
    }

    pub(super) fn part_in_stretches(&mut self, usual: &UsualSteps) {
        for line in self.pairs() {
            let (this, next) = (self.text(line), self.text(line + 1));
            let step = self.lines[line].step;
            let is_wider_for = |size: f64| {
                let step = step * this.size() / size;
                usual.nearest(size, step).map(|usual| is_wider(step, usual))
            };
            let is_usual_for_another = this.has_the_size_of(next)
                && this
                    .sizes_shared_with(next)
                    .any(|size| is_wider_for(size) == Some(false));
            let stands_off = is_wider_for(this.size()) == Some(true) && !is_usual_for_another;
            let parted = stands_off || this.sizes_shared_with(next).next().is_none();
            let usual_step = usual.nearest(this.size(), step);
            let stretch = self.lines[line].stretch;
            self.lines[line].stands_off = stands_off;
            self.lines[line].usual_step = usual_step;
            self.lines[line + 1].stretch = stretch + usize::from(parted);
        }
    }

    pub(super) fn take_the_measure(&mut self) {
        let mut start = 0;
        while start < self.lines.len() {
            let stretch = self.lines[start].stretch;
            let count = self.lines[start..]
                .iter()
                .take_while(|line| line.stretch == stretch)
                .count();
            self.measure_a_stretch(start..start + count);
            start += count;
        }
    }

    fn measure_a_stretch(&mut self, stretch: Range<usize>) {
        let first = self.text(stretch.start);
        let tolerance = SAME_END_EM * first.size();
        let of_its_size: Vec<&TextLine> = self
            .lines
            .iter()
            .map(|line| &line.text)
            .filter(|text| first.has_the_size_of(text))
            .collect();
        let own: Vec<&TextLine> = stretch.clone().map(|line| self.text(line)).collect();
        let own_ends = shared_ends(&own);
        let column_ends = shared_ends(&of_its_size);
        let otherwise = self
            .width_it_flows_in(&own)
            .unwrap_or_else(|| self.widest(stretch.start));
        let measures: Vec<Measure> = own
            .iter()
            .map(|text| {
                let end = text.right();
                let flush_to = own_ends
                    .iter()
                    .filter(|shared| {
                        shared.right >= end - tolerance && shared.just_short * 4 <= shared.lines
                    })
                    .map(|shared| shared.right)
                    .reduce(f64::max);
                Measure {
                    right: flush_to.unwrap_or(otherwise),
                    is_flush: flush_to.is_some(),
                    is_full: own_ends.iter().chain(&column_ends).any(|shared| {
                        (end - shared.right).abs() <= tolerance
                            && shared.just_short * 2 <= shared.lines
                    }),
                }
            })
            .collect();
        for (line, measure) in stretch.zip(measures) {
            self.lines[line].measure = measure;
        }
    }

    fn widest(&self, line: usize) -> f64 {
        let this = self.text(line);
        let alike = || {
            self.lines
                .iter()
                .map(|line| &line.text)
                .filter(|other| this.has_the_size_of(other))
        };
        reach(alike())
            .or_else(|| alike().map(TextLine::right).reduce(f64::max))
            .unwrap_or(self.right)
    }

    fn width_it_flows_in(&self, stretch: &[&TextLine]) -> Option<f64> {
        let (last, others) = stretch.split_last()?;
        let right = reach(stretch.iter().copied())?;
        let starts_with_the_last =
            |text: &TextLine| (text.left() - last.left()).abs() <= SAME_EDGE_EM * text.size();
        (stretch.len() >= OWN_WIDTH_MIN_LINES
            && stretch
                .windows(2)
                .all(|pair| has_no_room_for(pair[1], pair[0], right))
            && others.iter().skip(1).all(|text| starts_with_the_last(text)))
        .then_some(right)
    }

    fn has_no_room_for_the_next(&self, line: usize, right: f64) -> bool {
        has_no_room_for(self.text(line + 1), self.text(line), right)
    }

    fn is_centred(&self, line: usize) -> bool {
        let size = self.text(line).size();
        self.way_to_the_next(line) != Way::Along
            && self.lines[line..line + 2].iter().all(|this| {
                let (left, right) = (this.text.left(), this.text.right());
                (left + right - self.left - self.right).abs() <= size
                    && (!this.starts_with_others || right - left >= self.right - self.left - size)
            })
    }

    fn ending(&self, line: usize) -> Ending {
        let this = self.text(line);
        let measure = self.lines[line].measure;
        let opening = self.text(line + 1).opening + WORD_SPACE_EM * this.size();
        let left_over = measure.right - this.right();
        let is_early = if this.closes_apart() {
            true
        } else if measure.is_full {
            false
        } else if !measure.is_flush {
            left_over >= opening + RAGGED_SLACK_EM * this.size()
        } else if left_over <= 2.0 * SAME_END_EM * this.size() {
            false
        } else if left_over >= opening {
            true
        } else {
            return Ending::Unsure;
        };
        if is_early {
            Ending::Early
        } else {
            Ending::Full
        }
    }

    fn indent_of_the_next(&self, line: usize) -> f64 {
        (self.text(line + 1).left() - self.text(line).left()) / self.text(line).size()
    }

    fn way_to_the_next(&self, line: usize) -> Way {
        let indent = self.indent_of_the_next(line);
        if indent.abs() <= SAME_EDGE_EM {
            Way::Along
        } else if indent > 0.0 {
            Way::Deeper
        } else {
            Way::Out
        }
    }

    fn next_stands_under_a_tab(&self, line: usize) -> bool {
        let this = self.text(line);
        let left = self.text(line + 1).left();
        this.gaps().enumerate().any(|(index, (gap, word))| {
            (word.left - left).abs() <= TAB_TOLERANCE_EM * this.size()
                && (gap >= TAB_MIN_GAP_EM * this.size() || index == 0 && this.mark != Mark::None)
        })
    }

    pub(super) fn watch_the_edges(&mut self) {
        for line in self.pairs() {
            let says_nothing = self.lines[line].stretch != self.lines[line + 1].stretch
                || self.is_centred(line)
                || self.text(line + 1).mark == Mark::Bullet
                || self.indent_of_the_next(line).abs() > LONGEST_INDENT_EM;
            let ending = self.ending(line);
            self.lines[line + 1].arrival =
                (!says_nothing && ending != Ending::Unsure).then(|| Arrival {
                    way: self.way_to_the_next(line),
                    after_a_full_line: ending == Ending::Full,
                });
        }
    }

    pub(super) fn decide(&self, on_the_page: &[Column]) -> Vec<Flow> {
        let mut opens = true;
        self.pairs()
            .map(|line| {
                let flow = self.flow_to_the_next(line, opens, on_the_page);
                opens = matches!(flow, Flow::Opens | Flow::MayOpen);
                flow
            })
            .collect()
    }

    fn flow_to_the_next(&self, line: usize, opens: bool, on_the_page: &[Column]) -> Flow {
        let (this, next) = (self.text(line), &self.lines[line + 1]);
        let way = self.way_to_the_next(line);
        let ended_early = self.ending(line) == Ending::Early;
        let is_full_along = way == Way::Along && self.lines[line].measure.is_full;
        if this.sizes_shared_with(&next.text).next().is_none() {
            Flow::MayOpen
        } else if next.text.mark == Mark::Bullet || self.is_an_entry_with_its_page(line) {
            Flow::Opens
        } else if next.follows_a_number || self.next_is_set_apart(line, opens, is_full_along) {
            if way == Way::Along && this.mark == Mark::None && !ended_early {
                Flow::MayOpen
            } else {
                Flow::Opens
            }
        } else if this.closes_apart() {
            Flow::MayOpen
        } else if self.is_centred(line) {
            Flow::MayGoOn
        } else if ended_early {
            Flow::Opens
        } else if is_full_along {
            Flow::GoesOn
        } else if self.indent_of_the_next(line).abs() > LONGEST_INDENT_EM {
            Flow::MayGoOn
        } else if way == Way::Deeper && opens && self.next_stands_under_a_tab(line) {
            Flow::GoesOn
        } else if !self.text_goes_on_there(line, way, opens, on_the_page) {
            Flow::MayOpen
        } else if way == Way::Deeper && line > 0 || way == Way::Out && opens {
            Flow::GoesOn
        } else {
            Flow::MayGoOn
        }
    }

    fn is_an_entry_with_its_page(&self, line: usize) -> bool {
        let closes_apart = |line: usize| {
            let line = self.lines.get(line);
            line.is_some_and(|line| line.text.closes_apart())
        };
        self.text(line).has_leader
            || closes_apart(line) && (closes_apart(line + 1) || line > 0 && closes_apart(line - 1))
    }

    fn next_is_set_apart(&self, line: usize, opens: bool, is_full_along: bool) -> bool {
        let this = &self.lines[line];
        let usual = if opens {
            this.usual_step.unwrap_or(this.step)
        } else {
            self.lines[line - 1].step
        };
        let is_apart = if opens {
            this.stands_off
        } else {
            is_wider(this.step, usual)
        };
        is_apart && !(is_full_along && this.step <= FORMULA_STEP * usual)
    }

    fn text_goes_on_there(
        &self,
        line: usize,
        way: Way,
        opens: bool,
        on_the_page: &[Column],
    ) -> bool {
        let (early, full) = self.arrivals_at(line + 1, way, on_the_page);
        if way == Way::Deeper || way == Way::Out && !opens {
            return early == 0 && (opens || way == Way::Out);
        }
        let (this, measure) = (self.text(line), self.lines[line].measure);
        let shortfall = if measure.is_full {
            2.0 * SAME_END_EM * this.size()
        } else if measure.is_flush {
            self.text(line + 1).opening + WORD_SPACE_EM * this.size()
        } else {
            self.text(line + 1).opening + (WORD_SPACE_EM + RAGGED_SLACK_EM) * this.size()
        };
        let width = measure.right - this.left();
        let by_chance = early as f64 * shortfall / (width - shortfall).max(0.1 * width);
        full as f64 >= TIMES_MORE_THAN_CHANCE * by_chance
    }

    fn arrivals_at(&self, line: usize, way: Way, on_the_page: &[Column]) -> (usize, usize) {
        let this = &self.lines[line];
        let edge = this.text.left() - self.left;
        let count = |column: &Column, stretch: Option<usize>| {
            let there = column.lines.iter().filter(|other| {
                let offset = other.text.left() - column.left - edge;
                stretch.is_none_or(|stretch| other.stretch == stretch)
                    && offset.abs() <= 0.5 * SAME_EDGE_EM * this.text.size()
                    && this.text.has_the_size_of(&other.text)
            });
            let arrivals = there.filter_map(|other| other.arrival.filter(|seen| seen.way == way));
            arrivals.fold((0, 0), |(early, full), seen| {
                if seen.after_a_full_line {
                    (early, full + 1)
                } else {
                    (early + 1, full)
                }
            })
        };
        let own = count(self, Some(this.stretch));
        if own.0 + own.1 >= EDGE_MIN_LINES {
            return own;
        }
        on_the_page.iter().fold(own, |seen, column| {
            let there = count(column, None);
            (seen.0 + there.0, seen.1 + there.1)
        })
    }
}

fn reach<'a>(lines: impl Iterator<Item = &'a TextLine>) -> Option<f64> {
    lines
        .filter(|line| !line.ends_in_a_long_word())
        .map(TextLine::right)
        .reduce(f64::max)
}

fn has_no_room_for(next: &TextLine, line: &TextLine, right: f64) -> bool {
    let needed = next.opening + (WORD_SPACE_EM + RAGGED_SLACK_EM) * line.size();
    !line.closes_apart() && right - line.right() < needed
}

fn shared_ends(lines: &[&TextLine]) -> Vec<SharedEnd> {
    let count = |test: &dyn Fn(f64) -> bool| lines.iter().filter(|line| test(line.right())).count();
    lines
        .iter()
        .filter_map(|line| {
            let (right, size) = (line.right(), line.size());
            let tolerance = SAME_END_EM * size;
            let sharing = count(&|end| (end - right).abs() <= tolerance);
            let beyond = count(&|end| end > right + size);
            (sharing >= MEASURE_MIN_LINES && sharing >= beyond).then(|| SharedEnd {
                right,
                lines: sharing,
                just_short: count(&|end| end > right - 2.5 * size && end < right - 2.0 * tolerance),
            })
        })
        .collect()
}
