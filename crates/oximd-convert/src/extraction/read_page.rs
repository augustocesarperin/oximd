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
mod tests {
    use super::*;

    fn line(text: &str, center: (f32, f32), degrees: f32, length: f32, height: f32) -> ReadLine {
        let angle = degrees.to_radians();
        ReadLine {
            place: LineBox {
                center,
                along: (angle.cos(), angle.sin()),
                length,
                height,
            },
            words: vec![ReadWord {
                text: text.to_string(),
                start: 0.0,
                end: length,
            }],
            confidence: 0.9,
            code: false,
        }
    }

    fn laid_out(lines: &[ReadLine], rules: &[Rule], pixels: (u32, u32), scale: f64) -> ReadPage {
        let picture = ReadPicture {
            lines: lines.to_vec(),
            ..ReadPicture::default()
        };
        page_from_reading(&picture, rules, pixels, scale)
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.5
    }

    #[test]
    fn a_line_lands_in_points_on_its_baseline() {
        let lines = [line("Alpha", (500.0, 200.0), 0.0, 400.0, 54.0)];

        let page = laid_out(&lines, &[], (1000, 2000), 0.5);

        let text = &page.texts[0];
        assert_eq!((page.width, page.height), (500.0, 1000.0));
        assert!(near(text.left, 150.0) && near(text.right, 350.0));
        assert!(near(text.baseline, (200.0 - 27.0 + 41.6) * 0.5));
        assert!(near(text.size, 22.7));
    }

    #[test]
    fn a_tilted_scan_is_set_straight_with_its_rules() {
        let tilt = 2.0f32;
        let slope = tilt.to_radians().tan();
        let lines: Vec<ReadLine> = (0..5)
            .map(|row| {
                line(
                    "words of a row",
                    (500.0, 300.0 + row as f32 * 60.0),
                    tilt,
                    600.0,
                    40.0,
                )
            })
            .collect();
        let rule = (200.0, 700.0 - 300.0 * slope, 800.0, 700.0 + 300.0 * slope);

        let page = laid_out(&lines, &[rule], (1000, 1000), 1.0);

        let (x0, y0, x1, y1) = page.rules[0];
        assert_eq!(y0, y1);
        assert!(x1 - x0 > 599.0);
        assert!(near(page.texts[1].baseline - page.texts[0].baseline, 60.0));
    }

    #[test]
    fn a_rule_of_a_table_read_as_a_letter_is_no_text() {
        let mut row = line("", (500.0, 100.0), 0.0, 400.0, 40.0);
        let word = |(text, start): (&str, f32)| ReadWord {
            text: text.to_string(),
            start,
            end: start + 20.0,
        };
        row.words = [
            ("a", 0.0),
            ("|", 90.0),
            ("b", 180.0),
            ("|", 290.0),
            ("c", 380.0),
        ]
        .map(word)
        .to_vec();
        let rules = [(402.0, 40.0, 402.0, 400.0), (300.0, 80.0, 700.0, 80.0)];

        let page = laid_out(&[row], &rules, (1000, 1000), 1.0);

        let texts: Vec<&str> = page.texts.iter().map(|text| text.text.trim()).collect();
        assert_eq!(texts, ["a", "b", "|", "c"]);
    }

    #[test]
    fn a_page_scanned_on_its_side_is_turned_upright() {
        let lines = [
            line("first row of text", (100.0, 500.0), 270.0, 600.0, 40.0),
            line("second row of text", (160.0, 500.0), 270.0, 600.0, 40.0),
        ];

        let page = laid_out(&lines, &[], (800, 1000), 1.0);

        assert_eq!((page.width, page.height), (1000.0, 800.0));
        assert!(page.texts.iter().all(|text| text.turn == TextTurn::Level));
        assert!(page.texts[0].baseline < page.texts[1].baseline);
        assert!(page.texts[0].left < page.texts[0].right);
    }

    #[test]
    fn lines_of_code_that_open_at_nearly_one_place_open_at_one_place() {
        let opening = |left: f32, row: f32| ReadLine {
            code: true,
            ..line(
                "count += 1",
                (left + 50.0, 100.0 + row * 30.0),
                0.0,
                100.0,
                20.0,
            )
        };
        let lines = [
            opening(200.0, 0.0),
            opening(240.0, 1.0),
            opening(205.0, 2.0),
            opening(236.0, 3.0),
            opening(202.0, 4.0),
        ];

        let page = laid_out(&lines, &[], (1000, 1000), 1.0);

        let lefts: Vec<f64> = page.texts.iter().map(|text| text.left).collect();
        assert_eq!(lefts, [202.0, 240.0, 202.0, 240.0, 202.0]);
        assert!(page.texts.iter().all(|text| text.code));
    }

    #[test]
    fn a_label_running_up_the_margin_keeps_its_turn() {
        let lines = [
            line("a long row of body text", (500.0, 100.0), 0.0, 800.0, 40.0),
            line("label", (20.0, 500.0), 270.0, 200.0, 40.0),
        ];

        let page = laid_out(&lines, &[], (1000, 1000), 1.0);

        assert_eq!(page.texts[0].turn, TextTurn::Level);
        assert_eq!(page.texts[1].turn, TextTurn::Up);
    }

    #[test]
    fn body_lines_of_nearly_one_size_share_it_and_a_title_keeps_its_own() {
        let lines = [
            line("a title", (500.0, 50.0), 0.0, 900.0, 80.0),
            line("body text one", (500.0, 150.0), 0.0, 800.0, 40.0),
            line("body text two", (500.0, 200.0), 0.0, 800.0, 43.0),
            line("body text six", (500.0, 250.0), 0.0, 800.0, 38.0),
        ];

        let page = laid_out(&lines, &[], (1000, 1000), 1.0);

        let sizes: Vec<f64> = page.texts.iter().map(|text| text.size).collect();
        assert!(sizes[1] == sizes[2] && sizes[2] == sizes[3]);
        assert!(sizes[0] > sizes[1] * 1.5);
    }

    #[test]
    fn a_tall_box_around_letters_of_the_usual_width_is_no_title() {
        let lines = [
            line("body text one", (500.0, 50.0), 0.0, 800.0, 70.0),
            line("body text two", (500.0, 150.0), 0.0, 800.0, 40.0),
            line("body text six", (500.0, 200.0), 0.0, 800.0, 40.0),
        ];

        let page = laid_out(&lines, &[], (1000, 1000), 1.0);

        assert_eq!(page.texts[0].size, page.texts[1].size);
    }

    #[test]
    fn a_brace_alone_has_the_size_and_the_baseline_of_the_text_beside_it() {
        let lines = [
            line("if (a == b)", (300.0, 100.0), 0.0, 220.0, 40.0),
            line("{", (200.0, 150.0), 0.0, 28.0, 62.0),
            line("count += 1;", (300.0, 200.0), 0.0, 220.0, 40.0),
            line("W", (100.0, 300.0), 0.0, 100.0, 120.0),
        ];

        let page = laid_out(&lines, &[], (1000, 1000), 1.0);

        let [first, brace, last, capital] = &page.texts[..] else {
            panic!("four texts");
        };
        assert_eq!(brace.size, first.size);
        assert!(near(brace.baseline - first.baseline, 50.0));
        assert!(near(last.baseline - brace.baseline, 50.0));
        assert!(capital.size > first.size * 2.0);
    }

    #[test]
    fn the_lines_of_a_listing_have_one_size_whatever_their_length() {
        let code = |text: &str, row: f32, length: f32, height: f32| ReadLine {
            code: true,
            ..line(text, (300.0, 400.0 + row * 25.0), 0.0, length, height)
        };
        let prose = "a long line of the text around the listing";
        let lines = [
            line(prose, (500.0, 100.0), 0.0, 840.0, 40.0),
            line(prose, (500.0, 150.0), 0.0, 840.0, 40.0),
            code("if (a == b)", 0.0, 130.0, 24.0),
            code("{", 1.0, 10.0, 36.0),
            code("count += 1;", 2.0, 130.0, 24.0),
            code("print(a);", 3.0, 200.0, 24.0),
        ];

        let page = laid_out(&lines, &[], (1000, 1000), 1.0);

        let sizes: Vec<f64> = page.texts.iter().map(|text| text.size).collect();
        assert!(sizes[2..].iter().all(|size| *size == sizes[2]));
        assert!(sizes[2] < sizes[0] * 0.7);
    }

    #[test]
    fn text_that_was_seen_but_not_read_is_told() {
        let mut scrawl = line("ley Dernt", (300.0, 300.0), 0.0, 200.0, 40.0);
        scrawl.confidence = 0.3;
        let unsure = |text: &str, length: f32, height: f32| ReadLine {
            confidence: 0.3,
            ..line(text, (300.0, 400.0), 0.0, length, height)
        };
        let read = [
            line("printed", (300.0, 100.0), 0.0, 200.0, 40.0),
            unsure("x", 40.0, 40.0),
            unsure("dirt", 200.0, 20.0),
            unsure("ink", 90.0, 30.0),
            scrawl,
        ];

        assert!(holds_unread_text(&read, 1000));
        assert!(!holds_unread_text(&read[..4], 1000));
    }

    #[test]
    fn strokes_of_a_drawing_are_no_text_of_the_figure() {
        let read = |text: &str, confidence: f32, code: bool| ReadLine {
            confidence,
            code,
            ..line(text, (300.0, 100.0), 0.0, 200.0, 40.0)
        };

        let texts_left = |mut lines: Vec<ReadLine>| {
            leave_out_strokes_of_a_figure(&mut lines);
            lines.iter().map(ReadLine::text).collect::<Vec<_>>()
        };
        let label = read("High Change", 0.95, false);
        let code = read("let x = 1;", 0.7, true);
        let unsure = read("JhtL(P.", 0.7, false);

        let drawing = vec![label.clone(), code, unsure.clone()];
        assert_eq!(texts_left(drawing), ["High Change", "let x = 1;"]);
        let table = [vec![label; 9], vec![unsure]].concat();
        assert_eq!(texts_left(table).len(), 10);
    }

    #[test]
    fn a_line_in_letters_the_reader_does_not_know_is_left_out_and_told() {
        let of_words = |words: &[&str]| {
            let mut read = line("", (300.0, 100.0), 0.0, 400.0, 40.0);
            read.words = words
                .iter()
                .enumerate()
                .map(|(at, word)| ReadWord {
                    text: word.to_string(),
                    start: at as f32 * 100.0,
                    end: at as f32 * 100.0 + 80.0,
                })
                .collect();
            read
        };
        let foreign = of_words(&["\u{fffd}", "\u{fffd}", "2026"]);
        let quoted = of_words(&["The", "word", "\u{fffd}", "means"]);

        let page = laid_out(&[foreign.clone(), quoted.clone()], &[], (1000, 1000), 1.0);

        let texts: Vec<&str> = page.texts.iter().map(|text| text.text.as_str()).collect();
        assert_eq!(texts.concat().matches('\u{fffd}').count(), 1);
        assert!(!texts.concat().contains("2026"));
        assert!(holds_unread_text(&[foreign], 1000));
        assert!(!holds_unread_text(&[quoted], 1000));
    }

    #[test]
    fn a_doubtful_reading_is_left_out() {
        let mut stain = line("x;1", (300.0, 300.0), 0.0, 90.0, 40.0);
        stain.confidence = 0.3;

        assert!(laid_out(&[stain], &[], (1000, 1000), 1.0).texts.is_empty());
    }
}
