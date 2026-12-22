use image::{RgbImage, imageops};
use oximd_core::Error;
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::failed;

const SIDE_STEP: u32 = 32;
const BGR_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const BGR_DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];
const TEXT_PROBABILITY: f32 = 0.3;
const LINE_PROBABILITY: f32 = 0.6;
const MIN_LINE_SIDE: f32 = 3.0;
const UNSHRINK: f32 = 1.5;
const SIDEWAYS_ASPECT: f32 = 1.5;
const NARROW_SIGN_ASPECT: f32 = 4.0;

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

    pub(crate) fn ways_to_read(self) -> Vec<LineBox> {
        if self.height < self.length * SIDEWAYS_ASPECT {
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

pub(crate) fn find_lines(
    model: &Model,
    image: &RgbImage,
    longest_side: u32,
) -> Result<Vec<LineBox>, Error> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    let scale = (longest_side as f32 / width.max(height) as f32).min(1.0);
    let side = |length: u32| {
        ((length as f32 * scale / SIDE_STEP as f32).round() as u32).max(1) * SIDE_STEP
    };
    let (map_width, map_height) = (side(width), side(height));
    let small = imageops::resize(image, map_width, map_height, imageops::FilterType::Triangle);
    let pixels = small.as_raw();
    let stride = map_width as usize;
    let input = NdTensor::from_fn(
        [1, 3, map_height as usize, map_width as usize],
        |[_, channel, y, x]| {
            let value = f32::from(pixels[(y * stride + x) * 3 + 2 - channel]) / 255.0;
            (value - BGR_MEAN[channel]) / BGR_DEVIATION[channel]
        },
    );
    let output: NdTensor<f32, 4> = model
        .run_one(input.view().into(), None)
        .map_err(|err| failed("finding lines", err))?
        .try_into()
        .map_err(|err| failed("finding lines", err))?;
    let [_, _, rows, columns] = output.shape();
    let map = output.into_data();
    let (scale_x, scale_y) = (width as f32 / columns as f32, height as f32 / rows as f32);
    Ok(lines_in(&map, columns, rows)
        .into_iter()
        .map(|line| scaled(line, scale_x, scale_y))
        .collect())
}

fn scaled(line: LineBox, scale_x: f32, scale_y: f32) -> LineBox {
    let (x, y) = (line.along.0 * scale_x, line.along.1 * scale_y);
    let (across_x, across_y) = (line.along.1 * scale_x, line.along.0 * scale_y);
    let stretch = x.hypot(y);
    LineBox {
        center: (line.center.0 * scale_x, line.center.1 * scale_y),
        along: (x / stretch, y / stretch),
        length: line.length * stretch,
        height: line.height * across_x.hypot(across_y),
    }
}

fn lines_in(map: &[f32], columns: usize, rows: usize) -> Vec<LineBox> {
    let mut seen = vec![false; map.len()];
    let mut lines = Vec::new();
    let mut waiting = Vec::new();
    for start in 0..map.len() {
        if seen[start] || map[start] <= TEXT_PROBABILITY {
            continue;
        }
        seen[start] = true;
        waiting.push(start);
        let first_row = start / columns;
        let mut extents: Vec<(usize, usize)> = Vec::new();
        let (mut total, mut count) = (0.0, 0usize);
        while let Some(index) = waiting.pop() {
            let (x, y) = (index % columns, index / columns);
            total += map[index];
            count += 1;
            let row = y - first_row;
            if extents.len() <= row {
                extents.resize(row + 1, (usize::MAX, 0));
            }
            extents[row] = (extents[row].0.min(x), extents[row].1.max(x));
            for near_y in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                for near_x in x.saturating_sub(1)..=(x + 1).min(columns - 1) {
                    let near = near_y * columns + near_x;
                    if !seen[near] && map[near] > TEXT_PROBABILITY {
                        seen[near] = true;
                        waiting.push(near);
                    }
                }
            }
        }
        if total / (count as f32) < LINE_PROBABILITY {
            continue;
        }
        let corners: Vec<Point> = extents
            .iter()
            .enumerate()
            .filter(|(_, extent)| extent.0 <= extent.1)
            .flat_map(|(row, &(left, right))| {
                let (top, left, right) =
                    ((first_row + row) as f32, left as f32, right as f32 + 1.0);
                [
                    (left, top),
                    (left, top + 1.0),
                    (right, top),
                    (right, top + 1.0),
                ]
            })
            .collect();
        let tight = tightest_box(&corners);
        if tight.length.min(tight.height) >= MIN_LINE_SIDE {
            let grown = tight.length * tight.height * UNSHRINK / (tight.length + tight.height);
            lines.push(LineBox {
                length: tight.length + grown,
                height: tight.height + grown,
                ..tight
            });
        }
    }
    lines
}

fn hull(points: &[Point]) -> Vec<Point> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    sorted.dedup();
    let chain = |points: &mut dyn Iterator<Item = Point>| {
        let mut side: Vec<Point> = Vec::new();
        for point in points {
            while let [.., a, b] = side[..] {
                let turn = (b.0 - a.0) * (point.1 - a.1) - (b.1 - a.1) * (point.0 - a.0);
                if turn > 0.0 {
                    break;
                }
                side.pop();
            }
            side.push(point);
        }
        side.pop();
        side
    };
    let mut outline = chain(&mut sorted.iter().copied());
    outline.extend(chain(&mut sorted.iter().rev().copied()));
    outline
}

fn tightest_box(points: &[Point]) -> LineBox {
    let outline = hull(points);
    let mut best: Option<LineBox> = None;
    for (index, a) in outline.iter().enumerate() {
        let b = outline[(index + 1) % outline.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let edge = dx.hypot(dy);
        if edge == 0.0 {
            continue;
        }
        let mut along = (dx / edge, dy / edge);
        if along.0.abs() < along.1.abs() {
            along = (-along.1, along.0);
        }
        if along.0 < 0.0 {
            along = (-along.0, -along.1);
        }
        let mut reach = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, y) in &outline {
            let (u, v) = (x * along.0 + y * along.1, y * along.0 - x * along.1);
            reach = (
                reach.0.min(u),
                reach.1.max(u),
                reach.2.min(v),
                reach.3.max(v),
            );
        }
        let (length, height) = (reach.1 - reach.0, reach.3 - reach.2);
        if best.is_none_or(|best| length * height < best.length * best.height) {
            let (u, v) = ((reach.0 + reach.1) / 2.0, (reach.2 + reach.3) / 2.0);
            best = Some(LineBox {
                center: (u * along.0 - v * along.1, u * along.1 + v * along.0),
                along,
                length,
                height,
            });
        }
    }
    best.unwrap_or(LineBox {
        center: (0.0, 0.0),
        along: (1.0, 0.0),
        length: 0.0,
        height: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_of(columns: usize, rows: usize, inside: impl Fn(f32, f32) -> bool) -> Vec<f32> {
        (0..columns * rows)
            .map(|index| {
                let (x, y) = (
                    (index % columns) as f32 + 0.5,
                    (index / columns) as f32 + 0.5,
                );
                if inside(x, y) { 0.9 } else { 0.0 }
            })
            .collect()
    }

    #[test]
    fn two_bands_of_text_are_two_lines_grown_back_to_full_height() {
        let map = map_of(100, 60, |x, y| {
            (10.0..90.0).contains(&x) && ((10.0..18.0).contains(&y) || (40.0..48.0).contains(&y))
        });

        let lines = lines_in(&map, 100, 60);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].center, (50.0, 14.0));
        assert!((lines[0].height - (8.0 + 80.0 * 8.0 * 1.5 / 88.0)).abs() < 0.01);
    }

    #[test]
    fn a_tilted_line_keeps_its_tilt() {
        let tilt = 0.1f32;
        let map = map_of(200, 80, |x, y| {
            let (dx, dy) = (x - 100.0, y - 40.0);
            (dx * tilt.cos() + dy * tilt.sin()).abs() < 80.0
                && (dy * tilt.cos() - dx * tilt.sin()).abs() < 6.0
        });

        let lines = lines_in(&map, 200, 80);

        assert_eq!(lines.len(), 1);
        let angle = lines[0].along.1.atan2(lines[0].along.0);
        assert!((angle - tilt).abs() < 0.02, "{angle}");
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
