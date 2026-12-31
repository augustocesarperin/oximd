use super::*;

use oximd_core::{BlockKind, BlockRole, HeadingSource};

use crate::pipeline::compile::block_semantics::heading_levels::normalize_document_heading_levels;
use crate::pipeline::compile::block_semantics::headings::looks_like_heading_line_normalized;
use crate::pipeline::compile::structured_output::build_document_outline_from_structured_pages;
use crate::pipeline::prepare::tables::page_fragments::assemble_adjacent_page_fragments;

#[test]
fn a_numbered_hanging_paragraph_keeps_its_first_line() {
    for second_line_left in [62., 98.] {
        let mut item = multiline_block(
            0,
            vec![
                ("3.4 Record the values from the North", 11., false),
                (
                    "Atlantic and compare them with the measurements",
                    11.,
                    false,
                ),
                ("that were taken last year.", 11., false),
            ],
            Some((40., 40., 306., 81.)),
        );
        for (line, bbox) in item.lines.iter_mut().zip([
            (40., 40., 306., 51.),
            (second_line_left, 55., 306., 66.),
            (62., 70., 240., 81.),
        ]) {
            line.spans[0].bbox = Some(bbox);
        }
        let plan = structured_plan_from_records(&[vec![item]], &[11.], &[]);
        assert_eq!(plan[0][0].kind, BlockKind::Paragraph, "{second_line_left}");
    }
}

#[test]
fn a_display_title_repeated_on_the_title_page_is_not_a_program() {
    let display = |lines, y: f64, size: f64| {
        let mut block = monospace_block(0, lines, Some((50., y, 400., y + 120.)));
        block.line_sizes.fill(size);
        for span in block.lines.iter_mut().flat_map(|line| &mut line.spans) {
            span.size = size;
        }
        block.role = Some(BlockRole::Code);
        block
    };
    let cover = vec![
        display(vec!["Illustrated", "Algorithms"], 70., 68.),
        multiline_block(
            1,
            vec![("DESIGN AND ANALYSIS", 14., false)],
            Some((50., 250., 400., 266.)),
        ),
        multiline_block(
            2,
            vec![("Marie Poole", 18., false)],
            Some((270., 540., 400., 560.)),
        ),
    ];
    let plan = |title| {
        let inner = vec![
            display(vec![title], 60., 24.),
            multiline_block(
                1,
                vec![(
                    "This volume follows a series of worked examples.",
                    11.,
                    false,
                )],
                Some((40., 200., 460., 215.)),
            ),
        ];
        structured_plan_from_records(&[cover.clone(), inner], &[14., 11.], &[])
    };

    let confirmed = plan("Illustrated Algorithms");
    assert_eq!(
        confirmed[0][0].heading_text.as_deref(),
        Some("Illustrated Algorithms")
    );
    assert_eq!(confirmed[0][0].heading_level, Some(1));
    assert_eq!(confirmed[0][1].kind, BlockKind::Paragraph);
    assert_eq!(confirmed[0][2].kind, BlockKind::Paragraph);
    assert_ne!(confirmed[1][0].kind, BlockKind::Code);
    assert_eq!(plan("Illustrated Examples")[0][0].kind, BlockKind::Code);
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
    let markdown = render_document_markdown_records(&[page], &[10.0], &[]);
    assert!(
        markdown.contains("### 4.2.1 Locking in the Scheduler\n\nTo guard the run queue"),
        "{markdown}"
    );
}

#[test]
fn a_date_line_is_not_a_heading() {
    assert!(!looks_like_heading_line_normalized("Mar 10, 2026"));
    assert!(!looks_like_heading_line_normalized("2026-03-10"));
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
    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[11.0], &[]);
    assert_ne!(plan[0][0].kind, BlockKind::Heading, "{plan:?}");
}

#[test]
fn render_document_promotes_leading_heading_line_with_paragraph_tail() {
    let page = vec![multiline_block(
        0,
        vec![
            ("FORWARD", 16.8, true),
            (
                "We are glad that you have chosen to join us in learning how documents are converted.",
                12.0,
                false,
            ),
            (
                "Document layout problems are the hardest part to settle among all the parts of a converter.",
                12.0,
                false,
            ),
        ],
        Some((72.0, 70.0, 522.0, 180.0)),
    )];

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[12.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading);
    assert!(plan[0][0].heading_level.is_some());
    assert_eq!(plan[0][0].heading_text.as_deref(), Some("FORWARD"));
    assert_eq!(plan[0][0].heading_line_count, 1);

    let markdown = render_document_markdown_records(&[page], &[12.0], &[]);
    assert!(
        markdown.starts_with("# FORWARD\n\nWe are glad")
            || markdown.starts_with("## FORWARD\n\nWe are glad")
    );
    assert!(markdown.contains("Document layout problems are the hardest part"));
}

#[test]
fn render_document_promotes_multiline_chapter_heading_with_paragraph_tail() {
    let page = vec![multiline_block(
        0,
        vec![
            ("CHAPTER 1: READ FROM ONE TO THOUSANDS OF", 16.8, true),
            ("USERS", 16.8, true),
            (
                "Building a reader that handles thousands of pages is hard, and it is work that calls for steady checking.",
                12.0,
                false,
            ),
        ],
        Some((72.0, 70.0, 522.0, 180.0)),
    )];

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[12.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading);
    assert_eq!(
        plan[0][0].heading_text.as_deref(),
        Some("CHAPTER 1: READ FROM ONE TO THOUSANDS OF USERS")
    );
    assert_eq!(plan[0][0].heading_line_count, 2);

    let markdown = render_document_markdown_records(&[page], &[12.0], &[]);
    assert!(
        markdown.contains("# CHAPTER 1: READ FROM ONE TO THOUSANDS OF USERS")
            || markdown.contains("## CHAPTER 1: READ FROM ONE TO THOUSANDS OF USERS")
    );
    assert!(markdown.contains("Building a reader that handles thousands of pages is hard"));
}

#[test]
fn build_document_outline_collects_heading_blocks() {
    let outline = build_document_outline_from_structured_pages(&[StructuredPageOut {
        images: Vec::new(),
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
                continuation_sources: Vec::new(),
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
                continuation_sources: Vec::new(),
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
        vec![BlockSemantics {
            kind: BlockKind::Heading,
            heading_level: Some(2),
            heading_text: Some("Chapter 1".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
        vec![BlockSemantics {
            kind: BlockKind::Heading,
            heading_level: Some(4),
            heading_text: Some("Background".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
        vec![BlockSemantics {
            kind: BlockKind::Heading,
            heading_level: Some(3),
            heading_text: Some("Details".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
    ];
    let page_contexts = vec![PageDocumentContext::default(); 3];

    normalize_document_heading_levels(semantics.as_mut_slice(), page_contexts.as_slice());

    assert_eq!(semantics[0][0].heading_level, Some(1));
    assert_eq!(semantics[1][0].heading_level, Some(2));
    assert_eq!(semantics[2][0].heading_level, Some(2));
}

#[test]
fn normalize_document_heading_levels_ignores_toc_pages() {
    let mut semantics = vec![
        vec![BlockSemantics {
            kind: BlockKind::Heading,
            heading_level: Some(5),
            heading_text: Some("Contents".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
        vec![BlockSemantics {
            kind: BlockKind::Heading,
            heading_level: Some(3),
            heading_text: Some("Chapter 1".to_string()),
            heading_line_count: 1,
            heading_source: None,
        }],
    ];
    let page_contexts = vec![
        PageDocumentContext {
            probable_toc: true,
            ..PageDocumentContext::default()
        },
        PageDocumentContext::default(),
    ];

    normalize_document_heading_levels(semantics.as_mut_slice(), page_contexts.as_slice());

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

    let semantics = classify_test_block(
        page[0].text.as_str(),
        page[0].raw_lines.as_slice(),
        page[0].line_sizes.as_slice(),
        12.0,
        0,
    );
    assert_eq!(semantics.kind, BlockKind::Heading);
    assert_eq!(semantics.heading_text.as_deref(), Some("1. Overview"));

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[12.0], &[]);
    assert_eq!(plan[0][0].kind, BlockKind::Heading);
    assert_eq!(plan[0][0].heading_text.as_deref(), Some("1. Overview"));
    assert_eq!(plan[0][0].heading_level, Some(1));

    let markdown = render_document_markdown_records(&[page], &[12.0], &[]);
    assert!(
        markdown.contains("## 1. Overview") || markdown.contains("# 1. Overview"),
        "markdown={markdown}"
    );
}

fn heading_levels_of(titles: &[(&str, f64)], on_its_own_page: bool) -> Vec<(String, usize)> {
    let body = "The engine was run for an hour at each speed, and the heat was written down.";
    let mut blocks = Vec::new();
    for &(text, size) in titles {
        blocks.push(vec![(text, size, true)]);
        blocks.push(vec![(body, 10.0, false); 4]);
    }
    let mut page: Vec<StructuredBlockRecord> = blocks
        .into_iter()
        .enumerate()
        .map(|(index, lines)| {
            let top = 60.0 + index as f64 * 60.0;
            multiline_block(index, lines, Some((72.0, top, 522.0, top + 50.0)))
        })
        .collect();
    let pages = if on_its_own_page {
        let sections = page.split_off(2);
        page.truncate(1);
        vec![page, sections]
    } else {
        vec![page]
    };
    let sizes = vec![10.0; pages.len()];
    structured_plan_from_records(&pages, &sizes, &[])
        .into_iter()
        .flatten()
        .filter_map(|block| block.heading_text.zip(block.heading_level))
        .collect()
}

#[test]
fn titles_set_alike_rank_alike_where_no_larger_one_comes_before_them() {
    let titles = [
        ("Engines at Work", 24.0),
        ("Cold Starts", 13.0),
        ("Warm Starts", 13.0),
        ("Fuel", 17.0),
        ("Coal", 13.0),
        ("Oil", 13.0),
    ];
    let levels = heading_levels_of(&titles, false).into_iter();
    let levels: Vec<usize> = levels.map(|(_, level)| level).collect();
    assert_eq!(levels, [1, 2, 2, 2, 3, 3]);
}

#[test]
fn titles_set_alike_rank_alike_with_numbered_ones_between_them() {
    let titles = [
        ("Engines", 2),
        ("1.1 Cold Starts", 2),
        ("Fuel", 2),
        ("2.1 Coal", 2),
        ("Appendices", 1),
    ];
    let titles = titles.map(|(text, level)| {
        BlockSemantics::heading(level, text.to_string(), 1, HeadingSource::Style)
    });
    let mut pages = [titles.to_vec()];

    normalize_document_heading_levels(&mut pages, &[PageDocumentContext::default()]);

    let levels = pages[0].iter().filter_map(|title| title.heading_level);
    assert_eq!(levels.collect::<Vec<_>>(), [1, 2, 1, 2, 1]);
}

#[test]
fn sections_rank_under_the_title_that_opens_the_text() {
    let sections = [("1. Introduction", 12.0), ("1.1 Earlier engines", 11.0)];
    let levels_under = |title, size, on_its_own_page| {
        let titles = [&[(title, size)][..], &sections].concat();
        let levels = heading_levels_of(&titles, on_its_own_page);
        let of = |text: &str| {
            levels
                .iter()
                .find(|(title, _)| title == text)
                .map(|found| found.1)
        };
        [of(title), of("1. Introduction"), of("1.1 Earlier engines")]
    };
    assert_eq!(
        levels_under("A Study of Small Engines", 17.0, false),
        [Some(1), Some(2), Some(3)]
    );
    assert_eq!(
        levels_under("Preface", 12.0, false),
        [Some(1), Some(1), Some(2)],
        "a heading set like the sections"
    );
    assert_eq!(
        levels_under("3 Training Details", 17.0, false),
        [Some(1), Some(1), Some(2)],
        "a section with its number"
    );
    assert_eq!(
        levels_under("A Study of Small Engines", 17.0, true)[1..],
        [Some(1), Some(2)],
        "a title page"
    );
}

#[test]
fn classify_block_does_not_promote_roman_page_label_to_heading() {
    let semantics = classify_test_block("xxxi", &[String::from("xxxi")], &[16.0], 11.0, 2);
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
    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[11.0], &[]);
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

    let semantics_before = classify_test_block(
        page_three[0].text.as_str(),
        page_three[0].raw_lines.as_slice(),
        page_three[0].line_sizes.as_slice(),
        12.0,
        2,
    );
    assert_eq!(semantics_before.kind, BlockKind::Paragraph);

    let pages = vec![page_one.clone(), page_two.clone(), page_three.clone()];
    let plan = structured_plan_from_records(&pages, &[12.0, 12.0, 12.0], &[]);
    assert_eq!(plan[2][0].kind, BlockKind::Heading);
    assert_eq!(
        plan[2][0].heading_text.as_deref(),
        Some("Implementation Details")
    );
    assert_eq!(plan[2][0].heading_line_count, 1);

    let markdown = render_document_markdown_records(&pages, &[12.0, 12.0, 12.0], &[]);
    assert!(
        markdown.contains("## Implementation Details")
            || markdown.contains("# Implementation Details"),
        "markdown={markdown}"
    );
}

#[test]
fn a_title_that_opens_several_pages_is_a_heading_on_each() {
    use crate::test_pdf::{Font, pdf_of_pages, text};

    let pages: Vec<_> = (1..=12)
        .map(|page| {
            let opens_with_a_title = matches!(page, 3 | 6 | 10);
            (0..30)
                .map(|line| {
                    let baseline = 66.0 + 14.0 * f64::from(line);
                    if line == 0 && opens_with_a_title {
                        return text(Font::HelveticaBold, 13.0, 72.0, baseline, "Summary");
                    }
                    let words = format!("Line {line} of page {page} carries ordinary prose.");
                    text(Font::Helvetica, 11.0, 72.0, baseline, words)
                })
                .collect::<Vec<_>>()
        })
        .collect();

    let markdown = markdown_of_pdf(&pdf_of_pages(&pages), Options::default());

    assert_eq!(markdown.matches("# Summary\n").count(), 3, "{markdown}");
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

    let semantics = classify_test_block(
        page[0].text.as_str(),
        page[0].raw_lines.as_slice(),
        page[0].line_sizes.as_slice(),
        11.0,
        0,
    );
    assert_eq!(semantics.kind, BlockKind::Heading);
    assert_eq!(semantics.heading_line_count, 1);
}

#[test]
fn a_line_with_a_formula_is_no_half_of_a_title() {
    let line = |text: &str, top: f64| StructuredBlockRecord {
        bbox: Some((24.0, top, 170.0, top + 20.0)),
        ..StructuredBlockRecord::of_plain_lines(vec![text.to_string()], 18.0)
    };
    let mut formula = line("The L2 Norm", 42.0);
    formula.lines[0].spans[0].tex = Some("L^{2}".to_string());

    let page = assemble_adjacent_page_fragments(vec![line("Bounds for", 20.0), formula.clone()]);

    assert_eq!(page.len(), 2);
    assert_eq!(page[1].lines, formula.lines);
}

#[test]
fn lpi_like_prose_fragment_is_not_classified_as_heading() {
    let text = "80386 was the primary goal of the Linux kernel developers-";
    let semantics = classify_test_block(text, &[String::from(text)], &[11.0], 11.0, 50);
    assert_ne!(semantics.kind, BlockKind::Heading, "{semantics:?}");
}

#[test]
fn numbered_gnu_project_heading_kept_with_numbering_source() {
    let text = "1.2.1 The GNU Project";
    let semantics = classify_test_block(text, &[String::from(text)], &[14.0], 11.0, 49);
    assert_eq!(semantics.kind, BlockKind::Heading);
    assert_eq!(semantics.heading_level, Some(3));
    assert_eq!(semantics.heading_source, Some(HeadingSource::Numbering));
}

#[test]
fn a_long_numbered_sentence_is_text_and_an_appendix_without_a_letter_has_a_title() {
    let level = |lines: &[&str]| {
        let raw_lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        let sizes = vec![11.0; lines.len()];
        classify_test_block(&raw_lines.join("\n"), &raw_lines, &sizes, 11.0, 9).heading_level
    };
    let aim = [
        "7.4 By 2040, considerably reduce household consumption through metering,",
        "maintenance, refurbishment and reuse",
    ];
    assert_eq!(level(&aim), None);
    assert_eq!(
        level(&["Appendix List of Pumps Named in the Report"]),
        Some(1)
    );
    assert_eq!(level(&["Appendix B of the report names the pumps"]), None);
}

fn with_code(mut block: StructuredBlockRecord, parts: &[(&str, bool)]) -> StructuredBlockRecord {
    let whole = block.lines[0].spans[0].clone();
    block.lines[0].spans = parts
        .iter()
        .map(|&(part, is_code)| StructuredSpanRecord {
            text: part.to_string(),
            bold: whole.bold && !is_code,
            is_monospace: is_code,
            bbox: None,
            ..whole.clone()
        })
        .collect();
    block.text = parts.iter().map(|(part, _)| *part).collect();
    block.lines[0].text = block.text.clone();
    block.raw_lines = vec![block.text.clone()];
    block
}

#[test]
fn a_title_keeps_its_words_in_the_code_font_marked() {
    let title_of = |parts: &[(&str, bool)]| {
        let title = set_lines(0, &["Title"], 16.0, true, (72.0, 60.0, 300.0));
        let page = vec![
            with_code(title, parts),
            set_lines(1, &RUNNING_TEXT, 10.0, false, (72.0, 90.0, 432.0)),
        ];
        let markdown = render_document_markdown_records(&[page], &[10.0], &[]);
        markdown.lines().next().unwrap_or_default().to_string()
    };
    let two_names = [
        ("Paths with ", false),
        ("use", true),
        (" and  ", false),
        ("a  b", true),
    ];
    assert_eq!(title_of(&two_names), "# Paths with `use` and `a b`");
    assert_eq!(title_of(&[("Paths", true)]), "# Paths");
}

#[test]
fn a_bold_title_may_hold_words_in_the_code_font() {
    let kind_of = |line: &[(&str, bool)]| {
        let title = set_lines(0, &["The Guide"], 16.0, true, (72.0, 60.0, 300.0));
        let bold = set_lines(2, &["Line"], 10.0, true, (72.0, 170.0, 300.0));
        let prose = |index, top| set_lines(index, &RUNNING_TEXT, 10.0, false, (72.0, top, 500.0));
        let page = vec![
            title,
            prose(1, 100.0),
            with_code(bold, line),
            prose(3, 200.0),
            prose(4, 270.0),
        ];
        structured_plan_from_records(&[page], &[10.0], &[])[0][2].kind
    };
    for title in [
        &[("Using ", false), ("Box<T>", true), (" on the Heap", false)][..],
        &[("while let", true), (" Loops", false)],
    ] {
        assert_eq!(kind_of(title), BlockKind::Heading, "{title:?}");
    }
    for text in [
        &[("Default: ", false), ("true", true)][..],
        &[("Listing 4-2: ", false), ("main", true), (" loops", false)],
        &[("cargo build", true)],
        &[("while the tasks run", false)],
    ] {
        assert_ne!(kind_of(text), BlockKind::Heading, "{text:?}");
    }
}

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

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[10.0], &[]);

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

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[10.0], &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Paragraph);
    assert_eq!(plan[0][3].section_path, ["Why Construction Matters"]);
}

#[test]
fn a_label_in_the_margin_of_page_after_page_is_left_out_beside_a_drawing_too() {
    let page = |label: &str, no_title: Option<NoTitle>| {
        let mut label = set_lines(2, &[label], 5.5, true, (133.0, 140.0, 163.0));
        label.no_title = no_title;
        vec![
            set_lines(0, &["Points"], 16.0, true, (178.0, 60.0, 420.0)),
            set_lines(1, &RUNNING_TEXT, 10.0, false, (178.0, 90.0, 536.0)),
            label,
            set_lines(3, &RUNNING_TEXT, 10.0, false, (178.0, 142.0, 536.0)),
            set_lines(4, &RUNNING_TEXT, 10.0, false, (178.0, 190.0, 536.0)),
        ]
    };
    let pages = [
        page("Key Points", None),
        page("Key Points", None),
        page("Key Points", Some(NoTitle::DrawingLabel)),
        page("Key Points", None),
        page("Old Server", Some(NoTitle::DrawingLabel)),
    ];

    let plan = structured_plan_from_records(&pages, &[10.0; 5], &[]);

    let kinds: Vec<BlockKind> = plan.iter().map(|page| page[2].kind).collect();
    let (name, running) = kinds.split_last().unwrap();
    assert_eq!(running, [BlockKind::Furniture; 4]);
    assert_eq!(*name, BlockKind::Paragraph);
}

#[test]
fn a_title_hung_in_the_margin_at_full_size_stays_a_title() {
    let page = vec![
        set_lines(0, &["Overview"], 16.0, true, (40.0, 60.0, 150.0)),
        set_lines(1, &RUNNING_TEXT, 10.0, false, (178.0, 60.0, 536.0)),
        set_lines(2, &["Details"], 13.0, true, (40.0, 140.0, 150.0)),
        set_lines(3, &RUNNING_TEXT, 10.0, false, (178.0, 140.0, 536.0)),
    ];

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[10.0], &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Heading);
    assert_eq!(plan[0][3].section_path, ["Overview", "Details"]);
}

type PrintedTitle = (&'static str, f64, bool, Option<usize>);

fn titles_over_text(
    titles: &[PrintedTitle],
) -> (StructuredPageRecord, Vec<oximd_pdf::PdfOutlineEntry>) {
    let page = titles
        .iter()
        .zip(0..)
        .flat_map(|(&(title, size, bold, _), at)| {
            let (index, y) = (2 * at, 40.0 + 60.0 * at as f64);
            let text_box = (72.0, y + 20.0, 432.0);
            [
                set_lines(index, &[title], size, bold, (72.0, y, 300.0)),
                set_lines(index + 1, &RUNNING_TEXT, 10.0, false, text_box),
            ]
        });
    let bookmarks = titles.iter().filter_map(|&(title, .., level)| {
        Some(oximd_pdf::PdfOutlineEntry {
            title: title.to_string(),
            level: level?,
            page: Some(1),
        })
    });
    (page.collect(), bookmarks.collect())
}

fn levels_on(page: StructuredPageRecord, bookmarks: &[oximd_pdf::PdfOutlineEntry]) -> Vec<usize> {
    let plan = structured_plan_from_records(&[page], &[10.0], bookmarks);
    let levels = plan[0].iter().filter_map(|block| block.heading_level);
    levels.collect()
}

#[test]
fn a_title_without_a_bookmark_ranks_by_its_print_in_the_section_it_stands_in() {
    let titles = [
        (("Foundations", 24.0, true, Some(1)), 1),
        (("The Problem of Delivery", 24.0, true, Some(2)), 2),
        (("Common Patterns", 16.0, true, Some(3)), 3),
        (("Deploying by Hand", 13.0, true, None), 4),
        (("Working from a List", 11.5, true, None), 5),
        (("Deploying Late", 13.0, true, None), 4),
        (("Common Remedies", 16.0, true, None), 3),
        (("Deploying by Script", 13.0, true, None), 4),
        (("A Second Look", 24.0, true, Some(2)), 2),
        (("What Remains to Be Done", 16.0, true, None), 3),
        (
            ("1. Write a script for your own project", 11.5, true, None),
            4,
        ),
        (("3 Results", 24.0, true, Some(2)), 2),
        (("3.1 Speed", 16.0, true, Some(3)), 3),
        (("3.2 Memory", 16.0, true, None), 3),
        (("Costs", 24.0, true, Some(2)), 2),
        (("4.1 The Price of an Hour", 16.0, false, None), 3),
        (("Further Reading", 16.0, true, None), 3),
        (("The Price of a Day", 16.0, true, Some(3)), 3),
        (("What Nobody Counts", 24.0, true, None), 2),
        (("Lost Hours", 16.0, true, None), 3),
    ];
    let (page, bookmarks) = titles_over_text(&titles.map(|(title, _)| title));
    assert_eq!(levels_on(page, &bookmarks), titles.map(|(_, level)| level));
}

#[test]
fn a_title_in_small_capitals_is_as_large_as_its_capitals() {
    let (mut page, bookmarks) = titles_over_text(&[
        ("Foundations", 24.0, true, Some(1)),
        ("THE ROAD AHEAD", 11.5, false, Some(2)),
        ("First Steps", 12.0, true, None),
    ]);
    let small = &mut page[2].lines[0].spans;
    let mut capital = small[0].clone();
    capital.text = small[0].text.drain(..1).collect();
    capital.size = 14.5;
    small.insert(0, capital);

    assert_eq!(levels_on(page, &bookmarks), [1, 2, 3]);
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

    let plan = structured_plan_from_records(std::slice::from_ref(&page), &[10.0], &[]);

    assert_eq!(plan[0][2].kind, BlockKind::Heading);
    assert_eq!(
        plan[0][3].section_path,
        ["The Long Road", "Second Thoughts"]
    );
}
