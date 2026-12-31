use super::*;

use oximd_core::BlockKind;

use crate::pipeline::compile::structural_toc::normalize_remaining_toc_records;
use crate::pipeline::prepare::tables::page_fragments::assemble_adjacent_page_fragments;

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

    let semantics: Vec<BlockSemantics> = page
        .iter()
        .map(|block| {
            classify_test_block(
                block.text.as_str(),
                block.raw_lines.as_slice(),
                block.line_sizes.as_slice(),
                11.0,
                0,
            )
        })
        .collect();
    let page_context = page_document_context(0, &page, semantics.as_slice());
    assert!(
        !page_context.probable_toc,
        "definition-like isolated page should not become TOC"
    );

    let markdown = render_document_markdown_records(&[page], &[11.0], &[]);
    let markdown = finalize(&markdown);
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
        "Chapter 1 explains how to set up the tools, how to convert a first file and how to check it.",
        "In Chapter 16, we look at the ways a page can hold columns and see how they differ.",
        "Chapter 18 is a reference on tables, which are compact ways of setting out figures.",
        "In Chapter 20, we finish a project and build a small converter for a whole library.",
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
fn a_running_head_over_the_contents_is_no_title() {
    let place = |top| Some((40.0, top, 240.0, top + 10.0));
    let mut head = record_block(0, "CONTENTS", vec!["CONTENTS"], place(20.0), None, 0.0);
    head.leave_out(oximd_core::LeftOutReason::RepeatedLine);
    let entry = "6 Testing ........ 58";
    let page = vec![
        head,
        record_block(1, entry, vec![entry], place(90.0), None, 0.0),
    ];

    let plan = structured_plan_from_records(&[page], &[10.0], &[]);

    assert_eq!(plan[0][0].kind, BlockKind::Furniture);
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
    let processed = apply_structured_pre_render_processors(&pages, true);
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
    let markdown = render_document_markdown_records(processed.as_slice(), &[11.0], &[]);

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
    let markdown = render_document_markdown_records(&pages, &[11.0; 4], &[]);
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
fn the_text_below_the_contents_on_their_page_stays_text() {
    let prose = [
        "In the first of these parts we set up the tools, 24",
        "and the rest of the book builds on what is made there, so that nothing is read twice.",
    ];
    let contents = [
        ("Contents", 14.0, true),
        ("1 Introduction . . . . . . . . . 1", 11.0, false),
        ("2 Getting Started . . . . . . . . 8", 11.0, false),
        ("2.1 Installing the Tools . . . . . 9", 11.0, false),
        ("2.2 A First Page . . . . . . . . . 13", 11.0, false),
        ("3 The Parts of a Page . . . . . . 24", 11.0, false),
    ];
    let page = vec![
        multiline_block(0, contents.to_vec(), Some((40.0, 50.0, 540.0, 140.0))),
        multiline_block(
            1,
            vec![("4 Conclusions 31", 11.0, true)],
            Some((40.0, 142.0, 540.0, 152.0)),
        ),
        multiline_block(
            2,
            vec![("Part 1", 11.0, true)],
            Some((40.0, 154.0, 540.0, 158.0)),
        ),
        multiline_block(
            3,
            prose.map(|line| (line, 11.0, false)).to_vec(),
            Some((40.0, 160.0, 540.0, 190.0)),
        ),
    ];
    let processed = apply_structured_pre_render_processors(&[page], true);
    let texts: Vec<&str> = (processed[0].iter())
        .map(|block| block.text.as_str())
        .collect();
    let [entries, "Part 1", kept] = texts[texts.len() - 3..] else {
        panic!("{texts:?}");
    };
    assert_eq!(kept, prose.join("\n"));
    assert!(entries.contains("2.1 Installing the Tools") && !entries.contains(". . ."));
    assert!(entries.ends_with("4 Conclusions 31"), "{entries}");
}
