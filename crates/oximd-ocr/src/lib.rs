mod bars;
mod code;
mod find;
mod formula_signs;
mod letters;
mod lone_signs;
mod paper;
mod read;
mod romanian;
mod rules;
mod sideways;
mod upright;

use image::{GrayImage, RgbImage};
use oximd_core::Error;
use rayon::prelude::*;
use rten::{Model, ModelOptions, OpRegistry, op_types};

use code::Spacing;
use find::{Found, LineFinder};
use formula_signs::SignFinder;
use letters::{Allowed, Step, words};
use read::{Glance, LineReader};
use upright::Upright;

pub use find::LineBox;
pub use formula_signs::ReadSign;
pub use rules::{Rule, find_rules};

pub const LANGUAGES: [&str; 37] = [
    "afr", "cat", "ces", "cym", "dan", "deu", "eng", "epo", "est", "eus", "fin", "fra", "gle",
    "glg", "hrv", "hun", "ind", "isl", "ita", "lat", "lav", "lit", "mlt", "msa", "nld", "nor",
    "oci", "pol", "por", "ron", "slk", "slv", "spa", "sqi", "swe", "tur", "vie",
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
        &op_types::And,
        &op_types::BatchNormalization,
        &op_types::Cast,
        &op_types::Concat,
        &op_types::Conv,
        &op_types::DequantizeLinear,
        &op_types::Div,
        &op_types::Equal,
        &op_types::Gather,
        &op_types::Gemm,
        &op_types::Identity,
        &op_types::Less,
        &op_types::Mod,
        &op_types::Mul,
        &op_types::Not,
        &op_types::ReduceMax,
        &op_types::ReduceMean,
        &op_types::Relu,
        &op_types::Reshape,
        &op_types::Resize,
        &op_types::Shape,
        &op_types::Slice,
        &op_types::Softplus,
        &op_types::Sqrt,
        &op_types::Squeeze,
        &op_types::Sub,
        &op_types::Transpose,
        &op_types::Unsqueeze,
        &op_types::Where,
        &op_types::Xor,
    ]);
    ModelOptions::with_ops(operations)
        .load_static_slice(bytes)
        .map_err(|err| failed("model", err))
}

type Finds<'a> = dyn Fn(&GrayImage) -> Result<Found, Error> + 'a;

pub struct PageReader {
    finder: LineFinder,
    reader: LineReader,
    handwriting: LineReader,
    signs: SignFinder,
}

struct Look<'a> {
    place: LineBox,
    line: Glance<'a>,
    certainty: f32,
}

const SURE_READING: f32 = 0.9;
const SURE_OF_PRINT: f32 = 0.9;
const SURE_OF_A_LONE_SIGN: f32 = 0.95;
const LONE_SIGN_ASPECT: f32 = 1.5;
const ROOM_AROUND_A_LONE_SIGN: f32 = 0.15;

pub struct EdgeFinder {
    finder: LineFinder,
}

impl EdgeFinder {
    pub fn built_in() -> Result<Self, Error> {
        load_model(|| LineFinder::load().map(|finder| Self { finder }))
    }

    pub fn find(&self, image: &RgbImage) -> Result<Vec<LineBox>, Error> {
        rten::thread_pool().run(|| self.finder.edges(&paper::in_gray(image)))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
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
    pub code: bool,
}

#[derive(Default)]
pub struct ReadPicture {
    pub lines: Vec<ReadLine>,
    pub signs: Vec<ReadSign>,
    pub edges: Vec<LineBox>,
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
            finder: LineFinder::load()?,
            reader: LineReader::of_print()?,
            handwriting: LineReader::of_handwriting()?,
            signs: SignFinder::load()?,
        })
    }

    pub fn read(&self, image: &RgbImage) -> Result<ReadPicture, Error> {
        rten::thread_pool().run(|| {
            let find = |picture: &GrayImage| self.finder.find(picture);
            let upright = Upright::of(paper::in_gray(image), &find, &self.reader)?;
            let (page, found) = (&upright.page, &upright.found);
            let looks = found
                .lines
                .par_iter()
                .map(|place| {
                    let look = self.look(page, &place.ways_to_read())?;
                    self.look_closer(page, self.look_wider(page, look)?)
                })
                .collect::<Result<Vec<_>, Error>>()?;
            let steps: Vec<&[Step]> = looks.iter().map(|look| &look.line.steps[..]).collect();
            let allowed = self.reader.alphabet.allowed_on_page(&steps);
            let plain = looks.iter().map(|look| look.plain_line(allowed));
            let (mut lines, spacings): (Vec<ReadLine>, Vec<Option<Spacing>>) = plain.unzip();
            code::mark(&mut lines, &spacings);
            self.read_lone_signs(page, &mut lines)?;
            code::mark_headers(&mut lines);
            lines
                .par_iter_mut()
                .zip(&looks)
                .try_for_each(|(line, look)| self.read_code(page, line, look, allowed))?;
            lines.retain(|line| !line.words.is_empty());
            romanian::settle(&mut lines);
            let mut signs = self.signs.in_formulas(page, &found.formulas, &lines)?;
            for line in &mut lines {
                line.place = upright.as_given(line.place);
            }
            for sign in &mut signs {
                sign.place = upright.as_given(sign.place);
            }
            let edges = found.edges.iter().map(|&edge| upright.as_given(edge));
            Ok(ReadPicture {
                lines,
                signs,
                edges: edges.collect(),
            })
        })
    }

    pub fn sees_formulas(&self, image: &RgbImage) -> Result<bool, Error> {
        let found = rten::thread_pool().run(|| self.finder.find(&paper::in_gray(image)))?;
        Ok(!found.formulas.is_empty())
    }

    fn read_code(
        &self,
        page: &GrayImage,
        line: &mut ReadLine,
        look: &Look,
        allowed: Allowed,
    ) -> Result<(), Error> {
        if !line.code || line.place != look.place {
            return Ok(());
        }
        let first = look.line.signs(allowed);
        let second = self.signs.along(page, look.place)?;
        let signs = code::settled(&first, &second);
        line.words = words(&signs, look.line.step_length, look.place.length);
        line.confidence = line.confidence.max(code::certainty(&signs));
        Ok(())
    }

    fn read_lone_signs(&self, page: &GrayImage, lines: &mut Vec<ReadLine>) -> Result<(), Error> {
        let mut rows = code::skipped_rows(lines);
        while let Some(row) = rows.pop() {
            let Some(place) = lone_signs::find(page, &row) else {
                continue;
            };
            let look = self.look(page, &[place])?;
            let line = ReadLine {
                place,
                words: look.line.words(Allowed::EVERYTHING, place.length),
                confidence: look.certainty,
                code: true,
            };
            if line.confidence >= SURE_READING && lone_signs::are_brackets(&line.text()) {
                let misread = lines
                    .iter_mut()
                    .find(|other| code::is_in_row(&other.place, &line.place));
                match misread {
                    Some(misread) => *misread = line,
                    None => lines.push(line),
                }
                rows = code::skipped_rows(lines);
            }
        }
        Ok(())
    }

    pub fn read_sign(&self, image: &RgbImage) -> Result<Option<(String, f32)>, Error> {
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let place = LineBox {
            center: (width as f32 / 2.0, height as f32 / 2.0),
            along: (1.0, 0.0),
            length: width as f32,
            height: height as f32,
        };
        let page = paper::in_gray(image);
        let line = rten::thread_pool().run(|| self.reader.look(&page, &place))?;
        let allowed = line.alphabet.allowed_on_page(&[&line.steps]);
        let words = line.words(allowed, place.length);
        let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        let certainty = line.certainty(Allowed::EVERYTHING);
        Ok((!texts.is_empty()).then(|| (texts.join(" "), certainty)))
    }

    pub fn read_line_in(
        &self,
        image: &RgbImage,
        place: LineBox,
    ) -> Result<Option<ReadLine>, Error> {
        if image.width() == 0 || image.height() == 0 || place.height <= 0.0 || place.length <= 0.0 {
            return Ok(None);
        }
        let page = paper::in_gray(image);
        let look = rten::thread_pool().run(|| self.look(&page, &[place]))?;
        let allowed = look.line.alphabet.allowed_on_page(&[&look.line.steps]);
        let words = look.line.words(allowed, place.length);
        Ok((!words.is_empty()).then_some(ReadLine {
            place,
            words,
            confidence: look.certainty,
            code: false,
        }))
    }

    fn look_wider<'a>(&'a self, page: &GrayImage, look: Look<'a>) -> Result<Look<'a>, Error> {
        let place = look.place;
        if look.certainty >= SURE_OF_A_LONE_SIGN || place.length > LONE_SIGN_ASPECT * place.height {
            return Ok(look);
        }
        let room = ROOM_AROUND_A_LONE_SIGN * place.height;
        let wider = self.look(page, &[place.with_margin(room)])?;
        if wider.certainty <= look.certainty {
            return Ok(look);
        }
        Ok(Look { place, ..wider })
    }

    fn look_closer<'a>(&'a self, page: &GrayImage, look: Look<'a>) -> Result<Look<'a>, Error> {
        if look.certainty >= SURE_OF_PRINT {
            return Ok(look);
        }
        let line = self.handwriting.look(page, &look.place)?;
        let certainty = line.certainty(Allowed::EVERYTHING);
        if certainty <= look.certainty {
            return Ok(look);
        }
        Ok(Look {
            line,
            certainty,
            ..look
        })
    }

    fn look(&self, page: &GrayImage, ways: &[LineBox]) -> Result<Look<'_>, Error> {
        let mut best: Option<Look> = None;
        for &place in ways {
            let line = self.reader.look(page, &place)?;
            let certainty = line.certainty(Allowed::EVERYTHING);
            if best.as_ref().is_none_or(|best| certainty > best.certainty) {
                best = Some(Look {
                    place,
                    line,
                    certainty,
                });
            }
        }
        best.ok_or_else(|| Error::Ocr("a line with no way to read it".to_string()))
    }
}

impl Look<'_> {
    fn plain_line(&self, allowed: Allowed) -> (ReadLine, Option<Spacing>) {
        let signs = self.line.signs(allowed);
        let letters: Vec<(&str, f32)> = signs.iter().map(|sign| (sign.text, sign.center)).collect();
        let line = ReadLine {
            words: words(&signs, self.line.step_length, self.place.length),
            place: self.place,
            confidence: self.certainty,
            code: false,
        };
        (line, Spacing::of(&letters))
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
            .read(&image)
            .expect("read")
            .lines;

        let texts: Vec<String> = lines.iter().map(ReadLine::text).collect();
        assert_eq!(texts, ["A conversão não perde a ação: 2026"]);
        assert!(lines[0].confidence > 0.9);
    }

    #[test]
    fn a_line_written_by_hand_is_read_as_well() {
        let image = image::load_from_memory(include_bytes!("../tests/handwriting.png"))
            .expect("png")
            .into_rgb8();

        let lines = PageReader::built_in()
            .expect("models")
            .read(&image)
            .expect("read")
            .lines;

        let sure = lines.iter().filter(|line| line.confidence > 0.5);
        let texts: Vec<String> = sure.map(ReadLine::text).collect();
        assert_eq!(texts, ["My dear Sir, I leave Boston on the 14th"]);
    }

    #[test]
    fn the_running_title_and_the_page_number_stand_at_the_edges() {
        let image = image::load_from_memory(include_bytes!("../tests/page.png"))
            .expect("png")
            .into_rgb8();

        let edges = EdgeFinder::built_in()
            .expect("model")
            .find(&image)
            .expect("edges");

        let at_an_edge = |x, y| edges.iter().any(|edge| edge.covers((x, y)));
        assert!(at_an_edge(100.0, 35.0));
        assert!(at_an_edge(305.0, 755.0));
        assert!(!at_an_edge(100.0, 88.0));
        assert!(!at_an_edge(200.0, 250.0));
    }

    #[test]
    fn a_cropped_word_needs_no_page_detector() {
        let image = image::load_from_memory(include_bytes!("../tests/line.png"))
            .expect("png")
            .crop_imm(445, 23, 81, 47)
            .into_rgb8();
        let reader = PageReader::built_in().expect("models");
        let (text, certainty) = reader.read_sign(&image).expect("read").expect("a word");
        assert_eq!(text, "ação");
        assert!(certainty > 0.95);
        assert!(reader.read_sign(&RgbImage::new(0, 0)).unwrap().is_none());
    }

    #[test]
    fn every_language_offered_has_its_letters_in_the_model() {
        let known: Vec<&str> = include_str!("../models/line-reader.txt").lines().collect();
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
            ("ron", "ăâîşţ"),
            (
                "vie",
                "ăâđêôơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ",
            ),
        ] {
            assert!(reads_languages(code), "{code}");
            for letter in own.chars() {
                assert!(
                    known.contains(&letter.to_string().as_str()),
                    "{code} {letter}"
                );
            }
        }
    }

    #[test]
    fn a_language_the_model_has_no_letters_for_is_left_to_tesseract() {
        assert!(reads_languages("por+eng"));
        for codes in ["ara", "eng+heb", "jpn", "kor", "rus", "chi_sim", ""] {
            assert!(!reads_languages(codes), "{codes}");
        }
    }
}
