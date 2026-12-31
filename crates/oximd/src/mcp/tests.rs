use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn library() -> Library {
    let cache = format!("oximd_mcp_cache_{}", std::process::id());
    Library::with_cache(None, std::env::temp_dir().join(cache))
}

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
        handle_request(&request, &library()).expect("response")["result"]["protocolVersion"].clone()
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
        first.ends_with("call read_document with offset=40 for the rest]"),
        "{first}"
    );
    let second = markdown.window(40, 70);
    assert!(second.trim_start().starts_with(&"b".repeat(40)), "{second}");
    let last = markdown.window(84, 70);
    assert_eq!(last, "c".repeat(40));
}

#[test]
fn an_ai_gets_tidy_text_and_the_extra_files_only_when_it_asks() {
    let options = |args| export_options(&args).unwrap();
    assert_eq!(options(json!({})).mode, Mode::Clean);
    assert!(!options(json!({})).export_json);
    let rag = options(json!({"ai_rag": true}));
    assert!(rag.ai_rag && rag.export_json && rag.export_chunks && rag.export_audit);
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
fn convert_document_does_not_overwrite_or_write_other_than_markdown() {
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
fn list_tools_includes_read_document() {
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
    assert!(names.contains(&"read_document"));
    assert!(names.contains(&"analyze_pdf"));
    assert!(names.contains(&"convert_document"));
    assert!(names.contains(&"get_document_info"));
}

#[test]
fn claude_code_shows_the_longest_window_whole() {
    let tools = list_tools(&library());
    let read = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "read_document")
        .unwrap();
    let shown = read["_meta"]["anthropic/maxResultSizeChars"].as_u64();
    let window = WindowedText::new("word ".repeat(MAX_READ_CHARS)).window(0, MAX_READ_CHARS);
    assert!(shown.is_some_and(|most| window.len() as u64 <= most));
}

#[test]
fn a_pdf_without_warnings_is_reported_in_two_lines() {
    let args = json!({ "path": fixture_path("dummy.pdf") });
    let answer = analyze_tool(&args).expect("analyze tool");
    assert_eq!(
        answer["content"][0]["text"],
        "dummy.pdf: 1 page\nNo warnings."
    );
}

#[test]
fn answers_about_a_long_document_leave_out_the_records_of_its_pages() {
    let file = temp_output("oximd_mcp_long").with_extension("pdf");
    fs::write(&file, pdf_of(300)).unwrap();
    let args = json!({ "path": file });
    let report = analyze_tool(&args).unwrap().to_string();
    let facts = info_tool(&args).unwrap().to_string();
    fs::remove_dir_all(file.parent().unwrap()).unwrap();
    assert!(report.contains("300 pages") && facts.contains("page_count"));
    assert!(report.len() < 5_000, "{}", report.len());
    assert!(facts.len() < 5_000, "{}", facts.len());
}

#[test]
fn the_convert_tool_writes_the_markdown() {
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
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
    handle_request(&request, library).expect("response")
}

#[test]
fn a_folder_is_searched_and_the_place_it_gives_is_read() {
    let folder = temp_output("shelf").with_extension("");
    fs::create_dir_all(folder.join("saws/saws_assets")).expect("folders");
    let saws = folder.join("saws").join("saws.md");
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
             Found nowhere: jigs. Not searched, for want of Markdown beside it: 1 document; convert_document with export_images writes it.\n\n\
             1. {}, line 5: Saws > Teeth (7 tokens)\nFile the teeth.",
        folder.display(),
        saws.display()
    );
    assert_eq!(text_of(&answer), expected);

    let answer = call_a_tool(
        &library,
        "check_quote",
        json!({ "quote": "file the teeth" }),
    );
    let place = format!("Word for word in {}, line 7: Saws > Teeth", saws.display());
    assert!(text_of(&answer).starts_with(&place), "{answer}");
    let answer = call_a_tool(&library, "check_quote", json!({ "path": saws }));
    assert_eq!(answer["error"]["message"], "quote is required");

    let arguments = json!({ "path": saws, "section": "line 5" });
    let answer = call_a_tool(&library, "read_section", arguments);
    assert!(text_of(&answer).ends_with("Saws > Teeth\n\n## Teeth\n\nFile the teeth."));
    let answer = call_a_tool(&library, "read_document", json!({ "path": saws }));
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
        "params": { "name": "read_document", "arguments": { "path": "/no/such/file.pdf" } },
    });
    let response = handle_request(&request, &library()).expect("response");
    assert_eq!(response["result"]["isError"], true);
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
    assert_eq!(plain["page_count"], 1);
    assert_eq!(plain["encrypted"], false);
    assert_eq!(protected["filename"], "dummy-encrypted.pdf");
    assert_eq!(protected["encrypted"], true);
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
                "name": "read_document",
                "arguments": { "path": fixture_path("dummy.pdf"), "ocr_mode": "loud" },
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
fn every_advertised_ocr_mode_is_accepted() {
    let tools = list_tools(&library());
    let read = tools["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "read_document"))
        .expect("read_document");
    let modes = read["inputSchema"]["properties"]["ocr_mode"]["enum"]
        .as_array()
        .expect("modes")
        .clone();
    for mode in modes {
        let args = json!({ "ocr_mode": mode });
        assert!(conversion_options(&args).is_ok(), "{mode}");
    }
}
