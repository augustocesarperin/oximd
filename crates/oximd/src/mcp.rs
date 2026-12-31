use std::io::{self, BufRead, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::thread;

use oximd_convert::{
    Error, conversion_request, convert_request, document_info, inspect_path, read_path,
};
use oximd_core::{DocumentReport, Mode, OcrMode, Options, UnknownChoice};
use oximd_search::{Guide, Library, Pictures, is_markdown, read_text};
use serde_json::{Value, json};

mod window;
use window::WindowedText;

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_READ_CHARS: usize = 36_000;
const MAX_READ_CHARS: usize = 400_000;
const CLAUDE_CODE_MAX_ANSWER_CHARS: usize = 500_000;
static LAST_READ: Mutex<Option<(ReadKey, Arc<WindowedText>)>> = Mutex::new(None);
const MAX_PAGES_LISTED: usize = 60;
const DEFAULT_HITS: usize = 6;
const MAX_HITS: usize = 20;
const GUIDE: Guide = Guide {
    to_read: "Read one with read_section: its document and \"line N\".",
    to_convert: "convert_document with export_images writes it.",
};

#[derive(Debug)]
struct RpcError {
    code: i64,
    message: String,
}

impl RpcError {
    const PARSE: i64 = -32700;
    const METHOD_NOT_FOUND: i64 = -32601;
    const INVALID_PARAMS: i64 = -32602;
    const INTERNAL: i64 = -32603;

    fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn into_response(self, id: Value) -> Value {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": self.code, "message": self.message },
        })
    }
}

#[derive(Debug)]
enum ToolFailure {
    Request(RpcError),
    Document(Error),
}

impl From<RpcError> for ToolFailure {
    fn from(error: RpcError) -> Self {
        Self::Request(error)
    }
}

impl From<Error> for ToolFailure {
    fn from(error: Error) -> Self {
        Self::Document(error)
    }
}

pub(super) fn run(library: Option<PathBuf>) -> io::Result<()> {
    let library = Arc::new(Library::new(library));
    let prepared = Arc::clone(&library);
    thread::spawn(move || prepared.prepare());
    serve(io::stdin().lock(), io::stdout(), &library)
}

fn serve(input: impl BufRead, mut output: impl Write, library: &Library) -> io::Result<()> {
    for line in input.split(b'\n') {
        if let Some(response) = respond(&line?, library) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn respond(line: &[u8], library: &Library) -> Option<Value> {
    if line.trim_ascii().is_empty() {
        return None;
    }
    match serde_json::from_slice::<Value>(line) {
        Ok(request) => panic::catch_unwind(AssertUnwindSafe(|| handle_request(&request, library)))
            .unwrap_or_else(|_| {
                request.get("id").cloned().map(|id| {
                    RpcError::new(
                        RpcError::INTERNAL,
                        "internal error while handling the request",
                    )
                    .into_response(id)
                })
            }),
        Err(err) => {
            Some(RpcError::new(RpcError::PARSE, err.to_string()).into_response(Value::Null))
        }
    }
}

fn handle_request(request: &Value, library: &Library) -> Option<Value> {
    let id = request.get("id").cloned()?;
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = request.get("params").unwrap_or(&Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": negotiated_version(params),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "oximd", "version": env!("CARGO_PKG_VERSION") },
            "instructions": instructions(library),
        })),
        "tools/list" => Ok(list_tools(library)),
        "tools/call" => call_tool(params, library),
        "ping" => Ok(json!({})),
        "resources/list" => Ok(json!({ "resources": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        _ => Err(RpcError::new(
            RpcError::METHOD_NOT_FOUND,
            format!("Method not found: {method}"),
        )),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => error.into_response(id),
    })
}

fn negotiated_version(params: &Value) -> &'static str {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    PROTOCOL_VERSIONS
        .into_iter()
        .find(|version| Some(*version) == requested)
        .unwrap_or(PROTOCOL_VERSIONS[0])
}

fn instructions(library: &Library) -> String {
    let library = library.folder().map_or_else(String::new, |folder| {
        format!(
            " The user keeps a library in {}: search_documents without a path searches all of it.",
            folder.display()
        )
    });
    format!(
        "OxiMD reads PDF, Word, Excel, PowerPoint, EPUB, HTML and Markdown documents. To answer a \
         question from one or many of them, call search_documents with a few words the text itself would use, more than once with \
         other words if needed, then read_section for the whole section with its figures. \
         read_document is for reading a document from start to end.{library} Say in your answer which \
         document, section and page each fact comes from, pass each quote to check_quote before \
         you give it, and do not claim to have read what you did not open."
    )
}

fn list_tools(library: &Library) -> Value {
    let searched = library.folder().map_or_else(
        || "Absolute path to a document (PDF, Word, Excel, PowerPoint, EPUB, HTML or Markdown) or to a folder of Markdown documents".to_owned(),
        |folder| {
            format!(
                "Absolute path to a document (PDF, Word, Excel, PowerPoint, EPUB, HTML or Markdown) or to a folder of Markdown documents; {} when left out",
                folder.display()
            )
        },
    );
    let has_a_folder = library.folder().is_some();
    let needed_to = |ask: &'static str| match has_a_folder {
        true => vec![ask],
        false => vec!["path", ask],
    };
    let path = json!({ "type": "string", "description": "Absolute path to the document" });
    let pdf_path = json!({ "type": "string", "description": "Absolute path to the PDF file" });
    let password = json!({ "type": "string", "description": "Password for encrypted PDFs" });
    let ocr_mode = json!({
        "type": "string",
        "enum": OcrMode::NAMES,
        "default": OcrMode::default(),
        "description": "auto reads a scan; pictures reads the text in pictures too, which takes longer; force reads every page as a picture; off reads none",
    });
    let ocr_lang = json!({ "type": "string", "description": "Tesseract languages for letters that are not Latin, such as ara or jpn+eng" });
    json!({
        "tools": [
            {
                "name": "search_documents",
                "description": "Find where one document, or a folder of them, speaks of something. Gives the best places, each with its line, page and titles and the paragraph that fits. Matches words, not meaning: use the words and the language of the text, and search again with other words when the first ones miss. A file that is not Markdown is converted once and kept; in a folder only Markdown is searched.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": searched },
                        "query": { "type": "string", "description": "Two to six words that the text itself would use" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": MAX_HITS, "default": DEFAULT_HITS, "description": "Most places to return" },
                    },
                    "required": needed_to("query"),
                },
            },
            {
                "name": "read_section",
                "description": "Read one part of a document with its figures as images: a section by its title or number (\"3.5\"), a figure, table or listing by its label (\"Figure 5-2\"), \"page 213\", or \"line 8412\" as search_documents gives it. Without a section it lists the titles of the document.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute path to the document" },
                        "section": { "type": "string", "description": "Title, number, label, page or line" },
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "check_quote",
                "description": "Tell whether a quote stands word for word in a document, or in a folder of them, and on which line and page. Use it on every quote before you give it to the user. A quote that is not there comes back with the nearest passage as the text has it; ... in a quote stands for words left out.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": searched },
                        "quote": { "type": "string", "description": "The quote, as you mean to give it" },
                    },
                    "required": needed_to("quote"),
                },
            },
            {
                "name": "read_document",
                "description": "Read a PDF, Word, Excel, PowerPoint, EPUB, HTML or Markdown document from start to end as Markdown, without its pictures. Long documents come in windows of max_chars characters cut at a paragraph; the text ends with the offset to pass for the next window. <!-- page 12 --> stands where page 12 starts; slides and sheets count as pages.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "password": password,
                        "ocr_mode": ocr_mode,
                        "ocr_lang": ocr_lang,
                        "offset": { "type": "integer", "minimum": 0, "default": 0, "description": "Character offset to start from" },
                        "max_chars": { "type": "integer", "minimum": 1, "default": DEFAULT_READ_CHARS, "description": "Most characters to return" },
                    },
                    "required": ["path"],
                },
                "_meta": { "anthropic/maxResultSizeChars": CLAUDE_CODE_MAX_ANSWER_CHARS },
            },
            {
                "name": "analyze_pdf",
                "description": "Tell how well a PDF converts: warnings, pages to compare with the original and whether it needs OCR.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "path": pdf_path, "password": password },
                    "required": ["path"],
                },
            },
            {
                "name": "convert_document",
                "description": "Convert a PDF, Word, Excel, PowerPoint, EPUB or HTML document to a Markdown file. ai_rag also writes structured JSON, retrieval chunks and an audit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "output": { "type": "string", "description": "Output .md path; defaults to the input path with .md" },
                        "overwrite": { "type": "boolean", "default": false, "description": "Replace an existing output file" },
                        "export_images": { "type": "boolean", "default": false, "description": "Also save the figures in name_assets and link them" },
                        "compare": { "type": "boolean", "default": false, "description": "Also write name.compare.html, a page that shows the original beside the Markdown, for the user to open and check" },
                        "ai_rag": { "type": "boolean", "default": false, "description": "Also write name.structured.json, name.chunks.json and name.audit.json, and leave out contents and index pages" },
                        "password": password,
                        "ocr_mode": ocr_mode,
                        "ocr_lang": ocr_lang,
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "get_document_info",
                "description": "Get the title, author, page count and other facts of a PDF.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "path": pdf_path, "password": password },
                    "required": ["path"],
                },
            },
        ]
    })
}

fn call_tool(params: &Value, library: &Library) -> Result<Value, RpcError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let args = params.get("arguments").unwrap_or(&Value::Null);
    let outcome = match name {
        "search_documents" => search_tool(args, library),
        "read_section" => section_tool(args, library),
        "check_quote" => quote_tool(args, library),
        "read_document" => read_tool(args),
        "analyze_pdf" => analyze_tool(args),
        "convert_document" => convert_tool(args),
        "get_document_info" => info_tool(args),
        _ => {
            return Err(RpcError::new(
                RpcError::INVALID_PARAMS,
                format!("Unknown tool: {name}"),
            ));
        }
    };
    match outcome {
        Ok(result) => Ok(result),
        Err(ToolFailure::Request(error)) => Err(error),
        Err(ToolFailure::Document(error)) => Ok(json!({
            "content": [{ "type": "text", "text": format!("[{}] {error}", error.kind()) }],
            "isError": true,
        })),
    }
}

fn search_tool(args: &Value, library: &Library) -> Result<Value, ToolFailure> {
    let query = needed_arg(args, "query")?;
    let limit = usize_arg(args, "limit")
        .unwrap_or(DEFAULT_HITS)
        .clamp(1, MAX_HITS);
    let path = path_or_library(args, library)?;
    Ok(text_result(library.find(path, query, limit, GUIDE)?))
}

fn quote_tool(args: &Value, library: &Library) -> Result<Value, ToolFailure> {
    let quote = needed_arg(args, "quote")?;
    let path = path_or_library(args, library)?;
    Ok(text_result(library.check(path, quote, GUIDE)?.text))
}

fn path_or_library<'a>(args: &'a Value, library: &'a Library) -> Result<&'a Path, ToolFailure> {
    match (library.folder(), string_arg(args, "path")) {
        (Some(folder), None) => Ok(folder),
        _ => existing_path(args).map(Path::new),
    }
}

fn section_tool(args: &Value, library: &Library) -> Result<Value, ToolFailure> {
    let path = Path::new(existing_path(args)?);
    let address = string_arg(args, "section").unwrap_or_default();
    let answer = library.read(path, address, Pictures::Sent)?;
    let mut content = vec![json!({ "type": "text", "text": answer.text })];
    content.extend(answer.pictures.into_iter().map(
        |picture| json!({ "type": "image", "data": picture.base64, "mimeType": picture.mime }),
    ));
    Ok(json!({ "content": content, "isError": false }))
}

fn read_tool(args: &Value) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    let options = conversion_options(args)?;
    let offset = usize_arg(args, "offset").unwrap_or(0);
    let max_chars = usize_arg(args, "max_chars")
        .unwrap_or(DEFAULT_READ_CHARS)
        .clamp(1, MAX_READ_CHARS);
    let markdown = remembered_read(path, password(args), options, offset)?;
    Ok(text_result(markdown.window(offset, max_chars)))
}

#[derive(PartialEq)]
struct ReadKey {
    path: String,
    modified: std::time::SystemTime,
    bytes: u64,
    options: Options,
}

fn remembered_read(
    path: &str,
    password: Option<&str>,
    options: Options,
    offset: usize,
) -> Result<Arc<WindowedText>, Error> {
    let info = std::fs::metadata(path)?;
    let read = || {
        let text = if is_markdown(Path::new(path)) {
            read_text(Path::new(path))
        } else {
            read_path(path, password, options.clone())
        };
        text.map(|text| Arc::new(WindowedText::new(text)))
    };
    let Some(modified) = info
        .modified()
        .ok()
        .filter(|_| password.is_none_or(str::is_empty))
    else {
        return read();
    };
    let key = ReadKey {
        path: path.to_owned(),
        modified,
        bytes: info.len(),
        options: options.clone(),
    };
    let remembered = LAST_READ.lock().ok().and_then(|mut last| {
        if offset == 0 {
            *last = None;
            return None;
        }
        last.as_ref()
            .filter(|(seen, _)| *seen == key)
            .map(|(_, text)| Arc::clone(text))
    });
    if let Some(markdown) = remembered {
        return Ok(markdown);
    }
    let markdown = read()?;
    if let Ok(mut last) = LAST_READ.lock() {
        *last = Some((key, Arc::clone(&markdown)));
    }
    Ok(markdown)
}

fn convert_tool(args: &Value) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    let output = string_arg(args, "output").map_or_else(
        || {
            Path::new(path)
                .with_extension("md")
                .to_string_lossy()
                .into_owned()
        },
        str::to_string,
    );
    let markdown_output = Path::new(&output)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    if !markdown_output {
        return Err(RpcError::new(RpcError::INVALID_PARAMS, "output must be a .md file").into());
    }
    let request = conversion_request(path, &output, password(args), export_options(args)?);
    if !flag_arg(args, "overwrite") {
        let paths = &request.paths;
        for dest in [
            Some(&paths.output_md),
            paths.output_json.as_ref(),
            paths.output_chunks.as_ref(),
            paths.output_audit.as_ref(),
            paths.output_compare.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if Path::new(dest).try_exists().map_err(Error::from)? {
                return Err(RpcError::new(
                    RpcError::INVALID_PARAMS,
                    format!("{dest} exists; pass overwrite: true to replace it"),
                )
                .into());
            }
        }
    }
    let markdown = convert_request(&request)?;
    let words = markdown.split_whitespace().count();
    Ok(text_result(format!(
        "Converted {path} to {output}\nWords: {words}"
    )))
}

fn analyze_tool(args: &Value) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    Ok(text_result(describe(&inspect_path(path, password(args))?)))
}

fn info_tool(args: &Value) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    let facts = serde_json::to_string_pretty(&document_info(path, password(args))?)
        .map_err(|err| RpcError::new(RpcError::INTERNAL, err.to_string()))?;
    Ok(text_result(facts))
}

fn needed_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    string_arg(args, key)
        .ok_or_else(|| RpcError::new(RpcError::INVALID_PARAMS, format!("{key} is required")))
}

fn existing_path(args: &Value) -> Result<&str, ToolFailure> {
    let path = needed_arg(args, "path")?;
    if Path::new(path).exists() {
        Ok(path)
    } else {
        Err(Error::NotFound(path.into()).into())
    }
}

fn export_options(args: &Value) -> Result<Options, RpcError> {
    let ai_rag = flag_arg(args, "ai_rag");
    Ok(Options {
        ai_rag,
        export_images: flag_arg(args, "export_images"),
        compare: flag_arg(args, "compare"),
        export_json: ai_rag,
        export_chunks: ai_rag,
        export_audit: ai_rag,
        ..conversion_options(args)?
    })
}

fn conversion_options(args: &Value) -> Result<Options, RpcError> {
    let mut options = Options::of(Mode::Clean);
    options.mark_pages = true;
    options.ocr_mode = choice_arg(args, "ocr_mode")?.unwrap_or_default();
    options.ocr_language = string_arg(args, "ocr_lang")
        .map(str::trim)
        .filter(|lang| !lang.is_empty())
        .map(str::to_string);
    Ok(options)
}

fn flag_arg(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn usize_arg(args: &Value, key: &str) -> Option<usize> {
    args.get(key)
        .and_then(Value::as_u64)
        .map(|value| usize::try_from(value).unwrap_or(usize::MAX))
}

fn string_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn choice_arg<T: FromStr<Err = UnknownChoice>>(
    args: &Value,
    key: &str,
) -> Result<Option<T>, RpcError> {
    string_arg(args, key)
        .filter(|name| !name.trim().is_empty())
        .map(|name| {
            name.parse().map_err(|err| {
                RpcError::new(
                    RpcError::INVALID_PARAMS,
                    format!("invalid {key} '{name}' ({err})"),
                )
            })
        })
        .transpose()
}

fn password(args: &Value) -> Option<&str> {
    string_arg(args, "password")
}

fn text_result(text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
}

fn describe(report: &DocumentReport) -> String {
    let DocumentReport { info, audit } = report;
    let count = match info.page_count {
        1 => "1 page".to_string(),
        pages => format!("{pages} pages"),
    };
    let mut lines = vec![format!("{}: {count}", info.filename)];
    if audit.warnings.is_empty() {
        lines.push("No warnings.".to_string());
    }
    let warnings = audit.warnings.iter();
    lines.extend(warnings.map(|warning| format!("- {}", warning.message)));
    if audit.ocr_recommended {
        lines.push("Its pages without text are read as pictures.".to_string());
    }
    let pages = &audit.pages_requiring_attention;
    let listed: Vec<String> = pages
        .iter()
        .take(MAX_PAGES_LISTED)
        .map(usize::to_string)
        .collect();
    if !listed.is_empty() {
        let more = match pages.len() - listed.len() {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        let listed = listed.join(", ");
        lines.push(format!(
            "Pages to compare with the original: {listed}{more}"
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
