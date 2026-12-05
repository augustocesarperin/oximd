use oximd_ocr::{ReadLine, Rule};
use oximd_pdf::{ReadPage, ReadText, TextTurn};

type Point = (f64, f64);

const MIN_CONFIDENCE: f32 = 0.5;
pub(crate) const BOX_HEIGHT_EM: f64 = 1.08;
pub(crate) const BASELINE_SHARE: f64 = 0.8;
const MIN_TILT_DEGREES: f64 = 0.15;
const MAX_TILT_DEGREES: f64 = 10.0;
const TILT_MIN_ASPECT: f32 = 4.0;
const TILT_MIN_LINES: usize = 3;
const SAME_SIZE: f64 = 0.2;

pub(crate) fn page_from_reading(
    lines: &[ReadLine],
    rules: &[Rule],
    pixels: (u32, u32),
    points_per_pixel: f64,
) -> ReadPage {
    let lines: Vec<&ReadLine> = lines
        .iter()
        .filter(|line| line.confidence >= MIN_CONFIDENCE)
        .collect();
    let upright = Upright::of(&lines, pixels, points_per_pixel);
    let mut texts = Vec::new();
    for line in &lines {
        let place = &line.place;
        let baseline = place.height * BASELINE_SHARE as f32;
        let size = f64::from(place.height) * points_per_pixel / BOX_HEIGHT_EM;
        let turn = upright.turn_of(line);
        let count = line.words.len();
        for (index, word) in line.words.iter().enumerate() {
            let start = upright.point(place.at(word.start, baseline));
            let end = upright.point(place.at(word.end, baseline));
            let middle = upright.point(place.at(place.length / 2.0, baseline));
            let space = if index + 1 < count { " " } else { "" };
            let (start, end) = match turn {
                TextTurn::Level => ((start.0, middle.1), (end.0, middle.1)),
                TextTurn::Up | TextTurn::Down => ((middle.0, start.1), (middle.0, end.1)),
            };
            texts.push(ReadText {
                text: format!("{}{space}", word.text),
                left: start.0,
                right: end.0,
                baseline: start.1,
                end_baseline: end.1,
                size,
                turn,
            });
        }
    }
    settle_sizes(&mut texts);
    ReadPage {
        width: upright.width,
        height: upright.height,
        texts,
        rules: rules
            .iter()
            .map(|&(x0, y0, x1, y1)| {
                let (a, b) = (upright.point((x0, y0)), upright.point((x1, y1)));
                if (a.0 - b.0).abs() > (a.1 - b.1).abs() {
                    let y = (a.1 + b.1) / 2.0;
                    (a.0.min(b.0), y, a.0.max(b.0), y)
                } else {
                    let x = (a.0 + b.0) / 2.0;
                    (x, a.1.min(b.1), x, a.1.max(b.1))
                }
            })
            .collect(),
    }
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
            letters[quarter(degrees(line))] += letters_in(line);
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

    fn turn_of(&self, line: &ReadLine) -> TextTurn {
        match (quarter(degrees(line)) + 4 - self.quarter) % 4 {
            1 => TextTurn::Down,
            3 => TextTurn::Up,
            _ => TextTurn::Level,
        }
    }
}

fn degrees(line: &ReadLine) -> f64 {
    let (x, y) = line.place.along;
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
        .filter(|line| quarter(degrees(line)) == page_quarter)
        .map(|line| {
            let off = degrees(line) - page_quarter as f64 * 90.0;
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
    use oximd_ocr::{LineBox, ReadWord};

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
        }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.5
    }

    #[test]
    fn a_line_lands_in_points_on_its_baseline() {
        let lines = [line("Alpha", (500.0, 200.0), 0.0, 400.0, 54.0)];

        let page = page_from_reading(&lines, &[], (1000, 2000), 0.5);

        let text = &page.texts[0];
        assert_eq!((page.width, page.height), (500.0, 1000.0));
        assert!(near(text.left, 150.0) && near(text.right, 350.0));
        assert!(near(text.baseline, (200.0 - 27.0 + 43.2) * 0.5));
        assert!(near(text.size, 25.0));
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

        let page = page_from_reading(&lines, &[rule], (1000, 1000), 1.0);

        let (x0, y0, x1, y1) = page.rules[0];
        assert_eq!(y0, y1);
        assert!(x1 - x0 > 599.0);
        assert!(near(page.texts[1].baseline - page.texts[0].baseline, 60.0));
    }

    #[test]
    fn a_page_scanned_on_its_side_is_turned_upright() {
        let lines = [
            line("first row of text", (100.0, 500.0), 270.0, 600.0, 40.0),
            line("second row of text", (160.0, 500.0), 270.0, 600.0, 40.0),
        ];

        let page = page_from_reading(&lines, &[], (800, 1000), 1.0);

        assert_eq!((page.width, page.height), (1000.0, 800.0));
        assert!(page.texts.iter().all(|text| text.turn == TextTurn::Level));
        assert!(page.texts[0].baseline < page.texts[1].baseline);
        assert!(page.texts[0].left < page.texts[0].right);
    }

    #[test]
    fn a_label_running_up_the_margin_keeps_its_turn() {
        let lines = [
            line("a long row of body text", (500.0, 100.0), 0.0, 800.0, 40.0),
            line("label", (20.0, 500.0), 270.0, 200.0, 40.0),
        ];

        let page = page_from_reading(&lines, &[], (1000, 1000), 1.0);

        assert_eq!(page.texts[0].turn, TextTurn::Level);
        assert_eq!(page.texts[1].turn, TextTurn::Up);
    }

    #[test]
    fn body_lines_of_nearly_one_size_share_it_and_a_title_keeps_its_own() {
        let lines = [
            line("a title", (500.0, 50.0), 0.0, 300.0, 80.0),
            line("body text one", (500.0, 150.0), 0.0, 800.0, 40.0),
            line("body text two", (500.0, 200.0), 0.0, 800.0, 43.0),
            line("body text six", (500.0, 250.0), 0.0, 800.0, 38.0),
        ];

        let page = page_from_reading(&lines, &[], (1000, 1000), 1.0);

        let sizes: Vec<f64> = page.texts.iter().map(|text| text.size).collect();
        assert!(sizes[1] == sizes[2] && sizes[2] == sizes[3]);
        assert!(sizes[0] > sizes[1] * 1.5);
    }

    #[test]
    fn a_doubtful_reading_is_left_out() {
        let mut stain = line("x;1", (300.0, 300.0), 0.0, 90.0, 40.0);
        stain.confidence = 0.3;

        assert!(
            page_from_reading(&[stain], &[], (1000, 1000), 1.0)
                .texts
                .is_empty()
        );
    }
}
