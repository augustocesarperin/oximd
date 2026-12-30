use image::GrayImage;
use oximd_core::{Error, SignShape};
use rayon::prelude::*;
use rten::{Model, NodeId, Value};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::bars::with_bars;
use crate::letters::Sign;
use crate::{LineBox, ReadLine, failed, paper, read_model};

const EM: f32 = 32.0;
const NEARER_EM: f32 = 40.0;
const FARTHER_EMS: [f32; 2] = [22.0, 16.0];
const SIDE_STEP: usize = 32;
const MAX_SIDE: f32 = 4096.0;
const COLUMN: f32 = 2.0;
const ROW: f32 = 4.0;
const FEATURES: usize = 96;
const MIN_HEAT: f32 = -0.85;
const REACHES: usize = 6;
const REACH_STEP: f32 = 4.0;
const BASE_STEP: f32 = 16.0;
const LINE_HEIGHT_EM: f32 = 1.21;
const ROOM_EM: (f32, f32) = (1.5, 0.4);
const LEVEL: f32 = 0.9;
const SAME_PLACE: f32 = 0.4;
const SAME_PLACE_OF_ONE_SIGN: f32 = 0.2;
const SAME_SIGN: (f32, f32) = (7.0, 0.1);
const SHARE_OF_HEIGHT: f32 = 0.6;
const DOTS: [&str; 5] = [".", "·", ",", "'", "˙"];
const MADE_OF_DOTS: [&str; 9] = ["∴", "∵", "÷", "≐", ":", ";", "!", "i", "j"];
const BAR_ROOM_EM: f32 = 0.05;
const SURE_OF_A_FORMULA: f32 = 0.5;
const SIGNS_TO_A_NAME: usize = 3;

type Bounds = (f32, f32, f32, f32);

#[derive(Debug, Clone, PartialEq)]
pub struct ReadSign {
    pub text: &'static str,
    pub shape: SignShape,
    pub place: LineBox,
    pub base: f32,
    pub size: f32,
    pub slanted: bool,
    pub bold: bool,
    pub math: bool,
    pub certainty: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Region {
    place: LineBox,
    em: f32,
}

pub(crate) struct SignFinder {
    model: Model,
    signs: Vec<(SignShape, &'static str)>,
}

struct Seen {
    features: Vec<f32>,
    heat: Vec<f32>,
    columns: usize,
}

struct Told {
    signs: NdTensor<f32, 2>,
    dress: NdTensor<f32, 2>,
    reach: NdTensor<f32, 2>,
}

#[derive(Debug, Clone, PartialEq)]
struct Guess {
    peak: (f32, f32),
    heat: f32,
    scores: Vec<f32>,
    dress: [f32; 3],
    bounds: Bounds,
    base: f32,
    size: f32,
}

impl SignFinder {
    pub(crate) fn load() -> Result<Self, Error> {
        let signs = include_str!("../models/sign-finder.txt")
            .lines()
            .map(shape_and_text);
        Ok(Self {
            model: read_model(include_bytes!("../models/sign-finder.onnx"))?,
            signs: signs.collect(),
        })
    }

    pub(crate) fn in_formulas(
        &self,
        page: &GrayImage,
        formulas: &[LineBox],
        lines: &[ReadLine],
    ) -> Result<Vec<ReadSign>, Error> {
        let found = regions(formulas, lines)
            .par_iter()
            .map(|region| {
                let frame = Frame::of(region, EM);
                let ink = frame.ink(page);
                let nearer = Frame::of(region, NEARER_EM);
                let (bars, seen): (Vec<Guess>, Vec<Guess>) = self
                    .guesses(&ink)?
                    .into_iter()
                    .partition(|guess| self.is_a_bar(guess));
                let mut seen_nearer = frame.placed_from(&nearer, self.guesses(&nearer.ink(page))?);
                seen_nearer.retain(|guess| !self.is_a_bar(guess));
                let mut signs = self.settled([bars, together(seen, seen_nearer)].concat());
                self.look_farther(page, region, &frame, &mut signs)?;
                let mut signs = with_bars(signs, &ink, EM);
                if !make_a_formula(&signs) {
                    signs.clear();
                }
                Ok(frame.on_page(signs, region))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(found.into_iter().flatten().collect())
    }

    fn look_farther(
        &self,
        page: &GrayImage,
        region: &Region,
        near: &Frame,
        signs: &mut Vec<ReadSign>,
    ) -> Result<(), Error> {
        for em in FARTHER_EMS {
            let far = Frame::of(region, em);
            let mut seen = self.settled(near.placed_from(&far, self.guesses(&far.ink(page))?));
            seen.retain(|sign| sign.shape == SignShape::Tall);
            for sign in seen {
                if !signs.iter().any(|other| share_a_place(other, &sign)) {
                    signs.push(sign);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn along(&self, page: &GrayImage, line: LineBox) -> Result<Vec<Sign>, Error> {
        let em = line.height / LINE_HEIGHT_EM;
        let region = Region { place: line, em };
        let frame = Frame::of(&region, EM);
        let found = self.settled(self.guesses(&frame.ink(page))?);
        let mut signs: Vec<Sign> = frame
            .on_page(found, &region)
            .iter()
            .filter(|sign| sign.shape != SignShape::Bar)
            .map(|sign| Sign::new(sign.text, line.along_to(sign.place.center), sign.certainty))
            .collect();
        signs.sort_by(|a, b| a.center.total_cmp(&b.center));
        Ok(signs)
    }

    fn guesses(&self, ink: &NdTensor<f32, 4>) -> Result<Vec<Guess>, Error> {
        let seen = self.look(ink)?;
        let peaks = seen.peaks();
        if peaks.is_empty() {
            return Ok(Vec::new());
        }
        let told = self.tell(&seen, &peaks)?;
        let guesses = peaks.iter().enumerate();
        let guesses = guesses.map(|(row, &at)| told.guess(row, seen.heat[at], seen.pixel(at)));
        Ok(guesses.collect())
    }

    fn settled(&self, guesses: Vec<Guess>) -> Vec<ReadSign> {
        without_doubles(guesses.iter().map(|guess| self.sign(guess)).collect())
    }

    fn look(&self, ink: &NdTensor<f32, 4>) -> Result<Seen, Error> {
        let (inputs, outputs) = (self.model.input_ids(), self.model.output_ids());
        let [features, heat] =
            self.run((inputs[0], ink.view().into()), [outputs[0], outputs[1]])?;
        let map = |seen: Value| -> Result<NdTensor<f32, 4>, Error> {
            seen.try_into().map_err(|err| failed("finding signs", err))
        };
        let (features, heat) = (map(features)?, map(heat)?);
        Ok(Seen {
            columns: heat.size(3),
            features: features.into_data(),
            heat: heat.into_data(),
        })
    }

    fn tell(&self, seen: &Seen, peaks: &[usize]) -> Result<Told, Error> {
        let (inputs, outputs) = (self.model.input_ids(), self.model.output_ids());
        let places = seen.heat.len();
        let features = peaks
            .iter()
            .flat_map(|at| (0..FEATURES).map(move |feature| seen.features[feature * places + at]));
        let at = NdTensor::from_data([peaks.len(), FEATURES], features.collect::<Vec<f32>>());
        let [signs, dress, reach] = self.run(
            (inputs[1], at.view().into()),
            [outputs[2], outputs[3], outputs[4]],
        )?;
        let rows = |told: Value| -> Result<NdTensor<f32, 2>, Error> {
            told.try_into().map_err(|err| failed("telling signs", err))
        };
        Ok(Told {
            signs: rows(signs)?,
            dress: rows(dress)?,
            reach: rows(reach)?,
        })
    }

    fn run<const N: usize>(
        &self,
        input: (NodeId, rten::ValueOrView),
        outputs: [NodeId; N],
    ) -> Result<[Value; N], Error> {
        self.model
            .run_n(vec![input], outputs, None)
            .map_err(|err| failed("finding signs", err))
    }

    fn name(&self, class: usize) -> (SignShape, &'static str) {
        let name = self.signs.get(class).copied();
        name.unwrap_or((SignShape::Usual, ""))
    }

    fn is_a_bar(&self, guess: &Guess) -> bool {
        self.name(surest(guess.scores.iter().copied()).0).0 == SignShape::Bar
    }

    fn sign(&self, guess: &Guess) -> ReadSign {
        let (class, share) = surest(guess.scores.iter().copied());
        let (shape, text) = self.name(class);
        let (left, top, right, bottom) = guess.bounds;
        ReadSign {
            text,
            shape,
            place: LineBox {
                center: ((left + right) / 2.0, (top + bottom) / 2.0),
                along: (1.0, 0.0),
                length: right - left,
                height: bottom - top,
            },
            base: guess.base - top,
            size: guess.size,
            slanted: guess.dress[0] > 0.0,
            bold: guess.dress[1] > 0.0,
            math: guess.dress[2] > 0.0,
            certainty: share / (1.0 + (-guess.heat).exp()),
        }
    }
}

impl Told {
    fn guess(&self, row: usize, heat: f32, (x, y): (f32, f32)) -> Guess {
        let reach: [f32; REACHES] = std::array::from_fn(|at| self.reach[[row, at]]);
        let far = |at: usize| reach[at].clamp(-2.0, 6.0).exp_m1() * REACH_STEP;
        Guess {
            peak: (x, y),
            heat,
            scores: log_shares(self.signs.slice(row).iter().copied()),
            dress: std::array::from_fn(|at| self.dress[[row, at]]),
            bounds: (x - far(0), y - far(2), x + far(1), y + far(3)),
            base: y + reach[4] * BASE_STEP,
            size: EM * reach[5].exp2(),
        }
    }
}

impl Guess {
    fn is_of(&self, other: &Self) -> Option<f32> {
        let (x, y) = (self.peak.0 - other.peak.0, self.peak.1 - other.peak.1);
        let distance = x.abs() + SHARE_OF_HEIGHT * y.abs();
        let width = (other.bounds.2 - other.bounds.0).min(EM);
        (distance < SAME_SIGN.0 + SAME_SIGN.1 * width).then_some(distance)
    }

    fn agree_with(&mut self, other: &Self) {
        let mean = |a: f32, b: f32| (a + b) / 2.0;
        self.heat = self.heat.max(other.heat);
        for (score, other) in self.scores.iter_mut().zip(&other.scores) {
            *score = mean(*score, *other);
        }
        self.dress = std::array::from_fn(|at| mean(self.dress[at], other.dress[at]));
        let (a, b) = (self.bounds, other.bounds);
        self.bounds = (
            mean(a.0, b.0),
            mean(a.1, b.1),
            mean(a.2, b.2),
            mean(a.3, b.3),
        );
        self.base = mean(self.base, other.base);
        self.size = mean(self.size, other.size);
    }
}

fn together(mut near: Vec<Guess>, nearer: Vec<Guess>) -> Vec<Guess> {
    let mut is_used = vec![false; nearer.len()];
    for guess in &mut near {
        let candidates = nearer.iter().enumerate();
        let same = candidates
            .filter_map(|(at, other)| Some((at, other.is_of(guess)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((at, _)) = same {
            guess.agree_with(&nearer[at]);
            is_used[at] = true;
        }
    }
    let new = nearer.into_iter().zip(is_used);
    near.extend(new.filter(|(_, is_used)| !is_used).map(|(guess, _)| guess));
    near
}

fn log_shares(scores: impl Iterator<Item = f32> + Clone) -> Vec<f32> {
    let most = scores.clone().fold(f32::MIN, f32::max);
    let whole = scores
        .clone()
        .map(|score| (score - most).exp())
        .sum::<f32>();
    scores.map(|score| score - most - whole.ln()).collect()
}

struct Frame {
    place: LineBox,
    size: (usize, usize),
    scale: f32,
}

impl Frame {
    fn of(region: &Region, em: f32) -> Self {
        let wanted = region.place;
        let longest = wanted.length.max(wanted.height).max(1.0);
        let scale = (em / region.em.max(1.0)).min(MAX_SIDE / longest);
        let side = |length: f32| ((length * scale).ceil() as usize).next_multiple_of(SIDE_STEP);
        let size = (side(wanted.length.max(1.0)), side(wanted.height.max(1.0)));
        Self {
            place: LineBox {
                length: size.0 as f32 / scale,
                height: size.1 as f32 / scale,
                ..wanted
            },
            size,
            scale,
        }
    }

    fn ink(&self, page: &GrayImage) -> NdTensor<f32, 4> {
        paper::laid_flat(page, &self.place, self.size, self.size.0)
    }

    fn placed_from(&self, other: &Self, guesses: Vec<Guess>) -> Vec<Guess> {
        let times = self.scale / other.scale;
        let across = |x: f32| (x - other.size.0 as f32 / 2.0) * times + self.size.0 as f32 / 2.0;
        let down = |y: f32| (y - other.size.1 as f32 / 2.0) * times + self.size.1 as f32 / 2.0;
        let placed = guesses.into_iter().map(|guess| {
            let (left, top, right, bottom) = guess.bounds;
            Guess {
                peak: (across(guess.peak.0), down(guess.peak.1)),
                bounds: (across(left), down(top), across(right), down(bottom)),
                base: down(guess.base),
                size: guess.size * times,
                ..guess
            }
        });
        placed.collect()
    }

    fn on_page(&self, signs: Vec<ReadSign>, region: &Region) -> Vec<ReadSign> {
        let scale = self.scale;
        let on_page = signs.into_iter().map(|sign| {
            let (x, y) = sign.place.center;
            ReadSign {
                place: LineBox {
                    center: self.place.at(x / scale, y / scale),
                    along: self.place.along,
                    length: sign.place.length / scale,
                    height: sign.place.height / scale,
                },
                base: sign.base / scale,
                size: sign.size / scale,
                ..sign
            }
        });
        on_page
            .filter(|sign| region.place.covers(sign.place.center))
            .collect()
    }
}

impl Seen {
    fn pixel(&self, at: usize) -> (f32, f32) {
        let (column, row) = (at % self.columns, at / self.columns);
        ((column as f32 + 0.5) * COLUMN, (row as f32 + 0.5) * ROW)
    }

    fn peaks(&self) -> Vec<usize> {
        let rows = self.heat.len() / self.columns.max(1);
        let is_a_peak = |&at: &usize| {
            let (x, y) = (at % self.columns, at / self.columns);
            let near_rows = y.saturating_sub(1)..(y + 2).min(rows);
            let near_columns = x.saturating_sub(1)..(x + 2).min(self.columns);
            near_rows
                .flat_map(|y| near_columns.clone().map(move |x| (x, y)))
                .map(|(x, y)| y * self.columns + x)
                .all(|near| {
                    self.heat[near] < self.heat[at]
                        || near >= at && self.heat[near] == self.heat[at]
                })
        };
        let warm = (0..self.heat.len()).filter(|&at| self.heat[at] > MIN_HEAT);
        warm.filter(is_a_peak).collect()
    }
}

fn without_doubles(mut signs: Vec<ReadSign>) -> Vec<ReadSign> {
    let whole: Vec<LineBox> = signs
        .iter()
        .filter(|sign| MADE_OF_DOTS.contains(&sign.text))
        .map(|sign| sign.place)
        .collect();
    signs.retain(|sign| {
        let is_in = |place: &LineBox| place.covers(sign.place.center);
        !DOTS.contains(&sign.text) || !whole.iter().any(is_in)
    });
    let mut surest_first: Vec<usize> = (0..signs.len()).collect();
    surest_first.sort_by(|&a, &b| signs[b].certainty.total_cmp(&signs[a].certainty));
    let mut kept = vec![false; signs.len()];
    for &at in &surest_first {
        let is_a_double = |other: usize| kept[other] && share_a_place(&signs[other], &signs[at]);
        kept[at] = !(0..signs.len()).any(is_a_double);
    }
    let mut kept = kept.into_iter();
    signs.retain(|_| kept.next().unwrap_or(false));
    signs
}

fn make_a_formula(signs: &[ReadSign]) -> bool {
    let certainty = signs.iter().map(|sign| sign.certainty).sum::<f32>();
    let is_a_name = |sign: &&ReadSign| sign.text.contains(char::is_alphanumeric);
    let names = signs.iter().filter(is_a_name).count();
    certainty >= SURE_OF_A_FORMULA * signs.len() as f32 && names * SIGNS_TO_A_NAME >= signs.len()
}

fn share_a_place(a: &ReadSign, b: &ReadSign) -> bool {
    let share = if a.text == b.text {
        SAME_PLACE_OF_ONE_SIGN
    } else {
        SAME_PLACE
    };
    let room = BAR_ROOM_EM * a.size.max(b.size);
    let box_of = |sign: &ReadSign| {
        let (left, top, right, bottom) = sign.place.bounds();
        (left, top - room, right, bottom + room)
    };
    let (a, b) = (box_of(a), box_of(b));
    let area = |(left, top, right, bottom): Bounds| (right - left) * (bottom - top);
    let wide = a.2.min(b.2) - a.0.max(b.0);
    let high = a.3.min(b.3) - a.1.max(b.1);
    wide > share * (a.2 - a.0).max(b.2 - b.0)
        && high > 0.0
        && wide * high > share * area(a).min(area(b))
}

fn shape_and_text(name: &'static str) -> (SignShape, &'static str) {
    match name.strip_prefix("tall ") {
        Some(text) => (SignShape::Tall, text),
        None if name == "bar" => (SignShape::Bar, ""),
        None => (SignShape::Usual, name),
    }
}

fn surest(scores: impl Iterator<Item = f32> + Clone) -> (usize, f32) {
    let best = scores
        .clone()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let (class, most) = best.unwrap_or_default();
    (
        class,
        1.0 / scores.map(|score| (score - most).exp()).sum::<f32>(),
    )
}

fn regions(formulas: &[LineBox], lines: &[ReadLine]) -> Vec<Region> {
    let stands_in = |formula: &LineBox, line: &ReadLine| line.place.covers(formula.center);
    let reads_across = |line: &ReadLine| line.place.along.0 >= LEVEL && !line.code;
    let mut areas: Vec<Bounds> = formulas
        .iter()
        .filter(|formula| {
            let mut around = lines.iter().filter(|line| stands_in(formula, line));
            around.all(reads_across)
        })
        .map(|formula| {
            let bounds = formula.bounds();
            let em = em_around(bounds, lines).unwrap_or(formula.height / LINE_HEIGHT_EM);
            let (aside, above) = (ROOM_EM.0 * em, ROOM_EM.1 * em);
            let (left, top, right, bottom) = bounds;
            (left - aside, top - above, right + aside, bottom + above)
        })
        .collect();
    while let Some((a, b)) = touching(&areas) {
        let other = areas.swap_remove(b);
        areas[a] = around_both(areas[a], other);
    }
    let region = |bounds: Bounds| {
        let (left, top, right, bottom) = bounds;
        let height = bottom - top;
        Region {
            place: LineBox {
                center: ((left + right) / 2.0, (top + bottom) / 2.0),
                along: slope_around(bounds, lines),
                length: right - left,
                height,
            },
            em: em_around(bounds, lines).unwrap_or(height / (LINE_HEIGHT_EM + 2.0 * ROOM_EM.1)),
        }
    };
    areas.into_iter().map(region).collect()
}

fn touching(areas: &[Bounds]) -> Option<(usize, usize)> {
    let pairs = (0..areas.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
    let mut pairs = pairs.filter(|&(a, b)| overlap(areas[a], areas[b]));
    pairs.next()
}

fn overlap(a: Bounds, b: Bounds) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn around_both(a: Bounds, b: Bounds) -> Bounds {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

fn lines_around(area: Bounds, lines: &[ReadLine]) -> impl Iterator<Item = &LineBox> {
    let places = lines.iter().map(|line| &line.place);
    places.filter(move |place| place.along.0 >= LEVEL && overlap(place.bounds(), area))
}

fn em_around(area: Bounds, lines: &[ReadLine]) -> Option<f32> {
    let mut heights: Vec<(f32, f32)> = lines_around(area, lines)
        .map(|place| (place.height, place.length))
        .collect();
    heights.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = heights.iter().map(|line| line.1).sum::<f32>() / 2.0;
    let mut seen = 0.0;
    let middle = heights.iter().find(|line| {
        seen += line.1;
        seen >= half
    });
    middle.map(|line| line.0 / LINE_HEIGHT_EM)
}

fn slope_around(area: Bounds, lines: &[ReadLine]) -> (f32, f32) {
    let longest = lines_around(area, lines).max_by(|a, b| a.length.total_cmp(&b.length));
    longest.map_or((1.0, 0.0), |line| line.along)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(left: f32, middle: f32, length: f32, height: f32) -> ReadLine {
        ReadLine {
            place: LineBox {
                center: (left + length / 2.0, middle),
                along: (1.0, 0.0),
                length,
                height,
            },
            words: Vec::new(),
            confidence: 1.0,
            code: false,
        }
    }

    #[test]
    fn a_formula_is_looked_at_in_the_size_of_the_lines_around_it() {
        let lines = [line(0.0, 100.0, 800.0, 48.4), line(0.0, 160.0, 800.0, 24.2)];
        let formulas = [line(300.0, 100.0, 60.0, 48.4).place];

        let regions = regions(&formulas, &lines);

        assert_eq!(regions.len(), 1);
        assert!((regions[0].em - 40.0).abs() < 0.01);
        assert_eq!(regions[0].place.center, (330.0, 100.0));
        assert!((regions[0].place.length - 180.0).abs() < 0.01);
    }

    #[test]
    fn the_parts_of_a_formula_are_one_region_and_code_is_none() {
        let mut lines = vec![
            line(100.0, 80.0, 60.0, 24.2),
            line(100.0, 112.0, 60.0, 24.2),
            line(100.0, 400.0, 300.0, 24.2),
        ];
        lines[2].code = true;
        let places: Vec<LineBox> = lines.iter().map(|line| line.place).collect();

        let regions = regions(&places, &lines);

        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].place.center, (130.0, 96.0));
    }

    #[test]
    fn two_signs_side_by_side_are_two_peaks() {
        let mut heat = vec![-5.0; 8 * 3];
        for (at, warmth) in [(9, 2.0), (10, 1.0), (13, 3.0), (14, 3.0), (3, -1.0)] {
            heat[at] = warmth;
        }
        let seen = Seen {
            features: Vec::new(),
            heat,
            columns: 8,
        };

        assert_eq!(seen.peaks(), [9, 13]);
        assert_eq!(seen.pixel(13), (11.0, 6.0));
    }

    fn sign(text: &'static str, bounds: Bounds, certainty: f32) -> ReadSign {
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
            size: 32.0,
            slanted: false,
            bold: false,
            math: true,
            certainty,
        }
    }

    fn guess(peak: (f32, f32), scores: [f32; 3]) -> Guess {
        let (x, y) = peak;
        Guess {
            peak,
            heat: 1.0,
            scores: log_shares(scores.into_iter()),
            dress: [1.0, -1.0, 1.0],
            bounds: (x - 8.0, y - 8.0, x + 8.0, y + 8.0),
            base: y + 8.0,
            size: 32.0,
        }
    }

    #[test]
    fn two_looks_at_a_sign_are_put_together_and_what_one_of_them_missed_is_kept() {
        let near = vec![guess((40.0, 40.0), [1.1, 1.0, 0.0])];
        let nearer = vec![
            guess((41.0, 41.0), [0.0, 3.0, 0.0]),
            guess((80.0, 40.0), [0.0, 0.0, 2.0]),
        ];

        let both = together(near, nearer);

        let classes: Vec<usize> = both
            .iter()
            .map(|guess| surest(guess.scores.iter().copied()).0)
            .collect();
        assert_eq!(classes, [1, 2]);
        assert_eq!(both[0].bounds, (32.5, 32.5, 48.5, 48.5));
    }

    fn texts(signs: &[ReadSign]) -> Vec<&'static str> {
        signs.iter().map(|sign| sign.text).collect()
    }

    #[test]
    fn a_sign_seen_twice_counts_once() {
        let seen = vec![
            sign("x", (0.0, 10.0, 16.0, 26.0), 0.9),
            sign("−", (22.0, 14.0, 40.0, 22.0), 0.3),
            sign("=", (20.0, 12.0, 44.0, 22.0), 0.8),
            sign("=", (24.0, 12.0, 46.0, 22.0), 0.5),
            sign("1", (50.0, 6.0, 60.0, 26.0), 0.9),
        ];

        assert_eq!(texts(&without_doubles(seen)), ["x", "=", "1"]);
    }

    #[test]
    fn the_dots_of_a_sign_are_no_signs_of_their_own() {
        let seen = vec![
            sign(".", (0.0, 22.0, 4.0, 26.0), 0.9),
            sign("∴", (0.0, 10.0, 20.0, 26.0), 0.5),
            sign("x", (30.0, 10.0, 46.0, 26.0), 0.9),
            sign(".", (48.0, 22.0, 52.0, 26.0), 0.9),
        ];

        assert_eq!(texts(&without_doubles(seen)), ["∴", "x", "."]);
    }

    #[test]
    fn a_letter_seen_again_a_little_aside_counts_once() {
        let seen = vec![
            sign("u", (0.0, 10.0, 17.0, 26.0), 0.9),
            sign("u", (12.0, 13.0, 30.0, 29.0), 0.4),
            sign("l", (40.0, 6.0, 49.0, 26.0), 0.9),
            sign("l", (48.0, 6.0, 57.0, 26.0), 0.9),
        ];

        assert_eq!(texts(&without_doubles(seen)), ["u", "l", "l"]);
    }

    #[test]
    fn a_thin_bar_seen_twice_counts_once() {
        let seen = vec![
            sign("", (0.0, 10.0, 90.0, 11.0), 0.6),
            sign("", (2.0, 11.5, 96.0, 12.5), 0.7),
        ];

        assert_eq!(without_doubles(seen).len(), 1);
    }

    #[test]
    fn a_power_and_a_hat_stay_beside_their_letter() {
        let seen = vec![
            sign("x", (0.0, 10.0, 16.0, 26.0), 0.9),
            sign("ˆ", (3.0, 3.0, 13.0, 9.0), 0.4),
            sign("2", (14.0, 4.0, 22.0, 16.0), 0.5),
        ];

        assert_eq!(texts(&without_doubles(seen)), ["x", "ˆ", "2"]);
    }

    #[test]
    fn the_strokes_of_a_drawing_are_no_formula() {
        let place = (0.0, 0.0, 16.0, 16.0);
        let dashes = [sign("−", place, 1.0), sign("", place, 1.0)];
        let mut dots = vec![sign("●", place, 0.9); 6];
        dots.push(sign("0", place, 0.9));
        let guessed = [
            sign("x", place, 0.4),
            sign("2", place, 0.3),
            sign("", place, 0.7),
        ];
        let read = [sign("x", place, 0.9), sign("2", place, 0.3)];

        assert!(!make_a_formula(&dashes));
        assert!(!make_a_formula(&dots));
        assert!(!make_a_formula(&guessed));
        assert!(make_a_formula(&read));
    }

    #[test]
    fn a_sign_is_named_with_its_shape() {
        assert_eq!(shape_and_text("tall ("), (SignShape::Tall, "("));
        assert_eq!(shape_and_text("bar"), (SignShape::Bar, ""));
        assert_eq!(shape_and_text("ffi"), (SignShape::Usual, "ffi"));
    }
}
