use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oximd_core::{
    BlockKind, ConvertPaths, ConvertRequest, DocumentAudit, DocumentRoutingProfileOut,
    LayoutInspectBlock, LayoutInspectDocument, LayoutInspectMetadata, LayoutInspectPage, PageAudit,
    PageRoutingKindOut, PageRoutingProfileOut, PdfAnalysis, ReadRequest, StructuredBlockRecord,
    StructuredDocumentRecord, StructuredLineRecord, StructuredPageRecord, StructuredSpanRecord,
    TextSpacingAudit,
};
use oximd_core::{Error, path_operand, run_bounded, starts_with_list_marker, trim_closing_marks};
use oximd_document::{ExportedImage, NativeDocument, detect_math_signal, export_pdf_images};
use oximd_layout::{LayoutSpan, XYCutStrategy};
use oximd_markdown::{FinalizeMarkdownOptions, finalize_markdown_output_with_options};
use oximd_markdown::{NUMBERED_PREFIX_RE, STRUCT_ISBN_RE, STRUCT_PRICE_RE, STRUCT_URLISH_RE};
use oximd_structured::{ChunkOptions, build_chunks, export_document_json};
use oximd_transform::{TransformOptions, TransformedDocument, transform_owned};
use rayon::prelude::*;
use regex::Regex;

use self::audit::has_blocking_ocr_need;
use self::audit::{
    attach_table_honesty_audit, build_document_audit_records_with_images,
    serialize_document_audit_json,
};
use self::block_semantics::*;
use self::document_routing::{
    block_looks_like_code_for_routing, classify_document_routing_records,
    classify_page_routing_records,
};
use self::markdown_finalization::*;
use self::math::{annotate_math_document_records, contains_explicit_latex, math_density};
use self::ocr_routing::compile_pdf_document_outputs_with_ocr_backend_from_path_to_files;
use self::page_furniture::looks_page_edge_marker_block;
use self::quality_notice::{
    prepend_extraction_quality_notice, strict_embed_error, strict_quality_error,
};
use self::reading_order::*;
use self::structural_toc::*;
use self::structured_output::{
    DocumentPlan, HeadingRules, PageAssembly, compile_structured_document_records,
    estimate_body_sizes_from_structured_document_records, finish_document_audit,
    render_planned_markdown, structured_plan_from_records_with_flags,
};
use self::table_processing::*;
use self::text_normalization::{
    repair_bare_apostrophe_suffixes, repair_spaced_apostrophe_suffixes,
    should_repair_bare_apostrophe_suffix,
};
use crate::{BenchmarkDocumentPhaseProfile, BenchmarkPhaseTiming};

const PDFTOTEXT_TIMEOUT: Duration = Duration::from_secs(300);
#[cfg(test)]
use oximd_markdown::finalize_markdown_output;

mod audit;
mod block_semantics;
mod broken_items;
mod bylines;
mod chapter_lists;
mod dehyphenation;
mod document_routing;
mod figures;
mod footnote_links;
mod image_ocr;
mod letter_spacing;
mod listings;
mod margin_notes;
mod markdown_finalization;
mod markup_structure;
mod math;
mod navigation_pages;
mod ocr_routing;
mod outline_hierarchy;
mod page_furniture;
mod page_router;
mod private_glyphs;
mod quality_notice;
mod reading_order;
mod seen_edges;
mod structural_toc;
mod structured_output;
mod table_processing;
mod tagged_roles;
mod text_coverage;
mod text_frame;
mod text_normalization;
mod text_spacing_audit;
pub(crate) use self::audit::normalize_document_audit_confidence;
pub(crate) use self::block_semantics::benchmark_classify_block;
pub(crate) use self::document_routing::page_routing_from_document_audit;
#[cfg(test)]
use self::math::is_explicit_math_line;
#[cfg(test)]
use self::quality_notice::extraction_quality_notice_signals;
#[cfg(test)]
use self::structured_output::{
    PlannedBlock, build_document_outline_from_structured_pages,
    build_structured_block_output_records,
};
pub(crate) use self::text_normalization::squeeze_spaces;
pub(crate) use table_processing::{benchmark_apply_basic_table_heuristics, median_size};

static MULTI_NUMBERED_HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(\d+(?:\.\d+){1,5})\.?|(\d+)[\.\:\)])\s+\S").unwrap());

static STRUCT_DATE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\s+\d{1,2},?\s+\d{4}|\d{4}-\d{2}-\d{2})$",
    )
    .unwrap()
});

static STRUCT_COPYRIGHT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:copyright|all rights reserved|printed in(?: the)? [a-z ]+)\b").unwrap()
});

static STRUCT_CAPTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^(?i:fig(?:ure)?\.?|table|listing|example|algorithm|diagram|code)\s+[A-Za-z]?\d+(?:[\.-]\d+)*[A-Za-z]?(?:\s*[:\.-]\s+.+|\s+[\p{Lu}\p{N}\p{Pi}\p{Ps}"'].*)"#,
    )
    .unwrap()
});

static STRUCT_FOOTNOTE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\[\d{1,3}\]|\d{1,3}[\.\)]?|[*†‡])\s+\S+").unwrap());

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
    Prose,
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

#[derive(Clone, Copy)]
struct ConvertPathsBorrowed<'a> {
    output_md: &'a str,
    output_json: Option<&'a str>,
    output_chunks: Option<&'a str>,
    output_audit: Option<&'a str>,
}

struct PreparedDocumentRecords {
    transformed: StructuredDocumentRecord,
    body_sizes: Vec<f64>,
    header: Option<String>,
    footer: Option<String>,
    prose_column_demotions: usize,
    large_document_scale: bool,
    page_images: Vec<oximd_core::PageSignals>,
    exported_images: Vec<Vec<ExportedImage>>,
    source_pages: Vec<Vec<String>>,
}

struct CompiledDocumentOutputs {
    markdown: String,
    json_text: Option<String>,
    chunks_text: Option<String>,
    audit_text: Option<String>,
    audit: Option<DocumentAudit>,
}

struct StructuredCompileRequest<'a> {
    pages: &'a [StructuredPageRecord],
    page_body_sizes: &'a [f64],
    header: Option<&'a str>,
    footer: Option<&'a str>,
    options: &'a oximd_core::Options,
    routing_profile: DocumentRoutingProfileOut,
    page_routing: Vec<PageRoutingProfileOut>,
    plan: &'a DocumentPlan,
    assembly: &'a PageAssembly<'a>,
    audit: DocumentAudit,
}

struct Sidecars {
    json: Option<String>,
    chunks: Option<String>,
}

fn export_sidecars(
    document: &oximd_core::StructuredDocumentOut,
    options: &oximd_core::Options,
) -> Result<Sidecars, Error> {
    let chunks = if options.export_chunks || options.strict_embed {
        let chunks = build_chunks(
            document,
            &ChunkOptions {
                max_chars: options.chunk_max_chars,
                max_tokens: options.chunk_max_tokens,
                rag: options.ai_rag,
                merge_peers: options.chunk_merge_peers,
            },
        );
        if let Some(error) = strict_embed_error(chunks.embed_gate(), options) {
            return Err(error.into());
        }
        options
            .export_chunks
            .then(|| serde_json::to_string(&chunks))
            .transpose()
            .map_err(|err| err.to_string())?
    } else {
        None
    };
    let json = options
        .export_json
        .then(|| export_document_json(document))
        .transpose()
        .map_err(|err| err.to_string())?;
    Ok(Sidecars { json, chunks })
}

fn write_markup_outputs(
    mut source: crate::extraction::MarkupDocument,
    request: &ConvertRequest,
) -> Result<String, Error> {
    let options = &request.options;
    for chapter in &mut source.chapters {
        clean_markup_prose(chapter);
    }
    let mut markdown = source.markdown_with_spacing(compact_markdown(&options.content_mode));
    if !should_compile_sidecar_analysis(options)
        && !options.strict_quality
        && !options.quality_notice
    {
        fs::write(&request.paths.output_md, &markdown)?;
        return Ok(markdown);
    }
    let missing = source.incomplete_notice();
    let document = markup_structure::structured_document_from_blocks(
        source.chapters.into_iter().flatten(),
        missing,
        options,
    );
    let audit = document.metadata.audit.as_ref();
    if let Some((path, audit)) = request
        .paths
        .output_audit
        .as_deref()
        .filter(|_| options.export_audit)
        .zip(audit)
    {
        fs::write(path, serialize_document_audit_json(audit)?)?;
    }
    if let Some(error) = strict_quality_error(audit, options) {
        return Err(error.into());
    }
    if let Some(audit) = audit.filter(|_| options.quality_notice) {
        let mut notice = String::new();
        for warning in audit
            .warnings
            .iter()
            .filter(|w| w.code != oximd_core::EPUB_MISSING_CHAPTER)
        {
            if notice.is_empty() {
                notice.push_str("> [!WARNING]\n");
            }
            notice.push_str(&format!("> {}\n", warning.message));
        }
        if !notice.is_empty() {
            notice.push('\n');
            markdown.insert_str(0, &notice);
        }
    }
    let Sidecars { json, chunks } = export_sidecars(&document, options)?;
    fs::write(&request.paths.output_md, &markdown)?;
    if let (Some(path), Some(json)) = (&request.paths.output_json, json) {
        fs::write(path, json)?;
    }
    if let (Some(path), Some(chunks)) = (&request.paths.output_chunks, chunks) {
        fs::write(path, chunks)?;
    }
    Ok(markdown)
}

pub fn convert_path(request: &ConvertRequest) -> Result<String, Error> {
    let options = &request.options;
    let paths = ConvertPathsBorrowed {
        output_md: &request.paths.output_md,
        output_json: request
            .paths
            .output_json
            .as_deref()
            .filter(|_| options.export_json),
        output_chunks: request
            .paths
            .output_chunks
            .as_deref()
            .filter(|_| options.export_chunks),
        output_audit: request
            .paths
            .output_audit
            .as_deref()
            .filter(|_| options.export_audit),
    };
    for output in [
        Some(paths.output_md),
        paths.output_json,
        paths.output_chunks,
        paths.output_audit,
    ]
    .into_iter()
    .flatten()
    {
        crate::check_output_path(Path::new(&request.input_pdf), Path::new(output))?;
    }
    let ocr_mode = request.options.ocr_mode.to_ascii_lowercase();
    let built_in =
        crate::extraction::ocr::OcrOptions::of(&request.options).built_in_reader_will_do();
    if ocr_mode == "glyphs" && !built_in {
        return Err("Glyph OCR requires the built-in reader.".into());
    }
    let read_glyphs = || matches!(ocr_mode.as_str(), "glyphs" | "auto" | "force") && built_in;
    if crate::extraction::epub::file_looks_like_epub(request.input_pdf.as_str()) {
        let source = crate::extraction::epub::extract_epub(
            request.input_pdf.as_str(),
            request.paths.output_md.as_str(),
            request.options.export_images,
            read_glyphs(),
        )?;
        return write_markup_outputs(source, request);
    }

    if crate::extraction::html::file_looks_like_html(request.input_pdf.as_str()) {
        let source = crate::extraction::html::extract_html(
            request.input_pdf.as_str(),
            request.paths.output_md.as_str(),
            request.options.export_images,
            read_glyphs(),
            request.options.content_mode == "preserve",
        )?;
        return write_markup_outputs(source, request);
    }

    if matches!(ocr_mode.as_str(), "off" | "glyphs") {
        return compile_pdf_document_outputs_from_path_to_files(
            request.input_pdf.as_str(),
            request.pdf_password.as_deref(),
            paths,
            &request.options,
        );
    }

    compile_pdf_document_outputs_with_ocr_backend_from_path_to_files(
        request.input_pdf.as_str(),
        request.pdf_password.as_deref(),
        paths,
        &request.options,
    )
}

pub fn read_path(request: &ReadRequest) -> Result<String, Error> {
    let temp_dir = create_temp_dir("oximd_read")?;
    let output_md = temp_dir.join("read.md");
    let output_json = if request.options.export_json {
        Some(temp_dir.join("read.structured.json"))
    } else {
        None
    };
    let output_chunks = if request.options.export_chunks {
        Some(temp_dir.join("read.chunks.json"))
    } else {
        None
    };
    let output_audit = if request.options.export_audit {
        Some(temp_dir.join("read.audit.json"))
    } else {
        None
    };
    let convert_request = ConvertRequest {
        input_pdf: request.input_pdf.clone(),
        pdf_password: request.pdf_password.clone(),
        paths: ConvertPaths {
            output_md: output_md.to_string_lossy().into_owned(),
            output_json: output_json
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            output_chunks: output_chunks
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            output_audit: output_audit
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
        },
        options: oximd_core::Options {
            export_images: false,
            ..request.options.clone()
        },
    };
    let result = convert_path(&convert_request);
    let _ = fs::remove_dir_all(&temp_dir);
    result
}

fn is_fast_profile(options: &oximd_core::Options) -> bool {
    options.profile == "fast"
}

fn should_remove_repeating_edges(options: &oximd_core::Options) -> bool {
    options.content_mode != "preserve"
        && options.remove_headers_footers
        && !is_fast_profile(options)
}

fn should_compile_sidecar_analysis(options: &oximd_core::Options) -> bool {
    options.export_json || options.export_chunks || options.export_audit || options.strict_embed
}

fn default_probe_pages(options: &oximd_core::Options) -> usize {
    if is_fast_profile(options) { 1 } else { 3 }
}

fn create_temp_dir(prefix: &str) -> Result<PathBuf, Error> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    loop {
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("{prefix}_{}_{nonce}_{serial}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
}

fn extract_native_document_with_text_fallback(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
) -> Result<NativeDocument, Error> {
    let limit = if options.preview_only { 3 } else { usize::MAX };
    match extract_native_document_from_pdf_path(input_pdf, pdf_password, options) {
        Ok(mut document) => {
            if matches!(options.ocr_mode.as_str(), "auto" | "glyphs")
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
            Ok(document)
        }
        Err(Error::UnsupportedEncryption) => {
            extract_pdftotext_document_bundle(input_pdf, pdf_password, limit)
                .map(|pages| NativeDocument {
                    pages,
                    page_signals: Vec::new(),
                    outline: Vec::new(),
                    struct_tree_used: false,
                })
                .map_err(|_| Error::UnsupportedEncryption)
        }
        result => result,
    }
}

fn extract_pdftotext_document_bundle(
    input_pdf: &str,
    pdf_password: Option<&str>,
    limit: usize,
) -> Result<Vec<Vec<StructuredBlockRecord>>, Error> {
    let mut command = Command::new("pdftotext");
    command.arg("-layout");
    if let Some(password) = pdf_password.filter(|value| !value.is_empty()) {
        command.arg("-upw").arg(password);
    }
    command.arg(path_operand(input_pdf)).arg("-");
    let output = run_bounded(&mut command, PDFTOTEXT_TIMEOUT)
        .map_err(|err| Error::launching("pdftotext", err))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = if stderr.trim().is_empty() {
            format!("pdftotext exited with status {}", output.status)
        } else {
            stderr.trim().to_string()
        };
        return Err(Error::Conversion(detail));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut pieces: Vec<&str> = text.split('\u{000c}').collect();
    if pieces.last().is_some_and(|piece| piece.trim().is_empty()) {
        pieces.pop();
    }
    let pages = pieces
        .into_iter()
        .take(limit)
        .map(pdftotext_page_to_structured_blocks)
        .collect::<Vec<_>>();
    if pages.iter().all(Vec::is_empty) {
        return Err("pdftotext produced no extractable text".into());
    }
    Ok(pages)
}

fn pdftotext_page_to_structured_blocks(page_text: &str) -> Vec<StructuredBlockRecord> {
    page_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .enumerate()
        .map(|(index, line)| StructuredBlockRecord {
            index,
            text: line.to_string(),
            raw_lines: vec![line.to_string()],
            line_sizes: vec![10.0],
            lines: vec![StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            ..Default::default()
        })
        .collect()
}

fn check_lines_in_step(pages: &[StructuredPageRecord], stage: &str) {
    if cfg!(debug_assertions) {
        if let Some(block) = pages.iter().flatten().find(|block| !block.lines_in_step()) {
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
}

fn prepare_document_records(
    mut extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &oximd_core::Options,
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
    page_furniture::settle_page_edges(&mut extracted_records, options.remove_headers_footers);
    log_phase_timing("prepare.reading_order", phase);
    check_lines_in_step(&extracted_records, "reading order and page edges");
    let large_document = oximd_core::is_large_document(extracted_records.len());
    let source_pages: Vec<Vec<String>> = extracted_records
        .iter()
        .map(|page| page.iter().map(|block| block.text.clone()).collect())
        .collect();
    let phase = Instant::now();
    let TransformedDocument {
        pages: mut transformed,
        header,
        footer,
    } = transform_owned(
        extracted_records,
        &TransformOptions {
            wide_edge_bands: options.content_mode == "llm",
            remove_running_edges: should_remove_repeating_edges(options),
        },
    );
    log_phase_timing("prepare.transform", phase);
    check_lines_in_step(&transformed, "transform");
    let phase = Instant::now();
    transformed = reorder_structured_document_for_reading(transformed);
    let rejoined = broken_items::rejoin_items_drawn_in_pieces(&mut transformed);
    let listed = chapter_lists::list_chapters_named_in_a_row(&mut transformed);
    transformed = apply_basic_table_heuristics(transformed);
    log_phase_timing("prepare.tables", phase);
    check_lines_in_step(&transformed, "table heuristics");
    let phase = Instant::now();
    let before_math = transformed.iter().map(Vec::len).sum::<usize>();
    transformed = annotate_math_document_records(transformed);
    if rejoined > 0 || listed > 0 || transformed.iter().map(Vec::len).sum::<usize>() != before_math
    {
        transformed = reorder_structured_document_for_reading(transformed);
    }
    transformed = assemble_document_page_fragments(transformed);
    transformed = annotate_pre_repair_semantic_roles(transformed);
    listings::rejoin_listings_split_at_blank_lines(transformed.as_mut_slice());
    private_glyphs::decode_private_use_glyphs(transformed.as_mut_slice());
    dehyphenation::join_line_end_hyphens(transformed.as_mut_slice());
    dehyphenation::join_line_end_code_splits(transformed.as_mut_slice());
    letter_spacing::close_up_letter_spaced_words(transformed.as_mut_slice());
    log_phase_timing("prepare.math_fragments_roles", phase);
    check_lines_in_step(&transformed, "math, fragments and line repairs");
    let mut prose_column_demotions = 0;
    prose_column_demotions += demote_mirrored_diagram_table_blocks(transformed.as_mut_slice());
    if options.remove_headers_footers {
        page_furniture::mark_standalone_page_number_blocks(transformed.as_mut_slice());
    }
    normalize_structural_table_metadata_in_place(transformed.as_mut_slice());
    check_lines_in_step(&transformed, "page numbers and table metadata");
    let body_sizes = estimate_body_sizes_from_structured_document_records(transformed.as_slice());
    Ok(PreparedDocumentRecords {
        transformed,
        body_sizes,
        header,
        footer,
        prose_column_demotions,
        large_document_scale: large_document && !is_fast_profile(options),
        page_images: Vec::new(),
        exported_images: Vec::new(),
        source_pages,
    })
}

fn phase_timings_enabled() -> bool {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("OXIMD_PHASE_TIMINGS").is_some());
    *ENABLED
}

thread_local! {
    static RECORDED_PHASES: RefCell<Option<Vec<BenchmarkPhaseTiming>>> = const { RefCell::new(None) };
}

fn log_phase_timing(name: &'static str, started: Instant) {
    let millis = started.elapsed().as_millis();
    if phase_timings_enabled() {
        eprintln!("[oximd-timing] {name}: {millis} ms");
    }
    RECORDED_PHASES.with_borrow_mut(|phases| {
        if let Some(phases) = phases {
            phases.push(BenchmarkPhaseTiming { name, millis });
        }
    });
}

fn compile_prepared_document_outputs(
    mut prepared: PreparedDocumentRecords,
    options: &oximd_core::Options,
    include_structured: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
    struct_tree_used: bool,
    coarse_analysis: Option<&PdfAnalysis>,
) -> Result<CompiledDocumentOutputs, Error> {
    let large_document_scale = prepared.large_document_scale;
    let mut prose_column_demotions = prepared.prose_column_demotions;
    let needs_structure = include_structured
        && (options.export_json || options.export_chunks || options.strict_embed);
    let routing_profile = needs_structure.then(|| {
        let phase = Instant::now();
        let routing = classify_document_routing_records(
            &prepared.transformed,
            &prepared.body_sizes,
            HeadingRules::of(options),
        );
        log_phase_timing("compile.routing", phase);
        routing
    });
    let phase = Instant::now();
    letter_spacing::rejoin_scanned_scopes(&mut prepared.transformed, &prepared.page_images);
    let omitted = prepare_render_pages(
        &mut prepared.transformed,
        &prepared.page_images,
        pdf_outline,
        should_preserve_book_context_for_content_mode(options.content_mode.as_str()),
    );
    log_phase_timing("compile.pre_render", phase);
    let mut processed = reorder_structured_document_for_reading(prepared.transformed);
    let joined = outline_hierarchy::join_labels_to_outline_titles(&mut processed, pdf_outline);
    let split = outline_hierarchy::split_blocks_at_outline_titles(&mut processed, pdf_outline);
    check_lines_in_step(&processed, "pre-render and outline titles");

    let phase = Instant::now();
    if !large_document_scale {
        if joined > 0 || split > 0 {
            processed = reorder_structured_document_for_reading(processed);
        }
        prose_column_demotions += demote_mirrored_diagram_table_blocks(processed.as_mut_slice());
        normalize_structural_table_metadata_in_place(processed.as_mut_slice());
    }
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
    let (plan, outline_applied) = structured_plan_from_records_with_flags(
        &processed,
        &prepared.body_sizes,
        HeadingRules::of(options),
        pdf_outline,
    );
    ocr_routing::mark_ocr_listings(&mut prepared.page_images, &plan);
    let assembly = PageAssembly::new(
        &processed,
        &plan,
        options.insert_page_breaks,
        &prepared.exported_images,
    );
    let markdown = render_planned_markdown(&processed, &plan, &assembly);
    log_phase_timing("compile.render_markdown", phase);
    let markdown = finalize_pdf_markdown(&markdown, options, large_document_scale);
    let phase = Instant::now();
    let mut navigation = Vec::with_capacity(omitted.len());
    for (index, page) in omitted {
        navigation.push(index);
        processed[index] = page;
    }
    let mut audit = build_document_audit_records_with_images(
        processed.as_slice(),
        prepared.body_sizes.as_slice(),
        coarse_analysis,
        prepared.page_images.as_slice(),
    );
    for &index in &navigation {
        processed[index] = Vec::new();
        audit.pages[index].warnings.push(audit::audit_warning(
            "navigation_omitted",
            oximd_core::AuditSeverity::Info,
            "Contents or index page omitted in llm mode; use --content-mode smart to retain it.",
            Some(index + 1),
        ));
    }
    attach_table_honesty_audit(
        &mut audit,
        processed.as_slice(),
        prose_column_demotions,
        large_document_scale,
        Some(markdown.as_str()),
    );
    audit.struct_tree_used = struct_tree_used;
    let furniture: Vec<&str> = [prepared.header.as_deref(), prepared.footer.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if let Some(coverage) = text_coverage::measure_text_coverage(
        prepared.source_pages.as_slice(),
        &navigation,
        furniture.as_slice(),
        markdown.as_str(),
    ) {
        text_coverage::apply_text_coverage(&mut audit, coverage);
    }
    finish_document_audit(&mut audit, &plan, outline_applied, &options.ocr_mode);
    log_phase_timing("compile.audit", phase);
    let audit_text = if include_structured && options.export_audit {
        Some(serialize_document_audit_json(&audit)?)
    } else {
        None
    };
    let Some(routing_profile) = routing_profile else {
        return Ok(CompiledDocumentOutputs {
            markdown,
            json_text: None,
            chunks_text: None,
            audit_text,
            audit: Some(audit),
        });
    };
    let page_routing = classify_page_routing_records(processed.as_slice(), Some(&audit));
    let artifacts = compile_structured_document_records(StructuredCompileRequest {
        pages: processed.as_slice(),
        assembly: &assembly,
        page_body_sizes: prepared.body_sizes.as_slice(),
        header: prepared.header.as_deref(),
        footer: prepared.footer.as_deref(),
        options,
        routing_profile,
        page_routing,
        plan: &plan,
        audit: audit.clone(),
    })?;
    let Sidecars {
        json: json_text,
        chunks: chunks_text,
    } = export_sidecars(&artifacts.document, options)?;
    Ok(CompiledDocumentOutputs {
        markdown,
        json_text,
        chunks_text,
        audit_text,
        audit: Some(audit),
    })
}

fn compile_extracted_document_outputs_for_request(
    extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &oximd_core::Options,
    include_structured: bool,
) -> Result<CompiledDocumentOutputs, Error> {
    let prepared = prepare_document_records(extracted, options)?;
    compile_prepared_document_outputs(prepared, options, include_structured, &[], false, None)
}

fn compile_extracted_document_outputs_for_request_with_outline(
    extracted: Vec<Vec<StructuredBlockRecord>>,
    page_images: Vec<oximd_core::PageSignals>,
    exported_images: Vec<Vec<ExportedImage>>,
    options: &oximd_core::Options,
    include_structured: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
    struct_tree_used: bool,
) -> Result<CompiledDocumentOutputs, Error> {
    let mut prepared = prepare_document_records(extracted, options)?;
    prepared.page_images = page_images;
    prepared.exported_images = exported_images;
    compile_prepared_document_outputs(
        prepared,
        options,
        include_structured,
        pdf_outline,
        struct_tree_used,
        None,
    )
}

pub fn compile_extracted_document_outputs(
    extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &oximd_core::Options,
) -> Result<(String, String, String), Error> {
    let outputs = compile_extracted_document_outputs_for_request(extracted, options, true)?;
    Ok((
        outputs.markdown,
        outputs.json_text.unwrap_or_default(),
        outputs.chunks_text.unwrap_or_default(),
    ))
}

pub fn audit_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
    coarse_analysis: Option<&PdfAnalysis>,
) -> Result<DocumentAudit, Error> {
    let document = extract_native_document_from_pdf_path(input_pdf, pdf_password, options)?;
    let mut prepared = prepare_document_records(document.pages, options)?;
    prepared.page_images = document.page_signals;
    let outputs = compile_prepared_document_outputs(
        prepared,
        options,
        false,
        document.outline.as_slice(),
        document.struct_tree_used,
        coarse_analysis,
    )?;
    outputs
        .audit
        .ok_or_else(|| Error::from("audit was not compiled".to_string()))
}

pub fn inspect_layout_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
) -> Result<LayoutInspectDocument, Error> {
    let document = extract_native_document_from_pdf_path(input_pdf, pdf_password, options)?;
    let prepared = prepare_document_records(document.pages, options)?;
    let mut audit = build_document_audit_records_with_images(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        None,
        &document.page_signals,
    );
    let (plan, outline_applied) = structured_plan_from_records_with_flags(
        &prepared.transformed,
        &prepared.body_sizes,
        HeadingRules::of(options),
        &document.outline,
    );
    finish_document_audit(&mut audit, &plan, outline_applied, &options.ocr_mode);
    let routing_profile = classify_document_routing_records(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        HeadingRules::of(options),
    );
    let page_routing = classify_page_routing_records(prepared.transformed.as_slice(), Some(&audit));
    let artifacts = compile_structured_document_records(StructuredCompileRequest {
        pages: prepared.transformed.as_slice(),
        assembly: &PageAssembly::new(
            &prepared.transformed,
            &plan,
            options.insert_page_breaks,
            &[],
        ),
        page_body_sizes: prepared.body_sizes.as_slice(),
        header: prepared.header.as_deref(),
        footer: prepared.footer.as_deref(),
        options,
        routing_profile,
        page_routing: page_routing.clone(),
        plan: &plan,
        audit: audit.clone(),
    })?;

    let pages = artifacts
        .document
        .pages
        .iter()
        .enumerate()
        .map(|(page_index, page)| LayoutInspectPage {
            page: page.page,
            body_size: page.body_size,
            text_chars: page.text.chars().count(),
            block_count: page.blocks.len(),
            audit: audit
                .pages
                .get(page_index)
                .cloned()
                .unwrap_or_else(|| PageAudit {
                    page: page.page,
                    confidence: audit.confidence,
                    text_chars: page.text.chars().count(),
                    text_density: 0.0,
                    alpha_ratio: 0.0,
                    whitespace_ratio: 0.0,
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    suspicious_columns: false,
                    needs_ocr: false,
                    spacing: TextSpacingAudit::default(),
                    classifier: oximd_core::PageClassifierSignals::default(),
                    warnings: Vec::new(),
                    recommendations: Vec::new(),
                }),
            blocks: page
                .blocks
                .iter()
                .map(|block| LayoutInspectBlock {
                    id: block.id.clone(),
                    page: block.page,
                    block: block.block,
                    kind: block.kind,
                    text: block.text.clone(),
                    text_chars: block.text.chars().count(),
                    raw_lines: block.lines.iter().map(|line| line.text.clone()).collect(),
                    line_sizes: block
                        .lines
                        .iter()
                        .flat_map(|line| line.spans.iter().map(|span| span.size))
                        .collect(),
                    lines: block.lines.clone(),
                    heading_level: block.heading_level,
                    heading_line_count: block.heading_line_count,
                    bbox: block.bbox.clone(),
                    table: block.table.clone(),
                    section_path: block.section_path.clone(),
                    section_title: block.section_title.clone(),
                    section_level: block.section_level,
                })
                .collect(),
        })
        .collect();

    Ok(LayoutInspectDocument {
        path: input_pdf.to_string(),
        filename: Path::new(input_pdf)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or(input_pdf)
            .to_string(),
        metadata: LayoutInspectMetadata {
            page_count: artifacts.document.metadata.page_count,
            header: artifacts.document.metadata.header.clone(),
            footer: artifacts.document.metadata.footer.clone(),
            profile: artifacts.document.metadata.profile.clone(),
            ocr_mode: artifacts.document.metadata.ocr_mode.clone(),
            ocr_backend: artifacts.document.metadata.ocr_backend.clone(),
            content_mode: options.content_mode.clone(),
            preview_only: artifacts.document.metadata.preview_only,
            caps_to_headings: options.caps_to_headings,
            remove_headers_footers: options.remove_headers_footers,
            insert_page_breaks: options.insert_page_breaks,
            audit,
            page_routing,
        },
        pages,
    })
}

pub fn benchmark_profile_document_phases(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
) -> Result<BenchmarkDocumentPhaseProfile, Error> {
    RECORDED_PHASES.set(Some(Vec::new()));
    let compiled = extract_native_document_with_text_fallback(input_pdf, pdf_password, options)
        .and_then(|document| {
            let block_count = document.pages.iter().map(Vec::len).sum();
            compile_extracted_document_outputs_for_request_with_outline(
                document.pages,
                document.page_signals,
                Vec::new(),
                options,
                true,
                document.outline.as_slice(),
                document.struct_tree_used,
            )
            .map(|outputs| (block_count, outputs))
        });
    let phases = RECORDED_PHASES.take().unwrap_or_default();
    let (block_count, outputs) = compiled?;
    let audit = outputs.audit.unwrap_or_default();
    Ok(BenchmarkDocumentPhaseProfile {
        page_count: audit.pages.len(),
        block_count,
        markdown_bytes: outputs.markdown.len(),
        attention_pages: audit.pages_requiring_attention.len(),
        warning_count: audit.warnings.len()
            + audit
                .pages
                .iter()
                .map(|page| page.warnings.len())
                .sum::<usize>(),
        phases,
    })
}

fn compile_pdf_document_outputs_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
) -> Result<String, Error> {
    let mut document =
        extract_native_document_with_text_fallback(input_pdf, pdf_password, options)?;
    let exported_images = export_page_images(
        input_pdf,
        pdf_password,
        paths.output_md,
        options,
        &document.page_signals,
    )?;
    figures::settle_labels(
        &mut document.pages,
        &document.page_signals,
        &exported_images,
    );
    let outputs = compile_extracted_document_outputs_for_request_with_outline(
        document.pages,
        document.page_signals,
        exported_images,
        options,
        should_compile_sidecar_analysis(options),
        document.outline.as_slice(),
        document.struct_tree_used,
    )?;
    write_outputs(paths, options, outputs)
}

fn finalize_pdf_markdown(
    markdown: &str,
    options: &oximd_core::Options,
    large_document_scale: bool,
) -> String {
    let phase = Instant::now();
    let finalized = finalize_markdown_output_with_options(
        markdown,
        options.defragment_short,
        options.orphan_max_len,
        finalize_options_for_routing_profile_scaled(
            options.content_mode.as_str(),
            large_document_scale,
        ),
    );
    log_phase_timing("finalize.render_crate", phase);
    let finalized = apply_format_independent_cleanups(&finalized);
    let phase = Instant::now();
    let finalized = oximd_markdown::label_code_fences(finalized.trim());
    log_phase_timing("finalize.label_code_fences", phase);
    finalized
}

fn write_outputs(
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
    outputs: CompiledDocumentOutputs,
) -> Result<String, Error> {
    let CompiledDocumentOutputs {
        markdown: mut finalized,
        json_text,
        chunks_text,
        audit_text,
        audit,
    } = outputs;
    let notice = audit.as_ref().filter(|audit| {
        options.quality_notice
            || audit.no_text_notice().is_some()
            || has_blocking_ocr_need(audit)
            || audit.has_ocr_code()
            || audit.has_unread_table()
    });
    if let Some(audit) = notice {
        finalized = prepend_extraction_quality_notice(finalized.as_str(), audit, options);
    }
    if let Some(error) = strict_quality_error(audit.as_ref(), options) {
        if let Some(path) = paths.output_audit {
            let audit_text = audit_text
                .as_deref()
                .ok_or_else(|| "structured audit was requested but not generated".to_string())?;
            fs::write(path, audit_text.as_bytes())?;
        }
        return Err(error.into());
    }
    fs::write(paths.output_md, finalized.as_bytes())?;
    if let Some(path) = paths.output_json {
        let json_text = json_text
            .as_deref()
            .ok_or_else(|| "structured JSON output was requested but not generated".to_string())?;
        fs::write(path, json_text.as_bytes())?;
    }
    if let Some(path) = paths.output_chunks {
        let chunks_text = chunks_text
            .as_deref()
            .ok_or_else(|| "chunks output was requested but not generated".to_string())?;
        fs::write(path, chunks_text.as_bytes())?;
    }
    if let Some(path) = paths.output_audit {
        let audit_text = audit_text
            .as_deref()
            .ok_or_else(|| "audit output was requested but not generated".to_string())?;
        fs::write(path, audit_text.as_bytes())?;
    }
    Ok(finalized)
}

fn export_page_images(
    input_pdf: &str,
    pdf_password: Option<&str>,
    output_md: &str,
    options: &oximd_core::Options,
    page_signals: &[oximd_core::PageSignals],
) -> Result<Vec<Vec<ExportedImage>>, Error> {
    if options.export_images {
        export_pdf_images(input_pdf, pdf_password, output_md, page_signals)
    } else {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests;
