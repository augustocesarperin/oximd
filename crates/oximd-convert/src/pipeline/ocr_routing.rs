use std::fs;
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
    ConvertPathsBorrowed, PreparedDocumentRecords,
    compile_extracted_document_outputs_for_request_with_outline,
    compile_pdf_document_outputs_from_path_to_files, compile_prepared_document_outputs,
    create_temp_dir, default_probe_pages, export_page_images,
    extract_native_document_with_text_fallback, prepare_document_records,
    should_compile_sidecar_analysis, write_outputs,
};
use crate::extraction::ocr::{OcrOptions, read_pages};

pub(super) fn compile_pdf_document_outputs_with_ocr_backend_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    match options.ocr_backend.as_str() {
        "auto" | "tesseract" => compile_with_ocr(input_pdf, pdf_password, paths, options),
        other => Err(format!("unsupported OCR backend: {other}").into()),
    }
}

fn compile_with_ocr(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let mode = options.ocr_mode.to_ascii_lowercase();
    if mode == "auto" {
        return compile_with_ocr_where_text_is_missing(input_pdf, pdf_password, paths, options);
    }

    if !matches!(mode.as_str(), "force" | "tesseract") {
        return compile_pdf_document_outputs_from_path_to_files(
            input_pdf,
            pdf_password,
            paths,
            options,
        );
    }

    let tmpdir = create_temp_dir("oximd_ocr")?;
    let result = (|| -> Result<String, Error> {
        let structured_pages: Vec<_> = read_pages(
            input_pdf,
            pdf_password,
            None,
            &tmpdir,
            &OcrOptions::of(options),
        )?
        .into_iter()
        .map(|(_, blocks)| super::listings::join_scanned_code(blocks))
        .collect();
        let mut signals = if options.export_images {
            extract_native_document_with_text_fallback(input_pdf, pdf_password, options)?
                .page_signals
        } else {
            Vec::new()
        };
        signals.resize_with(structured_pages.len(), PageSignals::default);
        for page in &mut signals {
            page.text_from_ocr = true;
        }
        let images =
            export_page_images(input_pdf, pdf_password, paths.output_md, options, &signals)?;
        let outputs = compile_extracted_document_outputs_for_request_with_outline(
            structured_pages,
            signals,
            images,
            options,
            should_compile_sidecar_analysis(options),
            &[],
            false,
        )?;
        write_outputs(paths, options, outputs)
    })();
    let _ = fs::remove_dir_all(&tmpdir);
    result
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

fn ocr_force_mode(options: &oximd_core::Options) -> bool {
    options.ocr_mode.eq_ignore_ascii_case("force")
}

fn ocr_fallback_text_threshold(options: &oximd_core::Options) -> usize {
    if ocr_force_mode(options) { 120 } else { 20 }
}

fn low_text_page_indexes_for_ocr_fallback(
    pages: &[StructuredPageRecord],
    max_text_chars: usize,
    allow_first_pages_fallback: bool,
) -> Vec<usize> {
    let mut indexes: Vec<usize> = pages
        .iter()
        .enumerate()
        .filter_map(|(page_index, page)| {
            let chars = page
                .iter()
                .map(|block| block.text.chars().count())
                .sum::<usize>();
            (chars <= max_text_chars).then_some(page_index)
        })
        .collect();
    if indexes.is_empty() && allow_first_pages_fallback && !pages.is_empty() {
        indexes.extend(0..pages.len().min(3));
    }
    indexes
}

pub(super) fn auto_ocr_page_indexes(
    pages: &[StructuredPageRecord],
    audit: &DocumentAudit,
    mut selected_page_indexes: Vec<usize>,
    options: &oximd_core::Options,
) -> Vec<usize> {
    if !options.ocr_mode.eq_ignore_ascii_case("auto") {
        selected_page_indexes.sort_unstable();
        selected_page_indexes.dedup();
        return selected_page_indexes;
    }

    let mut unreadable = ocr_page_indexes_from_router(audit);
    if text_layer_is_untrusted(audit.pages.as_slice()) {
        let damaged = audit.pages.iter().filter(|page| has_damaged_text(page));
        unreadable.extend(damaged.filter_map(|page| page.page.checked_sub(1)));
    }
    if !unreadable.is_empty() {
        unreadable.sort_unstable();
        unreadable.dedup();
        return unreadable;
    }

    selected_page_indexes.retain(|&idx| {
        pages
            .get(idx)
            .map(|page| page.iter().map(|block| block.text.len()).sum::<usize>() < 150)
            .unwrap_or(false)
    });

    let max_auto_ocr_pages = 3;
    if selected_page_indexes.len() > max_auto_ocr_pages {
        selected_page_indexes.truncate(max_auto_ocr_pages);
    }
    selected_page_indexes.sort_unstable();
    selected_page_indexes.dedup();
    selected_page_indexes
}

fn compile_with_ocr_where_text_is_missing(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let mut native = extract_native_document_with_text_fallback(input_pdf, pdf_password, options)?;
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

    let tmpdir = create_temp_dir("oximd_ocr")?;
    let images_read = read_text_in_page_images(
        &mut native.pages,
        &mut native.page_signals,
        &selected_page_indexes,
        input_pdf,
        pdf_password,
        options,
        &tmpdir,
    );
    let images_read = match images_read {
        Ok(count) => count,
        Err(err) => {
            let _ = fs::remove_dir_all(&tmpdir);
            return Err(err);
        }
    };
    if selected_page_indexes.is_empty() && images_read == 0 {
        let _ = fs::remove_dir_all(&tmpdir);
        prepared.page_images = native.page_signals;
        prepared.exported_images = exported_images;
        let outputs = compile_prepared_document_outputs(
            prepared,
            options,
            should_compile_sidecar_analysis(options),
            &native.outline,
            native.struct_tree_used,
            None,
        )?;
        return write_outputs(paths, options, outputs);
    }

    drop(prepared);
    let replaced = replace_pages_with_ocr(
        &mut native,
        &selected_page_indexes,
        input_pdf,
        pdf_password,
        &tmpdir,
        options,
    );
    let _ = fs::remove_dir_all(&tmpdir);
    replaced?;
    let outputs = compile_extracted_document_outputs_for_request_with_outline(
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
        None,
        signals,
    );
    normalize_document_audit_confidence(&mut audit);
    ensure_page_router_audit(&mut audit);
    let mut selected_page_indexes = ocr_page_indexes_from_router(&audit);
    if selected_page_indexes.is_empty()
        && needs_ocr_probe(input_pdf, pdf_password, default_probe_pages(options))?
    {
        selected_page_indexes = low_text_page_indexes_for_ocr_fallback(
            prepared.transformed.as_slice(),
            ocr_fallback_text_threshold(options),
            ocr_force_mode(options),
        );
    }
    Ok(auto_ocr_page_indexes(
        prepared.transformed.as_slice(),
        &audit,
        selected_page_indexes,
        options,
    ))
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
