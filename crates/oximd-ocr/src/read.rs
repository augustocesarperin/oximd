use image::RgbImage;
use oximd_core::Error;
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::letters::{Alphabet, Step};
use crate::{LineBox, failed};

const LINE_HEIGHT: usize = 48;
const MIN_LINE_WIDTH: usize = 320;
const MAX_LINE_WIDTH: usize = 3200;

pub(crate) struct Glance {
    pub(crate) steps: Vec<Step>,
    pub(crate) step_length: f32,
}

pub(crate) fn look_at_line(
    model: &Model,
    alphabet: &Alphabet,
    image: &RgbImage,
    place: &LineBox,
) -> Result<Glance, Error> {
    let width = (place.length / place.height * LINE_HEIGHT as f32).ceil() as usize;
    let width = width.clamp(1, MAX_LINE_WIDTH);
    let input = straightened(image, place, width);
    let output: NdTensor<f32, 3> = model
        .run_one(input.view().into(), None)
        .map_err(|err| failed("reading a line", err))?
        .try_into()
        .map_err(|err| failed("reading a line", err))?;
    let [_, steps, classes] = output.shape();
    Ok(Glance {
        steps: alphabet.steps(&output.into_data(), classes),
        step_length: width.max(MIN_LINE_WIDTH) as f32 / steps as f32 * place.length / width as f32,
    })
}

fn straightened(image: &RgbImage, place: &LineBox, width: usize) -> NdTensor<f32, 4> {
    let (step_x, step_y) = (
        place.length / width as f32,
        place.height / LINE_HEIGHT as f32,
    );
    let samples = step_x.max(step_y).ceil().clamp(1.0, 8.0) as usize;
    let mut input = NdTensor::zeros([1, 3, LINE_HEIGHT, width.max(MIN_LINE_WIDTH)]);
    for y in 0..LINE_HEIGHT {
        for x in 0..width {
            let mut total = [0.0f32; 3];
            for sub_y in 0..samples {
                for sub_x in 0..samples {
                    let inside = |index: usize, sub: usize, step: f32| {
                        (index as f32 + (sub as f32 + 0.5) / samples as f32) * step
                    };
                    let point = place.at(inside(x, sub_x, step_x), inside(y, sub_y, step_y));
                    for (total, value) in total.iter_mut().zip(color_at(image, point)) {
                        *total += value;
                    }
                }
            }
            for channel in 0..3 {
                let value = total[2 - channel] / (samples * samples) as f32 / 255.0;
                input[[0, channel, y, x]] = (value - 0.5) / 0.5;
            }
        }
    }
    input
}

fn color_at(image: &RgbImage, (x, y): (f32, f32)) -> [f32; 3] {
    let (width, height) = image.dimensions();
    let x = (x - 0.5).clamp(0.0, width as f32 - 1.0);
    let y = (y - 0.5).clamp(0.0, height as f32 - 1.0);
    let (left, top) = (x as u32, y as u32);
    let (right, bottom) = ((left + 1).min(width - 1), (top + 1).min(height - 1));
    let (across, down) = (x - left as f32, y - top as f32);
    let corner = |x: u32, y: u32| image.get_pixel(x, y).0.map(f32::from);
    let (a, b) = (corner(left, top), corner(right, top));
    let (c, d) = (corner(left, bottom), corner(right, bottom));
    std::array::from_fn(|channel| {
        let upper = a[channel] * (1.0 - across) + b[channel] * across;
        let lower = c[channel] * (1.0 - across) + d[channel] * across;
        upper * (1.0 - down) + lower * down
    })
}
