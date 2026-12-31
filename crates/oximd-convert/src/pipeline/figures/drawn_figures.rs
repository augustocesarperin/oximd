mod without_caption;

use std::slice;

use oximd_core::{
    Bbox, BlockRole, NoTitle, PageSignals, StructuredBlockRecord, StructuredLineRecord,
    StructuredPageRecord, bbox_contains, bbox_intersection, bbox_union, median,
    opens_a_figure_caption, opens_a_numbered_caption, trim_closing_marks,
};
use oximd_pdf::page_body_size;

use crate::pipeline::prepare::page_furniture::is_a_running_line;

const MAX_GAP_TO_CAPTION: f64 = 64.0;
const MAX_GAP_INSIDE: f64 = 36.0;
const MIN_WIDTH: f64 = 36.0;
const MIN_HEIGHT: f64 = 24.0;
const MARGIN: f64 = 3.0;
const MAX_RULE_THICKNESS: f64 = 3.0;
const FRAME_SLACK: f64 = 4.0;
const PROSE_WORDS: usize = 10;
const PROSE_WORDS_IN_A_LINE: usize = 6;
const WORDS_IN_A_LINE_OF_TEXT: usize = 3;
const MIN_PROSE_SIZE: f64 = 0.85;
const MIN_TEXT_SIZE: f64 = 0.95;
const ENTRIES_OF_A_LIST: usize = 3;
const REACH_OF_THE_ENTRIES_EM: f64 = 4.0;
const MAX_WORD_GAP_EM: f64 = 1.5;
const DESCENT_EM: f64 = 0.25;
const BLANK_ABOVE_CAPITALS_EM: f64 = 0.2;
const MAX_OVERHANG: f64 = 3.0;

struct Neighbours {
    above: Option<Bbox>,
    below: Option<Bbox>,
    beside: Option<Bbox>,
}

pub(crate) struct Drawings {
    body_size: f64,
    pages: Vec<Surroundings>,
    with_caption: Vec<Vec<Bbox>>,
}

impl Drawings {
    pub(crate) fn find(pages: &[StructuredPageRecord], signals: &[PageSignals]) -> Self {
        let body_size =
            median(pages.iter().filter_map(|page| page_body_size(page))).unwrap_or_default();
        let min_prose_size = MIN_PROSE_SIZE * body_size;
        let pages: Vec<Surroundings> = pages
            .iter()
            .zip(signals)
            .map(|(page, signal)| Surroundings::of(page, signal, min_prose_size))
            .collect();
        let found: Vec<Vec<Neighbours>> = pages.iter().map(Surroundings::neighbours).collect();
        let only_above = |n: &&Neighbours| n.above.is_some() && n.below.is_none();
        let only_below = |n: &&Neighbours| n.above.is_none() && n.below.is_some();
        let captions_stand_below = found.iter().flatten().filter(only_above).count()
            >= found.iter().flatten().filter(only_below).count();
        let with_caption = found
            .into_iter()
            .map(|captions| drawings_named_by(captions, captions_stand_below))
            .collect();
        Self {
            body_size,
            pages,
            with_caption,
        }
    }

    pub(crate) fn keep_labels_out_of_titles(&self, pages: &mut [StructuredPageRecord]) {
        for ((page, around), drawings) in pages.iter_mut().zip(&self.pages).zip(&self.with_caption)
        {
            if drawings.is_empty() {
                continue;
            }
            let words: Vec<Bbox> = page
                .iter()
                .flat_map(|block| &block.lines)
                .flat_map(Print::of_line)
                .map(|print| print.bbox)
                .collect();
            for &drawing in drawings {
                let drawn = around.drawn_between(&words, drawing);
                for block in page.iter_mut() {
                    let Some(bbox) = block.bbox.filter(|&bbox| bbox_contains(drawing, bbox)) else {
                        continue;
                    };
                    let is_no_part_of_it =
                        drawn.is_none_or(|drawn| self.is_apart_from(drawn, bbox, block));
                    block.no_title = Some(if is_no_part_of_it && is_running_text(block) {
                        NoTitle::PartOfAText
                    } else {
                        NoTitle::DrawingLabel
                    });
                }
            }
        }
    }

    fn is_apart_from(&self, drawn: Bbox, bbox: Bbox, block: &StructuredBlockRecord) -> bool {
        let is_level_with_it = overlap(drawn, (drawn.0, bbox.1, drawn.2, bbox.3));
        let size = page_body_size(slice::from_ref(block)).unwrap_or_default();
        !is_level_with_it || !overlap(drawn, bbox) && size >= MIN_TEXT_SIZE * self.body_size
    }

    pub(crate) fn cut_from_pages(self, signals: &mut [PageSignals]) {
        let furniture = without_caption::furniture(signals);
        for ((page, signal), drawings) in self.pages.iter().zip(signals).zip(self.with_caption) {
            for drawing in drawings {
                let pieces: Vec<Bbox> = signal
                    .composite_figures
                    .extract_if(.., |piece| overlap(drawing, *piece))
                    .collect();
                if !pieces.is_empty() || !page.is_one_picture(signal, drawing) {
                    let whole = pieces.into_iter().fold(drawing, bbox_union);
                    signal.composite_figures.push(whole);
                }
            }
            for drawing in without_caption::find(page, &signal.marks, &furniture) {
                let figures = &mut signal.composite_figures;
                if !figures.iter().any(|&taken| overlap(drawing, taken)) {
                    figures.push(drawing);
                }
            }
        }
    }
}

fn drawings_named_by(captions: Vec<Neighbours>, captions_stand_below: bool) -> Vec<Bbox> {
    let (usual, other): (Vec<_>, Vec<_>) = captions
        .into_iter()
        .map(|near| {
            let (usual, other) = if captions_stand_below {
                (near.above, near.below)
            } else {
                (near.below, near.above)
            };
            (usual, other.or(near.beside).filter(|_| usual.is_none()))
        })
        .unzip();
    let mut drawings: Vec<Bbox> = Vec::new();
    for drawing in usual.into_iter().chain(other).flatten() {
        if !drawings.iter().any(|&taken| overlap(drawing, taken)) {
            drawings.push(drawing);
        }
    }
    drawings
}

#[derive(Clone, Copy)]
struct Print {
    bbox: Bbox,
    size: f64,
    words: usize,
    lines: usize,
    is_code: bool,
}

impl Print {
    fn of_line(line: &StructuredLineRecord) -> Vec<Self> {
        let mut prints: Vec<(Self, String)> = Vec::new();
        for span in &line.spans {
            if span.text.trim().is_empty() {
                if let Some((_, text)) = prints.last_mut() {
                    text.push(' ');
                }
                continue;
            }
            let Some(bbox) = span.bbox else {
                continue;
            };
            let size = span.size;
            let continued = prints.last_mut().filter(|(print, _)| {
                let gap = (bbox.0 - print.bbox.2).max(print.bbox.0 - bbox.2);
                gap < MAX_WORD_GAP_EM * size.max(print.size)
                    && (bbox.3 - print.bbox.3).abs() < size.max(print.size)
            });
            if let Some((print, text)) = continued {
                text.push_str(&span.text);
                print.bbox = bbox_union(print.bbox, bbox);
                print.size = print.size.max(size);
                print.words = count_lowercase_words(text);
                print.is_code &= span.is_monospace;
            } else {
                let print = Self {
                    bbox,
                    size,
                    words: count_lowercase_words(&span.text),
                    lines: 1,
                    is_code: span.is_monospace,
                };
                prints.push((print, span.text.clone()));
            }
        }
        prints.into_iter().map(|(print, _)| print).collect()
    }

    fn of_lines(lines: &[StructuredLineRecord]) -> Vec<Self> {
        let mut paragraphs: Vec<Self> = Vec::new();
        for print in lines.iter().flat_map(Self::of_line) {
            match paragraphs
                .iter_mut()
                .rev()
                .find(|above| print.follows(above))
            {
                Some(above) => above.join(&print),
                None => paragraphs.push(print),
            }
        }
        paragraphs
    }

    fn follows(&self, above: &Self) -> bool {
        self.bbox.0 < above.bbox.2
            && self.bbox.2 > above.bbox.0
            && (self.bbox.1 - above.bbox.3).abs() < self.size
    }

    fn join(&mut self, next: &Self) {
        self.bbox = bbox_union(self.bbox, next.bbox);
        self.size = self.size.max(next.size);
        self.words += next.words;
        self.lines += next.lines;
        self.is_code &= next.is_code;
    }

    fn is_prose(&self) -> bool {
        !self.is_code
            && self.words >= PROSE_WORDS
            && self.words >= PROSE_WORDS_IN_A_LINE * self.lines
    }

    fn ink(&self) -> Bbox {
        let (left, top, right, baseline) = self.bbox;
        (
            left,
            top + BLANK_ABOVE_CAPITALS_EM * self.size,
            right,
            baseline + DESCENT_EM * self.size,
        )
    }

    fn labels_a_mark(&self, marks: &[Bbox], sheet: Bbox) -> bool {
        let (left, top, right, bottom) = self.ink();
        let middle = (top + bottom) / 2.0;
        marks.iter().any(|mark| {
            let gap = (mark.0 - right).max(left - mark.2);
            let drop = (mark.1 - middle).max(middle - mark.3);
            gap <= MAX_WORD_GAP_EM * self.size
                && drop <= DESCENT_EM * self.size
                && mark.3 - mark.1 < (sheet.3 - sheet.1) / 2.0
        })
    }
}

struct Surroundings {
    captions: Vec<Caption>,
    text: Vec<Bbox>,
    running_lines: Vec<RunningLine>,
    labels: Vec<Label>,
    marks: Vec<Bbox>,
    sheet: Bbox,
}

#[derive(Clone, Copy)]
struct RunningLine {
    bbox: Bbox,
    across_the_sheet: Bbox,
}

#[derive(Clone, Copy)]
struct Caption {
    bbox: Bbox,
    opening: Bbox,
}

#[derive(Clone, Copy)]
struct Label {
    bbox: Bbox,
    size: f64,
    is_drawn: bool,
    is_prose: bool,
}

impl Label {
    fn of(print: &Print) -> Self {
        Self {
            bbox: print.ink(),
            size: print.size,
            is_drawn: false,
            is_prose: print.is_prose(),
        }
    }
}

impl Surroundings {
    fn of(page: &StructuredPageRecord, signal: &PageSignals, min_prose_size: f64) -> Self {
        let everywhere = (
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        );
        let mut around = Self {
            captions: Vec::new(),
            text: Vec::new(),
            running_lines: Vec::new(),
            labels: Vec::new(),
            marks: signal.marks.iter().map(|mark| mark.bbox).collect(),
            sheet: signal.sheet.unwrap_or(everywhere),
        };
        for block in page {
            around.add(block, is_a_running_line(page, block), min_prose_size);
        }
        let openings: Vec<Print> = page
            .iter()
            .flat_map(|block| &block.lines)
            .filter(|line| opens_a_figure_caption(&line.text))
            .filter_map(|line| Print::of_line(line).into_iter().next())
            .collect();
        around.captions.retain(|&Caption { bbox, .. }| {
            let is_near = |entry: &&Print| {
                entry.bbox.0 < bbox.2
                    && entry.bbox.2 > bbox.0
                    && (entry.bbox.1 - bbox.1).abs() < REACH_OF_THE_ENTRIES_EM * entry.size
            };
            openings.iter().filter(is_near).count() < ENTRIES_OF_A_LIST
        });
        around
    }

    fn add(&mut self, block: &StructuredBlockRecord, is_running: bool, min_prose_size: f64) {
        let caption_at = block
            .lines
            .iter()
            .position(|line| opens_a_figure_caption(&line.text))
            .filter(|&at| {
                !Print::of_lines(&block.lines[..at])
                    .iter()
                    .any(Print::is_prose)
            })
            .unwrap_or(block.lines.len());
        let (above, caption) = block.lines.split_at(caption_at);
        if let [opening, rest @ ..] = &Print::of_lines(caption)[..] {
            let opening = opening.ink();
            let bbox = rest.iter().map(Print::ink).fold(opening, bbox_union);
            self.captions.push(Caption { bbox, opening });
            self.text.push(bbox);
            self.labels.extend(rest.iter().map(Label::of));
        }
        let is_drawn = matches!(
            block.role,
            Some(BlockRole::FigureText | BlockRole::DiagramLabels)
        );
        let is_text_of_a_drawing = is_drawn || block.table_grid.is_some();
        let is_a_caption = opens_a_numbered_caption(&block.text);
        for print in Print::of_lines(above) {
            let ink = print.ink();
            let is_prose =
                !is_text_of_a_drawing && print.size >= min_prose_size && print.is_prose();
            let across_the_sheet = (self.sheet.0, ink.1, self.sheet.2, ink.3);
            if is_running {
                self.running_lines.push(RunningLine {
                    bbox: ink,
                    across_the_sheet,
                });
            } else if block.role == Some(BlockRole::PageEdge)
                && !print.labels_a_mark(&self.marks, self.sheet)
            {
                self.text.push(across_the_sheet);
            } else if is_a_caption || is_prose {
                self.text.push(ink);
            } else {
                self.labels.push(Label {
                    is_drawn,
                    ..Label::of(&print)
                });
            }
        }
    }

    fn turned(&self, turn: fn(Bbox) -> Bbox) -> Self {
        let turned = |boxes: &[Bbox]| boxes.iter().copied().map(turn).collect();
        let captions = self.captions.iter().map(|caption| Caption {
            bbox: turn(caption.bbox),
            opening: turn(caption.opening),
        });
        let running_lines = self.running_lines.iter().map(|line| RunningLine {
            bbox: turn(line.bbox),
            across_the_sheet: turn(line.across_the_sheet),
        });
        let labels = self.labels.iter().map(|label| Label {
            bbox: turn(label.bbox),
            ..*label
        });
        Self {
            captions: captions.collect(),
            text: turned(&self.text),
            running_lines: running_lines.collect(),
            labels: labels.collect(),
            marks: turned(&self.marks),
            sheet: turn(self.sheet),
        }
    }

    fn neighbours(&self) -> Vec<Neighbours> {
        let upturned = self.turned(upside_down);
        let left_is_above = self.turned(on_its_side);
        let right_is_above = left_is_above.turned(upside_down);
        let is_a_drawing = |&figure: &Bbox| self.has_a_drawing_in(figure);
        self.captions
            .iter()
            .map(|caption| {
                let opening = on_its_side(caption.opening);
                let to_the_right = right_is_above.figure_above(upside_down(opening));
                let beside = to_the_right
                    .map(upside_down)
                    .or_else(|| left_is_above.figure_above(opening));
                let below = upturned.figure_above(upside_down(caption.bbox));
                Neighbours {
                    above: self.figure_above(caption.bbox).filter(is_a_drawing),
                    below: below.map(upside_down).filter(is_a_drawing),
                    beside: beside.map(on_its_side).filter(is_a_drawing),
                }
            })
            .collect()
    }

    fn has_a_drawing_in(&self, figure: Bbox) -> bool {
        let is_drawn = |mark: &Bbox| mark.3 - mark.1 > MAX_RULE_THICKNESS;
        let labels = self.labels.iter().filter(|label| label.is_drawn);
        let mut drawn = self
            .marks
            .iter()
            .copied()
            .filter(is_drawn)
            .chain(labels.map(|label| label.bbox));
        drawn.any(|part| bbox_contains(figure, part)) || self.is_scattered_text(figure)
    }

    fn is_scattered_text(&self, figure: Bbox) -> bool {
        let mut labels: Vec<&Label> = self
            .labels
            .iter()
            .filter(|label| bbox_contains(figure, label.bbox))
            .collect();
        labels.sort_by(|a, b| a.bbox.3.total_cmp(&b.bbox.3));
        let rows = labels.chunk_by(|a, b| b.bbox.3 - a.bbox.3 < a.size.min(b.size) / 2.0);
        let (shared, single): (Vec<_>, Vec<_>) = rows.partition(|row| row.len() > 1);
        shared.len() > 1 && shared.len() > single.len()
    }

    fn figure_above(&self, caption: Bbox) -> Option<Bbox> {
        let room = self.room_above(caption);
        let (left, ceiling, right, floor) = room;
        let is_in_the_room = |b: Bbox| {
            let middle = (b.0 + b.2) / 2.0;
            middle > left
                && middle < right
                && b.1 >= ceiling - MAX_OVERHANG
                && b.3 <= floor + MAX_OVERHANG
        };
        let marks = self.marks.iter().map(|&mark| (mark, None));
        let labels = self
            .labels
            .iter()
            .map(|label| (label.bbox, (!label.is_drawn).then_some(label.size)));
        let mut parts: Vec<(Bbox, Option<f64>)> = marks
            .chain(labels)
            .filter(|&(bbox, _)| is_in_the_room(bbox))
            .collect();
        parts.sort_by(|a, b| b.0.3.total_cmp(&a.0.3));

        let mut top = floor;
        let mut max_gap = MAX_GAP_TO_CAPTION;
        parts.retain(|&(bbox, _)| {
            let follows = top - bbox.3 <= max_gap;
            if follows {
                top = top.min(bbox.1);
                max_gap = MAX_GAP_INSIDE;
            }
            follows
        });

        let drawn = parts.iter().filter(|(_, label)| label.is_none());
        let mut figure = drawn.map(|&(mark, _)| mark).reduce(bbox_union).unwrap_or((
            left,
            top - MAX_GAP_INSIDE / 2.0,
            right,
            floor,
        ));
        for &(label, size) in &parts {
            if size.is_some_and(|size| label.3 >= figure.1 - size) {
                figure = bbox_union(figure, label);
            }
        }
        bbox_intersection(with_margin(figure), room)
            .and_then(|figure| bbox_intersection(figure, self.sheet))
            .filter(|f| f.2 - f.0 >= MIN_WIDTH && f.3 - f.1 >= MIN_HEIGHT)
    }

    fn room_above(&self, caption: Bbox) -> Bbox {
        let is_beside = |b: Bbox| b.2 <= caption.0 || b.0 >= caption.2;
        let is_apart = |text: Bbox| !self.is_framed_with_the_figure(text, caption);
        let running_lines = self
            .running_lines
            .iter()
            .filter(|line| is_apart(line.bbox))
            .map(|line| line.across_the_sheet);
        let text: Vec<Bbox> = self
            .text
            .iter()
            .copied()
            .filter(|&text| is_apart(text))
            .chain(running_lines)
            .collect();
        let ceiling = text
            .iter()
            .filter(|&&b| !is_beside(b) && b.3 <= caption.1 + 1.0)
            .map(|b| b.3)
            .fold(self.sheet.1, f64::max);
        let (mut left, mut right) = (self.sheet.0, self.sheet.2);
        for b in text {
            if !is_beside(b) || b.3 <= ceiling || b.1 >= caption.3 {
                continue;
            }
            let names_its_own_figure = self.captions.iter().any(|caption| caption.bbox == b);
            let halfway = |a: f64, b: f64| {
                if names_its_own_figure {
                    (a + b) / 2.0
                } else {
                    a
                }
            };
            if b.2 <= caption.0 {
                left = left.max(halfway(b.2, caption.0));
            } else {
                right = right.min(halfway(b.0, caption.2));
            }
        }
        (left, ceiling, right, caption.1)
    }

    fn is_framed_with_the_figure(&self, text: Bbox, caption: Bbox) -> bool {
        let runs_past = |mark: &&Bbox| {
            mark.1 <= text.1 + MAX_OVERHANG
                && mark.3 >= text.3 - MAX_OVERHANG
                && (-MAX_OVERHANG..=MAX_GAP_TO_CAPTION).contains(&(caption.1 - mark.3))
        };
        let sides = || self.marks.iter().filter(runs_past);
        sides().any(|mark| mark.0 <= text.0 + MAX_OVERHANG)
            && sides().any(|mark| mark.2 >= text.2 - MAX_OVERHANG)
    }

    fn drawn_between(&self, words: &[Bbox], figure: Bbox) -> Option<Bbox> {
        let underlines = |mark: Bbox| {
            mark.3 - mark.1 <= MAX_RULE_THICKNESS
                && words
                    .iter()
                    .any(|&words| bbox_contains(with_margin(words), mark))
        };
        self.marks
            .iter()
            .copied()
            .filter(|&mark| bbox_contains(figure, mark) && !underlines(mark))
            .reduce(bbox_union)
    }

    fn is_one_picture(&self, signal: &PageSignals, figure: Bbox) -> bool {
        let mut pictures = signal
            .images
            .iter()
            .map(|image| image.bbox)
            .filter(|&picture| overlap(picture, figure));
        let (Some(picture), None) = (pictures.next(), pictures.next()) else {
            return false;
        };
        let frames_it = |b: Bbox| {
            [
                b.0 - picture.0,
                b.1 - picture.1,
                b.2 - picture.2,
                b.3 - picture.3,
            ]
            .iter()
            .all(|distance| distance.abs() <= FRAME_SLACK)
        };
        let is_a_rule = |b: Bbox| (b.2 - b.0).min(b.3 - b.1) <= MAX_RULE_THICKNESS;
        let belongs_to_the_picture =
            |b: Bbox| frames_it(b) || is_a_rule(b) && bbox_intersection(b, picture).is_none();
        self.marks
            .iter()
            .filter(|&&mark| overlap(mark, figure) && !reaches_out_of(mark, figure))
            .all(|&mark| belongs_to_the_picture(mark))
            && !self.labels.iter().any(|label| overlap(label.bbox, picture))
    }
}

fn count_lowercase_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.contains(|ch: char| ch.is_alphabetic() && !ch.is_uppercase()))
        .count()
}

fn is_running_text(block: &StructuredBlockRecord) -> bool {
    let ends_a_sentence = trim_closing_marks(&block.text).ends_with(['.', '!', '?']);
    Print::of_lines(&block.lines).iter().any(|print| {
        let goes_on =
            print.words >= PROSE_WORDS && print.words >= WORDS_IN_A_LINE_OF_TEXT * print.lines;
        goes_on || ends_a_sentence && print.words > 1
    })
}

fn with_margin(b: Bbox) -> Bbox {
    (b.0 - MARGIN, b.1 - MARGIN, b.2 + MARGIN, b.3 + MARGIN)
}

fn upside_down(b: Bbox) -> Bbox {
    (b.0, -b.3, b.2, -b.1)
}

fn on_its_side(b: Bbox) -> Bbox {
    (b.1, b.0, b.3, b.2)
}

fn reaches_out_of(mark: Bbox, figure: Bbox) -> bool {
    let whole = bbox_union(mark, figure);
    [
        figure.0 - whole.0,
        figure.1 - whole.1,
        whole.2 - figure.2,
        whole.3 - figure.3,
    ]
    .iter()
    .any(|&distance| distance > MAX_OVERHANG)
}

fn overlap(a: Bbox, b: Bbox) -> bool {
    bbox_intersection(a, b).is_some_and(|c| c.2 - c.0 > 1.0 && c.3 - c.1 > 1.0)
}

#[cfg(test)]
mod tests;
