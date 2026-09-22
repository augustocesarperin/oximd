use super::*;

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
