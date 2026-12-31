use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

use oximd_core::{
    BlockKind, BlockRole, ConvertRequest, DocumentAudit, Error, HeadingSource, OcrMode, Options,
    PageSignals, PhaseTiming, StructuredBlockRecord, StructuredDocumentRecord,
    StructuredLineRecord, StructuredPageRecord, StructuredSpanRecord, TextSpacingAudit,
    number_blocks, starts_with_list_marker,
};
use oximd_document::{ExportedImage, NativeDocument, detect_math_signal, export_pdf_images};
use oximd_markdown::{
    NUMBERED_PREFIX_RE, STRUCT_ISBN_RE, STRUCT_URLISH_RE, finalize_markdown_output,
};
use oximd_pdf::PdfOutlineEntry;
use rayon::prelude::*;
use regex::Regex;
use tempfile::TempDir;

mod audit;
mod block_semantics;
mod broken_items;
mod bylines;
mod chapter_lists;
mod chunks;
mod code_in_sentences;
mod compare_page;
mod dehyphenation;
mod drawn_figures;
mod figures;
mod footnote_links;
mod image_ocr;
mod letter_spacing;
mod line_shapes;
mod list_items;
mod listings;
mod margin_notes;
mod markdown_finalization;
mod markup_structure;
mod math;
mod navigation_pages;
mod ocr_routing;
mod outline_hierarchy;
mod page_furniture;
mod page_marks;
mod paragraphs;
mod private_glyphs;
mod quality_notice;
mod reading_order;
pub(crate) mod seen_edges;
mod sentence_breaks;
mod size_profile;
mod structural_toc;
mod structured_output;
mod table_processing;
mod tagged_roles;
mod text_coverage;
mod text_frame;
mod text_normalization;
mod text_spacing_audit;

use self::audit::flag_empty_pdf;
use self::block_semantics::*;
use self::chunks::build_chunks;
use self::drawn_figures::Drawings;
use self::markdown_finalization::*;
#[cfg(test)]
use self::math::is_explicit_math_line;
use self::math::{annotate_math_document_records, contains_explicit_latex, math_density};
use self::ocr_routing::{compile_with_ocr_on_every_page, compile_with_ocr_where_text_is_missing};
use self::page_furniture::looks_page_edge_marker_block;
use self::page_marks::{put_page_marks_in, take_page_marks_out};
use self::quality_notice::{put_notices_on_top, strict_quality_error};
use self::reading_order::{
    reorder_structured_document_for_reading, reorder_structured_page_for_reading,
};
use self::structural_toc::*;
use self::structured_output::{
    DocumentPlan, PageAssembly, compile_structured_document_records,
    estimate_body_sizes_from_structured_document_records, export_document_json,
    render_planned_markdown, structured_plan_from_records_with_flags,
};
#[cfg(test)]
use self::structured_output::{
    PlannedBlock, build_document_outline_from_structured_pages,
    build_structured_block_output_records,
};
use self::table_processing::*;
pub(crate) use self::text_normalization::squeeze_spaces;
use self::text_normalization::{
    repair_bare_apostrophe_suffixes, repair_spaced_apostrophe_suffixes,
    should_repair_bare_apostrophe_suffix,
};

static MULTI_NUMBERED_HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(\d+(?:\.\d+){1,5})\.?|(\d+)[\.\:\)])\s+\S").unwrap());

static STRUCT_DATE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\s+\d{1,2},?\s+\d{4}|\d{4}-\d{2}-\d{2})$",
    )
    .unwrap()
});

static STRUCT_CAPTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^(?i:fig(?:ure)?\.?|table|listing|example|algorithm|diagram|code)\s+[A-Za-z]?\d+(?:[\.-]\d+)*[A-Za-z]?(?:\s*[:\.-]\s+.+|\s+[\p{Lu}\p{N}\p{Pi}\p{Ps}"'].*)"#,
    )
    .unwrap()
});

static STRUCT_FOOTNOTE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\[\d{1,3}\]|\d{1,3}|[*†‡])\s+\S+").unwrap());

static TABLE_SPLIT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\t+|\s{2,})").unwrap());

static LABEL_DASH_JOIN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s[-–—]\s*([A-Za-z])").unwrap());

static LABEL_PAREN_GAP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(([A-Za-z0-9]+)\)\s+\(([A-Za-z0-9]+)\)").unwrap());

static HIERARCHICAL_MARKER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:\(?\d{1,3}\)?|[A-Za-z][\.\)]|\(?[ivxlcdm]{1,6}\)?|[ivxlcdm]{1,6}[\.\)])$")
        .unwrap()
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdjacentFragmentMergeKind {
    Heading,
    Code,
    Continuation,
}

#[derive(Default)]
struct CodeFragmentStats {
    non_empty: usize,
    code_lines: usize,
    strong_lines: usize,
    continuation_lines: usize,
    prose_lines: usize,
    structural_lines: usize,
    monospace_ratio: f64,
    first_indent: usize,
    first_line_continuation: bool,
    ends_with_code_joiner: bool,
}

impl CodeFragmentStats {
    fn looks_like_code(&self) -> bool {
        self.strong_lines > 0
            || self.code_lines >= 2
            || (self.code_lines >= 1 && self.monospace_ratio >= 0.55)
            || (self.continuation_lines > 0 && self.monospace_ratio >= 0.75)
    }

    fn is_obviously_prose(&self) -> bool {
        self.non_empty > 0
            && self.code_lines == 0
            && self.strong_lines == 0
            && self.continuation_lines == 0
            && self.prose_lines >= self.non_empty.min(2)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BlockEvidence {
    prose_score: f64,
    table_score: f64,
    code_score: f64,
    toc_score: f64,
}

impl BlockEvidence {
    fn rejects_table_candidate(self) -> bool {
        (self.prose_score >= 0.58 && self.prose_score >= self.table_score + 0.12)
            || (self.code_score >= 0.65 && self.code_score >= self.table_score)
            || (self.toc_score >= 0.72 && self.table_score < 0.78)
    }
}

#[derive(Clone)]
struct GapCellSegment {
    start: usize,
    text: String,
}

struct PreparedDocumentRecords {
    transformed: StructuredDocumentRecord,
    body_sizes: Vec<f64>,
    taken_from_blocks: Vec<oximd_core::LeftOutLine>,
    page_images: Vec<PageSignals>,
    exported_images: Vec<Vec<ExportedImage>>,
    source_pages: Vec<Vec<text_coverage::SourceText>>,
}

struct CompiledDocumentOutputs {
    markdown: String,
    text_by_page: Option<String>,
    sidecars: Sidecars,
    audit: DocumentAudit,
}

struct StructuredCompileRequest<'a> {
    pages: &'a [StructuredPageRecord],
    page_body_sizes: &'a [f64],
    options: &'a Options,
    plan: &'a DocumentPlan,
    assembly: &'a PageAssembly<'a>,
    audit: DocumentAudit,
}

#[derive(Default)]
struct Sidecars {
    json: Option<String>,
    chunks: Option<String>,
}

fn export_sidecars(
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

fn write_files(
    request: &ConvertRequest,
    markdown: &str,
    sidecars: Sidecars,
    audit: &DocumentAudit,
) -> Result<(), Error> {
    let ConvertRequest { paths, options, .. } = request;
    if let Some(path) = paths.output_audit.as_ref().filter(|_| options.export_audit) {
        let json = serde_json::to_string_pretty(audit).map_err(|err| err.to_string())?;
        fs::write(path, json)?;
    }
    if options.strict_quality
        && let Some(error) = strict_quality_error(audit, options.ocr_mode)
    {
        return Err(error.into());
    }
    fs::write(&paths.output_md, markdown)?;
    for (path, text) in [
        (&paths.output_json, sidecars.json),
        (&paths.output_chunks, sidecars.chunks),
    ] {
        if let (Some(path), Some(text)) = (path, text) {
            fs::write(path, text)?;
        }
    }
    Ok(())
}

fn write_markup_outputs(
    mut source: crate::extraction::MarkupDocument,
    request: &ConvertRequest,
) -> Result<String, Error> {
    let options = &request.options;
    for chapter in &mut source.chapters {
        clean_markup_prose(chapter);
    }
    let markdown = source.markdown(options.tidies_the_text(), options.mark_pages);
    let needs_the_structure = options.export_json
        || options.export_chunks
        || options.export_audit
        || options.strict_quality;
    if !needs_the_structure {
        fs::write(&request.paths.output_md, &markdown)?;
        return Ok(markdown);
    }
    let document = markup_structure::structured_document(source, options);
    let sidecars = export_sidecars(&document, options)?;
    write_files(request, &markdown, sidecars, &document.metadata.audit)?;
    Ok(markdown)
}

pub fn convert_path(request: &ConvertRequest) -> Result<String, Error> {
    let options = &request.options;
    let built_in = crate::extraction::ocr::OcrOptions::of(options).built_in_reader_will_do();
    let read_glyphs = options.ocr_mode.reads_pictures() && built_in;
    let input = request.input_pdf.as_str();
    let output = request.paths.output_md.as_str();
    if oximd_document::is_picture(Path::new(input)) {
        return convert_picture(request);
    }
    if crate::extraction::office::file_looks_like_office(input) {
        let source =
            crate::extraction::office::extract_office(input, output, options.export_images)?;
        return write_markup_outputs(source, request);
    }
    if crate::extraction::epub::file_looks_like_epub(input) {
        let source = crate::extraction::epub::extract_epub(
            input,
            output,
            options.export_images,
            read_glyphs,
        )?;
        return write_markup_outputs(source, request);
    }
    if crate::extraction::html::file_looks_like_html(input) {
        let source = crate::extraction::html::extract_html(
            input,
            output,
            options.export_images,
            read_glyphs,
            !options.tidies_the_text(),
        )?;
        return write_markup_outputs(source, request);
    }
    match options.ocr_mode {
        OcrMode::Off => compile_without_ocr(request),
        OcrMode::Auto | OcrMode::Pictures => compile_with_ocr_where_text_is_missing(request),
        OcrMode::Force => compile_with_ocr_on_every_page(request),
    }
}

fn convert_picture(request: &ConvertRequest) -> Result<String, Error> {
    let folder = create_temp_dir()?;
    let picture = Path::new(&request.input_pdf);
    let name = picture.file_name().unwrap_or_default();
    let sheet = folder.path().join(name).with_extension("pdf");
    oximd_document::save_picture_as_pdf(picture, &sheet)?;
    let mut request = request.clone();
    request.input_pdf = sheet.to_string_lossy().into_owned();
    request.options.ocr_mode = OcrMode::Force;
    compile_with_ocr_on_every_page(&request)
}

pub fn read_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<String, Error> {
    let folder = create_temp_dir()?;
    let output = folder.path().join("read.md");
    let options = Options {
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        ..options.clone()
    };
    convert_path(&crate::conversion_request(
        input_pdf,
        &output.to_string_lossy(),
        pdf_password,
        options,
    ))
}

fn create_temp_dir() -> Result<TempDir, Error> {
    Ok(tempfile::Builder::new().prefix("oximd_").tempdir()?)
}

fn extract_native_document_from_pdf_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<NativeDocument, Error> {
    let phase = Instant::now();
    let mut document = oximd_document::extract_native_document(input_pdf, pdf_password)?;
    log_phase_timing("extract.native_pages", phase);
    document.pages = document
        .pages
        .into_iter()
        .map(reorder_structured_page_for_reading)
        .collect();
    if options.keep_headers_footers {
        return Ok(document);
    }
    page_furniture::mark_repeated_page_furniture(&mut document.pages);
    if !options.is_fast() {
        let phase = Instant::now();
        seen_edges::mark_edges_seen_on_pages(
            input_pdf,
            pdf_password,
            &mut document.pages,
            &document.page_signals,
        );
        log_phase_timing("extract.seen_edges", phase);
    }
    Ok(document)
}

fn read_document(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<NativeDocument, Error> {
    let mut document = extract_native_document_from_pdf_path(input_pdf, pdf_password, options)?;
    if matches!(options.ocr_mode, OcrMode::Auto | OcrMode::Pictures)
        && crate::extraction::ocr::OcrOptions::of(options).built_in_reader_will_do()
    {
        image_ocr::recover_unmapped_runs(
            &mut document.pages,
            &mut document.page_signals,
            input_pdf,
            pdf_password,
        );
    }
    for (page, signal) in document.pages.iter_mut().zip(&mut document.page_signals) {
        figures::identify(page, signal);
    }
    let drawings = Drawings::find(&document.pages, &document.page_signals);
    drawings.keep_labels_out_of_titles(&mut document.pages);
    if options.export_images {
        drawings.cut_from_pages(&mut document.page_signals);
    }
    Ok(document)
}

fn check_lines_in_step(pages: &[StructuredPageRecord], stage: &str) {
    if cfg!(debug_assertions)
        && let Some(block) = pages.iter().flatten().find(|block| !block.lines_in_step())
    {
        let joined = block.raw_lines.join("\n");
        let at = block
            .text
            .char_indices()
            .zip(joined.chars())
            .find(|((_, a), b)| a != b)
            .map_or(block.text.len().min(joined.len()), |((at, _), _)| at);
        let around = |text: &str| -> String {
            text.chars()
                .skip(
                    text[..at.min(text.len())]
                        .chars()
                        .count()
                        .saturating_sub(20),
                )
                .take(60)
                .collect()
        };
        let line = block
            .raw_lines
            .iter()
            .zip(&block.lines)
            .find(|(raw, line)| raw.trim() != line.text.trim() || line.text.contains('\n'));
        panic!(
            "{stage} left a block's text out of step with its lines: text {:?} vs joined raw lines {:?}; first raw line unlike its line {:?}",
            around(&block.text),
            around(&joined),
            line.map(|(raw, line)| (raw, &line.text))
        );
    }
}

fn prepare_document_records(
    mut extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &Options,
) -> Result<PreparedDocumentRecords, Error> {
    let phase = Instant::now();
    margin_notes::set_margin_notes_apart(extracted.as_mut_slice());
    let mut extracted_records: StructuredDocumentRecord = extracted
        .into_iter()
        .map(reorder_structured_page_for_reading)
        .collect();
    for page in &mut extracted_records {
        footnote_links::reattach_note_labels(page);
    }
    page_furniture::settle_page_edges(&mut extracted_records, !options.keep_headers_footers);
    log_phase_timing("prepare.reading_order", phase);
    check_lines_in_step(&extracted_records, "reading order and page edges");
    let source_pages: Vec<Vec<text_coverage::SourceText>> = extracted_records
        .iter()
        .map(|page| page.iter().map(text_coverage::SourceText::of).collect())
        .collect();
    let phase = Instant::now();
    broken_items::join_lone_bullets(&mut extracted_records);
    let mut transformed = reorder_structured_document_for_reading(extracted_records);
    let rejoined = broken_items::rejoin_items_drawn_in_pieces(&mut transformed);
    let listed = chapter_lists::list_chapters_named_in_a_row(&mut transformed);
    transformed = apply_basic_table_heuristics(transformed);
    log_phase_timing("prepare.tables", phase);
    check_lines_in_step(&transformed, "table heuristics");
    let phase = Instant::now();
    let before_math = transformed.iter().map(Vec::len).sum::<usize>();
    transformed = annotate_math_document_records(transformed);
    let equations_joined = transformed.iter().map(Vec::len).sum::<usize>() != before_math;
    if rejoined > 0 || listed > 0 || equations_joined {
        transformed = reorder_structured_document_for_reading(transformed);
    }
    transformed = assemble_document_page_fragments(transformed);
    transformed = annotate_pre_repair_semantic_roles(transformed);
    listings::rejoin_listings_split_at_blank_lines(transformed.as_mut_slice());
    private_glyphs::decode_private_use_glyphs(transformed.as_mut_slice());
    demote_mirrored_diagram_table_blocks(transformed.as_mut_slice());
    if !options.keep_headers_footers {
        page_furniture::mark_standalone_page_number_blocks(transformed.as_mut_slice());
    }
    let taken_from_blocks = page_furniture::leave_out_detached_scripts(&mut transformed);
    transformed = reorder_structured_document_for_reading(transformed);
    transformed = paragraphs::settle_paragraphs(transformed);
    math::rejoin_broken_formulas(&mut transformed);
    check_lines_in_step(&transformed, "math, page numbers and paragraphs");
    dehyphenation::join_line_end_hyphens(transformed.as_mut_slice());
    dehyphenation::join_line_end_code_splits(transformed.as_mut_slice());
    letter_spacing::close_up_letter_spaced_words(transformed.as_mut_slice());
    log_phase_timing("prepare.math_fragments_roles", phase);
    transformed.iter_mut().for_each(|page| mark_tables(page));
    check_lines_in_step(&transformed, "line repairs and table metadata");
    let body_sizes = estimate_body_sizes_from_structured_document_records(transformed.as_slice());
    Ok(PreparedDocumentRecords {
        transformed,
        body_sizes,
        taken_from_blocks,
        page_images: Vec::new(),
        exported_images: Vec::new(),
        source_pages,
    })
}

thread_local! {
    static RECORDED_PHASES: RefCell<Option<Vec<PhaseTiming>>> = const { RefCell::new(None) };
}

fn log_phase_timing(name: &'static str, started: Instant) {
    let millis = started.elapsed().as_millis();
    if oximd_core::phase_timings_are_shown() {
        eprintln!("[oximd-timing] {name}: {millis} ms");
    }
    RECORDED_PHASES.with_borrow_mut(|phases| {
        if let Some(phases) = phases {
            phases.push(PhaseTiming { name, millis });
        }
    });
}

fn compile_prepared_document_outputs(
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
    ocr_routing::mark_ocr_listings(&mut prepared.page_images, &plan);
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

fn compile_document_outputs(
    document: NativeDocument,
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

pub fn audit_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<DocumentAudit, Error> {
    let mut document = read_document(input_pdf, pdf_password, options)?;
    figures::settle_labels(&mut document.pages, &document.page_signals, &[]);
    Ok(compile_document_outputs(document, Vec::new(), options)?.audit)
}

pub fn time_conversion_phases(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<Vec<PhaseTiming>, Error> {
    RECORDED_PHASES.set(Some(Vec::new()));
    let compiled = read_document(input_pdf, pdf_password, options)
        .and_then(|document| compile_document_outputs(document, Vec::new(), options));
    let phases = RECORDED_PHASES.take().unwrap_or_default();
    compiled.map(|_| phases)
}

fn compile_without_ocr(request: &ConvertRequest) -> Result<String, Error> {
    let ConvertRequest {
        input_pdf,
        pdf_password,
        options,
        ..
    } = request;
    let mut document = read_document(input_pdf, pdf_password.as_deref(), options)?;
    let exported_images = export_page_images(request, &document.page_signals)?;
    figures::settle_labels(
        &mut document.pages,
        &document.page_signals,
        &exported_images,
    );
    let outputs = compile_document_outputs(document, exported_images, options)?;
    write_outputs(request, outputs)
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

fn write_outputs(
    request: &ConvertRequest,
    outputs: CompiledDocumentOutputs,
) -> Result<String, Error> {
    let CompiledDocumentOutputs {
        markdown,
        text_by_page,
        sidecars,
        audit,
    } = outputs;
    let markdown = put_notices_on_top(markdown, &audit, request.options.ocr_mode);
    write_files(request, &markdown, sidecars, &audit)?;
    if let (Some(path), Some(text)) = (&request.paths.output_compare, text_by_page) {
        fs::write(path, compare_page::html(request, &text, &audit)?)?;
    }
    Ok(markdown)
}

fn export_page_images(
    request: &ConvertRequest,
    page_signals: &[PageSignals],
) -> Result<Vec<Vec<ExportedImage>>, Error> {
    if !request.options.export_images {
        return Ok(Vec::new());
    }
    export_pdf_images(
        &request.input_pdf,
        request.pdf_password.as_deref(),
        &request.paths.output_md,
        page_signals,
    )
}

#[cfg(test)]
mod tests;
