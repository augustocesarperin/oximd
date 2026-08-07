use std::io::{self, BufRead, Write};
use std::panic::{self, AssertUnwindSafe};

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
use std::path::Path;

use oximd_convert::{Error, convert_path, inspect_path, read_path};
use oximd_core::build_options;
use serde_json::{Value, json};

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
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
                        error_response(id, -32603, "internal error while handling the request")
                    })
                }),
            Err(err) => Some(error_response(Value::Null, -32700, &err.to_string())),
        };
        if let Some(response) = response {
            if writeln!(stdout, "{}", response).is_err() {
                break;
            }
            let _ = stdout.flush();
        }
    }
}

fn handle_request(request: &Value) -> Option<Value> {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let request_id = request.get("id").cloned();
    let is_notification = request_id.is_none();
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "oximd",
                "version": env!("CARGO_PKG_VERSION"),
                "description": "PDF to Markdown converter powered by oximd native runtime",
            }
        })),
        "initialized" | "notifications/initialized" => return None,
        "tools/list" => Ok(list_tools()),
        "tools/call" => handle_tool_call(&params),
        "ping" => Ok(json!({})),
        "resources/list" => Ok(json!({ "resources": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    if is_notification {
        return None;
    }

    match result {
        Ok(result) => Some(json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "result": result,
        })),
        Err((code, message)) => Some(error_response(
            request_id.unwrap_or(Value::Null),
            code,
            &message,
        )),
    }
}

fn list_tools() -> Value {
    json!({
        "tools": [
            {
                "name": "read_pdf",
                "description": "Read content from a PDF file and return as Markdown.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute path to the PDF file" },
                        "password": { "type": "string", "description": "Password for encrypted PDFs" },
                        "ocr_mode": { "type": "string", "enum": ["off", "auto", "force"], "default": "off" },
                        "ocr_backend": { "type": "string", "enum": ["auto", "rust", "tesseract"], "default": "auto" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "analyze_pdf",
                "description": "Analyze PDF confidence, warnings, and pages that need attention.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute path to the PDF file" },
                        "password": { "type": "string", "description": "Password for encrypted PDFs" },
                        "sample_pages": { "type": "integer", "description": "Number of pages to sample for coarse inspection", "default": 5 }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "convert_pdf",
                "description": "Convert PDF to a local Markdown file.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute path to the PDF file" },
                        "output": { "type": "string", "description": "Output path for markdown file" },
                        "password": { "type": "string", "description": "Password for encrypted PDFs" },
                        "ocr_mode": { "type": "string", "enum": ["off", "auto", "force"], "default": "off" },
                        "ocr_backend": { "type": "string", "enum": ["auto", "rust", "tesseract"], "default": "auto" }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "get_document_info",
                "description": "Get PDF metadata, page count, and complexity analysis.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute path to the document" },
                        "password": { "type": "string", "description": "Password for encrypted PDFs" }
                    },
                    "required": ["path"]
                }
            }
        ]
    })
}

fn handle_tool_call(params: &Value) -> Result<Value, (i64, String)> {
    let tool_name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match tool_name {
        "read_pdf" => tool_read_pdf(&args),
        "analyze_pdf" => tool_analyze_pdf(&args),
        "convert_pdf" => tool_convert_pdf(&args),
        "get_document_info" => tool_get_document_info(&args),
        _ => Err((-32602, format!("Unknown tool: {tool_name}"))),
    }
}

fn tool_error(err: &Error) -> Value {
    json!({
        "content": [{ "type": "text", "text": format!("[{}] {err}", err.kind()) }],
        "isError": true
    })
}

fn tool_read_pdf(args: &Value) -> Result<Value, (i64, String)> {
    let path = get_required_string(args, "path")?;
    if !Path::new(&path).exists() {
        return Ok(tool_error(&Error::NotFound(path.into())));
    }
    let options = build_options(
        None,
        args.get("ocr_mode").and_then(Value::as_str),
        args.get("ocr_backend").and_then(Value::as_str),
        None,
        None,
        false,
        false,
        false,
    )
    .map_err(|err| (-32602, err))?;
    let markdown = match read_path(&path, args.get("password").and_then(Value::as_str), options) {
        Ok(markdown) => markdown,
        Err(err) => return Ok(tool_error(&err)),
    };
    Ok(json!({
        "content": [{ "type": "text", "text": markdown }],
        "isError": false
    }))
}

fn tool_convert_pdf(args: &Value) -> Result<Value, (i64, String)> {
    let path = get_required_string(args, "path")?;
    if !Path::new(&path).exists() {
        return Ok(tool_error(&Error::NotFound(path.into())));
    }
    let output = args
        .get("output")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            let source = Path::new(&path);
            source.with_extension("md").to_string_lossy().into_owned()
        });
    let options = build_options(
        None,
        args.get("ocr_mode").and_then(Value::as_str),
        args.get("ocr_backend").and_then(Value::as_str),
        None,
        None,
        false,
        false,
        false,
    )
    .map_err(|err| (-32602, err))?;
    let markdown = match convert_path(
        &path,
        &output,
        args.get("password").and_then(Value::as_str),
        options,
    ) {
        Ok(markdown) => markdown,
        Err(err) => return Ok(tool_error(&err)),
    };
    Ok(json!({
        "content": [{
            "type": "text",
            "text": format!("Converted {} to {}\nWords: {}", path, output, markdown.split_whitespace().count())
        }],
        "isError": false
    }))
}

fn tool_analyze_pdf(args: &Value) -> Result<Value, (i64, String)> {
    let path = get_required_string(args, "path")?;
    if !Path::new(&path).exists() {
        return Ok(tool_error(&Error::NotFound(path.into())));
    }
    let sample_pages = args
        .get("sample_pages")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(5);
    let info = match inspect_path(
        &path,
        args.get("password").and_then(Value::as_str),
        sample_pages,
    ) {
        Ok(info) => info,
        Err(err) => return Ok(tool_error(&err)),
    };
    let summary = summarize_audit(&info);
    Ok(json!({
        "content": [{ "type": "text", "text": summary }],
        "analysis": info,
        "isError": false
    }))
}

fn tool_get_document_info(args: &Value) -> Result<Value, (i64, String)> {
    let path = get_required_string(args, "path")?;
    if !Path::new(&path).exists() {
        return Ok(tool_error(&Error::NotFound(path.into())));
    }
    let info = match inspect_path(&path, args.get("password").and_then(Value::as_str), 3) {
        Ok(info) => info,
        Err(err) => return Ok(tool_error(&err)),
    };
    let payload = serde_json::to_string_pretty(&info).map_err(|err| (-32603, err.to_string()))?;
    Ok(json!({
        "content": [{ "type": "text", "text": payload }],
        "isError": false
    }))
}

fn summarize_audit(info: &oximd_core::DocumentInfo) -> String {
    let mut lines = vec![format!(
        "Document: {}",
        if info.filename.is_empty() {
            info.path.as_str()
        } else {
            info.filename.as_str()
        }
    )];

    match info.analysis.as_ref() {
        Some(analysis) => {
            let audit = analysis.audit.as_ref();
            let confidence = audit
                .map(|value| value.confidence)
                .unwrap_or(analysis.confidence);
            lines.push(format!("Confidence: {:.2}", confidence));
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
            lines.push(format!(
                "OCR recommended: {}",
                audit
                    .map(|value| value.ocr_recommended)
                    .unwrap_or(analysis.is_scanned)
            ));
            if let Some(audit) = audit {
                if !audit.pages_requiring_attention.is_empty() {
                    lines.push(format!(
                        "Pages needing attention: {}",
                        audit
                            .pages_requiring_attention
                            .iter()
                            .map(|page| page.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if !audit.warnings.is_empty() {
                    lines.push("Warnings:".to_string());
                    for warning in audit.warnings.iter().take(8) {
                        let prefix = match warning.page {
                            Some(page) => format!("- [page {page}]"),
                            None => "-".to_string(),
                        };
                        lines.push(format!("{prefix} {}", warning.message));
                    }
                }
                if !audit.recommendations.is_empty() {
                    lines.push("Recommendations:".to_string());
                    for recommendation in audit.recommendations.iter().take(5) {
                        lines.push(format!("- {recommendation}"));
                    }
                }
            }
        }
        None => lines.push("No analysis available.".to_string()),
    }

    lines.join("\n")
}

fn get_required_string(args: &Value, key: &str) -> Result<String, (i64, String)> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| (-32602, format!("{key} is required")))
}

fn error_response(request_id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": request_id,
        "error": {
            "code": code,
            "message": message,
        }
    })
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

        let response = tool_analyze_pdf(&args).expect("analyze tool");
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

        let response = tool_convert_pdf(&args).expect("convert tool");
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
}
