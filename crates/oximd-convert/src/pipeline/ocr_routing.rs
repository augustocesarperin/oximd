use std::path::Path;

use oximd_core::{BlockKind, DocumentAudit, Error, PageSignals, StructuredPageRecord};
use oximd_document::{NativeDocument, needs_ocr_probe};

use super::audit::{
    build_document_audit_records_with_images, has_damaged_text,
    normalize_document_audit_confidence, text_layer_is_untrusted,
};
use super::image_ocr::read_text_in_page_images;
use super::page_router::{ensure_page_router_audit, ocr_page_indexes_from_router};
use super::{
    ConvertPathsBorrowed, PreparedDocumentRecords, compile_document_outputs,
    compile_prepared_document_outputs, create_temp_dir, default_probe_pages, export_page_images,
    prepare_document_records, read_document, should_compile_sidecar_analysis, write_outputs,
};
use crate::extraction::ocr::{OcrOptions, read_pages};

const NEARLY_EMPTY_MAX_CHARS: usize = 20;
const MAX_NEARLY_EMPTY_PAGES: usize = 3;

pub(super) fn compile_with_ocr_on_every_page(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let tmpdir = create_temp_dir()?;
    let structured_pages: Vec<_> = read_pages(
        input_pdf,
        pdf_password,
        None,
        tmpdir.path(),
        &OcrOptions::of(options),
    )?
    .into_iter()
    .map(|(_, blocks)| super::listings::join_scanned_code(blocks))
    .collect();
    let mut signals = if options.export_images {
        read_document(input_pdf, pdf_password, options)?.page_signals
    } else {
        Vec::new()
    };
    signals.resize_with(structured_pages.len(), PageSignals::default);
    for page in &mut signals {
        page.text_from_ocr = true;
    }
    let images = export_page_images(input_pdf, pdf_password, paths.output_md, options, &signals)?;
    let outputs = compile_document_outputs(
        structured_pages,
        signals,
        images,
        options,
        should_compile_sidecar_analysis(options),
        &[],
        false,
    )?;
    write_outputs(paths, options, outputs)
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

pub(super) fn unreadable_pages(audit: &DocumentAudit) -> Vec<usize> {
    let mut unreadable = ocr_page_indexes_from_router(audit);
    if text_layer_is_untrusted(&audit.pages) {
        let damaged = audit.pages.iter().filter(|page| has_damaged_text(page));
        unreadable.extend(damaged.filter_map(|page| page.page.checked_sub(1)));
    }
    unreadable.sort_unstable();
    unreadable.dedup();
    unreadable
}

pub(super) fn compile_with_ocr_where_text_is_missing(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let mut native = read_document(input_pdf, pdf_password, options)?;
    let exported_images = export_page_images(
        input_pdf,
        pdf_password,
        paths.output_md,
        options,
        &native.page_signals,
    )?;
    super::figures::settle_labels(&mut native.pages, &native.page_signals, &exported_images);
    let mut prepared = prepare_document_records(native.pages.clone(), options)?;
    let selected_page_indexes = pages_to_read_with_ocr(
        input_pdf,
        pdf_password,
        &prepared,
        &native.page_signals,
        options,
    )?;

    let tmpdir = create_temp_dir()?;
    let images_read = read_text_in_page_images(
        &mut native.pages,
        &mut native.page_signals,
        &selected_page_indexes,
        input_pdf,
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
            should_compile_sidecar_analysis(options),
            &native.outline,
            native.struct_tree_used,
        )?;
        return write_outputs(paths, options, outputs);
    }

    drop(prepared);
    replace_pages_with_ocr(
        &mut native,
        &selected_page_indexes,
        input_pdf,
        pdf_password,
        tmpdir.path(),
        options,
    )?;
    let outputs = compile_document_outputs(
        native.pages,
        native.page_signals,
        exported_images,
        options,
        should_compile_sidecar_analysis(options),
        &native.outline,
        native.struct_tree_used,
    )?;
    write_outputs(paths, options, outputs)
}

fn pages_to_read_with_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    prepared: &PreparedDocumentRecords,
    signals: &[PageSignals],
    options: &oximd_core::Options,
) -> Result<Vec<usize>, Error> {
    let mut audit = build_document_audit_records_with_images(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        signals,
    );
    normalize_document_audit_confidence(&mut audit);
    ensure_page_router_audit(&mut audit);
    let unreadable = unreadable_pages(&audit);
    if !unreadable.is_empty()
        || !needs_ocr_probe(input_pdf, pdf_password, default_probe_pages(options))?
    {
        return Ok(unreadable);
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
    input_pdf: &str,
    pdf_password: Option<&str>,
    tmpdir: &Path,
    options: &oximd_core::Options,
) -> Result<(), Error> {
    if selected_page_indexes.is_empty() {
        return Ok(());
    }
    let ocr_pages = read_pages(
        input_pdf,
        pdf_password,
        Some(selected_page_indexes),
        tmpdir,
        &OcrOptions::of(options),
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
