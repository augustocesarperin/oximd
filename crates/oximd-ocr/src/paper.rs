use std::ops::Range;

use image::{GrayImage, RgbImage};
use rayon::prelude::*;
use rten_tensor::NdTensor;

use crate::LineBox;

const WHITE: f32 = 255.0;
const LIFTED_PAPER: f32 = 242.0;
const DARK_PAPER: Range<u8> = 40..200;
const DARK_MIDDLE: Range<u8> = 25..150;
const MAX_SAMPLES: f32 = 16.0;

pub(crate) fn in_gray(image: &RgbImage) -> GrayImage {
    let mut pixels: Vec<u8> = image
        .as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| {
            let [red, green, blue] = pixel.map(u32::from);
            ((red * 77 + green * 150 + blue * 29 + 128) >> 8) as u8
        })
        .collect();
    lift_dark_paper(&mut pixels);
    GrayImage::from_raw(image.width(), image.height(), pixels).unwrap_or_default()
}

fn lift_dark_paper(pixels: &mut [u8]) {
    let mut counts = [0usize; 256];
    for &pixel in pixels.iter() {
        counts[usize::from(pixel)] += 1;
    }
    let level = |share: f32| {
        let wanted = pixels.len() as f32 * share;
        let mut seen = 0;
        let found = counts.iter().position(|&count| {
            seen += count;
            seen as f32 >= wanted
        });
        found.unwrap_or(0) as u8
    };
    let paper = level(0.95);
    if DARK_PAPER.contains(&paper) && DARK_MIDDLE.contains(&level(0.5)) {
        let lift = LIFTED_PAPER / f32::from(paper);
        for pixel in pixels {
            *pixel = (f32::from(*pixel) * lift).min(WHITE) as u8;
        }
    }
}

pub(crate) fn on_canvas(
    page: &GrayImage,
    (width, height): (usize, usize),
    (columns, rows): (usize, usize),
) -> NdTensor<f32, 4> {
    let from = (page.width() as usize, page.height() as usize);
    let across = shares(from.0, width);
    let down = shares(from.1, height);
    let mut ink = vec![0.0; columns * rows];
    ink.par_chunks_mut(columns)
        .zip(&down)
        .for_each(|(into, (first, weights))| {
            let mut light = vec![0.0f32; from.0];
            for (row, weight) in page.as_raw()[first * from.0..]
                .chunks_exact(from.0)
                .zip(weights)
            {
                for (sum, &pixel) in light.iter_mut().zip(row) {
                    *sum += f32::from(pixel) * weight;
                }
            }
            for (into, (first, weights)) in into.iter_mut().zip(&across) {
                let covered = light[*first..].iter().zip(weights);
                *into = 1.0 - covered.map(|(light, weight)| light * weight).sum::<f32>() / WHITE;
            }
        });
    NdTensor::from_data([1, 1, rows, columns], ink)
}

fn shares(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f64 / to as f64;
    (0..to)
        .map(|at| {
            let start = at as f64 * step;
            let end = (start + step).min(from as f64);
            let first = (start as usize).min(from - 1);
            let last = (end.ceil() as usize).clamp(first + 1, from);
            let covered =
                |pixel: usize| ((pixel + 1) as f64).min(end) - (pixel as f64).max(start).min(end);
            let all: f64 = (first..last).map(covered).sum();
            let weights = (first..last).map(|pixel| (covered(pixel) / all) as f32);
            (first, weights.collect())
        })
        .collect()
}

pub(crate) fn laid_flat(
    page: &GrayImage,
    place: &LineBox,
    (width, height): (usize, usize),
    columns: usize,
) -> NdTensor<f32, 4> {
    let step = (place.length / width as f32, place.height / height as f32);
    let samples = (
        step.0.ceil().clamp(1.0, MAX_SAMPLES),
        step.1.ceil().clamp(1.0, MAX_SAMPLES),
    );
    let mut ink = vec![0.0; columns * height];
    for (y, row) in ink.chunks_exact_mut(columns).enumerate() {
        for (x, ink) in row[..width].iter_mut().enumerate() {
            let mut light = 0.0;
            for sub_y in 0..samples.1 as usize {
                let down = (y as f32 + (sub_y as f32 + 0.5) / samples.1) * step.1;
                for sub_x in 0..samples.0 as usize {
                    let along = (x as f32 + (sub_x as f32 + 0.5) / samples.0) * step.0;
                    light += light_at(page, place.at(along, down));
                }
            }
            *ink = 1.0 - light / (samples.0 * samples.1) / WHITE;
        }
    }
    NdTensor::from_data([1, 1, height, columns], ink)
}

fn light_at(page: &GrayImage, (x, y): (f32, f32)) -> f32 {
    let (width, height) = (page.width() as usize, page.height() as usize);
    let x = (x - 0.5).clamp(0.0, width as f32 - 1.0);
    let y = (y - 0.5).clamp(0.0, height as f32 - 1.0);
    let (left, top) = (x as usize, y as usize);
    let (right, bottom) = ((left + 1).min(width - 1), (top + 1).min(height - 1));
    let (across, down) = (x - left as f32, y - top as f32);
    let pixels = page.as_raw();
    let light = |x: usize, y: usize| f32::from(pixels[y * width + x]);
    let upper = light(left, top) * (1.0 - across) + light(right, top) * across;
    let lower = light(left, bottom) * (1.0 - across) + light(right, bottom) * across;
    upper * (1.0 - down) + lower * down
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_made_smaller_keeps_the_mean_of_every_area() {
        let page = GrayImage::from_fn(5, 2, |x, _| image::Luma([if x < 2 { 0 } else { 255 }]));

        let ink = on_canvas(&page, (2, 1), (3, 2)).into_data();

        assert_eq!(ink.len(), 6);
        assert!((ink[0] - 0.8).abs() < 1e-6 && ink[1].abs() < 1e-6);
        assert_eq!(ink[2..], [0.0; 4]);
    }

    #[test]
    fn a_line_that_runs_up_the_page_is_laid_flat() {
        let page = GrayImage::from_fn(4, 8, |_, y| image::Luma([if y < 4 { 0 } else { 255 }]));
        let up = LineBox {
            center: (2.0, 4.0),
            along: (0.0, -1.0),
            length: 8.0,
            height: 4.0,
        };

        let ink = laid_flat(&page, &up, (8, 4), 12).into_data();

        assert_eq!(ink[..12], [0., 0., 0., 0., 1., 1., 1., 1., 0., 0., 0., 0.]);
    }

    #[test]
    fn only_dark_paper_is_lifted_to_white() {
        let mut dark = vec![100u8; 99];
        dark.push(10);
        let mut light = vec![230u8; 100];

        lift_dark_paper(&mut dark);
        lift_dark_paper(&mut light);

        assert_eq!((dark[0], dark[99]), (242, 24));
        assert_eq!(light[0], 230);
    }
}
