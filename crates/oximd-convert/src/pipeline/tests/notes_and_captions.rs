use super::*;

use oximd_core::{BlockKind, BlockRole};

use crate::pipeline::compile::block_semantics::code::annotate_pre_repair_semantic_roles;
use crate::pipeline::compile::block_semantics::separate_caption_lines;
use crate::pipeline::compile::footnote_links;

#[test]
fn detached_note_numbers_survive_page_number_removal() {
    let mut body = set_lines(
        0,
        &["See the repository3 for details."],
        10.0,
        false,
        (70.0, 90.0, 350.0),
    );
    let mut word = body.lines[0].spans[0].clone();
    word.text = "See the repository".into();
    word.bbox = Some((70.0, 90.0, 155.0, 100.0));
    let mut citation = word.clone();
    citation.text = "3".into();
    citation.size = 6.0;
    citation.bbox = Some((155.0, 90.0, 158.0, 96.0));
    let mut tail = word.clone();
    tail.text = " for details.".into();
    tail.bbox = Some((158.0, 90.0, 201.0, 100.0));
    body.lines[0].spans = vec![word, citation, tail];
    let label = set_lines(1, &["3"], 6.0, false, (70.0, 709.0, 73.0));
    let note = set_lines(
        2,
        &["https://example.org/repo"],
        8.0,
        false,
        (73.5, 710.0, 190.0),
    );
    let mut uncited = vec![label.clone(), note.clone()];
    footnote_links::reattach_note_labels(&mut uncited);
    assert_eq!(uncited.len(), 2);
    let mut small_note = note.clone();
    small_note.lines[0].spans[0].size = 7.;
    small_note.lines[0].math_kind = Some(MathKind::Inline);
    let mut cited = vec![body.clone(), label.clone(), small_note];
    footnote_links::reattach_note_labels(&mut cited);
    assert_eq!(cited.len(), 2);
    let annotated = annotate_pre_repair_semantic_roles(vec![cited]);
    assert_eq!(annotated[0][1].role, Some(BlockRole::Footnote));
    let mut far = vec![
        body.clone(),
        label.clone(),
        set_lines(2, &["Another paragraph"], 8.0, false, (73.5, 730.0, 190.0)),
    ];
    footnote_links::reattach_note_labels(&mut far);
    assert_eq!(far.len(), 3);
    let mut page = vec![body, label, note];
    footnote_links::reattach_note_labels(&mut page);
    assert_eq!(page.len(), 2);
    assert_eq!(page[1].text, "3 https://example.org/repo");
    assert!(page[1].lines_in_step());
    assert_eq!(page[1].bbox.unwrap().0, 70.0);
    let markdown = render_document_markdown_records(&[page], &[10.0], &[]);
    assert!(
        markdown.contains("repository[^3]") && markdown.contains("[^3]: "),
        "{markdown}"
    );
}

#[test]
fn a_raised_mark_in_a_caption_still_points_to_the_note() {
    let caption = spans_block(
        0,
        &[("Figura 1: Modelo", 10., false, 0.), ("2", 6., false, -3.)],
        100.,
    );
    let note = multiline_block(
        1,
        vec![("2 See the earlier edition.", 8., false)],
        Some((72., 560., 432., 570.)),
    );
    let md = render_document_markdown_records(&[vec![caption, note]], &[10.], &[]);
    assert!(
        md.contains("Modelo[^2]") && md.contains("[^2]: See the earlier edition."),
        "{md}"
    );
}

#[test]
fn numbered_captions_are_not_prose_or_references_to_a_figure() {
    let page: Vec<_> = [
        "Listagem 7: Índice por cidade",
        "Figura 2.1 – Resultados do ensaio",
        "Tabela III: Custos por setor",
        "Table IV: Measurements in April",
        "Figura 2 mostra os resultados do ensaio.",
        "Table of contents",
    ]
    .iter()
    .enumerate()
    .map(|(idx, text)| multiline_block(idx, vec![(text, 10., false)], None))
    .collect();
    let plan = structured_plan_from_records(&[page], &[10.], &[]);
    for (i, block) in plan[0].iter().enumerate() {
        assert_eq!(
            block.kind == BlockKind::Caption,
            i < 4,
            "item {i}: {:?}",
            block.kind
        );
    }
}

#[test]
fn a_layout_break_separates_the_caption_from_the_next_paragraph() {
    let mut mixed = multiline_block(
        0,
        vec![
            ("Listagem 7: Consulta de dados", 10., false),
            ("por cidade", 10., false),
            (
                "O primeiro passo consiste em localizar os registros.",
                10.,
                false,
            ),
            ("O segundo consiste em somar os valores.", 10., false),
        ],
        Some((40., 40., 290., 92.)),
    );
    for (line, bounds) in mixed.lines.iter_mut().zip([
        (80., 40., 250., 50.),
        (140., 51., 190., 61.),
        (50., 68., 290., 78.),
        (40., 80., 290., 90.),
    ]) {
        line.spans[0].bbox = Some(bounds);
    }
    let (md, json, _) = compile_extracted_document_outputs(
        vec![vec![mixed]],
        &Options {
            export_json: true,
            ..Default::default()
        },
    )
    .unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    let blocks = doc["pages"][0]["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 2, "{md}");
    assert_eq!(blocks[0]["kind"], "caption");
    assert_eq!(blocks[1]["kind"], "paragraph");
    assert!(
        md.contains("*Listagem 7: Consulta de dados por cidade*\n\nO primeiro passo"),
        "{md}"
    );
}

#[test]
fn an_unpunctuated_table_caption_does_not_swallow_the_next_column() {
    let page = vec![
        multiline_block(
            0,
            vec![("Table 3: Costs for each area", 10., false)],
            Some((190., 130., 400., 140.)),
        ),
        multiline_block(
            1,
            vec![("which otherwise would be more expensive.", 10., false)],
            Some((50., 168., 285., 178.)),
        ),
    ];
    let md = render_document_markdown_records(&[page], &[10.], &[]);
    assert!(
        md.contains("*Table 3: Costs for each area*\n\nwhich otherwise"),
        "{md}"
    );
}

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
        code.role = Some(BlockRole::Code);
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
    let out = compile_prepared_document_outputs(prepared, &options, &[], false).unwrap();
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
    let markdown = render_document_markdown_records(&[page], &[10.5], &[]);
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
    let markdown = render_document_markdown_records(&[page], &[10.5], &[]);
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
    let markdown = render_document_markdown_records(&[vec![body, note]], &[10.5], &[]);
    assert!(markdown.contains("has a lifetime[^1] set by"), "{markdown}");
    assert!(
        markdown.contains(
            "[^1]: Counted from the last write, not the first. Readers do not extend it."
        ),
        "{markdown}"
    );
}

#[test]
fn a_note_that_opens_with_a_sign_links_to_its_mark() {
    for words in ["“Lifetime” counts", "@entry.age counts", "«entry» counts"] {
        let calling = spans_block(
            0,
            &[
                ("Each entry has a lifetime", 10.5, false, 0.0),
                ("1", 6.0, false, -3.5),
                (" set by the writer.", 10.5, false, 0.0),
            ],
            110.0,
        );
        let text = format!("1. {words} from the last write.");
        let place = Some((72.0, 560.0, 432.0, 568.0));
        let note = multiline_block(1, vec![(&text, 8.0, false)], place);
        let pages = [vec![calling, note]];
        let markdown = render_document_markdown_records(&pages, &[10.5], &[]);
        assert!(
            markdown.contains("lifetime[^1] set") && markdown.contains("[^1]: "),
            "{markdown}"
        );
    }
}

fn page_calling_note_two(pieces: &[(&str, f64, bool, f64)]) -> StructuredPageRecord {
    let note = "2. The readers of an entry do not extend its life.";
    let place = Some((72.0, 560.0, 432.0, 568.0));
    vec![
        spans_block(0, pieces, 110.0),
        multiline_block(1, vec![(note, 8.0, false)], place),
    ]
}

fn markdown_of_page(page: StructuredPageRecord) -> String {
    render_document_markdown_records(&[page], &[10.5], &[])
}

#[test]
fn a_note_mark_links_after_a_word_whatever_marks_it_is_written_with() {
    let after = " for more of it.";
    let calling = |word| {
        page_calling_note_two(&[
            ("See the book on ", 10.5, false, 0.0),
            (word, 10.5, false, 0.0),
            ("2", 6.0, false, -3.5),
            (after, 10.5, false, 0.0),
        ])
    };
    let mut emphasised = calling("Shared Caches");
    emphasised[0].lines[0].spans[1].italic = true;
    let mut in_code = calling("cache.entry");
    in_code[0].lines[0].spans[1].is_monospace = true;
    let linked = [
        (emphasised, "*Shared Caches*[^2] for more"),
        (in_code, "`cache.entry`[^2] for more"),
        (calling("shared caches…"), "shared caches...[^2] for more"),
        (calling("shared caches "), "shared caches[^2] for more"),
    ];
    for (page, expected) in linked {
        let markdown = markdown_of_page(page);
        assert!(markdown.contains(expected), "{markdown}");
        assert!(markdown.contains("[^2]: The readers"), "{markdown}");
    }
}

#[test]
fn a_note_mark_in_parentheses_links() {
    let markdown = markdown_of_page(page_calling_note_two(&[
        (
            "The queue holds what the runtime can reach (",
            10.5,
            false,
            0.0,
        ),
        ("2", 6.0, false, -3.5),
        (") from it.", 10.5, false, 0.0),
    ]));
    assert!(markdown.contains("can reach ([^2]) from it."), "{markdown}");
}

#[test]
fn the_power_of_a_unit_does_not_take_the_link_of_a_note() {
    let markdown = markdown_of_page(page_calling_note_two(&[
        ("The lamp gives 25 J/cm", 10.5, false, 0.0),
        ("2", 6.0, false, -3.5),
        (" on every side of the plate.", 10.5, false, 0.0),
        ("2", 6.0, false, -3.5),
    ]));
    assert!(markdown.contains("side of the plate.[^2]"), "{markdown}");
}

#[test]
fn a_raised_number_after_an_operator_calls_no_note() {
    let markdown = markdown_of_page(page_calling_note_two(&[
        ("The bound of the ratio grows with 1 +", 10.5, false, 0.0),
        ("2", 6.0, false, -3.5),
        (" and no more.", 10.5, false, 0.0),
    ]));
    assert!(!markdown.contains("[^2]"), "{markdown}");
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
        span("tion", 10.0, (330.0, 174.5, 356.2, 184.5)),
        span(".", 10.0, (354.5, 174.5, 357.0, 184.5)),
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
    let markdown = render_document_markdown_records(&[vec![body, note]], &[10.0], &[]);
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
    let markdown = render_document_markdown_records(&[vec![body, note]], &[10.0], &[]);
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
    let markdown = render_document_markdown_records(&[vec![body, note]], &[10.0], &[]);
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
    let markdown = render_document_markdown_records(&[vec![cites, caption]], &[10.0], &[]);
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
fn a_figure_number_in_a_sentence_does_not_continue_a_nearby_listing() {
    assert!(oximd_markdown::looks_like_code_continuation_line(
        "item.value"
    ));
    assert!(oximd_markdown::looks_like_code_continuation_line("pair.0"));
    assert!(!oximd_markdown::looks_like_code_continuation_line(
        "Figure 1.2."
    ));
    let prose = multiline_block(
        0,
        vec![
            ("A diagram of the program and its results", 11.0, false),
            ("can be found in the next part of", 11.0, false),
            ("Figure 1.2.", 11.0, false),
        ],
        None,
    );
    let code = block_from_lines(
        1,
        vec![
            styled_line(&[("int main(void) {", true)]),
            styled_line(&[("return 0;", true)]),
            styled_line(&[("}", true)]),
        ],
    );
    let prepared = annotate_pre_repair_semantic_roles(vec![vec![prose, code]]);
    assert_ne!(prepared[0][0].role, Some(BlockRole::Code));
}

#[test]
fn a_centered_caption_can_end_in_a_separate_line_before_its_credit() {
    let caption = spans_block(0, &[("Figure 5 – Example file:", 10., false, 0.)], 140.);
    let mut tail = spans_block(1, &[("example.c", 10., false, 0.)], 154.);
    tail.bbox = Some((158., 144., 203., 154.));
    tail.lines[0].spans[0].bbox = tail.bbox;
    let source = spans_block(2, &[("Source: original drawing", 10., false, 0.)], 177.);
    let mut page = vec![caption, tail, source];
    separate_caption_lines(&mut page);
    assert_eq!(page.len(), 2);
    assert!(page[0].text.ends_with("example.c"));
    assert_eq!(page[1].index, 1);
    let plan = structured_plan_from_records(&[page], &[8.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Caption);
    assert_eq!(plan[0][1].kind, BlockKind::Footnote);
}

#[test]
fn a_source_under_a_figure_is_a_credit_not_a_section_title() {
    let page = vec![
        multiline_block(
            0,
            vec![("Figura 2.1 – Estrutura das redes", 8.0, false)],
            Some((90., 300., 360., 308.)),
        ),
        multiline_block(
            1,
            vec![("Fonte: pesquisa de campo", 8.0, false)],
            Some((120., 315., 330., 323.)),
        ),
        multiline_block(
            2,
            vec![("Source: Examples", 16.0, true)],
            Some((90., 450., 350., 469.)),
        ),
    ];
    let plan = structured_plan_from_records(&[page], &[6.5], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Caption);
    assert_eq!(plan[0][1].kind, BlockKind::Footnote);
    assert_eq!(plan[0][2].kind, BlockKind::Heading);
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
    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[11.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Caption);
    assert_eq!(plan[0][1].kind, BlockKind::Paragraph);
    assert_eq!(plan[0][2].kind, BlockKind::Footnote);

    let markdown = render_document_markdown_records(&[page], &[11.0], &[]);
    assert!(markdown.contains("*Figure 2. The ingestion pipeline preserves page order.*"));
    assert!(markdown.contains("> 1 This footnote explains a source constraint."));
    assert!(!markdown.contains("## Figure 2."));
}

fn kinds_of_items_under(
    size: f64,
    call: &str,
    items: [&[(&str, f64, bool, f64)]; 2],
) -> [BlockKind; 2] {
    let sentence = "The collector keeps every pause of the program short";
    let calling = [(sentence, size, false, 0.0), (call, 5.4, false, -3.5)];
    let page = vec![
        spans_block(0, &calling, 100.0),
        spans_block(1, items[0], 140.0),
        spans_block(2, items[1], 160.0),
    ];
    let plan = structured_plan_from_records(&[page], &[10.5], &[]);
    [plan[0][1].kind, plan[0][2].kind]
}

#[test]
fn a_small_numbered_item_is_a_note_only_where_a_raised_number_calls_it() {
    let young: &[_] = &[("1. The young objects are cleared at rest.", 9.0, false, 0.0)];
    let old: &[_] = &[("2. The old objects are cleared beside it.", 9.0, false, 0.0)];
    let items = [young, old];
    let both = [BlockKind::List, BlockKind::List];
    assert_eq!(kinds_of_items_under(10.5, " ", items), both);
    let first = [BlockKind::Footnote, BlockKind::List];
    assert_eq!(kinds_of_items_under(10.5, "1", items), first);
    assert_eq!(kinds_of_items_under(9.0, "1", items), first);
}

#[test]
fn the_power_in_an_item_does_not_call_the_item_below_it() {
    let square: &[_] = &[
        ("1. The cost grows with n", 9.0, false, 0.0),
        ("2", 5.4, false, -3.5),
        (" in the worst case.", 9.0, false, 0.0),
    ];
    let line: &[_] = &[("2. The cost grows with the lines.", 9.0, false, 0.0)];
    let both = [BlockKind::List, BlockKind::List];
    assert_eq!(kinds_of_items_under(10.5, " ", [square, line]), both);
}

#[test]
fn a_small_numbered_line_is_a_heading_only_in_capitals() {
    let label: &[_] = &[("3. Kernel calls the handler", 9.0, false, 0.0)];
    let title: &[_] = &[("4. THE CALL OF THE HANDLER", 9.0, false, 0.0)];
    let kinds = [BlockKind::List, BlockKind::Heading];
    assert_eq!(kinds_of_items_under(10.5, " ", [label, title]), kinds);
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

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[12.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Caption);
    assert_eq!(plan[0][1].kind, BlockKind::Table);
    assert_eq!(plan[0][2].kind, BlockKind::Footnote);

    let markdown = render_document_markdown_records(&[page], &[12.0], &[]);
    assert!(markdown.contains("*Table 1. Latency Results*"));
    assert!(markdown.contains("| Model | Latency |"));
    assert!(
        markdown.contains("> Source: benchmark run"),
        "markdown={markdown}"
    );
}

#[test]
fn a_numbered_run_in_continues_past_a_figure_on_the_next_page() {
    let mut example = multiline_block(
        0,
        vec![
            ("Example 6. Consider the dependency graph", 10., false),
            ("of this program. This graph can be", 10., false),
        ],
        None,
    );
    example.lines[0].spans = spans_block(
        0,
        &[
            ("Example 6. ", 10., false, 0.),
            ("Consider the dependency graph", 10., false, 0.),
        ],
        700.,
    )
    .lines
    .remove(0)
    .spans;
    example.lines[0].spans[0].bold = true;
    let mut labels = multiline_block(0, vec![("node one node two", 10., false)], None);
    labels.role = Some(BlockRole::FigureText);
    let caption = multiline_block(1, vec![("Figure 2: A dependency graph.", 10., false)], None);
    let tail = multiline_block(2, vec![("interpreted as a network.", 10., false)], None);
    let md = render_document_markdown_records(
        &[vec![example], vec![labels, caption, tail]],
        &[10., 10.],
        &[],
    );
    assert!(
        md.contains("This graph can be interpreted as a network."),
        "{md}"
    );
    assert!(
        md.contains("node one node two") && md.contains("*Figure 2:"),
        "{md}"
    );
}

#[test]
fn a_note_mark_after_a_formula_links_to_its_note() {
    for (text, tex, sign, wanted) in [
        ("D", "D", "", "$D$[^3] in"),
        ("x\u{27E9}", "x\\rangle", ".", "$x\\rangle$.[^3] in"),
    ] {
        let mut calling = spans_block(
            0,
            &[
                ("The value is written as ", 10.5, false, 0.0),
                (text, 10.5, true, 0.0),
                (sign, 10.5, false, 0.0),
                ("3", 6.0, false, -3.5),
                (" in the whole of the text.", 10.5, false, 0.0),
            ],
            110.0,
        );
        calling.lines[0].spans[1].tex = Some(tex.to_string());
        let note = multiline_block(
            1,
            vec![("3 It was written with a dot before.", 8.0, false)],
            Some((72.0, 560.0, 432.0, 568.0)),
        );
        let markdown = render_document_markdown_records(&[vec![calling, note]], &[10.5], &[]);
        assert!(
            markdown.contains(wanted) && markdown.contains("[^3]: It was"),
            "{markdown}"
        );
    }
}
