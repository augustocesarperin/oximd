use std::collections::HashMap;
use std::path::Path;

use rayon::prelude::*;

use super::block_semantics::BlockSemanticsNative;
use crate::extraction::ocr::run_tesseract_tsv_cli;
use oximd_core::{
    BlockKind, Error, PageSignals, StructuredBlockRecord, StructuredLineRecord,
    StructuredPageRecord, StructuredSpanRecord,
};

type Bbox = (f64, f64, f64, f64);

const MIN_OCR_IMAGE_AREA: f64 = 7200.0;
const MIN_WORD_CONFIDENCE: f64 = 60.0;
const MIN_IMAGE_WORDS: usize = 6;
const MAX_NATIVE_WORDS_OVER_IMAGE: usize = 3;
const SAME_LINE_SHARE: f64 = 0.5;
const BLOCK_GAP_SHARE: f64 = 1.0;
const MAX_REPEATED_WORD_SHARE: f64 = 0.35;
const MIN_WORD_HEIGHT_PX: f64 = 25.0;
const TARGET_WORD_HEIGHT_PX: f64 = 40.0;
const MAX_UPSCALE: f64 = 4.0;
const UNREAD_UPSCALE: f64 = 3.0;

pub(super) const FIGURE_TEXT_ROLE: &str = "figure_text";

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PlacedWord {
    pub(super) text: String,
    pub(super) bbox: Bbox,
}

pub(super) fn read_text_in_page_images(
    pages: &mut [StructuredPageRecord],
    signals: &[PageSignals],
    skipped_pages: &[usize],
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
    dir: &Path,
) -> Result<usize, Error> {
    let images = oximd_document::write_page_images_for_ocr(
        input_pdf,
        pdf_password,
        signals,
        dir,
        MIN_OCR_IMAGE_AREA,
    )?;
    let images: Vec<_> = images
        .into_iter()
        .filter(|image| {
            !skipped_pages.contains(&image.page)
                && pages.get(image.page).is_some_and(|page| {
                    native_words_within(page, image.bbox) <= MAX_NATIVE_WORDS_OVER_IMAGE
                })
        })
        .collect();
    let mut paths: Vec<&Path> = images.iter().map(|image| image.path.as_path()).collect();
    paths.sort_unstable();
    paths.dedup();
    let reading_by_path: HashMap<&Path, Reading> = paths
        .into_par_iter()
        .filter_map(|path| {
            let pixels = images.iter().find(|image| image.path == path)?.pixels;
            read_image(path, pixels, options).map(|reading| (path, reading))
        })
        .collect();
    let mut read = 0;
    for image in &images {
        let Some(reading) = reading_by_path.get(image.path.as_path()) else {
            continue;
        };
        let words = placed_words(&reading.tsv, reading.pixels, image.bbox);
        if words.len() < MIN_IMAGE_WORDS || !reads_as_words(&words) {
            continue;
        }
        let blocks = blocks_from_words(words);
        let tables = oximd_pdf::detect_tables_on_page(&blocks);
        let page = &mut pages[image.page];
        let at = page
            .iter()
            .position(|block| follows(block, image.bbox))
            .unwrap_or(page.len());
        page.splice(
            at..at,
            oximd_pdf::apply_tables_to_page(&blocks, &tables)
                .into_iter()
                .map(|mut block| {
                    block
                        .semantic_role
                        .get_or_insert_with(|| FIGURE_TEXT_ROLE.to_string());
                    block
                }),
        );
        read += 1;
    }
    for page in pages.iter_mut() {
        for (index, block) in page.iter_mut().enumerate() {
            block.index = index;
        }
    }
    Ok(read)
}

fn follows(block: &StructuredBlockRecord, (left, top, right, _): Bbox) -> bool {
    block
        .bbox
        .is_some_and(|bbox| center_y(bbox) > top && bbox.0 < right && bbox.2 > left)
}

pub(super) fn is_figure_text(block: &StructuredBlockRecord) -> bool {
    block.semantic_role.as_deref() == Some(FIGURE_TEXT_ROLE)
}

pub(super) fn keep_figure_text_out_of_headings(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) {
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        for (block, semantics) in page.iter().zip(semantics.iter_mut()) {
            if is_figure_text(block) && semantics.kind == BlockKind::Heading {
                semantics.kind = BlockKind::Paragraph;
                semantics.heading_level = None;
                semantics.heading_text = None;
                semantics.heading_line_count = 0;
                semantics.heading_source = None;
            }
        }
    }
}

struct Reading {
    tsv: String,
    pixels: (u32, u32),
}

fn read_image(path: &Path, pixels: (u32, u32), options: &oximd_core::Options) -> Option<Reading> {
    let tesseract = |path: &Path| {
        run_tesseract_tsv_cli(
            &path.to_string_lossy(),
            options.ocr_language.as_deref(),
            options.tesseract_data_dir.as_deref(),
        )
        .ok()
    };
    let first = Reading {
        tsv: tesseract(path)?,
        pixels,
    };
    let scale = match median_word_height(&first.tsv) {
        Some(height) if height >= MIN_WORD_HEIGHT_PX => return Some(first),
        Some(height) => (TARGET_WORD_HEIGHT_PX / height).min(MAX_UPSCALE),
        None if tsv_words(&first.tsv).next().is_some() => UNREAD_UPSCALE,
        None => return Some(first),
    };
    let second = oximd_document::enlarge_image(path, scale)
        .and_then(|(bigger, pixels)| tesseract(&bigger).map(|tsv| Reading { tsv, pixels }));
    match second {
        Some(second) if confident_words(&second.tsv) > confident_words(&first.tsv) => Some(second),
        _ => Some(first),
    }
}

struct TsvWord<'t> {
    text: &'t str,
    confidence: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

fn tsv_words(tsv: &str) -> impl Iterator<Item = TsvWord<'_>> {
    tsv.lines().skip(1).filter_map(|row| {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 || cols[0] != "5" || cols[11].trim().is_empty() {
            return None;
        }
        let number = |index: usize| cols[index].trim().parse::<f64>().ok();
        Some(TsvWord {
            text: cols[11].trim(),
            confidence: number(10)?,
            left: number(6)?,
            top: number(7)?,
            width: number(8)?,
            height: number(9)?,
        })
    })
}

fn confident_words(tsv: &str) -> usize {
    tsv_words(tsv)
        .filter(|word| word.confidence >= MIN_WORD_CONFIDENCE)
        .count()
}

fn median_word_height(tsv: &str) -> Option<f64> {
    let mut heights: Vec<f64> = tsv_words(tsv)
        .filter(|word| word.confidence >= MIN_WORD_CONFIDENCE)
        .map(|word| word.height)
        .collect();
    heights.sort_by(f64::total_cmp);
    heights.get(heights.len() / 2).copied()
}

fn native_words_within(page: &[StructuredBlockRecord], area: Bbox) -> usize {
    page.iter()
        .filter(|block| {
            block.bbox.is_some_and(|(x0, y0, x1, y1)| {
                let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                area.0 <= x && x <= area.2 && area.1 <= y && y <= area.3
            })
        })
        .map(|block| block.text.split_whitespace().count())
        .sum()
}

pub(super) fn placed_words(tsv: &str, pixels: (u32, u32), area: Bbox) -> Vec<PlacedWord> {
    let (width, height) = (f64::from(pixels.0.max(1)), f64::from(pixels.1.max(1)));
    let scale_x = (area.2 - area.0) / width;
    let scale_y = (area.3 - area.1) / height;
    tsv_words(tsv)
        .filter(|word| word.confidence >= MIN_WORD_CONFIDENCE)
        .map(|word| PlacedWord {
            text: word.text.to_string(),
            bbox: (
                area.0 + word.left * scale_x,
                area.1 + word.top * scale_y,
                area.0 + (word.left + word.width) * scale_x,
                area.1 + (word.top + word.height) * scale_y,
            ),
        })
        .collect()
}

pub(super) fn reads_as_words(words: &[PlacedWord]) -> bool {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for word in words {
        *counts.entry(word.text.as_str()).or_default() += 1;
    }
    let most = counts.values().copied().max().unwrap_or(0);
    (most as f64) <= words.len() as f64 * MAX_REPEATED_WORD_SHARE
}

fn center_y(bbox: Bbox) -> f64 {
    (bbox.1 + bbox.3) / 2.0
}

fn union(a: Bbox, b: Bbox) -> Bbox {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

pub(super) fn blocks_from_words(mut words: Vec<PlacedWord>) -> Vec<StructuredBlockRecord> {
    words.sort_by(|a, b| center_y(a.bbox).total_cmp(&center_y(b.bbox)));
    let mut lines: Vec<Vec<PlacedWord>> = Vec::new();
    for word in words {
        let height = word.bbox.3 - word.bbox.1;
        match lines.last_mut() {
            Some(line)
                if {
                    let bbox = line.iter().map(|word| word.bbox).reduce(union).unwrap();
                    let shorter = height.min(bbox.3 - bbox.1);
                    let overlap = word.bbox.3.min(bbox.3) - word.bbox.1.max(bbox.1);
                    overlap >= shorter * SAME_LINE_SHARE
                } =>
            {
                line.push(word)
            }
            _ => lines.push(vec![word]),
        }
    }
    let mut blocks: Vec<Vec<Vec<PlacedWord>>> = Vec::new();
    for mut line in lines {
        line.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
        let bbox = line.iter().map(|word| word.bbox).reduce(union).unwrap();
        let joins = blocks
            .last()
            .and_then(|block| block.last())
            .is_some_and(|above| {
                let above = above.iter().map(|word| word.bbox).reduce(union).unwrap();
                let height = (bbox.3 - bbox.1).max(above.3 - above.1);
                bbox.1 - above.3 <= height * BLOCK_GAP_SHARE
            });
        match blocks.last_mut() {
            Some(block) if joins => block.push(line),
            _ => blocks.push(vec![line]),
        }
    }
    blocks.into_iter().map(block_record).collect()
}

fn block_record(lines: Vec<Vec<PlacedWord>>) -> StructuredBlockRecord {
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .map(|line| {
            let text = line
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let size = line
                .iter()
                .map(|word| word.bbox.3 - word.bbox.1)
                .fold(0.0, f64::max);
            StructuredLineRecord {
                text,
                spans: line
                    .iter()
                    .enumerate()
                    .map(|(index, word)| StructuredSpanRecord {
                        text: if index + 1 < line.len() {
                            format!("{} ", word.text)
                        } else {
                            word.text.clone()
                        },
                        size,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: Some(word.bbox),
                    })
                    .collect(),
                math_kind: None,
                math_tex: None,
            }
        })
        .collect();
    let raw_lines: Vec<String> = records.iter().map(|line| line.text.clone()).collect();
    StructuredBlockRecord {
        index: 0,
        text: raw_lines.join("\n"),
        line_sizes: records
            .iter()
            .map(|line| line.spans.first().map_or(0.0, |span| span.size))
            .collect(),
        raw_lines,
        lines: records,
        bbox: lines.iter().flatten().map(|word| word.bbox).reduce(union),
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSV_HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    fn row(left: u32, top: u32, width: u32, conf: f64, text: &str) -> String {
        format!("5\t1\t1\t1\t1\t1\t{left}\t{top}\t{width}\t20\t{conf}\t{text}")
    }

    #[test]
    fn words_read_in_an_image_land_on_the_page_where_the_image_is_drawn() {
        let tsv = [
            TSV_HEADER.to_string(),
            row(100, 50, 80, 91.0, "Alpha"),
            row(300, 50, 60, 12.0, "noise"),
        ]
        .join("\n");

        let words = placed_words(&tsv, (1000, 500), (100.0, 200.0, 300.0, 300.0));

        assert_eq!(
            words,
            vec![PlacedWord {
                text: "Alpha".to_string(),
                bbox: (120.0, 210.0, 136.0, 214.0),
            }]
        );
    }

    #[test]
    fn a_texture_read_as_scattered_characters_is_not_text() {
        let word = |text: &str| PlacedWord {
            text: text.to_string(),
            bbox: (0.0, 0.0, 10.0, 10.0),
        };
        let texture: Vec<PlacedWord> = ["0", "1", "00", "0", "u", "0", "Q", "0"]
            .into_iter()
            .map(word)
            .collect();
        let chart: Vec<PlacedWord> = ["Score", "1", "2", "3", "4", "5", "6", "Exposures"]
            .into_iter()
            .map(word)
            .collect();

        assert!(!reads_as_words(&texture));
        assert!(reads_as_words(&chart));
    }

    #[test]
    fn words_of_one_row_form_one_line_even_across_wide_gaps() {
        let word = |text: &str, x: f64, y: f64| PlacedWord {
            text: text.to_string(),
            bbox: (x, y, x + 20.0, y + 10.0),
        };
        let words = vec![
            word("Sample", 50.0, 100.0),
            word("0.25", 200.0, 101.0),
            word("A1", 50.0, 114.0),
            word("0.75", 200.0, 113.0),
            word("Later", 50.0, 160.0),
        ];

        let blocks = blocks_from_words(words);

        let texts: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
        assert_eq!(texts, vec!["Sample 0.25\nA1 0.75", "Later"]);
    }
}
