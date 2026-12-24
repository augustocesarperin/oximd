use std::path::Path;

use oximd_core::{BlockKind, ConvertRequest, Error, PageSignals, StructuredPageRecord};
use oximd_document::{NativeDocument, needs_ocr_probe};

use super::audit::{build_document_audit_records_with_images, unreadable_pages};
use super::image_ocr::read_text_in_page_images;
use super::{
    PreparedDocumentRecords, compile_document_outputs, compile_prepared_document_outputs,
    create_temp_dir, export_page_images, prepare_document_records, read_document, write_outputs,
};
use crate::extraction::ocr::{OcrOptions, read_pages};

const PROBED_PAGES: usize = 3;
const NEARLY_EMPTY_MAX_CHARS: usize = 20;
const MAX_NEARLY_EMPTY_PAGES: usize = 3;

pub(super) fn compile_with_ocr_on_every_page(request: &ConvertRequest) -> Result<String, Error> {
    let ConvertRequest {
        input_pdf,
        pdf_password,
        options,
        ..
    } = request;
    let pdf_password = pdf_password.as_deref();
    let tmpdir = create_temp_dir()?;
    let pages: Vec<_> = read_pages(
        input_pdf,
        pdf_password,
        None,
        tmpdir.path(),
        &OcrOptions::of(options),
    )?
    .into_iter()
    .map(|(_, blocks)| super::listings::join_scanned_code(blocks))
    .collect();
    let mut page_signals = if options.export_images {
        read_document(input_pdf, pdf_password, options)?.page_signals
    } else {
        Vec::new()
    };
    page_signals.resize_with(pages.len(), PageSignals::default);
    for page in &mut page_signals {
        page.text_from_ocr = true;
    }
    let images = export_page_images(request, &page_signals)?;
    let document = NativeDocument {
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
    plan: &super::structured_output::DocumentPlan,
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
    let mut native = read_document(&request.input_pdf, pdf_password, options)?;
    let exported_images = export_page_images(request, &native.page_signals)?;
    super::figures::settle_labels(&mut native.pages, &native.page_signals, &exported_images);
    let mut prepared = prepare_document_records(native.pages.clone(), options)?;
    let selected_page_indexes = pages_to_read_with_ocr(request, &prepared, &native.page_signals)?;

    let tmpdir = create_temp_dir()?;
    let images_read = read_text_in_page_images(
        &mut native.pages,
        &mut native.page_signals,
        &selected_page_indexes,
        &request.input_pdf,
        pdf_password,
        options,
        tmpdir.path(),
    )?;
    if selected_page_indexes.is_empty() && images_read == 0 {
        prepared.page_images = native.page_signals;
        prepared.exported_images = exported_images;
        let outputs = compile_prepared_document_outputs(
            prepared,
            options,
            &native.outline,
            native.struct_tree_used,
        )?;
        return write_outputs(request, outputs);
    }

    drop(prepared);
    replace_pages_with_ocr(&mut native, &selected_page_indexes, request, tmpdir.path())?;
    let outputs = compile_document_outputs(native, exported_images, options)?;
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
    let unreadable = unreadable_pages(&audit.pages);
    if !unreadable.is_empty() {
        return Ok(unreadable.into_iter().map(|page| page - 1).collect());
    }
    let password = request.pdf_password.as_deref();
    if !needs_ocr_probe(&request.input_pdf, password, PROBED_PAGES)? {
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

fn replace_pages_with_ocr(
    native: &mut NativeDocument,
    selected_page_indexes: &[usize],
    request: &ConvertRequest,
    tmpdir: &Path,
) -> Result<(), Error> {
    if selected_page_indexes.is_empty() {
        return Ok(());
    }
    let ocr_pages = read_pages(
        &request.input_pdf,
        request.pdf_password.as_deref(),
        Some(selected_page_indexes),
        tmpdir,
        &OcrOptions::of(&request.options),
    )?;
    for (page_index, page_struct) in ocr_pages {
        if page_struct.is_empty() {
            continue;
        }
        if let Some(native_page) = native.pages.get_mut(page_index) {
            *native_page = super::listings::join_scanned_code(page_struct);
            if let Some(signals) = native.page_signals.get_mut(page_index) {
                signals.text_from_ocr = true;
            }
        }
    }
    Ok(())
}
