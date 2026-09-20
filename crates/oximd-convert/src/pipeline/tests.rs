use std::path::Path;

use oximd_core::{
    Options, StructuredBlockOut, StructuredBlockRecord, StructuredLineOut, StructuredLineRecord,
    StructuredPageOut, StructuredSpanRecord,
};

use super::*;

fn render_document_markdown_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    insert_page_breaks: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> String {
    render_document_markdown_records_with_flags(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        pdf_outline,
        PageAssembly {
            page_breaks: insert_page_breaks,
            images: &[],
        },
    )
    .0
}

fn build_document_audit_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    coarse_analysis: Option<&PdfAnalysis>,
) -> DocumentAudit {
    build_document_audit_records_with_images(pages, page_body_sizes, coarse_analysis, &[])
}

pub(super) fn extract_native_document_bundle_from_pdf_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    preview_only: bool,
) -> Result<Vec<Vec<StructuredBlockRecord>>, Error> {
    let options = Options {
        preview_only,
        ..Options::default()
    };
    extract_native_document_from_pdf_path(input_pdf, pdf_password, &options)
        .map(|document| document.pages)
}

fn structured_plan_from_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> DocumentPlan {
    structured_plan_from_records_with_flags(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        pdf_outline,
    )
    .0
}

fn finalize_options_for_routing_profile(
    routing: &DocumentRoutingProfileOut,
    content_mode: &str,
) -> FinalizeMarkdownOptions {
    let _ = routing;
    finalize_options_for_routing_profile_scaled(content_mode, false)
}

#[test]
fn native_code_detection_treats_preprocessor_hash_lines_as_code_not_headings() {
    assert_eq!(
        code_line_flags_native("# include \"point.h\"", 0.0),
        (true, true)
    );
    assert_eq!(
        code_line_flags_native("#include <stdlib.h>", 0.0),
        (true, true)
    );
    assert_eq!(
        code_line_flags_native("#!/usr/bin/env sh", 0.0),
        (true, true)
    );
    assert_eq!(
        code_line_flags_native("typedef Uint_32 uint32_t;", 0.0),
        (true, true)
    );
    assert_eq!(code_line_flags_native("void say_hi()", 0.0), (true, true));
    assert_eq!(
        code_line_flags_native("# Architecture", 0.0),
        (false, false)
    );
    assert!(has_structural_code_signal_native("# include \"point.h\""));
    assert!(has_structural_code_signal_native(
        "typedef Uint_32 uint32_t;"
    ));
    assert!(!has_structural_code_signal_native("# Architecture"));
}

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
fn test_semantic_role_propagation_correctly() {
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
    let block_out = super::build_structured_block_output_records(0, &block, &plan_item).unwrap();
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

fn fixture_path(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn benchmark_fixture_path(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn record_block(
    index: usize,
    text: &str,
    raw_lines: Vec<&str>,
    bbox: Option<(f64, f64, f64, f64)>,
    table_grid: Option<Vec<Vec<&str>>>,
    table_score: f64,
) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index,
        text: text.to_string(),
        raw_lines: raw_lines.into_iter().map(str::to_string).collect(),
        line_sizes: vec![11.0],
        lines: vec![StructuredLineRecord {
            text: text.to_string(),
            spans: Vec::new(),
            math_kind: None,
            math_tex: None,
        }],
        bbox,
        table_grid: table_grid.map(|rows| {
            rows.into_iter()
                .map(|row| row.into_iter().map(str::to_string).collect())
                .collect()
        }),
        table_type: None,
        table_score,
        semantic_role: None,
    }
}

#[test]
fn a_numbered_title_on_the_first_line_of_a_paragraph_becomes_a_heading() {
    let page = vec![
        multiline_block(
            0,
            vec![
                (
                    "Earlier prose closes the previous section with a full sentence.",
                    10.0,
                    false,
                ),
                (
                    "It goes on for a second line of ordinary words as well.",
                    10.0,
                    false,
                ),
            ],
            Some((110.0, 400.0, 468.0, 430.0)),
        ),
        multiline_block(
            1,
            vec![
                ("4.2.1 Locking in the Scheduler", 9.7, false),
                (
                    "To guard the run queue, the scheduler offers spin locks",
                    10.0,
                    false,
                ),
                (
                    "and sleeping locks, condition flags, counting gates and",
                    10.0,
                    false,
                ),
                (
                    "wait lists. It hands out each of them in the order they",
                    10.0,
                    false,
                ),
                (
                    "were asked for, one at a time, until the queue is empty.",
                    10.0,
                    false,
                ),
            ],
            Some((110.0, 578.0, 468.0, 653.0)),
        ),
    ];
    let markdown = render_document_markdown_records(&[page], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("### 4.2.1 Locking in the Scheduler\n\nTo guard the run queue"),
        "{markdown}"
    );
}

#[test]
fn a_long_note_below_the_body_text_is_a_footnote() {
    let note_line = "a long remark in small type that keeps going across the page width";
    let page = vec![
        multiline_block(
            0,
            vec![
                (
                    "The service answers each request in the order it arrived.",
                    10.5,
                    false,
                ),
                (
                    "Requests that wait too long are dropped with an error.",
                    10.5,
                    false,
                ),
            ],
            Some((72.0, 60.0, 432.0, 480.0)),
        ),
        multiline_block(
            1,
            vec![
                (
                    "4 There is some doubt about where this rule came from, and",
                    8.0,
                    false,
                ),
                (note_line, 8.0, false),
                (note_line, 8.0, false),
                (note_line, 8.0, false),
                ("and it ends here.", 8.0, false),
            ],
            Some((73.0, 549.0, 430.0, 600.0)),
        ),
    ];
    let markdown = render_document_markdown_records(&[page], &[10.5], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("\n> 4 There is some doubt"), "{markdown}");
}

#[test]
fn a_note_split_into_two_blocks_stays_a_note_below_the_body_text() {
    let page = vec![
        multiline_block(
            0,
            vec![
                (
                    "The service answers each request in the order it arrived.",
                    10.5,
                    false,
                ),
                (
                    "Requests that wait too long are dropped with an error, and",
                    10.5,
                    false,
                ),
            ],
            Some((72.0, 60.0, 432.0, 480.0)),
        ),
        multiline_block(
            1,
            vec![("4 Measured on the staging cluster in Ber-", 8.0, false)],
            Some((73.0, 549.0, 430.0, 557.0)),
        ),
        multiline_block(
            2,
            vec![("lin, 2021. 5 The limit was raised later.", 8.0, false)],
            Some((73.0, 560.0, 430.0, 568.0)),
        ),
    ];
    let markdown = render_document_markdown_records(&[page], &[10.5], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("dropped with an error, and\n"),
        "{markdown}"
    );
    assert!(markdown.contains("> lin, 2021."), "{markdown}");
}

#[test]
fn a_raised_note_mark_links_to_the_note_at_the_foot_of_its_page() {
    let span = |text: &str, size: f64, bbox: (f64, f64, f64, f64)| StructuredSpanRecord {
        text: text.to_string(),
        size,
        bbox: Some(bbox),
        ..Default::default()
    };
    let line = "Each entry has a lifetime1 set by the writer.";
    let mut body = multiline_block(
        0,
        vec![
            (line, 10.5, false),
            (
                "Entries past it are dropped on the next sweep.",
                10.5,
                false,
            ),
        ],
        Some((72.0, 100.0, 432.0, 130.0)),
    );
    body.lines[0].spans = vec![
        span(
            "Each entry has a lifetime",
            10.5,
            (72.0, 100.0, 200.0, 110.5),
        ),
        span("1", 6.0, (200.0, 101.0, 203.0, 107.0)),
        span(" set by the writer.", 10.5, (203.0, 100.0, 300.0, 110.5)),
    ];
    let note = multiline_block(
        1,
        vec![
            ("1 Counted from the last write, not the first.", 8.0, false),
            ("Readers do not extend it.", 8.0, false),
        ],
        Some((72.0, 560.0, 432.0, 580.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![body, note]], &[10.5], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("has a lifetime[^1] set by"), "{markdown}");
    assert!(
        markdown.contains(
            "[^1]: Counted from the last write, not the first. Readers do not extend it."
        ),
        "{markdown}"
    );
}

#[test]
fn a_note_mark_links_when_its_word_is_split_across_spans() {
    let span = |text: &str, size: f64, bbox: (f64, f64, f64, f64)| StructuredSpanRecord {
        text: text.to_string(),
        size,
        bbox: Some(bbox),
        ..Default::default()
    };
    let mut body = multiline_block(
        0,
        vec![
            ("It would require correct synchronization.2", 10.0, false),
            ("The next line goes on.", 10.0, false),
        ],
        Some((80.0, 174.0, 400.0, 200.0)),
    );
    body.lines[0].spans = vec![
        span(
            "It would require correct synchroniza",
            10.0,
            (80.0, 174.5, 330.0, 184.5),
        ),
        span("tion.", 10.0, (330.0, 174.5, 357.0, 184.5)),
        span("2", 6.0, (357.0, 175.2, 359.9, 181.2)),
    ];
    let note = multiline_block(
        1,
        vec![(
            "2 We have no guarantee of the order they run in.",
            8.0,
            false,
        )],
        Some((73.0, 559.0, 430.0, 567.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![body, note]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("correct synchronization.[^2]"),
        "{markdown}"
    );
    assert!(
        markdown.contains("[^2]: We have no guarantee of the order they run in."),
        "{markdown}"
    );
}

#[test]
fn a_note_mark_after_an_italic_title_and_its_full_stop_links() {
    let span =
        |text: &str, size: f64, italic: bool, bbox: (f64, f64, f64, f64)| StructuredSpanRecord {
            text: text.to_string(),
            size,
            italic,
            bbox: Some(bbox),
            ..Default::default()
        };
    let mut body = multiline_block(
        0,
        vec![
            ("all the way back to the Month.5", 10.0, false),
            ("The next line goes on.", 10.0, false),
        ],
        Some((80.0, 174.0, 400.0, 200.0)),
    );
    body.lines[0].spans = vec![
        span(
            "all the way back to the ",
            10.0,
            false,
            (80.0, 174.5, 250.0, 184.5),
        ),
        span("Month", 10.0, true, (250.0, 174.5, 288.2, 184.5)),
        span(".", 10.0, false, (288.2, 174.5, 290.6, 184.5)),
        span("5", 6.0, false, (290.6, 175.5, 293.4, 181.5)),
    ];
    let note = multiline_block(
        1,
        vec![("5 Frederick Brooks, The Mythical Man-Month.", 8.0, false)],
        Some((73.0, 559.0, 430.0, 567.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![body, note]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("*Month*.[^5]"), "{markdown}");
}

#[test]
fn a_note_mark_after_a_closing_curly_quote_links() {
    let span = |text: &str, size: f64, bbox: (f64, f64, f64, f64)| StructuredSpanRecord {
        text: text.to_string(),
        size,
        bbox: Some(bbox),
        ..Default::default()
    };
    let mut body = multiline_block(
        0,
        vec![
            (
                "the development of multiversion programs.\u{201D}4",
                10.0,
                false,
            ),
            ("The next line goes on.", 10.0, false),
        ],
        Some((72.0, 379.0, 400.0, 400.0)),
    );
    body.lines[0].spans = vec![
        span(
            "the development of multiversion programs.",
            10.0,
            (72.0, 379.2, 300.0, 389.7),
        ),
        span("\u{201D}", 10.0, (300.0, 379.2, 304.0, 389.7)),
        span("4", 6.0, (304.0, 380.2, 307.0, 386.2)),
    ];
    let note = multiline_block(
        1,
        vec![(
            "4 There is some question as to the original attribution.",
            8.0,
            false,
        )],
        Some((73.0, 559.0, 430.0, 567.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![body, note]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("[^4]: There is some question"),
        "{markdown}"
    );
}

#[test]
fn numbered_steps_inside_a_paragraph_block_stay_list_items() {
    let block = multiline_block(
        0,
        vec![
            (
                "problem; add any basic blocks that contain such uses, to the",
                10.0,
                false,
            ),
            ("region.", 10.0, false),
            (
                "3. Find any other definitions that also can affect a use found in the",
                10.0,
                false,
            ),
            (
                "previous step and add the blocks containing those definitions.",
                10.0,
                false,
            ),
            (
                "4. Repeat steps 2 and 3 using the definitions discovered in step 3",
                10.0,
                false,
            ),
            ("until convergence.", 10.0, false),
        ],
        Some((72.0, 100.0, 500.0, 180.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![block]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("\n3. Find any other definitions"),
        "{markdown}"
    );
    assert!(markdown.contains("\n4. Repeat steps 2 and 3"), "{markdown}");
}

#[test]
fn a_number_that_wraps_mid_sentence_stays_in_its_paragraph() {
    let block = multiline_block(
        0,
        vec![
            ("The results of the second run appear in Table", 10.0, false),
            (
                "3. They show a clear trend over the whole period.",
                10.0,
                false,
            ),
        ],
        Some((72.0, 100.0, 500.0, 130.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![block]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("appear in Table 3. They show a clear trend"),
        "{markdown}"
    );
}

#[test]
fn a_sentence_that_cites_an_example_is_not_its_caption() {
    let cites = multiline_block(
        0,
        vec![("Example 4-18 shows asciize in use.", 10.0, false)],
        Some((72.0, 100.0, 500.0, 112.0)),
    );
    let caption = multiline_block(
        1,
        vec![(
            "Example 4-18. Two examples using asciize from Example 4-17",
            10.0,
            false,
        )],
        Some((72.0, 120.0, 500.0, 132.0)),
    );
    let markdown = render_document_markdown_records(
        &[vec![cites, caption]],
        &[10.0],
        4,
        1.15,
        true,
        false,
        &[],
    );
    assert!(
        markdown.contains("\nExample 4-18 shows asciize in use.")
            || markdown.starts_with("Example 4-18 shows asciize in use."),
        "{markdown}"
    );
    assert!(
        markdown.contains("*Example 4-18. Two examples using asciize from Example 4-17*"),
        "{markdown}"
    );
}

#[test]
fn a_numbered_step_cut_by_the_page_break_continues_on_the_next_page() {
    let first = multiline_block(
        0,
        vec![
            (
                "The steps of the analysis follow from the definitions given in the",
                10.0,
                false,
            ),
            ("section.", 10.0, false),
            (
                "2. Find any uses of that definition, which is a data flow analysis",
                10.0,
                false,
            ),
        ],
        Some((72.0, 600.0, 500.0, 640.0)),
    );
    let second = multiline_block(
        0,
        vec![(
            "problem; add any basic blocks that contain such uses.",
            10.0,
            false,
        )],
        Some((72.0, 60.0, 500.0, 72.0)),
    );
    let markdown = render_document_markdown_records(
        &[vec![first], vec![second]],
        &[10.0, 10.0],
        4,
        1.15,
        true,
        false,
        &[],
    );
    assert!(
        markdown.contains("2. Find any uses of that definition, which is a data flow analysis problem; add any basic blocks"),
        "{markdown}"
    );
}

#[test]
fn page_furniture_is_not_merged_into_its_neighbour() {
    let tab_piece = |index: usize, text: &str, top: f64| {
        let mut block = record_block(
            index,
            text,
            vec![text],
            Some((396.0, top, 404.0, top + 7.0)),
            None,
            0.0,
        );
        block.line_sizes = vec![6.5];
        block.semantic_role = Some("furniture".to_string());
        block
    };
    let page = vec![
        tab_piece(0, "Cr", 170.0),
        tab_piece(1, "ea", 177.5),
        tab_piece(2, "ting T", 185.0),
    ];

    let assembled = assemble_adjacent_page_fragments(page);

    assert_eq!(assembled.len(), 3, "{assembled:?}");
    assert!(
        assembled
            .iter()
            .all(|block| block.semantic_role.as_deref() == Some("furniture"))
    );
}

fn spans_block(index: usize, parts: &[(&str, f64, bool, f64)], top: f64) -> StructuredBlockRecord {
    let mut x = 120.0;
    let spans: Vec<StructuredSpanRecord> = parts
        .iter()
        .map(|&(text, size, is_math, drop)| {
            let width = text.chars().count() as f64 * size * 0.5;
            let span = StructuredSpanRecord {
                text: text.to_string(),
                size,
                is_math,
                bbox: Some((x, top + drop - size, x + width, top + drop)),
                ..Default::default()
            };
            x += width;
            span
        })
        .collect();
    let text: String = parts.iter().map(|part| part.0).collect();
    let mut block = record_block(
        index,
        &text,
        vec![&text],
        Some((120.0, top - 10.0, x, top)),
        None,
        0.0,
    );
    block.lines[0].spans = spans;
    block
}

#[test]
fn a_short_block_that_is_mostly_math_becomes_display_math() {
    let equation = spans_block(
        0,
        &[
            ("F", 10.0, true, 0.0),
            ("(", 10.0, false, 0.0),
            ("x", 10.0, true, 0.0),
            (") = ", 10.0, false, 0.0),
            ("x", 10.0, true, 0.0),
            ("2", 7.0, false, -4.0),
        ],
        300.0,
    );
    let prose = spans_block(
        1,
        &[
            ("so the value of ", 10.0, false, 0.0),
            ("x", 10.0, true, 0.0),
            (" grows with every step we take here", 10.0, false, 0.0),
        ],
        340.0,
    );
    let annotated = annotate_math_document_records(&[vec![equation, prose]]);
    let line = &annotated[0][0].lines[0];
    assert_eq!(line.math_kind.as_deref(), Some("display"));
    assert_eq!(line.math_tex.as_deref(), Some("F(x)=x^{2}"));
    assert_eq!(annotated[0][1].lines[0].math_kind, None);
}

#[test]
fn an_icon_glyph_beside_a_paragraph_neither_shows_nor_splits_it() {
    let page = vec![
        record_block(
            0,
            "The default branch is main and",
            vec!["The default branch is main and"],
            Some((120.0, 85.0, 535.0, 97.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "\u{f05a}",
            vec!["\u{f05a}"],
            Some((66.0, 90.0, 90.0, 114.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "you may see another name.",
            vec!["you may see another name."],
            Some((120.0, 99.0, 383.0, 111.0)),
            None,
            0.0,
        ),
    ];
    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    assert_eq!(
        markdown.trim(),
        "The default branch is main and you may see another name."
    );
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
fn short_words_of_other_languages_are_not_broken_english_words() {
    for text in [
        "A linguagem de programação com base em tipos de dados permite que o programa use a \
         memória e se encerre sem erro, com variáveis e funções de cada módulo.",
        "El sistema de control con todos los datos en un solo lugar permite que se use de forma \
         segura, y el usuario puede leer el texto en el archivo de salida.",
        "Le monde en développement a besoin de programmes de qualité, et dans le cas présent \
         il faut en particulier que tous les pays en aient les moyens.",
        "Il programma con i dati e le funzioni di un modulo si apre con un comando, ed è per \
         questo che al termine il re dei linguaggi se ne va e te lo lascia.",
        "Das Programm an der Stelle, an der er es beendet, zeigt, wie er die Daten an den \
         Speicher gibt und was er danach an das System schreibt.",
    ] {
        let audit = build_document_audit_records(&vec![page_of(text); 12], &[11.0; 12], None);
        let spacing = &audit.pages[0].spacing;

        assert_eq!(spacing.suspicious_split_count, 0, "{:?}", spacing.samples);
        assert!(!audit.ocr_recommended, "{text}");
    }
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

fn multiline_block(
    index: usize,
    raw_lines: Vec<(&str, f64, bool)>,
    bbox: Option<(f64, f64, f64, f64)>,
) -> StructuredBlockRecord {
    let text = raw_lines
        .iter()
        .map(|(line, _, _)| *line)
        .collect::<Vec<_>>()
        .join("\n");
    StructuredBlockRecord {
        index,
        text,
        raw_lines: raw_lines
            .iter()
            .map(|(line, _, _)| (*line).to_string())
            .collect(),
        line_sizes: raw_lines.iter().map(|(_, size, _)| *size).collect(),
        lines: raw_lines
            .into_iter()
            .map(|(line, size, bold)| StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size,
                    bold,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        bbox,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

fn monospace_block(
    index: usize,
    raw_lines: Vec<&str>,
    bbox: Option<(f64, f64, f64, f64)>,
) -> StructuredBlockRecord {
    let text = raw_lines.join("\n");
    StructuredBlockRecord {
        index,
        text,
        raw_lines: raw_lines.iter().map(|line| (*line).to_string()).collect(),
        line_sizes: vec![10.0; raw_lines.len()],
        lines: raw_lines
            .into_iter()
            .map(|line| StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: true,
                    is_math: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        bbox,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

fn classify_test_block_native(
    text: &str,
    raw_lines: &[String],
    line_sizes: &[f64],
    body_size: f64,
    heading_size_ratio: f64,
    page_index: usize,
) -> BlockSemanticsNative {
    classify_block_native(BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table: false,
        page_body_size: body_size,
        profile_body_size: body_size,
        profile_heading_sizes: &[18.0, 14.0],
        heading_size_ratio,
        caps_to_headings: true,
        page_index,
    })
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
    let temp_dir = native_temp_dir_impl("oximd_service_test").expect("temp dir");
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
fn normalize_spaces_collapses_unicode_whitespace_without_regex() {
    assert_eq!(normalize_spaces(" \tA\u{00A0}\nB\u{2003} C  "), "A B C");
}

#[test]
fn normalize_spaces_repairs_common_c1_book_punctuation() {
    assert_eq!(
        normalize_spaces("I\u{0090}ll quote \u{008d}architecture\u{008e}\u{0084}carefully"),
        "I'll quote \"architecture\" - carefully"
    );
}

#[test]
fn normalize_spaces_does_not_apply_corpus_specific_portuguese_repairs() {
    assert_eq!(
        normalize_spaces("por to do o apoio for am essenciais em momentos difíce is"),
        "por to do o apoio for am essenciais em momentos difíce is"
    );
    assert_eq!(
        normalize_spaces("Nem to do grafo admite um méto do no can to superior."),
        "Nem to do grafo admite um méto do no can to superior."
    );
    assert_eq!(
        normalize_spaces("Uma árvore 𝑇 é acíclica conexa, is to 𝑇 é, sem ciclos."),
        "Uma árvore 𝑇 é acíclica conexa, is to 𝑇 é, sem ciclos."
    );
    assert_eq!(
        normalize_spaces("Is to ocorre após uma divisão."),
        "Is to ocorre após uma divisão."
    );
    assert_eq!(
        normalize_spaces("what teams do is keep to do lists"),
        "what teams do is keep to do lists"
    );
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

#[test]
fn render_document_markdown_records_normalizes_curly_quote_prose_from_realistic_blocks() {
    let page = vec![
        record_block(
            0,
            "unsigned long  nr_active  Number of pages in the zone ’ s active list.",
            vec!["unsigned long  nr_active  Number of pages in the zone ’ s active list."],
            Some((132.0, 403.25, 466.66, 440.74)),
            Some(vec![
                vec![
                    "unsigned long",
                    "nr_active",
                    "Number of pages in the zone ’ s active list.",
                ],
                vec![
                    "unsigned long",
                    "nr_inactive",
                    "Number of pages in the zone ’ s inactive list.",
                ],
            ]),
            0.82,
        ),
        multiline_block(
            1,
            vec![(
                "Zone ’ s priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section “ Low On Memory Reclaiming ” in Chapter 17).",
                11.0,
                false,
            )],
            Some((228.0, 150.0, 497.0, 178.0)),
        ),
        multiline_block(
            2,
            vec![(
                "section “ The Buddy System Algorithmlater” in this chapter).",
                11.0,
                false,
            )],
            Some((228.0, 200.0, 497.0, 220.0)),
        ),
    ];

    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    let markdown = finalize_markdown_output(&markdown, true, 45);
    assert!(
        markdown.contains("Number of pages in the zone's active list."),
        "{markdown}"
    );
    assert!(markdown.contains("Zone's priority ranging"), "{markdown}");
    assert!(
        markdown.contains("\"Low On Memory Reclaiming\""),
        "{markdown}"
    );
}

#[test]
fn structured_plan_marks_captions_and_footnotes_as_distinct_blocks() {
    let page = vec![
        multiline_block(
            0,
            vec![(
                "Figure 2. The ingestion pipeline preserves page order.",
                10.5,
                false,
            )],
            None,
        ),
        multiline_block(
            1,
            vec![(
                "The main text continues here with enough words to stay a normal paragraph.",
                11.0,
                false,
            )],
            None,
        ),
        multiline_block(
            2,
            vec![("1 This footnote explains a source constraint.", 8.5, false)],
            None,
        ),
    ];
    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[11.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Caption);
    assert_eq!(plan[0][1].kind, BlockKind::Paragraph);
    assert_eq!(plan[0][2].kind, BlockKind::Footnote);

    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("*Figure 2. The ingestion pipeline preserves page order.*"));
    assert!(markdown.contains("> 1 This footnote explains a source constraint."));
    assert!(!markdown.contains("## Figure 2."));
}

#[test]
fn structured_plan_marks_code_blocks_and_renders_language_fence() {
    let body = "This section explains how the document interleaves prose and code examples so the structured pipeline must preserve both semantic kinds without flattening the code listing into paragraph text. "
        .repeat(2);
    let page = vec![
        record_block(
            0,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 72.0, 522.0, 156.0)),
            None,
            0.0,
        ),
        monospace_block(
            1,
            vec![
                "package main",
                "import \"fmt\"",
                "func main() {",
                "    fmt.Println(\"hi\")",
                "}",
            ],
            Some((92.0, 180.0, 420.0, 272.0)),
        ),
    ];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[11.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Paragraph);
    assert_eq!(plan[0][1].kind, BlockKind::Code);

    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("```go"),
        "expected explicit go fence for structured code block: {markdown}"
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

fn page_of(text: &str) -> Vec<StructuredBlockRecord> {
    vec![record_block(
        0,
        text,
        vec![text],
        Some((10.0, 10.0, 320.0, 48.0)),
        None,
        0.0,
    )]
}

const CLEAN_PROSE: &str = "This is a normal text-heavy page with enough prose to avoid OCR recommendations, and every \
     word of it is spelled in one piece.";
const BROKEN_WORDS: &str =
    "He beg an h is in tern sh ip and com plete d a techn ical Profession al report.";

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
fn date_line_is_not_headingish() {
    assert!(!looks_headingish_line_normalized_native("Mar 10, 2026"));
    assert!(!looks_headingish_line_normalized_native("2026-03-10"));
}

#[test]
fn a_sentence_wrapping_into_a_lowercase_line_is_not_a_heading() {
    let page = vec![multiline_block(
        0,
        vec![
            (
                "When this call runs, the pool reuses the instance and puts",
                13.0,
                true,
            ),
            (
                "it back for the next caller, so no new instance is created.",
                11.0,
                false,
            ),
        ],
        Some((72.0, 70.0, 522.0, 110.0)),
    )];
    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[11.0], 4, 1.15, true, &[]);
    assert_ne!(plan[0][0].kind, BlockKind::Heading, "{plan:?}");
}

#[test]
fn render_document_promotes_leading_heading_line_with_paragraph_tail() {
    let page = vec![multiline_block(
        0,
        vec![
            ("FORWARD", 16.8, true),
            (
                "We are delighted that you have decided to join us in learning the system design interviews.",
                12.0,
                false,
            ),
            (
                "System design interview questions are the most difficult to tackle among all the technical interviews.",
                12.0,
                false,
            ),
        ],
        Some((72.0, 70.0, 522.0, 180.0)),
    )];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[12.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading);
    assert!(plan[0][0].heading_level.is_some());
    assert_eq!(plan[0][0].heading_text.as_deref(), Some("FORWARD"));
    assert_eq!(plan[0][0].heading_line_count, 1);

    let markdown = render_document_markdown_records(&[page], &[12.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.starts_with("# FORWARD\n\nWe are delighted")
            || markdown.starts_with("## FORWARD\n\nWe are delighted")
    );
    assert!(markdown.contains("System design interview questions are the most difficult"));
}

#[test]
fn render_document_promotes_multiline_chapter_heading_with_paragraph_tail() {
    let page = vec![multiline_block(
        0,
        vec![
            ("CHAPTER 1: SCALE FROM ZERO TO MILLIONS OF", 16.8, true),
            ("USERS", 16.8, true),
            (
                "Designing a system that supports millions of users is challenging, and it is a journey that requires continuous refinement.",
                12.0,
                false,
            ),
        ],
        Some((72.0, 70.0, 522.0, 180.0)),
    )];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[12.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading);
    assert_eq!(
        plan[0][0].heading_text.as_deref(),
        Some("CHAPTER 1: SCALE FROM ZERO TO MILLIONS OF USERS")
    );
    assert_eq!(plan[0][0].heading_line_count, 2);

    let markdown = render_document_markdown_records(&[page], &[12.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("# CHAPTER 1: SCALE FROM ZERO TO MILLIONS OF USERS")
            || markdown.contains("## CHAPTER 1: SCALE FROM ZERO TO MILLIONS OF USERS")
    );
    assert!(markdown.contains("Designing a system that supports millions of users is challenging"));
}

#[test]
fn isolated_definition_page_does_not_trip_toc_suppression_without_toc_anchors() {
    let page = vec![
        record_block(
            0,
            "Wait queue hash table array.",
            vec!["Wait queue hash table array."],
            Some((72.0, 72.0, 260.0, 92.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "Current watermark.",
            vec!["Current watermark."],
            Some((72.0, 96.0, 220.0, 114.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Low watermark.",
            vec!["Low watermark."],
            Some((72.0, 118.0, 220.0, 136.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "Temporary zone priority.",
            vec!["Temporary zone priority."],
            Some((72.0, 140.0, 250.0, 158.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "Minimum watermark.",
            vec!["Minimum watermark."],
            Some((72.0, 162.0, 228.0, 180.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "Hash table order.",
            vec!["Hash table order."],
            Some((72.0, 184.0, 220.0, 202.0)),
            None,
            0.0,
        ),
        record_block(
            6,
            "Identifies the blocks of free page frames in the zone (see the",
            vec!["Identifies the blocks of free page frames in the zone (see the"],
            Some((228.0, 332.0, 498.0, 350.0)),
            None,
            0.0,
        ),
        multiline_block(
            7,
            vec![(
                "page frames (see the section \"The Per-CPU Page Frame Cache\" later in this chapter). Spin lock protecting the descriptor.",
                11.0,
                false,
            )],
            Some((228.0, 354.0, 498.0, 390.0)),
        ),
        multiline_block(
            8,
            vec![(
                "Power-of-2 order of the size of the wait queue hash table array.",
                11.0,
                false,
            )],
            Some((228.0, 394.0, 498.0, 414.0)),
        ),
        multiline_block(
            9,
            vec![(
                "Low watermark for page frame reclaiming; also used by the zone allocator as a threshold value.",
                11.0,
                false,
            )],
            Some((228.0, 418.0, 498.0, 440.0)),
        ),
    ];

    let semantics: Vec<BlockSemanticsNative> = page
        .iter()
        .map(|block| {
            classify_test_block_native(
                block.text.as_str(),
                block.raw_lines.as_slice(),
                block.line_sizes.as_slice(),
                11.0,
                1.15,
                0,
            )
        })
        .collect();
    let page_context = page_document_context_native(0, &page, semantics.as_slice());
    assert!(
        !page_context.probable_toc,
        "definition-like isolated page should not become TOC"
    );

    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    let markdown = finalize_markdown_output(&markdown, true, 45);
    assert!(
        markdown.contains("Identifies the blocks of free page frames in the zone"),
        "{markdown}"
    );
    assert!(
        markdown.contains(
            "page frames (see the section \"The Per-CPU Page Frame Cache\" later in this chapter)."
        ),
        "{markdown}"
    );
}

#[test]
fn table_adjacent_caption_and_footnote_are_typed_before_rendering() {
    let page = vec![
        record_block(
            0,
            "Table 1. Latency Results",
            vec!["Table 1. Latency Results"],
            Some((72.0, 70.0, 360.0, 88.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "Model Latency",
            vec!["Model Latency"],
            Some((72.0, 94.0, 360.0, 150.0)),
            Some(vec![vec!["Model", "Latency"], vec!["A", "10 ms"]]),
            0.95,
        ),
        record_block(
            2,
            "Source: benchmark run",
            vec!["Source: benchmark run"],
            Some((72.0, 156.0, 360.0, 174.0)),
            None,
            0.0,
        ),
    ];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[12.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Caption);
    assert_eq!(plan[0][1].kind, BlockKind::Table);
    assert_eq!(plan[0][2].kind, BlockKind::Footnote);

    let markdown = render_document_markdown_records(&[page], &[12.0], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("*Table 1. Latency Results*"));
    assert!(markdown.contains("| Model | Latency |"));
    assert!(
        markdown.contains("> Source: benchmark run"),
        "markdown={markdown}"
    );
}

#[test]
fn build_document_outline_collects_heading_blocks() {
    let outline = build_document_outline_from_structured_pages(&[StructuredPageOut {
        page: 1,
        body_size: 11.0,
        text: "Chapter 1\nLatency".to_string(),
        blocks: vec![
            StructuredBlockOut {
                id: "p1-b1".to_string(),
                page: 1,
                block: 1,
                kind: BlockKind::Heading,
                text: "Chapter 1".to_string(),
                lines: vec![StructuredLineOut {
                    text: "Chapter 1".to_string(),
                    spans: Vec::new(),
                    math_kind: None,
                    math_tex: None,
                }],
                heading_level: Some(1),
                heading_line_count: 1,
                bbox: Some(vec![10.0, 20.0, 200.0, 40.0]),
                table: None,
                section_path: Some(vec!["Chapter 1".to_string()]),
                section_title: Some("Chapter 1".to_string()),
                section_level: Some(1),
                semantic_role: None,
                heading_source: None,
                region: Some("body".to_string()),
            },
            StructuredBlockOut {
                id: "p1-b2".to_string(),
                page: 1,
                block: 2,
                kind: BlockKind::Paragraph,
                text: "Latency".to_string(),
                lines: Vec::new(),
                heading_level: None,
                heading_line_count: 0,
                bbox: None,
                table: None,
                section_path: Some(vec!["Chapter 1".to_string()]),
                section_title: Some("Chapter 1".to_string()),
                section_level: Some(1),
                semantic_role: None,
                heading_source: None,
                region: Some("body".to_string()),
            },
        ],
    }]);

    assert_eq!(outline.len(), 1);
    assert_eq!(outline[0].id, "p1-b1");
    assert_eq!(outline[0].title, "Chapter 1");
    assert_eq!(outline[0].heading_level, 1);
    assert_eq!(outline[0].page, 1);
    assert_eq!(outline[0].block, 1);
    assert_eq!(outline[0].bbox, Some(vec![10.0, 20.0, 200.0, 40.0]));
}

#[test]
fn normalize_document_heading_levels_compresses_gaps() {
    let mut semantics = vec![
        vec![BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(2),
            heading_text: Some("Chapter 1".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
        vec![BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(4),
            heading_text: Some("Background".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
        vec![BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(3),
            heading_text: Some("Details".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
    ];
    let page_contexts = vec![PageDocumentContextNative::default(); 3];

    normalize_document_heading_levels_native(semantics.as_mut_slice(), page_contexts.as_slice());

    assert_eq!(semantics[0][0].heading_level, Some(1));
    assert_eq!(semantics[1][0].heading_level, Some(2));
    assert_eq!(semantics[2][0].heading_level, Some(2));
}

#[test]
fn normalize_document_heading_levels_ignores_toc_pages() {
    let mut semantics = vec![
        vec![BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(5),
            heading_text: Some("Contents".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
        vec![BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(3),
            heading_text: Some("Chapter 1".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
    ];
    let page_contexts = vec![
        PageDocumentContextNative {
            probable_toc: true,
            ..PageDocumentContextNative::default()
        },
        PageDocumentContextNative::default(),
    ];

    normalize_document_heading_levels_native(semantics.as_mut_slice(), page_contexts.as_slice());

    assert_eq!(semantics[0][0].heading_level, Some(5));
    assert_eq!(semantics[1][0].heading_level, Some(1));
}

#[test]
fn structured_plan_promotes_explicit_numbered_heading_without_size_signal() {
    let body = "This section explains how the service pipeline keeps layout, semantics, and markdown rendering aligned even when the heading uses the same body font size as surrounding prose. "
        .repeat(3);
    let page = vec![
        multiline_block(
            0,
            vec![("1. Overview", 12.0, false)],
            Some((72.0, 70.0, 300.0, 94.0)),
        ),
        record_block(
            1,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 110.0, 522.0, 220.0)),
            None,
            0.0,
        ),
    ];

    let semantics = classify_test_block_native(
        page[0].text.as_str(),
        page[0].raw_lines.as_slice(),
        page[0].line_sizes.as_slice(),
        12.0,
        1.15,
        0,
    );
    assert_eq!(semantics.kind, BlockKind::Heading);
    assert_eq!(semantics.heading_text.as_deref(), Some("1. Overview"));

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[12.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading);
    assert_eq!(plan[0][0].heading_text.as_deref(), Some("1. Overview"));
    assert_eq!(plan[0][0].heading_level, Some(1));

    let markdown = render_document_markdown_records(&[page], &[12.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("## 1. Overview") || markdown.contains("# 1. Overview"),
        "markdown={markdown}"
    );
}

#[test]
fn classify_block_native_does_not_promote_roman_page_label_to_heading() {
    let semantics =
        classify_test_block_native("xxxi", &[String::from("xxxi")], &[16.0], 11.0, 1.15, 2);
    assert_eq!(semantics.kind, BlockKind::Paragraph);
}

#[test]
fn classify_block_native_does_not_promote_codeish_fragment_to_heading() {
    let semantics =
        classify_test_block_native("open()", &[String::from("open()")], &[12.0], 11.0, 1.08, 8);
    assert_eq!(semantics.kind, BlockKind::Paragraph);
}

#[test]
fn single_word_section_headings_survive_on_a_dense_first_page() {
    let body = "Large language models read converted documents as plain text, so every lost heading makes the structure harder to follow. ".repeat(3);
    let page = vec![
        multiline_block(
            0,
            vec![("Abstract", 14.0, true)],
            Some((72.0, 90.0, 300.0, 108.0)),
        ),
        record_block(
            1,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 112.0, 522.0, 220.0)),
            None,
            0.0,
        ),
        multiline_block(
            2,
            vec![("Introduction", 14.0, true)],
            Some((72.0, 240.0, 300.0, 258.0)),
        ),
        record_block(
            3,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 262.0, 522.0, 370.0)),
            None,
            0.0,
        ),
    ];
    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[11.0], 4, 1.15, true, &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading, "{plan:?}");
    assert_eq!(plan[0][2].kind, BlockKind::Heading, "{plan:?}");
}

#[test]
fn structured_plan_promotes_repeated_heading_style_across_pages() {
    let body = "This chapter body is intentionally long so the page is treated as regular content rather than front matter, and it gives the heading pass enough prose context to distinguish real sections from decorative fragments. "
        .repeat(3);
    let page_one = vec![
        multiline_block(
            0,
            vec![("FOUNDATIONS", 13.2, true)],
            Some((72.0, 70.0, 320.0, 94.0)),
        ),
        record_block(
            1,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 110.0, 522.0, 220.0)),
            None,
            0.0,
        ),
    ];
    let page_two = vec![
        multiline_block(
            0,
            vec![("OPERATIONS", 13.2, true)],
            Some((72.0, 70.0, 320.0, 94.0)),
        ),
        record_block(
            1,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 110.0, 522.0, 220.0)),
            None,
            0.0,
        ),
    ];
    let page_three = vec![
        multiline_block(
            0,
            vec![("Implementation Details", 13.2, true)],
            Some((72.0, 70.0, 360.0, 94.0)),
        ),
        record_block(
            1,
            body.as_str(),
            vec![body.as_str()],
            Some((72.0, 110.0, 522.0, 220.0)),
            None,
            0.0,
        ),
    ];

    let semantics_before = classify_test_block_native(
        page_three[0].text.as_str(),
        page_three[0].raw_lines.as_slice(),
        page_three[0].line_sizes.as_slice(),
        12.0,
        1.15,
        2,
    );
    assert_eq!(semantics_before.kind, BlockKind::Paragraph);

    let pages = vec![page_one.clone(), page_two.clone(), page_three.clone()];
    let plan = structured_plan_from_records(&pages, &[12.0, 12.0, 12.0], 4, 1.15, true, &[]);
    assert_eq!(plan[2][0].kind, BlockKind::Heading);
    assert_eq!(
        plan[2][0].heading_text.as_deref(),
        Some("Implementation Details")
    );
    assert_eq!(plan[2][0].heading_line_count, 1);

    let markdown =
        render_document_markdown_records(&pages, &[12.0, 12.0, 12.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("## Implementation Details")
            || markdown.contains("# Implementation Details"),
        "markdown={markdown}"
    );
}

#[test]
fn adjacent_fragment_assembly_merges_heading_fragments_before_classification() {
    let mut left = record_block(
        0,
        "Table",
        vec!["Table"],
        Some((24.0, 20.0, 120.0, 40.0)),
        None,
        0.0,
    );
    left.line_sizes = vec![18.0];
    let mut right = record_block(
        1,
        "o f Contents",
        vec!["o f Contents"],
        Some((24.0, 42.0, 170.0, 62.0)),
        None,
        0.0,
    );
    right.line_sizes = vec![18.0];
    let trailing = record_block(
        2,
        "Preface body paragraph starts here.",
        vec!["Preface body paragraph starts here."],
        Some((24.0, 90.0, 320.0, 110.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right, trailing]);
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].raw_lines, vec!["Table of Contents"]);

    let semantics = classify_test_block_native(
        page[0].text.as_str(),
        page[0].raw_lines.as_slice(),
        page[0].line_sizes.as_slice(),
        11.0,
        1.15,
        0,
    );
    assert_eq!(semantics.kind, BlockKind::Heading);
    assert_eq!(semantics.heading_line_count, 1);
}

#[test]
fn adjacent_fragment_assembly_does_not_merge_across_columns() {
    let mut left = record_block(
        0,
        "Table",
        vec!["Table"],
        Some((24.0, 20.0, 120.0, 40.0)),
        None,
        0.0,
    );
    left.line_sizes = vec![18.0];
    let mut right = record_block(
        1,
        "Contents",
        vec!["Contents"],
        Some((220.0, 42.0, 320.0, 62.0)),
        None,
        0.0,
    );
    right.line_sizes = vec![18.0];

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].text, "Table");
    assert_eq!(page[1].text, "Contents");
}

#[test]
fn adjacent_fragment_assembly_merges_strong_prose_continuations() {
    let left = record_block(
        0,
        "This paragraph continues",
        vec!["This paragraph continues"],
        Some((24.0, 20.0, 220.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "into the next block without a new section marker.",
        vec!["into the next block without a new section marker."],
        Some((24.0, 40.0, 320.0, 58.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);

    let semantics = classify_test_block_native(
        page[0].text.as_str(),
        page[0].raw_lines.as_slice(),
        page[0].line_sizes.as_slice(),
        11.0,
        1.15,
        1,
    );
    assert_eq!(semantics.kind, BlockKind::Paragraph);
}

#[test]
fn adjacent_fragment_assembly_keeps_a_hyphenated_continuation_line() {
    let left = record_block(
        0,
        "Memory node (see the earlier section \"Non-Uniform Mem-",
        vec!["Memory node (see the earlier section \"Non-Uniform Mem-"],
        Some((24.0, 20.0, 320.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "ory Access (NUMA)\").",
        vec!["ory Access (NUMA)\")."],
        Some((24.0, 41.0, 180.0, 59.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec![
            "Memory node (see the earlier section \"Non-Uniform Mem-",
            "ory Access (NUMA)\").",
        ]
    );
}

#[test]
fn adjacent_fragment_assembly_keeps_a_hyphen_before_a_numeric_suffix() {
    let left = record_block(
        0,
        "Power-of-",
        vec!["Power-of-"],
        Some((24.0, 20.0, 120.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "2 order pages remain reserved.",
        vec!["2 order pages remain reserved."],
        Some((24.0, 41.0, 240.0, 59.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec!["Power-of-", "2 order pages remain reserved."]
    );
}

#[test]
fn adjacent_fragment_assembly_keeps_an_open_clause_continuation_line() {
    let left = record_block(
        0,
        "See the section \"The Buddy System Algorithm\"",
        vec!["See the section \"The Buddy System Algorithm\""],
        Some((24.0, 20.0, 280.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "later in this chapter).",
        vec!["later in this chapter)."],
        Some((24.0, 42.0, 180.0, 60.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec![
            "See the section \"The Buddy System Algorithm\"",
            "later in this chapter).",
        ]
    );
}

#[test]
fn adjacent_fragment_assembly_preserves_math_annotations_on_merged_blocks() {
    let mut left = record_block(
        0,
        "Let E =",
        vec!["Let E ="],
        Some((24.0, 20.0, 120.0, 38.0)),
        None,
        0.0,
    );
    left.lines[0].math_kind = Some("inline".to_string());
    left.lines[0].math_tex = Some("Let E =".to_string());

    let mut right = record_block(
        1,
        "mc^2 in the derivation.",
        vec!["mc^2 in the derivation."],
        Some((24.0, 41.0, 220.0, 59.0)),
        None,
        0.0,
    );
    right.lines[0].math_kind = Some("inline".to_string());
    right.lines[0].math_tex = Some("mc^2 in the derivation.".to_string());

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    let tex: Vec<_> = page[0]
        .lines
        .iter()
        .map(|line| (line.math_kind.as_deref(), line.math_tex.as_deref()))
        .collect();
    assert_eq!(
        tex,
        vec![
            (Some("inline"), Some("Let E =")),
            (Some("inline"), Some("mc^2 in the derivation.")),
        ]
    );
}

#[test]
fn adjacent_fragment_assembly_merges_code_continuations_for_fenced_rendering() {
    let left = monospace_block(
        0,
        vec!["file, err := os.OpenFile(path,"],
        Some((24.0, 20.0, 220.0, 38.0)),
    );
    let right = monospace_block(1, vec!["O_RDONLY, 0644)"], Some((40.0, 40.0, 210.0, 58.0)));

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec!["file, err := os.OpenFile(path,", "O_RDONLY, 0644)"]
    );

    let markdown = render_document_markdown_records(&[page], &[10.0], 4, 1.15, true, false, &[]);
    let finalized = finalize_markdown_output(&markdown, false, 40);
    assert!(
        finalized.contains("```")
            && finalized.contains("os.OpenFile(path,")
            && finalized.contains("O_RDONLY, 0644)"),
        "markdown={finalized}"
    );
}

#[test]
fn adjacent_fragment_assembly_keeps_monospace_spaced_prose_separate() {
    let left = monospace_block(
        0,
        vec!["I n tr o du c tio n"],
        Some((24.0, 20.0, 220.0, 38.0)),
    );
    let right = monospace_block(
        1,
        vec!["T h is is p r o s e"],
        Some((24.0, 40.0, 220.0, 58.0)),
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 2);

    let markdown = render_document_markdown_records(&[page], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        !markdown.contains("```"),
        "monospace prose must not be merged into a fake code fence: {markdown}"
    );
}

#[test]
fn two_column_plan_handles_middle_full_width_separator() {
    let layout = vec![
        (0, 20.0, 10.0, 320.0, 28.0),
        (1, 20.0, 40.0, 120.0, 58.0),
        (2, 210.0, 42.0, 310.0, 60.0),
        (3, 20.0, 70.0, 120.0, 88.0),
        (4, 210.0, 72.0, 310.0, 90.0),
        (5, 20.0, 102.0, 320.0, 120.0),
        (6, 20.0, 132.0, 120.0, 150.0),
        (7, 210.0, 134.0, 310.0, 152.0),
        (8, 20.0, 162.0, 120.0, 180.0),
        (9, 210.0, 164.0, 310.0, 182.0),
    ];

    let plan = build_two_column_plan(layout.as_slice()).expect("two-column plan");
    assert!(plan.reordered);
    assert_eq!(plan.band_count, 2);
    assert_eq!(plan.ordered_indices, vec![0, 1, 3, 2, 4, 5, 6, 8, 7, 9]);
}

#[test]
fn two_column_plan_reorders_interleaved_fixture_geometry() {
    let layout = vec![
        (0, 54.0, 612.0, 242.099899, 621.0),
        (1, 54.0, 642.0, 247.049896, 651.0),
        (2, 54.0, 672.0, 232.199905, 681.0),
        (3, 54.0, 718.0, 414.799927, 754.0),
        (4, 340.0, 612.0, 538.000488, 621.0),
        (5, 340.0, 672.0, 528.100464, 681.0),
        (6, 340.0, 642.0, 547.900513, 651.0),
        (7, 54.0, 562.0, 423.60025, 574.0),
        (8, 54.0, 457.0, 237.149902, 466.0),
        (9, 54.0, 487.0, 242.099899, 496.0),
        (10, 54.0, 517.0, 232.199905, 526.0),
        (11, 340.0, 457.0, 533.050476, 466.0),
        (12, 340.0, 487.0, 542.9505, 496.0),
        (13, 340.0, 517.0, 528.100464, 526.0),
        (14, 54.0, 64.0, 340.0, 74.0),
    ];

    let plan = build_two_column_plan(layout.as_slice()).expect("two-column plan");
    assert!(plan.reordered);
    assert_eq!(
        plan.ordered_indices,
        vec![14, 8, 9, 10, 11, 12, 13, 7, 0, 1, 2, 4, 6, 5, 3]
    );
}

#[test]
fn reading_order_handles_wide_column_layout_without_dropping_blocks() {
    let page = vec![
        record_block(
            0,
            "C3",
            vec!["C3"],
            Some((310.0, 10.0, 380.0, 24.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "C1",
            vec!["C1"],
            Some((10.0, 10.0, 80.0, 24.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "C2",
            vec!["C2"],
            Some((160.0, 10.0, 230.0, 24.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "C2b",
            vec!["C2b"],
            Some((160.0, 34.0, 230.0, 48.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "C1b",
            vec!["C1b"],
            Some((10.0, 34.0, 80.0, 48.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "C3b",
            vec!["C3b"],
            Some((310.0, 34.0, 380.0, 48.0)),
            None,
            0.0,
        ),
    ];
    let layout: Vec<(usize, f64, f64, f64, f64)> = page
        .iter()
        .filter_map(|block| {
            block
                .bbox
                .map(|bbox| (block.index, bbox.0, bbox.1, bbox.2, bbox.3))
        })
        .collect();
    assert!(layout_supports_xycut_reorder(layout.as_slice()));

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();
    assert_eq!(texts, vec!["C1", "C1b", "C2", "C2b", "C3", "C3b"]);
}

type PlacedText = (&'static str, (f64, f64, f64, f64));

fn reading_order_of(blocks: &[PlacedText]) -> Vec<String> {
    let page = blocks
        .iter()
        .enumerate()
        .map(|(index, &(text, bbox))| record_block(index, text, vec![text], Some(bbox), None, 0.0))
        .collect();
    reorder_structured_page_for_reading(page)
        .into_iter()
        .map(|block| block.text)
        .collect()
}

#[test]
fn three_columns_under_a_title_and_around_a_wide_caption_are_read_in_order() {
    let order = reading_order_of(&[
        ("Title", (40.0, 40.0, 560.0, 60.0)),
        ("A1", (40.0, 80.0, 200.0, 300.0)),
        ("C1", (400.0, 79.0, 560.0, 200.0)),
        ("B1", (220.0, 80.0, 380.0, 250.0)),
        ("C2", (400.0, 210.0, 560.0, 300.0)),
        ("B2", (220.0, 260.0, 380.0, 300.0)),
        ("A2", (40.0, 310.0, 200.0, 700.0)),
        ("Wide caption", (220.0, 310.0, 560.0, 330.0)),
        ("C3", (400.0, 340.0, 560.0, 700.0)),
        ("B3", (220.0, 340.0, 380.0, 700.0)),
    ]);
    assert_eq!(
        order,
        [
            "Title",
            "A1",
            "A2",
            "B1",
            "B2",
            "C1",
            "C2",
            "Wide caption",
            "B3",
            "C3"
        ]
    );
}

#[test]
fn small_cells_side_by_side_in_one_of_two_columns_are_read_row_by_row() {
    let order = reading_order_of(&[
        ("A1", (40.0, 80.0, 270.0, 300.0)),
        ("B1", (330.0, 80.0, 560.0, 200.0)),
        ("Name", (340.0, 220.0, 410.0, 232.0)),
        ("Value", (470.0, 220.0, 540.0, 232.0)),
        ("size", (340.0, 240.0, 410.0, 252.0)),
        ("four", (470.0, 240.0, 540.0, 252.0)),
        ("A2", (40.0, 310.0, 270.0, 700.0)),
        ("B2", (330.0, 270.0, 560.0, 700.0)),
    ]);
    assert_eq!(
        order,
        ["A1", "A2", "B1", "Name", "Value", "size", "four", "B2"]
    );
}

#[test]
fn columns_that_keep_narrowing_do_not_nest_without_end() {
    let blocks: Vec<(usize, f64, f64, f64, f64)> = (0..5_000)
        .map(|index| {
            let x = 1e300 * 0.8_f64.powi((index as i32 - 1).max(0));
            (index, x, 0.0, x, 10.0)
        })
        .collect();
    let plan = build_two_column_plan(&blocks);
    assert_eq!(plan.unwrap().ordered_indices.len(), blocks.len());
}

#[test]
fn reading_order_sorts_single_column_visual_blocks() {
    let page = vec![
        record_block(
            0,
            "url, bytes.NewBuffer(data))",
            vec!["url, bytes.NewBuffer(data))"],
            Some((77.0, 87.0, 361.7, 102.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "req, _:= http.NewRequest(\"POST\",",
            vec!["req, _:= http.NewRequest(\"POST\","],
            Some((77.0, 69.8, 350.0, 84.8)),
            None,
            0.0,
        ),
        record_block(
            2,
            "resp, _:= client.Do(req)",
            vec!["resp, _:= client.Do(req)"],
            Some((77.0, 294.0, 282.2, 309.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "req.AddCookie(&cookie)",
            vec!["req.AddCookie(&cookie)"],
            Some((77.0, 225.0, 289.7, 240.0)),
            None,
            0.0,
        ),
        record_block(
            8,
            "Value: \"cookievalue\"}",
            vec!["Value: \"cookievalue\"}"],
            Some((77.0, 190.5, 329.4, 205.5)),
            None,
            0.0,
        ),
        record_block(
            9,
            "req.Header.Set(\"Content-Type\", \"application/json\")",
            vec!["req.Header.Set(\"Content-Type\", \"application/json\")"],
            Some((77.0, 121.5, 409.0, 153.8)),
            None,
            0.0,
        ),
        record_block(
            10,
            "client:= &http.Client{Timeout: time.Second * 10}",
            vec!["client:= &http.Client{Timeout: time.Second * 10}"],
            Some((77.0, 259.5, 435.9, 274.5)),
            None,
            0.0,
        ),
        record_block(
            4,
            "}",
            vec!["}"],
            Some((77.0, 414.8, 84.2, 429.8)),
            None,
            0.0,
        ),
        record_block(
            5,
            "fmt.Printf(\"%s\\n\", body)",
            vec!["fmt.Printf(\"%s\\n\", body)"],
            Some((77.0, 397.5, 280.7, 412.5)),
            None,
            0.0,
        ),
        record_block(
            6,
            "body, _:= ioutil.ReadAll(resp.Body)",
            vec!["body, _:= ioutil.ReadAll(resp.Body)"],
            Some((77.0, 328.5, 357.2, 343.5)),
            None,
            0.0,
        ),
        record_block(
            7,
            "cookie:= http.Cookie{Name: \"cookiename\",",
            vec!["cookie:= http.Cookie{Name: \"cookiename\","],
            Some((77.0, 173.3, 401.7, 188.3)),
            None,
            0.0,
        ),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "req, _:= http.NewRequest(\"POST\",",
            "url, bytes.NewBuffer(data))",
            "req.Header.Set(\"Content-Type\", \"application/json\")",
            "cookie:= http.Cookie{Name: \"cookiename\",",
            "Value: \"cookievalue\"}",
            "req.AddCookie(&cookie)",
            "client:= &http.Client{Timeout: time.Second * 10}",
            "resp, _:= client.Do(req)",
            "body, _:= ioutil.ReadAll(resp.Body)",
            "fmt.Printf(\"%s\\n\", body)",
            "}",
        ]
    );
}

#[test]
fn reading_order_keeps_paragraph_columns_under_centered_title() {
    let block =
        |index, text: &str, bbox| record_block(index, text, vec![text], Some(bbox), None, 0.0);
    let page = vec![
        block(0, "Centered paper title", (106.0, 60.0, 506.0, 80.0)),
        block(1, "Left paragraph one.", (54.0, 100.0, 290.0, 200.0)),
        block(2, "Right paragraph one.", (322.0, 100.0, 558.0, 180.0)),
        block(3, "Right paragraph two.", (322.0, 190.0, 558.0, 300.0)),
        block(4, "Left paragraph two.", (54.0, 210.0, 290.0, 300.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "Centered paper title",
            "Left paragraph one.",
            "Left paragraph two.",
            "Right paragraph one.",
            "Right paragraph two.",
        ]
    );
}

#[test]
fn a_title_set_flush_right_above_two_columns_is_read_first() {
    let block =
        |index, text: &str, bbox| record_block(index, text, vec![text], Some(bbox), None, 0.0);
    let page = vec![
        block(0, "Index", (385.0, 69.0, 432.0, 94.0)),
        block(1, "accessibility, 59", (72.0, 211.0, 128.0, 222.0)),
        block(2, "accountability, 61", (72.0, 233.0, 136.0, 244.0)),
        block(3, "achievability, 60", (72.0, 255.0, 130.0, 266.0)),
        block(4, "Ambulance pattern, 312", (259.0, 211.0, 346.0, 222.0)),
        block(5, "analyzability, 62", (259.0, 233.0, 318.0, 244.0)),
        block(6, "Apache Camel, 186", (259.0, 255.0, 329.0, 266.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "Index",
            "accessibility, 59",
            "accountability, 61",
            "achievability, 60",
            "Ambulance pattern, 312",
            "analyzability, 62",
            "Apache Camel, 186",
        ]
    );
}

#[test]
fn a_page_number_that_closes_an_index_entry_is_not_furniture() {
    let texts = [
        "specification, architectural, 43",
        "functional, 32, 49, 62, 75, 108,",
        "110",
        "interface, 75",
    ];
    let page: Vec<StructuredBlockRecord> = texts
        .iter()
        .enumerate()
        .map(|(row, text)| {
            let top = 211.0 + 10.8 * row as f64;
            record_block(
                row,
                text,
                vec![text],
                Some((72.0, top, 230.0, top + 9.0)),
                None,
                0.0,
            )
        })
        .collect();
    let (semantics, _) = super::structured_output::classify_pages(
        &[page],
        &[9.0],
        6,
        1.2,
        false,
        super::structured_output::MaterializedRoles::Apply,
    );
    let kinds: Vec<BlockKind> = semantics[0].iter().map(|block| block.kind).collect();
    assert_eq!(kinds, vec![BlockKind::Paragraph; 4]);
}

#[test]
fn the_letter_heading_an_index_group_stays_apart_from_its_first_entry() {
    let texts = [
        "byte counter, incrementing, 177",
        "byte order of architecture, 30",
        "conversion, 238",
        "C",
        "C compilers, 19",
        "free, 20",
        "variable data types and, 58",
        "call instruction, 287",
        "null bytes from, 290",
        "callback, 315",
    ];
    let page: Vec<StructuredBlockRecord> = texts
        .iter()
        .enumerate()
        .map(|(row, text)| {
            let top = 111.0 + 11.5 * row as f64;
            record_block(
                row,
                text,
                vec![text],
                Some((175.0, top, 300.0, top + 9.0)),
                None,
                0.0,
            )
        })
        .collect();
    let assembled = assemble_adjacent_page_fragments(page);
    let texts: Vec<&str> = assembled.iter().map(|block| block.text.as_str()).collect();
    assert!(texts.contains(&"C"), "{texts:?}");
    assert!(texts.contains(&"C compilers, 19"), "{texts:?}");
}

#[test]
fn entries_of_an_index_page_are_not_fused_into_one_line() {
    let entries = [
        "accessibility, 59",
        "accidental architecture anti-pattern, 133",
        "accidental complexity, 354",
        "accountability, 61",
        "achievability, 60",
        "ACID transactions, 132",
        "adaptability, 62",
        "administrators (network), 129",
        "ADR-tools, 285",
    ];
    let page: Vec<StructuredBlockRecord> = entries
        .iter()
        .enumerate()
        .map(|(row, text)| {
            let top = 211.0 + 10.8 * row as f64;
            record_block(
                row,
                text,
                vec![text],
                Some((72.0, top, 230.0, top + 9.0)),
                None,
                0.0,
            )
        })
        .collect();

    let assembled = assemble_adjacent_page_fragments(page);
    let texts: Vec<&str> = assembled.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(texts, entries);
}

#[test]
fn reorder_keeps_top_to_bottom_order_on_a_full_letter_page() {
    let block =
        |index, text: &str, bbox| record_block(index, text, vec![text], Some(bbox), None, 0.0);
    let page = vec![
        block(0, "First paragraph.", (72.0, 60.0, 540.0, 120.0)),
        block(1, "Second paragraph.", (72.0, 240.0, 540.0, 300.0)),
        block(2, "Third paragraph.", (72.0, 480.0, 540.0, 540.0)),
        block(3, "Fourth paragraph.", (72.0, 690.0, 540.0, 750.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "First paragraph.",
            "Second paragraph.",
            "Third paragraph.",
            "Fourth paragraph.",
        ]
    );
}

#[test]
fn reading_order_sorts_single_column_with_table_block() {
    let page = vec![
        record_block(
            0,
            "package main",
            vec!["package main"],
            Some((77.0, 565.0, 158.0, 580.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "Chapter 1.1: Open /Close",
            vec!["Chapter 1.1: Open /Close"],
            Some((77.0, 90.0, 392.0, 120.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Flag Description\nO_RDONLY Open the file read-only.",
            vec!["Flag Description", "O_RDONLY Open the file read-only."],
            Some((79.0, 250.0, 441.0, 428.0)),
            Some(vec![
                vec!["Flag", "Description"],
                vec!["O_RDONLY", "Open the file read-only."],
            ]),
            0.63,
        ),
        record_block(
            3,
            "There are two main options for opening files.",
            vec!["There are two main options for opening files."],
            Some((77.0, 146.0, 529.0, 161.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "The example below demonstrates os.OpenFile.",
            vec!["The example below demonstrates os.OpenFile."],
            Some((77.0, 447.0, 528.0, 462.0)),
            None,
            0.0,
        ),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "Chapter 1.1: Open /Close",
            "There are two main options for opening files.",
            "Flag Description\nO_RDONLY Open the file read-only.",
            "The example below demonstrates os.OpenFile.",
            "package main",
        ]
    );
}

#[test]
fn a_sidebar_beside_a_taller_column_keeps_its_place_before_it() {
    let lines =
        |word: &str| -> Vec<String> { (0..6).map(|n| format!("{word} line {n}")).collect() };
    let block = |index: usize, word: &str, bbox: (f64, f64, f64, f64)| {
        let raw = lines(word);
        let raw: Vec<&str> = raw.iter().map(String::as_str).collect();
        record_block(index, &raw.join("\n"), raw, Some(bbox), None, 0.0)
    };
    let page = vec![
        record_block(
            0,
            "Title",
            vec!["Title"],
            Some((57.0, 53.0, 149.0, 70.0)),
            None,
            0.0,
        ),
        block(1, "sidebar", (80.0, 128.0, 151.0, 431.0)),
        block(2, "main", (182.0, 96.0, 342.0, 231.0)),
        block(3, "more", (182.0, 236.0, 342.0, 427.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);

    let firsts: Vec<&str> = reordered
        .iter()
        .map(|block| block.raw_lines[0].as_str())
        .collect();
    assert_eq!(
        firsts,
        vec!["Title", "sidebar line 0", "main line 0", "more line 0"]
    );
}

#[test]
fn compile_extracted_outputs_preserves_single_column_visual_reading_order() {
    let page = vec![
        record_block(
            0,
            "url, bytes.NewBuffer(data))",
            vec!["url, bytes.NewBuffer(data))"],
            Some((77.0, 87.0, 361.7, 102.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "req, _:= http.NewRequest(\"POST\",",
            vec!["req, _:= http.NewRequest(\"POST\","],
            Some((77.0, 69.8, 350.0, 84.8)),
            None,
            0.0,
        ),
        record_block(
            2,
            "resp, _:= client.Do(req)",
            vec!["resp, _:= client.Do(req)"],
            Some((77.0, 294.0, 282.2, 309.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "req.AddCookie(&cookie)",
            vec!["req.AddCookie(&cookie)"],
            Some((77.0, 225.0, 289.7, 240.0)),
            None,
            0.0,
        ),
    ];
    let extracted = vec![page];
    let outputs =
        compile_extracted_document_outputs_for_request(extracted, &Options::default(), false)
            .expect("compile outputs");

    let req_pos = outputs
        .markdown
        .find("req, _:= http.NewRequest")
        .unwrap_or_else(|| panic!("request line\n{}", outputs.markdown));
    let url_pos = outputs
        .markdown
        .find("url, bytes.NewBuffer(data))")
        .unwrap_or_else(|| panic!("url continuation\n{}", outputs.markdown));
    let add_cookie_pos = outputs
        .markdown
        .find("req.AddCookie")
        .or_else(|| outputs.markdown.find("req. AddCookie"))
        .unwrap_or_else(|| panic!("cookie line\n{}", outputs.markdown));
    let resp_pos = outputs
        .markdown
        .find("resp, _:= client")
        .unwrap_or_else(|| panic!("resp line\n{}", outputs.markdown));

    assert!(req_pos < url_pos, "{}", outputs.markdown);
    assert!(url_pos < add_cookie_pos, "{}", outputs.markdown);
    assert!(add_cookie_pos < resp_pos, "{}", outputs.markdown);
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

mod tables;

#[test]
fn read_path_reorders_interleaved_multicolumn_fixture() {
    let request = ReadRequest {
        input_pdf: benchmark_fixture_path("multi-column-interleaved.pdf"),
        pdf_password: None,
        options: Options::default(),
    };
    let text = read_path(&request).expect("read path");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    let right_a = text.find("RIGHT_A").expect("RIGHT_A");
    let right_b = text.find("RIGHT_B").expect("RIGHT_B");
    let right_c = text.find("RIGHT_C").expect("RIGHT_C");
    let middle_break = text.find("MIDDLE_BREAK").expect("MIDDLE_BREAK");
    let left_d = text.find("LEFT_D").expect("LEFT_D");
    let left_e = text.find("LEFT_E").expect("LEFT_E");
    let left_f = text.find("LEFT_F").expect("LEFT_F");
    let right_d = text.find("RIGHT_D").expect("RIGHT_D");
    let right_e = text.find("RIGHT_E").expect("RIGHT_E");
    let right_f = text.find("RIGHT_F").expect("RIGHT_F");
    let outro = text.find("OUTRO_MARKER").expect("OUTRO_MARKER");

    assert!(left_a < left_b && left_b < left_c);
    assert!(left_c < right_a && right_a < right_b && right_b < right_c);
    assert!(right_c < middle_break);
    assert!(middle_break < left_d && left_d < left_e && left_e < left_f);
    assert!(left_f < right_d && right_d < right_e && right_e < right_f);
    assert!(right_f < outro);
}

#[test]
fn native_bundle_reorders_interleaved_multicolumn_fixture() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let text = pages[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn prepared_records_keep_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let text = prepared.transformed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn compiled_markdown_keeps_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let outputs =
        compile_prepared_document_outputs(prepared, &Options::default(), false, &[], false, None)
            .expect("compiled");
    let text = outputs.markdown;

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn pre_render_processors_keep_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let processed = apply_structured_pre_render_processors(
        prepared.transformed.as_slice(),
        should_preserve_book_context_for_content_mode(Options::default().content_mode.as_str()),
    );
    let text = processed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn post_pre_render_reorder_is_idempotent_for_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let processed = apply_structured_pre_render_processors(
        prepared.transformed.as_slice(),
        should_preserve_book_context_for_content_mode(Options::default().content_mode.as_str()),
    );
    let processed = reorder_structured_document_for_reading(processed);
    let text = processed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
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
fn classify_document_routing_detects_bookish_front_matter() {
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
    let routing = classify_document_routing_records(&pages, &[11.0, 11.0, 11.0], 4, 1.15, true);
    assert_eq!(routing.document_kind, "book");
    assert!(routing.front_matter_likely);
    assert!(routing.aggressive_cleanup);
}

#[test]
fn pre_render_processor_removes_toc_from_structured_pages() {
    let pages = vec![
        vec![record_block(
            0,
            "Clean Architecture",
            vec!["Clean Architecture"],
            Some((40.0, 40.0, 400.0, 80.0)),
            None,
            0.0,
        )],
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
                "This chapter body is real prose and must remain in the structured document for chunks and Markdown.",
                vec![
                    "This chapter body is real prose and must remain in the structured document for chunks and Markdown.",
                ],
                Some((40.0, 120.0, 500.0, 200.0)),
                None,
                0.0,
            ),
        ],
    ];
    let processed = apply_structured_pre_render_processors(&pages, false);
    let text = processed
        .iter()
        .flatten()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(!text.contains("A Tale of Two Values"));
    assert!(text.contains("This chapter body is real prose"));
}

#[test]
fn an_introduction_that_walks_through_the_chapters_is_not_contents() {
    let paragraphs = [
        "How to Use This Book",
        "Chapter 1 explains how to install the tools, how to write a first program and how to run it.",
        "In Chapter 16, we walk through models of concurrent programming and see how they differ.",
        "Chapter 18 is a reference on patterns, which are powerful ways of expressing ideas.",
        "In Chapter 20, we complete a project and build a small multithreaded web server.",
    ];
    let page = paragraphs
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let top = 60.0 + 60.0 * index as f64;
            record_block(
                index,
                text,
                vec![*text],
                Some((40.0, top, 520.0, top + 40.0)),
                None,
                0.0,
            )
        })
        .collect::<Vec<_>>();
    let pages = vec![page.clone(), page];
    let processed = apply_structured_pre_render_processors(&pages, false);

    for kept in &processed {
        let texts: Vec<&str> = kept.iter().map(|block| block.text.as_str()).collect();
        assert_eq!(texts, paragraphs);
    }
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
    assert_eq!(confidences(&llm), confidences(&smart));
    assert_eq!(llm.confidence, smart.confidence);
}

#[test]
fn a_dropped_contents_page_keeps_later_pages_at_their_numbers() {
    let entries = [
        "1 Getting Started ........ 1",
        "2 Values and Types ........ 9",
        "3 Control Flow ........ 21",
        "4 Functions ........ 34",
        "5 Modules ........ 47",
        "6 Testing ........ 58",
    ];
    let mut contents = vec![multiline_block(
        0,
        vec![("Contents", 16.0, true)],
        Some((40.0, 40.0, 220.0, 70.0)),
    )];
    for (index, entry) in entries.iter().enumerate() {
        let top = 90.0 + 30.0 * index as f64;
        contents.push(record_block(
            index + 1,
            entry,
            vec![*entry],
            Some((40.0, top, 420.0, top + 20.0)),
            None,
            0.0,
        ));
    }
    let chapter = |title: &str| {
        vec![
            multiline_block(
                0,
                vec![(title, 16.0, true)],
                Some((40.0, 50.0, 380.0, 80.0)),
            ),
            record_block(
                1,
                "This chapter opens with ordinary prose that is long enough to read as a body paragraph.",
                vec![
                    "This chapter opens with ordinary prose that is long enough to read as a body paragraph.",
                ],
                Some((40.0, 120.0, 500.0, 200.0)),
                None,
                0.0,
            ),
        ]
    };
    let pages = vec![
        contents,
        chapter("1 Getting Started"),
        chapter("2 Values and Types"),
    ];
    let processed = apply_structured_pre_render_processors(&pages, false);

    assert_eq!(processed.len(), pages.len());
    assert!(processed[0].is_empty(), "{:?}", processed[0]);
    assert_eq!(processed[1][0].text, "1 Getting Started");
    assert_eq!(processed[2][0].text, "2 Values and Types");
}

#[test]
fn lpi_like_prose_fragment_is_not_classified_as_heading() {
    let text = "80386 was the primary goal of the Linux kernel developers-";
    let semantics =
        classify_test_block_native(text, &[String::from(text)], &[11.0], 11.0, 1.15, 50);
    assert_ne!(semantics.kind, BlockKind::Heading, "{semantics:?}");
}

#[test]
fn numbered_gnu_project_heading_kept_with_numbering_source() {
    let text = "1.2.1 The GNU Project";
    let semantics =
        classify_test_block_native(text, &[String::from(text)], &[14.0], 11.0, 1.15, 49);
    assert_eq!(semantics.kind, BlockKind::Heading);
    assert_eq!(semantics.heading_level, Some(3));
    assert_eq!(semantics.heading_source, Some("numbering"));
}

#[test]
fn smart_pre_render_preserves_book_front_matter_before_body_start() {
    let pages = vec![
        vec![
            multiline_block(
                0,
                vec![("Architecture Patterns with Python", 24.0, true)],
                Some((40.0, 40.0, 500.0, 90.0)),
            ),
            record_block(
                1,
                "Harry Percival",
                vec!["Harry Percival"],
                Some((40.0, 110.0, 260.0, 135.0)),
                None,
                0.0,
            ),
        ],
        vec![record_block(
            0,
            "About the book As Python projects grow, developers need architectural patterns and reliable boundaries.",
            vec![
                "About the book As Python projects grow, developers need architectural patterns and reliable boundaries.",
            ],
            Some((40.0, 70.0, 520.0, 160.0)),
            None,
            0.0,
        )],
        vec![
            record_block(
                0,
                "Item Description",
                vec!["Item Description"],
                Some((40.0, 70.0, 240.0, 95.0)),
                Some(vec![vec!["Item", "Description"]]),
                1.0,
            ),
            record_block(
                1,
                "Chapter 1 What Is Design? real body prose begins here and should remain after the context.",
                vec![
                    "Chapter 1 What Is Design? real body prose begins here and should remain after the context.",
                ],
                Some((40.0, 130.0, 520.0, 190.0)),
                None,
                0.0,
            ),
        ],
    ];
    let processed = apply_structured_pre_render_processors(
        &pages,
        should_preserve_book_context_for_content_mode("smart"),
    );
    let text = processed
        .iter()
        .flatten()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(text.contains("Architecture Patterns with Python"), "{text}");
    assert!(text.contains("Harry Percival"), "{text}");
    assert!(text.contains("About the book"), "{text}");
    assert!(text.contains("real body prose begins here"), "{text}");
}

#[test]
fn ai_structure_content_modes_control_book_front_matter_cleanup() {
    let routing = DocumentRoutingProfileOut {
        document_kind: "book".to_string(),
        front_matter_likely: true,
        back_matter_likely: false,
        multi_column: false,
        table_heavy: false,
        code_heavy: false,
        aggressive_cleanup: true,
    };

    let llm_options = finalize_options_for_routing_profile(&routing, "llm");
    assert!(llm_options.compact_for_ai);

    let preserve_options = finalize_options_for_routing_profile(&routing, "preserve");
    assert!(!preserve_options.compact_for_ai);

    let smart_options = finalize_options_for_routing_profile(&routing, "smart");
    assert!(smart_options.compact_for_ai);
}

#[test]
fn ai_structure_long_list_items_are_not_demoted_to_paragraphs() {
    for text in [
        "\u{2022} Solve compatibility problems between libraries produced by different compilers.",
        "- Preserve the meaning of each instruction without repeating the page decorations.",
    ] {
        let lines = vec![text.to_string()];
        let semantics = classify_test_block_native(text, &lines, &[12.0], 12.0, 1.15, 2);
        assert_eq!(semantics.kind, BlockKind::List, "{text}");
    }
}

#[test]
fn pre_render_processor_does_not_convert_shareholding_table_to_toc_list() {
    let grid = vec![
        vec!["i) Category-wise", "", "", "", "", "", "", "", "", ""],
        vec!["B. Public Shareholding", "", "", "", "", "", "", "", "", ""],
        vec![
            "Sub-total (B)(1)",
            "101843",
            "9205",
            "111048",
            "0.70",
            "39292",
            "9205",
            "48497",
            "0.30",
            "-0.40",
        ],
        vec!["2. Non-Institutions", "", "", "", "", "", "", "", "", ""],
        vec![
            "i) Indian",
            "1035843",
            "14920",
            "1050763",
            "6.61",
            "618387",
            "14920",
            "633307",
            "3.99",
            "-2.62",
        ],
        vec![
            "Total Public Shareholding",
            "7998259",
            "975561",
            "8973820",
            "56.49",
            "8009919",
            "963901",
            "8973820",
            "56.49",
            "-",
        ],
    ];
    let text = grid
        .iter()
        .map(|row| row.join("  "))
        .collect::<Vec<_>>()
        .join("\n");
    let mut pages = vec![vec![record_block(
        0,
        text.as_str(),
        text.lines().collect(),
        None,
        Some(grid),
        0.9,
    )]];

    normalize_remaining_toc_records(pages.as_mut_slice());

    assert!(pages[0][0].table_grid.is_some());
    assert!(pages[0][0].text.contains("Total Public Shareholding"));
}

#[test]
fn structural_start_selector_preserves_clean_opening() {
    let pages = vec![vec![
        record_block(
            0,
            "Introduction",
            vec!["Introduction"],
            Some((40.0, 40.0, 220.0, 70.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "This clean document begins with useful prose immediately, so the structural selector must not trim away its opening section.",
            vec![
                "This clean document begins with useful prose immediately, so the structural selector must not trim away its opening section.",
            ],
            Some((40.0, 90.0, 540.0, 160.0)),
            None,
            0.0,
        ),
    ]];
    let processed = apply_structured_pre_render_processors(&pages, false);
    let text = processed
        .iter()
        .flatten()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(text.starts_with("Introduction"));
    assert!(text.contains("useful prose immediately"));
}

#[test]
fn pre_render_processor_drops_leading_pure_toc_pages() {
    let pages = vec![
        vec![
            record_block(
                0,
                "Contents",
                vec!["Contents"],
                Some((40.0, 40.0, 200.0, 70.0)),
                None,
                0.0,
            ),
            multiline_block(
                1,
                vec![
                    (
                        "5 Cross-Site Scripting Prevention Cheat Sheet... 39",
                        11.0,
                        false,
                    ),
                    ("6 Cryptographic Storage Cheat Sheet... 47", 11.0, false),
                    ("7 DOM based XSS Prevention Cheat Sheet... 54", 11.0, false),
                    ("8 Forgot Password Cheat Sheet... 65", 11.0, false),
                ],
                Some((40.0, 90.0, 540.0, 240.0)),
            ),
        ],
        vec![
            record_block(
                0,
                "1. Authentication",
                vec!["1. Authentication"],
                Some((40.0, 40.0, 320.0, 70.0)),
                None,
                0.0,
            ),
            record_block(
                1,
                "Authentication guidance starts the useful body of this cheat sheet collection and should be the first emitted content.",
                vec![
                    "Authentication guidance starts the useful body of this cheat sheet collection and should be the first emitted content.",
                ],
                Some((40.0, 90.0, 540.0, 160.0)),
                None,
                0.0,
            ),
        ],
    ];
    let processed = apply_structured_pre_render_processors(&pages, false);
    let text = processed
        .iter()
        .flatten()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(text.starts_with("1. Authentication"));
    assert!(text.contains("useful body"));
    assert!(!text.contains("Contents"));
    assert!(!text.contains("Cross-Site Scripting Prevention"));
}

#[test]
fn compact_positioned_table_blocks_do_not_promote_two_column_prose() {
    let page = vec![
        record_block(
            0,
            "Goal",
            vec!["Goal"],
            Some((50.0, 40.0, 130.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "This paragraph explains the purpose of the document in ordinary prose.",
            vec!["This paragraph explains the purpose of the document in ordinary prose."],
            Some((220.0, 40.0, 620.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Scope",
            vec!["Scope"],
            Some((50.0, 65.0, 130.0, 80.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "This section describes how the following material should be interpreted.",
            vec!["This section describes how the following material should be interpreted."],
            Some((220.0, 65.0, 620.0, 80.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "Notes",
            vec!["Notes"],
            Some((50.0, 90.0, 130.0, 105.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "The reader should keep this context in mind before reviewing examples.",
            vec!["The reader should keep this context in mind before reviewing examples."],
            Some((220.0, 90.0, 620.0, 105.0)),
            None,
            0.0,
        ),
    ];

    let processed = apply_basic_table_heuristics_to_page(page.as_slice(), false);

    assert_eq!(processed.len(), 6);
    assert!(processed.iter().all(|block| block.table_grid.is_none()));
}

#[test]
fn semantic_two_column_table_blocks_do_not_promote_parallel_prose_columns() {
    let page = vec![
        record_block(
            0,
            "The first paragraph introduces the broader topic and reads like normal prose.",
            vec!["The first paragraph introduces the broader topic and reads like normal prose."],
            Some((50.0, 40.0, 300.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "The right column continues with another independent paragraph rather than a value.",
            vec![
                "The right column continues with another independent paragraph rather than a value.",
            ],
            Some((360.0, 40.0, 700.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Readers should not see this layout as a data table or a definition list.",
            vec!["Readers should not see this layout as a data table or a definition list."],
            Some((50.0, 70.0, 300.0, 85.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "The adjacent paragraph is aligned by page layout, not by tabular semantics.",
            vec!["The adjacent paragraph is aligned by page layout, not by tabular semantics."],
            Some((360.0, 70.0, 700.0, 85.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "Another ordinary sentence remains in the left column for normal reading order.",
            vec!["Another ordinary sentence remains in the left column for normal reading order."],
            Some((50.0, 100.0, 300.0, 115.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "This matching y position is not enough evidence to construct a Markdown table.",
            vec!["This matching y position is not enough evidence to construct a Markdown table."],
            Some((360.0, 100.0, 700.0, 115.0)),
            None,
            0.0,
        ),
        record_block(
            6,
            "The final line is still prose with punctuation and sentence rhythm.",
            vec!["The final line is still prose with punctuation and sentence rhythm."],
            Some((50.0, 130.0, 300.0, 145.0)),
            None,
            0.0,
        ),
        record_block(
            7,
            "The paired right-side line should stay as a separate paragraph block.",
            vec!["The paired right-side line should stay as a separate paragraph block."],
            Some((360.0, 130.0, 700.0, 145.0)),
            None,
            0.0,
        ),
    ];

    let processed = apply_basic_table_heuristics_to_page(page.as_slice(), false);

    assert_eq!(processed.len(), 8);
    assert!(processed.iter().all(|block| block.table_grid.is_none()));
}

#[test]
fn pre_render_processor_normalizes_split_toc_pages_into_compact_lists() {
    let pages = vec![vec![
        multiline_block(
            0,
            vec![("Contents", 16.0, true), ("1 Introduction", 11.0, true)],
            Some((40.0, 50.0, 220.0, 90.0)),
        ),
        multiline_block(
            1,
            vec![("2 Getting Started", 11.0, true)],
            Some((40.0, 120.0, 220.0, 150.0)),
        ),
        multiline_block(
            2,
            vec![
                ("8", 11.0, true),
                ("2.1 Installing Rust . . . . . . . . . 9", 11.0, false),
                ("2.2 Hello, World! . . . . . . . . . 13", 11.0, false),
                ("3 Tutorial: Guessing Game", 11.0, true),
            ],
            Some((40.0, 155.0, 540.0, 260.0)),
        ),
        multiline_block(
            3,
            vec![
                ("24", 11.0, true),
                ("3.1 Set up . . . . . . . . . . . . . . 25", 11.0, false),
                ("3.2 Processing a Guess . . . . . . . 26", 11.0, false),
                ("4 Syntax and Semantics", 11.0, true),
            ],
            Some((40.0, 265.0, 540.0, 360.0)),
        ),
        multiline_block(
            4,
            vec![
                ("46", 11.0, true),
                ("4.1 Variable Bindings . . . . . . . 47", 11.0, false),
                ("4.2 Functions . . . . . . . . . . . 52", 11.0, false),
            ],
            Some((40.0, 365.0, 540.0, 460.0)),
        ),
        record_block(
            5,
            "Page 2",
            vec!["Page 2"],
            Some((280.0, 710.0, 320.0, 725.0)),
            None,
            0.0,
        ),
    ]];
    let processed = apply_structured_pre_render_processors(&pages, true);
    let markdown =
        render_document_markdown_records(processed.as_slice(), &[11.0], 4, 1.15, true, false, &[]);

    assert!(
        markdown
            .lines()
            .next()
            .is_some_and(|line| line.starts_with('#') && line.ends_with(" Contents")),
        "{markdown}"
    );
    assert!(markdown.contains("- 1 Introduction"));
    assert!(markdown.contains("- 2 Getting Started ... 8"));
    assert!(markdown.contains("- 2.1 Installing Rust ... 9"));
    assert!(markdown.contains("- 3 Tutorial: Guessing Game ... 24"));
    assert!(markdown.contains("- 4 Syntax and Semantics ... 46"));
    assert!(!markdown.contains("# Contents 1 Introduction"));
    assert!(!markdown.contains("Page 2"));
}

#[test]
fn toc_entry_repair_compacts_decorative_part_artifacts() {
    let entries = vec![
        "1 Introducing Rust",
        "PART",
        "1: R TSU",
        "L EGAUGNA",
        "D NCITSISEVIT",
        "2 Language Foundations",
        "PART",
        "2: S EMTSYS",
        "PROGRAMMING FROM THE",
        "G",
        "U P (A LMOST)",
        "ROUND",
        "5 Data in Depth",
    ]
    .into_iter()
    .map(|text| TocListEntryNative {
        text: text.to_string(),
        page: None,
    })
    .collect();

    let repaired = repair_structured_toc_entries_native(entries);
    let rendered = repaired
        .iter()
        .map(render_toc_list_entry_native)
        .collect::<Vec<_>>()
        .join("\n");

    assert!(rendered.contains("- 1 Introducing Rust"));
    assert!(rendered.contains("- PART 1"));
    assert!(rendered.contains("- 2 Language Foundations"));
    assert!(rendered.contains("- PART 2"));
    assert!(rendered.contains("- 5 Data in Depth"));
    assert!(!rendered.contains("R TSU"));
    assert!(!rendered.contains("EGAUGNA"));
    assert!(!rendered.contains("U P (A LMOST)"));
}

fn page_context_for(page: &[StructuredBlockRecord]) -> PageDocumentContextNative {
    let semantics: Vec<BlockSemanticsNative> = page
        .iter()
        .map(|block| {
            classify_test_block_native(
                block.text.as_str(),
                block.raw_lines.as_slice(),
                block.line_sizes.as_slice(),
                11.0,
                1.15,
                0,
            )
        })
        .collect();
    page_document_context_native(0, &page.to_vec(), semantics.as_slice())
}

fn positioned(index: usize, text: &str, bbox: (f64, f64, f64, f64)) -> StructuredBlockRecord {
    record_block(index, text, vec![text], Some(bbox), None, 0.0)
}

#[test]
fn chart_value_labels_do_not_make_a_page_a_table_of_contents() {
    let prose = "Hiring rebounded in the second half of the year as travel restrictions eased across the region.";
    let page = vec![
        positioned(0, prose, (72.0, 72.0, 540.0, 100.0)),
        positioned(1, "(in thousands)", (72.0, 120.0, 160.0, 132.0)),
        positioned(2, "374", (110.0, 150.0, 130.0, 162.0)),
        positioned(3, "400", (40.0, 152.0, 60.0, 164.0)),
        positioned(4, "331", (150.0, 170.0, 170.0, 182.0)),
        positioned(5, "335", (190.0, 168.0, 210.0, 180.0)),
        positioned(6, "187", (230.0, 220.0, 250.0, 232.0)),
        positioned(7, "102", (270.0, 260.0, 290.0, 272.0)),
        positioned(8, "Male Female", (100.0, 300.0, 260.0, 312.0)),
    ];
    assert!(!page_context_for(&page).probable_toc);
}

#[test]
fn right_aligned_ascending_page_numbers_still_mark_a_table_of_contents() {
    let entries = [
        ("Getting Started", "1"),
        ("Variables", "9"),
        ("Functions", "17"),
        ("Control Flow", "25"),
        ("Collections", "33"),
        ("Error Handling", "41"),
    ];
    let mut page = Vec::new();
    for (row, (title, number)) in entries.iter().enumerate() {
        let top = 100.0 + row as f64 * 20.0;
        page.push(positioned(
            page.len(),
            title,
            (72.0, top, 200.0, top + 12.0),
        ));
        page.push(positioned(
            page.len(),
            number,
            (528.0 - number.len() as f64 * 6.0, top, 528.0, top + 12.0),
        ));
    }
    assert!(page_context_for(&page).probable_toc);
}

fn digital_book_audit(page_count: usize, image_only_pages: &[usize]) -> DocumentAudit {
    use oximd_core::{OcrDecision, PageClass, PageRouteOut, PageRouteSignals, PageRouterAuditOut};
    let pages = (1..=page_count)
        .map(|page| PageAudit {
            page,
            confidence: 0.92,
            text_chars: 2400,
            text_density: 110.0,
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
        .collect();
    let routes = (1..=page_count)
        .map(|page| {
            let image_only = image_only_pages.contains(&page);
            PageRouteOut {
                page,
                class: if image_only {
                    PageClass::Scanned
                } else {
                    PageClass::NativeClean
                },
                decision: if image_only {
                    OcrDecision::ForcePage
                } else {
                    OcrDecision::Skip
                },
                reasons: Vec::new(),
                signals: PageRouteSignals::default(),
            }
        })
        .collect();
    DocumentAudit {
        confidence: 0.90,
        readiness_score: 0.0,
        furniture_blocks: 0,
        pages_requiring_attention: image_only_pages.to_vec(),
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: true,
        suspicious_math: false,
        ocr_recommended: false,
        warnings: Vec::new(),
        recommendations: Vec::new(),
        pages,
        page_router: Some(PageRouterAuditOut::from_routes(routes)),
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    }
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

fn prose_page(index: usize, text: &str) -> Vec<StructuredBlockRecord> {
    vec![record_block(index, text, vec![text], None, None, 0.0)]
}

#[test]
fn short_early_pages_keep_their_text() {
    let lines = [
        "Alpha opens the report.",
        "Chapter 2 starts here",
        "The middle page reads normally.",
        "Omega closes the report.",
    ];
    let pages = lines
        .iter()
        .enumerate()
        .map(|(index, text)| prose_page(index, text))
        .collect::<Vec<_>>();
    let markdown = render_document_markdown_records(&pages, &[11.0; 4], 4, 1.15, true, false, &[]);
    for line in lines {
        assert!(
            markdown.contains(line),
            "{line:?} missing from {markdown:?}"
        );
    }
    assert!(
        markdown.contains("Alpha opens the report.\n\n"),
        "{markdown:?}"
    );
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

fn styled_line(parts: &[(&str, bool)]) -> StructuredLineRecord {
    StructuredLineRecord {
        text: parts.iter().map(|(text, _)| *text).collect(),
        spans: parts
            .iter()
            .map(|&(text, is_monospace)| StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace,
                is_math: false,
                bbox: None,
            })
            .collect(),
        math_kind: None,
        math_tex: None,
    }
}

fn block_from_lines(index: usize, lines: Vec<StructuredLineRecord>) -> StructuredBlockRecord {
    let raw_lines: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
    StructuredBlockRecord {
        index,
        text: raw_lines.join("\n"),
        line_sizes: vec![10.0; lines.len()],
        raw_lines,
        lines,
        bbox: None,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

#[test]
fn a_lone_line_set_in_the_code_font_is_code() {
    let prose = "Rust programmers gather their declarations near the top of the file, which keeps them easy to find.";
    let listing = [
        "fn post_gcd(form: web::Form<Params>) -> HttpResponse {",
        "    if form.n == 0 || form.m == 0 {",
        "        return HttpResponse::BadRequest().finish();",
        "    }",
        "    HttpResponse::Ok().body(format!(\"{}\", gcd(form.n, form.m)))",
        "}",
        "fn main() {",
        "    let server = HttpServer::new(|| App::new().route(\"/gcd\", web::post().to(post_gcd)));",
        "    server.bind(\"127.0.0.1:3000\").expect(\"bind\").run().expect(\"run\");",
        "}",
    ];
    let prose_block = |index| block_from_lines(index, vec![styled_line(&[(prose, false)])]);
    let mut page = vec![block_from_lines(
        0,
        listing
            .iter()
            .map(|line| styled_line(&[(line, true)]))
            .collect(),
    )];
    page.extend((1..6).map(prose_block));
    page.push(block_from_lines(
        6,
        vec![styled_line(&[("use serde::Deserialize;", true)])],
    ));
    page.push(prose_block(7));
    page.push(block_from_lines(
        8,
        vec![styled_line(&[("Next, define the form type:", false)])],
    ));
    page.push(prose_block(9));

    let pages = annotate_pre_repair_semantic_roles_native(&[page]);
    let role_of = |text: &str| {
        pages[0]
            .iter()
            .find(|block| block.text == text)
            .and_then(|block| block.semantic_role.clone())
    };
    assert_eq!(role_of("use serde::Deserialize;").as_deref(), Some("code"));
    assert_ne!(
        role_of("Next, define the form type:").as_deref(),
        Some("code")
    );
    assert_ne!(role_of(prose).as_deref(), Some("code"));
}

#[test]
fn console_output_set_in_the_code_font_stays_one_listing() {
    let prose = "Having written the program, we can use cargo to fetch the crates, build everything and start it.";
    let console = [
        "$ cargo run",
        "    Updating crates.io index",
        " Downloading crates ...",
        "  Downloaded serde v1.0.100",
        "  Downloaded actix-web v1.0.8",
        "  Downloaded serde_derive v1.0.100",
        "   Compiling serde_json v1.0.40",
        "   Compiling actix-router v0.1.5",
        "    Finished dev [unoptimized + debuginfo] target(s) in 1m 24s",
        "Serving on http://localhost:3000...",
    ];
    let mut page: Vec<StructuredBlockRecord> = (0..8)
        .map(|index| block_from_lines(index, vec![styled_line(&[(prose, false)])]))
        .collect();
    page.insert(
        4,
        block_from_lines(
            4,
            console
                .iter()
                .map(|line| styled_line(&[(line, true)]))
                .collect(),
        ),
    );

    let pages = annotate_pre_repair_semantic_roles_native(&[page]);
    let listings: Vec<&StructuredBlockRecord> = pages[0]
        .iter()
        .filter(|block| block.text.contains("cargo run") || block.text.contains("Downloaded"))
        .collect();
    assert_eq!(listings.len(), 1, "{listings:?}");
    assert_eq!(listings[0].semantic_role.as_deref(), Some("code"));
    assert!(
        listings[0]
            .text
            .ends_with("Serving on http://localhost:3000...")
    );
}

#[test]
fn prose_lines_with_inline_code_stay_in_their_paragraph() {
    let lines = vec![
        styled_line(&[
            ("In short, when the record also carries a ", false),
            ("Token", true),
            (",", false),
        ]),
        styled_line(&[
            ("record that has no ", false),
            ("Token", true),
            (" is skipped by the reader, and", false),
        ]),
        styled_line(&[("callers may keep any handles it returns.", false)]),
    ];
    let pages = annotate_pre_repair_semantic_roles_native(&[vec![block_from_lines(0, lines)]]);
    assert_eq!(pages[0].len(), 1);
    assert_ne!(pages[0][0].semantic_role.as_deref(), Some("code"));
}

#[test]
fn a_page_of_short_code_lines_keeps_the_body_size_of_the_book() {
    let sized = |text: &str, size: f64| StructuredBlockRecord {
        line_sizes: vec![size],
        ..record_block(0, text, vec![text], None, None, 0.0)
    };
    let prose = |text: &str| sized(text, 11.0);
    let code = |text: &str| sized(text, 8.0);
    let prose_page = vec![prose(
        "A paragraph long enough to set the size the book is read at.",
    )];
    let code_page = vec![
        code("(define (f x)"),
        code("  (* x x))"),
        code("(f 2)"),
        code("(f 3)"),
        prose("We can read it this way:"),
    ];
    let sizes = estimate_body_sizes_from_structured_document_records(&[prose_page, code_page]);
    assert_eq!(sizes, [11.0, 11.0]);
}

#[test]
fn a_literal_fence_in_prose_does_not_open_a_code_block() {
    let line = |text: &str| StructuredLineRecord {
        text: text.to_string(),
        spans: vec![StructuredSpanRecord {
            text: text.to_string(),
            size: 10.5,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
        }],
        ..Default::default()
    };
    let block = |index: usize, texts: &[&str], role: &str| StructuredBlockRecord {
        index,
        text: texts.join("\n"),
        raw_lines: texts.iter().map(|text| text.to_string()).collect(),
        line_sizes: vec![10.5; texts.len()],
        lines: texts.iter().map(|text| line(text)).collect(),
        semantic_role: Some(role.to_string()),
        ..Default::default()
    };
    let page = vec![
        block(
            0,
            &["To mark a snippet, wrap it in backticks like this:"],
            "paragraph",
        ),
        block(1, &["```python"], "paragraph"),
        block(2, &["print(total)"], "paragraph"),
        block(3, &["```"], "paragraph"),
        block(4, &["Later the build runs these commands:"], "paragraph"),
        block(5, &["$ make build", "$ make install"], "code"),
        block(
            6,
            &["Both commands must succeed before release."],
            "paragraph",
        ),
    ];

    let markdown = render_document_markdown_records(&[page], &[10.5], 6, 1.15, true, false, &[]);

    let fences: Vec<&str> = markdown
        .lines()
        .filter(|line| line.starts_with("```"))
        .collect();
    assert_eq!(fences.len(), 2, "{markdown}");
    assert!(markdown.contains("\\```python"), "{markdown}");
    assert!(markdown.lines().any(|line| line == "\\```"), "{markdown}");
    let commands = markdown.find("$ make build").expect("commands");
    let fence = markdown[..commands].rfind("```").expect("opening fence");
    assert!(!markdown[fence..commands].contains("\n\n"), "{markdown}");
}

fn set_lines(
    index: usize,
    lines: &[&str],
    size: f64,
    bold: bool,
    (left, top, right): (f64, f64, f64),
) -> StructuredBlockRecord {
    let leading = size * 1.2;
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .enumerate()
        .map(|(row, line)| {
            let y = top + row as f64 * leading;
            StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size,
                    bold,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: Some((left, y, right, y + size)),
                }],
                math_kind: None,
                math_tex: None,
            }
        })
        .collect();
    StructuredBlockRecord {
        index,
        text: lines.join("\n"),
        raw_lines: lines.iter().map(|line| line.to_string()).collect(),
        line_sizes: vec![size; lines.len()],
        lines: records,
        bbox: Some((left, top, right, top + lines.len() as f64 * leading)),
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

const RUNNING_TEXT: [&str; 3] = [
    "Plain running text fills the whole column from one edge",
    "to the other and goes on for a few more lines, so that",
    "the page has a clear body size and column to measure.",
];

#[test]
fn the_title_of_a_boxed_aside_stays_out_of_the_section_path() {
    let page = vec![
        set_lines(
            0,
            &["Deadlocks and Starvation"],
            16.0,
            true,
            (72.0, 60.0, 300.0),
        ),
        set_lines(1, &RUNNING_TEXT, 10.0, false, (72.0, 90.0, 432.0)),
        set_lines(2, &["Irony"], 14.0, true, (239.0, 140.0, 265.0)),
        set_lines(
            3,
            &[
                "Words inside the box are set a little smaller and keep",
                "clear of both edges of the column, inside the frame.",
            ],
            9.5,
            false,
            (80.0, 162.0, 424.0),
        ),
        set_lines(4, &RUNNING_TEXT, 10.0, false, (72.0, 200.0, 432.0)),
        set_lines(5, &["Livelock"], 13.0, true, (72.0, 250.0, 110.0)),
        set_lines(6, &RUNNING_TEXT, 10.0, false, (72.0, 270.0, 432.0)),
    ];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[10.0], 4, 1.15, true, &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Paragraph);
    assert_eq!(
        plan[0][6].section_path,
        ["Deadlocks and Starvation", "Livelock"]
    );
}

#[test]
fn a_small_label_in_the_margin_does_not_title_the_text_beside_it() {
    let page = vec![
        set_lines(
            0,
            &["Why Construction Matters"],
            16.0,
            true,
            (178.0, 60.0, 420.0),
        ),
        set_lines(1, &RUNNING_TEXT, 10.0, false, (178.0, 90.0, 536.0)),
        set_lines(2, &["KEY POINT"], 5.5, true, (133.0, 140.0, 163.0)),
        set_lines(3, &RUNNING_TEXT, 10.0, false, (178.0, 142.0, 536.0)),
        set_lines(4, &RUNNING_TEXT, 10.0, false, (178.0, 190.0, 536.0)),
    ];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[10.0], 4, 1.15, true, &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Paragraph);
    assert_eq!(plan[0][3].section_path, ["Why Construction Matters"]);
}

#[test]
fn a_title_hung_in_the_margin_at_full_size_stays_a_title() {
    let page = vec![
        set_lines(0, &["Overview"], 16.0, true, (40.0, 60.0, 150.0)),
        set_lines(1, &RUNNING_TEXT, 10.0, false, (178.0, 60.0, 536.0)),
        set_lines(2, &["Details"], 13.0, true, (40.0, 140.0, 150.0)),
        set_lines(3, &RUNNING_TEXT, 10.0, false, (178.0, 140.0, 536.0)),
    ];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[10.0], 4, 1.15, true, &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Heading);
    assert_eq!(plan[0][3].section_path, ["Overview", "Details"]);
}

#[test]
fn a_centred_title_over_text_that_fills_the_column_stays_a_title() {
    let page = vec![
        set_lines(0, &["The Long Road"], 16.0, true, (72.0, 60.0, 300.0)),
        set_lines(1, &RUNNING_TEXT, 10.0, false, (72.0, 90.0, 432.0)),
        set_lines(2, &["Second Thoughts"], 14.0, true, (212.0, 140.0, 292.0)),
        set_lines(3, &RUNNING_TEXT, 10.0, false, (72.0, 162.0, 432.0)),
        set_lines(
            4,
            &[
                "An indented quotation sits inside both edges of the",
                "column but follows ordinary text, not a centred title.",
            ],
            9.5,
            false,
            (80.0, 200.0, 424.0),
        ),
    ];

    let plan =
        structured_plan_from_records(std::slice::from_ref(&page), &[10.0], 4, 1.15, true, &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Heading);
    assert_eq!(
        plan[0][3].section_path,
        ["The Long Road", "Second Thoughts"]
    );
}

#[test]
fn a_running_head_seen_once_is_furniture_where_running_heads_sit() {
    let page = |head: &str, heading: Option<&str>| {
        let mut blocks = vec![
            set_lines(0, &[head], 10.0, true, (419.0, 32.0, 516.0)),
            set_lines(1, &RUNNING_TEXT, 10.0, false, (126.0, 90.0, 516.0)),
        ];
        if let Some(title) = heading {
            blocks.push(set_lines(2, &[title], 14.0, true, (126.0, 300.0, 272.0)));
            blocks.push(set_lines(
                3,
                &RUNNING_TEXT,
                10.0,
                false,
                (126.0, 330.0, 516.0),
            ));
        }
        blocks
    };
    let mut pages = vec![
        page("Clean Architecture", None),
        page("The Greater Value", Some("The Greater Value")),
        page("Clean Architecture", None),
        page("Food for Thought", None),
        page("Clean Architecture", None),
        page("Case Study", None),
    ];

    super::page_furniture::mark_repeated_page_furniture(&mut pages);

    let heads: Vec<Option<&str>> = pages
        .iter()
        .map(|page| page[0].semantic_role.as_deref())
        .collect();
    assert_eq!(heads, [Some("furniture"); 6]);
    assert_eq!(pages[1][2].semantic_role, None);
}

#[test]
fn a_line_in_the_running_head_slot_that_runs_on_into_the_text_below_stays() {
    let head = |text: &str| set_lines(0, &[text], 10.0, true, (419.0, 32.0, 516.0));
    let body = || set_lines(1, &RUNNING_TEXT, 10.0, false, (126.0, 90.0, 516.0));
    let mut pages: Vec<StructuredPageRecord> = [
        "Clean Architecture",
        "The Greater Value",
        "Clean Architecture",
        "Food for Thought",
        "Clean Architecture",
        "Case Study",
    ]
    .iter()
    .map(|text| vec![head(text), body()])
    .collect();
    pages[3] = vec![
        set_lines(
            0,
            &["Editorial Director K.K. Neelakantan"],
            10.0,
            true,
            (72.0, 32.0, 400.0),
        ),
        set_lines(
            1,
            &["Marcia Horton", "Senior Editor"],
            10.0,
            false,
            (72.0, 44.0, 400.0),
        ),
        body(),
    ];

    super::page_furniture::mark_repeated_page_furniture(&mut pages);

    assert_eq!(pages[1][0].semantic_role.as_deref(), Some("furniture"));
    assert_eq!(pages[3][0].semantic_role, None);
}

#[test]
fn a_running_head_just_under_a_line_above_a_large_title_is_furniture() {
    let head = |text: &str| set_lines(0, &[text], 10.0, false, (72.0, 32.0, 200.0));
    let body = || set_lines(1, &RUNNING_TEXT, 10.0, false, (72.0, 90.0, 516.0));
    let mut pages: Vec<StructuredPageRecord> = (0..6)
        .map(|_| vec![head("Definition of terms"), body()])
        .collect();
    pages[0] = vec![
        head("Introduction"),
        set_lines(
            1,
            &["4. Instruction tables"],
            22.0,
            true,
            (72.0, 53.8, 300.0),
        ),
        set_lines(2, &RUNNING_TEXT, 10.0, false, (72.0, 140.0, 516.0)),
    ];

    super::page_furniture::mark_repeated_page_furniture(&mut pages);

    assert_eq!(pages[0][0].semantic_role.as_deref(), Some("furniture"));
    assert_eq!(pages[0][1].semantic_role, None);
}

#[test]
fn a_heading_repeated_at_a_few_page_tops_makes_no_running_head_slot() {
    let page = |first: &str| {
        vec![
            set_lines(0, &[first], 20.0, true, (72.0, 47.0, 400.0)),
            set_lines(1, &RUNNING_TEXT, 20.0, false, (72.0, 104.0, 540.0)),
            set_lines(2, &RUNNING_TEXT, 20.0, false, (72.0, 650.0, 540.0)),
        ]
    };
    let mut pages: Vec<StructuredPageRecord> = (0..20)
        .map(|number| match number % 7 {
            0 => page("Key Takeaways"),
            _ => {
                let word = char::from(b'a' + number as u8).to_string().repeat(4);
                page(&format!("Filtering {word} Apples"))
            }
        })
        .collect();

    super::page_furniture::mark_repeated_page_furniture(&mut pages);

    let kept = pages
        .iter()
        .filter(|page| page[0].text.starts_with("Filtering"))
        .all(|page| page[0].semantic_role.is_none());
    assert!(kept);
}

#[test]
fn a_title_repeated_in_the_side_margin_page_after_page_is_page_furniture() {
    let page = |label: &str| {
        vec![
            set_lines(0, &RUNNING_TEXT, 10.0, false, (178.0, 90.0, 536.0)),
            set_lines(1, &[label], 5.5, true, (60.0, 140.0, 120.0)),
            set_lines(2, &RUNNING_TEXT, 10.0, false, (178.0, 142.0, 536.0)),
        ]
    };
    let pages = vec![
        page("SEAM TYPES"),
        page("SEAM TYPES"),
        page("SEAM TYPES"),
        page("KEY POINT"),
        page("SEAM TYPES"),
    ];

    let plan = structured_plan_from_records(&pages, &[10.0; 5], 4, 1.15, true, &[]);

    let kinds: Vec<BlockKind> = plan.iter().map(|page| page[1].kind).collect();
    assert_eq!(
        kinds,
        [
            BlockKind::Furniture,
            BlockKind::Furniture,
            BlockKind::Furniture,
            BlockKind::Paragraph,
            BlockKind::Furniture,
        ]
    );
}

fn pdf_with_a_running_head_and_page_numbers(pages: usize) -> Vec<u8> {
    let page_ids: Vec<usize> = (0..pages).map(|page| 4 + 2 * page).collect();
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    ];
    for (page, id) in page_ids.iter().enumerate() {
        let mut content = String::from("BT /F1 9 Tf 72 760 Td (Stream Processing Notes) Tj ET\n");
        for line in 0..12 {
            content.push_str(&format!(
                "BT /F1 11 Tf 72 {} Td (Line {line} of page {} carries ordinary prose.) Tj ET\n",
                640 - 14 * line,
                page + 1
            ));
        }
        content.push_str(&format!("BT /F1 9 Tf 300 40 Td ({}) Tj ET\n", page + 1));
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            id + 1
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    pdf.into_bytes()
}

fn markdown_of_pdf(pdf: &[u8], options: Options) -> String {
    let temp_dir = native_temp_dir_impl("oximd_running_head_test").expect("temp dir");
    let input = temp_dir.join("running.pdf");
    fs::write(&input, pdf).expect("write pdf");
    let request = ConvertRequest {
        input_pdf: input.to_string_lossy().into_owned(),
        pdf_password: None,
        paths: ConvertPaths {
            output_md: temp_dir.join("out.md").to_string_lossy().into_owned(),
            output_json: None,
            output_chunks: None,
            output_audit: None,
        },
        options,
    };
    let markdown = convert_path(&request).expect("convert path");
    let _ = fs::remove_dir_all(temp_dir);
    markdown
}

#[test]
fn turning_off_header_and_footer_removal_keeps_the_running_head() {
    let pdf = pdf_with_a_running_head_and_page_numbers(6);

    let removed = markdown_of_pdf(&pdf, Options::default());
    let kept = markdown_of_pdf(
        &pdf,
        Options {
            remove_headers_footers: false,
            ..Options::default()
        },
    );

    assert!(
        removed.contains("Line 3 of page 2 carries ordinary prose."),
        "{removed}"
    );
    assert!(!removed.contains("Stream Processing Notes"), "{removed}");
    assert_eq!(kept.matches("Stream Processing Notes").count(), 6, "{kept}");
}
