use std::path::PathBuf;
use std::str::FromStr;
use std::thread;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use oximd_core::{DEFAULT_CHUNK_MAX_TOKENS, Mode, OcrBackend, OcrMode, Options, UnknownChoice};

const EXAMPLES: &str = "\
Examples:
  oximd book.pdf                   writes book.md
  oximd report.docx -o out.md      writes out.md
  oximd book.pdf -o -              prints the Markdown
  oximd books/ --batch             converts every document in the folder
  oximd slides.pdf --ocr pictures  reads the text in pictures too";

const MAX_FILES_AT_ONCE: usize = 4;

#[derive(Parser, Debug)]
#[command(
    name = "oximd",
    version,
    about = "Convert PDF, Word, Excel, PowerPoint, EPUB and HTML to clean Markdown, structured JSON and RAG chunks",
    after_help = EXAMPLES,
    arg_required_else_help = true
)]
pub(super) struct Args {
    /// PDF, Word, Excel, PowerPoint, EPUB or HTML file, a picture, - for standard input, or a folder with --batch, --search or --quote
    pub(super) input: Option<String>,
    /// Markdown output path, or - to print the Markdown [default: the input path with a .md extension]
    #[arg(short, long)]
    pub(super) output: Option<String>,
    /// Convert every document in the input folder and in the folders inside it
    #[arg(long)]
    pub(super) batch: bool,
    /// Files converted at once with --batch
    #[arg(long, default_value_t = files_at_once(), hide_short_help = true)]
    pub(super) workers: usize,
    /// Print the places of a document, or of a folder of Markdown, that match a few words
    #[arg(long, value_name = "WORDS")]
    pub(super) search: Option<String>,
    /// Most places that --search prints
    #[arg(long, default_value_t = 6, hide_short_help = true)]
    pub(super) limit: usize,
    /// Print a part of a document: a title, "Figure 5-2", "page 213" or "line 8412"; without a value, its titles
    #[arg(long, value_name = "PLACE", num_args = 0..=1, default_missing_value = "")]
    pub(super) read: Option<String>,
    /// Tell whether a quote stands word for word in a document or a folder of Markdown, and where
    #[arg(long, value_name = "TEXT")]
    pub(super) quote: Option<String>,
    /// Write a skill for AI agents that find, read and quote the texts of the input folder, such as ~/.claude/skills/library
    #[arg(long, value_name = "FOLDER")]
    pub(super) skill: Option<PathBuf>,
    /// Serve AI programs over MCP on standard input and output; the input folder is the library they search
    #[arg(long)]
    pub(super) mcp: bool,
    /// Convert again instead of reusing a cached result
    #[arg(long, hide_short_help = true)]
    pub(super) no_cache: bool,
    /// Print how long each conversion phase takes (or set OXIMD_PHASE_TIMINGS)
    #[arg(short, long, hide_short_help = true)]
    pub(super) verbose: bool,
    /// Read scans (auto), the text in pictures too (pictures), every page as a picture (force) or none (off) [default: auto, or off with --fast]
    #[arg(long, value_parser = one_of::<OcrMode>(OcrMode::NAMES))]
    pub(super) ocr: Option<OcrMode>,
    /// OCR engine; tesseract needs the tesseract command on PATH
    #[arg(long = "ocr-backend", default_value_t, value_parser = one_of::<OcrBackend>(OcrBackend::NAMES), hide_short_help = true)]
    pub(super) ocr_backend: OcrBackend,
    /// Tesseract languages, such as eng+por
    #[arg(long = "ocr-lang")]
    pub(super) ocr_language: Option<String>,
    /// Take the text of the PDF without looking at its pages: many times faster on short PDFs
    #[arg(long)]
    pub(super) fast: bool,
    /// Keep running headers, footers and page numbers
    #[arg(long, hide_short_help = true)]
    pub(super) keep_headers_footers: bool,
    /// Mark in the Markdown where each page starts, as <!-- page 12 -->
    #[arg(long)]
    pub(super) mark_pages: bool,
    /// Save the figures and pictures next to the Markdown and link them
    #[arg(long)]
    pub(super) export_images: bool,
    /// Also write a page that shows the original beside the Markdown, the doubtful pages first
    #[arg(long)]
    pub(super) compare: bool,
    /// Also write the structured document as JSON
    #[arg(long, hide_short_help = true)]
    pub(super) export_json: bool,
    /// Also write retrieval chunks with their heading paths as JSON
    #[arg(long, hide_short_help = true)]
    pub(super) export_chunks: bool,
    /// Also write the quality audit as JSON
    #[arg(long, hide_short_help = true)]
    pub(super) export_audit: bool,
    /// Fail when the audit says the result needs review
    #[arg(long, hide_short_help = true)]
    pub(super) strict_quality: bool,
    /// Everything for retrieval: tidy text without contents and index pages, plus JSON, chunks and audit
    #[arg(long)]
    pub(super) ai_rag: bool,
    /// Largest chunk, in estimated tokens
    #[arg(long, default_value_t = DEFAULT_CHUNK_MAX_TOKENS, hide_short_help = true)]
    pub(super) chunk_max_tokens: usize,
    /// Password of an encrypted PDF (or set OXIMD_PASSWORD)
    #[arg(long, env = "OXIMD_PASSWORD", hide_env_values = true)]
    pub(super) password: Option<String>,
    /// Delete the conversion cache and exit
    #[arg(long, hide_short_help = true)]
    pub(super) clear_cache: bool,
    /// Print the entry for an MCP client and exit
    #[arg(long)]
    pub(super) setup: bool,
    /// Report which OCR engines are available and exit
    #[arg(long = "ocr-doctor", hide_short_help = true)]
    pub(super) ocr_doctor: bool,
    /// Print a quick quality audit of the input and exit
    #[arg(long, hide_short_help = true)]
    pub(super) audit: bool,
}

fn files_at_once() -> usize {
    thread::available_parallelism().map_or(1, |processors| processors.get().min(MAX_FILES_AT_ONCE))
}

fn one_of<T>(names: &'static [&'static str]) -> impl TypedValueParser<Value = T>
where
    T: FromStr<Err = UnknownChoice> + Clone + Send + Sync + 'static,
{
    PossibleValuesParser::new(names).try_map(|name| name.parse())
}

pub(super) fn build_cli_options(args: &Args) -> Options {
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
