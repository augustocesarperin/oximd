use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use oximd_cache as cache;
use oximd_core::{
    CacheStats, ConvertPaths, ConvertRequest, DocumentAudit, DocumentInfo, Options, PdfAnalysis,
    ReadRequest,
};
use oximd_document as pdf;

pub mod extraction;
pub mod layout;
mod pipeline;

pub use pipeline::{
    audit_path, compile_extracted_document_outputs, compile_extracted_document_outputs_legacy,
    inspect_layout_path,
};

pub const DEFAULT_CACHE_DIR: &str = ".oximd/cache";
pub const DEFAULT_MAX_CACHE_SIZE_MB: u64 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrBackendStatus {
    pub name: &'static str,
    pub available: bool,
    pub detail: String,
    pub resolved_paths: Vec<(String, String)>,
    pub languages: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrEnvironmentStatus {
    pub default_strategy: &'static str,
    pub rust_ocr_compiled: bool,
    pub auto_backend: &'static str,
    pub backends: Vec<OcrBackendStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeErrorSummary {
    pub kind: &'static str,
    pub message: String,
}

pub fn default_cache_dir() -> PathBuf {
    dirs_home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DEFAULT_CACHE_DIR)
}

pub fn convert_path(
    input_pdf: &str,
    output_md: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, String> {
    let output_path = PathBuf::from(output_md);
    let output_json = if options.export_json {
        Some(
            output_path
                .with_file_name(format!(
                    "{}.structured.json",
                    output_path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or("out")
                ))
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        None
    };
    let output_chunks = if options.export_chunks {
        Some(
            output_path
                .with_file_name(format!(
                    "{}.chunks.json",
                    output_path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or("out")
                ))
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        None
    };
    let output_audit = if options.export_audit {
        Some(
            output_path
                .with_file_name(format!(
                    "{}.audit.json",
                    output_path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or("out")
                ))
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        None
    };
    let request = ConvertRequest {
        input_pdf: input_pdf.to_string(),
        pdf_password: pdf_password.map(str::to_string),
        paths: ConvertPaths {
            output_md: output_md.to_string(),
            output_json,
            output_chunks,
            output_audit,
        },
        options,
    };
    convert_request(&request)
}

pub fn convert_request(request: &ConvertRequest) -> Result<String, String> {
    pipeline::convert_path(request).map_err(normalize_runtime_error_message)
}

pub fn read_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, String> {
    let request = ReadRequest {
        input_pdf: input_pdf.to_string(),
        pdf_password: pdf_password.map(str::to_string),
        options,
    };
    read_request(&request)
}

pub fn read_request(request: &ReadRequest) -> Result<String, String> {
    pipeline::read_path(request).map_err(normalize_runtime_error_message)
}

pub fn inspect_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, String> {
    let mut info = pdf::inspect_path(input_pdf, pdf_password, sample_pages)
        .map_err(normalize_runtime_error_message)?;
    let audit_options = Options::default();
    let audit = pipeline::audit_path(
        input_pdf,
        pdf_password,
        &audit_options,
        info.analysis.as_ref(),
    )
    .map_err(normalize_runtime_error_message)?;
    attach_audit(&mut info, audit);
    Ok(info)
}

pub fn cache_get_markdown(
    cache_dir: &Path,
    input_pdf: &Path,
    options_hash: Option<&str>,
) -> Result<Option<String>, String> {
    cache::cache_get_markdown(cache_dir, input_pdf, options_hash)
}

pub fn cache_store_markdown(
    cache_dir: &Path,
    input_pdf: &Path,
    markdown: &str,
    options_hash: Option<&str>,
    metadata: Option<serde_json::Value>,
    max_cache_size_mb: u64,
) -> Result<bool, String> {
    cache::cache_store_markdown(
        cache_dir,
        input_pdf,
        markdown,
        options_hash,
        metadata,
        max_cache_size_mb,
    )
}

pub fn cache_invalidate_path(cache_dir: &Path, input_pdf: &Path) -> Result<bool, String> {
    cache::cache_invalidate_path(cache_dir, input_pdf)
}

pub fn cache_clear_all(cache_dir: &Path) -> Result<bool, String> {
    cache::cache_clear_all(cache_dir)
}

pub fn cache_get_stats(cache_dir: &Path) -> Result<CacheStats, String> {
    cache::cache_get_stats(cache_dir)
}

pub fn summarize_runtime_error(message: impl AsRef<str>) -> RuntimeErrorSummary {
    let trimmed = message.as_ref().trim();
    let lower = trimmed.to_ascii_lowercase();
    let has_password = runtime_error_contains_any(
        lower.as_str(),
        &[
            "password required to open this pdf",
            "password required to decrypt this pdf",
            "password required",
            "encrypted pdf",
        ],
    );
    let has_xref = runtime_error_contains_any(
        lower.as_str(),
        &[
            "invalid cross-reference table",
            "cross-reference table",
            "startxref",
            "xref",
        ],
    );
    if has_password {
        let mut normalized = "Password required to open encrypted PDF.".to_string();
        if has_xref {
            normalized.push_str(" The file also reports a malformed cross-reference table.");
        }
        return RuntimeErrorSummary {
            kind: "encrypted_pdf",
            message: normalized,
        };
    }

    if trimmed.starts_with("File not found:") || lower == "file not found" {
        return RuntimeErrorSummary {
            kind: "input_not_found",
            message: "Input PDF not found.".to_string(),
        };
    }

    if runtime_error_contains_any(
        lower.as_str(),
        &[
            "zip-based archive",
            "not a pdf document",
            "does not start with a pdf header",
        ],
    ) {
        return RuntimeErrorSummary {
            kind: "not_a_pdf",
            message: trimmed.to_string(),
        };
    }

    if lower.contains("truncated or incomplete") {
        return RuntimeErrorSummary {
            kind: "truncated_pdf",
            message: trimmed.to_string(),
        };
    }

    if has_xref {
        return RuntimeErrorSummary {
            kind: "malformed_xref",
            message: "Malformed PDF cross-reference table.".to_string(),
        };
    }

    if let Some(tool) = detect_missing_tool(lower.as_str()) {
        return RuntimeErrorSummary {
            kind: "external_tool_missing",
            message: format!("Required external tool is not installed or not on PATH: {tool}."),
        };
    }

    if runtime_error_contains_any(
        lower.as_str(),
        &[
            "rust ocr backend requires paddleocr onnx model files",
            "rust ocr backend requires configured paddleocr onnx model files",
            "paddleocr onnx model files",
            "rust ocr backend requires all three model paths",
            "rust ocr model file not found",
            "rust ocr model initialization failed",
            "oximd_ocr_det_model",
            "oximd_ocr_rec_model",
            "oximd_ocr_dict",
            "oximd_ocr_models_dir",
        ],
    ) {
        return RuntimeErrorSummary {
            kind: "ocr_model_missing",
            message: "Rust OCR backend requires configured PaddleOCR ONNX model files.".to_string(),
        };
    }

    if runtime_error_contains_any(
        lower.as_str(),
        &[
            "/colorspace",
            "colorspace",
            "pixreadmem",
            "image too small",
            "unsupported image",
            "unsupported pixel format",
            "cannot rasterize",
        ],
    ) {
        return RuntimeErrorSummary {
            kind: "ocr_raster_failure",
            message:
                "OCR rasterization failed because the PDF/image data could not be rendered cleanly."
                    .to_string(),
        };
    }

    if lower.contains("tesseract failed") {
        return RuntimeErrorSummary {
            kind: "ocr_tool_failure",
            message: normalize_external_tool_failure(trimmed, "tesseract"),
        };
    }

    if runtime_error_contains_any(
        lower.as_str(),
        &[
            "permission denied",
            "access is denied",
            "operation not permitted",
        ],
    ) {
        return RuntimeErrorSummary {
            kind: "permission_denied",
            message: "Permission denied while reading or writing files.".to_string(),
        };
    }

    if runtime_error_contains_any(
        lower.as_str(),
        &[
            "structured json output was requested but not generated",
            "chunks output was requested but not generated",
        ],
    ) {
        return RuntimeErrorSummary {
            kind: "output_generation_failure",
            message: trimmed.to_string(),
        };
    }

    RuntimeErrorSummary {
        kind: "conversion_failure",
        message: trimmed.to_string(),
    }
}

pub fn classify_runtime_error_kind(message: &str) -> &'static str {
    summarize_runtime_error(message).kind
}

pub fn normalize_runtime_error_message(message: impl AsRef<str>) -> String {
    summarize_runtime_error(message).message
}

pub fn inspect_ocr_environment() -> OcrEnvironmentStatus {
    let rust_backend = inspect_rust_ocr_backend();
    let tesseract_backend = inspect_tesseract_backend();
    let auto_backend = if rust_backend.available && rust_ocr_auto_opt_in_enabled() {
        "rust"
    } else {
        "tesseract"
    };

    OcrEnvironmentStatus {
        default_strategy: "native Rust extraction first; OCR only for scanned/low-text pages or when forced",
        rust_ocr_compiled: rust_ocr_compiled(),
        auto_backend,
        backends: vec![rust_backend, tesseract_backend],
    }
}

fn rust_ocr_compiled() -> bool {
    false
}

fn inspect_rust_ocr_backend() -> OcrBackendStatus {
    OcrBackendStatus {
        name: "rust",
        available: false,
        detail: "not built into this program".to_string(),
        resolved_paths: Vec::new(),
        languages: Vec::new(),
    }
}

fn rust_ocr_auto_opt_in_enabled() -> bool {
    env::var("OXIMD_RUST_OCR_AUTO")
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

fn inspect_tesseract_backend() -> OcrBackendStatus {
    match Command::new("tesseract").arg("--version").output() {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or("tesseract available")
                .trim()
                .to_string();
            OcrBackendStatus {
                name: "tesseract",
                available: true,
                detail: version,
                resolved_paths: Vec::new(),
                languages: inspect_tesseract_languages(),
            }
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr
                .lines()
                .next()
                .filter(|line| !line.trim().is_empty())
                .unwrap_or("tesseract --version returned a non-zero exit status")
                .trim()
                .to_string();
            OcrBackendStatus {
                name: "tesseract",
                available: false,
                detail,
                resolved_paths: Vec::new(),
                languages: Vec::new(),
            }
        }
        Err(err) => OcrBackendStatus {
            name: "tesseract",
            available: false,
            detail: format!("not found on PATH: {err}"),
            resolved_paths: Vec::new(),
            languages: Vec::new(),
        },
    }
}

fn inspect_tesseract_languages() -> Vec<String> {
    let Ok(output) = Command::new("tesseract").arg("--list-langs").output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_tesseract_language_list(combined.as_str())
}

fn parse_tesseract_language_list(output: &str) -> Vec<String> {
    let mut languages = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| {
            !line
                .to_ascii_lowercase()
                .starts_with("list of available languages")
        })
        .filter(|line| {
            line.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        })
        .map(str::to_string)
        .collect::<Vec<_>>();
    languages.sort();
    languages.dedup();
    languages
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkPhaseTiming {
    pub name: &'static str,
    pub millis: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkDocumentPhaseProfile {
    pub page_count: usize,
    pub block_count: usize,
    pub markdown_bytes: usize,
    pub attention_pages: usize,
    pub warning_count: usize,
    pub phases: Vec<BenchmarkPhaseTiming>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkExtractPhaseTiming {
    pub name: &'static str,
    pub micros: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkExtractPageProfile {
    pub page_index: usize,
    pub block_count: usize,
    pub line_count: usize,
    pub text_bytes: usize,
    pub phases: Vec<BenchmarkExtractPhaseTiming>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkExtractDocumentProfile {
    pub page_count: usize,
    pub pages: Vec<BenchmarkExtractPageProfile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkTextPageFlagsProfile {
    pub page_count: usize,
    pub total_text_page_ms: u128,
    pub worst_page_ms: u128,
    pub total_blocks: usize,
    pub total_lines: usize,
    pub total_chars: usize,
}

#[doc(hidden)]
pub fn benchmark_normalize_spaces_for_perf(text: &str) -> String {
    pipeline::normalize_spaces(text)
}

#[doc(hidden)]
pub fn benchmark_classify_block_native_for_perf(
    text: &str,
    raw_lines: &[String],
    line_sizes: &[f64],
) -> (String, Option<usize>, usize) {
    let (kind, heading_level, heading_line_count) =
        pipeline::benchmark_classify_block_native(text, raw_lines, line_sizes);
    (kind.to_string(), heading_level, heading_line_count)
}

#[doc(hidden)]
pub fn benchmark_apply_basic_table_heuristics_for_perf(
    page: &[oximd_core::StructuredBlockRecord],
) -> (usize, usize) {
    pipeline::benchmark_apply_basic_table_heuristics(page)
}

#[doc(hidden)]
pub fn benchmark_profile_document_phases_for_perf(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &Options,
) -> Result<BenchmarkDocumentPhaseProfile, String> {
    pipeline::benchmark_profile_document_phases(input_pdf, pdf_password, options)
}

#[doc(hidden)]
pub fn benchmark_profile_extract_pages_for_perf(
    input_pdf: &str,
    pdf_password: Option<&str>,
    preview_only: bool,
) -> Result<BenchmarkExtractDocumentProfile, String> {
    pipeline::benchmark_profile_extract_pages(input_pdf, pdf_password, preview_only)
}

#[doc(hidden)]
pub fn benchmark_profile_text_page_flags_for_perf(
    input_pdf: &str,
    pdf_password: Option<&str>,
    page_limit: Option<usize>,
    flags_bits: u32,
) -> Result<BenchmarkTextPageFlagsProfile, String> {
    pipeline::benchmark_profile_text_page_flags(input_pdf, pdf_password, page_limit, flags_bits)
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

fn runtime_error_contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

fn detect_missing_tool(lower: &str) -> Option<&'static str> {
    let missing_markers = [
        "executable launch failed",
        "is not recognized as an internal or external command",
        "the system cannot find the file specified",
        "os error 2",
        "no such file or directory",
    ];
    if !runtime_error_contains_any(lower, &missing_markers) {
        return None;
    }
    if lower.contains("tesseract") {
        return Some("tesseract");
    }
    None
}

fn normalize_external_tool_failure(raw: &str, tool: &str) -> String {
    let prefix = format!("{tool} failed");
    if let Some((_, detail)) = raw.split_once(": ") {
        if !detail.trim().is_empty() && detail.trim() != prefix {
            return format!("{tool} failed: {}", detail.trim());
        }
    }
    format!("{tool} failed.")
}

fn attach_audit(info: &mut DocumentInfo, mut audit: DocumentAudit) {
    pipeline::normalize_document_audit_confidence(&mut audit);
    let page_routing = pipeline::page_routing_from_document_audit(&audit);
    let avg_chars_per_page = audit
        .pages
        .iter()
        .map(|page| page.text_chars)
        .sum::<usize>()
        / audit.pages.len().max(1);
    match info.analysis.as_mut() {
        Some(analysis) => {
            analysis.page_count = analysis.page_count.max(audit.pages.len());
            analysis.is_scanned = analysis.is_scanned || audit.ocr_recommended;
            analysis.has_tables = analysis.has_tables || audit.suspicious_tables;
            analysis.has_encoding_issues =
                analysis.has_encoding_issues || audit.suspicious_encoding;
            analysis.avg_chars_per_page = avg_chars_per_page;
            analysis.confidence = audit.confidence;
            analysis.recommended_processing = recommended_processing_from_audit(&audit);
            analysis.risk_signals = risk_signals_from_audit(&audit);
            analysis.page_routing = page_routing;
            analysis.audit = Some(audit);
        }
        None => {
            info.analysis = Some(PdfAnalysis {
                page_count: audit.pages.len(),
                has_images: false,
                is_scanned: audit.ocr_recommended,
                has_tables: audit.suspicious_tables,
                has_encoding_issues: audit.suspicious_encoding,
                avg_chars_per_page,
                recommended_processing: recommended_processing_from_audit(&audit),
                risk_signals: risk_signals_from_audit(&audit),
                confidence: audit.confidence,
                audit: Some(audit),
                page_routing,
                error: None,
            });
        }
    }
}

fn recommended_processing_from_audit(audit: &DocumentAudit) -> String {
    if audit.ocr_recommended {
        "native_ocr".to_string()
    } else if audit.suspicious_encoding
        || audit.suspicious_reading_order
        || audit.suspicious_tables
        || audit.suspicious_math
    {
        "manual_review".to_string()
    } else {
        "native_text".to_string()
    }
}

fn risk_signals_from_audit(audit: &DocumentAudit) -> Vec<String> {
    let mut signals = Vec::new();
    if audit.ocr_recommended {
        signals.push("ocr_needed".to_string());
    }
    if audit.suspicious_encoding {
        signals.push("encoding_loss".to_string());
    }
    if audit.suspicious_reading_order {
        signals.push("reading_order".to_string());
    }
    if audit.suspicious_tables {
        signals.push("table_layout".to_string());
    }
    if audit.suspicious_math {
        signals.push("math_notation".to_string());
    }
    signals
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::{PageAudit, TextSpacingAudit};
    use std::path::Path;

    #[test]
    fn default_cache_dir_ends_with_oximd_cache() {
        let cache_dir = default_cache_dir();
        let display = cache_dir.to_string_lossy().replace('\\', "/");
        assert!(display.ends_with(".oximd/cache"));
    }

    fn fixture_path(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("pdf-regression")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn inspect_path_attaches_document_audit() {
        let info = inspect_path(&fixture_path("dummy.pdf"), None, 3).expect("inspect");
        let analysis = info.analysis.expect("analysis");
        let audit = analysis.audit.expect("audit");
        assert!(audit.confidence > 0.70);
        assert!(!audit.ocr_recommended);
        assert_eq!(audit.pages.len(), 1);
    }

    #[test]
    fn attach_audit_publishes_normalized_audit_confidence() {
        let mut info = DocumentInfo {
            filename: "fixture.pdf".to_string(),
            path: "fixture.pdf".to_string(),
            size_bytes: 1,
            size_mb: 0.0,
            extension: ".pdf".to_string(),
            file_hash: "hash".to_string(),
            native_capabilities: Vec::new(),
            title: None,
            author: None,
            subject: None,
            creator: None,
            producer: None,
            keywords: None,
            format: None,
            encryption: None,
            creation_date: None,
            mod_date: None,
            analysis: Some(PdfAnalysis {
                page_count: 1,
                has_images: false,
                is_scanned: false,
                has_tables: false,
                has_encoding_issues: false,
                avg_chars_per_page: 0,
                recommended_processing: "native_text".to_string(),
                risk_signals: Vec::new(),
                confidence: 0.90,
                audit: None,
                page_routing: Vec::new(),
                error: None,
            }),
        };
        let audit = DocumentAudit {
            confidence: 0.78,
            pages_requiring_attention: vec![1],
            suspicious_encoding: false,
            suspicious_reading_order: false,
            suspicious_tables: true,
            suspicious_math: false,
            ocr_recommended: false,
            warnings: Vec::new(),
            recommendations: Vec::new(),
            pages: vec![PageAudit {
                page: 1,
                confidence: 0.70,
                text_chars: 100,
                text_density: 10.0,
                alpha_ratio: 0.8,
                whitespace_ratio: 0.4,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: true,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: false,
                spacing: TextSpacingAudit::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            }],
        };

        attach_audit(&mut info, audit);

        let analysis = info.analysis.expect("analysis");
        let audit = analysis.audit.expect("audit");
        assert!((analysis.confidence - audit.confidence).abs() < f64::EPSILON);
        assert!(analysis.confidence <= 0.78);
        assert!(analysis.confidence > 0.70);
        assert!(analysis.has_tables);
        assert_eq!(analysis.avg_chars_per_page, 100);
    }

    #[test]
    fn attach_audit_promotes_public_analysis_flags_from_audit() {
        let mut info = DocumentInfo {
            filename: "fixture.pdf".to_string(),
            path: "fixture.pdf".to_string(),
            size_bytes: 1,
            size_mb: 0.0,
            extension: ".pdf".to_string(),
            file_hash: "hash".to_string(),
            native_capabilities: Vec::new(),
            title: None,
            author: None,
            subject: None,
            creator: None,
            producer: None,
            keywords: None,
            format: None,
            encryption: None,
            creation_date: None,
            mod_date: None,
            analysis: Some(PdfAnalysis {
                page_count: 1,
                has_images: false,
                is_scanned: false,
                has_tables: false,
                has_encoding_issues: false,
                avg_chars_per_page: 0,
                recommended_processing: "native_text".to_string(),
                risk_signals: Vec::new(),
                confidence: 0.95,
                audit: None,
                page_routing: Vec::new(),
                error: None,
            }),
        };
        let audit = DocumentAudit {
            confidence: 0.66,
            pages_requiring_attention: vec![1],
            suspicious_encoding: true,
            suspicious_reading_order: false,
            suspicious_tables: true,
            suspicious_math: false,
            ocr_recommended: true,
            warnings: Vec::new(),
            recommendations: Vec::new(),
            pages: vec![PageAudit {
                page: 1,
                confidence: 0.52,
                text_chars: 0,
                text_density: 0.0,
                alpha_ratio: 0.0,
                whitespace_ratio: 1.0,
                suspicious_encoding: true,
                suspicious_reading_order: false,
                suspicious_tables: true,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: true,
                spacing: TextSpacingAudit::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            }],
        };

        attach_audit(&mut info, audit);

        let analysis = info.analysis.expect("analysis");
        assert!(analysis.is_scanned);
        assert!(analysis.has_tables);
        assert!(analysis.has_encoding_issues);
        assert_eq!(analysis.avg_chars_per_page, 0);
        assert_eq!(analysis.recommended_processing, "native_ocr");
        assert!(
            analysis
                .risk_signals
                .iter()
                .any(|signal| signal == "ocr_needed")
        );
        assert!(
            analysis
                .risk_signals
                .iter()
                .any(|signal| signal == "encoding_loss")
        );
    }

    fn benchmark_fixture_path(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("benchmarks")
            .join("fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn inspect_path_matches_audit_path_confidence_for_attention_fixture() {
        let options = Options::default();
        let input_pdf = benchmark_fixture_path("table-ambiguous-review.pdf");
        let coarse = super::pdf::inspect_path(&input_pdf, None, 3).expect("coarse inspect");
        let audit =
            audit_path(&input_pdf, None, &options, coarse.analysis.as_ref()).expect("audit path");
        let info = inspect_path(&input_pdf, None, 3).expect("inspect");
        let analysis = info.analysis.expect("analysis");

        assert!((analysis.confidence - audit.confidence).abs() < f64::EPSILON);
        assert!(analysis.confidence > 0.70);
        assert!(analysis.confidence < 0.95);
    }

    #[test]
    fn inspect_path_i32_box_no_longer_requests_ocr_for_trivial_dot_pages() {
        let info = inspect_path(&fixture_path("i32-box.pdf"), None, 3).expect("inspect");
        let analysis = info.analysis.expect("analysis");
        let audit = analysis.audit.expect("audit");

        assert!(!audit.ocr_recommended);
        assert_eq!(analysis.recommended_processing, "manual_review");
        assert!(
            !analysis
                .risk_signals
                .iter()
                .any(|signal| signal == "ocr_needed")
        );
    }

    #[test]
    fn inspect_path_i32_box_no_longer_requests_reading_order_review() {
        let info = inspect_path(&fixture_path("i32-box.pdf"), None, 3).expect("inspect");
        let analysis = info.analysis.expect("analysis");
        let audit = analysis.audit.expect("audit");

        assert!((analysis.confidence - audit.confidence).abs() < f64::EPSILON);
        assert!(analysis.confidence > 0.70);
        assert!(analysis.confidence < 0.95);
        assert_eq!(analysis.recommended_processing, "manual_review");
        assert!(
            analysis
                .risk_signals
                .iter()
                .any(|signal| signal == "table_layout")
        );
        assert!(
            !analysis
                .risk_signals
                .iter()
                .any(|signal| signal == "reading_order")
        );
        assert!(
            !audit
                .warnings
                .iter()
                .any(|warning| warning.code == "document_reading_order")
        );
        assert!(
            audit
                .warnings
                .iter()
                .any(|warning| warning.code == "document_tables")
        );
    }

    #[test]
    fn inspect_layout_path_exposes_page_audit_and_raw_block_shape() {
        let layout = inspect_layout_path(&fixture_path("dummy.pdf"), None, &Options::default())
            .expect("layout inspect");

        assert_eq!(layout.filename, "dummy.pdf");
        assert_eq!(layout.metadata.page_count, 1);
        assert_eq!(layout.metadata.audit.pages.len(), layout.pages.len());
        assert_eq!(layout.metadata.page_routing.len(), layout.pages.len());

        let page = layout.pages.first().expect("page");
        assert_eq!(page.page, 1);
        assert_eq!(page.audit.page, 1);
        assert!(!page.blocks.is_empty());
        assert!(page.blocks.iter().all(|block| block.page == page.page));
        assert!(page.blocks.iter().any(|block| !block.raw_lines.is_empty()));
    }

    #[test]
    fn inspect_layout_path_i32_box_matches_current_table_only_document_risk() {
        let layout = inspect_layout_path(&fixture_path("i32-box.pdf"), None, &Options::default())
            .expect("layout inspect");

        assert!(layout.metadata.audit.confidence > 0.70);
        assert!(layout.metadata.audit.confidence < 0.95);
        assert!(!layout.metadata.audit.ocr_recommended);
        assert!(
            !layout
                .metadata
                .audit
                .warnings
                .iter()
                .any(|warning| warning.code == "document_reading_order")
        );
        assert!(
            layout
                .metadata
                .audit
                .warnings
                .iter()
                .any(|warning| warning.code == "document_tables")
        );
    }

    #[test]
    fn summarize_runtime_error_prefers_encrypted_pdf_over_xref_noise() {
        let summary = summarize_runtime_error(
            "Invalid cross-reference table; fallback decrypt failed: Password required to decrypt this PDF.",
        );

        assert_eq!(summary.kind, "encrypted_pdf");
        assert!(
            summary
                .message
                .contains("Password required to open encrypted PDF.")
        );
        assert!(summary.message.contains("malformed cross-reference table"));
    }

    #[test]
    fn summarize_runtime_error_recognizes_missing_external_ocr_tool() {
        let summary = summarize_runtime_error(
            "tesseract executable launch failed: The system cannot find the file specified. (os error 2)",
        );

        assert_eq!(summary.kind, "external_tool_missing");
        assert_eq!(
            summary.message,
            "Required external tool is not installed or not on PATH: tesseract."
        );
    }

    #[test]
    fn summarize_runtime_error_recognizes_ocr_raster_failure() {
        let summary = summarize_runtime_error("Color conversion failed for /ColorSpace");

        assert_eq!(summary.kind, "ocr_raster_failure");
        assert!(summary.message.contains("OCR rasterization failed"));
    }

    #[test]
    fn summarize_runtime_error_recognizes_missing_rust_ocr_models() {
        let summary = summarize_runtime_error(
            "Rust OCR backend requires PaddleOCR ONNX model files. Set OXIMD_OCR_DET_MODEL, OXIMD_OCR_REC_MODEL, OXIMD_OCR_DICT or OXIMD_OCR_MODELS_DIR.",
        );

        assert_eq!(summary.kind, "ocr_model_missing");
        assert!(summary.message.contains("PaddleOCR ONNX model files"));
    }

    #[test]
    fn inspect_ocr_environment_reports_expected_backends() {
        let status = inspect_ocr_environment();

        assert_eq!(
            status.default_strategy,
            "native Rust extraction first; OCR only for scanned/low-text pages or when forced"
        );
        assert!(status.backends.iter().any(|backend| backend.name == "rust"));
        assert!(
            status
                .backends
                .iter()
                .any(|backend| backend.name == "tesseract")
        );
        assert!(
            status
                .backends
                .iter()
                .filter(|backend| backend.name == "tesseract")
                .all(|backend| backend
                    .languages
                    .iter()
                    .all(|language| !language.trim().is_empty()))
        );
        assert!(matches!(status.auto_backend, "rust" | "tesseract"));
    }

    #[test]
    fn parse_tesseract_language_list_ignores_header_and_sorts_codes() {
        let languages = parse_tesseract_language_list(
            "List of available languages in \"C:\\Program Files\\Tesseract-OCR/tessdata/\" (3):\r\npor\r\neng\r\nosd\r\n",
        );

        assert_eq!(languages, vec!["eng", "osd", "por"]);
    }
}
