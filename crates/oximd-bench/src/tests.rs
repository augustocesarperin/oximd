use super::*;

#[test]
fn manifest_parses_cases_and_engines() {
    let manifest: CorpusManifest = toml::from_str(
        r#"
                profile_intent = "speed_compare"

                [[engines]]
                id = "oximd"
                export_json = false

                [[engines]]
                id = "external_tool_a"
                kind = "command"
                command = "external-tool-a"
                args = ["markdown", "{input_pdf}", "-o", "{output_md}"]

                [[cases]]
                id = "dummy"
                category = "simple_digital"
                input_pdf = "fixtures/dummy.pdf"
                expect_high_confidence = true
                expect_ocr_recommended = false
                expect_warnings = []
            "#,
    )
    .expect("manifest");

    assert_eq!(manifest.cases.len(), 1);
    assert_eq!(manifest.engines.len(), 2);
    assert_eq!(manifest.profile_intent.as_deref(), Some("speed_compare"));
    assert_eq!(manifest.engines[1].id, "external_tool_a");
    assert!(manifest.engines[0].run_inspect);
    assert!(manifest.engines[0].run_convert);
    assert!(!manifest.engines[0].export_json);
    assert_eq!(
        engine_workload_label(&manifest.engines[0]),
        "audit+markdown"
    );
    assert_eq!(engine_workload_label(&manifest.engines[1]), "convert-only");
    assert_eq!(
        resolve_profile_intent(
            manifest.profile_intent.as_deref(),
            manifest.engines.as_slice(),
            manifest.cases.as_slice()
        ),
        "speed_compare"
    );
}

#[test]
fn evaluate_expectations_flags_missing_warning() {
    let case = BenchmarkCase {
        id: "encoding".to_string(),
        category: "encoding_suspect".to_string(),
        input_pdf: "x.pdf".to_string(),
        password: None,
        expect_high_confidence: Some(false),
        expect_ocr_recommended: Some(false),
        expect_warnings: Some(vec!["encoding_suspect".to_string()]),
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };
    let audit = DocumentAudit {
        confidence: 0.92,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: vec![],
        recommendations: vec![],
        pages: vec![],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };

    let failures = evaluate_expectations(&case, Some(&audit), None);
    assert!(
        failures
            .iter()
            .any(|item| item.contains("expected_high_confidence"))
    );
    assert!(
        failures
            .iter()
            .any(|item| item.contains("missing_warning_code=encoding_suspect"))
    );
}

#[test]
fn evaluate_expectations_does_not_require_audit_when_case_has_no_expectations() {
    let case = BenchmarkCase {
        id: "perf".to_string(),
        category: "perf".to_string(),
        input_pdf: "x.pdf".to_string(),
        password: None,
        expect_high_confidence: None,
        expect_ocr_recommended: None,
        expect_warnings: None,
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };

    assert!(evaluate_expectations(&case, None, None).is_empty());
}

#[test]
fn evaluate_expectations_checks_markdown_content_order_and_counts() {
    let temp_root = std::env::temp_dir().join(format!(
        "oximd-bench-content-expectations-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    fs::create_dir_all(&temp_root).expect("temp root");
    let markdown_path = temp_root.join("out.md");
    fs::write(
        &markdown_path,
        "# Chapter 1\n\nAlpha left column\n\nBeta right column\n\nneedle\nneedle\n",
    )
    .expect("markdown");

    let case = BenchmarkCase {
        id: "content".to_string(),
        category: "content".to_string(),
        input_pdf: "x.pdf".to_string(),
        password: None,
        expect_high_confidence: None,
        expect_ocr_recommended: None,
        expect_warnings: None,
        expect_markdown_contains: vec!["# Chapter 1".to_string()],
        expect_markdown_not_contains: vec!["forbidden artifact".to_string()],
        expect_markdown_ordered: vec![vec![
            "Alpha left column".to_string(),
            "Beta right column".to_string(),
        ]],
        expect_markdown_max_count: vec![MarkdownCountExpectation {
            text: "needle".to_string(),
            max: 2,
        }],
        notes: None,
    };

    assert!(
        evaluate_expectations(&case, None, Some(markdown_path.to_string_lossy().as_ref()))
            .is_empty()
    );

    fs::remove_dir_all(&temp_root).expect("cleanup temp root");
}

#[test]
fn render_summary_contains_engine_and_case_id() {
    let report = BenchmarkRunReport {
        generated_at_unix: 0,
        manifest_path: "manifest".to_string(),
        output_dir: "out".to_string(),
        profile_intent: "product_compare".to_string(),
        warmup_runs: 1,
        measured_runs: 3,
        engines: vec![EngineReport {
            engine: "oximd".to_string(),
            kind: "oximd".to_string(),
            workload: "audit+markdown".to_string(),
            notes: None,
            cases: vec![CaseReport {
                engine: "oximd".to_string(),
                id: "dummy".to_string(),
                category: "simple_digital".to_string(),
                input_pdf: "dummy.pdf".to_string(),
                success: true,
                runs: 1,
                inspect_ms: Some(1),
                convert_ms: Some(2),
                profile_ms: None,
                total_ms: 3,
                min_total_ms: 3,
                max_total_ms: 3,
                output_markdown: Some("out.md".to_string()),
                output_json: Some("out.json".to_string()),
                word_count: Some(3),
                confidence: Some(0.84),
                ocr_recommended: Some(false),
                pages_requiring_attention: vec![],
                warning_codes: vec!["table_signal".to_string()],
                expectation_failures: vec![],
                notes: None,
                info: None,
                audit: None,
                raw_inspect_output: None,
                phase_profile: None,
                error: None,
            }],
        }],
    };

    let markdown = render_summary_markdown(&report);
    assert!(markdown.contains("- Profile intent: `product_compare`"));
    assert!(markdown.contains("- Warmup runs discarded: `1`"));
    assert!(markdown.contains("- Measured runs: `3`"));
    assert!(markdown.contains("## Engine Workloads"));
    assert!(markdown.contains("`oximd` (`oximd`): `audit+markdown`"));
    assert!(markdown.contains("| Engine | Workload | Case | Category | Success | Runs | Median ms | Profile ms | Range ms | Confidence | OCR | Warnings | Expectation failures |"));
    assert!(markdown.contains("oximd"));
    assert!(markdown.contains("dummy"));
    assert!(markdown.contains("table_signal"));
}

#[test]
fn aggregate_case_runs_uses_median_total_and_range() {
    let base = CaseReport {
        engine: "oximd".to_string(),
        id: "dummy".to_string(),
        category: "simple".to_string(),
        input_pdf: "dummy.pdf".to_string(),
        success: true,
        runs: 1,
        inspect_ms: Some(10),
        convert_ms: Some(20),
        profile_ms: None,
        total_ms: 30,
        min_total_ms: 30,
        max_total_ms: 30,
        output_markdown: Some("out.md".to_string()),
        output_json: None,
        word_count: Some(3),
        confidence: Some(0.8),
        ocr_recommended: Some(false),
        pages_requiring_attention: vec![2],
        warning_codes: vec!["a".to_string()],
        expectation_failures: vec![],
        notes: None,
        info: None,
        audit: None,
        raw_inspect_output: None,
        phase_profile: None,
        error: None,
    };
    let mut second = base.clone();
    second.total_ms = 50;
    second.min_total_ms = 50;
    second.max_total_ms = 50;
    second.inspect_ms = Some(12);
    second.convert_ms = Some(21);
    second.pages_requiring_attention = vec![1, 2];
    second.warning_codes = vec!["b".to_string()];
    let mut third = base.clone();
    third.total_ms = 40;
    third.min_total_ms = 40;
    third.max_total_ms = 40;
    third.inspect_ms = Some(11);
    third.convert_ms = Some(19);
    third.pages_requiring_attention = vec![3];
    third.warning_codes = vec!["a".to_string(), "c".to_string()];

    let aggregated = aggregate_case_runs(vec![base, second, third]);
    assert_eq!(aggregated.runs, 3);
    assert_eq!(aggregated.total_ms, 40);
    assert_eq!(aggregated.min_total_ms, 30);
    assert_eq!(aggregated.max_total_ms, 50);
    assert_eq!(aggregated.inspect_ms, Some(11));
    assert_eq!(aggregated.convert_ms, Some(20));
    assert_eq!(aggregated.pages_requiring_attention, vec![1, 2, 3]);
    assert_eq!(
        aggregated.warning_codes,
        vec!["a".to_string(), "b".to_string(), "c".to_string()]
    );
}

#[test]
fn success_case_fails_when_expectations_fail() {
    let engine = EngineConfig {
        id: "oximd".to_string(),
        kind: "oximd".to_string(),
        run_inspect: true,
        run_convert: true,
        profile_phases: false,
        export_json: false,
        export_chunks: false,
        command: None,
        args: Vec::new(),
        inspect_command: None,
        inspect_args: Vec::new(),
        cwd: None,
        output_markdown: None,
        output_json: None,
        capture_stdout_markdown: false,
        notes: None,
    };
    let case = BenchmarkCase {
        id: "dummy".to_string(),
        category: "simple_digital".to_string(),
        input_pdf: "dummy.pdf".to_string(),
        password: None,
        expect_high_confidence: Some(true),
        expect_ocr_recommended: Some(false),
        expect_warnings: Some(vec!["table_signal".to_string()]),
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };
    let audit = DocumentAudit {
        confidence: 0.55,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: vec![],
        recommendations: vec![],
        pages: vec![],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };

    let report = success_case(
        &engine,
        &case,
        "dummy.pdf",
        10,
        Some(5),
        Some(5),
        Some("out.md".to_string()),
        None,
        Some(3),
        None,
        Some(audit),
        None,
        None,
        None,
    );

    assert!(!report.success);
    assert!(!report.expectation_failures.is_empty());
    assert!(
        report
            .expectation_failures
            .iter()
            .any(|failure| failure.contains("expected_high_confidence"))
    );
    assert!(
        report
            .expectation_failures
            .iter()
            .any(|failure| failure.contains("missing_warning_code=table_signal"))
    );
}

#[test]
fn template_renderer_substitutes_paths() {
    let context = PlaceholderContext {
        input_pdf: "in.pdf".to_string(),
        output_md: "out.md".to_string(),
        output_json: "out.json".to_string(),
        case_dir: "case_dir".to_string(),
        password: "secret".to_string(),
    };
    let rendered = render_template(
        "{case_dir}::{input_pdf}::{output_md}::{output_json}::{password}",
        &context,
    );
    assert_eq!(rendered, "case_dir::in.pdf::out.md::out.json::secret");
}

#[test]
fn resolve_external_output_paths_prefers_templates() {
    let root = std::env::temp_dir();
    let at = |rel: &str| root.join(rel).to_string_lossy().replace('\\', "/");
    let engine = EngineConfig {
        id: "adapter".to_string(),
        kind: "command".to_string(),
        run_inspect: false,
        run_convert: true,
        profile_phases: false,
        export_json: false,
        export_chunks: false,
        command: Some("tool".to_string()),
        args: Vec::new(),
        inspect_command: None,
        inspect_args: Vec::new(),
        cwd: None,
        output_markdown: Some("{case_dir}/custom.md".to_string()),
        output_json: Some("{case_dir}/custom.json".to_string()),
        capture_stdout_markdown: true,
        notes: None,
    };
    let context = PlaceholderContext {
        input_pdf: at("in.pdf"),
        output_md: at("default/out.md"),
        output_json: at("default/out.structured.json"),
        case_dir: at("cases/dummy"),
        password: String::new(),
    };

    let (markdown_path, json_path) = resolve_external_output_paths(
        &engine,
        Path::new("."),
        &context,
        PathBuf::from(at("default/out.md")),
        PathBuf::from(at("default/out.structured.json")),
    );

    assert_eq!(markdown_path, PathBuf::from(at("cases/dummy/custom.md")));
    assert_eq!(json_path, PathBuf::from(at("cases/dummy/custom.json")));
}

#[test]
fn resolve_command_program_keeps_bare_tool_names() {
    let resolved = resolve_command_program(Path::new("D:/repo/benchmarks"), "powershell");
    assert_eq!(resolved, std::ffi::OsString::from("powershell"));
}

#[test]
fn resolve_command_program_anchors_manifest_relative_paths() {
    let resolved = resolve_command_program(
        Path::new("D:/repo/benchmarks"),
        "tools/external-adapter/external-adapter.exe",
    );
    assert_eq!(
        PathBuf::from(resolved),
        PathBuf::from("D:/repo/benchmarks/tools/external-adapter/external-adapter.exe")
    );
}

#[cfg(windows)]
#[test]
fn resolve_command_program_falls_back_to_workspace_root() {
    let temp = std::env::temp_dir().join(format!(
        "oximd_bench_workspace_root_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let manifest_dir = temp.join("benchmarks");
    let tool_path = temp
        .join("tools")
        .join("external-adapter")
        .join("adapter.cmd");
    fs::create_dir_all(tool_path.parent().expect("tool parent")).expect("tool dir");
    fs::create_dir_all(&manifest_dir).expect("manifest dir");
    fs::write(temp.join("Cargo.toml"), "[workspace]\r\nmembers = []\r\n").expect("cargo");
    fs::write(&tool_path, "@echo off\r\necho workspace-root-ok\r\n").expect("script");

    let resolved =
        resolve_command_program(manifest_dir.as_path(), "tools/external-adapter/adapter.cmd");
    assert_eq!(PathBuf::from(resolved), tool_path);

    let _ = fs::remove_dir_all(&temp);
}

#[test]
fn external_expectations_fail_without_analysis_when_required() {
    let case = BenchmarkCase {
        id: "dummy".to_string(),
        category: "simple_digital".to_string(),
        input_pdf: "dummy.pdf".to_string(),
        password: None,
        expect_high_confidence: Some(true),
        expect_ocr_recommended: Some(false),
        expect_warnings: Some(vec![]),
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };

    let failures = evaluate_external_expectations(&case, None, None);
    assert_eq!(failures, vec!["missing_external_analysis".to_string()]);
}

#[test]
fn success_case_external_fails_when_external_expectations_fail() {
    let engine = EngineConfig {
        id: "external_tool_a".to_string(),
        kind: "command".to_string(),
        run_inspect: false,
        run_convert: true,
        profile_phases: false,
        export_json: false,
        export_chunks: false,
        command: Some("tool".to_string()),
        args: Vec::new(),
        inspect_command: Some("tool".to_string()),
        inspect_args: Vec::new(),
        cwd: None,
        output_markdown: None,
        output_json: None,
        capture_stdout_markdown: false,
        notes: None,
    };
    let case = BenchmarkCase {
        id: "dummy".to_string(),
        category: "simple_digital".to_string(),
        input_pdf: "dummy.pdf".to_string(),
        password: None,
        expect_high_confidence: Some(true),
        expect_ocr_recommended: Some(false),
        expect_warnings: Some(vec!["document_tables".to_string()]),
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };

    let report = success_case_external(
        &engine,
        &case,
        "dummy.pdf",
        10,
        Some(4),
        Some(6),
        Some("out.md".to_string()),
        None,
        Some(3),
        Some(0.55),
        Some(false),
        vec![],
        vec![],
        Some("{}".to_string()),
    );

    assert!(!report.success);
    assert!(
        report
            .expectation_failures
            .iter()
            .any(|failure| failure.contains("expected_high_confidence"))
    );
    assert!(
        report
            .expectation_failures
            .iter()
            .any(|failure| failure.contains("missing_warning_code=document_tables"))
    );
}

#[cfg(windows)]
#[test]
fn run_case_command_fails_when_external_inspect_lacks_required_audit_fields() {
    let temp = std::env::temp_dir().join(format!(
        "oximd_bench_external_expectations_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&temp).expect("temp dir");

    let engine = EngineConfig {
        id: "adapter".to_string(),
        kind: "command".to_string(),
        run_inspect: false,
        run_convert: true,
        profile_phases: false,
        export_json: false,
        export_chunks: false,
        command: Some("powershell".to_string()),
        args: vec![
            "-NoProfile".to_string(),
            "-Command".to_string(),
            "Set-Content -LiteralPath '{output_md}' -Value 'hello world'".to_string(),
        ],
        inspect_command: Some("powershell".to_string()),
        inspect_args: vec![
            "-NoProfile".to_string(),
            "-Command".to_string(),
            "Write-Output '{}'".to_string(),
        ],
        cwd: None,
        output_markdown: None,
        output_json: None,
        capture_stdout_markdown: false,
        notes: None,
    };
    let case = BenchmarkCase {
        id: "dummy".to_string(),
        category: "simple_digital".to_string(),
        input_pdf: "dummy.pdf".to_string(),
        password: None,
        expect_high_confidence: Some(true),
        expect_ocr_recommended: Some(false),
        expect_warnings: Some(vec![]),
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };

    let report = run_case_command(&engine, &case, Path::new("."), temp.as_path());
    assert!(!report.success);
    assert!(
        report
            .expectation_failures
            .iter()
            .any(|failure| failure.contains("actual_confidence=missing"))
    );
    assert!(
        report
            .expectation_failures
            .iter()
            .any(|failure| failure.contains("actual_ocr_recommended=missing"))
    );

    let _ = fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn run_case_command_supports_inspect_only_external_engines() {
    let temp = std::env::temp_dir().join(format!(
        "oximd_bench_external_inspect_only_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&temp).expect("temp dir");

    let engine = EngineConfig {
            id: "adapter".to_string(),
            kind: "command".to_string(),
            run_inspect: true,
            run_convert: false,
            profile_phases: false,
            export_json: false,
            export_chunks: false,
            command: None,
            args: Vec::new(),
            inspect_command: Some("powershell".to_string()),
            inspect_args: vec![
                "-NoProfile".to_string(),
                "-Command".to_string(),
                "Write-Output '{\"confidence\":0.82,\"ocr_recommended\":false,\"pages_requiring_attention\":[2],\"warning_codes\":[\"document_tables\"]}'".to_string(),
            ],
            cwd: None,
            output_markdown: None,
            output_json: None,
            capture_stdout_markdown: false,
            notes: None,
        };
    let case = BenchmarkCase {
        id: "dummy".to_string(),
        category: "simple_digital".to_string(),
        input_pdf: "dummy.pdf".to_string(),
        password: None,
        expect_high_confidence: Some(true),
        expect_ocr_recommended: Some(false),
        expect_warnings: Some(vec!["document_tables".to_string()]),
        expect_markdown_contains: Vec::new(),
        expect_markdown_not_contains: Vec::new(),
        expect_markdown_ordered: Vec::new(),
        expect_markdown_max_count: Vec::new(),
        notes: None,
    };

    let report = run_case_command(&engine, &case, Path::new("."), temp.as_path());
    assert!(report.success);
    assert!(report.inspect_ms.is_some());
    assert_eq!(report.convert_ms, None);
    assert_eq!(report.output_markdown, None);
    assert_eq!(report.confidence, Some(0.82));
    assert_eq!(report.ocr_recommended, Some(false));
    assert!(
        report
            .warning_codes
            .iter()
            .any(|warning| warning == "document_tables")
    );

    let _ = fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn run_command_adapter_resolves_relative_command_from_manifest_dir() {
    let temp = std::env::temp_dir().join(format!(
        "oximd_bench_relative_command_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&temp).expect("temp dir");
    let script = temp.join("adapter.cmd");
    fs::write(&script, "@echo off\r\necho manifest-relative-ok\r\n").expect("script");

    let output = run_command_adapter(
        ".\\adapter.cmd",
        &[],
        None,
        temp.as_path(),
        &PlaceholderContext::default(),
        true,
    )
    .expect("adapter output");

    assert_eq!(output.stdout.as_deref(), Some("manifest-relative-ok\r\n"));

    let _ = fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn run_command_adapter_resolves_relative_command_from_workspace_root() {
    let temp = std::env::temp_dir().join(format!(
        "oximd_bench_workspace_command_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let manifest_dir = temp.join("benchmarks");
    let tool_path = temp.join("target").join("bench-tools").join("adapter.cmd");
    fs::create_dir_all(tool_path.parent().expect("tool parent")).expect("tool dir");
    fs::create_dir_all(&manifest_dir).expect("manifest dir");
    fs::write(temp.join("Cargo.toml"), "[workspace]\r\nmembers = []\r\n").expect("cargo");
    fs::write(
        &tool_path,
        "@echo off\r\necho workspace-root-relative-ok\r\n",
    )
    .expect("script");

    let output = run_command_adapter(
        "tools/external-adapter/adapter.cmd",
        &[],
        None,
        manifest_dir.as_path(),
        &PlaceholderContext::default(),
        true,
    )
    .expect("adapter output");

    assert_eq!(
        output.stdout.as_deref(),
        Some("workspace-root-relative-ok\r\n")
    );

    let _ = fs::remove_dir_all(&temp);
}

#[test]
fn external_analysis_parses_simple_payload() {
    let raw = r#"{
            "confidence": 0.82,
            "ocr_recommended": false,
            "pages_requiring_attention": [2],
            "warning_codes": ["document_tables"]
        }"#;

    let parsed = parse_external_analysis(Some(raw)).expect("analysis");
    assert_eq!(parsed.confidence, Some(0.82));
    assert_eq!(parsed.pages_requiring_attention, vec![2]);
    assert!(
        parsed
            .warning_codes
            .iter()
            .any(|code| code == "document_tables")
    );
}

#[test]
fn external_analysis_parses_text_output() {
    let raw = r#"
dummy.pdf — 1 pages

┌────────┬──────────────┬───────────────────┬────────────┐
│   Page │ Type         │ Quality           │      Chars │
├────────┼──────────────┼───────────────────┼────────────┤
│      1 │ digital      │ empty → needs OCR │         16 │
└────────┴──────────────┴───────────────────┴────────────┘

  Confidence: 0%
  OCR pages:  1
  Extractor:  native + rapidocr (1 pages re-extracted)

  ⚠ 1 empty page(s) detected (pages: 1)
"#;

    let parsed = parse_external_analysis(Some(raw)).expect("analysis");
    assert_eq!(parsed.confidence, Some(0.0));
    assert_eq!(parsed.ocr_recommended, Some(true));
    assert_eq!(parsed.pages_requiring_attention, vec![1]);
    assert!(
        parsed
            .warning_codes
            .iter()
            .any(|code| code == "document_ocr_recommended")
    );
}

#[test]
fn validate_external_markdown_output_rejects_missing_or_empty_markdown() {
    let temp_root = std::env::temp_dir().join(format!(
        "oximd-bench-markdown-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    fs::create_dir_all(&temp_root).expect("temp root");

    let missing = temp_root.join("missing.md");
    let missing_err = validate_external_markdown_output(missing.as_path()).expect_err("missing");
    assert!(missing_err.contains("did not produce markdown output"));

    let empty = temp_root.join("empty.md");
    fs::write(&empty, " \n\t ").expect("empty markdown");
    let empty_err = validate_external_markdown_output(empty.as_path()).expect_err("empty");
    assert!(empty_err.contains("empty markdown output"));

    let valid = temp_root.join("valid.md");
    fs::write(&valid, "Hello markdown world").expect("valid markdown");
    let valid_text = validate_external_markdown_output(valid.as_path()).expect("valid");
    assert_eq!(valid_text, "Hello markdown world");

    fs::remove_dir_all(&temp_root).expect("cleanup temp root");
}
