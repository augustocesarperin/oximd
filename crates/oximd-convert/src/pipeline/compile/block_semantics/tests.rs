use super::*;

use super::bold_titles::promote_standalone_bold_titles;
use super::code::split_mixed_code_prose_block;
use super::document_title::{title_a_document_without_headings, title_the_first_page};
use super::headings::numbered_heading_depth;
use super::labels::demote_chart_label_headings;
use super::page_context::PageDocumentContext;
use crate::pipeline::prepare::code_in_sentences::ProseLayout;

fn lines(text: &[&str]) -> Vec<String> {
    text.iter().map(|line| line.to_string()).collect()
}

#[test]
fn every_bullet_glyph_the_extraction_starts_an_item_with_makes_a_list() {
    for glyph in oximd_core::BULLET_GLYPHS {
        assert!(
            is_list_block(&lines(&[
                &format!("{glyph} Solve compatibility problems"),
                &format!("{glyph} Keep the build reproducible"),
            ])),
            "{glyph:?}"
        );
    }
}

#[test]
fn a_list_item_may_wrap_onto_lines_without_a_marker() {
    assert!(is_list_block(&lines(&[
        "• The parser trims each field in most cases, in particular",
        "when reading headers.",
        "• Explicit trimming is needed otherwise.",
    ])));
    assert!(is_list_block(&lines(&[
        "2. Run the tests before you push, and fix every",
        "failure you find first.",
    ])));
    assert!(is_list_block(&lines(&["a) first", "b) second"])));
    assert!(!is_list_block(&lines(&[
        "J. Smith wrote the first version of the",
        "allocator in 1998.",
    ])));
    assert!(!is_list_block(&lines(&[
        "The allocator is described below",
        "• as a list of steps",
    ])));
}

#[test]
fn section_numbers_count_their_levels_with_or_without_a_closing_dot() {
    assert_eq!(numbered_heading_depth("3. Impact on Operations"), Some(1));
    assert_eq!(numbered_heading_depth("3.1 Status of Operations"), Some(2));
    assert_eq!(numbered_heading_depth("3.1. Status of Operations"), Some(2));
    assert_eq!(numbered_heading_depth("2.4.1. Sampling"), Some(3));
    assert_eq!(numbered_heading_depth("3.1.Status"), None);
}

fn block(cells: &[&str], bold: bool, gap: f64) -> StructuredBlockRecord {
    let mut x = 72.0;
    let spans: Vec<StructuredSpanRecord> = cells
        .iter()
        .map(|cell| {
            let width = cell.chars().count() as f64 * 5.0;
            let span = StructuredSpanRecord {
                text: cell.to_string(),
                size: 10.0,
                bold,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: Some((x, 100.0, x + width, 110.0)),
                tex: None,
            };
            x += width + gap;
            span
        })
        .collect();
    let text = cells.join(" ");
    StructuredBlockRecord {
        index: 0,
        text: text.clone(),
        raw_lines: vec![text.clone()],
        line_sizes: vec![10.0],
        lines: vec![StructuredLineRecord {
            text,
            spans,
            math_kind: None,
            math_tex: None,
        }],
        bbox: Some((72.0, 100.0, 400.0, 110.0)),
        ..Default::default()
    }
}

fn paragraph() -> BlockSemantics {
    BlockSemantics::of_kind(BlockKind::Paragraph)
}

const BODY: &str = "The survey asked owners how their operations changed over the year and why.";

fn promote(pages: Vec<StructuredPageRecord>) -> Vec<Vec<BlockSemantics>> {
    let mut semantics: Vec<Vec<BlockSemantics>> = pages
        .iter()
        .map(|page| page.iter().map(|_| paragraph()).collect())
        .collect();
    let contexts = vec![PageDocumentContext::default(); pages.len()];
    promote_standalone_bold_titles(&pages, &mut semantics, &contexts);
    semantics
}

#[test]
fn a_bold_line_that_introduces_body_text_becomes_a_title() {
    let page = vec![
        block(&["Status of Business Operations"], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&[BODY], false, 2.0),
    ];
    let semantics = promote(vec![page]);
    assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("Status of Business Operations")
    );
    assert_eq!(semantics[0][1].kind, BlockKind::Paragraph);
}

#[test]
fn a_dash_is_no_word_in_the_length_of_a_bold_title() {
    let title = "Rule 4 - Keep every stored key safe even if the wall falls";
    let page = vec![
        block(&[title], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&[BODY], false, 2.0),
    ];
    assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Heading);
}

#[test]
fn a_short_bold_label_ending_in_a_colon_titles_the_list_below() {
    let pages = vec![vec![
        block(&["Before you start:"], true, 2.0),
        block(&["1. Check the stage and the lamp."], false, 2.0),
        block(&["Operands:"], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&[BODY], false, 2.0),
    ]];
    let mut semantics: Vec<Vec<BlockSemantics>> = vec![vec![paragraph(); 5]];
    semantics[0][1].kind = BlockKind::List;
    let contexts = vec![PageDocumentContext::default()];
    promote_standalone_bold_titles(&pages, &mut semantics, &contexts);
    assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("Before you start:")
    );
    assert_eq!(semantics[0][2].kind, BlockKind::Paragraph);
}

#[test]
fn chart_values_and_scattered_labels_are_not_titles() {
    let heading = |text: &str| BlockSemantics {
        kind: BlockKind::Heading,
        heading_level: Some(2),
        heading_text: Some(text.to_string()),
        heading_line_count: 1,
        heading_source: Some(HeadingSource::Style),
    };
    let titles = [
        "AutoEncoder 0.735",
        "56% 36%",
        "Strongly Agree",
        "2.1 Diesel and Biodiesel Use",
        "Results for 2023",
        "Chapter 2",
    ];
    let page: Vec<StructuredBlockRecord> = titles
        .iter()
        .map(|title| {
            let gap = if *title == "Strongly Agree" {
                40.0
            } else {
                2.0
            };
            block(&title.split(' ').collect::<Vec<_>>(), true, gap)
        })
        .collect();
    let mut semantics = vec![
        titles
            .iter()
            .map(|title| heading(title))
            .collect::<Vec<_>>(),
    ];

    demote_chart_label_headings(&[page], &mut semantics);

    let kinds: Vec<BlockKind> = semantics[0]
        .iter()
        .map(|semantics| semantics.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![
            BlockKind::Paragraph,
            BlockKind::Paragraph,
            BlockKind::Paragraph,
            BlockKind::Heading,
            BlockKind::Heading,
            BlockKind::Heading,
        ]
    );
}

#[test]
fn a_small_line_at_the_foot_of_the_page_is_no_title() {
    let placed = |text: &str, top: f64, size: f64| {
        let mut placed = block(&[text], false, 2.0);
        placed.bbox = Some((72.0, top, 400.0, top + size));
        placed.line_sizes = vec![size];
        for span in &mut placed.lines[0].spans {
            span.size = size;
        }
        placed
    };
    let page = vec![
        placed("Section Title", 60.0, 14.0),
        placed(BODY, 90.0, 10.0),
        placed(BODY, 400.0, 10.0),
        placed(BODY, 740.0, 10.0),
        placed("RUNNING FOOTER", 752.0, 7.0),
    ];
    let heading = || BlockSemantics {
        kind: BlockKind::Heading,
        heading_level: Some(1),
        heading_text: None,
        heading_line_count: 1,
        heading_source: Some(HeadingSource::Style),
    };
    let mut semantics = vec![vec![
        heading(),
        paragraph(),
        paragraph(),
        paragraph(),
        heading(),
    ]];

    demote_chart_label_headings(&[page], &mut semantics);

    assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    assert_eq!(semantics[0][4].kind, BlockKind::Paragraph);
}

fn styled(lines: &[&str], bold: bool, size: f64) -> StructuredBlockRecord {
    let mut styled = block(&[lines.join(" ").as_str()], bold, 2.0);
    styled.text = lines.join("\n");
    styled.raw_lines = lines.iter().map(|line| line.to_string()).collect();
    styled.line_sizes = vec![size; lines.len()];
    for span in &mut styled.lines[0].spans {
        span.size = size;
    }
    styled
}

#[test]
fn a_bold_line_over_the_byline_and_the_text_titles_the_paper() {
    let text = [BODY; 4].join(" ");
    let pages = vec![vec![
        styled(&["SHARED ROUTES AND", "THEIR COSTS"], true, 10.0),
        styled(&["JANE ROE AND JOHN DOE"], false, 8.0),
        styled(&[text.as_str()], false, 10.0),
    ]];
    let byline = BlockSemantics {
        kind: BlockKind::Heading,
        heading_level: Some(1),
        heading_text: Some("JANE ROE AND JOHN DOE".to_string()),
        heading_line_count: 1,
        heading_source: Some(HeadingSource::Style),
    };
    let mut semantics = vec![vec![paragraph(), byline, paragraph()]];

    title_the_first_page(&pages, &mut semantics);

    assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    assert_eq!(semantics[0][0].heading_level, Some(1));
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("SHARED ROUTES AND THEIR COSTS")
    );
    assert_eq!(semantics[0][1].kind, BlockKind::Paragraph);
    assert_eq!(semantics[0][2].kind, BlockKind::Paragraph);
}

#[test]
fn a_title_the_page_broke_over_two_blocks_reads_whole() {
    let text = [BODY; 4].join(" ");
    let mut stamp = styled(&["arXiv:0000.0000v1 [gr-qc] 1 Jan 2000"], false, 20.0);
    stamp.role = Some(BlockRole::Furniture);
    let pages = vec![vec![
        styled(&["Testing Gravity in the Strong Field with"], true, 14.0),
        stamp,
        styled(&["Observations of Black Holes"], true, 14.0),
        styled(&["Jane Roe"], false, 10.0),
        styled(&[text.as_str()], false, 10.0),
    ]];
    let mut semantics = vec![vec![paragraph(); 5]];

    title_the_first_page(&pages, &mut semantics);

    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("Testing Gravity in the Strong Field with Observations of Black Holes")
    );
    assert_eq!(semantics[0][1].kind, BlockKind::Paragraph);
    assert_eq!(semantics[0][2].kind, BlockKind::Furniture);
    assert_eq!(semantics[0][3].kind, BlockKind::Paragraph);
}

#[test]
fn a_title_over_an_abstract_set_line_by_line_is_found() {
    let mut blocks = vec![
        styled(&["Shared Routes and Their Costs"], true, 14.0),
        styled(&["Jane Roe"], false, 10.0),
        styled(&["Abstract"], false, 12.0),
    ];
    blocks.extend((0..4).map(|_| styled(&[BODY], false, 10.0)));
    let pages = vec![blocks];
    let mut semantics = vec![vec![paragraph(); 7]];

    title_the_first_page(&pages, &mut semantics);

    assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    assert_eq!(semantics[0][2].kind, BlockKind::Paragraph);
}

#[test]
fn a_page_without_running_text_takes_no_title_from_its_head() {
    let pages = vec![vec![
        styled(&["Annual Figures"], true, 14.0),
        styled(&[BODY], false, 10.0),
    ]];
    let mut semantics = vec![vec![paragraph(); 2]];

    title_the_first_page(&pages, &mut semantics);

    assert!(
        semantics[0]
            .iter()
            .all(|semantics| semantics.kind == BlockKind::Paragraph)
    );
}

#[test]
fn a_document_without_headings_gets_its_title_line_as_one() {
    let pages = vec![vec![
        block(&["Turnout and Trust"], false, 2.0),
        block(&[BODY], false, 2.0),
        block(&["A Second Short Line"], false, 2.0),
        block(&[BODY], false, 2.0),
    ]];
    let mut semantics = vec![vec![paragraph(); 4]];

    title_a_document_without_headings(&pages, &mut semantics);

    let kinds: Vec<BlockKind> = semantics[0]
        .iter()
        .map(|semantics| semantics.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![
            BlockKind::Heading,
            BlockKind::Paragraph,
            BlockKind::Paragraph,
            BlockKind::Paragraph,
        ]
    );
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("Turnout and Trust")
    );
}

#[test]
fn a_legend_set_smaller_than_the_body_is_no_fallback_title() {
    let sized = |text: &str, size: f64| {
        let mut sized = block(&[text], false, 2.0);
        sized.line_sizes = vec![size];
        for span in &mut sized.lines[0].spans {
            span.size = size;
        }
        sized
    };
    let pages = vec![vec![
        sized("Yes No", 7.0),
        sized(BODY, 10.0),
        sized(BODY, 10.0),
    ]];
    let mut semantics = vec![vec![paragraph(); 3]];

    title_a_document_without_headings(&pages, &mut semantics);

    assert!(
        semantics[0]
            .iter()
            .all(|semantics| semantics.kind == BlockKind::Paragraph)
    );
}

#[test]
fn a_line_set_well_above_the_body_titles_a_document_without_headings() {
    let sized = |lines: &[&str], size: f64| {
        let mut sized = block(lines, false, 2.0);
        sized.line_sizes = vec![size; lines.len()];
        for line in &mut sized.lines {
            for span in &mut line.spans {
                span.size = size;
            }
        }
        sized
    };
    let pages = vec![vec![
        sized(&[BODY], 9.0),
        sized(&["Step 4. Measuring the change in the sample."], 14.0),
        sized(&[BODY, BODY], 9.0),
    ]];
    let mut semantics = vec![vec![paragraph(); 3]];

    title_a_document_without_headings(&pages, &mut semantics);

    assert_eq!(semantics[0][1].kind, BlockKind::Heading);
}

#[test]
fn a_document_with_headings_gets_no_extra_title() {
    let pages = vec![vec![
        block(&["Turnout and Trust"], false, 2.0),
        block(&[BODY], false, 2.0),
    ]];
    let mut semantics = vec![vec![paragraph(); 2]];
    semantics[0][1].kind = BlockKind::Heading;

    title_a_document_without_headings(&pages, &mut semantics);

    assert_eq!(semantics[0][0].kind, BlockKind::Paragraph);
}

#[test]
fn a_bold_margin_note_inside_a_sentence_stays_a_paragraph() {
    let page = vec![
        block(
            &["This part lists the checks that reveal hidden depen-"],
            false,
            2.0,
        ),
        block(&["Seeing"], true, 2.0),
        block(
            &["dencies in a project, which we later remove."],
            false,
            2.0,
        ),
        block(&[BODY], false, 2.0),
        block(&[BODY], false, 2.0),
    ];
    assert_eq!(promote(vec![page])[0][1].kind, BlockKind::Paragraph);
}

#[test]
fn a_bold_label_before_a_lettered_item_is_a_title() {
    let page = vec![
        block(&["Trash"], true, 2.0),
        block(
            &["m. Waste Segregation and Segregated Bins. The office sorts it."],
            false,
            2.0,
        ),
        block(&[BODY], false, 2.0),
        block(&[BODY], false, 2.0),
    ];
    assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Heading);
}

fn listing(lines: &[&str]) -> StructuredBlockRecord {
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .map(|line| StructuredLineRecord {
            text: line.to_string(),
            spans: (!line.is_empty())
                .then(|| StructuredSpanRecord {
                    text: line.to_string(),
                    size: 9.0,
                    bold: false,
                    italic: false,
                    is_monospace: true,
                    is_math: false,
                    bbox: Some((72.0, 100.0, 300.0, 109.0)),
                    tex: None,
                })
                .into_iter()
                .collect(),
            math_kind: None,
            math_tex: None,
        })
        .collect();
    StructuredBlockRecord {
        index: 0,
        text: lines.join(
            "
",
        ),
        raw_lines: lines.iter().map(|line| line.to_string()).collect(),
        line_sizes: vec![9.0; lines.len()],
        lines: records,
        bbox: Some((72.0, 100.0, 300.0, 200.0)),
        ..Default::default()
    }
}

fn split_block(block: StructuredBlockRecord, code_font_known: bool) -> Vec<StructuredBlockRecord> {
    let prose = ProseLayout::of(&vec![block.clone()]);
    split_mixed_code_prose_block(block, code_font_known, &prose)
}

#[test]
fn a_listing_with_blank_lines_stays_one_block() {
    let block = listing(&["void reset(int *n)", "{", "", "    *n = 0;", "}"]);
    let split = split_block(block.clone(), true);
    assert_eq!(split.len(), 1);
    assert_eq!(split[0].raw_lines, block.raw_lines);
}

fn lines_of_fonts(lines: &[&[(&str, bool)]]) -> StructuredBlockRecord {
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .map(|parts| StructuredLineRecord {
            text: parts.iter().map(|(text, _)| *text).collect(),
            spans: parts
                .iter()
                .map(|(text, monospace)| StructuredSpanRecord {
                    text: text.to_string(),
                    size: 10.0,
                    is_monospace: *monospace,
                    bbox: Some((72.0, 100.0, 300.0, 110.0)),
                    ..StructuredSpanRecord::default()
                })
                .collect(),
            ..StructuredLineRecord::default()
        })
        .collect();
    StructuredBlockRecord {
        text: records
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n"),
        raw_lines: records.iter().map(|line| line.text.clone()).collect(),
        line_sizes: vec![10.0; records.len()],
        lines: records,
        bbox: Some((72.0, 100.0, 300.0, 200.0)),
        ..StructuredBlockRecord::default()
    }
}

#[test]
fn a_line_that_opens_with_code_and_goes_on_in_words_stays_in_its_paragraph() {
    let block = lines_of_fonts(&[
        &[
            ("and this is what ", false),
            ("as_ref()", true),
            (" and ", false),
            ("as_mut()", true),
            (" do for us. For", false),
        ],
        &[
            ("value.as_ref().ok()", true),
            (", which only borrows ", false),
            ("value", true),
            (",", false),
        ],
        &[
            ("returning a borrowed ", false),
            ("Option", true),
            (" rather than an owned one.", false),
        ],
    ]);
    assert_eq!(split_block(block, true).len(), 1);
}

#[test]
fn a_split_listing_and_its_prose_keep_separate_page_positions() {
    let mut block = lines_of_fonts(&[
        &[("We add each amount to the total:", false)],
        &[("for item in items {", true)],
        &[("    total = total + item.amount;", true)],
        &[("}", true)],
    ]);
    for (n, line) in block.lines.iter_mut().enumerate() {
        let y = 100. + n as f64 * 12.;
        line.spans[0].bbox = Some((72., y, 300., y + 10.));
    }
    let split = split_block(block, true);
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].bbox, Some((72., 100., 300., 110.)));
    assert_eq!(split[1].bbox, Some((72., 112., 300., 146.)));
}

#[test]
fn a_listing_line_with_a_comment_in_the_text_font_stays_code() {
    let block = lines_of_fonts(&[
        &[("We add each amount to the total:", false)],
        &[("for item in items {", true)],
        &[
            ("    total = total + item.amount;", true),
            (" // add it in", false),
        ],
        &[("}", true)],
    ]);
    let split = split_block(block, true);
    assert_eq!(split.len(), 2, "{split:?}");
    assert!(
        split[1]
            .raw_lines
            .iter()
            .any(|line| line.contains("// add it in"))
    );
}

#[test]
fn a_prototype_whose_parameter_names_are_in_the_text_font_stays_code() {
    let block = lines_of_fonts(&[
        &[("#include <unistd.h>", true)],
        &[
            ("int dup3(int ", true),
            ("oldfd", false),
            (", int ", true),
            ("ne", false),
            ("wf", false),
            ("d", false),
            (", int", true),
            (" ", true),
            ("fla", false),
            ("gs", false),
            (");", true),
        ],
        &[(
            "Returns the new descriptor on success, or -1 on error",
            false,
        )],
    ]);
    let split = split_block(block, true);
    assert!(
        split[0]
            .raw_lines
            .iter()
            .any(|line| line.starts_with("int dup3")),
        "{split:?}"
    );
    assert_eq!(split[0].role, Some(BlockRole::Code), "{split:?}");
}

#[test]
fn a_formula_between_two_lines_of_prose_stays_in_its_block() {
    let block = lines_of_fonts(&[
        &[("The weight of a rule is the sum of its two sides,", false)],
        &[("w(r) = a(r) + b(r),", false)],
        &[(
            "and a rule that weighs more than all others is left out.",
            false,
        )],
    ]);
    assert_eq!(split_block(block, false).len(), 1);
}

#[test]
fn a_lone_brace_in_the_text_font_goes_with_the_code_it_closes() {
    let block = lines_of_fonts(&[
        &[("int main(void) {", false)],
        &[("return 0;", false)],
        &[("}", false)],
        &[(
            "This program returns at once and prints nothing on the screen",
            false,
        )],
    ]);
    let split = split_block(block, false);
    assert_eq!(split.len(), 2, "{split:?}");
    assert_eq!(split[0].raw_lines, ["int main(void) {", "return 0;", "}"]);
}

#[test]
fn a_plain_word_line_in_the_listing_font_stays_with_the_listing() {
    let block = listing(&["static void", "reset(int *n)", "{", "    *n = 0;", "}"]);
    assert_eq!(split_block(block, false).len(), 1);
}

#[test]
fn a_bold_table_header_row_stays_a_paragraph() {
    let page = vec![
        block(&["Type", "Description", "Values"], true, 60.0),
        block(&[BODY], false, 2.0),
        block(&[BODY], false, 2.0),
    ];
    assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Paragraph);
}

#[test]
fn numbered_bold_lines_are_titles_even_one_paragraph_apart() {
    let page = vec![
        block(&["01 - Find Your Sources"], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&["02 - Prepare the Content"], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&["III. Review the Draft"], true, 2.0),
        block(&[BODY], false, 2.0),
    ];
    let semantics = promote(vec![page]);
    assert!(
        semantics[0]
            .iter()
            .step_by(2)
            .all(|semantics| semantics.kind == BlockKind::Heading)
    );
}

#[test]
fn an_index_entry_ending_in_its_page_number_is_not_a_heading() {
    for entry in [".ASP.NET Core, 286", "WORM, 535", "IBM OS/360, 915-917"] {
        assert!(
            should_suppress_heading_candidate(entry, 9.0, 9.0, None),
            "{entry}"
        );
    }
    assert!(!should_suppress_heading_candidate(
        "Designing Reusable Classes",
        12.0,
        9.0,
        None
    ));
}

#[test]
fn a_fragment_of_math_letters_is_not_a_heading_in_any_alphabet() {
    for fragment in ["E P", "E ℙ", "𝔼 ℙ", "𝒜 b", "-1 T T", "T −1 T"] {
        assert!(
            should_suppress_heading_candidate(fragment, 12.0, 9.0, None),
            "{fragment}"
        );
    }
}

#[test]
fn a_lone_roman_numbered_bold_line_read_as_a_list_is_a_title() {
    let pages = vec![vec![
        block(&["I. Introduction"], true, 2.0),
        block(&[BODY], false, 2.0),
    ]];
    let mut semantics: Vec<Vec<BlockSemantics>> = vec![vec![paragraph(), paragraph()]];
    semantics[0][0].kind = BlockKind::List;
    let contexts = vec![PageDocumentContext::default()];
    promote_standalone_bold_titles(&pages, &mut semantics, &contexts);
    assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("I. Introduction")
    );
}

#[test]
fn bold_lines_as_the_ordinary_texture_are_not_titles() {
    let page = vec![
        block(&["First Term Here"], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&["Second Term Here"], true, 2.0),
        block(&[BODY], false, 2.0),
        block(&["Third Term Here"], true, 2.0),
        block(&[BODY], false, 2.0),
    ];
    assert!(
        promote(vec![page])
            .iter()
            .flatten()
            .all(|semantics| semantics.kind == BlockKind::Paragraph)
    );
}
