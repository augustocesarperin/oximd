mod without_caption;

use std::slice;

use oximd_core::{
    Bbox, BlockRole, NoTitle, PageSignals, StructuredBlockRecord, StructuredLineRecord,
    StructuredPageRecord, bbox_contains, bbox_intersection, bbox_union, median,
    opens_a_figure_caption, opens_a_numbered_caption, trim_closing_marks,
};
use oximd_pdf::page_body_size;

use super::page_furniture::is_a_running_line;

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

pub(super) struct Drawings {
    body_size: f64,
    pages: Vec<Surroundings>,
    with_caption: Vec<Vec<Bbox>>,
}

impl Drawings {
    pub(super) fn find(pages: &[StructuredPageRecord], signals: &[PageSignals]) -> Self {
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

    pub(super) fn keep_labels_out_of_titles(&self, pages: &mut [StructuredPageRecord]) {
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

    pub(super) fn cut_from_pages(self, signals: &mut [PageSignals]) {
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
mod tests {
    use super::*;
    use oximd_core::{LeftOutReason, Mark, MarkKind, PlacedImage, StructuredSpanRecord};

    const SHEET: Bbox = (0.0, 0.0, 600.0, 800.0);
    const PROSE: &str = "The figure shows how the parts of the program talk to each other";

    pub(super) fn block(bbox: Bbox, text: &str) -> StructuredBlockRecord {
        let line = StructuredLineRecord {
            text: text.into(),
            spans: vec![span(bbox, text)],
            ..Default::default()
        };
        StructuredBlockRecord {
            text: text.into(),
            lines: vec![line],
            bbox: Some(bbox),
            ..Default::default()
        }
    }

    fn span(bbox: Bbox, text: &str) -> StructuredSpanRecord {
        StructuredSpanRecord {
            text: text.into(),
            size: 10.0,
            bbox: Some(bbox),
            ..Default::default()
        }
    }

    fn drawn(marks: &[Bbox]) -> PageSignals {
        PageSignals {
            sheet: Some(SHEET),
            marks: marks
                .iter()
                .map(|&bbox| Mark {
                    bbox,
                    kind: MarkKind::Straight,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn figures(page: Vec<StructuredBlockRecord>, signal: PageSignals) -> Vec<Bbox> {
        let mut signals = [signal];
        Drawings::find(&[page], &signals).cut_from_pages(&mut signals);
        let [signal] = signals;
        signal.composite_figures
    }

    #[test]
    fn boxes_arrows_and_labels_above_a_caption_are_one_figure() {
        let page = vec![
            block((100.0, 60.0, 500.0, 100.0), PROSE),
            block((150.0, 120.0, 220.0, 130.0), "Compiler"),
            block((160.0, 150.0, 200.0, 160.0), "int c;"),
            block((100.0, 300.0, 250.0, 310.0), "Figure 4-1: Code levels"),
            block(
                (100.0, 330.0, 500.0, 370.0),
                "Figure 4-1 is a simple model, but real systems have more layers",
            ),
        ];
        let boxes = [
            (150.0, 134.0, 230.0, 180.0),
            (230.0, 180.0, 300.0, 240.0),
            (300.0, 240.0, 380.0, 280.0),
        ];

        assert_eq!(figures(page, drawn(&boxes)), [(147.0, 119.0, 383.0, 283.0)]);
    }

    #[test]
    fn neither_the_names_in_a_drawing_nor_the_text_close_to_it_are_titles() {
        let set_in = |size: f64, bbox: Bbox, text: &str| {
            let mut set = StructuredBlockRecord {
                line_sizes: vec![size],
                raw_lines: vec![text.into()],
                ..block(bbox, text)
            };
            set.lines[0].spans[0].size = size;
            set
        };
        let mut pages = [vec![
            set_in(
                10.0,
                (100.0, 60.0, 500.0, 70.0),
                "3.2 The layers of a system",
            ),
            set_in(10.0, (150.0, 122.0, 290.0, 132.0), "as the drawing shows."),
            set_in(9.0, (150.0, 155.0, 220.0, 165.0), "Kernel"),
            set_in(10.0, (150.0, 166.0, 220.0, 176.0), "It never sleeps."),
            set_in(9.0, (302.0, 135.0, 380.0, 145.0), "Two layers."),
            set_in(10.0, (302.0, 155.0, 380.0, 165.0), "They share the memory."),
            set_in(9.0, (100.0, 200.0, 250.0, 210.0), "Figure 4-1: Layers"),
        ]];
        let line_under_a_word = (170.0, 131.0, 200.0, 131.5);
        let frame = (140.0, 134.0, 300.0, 180.0);

        Drawings::find(&pages, &[drawn(&[line_under_a_word, frame])])
            .keep_labels_out_of_titles(&mut pages);

        assert_eq!(
            pages[0]
                .iter()
                .map(|block| block.no_title)
                .collect::<Vec<_>>(),
            [
                None,
                Some(NoTitle::PartOfAText),
                Some(NoTitle::DrawingLabel),
                Some(NoTitle::DrawingLabel),
                Some(NoTitle::DrawingLabel),
                Some(NoTitle::PartOfAText),
                None
            ]
        );
    }

    #[test]
    fn the_names_in_a_row_of_boxes_are_no_paragraph() {
        let boxes: Vec<Bbox> = (0..12)
            .map(|at| 40.0 * f64::from(at) + 60.0)
            .map(|left| (left, 100.0, left + 38.0, 120.0))
            .collect();
        let row = StructuredBlockRecord {
            lines: vec![StructuredLineRecord {
                spans: boxes
                    .iter()
                    .map(|b| span((b.0 + 9.0, 105.0, b.0 + 24.0, 115.0), "row "))
                    .collect(),
                ..Default::default()
            }],
            ..block((69.0, 105.0, 524.0, 115.0), "")
        };
        let arrow = (90.0, 120.0, 95.0, 150.0);
        let page = vec![
            row,
            block((60.0, 180.0, 200.0, 190.0), "Figure 11-60 A log"),
        ];

        assert_eq!(
            figures(page, drawn(&[boxes, vec![arrow]].concat())),
            [(57.0, 97.0, 541.0, 153.0)]
        );
    }

    #[test]
    fn a_caption_read_together_with_the_last_labels_still_ends_the_figure() {
        let line = |bbox: Bbox, text: &str| block(bbox, text).lines.remove(0);
        let labels_and_caption = StructuredBlockRecord {
            lines: vec![
                line((100.0, 160.0, 300.0, 170.0), "t = 0"),
                line((100.0, 172.0, 300.0, 182.0), "Figure 4.14 A queue"),
            ],
            ..block((100.0, 160.0, 300.0, 182.0), "t = 0\nFigure 4.14 A queue")
        };

        assert_eq!(
            figures(
                vec![labels_and_caption],
                drawn(&[(100.0, 90.0, 400.0, 155.0)])
            ),
            [(97.0, 87.0, 403.0, 174.0)]
        );
    }

    #[test]
    fn a_drawing_goes_to_the_side_where_the_document_puts_its_captions() {
        let caption = |top: f64, text: &str| block((100.0, top, 250.0, top + 10.0), text);
        let first = vec![caption(300.0, "Figure 1. Layers")];
        let second = vec![
            caption(100.0, "Figure 2. Before"),
            caption(300.0, "Figure 3. After"),
        ];
        let above = (100.0, 200.0, 300.0, 280.0);
        let below = (100.0, 330.0, 300.0, 380.0);
        let mut signals = [drawn(&[above]), drawn(&[above, below])];

        Drawings::find(&[first, second], &signals).cut_from_pages(&mut signals);

        let around = |b: Bbox| (b.0 - MARGIN, b.1 - MARGIN, b.2 + MARGIN, b.3 + MARGIN);
        assert_eq!(signals[1].composite_figures, [around(above)]);
    }

    #[test]
    fn a_caption_at_the_side_names_the_drawing_next_to_it() {
        let page = vec![
            block((100.0, 60.0, 500.0, 100.0), PROSE),
            block((100.0, 120.0, 180.0, 130.0), "Figure 12.19 Progress"),
            block((100.0, 300.0, 500.0, 340.0), PROSE),
        ];
        let axes = (220.0, 125.0, 400.0, 280.0);

        assert_eq!(
            figures(page, drawn(&[axes])),
            [(217.0, 122.0, 403.0, 283.0)]
        );
    }

    #[test]
    fn letters_here_and_there_are_a_drawing_and_lines_of_code_are_not() {
        let caption = || block((100.0, 200.0, 250.0, 210.0), "Figure 4.14: Two trees");
        let tree = |left: f64| {
            [
                block((left + 20.0, 100.0, left + 30.0, 110.0), "S"),
                block((left, 130.0, left + 10.0, 140.0), "c"),
                block((left + 40.0, 130.0, left + 50.0, 140.0), "d"),
            ]
        };
        let trees = [&tree(100.0)[..], &tree(250.0), &[caption()]].concat();
        let code = (0..5)
            .map(|line| 100.0 + 12.0 * f64::from(line))
            .map(|top| block((100.0, top, 220.0, top + 10.0), "let x = 1;"))
            .chain([caption()])
            .collect();

        assert_eq!(figures(trees, drawn(&[])).len(), 1);
        assert!(figures(code, drawn(&[])).is_empty());
    }

    #[test]
    fn a_running_head_does_not_narrow_the_figure_under_it() {
        let head = StructuredBlockRecord {
            role: Some(BlockRole::PageEdge),
            ..block((60.0, 30.0, 180.0, 40.0), "Chapter 3")
        };
        let page = vec![
            head,
            block((250.0, 300.0, 400.0, 310.0), "Figure 1-1. Order"),
        ];

        assert_eq!(
            figures(page, drawn(&[(100.0, 60.0, 500.0, 290.0)])),
            [(97.0, 57.0, 503.0, 293.0)]
        );
    }

    #[test]
    fn a_running_head_beside_an_ornament_stays_out_of_the_figure() {
        let mut head = block((95.0, 30.0, 240.0, 40.0), "Chapter 3");
        head.leave_out(LeftOutReason::RepeatedLine);
        let caption = block((250.0, 300.0, 400.0, 310.0), "Figure 1-1. Order");
        let ornament = (60.0, 30.0, 90.0, 52.0);
        let drawing = (100.0, 60.0, 500.0, 290.0);

        assert_eq!(
            figures(vec![head, caption], drawn(&[ornament, drawing])),
            [(97.0, 57.0, 503.0, 293.0)]
        );
    }

    #[test]
    fn numbers_in_the_frame_of_a_figure_do_not_cut_it() {
        let mut bits = block((110.0, 60.0, 490.0, 70.0), "63 3 2 1 0");
        bits.leave_out(LeftOutReason::PageNumber);
        let caption = block((100.0, 300.0, 250.0, 310.0), "Figure 17-2. Flags");
        let frame = (100.0, 50.0, 500.0, 290.0);

        assert_eq!(
            figures(vec![bits, caption], drawn(&[frame])),
            [(97.0, 47.0, 503.0, 293.0)]
        );
    }

    #[test]
    fn a_name_at_the_side_of_a_drawing_belongs_to_it() {
        let mut name = block((60.0, 60.0, 90.0, 70.0), "Tree");
        name.leave_out(LeftOutReason::Margin);
        let caption = block((100.0, 300.0, 250.0, 310.0), "Figure 3: Steps");
        let drawing = (100.0, 50.0, 500.0, 290.0);

        assert_eq!(
            figures(vec![name, caption], drawn(&[drawing])),
            [(57.0, 47.0, 503.0, 293.0)]
        );
    }

    #[test]
    fn a_sentence_in_small_letters_belongs_to_the_drawing() {
        let mut note = block((120.0, 250.0, 480.0, 256.0), PROSE);
        note.lines[0].spans[0].size = 6.0;
        let page = vec![
            block((100.0, 60.0, 500.0, 100.0), PROSE),
            note,
            block((100.0, 300.0, 250.0, 310.0), "Figure 5: Layers"),
        ];

        assert_eq!(
            figures(page, drawn(&[(100.0, 120.0, 500.0, 290.0)])),
            [(97.0, 117.0, 503.0, 293.0)]
        );
    }

    #[test]
    fn sentences_in_the_frame_of_a_figure_belong_to_it() {
        let page = vec![
            block((110.0, 120.0, 490.0, 160.0), PROSE),
            block((100.0, 300.0, 250.0, 310.0), "Figure 13: Two tasks"),
        ];
        let frame = (100.0, 100.0, 500.0, 290.0);

        assert_eq!(figures(page, drawn(&[frame])), [(97.0, 97.0, 503.0, 293.0)]);
    }

    #[test]
    fn a_line_that_goes_on_with_the_name_of_a_figure_is_no_caption() {
        let line = |bbox: Bbox, text: &str| block(bbox, text).lines.remove(0);
        let paragraph = StructuredBlockRecord {
            lines: vec![
                line((100.0, 100.0, 500.0, 110.0), PROSE),
                line((100.0, 112.0, 160.0, 122.0), "Figure 1-1."),
            ],
            ..block((100.0, 100.0, 500.0, 122.0), PROSE)
        };

        let plot = (100.0, 135.0, 500.0, 200.0);
        assert!(figures(vec![paragraph], drawn(&[plot])).is_empty());
    }

    #[test]
    fn a_list_of_figures_names_no_drawing() {
        let entries = (0..4).map(|at| {
            let top = 200.0 + 15.0 * f64::from(at);
            block(
                (100.0, top, 400.0, top + 10.0),
                &format!("Figure 1-{at}. A name"),
            )
        });
        let ornament = (100.0, 100.0, 400.0, 190.0);

        assert!(figures(entries.collect(), drawn(&[ornament])).is_empty());
    }

    #[test]
    fn the_other_column_keeps_its_own_drawing() {
        let page = vec![
            block((40.0, 60.0, 290.0, 100.0), PROSE),
            block((60.0, 300.0, 270.0, 310.0), "Figure 1: Left"),
            block((330.0, 300.0, 540.0, 310.0), "Figure 2: Right"),
        ];
        let (left, right) = ((60.0, 150.0, 280.0, 290.0), (320.0, 150.0, 540.0, 290.0));

        assert_eq!(figures(page, drawn(&[left, right])).len(), 2);
    }

    #[test]
    fn text_between_two_rules_is_no_drawing() {
        let page = vec![
            block((100.0, 110.0, 200.0, 180.0), "return x;"),
            block((100.0, 190.0, 250.0, 200.0), "Figure 1.3 A listing"),
        ];
        let rules = [(100.0, 100.0, 500.0, 100.5), (100.0, 185.0, 500.0, 185.5)];

        assert!(figures(page, drawn(&rules)).is_empty());
    }

    #[test]
    fn a_framed_picture_is_copied_and_one_with_an_arrow_on_it_is_cut() {
        let page = || {
            vec![block(
                (100.0, 300.0, 250.0, 310.0),
                "Figure 2-1. The window",
            )]
        };
        let picture = (100.0, 100.0, 400.0, 280.0);
        let with = |marks: &[Bbox]| PageSignals {
            images: vec![PlacedImage {
                object: (1, 0),
                bbox: picture,
                upright: true,
            }],
            ..drawn(marks)
        };
        let frame = (99.0, 99.0, 401.0, 281.0);
        let arrow = (150.0, 150.0, 200.0, 180.0);

        assert!(figures(page(), with(&[picture, frame])).is_empty());
        assert!(figures(page(), with(&[picture, SHEET])).is_empty());
        assert_eq!(figures(page(), with(&[picture, arrow])).len(), 1);
    }
}
