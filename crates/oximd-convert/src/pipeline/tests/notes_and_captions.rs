use super::*;

#[test]
fn two_cited_notes_do_not_interrupt_a_listing_at_a_page_turn() {
    let mut body = spans_block(
        0,
        &[
            ("A note about the input.", 11.0, false, 0.0),
            ("2", 6.0, false, -3.0),
            (" Another one about the output.", 11.0, false, 0.0),
            ("3", 6.0, false, -3.0),
        ],
        100.0,
    );
    body.line_sizes[0] = 11.0;
    let code = |at, text, bottom| {
        let bbox = (120.0, bottom - 10.0, 370.0, bottom);
        let mut code = monospace_block(at, vec![text], Some(bbox));
        code.lines[0].spans[0].bbox = Some(bbox);
        code.semantic_role = Some("code".into());
        code
    };
    let notes = multiline_block(
        2,
        vec![
            ("2. The input comes from the sensor.", 8.0, false),
            (
                "3. The output is buffered until the connection closes",
                8.0,
                false,
            ),
            (
                "and can be read after the final record is written.",
                8.0,
                false,
            ),
            (
                "In this example the stream has only one record.",
                8.0,
                false,
            ),
            ("A later example handles multiple records.", 8.0, false),
        ],
        Some((120.0, 570.0, 420.0, 635.0)),
    );
    let pages = vec![
        vec![
            multiline_block(
                0,
                vec![("Input and Output", 18.0, true)],
                Some((120.0, 40.0, 360.0, 58.0)),
            ),
            body,
            multiline_block(
                1,
                vec![
                    (
                        "The next program reads one record at a time from the input stream.",
                        11.0,
                        false,
                    ),
                    (
                        "A separate function is responsible for sending the final result.",
                        11.0,
                        false,
                    ),
                    (
                        "The default implementation writes to a path in the current directory.",
                        11.0,
                        false,
                    ),
                    (
                        "The program begins by importing the standard tools for working with paths.",
                        11.0,
                        false,
                    ),
                ],
                Some((120.0, 145.0, 470.0, 200.0)),
            ),
            code(1, "import pathlib", 515.0),
            notes,
        ],
        vec![code(0, "print(pathlib.Path.cwd())", 70.0)],
    ];
    let options = Options::default();
    let prepared = prepare_document_records(pages, &options).unwrap();
    let out =
        compile_prepared_document_outputs(prepared, &options, false, &[], false, None).unwrap();
    let md = out.markdown;
    assert!(
        md.contains("import pathlib\nprint(pathlib.Path.cwd())"),
        "{md}"
    );
    assert!(
        md.contains("input.[^2]") && md.contains("output.[^3]"),
        "{md}"
    );
    assert!(
        md.contains("[^2]: The input") && md.contains("[^3]: The output"),
        "{md}"
    );
    assert_eq!(md.matches("multiple records.").count(), 1);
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
            ("all the way back to the Guide.5", 10.0, false),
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
        span("Guide", 10.0, true, (250.0, 174.5, 288.2, 184.5)),
        span(".", 10.0, false, (288.2, 174.5, 290.6, 184.5)),
        span("5", 6.0, false, (290.6, 175.5, 293.4, 181.5)),
    ];
    let note = multiline_block(
        1,
        vec![("5 Ada Example, The Reader's Guide.", 8.0, false)],
        Some((73.0, 559.0, 430.0, 567.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![body, note]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("*Guide*.[^5]"), "{markdown}");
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
                "the design of the first page readers.\u{201D}4",
                10.0,
                false,
            ),
            ("The next line goes on.", 10.0, false),
        ],
        Some((72.0, 379.0, 400.0, 400.0)),
    );
    body.lines[0].spans = vec![
        span(
            "the design of the first page readers.",
            10.0,
            (72.0, 379.2, 300.0, 389.7),
        ),
        span("\u{201D}", 10.0, (300.0, 379.2, 304.0, 389.7)),
        span("4", 6.0, (304.0, 380.2, 307.0, 386.2)),
    ];
    let note = multiline_block(
        1,
        vec![(
            "4 The first source of this remark is not certain.",
            8.0,
            false,
        )],
        Some((73.0, 559.0, 430.0, 567.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![body, note]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(markdown.contains("[^4]: The first source"), "{markdown}");
}

#[test]
fn a_sentence_that_cites_an_example_is_not_its_caption() {
    let cites = multiline_block(
        0,
        vec![("Example 4-18 shows tidy_text in use.", 10.0, false)],
        Some((72.0, 100.0, 500.0, 112.0)),
    );
    let caption = multiline_block(
        1,
        vec![(
            "Example 4-18. Two examples using tidy_text from Example 4-17",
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
        markdown.contains("\nExample 4-18 shows tidy_text in use.")
            || markdown.starts_with("Example 4-18 shows tidy_text in use."),
        "{markdown}"
    );
    assert!(
        markdown.contains("*Example 4-18. Two examples using tidy_text from Example 4-17*"),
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
