pub(super) mod pictures;

use std::path::Path;

use oximd_core::{BlockKind, ConvertRequest, Error, PageSignals, StructuredPageRecord};
use oximd_pdf::{PdfDocument, needs_ocr_probe};

use super::audit::{build_document_audit_records_with_images, unreadable_pages};
use super::compile::{compile_document_outputs, compile_prepared_document_outputs};
use super::prepare::{PreparedDocumentRecords, prepare_document_records};
use super::{create_temp_dir, export_page_images, read_document, write_outputs};
use crate::ocr::{OcrOptions, pages_that_show_formulas, read_pages};
use pictures::read_text_in_page_images;

const PROBED_PAGES: usize = 3;
const NEARLY_EMPTY_MAX_CHARS: usize = 20;
const MAX_NEARLY_EMPTY_PAGES: usize = 3;
const MIN_FORMULA_SIGNS: usize = 3;
const MAX_GLANCES: usize = 6;

pub(super) fn compile_with_ocr_on_every_page(request: &ConvertRequest) -> Result<String, Error> {
    let ConvertRequest {
        input,
        pdf_password,
        options,
        ..
    } = request;
    let pdf_password = pdf_password.as_deref();
    let tmpdir = create_temp_dir()?;
    let sheets = read_pages(
        input,
        pdf_password,
        None,
        tmpdir.path(),
        &OcrOptions::of(options),
    )?;
    let mut page_signals = if options.export_images {
        read_document(input, pdf_password, options)?.page_signals
    } else {
        Vec::new()
    };
    page_signals.resize_with(sheets.len(), PageSignals::default);
    for (signals, sheet) in page_signals.iter_mut().zip(&sheets) {
        signals.text_from_ocr = true;
        signals.unread_text = sheet.unread_text;
    }
    let pages: Vec<_> = sheets
        .into_iter()
        .map(|sheet| super::compile::listings::join_scanned_code(sheet.blocks))
        .collect();
    let images = export_page_images(request, &page_signals)?;
    let document = PdfDocument {
        pages,
        page_signals,
        outline: Vec::new(),
        struct_tree_used: false,
    };
    write_outputs(
        request,
        compile_document_outputs(document, images, options)?,
    )
}

pub(super) fn mark_ocr_listings(
    signals: &mut [PageSignals],
    plan: &super::compile::page_plan::DocumentPlan,
) {
    for (page, blocks) in signals.iter_mut().zip(plan) {
        if page.text_from_ocr && blocks.iter().any(|block| block.kind == BlockKind::Code) {
            page.ocr_listing = true;
        }
    }
}

pub(super) fn compile_with_ocr_where_text_is_missing(
    request: &ConvertRequest,
) -> Result<String, Error> {
    let options = &request.options;
    let pdf_password = request.pdf_password.as_deref();
    let mut document = read_document(&request.input, pdf_password, options)?;
    let exported_images = export_page_images(request, &document.page_signals)?;
    super::figures::settle_labels(
        &mut document.pages,
        &document.page_signals,
        &exported_images,
    );
    let mut prepared = prepare_document_records(document.pages.clone(), options)?;
    let selected_page_indexes = pages_to_read_with_ocr(request, &prepared, &document.page_signals)?;

    let tmpdir = create_temp_dir()?;
    let mut images_read = 0;
    if options.ocr_mode.reads_pictures() {
        images_read = read_text_in_page_images(
            &mut document.pages,
            &mut document.page_signals,
            &selected_page_indexes,
            &request.input,
            pdf_password,
            options,
            tmpdir.path(),
        )?;
    }
    if selected_page_indexes.is_empty() && images_read == 0 {
        prepared.page_images = document.page_signals;
        prepared.exported_images = exported_images;
        let outputs = compile_prepared_document_outputs(
            prepared,
            options,
            &document.outline,
            document.struct_tree_used,
        )?;
        return write_outputs(request, outputs);
    }

    drop(prepared);
    replace_pages_with_ocr(
        &mut document,
        &selected_page_indexes,
        request,
        tmpdir.path(),
    )?;
    let outputs = compile_document_outputs(document, exported_images, options)?;
    write_outputs(request, outputs)
}

fn pages_to_read_with_ocr(
    request: &ConvertRequest,
    prepared: &PreparedDocumentRecords,
    signals: &[PageSignals],
) -> Result<Vec<usize>, Error> {
    let audit = build_document_audit_records_with_images(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        signals,
    );
    if !audit.ocr_recommended && !request.options.ocr_mode.reads_pictures() {
        return Ok(Vec::new());
    }
    let mut wanted: Vec<usize> = unreadable_pages(&audit.pages)
        .into_iter()
        .map(|page| page - 1)
        .chain(scans_with_formulas(
            request,
            &prepared.transformed,
            signals,
        )?)
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    if !wanted.is_empty() {
        return Ok(wanted);
    }
    let password = request.pdf_password.as_deref();
    if !needs_ocr_probe(&request.input, password, PROBED_PAGES)? {
        return Ok(Vec::new());
    }
    let chars = |page: &StructuredPageRecord| -> usize {
        let blocks = page.iter();
        blocks.map(|block| block.text.chars().count()).sum()
    };
    let pages = prepared.transformed.iter().enumerate();
    let nearly_empty = pages.filter(|(_, page)| chars(page) <= NEARLY_EMPTY_MAX_CHARS);
    Ok(nearly_empty
        .map(|(index, _)| index)
        .take(MAX_NEARLY_EMPTY_PAGES)
        .collect())
}

fn scans_with_formulas(
    request: &ConvertRequest,
    pages: &[StructuredPageRecord],
    signals: &[PageSignals],
) -> Result<Vec<usize>, Error> {
    if !OcrOptions::of(&request.options).built_in_reader_will_do() {
        return Ok(Vec::new());
    }
    let scans: Vec<usize> = pages
        .iter()
        .zip(signals)
        .enumerate()
        .filter(|(_, (page, signals))| signals.text_behind_a_picture && has_signs_of_formulas(page))
        .map(|(index, _)| index)
        .collect();
    let glances = scans.len().min(MAX_GLANCES);
    let looked_at: Vec<usize> = (0..glances)
        .map(|at| scans[at * scans.len() / glances])
        .collect();
    if looked_at.is_empty() {
        return Ok(Vec::new());
    }
    let password = request.pdf_password.as_deref();
    let shown = pages_that_show_formulas(&request.input, password, &looked_at)?;
    Ok(if shown * 2 > glances {
        scans
    } else {
        Vec::new()
    })
}

fn has_signs_of_formulas(page: &StructuredPageRecord) -> bool {
    let signs = page.iter().flat_map(|block| block.text.chars());
    signs
        .filter(|sign| "=+<>^|\\\u{221A}\u{222B}\u{2211}\u{D7}\u{B1}".contains(*sign))
        .count()
        >= MIN_FORMULA_SIGNS
}

fn replace_pages_with_ocr(
    document: &mut PdfDocument,
    selected_page_indexes: &[usize],
    request: &ConvertRequest,
    tmpdir: &Path,
) -> Result<(), Error> {
    if selected_page_indexes.is_empty() {
        return Ok(());
    }
    let sheets = read_pages(
        &request.input,
        request.pdf_password.as_deref(),
        Some(selected_page_indexes),
        tmpdir,
        &OcrOptions::of(&request.options),
    )?;
    for sheet in sheets {
        let (Some(page), Some(signals)) = (
            document.pages.get_mut(sheet.page),
            document.page_signals.get_mut(sheet.page),
        ) else {
            continue;
        };
        signals.unread_text = sheet.unread_text;
        if !sheet.blocks.is_empty() {
            *page = super::compile::listings::join_scanned_code(sheet.blocks);
            signals.text_from_ocr = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use oximd_core::StructuredBlockRecord;

    #[test]
    fn the_hidden_text_of_a_scan_shows_signs_of_formulas_and_a_plain_page_does_not() {
        let page = |lines: &[&str]| {
            let lines = lines.iter().map(ToString::to_string).collect();
            vec![StructuredBlockRecord::of_plain_lines(lines, 10.0)]
        };

        let formula = page(&["Hence we find", "f(x) = x2 + 1 < 2 (3)"]);
        let sentence = page(&[
            "The rate was 3 % in May",
            "and more than 4 % in June = record",
        ]);

        assert!(has_signs_of_formulas(&formula));
        assert!(!has_signs_of_formulas(&sentence));
    }
}
