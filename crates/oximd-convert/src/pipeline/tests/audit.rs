use super::*;

#[test]
fn low_confidence_markdown_gets_visible_quality_notice() {
    let audit = DocumentAudit {
        confidence: 0.52,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![1, 2],
        suspicious_encoding: true,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: true,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 1,
            confidence: 0.52,
            text_chars: 12,
            text_density: 1.0,
            alpha_ratio: 0.10,
            whitespace_ratio: 0.20,
            suspicious_encoding: true,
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

    let markdown =
        prepend_extraction_quality_notice("# Title\n\nBroken text", &audit, &Options::default());

    assert!(markdown.starts_with("> [!WARNING]\n"));
    assert!(markdown.contains("confidence 0.52"));
    assert!(markdown.contains("ocr_recommended"));
    assert!(markdown.contains("encoding_suspect"));
    assert!(markdown.contains("Pages requiring attention: 1, 2"));
    assert!(markdown.contains("--ocr auto"));
    assert!(markdown.contains("--ocr-backend auto"));
    assert!(markdown.contains("--ocr-lang <lang>"));
    assert!(markdown.contains("--ocr-lang por+eng"));
    assert!(markdown.contains("--ocr-doctor"));
}

#[test]
fn risk_adjusted_confidence_notice_reports_page_average() {
    let mut pages = (1..=4)
        .map(|page| PageAudit {
            page,
            confidence: 0.96,
            text_chars: 1200,
            text_density: 100.0,
            alpha_ratio: 0.80,
            whitespace_ratio: 0.18,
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
        })
        .collect::<Vec<_>>();
    pages.push(PageAudit {
        page: 5,
        confidence: 0.54,
        text_chars: 700,
        text_density: 70.0,
        alpha_ratio: 0.70,
        whitespace_ratio: 0.40,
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
    });
    let audit = DocumentAudit {
        confidence: 0.70,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![5],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: true,
        suspicious_math: true,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages,
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };

    let markdown = prepend_extraction_quality_notice("Body", &audit, &Options::default());

    assert!(markdown.contains("risk-adjusted extraction"));
    assert!(markdown.contains("trust 0.70"));
    assert!(markdown.contains("page average 0.88"));
    assert!(markdown.contains("adjusted for document risk flags"));
    assert!(markdown.contains("low-confidence pages: 1"));
}

#[test]
fn high_confidence_markdown_is_not_modified() {
    let audit = DocumentAudit {
        confidence: 0.96,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: Vec::new(),
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 1,
            confidence: 0.96,
            text_chars: 1200,
            text_density: 100.0,
            alpha_ratio: 0.80,
            whitespace_ratio: 0.18,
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
        }],
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };

    let markdown = "# Title\n\nReliable text.";

    assert_eq!(
        prepend_extraction_quality_notice(markdown, &audit, &Options::default()),
        markdown
    );
}

#[test]
fn layout_review_signals_stay_in_the_audit_not_the_markdown() {
    let audit = DocumentAudit {
        confidence: 0.82,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![7],
        suspicious_encoding: false,
        suspicious_reading_order: true,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages: vec![PageAudit {
            page: 7,
            confidence: 0.82,
            text_chars: 1500,
            text_density: 120.0,
            alpha_ratio: 0.72,
            whitespace_ratio: 0.20,
            suspicious_encoding: false,
            suspicious_reading_order: true,
            suspicious_tables: false,
            suspicious_math: false,
            suspicious_columns: true,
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

    let markdown = prepend_extraction_quality_notice("Body", &audit, &Options::default());

    assert_eq!(markdown, "Body");
}

#[test]
fn ocr_notice_preserves_configured_backend_and_language() {
    let audit = DocumentAudit {
        confidence: 0.52,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![1],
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
        ocr_mode: "auto".to_string(),
        ocr_backend: "tesseract".to_string(),
        ocr_language: Some("por+eng".to_string()),
        ..Options::default()
    };

    let markdown = prepend_extraction_quality_notice("Body", &audit, &options);

    assert!(markdown.contains("--ocr-backend tesseract"));
    assert!(markdown.contains("--ocr-lang por+eng"));
    assert!(markdown.contains("flagged pages"));
    assert!(markdown.contains("--ocr-doctor"));
    assert!(!markdown.contains("--ocr-lang <lang>"));
}

#[test]
fn isolated_low_text_pages_do_not_make_ocr_blocking_when_document_text_is_reliable() {
    let mut pages = Vec::new();
    for page in 1..=12 {
        pages.push(PageAudit {
            page,
            confidence: if matches!(page, 4 | 8) { 0.52 } else { 0.96 },
            text_chars: if matches!(page, 4 | 8) { 0 } else { 1200 },
            text_density: if matches!(page, 4 | 8) { 0.0 } else { 120.0 },
            alpha_ratio: if matches!(page, 4 | 8) { 0.0 } else { 0.88 },
            whitespace_ratio: if matches!(page, 4 | 8) { 1.0 } else { 0.18 },
            suspicious_encoding: false,
            suspicious_reading_order: false,
            suspicious_tables: false,
            suspicious_math: false,
            suspicious_columns: false,
            needs_ocr: matches!(page, 4 | 8),
            spacing: TextSpacingAudit::default(),
            classifier: oximd_core::PageClassifierSignals::default(),
            warnings: Vec::new(),
            recommendations: Vec::new(),
        });
    }
    let audit = DocumentAudit {
        confidence: 0.75,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: vec![4, 8],
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages,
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

    assert!(!has_blocking_ocr_need(&audit));
    assert!(strict_quality_error(Some(&audit), &options).is_none());
    assert!(extraction_quality_notice_signals(&audit).is_empty());
}

#[test]
fn audit_tracks_suspicious_spacing_decisions_without_rewriting_text() {
    let page = vec![record_block(
        0,
        "The process ion failed",
        vec!["The process ion failed"],
        None,
        None,
        0.0,
    )];

    let audit = build_document_audit_records(&[page], &[11.0], None);
    let spacing = &audit.pages[0].spacing;

    assert_eq!(spacing.suspicious_split_count, 1);
    assert!(
        spacing
            .samples
            .iter()
            .any(|sample| sample == "split:'process ion'")
    );
    assert!(audit.pages_requiring_attention.contains(&1));
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_spacing_review")
    );
}

#[test]
fn audit_distinguishes_inline_identifiers_from_fused_prose() {
    let line =
        "Call client.fetchRecords or db_getResult and readStatus() before reading theseWords.";
    let page = vec![record_block(0, line, vec![line], None, None, 0.0)];
    let audit = build_document_audit_records(&[page], &[11.0], None);
    let spacing = &audit.pages[0].spacing;
    assert_eq!(spacing.suspicious_fused_count, 1, "{spacing:?}");
    assert!(spacing.samples.iter().any(|s| s == "fused:'theseWords'"));
}

#[test]
fn audit_tracks_dense_intra_word_pdf_spacing_fragments() {
    let page = vec![record_block(
        0,
        "He beg an h is in tern sh ip and com plete d a techn ical Profession al report.",
        vec!["He beg an h is in tern sh ip and com plete d a techn ical Profession al report."],
        None,
        None,
        0.0,
    )];

    let audit = build_document_audit_records(&[page], &[11.0], None);
    let spacing = &audit.pages[0].spacing;

    assert!(spacing.suspicious_split_count >= 4, "{spacing:?}");
    assert!(spacing.confidence < 0.70, "{spacing:?}");
    assert!(audit.pages_requiring_attention.contains(&1));
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_spacing_review")
    );
}

#[test]
fn audit_ignores_normal_short_word_pairs_in_prose() {
    let page = vec![record_block(
        0,
        "The first step is to run the command and verify that the T type is expected.",
        vec!["The first step is to run the command and verify that the T type is expected."],
        None,
        None,
        0.0,
    )];

    let audit = build_document_audit_records(&[page], &[11.0], None);
    let spacing = &audit.pages[0].spacing;

    assert_eq!(spacing.suspicious_split_count, 0);
    assert_eq!(spacing.suspicious_fused_count, 0);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_spacing_review")
    );
}

#[test]
fn audit_does_not_warn_for_repairable_bare_apostrophe_suffixes() {
    let page = vec![record_block(
        0,
        "If you re ready, don ’ t stop because that s expected and this isn’t broken.",
        vec!["If you re ready, don ’ t stop because that s expected and this isn’t broken."],
        None,
        None,
        0.0,
    )];

    let audit = build_document_audit_records(&[page], &[11.0], None);
    let spacing = &audit.pages[0].spacing;

    assert_eq!(spacing.suspicious_split_count, 0);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_spacing_review")
    );
}

#[test]
fn audit_path_reports_high_confidence_for_simple_pdf() {
    let audit = audit_path(&fixture_path("dummy.pdf"), None, &Options::default(), None)
        .expect("audit path");
    assert!(audit.confidence > 0.70);
    assert!(!audit.ocr_recommended);
    assert!(!audit.suspicious_encoding);
    assert_eq!(audit.pages.len(), 1);
}

#[test]
fn audit_records_flag_encoding_ocr_tables_and_reading_order() {
    let page_one = vec![
        record_block(
            0,
            "Left one",
            vec!["Left one"],
            Some((10.0, 10.0, 90.0, 30.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "Right one",
            vec!["Right one"],
            Some((220.0, 10.0, 300.0, 30.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Left two",
            vec!["Left two"],
            Some((10.0, 60.0, 90.0, 80.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "Right two",
            vec!["Right two"],
            Some((220.0, 60.0, 300.0, 80.0)),
            None,
            0.0,
        ),
    ];
    let page_two = vec![record_block(
        0,
        "A\u{fffd}\u{fffd}\u{fffd}",
        vec!["A\u{fffd}\u{fffd}\u{fffd}", "col1  col2  col3"],
        Some((10.0, 10.0, 320.0, 40.0)),
        Some(vec![vec!["h1", "h2"], vec!["v1", "v2"]]),
        0.85,
    )];
    let page_three: Vec<StructuredBlockRecord> = Vec::new();
    let body_sizes = vec![11.0, 11.0, 11.0];

    let audit = build_document_audit_records(
        &[page_one, page_two, page_three],
        body_sizes.as_slice(),
        None,
    );

    assert!(!audit.suspicious_reading_order);
    assert!(audit.suspicious_encoding);
    assert!(audit.suspicious_tables);
    assert!(audit.ocr_recommended);
    assert!(audit.pages_requiring_attention.contains(&2));
    assert!(audit.pages_requiring_attention.contains(&3));
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_reading_order")
    );
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_encoding")
    );
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_tables")
    );
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_ocr_recommended")
    );
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "needs_ocr")
    );
}

#[test]
fn minority_ocr_pages_do_not_force_document_ocr() {
    let prose_page = vec![record_block(
        0,
        "This is a normal text-heavy page with enough prose to avoid OCR recommendations.",
        vec!["This is a normal text-heavy page with enough prose to avoid OCR recommendations."],
        Some((10.0, 10.0, 320.0, 48.0)),
        None,
        0.0,
    )];
    let empty_page: Vec<StructuredBlockRecord> = Vec::new();
    let audit = build_document_audit_records(
        &[
            prose_page.clone(),
            prose_page.clone(),
            prose_page.clone(),
            empty_page,
        ],
        &[11.0, 11.0, 11.0, 11.0],
        None,
    );
    assert!(!audit.ocr_recommended);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_ocr_recommended")
    );
    assert!(audit.pages.iter().any(|page| page.needs_ocr));
}

#[test]
fn a_clean_document_full_of_tables_is_not_sent_to_ocr() {
    let table = record_block(
        0,
        "Instruction Operands Latency Throughput ADD r,r 1 0.25 ADD r,m 5 0.5 SUB r,r 1 0.25 \
         SUB m,r 6 1 MUL r 3 1 DIV r 26 6 POPCNT r,r 3 1",
        vec![
            "Instruction  Operands  Latency  Throughput",
            "ADD  r,r  1  0.25",
            "POPCNT  r,r  3",
        ],
        Some((72.0, 72.0, 520.0, 300.0)),
        Some(vec![
            vec!["Instruction", "Operands", "Latency", "Throughput"],
            vec!["ADD", "r,r", "1", "0.25"],
            vec!["POPCNT", "r,r", "3", ""],
        ]),
        0.95,
    );
    let pages = vec![vec![table]; 12];
    let audit = build_document_audit_records(&pages, &[11.0; 12], None);

    assert!(audit.pages.iter().all(|page| page.confidence < 0.70));
    assert!(!audit.ocr_recommended, "{:?}", audit.warnings);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "needs_ocr")
    );
    let options = Options {
        ocr_mode: "auto".to_string(),
        ..Options::default()
    };
    assert!(ocr_routing::auto_ocr_page_indexes(&pages, &audit, Vec::new(), &options).is_empty());
}

#[test]
fn broken_words_on_a_quarter_of_the_pages_recommend_ocr() {
    let document = |broken_pages: usize| {
        let mut pages = vec![page_of(BROKEN_WORDS); broken_pages];
        pages.resize(12, page_of(CLEAN_PROSE));
        build_document_audit_records(&pages, &[11.0; 12], None)
    };
    let audit = document(3);
    assert!(audit.ocr_recommended, "{:?}", audit.warnings);
    assert!(
        audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_text_layer_untrusted")
    );
    assert!(!document(2).ocr_recommended);
}

#[test]
fn a_scanned_cover_does_not_keep_the_pages_with_broken_words_from_ocr() {
    let mut pages = vec![Vec::new()];
    pages.extend(vec![page_of(BROKEN_WORDS); 4]);
    pages.resize(12, page_of(&CLEAN_PROSE.repeat(5)));
    let mut signals = vec![oximd_core::PageSignals::default(); 12];
    signals[0].image_count = 1;
    signals[0].image_coverage = 0.95;
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 12], None, &signals);
    let options = Options {
        ocr_mode: "auto".to_string(),
        ..Options::default()
    };

    assert!(audit.ocr_recommended, "{:?}", audit.warnings);
    assert_eq!(
        ocr_routing::auto_ocr_page_indexes(&pages, &audit, Vec::new(), &options),
        [0, 1, 2, 3, 4]
    );
}

#[test]
fn dense_columns_need_review_only_when_the_output_disagrees_with_the_layout() {
    let prose = "Each experiment has a description, a result and a conclusion. ".repeat(5);
    let block = |i, x, y| {
        record_block(
            i,
            &prose,
            vec![prose.as_str()],
            Some((x, y, x + 230.0, y + 110.0)),
            None,
            0.0,
        )
    };
    let mut page = vec![
        block(0, 30.0, 10.0),
        block(1, 30.0, 130.0),
        block(2, 300.0, 10.0),
        block(3, 300.0, 130.0),
    ];
    let check = |page| {
        build_document_audit_records(&[page], &[11.0], None)
            .pages
            .remove(0)
    };
    let aligned = check(page.clone());
    assert!(aligned.suspicious_columns);
    assert!(!aligned.suspicious_reading_order);

    page.swap(1, 2);
    let interleaved = check(page);
    assert!(interleaved.suspicious_reading_order);
    assert!(
        interleaved
            .warnings
            .iter()
            .any(|w| w.code == "reading_order_suspect")
    );
}

#[test]
fn audit_tracks_low_risk_columns_without_reading_order_warning() {
    let page = vec![
        record_block(
            0,
            "Left one",
            vec!["Left one"],
            Some((10.0, 10.0, 90.0, 30.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "Left two",
            vec!["Left two"],
            Some((10.0, 50.0, 90.0, 70.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Right one",
            vec!["Right one"],
            Some((220.0, 12.0, 300.0, 32.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "Right two",
            vec!["Right two"],
            Some((220.0, 52.0, 300.0, 72.0)),
            None,
            0.0,
        ),
    ];

    let audit = build_document_audit_records(&[page], &[11.0], None);
    assert!(audit.pages[0].suspicious_columns);
    assert!(!audit.pages[0].suspicious_reading_order);
    assert!(!audit.suspicious_reading_order);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_reading_order")
    );
}

#[test]
fn audit_keeps_interleaved_multicolumn_fixture_high_confidence_after_reorder() {
    let audit = audit_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        &Options::default(),
        None,
    )
    .expect("audit path");

    assert_eq!(audit.pages.len(), 1);
    assert!(audit.pages[0].suspicious_columns);
    assert!(!audit.pages[0].suspicious_reading_order);
    assert!(!audit.pages[0].suspicious_math);
    assert!(!audit.suspicious_reading_order);
    assert!(!audit.suspicious_math);
    assert!(audit.confidence >= 0.90, "confidence={}", audit.confidence);
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_reading_order")
    );
    assert!(
        !audit
            .warnings
            .iter()
            .any(|warning| warning.code == "document_math_review")
    );
}

#[test]
fn classify_document_routing_detects_book_front_matter() {
    let pages = vec![
        vec![
            multiline_block(
                0,
                vec![("Clean Architecture", 18.0, true)],
                Some((40.0, 40.0, 400.0, 80.0)),
            ),
            record_block(
                1,
                "Copyright 2025 Pearson Education",
                vec!["Copyright 2025 Pearson Education"],
                Some((40.0, 120.0, 400.0, 150.0)),
                None,
                0.0,
            ),
            record_block(
                2,
                "ISBN 978-1-23456-789-0",
                vec!["ISBN 978-1-23456-789-0"],
                Some((40.0, 170.0, 320.0, 200.0)),
                None,
                0.0,
            ),
        ],
        vec![
            multiline_block(
                0,
                vec![("CONTENTS", 16.0, true)],
                Some((40.0, 50.0, 220.0, 80.0)),
            ),
            record_block(
                1,
                "Chapter 1 What Is Design? ........ 1",
                vec!["Chapter 1 What Is Design? ........ 1"],
                Some((40.0, 110.0, 360.0, 140.0)),
                None,
                0.0,
            ),
            record_block(
                2,
                "Chapter 2 A Tale of Two Values ........ 17",
                vec!["Chapter 2 A Tale of Two Values ........ 17"],
                Some((40.0, 150.0, 380.0, 180.0)),
                None,
                0.0,
            ),
        ],
        vec![
            multiline_block(
                0,
                vec![("Chapter 1 What Is Design?", 16.0, true)],
                Some((40.0, 50.0, 380.0, 80.0)),
            ),
            record_block(
                1,
                "This chapter body is intentionally long enough to look like regular prose and give the classifier a real body anchor for the start of the book.",
                vec![
                    "This chapter body is intentionally long enough to look like regular prose and give the classifier a real body anchor for the start of the book.",
                ],
                Some((40.0, 120.0, 500.0, 200.0)),
                None,
                0.0,
            ),
        ],
    ];
    let headings = HeadingRules {
        max_levels: 4,
        size_ratio: 1.15,
        caps_to_headings: true,
    };
    let routing = classify_document_routing_records(&pages, &[11.0, 11.0, 11.0], headings);
    assert_eq!(routing.document_kind, "book");
    assert!(routing.front_matter_likely);
    assert!(routing.aggressive_cleanup);
}

#[test]
fn leaving_out_the_index_on_purpose_does_not_lower_the_audit() {
    let page_of = |lines: Vec<String>| {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let top = 60.0 + 24.0 * index as f64;
                record_block(
                    index,
                    line,
                    vec![line.as_str()],
                    Some((40.0, top, 520.0, top + 14.0)),
                    None,
                    0.0,
                )
            })
            .collect::<Vec<_>>()
    };
    let topics = ["streams", "tables", "fonts", "pages", "lines", "words"];
    let prose = (0..24).map(|page| {
        page_of(vec![
            format!(
                "The chapter on {} opens with a short story about a reader.",
                topics[page % 6]
            ),
            format!(
                "Every part of the reader keeps its own list of {}.",
                topics[(page + 1) % 6]
            ),
        ])
    });
    let index = ["ab", "fg", "st"].map(|letters| {
        page_of(
            letters
                .chars()
                .flat_map(|letter| {
                    (1..=8).map(move |entry| {
                        format!("{letter}{}, {}", "nchor point".repeat(entry), 9 * entry)
                    })
                })
                .collect(),
        )
    });
    let pages: Vec<StructuredPageRecord> = prose.chain(index).collect();
    let compiled = |content_mode: &str| {
        let options = Options {
            content_mode: content_mode.to_string(),
            ..Options::default()
        };
        let outputs =
            compile_extracted_document_outputs_for_request(pages.clone(), &options, false)
                .expect("compiled");
        (outputs.markdown, outputs.audit.expect("audit"))
    };

    let (smart_markdown, smart) = compiled("smart");
    let (llm_markdown, llm) = compiled("llm");

    assert!(
        smart_markdown.contains("anchor point, 9"),
        "{smart_markdown}"
    );
    assert!(!llm_markdown.contains("anchor point, 9"), "{llm_markdown}");
    let codes = |audit: &DocumentAudit| -> Vec<String> {
        audit
            .warnings
            .iter()
            .map(|warning| warning.code.clone())
            .collect()
    };
    let confidences = |audit: &DocumentAudit| -> Vec<f64> {
        audit.pages.iter().map(|page| page.confidence).collect()
    };
    assert_eq!(codes(&llm), codes(&smart));
    assert!(
        llm.pages[24]
            .warnings
            .iter()
            .any(|w| w.code == "navigation_omitted")
    );
    assert_eq!(confidences(&llm), confidences(&smart));
    assert_eq!(llm.confidence, smart.confidence);
}

#[test]
fn a_few_image_only_pages_do_not_mark_a_digital_book_for_ocr() {
    let audit = digital_book_audit(300, &[1, 120, 300]);
    let markdown = prepend_extraction_quality_notice("Body", &audit, &Options::default());
    assert_eq!(markdown, "Body");
}

#[test]
fn a_book_with_many_image_only_pages_still_asks_for_ocr() {
    let image_only = (1..=300).filter(|page| page % 3 == 0).collect::<Vec<_>>();
    let audit = digital_book_audit(300, &image_only);
    let markdown = prepend_extraction_quality_notice("Body", &audit, &Options::default());
    assert!(markdown.contains("OCR-required extraction"));
    assert!(markdown.contains("--ocr auto"));
}

#[test]
fn one_damaged_page_does_not_flag_the_whole_document_encoding() {
    let clean = "Every chapter of this book explains one idea with a short example and a summary.";
    let mut pages = (0..40)
        .map(|index| prose_page(index, clean))
        .collect::<Vec<_>>();
    pages[20] = prose_page(
        20,
        "Corrupted \u{FFFD}\u{FFFD}\u{FFFD} glyph \u{FFFD}\u{FFFD} run \u{FFFD}\u{FFFD}",
    );
    let audit = build_document_audit_records(&pages, &[11.0; 40], None);
    assert!(audit.pages[20].suspicious_encoding);
    assert!(!audit.suspicious_encoding);
}

#[test]
fn widespread_encoding_damage_flags_the_document() {
    let damaged = "Corrupted \u{FFFD}\u{FFFD}\u{FFFD} glyph \u{FFFD}\u{FFFD} run \u{FFFD}\u{FFFD}";
    let pages = (0..10)
        .map(|index| prose_page(index, damaged))
        .collect::<Vec<_>>();
    let audit = build_document_audit_records(&pages, &[11.0; 10], None);
    assert!(audit.suspicious_encoding);
}

#[test]
fn blank_pages_are_not_sent_to_ocr_when_image_signals_are_known() {
    use oximd_core::PageSignals;
    let clean = "Every chapter of this book explains one idea with a short example and a summary.";
    let pages = vec![
        prose_page(0, clean),
        Vec::new(),
        Vec::new(),
        prose_page(3, clean),
    ];
    let images = [
        PageSignals::default(),
        PageSignals::default(),
        PageSignals {
            image_count: 1,
            image_coverage: 0.97,
            ..PageSignals::default()
        },
        PageSignals::default(),
    ];
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 4], None, &images);
    let needs_ocr = audit
        .pages
        .iter()
        .map(|page| page.needs_ocr)
        .collect::<Vec<_>>();
    assert_eq!(needs_ocr, vec![false, false, true, false]);
    assert_eq!(audit.pages[2].classifier.image_coverage, Some(0.97));
}

#[test]
fn a_caption_is_not_a_substitute_for_a_table_image() {
    let signals = [oximd_core::PageSignals {
        image_count: 1,
        images: vec![oximd_core::PlacedImage {
            object: (2, 0),
            bbox: (60.0, 125.0, 230.0, 215.0),
        }],
        ..Default::default()
    }];
    let check = |label, left, top, data: Option<StructuredBlockRecord>| {
        let mut page = prose_page(
            0,
            "The next experiment compares different strategies and their reported costs.",
        );
        page.push(record_block(
            1,
            label,
            vec![label],
            Some((left, top, left + 180.0, top + 11.0)),
            None,
            0.0,
        ));
        page.extend(data);
        build_document_audit_records_with_images(&[page], &[11.0], None, &signals)
    };
    let title = "Tabela 3: Custos por grupo";
    let audit = check(title, 60.0, 110.0, None);
    assert!(audit.has_unread_table());
    assert_eq!(audit.pages_requiring_attention, [1]);
    assert!(!audit.pages[0].needs_ocr, "do not reroute the native page");
    let mut options = oximd_core::Options {
        strict_quality: true,
        ..Default::default()
    };
    assert!(strict_quality_error(Some(&audit), &options).is_some());
    let notice = prepend_extraction_quality_notice("body", &audit, &options);
    assert!(
        notice.contains("--ocr auto") && notice.contains("pages 1") && notice.ends_with("body")
    );
    options.ocr_mode = "auto".into();
    assert!(!prepend_extraction_quality_notice("body", &audit, &options).contains("--ocr auto"));
    assert!(check("Table II. Costs", 60.0, 220.0, None).has_unread_table());
    assert!(!check("Figure 3: Costs", 60.0, 110.0, None).has_unread_table());
    assert!(!check("Table 3 shows costs.", 60.0, 110.0, None).has_unread_table());
    assert!(!check(title, 270.0, 110.0, None).has_unread_table());
    assert!(!check(title, 60.0, 32.0, None).has_unread_table());

    let mut data = record_block(
        2,
        "Team Cost A 15",
        vec!["Team Cost", "A 15"],
        Some((65.0, 130.0, 220.0, 210.0)),
        None,
        0.0,
    );
    assert!(!check(title, 60.0, 110.0, Some(data.clone())).has_unread_table());
    data.semantic_role = Some(oximd_core::FIGURE_TEXT_ROLE.into());
    assert!(check(title, 60.0, 110.0, Some(data.clone())).has_unread_table());
    data.table_grid = Some(vec![
        vec!["Team".into(), "Cost".into()],
        vec!["A".into(), "15".into()],
    ]);
    assert!(!check(title, 60.0, 110.0, Some(data)).has_unread_table());
}

#[test]
fn only_code_on_pages_accepted_from_ocr_requires_symbol_review() {
    use oximd_core::{OCR_CODE_REVIEW, PageSignals};
    let code = vec![monospace_block(
        0,
        vec!["fn main() {", "    report();", "}"],
        None,
    )];
    let scan = PageSignals {
        text_from_ocr: true,
        ..Default::default()
    };
    let result = compile_extracted_document_outputs_for_request_with_outline(
        vec![
            code.clone(),
            code,
            prose_page(
                0,
                "The last page is only prose, with no source code to check.",
            ),
        ],
        vec![PageSignals::default(), scan.clone(), scan],
        Vec::new(),
        &Options {
            ocr_mode: "auto".into(),
            ..Default::default()
        },
        false,
        &[],
        false,
    )
    .unwrap();
    let audit = result.audit.unwrap();
    assert!(audit.has_ocr_code());
    let flagged: Vec<_> = audit
        .pages
        .iter()
        .filter(|p| p.warnings.iter().any(|w| w.code == OCR_CODE_REVIEW))
        .map(|p| p.page)
        .collect();
    assert_eq!(flagged, [2]);
}

#[test]
fn code_read_from_pixels_needs_symbol_review_not_another_ocr_pass() {
    let text =
        "Every chapter contains demonstrations with different possible outcomes and explanations.";
    let pages = vec![prose_page(0, text), prose_page(1, text)];
    let signals = [
        oximd_core::PageSignals::default(),
        oximd_core::PageSignals {
            ocr_listing: true,
            ..Default::default()
        },
    ];
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 2], None, &signals);
    assert!(!audit.ocr_recommended);
    assert_eq!(
        audit.pages_requiring_attention,
        [2],
        "{:?}",
        audit.pages[0].warnings
    );
    assert!(audit.warnings.iter().any(|w| w.code == "ocr_code_review"));
    assert!(
        audit.pages[1]
            .warnings
            .iter()
            .any(|w| w.code == "ocr_code_review" && w.page == Some(2))
    );
    let options = oximd_core::Options {
        strict_quality: true,
        ..Default::default()
    };
    assert!(strict_quality_error(Some(&audit), &options).is_some());
    let markdown = prepend_extraction_quality_notice("body", &audit, &options);
    assert!(markdown.contains("OCR") && markdown.contains("2") && markdown.ends_with("body"));
}

#[test]
fn a_failed_table_search_is_flagged_without_costing_the_page_its_confidence() {
    use oximd_core::PageSignals;
    let clean = "Every chapter of this book explains one idea with a short example and a summary.";
    let pages = vec![prose_page(0, clean)];
    let signals = [PageSignals {
        table_error: Some("index out of bounds".to_string()),
        ..PageSignals::default()
    }];
    let audit = build_document_audit_records_with_images(&pages, &[11.0], None, &signals);
    let page = &audit.pages[0];
    assert!(page.confidence > 0.5);
    assert!(
        page.warnings
            .iter()
            .any(|warning| warning.code == "table_detection_failed")
    );
    assert_eq!(audit.pages_requiring_attention, [1]);
}

#[test]
fn no_text_distinguishes_a_scan_from_an_unreadable_pdf() {
    use oximd_core::{PageClass, PageSignals};
    let scan = PageSignals {
        image_count: 1,
        image_coverage: 1.,
        ..PageSignals::default()
    };
    let unreadable = PageSignals {
        extraction_error: Some("bad stream".into()),
        ..PageSignals::default()
    };
    let output = |signals: Vec<PageSignals>, mode: &str| {
        let mut audit = build_document_audit_records_with_images(
            &vec![Vec::new(); signals.len()],
            &vec![11.; signals.len()],
            None,
            &signals,
        );
        finish_document_audit(&mut audit, &Vec::new(), false, mode);
        let options = Options {
            ocr_mode: mode.into(),
            strict_quality: true,
            ..Options::default()
        };
        assert_eq!((audit.confidence, audit.readiness_score), (0., 0.));
        let md = prepend_extraction_quality_notice("![](cover.jpg)", &audit, &options);
        assert!(!md.contains("confidence"));
        assert!(md.ends_with("![](cover.jpg)"));
        assert!(md.lines().count() <= 3);
        let error = strict_quality_error(Some(&audit), &options).unwrap();
        assert_eq!(error.contains("--ocr auto"), md.contains("--ocr auto"));
        (md, audit)
    };
    let (md, _) = output(vec![scan.clone()], "off");
    assert!(md.contains("--ocr auto"));
    let (md, _) = output(vec![scan.clone()], "auto");
    assert!(!md.contains("--ocr auto"));
    let (md, _) = output(vec![PageSignals::default()], "off");
    assert!(!md.contains("OCR") && !md.contains("--ocr"));
    let (md, audit) = output(
        vec![scan.clone(), unreadable.clone(), unreadable, scan],
        "off",
    );
    assert!(md.contains("2 pages") && !md.contains("--ocr"));
    assert!(!audit.ocr_recommended);
    assert_eq!(
        audit.page_router.unwrap().pages[1].class,
        PageClass::Garbled
    );
}

#[test]
fn a_page_that_failed_to_extract_is_flagged_and_the_rest_keep_their_confidence() {
    use oximd_core::PageSignals;
    let clean = "Every chapter of this book explains one idea with a short example and a summary.";
    let pages = vec![prose_page(0, clean), Vec::new(), prose_page(2, clean)];
    let signals = [
        PageSignals::default(),
        PageSignals {
            extraction_error: Some("page extraction panicked: bad font".to_string()),
            ..PageSignals::default()
        },
        PageSignals::default(),
    ];
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 3], None, &signals);
    let failed = &audit.pages[1];
    assert_eq!(failed.confidence, 0.0);
    assert!(
        failed
            .warnings
            .iter()
            .any(|warning| warning.code == "page_extraction_failed")
    );
    assert!(audit.pages_requiring_attention.contains(&2));
    assert!(audit.pages[0].confidence > 0.75);
    assert!(audit.pages[2].confidence > 0.75);
}

#[test]
fn the_audit_lists_every_line_left_out_and_does_not_count_it_as_lost() {
    let pdf = pdf_with_a_running_head_and_page_numbers(8);
    let coverage = |options: &Options| audit_of_pdf(&pdf, options).text_coverage.unwrap();

    let cleaned = coverage(&Options::default());
    let page_six: Vec<(&str, LeftOutReason)> = cleaned
        .left_out
        .iter()
        .filter(|line| line.page == 6)
        .map(|line| (line.text.as_str(), line.reason))
        .collect();
    assert_eq!(
        page_six,
        [
            ("Stream Processing Notes", LeftOutReason::RepeatedLine),
            ("6", LeftOutReason::PageNumber),
        ]
    );
    assert_eq!(cleaned.left_out.len(), 16);
    assert_eq!(cleaned.recall, 1.0);

    let untouched = coverage(&Options {
        remove_headers_footers: false,
        ..Options::default()
    });
    assert!(
        !untouched
            .left_out
            .iter()
            .any(|line| line.text == "Stream Processing Notes"),
        "{:?}",
        untouched.left_out
    );
}

#[test]
fn a_page_number_right_under_the_last_line_of_the_text_is_listed() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let rooms = ["library", "kitchen", "cellar", "attic", "stable", "garden"];
    let pages: Vec<_> = (0..6)
        .map(|page| {
            let sentence =
                |baseline: f64, words: String| text(Font::Helvetica, 11.0, 72.0, baseline, words);
            let room = rooms[page];
            vec![
                sentence(90.0, format!("Nobody had asked about the {room} before.")),
                sentence(690.0, format!("The {room} was counted twice, first by day")),
                sentence(703.0, "and then by night, by two people who did".into()),
                sentence(716.0, "not know of each other.".into()),
                sentence(729.0, (page + 41).to_string()),
            ]
        })
        .collect();

    let audit = audit_of_pdf(&pdf_of_pages(&pages), &Options::default());

    let listed: Vec<_> = audit
        .text_coverage
        .unwrap()
        .left_out
        .into_iter()
        .map(|line| (line.page, line.text, line.reason))
        .collect();
    let numbers = (0..6).map(|page| {
        let number = (page + 41).to_string();
        (page + 1, number, LeftOutReason::PageNumber)
    });
    assert_eq!(listed, Vec::from_iter(numbers));
}

#[test]
fn a_small_number_apart_from_its_line_is_listed_and_counts_as_lost() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let pdf = pdf_of_pages(&[vec![
        text(
            Font::Helvetica,
            12.0,
            65.0,
            130.0,
            "The area grows as the side does.",
        ),
        text(Font::Helvetica, 6.0, 300.0, 300.0, "23"),
        text(
            Font::Helvetica,
            12.0,
            65.0,
            480.0,
            "Nothing else grows with it.",
        ),
        text(
            Font::Helvetica,
            12.0,
            65.0,
            620.0,
            "The next page has the proof.",
        ),
    ]]);
    for remove_headers_footers in [true, false] {
        let options = Options {
            remove_headers_footers,
            ..Options::default()
        };

        let coverage = audit_of_pdf(&pdf, &options).text_coverage.unwrap();

        let listed: Vec<(&str, LeftOutReason)> = coverage
            .left_out
            .iter()
            .map(|line| (line.text.as_str(), line.reason))
            .collect();
        assert_eq!(listed, [("23", LeftOutReason::DetachedScript)]);
        assert!(coverage.recall < 1.0, "{coverage:?}");
    }
}

#[test]
fn a_title_drawn_in_two_blocks_is_not_listed_as_left_out() {
    let page = vec![
        set_lines(0, &["Slow Rivers and"], 20.0, true, (60.0, 60.0, 380.0)),
        set_lines(1, &["Their Bridges"], 20.0, true, (60.0, 90.0, 340.0)),
        set_lines(2, &RUNNING_TEXT, 11.0, false, (60.0, 200.0, 500.0)),
        set_lines(3, &RUNNING_TEXT, 11.0, false, (60.0, 300.0, 500.0)),
    ];
    let outputs =
        compile_extracted_document_outputs_for_request(vec![page], &Options::default(), false)
            .expect("compiled");
    assert!(
        outputs.markdown.contains("Slow Rivers and Their Bridges"),
        "{}",
        outputs.markdown
    );
    let coverage = outputs.audit.unwrap().text_coverage.unwrap();
    assert_eq!(coverage.left_out, []);
}
