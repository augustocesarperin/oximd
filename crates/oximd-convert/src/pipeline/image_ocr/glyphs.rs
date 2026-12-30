use std::collections::HashMap;
use std::sync::OnceLock;

use oximd_core::{Bbox, PageSignals, StructuredPageRecord};
use oximd_document::{PageImage, PageImages};

fn recognize(image: &PageImage, sheet: Bbox, (x, y, r, b): Bbox, len: usize) -> Option<String> {
    let h = b - y;
    let read = |pad: f64| {
        let d = pad * h;
        let tile = image.crop(sheet, (x - d, y + 0.14 * h - d, r + d, b + 0.14 * h + d))?;
        let (value, confidence) = crate::extraction::ocr::read_code_symbol(&tile)?;
        (confidence >= 0.99
            && value.chars().count() == len
            && value
                .chars()
                .all(|c| matches!(c,'㐀'..='䶿'|'一'..='鿿'|'ぁ'..='ヿ'|'가'..='힣')))
        .then_some(value)
    };
    let value = read(0.1)?;
    (value == read(0.18)?).then_some(value)
}

pub(in crate::pipeline) fn recover_unmapped_runs(
    pages: &mut [StructuredPageRecord],
    signals: &mut [PageSignals],
    input: &str,
    password: Option<&str>,
) {
    let source = OnceLock::new();
    let mut seen = HashMap::new();
    for (idx, (page, signal)) in pages.iter_mut().zip(signals).enumerate() {
        let Some(sheet) = signal.sheet else { continue };
        let turn = signal.turn;
        let image = OnceLock::new();
        if signal.image_coverage >= 0.9
            && super::scan_symbols::repair(page, sheet, || {
                let pdf = source
                    .get_or_init(|| PageImages::open(input, password, 360.).ok())
                    .as_ref()?;
                image
                    .get_or_init(|| pdf.image_turned(idx, turn).ok())
                    .as_ref()
            })
        {
            signal.ocr_listing = true;
        }
        if signal.unmapped_runs.is_empty() {
            continue;
        }
        let key = |(x, y, u, v): Bbox| [x, y, u, v].map(f64::to_bits);
        let candidates: HashMap<_, _> = signal
            .unmapped_runs
            .iter()
            .map(|&(bbox, id)| (key(bbox), id))
            .collect();
        for block in page {
            if block.table_grid.is_some()
                || block.lines.len() != block.raw_lines.len()
                || !block.lines_in_step()
            {
                continue;
            }
            let mut changed = false;
            for (line, raw) in block.lines.iter_mut().zip(&mut block.raw_lines) {
                if !line.has_exact_positioned_text() {
                    continue;
                }
                let mut repaired = false;
                for span in &mut line.spans {
                    let Some(bbox) = span.bbox else { continue };
                    let Some(&font) = candidates.get(&key(bbox)) else {
                        continue;
                    };
                    let word = span.text.trim();
                    if !(2..=16).contains(&word.len())
                        || !word.bytes().all(|b| b.is_ascii_alphabetic())
                    {
                        continue;
                    }
                    let result = seen.entry((font, word.to_owned())).or_insert_with(|| {
                        let pdf = source
                            .get_or_init(|| PageImages::open(input, password, 360.).ok())
                            .as_ref()?;
                        let drawn = image
                            .get_or_init(|| pdf.image_turned(idx, turn).ok())
                            .as_ref()?;
                        recognize(drawn, sheet, bbox, word.len())
                    });
                    if let Some(value) = result {
                        span.text = span.text.replace(word, value);
                        repaired = true;
                    }
                }
                if repaired {
                    line.text = line.spans.iter().map(|s| s.text.as_str()).collect();
                    *raw = line.text.trim().to_owned();
                    changed = true;
                }
            }
            if changed {
                block.text = block.raw_lines.join("\n");
            }
        }
    }
}
