use image::GrayImage;
use oximd_core::Error;
use rten::{Model, Value};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::{failed, paper, read_model};

const UPRIGHT_PAGE: (usize, usize) = (768, 1024);
const LYING_PAGE: (usize, usize) = (1024, 768);
const LYING_ASPECT: f32 = 1.15;
const MOST_ENLARGED: f32 = 3.0;
const SIDE_STEP: f32 = 32.0;
const STRIDE: f32 = 2.0;
const MIN_LINE_PIXELS: usize = 3;
const MAX_SLOPE: f32 = 0.6;
const CORE_SHARE: f32 = 0.4;
const END_ROOM: f32 = 0.15;
const SIDEWAYS_ASPECT: f32 = 1.5;
const NARROW_SIGN_ASPECT: f32 = 4.0;
const PIECE_TIMES_SMALLER: f32 = 3.0;
const PIECE_MIN_HEIGHT: f32 = 0.7;
const MIN_SHARE_INSIDE: f32 = 0.7;

const LARGE_PAGE: f32 = 2400.0;
const SMALL_LINE: f32 = 12.0;
const TINY_LINE: f32 = 9.0;
const CLOSER: Closer = Closer {
    line: 18.0,
    side: 2048.0,
};
const CLOSEST: Closer = Closer {
    line: 22.0,
    side: 2560.0,
};
const MIN_ZOOM: f32 = 1.15;
const SURE_CORE: f32 = 0.0;
const SURE_CORE_OF_TINY_LINES: f32 = 0.405;
const FAINTER_AROUND: f32 = 1.0;
const SURE_FORMULA: f32 = 0.0;
const SURE_EDGE: f32 = -0.7;
const MIN_FORMULA_PIXELS: usize = 6;

type Point = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineBox {
    pub center: Point,
    pub along: Point,
    pub length: f32,
    pub height: f32,
}

impl LineBox {
    pub fn at(&self, along: f32, down: f32) -> Point {
        let (x, y) = (along - self.length / 2.0, down - self.height / 2.0);
        (
            self.center.0 + x * self.along.0 - y * self.along.1,
            self.center.1 + x * self.along.1 + y * self.along.0,
        )
    }

    pub(crate) fn along_to(&self, (x, y): Point) -> f32 {
        let (x, y) = (x - self.center.0, y - self.center.1);
        x * self.along.0 + y * self.along.1 + self.length / 2.0
    }

    pub(crate) fn covers(&self, (x, y): Point) -> bool {
        let (left, top, right, bottom) = self.bounds();
        (left..=right).contains(&x) && (top..=bottom).contains(&y)
    }

    pub(crate) fn start(&self) -> Point {
        self.at(0.0, self.height / 2.0)
    }

    pub(crate) fn with_margin(self, margin: f32) -> LineBox {
        LineBox {
            length: self.length + 2.0 * margin,
            height: self.height + 2.0 * margin,
            ..self
        }
    }

    pub(crate) fn upside_down(self) -> LineBox {
        let (x, y) = self.along;
        LineBox {
            along: (-x, -y),
            ..self
        }
    }

    pub(crate) fn is_tall(&self) -> bool {
        self.height >= self.length * SIDEWAYS_ASPECT
    }

    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let corners = [
            self.at(0.0, 0.0),
            self.at(self.length, 0.0),
            self.at(0.0, self.height),
            self.at(self.length, self.height),
        ];
        corners.iter().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(left, top, right, bottom), &(x, y)| {
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            },
        )
    }

    pub(crate) fn ways_to_read(self) -> Vec<LineBox> {
        if !self.is_tall() {
            return vec![self];
        }
        let (x, y) = self.along;
        let sideways = [(-y, x), (y, -x)].map(|along| LineBox {
            along,
            length: self.height,
            height: self.length,
            ..self
        });
        let upright = (self.height < self.length * NARROW_SIGN_ASPECT).then_some(self);
        upright.into_iter().chain(sideways).collect()
    }
}

struct Closer {
    line: f32,
    side: f32,
}

#[derive(Default)]
pub(crate) struct Found {
    pub(crate) lines: Vec<LineBox>,
    pub(crate) formulas: Vec<LineBox>,
    pub(crate) edges: Vec<LineBox>,
}

struct Look {
    core: Vec<f32>,
    reach: Vec<f32>,
    formula: Vec<f32>,
    edge: Vec<f32>,
    columns: usize,
    scale: f32,
}

pub(crate) struct LineFinder {
    model: Model,
}

impl LineFinder {
    pub(crate) fn load() -> Result<Self, Error> {
        read_model(include_bytes!("../models/line-finder.onnx")).map(|model| Self { model })
    }

    pub(crate) fn find(&self, page: &GrayImage) -> Result<Found, Error> {
        if page.width() == 0 || page.height() == 0 {
            return Ok(Found::default());
        }
        let look = self.glance(page)?;
        let Some(line) = look.middle_line_height().filter(|&line| line < SMALL_LINE) else {
            return Ok(look.found(SURE_CORE));
        };
        let edges = look.edges();
        let (width, height) = (page.width() as f32, page.height() as f32);
        let longest = width.max(height);
        let (closer, sure) = if line < TINY_LINE {
            (CLOSEST, SURE_CORE_OF_TINY_LINES)
        } else {
            (CLOSER, SURE_CORE)
        };
        let side = if longest >= LARGE_PAGE {
            CLOSEST.side
        } else {
            closer.side
        };
        let zoom = (side / longest / look.scale).min(closer.line / line.max(1.0));
        if zoom <= MIN_ZOOM {
            return Ok(look.found(SURE_CORE));
        }
        let stretched = |side: f32| whole_steps(side * look.scale * zoom);
        let look = self.look(page, (stretched(width), stretched(height)))?;
        Ok(Found {
            edges,
            ..look.found(sure)
        })
    }

    pub(crate) fn edges(&self, page: &GrayImage) -> Result<Vec<LineBox>, Error> {
        if page.width() == 0 || page.height() == 0 {
            return Ok(Vec::new());
        }
        Ok(self.glance(page)?.edges())
    }

    fn glance(&self, page: &GrayImage) -> Result<Look, Error> {
        self.look(page, canvas_for(page.width() as f32, page.height() as f32))
    }

    fn look(&self, page: &GrayImage, canvas: (usize, usize)) -> Result<Look, Error> {
        let (width, height) = (page.width() as f32, page.height() as f32);
        let scale = (canvas.0 as f32 / width).min(canvas.1 as f32 / height);
        let shown = |side: f32, most: usize| ((side * scale) as usize).clamp(1, most);
        let shown = (shown(width, canvas.0), shown(height, canvas.1));
        let canvas = (whole_steps(shown.0 as f32), whole_steps(shown.1 as f32));
        let input = paper::on_canvas(page, shown, canvas);
        let outputs = self.model.output_ids();
        let [core, reach, formula, edge] = self
            .model
            .run_n(
                vec![(self.model.input_ids()[0], input.view().into())],
                [outputs[0], outputs[1], outputs[2], outputs[3]],
                None,
            )
            .map_err(|err| failed("finding lines", err))?;
        let map = |seen: Value| -> Result<NdTensor<f32, 4>, Error> {
            seen.try_into().map_err(|err| failed("finding lines", err))
        };
        let (core, reach) = (map(core)?, map(reach)?);
        let (formula, edge) = (map(formula)?, map(edge)?);
        let columns = core.size(3);
        Ok(Look {
            core: core.into_data(),
            reach: reach.into_data(),
            formula: formula.into_data(),
            edge: edge.into_data(),
            columns,
            scale,
        })
    }
}

fn canvas_for(width: f32, height: f32) -> (usize, usize) {
    let lies = width > height * LYING_ASPECT;
    let whole = if lies { LYING_PAGE } else { UPRIGHT_PAGE };
    let needed = |side: f32| whole_steps(side * MOST_ENLARGED);
    (whole.0.min(needed(width)), whole.1.min(needed(height)))
}

fn whole_steps(side: f32) -> usize {
    ((side / SIDE_STEP).ceil() * SIDE_STEP) as usize
}

fn without_pieces(lines: Vec<LineBox>) -> Vec<LineBox> {
    let is_a_piece = |line: &LineBox| {
        let as_tall = |other: &LineBox| line.height >= PIECE_MIN_HEIGHT * other.height;
        lines
            .iter()
            .any(|other| as_tall(other) && other.holds(line))
    };
    let whole = |line: &&LineBox| !is_a_piece(line);
    lines.iter().filter(whole).copied().collect()
}

impl Look {
    fn reach(&self, index: usize) -> (f32, f32) {
        (self.reach[index], self.reach[self.core.len() + index])
    }

    fn middle_line_height(&self) -> Option<f32> {
        let mut heights: Vec<f32> = (0..self.core.len())
            .filter(|&index| self.core[index] > SURE_CORE)
            .map(|index| {
                let (above, below) = self.reach(index);
                (above + below) * STRIDE
            })
            .collect();
        if heights.len() <= 50 {
            return None;
        }
        let middle = heights.len() / 2;
        Some(*heights.select_nth_unstable_by(middle, f32::total_cmp).1)
    }

    fn found(&self, sure: f32) -> Found {
        Found {
            lines: self.lines(sure),
            formulas: self.formulas(),
            edges: self.edges(),
        }
    }

    fn lines(&self, sure: f32) -> Vec<LineBox> {
        let mut patches = patches(&self.core, self.columns, sure);
        if patches.iter().any(|patch| patch.len() < MIN_LINE_PIXELS) {
            patches.extend(self.faint_patches(sure));
        }
        without_pieces(
            patches
                .iter()
                .filter_map(|patch| self.line(patch))
                .collect(),
        )
    }

    fn faint_patches(&self, sure: f32) -> Vec<Vec<usize>> {
        let mut wider = patches(&self.core, self.columns, sure - FAINTER_AROUND);
        wider.retain(|patch| {
            let seen = patch.iter().filter(|&&index| self.core[index] > sure);
            (1..MIN_LINE_PIXELS).contains(&seen.count())
        });
        wider
    }

    fn edges(&self) -> Vec<LineBox> {
        let at_an_edge = |patch: &&Vec<usize>| {
            let certainty: f32 = patch.iter().map(|&index| self.edge[index]).sum();
            certainty > SURE_EDGE * patch.len() as f32
        };
        let patches = patches(&self.core, self.columns, SURE_CORE);
        let edges = patches.iter().filter(at_an_edge);
        edges.filter_map(|patch| self.line(patch)).collect()
    }

    fn line(&self, patch: &[usize]) -> Option<LineBox> {
        let mut core = Core::default();
        for &index in patch {
            core.add(self.pixel(index), self.reach(index));
        }
        core.line().map(|line| self.on_page(line))
    }

    fn formulas(&self) -> Vec<LineBox> {
        let area = |patch: Vec<usize>| {
            let pixels = || patch.iter().map(|&index| self.pixel(index));
            let left = pixels().map(|pixel| pixel.0).min()? as f32;
            let right = pixels().map(|pixel| pixel.0).max()? as f32 + 1.0;
            let top = pixels().map(|pixel| pixel.1).min()? as f32;
            let bottom = pixels().map(|pixel| pixel.1).max()? as f32 + 1.0;
            Some(LineBox {
                center: ((left + right) / 2.0, (top + bottom) / 2.0),
                along: (1.0, 0.0),
                length: right - left,
                height: bottom - top,
            })
        };
        let mut patches = patches(&self.formula, self.columns, SURE_FORMULA);
        patches.retain(|patch| patch.len() >= MIN_FORMULA_PIXELS);
        let areas = patches.into_iter().filter_map(area);
        areas.map(|area| self.on_page(area)).collect()
    }

    fn pixel(&self, index: usize) -> (usize, usize) {
        (index % self.columns, index / self.columns)
    }

    fn on_page(&self, place: LineBox) -> LineBox {
        place.times(STRIDE / self.scale)
    }
}

fn patches(map: &[f32], columns: usize, sure: f32) -> Vec<Vec<usize>> {
    let rows = map.len() / columns.max(1);
    let mut seen = vec![false; map.len()];
    let mut patches = Vec::new();
    let mut waiting = Vec::new();
    for start in 0..map.len() {
        if seen[start] || map[start] <= sure {
            continue;
        }
        seen[start] = true;
        waiting.push(start);
        let mut patch = Vec::new();
        while let Some(index) = waiting.pop() {
            patch.push(index);
            let (x, y) = (index % columns, index / columns);
            for near_y in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                for near_x in x.saturating_sub(1)..=(x + 1).min(columns - 1) {
                    let near = near_y * columns + near_x;
                    if !seen[near] && map[near] > sure {
                        seen[near] = true;
                        waiting.push(near);
                    }
                }
            }
        }
        patches.push(patch);
    }
    patches
}

impl LineBox {
    pub(crate) fn holds(&self, piece: &LineBox) -> bool {
        if piece.length * piece.height * PIECE_TIMES_SMALLER > self.length * self.height {
            return false;
        }
        let (x, y) = (
            piece.center.0 - self.center.0,
            piece.center.1 - self.center.1,
        );
        let (cos, sin) = self.along;
        let inside = |distance: f32, own: f32, side: f32| {
            let near = distance.abs() - own / 2.0;
            (side / 2.0 - near).min(own) >= MIN_SHARE_INSIDE * own
        };
        inside(x * cos + y * sin, piece.length, self.length)
            && inside(y * cos - x * sin, piece.height, self.height)
    }

    fn times(self, scale: f32) -> LineBox {
        LineBox {
            center: (self.center.0 * scale, self.center.1 * scale),
            along: self.along,
            length: self.length * scale,
            height: self.height * scale,
        }
    }
}

#[derive(Default)]
struct Core {
    pixels: Vec<(usize, usize)>,
    above: f64,
    below: f64,
}

impl Core {
    fn add(&mut self, pixel: (usize, usize), (above, below): (f32, f32)) {
        self.pixels.push(pixel);
        self.above += f64::from(above);
        self.below += f64::from(below);
    }

    fn line(&self) -> Option<LineBox> {
        if self.pixels.len() < MIN_LINE_PIXELS {
            return None;
        }
        let count = self.pixels.len() as f64;
        let (above, below) = ((self.above / count) as f32, (self.below / count) as f32);
        let side = |value: fn(&(usize, usize)) -> usize| {
            let values = self.pixels.iter().map(value);
            let first = values.clone().min().unwrap_or(0) as f32;
            (first, values.max().unwrap_or(0) as f32 + 1.0)
        };
        let ((left, right), (top, bottom)) = (side(|pixel| pixel.0), side(|pixel| pixel.1));
        let mean = |value: fn(&(usize, usize)) -> usize| {
            self.pixels
                .iter()
                .map(|pixel| value(pixel) as f64)
                .sum::<f64>()
                / count
                + 0.5
        };
        let middle = (mean(|pixel| pixel.0), mean(|pixel| pixel.1));
        if bottom - top >= 6.0 && bottom - top >= 3.0 * (right - left) {
            let thickness = (right - left) / CORE_SHARE;
            let (top, bottom) = (middle.1 as f32 - above, middle.1 as f32 + below);
            if bottom - top >= 2.5 * thickness {
                return Some(LineBox {
                    center: ((left + right) / 2.0, (top + bottom) / 2.0),
                    along: (1.0, 0.0),
                    length: thickness,
                    height: bottom - top,
                });
            }
        }
        let slope = if right - left >= 4.0 {
            self.slope(middle)
        } else {
            0.0
        };
        let stretch = slope.hypot(1.0);
        let height = ((above + below) / stretch).max(1.0);
        let x = (left + right) / 2.0;
        let level = middle.1 as f32 + slope * (x - middle.0 as f32) + (below - above) / 2.0;
        Some(LineBox {
            center: (x, level),
            along: (1.0 / stretch, slope / stretch),
            length: (right - left + 2.0 * END_ROOM * height) * stretch,
            height,
        })
    }

    fn slope(&self, middle: (f64, f64)) -> f32 {
        let (mut both, mut across) = (0.0, 0.0);
        for &(x, y) in &self.pixels {
            let (x, y) = (x as f64 + 0.5 - middle.0, y as f64 + 0.5 - middle.1);
            both += x * y;
            across += x * x;
        }
        if across == 0.0 {
            return 0.0;
        }
        ((both / across) as f32).clamp(-MAX_SLOPE, MAX_SLOPE)
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    fn look_at(
        columns: usize,
        rows: usize,
        core_reach: f32,
        inside: impl Fn(f32, f32) -> bool,
    ) -> Look {
        let center = |index: usize| {
            (
                (index % columns) as f32 + 0.5,
                (index / columns) as f32 + 0.5,
            )
        };
        let core = (0..columns * rows)
            .map(center)
            .map(|(x, y)| if inside(x, y) { 3.0 } else { -3.0 })
            .collect();
        Look {
            core,
            reach: vec![core_reach; 2 * columns * rows],
            formula: vec![-3.0; columns * rows],
            edge: vec![-3.0; columns * rows],
            columns,
            scale: 1.0,
        }
    }

    #[test]
    fn a_page_fills_its_canvas_and_a_small_picture_needs_a_smaller_one() {
        assert_eq!(canvas_for(2480.0, 3508.0), UPRIGHT_PAGE);
        assert_eq!(canvas_for(3508.0, 2480.0), LYING_PAGE);
        assert_eq!(canvas_for(60.0, 60.0), (192, 192));
        assert_eq!(canvas_for(760.0, 90.0), (1024, 288));
    }

    #[test]
    fn two_bands_of_text_are_two_lines_with_the_height_of_their_letters() {
        let look = look_at(100, 60, 6.0, |x, y| {
            (10.0..90.0).contains(&x) && ((10.0..14.0).contains(&y) || (40.0..44.0).contains(&y))
        });

        let lines = look.lines(SURE_CORE);

        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0].center, lines[0].height), ((100.0, 24.0), 24.0));
        assert!((lines[0].length - (160.0 + 0.3 * 24.0)).abs() < 0.01);
        assert_eq!(look.middle_line_height(), Some(24.0));
    }

    #[test]
    fn a_digit_seen_faintly_is_a_line_and_a_faint_stain_is_none() {
        let mut look = look_at(100, 60, 6.0, |_, _| false);
        for y in 20..25 {
            (look.core[y * 100 + 30], look.core[y * 100 + 60]) = (-0.5, -0.5);
        }
        look.core[22 * 100 + 30] = 0.5;

        let lines = look.lines(SURE_CORE);

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].center, (61.0, 45.0));
    }

    #[test]
    fn a_patch_of_formula_is_an_area_and_a_speck_is_none() {
        let mut look = look_at(50, 40, 6.0, |_, _| false);
        let mut set = |columns: Range<usize>, rows: Range<usize>| {
            for index in rows.flat_map(|y| columns.clone().map(move |x| y * 50 + x)) {
                look.formula[index] = 2.0;
            }
        };
        set(10..30, 5..15);
        set(40..42, 30..31);

        let areas = look.found(SURE_CORE).formulas;

        assert_eq!(areas.len(), 1);
        assert_eq!(areas[0].center, (40.0, 20.0));
        assert_eq!((areas[0].length, areas[0].height), (40.0, 20.0));
    }

    #[test]
    fn a_line_mostly_seen_as_a_running_title_stands_at_the_edge() {
        let mut look = look_at(100, 60, 6.0, |x, y| {
            (10.0..90.0).contains(&x) && ((4.0..8.0).contains(&y) || (40.0..44.0).contains(&y))
        });
        for index in (0..100 * 9).chain(100 * 40..100 * 40 + 30) {
            look.edge[index] = if index % 100 < 80 { 3.0 } else { -3.0 };
        }

        let edges = look.found(SURE_CORE).edges;

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].center, (100.0, 12.0));
    }

    #[test]
    fn a_tilted_line_keeps_its_tilt() {
        let slope = 0.1f32;
        let look = look_at(200, 80, 5.0, |x, y| {
            (10.0..190.0).contains(&x) && (y - 40.0 - (x - 100.0) * slope).abs() < 2.0
        });

        let lines = look.lines(SURE_CORE);

        assert_eq!(lines.len(), 1);
        let found = lines[0].along.1 / lines[0].along.0;
        assert!((found - slope).abs() < 0.01, "{found}");
    }

    #[test]
    fn a_box_inside_a_line_is_a_piece_of_it_and_no_line_of_its_own() {
        let line = LineBox {
            center: (300.0, 40.0),
            along: (1.0, 0.0),
            length: 600.0,
            height: 40.0,
        };
        let piece = LineBox {
            center: (520.0, 38.0),
            length: 22.0,
            ..line
        };
        let below = LineBox {
            center: (520.0, 75.0),
            ..piece
        };
        let small_line = LineBox {
            height: 16.0,
            ..piece
        };

        assert_eq!(without_pieces(vec![piece, line, below]), [line, below]);
        assert_eq!(without_pieces(vec![line, small_line]), [line, small_line]);
    }

    #[test]
    fn a_tall_box_is_read_both_up_and_down() {
        let tall = LineBox {
            center: (10.0, 50.0),
            along: (1.0, 0.0),
            length: 10.0,
            height: 80.0,
        };

        let ways = tall.ways_to_read();

        assert_eq!(ways.len(), 2);
        assert_eq!((ways[0].length, ways[0].height), (80.0, 10.0));
        assert_eq!(ways[0].at(0.0, 5.0), (10.0, 10.0));
        assert_eq!(ways[1].at(0.0, 5.0), (10.0, 90.0));
    }

    #[test]
    fn a_narrow_sign_that_stands_alone_is_also_read_upright() {
        let brace = LineBox {
            center: (10.0, 50.0),
            along: (1.0, 0.0),
            length: 10.0,
            height: 25.0,
        };

        let ways = brace.ways_to_read();

        assert_eq!(ways.len(), 3);
        assert_eq!(ways[0], brace);
    }
}
