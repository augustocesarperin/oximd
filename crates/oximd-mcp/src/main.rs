use std::io::{self, BufRead, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use oximd_convert::{Error, conversion_request, convert_request, inspect_path, read_path};
use oximd_core::{ContentMode, DocumentInfo, Mode, OcrBackend, OcrMode, Options, UnknownChoice};
use serde_json::{Value, json};

mod window;
use window::WindowedText;

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_READ_CHARS: usize = 60_000;
const MAX_READ_CHARS: usize = 400_000;
static LAST_READ: Mutex<Option<(ReadKey, Arc<WindowedText>)>> = Mutex::new(None);
const DEFAULT_SAMPLE_PAGES: usize = 5;
const INFO_SAMPLE_PAGES: usize = 3;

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
    serve(io::stdin().lock(), io::stdout())
}

fn serve(input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    for line in input.split(b'\n') {
        if let Some(response) = respond(&line?) {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn respond(line: &[u8]) -> Option<Value> {
    if line.trim_ascii().is_empty() {
        return None;
    }
    match serde_json::from_slice::<Value>(line) {
        Ok(request) => panic::catch_unwind(AssertUnwindSafe(|| handle_request(&request)))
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

fn handle_request(request: &Value) -> Option<Value> {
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
        })),
        "tools/list" => Ok(list_tools()),
        "tools/call" => call_tool(params),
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

fn list_tools() -> Value {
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
                "name": "read_pdf",
                "description": "Read a PDF, EPUB or HTML document and return it as Markdown. Long documents come in windows of max_chars characters cut at a paragraph; the text ends with the offset to pass for the next window.",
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
                "description": "Convert a PDF, EPUB or HTML document to Markdown. ai_rag also writes structured JSON, retrieval chunks and an audit.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "output": { "type": "string", "description": "Output .md path; defaults to the input path with .md" },
                        "overwrite": { "type": "boolean", "default": false, "description": "Replace an existing output file" },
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

fn call_tool(params: &Value) -> Result<Value, RpcError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let args = params.get("arguments").unwrap_or(&Value::Null);
    let outcome = match name {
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
    let read =
        || read_path(path, password, options.clone()).map(|text| Arc::new(WindowedText::new(text)));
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
    let mut result = text_result(summarize_audit(&info));
    result["structuredContent"] = serde_json::to_value(&info)
        .map_err(|err| RpcError::new(RpcError::INTERNAL, err.to_string()))?;
    Ok(result)
}

fn info_tool(args: &Value) -> Result<Value, ToolFailure> {
    let path = existing_path(args)?;
    let info = inspect_path(path, password(args), INFO_SAMPLE_PAGES)?;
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
        let response = handle_request(&request).expect("response");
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
            handle_request(&request).expect("response")["result"]["protocolVersion"].clone()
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
        let response = handle_request(&request).expect("response");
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
    fn analyze_tool_returns_confidence_summary() {
        let args = json!({
            "path": fixture_path("dummy.pdf"),
        });

        let response = analyze_tool(&args).expect("analyze tool");
        let text = response["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.contains("Confidence:"), "{text}");
        assert!(text.contains("Recommended processing:"));
        assert_eq!(
            response["structuredContent"]["analysis"]["audit"]["pages"][0]["page"].as_u64(),
            Some(1)
        );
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

    #[test]
    fn notifications_get_no_response() {
        let request = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle_request(&request).is_none());
    }

    #[test]
    fn a_missing_file_is_a_tool_error_not_a_protocol_error() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": "read_pdf", "arguments": { "path": "/no/such/file.pdf" } },
        });
        let response = handle_request(&request).expect("response");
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
        let response = handle_request(&request).expect("response");
        assert_eq!(response["error"]["code"], RpcError::INVALID_PARAMS);
    }

    fn call(id: u64, method: &str, params: Value) -> Value {
        handle_request(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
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
        let response = respond(b"{not json").expect("response");

        assert_eq!(response["error"]["code"], RpcError::PARSE);
        assert_eq!(response["id"], Value::Null);
        assert!(respond(b"   ").is_none());
        assert_eq!(
            respond(br#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#).expect("ping")["id"],
            5
        );
    }

    fn answers_to(input: &[u8]) -> Vec<Value> {
        let mut output = Vec::new();
        serve(input, &mut output).expect("served");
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

        assert!(serve(input, Vec::new()).is_err());
    }

    #[test]
    fn every_advertised_ocr_backend_is_accepted() {
        let tools = list_tools();
        let backends = tools["tools"][0]["inputSchema"]["properties"]["ocr_backend"]["enum"]
            .as_array()
            .expect("backends")
            .clone();
        for backend in backends {
            let args = json!({ "ocr_backend": backend });
            assert!(conversion_options(&args).is_ok(), "{backend}");
        }
    }
}
