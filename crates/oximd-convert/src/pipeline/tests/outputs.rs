use super::*;

#[test]
fn strict_quality_blocks_untrustworthy_markdown() {
    let audit = DocumentAudit {
        confidence: 0.52,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![1, 2, 3],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: true,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 1,
            confidence: 0.52,
            text_chars: 0,
            text_density: 0.0,
            alpha_ratio: 0.0,
            whitespace_ratio: 1.0,
            suspicious_encoding: false,
            suspicious_reading_order: false,
            suspicious_tables: false,
            suspicious_math: false,
            suspicious_columns: false,
            needs_ocr: true,
            spacing: TextSpacingAudit::default(),
            classifier: oximd_core::PageClassifierSignals::default(),
            warnings: Vec::new(),
            recommendations: Vec::new(),
        }],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    let options = Options {
        strict_quality: true,
        ..Options::default()
    };

    let error = strict_quality_error(Some(&audit), &options).expect("strict gate error");

    assert!(error.contains("strict quality gate failed"));
    assert!(error.contains("ocr_recommended"));
    assert!(error.contains("pages requiring attention: 1, 2, 3"));
    assert!(error.contains("--ocr-backend auto"));
    assert!(error.contains("--ocr-lang por+eng"));
    assert!(error.contains("--ocr-doctor"));
}

#[test]
fn strict_quality_allows_review_only_table_documents() {
    let audit = DocumentAudit {
        confidence: 0.84,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![4],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: true,
        suspicious_math: true,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 4,
            confidence: 0.78,
            text_chars: 1800,
            text_density: 160.0,
            alpha_ratio: 0.65,
            whitespace_ratio: 0.18,
            suspicious_encoding: false,
            suspicious_reading_order: false,
            suspicious_tables: true,
            suspicious_math: true,
            suspicious_columns: false,
            needs_ocr: false,
            spacing: TextSpacingAudit::default(),
            classifier: oximd_core::PageClassifierSignals::default(),
            warnings: Vec::new(),
            recommendations: Vec::new(),
        }],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    let options = Options {
        strict_quality: true,
        ..Options::default()
    };

    assert!(strict_quality_error(Some(&audit), &options).is_none());
}

#[test]
fn strict_quality_allows_blank_front_matter_when_body_text_is_reliable() {
    let audit = DocumentAudit {
        confidence: 0.75,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![1, 2],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![
            PageAudit {
                page: 1,
                confidence: 0.52,
                text_chars: 0,
                text_density: 0.0,
                alpha_ratio: 0.0,
                whitespace_ratio: 1.0,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: true,
                spacing: TextSpacingAudit::default(),
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            },
            PageAudit {
                page: 2,
                confidence: 0.52,
                text_chars: 0,
                text_density: 0.0,
                alpha_ratio: 0.0,
                whitespace_ratio: 1.0,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: true,
                spacing: TextSpacingAudit::default(),
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            },
            PageAudit {
                page: 3,
                confidence: 0.96,
                text_chars: 1236,
                text_density: 120.0,
                alpha_ratio: 0.94,
                whitespace_ratio: 0.16,
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                suspicious_columns: false,
                needs_ocr: false,
                spacing: TextSpacingAudit::default(),
                classifier: oximd_core::PageClassifierSignals::default(),
                warnings: Vec::new(),
                recommendations: Vec::new(),
            },
        ],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    let options = Options {
        strict_quality: true,
        ..Options::default()
    };

    assert!(strict_quality_error(Some(&audit), &options).is_none());
    assert!(extraction_quality_notice_signals(&audit).is_empty());
}

#[test]
fn a_planned_heading_exports_its_heading_role() {
    let plan_item = PlannedBlock {
        kind: BlockKind::Heading,
        heading_level: Some(1),
        heading_text: Some("Test Heading".to_string()),
        heading_line_count: 1,
        section_path: vec!["Test Heading".to_string()],
        section_title: Some("Test Heading".to_string()),
        section_level: Some(1),
        heading_source: None,
    };
    let block = StructuredBlockRecord {
        text: "Test Heading".to_string(),
        ..Default::default()
    };
    let block_out =
        super::super::build_structured_block_output_records(0, &block, &plan_item).unwrap();
    assert_eq!(block_out.kind, BlockKind::Heading);
    assert_eq!(block_out.semantic_role, Some("heading".to_string()));
}

#[test]
fn structured_output_keeps_block_line_and_span_boundaries_consistent() {
    let span = |text: &str| StructuredSpanRecord {
        text: text.to_string(),
        size: 11.0,
        ..Default::default()
    };
    let bad = "Make new compilers compatible wit hold ones.";
    let block = StructuredBlockRecord {
        text: bad.to_string(),
        raw_lines: vec![bad.to_string()],
        line_sizes: vec![11.0],
        lines: vec![StructuredLineRecord {
            text: bad.to_string(),
            spans: vec![
                span("Make"),
                span("new"),
                span("compilers"),
                span("compatible"),
                span("with"),
                span("old"),
                span("ones."),
            ],
            math_kind: None,
            math_tex: None,
        }],
        semantic_role: Some("paragraph".to_string()),
        ..Default::default()
    };
    let plan = PlannedBlock {
        kind: BlockKind::Paragraph,
        heading_level: None,
        heading_text: None,
        heading_line_count: 0,
        section_path: Vec::new(),
        section_title: None,
        section_level: None,
        heading_source: None,
    };

    let output = build_structured_block_output_records(0, &block, &plan).unwrap();

    assert_eq!(output.text, "Make new compilers compatible with old ones.");
    assert_eq!(output.lines[0].text, output.text);

    let markdown =
        render_document_markdown_records(&[vec![block]], &[11.0], 6, 1.15, true, false, &[]);
    assert_eq!(
        markdown.trim(),
        "Make new compilers compatible with old ones."
    );
}

#[test]
fn read_path_runs_through_pure_service_pipeline() {
    let request = ReadRequest {
        input_pdf: fixture_path("dummy.pdf"),
        pdf_password: None,
        options: Options::default(),
    };
    let text = read_path(&request).expect("read path");
    assert!(text.contains("Dummy PDF file"));
    assert!(!text.contains('\0'));
}

#[test]
fn convert_path_supports_encrypted_pdf_via_service_pipeline() {
    let temp_dir = create_temp_dir("oximd_service_test").expect("temp dir");
    let output_md = temp_dir.join("out.md");
    let request = ConvertRequest {
        input_pdf: fixture_path("dummy-encrypted.pdf"),
        pdf_password: Some("123456".to_string()),
        paths: ConvertPaths {
            output_md: output_md.to_string_lossy().into_owned(),
            output_json: None,
            output_chunks: None,
            output_audit: None,
        },
        options: Options::default(),
    };
    let text = convert_path(&request).expect("convert path");
    assert!(output_md.exists());
    let written = fs::read_to_string(&output_md).expect("written markdown");
    assert!(written.contains("Dummy PDF file"));
    assert_eq!(text, written);
    let _ = fs::remove_dir_all(temp_dir);
}

#[test]
fn markdown_only_compile_skips_structured_payload_generation() {
    let extracted =
        extract_native_document_bundle_from_pdf_path(&fixture_path("dummy.pdf"), None, false)
            .expect("extract dummy");
    let outputs =
        compile_extracted_document_outputs_for_request(extracted, &Options::default(), false)
            .expect("compile markdown only");
    assert!(outputs.markdown.contains("Dummy PDF file"));
    assert!(outputs.json_text.is_none());
    assert!(outputs.chunks_text.is_none());
}

#[test]
fn structured_table_gate_rejects_fragmented_prose_candidate() {
    let raw_lines = vec![
        "Dear  Reader,  Reader,  Reader,  Reader,",
        "Thanks  for  taking  a  chance and",
        "buying  this  early  release book on the Rust",
        "programming  language  and  the  internals",
        "of  computer  systems.  I hope  that you'll",
        "be  rewarded  with  a fun,  informative read!",
    ];
    let text = raw_lines.join("\n");
    let block = record_block(
        0,
        &text,
        raw_lines,
        Some((0.0, 0.0, 520.0, 120.0)),
        None,
        0.0,
    );
    let grid = vec![
        vec!["Dear", "Reader,", "Reader,", "Reader,", "Reader,"],
        vec!["Thanks", "for", "taking", "a", "chance and"],
        vec!["buying", "this", "early", "release book on the Rust"],
        vec!["programming", "language", "and", "the", "internals"],
        vec!["of", "computer", "systems.", "I hope", "that you'll"],
        vec!["be", "rewarded", "with", "a fun,", "informative read!"],
    ]
    .into_iter()
    .map(|row| row.into_iter().map(str::to_string).collect())
    .collect::<Vec<Vec<String>>>();
    let evidence = table_candidate_block_evidence(&block, grid.as_slice());

    assert!(evidence.prose_score > evidence.table_score);
    assert!(evidence.rejects_table_candidate());
}

#[test]
fn structured_table_gate_keeps_marker_matrix_tables() {
    let raw_lines = vec![
        "Target  std  rustc  cargo  notes",
        "x86_64-unknown-linux-gnu  ✓  ✓  ✓  64-bit Linux",
        "i686-pc-windows-msvc  ✓  ✓  ✓  32-bit MSVC Windows",
        "aarch64-unknown-linux-gnu  ✓  ✓  ✓  ARM64 Linux",
    ];
    let text = raw_lines.join("\n");
    let block = record_block(
        0,
        &text,
        raw_lines,
        Some((0.0, 0.0, 560.0, 96.0)),
        None,
        0.0,
    );
    let grid = vec![
        vec!["Target", "std", "rustc", "cargo", "notes"],
        vec!["x86_64-unknown-linux-gnu", "✓", "✓", "✓", "64-bit Linux"],
        vec!["i686-pc-windows-msvc", "✓", "✓", "✓", "32-bit MSVC Windows"],
        vec!["aarch64-unknown-linux-gnu", "✓", "✓", "✓", "ARM64 Linux"],
    ]
    .into_iter()
    .map(|row| row.into_iter().map(str::to_string).collect())
    .collect::<Vec<Vec<String>>>();
    let evidence = table_candidate_block_evidence(&block, grid.as_slice());

    assert_eq!(grid[0], vec!["Target", "std", "rustc", "cargo", "notes"]);
    assert_eq!(grid[1][0], "x86_64-unknown-linux-gnu");
    assert_eq!(grid[1][1], "✓");
    assert!(evidence.table_score > evidence.prose_score);
    assert!(!evidence.rejects_table_candidate());
}
