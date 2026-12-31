mod assignments;
mod punctuation;
mod rows;
mod tokens;

use std::panic::resume_unwind;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use image::RgbImage;
use oximd_core::{Error, OcrBackend, OcrMode, StructuredBlockRecord, run_bounded, tell_progress};
use oximd_document::PageImages;
use oximd_ocr::{
    LineBox, PageReader, ReadLine, ReadPicture, ReadWord, find_rules, reads_languages,
};
use oximd_pdf::ReadPage;

use super::read_page::{
    BASELINE_SHARE, BOX_HEIGHT_EM, holds_unread_text, leave_out_strokes_of_a_figure,
    page_from_reading,
};
use crate::pipeline::seen_edges::{SHORT_DOCUMENT_PAGES, mark_edges_seen_on_picture};

const TESSERACT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
const PAGE_DPI: f32 = 300.0;
const GLANCE_DPI: f32 = 200.0;
const IMAGES_AT_ONCE: usize = 4;
const TESSERACT_MIN_CONFIDENCE: f64 = 30.0;
const CAPITAL_HEIGHT_EM: f32 = 0.72;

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
    input_pdf: &str,
    pdf_password: Option<&str>,
    page_indexes: Option<&[usize]>,
    tmpdir: &Path,
    options: &OcrOptions<'_>,
) -> Result<Vec<ReadSheet>, Error> {
    let images = PageImages::open(input_pdf, pdf_password, PAGE_DPI)?;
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
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages: &[usize],
) -> Result<usize, Error> {
    let images = PageImages::open(input_pdf, pdf_password, GLANCE_DPI)?;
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

struct TsvWord<'t> {
    text: &'t str,
    confidence: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    line: (u32, u32, u32),
}

fn tsv_words(tsv: &str) -> impl Iterator<Item = TsvWord<'_>> {
    tsv.lines().skip(1).filter_map(|row| {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 || cols[0] != "5" || cols[11].trim().is_empty() {
            return None;
        }
        let number = |index: usize| cols[index].trim().parse::<f64>().ok();
        let place = |index: usize| cols[index].trim().parse::<u32>().ok();
        Some(TsvWord {
            text: cols[11].trim(),
            confidence: number(10)?,
            left: number(6)?,
            top: number(7)?,
            width: number(8)?,
            height: number(9)?,
            line: (place(2)?, place(3)?, place(4)?),
        })
    })
}

fn lines_from_tsv(tsv: &str) -> Vec<ReadLine> {
    let words: Vec<TsvWord> = tsv_words(tsv)
        .filter(|word| word.confidence >= TESSERACT_MIN_CONFIDENCE)
        .collect();
    words
        .chunk_by(|a, b| a.line == b.line)
        .map(|words| {
            let edge = |value: fn(&TsvWord) -> f64| words.iter().map(value);
            let left = edge(|word| word.left).fold(f64::MAX, f64::min) as f32;
            let right = edge(|word| word.left + word.width).fold(0.0, f64::max) as f32;
            let top = edge(|word| word.top).fold(f64::MAX, f64::min) as f32;
            let mut bottoms: Vec<f64> = edge(|word| word.top + word.height).collect();
            bottoms.sort_by(f64::total_cmp);
            let baseline = bottoms[bottoms.len() / 4] as f32;
            let height = (baseline - top).max(1.0) / CAPITAL_HEIGHT_EM * BOX_HEIGHT_EM as f32;
            ReadLine {
                place: LineBox {
                    center: (
                        (left + right) / 2.0,
                        baseline + height * (0.5 - BASELINE_SHARE as f32),
                    ),
                    along: (1.0, 0.0),
                    length: right - left,
                    height,
                },
                words: words
                    .iter()
                    .map(|word| ReadWord {
                        text: word.text.to_string(),
                        start: word.left as f32 - left,
                        end: (word.left + word.width) as f32 - left,
                    })
                    .collect(),
                confidence: 1.0,
                code: false,
            }
        })
        .collect()
}

fn build_tesseract_tsv_args(image_path: &str, language: Option<&str>) -> Vec<String> {
    let mut args = vec![image_path.to_string(), "stdout".to_string()];
    if let Some(language) = language.map(str::trim).filter(|value| !value.is_empty()) {
        args.push("-l".to_string());
        args.push(language.to_string());
    }
    args.push("tsv".to_string());
    args
}

fn run_tesseract_tsv_cli(image_path: &str, language: Option<&str>) -> Result<String, Error> {
    let args = build_tesseract_tsv_args(image_path, language);
    let output = run_bounded(
        Command::new("tesseract")
            .args(args)
            .env("OMP_THREAD_LIMIT", "1"),
        TESSERACT_TIMEOUT,
    )
    .map_err(|err| Error::launching("tesseract", err))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = stderr
        .lines()
        .next()
        .filter(|line| !line.trim().is_empty())
        .or_else(|| stdout.lines().next().filter(|line| !line.trim().is_empty()))
        .unwrap_or("tesseract failed");
    Err(Error::Ocr(format!(
        "tesseract exited with status {:?}: {detail}",
        output.status.code()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSV_HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    #[test]
    fn work_shared_between_threads_comes_back_in_order() {
        let items: Vec<usize> = (0..50).collect();

        assert_eq!(on_threads(&items, |item| item * 2)[49], 98);
        assert!(on_threads(&[] as &[usize], |item| *item).is_empty());
    }

    #[test]
    fn digits_that_stand_alone_in_a_table_are_read_in_their_places() {
        let page = image::load_from_memory(include_bytes!("../../../oximd-ocr/tests/digits.png"))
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
    fn tesseract_words_become_lines_with_the_place_of_every_word() {
        let tsv = format!(
            "{TSV_HEADER}\n2\t1\t1\t0\t0\t0\t0\t0\t600\t800\t-1\t\n\
             5\t1\t1\t1\t1\t1\t60\t50\t50\t18\t96\tHello\n\
             5\t1\t1\t1\t1\t2\t120\t50\t60\t18\t96\tworld\n\
             5\t1\t1\t1\t1\t3\t190\t50\t9\t18\t12\t~\n\
             5\t1\t1\t1\t2\t1\t60\t80\t50\t18\t96\tagain"
        );

        let lines = lines_from_tsv(&tsv);

        let texts: Vec<String> = lines.iter().map(ReadLine::text).collect();
        assert_eq!(texts, ["Hello world", "again"]);
        assert_eq!(
            (lines[0].words[1].start, lines[0].words[1].end),
            (60.0, 120.0)
        );
        let baseline = lines[0]
            .place
            .at(0.0, lines[0].place.height * BASELINE_SHARE as f32);
        assert!((baseline.0 - 60.0).abs() < 0.01 && (baseline.1 - 68.0).abs() < 0.01);
    }

    #[test]
    fn rows_that_are_no_words_give_no_lines() {
        assert!(lines_from_tsv("").is_empty());
        assert!(lines_from_tsv(&format!("{TSV_HEADER}\n5\t1\t1\t1\t1")).is_empty());
        let blank = format!("{TSV_HEADER}\n5\t1\t1\t1\t1\t1\t60\t50\t40\t12\t96\t ");
        assert!(lines_from_tsv(&blank).is_empty());
    }

    #[test]
    fn tesseract_is_told_the_language_that_was_asked_for() {
        assert_eq!(
            build_tesseract_tsv_args("page.png", Some(" eng+por ")),
            ["page.png", "stdout", "-l", "eng+por", "tsv"]
        );
        assert_eq!(
            build_tesseract_tsv_args("page.png", Some(" ")),
            ["page.png", "stdout", "tsv"]
        );
    }
}
