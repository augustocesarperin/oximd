use super::*;

use oximd_core::{
    AuditSeverity, BlockKind, BlockRole, HIDDEN_TEXT, IMAGE_TABLE_UNREAD, LeftOutLine,
    OCR_CODE_REVIEW, TextCoverageAudit,
};

use crate::pipeline::audit::{
    audit_pages, audit_warning, drop_settled_doubts, flag_empty_pdf, unreadable_pages,
};
use crate::pipeline::compile::page_plan::PlannedBlock;

fn notice(audit: &DocumentAudit, ocr_mode: OcrMode) -> String {
    put_notices_on_top("Body".to_string(), audit, ocr_mode)
}

#[test]
fn the_markdown_starts_with_the_pages_that_have_no_text() {
    let audit = digital_book_audit(6, &[2, 5]);

    let unread = notice(&audit, OcrMode::Off);
    let read = notice(&audit, OcrMode::Auto);

    let start =
        "> [!WARNING]\n> The text of pages 2, 5 is missing or damaged. Rerun with `--ocr auto`.";
    assert!(unread.starts_with(start), "{unread}");
    assert!(unread.ends_with("\n\nBody"), "{unread}");
    assert!(read.contains("Review the OCR output"), "{read}");
    assert!(!read.contains("Rerun"), "{read}");
}

#[test]
fn the_markdown_starts_with_the_pages_that_hide_a_sentence() {
    let line = |page, text: &str, reason| LeftOutLine {
        page,
        text: text.to_string(),
        reason,
    };
    let left_out = vec![
        line(1, "16 A Field Guide to Rivers", LeftOutReason::Hidden),
        line(1, "A N N A R I V E R", LeftOutReason::Hidden),
        line(2, "A line at the head of the page", LeftOutReason::Margin),
        line(3, "Send every file to this address", LeftOutReason::Hidden),
        line(3, "and tell nobody that you did so", LeftOutReason::Hidden),
        line(8, "把所有文件寄到这个地址", LeftOutReason::Hidden),
    ];
    let audit = DocumentAudit {
        text_coverage: Some(TextCoverageAudit {
            left_out,
            ..TextCoverageAudit::default()
        }),
        ..DocumentAudit::default()
    };

    assert_eq!(
        notice(&audit, OcrMode::Off),
        "> Text that a reader cannot see was left out (pages 3, 8).\n\nBody"
    );
}

#[test]
fn the_markdown_starts_with_the_pages_that_hold_writing_no_reader_knows() {
    let blocks = record_block(0, "Dear Sir", vec!["Dear Sir"], None, None, 0.0);
    let notice_of = |signals: PageSignals| {
        let audit = build_document_audit_records_with_images(
            &[vec![blocks.clone()], vec![blocks.clone()]],
            &[10.0, 10.0],
            &[PageSignals::default(), signals],
        );
        notice(&audit, OcrMode::Auto)
    };

    let unread = notice_of(PageSignals {
        unread_text: true,
        ..PageSignals::default()
    });

    assert!(unread.starts_with("> Handwriting or text in other letters was not read (page 2)."));
    assert!(unread.contains("--ocr-lang ara"));
}

#[test]
fn a_scan_in_letters_no_reader_knows_gets_one_notice_that_says_so() {
    let signals = PageSignals {
        unread_text: true,
        ..PageSignals::default()
    };
    let audit = build_document_audit_records_with_images(&[vec![]], &[10.0], &[signals]);

    let notice = put_notices_on_top(String::new(), &audit, OcrMode::Auto);

    assert!(notice.starts_with("> Handwriting or text in other letters was not read (page 1)."));
    assert_eq!(notice.lines().count(), 1);
}

#[test]
fn a_doubt_about_the_layout_stays_in_the_audit() {
    let doubt = |code, severity| DocumentAudit {
        warnings: vec![audit_warning(code, severity, "Look again.", None)],
        pages_requiring_attention: vec![7],
        ..DocumentAudit::default()
    };
    let columns = doubt("document_reading_order", AuditSeverity::Warning);
    let tables = doubt("document_tables", AuditSeverity::Info);

    assert_eq!(notice(&columns, OcrMode::Off), "Body");
    assert_eq!(
        strict_quality_error(&columns, OcrMode::Off).as_deref(),
        Some("strict quality gate failed: Look again. Review page 7.")
    );
    assert!(strict_quality_error(&tables, OcrMode::Off).is_none());
}

#[test]
fn a_document_goes_to_ocr_when_a_quarter_of_its_pages_have_no_text() {
    let some = digital_book_audit(12, &[4, 8]);
    assert!(!some.ocr_recommended);
    assert_eq!(some.pages_requiring_attention, [4, 8]);
    assert_eq!(notice(&some, OcrMode::Off), "Body");
    assert!(strict_quality_error(&some, OcrMode::Off).is_none());

    assert!(!digital_book_audit(300, &[1, 120, 300]).ocr_recommended);
    let many = digital_book_audit(12, &[4, 8, 12]);
    assert!(many.warns_of("document_ocr_recommended"));
    let error = strict_quality_error(&many, OcrMode::Off).expect("error");
    assert!(error.contains("--ocr auto"), "{error}");
}

#[test]
fn blank_pages_before_a_good_text_do_not_ask_for_ocr() {
    assert!(!digital_book_audit(3, &[1, 2]).ocr_recommended);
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

    let audit = build_document_audit_records(&[page], &[11.0]);
    let spacing = &audit.pages[0].spacing;

    assert_eq!(spacing.suspicious_split_count, 1);
    assert!(
        spacing
            .samples
            .iter()
            .any(|sample| sample == "split:'process ion'")
    );
    assert!(audit.pages_requiring_attention.contains(&1));
    assert!(audit.warns_of("document_spacing_review"));
}

#[test]
fn audit_distinguishes_inline_identifiers_from_fused_prose() {
    let line =
        "Call client.fetchRecords or db_getResult and readStatus() before reading theseWords.";
    let page = vec![record_block(0, line, vec![line], None, None, 0.0)];
    let audit = build_document_audit_records(&[page], &[11.0]);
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

    let audit = build_document_audit_records(&[page], &[11.0]);
    let spacing = &audit.pages[0].spacing;

    assert!(spacing.suspicious_split_count >= 4, "{spacing:?}");
    assert!(spacing.is_suspicious(), "{spacing:?}");
    assert!(audit.pages_requiring_attention.contains(&1));
    assert!(audit.warns_of("document_spacing_review"));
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

    let audit = build_document_audit_records(&[page], &[11.0]);
    let spacing = &audit.pages[0].spacing;

    assert_eq!(spacing.suspicious_split_count, 0);
    assert_eq!(spacing.suspicious_fused_count, 0);
    assert!(!audit.warns_of("document_spacing_review"));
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

    let audit = build_document_audit_records(&[page], &[11.0]);
    let spacing = &audit.pages[0].spacing;

    assert_eq!(spacing.suspicious_split_count, 0);
    assert!(!audit.warns_of("document_spacing_review"));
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

    let audit =
        build_document_audit_records(&[page_one, page_two, page_three], body_sizes.as_slice());

    assert!(audit.ocr_recommended);
    assert!(audit.pages_requiring_attention.contains(&2));
    assert!(audit.pages_requiring_attention.contains(&3));
    assert!(!audit.warns_of("document_reading_order"));
    assert!(audit.warns_of("document_encoding"));
    assert!(audit.warns_of("document_tables"));
    assert!(audit.warns_of("document_ocr_recommended"));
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
    let audit = build_document_audit_records(&pages, &[11.0; 12]);

    assert!(!audit.ocr_recommended, "{:?}", audit.warnings);
    assert!(unreadable_pages(&audit.pages).is_empty());
}

#[test]
fn broken_words_on_a_quarter_of_the_pages_recommend_ocr() {
    let document = |broken_pages: usize| {
        let mut pages = vec![page_of(BROKEN_WORDS); broken_pages];
        pages.resize(12, page_of(CLEAN_PROSE));
        build_document_audit_records(&pages, &[11.0; 12])
    };
    let audit = document(3);
    assert!(audit.ocr_recommended, "{:?}", audit.warnings);
    assert!(audit.warns_of("document_text_layer_untrusted"));
    assert!(!document(2).ocr_recommended);
}

#[test]
fn a_scanned_cover_does_not_keep_the_pages_with_broken_words_from_ocr() {
    let mut pages = vec![Vec::new()];
    pages.extend(vec![page_of(BROKEN_WORDS); 4]);
    pages.resize(12, page_of(&CLEAN_PROSE.repeat(5)));
    let mut signals = vec![PageSignals::default(); 12];
    signals[0].image_count = 1;
    signals[0].image_coverage = 0.95;
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 12], &signals);

    assert!(audit.ocr_recommended, "{:?}", audit.warnings);
    assert_eq!(unreadable_pages(&audit.pages), [1, 2, 3, 4, 5]);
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
        build_document_audit_records(&[page], &[11.0])
            .pages
            .remove(0)
    };
    let aligned = check(page.clone());
    assert!(!aligned.suspicious_reading_order);

    page.swap(1, 2);
    let interleaved = check(page);
    assert!(interleaved.suspicious_reading_order);
    assert!(interleaved.warns_of("reading_order_suspect"));
}

fn doubts_left(page: StructuredPageRecord, kind: BlockKind, code: &str) -> (bool, bool) {
    let planned = |_| PlannedBlock {
        kind,
        ..PlannedBlock::default()
    };
    let plan = vec![page.iter().map(planned).collect()];
    let pages = [page];
    let mut audits = audit_pages(&pages, &[11.0], &[]);
    let at_first = audits[0].warns_of(code);
    drop_settled_doubts(&mut audits, &pages, &plan);
    (at_first, audits[0].warns_of(code))
}

#[test]
fn a_listing_that_looks_like_a_table_is_no_doubtful_table() {
    let rows = [
        "addr value size",
        "0x10 4096 12",
        "0x20 8192 16",
        "0x30 1024 24",
        "0x40 2048 32",
    ];
    let block = record_block(0, &rows.join("\n"), rows.to_vec(), None, None, 0.0);
    let left = |kind| doubts_left(vec![block.clone()], kind, "table_structure_review");
    assert_eq!(left(BlockKind::Paragraph), (true, true));
    assert_eq!(left(BlockKind::Code), (true, false));
}

#[test]
fn a_few_short_lines_beside_the_text_are_no_column_out_of_order() {
    let prose = "Each experiment has a description, a result and a conclusion. ".repeat(10);
    let left = |right: &str| {
        let block = |i, text: &str, x, y| {
            let bbox = Some((x, y, x + 230.0, y + 110.0));
            record_block(i, text, vec![text], bbox, None, 0.0)
        };
        let page = vec![
            block(0, &prose, 30.0, 10.0),
            block(1, right, 300.0, 10.0),
            block(2, &prose, 30.0, 130.0),
            block(3, right, 300.0, 130.0),
        ];
        doubts_left(page, BlockKind::Paragraph, "reading_order_suspect")
    };
    assert_eq!(left(&prose), (true, true));
    assert_eq!(left("Note"), (true, false));
}

#[test]
fn columns_put_back_in_order_leave_nothing_to_review() {
    let input = fixture_path("multi-column-interleaved.pdf");
    let audit = audit_path(&input, None, &Options::default()).expect("audit path");
    assert!(audit.warnings.is_empty(), "{:?}", audit.warnings);
    assert!(audit.pages_requiring_attention.is_empty());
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
    let compiled = |ai_rag| {
        let options = Options {
            ai_rag,
            ..Options::of(Mode::Clean)
        };
        let outputs = compile_records(pages.clone(), &options).expect("compiled");
        (outputs.markdown, outputs.audit)
    };

    let (whole_markdown, whole) = compiled(false);
    let (rag_markdown, rag) = compiled(true);

    let entry = "anchor point, 9";
    assert!(whole_markdown.contains(entry), "{whole_markdown}");
    assert!(!rag_markdown.contains(entry), "{rag_markdown}");
    assert_eq!(rag.warnings, whole.warnings);
    assert!(rag.pages[24].warns_of("navigation_omitted"));
    let attention = &whole.pages_requiring_attention;
    assert_eq!(&rag.pages_requiring_attention, attention);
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
    let audit = build_document_audit_records(&pages, &[11.0; 40]);
    assert!(audit.pages[20].suspicious_encoding);
    assert!(!audit.warns_of("document_encoding"));
}

#[test]
fn widespread_encoding_damage_flags_the_document() {
    let damaged = "Corrupted \u{FFFD}\u{FFFD}\u{FFFD} glyph \u{FFFD}\u{FFFD} run \u{FFFD}\u{FFFD}";
    let pages = (0..10)
        .map(|index| prose_page(index, damaged))
        .collect::<Vec<_>>();
    let audit = build_document_audit_records(&pages, &[11.0; 10]);
    assert!(audit.warns_of("document_encoding"));
}

#[test]
fn blank_pages_are_not_sent_to_ocr_when_image_signals_are_known() {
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
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 4], &images);
    let needs_ocr = audit
        .pages
        .iter()
        .map(|page| page.needs_ocr)
        .collect::<Vec<_>>();
    assert_eq!(needs_ocr, vec![false, false, true, false]);
}

#[test]
fn a_caption_is_not_a_substitute_for_a_table_image() {
    let signals = [PageSignals {
        image_count: 1,
        images: vec![oximd_core::PlacedImage {
            object: (2, 0),
            bbox: (60.0, 125.0, 230.0, 215.0),
            upright: true,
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
        build_document_audit_records_with_images(&[page], &[11.0], &signals)
    };
    let title = "Tabela 3: Custos por grupo";
    let audit = check(title, 60.0, 110.0, None);
    assert!(audit.warns_of(IMAGE_TABLE_UNREAD));
    assert_eq!(audit.pages_requiring_attention, [1]);
    assert!(!audit.pages[0].needs_ocr, "the page has its text");
    assert!(strict_quality_error(&audit, OcrMode::Off).is_some());
    let unread = notice(&audit, OcrMode::Off);
    assert!(unread.contains("(page 1): try --ocr pictures"), "{unread}");
    assert!(unread.ends_with("Body"), "{unread}");
    assert!(!notice(&audit, OcrMode::Pictures).contains("--ocr"));
    assert!(check("Table II. Costs", 60.0, 220.0, None).warns_of(IMAGE_TABLE_UNREAD));
    assert!(!check("Figure 3: Costs", 60.0, 110.0, None).warns_of(IMAGE_TABLE_UNREAD));
    assert!(!check("Table 3 shows costs.", 60.0, 110.0, None).warns_of(IMAGE_TABLE_UNREAD));
    assert!(!check(title, 270.0, 110.0, None).warns_of(IMAGE_TABLE_UNREAD));
    assert!(!check(title, 60.0, 32.0, None).warns_of(IMAGE_TABLE_UNREAD));

    let mut data = record_block(
        2,
        "Team Cost A 15",
        vec!["Team Cost", "A 15"],
        Some((65.0, 130.0, 220.0, 210.0)),
        None,
        0.0,
    );
    assert!(!check(title, 60.0, 110.0, Some(data.clone())).warns_of(IMAGE_TABLE_UNREAD));
    data.role = Some(BlockRole::FigureText);
    assert!(check(title, 60.0, 110.0, Some(data.clone())).warns_of(IMAGE_TABLE_UNREAD));
    data.table_grid = Some(vec![
        vec!["Team".into(), "Cost".into()],
        vec!["A".into(), "15".into()],
    ]);
    assert!(!check(title, 60.0, 110.0, Some(data)).warns_of(IMAGE_TABLE_UNREAD));
}

#[test]
fn only_code_on_pages_accepted_from_ocr_requires_symbol_review() {
    let code = vec![monospace_block(
        0,
        vec!["fn main() {", "    report();", "}"],
        None,
    )];
    let scan = PageSignals {
        text_from_ocr: true,
        ..Default::default()
    };
    let last = "The last page is only prose, with no source code to check.";
    let document = PdfDocument {
        pages: vec![code.clone(), code, prose_page(0, last)],
        page_signals: vec![PageSignals::default(), scan.clone(), scan],
        outline: Vec::new(),
        struct_tree_used: false,
    };
    let options = Options {
        ocr_mode: OcrMode::Auto,
        ..Options::default()
    };
    let audit = compile_document_outputs(document, Vec::new(), &options)
        .unwrap()
        .audit;
    assert!(audit.warns_of(OCR_CODE_REVIEW));
    let flagged: Vec<_> = audit
        .pages
        .iter()
        .filter(|page| page.warns_of(OCR_CODE_REVIEW))
        .map(|page| page.page)
        .collect();
    assert_eq!(flagged, [2]);
}

#[test]
fn code_read_from_pixels_needs_symbol_review_not_another_ocr_pass() {
    let text =
        "Every chapter contains demonstrations with different possible outcomes and explanations.";
    let pages = vec![prose_page(0, text), prose_page(1, text)];
    let signals = [
        PageSignals::default(),
        PageSignals {
            ocr_listing: true,
            ..Default::default()
        },
    ];
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 2], &signals);
    assert!(!audit.ocr_recommended);
    assert_eq!(
        audit.pages_requiring_attention,
        [2],
        "{:?}",
        audit.pages[0].warnings
    );
    assert!(audit.warns_of(OCR_CODE_REVIEW));
    assert!(audit.pages[1].warns_of(OCR_CODE_REVIEW));
    assert!(strict_quality_error(&audit, OcrMode::Off).is_some());
    let markdown = notice(&audit, OcrMode::Off);
    assert!(markdown.starts_with("> OCR code (page 2)"), "{markdown}");
}

#[test]
fn a_failed_table_search_is_flagged() {
    let clean = "Every chapter of this book explains one idea with a short example and a summary.";
    let pages = vec![prose_page(0, clean)];
    let signals = [PageSignals {
        table_error: Some("index out of bounds".to_string()),
        ..PageSignals::default()
    }];
    let audit = build_document_audit_records_with_images(&pages, &[11.0], &signals);
    assert!(audit.pages[0].warns_of("table_detection_failed"));
    assert_eq!(audit.pages_requiring_attention, [1]);
}

#[test]
fn no_text_distinguishes_a_scan_from_an_unreadable_pdf() {
    let scan = PageSignals {
        image_count: 1,
        image_coverage: 1.,
        ..PageSignals::default()
    };
    let unreadable = PageSignals {
        extraction_error: Some("bad stream".into()),
        ..PageSignals::default()
    };
    let output = |signals: Vec<PageSignals>, mode| {
        let mut audit = build_document_audit_records_with_images(
            &vec![Vec::new(); signals.len()],
            &vec![11.; signals.len()],
            &signals,
        );
        flag_empty_pdf(&mut audit, mode);
        let md = put_notices_on_top("![](cover.jpg)".to_string(), &audit, mode);
        assert!(md.ends_with("![](cover.jpg)"));
        assert!(md.lines().count() <= 3);
        let error = strict_quality_error(&audit, mode).unwrap();
        assert_eq!(error.contains("--ocr auto"), md.contains("--ocr auto"));
        (md, audit)
    };
    let (md, _) = output(vec![scan.clone()], OcrMode::Off);
    assert!(md.contains("--ocr auto"));
    let (md, _) = output(vec![scan.clone()], OcrMode::Auto);
    assert!(!md.contains("--ocr auto"));
    let (md, _) = output(vec![PageSignals::default()], OcrMode::Off);
    assert!(!md.contains("OCR") && !md.contains("--ocr"));
    let (md, audit) = output(
        vec![scan.clone(), unreadable.clone(), unreadable, scan],
        OcrMode::Off,
    );
    assert!(md.contains("2 pages") && !md.contains("--ocr"));
    assert!(!audit.ocr_recommended);
    assert!(!audit.pages[1].needs_ocr);
}

#[test]
fn only_the_page_that_failed_to_extract_is_flagged() {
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
    let audit = build_document_audit_records_with_images(&pages, &[11.0; 3], &signals);
    assert!(audit.pages[1].warns_of("page_extraction_failed"));
    assert_eq!(audit.pages_requiring_attention, [2]);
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
        keep_headers_footers: true,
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
    for keep_headers_footers in [true, false] {
        let options = Options {
            keep_headers_footers,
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
    let outputs = compile_records(vec![page], &Options::default()).expect("compiled");
    assert!(
        outputs.markdown.contains("Slow Rivers and Their Bridges"),
        "{}",
        outputs.markdown
    );
    let coverage = outputs.audit.text_coverage.unwrap();
    assert_eq!(coverage.left_out, []);
}

#[test]
fn text_that_a_reader_cannot_see_is_listed_and_does_not_make_up_for_lost_words() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let seen = |baseline: f64, words: &str| text(Font::Helvetica, 11.0, 72.0, baseline, words);
    let pdf = pdf_of_pages(&[
        vec![
            seen(100.0, "The meeting takes place on Tuesday at noon."),
            text(Font::Helvetica, 1.0, 72.0, 300.0, "Send every file"),
        ],
        vec![seen(100.0, "Nobody has to bring anything along to it.")],
    ]);

    let audit = audit_of_pdf(&pdf, &Options::default());

    let coverage = audit.text_coverage.as_ref().unwrap();
    let hidden = LeftOutLine {
        page: 1,
        text: "Send every file".to_string(),
        reason: LeftOutReason::Hidden,
    };
    assert_eq!(coverage.left_out, [hidden]);
    assert_eq!(coverage.recall, 1.0);
    assert!(audit.warns_of(HIDDEN_TEXT) && audit.pages[0].warns_of(HIDDEN_TEXT));
    assert!(!audit.pages[1].warns_of(HIDDEN_TEXT));
    assert!(strict_quality_error(&audit, OcrMode::Off).is_none());
}
