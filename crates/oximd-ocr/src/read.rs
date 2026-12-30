use image::GrayImage;
use oximd_core::Error;
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::letters::{Allowed, Alphabet, Sign, Step, words};
use crate::{LineBox, ReadWord, failed, paper, read_model};

const PRINT_HEIGHT: usize = 40;
const HANDWRITING_HEIGHT: usize = 56;
const MARGIN: f32 = 0.09;
const WIDTH_STEP: usize = 4;
const MAX_LINE_WIDTH: f32 = 8192.0;

pub(crate) struct LineReader {
    model: Model,
    pub(crate) alphabet: Alphabet,
    line_height: usize,
}

pub(crate) struct Glance<'a> {
    pub(crate) alphabet: &'a Alphabet,
    pub(crate) steps: Vec<Step>,
    pub(crate) step_length: f32,
    pub(crate) margin: f32,
}

impl Glance<'_> {
    pub(crate) fn certainty(&self, allowed: Allowed) -> f32 {
        self.alphabet.confidence(&self.steps, allowed)
    }

    pub(crate) fn signs(&self, allowed: Allowed) -> Vec<Sign> {
        self.alphabet
            .signs(&self.steps, allowed, self.step_length, self.margin)
    }

    pub(crate) fn words(&self, allowed: Allowed, length: f32) -> Vec<ReadWord> {
        words(&self.signs(allowed), self.step_length, length)
    }
}

impl LineReader {
    pub(crate) fn of_print() -> Result<Self, Error> {
        Self::load(include_bytes!("../models/line-reader.onnx"), PRINT_HEIGHT)
    }

    pub(crate) fn of_handwriting() -> Result<Self, Error> {
        Self::load(
            include_bytes!("../models/hand-reader.onnx"),
            HANDWRITING_HEIGHT,
        )
    }

    fn load(model: &'static [u8], line_height: usize) -> Result<Self, Error> {
        let signs = include_str!("../models/line-reader.txt").lines();
        Ok(Self {
            model: read_model(model)?,
            alphabet: Alphabet::new(["", ""].into_iter().chain(signs)),
            line_height,
        })
    }

    pub(crate) fn look(&self, page: &GrayImage, place: &LineBox) -> Result<Glance<'_>, Error> {
        let margin = MARGIN * place.height;
        let place = place.with_margin(margin);
        let width = (place.length / place.height * self.line_height as f32).round();
        let width = width.clamp(WIDTH_STEP as f32, MAX_LINE_WIDTH) as usize;
        let size = (width, self.line_height);
        let input = paper::laid_flat(page, &place, size, width.next_multiple_of(WIDTH_STEP));
        let widths = NdTensor::from_data([1], vec![width as i32]);
        let inputs = self.model.input_ids();
        let outputs = self.model.output_ids();
        let [scores, steps] = self
            .model
            .run_n(
                vec![
                    (inputs[0], input.view().into()),
                    (inputs[1], widths.view().into()),
                ],
                [outputs[0], outputs[1]],
                None,
            )
            .map_err(|err| failed("reading a line", err))?;
        let scores: NdTensor<f32, 3> = scores
            .try_into()
            .map_err(|err| failed("reading a line", err))?;
        let steps: NdTensor<i32, 1> = steps
            .try_into()
            .map_err(|err| failed("reading a line", err))?;
        let classes = scores.size(2);
        let steps = (steps[[0]].max(0) as usize).min(scores.size(1));
        Ok(Glance {
            alphabet: &self.alphabet,
            steps: self
                .alphabet
                .steps(&scores.into_data()[..steps * classes], classes),
            step_length: place.length / steps.max(1) as f32,
            margin,
        })
    }
}
