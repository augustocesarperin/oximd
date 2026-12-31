use oximd_core::{
    Bbox, BlockKind, BlockRole, MathKind, NoTitle, StructuredBlockOut, StructuredBlockRecord,
    StructuredLineOut, StructuredLineRecord, StructuredPageOut, StructuredPageRecord,
    StructuredSpanOut, page_mark,
};
use oximd_pdf::ExportedImage;

use crate::pipeline::compile::joined_paragraphs::{
    RenderedBlock, join_paragraph_continuations, type_sizes,
};
use crate::pipeline::compile::listings::ListingTurn;
use crate::pipeline::compile::page_markdown::{
    join_rendered_pages, place_images, render_page_blocks,
};
use crate::pipeline::compile::page_plan::PlannedBlock;

use super::*;

fn block(kind: BlockKind, lines: &[&str]) -> RenderedBlock {
    RenderedBlock {
        kind,
        figure_text: false,
        opens_a_caption: false,
        source: None,
        bbox: None,
        type_sizes: None,
        lines: lines.iter().map(|line| (*line).to_owned()).collect(),
    }
}

fn placed(kind: BlockKind, text: &str, bbox: Bbox) -> RenderedBlock {
    RenderedBlock {
        bbox: Some(bbox),
        ..block(kind, &[text, ""])
    }
}

fn image(path: &str, bbox: Bbox) -> ExportedImage {
    ExportedImage {
        bbox,
        path: path.to_owned(),
    }
}

#[test]
fn a_formula_among_words_is_exported_as_the_line_reads_now() {
    let line = StructuredLineRecord {
        text: "E = mc^2 holds here".to_string(),
        spans: Vec::new(),
        math_kind: Some(MathKind::Inline),
        math_tex: Some("E = mc^2 holds h-".to_string()),
    };
    let output = line_output(&line, BlockKind::Paragraph);
    assert_eq!(output.math_tex.as_deref(), Some("E = mc^2 holds here"));
}

#[test]
fn the_items_of_a_list_stand_under_each_other() {
    let first = vec![
        block(BlockKind::Paragraph, &["It needs:", ""]),
        block(BlockKind::List, &["- a compiler", ""]),
        block(BlockKind::Paragraph, &[""]),
        block(BlockKind::List, &["- a linker", ""]),
    ];
    let second = vec![
        block(BlockKind::List, &["- a debugger", ""]),
        block(BlockKind::Paragraph, &["Then run it.", ""]),
    ];
    assert_eq!(
        join_rendered_pages(&[first, second], false).trim_end(),
        "It needs:\n\n- a compiler\n- a linker\n- a debugger\n\nThen run it."
    );
}

#[test]
fn a_page_is_marked_above_the_first_text_that_starts_on_it() {
    let words = |text: &str| vec![block(BlockKind::Paragraph, &[text, ""])];
    let carried_over = block(BlockKind::Paragraph, &[""]);
    let mut third = words("Then run it.");
    third.insert(0, carried_over);
    let pages = [words("Unpack it."), Vec::new(), third];
    let marked = join_rendered_pages(&pages, true);
    assert_eq!(
        marked.trim_end(),
        "<!-- page 1 -->\nUnpack it.\n\n\n<!-- page 3 -->\nThen run it."
    );
    let bare = [1, 3].iter().fold(marked, |text, page| {
        text.replace(&format!("{}\n", page_mark(*page)), "")
    });
    assert_eq!(bare, join_rendered_pages(&pages, false));
}

#[test]
fn a_blank_line_parts_an_item_from_text_that_is_none() {
    let page = vec![
        block(
            BlockKind::List,
            &["1. Unpack it.\n\nThis takes a while.", ""],
        ),
        block(BlockKind::List, &["2. Build it.", ""]),
    ];
    assert_eq!(
        join_rendered_pages(&[page], false).trim_end(),
        "1. Unpack it.\n\nThis takes a while.\n\n2. Build it."
    );
}

#[test]
fn exported_image_links_encode_file_names_not_url_syntax() {
    let mut page = Vec::new();
    let path = "Livro #2 (50%)_assets/img_001_01.png";
    place_images(&mut page, &[image(path, (10., 10., 20., 20.))]);
    assert_eq!(
        markdown(&[page]),
        ["![](Livro%20%232%20%2850%25%29_assets/img_001_01.png)"]
    );
}

#[test]
fn image_rows_read_left_to_right_despite_vertical_jitter() {
    let mut page = Vec::new();
    place_images(
        &mut page,
        &[
            image("D", (80., 79., 130., 130.)),
            image("B", (80., 19.996, 130., 71.)),
            image("C", (20., 80., 70., 130.)),
            image("A", (20., 20., 70., 70.)),
        ],
    );
    assert_eq!(markdown(&[page]), ["![](A)", "![](B)", "![](C)", "![](D)"]);
}

#[test]
fn an_image_goes_before_the_first_block_below_it_in_its_column() {
    let mut page = vec![
        placed(
            BlockKind::Paragraph,
            "Left above.",
            (50.0, 100.0, 290.0, 140.0),
        ),
        placed(BlockKind::Caption, "Figure 1.", (50.0, 400.0, 290.0, 420.0)),
        placed(
            BlockKind::Paragraph,
            "Right column.",
            (310.0, 100.0, 550.0, 600.0),
        ),
    ];
    let figure = image("doc_assets/img_001_01.png", (60.0, 160.0, 280.0, 390.0));
    let wide = image("doc_assets/img_001_02.png", (50.0, 650.0, 550.0, 750.0));
    place_images(&mut page, &[wide, figure]);
    assert_eq!(
        markdown(&[page]),
        [
            "Left above.",
            "![](doc_assets/img_001_01.png)",
            "Figure 1.",
            "Right column.",
            "![](doc_assets/img_001_02.png)",
        ]
    );
}

fn markdown(pages: &[Vec<RenderedBlock>]) -> Vec<String> {
    pages
        .iter()
        .flatten()
        .flat_map(|block| block.lines.clone())
        .filter(|line| !line.is_empty())
        .collect()
}

fn paragraph_plan() -> PlannedBlock {
    PlannedBlock {
        kind: BlockKind::Paragraph,
        heading_level: None,
        heading_line_count: 0,
        heading_text: None,
        heading_source: None,
        section_path: Vec::new(),
        section_title: None,
        section_level: None,
    }
}

#[test]
fn rows_of_numbers_in_an_image_do_not_become_one_sentence() {
    let lines = ["2 × 5=10", "2 × 6=12", "2 × 7=14"];
    let mut page = vec![StructuredBlockRecord {
        text: lines.join("\n"),
        lines: lines
            .iter()
            .map(|s| StructuredLineRecord {
                text: s.to_string(),
                ..Default::default()
            })
            .collect(),
        role: Some(BlockRole::FigureText),
        ..Default::default()
    }];
    let plan = vec![paragraph_plan()];
    let rendered = |page: &StructuredPageRecord| {
        markdown(&[render_page_blocks(
            page,
            Some(&plan),
            &ListingTurn::default(),
            false,
        )])
    };
    assert_eq!(
        rendered(&page),
        ["```text", lines[0], lines[1], lines[2], "```"]
    );
    page[0].role = None;
    assert!(!rendered(&page).iter().any(|line| line.starts_with("```")));
}

#[test]
fn figure_labels_keep_their_role_in_search_and_export() {
    let label = StructuredBlockRecord {
        role: Some(BlockRole::FigureText),
        text: "Temperature: 10, 20, 30".into(),
        ..Default::default()
    };
    let plan = paragraph_plan();
    let out = build_structured_block_output_records(0, &label, &plan, &[]).unwrap();
    assert_eq!(out.semantic_role.as_deref(), Some("figure_text"));
    assert!(reading_block(&out).figure_text);
}

#[test]
fn text_read_from_a_picture_neither_takes_nor_gives_a_continuation() {
    let mut pages = vec![vec![
        block(BlockKind::Paragraph, &["The model has", ""]),
        RenderedBlock {
            figure_text: true,
            ..block(BlockKind::Paragraph, &["Output layers", ""])
        },
        block(BlockKind::Paragraph, &["stacked blocks of attention.", ""]),
    ]];

    join_paragraph_continuations(&mut pages);

    assert_eq!(
        markdown(&pages),
        vec![
            "The model has stacked blocks of attention.",
            "Output layers"
        ]
    );
}

fn out_block(page: usize, kind: BlockKind, text: &str) -> StructuredBlockOut {
    StructuredBlockOut {
        id: format!("p{page}-{text}"),
        continuation_sources: Vec::new(),
        page,
        block: 1,
        kind,
        text: text.to_string(),
        lines: Vec::new(),
        heading_level: None,
        heading_line_count: 0,
        bbox: None,
        table: None,
        section_path: None,
        section_title: None,
        section_level: None,
        semantic_role: None,
        heading_source: None,
    }
}

fn out_page(page: usize, blocks: Vec<StructuredBlockOut>) -> StructuredPageOut {
    StructuredPageOut {
        images: Vec::new(),
        page,
        body_size: 10.0,
        text: String::new(),
        blocks,
    }
}

#[test]
fn a_sentence_goes_on_past_the_labels_of_a_drawing() {
    let whole = "The sender puts a segment into the network and waits for an answer.";
    let (start, end) = whole.split_at(whole.find("and").unwrap());
    let page: StructuredPageRecord = [
        (start.trim_end(), None),
        ("RTT", Some(NoTitle::DrawingLabel)),
        (end, None),
    ]
    .into_iter()
    .map(|(text, no_title)| StructuredBlockRecord {
        no_title,
        ..StructuredBlockRecord::of_plain_lines(vec![text.to_owned()], 10.0)
    })
    .collect();
    let plan = vec![paragraph_plan(), paragraph_plan(), paragraph_plan()];
    let blocks = page
        .iter()
        .zip(&plan)
        .map(|(block, plan)| build_structured_block_output_records(0, block, plan, &[]).unwrap())
        .collect();

    let mut rendered = [render_page_blocks(
        &page,
        Some(&plan),
        &ListingTurn::default(),
        false,
    )];
    join_paragraph_continuations(&mut rendered);
    let mut json = [out_page(1, blocks)];
    join_structured_continuations(&mut json);

    assert_eq!(markdown(&rendered), [whole, "RTT"]);
    assert_eq!(json[0].blocks[0].text, whole);
}

#[test]
fn the_json_reads_a_paragraph_across_the_page_as_the_markdown_does() {
    let mut pages = vec![
        out_page(
            1,
            vec![out_block(
                1,
                BlockKind::Paragraph,
                "The cache keeps the\nmost",
            )],
        ),
        out_page(
            2,
            vec![
                out_block(2, BlockKind::Furniture, "Chapter 2 Caching 41"),
                out_block(2, BlockKind::Paragraph, "recent entries in memory."),
                out_block(2, BlockKind::Heading, "Eviction"),
            ],
        ),
    ];

    join_structured_continuations(&mut pages);

    assert_eq!(
        pages[0].blocks[0].text,
        "The cache keeps the most recent entries in memory."
    );
    assert_eq!(pages[1].blocks[1].text, "");
    let sources = &pages[0].blocks[0].continuation_sources;
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].page, 2);
    assert_eq!(sources[0].block_id, pages[1].blocks[1].id);
    assert_eq!(pages[1].blocks[2].text, "Eviction");
    assert_eq!(pages[1].blocks[0].text, "Chapter 2 Caching 41");
}

#[test]
fn the_json_keeps_a_listing_between_the_halves_of_its_sentence() {
    let at = |kind, text: &str, size: f64, top: f64| {
        let bbox = Some(vec![50.0, top, 290.0, top + 20.0]);
        let span = StructuredSpanOut {
            text: text.to_string(),
            size,
            bold: false,
            italic: false,
            bbox: bbox.clone(),
        };
        StructuredBlockOut {
            bbox,
            lines: vec![StructuredLineOut {
                text: text.to_string(),
                spans: vec![span],
                math_kind: None,
                math_tex: None,
            }],
            ..out_block(1, kind, text)
        }
    };
    let texts = [
        "The shortest form of the call is",
        "cache.read(key, None)",
        "which returns nothing for a missing key.",
    ];
    let blocks = vec![
        at(BlockKind::Paragraph, texts[0], 11.0, 600.0),
        at(BlockKind::Code, texts[1], 9.0, 630.0),
        at(BlockKind::Paragraph, texts[2], 11.0, 660.0),
    ];
    let mut pages = vec![out_page(1, blocks)];
    join_structured_continuations(&mut pages);
    let read: Vec<&str> = pages[0].blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(read, texts);
}

#[test]
fn a_captioned_float_at_the_page_turn_can_interrupt_a_word() {
    let mut pages = vec![
        vec![block(
            BlockKind::Paragraph,
            &["Readers interact and writers also in-", ""],
        )],
        vec![
            block(BlockKind::Table, &["| A | B |", ""]),
            block(BlockKind::Caption, &["Table 2: Events", ""]),
            block(BlockKind::Paragraph, &["teract with the host.", ""]),
        ],
    ];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        [
            "Readers interact and writers also interact with the host.",
            "| A | B |",
            "Table 2: Events"
        ]
    );
}

#[test]
fn a_paragraph_continues_past_a_figure_on_the_next_page() {
    let mut pages = vec![
        vec![
            block(BlockKind::Paragraph, &["The cache keeps the", ""]),
            block(BlockKind::Caption, &["*Figure 1. Cache layout.*", ""]),
        ],
        vec![block(
            BlockKind::Paragraph,
            &["most recent entries in memory.", ""],
        )],
    ];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        [
            "The cache keeps the most recent entries in memory.",
            "*Figure 1. Cache layout.*"
        ]
    );
}

#[test]
fn a_paragraph_continues_past_the_footnotes_of_its_page() {
    let mut pages = vec![
        vec![
            block(BlockKind::Paragraph, &["The cache keeps the", ""]),
            block(
                BlockKind::Footnote,
                &[
                    "> 1 Entries expire after an hour",
                    "> unless a writer renews them",
                    "",
                ],
            ),
        ],
        vec![block(
            BlockKind::Paragraph,
            &["most recent entries in memory.", ""],
        )],
    ];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        [
            "The cache keeps the most recent entries in memory.",
            "> 1 Entries expire after an hour",
            "> unless a writer renews them"
        ]
    );
}

fn sized(text: &str, size: f64) -> RenderedBlock {
    RenderedBlock {
        type_sizes: Some((size, size)),
        ..block(BlockKind::Paragraph, &[text, ""])
    }
}

#[test]
fn a_rights_notice_does_not_cut_a_parenthetical_reference_across_columns() {
    let mut left = sized("This result is reproduced in later work (Doe et al.", 10.);
    left.bbox = Some((50., 600., 290., 660.));
    let mut notice = sized("Copyright © 2001. All rights reserved.", 9.);
    notice.bbox = Some((50., 675., 290., 696.));
    let mut right = sized("2000; Lee 2001). The next sentence follows.", 10.);
    right.bbox = Some((320., 100., 550., 150.));
    let mut pages = vec![vec![left, notice, right]];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        [
            "This result is reproduced in later work (Doe et al. 2000; Lee 2001). The next sentence follows.",
            "Copyright © 2001. All rights reserved."
        ]
    );

    let mut separate = vec![vec![
        sized("This result was confirmed by Doe et al.", 10.),
        sized("Copyright © 2001. All rights reserved.", 9.),
        sized("2000; Lee 2001). The next sentence follows.", 10.),
    ]];
    join_paragraph_continuations(&mut separate);
    assert_eq!(markdown(&separate).len(), 3);
}

#[test]
fn a_paragraph_continues_past_notes_set_in_smaller_type() {
    let mut pages = vec![
        vec![
            sized("The cache keeps the", 11.0),
            sized("3 An entry is a row and its", 9.0),
        ],
        vec![
            sized("most recent entries in memory until", 11.0),
            sized("more rows need their place, and then", 11.0),
            sized("key, kept side by side.", 9.0),
        ],
        vec![sized("it drops the oldest.", 11.0)],
    ];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        [
            "The cache keeps the most recent entries in memory until more rows need their \
                 place, and then it drops the oldest.",
            "3 An entry is a row and its key, kept side by side.",
        ]
    );
}

#[test]
fn a_sentence_goes_on_past_all_of_a_caption() {
    let caption = RenderedBlock {
        kind: BlockKind::Caption,
        ..sized("*Figure 3 The time between the*", 10.0)
    };
    let whole_caption = RenderedBlock {
        opens_a_caption: true,
        ..sized("**Figure 4** The time of an answer.", 10.0)
    };
    let mut pages = vec![vec![
        sized("When the sender puts a segment into the network,", 11.0),
        whole_caption,
        caption,
        sized("first segment and its answer.", 10.0),
        sized("it waits for an answer.", 11.0),
    ]];

    join_paragraph_continuations(&mut pages);

    assert_eq!(
        markdown(&pages),
        [
            "When the sender puts a segment into the network, it waits for an answer.",
            "**Figure 4** The time of an answer.",
            "*Figure 3 The time between the*",
            "first segment and its answer.",
        ]
    );
}

#[test]
fn text_does_not_go_on_from_an_item_set_smaller_than_it() {
    let item = |size| RenderedBlock {
        kind: BlockKind::List,
        ..sized("1. Outline of the talk", size)
    };
    for (size, blocks) in [(9.0, 2), (10.0, 1)] {
        let mut pages = vec![vec![item(size), sized("and of the questions to it", 10.0)]];
        join_paragraph_continuations(&mut pages);
        assert_eq!(markdown(&pages).len(), blocks, "{size}");
    }
}

#[test]
fn a_sentence_stops_for_the_listing_set_between_its_halves() {
    let at = |kind, text, size: f64, left: f64, top: f64| RenderedBlock {
        type_sizes: Some((size, size)),
        ..placed(kind, text, (left, top, left + 240.0, top + 20.0))
    };
    let blocks_with_the_second_half_at = |left: f64, top: f64| {
        let first = "The shortest form of the call is";
        let second = "which returns nothing for a missing key.";
        let mut pages = vec![vec![
            at(BlockKind::Paragraph, first, 11.0, 50.0, 600.0),
            at(BlockKind::Code, "cache.read(key, None)", 9.0, 50.0, 630.0),
            at(BlockKind::Paragraph, second, 11.0, left, top),
        ]];
        join_paragraph_continuations(&mut pages);
        markdown(&pages).len()
    };
    let (below_the_listing, atop_the_next_column) = ((50.0, 660.0), (320.0, 60.0));
    assert_eq!(
        blocks_with_the_second_half_at(below_the_listing.0, below_the_listing.1),
        3
    );
    assert_eq!(
        blocks_with_the_second_half_at(atop_the_next_column.0, atop_the_next_column.1),
        2
    );
}

#[test]
fn text_below_a_large_title_is_no_note_of_it() {
    let mut title = sized("### Keeping entries", 18.0);
    title.kind = BlockKind::Heading;
    let mut pages = vec![
        vec![title, sized("The cache keeps the", 11.0), sized("27", 18.0)],
        vec![sized("most recent entries in memory.", 11.0)],
    ];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages)[1],
        "The cache keeps the most recent entries in memory."
    );
}

#[test]
fn a_small_word_alone_belongs_to_the_text_before_it() {
    let mut pages = vec![vec![
        sized("which would look like the smaller number", 11.0),
        sized("ten", 7.0),
    ]];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        ["which would look like the smaller number ten"]
    );
}

#[test]
fn the_sizes_of_a_scan_tell_no_note_from_the_text() {
    let mut pages = vec![vec![
        sized("The cache keeps the most recent", 11.3),
        sized("entries in memory, and a reader", 8.7),
        sized("that asks for one of them finds", 12.1),
        sized("it there without a second call.", 9.4),
    ]];
    join_paragraph_continuations(&mut pages);
    assert_eq!(markdown(&pages).len(), 1);
}

#[test]
fn the_sizes_of_a_block_leave_out_code_and_marks() {
    let line: &[(f64, &str)] = &[
        (18.0, "Interface"),
        (11.0, "The text of the block opens "),
        (11.0, "with a word of"),
        (9.5, "code"),
        (6.0, "3"),
        (24.0, "+"),
    ];
    assert_eq!(type_sizes([line.iter().copied()]), Some((11.0, 18.0)));
    assert_eq!(type_sizes([line[3..].iter().copied()]), Some((9.5, 9.5)));
    assert_eq!(type_sizes([line[4..].iter().copied()]), None);
}

#[test]
fn a_line_set_again_without_its_place_tells_no_size() {
    let sizes = |bbox: Option<Vec<f64>>| {
        let text = "Interface Modern machines issue several calls";
        let line = StructuredLineOut {
            text: text.to_string(),
            spans: vec![StructuredSpanOut {
                text: text.to_string(),
                size: 18.0,
                bold: false,
                italic: false,
                bbox,
            }],
            math_kind: None,
            math_tex: None,
        };
        let block = StructuredBlockOut {
            lines: vec![line],
            ..out_block(1, BlockKind::Paragraph, text)
        };
        reading_block(&block).type_sizes
    };
    assert_eq!(sizes(None), None);
    assert_eq!(
        sizes(Some(vec![72.0, 700.0, 400.0, 718.0])),
        Some((18.0, 18.0))
    );
}

#[test]
fn a_note_of_several_lines_in_the_margin_does_not_split_the_paragraph() {
    let note = "**Cross-Reference** For details on testing,\nsee Chapter 22.";
    let mut pages = vec![vec![
        placed(
            BlockKind::Paragraph,
            "A routine that hides a decision keeps the rest of the program from knowing it, and a change to that decision stays in one place. The ideal project goes through careful testing and",
            (138.0, 400.0, 536.0, 440.0),
        ),
        placed(BlockKind::Paragraph, note, (36.0, 430.0, 120.0, 460.0)),
        placed(
            BlockKind::Paragraph,
            "review before anyone writes code.",
            (138.0, 446.0, 536.0, 470.0),
        ),
    ]];

    join_paragraph_continuations(&mut pages);

    let text = markdown(&pages);
    assert!(text[0].ends_with("careful testing and review before anyone writes code."));
    assert_eq!(text[1..].join("\n"), note);
}

#[test]
fn a_label_set_beside_the_column_does_not_split_the_paragraph_it_flags() {
    let mut pages = vec![vec![
        placed(
            BlockKind::Paragraph,
            "The ideal project goes through careful testing and",
            (178.0, 400.0, 536.0, 440.0),
        ),
        placed(
            BlockKind::Paragraph,
            "**KEY POINT**",
            (133.0, 444.0, 163.0, 450.0),
        ),
        placed(
            BlockKind::Paragraph,
            "review before anyone writes code.",
            (178.0, 446.0, 536.0, 470.0),
        ),
        placed(
            BlockKind::Paragraph,
            "A new paragraph starts here.",
            (178.0, 480.0, 536.0, 500.0),
        ),
    ]];

    join_paragraph_continuations(&mut pages);

    assert_eq!(
        markdown(&pages),
        [
            "The ideal project goes through careful testing and review before anyone writes code.",
            "**KEY POINT**",
            "A new paragraph starts here."
        ]
    );
}

#[test]
fn a_short_line_atop_the_next_column_still_carries_the_sentence() {
    let mut pages = vec![vec![
        placed(
            BlockKind::Paragraph,
            "The values are kept in the",
            (50.0, 600.0, 290.0, 700.0),
        ),
        placed(
            BlockKind::Paragraph,
            "cache and",
            (310.0, 100.0, 360.0, 112.0),
        ),
        placed(
            BlockKind::Paragraph,
            "reused on the next request.",
            (310.0, 114.0, 550.0, 160.0),
        ),
        placed(
            BlockKind::Paragraph,
            "A new paragraph starts here.",
            (310.0, 170.0, 550.0, 200.0),
        ),
    ]];

    join_paragraph_continuations(&mut pages);

    assert_eq!(
        markdown(&pages),
        [
            "The values are kept in the cache and reused on the next request.",
            "A new paragraph starts here."
        ]
    );
}

#[test]
fn the_json_reads_a_paragraph_past_a_label_beside_it() {
    let at = |text: &str, bbox: [f64; 4]| StructuredBlockOut {
        bbox: Some(bbox.to_vec()),
        ..out_block(1, BlockKind::Paragraph, text)
    };
    let mut pages = vec![out_page(
        1,
        vec![
            at(
                "The ideal project goes through careful testing and",
                [178.0, 400.0, 536.0, 440.0],
            ),
            at("KEY POINT", [133.0, 444.0, 163.0, 450.0]),
            at(
                "review before anyone writes code.",
                [178.0, 446.0, 536.0, 470.0],
            ),
        ],
    )];

    join_structured_continuations(&mut pages);

    assert_eq!(
        pages[0].blocks[0].text,
        "The ideal project goes through careful testing and review before anyone writes code."
    );
    assert_eq!(pages[0].blocks[1].text, "KEY POINT");
    assert_eq!(pages[0].blocks[2].text, "");
}

#[test]
fn a_structured_list_takes_its_continuation_but_not_the_next_item() {
    let item = "3) For the next step, the reader sends the\nremaining data to the remote";
    let tail = "server for validation.";
    let mut pages = vec![
        out_page(
            1,
            vec![
                out_block(1, BlockKind::List, item),
                out_block(1, BlockKind::Footnote, "3 Source reference"),
            ],
        ),
        out_page(
            2,
            vec![
                out_block(2, BlockKind::Paragraph, tail),
                out_block(2, BlockKind::List, "4) Check the reply."),
            ],
        ),
    ];
    join_structured_continuations(&mut pages);
    assert_eq!(pages[0].blocks[0].text, format!("{item} {tail}"));
    assert_eq!(pages[0].blocks[1].text, "3 Source reference");
    assert_eq!(pages[1].blocks[0].text, "");
    assert_eq!(pages[1].blocks[1].text, "4) Check the reply.");
}

#[test]
fn an_item_cut_by_the_end_of_the_page_goes_on_in_the_next_one() {
    for marker in ["- ", "* ", "12. ", "3) ", "b. ", "c) ", "  - "] {
        let item = format!("{marker}When a reader sends a row to the remote");
        let mut pages = vec![
            vec![block(BlockKind::Paragraph, &[&item, ""])],
            vec![block(
                BlockKind::Paragraph,
                &["server, the row is checked twice.", ""],
            )],
        ];
        join_paragraph_continuations(&mut pages);
        assert_eq!(
            markdown(&pages),
            [format!("{item} server, the row is checked twice.")]
        );
    }
}

#[test]
fn a_short_item_or_the_next_item_takes_no_continuation() {
    for (item, next) in [
        ("- Only the reader", "and the writer after it."),
        (
            "c. The cache holds the rows that the first reader asked for",
            "d. It holds nothing",
        ),
    ] {
        let mut pages = vec![
            vec![block(BlockKind::Paragraph, &[item, ""])],
            vec![block(BlockKind::Paragraph, &[next, ""])],
        ];
        join_paragraph_continuations(&mut pages);
        assert_eq!(markdown(&pages), [item, next]);
    }
}

#[test]
fn a_block_split_at_a_blank_line_is_joined_but_code_is_not_a_target() {
    let mut pages = vec![vec![
        block(
            BlockKind::Paragraph,
            &["P1. Describe how the", "", "server answers a request.", ""],
        ),
        block(BlockKind::Code, &["```", "run(server)", "```", ""]),
        block(BlockKind::Paragraph, &["then it stops.", ""]),
    ]];
    join_paragraph_continuations(&mut pages);
    assert_eq!(
        markdown(&pages),
        [
            "P1. Describe how the server answers a request.",
            "```",
            "run(server)",
            "```",
            "then it stops."
        ]
    );
}
