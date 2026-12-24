use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;
use std::time::Instant;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use oximd_convert::{
    Error, OcrEnvironmentStatus, build_fingerprint, cache_clear_all, cache_get_markdown, cache_key,
    cache_store_markdown, convert_path, default_cache_dir, inspect_layout_path,
    inspect_ocr_environment, inspect_path, markdown_output_paths,
};
use oximd_core::{
    ContentMode, DEFAULT_CHUNK_MAX_CHARS, DEFAULT_CHUNK_MAX_TOKENS, Mode, OcrBackend, OcrMode,
    Options, Profile, UnknownChoice,
};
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
    /// OCR off, only suspect glyphs, missing text (auto), or every page (force)
    #[arg(long, default_value_t, value_parser = one_of::<OcrMode>(OcrMode::NAMES))]
    ocr: OcrMode,
    /// OCR engine; tesseract needs the tesseract command on PATH
    #[arg(long = "ocr-backend", default_value_t, value_parser = one_of::<OcrBackend>(OcrBackend::NAMES))]
    ocr_backend: OcrBackend,
    /// Tesseract languages, such as eng+por
    #[arg(long = "ocr-lang", alias = "ocr-language")]
    ocr_language: Option<String>,
    /// Folder holding the Tesseract language data
    #[arg(long = "tessdata-dir", alias = "tesseract-data-dir")]
    tesseract_data_dir: Option<String>,
    /// Output preset: standard, clean (alias ai) or fast
    #[arg(long, default_value_t)]
    mode: Mode,
    /// fast skips the slower repairs; quality runs all of them
    #[arg(long, value_parser = one_of::<Profile>(Profile::NAMES))]
    profile: Option<Profile>,
    /// preserve keeps the text as extracted, smart tidies it, llm also leaves out contents and index pages
    #[arg(long = "content-mode", value_parser = one_of::<ContentMode>(ContentMode::NAMES))]
    content_mode: Option<ContentMode>,
    /// Convert only the first three pages
    #[arg(long)]
    preview_only: bool,
    /// Treat short lines set in capitals as headings
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    caps_to_headings: bool,
    #[arg(long, hide = true)]
    no_caps_to_headings: bool,
    /// Join short fragments back into their paragraph
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    defragment_short: bool,
    #[arg(long, hide = true)]
    no_defragment_short: bool,
    /// How much larger than body text a line must be to count as a heading
    #[arg(long, default_value_t = 1.15)]
    heading_size_ratio: f64,
    /// Longest stray line, in characters, that is joined to the text around it
    #[arg(long, default_value_t = 45)]
    orphan_max_len: usize,
    /// Drop running headers, footers and page numbers
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    remove_headers_footers: bool,
    #[arg(long, hide = true)]
    no_remove_headers_footers: bool,
    /// Mark in the Markdown where each page starts, as <!-- page 12 -->
    #[arg(long)]
    mark_pages: bool,
    /// Save the figures and pictures next to the Markdown and link them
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
    /// Like --ai-rag, but write only Markdown and retrieval chunks by default
    #[arg(long)]
    rag_chunks: bool,
    /// Largest chunk, in characters
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_CHARS)]
    chunk_max_chars: usize,
    /// Token budget (o200k_base for retrieval presets, estimated otherwise; 0 disables)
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

const CONVERTIBLE_EXTENSIONS: &[&str] = &["pdf", "epub", "html", "htm", "xhtml"];
const AUDIT_SAMPLE_PAGES: usize = 5;

fn one_of<T>(names: &'static [&'static str]) -> impl TypedValueParser<Value = T>
where
    T: FromStr<Err = UnknownChoice> + Clone + Send + Sync + 'static,
{
    PossibleValuesParser::new(names).try_map(|name| name.parse())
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

fn mcp_entry(cli: Option<&Path>) -> serde_json::Value {
    let sibling =
        cli.map(|path| path.with_file_name(format!("oximd-mcp{}", std::env::consts::EXE_SUFFIX)));
    let command = sibling
        .as_deref()
        .filter(|p| p.is_file())
        .and_then(Path::to_str)
        .unwrap_or("oximd-mcp");
    serde_json::json!({ "oximd": { "command": command } })
}

fn print_line(line: impl Display) -> io::Result<()> {
    match writeln!(io::stdout(), "{line}") {
        Err(err) if err.kind() != io::ErrorKind::BrokenPipe => Err(err),
        _ => Ok(()),
    }
}

fn run() -> Result<ExitCode, String> {
    let args = Args::parse();
    if args.verbose {
        oximd_core::show_phase_timings();
    }

    let setup_command = args.input.as_deref() == Some("setup") && !Path::new("setup").exists();
    if args.setup || setup_command {
        let entry = mcp_entry(std::env::current_exe().ok().as_deref());
        print_line(format_args!("{entry:#}")).map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.clear_cache {
        let cache_dir = default_cache_dir();
        cache_clear_all(&cache_dir).map_err(|err| err.to_string())?;
        print_line(format_args!("Cleared cache at {}", cache_dir.display()))
            .map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.ocr_doctor {
        print_line(ocr_doctor_report(&inspect_ocr_environment())).map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }

    let input = PathBuf::from(
        args.input
            .as_deref()
            .ok_or("input file or folder is required")?,
    );
    if input.is_dir() && !args.batch {
        let folder = input.display();
        return Err(format!(
            "{folder} is a folder: add --batch to convert every document in it"
        ));
    }
    let options = build_cli_options(&args);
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
        convert_one(&input, &output, &options, &args, &default_cache_dir())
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
        print_line(json.map_err(|err| err.to_string())?).map_err(|err| err.to_string())?;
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
    print_line(json).map_err(|err| err.to_string())?;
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
    if documents.is_empty() {
        let (folder, wanted) = (folder.display(), extensions.join(", "));
        eprintln!("[WARNING] no {wanted} file in {folder}");
    }
    Ok(documents)
}

fn build_cli_options(args: &Args) -> Options {
    let mut options = Options::of(args.mode);
    options.ocr_mode = args.ocr;
    options.ocr_backend = args.ocr_backend;
    options.profile = args.profile.unwrap_or(options.profile);
    options.export_images = args.export_images;
    options.export_json = args.export_json || args.ai_rag;
    options.ai_rag = args.ai_rag || args.rag_chunks;
    options.export_chunks = args.export_chunks || options.ai_rag;
    options.ocr_language = non_empty(args.ocr_language.as_deref());
    options.tesseract_data_dir = non_empty(args.tesseract_data_dir.as_deref());
    options.preview_only = args.preview_only;
    options.caps_to_headings = args.caps_to_headings && !args.no_caps_to_headings;
    options.defragment_short = args.defragment_short && !args.no_defragment_short;
    options.heading_size_ratio = args.heading_size_ratio;
    options.orphan_max_len = args.orphan_max_len;
    options.remove_headers_footers = args.remove_headers_footers && !args.no_remove_headers_footers;
    options.mark_pages = args.mark_pages;
    options.chunk_max_chars = args.chunk_max_chars;
    options.chunk_max_tokens = args.chunk_max_tokens;
    options.chunk_merge_peers = !args.no_chunk_merge_peers;
    options.export_audit = args.export_audit || args.ai_rag;
    options.strict_quality = args.strict_quality;
    options.quality_notice = args.quality_notice;
    options.strict_embed = args.strict_embed;
    if options.ai_rag {
        options.content_mode = ContentMode::Llm;
    }
    options.content_mode = args.content_mode.unwrap_or(options.content_mode);
    options
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn ocr_doctor_report(status: &OcrEnvironmentStatus) -> String {
    let mut lines = vec![
        "OxiMD OCR doctor".to_string(),
        format!("strategy: {}", status.default_strategy),
        format!("auto_backend: {}", status.auto_backend),
    ];
    for backend in &status.backends {
        let state = if backend.available {
            "available"
        } else {
            "unavailable"
        };
        lines.push(String::new());
        lines.push(format!("backend: {} ({state})", backend.name));
        lines.push(format!("detail: {}", backend.detail));
        let paths = backend.resolved_paths.iter();
        lines.extend(paths.map(|(label, path)| format!("{label}: {path}")));
        if !backend.languages.is_empty() {
            lines.push(format!("languages: {}", backend.languages.join(", ")));
        }
    }
    lines.join("\n")
}

fn options_cache_hash(options: &Options, build: Option<&str>) -> Option<String> {
    Some(format!("{}:{}", build?, options.cache_key().ok()?))
}

fn output_for_single(input_path: &Path, output: Option<&str>) -> PathBuf {
    output.map_or_else(|| input_path.with_extension("md"), PathBuf::from)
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

fn cache_allowed(input: &Path, args: &Args, options: &Options) -> bool {
    let needs_side_outputs = options.export_images
        || options.export_json
        || options.export_chunks
        || options.export_audit;
    let protected = args
        .password
        .as_deref()
        .is_some_and(|password| !password.is_empty());
    let external_ocr = oximd_convert::extraction::ocr::uses_external_reader(options);
    if args.no_cache || needs_side_outputs || protected || external_ocr {
        return false;
    }
    options.ocr_mode == OcrMode::Off
        || !oximd_convert::extraction::html::file_looks_like_html(&input.to_string_lossy())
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
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let started = Instant::now();
    let cache_key = cache_allowed(input_path, args, options)
        .then(|| options_cache_hash(options, build_fingerprint()))
        .flatten()
        .and_then(|hash| cache_key(input_path, &hash).ok());
    if let Some(key) = &cache_key {
        let cached = cache_get_markdown(cache_dir, key);
        timer.log(
            if cached.is_some() {
                "cache_lookup_hit"
            } else {
                "cache_lookup_miss"
            },
            started,
        );
        if let Some(markdown) = cached {
            oximd_convert::write_cached_markdown(input_path, output_path, &markdown)?;
            timer.log_total();
            print_line(format_args!("Cached -> {}", output_path.display()))?;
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

    if let Some(key) = &cache_key {
        let started = Instant::now();
        if let Err(err) = cache_store_markdown(cache_dir, key, &markdown) {
            eprintln!(
                "[WARN] cache store failed for {}: {err}",
                input_path.display()
            );
        }
        timer.log("cache_store", started);
    }

    timer.log_total();
    print_line(format_args!("Saved -> {}", output_path.display()))?;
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
            enabled: oximd_core::phase_timings_are_shown(),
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
        .zip(markdown_output_paths(&inputs, Some(&output_dir)))
        .collect();

    let convert = |(input, output): &(&PathBuf, PathBuf)| {
        convert_one(input, output, options, args, &default_cache_dir())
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
