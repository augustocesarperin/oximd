use std::sync::Arc;

use oximd_core::Error;
use rten::{Model, ModelOptions, OpRegistry, RunOptions, ThreadPool, op_types};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::features::{FEATURES, LETTER_GROUPS, letter_groups, of_sheet};
use crate::grid::{Relations, tables};
use crate::{SeenTable, Sheet};

pub const MAX_TEXTS: usize = 700;
const WIDTH: usize = 192;
static MODEL: &[u8] = include_bytes!("../models/tables.onnx");
static LETTERS: &[u8] = include_bytes!("../models/letters.i8");

thread_local! {
    static OWN_THREAD: Arc<ThreadPool> = Arc::new(ThreadPool::with_num_threads(1));
}

pub struct TableReader {
    model: Model,
    letters: Vec<f32>,
}

impl TableReader {
    pub fn built_in() -> Result<Self, Error> {
        on_its_own_thread(|_| Self::load())
    }

    fn load() -> Result<Self, Error> {
        let operations = OpRegistry::with_ops(&[
            &op_types::Add,
            &op_types::Cast,
            &op_types::Clip,
            &op_types::Concat,
            &op_types::DequantizeLinear,
            &op_types::Div,
            &op_types::Erf,
            &op_types::Gather,
            &op_types::LayerNormalization,
            &op_types::MatMul,
            &op_types::Max,
            &op_types::Min,
            &op_types::Mul,
            &op_types::Reshape,
            &op_types::Shape,
            &op_types::Sigmoid,
            &op_types::Slice,
            &op_types::Softmax,
            &op_types::Sub,
            &op_types::Transpose,
            &op_types::Unsqueeze,
        ]);
        let model = ModelOptions::with_ops(operations)
            .prepack_weights(true)
            .load_static_slice(MODEL)
            .map_err(failed)?;
        let letters = unpacked(LETTERS);
        Ok(Self { model, letters })
    }

    pub fn read(&self, sheet: &Sheet) -> Result<Vec<SeenTable>, Error> {
        if sheet.texts.is_empty() || sheet.texts.len() > MAX_TEXTS {
            return Ok(Vec::new());
        }
        self.relations(sheet).map(|told| tables(sheet, &told))
    }

    fn relations(&self, sheet: &Sheet) -> Result<Relations, Error> {
        let count = sheet.texts.len();
        let places = NdTensor::from_data([1, count, FEATURES], of_sheet(sheet).concat());
        let mut writing = Vec::with_capacity(count * WIDTH);
        for text in &sheet.texts {
            writing.extend(self.writing_of(&text.text));
        }
        let writing = NdTensor::from_data([1, count, WIDTH], writing);
        let input = |name: &str| self.model.node_id(name).map_err(failed);
        let inputs = vec![
            (input("units")?, places.view().into()),
            (input("letters")?, writing.view().into()),
        ];
        let outputs = [input("pairs")?, input("kinds")?];
        let run = |thread| {
            let options = RunOptions::default().with_thread_pool(Some(thread));
            self.model.run_n(inputs, outputs, Some(options))
        };
        let [pairs, kinds] = on_its_own_thread(run).map_err(failed)?;
        Ok(Relations {
            pairs: pairs.try_into().map_err(failed)?,
            kinds: kinds.try_into().map_err(failed)?,
        })
    }

    fn writing_of(&self, text: &str) -> [f32; WIDTH] {
        debug_assert_eq!(self.letters.len(), LETTER_GROUPS * WIDTH);
        let groups = letter_groups(text);
        let mut mean = [0.0; WIDTH];
        for &group in &groups {
            let known = &self.letters[group * WIDTH..(group + 1) * WIDTH];
            for (sum, value) in mean.iter_mut().zip(known) {
                *sum += value / groups.len() as f32;
            }
        }
        mean
    }
}

fn unpacked(letters: &[u8]) -> Vec<f32> {
    let (scales, rows) = letters.split_at(LETTER_GROUPS * size_of::<f32>());
    let rows = rows.as_chunks::<WIDTH>().0;
    rows.iter()
        .zip(scales.as_chunks().0)
        .flat_map(|(row, &scale)| {
            let scale = f32::from_le_bytes(scale);
            row.iter()
                .map(move |&value| f32::from(value.cast_signed()) * scale)
        })
        .collect()
}

fn on_its_own_thread<T: Send>(work: impl FnOnce(Arc<ThreadPool>) -> T + Send) -> T {
    let thread = OWN_THREAD.with(Arc::clone);
    let run = || thread.run(|| work(Arc::clone(&thread)));
    if rayon::current_thread_index().is_none() {
        return run();
    }
    // While it waits, a Rayon worker would start other pages and keep them all in memory.
    std::thread::scope(|scope| scope.spawn(run).join())
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn failed(err: impl std::fmt::Display) -> Error {
    Error::Conversion(format!("reading tables: {err}"))
}
