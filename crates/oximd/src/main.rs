use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use oximd_convert::{
    DEFAULT_MAX_CACHE_SIZE_MB, cache_clear_all, cache_get_markdown, cache_store_markdown,
    convert_path, default_cache_dir, inspect_layout_path, inspect_path,
    normalize_runtime_error_message, summarize_runtime_error,
};
use oximd_core::{
    DEFAULT_CHUNK_MAX_CHARS, DEFAULT_CHUNK_MAX_TOKENS, Options, PUBLIC_MODE_CHOICES, build_options,
    normalize_mode,
};
use rayon::prelude::*;

const CLI_CACHE_SCHEMA_VERSION: &str = "2026-04-11-code-fence-v1";

#[derive(Parser, Debug)]
#[command(name = "oximd", about = "oximd - PDF to Markdown Converter")]
struct Args {
    input: Option<String>,
    #[arg(short, long)]
    output: Option<String>,
    #[arg(long)]
    batch: bool,
    #[arg(long, default_value_t = 1)]
    workers: usize,
    #[arg(long)]
    no_cache: bool,
    #[arg(long, default_value = "auto", value_parser = ["off", "auto", "force"])]
    ocr: String,
    #[arg(long = "ocr-backend", default_value = "auto", value_parser = ["auto", "rust", "tesseract"])]
    ocr_backend: String,
    #[arg(long = "ocr-lang", alias = "ocr-language")]
    ocr_language: Option<String>,
    #[arg(long = "tessdata-dir", alias = "tesseract-data-dir")]
    tesseract_data_dir: Option<String>,
    #[arg(long)]
    mode: Option<String>,
    #[arg(long, value_parser = ["fast", "quality"])]
    profile: Option<String>,
    #[arg(long = "content-mode", value_parser = ["preserve", "smart", "llm"])]
    content_mode: Option<String>,
    #[arg(long)]
    preview_only: bool,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    caps_to_headings: bool,
    #[arg(long = "no-caps-to-headings", action = clap::ArgAction::SetFalse, overrides_with = "caps_to_headings")]
    _no_caps_to_headings: bool,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    defragment_short: bool,
    #[arg(long = "no-defragment-short", action = clap::ArgAction::SetFalse, overrides_with = "defragment_short")]
    _no_defragment_short: bool,
    #[arg(long, default_value_t = 1.15)]
    heading_size_ratio: f64,
    #[arg(long, default_value_t = 45)]
    orphan_max_len: usize,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    remove_headers_footers: bool,
    #[arg(long = "no-remove-headers-footers", action = clap::ArgAction::SetFalse, overrides_with = "remove_headers_footers")]
    _no_remove_headers_footers: bool,
    #[arg(long)]
    insert_page_breaks: bool,
    #[arg(long)]
    export_images: bool,
    #[arg(long)]
    export_json: bool,
    #[arg(long)]
    export_chunks: bool,
    #[arg(long)]
    ai_rag: bool,
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_CHARS)]
    chunk_max_chars: usize,
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_TOKENS)]
    chunk_max_tokens: usize,
    #[arg(long)]
    password: Option<String>,
    #[arg(long)]
    clear_cache: bool,
    #[arg(long)]
    setup: bool,
    #[arg(long, conflicts_with = "layout_inspect")]
    audit: bool,
    #[arg(long, conflicts_with = "audit")]
    layout_inspect: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("[ERROR] {err}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let args = Args::parse();

    if args.setup {
        println!("{{\n  \"oximd\": {{\n    \"command\": \"oximd-mcp\"\n  }}\n}}");
        return Ok(ExitCode::SUCCESS);
    }

    if args.clear_cache {
        let cache_dir = default_cache_dir();
        cache_clear_all(&cache_dir)?;
        println!("Cleared cache at {}", cache_dir.display());
        return Ok(ExitCode::SUCCESS);
    }

    let input = args
        .input
        .as_deref()
        .ok_or_else(|| "input file or folder is required".to_string())?;
    let options = build_cli_options(&args)?;

    let input_path = PathBuf::from(input);
    if args.layout_inspect {
        return run_layout_inspect(&input_path, args.password.as_deref(), &options, args.batch);
    }
    if args.audit {
        return run_audit(&input_path, args.password.as_deref(), args.batch);
    }
    if args.batch {
        let folder = if input_path.is_dir() {
            input_path
        } else {
            return Err("batch mode requires a folder input".to_string());
        };
        run_batch(&folder, args.output.as_deref(), &options, &args)
    } else {
        let output_path = output_for_single(&input_path, args.output.as_deref());
        convert_one(&input_path, &output_path, &options, &args)
            .map_err(|err| format_typed_runtime_error(&input_path, &err))?;
        Ok(ExitCode::SUCCESS)
    }
}

fn run_audit(input_path: &Path, password: Option<&str>, batch: bool) -> Result<ExitCode, String> {
    if batch {
        let folder = if input_path.is_dir() {
            input_path.to_path_buf()
        } else {
            return Err("batch mode requires a folder input".to_string());
        };
        let mut payload = Vec::new();
        let mut pdfs: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|err| err.to_string())?
            .filter_map(|entry| entry.ok().map(|value| value.path()))
            .filter(|path| {
                path.extension()
                    .map(|value| value.to_string_lossy().eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
            })
            .collect();
        pdfs.sort();
        for pdf in pdfs {
            payload.push(
                inspect_path(&pdf.to_string_lossy(), password, 5)
                    .map_err(|err| format_typed_runtime_error(&pdf, &err))?,
            );
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|err| err.to_string())?
        );
        return Ok(ExitCode::SUCCESS);
    }

    let info = inspect_path(&input_path.to_string_lossy(), password, 5)
        .map_err(|err| format_typed_runtime_error(input_path, &err))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&info).map_err(|err| err.to_string())?
    );
    Ok(ExitCode::SUCCESS)
}

fn run_layout_inspect(
    input_path: &Path,
    password: Option<&str>,
    options: &Options,
    batch: bool,
) -> Result<ExitCode, String> {
    if batch {
        let folder = if input_path.is_dir() {
            input_path.to_path_buf()
        } else {
            return Err("batch mode requires a folder input".to_string());
        };
        let mut payload = Vec::new();
        let mut pdfs: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|err| err.to_string())?
            .filter_map(|entry| entry.ok().map(|value| value.path()))
            .filter(|path| {
                path.extension()
                    .map(|value| value.to_string_lossy().eq_ignore_ascii_case("pdf"))
                    .unwrap_or(false)
            })
            .collect();
        pdfs.sort();
        for pdf in pdfs {
            payload.push(
                inspect_layout_path(&pdf.to_string_lossy(), password, options)
                    .map_err(|err| format_typed_runtime_error(&pdf, &err))?,
            );
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|err| err.to_string())?
        );
        return Ok(ExitCode::SUCCESS);
    }

    let info = inspect_layout_path(&input_path.to_string_lossy(), password, options)
        .map_err(|err| format_typed_runtime_error(input_path, &err))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&info).map_err(|err| err.to_string())?
    );
    Ok(ExitCode::SUCCESS)
}

fn build_cli_options(args: &Args) -> Result<Options, String> {
    if let Some(mode) = args.mode.as_deref() {
        let normalized = normalize_mode(Some(mode))?;
        if normalized != "standard" && !PUBLIC_MODE_CHOICES.contains(&normalized) {
            return Err(format!(
                "invalid mode '{mode}' (choose from: {})",
                PUBLIC_MODE_CHOICES.join(", ")
            ));
        }
    }

    build_options(
        args.mode.as_deref(),
        Some(args.ocr.as_str()),
        Some(args.ocr_backend.as_str()),
        args.profile.as_deref(),
        args.content_mode.as_deref(),
        args.export_images,
        args.export_json,
        args.export_chunks,
    )
    .map(|mut options| {
        options.ocr_language = non_empty_option(args.ocr_language.as_deref());
        options.tesseract_data_dir = non_empty_option(args.tesseract_data_dir.as_deref());
        options.preview_only = args.preview_only;
        options.caps_to_headings = args.caps_to_headings;
        options.defragment_short = args.defragment_short;
        options.heading_size_ratio = args.heading_size_ratio;
        options.orphan_max_len = args.orphan_max_len;
        options.remove_headers_footers = args.remove_headers_footers;
        options.insert_page_breaks = args.insert_page_breaks;
        options.chunk_max_chars = args.chunk_max_chars;
        options.chunk_max_tokens = args.chunk_max_tokens;
        options.ai_rag = args.ai_rag;
        if args.ai_rag {
            options.export_chunks = true;
            if args.content_mode.is_none() {
                options.content_mode = "llm".to_string();
            }
        }
        options
    })
}

fn non_empty_option(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn options_cache_hash(options: &Options) -> Result<String, String> {
    Ok(format!(
        "{}:{}:{}",
        env!("CARGO_PKG_VERSION"),
        CLI_CACHE_SCHEMA_VERSION,
        options.cache_key()?
    ))
}

fn output_for_single(input_path: &Path, output: Option<&str>) -> PathBuf {
    output
        .map(PathBuf::from)
        .unwrap_or_else(|| input_path.with_extension("md"))
}

fn format_typed_runtime_error(path: &Path, err: &str) -> String {
    let summary = summarize_runtime_error(err);
    format!("[{}] {}: {}", summary.kind, path.display(), summary.message)
}

fn format_batch_failure_summary(total: usize, failures: &[(PathBuf, String)]) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for (_, err) in failures {
        let kind = summarize_runtime_error(err).kind.to_string();
        *counts.entry(kind).or_default() += 1;
    }
    let mut ordered: Vec<(String, usize)> = counts.into_iter().collect();
    ordered.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    let kinds = ordered
        .into_iter()
        .map(|(kind, count)| format!("{kind}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "[SUMMARY] total={total} ok={} failed={} kinds: {kinds}",
        total.saturating_sub(failures.len()),
        failures.len()
    ))
}

fn convert_one(
    input_path: &Path,
    output_path: &Path,
    options: &Options,
    args: &Args,
) -> Result<(), String> {
    if !input_path.exists() {
        return Err("File not found".to_string());
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| normalize_runtime_error_message(err.to_string()))?;
    }

    let cache_dir = default_cache_dir();
    let use_cache = !args.no_cache;
    let needs_side_outputs = options.export_images || options.export_json || options.export_chunks;
    let options_hash = options_cache_hash(options)?;

    if use_cache && !needs_side_outputs {
        if let Some(markdown) = cache_get_markdown(&cache_dir, input_path, Some(&options_hash))? {
            fs::write(output_path, markdown.as_bytes())
                .map_err(|err| normalize_runtime_error_message(err.to_string()))?;
            println!("Cached -> {}", output_path.display());
            return Ok(());
        }
    }

    let markdown = convert_path(
        &input_path.to_string_lossy(),
        &output_path.to_string_lossy(),
        args.password.as_deref(),
        options.clone(),
    )?;

    if use_cache && !needs_side_outputs {
        let _ = cache_store_markdown(
            &cache_dir,
            input_path,
            &markdown,
            Some(&options_hash),
            None,
            DEFAULT_MAX_CACHE_SIZE_MB,
        );
    }

    println!("Saved -> {}", output_path.display());
    Ok(())
}

fn run_batch(
    folder: &Path,
    output: Option<&str>,
    options: &Options,
    args: &Args,
) -> Result<ExitCode, String> {
    let mut pdfs: Vec<PathBuf> = fs::read_dir(folder)
        .map_err(|err| err.to_string())?
        .filter_map(|entry| entry.ok().map(|value| value.path()))
        .filter(|path| {
            path.extension()
                .map(|value| value.to_string_lossy().eq_ignore_ascii_case("pdf"))
                .unwrap_or(false)
        })
        .collect();
    pdfs.sort();

    let output_dir = output
        .map(PathBuf::from)
        .unwrap_or_else(|| folder.to_path_buf());
    fs::create_dir_all(&output_dir).map_err(|err| err.to_string())?;

    let work = || {
        pdfs.par_iter()
            .map(|pdf| {
                let output_path = output_dir.join(
                    pdf.file_stem()
                        .map(|value| format!("{}.md", value.to_string_lossy()))
                        .unwrap_or_else(|| "out.md".to_string()),
                );
                (pdf.clone(), convert_one(pdf, &output_path, options, args))
            })
            .collect::<Vec<_>>()
    };

    let results = if args.workers > 1 {
        rayon::ThreadPoolBuilder::new()
            .num_threads(args.workers)
            .build()
            .map_err(|err| err.to_string())?
            .install(work)
    } else {
        pdfs.iter()
            .map(|pdf| {
                let output_path = output_dir.join(
                    pdf.file_stem()
                        .map(|value| format!("{}.md", value.to_string_lossy()))
                        .unwrap_or_else(|| "out.md".to_string()),
                );
                (pdf.clone(), convert_one(pdf, &output_path, options, args))
            })
            .collect()
    };

    let failures: Vec<(PathBuf, String)> = results
        .into_iter()
        .filter_map(|(pdf, result)| result.err().map(|err| (pdf, err)))
        .collect();
    for (pdf, err) in failures.iter() {
        eprintln!("[ERROR] {}", format_typed_runtime_error(pdf, err));
    }
    if let Some(summary) = format_batch_failure_summary(pdfs.len(), failures.as_slice()) {
        eprintln!("{summary}");
    }

    if failures.is_empty() {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("benchmarks")
            .join("fixtures")
            .join(name)
    }

    fn temp_output_dir(prefix: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nonce));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn output_defaults_to_pdf_stem() {
        let path = PathBuf::from("sample.pdf");
        assert_eq!(output_for_single(&path, None), PathBuf::from("sample.md"));
    }

    #[test]
    fn format_typed_runtime_error_prefixes_kind_and_path() {
        let formatted = format_typed_runtime_error(
            Path::new("secure.pdf"),
            "Password required to decrypt this PDF.",
        );

        assert_eq!(
            formatted,
            "[encrypted_pdf] secure.pdf: Password required to open encrypted PDF."
        );
    }

    #[test]
    fn format_batch_failure_summary_groups_failure_kinds() {
        let summary = format_batch_failure_summary(
            4,
            &[
                (
                    PathBuf::from("a.pdf"),
                    "Password required to decrypt this PDF.".to_string(),
                ),
                (
                    PathBuf::from("b.pdf"),
                    "Password required to open this PDF.".to_string(),
                ),
                (
                    PathBuf::from("c.pdf"),
                    "tesseract executable launch failed: The system cannot find the file specified. (os error 2)"
                        .to_string(),
                ),
            ],
        )
        .expect("summary");

        assert_eq!(
            summary,
            "[SUMMARY] total=4 ok=1 failed=3 kinds: encrypted_pdf=2, external_tool_missing=1"
        );
    }

    #[test]
    fn mode_builds_clean_profile() {
        let args = Args {
            input: None,
            output: None,
            batch: false,
            workers: 1,
            no_cache: false,
            ocr: "auto".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            mode: Some("clean".to_string()),
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            ai_rag: false,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };
        let options = build_cli_options(&args).expect("options");
        assert_eq!(options.profile, "quality");
        assert_eq!(options.content_mode, "smart");
    }

    #[test]
    fn build_cli_options_applies_chunk_limits() {
        let args = Args {
            input: None,
            output: None,
            batch: false,
            workers: 1,
            no_cache: false,
            ocr: "auto".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: true,
            ai_rag: false,
            chunk_max_chars: 1024,
            chunk_max_tokens: 256,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };
        let options = build_cli_options(&args).expect("options");
        assert_eq!(options.chunk_max_chars, 1024);
        assert_eq!(options.chunk_max_tokens, 256);
    }

    #[test]
    fn build_cli_options_applies_tesseract_language_options() {
        let args = Args {
            input: None,
            output: None,
            batch: false,
            workers: 1,
            no_cache: false,
            ocr: "force".to_string(),
            ocr_backend: "tesseract".to_string(),
            ocr_language: Some(" chi_sim+eng ".to_string()),
            tesseract_data_dir: Some(" D:\\tessdata ".to_string()),
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            ai_rag: false,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };
        let options = build_cli_options(&args).expect("options");
        assert_eq!(options.ocr_language.as_deref(), Some("chi_sim+eng"));
        assert_eq!(options.tesseract_data_dir.as_deref(), Some("D:\\tessdata"));
    }

    #[test]
    fn build_cli_options_ai_rag_enables_chunks_and_llm_content() {
        let args = Args {
            input: None,
            output: None,
            batch: false,
            workers: 1,
            no_cache: false,
            ocr: "auto".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            ai_rag: true,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };
        let options = build_cli_options(&args).expect("options");
        assert!(options.ai_rag);
        assert!(options.export_chunks);
        assert_eq!(options.content_mode, "llm");
    }

    #[test]
    fn convert_one_writes_markdown_via_service_runtime() {
        let input = fixture_path("dummy.pdf");
        let dir = temp_output_dir("oximd_cli_smoke");
        let output = dir.join("dummy.md");
        let options = Options::default();
        let args = Args {
            input: Some(input.to_string_lossy().into_owned()),
            output: Some(output.to_string_lossy().into_owned()),
            batch: false,
            workers: 1,
            no_cache: true,
            ocr: "off".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            ai_rag: false,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };

        convert_one(&input, &output, &options, &args).expect("convert one");
        let markdown = fs::read_to_string(&output).expect("markdown");
        assert!(!markdown.trim().is_empty());
        assert!(markdown.contains("Dummy"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_one_writes_structured_json_and_chunks() {
        let input = fixture_path("dummy.pdf");
        let dir = temp_output_dir("oximd_cli_structured");
        let output = dir.join("dummy.md");
        let options = Options {
            export_json: true,
            export_chunks: true,
            ..Options::default()
        };
        let args = Args {
            input: Some(input.to_string_lossy().into_owned()),
            output: Some(output.to_string_lossy().into_owned()),
            batch: false,
            workers: 1,
            no_cache: true,
            ocr: "off".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: true,
            export_chunks: true,
            ai_rag: false,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };

        convert_one(&input, &output, &options, &args).expect("convert one");
        assert!(output.exists());
        assert!(dir.join("dummy.structured.json").exists());
        assert!(dir.join("dummy.chunks.json").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_one_writes_ai_rag_chunk_payload() {
        let input = fixture_path("dummy.pdf");
        let dir = temp_output_dir("oximd_cli_ai_rag");
        let output = dir.join("dummy.md");
        let options = Options {
            export_chunks: true,
            ai_rag: true,
            ..Options::default()
        };
        let args = Args {
            input: Some(input.to_string_lossy().into_owned()),
            output: Some(output.to_string_lossy().into_owned()),
            batch: false,
            workers: 1,
            no_cache: true,
            ocr: "off".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            mode: None,
            profile: None,
            content_mode: None,
            preview_only: false,
            caps_to_headings: true,
            _no_caps_to_headings: false,
            defragment_short: true,
            _no_defragment_short: false,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            _no_remove_headers_footers: false,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            ai_rag: true,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            password: None,
            clear_cache: false,
            setup: false,
            audit: false,
            layout_inspect: false,
        };

        convert_one(&input, &output, &options, &args).expect("convert one");
        let chunks_text = fs::read_to_string(dir.join("dummy.chunks.json")).expect("chunks");
        assert!(chunks_text.contains("\"schema_version\":\"oximd.ai_rag.v2\""));
        assert!(!chunks_text.contains("\"markdown\""));
        assert!(chunks_text.contains("\"dense_text\""));
        assert!(chunks_text.contains("\"answer_text\""));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn options_cache_hash_changes_when_page_breaks_toggle() {
        let base = Options::default();
        let mut variant = base.clone();
        variant.insert_page_breaks = true;

        assert_ne!(
            options_cache_hash(&base).expect("base hash"),
            options_cache_hash(&variant).expect("variant hash")
        );
    }

    #[test]
    fn args_parse_audit_mode() {
        let parsed = Args::try_parse_from(["oximd", "--audit", "dummy.pdf"]).expect("args");
        assert!(parsed.audit);
        assert_eq!(parsed.input.as_deref(), Some("dummy.pdf"));
    }

    #[test]
    fn args_parse_layout_inspect_mode() {
        let parsed =
            Args::try_parse_from(["oximd", "--layout-inspect", "dummy.pdf"]).expect("args");
        assert!(parsed.layout_inspect);
        assert_eq!(parsed.input.as_deref(), Some("dummy.pdf"));
    }

    #[test]
    fn args_reject_removed_legacy_ocr_backend() {
        let err = Args::try_parse_from(["oximd", "--ocr-backend", "legacy_ocr", "dummy.pdf"])
            .expect_err("removed backend should fail");
        let text = err.to_string();
        assert!(text.contains("legacy_ocr"));
    }

    #[test]
    fn args_parse_rust_ocr_backend() {
        let parsed =
            Args::try_parse_from(["oximd", "--ocr-backend", "rust", "dummy.pdf"]).expect("args");
        assert_eq!(parsed.ocr_backend, "rust");
    }

    #[test]
    fn args_parse_tesseract_language_options() {
        let parsed = Args::try_parse_from([
            "oximd",
            "--ocr-backend",
            "tesseract",
            "--ocr-lang",
            "chi_sim+eng",
            "--tessdata-dir",
            "D:\\tessdata",
            "dummy.pdf",
        ])
        .expect("args");
        assert_eq!(parsed.ocr_backend, "tesseract");
        assert_eq!(parsed.ocr_language.as_deref(), Some("chi_sim+eng"));
        assert_eq!(parsed.tesseract_data_dir.as_deref(), Some("D:\\tessdata"));
    }
}
