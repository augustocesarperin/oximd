use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;
use std::thread;
use std::time::Instant;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use oximd_convert::{
    Error, OcrBackendStatus, build_fingerprint, cache_clear_all, cache_get_markdown, cache_key,
    cache_store_markdown, convert_path, default_cache_dir, files_below, has_pages, inspect_path,
    is_document, markdown_output_paths, ocr_backends, read_path,
};
use oximd_core::{
    DEFAULT_CHUNK_MAX_TOKENS, Mode, OcrBackend, OcrMode, Options, UnknownChoice, listen_to_progress,
};
use oximd_search::{Guide, Library, Pictures};
use rayon::prelude::*;
use serde::Serialize;
use tempfile::NamedTempFile;

mod mcp;

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const STANDARD_STREAM: &str = "-";
const EXAMPLES: &str = "\
Examples:
  oximd book.pdf                   writes book.md
  oximd report.docx -o out.md      writes out.md
  oximd book.pdf -o -              prints the Markdown
  oximd books/ --batch             converts every document in the folder
  oximd slides.pdf --ocr pictures  reads the text in pictures too";

#[derive(Parser, Debug)]
#[command(
    name = "oximd",
    version,
    about = "Convert PDF, Word, Excel, PowerPoint, EPUB and HTML to clean Markdown, structured JSON and RAG chunks",
    after_help = EXAMPLES,
    arg_required_else_help = true
)]
struct Args {
    /// PDF, Word, Excel, PowerPoint, EPUB or HTML file, a picture, - for standard input, or a folder with --batch, --search or --quote
    input: Option<String>,
    /// Markdown output path, or - to print the Markdown [default: the input path with a .md extension]
    #[arg(short, long)]
    output: Option<String>,
    /// Convert every document in the input folder and in the folders inside it
    #[arg(long)]
    batch: bool,
    /// Files converted at once with --batch
    #[arg(long, default_value_t = files_at_once(), hide_short_help = true)]
    workers: usize,
    /// Print the places of a document, or of a folder of Markdown, that match a few words
    #[arg(long, value_name = "WORDS")]
    search: Option<String>,
    /// Most places that --search prints
    #[arg(long, default_value_t = 6, hide_short_help = true)]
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
    /// Serve AI programs over MCP on standard input and output; the input folder is the library they search
    #[arg(long)]
    mcp: bool,
    /// Convert again instead of reusing a cached result
    #[arg(long, hide_short_help = true)]
    no_cache: bool,
    /// Print how long each conversion phase takes (or set OXIMD_PHASE_TIMINGS)
    #[arg(short, long, hide_short_help = true)]
    verbose: bool,
    /// Read scans (auto), the text in pictures too (pictures), every page as a picture (force) or none (off) [default: auto, or off with --fast]
    #[arg(long, value_parser = one_of::<OcrMode>(OcrMode::NAMES))]
    ocr: Option<OcrMode>,
    /// OCR engine; tesseract needs the tesseract command on PATH
    #[arg(long = "ocr-backend", default_value_t, value_parser = one_of::<OcrBackend>(OcrBackend::NAMES), hide_short_help = true)]
    ocr_backend: OcrBackend,
    /// Tesseract languages, such as eng+por
    #[arg(long = "ocr-lang")]
    ocr_language: Option<String>,
    /// Take the text of the PDF without looking at its pages: many times faster on short PDFs
    #[arg(long)]
    fast: bool,
    /// Keep running headers, footers and page numbers
    #[arg(long, hide_short_help = true)]
    keep_headers_footers: bool,
    /// Mark in the Markdown where each page starts, as <!-- page 12 -->
    #[arg(long)]
    mark_pages: bool,
    /// Save the figures and pictures next to the Markdown and link them
    #[arg(long)]
    export_images: bool,
    /// Also write a page that shows the original beside the Markdown, the doubtful pages first
    #[arg(long)]
    compare: bool,
    /// Also write the structured document as JSON
    #[arg(long, hide_short_help = true)]
    export_json: bool,
    /// Also write retrieval chunks with their heading paths as JSON
    #[arg(long, hide_short_help = true)]
    export_chunks: bool,
    /// Also write the quality audit as JSON
    #[arg(long, hide_short_help = true)]
    export_audit: bool,
    /// Fail when the audit says the result needs review
    #[arg(long, hide_short_help = true)]
    strict_quality: bool,
    /// Everything for retrieval: tidy text without contents and index pages, plus JSON, chunks and audit
    #[arg(long)]
    ai_rag: bool,
    /// Largest chunk, in estimated tokens
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_TOKENS, hide_short_help = true)]
    chunk_max_tokens: usize,
    /// Password of an encrypted PDF (or set OXIMD_PASSWORD)
    #[arg(long, env = "OXIMD_PASSWORD", hide_env_values = true)]
    password: Option<String>,
    /// Delete the conversion cache and exit
    #[arg(long, hide_short_help = true)]
    clear_cache: bool,
    /// Print the entry for an MCP client and exit
    #[arg(long)]
    setup: bool,
    /// Report which OCR engines are available and exit
    #[arg(long = "ocr-doctor", hide_short_help = true)]
    ocr_doctor: bool,
    /// Print a quick quality audit of the input and exit
    #[arg(long, hide_short_help = true)]
    audit: bool,
}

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

fn mcp_entry(program: Option<&Path>) -> serde_json::Value {
    let command = program
        .and_then(Path::to_str)
        .unwrap_or(env!("CARGO_PKG_NAME"));
    serde_json::json!({ "oximd": { "command": command, "args": ["--mcp"] } })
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
    if args.mcp {
        mcp::run(args.input.map(PathBuf::from)).map_err(|err| err.to_string())?;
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

    let name = args
        .input
        .as_deref()
        .ok_or("input file or folder is required")?;
    let piped = match name {
        STANDARD_STREAM => Some(saved_standard_input().map_err(|err| err.to_string())?),
        _ => None,
    };
    let input = piped.as_ref().map_or(Path::new(name), NamedTempFile::path);
    let answer = ask(input, &args).map_err(|err| format_typed_runtime_error(input, &err))?;
    if let Some(code) = answer {
        return Ok(code);
    }
    if input.is_dir() && !args.batch {
        return Err(format!(
            "{name} is a folder: add --batch to convert every document in it"
        ));
    }
    if !args.batch && io::stderr().is_terminal() {
        listen_to_progress(show_progress);
    }
    let options = build_cli_options(&args);
    let output = args.output.as_deref();
    if args.audit {
        return print_audits(input, args.batch, args.password.as_deref());
    }
    if output == Some(STANDARD_STREAM) || piped.is_some() && output.is_none() {
        print_markdown(input, options, &args)?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.batch {
        return run_batch(input, output, &options, &args);
    }
    let output = output_for_single(input, output);
    convert_one(input, &output, &options, &args, &default_cache_dir())
        .map_err(|err| format_typed_runtime_error(input, &err))?;
    Ok(ExitCode::SUCCESS)
}

fn show_progress(done: usize, all: usize) {
    if done < all {
        eprint!("\rRead {done} of {all} pictures");
    } else {
        eprint!("\r{:40}\r", "");
    }
}

fn saved_standard_input() -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new()?;
    io::copy(&mut io::stdin().lock(), &mut file)?;
    Ok(file)
}

fn print_markdown(input: &Path, options: Options, args: &Args) -> Result<(), String> {
    if args.batch || writes_other_files(&options) {
        return Err("only the Markdown of one document can be printed: name a file with -o".into());
    }
    let markdown = read_path(&input.to_string_lossy(), args.password.as_deref(), options)
        .map_err(|err| format_typed_runtime_error(input, &err))?;
    print_line(&markdown).map_err(|err| err.to_string())?;
    warn_of_missing_text(input, &markdown);
    Ok(())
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
    let is_pdf = |path: &Path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    };
    for path in documents_in(input, is_pdf)? {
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

fn documents_in(folder: &Path, is_wanted: fn(&Path) -> bool) -> Result<Vec<PathBuf>, String> {
    if !folder.is_dir() {
        return Err("batch mode requires a folder input".to_string());
    }
    let mut documents: Vec<PathBuf> = files_below(folder)
        .map_err(|err| err.to_string())?
        .iter()
        .map(fs::DirEntry::path)
        .filter(|path| is_wanted(path) && path.is_file())
        .collect();
    documents.sort_by(|left, right| (left.parent(), left).cmp(&(right.parent(), right)));
    if documents.is_empty() {
        eprintln!("[WARNING] no document in {}", folder.display());
    }
    Ok(documents)
}

fn build_cli_options(args: &Args) -> Options {
    let language = args.ocr_language.as_deref().map(str::trim);
    Options {
        mode: if args.fast {
            Mode::Fast
        } else {
            Mode::Standard
        },
        ai_rag: args.ai_rag,
        ocr_mode: args.ocr.unwrap_or(if args.fast {
            OcrMode::Off
        } else {
            OcrMode::default()
        }),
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
        compare: args.compare,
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

fn writes_other_files(options: &Options) -> bool {
    options.export_images
        || options.export_json
        || options.export_chunks
        || options.export_audit
        || options.compare
}

fn cache_allowed(input: &Path, args: &Args, options: &Options) -> bool {
    let protected = args
        .password
        .as_deref()
        .is_some_and(|password| !password.is_empty());
    let external_ocr = oximd_convert::extraction::ocr::uses_external_reader(options);
    if args.no_cache || writes_other_files(options) || protected || external_ocr {
        return false;
    }
    !options.ocr_mode.reads_pictures()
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
            warn_of_missing_text(input_path, &markdown);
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
    if options.compare && has_pages(input_path) {
        let page = output_path.with_extension("compare.html");
        print_line(format_args!("Compare -> {}", page.display()))?;
    } else if options.compare {
        eprintln!(
            "[WARNING] {}: only a PDF or a picture has pages to compare",
            input_path.display()
        );
    }
    warn_of_missing_text(input_path, &markdown);
    Ok(())
}

fn warn_of_missing_text(input: &Path, markdown: &str) {
    let mut notices = markdown
        .split("\n\n")
        .take_while(|part| part.starts_with("> "));
    let missing = notices.find_map(|notice| {
        notice
            .strip_prefix("> OxiMD: ")
            .or_else(|| notice.strip_prefix("> [!WARNING]\n> "))
    });
    if let Some(missing) = missing {
        eprintln!("[WARNING] {}: {missing}", input.display());
    }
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
    let inputs = documents_in(folder, is_document)?;
    let output_dir = output.map_or(folder, Path::new);
    fs::create_dir_all(output_dir).map_err(|err| err.to_string())?;
    let mut jobs: Vec<(&PathBuf, PathBuf)> = Vec::with_capacity(inputs.len());
    for together in inputs.chunk_by(|left, right| left.parent() == right.parent()) {
        let parent = together[0].parent().unwrap_or(folder);
        let output_dir = output_dir.join(parent.strip_prefix(folder).unwrap_or(parent));
        let outputs = markdown_output_paths(together, Some(&output_dir));
        jobs.extend(together.iter().zip(outputs));
    }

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
