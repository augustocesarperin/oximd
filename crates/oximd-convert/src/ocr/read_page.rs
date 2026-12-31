use oximd_ocr::{LineBox, ReadLine, ReadPicture, ReadWord, Rule};
use oximd_pdf::{ReadPage, ReadSign, ReadText, TextTurn};

type Point = (f64, f64);

const MIN_CONFIDENCE: f32 = 0.5;
const SURE: f32 = 0.9;
const SURE_SHARE_OF_A_FIGURE_OF_TEXT: f32 = 0.8;
const WORD_MIN_ASPECT: f32 = 2.5;
const WRITING_MIN_HEIGHT: f32 = 0.6;
const WRITING_MIN_SHARE_OF_WIDTH: f32 = 0.1;
const UNKNOWN_LETTERS: char = '\u{fffd}';
pub(crate) const BOX_HEIGHT_EM: f64 = 1.19;
pub(crate) const BASELINE_SHARE: f64 = 0.77;
const MIN_TILT_DEGREES: f64 = 0.15;
const MAX_TILT_DEGREES: f64 = 10.0;
const TILT_MIN_ASPECT: f32 = 4.0;
const TILT_MIN_LINES: usize = 3;
const SAME_SIZE: f64 = 0.2;
const LARGE_LETTER_TIMES: f32 = 2.0;
const SAME_EDGE_LETTERS: f64 = 0.7;
const ON_THE_RULE: f32 = 0.3;

pub(crate) fn page_from_reading(
    picture: &ReadPicture,
    rules: &[Rule],
    pixels: (u32, u32),
    points_per_pixel: f64,
) -> ReadPage {
    let lines = picture.lines.iter().filter(|line| is_well_read(line));
    let lines: Vec<ReadLine> = lines.map(|line| without_rules(line, rules)).collect();
    let lines: Vec<&ReadLine> = lines.iter().collect();
    let upright = Upright::of(&lines, pixels, points_per_pixel);
    let mut texts = Vec::new();
    let mut openings_of_code = Vec::new();
    for (line, height) in lines.iter().zip(letter_heights(&lines)) {
        if line.code && upright.turn_of(&line.place) == TextTurn::Level {
            openings_of_code.push(texts.len());
        }
        texts.extend(upright.texts(line, height));
    }
    settle_sizes(&mut texts);
    settle_edges_of_code(&mut texts, &openings_of_code);
    ReadPage {
        width: upright.width,
        height: upright.height,
        texts,
        signs: picture
            .signs
            .iter()
            .filter_map(|sign| upright.sign(sign))
            .collect(),
        rules: rules.iter().map(|&rule| upright.rule(rule)).collect(),
    }
}

fn without_rules(line: &ReadLine, rules: &[Rule]) -> ReadLine {
    let is_a_rule = |word: &ReadWord| {
        let height = line.place.height;
        let (x, y) = line.place.at((word.start + word.end) / 2.0, height / 2.0);
        let passes = |&(x0, y0, x1, y1): &Rule| {
            (y0.min(y1)..=y0.max(y1)).contains(&y)
                && (x0 - x).abs().max((x1 - x).abs()) <= ON_THE_RULE * height
        };
        word.text == "|" && rules.iter().any(passes)
    };
    let words = line.words.iter().filter(|word| !is_a_rule(word));
    ReadLine {
        words: words.cloned().collect(),
        ..line.clone()
    }
}

fn letter_heights(lines: &[&ReadLine]) -> Vec<f32> {
    let usual = LetterSize::usual(lines);
    let own = |line: &ReadLine| usual.height * LetterSize::compared(line, usual);
    let in_code = lines
        .iter()
        .filter(|line| line.code && !holds_one_sign(line));
    let of_code = middle(in_code.map(|line| own(line)).collect());
    let height = |line: &&ReadLine| of_code.filter(|_| line.code).unwrap_or_else(|| own(line));
    lines.iter().map(height).collect()
}

fn middle(mut values: Vec<f32>) -> Option<f32> {
    let at = values.len() / 2;
    (!values.is_empty()).then(|| *values.select_nth_unstable_by(at, f32::total_cmp).1)
}

fn is_well_read(line: &ReadLine) -> bool {
    let unknown = |word: &&ReadWord| word.text.contains(UNKNOWN_LETTERS);
    let unknown = line.words.iter().filter(unknown).count();
    line.confidence >= MIN_CONFIDENCE && 2 * unknown < line.words.len()
}

pub(crate) fn leave_out_strokes_of_a_figure(lines: &mut Vec<ReadLine>) {
    let is_sure = |line: &ReadLine| line.code || line.confidence >= SURE;
    let sure = lines.iter().filter(|line| is_sure(line)).count();
    if (sure as f32) < SURE_SHARE_OF_A_FIGURE_OF_TEXT * lines.len() as f32 {
        lines.retain(is_sure);
    }
}

pub(crate) fn holds_unread_text(lines: &[ReadLine], page_width: u32) -> bool {
    let (read, unread): (Vec<&ReadLine>, Vec<&ReadLine>) =
        lines.iter().partition(|line| is_well_read(line));
    let usual = middle(read.iter().map(|line| line.place.height).collect()).unwrap_or(0.0);
    let is_writing = |line: &&&ReadLine| {
        line.place.length >= WORD_MIN_ASPECT * line.place.height
            && line.place.height >= WRITING_MIN_HEIGHT * usual
    };
    let writing = unread.iter().filter(is_writing);
    let length: f32 = writing.map(|line| line.place.length).sum();
    length > WRITING_MIN_SHARE_OF_WIDTH * page_width as f32
}

#[derive(Clone, Copy)]
struct LetterSize {
    height: f32,
    width: f32,
}

impl LetterSize {
    fn of(line: &ReadLine) -> Self {
        Self {
            height: line.place.height,
            width: line.place.length / line.text().chars().count().max(1) as f32,
        }
    }

    fn compared(line: &ReadLine, usual: Self) -> f32 {
        let times = Self::of(line).times(usual);
        if holds_one_sign(line) && times < LARGE_LETTER_TIMES {
            1.0
        } else {
            times
        }
    }

    fn usual(lines: &[&ReadLine]) -> Self {
        let middle = |side: fn(&Self) -> f32| {
            let mut sides: Vec<(f32, usize)> = lines
                .iter()
                .map(|line| (side(&Self::of(line)), letters_in(line)))
                .collect();
            sides.sort_by(|a, b| a.0.total_cmp(&b.0));
            let half = sides.iter().map(|side| side.1).sum::<usize>() / 2;
            let mut seen = 0;
            let middle = sides.iter().find(|side| {
                seen += side.1;
                seen > half
            });
            middle.map_or(1.0, |side| side.0)
        };
        Self {
            height: middle(|size| size.height),
            width: middle(|size| size.width),
        }
    }

    fn times(self, usual: Self) -> f32 {
        let (taller, wider) = (self.height / usual.height, self.width / usual.width);
        if taller > 1.0 && wider > 1.0 {
            taller.min(wider)
        } else if taller < 1.0 && wider < 1.0 {
            taller.max(wider)
        } else {
            1.0
        }
    }
}

fn holds_one_sign(line: &ReadLine) -> bool {
    line.text().chars().count() == 1
}

struct Upright {
    quarter: usize,
    cos: f64,
    sin: f64,
    center: Point,
    scale: f64,
    width: f64,
    height: f64,
}

impl Upright {
    fn of(lines: &[&ReadLine], pixels: (u32, u32), scale: f64) -> Self {
        let mut letters = [0usize; 4];
        for line in lines {
            letters[quarter(degrees(&line.place))] += letters_in(line);
        }
        let most = letters.iter().copied().max().unwrap_or(0);
        let quarter = letters
            .iter()
            .position(|&count| count == most)
            .filter(|_| most > 0)
            .unwrap_or(0);
        let angle = (quarter as f64 * 90.0 + tilt(lines, quarter)).to_radians();
        let (width, height) = (f64::from(pixels.0), f64::from(pixels.1));
        let (upright_width, upright_height) = if quarter % 2 == 0 {
            (width, height)
        } else {
            (height, width)
        };
        Self {
            quarter,
            cos: angle.cos(),
            sin: angle.sin(),
            center: (width / 2.0, height / 2.0),
            scale,
            width: upright_width * scale,
            height: upright_height * scale,
        }
    }

    fn point(&self, (x, y): (f32, f32)) -> Point {
        let (x, y) = (f64::from(x) - self.center.0, f64::from(y) - self.center.1);
        (
            (x * self.cos + y * self.sin) * self.scale + self.width / 2.0,
            (y * self.cos - x * self.sin) * self.scale + self.height / 2.0,
        )
    }

    fn texts(&self, line: &ReadLine, height: f32) -> Vec<ReadText> {
        let place = &line.place;
        let box_height = if holds_one_sign(line) {
            height
        } else {
            place.height
        };
        let baseline = place.height / 2.0 + box_height * (BASELINE_SHARE as f32 - 0.5);
        let turn = self.turn_of(&line.place);
        let middle = self.point(place.at(place.length / 2.0, baseline));
        let on_baseline = |along: f32| {
            let (x, y) = self.point(place.at(along, baseline));
            match turn {
                TextTurn::Level => (x, middle.1),
                TextTurn::Up | TextTurn::Down => (middle.0, y),
            }
        };
        let text = |(index, word): (usize, &ReadWord)| {
            let is_last = index + 1 == line.words.len();
            let space = if is_last { "" } else { " " };
            let (start, end) = (on_baseline(word.start), on_baseline(word.end));
            ReadText {
                text: format!("{}{space}", word.text),
                left: start.0,
                right: end.0,
                baseline: start.1,
                end_baseline: end.1,
                size: f64::from(height) * self.scale / BOX_HEIGHT_EM,
                turn,
                code: line.code,
            }
        };
        line.words.iter().enumerate().map(text).collect()
    }

    fn rule(&self, (x0, y0, x1, y1): Rule) -> (f64, f64, f64, f64) {
        let (a, b) = (self.point((x0, y0)), self.point((x1, y1)));
        if (a.0 - b.0).abs() > (a.1 - b.1).abs() {
            let y = (a.1 + b.1) / 2.0;
            (a.0.min(b.0), y, a.0.max(b.0), y)
        } else {
            let x = (a.0 + b.0) / 2.0;
            (x, a.1.min(b.1), x, a.1.max(b.1))
        }
    }

    fn sign(&self, sign: &oximd_ocr::ReadSign) -> Option<ReadSign> {
        if self.turn_of(&sign.place) != TextTurn::Level {
            return None;
        }
        let place = &sign.place;
        let scaled = |length: f32| f64::from(length) * self.scale;
        let (middle, baseline) = self.point(place.at(place.length / 2.0, sign.base));
        Some(ReadSign {
            text: sign.text.to_string(),
            shape: sign.shape,
            left: middle - scaled(place.length) / 2.0,
            right: middle + scaled(place.length) / 2.0,
            top: baseline - scaled(sign.base),
            baseline,
            bottom: baseline + scaled(place.height - sign.base),
            size: scaled(sign.size),
            slanted: sign.slanted,
            bold: sign.bold,
            math: sign.math,
        })
    }

    fn turn_of(&self, place: &LineBox) -> TextTurn {
        match (quarter(degrees(place)) + 4 - self.quarter) % 4 {
            1 => TextTurn::Down,
            3 => TextTurn::Up,
            _ => TextTurn::Level,
        }
    }
}

fn degrees(place: &LineBox) -> f64 {
    let (x, y) = place.along;
    f64::from(y).atan2(f64::from(x)).to_degrees()
}

fn quarter(degrees: f64) -> usize {
    (degrees / 90.0).round().rem_euclid(4.0) as usize
}

fn letters_in(line: &ReadLine) -> usize {
    line.words
        .iter()
        .map(|word| word.text.chars().count())
        .sum()
}

fn tilt(lines: &[&ReadLine], page_quarter: usize) -> f64 {
    let mut long: Vec<(f64, f32)> = lines
        .iter()
        .filter(|line| line.place.length >= line.place.height * TILT_MIN_ASPECT)
        .filter(|line| quarter(degrees(&line.place)) == page_quarter)
        .map(|line| {
            let off = degrees(&line.place) - page_quarter as f64 * 90.0;
            (off - (off / 360.0).round() * 360.0, line.place.length)
        })
        .collect();
    if long.len() < TILT_MIN_LINES {
        return 0.0;
    }
    long.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = long.iter().map(|line| line.1).sum::<f32>() / 2.0;
    let mut seen = 0.0;
    let middle = long
        .iter()
        .find(|line| {
            seen += line.1;
            seen >= half
        })
        .map_or(0.0, |line| line.0);
    if (MIN_TILT_DEGREES..=MAX_TILT_DEGREES).contains(&middle.abs()) {
        middle
    } else {
        0.0
    }
}

fn settle_edges_of_code(texts: &mut [ReadText], openings: &[usize]) {
    let widths = texts.iter().filter(|text| text.code).map(|text| {
        let letters = text.text.trim_end().chars().count().max(1);
        (text.right - text.left) / letters as f64
    });
    let mut widths: Vec<f64> = widths.collect();
    let mut edges: Vec<(f64, usize)> = openings.iter().map(|&at| (texts[at].left, at)).collect();
    if edges.is_empty() {
        return;
    }
    widths.sort_by(f64::total_cmp);
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let same_edge = SAME_EDGE_LETTERS * widths[widths.len() / 2];
    let mut rest = &edges[..];
    while let Some(&(first, _)) = rest.first() {
        let count = rest.partition_point(|edge| edge.0 - first < same_edge);
        let (level, others) = rest.split_at(count.max(1));
        for &(_, at) in level {
            texts[at].left = level[level.len() / 2].0;
        }
        rest = others;
    }
}

fn settle_sizes(texts: &mut [ReadText]) {
    let mut rest: Vec<usize> = (0..texts.len()).collect();
    while !rest.is_empty() {
        let mut sizes: Vec<(f64, usize)> = rest
            .iter()
            .map(|&index| (texts[index].size, texts[index].text.trim().chars().count()))
            .collect();
        sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = sizes.iter().map(|size| size.1).sum::<usize>() / 2;
        let mut seen = 0;
        let usual = sizes
            .iter()
            .find(|size| {
                seen += size.1;
                seen >= half
            })
            .map_or(sizes[0].0, |size| size.0);
        rest.retain(|&index| {
            let close = (texts[index].size - usual).abs() <= usual * SAME_SIZE;
            if close {
                texts[index].size = usual;
            }
            !close
        });
    }
}

#[cfg(test)]
mod tests;
