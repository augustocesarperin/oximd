use std::ops::RangeInclusive;

use oximd_core::SignShape;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::LineBox;
use crate::formula_signs::ReadSign;
use crate::rules::{Limits, strokes};

const MIN_LENGTH_EM: f32 = 0.7;
const MAX_THICKNESS_EM: f32 = 0.15;
const MAX_BREAK_EM: f32 = 0.12;
const MAX_CROSSING_EM: f32 = 0.5;
const MIN_CONTRAST: f32 = 24.0;
const CONTRAST_SHARE: f32 = 0.3;
const DASHES: [&str; 6] = ["-", "−", "–", "—", "=", "¯"];
const DASH_REACH_EM: f32 = 0.2;
const TIMES_LONGER: f32 = 1.4;
const PIECES_APART_EM: f32 = 0.2;
const PIECES_OFF_EM: f32 = 0.08;
const MAX_LENGTH_OF_A_SIGN_EM: f32 = 2.2;
const SAME_END_EM: f32 = 0.25;
const EQUALS_HEIGHT_EM: RangeInclusive<f32> = 0.1..=0.65;
const REACH_OF_A_FRACTION_EM: f32 = 0.45;
const AXIS_EM: f32 = 0.25;
const SPECKS: [&str; 5] = [".", ",", "·", "'", "˙"];

pub(crate) fn with_bars(
    mut signs: Vec<ReadSign>,
    ink: &NdTensor<f32, 4>,
    em: f32,
) -> Vec<ReadSign> {
    let mut strokes = find(ink, em);
    while let Some((equals, upper, lower)) = equals_sign(&strokes, &signs, em) {
        strokes.swap_remove(upper.max(lower));
        strokes.swap_remove(upper.min(lower));
        signs.retain(|sign| !(is_a_dash(sign) && equals.place.covers(sign.place.center)));
        signs.push(equals);
    }
    let dashes: Vec<ReadSign> = signs
        .iter()
        .filter(|sign| is_a_dash(sign))
        .cloned()
        .collect();
    signs.retain(|sign| {
        !is_a_dash(sign) || !strokes.iter().any(|stroke| is_part_of(sign, stroke, em))
    });
    strokes.retain(|stroke| !signs.iter().any(|sign| crosses(sign, stroke)));
    let read = strokes.into_iter().map(|stroke| {
        let is_a_minus = stroke.place.length <= MAX_LENGTH_OF_A_SIGN_EM * em
            && !stands_by_something(&stroke, &signs, em);
        if is_a_minus {
            let seen = dashes.iter().find(|dash| is_part_of(dash, &stroke, em));
            on_the_axis("−", stroke.place, seen, em)
        } else {
            stroke
        }
    });
    let read: Vec<ReadSign> = read.collect();
    signs.extend(read);
    signs
}

fn is_a_dash(sign: &ReadSign) -> bool {
    sign.shape == SignShape::Bar || DASHES.contains(&sign.text)
}

fn equals_sign(
    strokes: &[ReadSign],
    signs: &[ReadSign],
    em: f32,
) -> Option<(ReadSign, usize, usize)> {
    let are_two_halves = |a: &ReadSign, b: &ReadSign| {
        let ((left, _, right, _), (from, _, to, _)) = (a.place.bounds(), b.place.bounds());
        let apart = (b.place.center.1 - a.place.center.1) / em;
        (left - from).abs().max((right - to).abs()) <= SAME_END_EM * em
            && right.max(to) - left.min(from) <= MAX_LENGTH_OF_A_SIGN_EM * em
            && EQUALS_HEIGHT_EM.contains(&apart)
    };
    for (upper, above) in strokes.iter().enumerate() {
        for (lower, below) in strokes.iter().enumerate() {
            if !are_two_halves(above, below) {
                continue;
            }
            let place = around(above.place, below.place);
            let seen = signs
                .iter()
                .find(|sign| sign.text == "=" && place.covers(sign.place.center));
            let equals = on_the_axis("=", place, seen, em);
            if !stands_by_something(&equals, signs, em) {
                return Some((equals, upper, lower));
            }
        }
    }
    None
}

fn around(a: LineBox, b: LineBox) -> LineBox {
    let ((left, top, right, bottom), (from, high, to, low)) = (a.bounds(), b.bounds());
    let (left, top, right, bottom) = (
        left.min(from),
        top.min(high),
        right.max(to),
        bottom.max(low),
    );
    LineBox {
        center: ((left + right) / 2.0, (top + bottom) / 2.0),
        along: (1.0, 0.0),
        length: right - left,
        height: bottom - top,
    }
}

fn on_the_axis(text: &'static str, place: LineBox, seen: Option<&ReadSign>, em: f32) -> ReadSign {
    let size = seen.map_or(em, |seen| seen.size);
    ReadSign {
        text,
        shape: SignShape::Usual,
        place,
        base: place.height / 2.0 + AXIS_EM * size,
        size,
        slanted: false,
        bold: false,
        math: true,
        certainty: seen.map_or(1.0, |seen| seen.certainty),
    }
}

fn stands_by_something(stroke: &ReadSign, signs: &[ReadSign], em: f32) -> bool {
    let (left, top, right, bottom) = stroke.place.bounds();
    let reach = REACH_OF_A_FRACTION_EM * em;
    signs.iter().any(|sign| {
        let (_, high, _, low) = sign.place.bounds();
        !is_a_dash(sign)
            && !SPECKS.contains(&sign.text)
            && (left..=right).contains(&sign.place.center.0)
            && high <= bottom + reach
            && low >= top - reach
    })
}

fn find(ink: &NdTensor<f32, 4>, em: f32) -> Vec<ReadSign> {
    let (rows, columns) = (ink.size(2), ink.size(3));
    let light: Vec<u8> = ink.iter().map(|ink| ((1.0 - ink) * 255.0) as u8).collect();
    let mut levels = light.clone();
    levels.sort_unstable();
    let level = |share: f32| f32::from(levels[((levels.len() - 1) as f32 * share) as usize]);
    if levels.is_empty() {
        return Vec::new();
    }
    let contrast = ((level(0.6) - level(0.01)) * CONTRAST_SHARE).max(MIN_CONTRAST);
    let limits = Limits {
        min_length: (MIN_LENGTH_EM * em) as usize,
        max_thickness: (MAX_THICKNESS_EM * em).ceil() as usize,
        max_break: (MAX_BREAK_EM * em) as usize,
        max_crossing: (MAX_CROSSING_EM * em) as usize,
        contrast: contrast as u16,
        parts_close_lines: true,
    };
    let strokes = strokes(rows, columns, &limits, |row, column| {
        light[row * columns + column]
    });
    let bar = |(left, right, top, bottom): (f32, f32, f32, f32)| ReadSign {
        text: "",
        shape: SignShape::Bar,
        place: LineBox {
            center: ((left + right) / 2.0, (top + bottom) / 2.0),
            along: (1.0, 0.0),
            length: right - left,
            height: bottom - top,
        },
        base: bottom - top,
        size: em,
        slanted: false,
        bold: false,
        math: true,
        certainty: 1.0,
    };
    let mut bars: Vec<ReadSign> = strokes
        .iter()
        .map(|stroke| {
            let half = stroke.thickness() / 2.0;
            let middle = (stroke.start.1 + stroke.end.1) / 2.0 + half;
            let (left, right) = (stroke.first as f32, stroke.last as f32 + 1.0);
            bar((left, right, middle - half, middle + half))
        })
        .collect();
    join_pieces(&mut bars, em);
    bars.sort_by(|a, b| b.place.length.total_cmp(&a.place.length));
    let mut whole: Vec<ReadSign> = Vec::with_capacity(bars.len());
    for bar in bars {
        if !whole.iter().any(|longer| is_part_of(&bar, longer, em)) {
            whole.push(bar);
        }
    }
    whole
}

fn join_pieces(bars: &mut Vec<ReadSign>, em: f32) {
    bars.sort_by(|a, b| a.place.bounds().0.total_cmp(&b.place.bounds().0));
    let mut at = 0;
    while at < bars.len() {
        let (_, _, right, _) = bars[at].place.bounds();
        let goes_on = |next: &ReadSign| {
            let gap = next.place.bounds().0 - right;
            (0.0..=PIECES_APART_EM * em).contains(&gap)
                && (next.place.center.1 - bars[at].place.center.1).abs() <= PIECES_OFF_EM * em
        };
        match (at + 1..bars.len()).find(|&next| goes_on(&bars[next])) {
            Some(next) => {
                let piece = bars.remove(next);
                bars[at].place = around(bars[at].place, piece.place);
            }
            None => at += 1,
        }
    }
}

fn is_part_of(sign: &ReadSign, bar: &ReadSign, em: f32) -> bool {
    let (left, _, right, _) = sign.place.bounds();
    let (from, _, to, _) = bar.place.bounds();
    let shared = right.min(to) - left.max(from);
    let level = (sign.place.center.1 - bar.place.center.1).abs() <= DASH_REACH_EM * em;
    let longer = sign.shape == SignShape::Bar || to - from >= TIMES_LONGER * (right - left);
    level && longer && shared > 0.5 * (right - left)
}

fn crosses(sign: &ReadSign, bar: &ReadSign) -> bool {
    let (left, top, right, bottom) = sign.place.bounds();
    let (from, _, to, _) = bar.place.bounds();
    let shared = right.min(to) - left.max(from);
    sign.shape == SignShape::Usual
        && (top..=bottom).contains(&bar.place.center.1)
        && shared > 0.5 * (to - from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EM: f32 = 32.0;

    fn sheet(dark: &[(usize, usize, usize, usize)]) -> NdTensor<f32, 4> {
        let mut ink = NdTensor::zeros([1, 1, 96, 256]);
        for &(left, top, right, bottom) in dark {
            for (row, column) in (top..bottom).flat_map(|y| (left..right).map(move |x| (y, x))) {
                ink[[0, 0, row, column]] = 0.8;
            }
        }
        ink
    }

    fn dash(text: &'static str, bounds: (f32, f32, f32, f32)) -> ReadSign {
        let (left, top, right, bottom) = bounds;
        ReadSign {
            text,
            shape: SignShape::Usual,
            place: LineBox {
                center: ((left + right) / 2.0, (top + bottom) / 2.0),
                along: (1.0, 0.0),
                length: right - left,
                height: bottom - top,
            },
            base: 0.0,
            size: EM,
            slanted: false,
            bold: false,
            math: true,
            certainty: 0.6,
        }
    }

    fn bars(signs: &[ReadSign]) -> Vec<(f32, f32)> {
        let bars = signs.iter().filter(|sign| sign.shape == SignShape::Bar);
        bars.map(|bar| (bar.place.bounds().0, bar.place.bounds().2))
            .collect()
    }

    #[test]
    fn a_long_fraction_bar_is_found_whole() {
        let ink = sheet(&[(20, 46, 200, 49), (60, 20, 76, 40), (90, 56, 106, 76)]);

        let signs = with_bars(vec![dash("−", (90.0, 44.0, 112.0, 52.0))], &ink, EM);

        assert_eq!(bars(&signs), [(20.0, 200.0)]);
        assert_eq!(signs.len(), 1);
    }

    #[test]
    fn the_strokes_of_an_equals_sign_are_no_bars() {
        let ink = sheet(&[(20, 40, 46, 43), (20, 50, 46, 53)]);

        let signs = with_bars(vec![dash("=", (20.0, 38.0, 46.0, 55.0))], &ink, EM);

        assert_eq!(signs.len(), 1);
        assert_eq!(signs[0].text, "=");
    }

    fn letter(text: &'static str, left: f32, base: f32) -> ReadSign {
        dash(text, (left, base - 16.0, left + 16.0, base))
    }

    #[test]
    fn a_long_minus_sign_seen_in_two_pieces_is_one() {
        let ink = sheet(&[(40, 46, 84, 49)]);
        let seen = vec![
            letter("x", 16.0, 56.0),
            dash("−", (40.0, 44.0, 60.0, 51.0)),
            dash("−", (62.0, 44.0, 84.0, 51.0)),
            letter("y", 92.0, 56.0),
        ];

        let mut signs = with_bars(seen, &ink, EM);
        signs.sort_by(|a, b| a.place.center.0.total_cmp(&b.place.center.0));

        let texts: Vec<&str> = signs.iter().map(|sign| sign.text).collect();
        assert_eq!(texts, ["x", "−", "y"]);
        assert_eq!(signs[1].place.bounds().0, 40.0);
        assert_eq!(signs[1].place.bounds().2, 84.0);
        assert_eq!(signs[1].place.bounds().1 + signs[1].base, 55.5);
    }

    #[test]
    fn a_bar_with_a_gap_in_its_print_is_one() {
        let ink = sheet(&[(20, 46, 110, 49), (115, 47, 200, 50)]);

        let signs = with_bars(Vec::new(), &ink, EM);

        assert_eq!(bars(&signs), [(20.0, 200.0)]);
    }

    #[test]
    fn a_bar_that_another_stroke_touches_is_one() {
        let ink = sheet(&[(20, 46, 200, 49), (96, 46, 106, 80)]);

        let signs = with_bars(Vec::new(), &ink, EM);

        assert_eq!(bars(&signs), [(20.0, 200.0)]);
    }

    #[test]
    fn a_long_equals_sign_seen_in_two_pieces_is_one() {
        let ink = sheet(&[(40, 42, 84, 44), (40, 52, 84, 54)]);
        let seen = vec![
            letter("x", 16.0, 56.0),
            dash("=", (40.0, 41.0, 58.0, 55.0)),
            dash("=", (62.0, 41.0, 84.0, 55.0)),
            letter("y", 92.0, 56.0),
        ];

        let mut signs = with_bars(seen, &ink, EM);
        signs.sort_by(|a, b| a.place.center.0.total_cmp(&b.place.center.0));

        let texts: Vec<&str> = signs.iter().map(|sign| sign.text).collect();
        assert_eq!(texts, ["x", "=", "y"]);
    }

    #[test]
    fn a_fraction_bar_over_the_bar_of_a_root_is_no_equals_sign() {
        let ink = sheet(&[(40, 42, 84, 44), (44, 50, 84, 52)]);
        let seen = vec![letter("a", 54.0, 38.0), letter("b", 56.0, 70.0)];

        let signs = with_bars(seen, &ink, EM);

        assert_eq!(bars(&signs).len(), 2);
    }

    #[test]
    fn a_thick_bar_close_over_the_bar_of_a_root_is_found_too() {
        let ink = sheet(&[(40, 40, 140, 45), (50, 47, 140, 51)]);
        let seen = vec![letter("a", 84.0, 36.0), letter("b", 86.0, 74.0)];

        let mut found = bars(&with_bars(seen, &ink, EM));
        found.sort_by(|a, b| a.0.total_cmp(&b.0));

        assert_eq!(found, [(40.0, 140.0), (50.0, 140.0)]);
    }

    #[test]
    fn letters_hold_no_bars() {
        let stems: Vec<_> = (0..12)
            .map(|at| (20 + 18 * at, 30, 24 + 18 * at, 60))
            .collect();

        assert!(with_bars(Vec::new(), &sheet(&stems), EM).is_empty());
    }
}
