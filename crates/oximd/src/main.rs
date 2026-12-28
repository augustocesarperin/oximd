use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;
use std::thread;
use std::time::Instant;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use oximd_convert::{
    Error, OcrBackendStatus, build_fingerprint, cache_clear_all, cache_get_markdown, cache_key,
    cache_store_markdown, convert_path, default_cache_dir, inspect_path, markdown_output_paths,
    ocr_backends,
};
use oximd_core::{DEFAULT_CHUNK_MAX_TOKENS, Mode, OcrBackend, OcrMode, Options, UnknownChoice};
use oximd_search::{Guide, Library, Pictures};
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
    /// PDF, EPUB or HTML file, or a folder with --batch, --search or --quote
    input: Option<String>,
    /// Markdown output path [default: the input path with a .md extension]
    #[arg(short, long)]
    output: Option<String>,
    /// Convert every PDF, EPUB and HTML file in the input folder
    #[arg(long)]
    batch: bool,
    /// Files converted at once with --batch
    #[arg(long, default_value_t = files_at_once())]
    workers: usize,
    /// Print the places of a document, or of a folder of Markdown, that match a few words
    #[arg(long, value_name = "WORDS")]
    search: Option<String>,
    /// Most places that --search prints
    #[arg(long, default_value_t = 6)]
    limit: usize,
    /// Print a part of a document: a title, "Figure 5-2", "page 213" or "line 8412"; without a value, its titles
    #[arg(long, value_name = "PLACE", num_args = 0..=1, default_missing_value = "")]
    read: Option<String>,
    /// Tell whether a quote stands word for word in a document or a folder of Markdown, and where
    #[arg(long, value_name = "TEXT")]
    quote: Option<String>,
    /// Write a skill for AI agents that find, read and quote the texts of the input folder, such as ~/.claude/skills/library
    #[arg(long, value_name = "FOLDER")]
    skill: Option<PathBuf>,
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
    #[arg(long = "ocr-lang")]
    ocr_language: Option<String>,
    /// standard keeps the spacing of the text, clean (alias ai) tidies it for an AI, fast skips the slower repairs
    #[arg(long, default_value_t)]
    mode: Mode,
    /// Keep running headers, footers and page numbers
    #[arg(long)]
    keep_headers_footers: bool,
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
    /// Everything for retrieval: tidy text without contents and index pages, plus JSON, chunks and audit
    #[arg(long)]
    ai_rag: bool,
    /// Largest chunk, in estimated tokens
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_TOKENS)]
    chunk_max_tokens: usize,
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
    #[arg(long)]
    audit: bool,
}

const CONVERTIBLE_EXTENSIONS: &[&str] = &["pdf", "epub", "html", "htm", "xhtml"];
const MAX_FILES_AT_ONCE: usize = 4;
const GUIDE: Guide = Guide {
    to_read: "Read one: its document with --read \"line N\".",
    to_convert: "--batch --export-images --mark-pages on their folder writes it.",
};

fn files_at_once() -> usize {
    thread::available_parallelism().map_or(1, |processors| processors.get().min(MAX_FILES_AT_ONCE))
}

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
        print_line(ocr_doctor_report(&ocr_backends())).map_err(|err| err.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }

    let input = PathBuf::from(
        args.input
            .as_deref()
            .ok_or("input file or folder is required")?,
    );
    let answer = ask(&input, &args).map_err(|err| format_typed_runtime_error(&input, &err))?;
    if let Some(code) = answer {
        return Ok(code);
    }
    if input.is_dir() && !args.batch {
        let folder = input.display();
        return Err(format!(
            "{folder} is a folder: add --batch to convert every document in it"
        ));
    }
    let options = build_cli_options(&args);
    if args.audit {
        print_audits(&input, args.batch, args.password.as_deref())
    } else if args.batch {
        run_batch(&input, args.output.as_deref(), &options, &args)
    } else {
        let output = output_for_single(&input, args.output.as_deref());
        convert_one(&input, &output, &options, &args, &default_cache_dir())
            .map_err(|err| format_typed_runtime_error(&input, &err))?;
        Ok(ExitCode::SUCCESS)
    }
}

fn ask(input: &Path, args: &Args) -> Result<Option<ExitCode>, Error> {
    let library = Library::new(None);
    let mut code = ExitCode::SUCCESS;
    let answer = if let Some(words) = &args.search {
        library.find(input, words, args.limit, GUIDE)?
    } else if let Some(place) = &args.read {
        library.read(input, place, Pictures::Named)?.text
    } else if let Some(quote) = &args.quote {
        let verdict = library.check(input, quote, GUIDE)?;
        if !verdict.is_word_for_word {
            code = ExitCode::FAILURE;
        }
        verdict.text
    } else if let Some(skill) = &args.skill {
        library.write_skill(input, &from_home(skill), &command(), GUIDE)?
    } else {
        return Ok(None);
    };
    print_line(answer)?;
    Ok(Some(code))
}

fn from_home(path: &Path) -> PathBuf {
    let home = std::env::home_dir();
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_path_buf(),
    }
}

fn command() -> String {
    let name = env!("CARGO_PKG_NAME");
    let Ok(place) = std::env::current_exe() else {
        return name.to_owned();
    };
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let known = std::env::split_paths(&folders)
        .map(|folder| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|file| file.is_file());
    let is_this = |file: PathBuf| file.canonicalize().ok() == place.canonicalize().ok();
    if known.is_some_and(is_this) {
        return name.to_owned();
    }
    let mut place = place.to_string_lossy().into_owned();
    if cfg!(windows) {
        place = place.replace('\\', "/");
    }
    if place.contains(' ') {
        format!("\"{place}\"")
    } else {
        place
    }
}

fn print_audits(input: &Path, batch: bool, password: Option<&str>) -> Result<ExitCode, String> {
    let audit = |path: &Path| {
        inspect_path(&path.to_string_lossy(), password)
            .map_err(|err| format_typed_runtime_error(path, &err))
    };
    if !batch {
        print_json(&audit(input)?)?;
        return Ok(ExitCode::SUCCESS);
    }
    let mut reports = Vec::new();
    let mut code = ExitCode::SUCCESS;
    for path in documents_in(input, &["pdf"])? {
        match audit(&path) {
            Ok(report) => reports.push(report),
            Err(message) => {
                eprintln!("[ERROR] {message}");
                code = ExitCode::FAILURE;
            }
        }
    }
    print_json(&reports)?;
    Ok(code)
}

fn print_json(value: &impl Serialize) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value).map_err(|err| err.to_string())?;
    print_line(json).map_err(|err| err.to_string())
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
    let language = args.ocr_language.as_deref().map(str::trim);
    Options {
        mode: args.mode,
        ai_rag: args.ai_rag,
        ocr_mode: args.ocr,
        ocr_backend: args.ocr_backend,
        ocr_language: language
            .filter(|language| !language.is_empty())
            .map(str::to_string),
        keep_headers_footers: args.keep_headers_footers,
        mark_pages: args.mark_pages,
        export_images: args.export_images,
        export_json: args.export_json || args.ai_rag,
        export_chunks: args.export_chunks || args.ai_rag,
        export_audit: args.export_audit || args.ai_rag,
        chunk_max_tokens: args.chunk_max_tokens,
        strict_quality: args.strict_quality,
    }
}

fn ocr_doctor_report(backends: &[OcrBackendStatus]) -> String {
    let mut lines = Vec::new();
    for backend in backends {
        let state = if backend.available {
            "available"
        } else {
            "unavailable"
        };
        lines.push(format!("{}: {state}", backend.name));
        lines.push(format!("  {}", backend.detail));
        if !backend.languages.is_empty() {
            lines.push(format!("  languages: {}", backend.languages.join(", ")));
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
