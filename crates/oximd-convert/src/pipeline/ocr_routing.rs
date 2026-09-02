use std::fs;

use oximd_core::{DocumentAudit, Error, StructuredPageRecord};
use oximd_document::{NativeDocument, needs_ocr_probe as needs_ocr_probe_crate};

use super::audit::{
    build_document_audit_records_with_images, document_audit_text_layer_untrusted_for_ai,
    normalize_document_audit_confidence,
};
use super::image_ocr::read_text_in_page_images;
use super::page_router::{ensure_page_router_audit, ocr_page_indexes_from_router};
use super::{
    ConvertPathsBorrowed, compile_extracted_document_outputs_for_request,
    compile_extracted_document_outputs_for_request_with_outline,
    compile_pdf_document_outputs_from_path_to_files, compile_prepared_document_outputs,
    default_probe_pages, export_page_images, extract_native_document_with_text_fallback,
    native_temp_dir_impl, prepare_document_records, should_compile_sidecar_analysis, write_outputs,
};
use crate::extraction::ocr::{
    TesseractExtractionOptions, extract_selected_tesseract_pages_from_pdf_path,
    extract_tesseract_document_from_pdf_path,
};

pub(super) fn compile_pdf_document_outputs_with_ocr_backend_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    match options.ocr_backend.as_str() {
        "auto" | "tesseract" => compile_pdf_document_outputs_with_tesseract_from_path_to_files(
            input_pdf,
            pdf_password,
            paths,
            options,
        ),
        other => Err(format!("unsupported OCR backend: {other}").into()),
    }
}

fn compile_pdf_document_outputs_with_tesseract_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let mode = options.ocr_mode.to_ascii_lowercase();
    if mode == "auto" {
        return compile_pdf_document_outputs_with_tesseract_auto_page_routing_from_path_to_files(
            input_pdf,
            pdf_password,
            paths,
            options,
        );
    }

    if !matches!(mode.as_str(), "force" | "tesseract") {
        return compile_pdf_document_outputs_from_path_to_files(
            input_pdf,
            pdf_password,
            paths,
            options,
        );
    }

    export_page_images(input_pdf, pdf_password, paths.output_md, options, &[])?;
    let tmpdir = native_temp_dir_impl("oximd_tesseract")?;
    let result = (|| -> Result<String, Error> {
        let mut resolved_options = options.clone();
        resolved_options.ocr_backend = "tesseract".to_string();
        let structured_pages = extract_tesseract_document_from_pdf_path(
            input_pdf,
            pdf_password,
            &tmpdir,
            TesseractExtractionOptions {
                preview_only: resolved_options.preview_only,
                language: resolved_options.ocr_language.as_deref(),
                tessdata_dir: resolved_options.tesseract_data_dir.as_deref(),
            },
        )?;
        let outputs = compile_extracted_document_outputs_for_request(
            structured_pages,
            &resolved_options,
            should_compile_sidecar_analysis(&resolved_options),
        )?;
        write_outputs(paths, &resolved_options, outputs)
    })();
    let _ = fs::remove_dir_all(&tmpdir);
    result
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

fn adjust_auto_ocr_page_indexes(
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

    let router_indexes = ocr_page_indexes_from_router(audit);
    if !router_indexes.is_empty() {
        selected_page_indexes = router_indexes;
        selected_page_indexes.sort_unstable();
        selected_page_indexes.dedup();
        return selected_page_indexes;
    }

    if document_audit_text_layer_untrusted_for_ai(audit) {
        for page in &audit.pages {
            if page.needs_ocr
                || page.confidence < 0.75
                || page.suspicious_encoding
                || page.spacing.confidence < 0.70
            {
                if let Some(index) = page.page.checked_sub(1) {
                    selected_page_indexes.push(index);
                }
            }
        }
        selected_page_indexes.sort_unstable();
        selected_page_indexes.dedup();
        return selected_page_indexes;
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

fn compile_pdf_document_outputs_with_tesseract_auto_page_routing_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let NativeDocument {
        pages: mut native_pages,
        page_signals: page_images,
        outline: pdf_outline,
        struct_tree_used,
    } = extract_native_document_with_text_fallback(input_pdf, pdf_password, options.preview_only)?;
    let exported_images = export_page_images(
        input_pdf,
        pdf_password,
        paths.output_md,
        options,
        &page_images,
    )?;
    let mut prepared = prepare_document_records(native_pages.clone(), options)?;
    prepared.page_images = page_images.clone();
    let mut audit = build_document_audit_records_with_images(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        None,
        &prepared.page_images,
    );
    normalize_document_audit_confidence(&mut audit);
    ensure_page_router_audit(&mut audit);
    let mut selected_page_indexes = ocr_page_indexes_from_router(&audit);
    if selected_page_indexes.is_empty()
        && needs_ocr_probe_crate(input_pdf, pdf_password, default_probe_pages(options))?
    {
        selected_page_indexes = low_text_page_indexes_for_ocr_fallback(
            prepared.transformed.as_slice(),
            ocr_fallback_text_threshold(options),
            ocr_force_mode(options),
        );
    }

    selected_page_indexes = adjust_auto_ocr_page_indexes(
        prepared.transformed.as_slice(),
        &audit,
        selected_page_indexes,
        options,
    );

    let tmpdir = native_temp_dir_impl("oximd_tesseract_selective")?;
    let images_read = read_text_in_page_images(
        &mut native_pages,
        &page_images,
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
        prepared.exported_images = exported_images;
        let outputs = compile_prepared_document_outputs(
            prepared,
            options,
            should_compile_sidecar_analysis(options),
            pdf_outline.as_slice(),
            struct_tree_used,
            None,
        )?;
        return write_outputs(paths, options, outputs);
    }

    let result = (|| -> Result<String, Error> {
        let ocr_pages = if selected_page_indexes.is_empty() {
            Vec::new()
        } else {
            extract_selected_tesseract_pages_from_pdf_path(
                input_pdf,
                pdf_password,
                &selected_page_indexes,
                &tmpdir,
                TesseractExtractionOptions {
                    preview_only: options.preview_only,
                    language: options.ocr_language.as_deref(),
                    tessdata_dir: options.tesseract_data_dir.as_deref(),
                },
            )?
        };
        for (page_index, page_struct) in ocr_pages {
            if page_struct.is_empty() {
                continue;
            }
            if let Some(native_page) = native_pages.get_mut(page_index) {
                *native_page = page_struct;
            }
        }
        let mut resolved_options = options.clone();
        resolved_options.ocr_backend = "tesseract".to_string();
        let outputs = compile_extracted_document_outputs_for_request_with_outline(
            native_pages,
            page_images,
            exported_images,
            &resolved_options,
            should_compile_sidecar_analysis(&resolved_options),
            pdf_outline.as_slice(),
            struct_tree_used,
        )?;
        write_outputs(paths, &resolved_options, outputs)
    })();
    let _ = fs::remove_dir_all(&tmpdir);
    result
}
