use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use oximd_convert::{
    DEFAULT_MAX_CACHE_SIZE_MB, Error, OcrEnvironmentStatus, build_fingerprint, cache_clear_all,
    cache_get_markdown, cache_store_markdown, convert_path, default_cache_dir, inspect_layout_path,
    inspect_ocr_environment, inspect_path, is_markup_document,
};
use oximd_core::{DEFAULT_CHUNK_MAX_CHARS, DEFAULT_CHUNK_MAX_TOKENS, Options, build_options};
use rayon::prelude::*;
use serde::Serialize;

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser, Debug)]
#[command(
    name = "oximd",
    version,
    about = "Convert PDF, EPUB and HTML to clean Markdown, structured JSON and RAG chunks"
)]
struct Args {
    /// PDF, EPUB or HTML file, or a folder with --batch
    input: Option<String>,
    /// Markdown output path [default: the input path with a .md extension]
    #[arg(short, long)]
    output: Option<String>,
    /// Convert every PDF, EPUB and HTML file in the input folder
    #[arg(long)]
    batch: bool,
    /// Files converted at once with --batch
    #[arg(long, default_value_t = 1)]
    workers: usize,
    /// Convert again instead of reusing a cached result
    #[arg(long)]
    no_cache: bool,
    /// Print how long each conversion phase takes (or set OXIMD_PHASE_TIMINGS)
    #[arg(short, long)]
    verbose: bool,
    /// OCR no pages, only pages without usable text, or every page
    #[arg(long, default_value = "off", value_parser = ["off", "auto", "force"])]
    ocr: String,
    /// OCR engine; tesseract needs the tesseract command on PATH
    #[arg(long = "ocr-backend", default_value = "auto", value_parser = ["auto", "tesseract"])]
    ocr_backend: String,
    /// Tesseract languages, such as eng+por
    #[arg(long = "ocr-lang", alias = "ocr-language")]
    ocr_language: Option<String>,
    /// Folder holding the Tesseract language data
    #[arg(long = "tessdata-dir", alias = "tesseract-data-dir")]
    tesseract_data_dir: Option<String>,
    /// Output preset: standard, clean (alias ai) or fast
    #[arg(long)]
    mode: Option<String>,
    /// fast skips the slower repairs; quality runs all of them
    #[arg(long, value_parser = ["fast", "quality"])]
    profile: Option<String>,
    /// preserve keeps the text as extracted, smart tidies it, llm also trims it for language models
    #[arg(long = "content-mode", value_parser = ["preserve", "smart", "llm"])]
    content_mode: Option<String>,
    /// Convert only the first three pages
    #[arg(long)]
    preview_only: bool,
    /// Treat short lines set in capitals as headings
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    caps_to_headings: bool,
    #[arg(long = "no-caps-to-headings", action = clap::ArgAction::SetFalse, overrides_with = "caps_to_headings", hide = true)]
    _no_caps_to_headings: bool,
    /// Join short fragments back into their paragraph
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    defragment_short: bool,
    #[arg(long = "no-defragment-short", action = clap::ArgAction::SetFalse, overrides_with = "defragment_short", hide = true)]
    _no_defragment_short: bool,
    /// How much larger than body text a line must be to count as a heading
    #[arg(long, default_value_t = 1.15)]
    heading_size_ratio: f64,
    /// Longest stray line, in characters, that is joined to the text around it
    #[arg(long, default_value_t = 45)]
    orphan_max_len: usize,
    /// Drop running headers, footers and page numbers
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    remove_headers_footers: bool,
    #[arg(long = "no-remove-headers-footers", action = clap::ArgAction::SetFalse, overrides_with = "remove_headers_footers", hide = true)]
    _no_remove_headers_footers: bool,
    /// Mark where each page starts
    #[arg(long)]
    insert_page_breaks: bool,
    /// Save embedded images next to the Markdown and link them
    #[arg(long)]
    export_images: bool,
    /// Also write the structured document as JSON
    #[arg(long)]
    export_json: bool,
    /// Also write retrieval chunks with their heading paths as JSON
    #[arg(long)]
    export_chunks: bool,
    /// Also write the quality audit as JSON
    #[arg(long)]
    export_audit: bool,
    /// Fail when the audit says the result needs review
    #[arg(long)]
    strict_quality: bool,
    /// Start the Markdown with the audit's warning when the result needs review
    /// (pages that need OCR are always flagged)
    #[arg(long)]
    quality_notice: bool,
    /// Fail when the chunks are not ready to embed
    #[arg(long)]
    strict_embed: bool,
    /// Preset for retrieval: llm content plus JSON, chunks and audit
    #[arg(long)]
    ai_rag: bool,
    /// Largest chunk, in characters
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_CHARS)]
    chunk_max_chars: usize,
    /// Largest chunk, in estimated tokens
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_TOKENS)]
    chunk_max_tokens: usize,
    /// Keep small neighbouring chunks apart
    #[arg(long = "no-chunk-merge-peers", action = clap::ArgAction::SetTrue)]
    no_chunk_merge_peers: bool,
    /// Password of an encrypted PDF (or set OXIMD_PASSWORD)
    #[arg(long, env = "OXIMD_PASSWORD", hide_env_values = true)]
    password: Option<String>,
    /// Delete the conversion cache and exit
    #[arg(long)]
    clear_cache: bool,
    /// Print an MCP client entry for oximd-mcp and exit
    #[arg(long)]
    setup: bool,
    /// Report which OCR engines are available and exit
    #[arg(long = "ocr-doctor")]
    ocr_doctor: bool,
    /// Print a quick quality audit of the input and exit
    #[arg(long, conflicts_with = "layout_inspect")]
    audit: bool,
    /// Print the detected page layout and exit
    #[arg(long, conflicts_with = "audit")]
    layout_inspect: bool,
}

const PHASE_TIMINGS_VAR: &str = "OXIMD_PHASE_TIMINGS";
const CONVERTIBLE_EXTENSIONS: &[&str] = &["pdf", "epub", "html", "htm", "xhtml"];
const AUDIT_SAMPLE_PAGES: usize = 5;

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
    if args.verbose {
        std::env::set_var(PHASE_TIMINGS_VAR, "1");
    }

    let setup_command = args.input.as_deref() == Some("setup") && !Path::new("setup").exists();
    if args.setup || setup_command {
        println!("{{\n  \"oximd\": {{\n    \"command\": \"oximd-mcp\"\n  }}\n}}");
        return Ok(ExitCode::SUCCESS);
    }
    if args.clear_cache {
        let cache_dir = default_cache_dir();
        cache_clear_all(&cache_dir).map_err(|err| err.to_string())?;
        println!("Cleared cache at {}", cache_dir.display());
        return Ok(ExitCode::SUCCESS);
    }
    if args.ocr_doctor {
        print_ocr_doctor(&inspect_ocr_environment());
        return Ok(ExitCode::SUCCESS);
    }

    let input = PathBuf::from(
        args.input
            .as_deref()
            .ok_or("input file or folder is required")?,
    );
    let options = build_cli_options(&args)?;
    let password = args.password.as_deref();
    if args.layout_inspect {
        report_each(&input, args.batch, |path| {
            inspect_layout_path(path, password, &options)
        })
    } else if args.audit {
        report_each(&input, args.batch, |path| {
            inspect_path(path, password, AUDIT_SAMPLE_PAGES)
        })
    } else if args.batch {
        run_batch(&input, args.output.as_deref(), &options, &args)
    } else {
        let output = output_for_single(&input, args.output.as_deref());
        convert_guarded(&input, &output, &options, &args)
            .map_err(|err| format_typed_runtime_error(&input, &err))?;
        Ok(ExitCode::SUCCESS)
    }
}

fn report_each<T: Serialize>(
    input: &Path,
    batch: bool,
    mut inspect: impl FnMut(&str) -> Result<T, Error>,
) -> Result<ExitCode, String> {
    let mut inspect_one = |path: &Path| {
        inspect(&path.to_string_lossy()).map_err(|err| format_typed_runtime_error(path, &err))
    };
    if !batch {
        let json = serde_json::to_string_pretty(&inspect_one(input)?);
        println!("{}", json.map_err(|err| err.to_string())?);
        return Ok(ExitCode::SUCCESS);
    }
    let mut reports = Vec::new();
    let mut failed = false;
    for path in documents_in(input, &["pdf"])? {
        match inspect_one(&path) {
            Ok(report) => reports.push(report),
            Err(message) => {
                eprintln!("[ERROR] {message}");
                failed = true;
            }
        }
    }
    let json = serde_json::to_string_pretty(&reports).map_err(|err| err.to_string())?;
    println!("{json}");
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn documents_in(folder: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
    if !folder.is_dir() {
        return Err("batch mode requires a folder input".to_string());
    }
    let mut documents: Vec<PathBuf> = fs::read_dir(folder)
        .map_err(|err| err.to_string())?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension().is_some_and(|extension| {
                let extension = extension.to_string_lossy();
                extensions
                    .iter()
                    .any(|wanted| extension.eq_ignore_ascii_case(wanted))
            })
        })
        .collect();
    documents.sort();
    Ok(documents)
}

fn build_cli_options(args: &Args) -> Result<Options, String> {
    let mut options = build_options(
        args.mode.as_deref(),
        Some(&args.ocr),
        Some(&args.ocr_backend),
        args.profile.as_deref(),
        args.content_mode.as_deref(),
        args.export_images,
        args.export_json || args.ai_rag,
        args.export_chunks || args.ai_rag,
    )?;
    options.ocr_language = non_empty(args.ocr_language.as_deref());
    options.tesseract_data_dir = non_empty(args.tesseract_data_dir.as_deref());
    options.preview_only = args.preview_only;
    options.caps_to_headings = args.caps_to_headings;
    options.defragment_short = args.defragment_short;
    options.heading_size_ratio = args.heading_size_ratio;
    options.orphan_max_len = args.orphan_max_len;
    options.remove_headers_footers = args.remove_headers_footers;
    options.insert_page_breaks = args.insert_page_breaks;
    options.chunk_max_chars = args.chunk_max_chars;
    options.chunk_max_tokens = args.chunk_max_tokens;
    options.chunk_merge_peers = !args.no_chunk_merge_peers;
    options.export_audit = args.export_audit || args.ai_rag;
    options.strict_quality = args.strict_quality;
    options.quality_notice = args.quality_notice;
    options.strict_embed = args.strict_embed;
    options.ai_rag = args.ai_rag;
    if args.ai_rag && args.content_mode.is_none() {
        options.content_mode = "llm".to_string();
    }
    Ok(options)
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn print_ocr_doctor(status: &OcrEnvironmentStatus) {
    println!("OxiMD OCR doctor");
    println!("strategy: {}", status.default_strategy);
    println!("auto_backend: {}", status.auto_backend);
    for backend in &status.backends {
        let state = if backend.available {
            "available"
        } else {
            "unavailable"
        };
        println!();
        println!("backend: {} ({state})", backend.name);
        println!("detail: {}", backend.detail);
        for (label, path) in &backend.resolved_paths {
            println!("{label}: {path}");
        }
        if !backend.languages.is_empty() {
            println!("languages: {}", backend.languages.join(", "));
        }
    }
}

fn options_cache_hash(options: &Options) -> Result<String, String> {
    Ok(format!("{}:{}", build_fingerprint(), options.cache_key()?))
}

fn output_for_single(input_path: &Path, output: Option<&str>) -> PathBuf {
    output.map_or_else(|| input_path.with_extension("md"), PathBuf::from)
}

fn batch_output_paths(inputs: &[PathBuf], output_dir: &Path) -> Vec<PathBuf> {
    let stem_key = |input: &PathBuf| {
        input
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    };
    let mut stem_counts: HashMap<String, usize> = HashMap::new();
    for input in inputs {
        *stem_counts.entry(stem_key(input)).or_default() += 1;
    }
    inputs
        .iter()
        .map(|input| {
            let name = if stem_counts[&stem_key(input)] > 1 {
                input.file_name()
            } else {
                input.file_stem()
            };
            output_dir.join(format!("{}.md", name.unwrap_or_default().to_string_lossy()))
        })
        .collect()
}

fn format_typed_runtime_error(path: &Path, err: &Error) -> String {
    format!("[{}] {}: {err}", err.kind(), path.display())
}

fn format_batch_failure_summary(total: usize, failures: &[(PathBuf, Error)]) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for (_, err) in failures {
        *counts.entry(err.kind()).or_default() += 1;
    }
    let mut ordered: Vec<(&str, usize)> = counts.into_iter().collect();
    ordered.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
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

fn convert_guarded(
    input_path: &Path,
    output_path: &Path,
    options: &Options,
    args: &Args,
) -> Result<(), Error> {
    panic::catch_unwind(AssertUnwindSafe(|| {
        convert_one(input_path, output_path, options, args, &default_cache_dir())
    }))
    .unwrap_or_else(|_| Err(Error::Conversion("conversion crashed on this file".into())))
}

fn cache_allowed(args: &Args, options: &Options) -> bool {
    let needs_side_outputs = options.export_images
        || options.export_json
        || options.export_chunks
        || options.export_audit;
    let protected = args
        .password
        .as_deref()
        .is_some_and(|password| !password.is_empty());
    !args.no_cache && !needs_side_outputs && !protected
}

fn convert_one(
    input_path: &Path,
    output_path: &Path,
    options: &Options,
    args: &Args,
    cache_dir: &Path,
) -> Result<(), Error> {
    let timer = StageTimer::new(input_path);
    if !input_path.exists() {
        return Err(Error::NotFound(input_path.to_path_buf()));
    }
    if (options.strict_quality || options.strict_embed)
        && is_markup_document(&input_path.to_string_lossy())
    {
        return Err(Error::Conversion(
            "--strict-quality and --strict-embed check PDF input only; EPUB and HTML cannot pass them"
                .to_string(),
        ));
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let use_cache = cache_allowed(args, options);
    let options_hash = use_cache.then(|| options_cache_hash(options)).transpose()?;

    if use_cache {
        let started = Instant::now();
        let cached = cache_get_markdown(cache_dir, input_path, options_hash.as_deref())?;
        timer.log(
            if cached.is_some() {
                "cache_lookup_hit"
            } else {
                "cache_lookup_miss"
            },
            started,
        );
        if let Some(markdown) = cached {
            fs::write(output_path, markdown.as_bytes())?;
            timer.log_total();
            println!("Cached -> {}", output_path.display());
            return Ok(());
        }
    }

    let started = Instant::now();
    let markdown = convert_path(
        &input_path.to_string_lossy(),
        &output_path.to_string_lossy(),
        args.password.as_deref(),
        options.clone(),
    )?;
    timer.log("convert_path", started);
    if options.export_audit && is_markup_document(&input_path.to_string_lossy()) {
        eprintln!(
            "[WARN] {}: the audit covers PDF input; it was not written",
            input_path.display()
        );
    }

    if use_cache {
        let started = Instant::now();
        if let Err(err) = cache_store_markdown(
            cache_dir,
            input_path,
            &markdown,
            options_hash.as_deref(),
            DEFAULT_MAX_CACHE_SIZE_MB,
        ) {
            eprintln!(
                "[WARN] cache store failed for {}: {err}",
                input_path.display()
            );
        }
        timer.log("cache_store", started);
    }

    timer.log_total();
    println!("Saved -> {}", output_path.display());
    Ok(())
}

struct StageTimer<'a> {
    input: &'a Path,
    started: Instant,
    enabled: bool,
}

impl<'a> StageTimer<'a> {
    fn new(input: &'a Path) -> Self {
        Self {
            input,
            started: Instant::now(),
            enabled: std::env::var_os(PHASE_TIMINGS_VAR).is_some(),
        }
    }

    fn log(&self, stage: &str, started: Instant) {
        if self.enabled {
            eprintln!(
                "[TIMING] {} stage={stage} ms={}",
                self.input.display(),
                started.elapsed().as_millis()
            );
        }
    }

    fn log_total(&self) {
        self.log("total", self.started);
    }
}

fn run_batch(
    folder: &Path,
    output: Option<&str>,
    options: &Options,
    args: &Args,
) -> Result<ExitCode, String> {
    let inputs = documents_in(folder, CONVERTIBLE_EXTENSIONS)?;
    let output_dir = output.map_or_else(|| folder.to_path_buf(), PathBuf::from);
    fs::create_dir_all(&output_dir).map_err(|err| err.to_string())?;
    let jobs: Vec<(&PathBuf, PathBuf)> = inputs
        .iter()
        .zip(batch_output_paths(&inputs, &output_dir))
        .collect();

    let convert = |(input, output): &(&PathBuf, PathBuf)| {
        convert_guarded(input, output, options, args)
            .err()
            .map(|err| (input.to_path_buf(), err))
    };
    let failures: Vec<(PathBuf, Error)> = if args.workers > 1 {
        rayon::ThreadPoolBuilder::new()
            .num_threads(args.workers)
            .build()
            .map_err(|err| err.to_string())?
            .install(|| jobs.par_iter().filter_map(convert).collect())
    } else {
        jobs.iter().filter_map(convert).collect()
    };

    for (input, err) in &failures {
        eprintln!("[ERROR] {}", format_typed_runtime_error(input, err));
    }
    if let Some(summary) = format_batch_failure_summary(inputs.len(), &failures) {
        eprintln!("{summary}");
    }
    Ok(if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

#[cfg(test)]
mod tests;
