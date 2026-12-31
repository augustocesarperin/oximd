mod glyphs;
mod listing;
mod scan_symbols;

use std::collections::HashMap;
use std::path::Path;

use super::block_semantics::BlockSemantics;
use crate::extraction::ocr::{OcrOptions, read_figure, read_on_threads};
pub(super) use glyphs::recover_unmapped_runs;
use oximd_core::{
    Bbox, BlockKind, BlockRole, Error, PageSignals, StructuredBlockRecord, StructuredPageRecord,
    number_blocks,
};
use oximd_pdf::{ReadPage, ReadSign, ReadText, lay_out_read_page};

const MIN_OCR_IMAGE_AREA: f64 = 7200.0;
const MIN_IMAGE_WORDS: usize = 6;
const MAX_NATIVE_WORDS_OVER_IMAGE: usize = 3;
const MAX_REPEATED_WORD_SHARE: f64 = 0.35;

pub(super) fn read_text_in_page_images(
    pages: &mut [StructuredPageRecord],
    signals: &mut [PageSignals],
    skipped_pages: &[usize],
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
    dir: &Path,
) -> Result<usize, Error> {
    let mut images = oximd_document::write_selected_images_for_ocr(
        input_pdf,
        pdf_password,
        signals,
        dir,
        MIN_OCR_IMAGE_AREA,
        |index, bbox| {
            !skipped_pages.contains(&index)
                && !signals[index]
                    .composite_figures
                    .iter()
                    .any(|&area| oximd_core::bbox_contains(area, bbox))
                && pages
                    .get(index)
                    .is_some_and(|page| has_little_native_text(page, bbox))
        },
    )?;
    images.sort_by(|a, b| {
        a.page
            .cmp(&b.page)
            .then_with(|| a.bbox.1.total_cmp(&b.bbox.1))
    });
    let mut paths: Vec<&Path> = images.iter().map(|image| image.path.as_path()).collect();
    paths.sort_unstable();
    paths.dedup();
    let reader = OcrOptions::of(options);
    let readings = read_on_threads(&paths, |path| {
        let pixels = image::open(path).ok()?.into_rgb8();
        let reading = read_figure(&pixels, path, &reader).ok()?;
        if reading.texts.len() < MIN_IMAGE_WORDS || !reads_as_words(&reading.texts) {
            return None;
        }
        let source = reader.built_in_reader_will_do().then_some(&pixels);
        let listing = listing::numbered(&reading, source);
        Some((reading, listing))
    });
    let reading_by_path: HashMap<&Path, _> = paths
        .into_iter()
        .zip(readings)
        .filter_map(|(path, reading)| Some((path, reading?)))
        .collect();
    let mut read = 0;
    let mut panels = images.iter().peekable();
    while let Some(image) = panels.next() {
        let Some((reading, numbered)) = reading_by_path.get(image.path.as_path()) else {
            continue;
        };
        let blocks = if let Some(listing) = numbered.as_ref().filter(|l| l.independent) {
            signals[image.page].ocr_listing = true;
            let mut code = placed(&listing.rows, image.bbox);
            let mut area = image.bbox;
            while let Some(next) = panels.peek().filter(|p| p.page == image.page) {
                let Some((_, Some(tail))) = reading_by_path.get(next.path.as_path()) else {
                    break;
                };
                let Some(counter) = listing.first.checked_add(code.texts.len()) else {
                    break;
                };
                if !tail.continues(counter, area, next.bbox) {
                    break;
                }
                code.texts.extend(placed(&tail.rows, next.bbox).texts);
                area = next.bbox;
                panels.next();
                read += 1;
            }
            vec![listing::code_block(code)]
        } else {
            lay_out_read_page(&placed(reading, image.bbox))
        };
        let page = &mut pages[image.page];
        let at = page
            .iter()
            .position(|block| follows(block, image.bbox))
            .unwrap_or(page.len());
        page.splice(at..at, blocks.into_iter().map(as_figure_text));
        read += 1;
    }
    for page in pages.iter_mut() {
        number_blocks(page);
    }
    Ok(read)
}

fn as_figure_text(mut block: StructuredBlockRecord) -> StructuredBlockRecord {
    if block.left_out.take().is_some() || block.role.is_none() {
        block.role = Some(BlockRole::FigureText);
    }
    block
}

fn follows(block: &StructuredBlockRecord, (left, top, right, _): Bbox) -> bool {
    block
        .bbox
        .is_some_and(|bbox| center_y(bbox) > top && bbox.0 < right && bbox.2 > left)
}

pub(super) fn is_figure_text(block: &StructuredBlockRecord) -> bool {
    block.role == Some(BlockRole::FigureText)
}

pub(super) fn keep_figure_text_out_of_headings(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        for (block, semantics) in page.iter().zip(semantics.iter_mut()) {
            if is_figure_text(block) && semantics.kind == BlockKind::Heading {
                *semantics = BlockSemantics::default();
            }
        }
    }
}

fn inside(block: &StructuredBlockRecord, area: Bbox) -> bool {
    block.bbox.is_some_and(|bbox| {
        let (x, y) = ((bbox.0 + bbox.2) / 2.0, center_y(bbox));
        area.0 <= x && x <= area.2 && area.1 <= y && y <= area.3
    })
}

fn has_little_native_text(page: &[StructuredBlockRecord], area: Bbox) -> bool {
    page.iter()
        .filter(|block| !is_figure_text(block) && inside(block, area))
        .flat_map(|block| block.text.split_whitespace())
        .nth(MAX_NATIVE_WORDS_OVER_IMAGE)
        .is_none()
}

pub(super) fn has_unread_table(
    page: &[StructuredBlockRecord],
    signals: &PageSignals,
    em: f64,
) -> bool {
    if signals.images.is_empty() {
        return false;
    }
    page.iter().any(|caption| {
        let Some((left, top, right, bottom)) = caption.bbox else {
            return false;
        };
        oximd_core::has_table_caption_label(&caption.text)
            && signals.images.iter().any(|image| {
                let (x0, y0, x1, y1) = image.bbox;
                let gap = (y0 - bottom).max(top - y1);
                let overlap = right.min(x1) - left.max(x0);
                (-0.5 * em..=2.0 * em).contains(&gap)
                    && overlap > 0.5 * (right - left).min(x1 - x0)
                    && x1 - x0 > 2.0 * em
                    && y1 - y0 > em
                    && !page
                        .iter()
                        .any(|block| block.table_grid.is_some() && inside(block, image.bbox))
                    && has_little_native_text(page, image.bbox)
            })
    })
}

fn placed(read: &ReadPage, area: Bbox) -> ReadPage {
    let scale_x = (area.2 - area.0) / read.width.max(1.0);
    let scale_y = (area.3 - area.1) / read.height.max(1.0);
    let x = |x: f64| area.0 + x * scale_x;
    let y = |y: f64| area.1 + y * scale_y;
    ReadPage {
        width: area.2,
        height: area.3,
        texts: read
            .texts
            .iter()
            .map(|word| ReadText {
                text: word.text.clone(),
                left: x(word.left),
                right: x(word.right),
                baseline: y(word.baseline),
                end_baseline: y(word.end_baseline),
                size: word.size * scale_y,
                turn: word.turn,
                code: word.code,
            })
            .collect(),
        signs: read
            .signs
            .iter()
            .map(|sign| ReadSign {
                left: x(sign.left),
                right: x(sign.right),
                top: y(sign.top),
                baseline: y(sign.baseline),
                bottom: y(sign.bottom),
                size: sign.size * scale_y,
                ..sign.clone()
            })
            .collect(),
        rules: read
            .rules
            .iter()
            .map(|rule| (x(rule.0), y(rule.1), x(rule.2), y(rule.3)))
            .collect(),
    }
}

fn reads_as_words(words: &[ReadText]) -> bool {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for word in words {
        *counts.entry(word.text.trim()).or_default() += 1;
    }
    let most = counts.values().copied().max().unwrap_or(0);
    (most as f64) <= words.len() as f64 * MAX_REPEATED_WORD_SHARE
}

fn center_y(bbox: Bbox) -> f64 {
    (bbox.1 + bbox.3) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_pdf::TextTurn;

    fn word(text: &str) -> ReadText {
        ReadText {
            text: text.to_string(),
            left: 100.0,
            right: 180.0,
            baseline: 70.0,
            end_baseline: 70.0,
            size: 20.0,
            turn: TextTurn::Level,
            code: false,
        }
    }

    #[test]
    fn words_read_in_an_image_land_on_the_page_where_the_image_is_drawn() {
        let read = ReadPage {
            width: 1000.0,
            height: 500.0,
            texts: vec![word("Alpha")],
            signs: Vec::new(),
            rules: vec![(0.0, 100.0, 1000.0, 100.0)],
        };

        let page = placed(&read, (100.0, 200.0, 300.0, 300.0));

        let alpha = &page.texts[0];
        assert_eq!((alpha.left, alpha.right), (120.0, 136.0));
        assert_eq!((alpha.baseline, alpha.size), (214.0, 4.0));
        assert_eq!(page.rules, [(100.0, 220.0, 300.0, 220.0)]);
    }

    #[test]
    fn a_label_that_runs_up_beside_a_chart_belongs_to_it() {
        let row = |at: f64| ReadText {
            baseline: at,
            end_baseline: at,
            ..word("Words of the chart")
        };
        let label = ReadText {
            left: 30.0,
            right: 30.0,
            baseline: 260.0,
            end_baseline: 120.0,
            turn: TextTurn::Up,
            ..word("Share of it")
        };
        let chart = ReadPage {
            width: 400.0,
            height: 300.0,
            texts: vec![row(100.0), row(180.0), row(260.0), label],
            signs: Vec::new(),
            rules: Vec::new(),
        };

        let blocks = lay_out_read_page(&chart);
        assert!(blocks.iter().any(|block| block.left_out.is_some()));
        let blocks: Vec<_> = blocks.into_iter().map(as_figure_text).collect();

        assert!(blocks.iter().any(|block| block.text == "Share of it"));
        assert!(blocks.iter().all(is_figure_text));
        assert!(blocks.iter().all(|block| block.left_out.is_none()));
    }

    #[test]
    fn a_texture_read_as_scattered_characters_is_not_text() {
        let words = |texts: &[&str]| texts.iter().map(|text| word(text)).collect::<Vec<_>>();
        let texture = words(&["0", "1", "00", "0", "u", "0", "Q", "0"]);
        let chart = words(&["Score", "1", "2", "3", "4", "5", "6", "Exposures"]);

        assert!(!reads_as_words(&texture));
        assert!(reads_as_words(&chart));
    }
}
