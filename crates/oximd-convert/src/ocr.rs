mod assignments;
mod punctuation;
mod read_page;
mod rows;
mod tesseract;
mod tokens;

use std::panic::resume_unwind;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use image::RgbImage;
use oximd_core::{Error, OcrBackend, OcrMode, StructuredBlockRecord, tell_progress};
use oximd_ocr::{LineBox, PageReader, ReadPicture, find_rules, reads_languages};
use oximd_pdf::{PageImages, ReadPage};

use crate::pipeline::prepare::seen_edges::{SHORT_DOCUMENT_PAGES, mark_edges_seen_on_picture};
use read_page::{holds_unread_text, leave_out_strokes_of_a_figure, page_from_reading};
use tesseract::{lines_from_tsv, run_tesseract_tsv_cli, tesseract_status};
const PAGE_DPI: f32 = 300.0;
const GLANCE_DPI: f32 = 200.0;
const IMAGES_AT_ONCE: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrBackendStatus {
    pub name: &'static str,
    pub available: bool,
    pub detail: String,
    pub languages: Vec<String>,
}

pub fn ocr_backends() -> Vec<OcrBackendStatus> {
    let built_in = OcrBackendStatus {
        name: "built-in",
        available: true,
        detail: "Latin letters, nothing to install".to_string(),
        languages: oximd_ocr::LANGUAGES.map(str::to_string).to_vec(),
    };
    vec![built_in, tesseract_status()]
}

pub fn uses_external_reader(options: &oximd_core::Options) -> bool {
    options.ocr_mode != OcrMode::Off && !OcrOptions::of(options).built_in_reader_will_do()
}

pub(crate) struct OcrOptions<'a> {
    pub(crate) backend: OcrBackend,
    pub(crate) language: Option<&'a str>,
    pub(crate) marks_page_edges: bool,
}

impl<'a> OcrOptions<'a> {
    pub(crate) fn of(options: &'a oximd_core::Options) -> Self {
        Self {
            backend: options.ocr_backend,
            language: options.ocr_language.as_deref(),
            marks_page_edges: !options.keep_headers_footers && !options.is_fast(),
        }
    }

    pub(crate) fn built_in_reader_will_do(&self) -> bool {
        self.backend == OcrBackend::Auto && self.language.is_none_or(reads_languages)
    }
}

#[derive(Default)]
pub(crate) struct ReadSheet {
    pub(crate) page: usize,
    pub(crate) blocks: Vec<StructuredBlockRecord>,
    pub(crate) unread_text: bool,
}

pub(crate) fn read_pages(
    input: &str,
    pdf_password: Option<&str>,
    page_indexes: Option<&[usize]>,
    tmpdir: &Path,
    options: &OcrOptions<'_>,
) -> Result<Vec<ReadSheet>, Error> {
    let images = PageImages::open(input, pdf_password, PAGE_DPI)?;
    let pages: Vec<usize> = match page_indexes {
        Some(indexes) => indexes.to_vec(),
        None => (0..images.page_count()).collect(),
    };
    read_on_threads(&pages, |&page| {
        let Ok(image) = images.image(page) else {
            return Ok(ReadSheet {
                page,
                ..ReadSheet::default()
            });
        };
        let scratch = tmpdir.join(format!("read_{page}.png"));
        let picture = read_picture(&image.pixels, &scratch, options)?;
        let read = page_of(&picture, &image.pixels, image.points_per_pixel);
        let mut blocks = oximd_pdf::lay_out_read_page(&read);
        let sheet = (0.0, 0.0, read.width, read.height);
        oximd_pdf::mark_page_edges(&mut blocks, sheet);
        if options.marks_page_edges && pages.len() <= SHORT_DOCUMENT_PAGES {
            let dimensions = image.pixels.dimensions();
            mark_edges_seen_on_picture(&mut blocks, &picture.edges, dimensions, sheet, page == 0);
        }
        Ok(ReadSheet {
            page,
            blocks,
            unread_text: holds_unread_text(&picture.lines, image.pixels.width()),
        })
    })
    .into_iter()
    .collect()
}

pub(crate) fn pages_that_show_formulas(
    input: &str,
    pdf_password: Option<&str>,
    pages: &[usize],
) -> Result<usize, Error> {
    let images = PageImages::open(input, pdf_password, GLANCE_DPI)?;
    let reader = page_reader()?;
    let shows_formulas = |&page: &usize| {
        let image = images.image(page).ok()?;
        reader.sees_formulas(&image.pixels).ok()
    };
    let shown = on_threads(pages, shows_formulas);
    Ok(shown
        .into_iter()
        .filter(|shown| *shown == Some(true))
        .count())
}

pub(crate) fn read_on_threads<T: Sync, R: Send>(
    pictures: &[T],
    read: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let all = pictures.len();
    let done = AtomicUsize::new(0);
    let results = on_threads(pictures, |picture| {
        let result = read(picture);
        let done = done.fetch_add(1, Ordering::Relaxed) + 1;
        if done < all {
            tell_progress(done, all);
        }
        result
    });
    tell_progress(all, all);
    results
}

/// Plain threads, not the rayon pool: a pool thread waiting for the reader would start on the next
/// image meanwhile, and keep them all in memory.
pub(crate) fn on_threads<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let take = || {
        std::iter::from_fn(|| {
            let at = next.fetch_add(1, Ordering::Relaxed);
            items.get(at).map(|item| (at, work(item)))
        })
        .collect::<Vec<_>>()
    };
    let mut done: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..items.len().min(IMAGES_AT_ONCE))
            .map(|_| scope.spawn(take))
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_else(|panic| resume_unwind(panic)))
            .collect()
    });
    done.sort_by_key(|&(at, _)| at);
    done.into_iter().map(|(_, result)| result).collect()
}

pub(crate) fn read_figure(
    pixels: &RgbImage,
    scratch: &Path,
    options: &OcrOptions<'_>,
) -> Result<ReadPage, Error> {
    let mut picture = read_picture(pixels, scratch, options)?;
    leave_out_strokes_of_a_figure(&mut picture.lines);
    Ok(page_of(&picture, pixels, 1.0))
}

fn page_of(picture: &ReadPicture, pixels: &RgbImage, points_per_pixel: f64) -> ReadPage {
    let rules = find_rules(pixels);
    page_from_reading(picture, &rules, pixels.dimensions(), points_per_pixel)
}

fn read_picture(
    pixels: &RgbImage,
    scratch: &Path,
    options: &OcrOptions<'_>,
) -> Result<ReadPicture, Error> {
    if options.built_in_reader_will_do() {
        let reader = page_reader()?;
        let mut picture = reader.read(pixels)?;
        let lines = &mut picture.lines;
        let reread = |place| reader.read_line_in(pixels, place).ok().flatten();
        assignments::recheck(lines, reread);
        tokens::verify(lines, reread);
        punctuation::verify(lines, pixels);
        rows::recover(lines, pixels, |row| {
            let place = LineBox {
                center: (row.width() as f32 / 2.0, row.height() as f32 / 2.0),
                along: (1.0, 0.0),
                length: row.width() as f32,
                height: row.height() as f32,
            };
            reader.read_line_in(row, place).ok().flatten()
        });
        Ok(picture)
    } else {
        pixels
            .save_with_format(scratch, image::ImageFormat::Png)
            .map_err(|err| Error::Ocr(format!("{}: {err}", scratch.display())))?;
        let tsv = run_tesseract_tsv_cli(&scratch.to_string_lossy(), options.language);
        let _ = std::fs::remove_file(scratch);
        Ok(ReadPicture {
            lines: lines_from_tsv(&tsv?),
            ..ReadPicture::default()
        })
    }
}

pub(crate) const MAX_GLYPH_BYTES: u64 = 2 << 20;

pub(crate) fn read_code_glyph(bytes: &[u8]) -> Option<String> {
    if bytes.len() as u64 > MAX_GLYPH_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(256);
    limits.max_alloc = Some(8 << 20);
    reader.limits(limits);
    let glyph = reader.decode().ok()?.into_rgba8();
    let (width, height) = glyph.dimensions();
    let pad = (height / 10).max(1);
    let mut white =
        image::RgbaImage::from_pixel(width + 2 * pad, height + 2 * pad, image::Rgba([255; 4]));
    image::imageops::overlay(&mut white, &glyph, i64::from(pad), i64::from(pad));
    let pixels = image::DynamicImage::from(white).into_rgb8();
    let (text, confidence) = read_code_symbol(&pixels)?;
    (confidence >= 0.98).then_some(text)
}

pub(crate) fn read_code_symbol(pixels: &RgbImage) -> Option<(String, f32)> {
    page_reader().ok()?.read_sign(pixels).ok()?
}

fn page_reader() -> Result<&'static PageReader, Error> {
    static READER: OnceLock<Result<PageReader, Error>> = OnceLock::new();
    READER
        .get_or_init(PageReader::built_in)
        .as_ref()
        .map_err(|err| Error::Ocr(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_shared_between_threads_comes_back_in_order() {
        let items: Vec<usize> = (0..50).collect();

        assert_eq!(on_threads(&items, |item| item * 2)[49], 98);
        assert!(on_threads(&[] as &[usize], |item| *item).is_empty());
    }

    #[test]
    fn digits_that_stand_alone_in_a_table_are_read_in_their_places() {
        let page = image::load_from_memory(include_bytes!("../../oximd-ocr/tests/digits.png"))
            .expect("png")
            .into_rgb8();

        let reader = page_reader().expect("models");
        let picture = reader.read(&page).expect("read");

        let is_read = |&(digit, x, y): &(u8, f32, f32)| {
            picture.lines.iter().any(|line| {
                let (across, down) = line.place.center;
                let is_there = (across - x).abs() < 15.0 && (down - y).abs() < 15.0;
                is_there && line.text() == digit.to_string()
            })
        };
        let cells = (0..8_u8).flat_map(|row| {
            let y = 358.0 + 38.0 * f32::from(row);
            let (c, b, a) = (row >> 2, (row >> 1) & 1, row & 1);
            [(c, 324.0, y), (b, 392.0, y), (a, 460.0, y), (row, 528.0, y)]
        });
        let read = cells.filter(is_read).count();
        assert!(read >= 30, "{read} of 32");
    }

    #[test]
    fn tesseract_reads_only_when_asked_or_when_the_model_lacks_the_language() {
        let will_do = |backend, language| {
            OcrOptions {
                backend,
                language,
                marks_page_edges: true,
            }
            .built_in_reader_will_do()
        };

        assert!(will_do(OcrBackend::Auto, None));
        assert!(will_do(OcrBackend::Auto, Some("por+eng")));
        assert!(!will_do(OcrBackend::Auto, Some("ara")));
        assert!(!will_do(OcrBackend::Tesseract, Some("por")));
    }

    #[test]
    fn the_built_in_reader_is_always_there_and_tesseract_is_looked_for() {
        let backends = ocr_backends();
        assert_eq!(backends[0].name, "built-in");
        assert!(backends[0].available);
        assert_eq!(backends[1].name, "tesseract");
    }
}
