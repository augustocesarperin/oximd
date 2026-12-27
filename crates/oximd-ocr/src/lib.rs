mod find;
mod letters;
mod read;
mod regions;
mod rules;

use image::RgbImage;
use oximd_core::Error;
use rayon::prelude::*;
use rten::{Model, ModelOptions, OpRegistry, op_types};

use letters::{Alphabet, Step};
use read::Glance;

pub use find::LineBox;
pub use regions::{Region, RegionFinder, RegionKind};
pub use rules::{Rule, find_rules};

const LETTERS: &str = include_str!("../models/ppocrv6_tiny_dict.txt");
pub const LANGUAGES: [&str; 37] = [
    "afr", "cat", "ces", "chi_sim", "chi_tra", "cym", "dan", "deu", "eng", "epo", "est", "eus",
    "fin", "fra", "gle", "glg", "hrv", "hun", "ind", "isl", "ita", "lat", "lav", "lit", "mlt",
    "msa", "nld", "nor", "oci", "pol", "por", "slk", "slv", "spa", "sqi", "swe", "tur",
];

pub fn reads_languages(codes: &str) -> bool {
    codes
        .split('+')
        .all(|code| LANGUAGES.contains(&code.trim()))
}

/// While entering another Rayon pool a worker can start a second document
/// and wait on the very OnceLock it is initializing. Hand off only the cold
/// load so the calling worker cannot re-enter that critical section.
fn load_model<T: Send + 'static>(load: fn() -> Result<T, Error>) -> Result<T, Error> {
    let start = move || rten::thread_pool().run(load);
    if rayon::current_thread_index().is_none() {
        return start();
    }
    std::thread::Builder::new()
        .spawn(start)?
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn read_model(bytes: &'static [u8]) -> Result<Model, Error> {
    let operations = OpRegistry::with_ops(&[
        &op_types::Add,
        &op_types::AveragePool,
        &op_types::BatchNormalization,
        &op_types::Cast,
        &op_types::Concat,
        &op_types::Conv,
        &op_types::ConvTranspose,
        &op_types::Div,
        &op_types::Erf,
        &op_types::Gather,
        &op_types::GlobalAveragePool,
        &op_types::HardSigmoid,
        &op_types::Identity,
        &op_types::MatMul,
        &op_types::MaxPool,
        &op_types::Mul,
        &op_types::NonMaxSuppression,
        &op_types::ReduceMean,
        &op_types::ReduceMin,
        &op_types::Relu,
        &op_types::Reshape,
        &op_types::Resize,
        &op_types::Shape,
        &op_types::Sigmoid,
        &op_types::Slice,
        &op_types::Softmax,
        &op_types::Split,
        &op_types::Sqrt,
        &op_types::Squeeze,
        &op_types::TopK,
        &op_types::Transpose,
        &op_types::Unsqueeze,
    ]);
    ModelOptions::with_ops(operations)
        .load_static_slice(bytes)
        .map_err(|err| failed("model", err))
}

pub struct PageReader {
    finder: Model,
    reader: Model,
    alphabet: Alphabet,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadWord {
    pub text: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone)]
pub struct ReadLine {
    pub place: LineBox,
    pub words: Vec<ReadWord>,
    pub confidence: f32,
}

impl ReadLine {
    pub fn text(&self) -> String {
        let words: Vec<&str> = self.words.iter().map(|word| word.text.as_str()).collect();
        words.join(" ")
    }
}

impl PageReader {
    pub fn built_in() -> Result<Self, Error> {
        load_model(Self::load)
    }

    fn load() -> Result<Self, Error> {
        Ok(Self {
            finder: read_model(include_bytes!("../models/pp-ocrv6_tiny_det.onnx"))?,
            reader: read_model(include_bytes!("../models/pp-ocrv6_tiny_rec.onnx"))?,
            alphabet: Alphabet::new(LETTERS),
        })
    }

    pub fn read(&self, image: &RgbImage, longest_side: u32) -> Result<Vec<ReadLine>, Error> {
        rten::thread_pool().run(|| {
            let lines = find::find_lines(&self.finder, image, longest_side)?
                .into_par_iter()
                .map(|place| self.look(image, place))
                .collect::<Result<Vec<_>, Error>>()?;
            let steps: Vec<&[Step]> = lines.iter().map(|(_, line, _)| &line.steps[..]).collect();
            let allowed = self.alphabet.allowed_on_page(&steps);
            Ok(lines
                .into_iter()
                .map(|(place, line, confidence)| ReadLine {
                    words: self.alphabet.words(
                        &line.steps,
                        allowed,
                        line.step_length,
                        place.length,
                    ),
                    place,
                    confidence,
                })
                .filter(|line| !line.words.is_empty())
                .collect())
        })
    }

    pub fn read_line(&self, image: &RgbImage) -> Result<Option<ReadLine>, Error> {
        let (width, height) = image.dimensions();
        let place = LineBox {
            center: (width as f32 / 2.0, height as f32 / 2.0),
            along: (1.0, 0.0),
            length: width as f32,
            height: height as f32,
        };
        self.read_line_in(image, place)
    }

    pub fn read_line_in(
        &self,
        image: &RgbImage,
        place: LineBox,
    ) -> Result<Option<ReadLine>, Error> {
        if image.width() == 0 || image.height() == 0 || place.height <= 0.0 || place.length <= 0.0 {
            return Ok(None);
        }
        let line = rten::thread_pool()
            .run(|| read::look_at_line(&self.reader, &self.alphabet, image, &place))?;
        let allowed = self.alphabet.allowed_on_page(&[&line.steps]);
        let words = self
            .alphabet
            .words(&line.steps, allowed, line.step_length, place.length);
        Ok((!words.is_empty()).then(|| ReadLine {
            place,
            words,
            confidence: self.alphabet.confidence(&line.steps),
        }))
    }

    fn look(&self, image: &RgbImage, place: LineBox) -> Result<(LineBox, Glance, f32), Error> {
        let mut best: Option<(LineBox, Glance, f32)> = None;
        for place in place.ways_to_read() {
            let line = read::look_at_line(&self.reader, &self.alphabet, image, &place)?;
            let confidence = self.alphabet.confidence(&line.steps);
            if best.as_ref().is_none_or(|best| confidence > best.2) {
                best = Some((place, line, confidence));
            }
        }
        best.ok_or_else(|| Error::Ocr("a line with no way to read it".to_string()))
    }
}

fn failed(stage: &str, err: impl std::fmt::Display) -> Error {
    Error::Ocr(format!("{stage}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_reader_reads_a_line_of_portuguese() {
        let image = image::load_from_memory(include_bytes!("../tests/line.png"))
            .expect("png")
            .into_rgb8();

        let lines = PageReader::built_in()
            .expect("models")
            .read(&image, 960)
            .expect("read");

        let texts: Vec<String> = lines.iter().map(ReadLine::text).collect();
        assert_eq!(texts, ["A conversão não perde a ação: 2026"]);
        assert!(lines[0].confidence > 0.9);
    }

    #[test]
    fn a_cropped_word_needs_no_page_detector() {
        let image = image::load_from_memory(include_bytes!("../tests/line.png"))
            .expect("png")
            .crop_imm(445, 23, 81, 47)
            .into_rgb8();
        let reader = PageReader::built_in().expect("models");
        let line = reader.read_line(&image).expect("read").expect("a word");
        assert_eq!(line.text(), "ação");
        assert!(line.confidence > 0.95);
        assert!(reader.read_line(&RgbImage::new(0, 0)).unwrap().is_none());
    }

    #[test]
    fn every_language_offered_has_its_letters_in_the_model() {
        let letters: Vec<&str> = LETTERS.lines().collect();
        for (code, own) in [
            ("por", "áàâãçéêíóôõúü"),
            ("spa", "áéíñóúü¿"),
            ("fra", "àâæçéèêëîïôœùûüÿ"),
            ("deu", "äöüß"),
            ("pol", "ąćęłńóśźż"),
            ("ces", "áčďéěíňóřšťúůýž"),
            ("hun", "áéíóöőúüű"),
            ("tur", "çğıİöşü"),
            ("isl", "áðéíóúýþæö"),
            ("lav", "āčēģīķļņšūž"),
            ("lit", "ąčęėįšųūž"),
            ("mlt", "ċġħż"),
            ("cym", "âêîôûŵŷ"),
            ("epo", "ĉĝĥĵŝŭ"),
            ("chi_tra", "國學體"),
        ] {
            assert!(reads_languages(code), "{code}");
            for letter in own.chars() {
                assert!(
                    letters.contains(&letter.to_string().as_str()),
                    "{code} {letter}"
                );
            }
        }
    }

    #[test]
    fn a_language_the_model_has_no_letters_for_is_left_to_tesseract() {
        assert!(reads_languages("por+eng"));
        for codes in ["rus", "eng+ara", "jpn", "kor", "vie", "ron", ""] {
            assert!(!reads_languages(codes), "{codes}");
        }
    }
}
