pub(super) mod block_semantics;
mod bylines;
mod chunks;
pub(super) mod footnote_links;
pub(super) mod joined_paragraphs;
pub(super) mod listings;
pub(super) mod markdown_finalization;
pub(super) mod markup_structure;
mod navigation_pages;
mod outline_hierarchy;
pub(super) mod page_markdown;
mod page_marks;
pub(super) mod page_plan;
mod size_profile;
pub(super) mod structural_toc;
pub(super) mod structured_output;
mod tagged_roles;

use std::time::Instant;

use oximd_core::{DocumentAudit, Error, Options};
use oximd_markdown::finalize_markdown_output;
use oximd_pdf::{ExportedImage, PdfDocument, PdfOutlineEntry};

use super::audit::{flag_empty_pdf, text_coverage};
use super::prepare::{PreparedDocumentRecords, letter_spacing, prepare_document_records};
use super::{audit, check_lines_in_step, log_phase_timing, scans};
use chunks::build_chunks;
use markdown_finalization::apply_format_independent_cleanups;
use page_markdown::{PageAssembly, render_planned_markdown};
use page_marks::{put_page_marks_in, take_page_marks_out};
use page_plan::structured_plan_from_records_with_flags;
use structural_toc::prepare_render_pages;
use structured_output::{
    StructuredCompileRequest, compile_structured_document_records, export_document_json,
};

pub(super) struct CompiledDocumentOutputs {
    pub(super) markdown: String,
    pub(super) text_by_page: Option<String>,
    pub(super) sidecars: Sidecars,
    pub(super) audit: DocumentAudit,
}

#[derive(Default)]
pub(super) struct Sidecars {
    pub(super) json: Option<String>,
    pub(super) chunks: Option<String>,
}

pub(super) fn export_sidecars(
    document: &oximd_core::StructuredDocumentOut,
    options: &Options,
) -> Result<Sidecars, Error> {
    let json = options
        .export_json
        .then(|| export_document_json(document))
        .transpose()
        .map_err(|err| err.to_string())?;
    let chunks = options
        .export_chunks
        .then(|| serde_json::to_string(&build_chunks(document, options.chunk_max_tokens)))
        .transpose()
        .map_err(|err| err.to_string())?;
    Ok(Sidecars { json, chunks })
}

pub(super) fn compile_prepared_document_outputs(
    mut prepared: PreparedDocumentRecords,
    options: &Options,
    pdf_outline: &[PdfOutlineEntry],
    struct_tree_used: bool,
) -> Result<CompiledDocumentOutputs, Error> {
    let phase = Instant::now();
    letter_spacing::rejoin_scanned_scopes(&mut prepared.transformed, &prepared.page_images);
    let omitted = prepare_render_pages(
        &mut prepared.transformed,
        &prepared.page_images,
        pdf_outline,
        !options.ai_rag,
    );
    log_phase_timing("compile.pre_render", phase);
    let mut processed = prepared.transformed;
    outline_hierarchy::join_labels_to_outline_titles(&mut processed, pdf_outline);
    outline_hierarchy::split_blocks_at_outline_titles(&mut processed, pdf_outline);
    check_lines_in_step(&processed, "pre-render and outline titles");

    let phase = Instant::now();
    if let Some(first) = processed.first_mut() {
        bylines::separate_affiliations(first);
    }
    for page in &mut processed {
        listings::separate_source_paths(page);
        block_semantics::separate_caption_lines(page);
        footnote_links::separate_cited_notes(page);
    }
    log_phase_timing("compile.table_cleanup", phase);
    check_lines_in_step(&processed, "table cleanup");
    let phase = Instant::now();
    let (plan, outline_applied) =
        structured_plan_from_records_with_flags(&processed, &prepared.body_sizes, pdf_outline);
    scans::mark_ocr_listings(&mut prepared.page_images, &plan);
    let assembly = PageAssembly::new(
        &processed,
        &plan,
        options.mark_pages || options.compare,
        &prepared.exported_images,
    );
    let markdown = render_planned_markdown(&processed, &plan, &assembly);
    log_phase_timing("compile.render_markdown", phase);
    let (markdown, text_by_page) = finalize_pdf_markdown(&markdown, options);
    let phase = Instant::now();
    let mut navigation = Vec::with_capacity(omitted.len());
    for (index, page) in omitted {
        navigation.push(index);
        processed[index] = page;
    }
    let mut page_audits =
        audit::audit_pages(&processed, &prepared.body_sizes, &prepared.page_images);
    audit::drop_settled_doubts(&mut page_audits, &processed, &plan);
    let mut audit = audit::audit_of_pages(page_audits);
    for &index in &navigation {
        processed[index] = Vec::new();
        audit.pages[index].warnings.push(audit::audit_warning(
            "navigation_omitted",
            oximd_core::AuditSeverity::Info,
            "Contents or index page left out. Convert without --ai-rag to keep it.",
            Some(index + 1),
        ));
    }
    audit.outline_applied = outline_applied;
    audit.struct_tree_used = struct_tree_used;
    let left_out = text_coverage::lines_left_out(
        &processed,
        &plan,
        &prepared.page_images,
        prepared.taken_from_blocks,
    );
    if let Some(coverage) = text_coverage::measure_text_coverage(
        prepared.source_pages.as_slice(),
        &navigation,
        left_out,
        markdown.as_str(),
    ) {
        text_coverage::apply_text_coverage(&mut audit, coverage);
    }
    flag_empty_pdf(&mut audit, options.ocr_mode);
    log_phase_timing("compile.audit", phase);
    let mut sidecars = Sidecars::default();
    if options.export_json || options.export_chunks {
        let document = compile_structured_document_records(StructuredCompileRequest {
            pages: processed.as_slice(),
            assembly: &assembly,
            page_body_sizes: prepared.body_sizes.as_slice(),
            options,
            plan: &plan,
            audit: audit.clone(),
        })?;
        sidecars = export_sidecars(&document, options)?;
    }
    Ok(CompiledDocumentOutputs {
        markdown,
        text_by_page,
        sidecars,
        audit,
    })
}

pub(super) fn compile_document_outputs(
    document: PdfDocument,
    exported_images: Vec<Vec<ExportedImage>>,
    options: &Options,
) -> Result<CompiledDocumentOutputs, Error> {
    let mut prepared = prepare_document_records(document.pages, options)?;
    prepared.page_images = document.page_signals;
    prepared.exported_images = exported_images;
    compile_prepared_document_outputs(
        prepared,
        options,
        &document.outline,
        document.struct_tree_used,
    )
}

fn finalize_pdf_markdown(markdown: &str, options: &Options) -> (String, Option<String>) {
    if !options.mark_pages && !options.compare {
        return (clean_pdf_markdown(markdown, options), None);
    }
    let (bare, pages) = take_page_marks_out(markdown);
    let clean = clean_pdf_markdown(&bare, options);
    let by_page = put_page_marks_in(&clean, &pages);
    if options.mark_pages {
        (by_page.clone(), options.compare.then_some(by_page))
    } else {
        (clean, Some(by_page))
    }
}

fn clean_pdf_markdown(markdown: &str, options: &Options) -> String {
    let phase = Instant::now();
    let finalized = finalize_markdown_output(markdown, options.tidies_the_text());
    log_phase_timing("finalize.render_crate", phase);
    let finalized = apply_format_independent_cleanups(&finalized);
    let phase = Instant::now();
    let finalized = oximd_markdown::label_code_fences(finalized.trim());
    log_phase_timing("finalize.label_code_fences", phase);
    finalized
}
