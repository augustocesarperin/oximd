use std::path::{Path, PathBuf};

use oximd_cache as cache;
use oximd_core::{
    CacheStats, ConvertPaths, ConvertRequest, DocumentAudit, DocumentInfo, Options, PdfAnalysis,
    ReadRequest,
};
use oximd_document as pdf;

mod pipeline;

pub use pipeline::{
    audit_path, compile_extracted_document_outputs, compile_extracted_document_outputs_legacy,
    extract_native_document_bundle_from_mupdf_document, extract_native_page_bundle_from_mupdf_page,
};

pub const DEFAULT_CACHE_DIR: &str = ".oximd/cache";
pub const DEFAULT_MAX_CACHE_SIZE_MB: u64 = 500;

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
                    "{}.chunks.jsonl",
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
        },
        options,
    };
    convert_request(&request)
}

pub fn convert_request(request: &ConvertRequest) -> Result<String, String> {
    pipeline::convert_path(request)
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
    pipeline::read_path(request)
}

pub fn inspect_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, String> {
    let mut info = pdf::inspect_path(input_pdf, pdf_password, sample_pages)?;
    let audit_options = Options::default();
    let audit = pipeline::audit_path(
        input_pdf,
        pdf_password,
        &audit_options,
        info.analysis.as_ref(),
    )?;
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

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

fn attach_audit(info: &mut DocumentInfo, audit: DocumentAudit) {
    match info.analysis.as_mut() {
        Some(analysis) => {
            analysis.confidence = audit.confidence;
            analysis.recommended_processing = recommended_processing_from_audit(&audit);
            analysis.risk_signals = risk_signals_from_audit(&audit);
            analysis.audit = Some(audit);
        }
        None => {
            info.analysis = Some(PdfAnalysis {
                page_count: audit.pages.len(),
                has_images: false,
                is_scanned: audit.ocr_recommended,
                has_tables: audit.suspicious_tables,
                has_encoding_issues: audit.suspicious_encoding,
                avg_chars_per_page: audit
                    .pages
                    .iter()
                    .map(|page| page.text_chars)
                    .sum::<usize>()
                    / audit.pages.len().max(1),
                recommended_processing: recommended_processing_from_audit(&audit),
                risk_signals: risk_signals_from_audit(&audit),
                confidence: audit.confidence,
                audit: Some(audit),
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
            .join("rust")
            .join("vendor")
            .join("mupdf")
            .join("tests")
            .join("files")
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
}
