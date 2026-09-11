use super::*;

#[test]
fn gap_table_detector_tracks_recurring_boundaries() {
    let lines = vec![
        "Metric        Value      Delta      Status".to_string(),
        "alpha         1200.5     +18.2      stable".to_string(),
        "beta            95       -3.8       watch".to_string(),
        "gamma        42100      +205.0      surge".to_string(),
    ];

    let grid = detect_table_grid_from_lines(lines.as_slice()).expect("gap table");
    assert_eq!(grid.len(), 4);
    assert_eq!(grid[0], vec!["Metric", "Value", "Delta", "Status"]);
    assert_eq!(grid[2], vec!["beta", "95", "-3.8", "watch"]);
}

#[test]
fn line_detected_tables_are_marked_with_table_semantic_role() {
    let page = vec![record_block(
        0,
        "Metric        Value      Delta      Status\nalpha         1200.5     +18.2      stable\nbeta            95       -3.8       watch",
        vec![
            "Metric        Value      Delta      Status",
            "alpha         1200.5     +18.2      stable",
            "beta            95       -3.8       watch",
        ],
        None,
        None,
        0.0,
    )];

    let transformed = apply_basic_table_heuristics(&[page]);
    let table = transformed[0]
        .iter()
        .find(|block| block.table_grid.is_some())
        .expect("line table should be detected");

    assert_eq!(table.semantic_role.as_deref(), Some("table"));
    assert!(table.table_score > 0.0);
}

#[test]
fn gap_table_detector_preserves_borderless_headers() {
    let lines = vec![
        "Quarter      Revenue      Margin      Notes".to_string(),
        "Q1-2025      1200.50      0.41        baseline".to_string(),
        "Q2-2025      1188.00      0.39        promo dip".to_string(),
        "Q3-2025      1344.75      0.44        recovery".to_string(),
    ];

    let grid = detect_table_grid_from_lines(lines.as_slice()).expect("borderless table");
    assert_eq!(grid[0], vec!["Quarter", "Revenue", "Margin", "Notes"]);
    assert_eq!(grid[2], vec!["Q2-2025", "1188.00", "0.39", "promo dip"]);
}

#[test]
fn loose_token_table_detector_recovers_space_collapsed_borderless_rows() {
    let lines = vec![
        "Quarter Revenue Margin Notes".to_string(),
        "Q1-2025 1200.50 0.41 baseline".to_string(),
        "Q2-2025 1188.00 0.39 promo dip".to_string(),
        "Q3-2025 1344.75 0.44 recovery".to_string(),
        "Q4-2025 1410.25 0.46 holiday push".to_string(),
    ];

    let grid = detect_table_grid_from_lines(lines.as_slice()).expect("loose table");
    assert_eq!(grid[0], vec!["Quarter", "Revenue", "Margin", "Notes"]);
    assert_eq!(grid[2], vec!["Q2-2025", "1188.00", "0.39", "promo dip"]);
    assert_eq!(grid[4], vec!["Q4-2025", "1410.25", "0.46", "holiday push"]);
}

#[test]
fn loose_token_table_detector_rejects_plain_prose_blocks() {
    let lines = vec![
        "Background Method Result".to_string(),
        "This paragraph explains why the method matters".to_string(),
        "Another sentence continues the argument without rows".to_string(),
        "Final prose line has words but no table signal".to_string(),
    ];

    assert!(detect_table_grid_from_lines(lines.as_slice()).is_none());
}

#[test]
fn a_margin_note_split_on_spaces_is_not_a_loose_table() {
    let lines = vec![
        "Cross-Reference For details".to_string(),
        "on class design, see Chapter".to_string(),
        "6, \u{201C}Working Classes.\u{201D}".to_string(),
    ];

    assert!(detect_table_grid_from_lines(lines.as_slice()).is_none());
}

#[test]
fn gap_table_detector_rejects_hierarchical_label_stacks() {
    let lines = vec![
        "A.    Promoters".to_string(),
        "(1)    Indian".to_string(),
        "a)    Individual/ HUF".to_string(),
    ];

    assert!(
        detect_table_grid_from_lines(lines.as_slice()).is_none(),
        "hierarchical label stacks should stay as labels, not micro-tables"
    );
}

#[test]
fn gap_table_detector_handles_sparse_and_overflow_cells() {
    let lines = vec![
        "Queue          Owner        ETA        Status note".to_string(),
        "alpha-run      Maya         12:30      manual  review needed".to_string(),
        "beta-run       Leon                    waiting on upstream ack".to_string(),
        "gamma-run      Priya        16:45      ready if table aligns".to_string(),
        "delta-run      Nora         18:00      hold until numeric fix".to_string(),
    ];

    let grid = detect_table_grid_from_lines(lines.as_slice()).expect("sparse gap table");
    assert_eq!(grid[0], vec!["Queue", "Owner", "ETA", "Status note"]);
    assert_eq!(
        grid[1],
        vec!["alpha-run", "Maya", "12:30", "manual review needed"]
    );
    assert_eq!(
        grid[2],
        vec!["beta-run", "Leon", "", "waiting on upstream ack"]
    );
}

#[test]
fn normalize_table_grid_row_labels_cleans_gap_label_noise() {
    let grid = normalize_table_grid_row_labels(vec![
        vec![
            "Category".to_string(),
            "Begin".to_string(),
            "End".to_string(),
        ],
        vec![
            "a)  Mutual Funds".to_string(),
            "10".to_string(),
            "12".to_string(),
        ],
        vec![
            "b) Other –Individuals".to_string(),
            "-".to_string(),
            "-".to_string(),
        ],
        vec![
            "Sub-total (A) (1)".to_string(),
            "100".to_string(),
            "100".to_string(),
        ],
    ]);

    assert_eq!(grid[1][0], "a) Mutual Funds");
    assert_eq!(grid[2][0], "b) Other - Individuals");
    assert_eq!(grid[3][0], "Sub-total (A)(1)");
}

#[test]
fn gap_table_detector_rejects_mathy_sentence_fragments() {
    let lines = vec![
        "Given a training example (Xi, Yi), it is difficult to directly infer P(Yi | Xi)"
            .to_string(),
        "Xi), and uses that sample to approximate P(Y | X) in the following way. Say that"
            .to_string(),
        "log P(Yi | Xi) - Ez~Q [log Q(z) - log P(z | Xi, Yi)] =".to_string(),
        "Ez~Q [log P(Yi | z, Xi) + log P(z | Xi) - log Q(z)]".to_string(),
    ];

    assert!(
        detect_table_grid_from_lines(lines.as_slice()).is_none(),
        "math-heavy prose should not be promoted to a gap table"
    );
}

#[test]
fn gap_table_detector_rejects_utf8_error_equation_fragments() {
    let lines = vec![
        "Rearranging the terms and subtracting Ez∼Q log Q(z) from both sides:".to_string(),
        "log P(Yi|Xi) −Ez∼Q [log Q(z) −log P(z|Xi, Yi)] =".to_string(),
        "Ez∼Q [log P(Yi|z, Xi) + log P(z|Xi) −log Q(z)]".to_string(),
        "(3)".to_string(),
    ];

    assert!(
        detect_table_grid_from_lines(lines.as_slice()).is_none(),
        "equation blocks from utf8_error should not become synthetic tables"
    );
}

#[test]
fn clean_gap_table_stays_high_confidence_without_noise_warning() {
    let mut table = record_block(
        1,
        "Quarter      Revenue      Margin      Notes\nQ1-2025      1200.50      0.41        baseline\nQ2-2025      1188.00      0.39        promo dip\nQ3-2025      1344.75      0.44        recovery",
        vec![
            "Quarter      Revenue      Margin      Notes",
            "Q1-2025      1200.50      0.41        baseline",
            "Q2-2025      1188.00      0.39        promo dip",
            "Q3-2025      1344.75      0.44        recovery",
        ],
        Some((54.0, 90.0, 354.0, 163.0)),
        Some(vec![
            vec!["Quarter", "Revenue", "Margin", "Notes"],
            vec!["Q1-2025", "1200.50", "0.41", "baseline"],
            vec!["Q2-2025", "1188.00", "0.39", "promo dip"],
            vec!["Q3-2025", "1344.75", "0.44", "recovery"],
        ]),
        0.50,
    );
    table.table_type = Some("gap".to_string());
    let page = vec![
        record_block(
            0,
            "Quarterly Revenue Snapshot",
            vec!["Quarterly Revenue Snapshot"],
            Some((54.0, 36.0, 274.0, 58.0)),
            None,
            0.0,
        ),
        table,
    ];

    let audit = build_document_audit_records(&[page], &[10.0], None);
    assert!(!audit.suspicious_math);
    assert!(audit.suspicious_tables);
    assert!(
        !audit.pages[0]
            .warnings
            .iter()
            .any(|warning| warning.code == "whitespace_sanity")
    );
    assert!(audit.confidence >= 0.88);
}

#[test]
fn audit_flags_math_dense_pages_for_review() {
    let page = vec![StructuredBlockRecord {
        text: "$$\\int_0^1 x^2 dx = 1/3$$\nE = mc^2".to_string(),
        raw_lines: vec![
            "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
            "E = mc^2".to_string(),
        ],
        line_sizes: vec![10.0, 10.0],
        lines: vec![
            StructuredLineRecord {
                text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
                spans: Vec::new(),
                math_kind: Some("display".to_string()),
                math_tex: Some("$$\\int_0^1 x^2 dx = 1/3$$".to_string()),
            },
            StructuredLineRecord {
                text: "E = mc^2".to_string(),
                spans: Vec::new(),
                math_kind: Some("inline".to_string()),
                math_tex: Some("E = mc^2".to_string()),
            },
        ],
        bbox: Some((54.0, 80.0, 260.0, 120.0)),
        ..Default::default()
    }];

    let audit = build_document_audit_records(&[page], &[10.0], None);
    assert!(audit.suspicious_math);
    assert!(audit.pages[0].suspicious_math);
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_math_review")
    );
    assert!(audit.confidence < 0.90);
}

#[test]
fn audit_treats_positioned_numeric_tables_as_table_review_not_math() {
    let mut table = record_block(
        1,
        "Region  Units  Delta  Rate  Comment\nNorth  1200.5  +18.2  0.412  stable\nWest    -3.8  0.071  watch\nCentral    +205.0  1.208  surge",
        vec![
            "Region  Units  Delta  Rate  Comment",
            "North  1200.5  +18.2  0.412  stable",
            "West    -3.8  0.071  watch",
            "Central    +205.0  1.208  surge",
        ],
        Some((54.0, 90.0, 476.0, 165.0)),
        Some(vec![
            vec!["Region", "Units", "Delta", "Rate", "Comment"],
            vec!["North", "1200.5", "+18.2", "0.412", "stable"],
            vec!["West", "", "-3.8", "0.071", "watch"],
            vec!["Central", "", "+205.0", "1.208", "surge"],
        ]),
        0.82,
    );
    table.table_type = Some("position".to_string());
    let page = vec![
        record_block(
            0,
            "Regional Forecast Table",
            vec!["Regional Forecast Table"],
            Some((54.0, 36.0, 239.0, 58.0)),
            None,
            0.0,
        ),
        table,
    ];

    let audit = build_document_audit_records(&[page], &[10.0], None);
    assert!(audit.suspicious_tables);
    assert!(!audit.suspicious_math);
    assert!(audit.pages_requiring_attention.contains(&1));
    assert!(audit.confidence < 0.80);
}

#[test]
fn audit_treats_gap_numeric_tables_as_table_review_not_math() {
    let mut table = record_block(
        1,
        "Category    2016    2017    Change\nMutual Funds    9205    9205    -\nBanks / FI    57804    25292    -0.20\nFIIs    44039    14000    -0.19",
        vec![
            "Category    2016    2017    Change",
            "Mutual Funds    9205    9205    -",
            "Banks / FI    57804    25292    -0.20",
            "FIIs    44039    14000    -0.19",
        ],
        Some((54.0, 90.0, 476.0, 165.0)),
        Some(vec![
            vec!["Category", "2016", "2017", "Change"],
            vec!["Mutual Funds", "9205", "9205", "-"],
            vec!["Banks / FI", "57804", "25292", "-0.20"],
            vec!["FIIs", "44039", "14000", "-0.19"],
        ]),
        0.62,
    );
    table.table_type = Some("gap".to_string());
    let page = vec![
        record_block(
            0,
            "Share Holding Pattern",
            vec!["Share Holding Pattern"],
            Some((54.0, 36.0, 220.0, 58.0)),
            None,
            0.0,
        ),
        table,
    ];

    let audit = build_document_audit_records(&[page], &[10.0], None);
    assert!(audit.suspicious_tables);
    assert!(!audit.suspicious_math);
    assert!(audit.confidence >= 0.78);
}

#[test]
fn accounting_reference_formula_is_not_treated_as_math_line() {
    assert!(!is_explicit_math_line("of Promoter (A) =(A)(1)+(A)(2)"));
    assert!(!is_explicit_math_line("(B)=(B)(1)+(B)(2)"));
    assert!(!is_explicit_math_line("$ rustc --version"));
    assert!(!is_explicit_math_line("$ mkdir ~/projects"));
    assert!(is_explicit_math_line("$$\\int_0^1 x^2 dx = 1/3$$"));
}

#[test]
fn coarse_table_flag_does_not_override_clean_page_table_audit() {
    let page = vec![record_block(
        0,
        "$$\\int_0^1 x^2 dx = 1/3$$\nY = µ(X, z) + ϵ",
        vec!["$$\\int_0^1 x^2 dx = 1/3$$", "Y = µ(X, z) + ϵ"],
        Some((54.0, 80.0, 260.0, 120.0)),
        None,
        0.0,
    )];

    let coarse = PdfAnalysis {
        page_count: 1,
        has_images: true,
        is_scanned: false,
        has_tables: true,
        has_encoding_issues: false,
        avg_chars_per_page: 200,
        recommended_processing: "manual_review".to_string(),
        risk_signals: vec!["table_layout".to_string(), "math_notation".to_string()],
        confidence: 0.79,
        audit: None,
        page_routing: Vec::new(),
        error: None,
    };

    let audit = build_document_audit_records(&[page], &[10.0], Some(&coarse));
    assert!(!audit.suspicious_tables);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_tables")
    );
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_math_review")
    );
}

#[test]
fn code_blocks_do_not_trigger_math_dense_audit() {
    let page = vec![monospace_block(
        0,
        vec![
            "$ mkdir ~/projects",
            "$ cd ~/projects",
            "$ rustc --version",
            "$ cargo new hello_world",
        ],
        Some((54.0, 80.0, 320.0, 180.0)),
    )];

    let audit = build_document_audit_records(&[page], &[10.0], None);
    assert!(!audit.suspicious_math);
    assert!(!audit.pages[0].suspicious_math);
}

#[test]
fn sparse_table_pages_do_not_raise_document_table_warning() {
    let prose_page = vec![record_block(
        0,
        "Rust makes systems programming safer without sacrificing control over memory or performance.",
        vec![
            "Rust makes systems programming safer without sacrificing control over memory or performance.",
        ],
        Some((54.0, 80.0, 420.0, 120.0)),
        None,
        0.0,
    )];
    let table_page = vec![record_block(
        0,
        "Quarter Revenue Margin\nQ1 100 20\nQ2 120 25",
        vec!["Quarter Revenue Margin", "Q1 100 20", "Q2 120 25"],
        Some((54.0, 80.0, 320.0, 180.0)),
        Some(vec![
            vec!["Quarter", "Revenue", "Margin"],
            vec!["Q1", "100", "20"],
            vec!["Q2", "120", "25"],
        ]),
        0.0,
    )];
    let mut pages = vec![prose_page.clone(); 11];
    pages.insert(5, table_page);

    let body_sizes = vec![10.0; pages.len()];
    let audit = build_document_audit_records(&pages, &body_sizes, None);

    assert!(!audit.suspicious_tables);
    assert!(audit.pages[5].suspicious_tables);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_tables")
    );
}

#[test]
fn a_justified_margin_note_that_breaks_words_across_lines_is_not_a_table() {
    let lines = vec![
        "Cross-Reference For data on",
        "variations among program-",
        "mers, see \u{201C}Individual Varia-",
        "tion\u{201D} in Section 28.5.",
    ];
    let note = record_block(
        0,
        &lines.join("\n"),
        lines.clone(),
        Some((92.0, 196.0, 173.0, 234.0)),
        None,
        0.0,
    );

    assert!(detect_line_table_grid(&note, false).is_none());
}

#[test]
fn audit_does_not_promote_math_fragments_to_table_review() {
    let math_block = record_block(
        0,
        "Given a training example (Xi, Yi), it is difficult to directly infer P(Yi | Xi)\nXi), and uses that sample to approximate P(Y | X) in the following way. Say that\nlog P(Yi | Xi) - Ez~Q [log Q(z) - log P(z | Xi, Yi)] =\nEz~Q [log P(Yi | z, Xi) + log P(z | Xi) - log Q(z)]",
        vec![
            "Given a training example (Xi, Yi), it is difficult to directly infer P(Yi | Xi)",
            "Xi), and uses that sample to approximate P(Y | X) in the following way. Say that",
            "log P(Yi | Xi) - Ez~Q [log Q(z) - log P(z | Xi, Yi)] =",
            "Ez~Q [log P(Yi | z, Xi) + log P(z | Xi) - log Q(z)]",
        ],
        Some((34.0, 261.0, 380.0, 433.0)),
        None,
        0.0,
    );
    assert!(detect_line_table_grid(&math_block, false).is_none());
}

#[test]
fn read_path_recovers_numeric_cells_in_positioned_table_fixture() {
    let request = ReadRequest {
        input_pdf: benchmark_fixture_path("table-numeric-misaligned.pdf"),
        pdf_password: None,
        options: Options::default(),
    };
    let markdown = read_path(&request).expect("read path");
    assert!(markdown.contains("| West | 95 | -3.8 | 0.071 | watch |"));
    assert!(markdown.contains("| Central | 42100 | +205.0 | 1.208 | surge |"));
}

#[test]
fn raw_extraction_keeps_numeric_units_in_positioned_table_fixture() {
    let extracted = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("table-numeric-misaligned.pdf"),
        None,
        false,
    )
    .expect("extract fixture");
    let page_text = extracted[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        page_text.contains("95"),
        "raw extracted page_text={page_text}"
    );
    assert!(
        page_text.contains("42100"),
        "raw extracted page_text={page_text}"
    );
}

#[test]
fn prepared_records_keep_numeric_units_in_positioned_table_fixture() {
    let extracted = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("table-numeric-misaligned.pdf"),
        None,
        false,
    )
    .expect("extract fixture");
    let prepared = prepare_document_records(extracted, &Options::default()).expect("prepare");
    let page_text = prepared.transformed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(page_text.contains("95"), "prepared page_text={page_text}");
    assert!(
        page_text.contains("42100"),
        "prepared page_text={page_text}"
    );
}

#[test]
fn transform_stage_keeps_numeric_units_in_positioned_table_fixture() {
    let extracted = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("table-numeric-misaligned.pdf"),
        None,
        false,
    )
    .expect("extract fixture");
    let transformed = oximd_transform::transform_document(
        &extracted,
        &oximd_transform::TransformOptions {
            strip_drop_caps: true,
            wide_edge_bands: false,
            remove_running_edges: true,
        },
    )
    .pages;
    let page_text = transformed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        page_text.contains("95"),
        "transformed page_text={page_text}"
    );
    assert!(
        page_text.contains("42100"),
        "transformed page_text={page_text}"
    );
}

#[test]
fn audit_keeps_ambiguous_review_table_low_confidence() {
    let options = Options::default();
    let audit = audit_path(
        &benchmark_fixture_path("table-ambiguous-review.pdf"),
        None,
        &options,
        None,
    )
    .expect("audit path");

    assert!(audit.suspicious_tables);
    assert!(!audit.suspicious_math);
    assert!(audit.pages_requiring_attention.contains(&1));
    assert!(audit.confidence < 0.75);
    assert!(
        audit.pages[0]
            .warnings
            .iter()
            .any(|warning| warning.code == "whitespace_sanity")
    );
}

#[test]
fn inspect_path_keeps_ambiguous_review_table_low_confidence() {
    let info = crate::inspect_path(
        &benchmark_fixture_path("table-ambiguous-review.pdf"),
        None,
        3,
    )
    .expect("inspect path");
    let analysis = info.analysis.expect("analysis");
    assert!(
        analysis.confidence < 0.80,
        "confidence={}",
        analysis.confidence
    );
}

#[test]
fn inspect_path_keeps_numeric_misaligned_table_review_confidence() {
    let info = crate::inspect_path(
        &benchmark_fixture_path("table-numeric-misaligned.pdf"),
        None,
        3,
    )
    .expect("inspect path");
    let analysis = info.analysis.expect("analysis");
    assert!(
        analysis.confidence < 0.80,
        "confidence={}",
        analysis.confidence
    );
}

#[test]
fn large_document_threshold_is_500_pages() {
    assert!(!oximd_core::is_large_document(499));
    assert!(oximd_core::is_large_document(500));
    assert_eq!(oximd_core::LARGE_DOCUMENT_PAGE_THRESHOLD, 500);
}

#[test]
fn dummy_pdf_reports_struct_tree_unused() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/dummy.pdf");
    let document = oximd_pdf::extract_document(path, None, usize::MAX).expect("extract");
    assert!(!document.struct_tree_used);
}

#[test]
fn demote_mirrored_diagram_table_blocks_node_pod_diagram() {
    let grid = vec![
        vec!["Node", "Node"],
        vec!["Replication Controller", "Replication Controller"],
        vec!["POD POD", "PODPOD"],
    ];
    let block = record_block(0, "diagram", vec!["diagram"], None, Some(grid), 0.7);
    let mut pages = vec![vec![block]];
    let demoted = demote_mirrored_diagram_table_blocks(pages.as_mut_slice());
    assert_eq!(demoted, 1);
    assert!(pages[0][0].table_grid.is_none());
    assert!(pages[0][0].text.contains("Node"));
    assert!(pages[0][0].text.contains("Replication Controller"));
}

fn aligned_block(monospace: bool) -> StructuredBlockRecord {
    let rows = [
        "Region      Orders    Revenue",
        "North       1200      45000",
        "South       980       38000",
        "West        1430      51000",
    ];
    let mut block = record_block(0, &rows.join("\n"), rows.to_vec(), None, None, 0.0);
    block.line_sizes = vec![11.0; rows.len()];
    block.lines = rows
        .iter()
        .map(|row| StructuredLineRecord {
            text: row.to_string(),
            spans: vec![StructuredSpanRecord {
                text: row.to_string(),
                size: 11.0,
                bold: false,
                italic: false,
                is_monospace: monospace,
                is_math: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        })
        .collect();
    block
}

#[test]
fn space_aligned_monospace_is_a_table_only_where_monospace_is_rare() {
    assert!(detect_line_table_grid(&aligned_block(false), true).is_some());
    assert!(detect_line_table_grid(&aligned_block(true), true).is_none());
    assert!(detect_line_table_grid(&aligned_block(true), false).is_some());
}

#[test]
fn a_pipe_table_keeps_empty_cells_and_drops_its_separator_row() {
    let lines = vec![
        "| Name | Note | Size |".to_string(),
        "|------|:----:|------|".to_string(),
        "| Alpha |  | 10 |".to_string(),
        "| Bravo | kept | 20 |".to_string(),
    ];
    let grid = detect_table_grid_from_lines(lines.as_slice()).expect("pipe table");
    assert_eq!(grid.len(), 3);
    assert_eq!(grid[1], ["Alpha", "", "10"]);
}

#[test]
fn gap_columns_line_up_after_accented_letters() {
    let segments = split_line_into_gap_segments("Configuração   10   x");
    let plain = split_line_into_gap_segments("Configuracao   10   x");
    let starts = |segments: &[GapCellSegment]| segments.iter().map(|s| s.start).collect::<Vec<_>>();
    assert_eq!(starts(&segments), starts(&plain));
}
