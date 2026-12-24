use std::io::{self, BufRead, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use oximd_convert::{Error, conversion_request, convert_request, inspect_path, read_path};
use oximd_core::{ContentMode, DocumentInfo, Mode, OcrBackend, OcrMode, Options, UnknownChoice};
use serde_json::{Value, json};

mod document;
mod library;
mod pictures;
mod places;
mod reading;
mod search;
mod window;
use document::Document;
use library::Library;
use search::{Findings, Hit};
use window::WindowedText;

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_READ_CHARS: usize = 36_000;
const MAX_READ_CHARS: usize = 400_000;
const CLAUDE_CODE_MAX_ANSWER_CHARS: usize = 500_000;
static LAST_READ: Mutex<Option<(ReadKey, Arc<WindowedText>)>> = Mutex::new(None);
const DEFAULT_SAMPLE_PAGES: usize = 5;
const INFO_SAMPLE_PAGES: usize = 3;
const DEFAULT_HITS: usize = 6;
const MAX_HITS: usize = 20;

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

fn main() -> io::Result<()> {
    let library = Library::new(std::env::args_os().nth(1).map(PathBuf::from));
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
        "OxiMD reads PDF, EPUB, HTML and Markdown documents. To answer a question from one or many \
         of them, call search_documents with a few words the text itself would use, more than once with \
         other words if needed, then read_section for the whole section with its figures. \
         read_pdf is for reading a document from start to end.{library} Say in your answer which \
         document, section and page each fact comes from, and do not claim to have read what you did \
         not open."
    )
}

fn list_tools(library: &Library) -> Value {
    let searched = library.folder().map_or_else(
        || "Absolute path to a document (PDF, EPUB, HTML or Markdown) or to a folder of Markdown documents".to_owned(),
        |folder| {
            format!(
                "Absolute path to a document (PDF, EPUB, HTML or Markdown) or to a folder of Markdown documents; {} when left out",
                folder.display()
            )
        },
    );
    let needed_to_search: &[&str] = if library.folder().is_some() {
        &["query"]
    } else {
        &["path", "query"]
    };
    let path =
        json!({ "type": "string", "description": "Absolute path to the PDF, EPUB or HTML file" });
    let pdf_path = json!({ "type": "string", "description": "Absolute path to the PDF file" });
    let password = json!({ "type": "string", "description": "Password for encrypted PDFs" });
    let ocr_mode = json!({
        "type": "string",
        "enum": OcrMode::NAMES,
        "default": OcrMode::default(),
        "description": "glyphs checks suspect glyphs with the built-in reader; auto also reads pages without text and large pictures; force reads every page",
    });
    let ocr_backend =
        json!({ "type": "string", "enum": OcrBackend::NAMES, "default": OcrBackend::default() });
    let ocr_lang =
        json!({ "type": "string", "description": "Tesseract languages, such as eng or eng+por" });
    let mode = json!({
        "type": "string",
        "enum": ["ai", "standard"],
        "default": "ai",
        "description": "ai gives tidier Markdown for language models",
    });
    json!({
        "tools": [
            {
                "name": "search_documents",
                "description": "Find where one document, or a folder of them, speaks of something. Gives the best places, each with its line, page and titles and the paragraph that fits. Matches words, not meaning: use the words and the language of the text, and search again with other words when the first ones miss. A PDF, EPUB or HTML file is converted once and kept; in a folder only Markdown is searched.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": searched },
                        "query": { "type": "string", "description": "Two to six words that the text itself would use" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": MAX_HITS, "default": DEFAULT_HITS, "description": "Most places to return" },
                    },
                    "required": needed_to_search,
                },
            },
            {
                "name": "read_section",
                "description": "Read one part of a document with its figures as images: a section by its title or number (\"3.5\"), a figure, table or listing by its label (\"Figure 5-2\"), \"page 213\", or \"line 8412\" as search_documents gives it. Without a section it lists the titles of the document.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute path to the PDF, EPUB, HTML or Markdown document" },
                        "section": { "type": "string", "description": "Title, number, label, page or line" },
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "read_pdf",
                "description": "Read a PDF, EPUB, HTML or Markdown document from start to end as Markdown, without its pictures. Long documents come in windows of max_chars characters cut at a paragraph; the text ends with the offset to pass for the next window. <!-- page 12 --> stands where page 12 of a PDF starts.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "password": password,
                        "mode": mode,
                        "ocr_mode": ocr_mode,
                        "ocr_backend": ocr_backend,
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
                "description": "Report conversion confidence, warnings and pages that need attention for a PDF.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": pdf_path,
                        "password": password,
                        "sample_pages": {
                            "type": "integer",
                            "description": "Number of pages to sample for coarse inspection",
                            "default": DEFAULT_SAMPLE_PAGES,
                        },
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "convert_pdf",
                "description": "Convert a PDF, EPUB or HTML document to a Markdown file. ai_rag also writes structured JSON, retrieval chunks and an audit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "output": { "type": "string", "description": "Output .md path; defaults to the input path with .md" },
                        "overwrite": { "type": "boolean", "default": false, "description": "Replace an existing output file" },
                        "export_images": { "type": "boolean", "default": false, "description": "Also save the figures in name_assets and link them" },
                        "ai_rag": { "type": "boolean", "default": false, "description": "Also write name.structured.json, name.chunks.json and name.audit.json" },
                        "content_mode": { "type": "string", "enum": ContentMode::NAMES, "description": "ai_rag defaults to llm, which omits detected PDF contents and index pages. Use smart to retain them." },
                        "password": password,
                        "mode": mode,
                        "ocr_mode": ocr_mode,
                        "ocr_backend": ocr_backend,
                        "ocr_lang": ocr_lang,
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "get_document_info",
                "description": "Get metadata, page count and complexity analysis of a PDF.",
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
        "read_pdf" => read_tool(args),
        "analyze_pdf" => analyze_tool(args),
        "convert_pdf" => convert_tool(args),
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
    let query = string_arg(args, "query")
        .ok_or_else(|| RpcError::new(RpcError::INVALID_PARAMS, "query is required"))?;
    let limit = usize_arg(args, "limit")
        .unwrap_or(DEFAULT_HITS)
        .clamp(1, MAX_HITS);
    let path = match (library.folder(), string_arg(args, "path")) {
        (Some(folder), None) => folder,
        _ => Path::new(existing_path(args)?),
    };
    let is_a_folder = path.is_dir();
    let shelf = if is_a_folder {
        library::shelf(path)?
    } else {
        library::Shelf {
            texts: vec![library.markdown_of(path)?],
            not_converted: 0,
        }
    };
    let read = |text: &PathBuf| library::read_text(text).ok().map(Document::new);
    let findings = search::search(&shelf.texts, read, query, limit);
    let mut answer = vec![summary_of(&findings, path, &shelf)];
    if findings.hits.is_empty() && !is_a_folder {
        let document = Document::new(library::read_text(&shelf.texts[0])?);
        answer.push(reading::contents_of(&document));
    }
    answer.extend(findings.hits.iter().zip(1..).map(|(hit, number)| {
        let document = is_a_folder.then(|| format!("{}, ", hit.path.display()));
        format!("{number}. {}{}", document.unwrap_or_default(), told(hit))
    }));
    Ok(text_result(answer.join("\n\n")))
}

fn summary_of(findings: &Findings, path: &Path, shelf: &library::Shelf) -> String {
    let where_to = path.display();
    let mut summary = if findings.hits.is_empty() {
        format!("Nothing found in {where_to}.")
    } else {
        format!(
            "Best places in {where_to}. Read one with read_section: its document and \"line N\"."
        )
    };
    if !findings.nowhere.is_empty() {
        let words = findings.nowhere.join(", ");
        summary.push_str(&format!(" Found nowhere: {words}."));
    }
    if shelf.not_converted > 0 {
        summary.push_str(&format!(
            " Not searched, for they have no Markdown beside them: {} PDF, EPUB or HTML files; convert_pdf with export_images writes it.",
            shelf.not_converted
        ));
    }
    summary
}

fn told(hit: &Hit) -> String {
    let page = hit
        .page
        .map_or_else(String::new, |page| format!("Page {page}: "));
    let pictures = match hit.pictures {
        0 => String::new(),
        1 => ", 1 picture".to_owned(),
        count => format!(", {count} pictures"),
    };
    format!(
        "line {}: {} ({} tokens{pictures})\n{page}{}",
        hit.line, hit.titles, hit.tokens, hit.passage
    )
}

fn section_tool(args: &Value, library: &Library) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    let text = library.markdown_of(Path::new(path))?;
    let document = Document::new(library::read_text(&text)?);
    let folder = text.parent().unwrap_or(Path::new("."));
    let address = string_arg(args, "section").unwrap_or_default();
    let answer = reading::read(&document, folder, path, address);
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
        let text = if library::is_markdown(Path::new(path)) {
            library::read_text(Path::new(path))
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
    let overwrite = args
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let request = conversion_request(path, &output, password(args), export_options(args)?);
    if !overwrite {
        let paths = &request.paths;
        for dest in [
            Some(&paths.output_md),
            paths.output_json.as_ref(),
            paths.output_chunks.as_ref(),
            paths.output_audit.as_ref(),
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
    let sample_pages = args
        .get("sample_pages")
        .and_then(Value::as_u64)
        .map_or(DEFAULT_SAMPLE_PAGES, |pages| {
            usize::try_from(pages).unwrap_or(usize::MAX)
        });
    let info = inspect_path(path, password(args), sample_pages)?;
    Ok(text_result(summarize_audit(&info)))
}

fn info_tool(args: &Value) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    let mut info = inspect_path(path, password(args), INFO_SAMPLE_PAGES)?;
    if let Some(analysis) = info.analysis.as_mut() {
        analysis.audit = None;
        analysis.page_routing.clear();
    }
    let payload = serde_json::to_string_pretty(&info)
        .map_err(|err| RpcError::new(RpcError::INTERNAL, err.to_string()))?;
    Ok(text_result(payload))
}

fn existing_path(args: &Value) -> Result<&str, ToolFailure> {
    let path = string_arg(args, "path")
        .ok_or_else(|| RpcError::new(RpcError::INVALID_PARAMS, "path is required"))?;
    if Path::new(path).exists() {
        Ok(path)
    } else {
        Err(Error::NotFound(path.into()).into())
    }
}

fn export_options(args: &Value) -> Result<Options, RpcError> {
    let mut options = conversion_options(args)?;
    options.export_images = args
        .get("export_images")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if args.get("ai_rag").and_then(Value::as_bool).unwrap_or(false) {
        options.export_json = true;
        options.export_chunks = true;
        options.export_audit = true;
        options.ai_rag = true;
        options.content_mode = ContentMode::Llm;
    }
    options.content_mode = choice_arg(args, "content_mode")?.unwrap_or(options.content_mode);
    Ok(options)
}

fn conversion_options(args: &Value) -> Result<Options, RpcError> {
    let mut options = Options::of(choice_arg(args, "mode")?.unwrap_or(Mode::Clean));
    options.mark_pages = true;
    options.ocr_mode = choice_arg(args, "ocr_mode")?.unwrap_or_default();
    options.ocr_backend = choice_arg(args, "ocr_backend")?.unwrap_or_default();
    options.ocr_language = string_arg(args, "ocr_lang")
        .map(str::trim)
        .filter(|lang| !lang.is_empty())
        .map(str::to_string);
    Ok(options)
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

fn summarize_audit(info: &DocumentInfo) -> String {
    let name = if info.filename.is_empty() {
        &info.path
    } else {
        &info.filename
    };
    let mut lines = vec![format!("Document: {name}")];
    let Some(analysis) = info.analysis.as_ref() else {
        lines.push("No analysis available.".to_string());
        return lines.join("\n");
    };
    let audit = analysis.audit.as_ref();
    let confidence = audit.map_or(analysis.confidence, |audit| audit.confidence);
    lines.push(format!("Confidence: {confidence:.2}"));
    lines.push(format!(
        "Recommended processing: {}",
        analysis.recommended_processing
    ));
    if !analysis.risk_signals.is_empty() {
        lines.push(format!(
            "Risk signals: {}",
            analysis.risk_signals.join(", ")
        ));
    }
    let ocr_recommended = audit.map_or(analysis.is_scanned, |audit| audit.ocr_recommended);
    lines.push(format!("OCR recommended: {ocr_recommended}"));
    let Some(audit) = audit else {
        return lines.join("\n");
    };
    if !audit.pages_requiring_attention.is_empty() {
        let pages: Vec<String> = audit
            .pages_requiring_attention
            .iter()
            .map(ToString::to_string)
            .collect();
        lines.push(format!("Pages needing attention: {}", pages.join(", ")));
    }
    if !audit.warnings.is_empty() {
        lines.push("Warnings:".to_string());
        for warning in audit.warnings.iter().take(8) {
            lines.push(match warning.page {
                Some(page) => format!("- [page {page}] {}", warning.message),
                None => format!("- {}", warning.message),
            });
        }
    }
    if !audit.recommendations.is_empty() {
        lines.push("Recommendations:".to_string());
        for recommendation in audit.recommendations.iter().take(5) {
            lines.push(format!("- {recommendation}"));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let cache = format!("oximd_mcp_cache_{}", std::process::id());
        Library::with_cache(None, std::env::temp_dir().join(cache))
    }
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture_path(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    fn pdf_of(pages: usize) -> Vec<u8> {
        let content = "BT /F1 11 Tf 72 700 Td (The meeting takes place on Tuesday.) Tj ET";
        let kids: String = (5..pages + 5).map(|page| format!("{page} 0 R ")).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!(
                "<< /Type /Pages /Kids [{kids}] /Count {pages} /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R >> >> >>"
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
        ];
        let page = "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>";
        objects.resize(pages + 4, page.to_owned());
        let mut pdf = "%PDF-1.7\n".to_owned();
        let mut entries = String::new();
        for (number, object) in (1..).zip(&objects) {
            entries.push_str(&format!("{:010} 00000 n \n", pdf.len()));
            pdf.push_str(&format!("{number} 0 obj\n{object}\nendobj\n"));
        }
        let (size, start) = (objects.len() + 1, pdf.len());
        pdf.push_str(&format!(
            "xref\n0 {size}\n0000000000 65535 f \n{entries}trailer\n\
             << /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
        ));
        pdf.into_bytes()
    }

    fn temp_output(prefix: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nonce));
        fs::create_dir_all(&dir).expect("temp dir");
        dir.join("out.md")
    }

    #[test]
    fn initialize_returns_server_info() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        });
        let response = handle_request(&request, &library()).expect("response");
        assert_eq!(response["result"]["serverInfo"]["name"], "oximd");
        assert_eq!(response["result"]["protocolVersion"], "2025-06-18");
    }

    #[test]
    fn initialize_answers_with_the_version_the_client_asked_for_when_known() {
        let ask = |version: &str| {
            let request = json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": version }
            });
            handle_request(&request, &library()).expect("response")["result"]["protocolVersion"]
                .clone()
        };
        assert_eq!(ask("2024-11-05"), "2024-11-05");
        assert_eq!(ask("1999-01-01"), "2025-06-18");
    }

    #[test]
    fn restarting_a_read_refreshes_same_size_same_time_files() {
        let file = std::env::temp_dir().join(format!("tp-read-{}.html", std::process::id()));
        std::fs::write(&file, "<p>First</p>").unwrap();
        let stamp = file.metadata().unwrap().modified().unwrap();
        let read = || {
            remembered_read(file.to_str().unwrap(), None, Options::default(), 0)
                .unwrap()
                .window(0, 128)
        };
        assert_eq!(read(), "First");
        std::fs::write(&file, "<p>Other</p>").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert_eq!(read(), "Other");
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_long_document_is_read_in_windows_cut_at_paragraphs() {
        let markdown = format!(
            "{}\n\n{}\n\n{}",
            "a".repeat(40),
            "b".repeat(40),
            "c".repeat(40)
        );
        let markdown = WindowedText::new(markdown);
        let first = markdown.window(0, 70);
        assert!(first.starts_with(&"a".repeat(40)));
        assert!(!first.contains('b'));
        assert!(
            first.ends_with("call read_pdf with offset=40 for the rest]"),
            "{first}"
        );
        let second = markdown.window(40, 70);
        assert!(second.trim_start().starts_with(&"b".repeat(40)), "{second}");
        let last = markdown.window(84, 70);
        assert_eq!(last, "c".repeat(40));
    }

    #[test]
    fn retrieval_uses_the_cli_content_policy_unless_overridden() {
        let mode = |args| export_options(&args).unwrap().content_mode;
        assert_eq!(mode(json!({})), ContentMode::Smart);
        assert_eq!(mode(json!({"mode":"standard"})), ContentMode::Preserve);
        assert_eq!(mode(json!({"ai_rag":true})), ContentMode::Llm);
        assert_eq!(
            mode(json!({"ai_rag":true, "content_mode":"smart"})),
            ContentMode::Smart
        );
        assert!(export_options(&json!({"content_mode":"typo"})).is_err());
    }

    #[test]
    fn rag_refuses_existing_sidecars_before_writing_any_output() {
        for suffix in ["structured.json", "chunks.json", "audit.json"] {
            let output = temp_output("oximd_mcp_rag");
            let existing = output.with_extension(suffix);
            fs::write(&existing, "mine").unwrap();
            let mut args = json!({
                "path": fixture_path("dummy.pdf"),
                "output": output.to_string_lossy(),
                "ai_rag": true,
            });
            assert!(matches!(convert_tool(&args), Err(ToolFailure::Request(_))));
            assert_eq!(fs::read_to_string(&existing).unwrap(), "mine");
            assert_eq!(fs::read_dir(output.parent().unwrap()).unwrap().count(), 1);
            args["overwrite"] = json!(true);
            convert_tool(&args).unwrap();
            assert_ne!(fs::read_to_string(&existing).unwrap(), "mine");
            fs::remove_dir_all(output.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn convert_pdf_does_not_overwrite_or_write_other_than_markdown() {
        let output = temp_output("oximd_mcp_overwrite");
        fs::write(&output, "keep").unwrap();
        let existing = convert_tool(&json!({
            "path": fixture_path("dummy.pdf"),
            "output": output.to_string_lossy(),
        }));
        let not_markdown = convert_tool(&json!({
            "path": fixture_path("dummy.pdf"),
            "output": output.with_extension("txt").to_string_lossy(),
        }));
        let replaced = convert_tool(&json!({
            "path": fixture_path("dummy.pdf"),
            "output": output.to_string_lossy(),
            "overwrite": true,
        }));
        let text = fs::read_to_string(&output).unwrap();
        let _ = output.parent().map(fs::remove_dir_all);
        assert!(matches!(existing, Err(ToolFailure::Request(_))));
        assert!(matches!(not_markdown, Err(ToolFailure::Request(_))));
        assert!(replaced.is_ok());
        assert_ne!(text, "keep");
    }

    #[test]
    fn list_tools_includes_read_pdf() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {}
        });
        let response = handle_request(&request, &library()).expect("response");
        let names: Vec<&str> = response["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert!(names.contains(&"read_pdf"));
        assert!(names.contains(&"analyze_pdf"));
        assert!(names.contains(&"convert_pdf"));
        assert!(names.contains(&"get_document_info"));
    }

    #[test]
    fn claude_code_shows_the_longest_window_whole() {
        let tools = list_tools(&library());
        let read = tools["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "read_pdf")
            .unwrap();
        let shown = read["_meta"]["anthropic/maxResultSizeChars"].as_u64();
        let window = WindowedText::new("word ".repeat(MAX_READ_CHARS)).window(0, MAX_READ_CHARS);
        assert!(shown.is_some_and(|most| window.len() as u64 <= most));
    }

    #[test]
    fn analyze_tool_returns_confidence_summary() {
        let args = json!({
            "path": fixture_path("dummy.pdf"),
        });

        let response = analyze_tool(&args).expect("analyze tool");
        let text = response["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.contains("Confidence:"), "{text}");
        assert!(text.contains("Recommended processing:"));
    }

    #[test]
    fn answers_about_a_long_document_leave_out_the_records_of_its_pages() {
        let file = temp_output("oximd_mcp_long").with_extension("pdf");
        fs::write(&file, pdf_of(300)).unwrap();
        let args = json!({ "path": file });
        let report = analyze_tool(&args).unwrap().to_string();
        let facts = info_tool(&args).unwrap().to_string();
        fs::remove_dir_all(file.parent().unwrap()).unwrap();
        assert!(report.contains("Confidence:") && facts.contains("page_count"));
        assert!(report.len() < 5_000, "{}", report.len());
        assert!(facts.len() < 5_000, "{}", facts.len());
    }

    #[test]
    fn convert_tool_runs_through_rust_service() {
        let output = temp_output("oximd_mcp_smoke");
        let args = json!({
            "path": fixture_path("dummy.pdf"),
            "output": output.to_string_lossy(),
        });

        let response = convert_tool(&args).expect("convert tool");
        assert!(output.exists(), "{response}");
        let markdown = fs::read_to_string(&output).expect("markdown");
        assert!(!markdown.trim().is_empty());
        assert!(markdown.contains("Dummy"));
        assert!(
            response["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .contains("Converted")
        );

        let _ = fs::remove_file(&output);
        let _ = output.parent().map(fs::remove_dir_all);
    }

    fn text_of(answer: &Value) -> &str {
        answer["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
    }

    fn call_a_tool(library: &Library, name: &str, arguments: Value) -> Value {
        let params = json!({ "name": name, "arguments": arguments });
        let request =
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        handle_request(&request, library).expect("response")
    }

    #[test]
    fn a_folder_is_searched_and_the_place_it_gives_is_read() {
        let folder = temp_output("shelf").with_extension("");
        fs::create_dir_all(folder.join("saws/saws_assets")).expect("folders");
        let saws = folder.join("saws/saws.md");
        fs::write(&saws, "# Saws\n\nIntro.\n\n## Teeth\n\nFile the teeth.\n").expect("text");
        for ignored in [".hidden.md", "saws/saws_assets/note.md", "saws/saws.pdf"] {
            fs::write(folder.join(ignored), "# Teeth\n\nFile the teeth.\n").expect("file");
        }
        for noted in ["glue.epub", "glue.epub.md"] {
            fs::write(folder.join(noted), "It dries.").expect("file");
        }
        fs::write(folder.join("drills.pdf"), "").expect("source");
        let cache = folder.join("cache");
        let library = Library::with_cache(Some(folder.clone()), cache);

        let answer = call_a_tool(
            &library,
            "search_documents",
            json!({ "query": "teeth jigs" }),
        );
        let expected = format!(
            "Best places in {}. Read one with read_section: its document and \"line N\". \
             Found nowhere: jigs. Not searched, for they have no Markdown beside them: 1 PDF, \
             EPUB or HTML files; convert_pdf with export_images writes it.\n\n\
             1. {}, line 5: Saws > Teeth (7 tokens)\nFile the teeth.",
            folder.display(),
            saws.display()
        );
        assert_eq!(text_of(&answer), expected);

        let arguments = json!({ "path": saws, "section": "line 5" });
        let answer = call_a_tool(&library, "read_section", arguments);
        assert!(text_of(&answer).ends_with("Saws > Teeth\n\n## Teeth\n\nFile the teeth."));
        let answer = call_a_tool(&library, "read_pdf", json!({ "path": saws }));
        assert!(text_of(&answer).starts_with("# Saws\n\nIntro."));
        let arguments = json!({ "path": folder.join("glue.epub.md"), "query": "teeth" });
        let answer = call_a_tool(&library, "search_documents", arguments);
        assert!(text_of(&answer).contains("Found nowhere: teeth.\n\nIt dries."));
        fs::remove_dir_all(folder).expect("clean");
    }

    #[test]
    fn a_pdf_is_searched_by_page_in_a_copy_that_is_made_once() {
        let folder = temp_output("copy").with_extension("");
        fs::create_dir_all(&folder).expect("folder");
        let pdf = folder.join("meetings.pdf");
        fs::write(&pdf, pdf_of(3)).expect("pdf");
        let library = Library::with_cache(None, folder.join("cache"));
        let search = json!({ "path": pdf, "query": "meeting Tuesday" });
        let answer = call_a_tool(&library, "search_documents", search.clone());
        assert!(text_of(&answer).contains("Page 1: The meeting takes place on Tuesday."));
        let copies = || {
            let entries = fs::read_dir(folder.join("cache")).expect("cache").flatten();
            entries.map(|entry| entry.path()).collect::<Vec<_>>()
        };
        let made = copies();
        assert_eq!(made.len(), 1);
        fs::write(
            made[0].join("text.md"),
            "# Kept\n\nThe meeting was moved.\n",
        )
        .expect("text");
        let answer = call_a_tool(&library, "search_documents", search);
        assert!(text_of(&answer).contains("The meeting was moved."));
        assert_eq!(copies(), made);
        let answer = call_a_tool(&library, "read_section", json!({ "path": pdf }));
        let heading = format!("{}, line 1\nKept\n\n# Kept", pdf.display());
        assert!(text_of(&answer).starts_with(&heading), "{answer}");
        fs::remove_dir_all(folder).expect("clean");
    }

    #[test]
    fn the_library_is_named_to_the_client_and_needs_no_path() {
        let search = |library: &Library| {
            let tools = list_tools(library)["tools"].as_array().cloned();
            tools
                .into_iter()
                .flatten()
                .find(|tool| tool["name"] == "search_documents")
                .expect("search_documents")
        };
        let set = Library::with_cache(Some("/books".into()), PathBuf::new());
        assert!(instructions(&set).contains("/books"));
        assert!(!instructions(&library()).contains("library"));
        assert_eq!(search(&set)["inputSchema"]["required"], json!(["query"]));
        assert_eq!(
            search(&library())["inputSchema"]["required"],
            json!(["path", "query"])
        );
        let without_a_path = json!({ "query": "teeth" });
        let answer = call_a_tool(&library(), "search_documents", without_a_path);
        assert_eq!(answer["error"]["message"], "path is required");
    }

    #[test]
    fn notifications_get_no_response() {
        let request = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle_request(&request, &library()).is_none());
    }

    #[test]
    fn a_missing_file_is_a_tool_error_not_a_protocol_error() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": "read_pdf", "arguments": { "path": "/no/such/file.pdf" } },
        });
        let response = handle_request(&request, &library()).expect("response");
        assert_eq!(response["result"]["isError"], true);
    }

    #[test]
    fn an_unknown_ocr_backend_is_rejected_as_invalid_params() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "read_pdf",
                "arguments": { "path": fixture_path("dummy.pdf"), "ocr_backend": "rust" },
            },
        });
        let response = handle_request(&request, &library()).expect("response");
        assert_eq!(response["error"]["code"], RpcError::INVALID_PARAMS);
    }

    fn call(id: u64, method: &str, params: Value) -> Value {
        handle_request(
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
            &library(),
        )
        .expect("response")
    }

    fn info_of(arguments: Value) -> Value {
        let response = call(
            9,
            "tools/call",
            json!({ "name": "get_document_info", "arguments": arguments }),
        );
        assert_eq!(response["result"]["isError"], false, "{response}");
        let text = response["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        serde_json::from_str(text).expect("document info json")
    }

    #[test]
    fn get_document_info_describes_the_file_and_opens_a_protected_one() {
        let plain = info_of(json!({ "path": fixture_path("dummy.pdf") }));
        let protected = info_of(json!({
            "path": fixture_path("dummy-encrypted.pdf"),
            "password": "123456",
        }));

        assert_eq!(plain["filename"], "dummy.pdf");
        assert!(plain["size_bytes"].as_u64().unwrap_or(0) > 0);
        assert!(plain["analysis"].is_object(), "{plain}");
        assert_eq!(protected["filename"], "dummy-encrypted.pdf");
        assert!(!protected["encryption"].is_null(), "{protected}");
    }

    #[test]
    fn requests_the_server_cannot_serve_get_json_rpc_errors() {
        let code = |response: Value| response["error"]["code"].clone();

        assert_eq!(
            code(call(1, "no/such/method", json!({}))),
            RpcError::METHOD_NOT_FOUND
        );
        assert_eq!(
            code(call(2, "tools/call", json!({ "name": "no_such_tool" }))),
            RpcError::INVALID_PARAMS
        );
        assert_eq!(
            code(call(
                3,
                "tools/call",
                json!({ "name": "get_document_info", "arguments": {} })
            )),
            RpcError::INVALID_PARAMS
        );
        assert_eq!(
            code(call(
                4,
                "tools/call",
                json!({
                    "name": "read_pdf",
                    "arguments": { "path": fixture_path("dummy.pdf"), "mode": "loud" },
                })
            )),
            RpcError::INVALID_PARAMS
        );
    }

    #[test]
    fn a_line_that_is_not_json_gets_a_parse_error_and_a_blank_line_nothing() {
        let response = respond(b"{not json", &library()).expect("response");

        assert_eq!(response["error"]["code"], RpcError::PARSE);
        assert_eq!(response["id"], Value::Null);
        assert!(respond(b"   ", &library()).is_none());
        assert_eq!(
            respond(br#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#, &library()).expect("ping")["id"],
            5
        );
    }

    fn answers_to(input: &[u8]) -> Vec<Value> {
        let mut output = Vec::new();
        serve(input, &mut output, &library()).expect("served");
        output
            .lines()
            .map(|line| serde_json::from_str(&line.expect("text")).expect("json"))
            .collect()
    }

    #[test]
    fn a_line_with_broken_text_is_answered_and_the_next_one_served() {
        let answers = answers_to(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"\xff\"}\n\
              {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\r\n",
        );

        assert_eq!(answers.len(), 2, "{answers:?}");
        assert_eq!(answers[0]["error"]["code"], RpcError::PARSE);
        assert_eq!(answers[1]["id"], 2);
    }

    #[test]
    fn an_input_that_can_no_longer_be_read_ends_the_server() {
        struct LostTerminal {
            failed: bool,
        }
        impl io::Read for LostTerminal {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                assert!(!self.failed, "read again after the failure");
                self.failed = true;
                Err(io::Error::other("the terminal is gone"))
            }
        }
        let input = io::BufReader::new(LostTerminal { failed: false });

        assert!(serve(input, Vec::new(), &library()).is_err());
    }

    #[test]
    fn every_advertised_ocr_backend_is_accepted() {
        let tools = list_tools(&library());
        let read_pdf = tools["tools"]
            .as_array()
            .and_then(|tools| tools.iter().find(|tool| tool["name"] == "read_pdf"))
            .expect("read_pdf");
        let backends = read_pdf["inputSchema"]["properties"]["ocr_backend"]["enum"]
            .as_array()
            .expect("backends")
            .clone();
        for backend in backends {
            let args = json!({ "ocr_backend": backend });
            assert!(conversion_options(&args).is_ok(), "{backend}");
        }
    }
}
