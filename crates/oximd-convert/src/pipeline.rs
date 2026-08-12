use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use oximd_core::Error;
use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, CompiledStructuredArtifacts, ConvertPaths,
    ConvertRequest, DocumentAudit, DocumentRoutingProfileOut, LayoutInspectBlock,
    LayoutInspectDocument, LayoutInspectMetadata, LayoutInspectPage, PageAudit,
    PageClassifierSignals, PageRoutingKindOut, PageRoutingProfileOut, PdfAnalysis, ReadRequest,
    StructuredBlockInput, StructuredBlockOut, StructuredBlockRecord, StructuredDocumentOut,
    StructuredDocumentRecord, StructuredLineOut, StructuredLineRecord, StructuredMetadataOut,
    StructuredOutlineEntryOut, StructuredPageOut, StructuredPageRecord, StructuredPlanItem,
    StructuredPlanPages, StructuredSpanOut, StructuredSpanRecord, StructuredTableOut,
    TextSpacingAudit, audit_average_page_confidence, audit_confidence_adjustment_reason,
    audit_low_confidence_pages, audit_reliable_page_confidence, classify_pages_from_audits,
    compute_readiness_score, structured_page_from_wire, structured_page_from_wire_owned,
    structured_page_to_wire,
};
use oximd_document::{
    NativeDocument, detect_document_math_signal as detect_document_math_signal_crate,
    detect_encoding_issues as detect_encoding_issues_crate,
    detect_math_signal as detect_math_signal_crate, export_pdf_images as export_pdf_images_crate,
    needs_ocr_probe as needs_ocr_probe_crate,
};
use oximd_layout::{LayoutSpan, XYCutStrategy, layout_span_from_points};
use oximd_markdown::{
    FinalizeMarkdownOptions,
    finalize_markdown_output_with_options as finalize_markdown_output_with_options_crate,
    render_structured_payload_markdown as render_structured_payload_markdown_crate,
    repair_plain_text_for_structured_output as repair_plain_text_for_structured_output_crate,
};
use oximd_structured::{
    build_document_profile_from_structured_records as build_document_profile_from_structured_records_crate,
    export_structured_document_with_chunk_controls as export_structured_document_with_chunk_controls_crate,
};
use oximd_transform::apply_document_transform_records as apply_document_transform_records_crate;
use rayon::prelude::*;
use regex::Regex;

use self::block_semantics::*;
use self::document_routing::{
    block_is_codeish_for_routing, classify_document_routing_records, classify_page_routing_records,
};
use self::markdown_finalization::*;
use self::page_router::{
    append_force_page_unresolved_reasons, ensure_page_router_audit, ocr_page_indexes_from_router,
    page_router_force_unresolved,
};
use self::reading_order::*;
use self::structural_toc::*;
use self::table_processing::*;
use self::text_normalization::{
    repair_bare_apostrophe_suffixes, repair_spaced_apostrophe_suffixes,
    should_repair_bare_apostrophe_suffix,
};
use self::text_spacing_audit::*;
use crate::extraction::ocr::*;
use crate::{BenchmarkDocumentPhaseProfile, BenchmarkPhaseTiming};
use page_furniture::looks_page_edge_marker_block;

#[cfg(test)]
use oximd_markdown::finalize_markdown_output as finalize_markdown_output_crate;

mod block_semantics;
mod dehyphenation;
mod document_routing;
mod markdown_finalization;
mod outline_hierarchy;
mod page_furniture;
mod page_router;
mod reading_order;
mod structural_toc;
mod table_processing;
mod tagged_roles;
mod text_coverage;
mod text_normalization;
mod text_spacing_audit;
pub(crate) use self::block_semantics::benchmark_classify_block_native;
pub(crate) use self::document_routing::page_routing_from_document_audit;
pub(crate) use self::text_normalization::normalize_spaces;
pub(crate) use table_processing::{benchmark_apply_basic_table_heuristics, median_size};

static STRUCT_LIST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*+•○◦·]\s+|\d+[\.\)]\s+|[A-Za-z][\.\)]\s+)").unwrap());
static NUMBERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+)[\.\)]\s+").unwrap());
static MULTI_NUMBERED_HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(\d+(?:\.\d+){1,5})\.?|(\d+)[\.\:\)])\s+\S").unwrap());
static STRUCT_ISBN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bisbn(?:-1[03])?:?\s*(?:97[89][\s-]?)?[\dXx][\dXx\s-]*").unwrap()
});
static STRUCT_URLISH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:https?://|www\.|[\w.+-]+@[\w.-]+\.\w+)").unwrap());
static STRUCT_PRICE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:US|CAN|EUR|GBP|R)?\s*[$€£]\s*\d").unwrap());
static STRUCT_DATE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\s+\d{1,2},?\s+\d{4}|\d{4}-\d{2}-\d{2})$",
    )
    .unwrap()
});
static STRUCT_COPYRIGHT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:copyright|all rights reserved|printed in(?: the)? [a-z ]+)\b").unwrap()
});
static ACCOUNTING_REF_FORMULA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[A-Za-z ]+)\([A-Z]\)\s*=\s*\([A-Z]\)\(\d+\)(?:\s*[+/-]\s*\([A-Z]\)\(\d+\))+",
    )
    .unwrap()
});
static STRUCT_CAPTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:fig(?:ure)?\.?|table|listing|example|algorithm|diagram|code)\s+[A-Z]?\d+(?:[\.-]\d+)*[A-Za-z]?(?:\s*[:\.-]\s+|\s+).+",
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
static CODE_OPERATOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:==|!=|<=|>=|->|=>|::|:=|\+=|-=|\*=|/=|&&|\|\|)").unwrap());
static CODE_PROMPT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\$|>\s|PS>\s|C:\\|[\w.-]+@[\w.-]+[:$#])").unwrap());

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
    fn is_codeish(&self) -> bool {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EffectiveOcrBackend {
    Tesseract,
}

impl EffectiveOcrBackend {
    fn as_str(self) -> &'static str {
        match self {
            Self::Tesseract => "tesseract",
        }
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
    source_pages: Vec<Vec<String>>,
}

struct CompiledDocumentOutputs {
    markdown: String,
    json_text: Option<String>,
    chunks_text: Option<String>,
    audit_text: Option<String>,
    audit: Option<DocumentAudit>,
    large_document_scale: bool,
}

struct StructuredCompileRequest<'a> {
    pages: &'a [StructuredPageRecord],
    page_body_sizes: &'a [f64],
    header: Option<&'a str>,
    footer: Option<&'a str>,
    profile: &'a str,
    ocr_mode: &'a str,
    ocr_backend: &'a str,
    preview_only: bool,
    routing_profile: DocumentRoutingProfileOut,
    page_routing: Vec<PageRoutingProfileOut>,
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    audit: Option<DocumentAudit>,
    pdf_outline: &'a [oximd_pdf::PdfOutlineEntry],
}

pub fn convert_path(request: &ConvertRequest) -> Result<String, Error> {
    if crate::extraction::epub::file_looks_like_epub(request.input_pdf.as_str()) {
        let markdown = crate::extraction::epub::convert_epub_to_markdown(
            request.input_pdf.as_str(),
            request.paths.output_md.as_str(),
            request.options.export_images,
        )?;
        let markdown = apply_format_independent_cleanups(markdown.as_str());
        fs::write(request.paths.output_md.as_str(), markdown.as_bytes())?;
        return Ok(markdown);
    }

    if crate::extraction::html::file_looks_like_html(request.input_pdf.as_str()) {
        let markdown = crate::extraction::html::convert_html_to_markdown(
            request.input_pdf.as_str(),
            request.paths.output_md.as_str(),
            request.options.export_images,
        )?;
        let markdown = apply_format_independent_cleanups(markdown.as_str());
        fs::write(request.paths.output_md.as_str(), markdown.as_bytes())?;
        return Ok(markdown);
    }

    let output_json = if request.options.export_json {
        request.paths.output_json.as_deref()
    } else {
        None
    };
    let output_chunks = if request.options.export_chunks {
        request.paths.output_chunks.as_deref()
    } else {
        None
    };
    let output_audit = if request.options.export_audit {
        request.paths.output_audit.as_deref()
    } else {
        None
    };
    let ocr_mode = request.options.ocr_mode.to_ascii_lowercase();
    let probe_pages = default_probe_pages(&request.options);
    let paths = ConvertPathsBorrowed {
        output_md: request.paths.output_md.as_str(),
        output_json,
        output_chunks,
        output_audit,
    };

    if ocr_mode == "off" {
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
        probe_pages,
    )
}

fn compile_pdf_document_outputs_with_ocr_backend_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
    probe_pages: usize,
) -> Result<String, Error> {
    match options.ocr_backend.as_str() {
        "auto" | "tesseract" => compile_pdf_document_outputs_with_tesseract_from_path_to_files(
            input_pdf,
            pdf_password,
            paths,
            options,
            probe_pages,
        ),
        other => Err(format!("unsupported OCR backend: {other}").into()),
    }
}

pub fn read_path(request: &ReadRequest) -> Result<String, Error> {
    let temp_dir = native_temp_dir_impl("oximd_read")?;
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
        options: request.options.clone(),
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
    options.export_json || options.export_chunks || options.export_audit
}

fn default_probe_pages(options: &oximd_core::Options) -> usize {
    if is_fast_profile(options) { 1 } else { 3 }
}

fn native_temp_dir_impl(prefix: &str) -> Result<PathBuf, Error> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nonce));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn extract_native_document_with_text_fallback(
    input_pdf: &str,
    pdf_password: Option<&str>,
    preview_only: bool,
) -> Result<NativeDocument, Error> {
    let limit = if preview_only { 3 } else { usize::MAX };
    match extract_native_document_from_pdf_path(input_pdf, pdf_password, preview_only) {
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
) -> Result<Vec<Vec<StructuredBlockInput>>, Error> {
    let mut command = Command::new("pdftotext");
    command.arg("-layout");
    if let Some(password) = pdf_password.filter(|value| !value.is_empty()) {
        command.arg("-upw").arg(password);
    }
    command.arg(input_pdf).arg("-");
    let output = command
        .output()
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
    let pages = text
        .split('\u{000c}')
        .take(limit)
        .map(pdftotext_page_to_structured_blocks)
        .filter(|page| !page.is_empty())
        .collect::<Vec<_>>();
    if pages.is_empty() {
        return Err("pdftotext produced no extractable text".into());
    }
    Ok(pages)
}

fn pdftotext_page_to_structured_blocks(page_text: &str) -> Vec<StructuredBlockInput> {
    page_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .enumerate()
        .map(|(index, line)| {
            StructuredBlockRecord {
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
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                }],
                bbox: None,
                table_grid: None,
                table_type: None,
                table_score: 0.0,
                semantic_role: None,
            }
            .to_wire()
        })
        .collect()
}

fn prepare_document_records(
    extracted: Vec<Vec<StructuredBlockInput>>,
    options: &oximd_core::Options,
) -> Result<PreparedDocumentRecords, Error> {
    let phase = Instant::now();
    let extracted_records: StructuredDocumentRecord = extracted
        .into_iter()
        .map(|page| reorder_structured_page_for_reading(structured_page_from_wire_owned(page)))
        .collect();
    log_phase_timing("prepare.wire_and_reorder", phase);
    let large_document = oximd_core::is_large_document(extracted_records.len());
    let source_pages: Vec<Vec<String>> = extracted_records
        .iter()
        .map(|page| page.iter().map(|block| block.text.clone()).collect())
        .collect();
    let phase = Instant::now();
    let (mut transformed, header, footer) = apply_document_transform_records_crate(
        extracted_records.as_slice(),
        options.caps_to_headings,
        options.content_mode.as_str(),
        should_remove_repeating_edges(options),
    )?;
    log_phase_timing("prepare.transform", phase);
    let phase = Instant::now();
    transformed = reorder_structured_document_for_reading(transformed);
    transformed = apply_basic_table_heuristics(transformed.as_slice());
    log_phase_timing("prepare.tables", phase);
    let phase = Instant::now();
    transformed = annotate_math_document_records(transformed.as_slice());
    transformed = reorder_structured_document_for_reading(transformed);
    transformed = assemble_document_page_fragments(transformed.as_slice());
    transformed = reorder_structured_document_for_reading(transformed);
    transformed = annotate_pre_repair_semantic_roles_native(transformed.as_slice());
    dehyphenation::join_line_end_hyphens(transformed.as_mut_slice());
    log_phase_timing("prepare.math_fragments_roles", phase);
    let mut prose_column_demotions = 0;
    prose_column_demotions += demote_mirrored_diagram_table_blocks(transformed.as_mut_slice());
    let _ = page_furniture::mark_standalone_page_number_blocks(transformed.as_mut_slice());
    normalize_structural_table_metadata_in_place(transformed.as_mut_slice());
    let body_sizes = estimate_body_sizes_from_structured_document_records(transformed.as_slice());
    Ok(PreparedDocumentRecords {
        transformed,
        body_sizes,
        header,
        footer,
        prose_column_demotions,
        large_document_scale: large_document && !is_fast_profile(options),
        page_images: Vec::new(),
        source_pages,
    })
}

fn audit_warning(
    code: &str,
    severity: AuditSeverity,
    message: impl Into<String>,
    page: Option<usize>,
) -> AuditWarning {
    AuditWarning {
        code: code.to_string(),
        severity,
        message: message.into(),
        page,
    }
}

fn grid_has_blank_body_cells(grid: &[Vec<String>]) -> bool {
    grid.iter()
        .skip(1)
        .any(|row| row.iter().any(|cell| cell.trim().is_empty()))
}

fn position_table_needs_numeric_review(grid: &[Vec<String>]) -> bool {
    let column_count = grid.iter().map(Vec::len).max().unwrap_or(0);
    if column_count < 5 || grid.len() < 3 {
        return false;
    }

    let mut filled_by_column = vec![0usize; column_count];
    let mut numeric_by_column = vec![0usize; column_count];

    for row in grid.iter().skip(1) {
        for (column_index, cell) in row.iter().enumerate() {
            let trimmed = cell.trim();
            if trimmed.is_empty() {
                continue;
            }
            filled_by_column[column_index] += 1;
            if looks_sticky_numeric_cell(trimmed) || matches!(trimmed, "-" | "—" | "–") {
                numeric_by_column[column_index] += 1;
            }
        }
    }

    let reliable_numeric_columns = (1..column_count)
        .filter(|&column_index| {
            let filled = filled_by_column[column_index];
            filled >= 2 && numeric_by_column[column_index] * 2 >= filled
        })
        .count();

    reliable_numeric_columns >= 3
}

fn table_risk_profile(page: &[StructuredBlockRecord]) -> (bool, bool) {
    let mut suspicious_tables = false;
    let mut high_risk_table = false;

    for block in page {
        let ambiguous_line = block_has_ambiguous_line_table_signal(block);
        let strong_gap_signal = block_has_strong_gap_table_signal(block);

        if let Some(grid) = block.table_grid.as_ref() {
            suspicious_tables = true;

            let inconsistent_shape = grid
                .first()
                .map(|header| {
                    let expected_cols = header.len();
                    expected_cols < 2
                        || grid.iter().skip(1).any(|row| {
                            row.len() != expected_cols
                                || row.iter().all(|cell| cell.trim().is_empty())
                        })
                })
                .unwrap_or(true);
            let blank_body_cells = grid_has_blank_body_cells(grid.as_slice());
            let inferred_from_alignment = matches!(
                block.table_type.as_deref(),
                Some("position" | "spatial" | "gap")
            );
            let numeric_review_needed =
                inferred_from_alignment && position_table_needs_numeric_review(grid.as_slice());

            if inconsistent_shape || blank_body_cells || numeric_review_needed {
                high_risk_table = true;
            }
        } else if block.table_score >= 0.60 || ambiguous_line {
            suspicious_tables = true;
            high_risk_table = true;
        } else if strong_gap_signal {
            suspicious_tables = true;
        }
    }

    (suspicious_tables, high_risk_table)
}

fn block_has_strong_gap_table_signal(block: &StructuredBlockRecord) -> bool {
    let gap_lines = block
        .raw_lines
        .iter()
        .filter(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || looks_like_sentence_native(trimmed) {
                return false;
            }
            let gap_count = TABLE_SPLIT_RE.find_iter(trimmed).count();
            let tokens = trimmed.split_whitespace().count();
            gap_count >= 2 && (3..=12).contains(&tokens)
        })
        .count();
    gap_lines >= 3
}

fn block_has_ambiguous_line_table_signal(block: &StructuredBlockRecord) -> bool {
    if block.table_grid.is_some() {
        return false;
    }
    let lines: Vec<String> = block_lines(block)
        .into_iter()
        .map(|line| normalize_spaces(line.as_str()))
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() < 4 {
        return false;
    }

    let header_words = lines[0].split_whitespace().count();
    if !(2..=10).contains(&header_words) || looks_like_sentence_native(lines[0].as_str()) {
        return false;
    }

    let mut data_like_rows = 0usize;
    let mut compact_id_rows = 0usize;
    let mut numericish_rows = 0usize;
    for line in lines.iter().skip(1) {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 3 || tokens.len() > 14 || looks_like_sentence_native(line.as_str()) {
            continue;
        }
        let has_numericish = tokens.iter().any(|token| {
            looks_sticky_numeric_cell(token)
                || (token.contains(':') && token.chars().any(|ch| ch.is_ascii_digit()))
        });
        let has_compact_id = tokens
            .first()
            .is_some_and(|token| token.contains('-') && token.chars().any(|ch| ch.is_alphabetic()));
        if has_numericish {
            numericish_rows += 1;
        }
        if has_compact_id {
            compact_id_rows += 1;
        }
        if has_numericish || has_compact_id {
            data_like_rows += 1;
        }
    }

    data_like_rows >= 3 && (numericish_rows >= 2 || compact_id_rows >= 3)
}

fn table_confidence_penalty(suspicious_tables: bool, high_risk_table: bool) -> f64 {
    if !suspicious_tables {
        0.0
    } else if high_risk_table {
        0.22
    } else {
        0.05
    }
}

fn is_trivial_decorative_page_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let normalized = normalize_spaces(trimmed);
    let char_count = normalized.chars().count();
    if char_count > 32 {
        return false;
    }

    let alpha_chars = normalized.chars().filter(|ch| ch.is_alphabetic()).count();
    let digit_chars = normalized.chars().filter(|ch| ch.is_ascii_digit()).count();
    let decorative_chars = normalized
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_alphanumeric())
        .count();

    alpha_chars == 0 && digit_chars == 0 && decorative_chars > 0
}

fn calculate_page_confidence(
    needs_ocr: bool,
    suspicious_encoding: bool,
    suspicious_reading_order: bool,
    table_penalty: f64,
    suspicious_math: bool,
    whitespace_outlier: bool,
    low_text: bool,
) -> f64 {
    let mut confidence = 0.96_f64;
    if needs_ocr {
        confidence -= 0.34;
    }
    if suspicious_encoding {
        confidence -= 0.22;
    }
    if suspicious_reading_order {
        confidence -= 0.18;
    }
    if table_penalty > 0.0 {
        confidence -= table_penalty;
    }
    if suspicious_math {
        confidence -= 0.12;
    }
    if whitespace_outlier {
        confidence -= 0.08;
    }
    if low_text {
        confidence -= 0.10;
    }
    confidence.clamp(0.05, 0.99)
}

fn build_document_audit_records_with_images(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    coarse_analysis: Option<&PdfAnalysis>,
    page_images: &[oximd_core::PageSignals],
) -> DocumentAudit {
    let mut page_audits = Vec::with_capacity(pages.len());
    let mut document_warnings = Vec::new();
    let mut document_recommendations = Vec::new();
    let mut pages_requiring_attention = Vec::new();
    let mut document_flags = (false, false, false, false, false);
    let mut suspicious_encoding_page_count = 0usize;
    let mut ocr_needed_page_count = 0usize;
    let mut suspicious_table_page_count = 0usize;
    let mut high_risk_table_page_count = 0usize;
    let mut suspicious_math_page_count = 0usize;
    let mut suspicious_spacing_page_count = 0usize;
    let mut document_text_chars = 0usize;

    for (page_index, page) in pages.iter().enumerate() {
        let page_number = page_index + 1;
        let page_text = page
            .iter()
            .map(|block| block.text.as_str())
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let normalized_page_text = normalize_spaces(page_text.as_str());
        let audit_page_text = normalized_page_text.as_str();
        let text_chars = audit_page_text.chars().count();
        document_text_chars += text_chars;
        let alpha_chars = audit_page_text
            .chars()
            .filter(|ch| ch.is_alphabetic())
            .count();
        let whitespace_chars = audit_page_text
            .chars()
            .filter(|ch| ch.is_whitespace())
            .count();
        let non_space_chars = audit_page_text
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .count();
        let alpha_ratio = if non_space_chars == 0 {
            0.0
        } else {
            alpha_chars as f64 / non_space_chars as f64
        };
        let whitespace_ratio = if text_chars == 0 {
            1.0
        } else {
            whitespace_chars as f64 / text_chars as f64
        };
        let trivial_decorative_text =
            text_chars > 0 && is_trivial_decorative_page_text(audit_page_text);
        let body_size = page_body_sizes
            .get(page_index)
            .copied()
            .unwrap_or(11.0)
            .max(1.0);
        let text_density = text_chars as f64 / body_size;
        let suspicious_encoding = detect_encoding_issues_crate(audit_page_text);
        let (suspicious_tables, high_risk_table) = table_risk_profile(page.as_slice());
        let math_line_count = page
            .iter()
            .flat_map(|block| block.lines.iter())
            .filter(|line| line.math_kind.is_some() || line.math_tex.is_some())
            .count();
        let explicit_math_line_count = page
            .iter()
            .flat_map(|block| block.lines.iter())
            .filter(|line| is_explicit_math_line(line.text.as_str()))
            .count();
        let display_math_count = page
            .iter()
            .flat_map(|block| block.lines.iter())
            .filter(|line| line.math_kind.as_deref() == Some("display"))
            .count();
        let page_math_signal = detect_document_math_signal_crate(audit_page_text);
        let suspicious_math = if suspicious_tables {
            display_math_count >= 1 || explicit_math_line_count >= 2
        } else {
            display_math_count >= 1
                || explicit_math_line_count >= 1
                || math_line_count >= 2
                || (math_line_count >= 1 && page_math_signal)
        };
        let block_layout: Vec<(usize, f64, f64, f64, f64)> = page
            .iter()
            .filter_map(|block| {
                block
                    .bbox
                    .map(|(x0, y0, x1, y1)| (block.index, x0, y0, x1, y1))
            })
            .collect();
        let layout_plan = build_two_column_plan(block_layout.as_slice());
        let reordered_columns = layout_plan
            .as_ref()
            .map(|plan| plan.reordered)
            .unwrap_or(false);
        let column_band_count = layout_plan
            .as_ref()
            .map(|plan| plan.band_count)
            .unwrap_or(0);
        let suspicious_columns = layout_plan
            .as_ref()
            .map(|plan| plan.has_columns)
            .unwrap_or(false);
        let suspicious_reading_order =
            suspicious_columns && !suspicious_tables && !reordered_columns && text_chars >= 900;
        let whitespace_outlier = !(0.03..=0.40).contains(&whitespace_ratio) && text_chars > 40;
        let whitespace_fragmentation = (whitespace_outlier
            && (!suspicious_tables || high_risk_table))
            || (high_risk_table && text_chars > 120 && whitespace_ratio > 0.12);
        let whitespace_fragmentation_penalty = whitespace_fragmentation
            && !(suspicious_columns && !suspicious_reading_order && !high_risk_table);
        let spacing_audit = build_page_text_spacing_audit(page.as_slice());
        let suspicious_spacing = spacing_audit.confidence < 0.70;
        let spacing_fragmentation_penalty = suspicious_spacing
            && !(suspicious_columns && !suspicious_reading_order && !high_risk_table);
        let low_text = text_chars < 20;
        let page_image = page_images.get(page_index);
        let needs_ocr = match page_image {
            Some(image) => {
                let garbled_scrap =
                    text_chars > 0 && low_text && alpha_ratio < 0.15 && !suspicious_tables;
                garbled_scrap
                    || (text_chars < SCANNED_PAGE_MAX_TEXT_CHARS
                        && image.image_coverage >= SCANNED_IMAGE_COVERAGE)
            }
            None => {
                text_chars == 0
                    || (low_text && alpha_ratio < 0.15 && !suspicious_tables)
                    || (page.is_empty() && !trivial_decorative_text)
            }
        };
        let needs_ocr = needs_ocr && !trivial_decorative_text;

        let mut warnings = Vec::new();
        let mut recommendations = Vec::new();

        let extraction_error = page_image.and_then(|signals| signals.extraction_error.as_deref());
        if let Some(error) = extraction_error {
            warnings.push(audit_warning(
                "page_extraction_failed",
                AuditSeverity::Critical,
                format!("This page could not be read and was left empty: {error}"),
                Some(page_number),
            ));
        }
        if needs_ocr {
            ocr_needed_page_count += 1;
            warnings.push(audit_warning(
                "ocr_recommended",
                AuditSeverity::Critical,
                "Very little recoverable text was found on this page. OCR is recommended.",
                Some(page_number),
            ));
            recommendations.push("Run OCR or set --ocr force for this document.".to_string());
        }
        if suspicious_encoding {
            suspicious_encoding_page_count += 1;
            warnings.push(audit_warning(
                "encoding_suspect",
                AuditSeverity::Warning,
                "The extracted text contains replacement, control, or printable-corruption patterns that suggest encoding loss.",
                Some(page_number),
            ));
            recommendations.push(
                "Review original PDF text encoding or compare against the source document."
                    .to_string(),
            );
        }
        if suspicious_reading_order {
            document_flags.1 = true;
            warnings.push(audit_warning(
                "reading_order_suspect",
                AuditSeverity::Warning,
                "Block geometry suggests a multi-column or reordered layout that may not match natural reading order.",
                Some(page_number),
            ));
            if reordered_columns || column_band_count > 1 {
                recommendations.push(
                    "Automatic column reordering was applied on this page; verify the resulting band/column sequence.".to_string(),
                );
            } else {
                recommendations.push("Review this page for column ordering issues.".to_string());
            }
        }
        if suspicious_tables {
            document_flags.2 = true;
            suspicious_table_page_count += 1;
            if high_risk_table {
                high_risk_table_page_count += 1;
            }
            warnings.push(audit_warning(
                "table_signal",
                AuditSeverity::Info,
                "This page shows strong tabular structure. Validate the rendered Markdown against structured output.",
                Some(page_number),
            ));
            recommendations
                .push("Inspect the structured JSON/table output for this page.".to_string());
            if high_risk_table {
                recommendations.push(
                    "Table extraction remains low-confidence on this page; compare Markdown cell-by-cell against the structured JSON."
                        .to_string(),
                );
            }
        }
        if suspicious_math {
            document_flags.4 = true;
            suspicious_math_page_count += 1;
            warnings.push(audit_warning(
                "math_dense",
                AuditSeverity::Info,
                "This page contains dense mathematical notation. Review inline and display math formatting carefully.",
                Some(page_number),
            ));
            recommendations.push(
                "Verify display equations and inline math in the Markdown and structured JSON outputs."
                    .to_string(),
            );
        }
        if whitespace_fragmentation_penalty {
            warnings.push(audit_warning(
                "whitespace_sanity",
                AuditSeverity::Info,
                "Whitespace distribution is unusual for prose and may indicate layout fragmentation.",
                Some(page_number),
            ));
        }
        if suspicious_spacing {
            suspicious_spacing_page_count += 1;
            warnings.push(audit_warning(
                "spacing_decision_review",
                AuditSeverity::Warning,
                "Text spacing decisions show suspicious split or fused word patterns on this page.",
                Some(page_number),
            ));
            recommendations.push(
                "Inspect spacing samples in the page audit before trusting this page for RAG ingestion."
                    .to_string(),
            );
        }

        let confidence = if extraction_error.is_some() {
            0.0
        } else {
            calculate_page_confidence(
                needs_ocr,
                suspicious_encoding,
                suspicious_reading_order,
                table_confidence_penalty(suspicious_tables, high_risk_table),
                suspicious_math,
                whitespace_fragmentation_penalty || spacing_fragmentation_penalty,
                low_text,
            )
        };
        if confidence < 0.75
            || needs_ocr
            || suspicious_encoding
            || suspicious_reading_order
            || suspicious_math
            || suspicious_spacing
            || high_risk_table
        {
            pages_requiring_attention.push(page_number);
        }

        page_audits.push(PageAudit {
            page: page_number,
            confidence,
            text_chars,
            text_density,
            alpha_ratio,
            whitespace_ratio,
            suspicious_encoding,
            suspicious_reading_order,
            suspicious_tables,
            suspicious_math,
            suspicious_columns,
            needs_ocr,
            spacing: spacing_audit,
            classifier: PageClassifierSignals {
                text_op_density: if needs_ocr { 0.12 } else { 0.82 },
                image_op_count: page_image
                    .map_or(usize::from(needs_ocr && text_chars <= 80), |image| {
                        image.image_count
                    }),
                invisible_text_ratio: 0.0,
                replacement_char_ratio: if text_chars == 0 {
                    0.0
                } else {
                    audit_page_text
                        .chars()
                        .filter(|ch| *ch == '\u{FFFD}')
                        .count() as f64
                        / text_chars as f64
                },
                image_coverage: page_image.map(|image| image.image_coverage),
            },
            warnings,
            recommendations,
        });
    }

    let mut confidence = if page_audits.is_empty() {
        coarse_analysis
            .map(|analysis| analysis.confidence)
            .unwrap_or(0.25)
    } else {
        page_audits.iter().map(|page| page.confidence).sum::<f64>() / page_audits.len() as f64
    };
    if suspicious_encoding_page_count > 0
        && suspicious_encoding_page_count as f64
            >= DOCUMENT_ENCODING_PAGE_SHARE * page_audits.len() as f64
    {
        document_flags.0 = true;
    }
    if let Some(analysis) = coarse_analysis {
        if analysis.is_scanned {
            document_flags.3 = true;
        }
        if analysis.has_encoding_issues {
            document_flags.0 = true;
        }
        if analysis.has_tables && page_audits.is_empty() {
            document_flags.2 = true;
        }
        if page_audits.is_empty()
            && analysis
                .risk_signals
                .iter()
                .any(|signal| signal == "math_notation")
        {
            document_flags.4 = true;
        }
        if analysis
            .risk_signals
            .iter()
            .any(|signal| signal == "math_notation")
        {
            document_flags.4 = true;
        }
        confidence = (confidence + analysis.confidence) * 0.5;
    }
    if !page_audits.is_empty() {
        let total_pages = page_audits.len();
        document_flags.2 = high_risk_table_page_count.saturating_mul(16) > total_pages
            || suspicious_table_page_count.saturating_mul(8) > total_pages;
        document_flags.4 = suspicious_math_page_count.saturating_mul(8) > total_pages;
    }
    if !document_flags.3 && !page_audits.is_empty() {
        document_flags.3 = ocr_needed_page_count * 4 > page_audits.len();
    }
    let low_confidence_page_count = page_audits
        .iter()
        .filter(|page| page.confidence < 0.75)
        .count();
    let text_layer_untrusted_for_ai = document_text_layer_untrusted_for_ai(
        page_audits.len(),
        confidence,
        pages_requiring_attention.len(),
        low_confidence_page_count,
        suspicious_encoding_page_count,
        suspicious_spacing_page_count,
        ocr_needed_page_count,
    );
    if text_layer_untrusted_for_ai {
        document_flags.3 = true;
    }
    let front_matter_only_ocr =
        front_matter_only_ocr_pages(page_audits.as_slice(), document_text_chars);
    if front_matter_only_ocr {
        document_flags.3 = false;
        let reliable_pages = page_audits
            .iter()
            .filter(|page| !page.needs_ocr && page.confidence >= 0.75)
            .collect::<Vec<_>>();
        if !reliable_pages.is_empty() {
            confidence = reliable_pages
                .iter()
                .map(|page| page.confidence)
                .sum::<f64>()
                / reliable_pages.len() as f64;
        }
    }
    let reading_order_page_count = page_audits
        .iter()
        .filter(|page| page.suspicious_reading_order)
        .count();
    if !page_audits.is_empty()
        && page_audits.len() >= 20
        && document_flags.2
        && reading_order_page_count * 10 <= page_audits.len()
    {
        document_flags.1 = false;
    }
    let native_text_unusable = !page_audits.is_empty() && document_text_chars < 800;
    let ocr_page_majority =
        !page_audits.is_empty() && ocr_needed_page_count * 2 >= page_audits.len();
    let document_needs_ocr = document_flags.3
        && (native_text_unusable || ocr_page_majority || text_layer_untrusted_for_ai);
    confidence = apply_document_risk_confidence_adjustments(
        confidence,
        page_audits.len(),
        document_flags,
        document_needs_ocr,
        ocr_needed_page_count,
        suspicious_encoding_page_count,
        reading_order_page_count,
        suspicious_table_page_count,
        high_risk_table_page_count,
        suspicious_math_page_count,
        suspicious_spacing_page_count,
        !pages_requiring_attention.is_empty(),
    );

    if document_flags.3 {
        if text_layer_untrusted_for_ai {
            document_warnings.push(audit_warning(
                "document_text_layer_untrusted",
                AuditSeverity::Critical,
                "The embedded PDF text layer appears corrupted or badly fragmented across too many pages for trustworthy Markdown/RAG output.",
                None,
            ));
            document_recommendations.push(
                "Rerun with OCR fallback before indexing this document; native text extraction is not reliable enough for AI/RAG."
                    .to_string(),
            );
        } else {
            document_warnings.push(audit_warning(
                "document_ocr_recommended",
                AuditSeverity::Critical,
                "The document contains pages with too little text for a trustworthy direct extraction.",
                None,
            ));
            document_recommendations.push(
                "Prefer OCR-enabled conversion for this file and review the flagged pages first."
                    .to_string(),
            );
        }
    }
    if document_needs_ocr {
        document_warnings.push(audit_warning(
            "needs_ocr",
            AuditSeverity::Critical,
            "Native PDF extraction produced too little recoverable text for reliable Markdown or RAG indexing.",
            None,
        ));
        document_recommendations.push(
            "Route this document through OCR fallback before indexing or using the Markdown as final output."
                .to_string(),
        );
    }
    if document_flags.1 {
        document_warnings.push(audit_warning(
            "document_reading_order",
            AuditSeverity::Warning,
            "At least one page has column geometry that can confuse reading order.",
            None,
        ));
        document_recommendations.push(
            "Check the pages flagged for reading order before trusting the Markdown verbatim."
                .to_string(),
        );
    }
    if document_flags.2 {
        document_warnings.push(audit_warning(
            "document_tables",
            AuditSeverity::Info,
            "The document contains strong table signals; verify table pages against structured output.",
            None,
        ));
    }
    if document_flags.4 {
        document_warnings.push(audit_warning(
            "document_math_review",
            AuditSeverity::Info,
            "The document contains dense mathematical notation; review formulas and display equations in the final Markdown.",
            None,
        ));
        document_recommendations.push(
            "Review math-heavy pages against the structured JSON before trusting the Markdown verbatim."
                .to_string(),
        );
    }
    if document_flags.0 {
        document_warnings.push(audit_warning(
            "document_encoding",
            AuditSeverity::Warning,
            "The extracted text shows signs of encoding damage on at least one page.",
            None,
        ));
        document_recommendations.push(
            "Do not publish or index the Markdown until the flagged encoding-damaged pages are reviewed."
                .to_string(),
        );
    }
    if suspicious_spacing_page_count > 0 {
        document_warnings.push(audit_warning(
            "document_spacing_review",
            AuditSeverity::Warning,
            "At least one page has suspicious text spacing decisions that can affect Markdown/RAG quality.",
            None,
        ));
        document_recommendations.push(
            "Review page spacing audit samples before publishing or indexing the affected Markdown."
                .to_string(),
        );
    }

    pages_requiring_attention.sort_unstable();
    pages_requiring_attention.dedup();
    confidence = confidence.clamp(0.05, 0.99);

    let furniture_blocks = pages
        .iter()
        .flatten()
        .filter(|block| block.semantic_role.as_deref() == Some("furniture"))
        .count();

    let mut audit = DocumentAudit {
        confidence,
        readiness_score: 0.0,
        furniture_blocks,
        pages_requiring_attention,
        suspicious_encoding: document_flags.0,
        suspicious_reading_order: document_flags.1,
        suspicious_tables: document_flags.2,
        suspicious_math: document_flags.4,
        ocr_recommended: document_flags.3,
        warnings: document_warnings,
        recommendations: document_recommendations,
        pages: page_audits,
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    audit.page_router = Some(classify_pages_from_audits(audit.pages.as_slice()));
    audit.readiness_score = compute_readiness_score(&audit);
    audit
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
    prepared: PreparedDocumentRecords,
    options: &oximd_core::Options,
    include_structured: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
    struct_tree_used: bool,
    coarse_analysis: Option<&PdfAnalysis>,
) -> Result<CompiledDocumentOutputs, Error> {
    let large_document_scale = prepared.large_document_scale;
    let mut prose_column_demotions = prepared.prose_column_demotions;
    let phase = Instant::now();
    let routing_profile = classify_document_routing_records(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        4usize,
        options.heading_size_ratio,
        options.caps_to_headings,
    );
    log_phase_timing("compile.routing", phase);
    let phase = Instant::now();
    let processed = apply_structured_pre_render_processors(
        prepared.transformed.as_slice(),
        &routing_profile,
        should_preserve_book_context_for_content_mode(options.content_mode.as_str()),
    );
    log_phase_timing("compile.pre_render", phase);
    let mut processed = reorder_structured_document_for_reading(processed);

    let phase = Instant::now();
    if !large_document_scale {
        processed = reorder_structured_document_for_reading(processed);
        prose_column_demotions += demote_mirrored_diagram_table_blocks(processed.as_mut_slice());
        normalize_structural_table_metadata_in_place(processed.as_mut_slice());
    }
    log_phase_timing("compile.table_cleanup", phase);
    let phase = Instant::now();
    let (markdown, outline_applied) = render_document_markdown_records_with_flags(
        processed.as_slice(),
        prepared.body_sizes.as_slice(),
        4usize,
        options.heading_size_ratio,
        options.caps_to_headings,
        options.insert_page_breaks,
        pdf_outline,
    );
    log_phase_timing("compile.render_markdown", phase);
    let phase = Instant::now();
    let mut audit = build_document_audit_records_with_images(
        processed.as_slice(),
        prepared.body_sizes.as_slice(),
        coarse_analysis,
        prepared.page_images.as_slice(),
    );
    attach_table_honesty_audit(
        &mut audit,
        processed.as_slice(),
        prose_column_demotions,
        large_document_scale,
        Some(markdown.as_str()),
    );
    audit.outline_applied = outline_applied;
    audit.struct_tree_used = struct_tree_used;
    let furniture: Vec<&str> = [prepared.header.as_deref(), prepared.footer.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if let Some(coverage) = text_coverage::measure_text_coverage(
        prepared.source_pages.as_slice(),
        furniture.as_slice(),
        markdown.as_str(),
    ) {
        text_coverage::apply_text_coverage(&mut audit, coverage);
    }
    normalize_document_audit_confidence(&mut audit);
    log_phase_timing("compile.audit", phase);
    if !include_structured {
        return Ok(CompiledDocumentOutputs {
            markdown,
            json_text: None,
            chunks_text: None,
            audit_text: None,
            audit: Some(audit),
            large_document_scale,
        });
    }

    let audit_text = if options.export_audit {
        Some(serialize_document_audit_json(&audit)?)
    } else {
        None
    };
    if !options.export_json && !options.export_chunks {
        return Ok(CompiledDocumentOutputs {
            markdown,
            json_text: None,
            chunks_text: None,
            audit_text,
            audit: Some(audit),
            large_document_scale,
        });
    }
    let page_routing = classify_page_routing_records(processed.as_slice(), Some(&audit));
    let artifacts = compile_structured_document_records(StructuredCompileRequest {
        pages: processed.as_slice(),
        page_body_sizes: prepared.body_sizes.as_slice(),
        header: prepared.header.as_deref(),
        footer: prepared.footer.as_deref(),
        profile: options.profile.as_str(),
        ocr_mode: options.ocr_mode.as_str(),
        ocr_backend: options.ocr_backend.as_str(),
        preview_only: options.preview_only,
        routing_profile,
        page_routing,
        max_heading_levels: 4,
        heading_size_ratio: options.heading_size_ratio,
        caps_to_headings: options.caps_to_headings,
        audit: Some(audit.clone()),
        pdf_outline,
    })?;
    let (json_text, chunks_text) = export_structured_document_with_chunk_controls_crate(
        &artifacts.document,
        options.chunk_max_chars,
        options.chunk_max_tokens,
        options.ai_rag,
        options.chunk_merge_peers,
    )
    .map_err(|err| err.to_string())?;
    if let Some(error) = strict_embed_error(chunks_text.as_str(), options) {
        return Err(error.into());
    }
    Ok(CompiledDocumentOutputs {
        markdown,
        json_text: Some(json_text),
        chunks_text: Some(chunks_text),
        audit_text,
        audit: Some(audit),
        large_document_scale,
    })
}

fn attach_table_honesty_audit(
    audit: &mut DocumentAudit,
    pages: &[StructuredPageRecord],
    prose_column_demotions: usize,
    large_document_scale: bool,
    markdown: Option<&str>,
) {
    let mut grid_blocks = 0usize;
    let mut grid_rows = 0usize;
    for page in pages {
        for block in page {
            if let Some(grid) = block.table_grid.as_ref() {
                grid_blocks += 1;
                grid_rows += grid.len();
            }
        }
    }
    audit.table_honesty = Some(oximd_core::TableHonestyAuditOut {
        schema_version: oximd_core::TABLE_HONESTY_SCHEMA_VERSION.to_string(),
        grid_blocks,
        grid_rows,
        prose_column_demotions,
        md_pipe_rows: markdown.map(oximd_core::count_markdown_pipe_rows),
        large_document_scale,
    });
}

fn compile_extracted_document_outputs_for_request(
    extracted: Vec<Vec<StructuredBlockInput>>,
    options: &oximd_core::Options,
    include_structured: bool,
) -> Result<CompiledDocumentOutputs, Error> {
    let prepared = prepare_document_records(extracted, options)?;
    compile_prepared_document_outputs(prepared, options, include_structured, &[], false, None)
}

fn compile_extracted_document_outputs_for_request_with_outline(
    extracted: Vec<Vec<StructuredBlockInput>>,
    page_images: Vec<oximd_core::PageSignals>,
    options: &oximd_core::Options,
    include_structured: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
    struct_tree_used: bool,
) -> Result<CompiledDocumentOutputs, Error> {
    let mut prepared = prepare_document_records(extracted, options)?;
    prepared.page_images = page_images;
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
    extracted: Vec<Vec<StructuredBlockInput>>,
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
    let document =
        extract_native_document_from_pdf_path(input_pdf, pdf_password, options.preview_only)?;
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

pub fn normalize_document_audit_confidence(audit: &mut DocumentAudit) {
    audit.confidence = audit.confidence.clamp(0.05, 0.99);
    audit.pages_requiring_attention.sort_unstable();
    audit.pages_requiring_attention.dedup();
    for page in &mut audit.pages {
        page.confidence = page.confidence.clamp(0.05, 0.99);
    }
}

fn serialize_document_audit_json(audit: &DocumentAudit) -> Result<String, Error> {
    let mut value = serde_json::to_value(audit).map_err(|err| err.to_string())?;
    if let serde_json::Value::Object(ref mut object) = value {
        object.insert(
            "confidence".to_string(),
            audit_metric_json_value(audit.confidence),
        );
        if let Some(average) = audit_average_page_confidence(audit) {
            object.insert(
                "average_page_confidence".to_string(),
                audit_metric_json_value(average),
            );
        }
        if let Some(reliable) = audit_reliable_page_confidence(audit) {
            object.insert(
                "reliable_page_confidence".to_string(),
                audit_metric_json_value(reliable),
            );
        }
        object.insert(
            "low_confidence_pages".to_string(),
            serde_json::json!(audit_low_confidence_pages(audit)),
        );
        let adjustment_reason = audit_confidence_adjustment_reason(audit);
        object.insert(
            "confidence_is_adjusted".to_string(),
            serde_json::json!(adjustment_reason.is_some()),
        );
        object.insert("confidence_is_capped".to_string(), serde_json::json!(false));
        if let Some(reason) = adjustment_reason {
            object.insert(
                "confidence_adjustment_reason".to_string(),
                serde_json::json!(reason),
            );
        }
    }
    serde_json::to_string_pretty(&value).map_err(|err| Error::Conversion(err.to_string()))
}

fn audit_metric_json_value(value: f64) -> serde_json::Value {
    let rounded = if value.is_finite() {
        (value * 1_000_000.0).round() / 1_000_000.0
    } else {
        0.0
    };
    serde_json::json!(rounded)
}

fn document_text_layer_untrusted_for_ai(
    total_pages: usize,
    average_page_confidence: f64,
    attention_page_count: usize,
    low_confidence_page_count: usize,
    suspicious_encoding_page_count: usize,
    suspicious_spacing_page_count: usize,
    ocr_needed_page_count: usize,
) -> bool {
    if total_pages < 8 {
        return false;
    }
    let ratio = |count: usize| count as f64 / total_pages as f64;
    let attention_ratio = ratio(attention_page_count);
    let low_ratio = ratio(low_confidence_page_count);
    let encoding_ratio = ratio(suspicious_encoding_page_count);
    let spacing_ratio = ratio(suspicious_spacing_page_count);
    let ocr_ratio = ratio(ocr_needed_page_count);

    (average_page_confidence < 0.70 && attention_ratio >= 0.50 && ocr_ratio < 0.25)
        || (low_ratio >= 0.30 && (encoding_ratio >= 0.01 || spacing_ratio >= 0.05))
        || (encoding_ratio >= 0.05 && low_ratio >= 0.20)
        || spacing_ratio >= 0.25
}

#[allow(clippy::too_many_arguments)]
fn apply_document_risk_confidence_adjustments(
    confidence: f64,
    total_pages: usize,
    document_flags: (bool, bool, bool, bool, bool),
    document_needs_ocr: bool,
    ocr_needed_page_count: usize,
    suspicious_encoding_page_count: usize,
    reading_order_page_count: usize,
    suspicious_table_page_count: usize,
    high_risk_table_page_count: usize,
    suspicious_math_page_count: usize,
    suspicious_spacing_page_count: usize,
    has_attention_pages: bool,
) -> f64 {
    if total_pages == 0 {
        return confidence.clamp(0.05, 0.99);
    }
    if document_needs_ocr {
        return confidence.min(0.55).clamp(0.05, 0.99);
    }

    let mut adjusted = confidence;
    if document_flags.3 {
        adjusted -=
            proportional_document_penalty(ocr_needed_page_count, total_pages, 0.02, 0.22, 0.10);
    }
    if document_flags.0 {
        adjusted -= proportional_document_penalty(
            suspicious_encoding_page_count,
            total_pages,
            0.02,
            0.25,
            0.12,
        );
    }
    if document_flags.1 {
        adjusted -=
            proportional_document_penalty(reading_order_page_count, total_pages, 0.02, 0.18, 0.12);
    }
    if document_flags.2 && has_attention_pages {
        let table_pages = high_risk_table_page_count.max(suspicious_table_page_count);
        adjusted -= proportional_document_penalty(table_pages, total_pages, 0.01, 0.10, 0.08);
    }
    if document_flags.4 {
        adjusted -= proportional_document_penalty(
            suspicious_math_page_count,
            total_pages,
            0.01,
            0.08,
            0.07,
        );
    }
    if suspicious_spacing_page_count > 0 {
        adjusted -= proportional_document_penalty(
            suspicious_spacing_page_count,
            total_pages,
            0.01,
            0.08,
            0.06,
        );
    }
    adjusted.clamp(0.05, 0.99)
}

fn proportional_document_penalty(
    affected_pages: usize,
    total_pages: usize,
    base: f64,
    scale: f64,
    max_penalty: f64,
) -> f64 {
    if affected_pages == 0 || total_pages == 0 {
        return 0.0;
    }
    let ratio = affected_pages as f64 / total_pages as f64;
    (base + ratio * scale).min(max_penalty)
}

fn front_matter_only_ocr_pages(pages: &[PageAudit], document_text_chars: usize) -> bool {
    if pages.is_empty() || document_text_chars < 800 {
        return false;
    }
    let ocr_pages = pages
        .iter()
        .filter(|page| page.needs_ocr)
        .collect::<Vec<_>>();
    if ocr_pages.is_empty() || ocr_pages.iter().any(|page| page.page > 3) {
        return false;
    }
    pages
        .iter()
        .any(|page| !page.needs_ocr && page.confidence >= 0.75 && page.text_chars >= 500)
}

const BLOCKING_OCR_PAGE_SHARE: f64 = 0.25;
const DOCUMENT_ENCODING_PAGE_SHARE: f64 = 0.1;
const SCANNED_PAGE_MAX_TEXT_CHARS: usize = 40;
const SCANNED_IMAGE_COVERAGE: f64 = 0.3;
const MIN_USABLE_NATIVE_TEXT_CHARS: usize = 800;

fn has_blocking_ocr_need(audit: &DocumentAudit) -> bool {
    if audit.ocr_recommended {
        return true;
    }
    let document_text_chars = audit
        .pages
        .iter()
        .map(|page| page.text_chars)
        .sum::<usize>();
    let ocr_pages = ocr_page_numbers(audit);
    if ocr_pages.is_empty()
        || front_matter_only_ocr_pages(audit.pages.as_slice(), document_text_chars)
    {
        return false;
    }
    let page_count = audit.pages.len().max(1);
    document_text_chars < MIN_USABLE_NATIVE_TEXT_CHARS
        || ocr_pages.len() as f64 >= BLOCKING_OCR_PAGE_SHARE * page_count as f64
}

fn ocr_page_numbers(audit: &DocumentAudit) -> std::collections::BTreeSet<usize> {
    let routed = audit.page_router.iter().flat_map(|router| {
        router
            .pages
            .iter()
            .filter(|route| {
                route.decision == oximd_core::OcrDecision::ForcePage
                    || route
                        .reasons
                        .iter()
                        .any(|reason| reason == oximd_core::REASON_FORCE_PAGE_UNRESOLVED)
            })
            .map(|route| route.page)
    });
    audit
        .pages
        .iter()
        .filter(|page| page.needs_ocr)
        .map(|page| page.page)
        .chain(routed)
        .collect()
}

fn page_has_blocking_low_confidence(audit: &DocumentAudit, page: &PageAudit) -> bool {
    if page.confidence >= 0.55 {
        return false;
    }
    if page.needs_ocr && !has_blocking_ocr_need(audit) {
        return false;
    }
    let document_text_chars = audit
        .pages
        .iter()
        .map(|page| page.text_chars)
        .sum::<usize>();
    !(page.needs_ocr
        && page.page <= 3
        && front_matter_only_ocr_pages(audit.pages.as_slice(), document_text_chars))
}

pub fn inspect_layout_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
) -> Result<LayoutInspectDocument, Error> {
    let document =
        extract_native_document_from_pdf_path(input_pdf, pdf_password, options.preview_only)?;
    let prepared = prepare_document_records(document.pages, options)?;
    let mut audit = build_document_audit_records_with_images(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        None,
        &document.page_signals,
    );
    normalize_document_audit_confidence(&mut audit);
    let routing_profile = classify_document_routing_records(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        4usize,
        options.heading_size_ratio,
        options.caps_to_headings,
    );
    let page_routing = classify_page_routing_records(prepared.transformed.as_slice(), Some(&audit));
    let pdf_outline = document.outline;
    let artifacts = compile_structured_document_records(StructuredCompileRequest {
        pages: prepared.transformed.as_slice(),
        page_body_sizes: prepared.body_sizes.as_slice(),
        header: prepared.header.as_deref(),
        footer: prepared.footer.as_deref(),
        profile: options.profile.as_str(),
        ocr_mode: options.ocr_mode.as_str(),
        ocr_backend: options.ocr_backend.as_str(),
        preview_only: options.preview_only,
        routing_profile,
        page_routing: page_routing.clone(),
        max_heading_levels: 4,
        heading_size_ratio: options.heading_size_ratio,
        caps_to_headings: options.caps_to_headings,
        audit: Some(audit.clone()),
        pdf_outline: pdf_outline.as_slice(),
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
                    kind: block.kind.clone(),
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
    let compiled =
        extract_native_document_with_text_fallback(input_pdf, pdf_password, options.preview_only)
            .and_then(|document| {
                let block_count = document.pages.iter().map(Vec::len).sum();
                compile_extracted_document_outputs_for_request_with_outline(
                    document.pages,
                    document.page_signals,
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
    let document =
        extract_native_document_with_text_fallback(input_pdf, pdf_password, options.preview_only)?;
    let outputs = compile_extracted_document_outputs_for_request_with_outline(
        document.pages,
        document.page_signals,
        options,
        should_compile_sidecar_analysis(options),
        document.outline.as_slice(),
        document.struct_tree_used,
    )?;
    write_outputs(input_pdf, pdf_password, paths, options, outputs)
}

fn compile_pdf_document_outputs_with_tesseract_from_path_to_files(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
    probe_pages: usize,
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

    let use_ocr = match mode.as_str() {
        "off" => false,
        "force" | "tesseract" => true,
        "auto" => needs_ocr_probe_crate(input_pdf, pdf_password, probe_pages)?,
        _ => false,
    };
    if !use_ocr {
        return compile_pdf_document_outputs_from_path_to_files(
            input_pdf,
            pdf_password,
            paths,
            options,
        );
    }

    let tmpdir = native_temp_dir_impl("oximd_tesseract")?;
    let result = (|| -> Result<String, Error> {
        let mut resolved_options = options.clone();
        resolved_options.ocr_backend = EffectiveOcrBackend::Tesseract.as_str().to_string();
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
        write_outputs(input_pdf, pdf_password, paths, &resolved_options, outputs)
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

fn document_audit_text_layer_untrusted_for_ai(audit: &DocumentAudit) -> bool {
    let total_pages = audit.pages.len();
    let average = audit_average_page_confidence(audit).unwrap_or(audit.confidence);
    let low_confidence_page_count = audit_low_confidence_pages(audit).len();
    let suspicious_encoding_page_count = audit
        .pages
        .iter()
        .filter(|page| page.suspicious_encoding)
        .count();
    let suspicious_spacing_page_count = audit
        .pages
        .iter()
        .filter(|page| page.spacing.confidence < 0.70)
        .count();
    let ocr_needed_page_count = audit.pages.iter().filter(|page| page.needs_ocr).count();
    document_text_layer_untrusted_for_ai(
        total_pages,
        average,
        audit.pages_requiring_attention.len(),
        low_confidence_page_count,
        suspicious_encoding_page_count,
        suspicious_spacing_page_count,
        ocr_needed_page_count,
    )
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
    } = extract_native_document_from_pdf_path(input_pdf, pdf_password, options.preview_only)?;
    let prepared = prepare_document_records(native_pages.clone(), options)?;
    let mut audit = build_document_audit_records_with_images(
        prepared.transformed.as_slice(),
        prepared.body_sizes.as_slice(),
        None,
        &page_images,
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

    if selected_page_indexes.is_empty() {
        let outputs = compile_prepared_document_outputs(
            prepared,
            options,
            should_compile_sidecar_analysis(options),
            pdf_outline.as_slice(),
            struct_tree_used,
            None,
        )?;
        return write_outputs(input_pdf, pdf_password, paths, options, outputs);
    }

    let tmpdir = native_temp_dir_impl("oximd_tesseract_selective")?;
    let result = (|| -> Result<String, Error> {
        let ocr_pages = extract_selected_tesseract_pages_from_pdf_path(
            input_pdf,
            pdf_password,
            &selected_page_indexes,
            &tmpdir,
            TesseractExtractionOptions {
                preview_only: options.preview_only,
                language: options.ocr_language.as_deref(),
                tessdata_dir: options.tesseract_data_dir.as_deref(),
            },
        )?;
        for (page_index, page_struct) in ocr_pages {
            if page_struct.is_empty() {
                continue;
            }
            if let Some(native_page) = native_pages.get_mut(page_index) {
                *native_page = page_struct;
            }
        }
        let mut resolved_options = options.clone();
        resolved_options.ocr_backend = EffectiveOcrBackend::Tesseract.as_str().to_string();
        let outputs = compile_extracted_document_outputs_for_request_with_outline(
            native_pages,
            page_images,
            &resolved_options,
            should_compile_sidecar_analysis(&resolved_options),
            pdf_outline.as_slice(),
            struct_tree_used,
        )?;
        write_outputs(input_pdf, pdf_password, paths, &resolved_options, outputs)
    })();
    let _ = fs::remove_dir_all(&tmpdir);
    result
}

fn write_outputs(
    input_pdf: &str,
    pdf_password: Option<&str>,
    paths: ConvertPathsBorrowed<'_>,
    options: &oximd_core::Options,
    outputs: CompiledDocumentOutputs,
) -> Result<String, Error> {
    let CompiledDocumentOutputs {
        markdown,
        json_text,
        chunks_text,
        audit_text,
        audit,
        large_document_scale,
    } = outputs;
    let image_refs = if options.export_images {
        export_pdf_images_crate(
            input_pdf,
            pdf_password,
            paths.output_md,
            options.preview_only,
        )?
    } else {
        remove_stale_image_assets(paths.output_md)?;
        Vec::new()
    };
    let phase = Instant::now();
    let mut finalized = finalize_markdown_output_with_options_crate(
        &markdown,
        options.defragment_short,
        options.orphan_max_len,
        finalize_options_for_routing_profile_scaled(
            options.content_mode.as_str(),
            large_document_scale,
        ),
    );
    log_phase_timing("finalize.render_crate", phase);
    finalized = apply_format_independent_cleanups(finalized.as_str());

    finalized = finalized.trim().to_string();
    let phase = Instant::now();
    finalized = oximd_markdown::label_code_fences(&finalized);
    log_phase_timing("finalize.label_code_fences", phase);
    if let Some(audit) = audit.as_ref() {
        finalized = prepend_extraction_quality_notice(finalized.as_str(), audit, options);
    }
    if !image_refs.is_empty() {
        finalized = append_image_refs_text(&finalized, &image_refs);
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

fn strict_quality_error(
    audit: Option<&DocumentAudit>,
    options: &oximd_core::Options,
) -> Option<String> {
    if !options.strict_quality {
        return None;
    }
    let audit = audit?;
    let signals = strict_quality_blocking_signals(audit);
    if signals.is_empty() {
        return None;
    }

    let pages = summarize_attention_pages(audit.pages_requiring_attention.as_slice())
        .unwrap_or_else(|| "none".to_string());
    let action = if has_blocking_ocr_need(audit) {
        recommended_ocr_action(options)
    } else {
        "review the audit JSON and source PDF before publishing or indexing this Markdown"
            .to_string()
    };

    Some(format!(
        "strict quality gate failed: confidence {:.2}; blocking signals: {}; pages requiring attention: {pages}; recommended action: {action}",
        audit.confidence,
        signals.join(", ")
    ))
}

fn strict_embed_error(chunks_text: &str, options: &oximd_core::Options) -> Option<String> {
    if !options.strict_embed {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(chunks_text).ok()?;
    let gate = value
        .get("embed_gate")
        .or_else(|| value.pointer("/source/embed_gate"))?;
    let refuse = gate.get("refuse_to_embed")?.as_bool().unwrap_or(false);
    if !refuse {
        return None;
    }
    let readiness = gate
        .get("readiness_score")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let reasons = gate
        .get("reason_codes")
        .and_then(|v| v.as_array())
        .map(|codes| {
            codes
                .iter()
                .filter_map(|code| code.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "refuse_to_embed".to_string());
    Some(format!(
        "strict embed gate failed: readiness {readiness:.2}; reason_codes: {reasons}"
    ))
}

fn strict_quality_blocking_signals(audit: &DocumentAudit) -> Vec<&'static str> {
    let mut signals = Vec::new();
    if audit.confidence < 0.75 {
        signals.push("low_confidence");
    }
    if has_blocking_ocr_need(audit) {
        signals.push("ocr_recommended");
    }
    if audit.suspicious_encoding {
        signals.push("encoding_suspect");
    }
    if audit.suspicious_reading_order {
        signals.push("reading_order_suspect");
    }
    if audit
        .pages
        .iter()
        .any(|page| page_has_blocking_low_confidence(audit, page))
    {
        signals.push("page_confidence_critical");
    }
    if audit
        .pages
        .iter()
        .any(|page| page.spacing.confidence < 0.45)
    {
        signals.push("spacing_confidence_critical");
    }
    signals
}

fn prepend_extraction_quality_notice(
    markdown: &str,
    audit: &DocumentAudit,
    options: &oximd_core::Options,
) -> String {
    let signals = extraction_quality_notice_signals(audit);
    if !document_is_unreliable(audit) {
        return markdown.to_string();
    }

    let pages = summarize_attention_pages(audit.pages_requiring_attention.as_slice());
    let needs_ocr = has_blocking_ocr_need(audit);
    let adjustment_reason = audit_confidence_adjustment_reason(audit);
    let title = if needs_ocr {
        "OxiMD OCR-required extraction"
    } else if adjustment_reason.is_some() {
        "OxiMD risk-adjusted extraction"
    } else if audit.confidence < 0.75 || audit.suspicious_encoding {
        "OxiMD low-confidence extraction"
    } else {
        "OxiMD quality review recommended"
    };
    let detail = if needs_ocr {
        "This Markdown may contain OCR/text-extraction garbage."
    } else if audit.suspicious_encoding {
        "This Markdown has localized text-layer or encoding risk flags."
    } else {
        "This Markdown may contain layout, spacing, table, or reading-order errors."
    };
    let recommended_action = if needs_ocr && options.ocr_mode.eq_ignore_ascii_case("off") {
        recommended_ocr_action(options)
    } else if needs_ocr {
        format!(
            "Review the OCR output and flagged pages before using this Markdown for final reading or AI/RAG indexing. Current OCR backend: `{}`. If text language looks wrong, rerun with {}; use `oximd --ocr-doctor` to verify backend and language data.",
            ocr_backend_cli_arg(options),
            ocr_language_guidance(options)
        )
    } else if audit.suspicious_encoding {
        "Compare the flagged pages against the source PDF; consider OCR only if the embedded text layer is corrupted.".to_string()
    } else {
        "Review the flagged pages and audit JSON before using this Markdown for final reading or AI/RAG indexing.".to_string()
    };

    let mut notice = String::new();
    notice.push_str("> [!WARNING]\n");
    notice.push_str(&format!(
        "> {title}: {} {detail}\n",
        confidence_notice(audit)
    ));
    notice.push_str(&format!("> Signals: {}.\n", signals.join(", ")));
    if let Some(pages) = pages {
        notice.push_str(&format!("> Pages requiring attention: {pages}.\n"));
    }
    let low_confidence_pages = audit_low_confidence_pages(audit);
    if let Some(pages) = summarize_attention_pages(low_confidence_pages.as_slice()) {
        notice.push_str(&format!("> Low-confidence pages: {pages}.\n"));
    }
    notice.push_str(&format!("> Recommended action: {recommended_action}\n\n"));

    if markdown.trim().is_empty() {
        notice.trim_end().to_string()
    } else {
        format!("{notice}{}", markdown.trim_start())
    }
}

fn document_is_unreliable(audit: &DocumentAudit) -> bool {
    audit.confidence < 0.75 || audit.suspicious_encoding || has_blocking_ocr_need(audit)
}

fn recommended_ocr_action(options: &oximd_core::Options) -> String {
    format!(
        "Rerun with `--ocr auto {}` and {}; run `oximd --ocr-doctor` first if the backend or language data is missing.",
        ocr_backend_cli_arg(options),
        ocr_language_guidance(options)
    )
}

fn ocr_backend_cli_arg(options: &oximd_core::Options) -> String {
    format!(
        "--ocr-backend {}",
        normalized_cli_value(options.ocr_backend.as_str(), "auto")
    )
}

fn ocr_language_guidance(options: &oximd_core::Options) -> String {
    options
        .ocr_language
        .as_deref()
        .map(str::trim)
        .filter(|language| !language.is_empty())
        .map(|language| format!("`--ocr-lang {language}`"))
        .unwrap_or_else(|| {
            "set `--ocr-lang <lang>` (for Portuguese/English books, use `--ocr-lang por+eng`)"
                .to_string()
        })
}

fn normalized_cli_value<'a>(value: &'a str, default_value: &'a str) -> &'a str {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        default_value
    } else {
        trimmed
    }
}

fn confidence_notice(audit: &DocumentAudit) -> String {
    let Some(reason) = audit_confidence_adjustment_reason(audit) else {
        return format!("confidence {:.2}.", audit.confidence);
    };
    let average = audit_average_page_confidence(audit).unwrap_or(audit.confidence);
    let low_pages = audit_low_confidence_pages(audit).len();
    format!(
        "trust {:.2} (page average {:.2}, adjusted for {reason_label}; low-confidence pages: {low_pages}).",
        audit.confidence,
        average,
        reason_label = confidence_adjustment_reason_label(reason),
    )
}

fn confidence_adjustment_reason_label(reason: &str) -> &'static str {
    match reason {
        "blocking_ocr_or_unusable_text" => "blocking OCR or unusable native text",
        "document_risk_adjustment" => "document risk flags",
        "low_confidence_pages" => "low-confidence pages",
        _ => "risk-adjusted document scoring",
    }
}

fn extraction_quality_notice_signals(audit: &DocumentAudit) -> Vec<&'static str> {
    let mut signals = Vec::new();
    if audit.confidence < 0.75 {
        signals.push("low_confidence");
    }
    if has_blocking_ocr_need(audit) {
        signals.push("ocr_recommended");
    }
    if audit.suspicious_encoding {
        signals.push("encoding_suspect");
    }
    if audit.suspicious_reading_order {
        signals.push("reading_order_review");
    }
    if audit.suspicious_tables {
        signals.push("table_review");
    }
    if audit.suspicious_math {
        signals.push("math_review");
    }
    if audit
        .pages
        .iter()
        .any(|page| page.spacing.confidence < 0.70)
    {
        signals.push("spacing_review");
    }
    signals
}

fn summarize_attention_pages(pages: &[usize]) -> Option<String> {
    if pages.is_empty() {
        return None;
    }
    let shown = pages
        .iter()
        .take(12)
        .map(|page| page.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if pages.len() > 12 {
        Some(format!("{shown}, ... (+{} more)", pages.len() - 12))
    } else {
        Some(shown)
    }
}

fn remove_stale_image_assets(output_md: &str) -> Result<(), Error> {
    let Some(assets_dir) = image_assets_dir_for_markdown(output_md) else {
        return Ok(());
    };
    if assets_dir.is_dir() {
        fs::remove_dir_all(&assets_dir)?;
    }
    Ok(())
}

fn image_assets_dir_for_markdown(output_md: &str) -> Option<PathBuf> {
    let output_path = Path::new(output_md);
    let stem = output_path.file_stem()?.to_str()?;
    Some(output_path.with_file_name(format!("{stem}_assets")))
}

fn contains_explicit_latex(text: &str) -> bool {
    has_paired_latex_dollar_delimiters(text)
        || text.contains("\\(")
        || text.contains("\\)")
        || text.contains("\\[")
        || text.contains("\\]")
        || (text.contains("\\begin{") && text.contains('}'))
}

fn has_paired_latex_dollar_delimiters(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut dollar_positions = Vec::new();

    for (index, ch) in chars.iter().enumerate() {
        if *ch == '$' && (index == 0 || chars[index - 1] != '\\') {
            dollar_positions.push(index);
        }
    }

    for pair in dollar_positions.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if end == start + 1 {
            return true;
        }
        if chars[start + 1..end].iter().any(|ch| !ch.is_whitespace()) {
            return true;
        }
    }

    false
}

fn has_explicit_math_markers(text: &str) -> bool {
    contains_explicit_latex(text)
        || text.contains('=')
        || text.contains('^')
        || text.contains('∫')
        || text.contains('∑')
        || text.contains('√')
        || text.contains('≤')
        || text.contains('≥')
}

fn is_explicit_math_line(text: &str) -> bool {
    if ACCOUNTING_REF_FORMULA_RE.is_match(text.trim()) {
        return false;
    }
    if contains_explicit_latex(text) {
        return true;
    }
    if text.contains('∫')
        || text.contains('∑')
        || text.contains('√')
        || text.contains('≤')
        || text.contains('≥')
    {
        return true;
    }
    has_explicit_math_markers(text) && math_density(text) >= 0.25
}

fn math_density(text: &str) -> f64 {
    let mut non_space = 0usize;
    let mut math_chars = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        non_space += 1;
        if ch.is_ascii_digit()
            || matches!(
                ch,
                '=' | '+'
                    | '-'
                    | '*'
                    | '/'
                    | '<'
                    | '>'
                    | '^'
                    | '_'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '±'
                    | '×'
                    | '÷'
            )
        {
            math_chars += 1;
        }
    }
    if non_space == 0 {
        0.0
    } else {
        math_chars as f64 / non_space as f64
    }
}

fn looks_math_heavy_inline(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && detect_math_signal_crate(trimmed)
        && (contains_explicit_latex(trimmed) || math_density(trimmed) >= 0.30)
}

fn is_display_candidate(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("$$") && trimmed.ends_with("$$") {
        return true;
    }
    contains_explicit_latex(trimmed) && math_density(trimmed) >= 0.35 && trimmed.len() <= 120
}

fn annotate_math_document_records(pages: &[StructuredPageRecord]) -> StructuredDocumentRecord {
    pages
        .par_iter()
        .map(|page| {
            let mut page = page.clone();
            for block in &mut page {
                if block.table_grid.is_some() || block_is_codeish_for_routing(block) {
                    continue;
                }
                for line in &mut block.lines {
                    let raw = line.text.trim();
                    if raw.is_empty() {
                        continue;
                    }
                    let line_mono_ratio = line_monospace_ratio_native(line);
                    let (is_code_line, is_strong_code_line) =
                        code_line_flags_native(raw, line_mono_ratio);
                    if is_code_line || is_strong_code_line {
                        continue;
                    }
                    if looks_table_like_numeric_row(raw) {
                        continue;
                    }
                    if contains_explicit_latex(raw) {
                        line.math_kind = Some(if is_display_candidate(raw) {
                            "display".to_string()
                        } else {
                            "inline".to_string()
                        });
                        line.math_tex = Some(raw.to_string());
                    } else if is_display_candidate(raw) {
                        line.math_kind = Some("display".to_string());
                        line.math_tex = Some(raw.to_string());
                    } else if looks_math_heavy_inline(raw) {
                        line.math_kind = Some("inline".to_string());
                        line.math_tex = Some(raw.to_string());
                    }
                }
            }
            page
        })
        .collect()
}

fn estimate_body_sizes_from_structured_document_records(
    pages: &[StructuredPageRecord],
) -> Vec<f64> {
    pages
        .iter()
        .map(|page| {
            let sizes: Vec<f64> = page
                .iter()
                .flat_map(|block| block.line_sizes.iter().copied())
                .filter(|size| *size > 0.0)
                .collect();
            let median = median_size(sizes);
            if median > 0.0 { median } else { 11.0 }
        })
        .collect()
}

fn structured_plan_from_records_with_flags(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> (StructuredPlanPages, bool) {
    let (profile_body_size, profile_heading_sizes) =
        build_document_profile_from_structured_records_crate(
            pages,
            page_body_sizes,
            max_heading_levels,
        );

    let mut all_page_semantics: Vec<Vec<BlockSemanticsNative>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
            let mut page_semantics: Vec<BlockSemanticsNative> = page
                .iter()
                .map(|block| {
                    let mut semantics = classify_block_native(BlockClassificationInput {
                        text: block.text.as_str(),
                        raw_lines: block.raw_lines.as_slice(),
                        line_sizes: block.line_sizes.as_slice(),
                        is_structural_table: block
                            .table_grid
                            .as_ref()
                            .map(|grid| !grid.is_empty())
                            .unwrap_or(false),
                        page_body_size,
                        profile_body_size,
                        profile_heading_sizes: &profile_heading_sizes,
                        heading_size_ratio,
                        caps_to_headings,
                        page_index,
                    });
                    apply_materialized_semantic_role_native(block, &mut semantics);
                    semantics
                })
                .collect();
            normalize_page_semantics_for_document_context_native(
                page,
                page_semantics.as_mut_slice(),
                PageHeadingScaleNative {
                    page_body_size,
                    profile_body_size,
                    profile_heading_sizes: &profile_heading_sizes,
                    heading_size_ratio,
                    caps_to_headings,
                    page_index,
                },
            );
            page_semantics
        })
        .collect();

    let mut page_contexts: Vec<PageDocumentContextNative> = pages
        .iter()
        .enumerate()
        .map(|(page_index, page)| {
            page_document_context_native(
                page_index,
                page,
                all_page_semantics[page_index].as_slice(),
            )
        })
        .collect();

    let repeated_heading_styles = collect_repeated_heading_style_counts_native(
        pages,
        page_body_sizes,
        all_page_semantics.as_slice(),
        page_contexts.as_slice(),
    );

    if !repeated_heading_styles.is_empty() {
        for (page_index, (page, page_semantics)) in
            pages.iter().zip(all_page_semantics.iter_mut()).enumerate()
        {
            let context = page_contexts.get(page_index).copied().unwrap_or_default();
            if context.probable_toc || context.probable_front_matter {
                continue;
            }
            let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
            for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
                if let Some(promoted) = promote_repeated_heading_style_native(
                    block,
                    semantics,
                    page_body_size,
                    profile_body_size,
                    &profile_heading_sizes,
                    caps_to_headings,
                    &repeated_heading_styles,
                ) {
                    *semantics = promoted;
                }
            }
        }
        page_contexts = pages
            .iter()
            .enumerate()
            .map(|(page_index, page)| {
                page_document_context_native(
                    page_index,
                    page,
                    all_page_semantics[page_index].as_slice(),
                )
            })
            .collect();
    }

    promote_standalone_bold_titles_native(
        pages,
        all_page_semantics.as_mut_slice(),
        page_contexts.as_slice(),
    );
    normalize_document_heading_levels_native(
        all_page_semantics.as_mut_slice(),
        page_contexts.as_slice(),
    );
    let outline_applied_count = outline_hierarchy::apply_pdf_outline_heading_levels(
        pages,
        &mut all_page_semantics,
        pdf_outline,
    );
    tagged_roles::apply_tagged_heading_roles(pages, &mut all_page_semantics);
    let outline_applied = outline_applied_count > 0;
    let _prose_demoted = outline_hierarchy::late_demote_unanchored_prose_headings(
        pages,
        &mut all_page_semantics,
        page_body_sizes,
    );
    let _redundant_numbering_demoted =
        outline_hierarchy::late_demote_numbering_covered_by_bookmarks(
            pages,
            &mut all_page_semantics,
        );
    let _furniture_demoted =
        outline_hierarchy::late_demote_furniture_style_headings(pages, &mut all_page_semantics);

    let code_font_known = document_sets_code_in_monospace(pages);
    for (page, page_semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        annotate_table_related_semantics_native(page, page_semantics.as_mut_slice());
        annotate_code_related_semantics_native(
            page,
            page_semantics.as_mut_slice(),
            code_font_known,
        );
    }

    let mut section_stack: Vec<(usize, String, Option<String>)> = Vec::new();
    let mut planned_pages = Vec::with_capacity(pages.len());

    for (page_index, page) in pages.iter().enumerate() {
        let mut planned_page = Vec::with_capacity(page.len());
        let page_semantics = all_page_semantics
            .get(page_index)
            .cloned()
            .unwrap_or_default();
        let page_context = page_contexts.get(page_index).copied().unwrap_or_default();
        for (block, mut semantics) in page.iter().zip(page_semantics) {
            if structured_block_is_toc_heading(block) {
                let toc_text = normalize_spaces(block.text.as_str());
                if !looks_like_false_heading_payload_native(toc_text.as_str()) {
                    semantics.kind = BlockKind::Heading;
                    semantics.heading_level = Some(2);
                    semantics.heading_text = Some(toc_text);
                    semantics.heading_line_count = 1;
                    semantics.heading_source = Some("style");
                }
            } else if is_compact_toc_list_block_native(block, &semantics) {
                semantics.kind = BlockKind::List;
                semantics.heading_level = None;
                semantics.heading_text = None;
                semantics.heading_line_count = 0;
                semantics.heading_source = None;
            }

            let contents_entry = page_context.probable_toc
                && oximd_markdown::ends_with_page_number(block.text.as_str());
            if (page_context.probable_front_matter || contents_entry)
                && semantics.kind == BlockKind::Heading
            {
                semantics.kind = BlockKind::Paragraph;
                semantics.heading_level = None;
                semantics.heading_text = None;
                semantics.heading_line_count = 0;
                semantics.heading_source = None;
            }
            if semantics.kind == BlockKind::Heading {
                if let Some(level) = semantics.heading_level {
                    if let Some(title) = semantics.heading_text.clone() {
                        outline_hierarchy::push_numbered_aware_section(
                            &mut section_stack,
                            level,
                            title,
                            pdf_outline,
                        );
                    }
                }
            }

            let section_path: Vec<String> = section_stack
                .iter()
                .map(|(_, title, _)| title.clone())
                .collect();
            let section_title = section_stack.last().map(|(_, title, _)| title.clone());
            let section_level = section_stack.last().map(|(level, _, _)| *level);

            planned_page.push((
                block.index,
                semantics.kind,
                semantics.heading_level,
                semantics.heading_text,
                semantics.heading_line_count,
                section_path,
                section_title,
                section_level,
                semantics.heading_source.map(|source| source.to_string()),
                Some(region_for_semantics_kind(semantics.kind).to_string()),
            ));
        }

        planned_pages.push(planned_page);
    }

    (planned_pages, outline_applied)
}

fn build_structured_block_output_records(
    page_index: usize,
    block: &StructuredBlockRecord,
    plan_item: &StructuredPlanItem,
) -> Result<StructuredBlockOut, Error> {
    let (
        _,
        kind,
        heading_level,
        heading_text,
        heading_line_count,
        section_path,
        section_title,
        section_level,
        heading_source,
        region,
    ) = plan_item;

    let mut line_outputs: Vec<StructuredLineOut> = block
        .lines
        .iter()
        .map(|line| {
            let exact_positioned_text = line.has_exact_positioned_text();
            let mut output = StructuredLineOut {
                text: if exact_positioned_text {
                    line.text.clone()
                } else {
                    repair_residual_literal_splits_for_structured_text(line.text.as_str())
                },
                spans: line
                    .spans
                    .iter()
                    .map(|span| StructuredSpanOut {
                        text: if exact_positioned_text {
                            span.text.clone()
                        } else {
                            repair_residual_literal_splits_for_structured_text(span.text.as_str())
                        },
                        size: span.size,
                        bold: span.bold,
                        italic: span.italic,
                        bbox: span.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
                    })
                    .collect(),
                math_kind: line.math_kind.clone(),
                math_tex: line.math_tex.clone(),
            };
            if let Some(rebuilt) = rebuild_structured_output_line_text(&output, *kind) {
                output.text = rebuilt;
            }
            output.spans = style_runs(std::mem::take(&mut output.spans).into_iter());
            output
        })
        .collect();

    let mut export_text = if line_outputs.is_empty() {
        repair_residual_literal_splits_for_structured_text(block.text.as_str())
    } else {
        line_outputs
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut export_heading_line_count = *heading_line_count;
    if *kind == BlockKind::Heading {
        if let Some(title) = heading_text.as_ref() {
            let cleaned = repair_residual_literal_splits_for_structured_text(title.as_str());
            if !cleaned.is_empty()
                && (cleaned.chars().count() + 24 < export_text.chars().count()
                    || export_text.contains('\n')
                    || cleaned != export_text)
            {
                let size = block.line_sizes.first().copied().unwrap_or(12.0);
                let heading_lines = match *heading_line_count {
                    0 => line_outputs.len(),
                    count => count.min(line_outputs.len()),
                };
                let tail = line_outputs.split_off(heading_lines);
                export_text = std::iter::once(cleaned.as_str())
                    .chain(tail.iter().map(|line| line.text.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n");
                export_heading_line_count = 1;
                line_outputs = std::iter::once(StructuredLineOut {
                    text: cleaned.clone(),
                    spans: vec![StructuredSpanOut {
                        text: cleaned,
                        size,
                        bold: false,
                        italic: false,
                        bbox: block.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
                    }],
                    math_kind: None,
                    math_tex: None,
                })
                .chain(tail)
                .collect();
            }
        }
    }

    let region = region
        .clone()
        .unwrap_or_else(|| region_for_semantics_kind(*kind).to_string());

    Ok(StructuredBlockOut {
        id: format!("p{}-b{}", page_index + 1, block.index + 1),
        page: page_index + 1,
        block: block.index + 1,
        kind: kind.as_str().to_string(),
        text: export_text,
        lines: line_outputs,
        heading_level: *heading_level,
        heading_line_count: export_heading_line_count,
        bbox: block.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
        table: block.table_grid.as_ref().map(|grid| StructuredTableOut {
            grid: repair_structured_table_grid_records(grid),
            table_type: block.table_type.clone(),
            score: block.table_score,
        }),
        section_path: if section_path.is_empty() {
            None
        } else {
            Some(section_path.clone())
        },
        section_title: section_title.clone(),
        section_level: *section_level,
        semantic_role: Some(kind.as_str().to_string()),
        heading_source: heading_source.clone(),
        region: Some(region),
    })
}

fn rebuild_structured_output_line_text(
    line: &StructuredLineOut,
    kind: BlockKind,
) -> Option<String> {
    if line
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
        .trim()
        == line.text.trim()
    {
        return None;
    }
    if matches!(kind, BlockKind::Code | BlockKind::Table | BlockKind::Math) || line.spans.len() < 2
    {
        return None;
    }
    let mut rebuilt = String::new();
    for span in &line.spans {
        let text = span.text.trim();
        if text.is_empty() {
            continue;
        }
        if !rebuilt.is_empty()
            && should_insert_space_between_structured_span_text(rebuilt.as_str(), text)
        {
            rebuilt.push(' ');
        }
        rebuilt.push_str(text);
    }
    let rebuilt = normalize_spaces(rebuilt.as_str());
    let current = normalize_spaces(line.text.as_str());
    if rebuilt.is_empty()
        || rebuilt == current
        || compact_non_whitespace(rebuilt.as_str()) != compact_non_whitespace(current.as_str())
    {
        return None;
    }
    Some(rebuilt)
}

fn region_for_semantics_kind(kind: BlockKind) -> &'static str {
    if kind == BlockKind::Furniture {
        "furniture"
    } else {
        "body"
    }
}

fn repair_structured_table_grid_records(grid: &[Vec<String>]) -> Vec<Vec<String>> {
    grid.iter()
        .map(|row| {
            row.iter()
                .map(|cell| repair_residual_literal_splits_for_structured_text(cell.as_str()))
                .collect()
        })
        .collect()
}

fn build_document_outline_from_structured_pages(
    pages: &[StructuredPageOut],
) -> Vec<StructuredOutlineEntryOut> {
    let mut outline = Vec::new();

    for page in pages {
        for block in &page.blocks {
            if block.kind != BlockKind::Heading.as_str() {
                continue;
            }
            if block.region.as_deref() == Some("furniture")
                || block.kind == BlockKind::Furniture.as_str()
            {
                continue;
            }
            let heading_level = block
                .heading_level
                .or(block.section_level)
                .unwrap_or(1)
                .max(1);
            let title = structured_heading_title_from_block(block);
            if title.is_empty() {
                continue;
            }
            outline.push(StructuredOutlineEntryOut {
                id: block.id.clone(),
                title,
                heading_level,
                page: block.page,
                block: block.block,
                bbox: block.bbox.clone(),
            });
        }
    }

    outline
}

fn structured_heading_title_from_block(block: &StructuredBlockOut) -> String {
    let preferred_lines = block.heading_line_count.max(1);
    let mut title = normalize_spaces(
        &block
            .lines
            .iter()
            .take(preferred_lines)
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    );
    if title.is_empty() {
        title = block
            .section_title
            .as_deref()
            .map(normalize_spaces)
            .unwrap_or_default();
    }
    if title.is_empty() {
        title = normalize_spaces(block.text.as_str());
    }
    title
}

fn compile_structured_document_records(
    request: StructuredCompileRequest<'_>,
) -> Result<CompiledStructuredArtifacts, Error> {
    let StructuredCompileRequest {
        pages,
        page_body_sizes,
        header,
        footer,
        profile,
        ocr_mode,
        ocr_backend,
        preview_only,
        routing_profile,
        page_routing,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        audit,
        pdf_outline,
    } = request;
    let (plan, outline_applied) = structured_plan_from_records_with_flags(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        pdf_outline,
    );

    let mut page_outputs: Vec<StructuredPageOut> = Vec::new();
    for (page_index, page) in pages.iter().enumerate() {
        let body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
        let page_plan = plan.get(page_index);
        let mut blocks: Vec<StructuredBlockOut> = Vec::new();

        for (item_index, block) in page.iter().enumerate() {
            let Some(plan_item) = page_plan.and_then(|items| items.get(item_index)) else {
                continue;
            };

            let block = build_structured_block_output_records(page_index, block, plan_item)?;
            blocks.push(block);
        }

        let page_text = blocks
            .iter()
            .filter_map(|block| (!block.text.trim().is_empty()).then_some(block.text.as_str()))
            .collect::<Vec<_>>()
            .join("\n\n");

        page_outputs.push(StructuredPageOut {
            page: page_index + 1,
            body_size,
            text: page_text,
            blocks,
        });
    }

    let furniture_blocks = page_outputs
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| {
            block.region.as_deref() == Some("furniture")
                || block.kind == BlockKind::Furniture.as_str()
        })
        .count();
    let mut audit = audit;
    if let Some(audit) = audit.as_mut() {
        audit.furniture_blocks = furniture_blocks;
        audit.outline_applied = outline_applied || audit.outline_applied;
        ensure_page_router_audit(audit);
        let mode = ocr_mode.to_ascii_lowercase();
        if (mode == "off" || mode == "skip") && page_router_force_unresolved(audit, false) {
            append_force_page_unresolved_reasons(audit);
            audit.readiness_score = compute_readiness_score(audit);
        }
    }
    let page_router = audit.as_ref().and_then(|a| a.page_router.clone());

    Ok(CompiledStructuredArtifacts {
        document: StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: page_outputs.len(),
                header: header.map(str::to_string),
                footer: footer.map(str::to_string),
                profile: profile.to_string(),
                ocr_mode: ocr_mode.to_string(),
                ocr_backend: ocr_backend.to_string(),
                preview_only,
                audit,
                document_routing: Some(routing_profile),
                table_of_contents: build_document_outline_from_structured_pages(
                    page_outputs.as_slice(),
                ),
                page_routing,
                page_router,
            },
            pages: page_outputs,
        },
    })
}

fn append_joined_line(out: &mut String, first: &mut bool, line: &str) {
    if !*first {
        out.push('\n');
    }
    *first = false;
    out.push_str(line);
}

fn render_document_markdown_records_with_flags(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    insert_page_breaks: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> (String, bool) {
    let (plan, outline_applied) = structured_plan_from_records_with_flags(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        pdf_outline,
    );

    let total_pages = pages.len();
    let rendered_pages: Vec<Vec<String>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let page_plan = plan.get(page_index);
            let mut lines = Vec::new();
            for (item_index, block) in page.iter().enumerate() {
                let Some(plan_item) = page_plan.and_then(|items| items.get(item_index)) else {
                    continue;
                };
                let heading_override = if plan_item.1 == BlockKind::Heading {
                    plan_item.3.as_ref().map(|title| {
                        let size = block.line_sizes.first().copied().unwrap_or(12.0);
                        let tail_start = match plan_item.4 {
                            0 => block.lines.len(),
                            count => count.min(block.lines.len()),
                        };
                        std::iter::once(StructuredLineRecord {
                            text: title.clone(),
                            spans: vec![StructuredSpanRecord {
                                text: title.clone(),
                                size,
                                bold: false,
                                italic: false,
                                is_monospace: false,
                                bbox: None,
                            }],
                            math_kind: None,
                            math_tex: None,
                        })
                        .chain(block.lines[tail_start..].iter().cloned())
                        .collect::<Vec<_>>()
                    })
                } else {
                    None
                };
                let render_lines = heading_override
                    .as_deref()
                    .unwrap_or(block.lines.as_slice());
                let reconciled_lines = if heading_override.is_none() {
                    reconcile_structured_lines_for_render(render_lines, plan_item.1)
                } else {
                    None
                };
                let render_lines = reconciled_lines.as_deref().unwrap_or(render_lines);
                lines.extend(render_structured_payload_markdown_crate(
                    plan_item.1,
                    plan_item.2,
                    if heading_override.is_some() {
                        1
                    } else {
                        plan_item.4
                    },
                    render_lines,
                    block.table_grid.as_ref(),
                ));
            }
            lines
        })
        .collect();

    let mut markdown = String::new();
    let mut markdown_first = true;
    for (page_index, page_lines) in rendered_pages.into_iter().enumerate() {
        for line in page_lines {
            append_joined_line(&mut markdown, &mut markdown_first, &line);
        }
        if insert_page_breaks && page_index + 1 < total_pages {
            append_joined_line(&mut markdown, &mut markdown_first, "---");
            append_joined_line(&mut markdown, &mut markdown_first, "");
        }
    }

    (markdown, outline_applied)
}

fn reconcile_structured_lines_for_render(
    lines: &[StructuredLineRecord],
    kind: BlockKind,
) -> Option<Vec<StructuredLineRecord>> {
    let mut reconciled: Option<Vec<StructuredLineRecord>> = None;
    for (index, line) in lines.iter().enumerate() {
        let Some(text) = rebuild_structured_line_text_from_spans(line, kind) else {
            continue;
        };
        let output = reconciled.get_or_insert_with(|| lines.to_vec());
        output[index].text = text;
    }
    reconciled
}

fn style_runs(spans: impl Iterator<Item = StructuredSpanOut>) -> Vec<StructuredSpanOut> {
    let mut runs: Vec<StructuredSpanOut> = Vec::new();
    for span in spans {
        match runs.last_mut() {
            Some(run)
                if run.size == span.size && run.bold == span.bold && run.italic == span.italic =>
            {
                run.text.push_str(&span.text);
                run.bbox = match (run.bbox.take(), span.bbox) {
                    (Some(a), Some(b)) => Some(vec![
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ]),
                    (a, b) => a.or(b),
                };
            }
            _ => runs.push(span),
        }
    }
    runs
}

#[cfg(test)]
mod tests;
