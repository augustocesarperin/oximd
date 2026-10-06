use image::{RgbImage, imageops};
use oximd_core::Error;
use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::failed;

const SIDE: usize = 480;
const RGB_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const RGB_DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];
const MIN_SCORE: f32 = 0.3;
static MODEL: &[u8] = include_bytes!("../models/pp-doclayout-s.onnx");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    Text,
    Title,
    PageEdge,
    Table,
    Figure,
    Caption,
    Formula,
    Footnote,
}

const KINDS: [RegionKind; 23] = {
    use RegionKind::*;
    [
        Title, Figure, Text, PageEdge, Text, Text, Caption, Formula, Table, Caption, Text, Title,
        Footnote, PageEdge, Text, PageEdge, Figure, Caption, Figure, Formula, PageEdge, PageEdge,
        Text,
    ]
};

#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub kind: RegionKind,
    pub score: f32,
    pub bbox: [f32; 4],
}

pub struct RegionFinder {
    model: Model,
}

impl RegionFinder {
    pub fn built_in() -> Result<Self, Error> {
        rten::thread_pool().run(Self::load)
    }

    fn load() -> Result<Self, Error> {
        Model::load_static_slice(MODEL)
            .map(|model| Self { model })
            .map_err(|err| failed("model", err))
    }

    pub fn find(&self, image: &RgbImage) -> Result<Vec<Region>, Error> {
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        let small = imageops::resize(
            image,
            SIDE as u32,
            SIDE as u32,
            imageops::FilterType::CatmullRom,
        );
        let pixels = small.as_raw();
        let input = NdTensor::from_fn([1, 3, SIDE, SIDE], |[_, channel, y, x]| {
            let rgb = 2 - channel;
            let value = f32::from(pixels[(y * SIDE + x) * 3 + rgb]) / 255.0;
            (value - RGB_MEAN[rgb]) / RGB_DEVIATION[rgb]
        });
        let scale = NdTensor::from_data(
            [1, 2],
            vec![SIDE as f32 / height as f32, SIDE as f32 / width as f32],
        );
        let mut inputs = Vec::new();
        for &id in self.model.input_ids() {
            match self.model.node_info(id).and_then(|info| info.name()) {
                Some("image") => inputs.push((id, input.view().into())),
                Some("scale_factor") => inputs.push((id, scale.view().into())),
                other => return Err(failed("finding regions", format!("input {other:?}"))),
            }
        }
        let output = rten::thread_pool().run(|| {
            self.model
                .run(inputs, &[self.model.output_ids()[0]], None)
                .map_err(|err| failed("finding regions", err))
        })?;
        let boxes: NdTensor<f32, 2> = output
            .into_iter()
            .next()
            .ok_or_else(|| failed("finding regions", "no output"))?
            .try_into()
            .map_err(|err| failed("finding regions", err))?;
        Ok(boxes
            .axis_iter(0)
            .filter(|found| found[1] >= MIN_SCORE)
            .filter_map(|found| {
                Some(Region {
                    kind: *KINDS.get(found[0] as usize)?,
                    score: found[1],
                    bbox: [found[2], found[3], found[4], found[5]],
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_finder_tells_the_page_edges_from_the_text() {
        let image = image::load_from_memory(include_bytes!("../tests/page.png"))
            .expect("png")
            .into_rgb8();

        let regions = RegionFinder::built_in()
            .expect("model")
            .find(&image)
            .expect("regions");

        let kind_at = |x: f32, y: f32| {
            regions
                .iter()
                .filter(|region| {
                    let [left, top, right, bottom] = region.bbox;
                    (left..=right).contains(&x) && (top..=bottom).contains(&y)
                })
                .max_by(|a, b| a.score.total_cmp(&b.score))
                .map(|region| region.kind)
        };
        assert_eq!(kind_at(100.0, 35.0), Some(RegionKind::PageEdge));
        assert_eq!(kind_at(100.0, 88.0), Some(RegionKind::Title));
        assert_eq!(kind_at(200.0, 250.0), Some(RegionKind::Text));
        assert_eq!(kind_at(305.0, 755.0), Some(RegionKind::PageEdge));
    }
}
