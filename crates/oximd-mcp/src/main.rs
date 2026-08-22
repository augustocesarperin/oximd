use std::io::{self, BufRead, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;

use oximd_convert::{Error, convert_path, inspect_path, read_path};
use oximd_core::{DocumentInfo, Options, build_options};
use serde_json::{Value, json};

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const PROTOCOL_VERSION: &str = "2024-11-05";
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

fn main() {
    let mut stdout = io::stdout();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else {
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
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
        };
        if let Some(response) = response {
            if writeln!(stdout, "{response}").is_err() || stdout.flush().is_err() {
                break;
            }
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
            "protocolVersion": PROTOCOL_VERSION,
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

fn list_tools() -> Value {
    let path =
        json!({ "type": "string", "description": "Absolute path to the PDF, EPUB or HTML file" });
    let password = json!({ "type": "string", "description": "Password for encrypted PDFs" });
    let ocr_mode = json!({ "type": "string", "enum": ["off", "auto", "force"], "default": "off" });
    let ocr_backend = json!({ "type": "string", "enum": ["auto", "tesseract"], "default": "auto" });
    json!({
        "tools": [
            {
                "name": "read_pdf",
                "description": "Read a document and return it as Markdown.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "password": password,
                        "ocr_mode": ocr_mode,
                        "ocr_backend": ocr_backend,
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "analyze_pdf",
                "description": "Report conversion confidence, warnings and pages that need attention.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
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
                "description": "Convert a document to a local Markdown file.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": path,
                        "output": { "type": "string", "description": "Output path for the Markdown file" },
                        "password": password,
                        "ocr_mode": ocr_mode,
                        "ocr_backend": ocr_backend,
                    },
                    "required": ["path"],
                },
            },
            {
                "name": "get_document_info",
                "description": "Get document metadata, page count and complexity analysis.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "path": path, "password": password },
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
    let markdown = read_path(path, password(args), conversion_options(args)?)?;
    Ok(text_result(markdown))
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
    let markdown = convert_path(path, &output, password(args), conversion_options(args)?)?;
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
    result["analysis"] = serde_json::to_value(&info)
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

fn conversion_options(args: &Value) -> Result<Options, RpcError> {
    build_options(
        None,
        string_arg(args, "ocr_mode"),
        string_arg(args, "ocr_backend"),
        None,
        None,
        false,
        false,
        false,
    )
    .map_err(|message| RpcError::new(RpcError::INVALID_PARAMS, message))
}

fn string_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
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
        assert_eq!(response["result"]["protocolVersion"], "2024-11-05");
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
            response["analysis"]["analysis"]["audit"]["pages"][0]["page"].as_u64(),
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
