use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use oximd_cache as cache;
pub use oximd_core::Error;
use oximd_core::{
    ConvertPaths, ConvertRequest, DocumentAudit, DocumentInfo, Options, PdfAnalysis, ReadRequest,
    run_bounded,
};
use oximd_document as pdf;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

pub mod extraction;
mod pipeline;
mod publication;
pub use publication::write_cached_markdown;
#[cfg(test)]
mod test_pdf;

pub use pipeline::{audit_path, compile_extracted_document_outputs, inspect_layout_path};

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
    pub auto_backend: &'static str,
    pub backends: Vec<OcrBackendStatus>,
}

pub fn default_cache_dir() -> PathBuf {
    dirs_home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DEFAULT_CACHE_DIR)
}

/// A destination may be an alias of the input, including a hard link.
pub fn check_output_path(input: &Path, output: &Path) -> Result<(), Error> {
    if input == output || (output.try_exists()? && same_file::is_same_file(input, output)?) {
        return Err(Error::Conversion(format!(
            "refusing to overwrite the input file: {}",
            input.display()
        )));
    }
    Ok(())
}

pub fn convert_path(
    input_pdf: &str,
    output_md: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, Error> {
    convert_request(&conversion_request(
        input_pdf,
        output_md,
        pdf_password,
        options,
    ))
}

pub fn conversion_request(
    input_pdf: &str,
    output_md: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> ConvertRequest {
    let output_path = Path::new(output_md);
    let sibling = |enabled: bool, suffix: &str| {
        enabled.then(|| {
            let stem = output_path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("out");
            output_path
                .with_file_name(format!("{stem}.{suffix}"))
                .to_string_lossy()
                .into_owned()
        })
    };
    ConvertRequest {
        input_pdf: input_pdf.to_string(),
        pdf_password: pdf_password.map(str::to_string),
        paths: ConvertPaths {
            output_md: output_md.to_string(),
            output_json: sibling(options.export_json, "structured.json"),
            output_chunks: sibling(options.export_chunks, "chunks.json"),
            output_audit: sibling(options.export_audit, "audit.json"),
        },
        options,
    }
}

pub fn convert_request(request: &ConvertRequest) -> Result<String, Error> {
    publication::convert(request)
}

pub fn read_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, Error> {
    let request = ReadRequest {
        input_pdf: input_pdf.to_string(),
        pdf_password: pdf_password.map(str::to_string),
        options,
    };
    read_request(&request)
}

pub fn read_request(request: &ReadRequest) -> Result<String, Error> {
    pipeline::read_path(request)
}

pub fn inspect_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    sample_pages: usize,
) -> Result<DocumentInfo, Error> {
    let mut info = pdf::inspect_path(input_pdf, pdf_password, sample_pages)?;
    let audit = pipeline::audit_path(input_pdf, pdf_password, &Options::default())?;
    attach_audit(&mut info, audit);
    Ok(info)
}

pub fn cache_get_markdown(
    cache_dir: &Path,
    input_pdf: &Path,
    options_hash: Option<&str>,
) -> Result<Option<String>, Error> {
    Ok(cache::cache_get_markdown(
        cache_dir,
        input_pdf,
        options_hash,
    )?)
}

pub fn cache_store_markdown(
    cache_dir: &Path,
    input_pdf: &Path,
    markdown: &str,
    options_hash: Option<&str>,
    max_cache_size_mb: u64,
) -> Result<(), Error> {
    Ok(cache::cache_store_markdown(
        cache_dir,
        input_pdf,
        markdown,
        options_hash,
        max_cache_size_mb,
    )?)
}

pub fn markdown_output_paths(inputs: &[PathBuf], output_dir: Option<&Path>) -> Vec<PathBuf> {
    let folder = |input: &PathBuf| match output_dir {
        Some(dir) => dir.to_path_buf(),
        None => input.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let lowercase =
        |name: Option<&std::ffi::OsStr>| name.unwrap_or_default().to_string_lossy().to_lowercase();
    let mut stems: HashMap<(PathBuf, String), usize> = HashMap::new();
    for input in inputs {
        *stems
            .entry((folder(input), lowercase(input.file_stem())))
            .or_default() += 1;
    }
    let mut reserved = HashMap::with_capacity(inputs.len());
    let mut names = Vec::with_capacity(inputs.len());
    for input in inputs {
        let dir = folder(input);
        let name = if stems[&(dir.clone(), lowercase(input.file_stem()))] > 1 {
            input.file_name()
        } else {
            input.file_stem()
        }
        .unwrap_or_default()
        .to_string_lossy();
        let key = (dir, name.to_lowercase());
        reserved.insert(key.clone(), 0usize);
        names.push((key, name));
    }
    names
        .into_iter()
        .map(|(key, name)| {
            let (dir, lower) = &key;
            let mut n = reserved[&key] + 1;
            if n > 1 {
                while reserved.contains_key(&(dir.clone(), format!("{lower}-{n}"))) {
                    n += 1;
                }
            }
            let output = if n == 1 {
                dir.join(format!("{name}.md"))
            } else {
                dir.join(format!("{name}-{n}.md"))
            };
            reserved.insert(key, n);
            output
        })
        .collect()
}

pub fn cache_clear_all(cache_dir: &Path) -> Result<(), Error> {
    Ok(cache::cache_clear_all(cache_dir)?)
}

pub fn build_fingerprint() -> Option<&'static str> {
    static FINGERPRINT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FINGERPRINT
        .get_or_init(|| {
            let program = std::env::current_exe().ok()?;
            cache::hash_file_full(&program).ok()
        })
        .as_deref()
}

pub fn inspect_ocr_environment() -> OcrEnvironmentStatus {
    OcrEnvironmentStatus {
        default_strategy: "native Rust extraction first; OCR only for scanned/low-text pages or when forced",
        auto_backend: "built-in",
        backends: vec![
            OcrBackendStatus {
                name: "built-in",
                available: true,
                detail: "Latin scripts and Chinese, nothing to install".to_string(),
                resolved_paths: Vec::new(),
                languages: oximd_ocr::LANGUAGES.map(str::to_string).to_vec(),
            },
            inspect_tesseract_backend(),
        ],
    }
}

fn inspect_tesseract_backend() -> OcrBackendStatus {
    match run_bounded(Command::new("tesseract").arg("--version"), PROBE_TIMEOUT) {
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
    let Ok(output) = run_bounded(Command::new("tesseract").arg("--list-langs"), PROBE_TIMEOUT)
    else {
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

#[doc(hidden)]
pub fn benchmark_classify_block_for_perf(
    text: &str,
    raw_lines: &[String],
    line_sizes: &[f64],
) -> (String, Option<usize>, usize) {
    let (kind, heading_level, heading_line_count) =
        pipeline::benchmark_classify_block(text, raw_lines, line_sizes);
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
) -> Result<BenchmarkDocumentPhaseProfile, Error> {
    pipeline::benchmark_profile_document_phases(input_pdf, pdf_password, options)
}

fn dirs_home() -> Option<PathBuf> {
    home_from(std::env::var_os("USERPROFILE"), std::env::var_os("HOME"))
}

fn home_from(
    user_profile: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    [user_profile, home]
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())
        .map(PathBuf::from)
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
    fn the_build_fingerprint_is_the_hash_of_the_running_program() {
        let program = std::env::current_exe().expect("test program");

        assert_eq!(
            build_fingerprint().expect("fingerprint"),
            cache::hash_file_full(&program).expect("hash")
        );
        assert_eq!(build_fingerprint(), build_fingerprint());
    }

    #[test]
    fn an_empty_home_variable_does_not_count_as_a_home() {
        let set = |value: &str| Some(std::ffi::OsString::from(value));

        assert_eq!(
            home_from(set(""), set("/home/reader")),
            Some(PathBuf::from("/home/reader"))
        );
        assert_eq!(
            home_from(set("C:\\Users\\reader"), set("/home/reader")),
            Some(PathBuf::from("C:\\Users\\reader"))
        );
        assert_eq!(home_from(set(""), set("")), None);
        assert_eq!(home_from(None, None), None);
    }

    #[test]
    fn batch_names_never_reuse_a_numbered_destination() {
        let inputs = ["a.pdf", "a.html", "a.pdf.epub", "A.PDF-2.html", "b.pdf"].map(PathBuf::from);
        let outputs = markdown_output_paths(&inputs, Some(Path::new("out")));
        assert_eq!(
            outputs,
            [
                "out/a.pdf.md",
                "out/a.html.md",
                "out/a.pdf-3.md",
                "out/A.PDF-2.md",
                "out/b.md"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn documents_sharing_a_name_get_markdown_files_that_do_not_collide() {
        let inputs: Vec<PathBuf> = ["books/a.pdf", "books/a.epub", "books/b.pdf", "notes/b.pdf"]
            .into_iter()
            .map(PathBuf::from)
            .collect();

        assert_eq!(
            markdown_output_paths(&inputs, Some(Path::new("out"))),
            [
                "out/a.pdf.md",
                "out/a.epub.md",
                "out/b.pdf.md",
                "out/b.pdf-2.md"
            ]
            .map(PathBuf::from)
        );
        assert_eq!(
            markdown_output_paths(&inputs, None),
            [
                "books/a.pdf.md",
                "books/a.epub.md",
                "books/b.md",
                "notes/b.md"
            ]
            .map(PathBuf::from)
        );
    }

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
            readiness_score: 0.0,
            furniture_blocks: 0,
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
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            }],
            page_router: None,
            table_honesty: None,
            outline_applied: false,
            struct_tree_used: false,
            text_coverage: None,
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
            readiness_score: 0.0,
            furniture_blocks: 0,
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
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            }],
            page_router: None,
            table_honesty: None,
            outline_applied: false,
            struct_tree_used: false,
            text_coverage: None,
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
            .join("fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn the_quick_audit_gives_the_figures_of_a_conversion() {
        for name in [
            "dummy.pdf",
            "multi-column-interleaved.pdf",
            "scientific-math-mixed.pdf",
            "table-ambiguous-review.pdf",
            "table-borderless-whitespace.pdf",
            "table-numeric-misaligned.pdf",
        ] {
            let input = benchmark_fixture_path(name);
            let folder = tempfile::tempdir().expect("folder");
            let output = folder.path().join("out.md").to_string_lossy().into_owned();
            let options = Options {
                export_audit: true,
                ..Options::default()
            };
            let request = conversion_request(&input, &output, None, options);
            convert_request(&request).expect("convert");
            let exported = std::fs::read(request.paths.output_audit.unwrap()).expect("audit file");
            let exported: DocumentAudit = serde_json::from_slice(&exported).expect("audit");
            let quick = inspect_path(&input, None, 3).expect("inspect");
            let quick = quick.analysis.and_then(|analysis| analysis.audit).unwrap();
            for (quick, exported) in [
                (quick.confidence, exported.confidence),
                (quick.readiness_score, exported.readiness_score),
            ] {
                assert!(
                    (quick - exported).abs() < 1e-6,
                    "{name}: {quick} {exported}"
                );
            }
        }
    }

    fn report_with_dotted_pages_and_ragged_tables() -> String {
        use crate::test_pdf::{Font, pdf_of_pages, text};

        let topics = ["sales", "costs", "staff", "stock", "loans", "plants"];
        let prose = |page: usize| {
            let topic = topics[page % topics.len()];
            let mut runs = vec![text(
                Font::HelveticaBold,
                14.0,
                54.0,
                72.0,
                format!("Review of {topic}"),
            )];
            for line in 0..18 {
                runs.push(text(
                    Font::Helvetica,
                    11.0,
                    54.0,
                    110.0 + 15.0 * line as f64,
                    format!("The board looked at {topic} in part {line} and agreed on the plan for the coming year."),
                ));
            }
            runs
        };
        let dots = || {
            vec![text(
                Font::Helvetica,
                11.0,
                54.0,
                400.0,
                ". . . . . . . . . . . . . . . .",
            )]
        };
        let table = |page: usize| {
            let mut runs = vec![text(
                Font::HelveticaBold,
                14.0,
                54.0,
                72.0,
                format!("Schedule {page}"),
            )];
            let rows = [
                "Unit           Owner        Due        Status note",
                "north-plant    Maya         12:30      manual  review needed",
                "south-plant    Leon                    waiting on upstream ack",
                "east-plant     Priya        16:45      ready if table aligns",
                "west-plant     Nora         18:00      hold until numeric fix",
            ];
            for (line, row) in rows.iter().enumerate() {
                runs.push(text(
                    Font::Courier,
                    10.0,
                    54.0,
                    110.0 + 15.0 * line as f64,
                    *row,
                ));
            }
            runs
        };
        let pages: Vec<_> = (0..12)
            .map(|page| match page {
                3 | 8 => dots(),
                5 | 6 | 10 => table(page),
                _ => prose(page),
            })
            .collect();
        let path = std::env::temp_dir().join(format!(
            "oximd-report-{}-{:?}.pdf",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, pdf_of_pages(&pages)).expect("write report");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_report_with_dotted_pages_and_ragged_tables_asks_for_table_review_not_ocr() {
        let report = report_with_dotted_pages_and_ragged_tables();
        let info = inspect_path(&report, None, 3).expect("inspect");
        let _ = std::fs::remove_file(&report);
        let analysis = info.analysis.expect("analysis");
        let audit = analysis.audit.expect("audit");

        assert!(!audit.ocr_recommended);
        assert_eq!(analysis.recommended_processing, "manual_review");
        assert!((analysis.confidence - audit.confidence).abs() < f64::EPSILON);
        let signals = analysis.risk_signals;
        assert!(
            signals.iter().any(|signal| signal == "table_layout"),
            "{signals:?}"
        );
        assert!(
            !signals
                .iter()
                .any(|signal| signal == "ocr_needed" || signal == "reading_order"),
            "{signals:?}"
        );
        let warnings: Vec<&str> = audit
            .warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect();
        assert!(warnings.contains(&"document_tables"), "{warnings:?}");
        assert!(
            !warnings.contains(&"document_reading_order"),
            "{warnings:?}"
        );
    }

    #[test]
    fn layout_inspection_of_the_report_shows_the_same_table_risk() {
        let report = report_with_dotted_pages_and_ragged_tables();
        let layout =
            inspect_layout_path(&report, None, &Options::default()).expect("layout inspect");
        let _ = std::fs::remove_file(&report);
        let audit = layout.metadata.audit;

        assert!(!audit.ocr_recommended);
        let warnings: Vec<&str> = audit
            .warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect();
        assert!(warnings.contains(&"document_tables"), "{warnings:?}");
        assert!(
            !warnings.contains(&"document_reading_order"),
            "{warnings:?}"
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
    fn inspect_ocr_environment_reports_expected_backends() {
        let status = inspect_ocr_environment();

        assert_eq!(
            status.default_strategy,
            "native Rust extraction first; OCR only for scanned/low-text pages or when forced"
        );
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
        assert_eq!(status.auto_backend, "built-in");
        assert!(
            status
                .backends
                .iter()
                .any(|backend| backend.name == "built-in" && backend.available)
        );
    }

    #[test]
    fn parse_tesseract_language_list_ignores_header_and_sorts_codes() {
        let languages = parse_tesseract_language_list(
            "List of available languages in \"C:\\Program Files\\Tesseract-OCR/tessdata/\" (3):\r\npor\r\neng\r\nosd\r\n",
        );

        assert_eq!(languages, vec!["eng", "osd", "por"]);
    }
}
