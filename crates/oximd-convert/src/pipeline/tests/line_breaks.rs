use super::*;

use oximd_core::{BlockKind, BlockRole};

use crate::pipeline::prepare::paragraphs::settle_paragraphs;

const LETTER: f64 = 5.0;
const MEASURE: usize = 60;

#[derive(Clone)]
struct Set {
    text: String,
    size: f64,
    indent: usize,
    step: f64,
    bold: bool,
}

fn line(text: &str) -> Set {
    Set {
        text: text.to_owned(),
        size: 10.0,
        indent: 0,
        step: 12.0,
        bold: false,
    }
}

fn full_up_to(words: &str, last: &str) -> Set {
    let more = " and the lamps on the pier".chars().cycle();
    let room = MEASURE - last.len();
    line(&(words.chars().chain(more).take(room).collect::<String>() + last))
}

fn full(words: &str) -> Set {
    full_up_to(words, "s")
}

impl Set {
    fn indented(self, indent: usize) -> Self {
        let text = self.text.chars().take(MEASURE - indent).collect();
        Self {
            text,
            indent,
            ..self
        }
    }

    fn below(self, step: f64) -> Self {
        Self { step, ..self }
    }

    fn bold(self) -> Self {
        Self { bold: true, ..self }
    }

    fn large(self) -> Self {
        Self {
            text: self.text.chars().take(MEASURE * 10 / 16).collect(),
            size: 16.0,
            step: 19.0,
            ..self
        }
    }
}

fn column() -> Vec<Set> {
    let mut lines = vec![full("The harbour office"); 5];
    lines.push(line("keeps a list."));
    lines
}

fn page_of(blocks: &[Vec<Set>]) -> StructuredPageRecord {
    let mut baseline = 100.0;
    let mut page = Vec::new();
    for (index, lines) in blocks.iter().enumerate() {
        let records: Vec<StructuredLineRecord> = lines
            .iter()
            .map(|line| {
                baseline += line.step;
                let left = 72.0 + LETTER * line.indent as f64;
                let letter = LETTER * line.size / 10.0;
                let right = left + letter * line.text.chars().count() as f64;
                StructuredLineRecord {
                    text: line.text.clone(),
                    spans: vec![StructuredSpanRecord {
                        text: line.text.clone(),
                        size: line.size,
                        bold: line.bold,
                        bbox: Some((left, baseline - line.size, right, baseline)),
                        ..Default::default()
                    }],
                    math_kind: None,
                    math_tex: None,
                }
            })
            .collect();
        let raw_lines: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
        page.push(StructuredBlockRecord {
            index,
            text: raw_lines.join("\n"),
            line_sizes: lines.iter().map(|line| line.size).collect(),
            bbox: records
                .iter()
                .flat_map(|line| &line.spans)
                .filter_map(|span| span.bbox)
                .reduce(oximd_core::bbox_union),
            raw_lines,
            lines: records,
            ..Default::default()
        });
    }
    page
}

fn lines_of_blocks(blocks: &[Vec<Set>]) -> Vec<usize> {
    let blocks = [&[column()], blocks].concat();
    let page = settle_paragraphs(vec![page_of(&blocks)]).remove(0);
    assert_eq!(page[0].lines.len(), 6, "the column stands alone");
    page[1..].iter().map(|block| block.lines.len()).collect()
}

#[test]
fn a_wider_step_parts_a_block_where_no_sentence_runs_on_over_it() {
    let over_the_step = |last: &str, below: &str| {
        lines_of_blocks(&[vec![
            full("The boats"),
            full_up_to("that leave", last),
            full(below).below(20.0),
            full("on the way"),
        ]])
    };

    assert_eq!(over_the_step("s.", "Another text"), [2, 2]);
    assert_eq!(over_the_step("ss", "before noon"), [4]);
    assert_eq!(over_the_step("on", "Another text"), [4]);
}

#[test]
fn a_short_line_runs_on_only_where_it_breaks_a_formula() {
    let parts = |last: &str, tex: Option<&str>| {
        let mut page = page_of(&[
            column(),
            vec![
                full("The first story"),
                line(&format!("goes on {last}")),
                full("The second story"),
                full("goes on to its end"),
            ],
        ]);
        page[1].lines[1].spans[0].tex = tex.map(str::to_string);
        settle_paragraphs(vec![page]).remove(0).len() - 1
    };
    assert_eq!(parts("here \u{2192}", None), 2);
    assert_eq!(parts("x*", Some("x^{*}")), 2);
    assert_eq!(parts("x =", Some("x=")), 1);
    assert_eq!(parts("[0, 1[.", Some("[0,1[.")), 2);
}

#[test]
fn an_item_opens_with_its_number_even_in_small_letters() {
    let items = vec![
        full("1. The boats"),
        line("that leave the harbour"),
        full("2. and those"),
        full("that stay"),
    ];

    assert_eq!(lines_of_blocks(&[items]), [2, 2]);
}

#[test]
fn a_number_that_had_no_room_on_the_line_above_is_one_of_the_text() {
    let block = vec![
        full("3. The boats"),
        full_up_to("that leave the harbour on", "by"),
        full("4. Subtracting"),
        full("on the way"),
    ];

    assert_eq!(lines_of_blocks(&[block]), [4]);
}

#[test]
fn an_indented_line_under_a_full_one_opens_a_paragraph_after_a_full_stop() {
    let under = |last: &str| {
        lines_of_blocks(&[vec![
            full("The boats"),
            full_up_to("that leave", last),
            full("Another text").indented(3),
            full("goes on"),
        ]])
    };

    assert_eq!(under("s."), [2, 2]);
    assert_eq!(under("ss"), [4]);
}

#[test]
fn a_title_of_several_lines_stays_together() {
    let block = vec![
        line("The Case of the").bold(),
        full("Undetectable Side Effect").bold(),
        line("of the Lamps").bold(),
        full("The boats"),
        full("that leave"),
    ];

    assert_eq!(lines_of_blocks(&[block]), [3, 2]);
}

#[test]
fn the_lines_of_a_title_in_larger_type_stay_together() {
    let title = vec![
        line("The Case of the").large(),
        full("Undetectable Side Effect").large(),
        line("of the Lamps").large(),
    ];

    assert_eq!(lines_of_blocks(&[title, vec![full("The boats")]]), [3, 1]);
}

#[test]
fn a_title_that_fills_its_line_stays_apart_from_its_text() {
    let title = vec![full("Undetectable Side Effect").bold()];
    let text = vec![full("The boats"), full("that leave")];

    assert_eq!(lines_of_blocks(&[title, text]), [1, 2]);
}

#[test]
fn a_bold_name_beside_a_rule_stays_apart_from_what_stands_below_it() {
    let blocks_over = |below: Vec<Set>| {
        let mut page = page_of(&[
            column(),
            vec![full_up_to("\u{2013}\u{2013}\u{2013}\u{2013}", "lamps.c")],
            below,
        ]);
        let line = &mut page[1].lines[0];
        let (left, top, right, bottom) = line.spans[0].bbox.unwrap_or_default();
        let name = StructuredSpanRecord {
            text: "lamps.c".into(),
            size: 10.0,
            bold: true,
            bbox: Some((right - 35.0, top, right, bottom)),
            ..Default::default()
        };
        line.text = "\u{2013}".repeat(MEASURE - 7) + "lamps.c";
        line.spans[0].text = "\u{2013}".repeat(MEASURE - 7);
        line.spans[0].bbox = Some((left, top, right - 35.0, bottom));
        line.spans.push(name);
        page[1].raw_lines = vec![page[1].lines[0].text.clone()];
        settle_paragraphs(vec![page]).remove(0).len()
    };

    assert_eq!(blocks_over(vec![full("The boats"), full("that leave")]), 3);
    assert_eq!(blocks_over(vec![line("Lamps on the pier").bold()]), 3);
}

fn kinds_of(blocks: &[Vec<Set>]) -> Vec<BlockKind> {
    let pages = settle_paragraphs(vec![page_of(&[&[column()], blocks].concat())]);
    let plan = structured_plan_from_records(&pages, &[10.0], &[]);
    plan[0][1..].iter().map(|block| block.kind).collect()
}

#[test]
fn a_line_parted_from_a_text_of_its_type_is_no_title() {
    let texts = |title: Set| {
        vec![
            full("The boats"),
            line("that stay."),
            title,
            full("Another text"),
            full("goes on"),
        ]
    };

    assert_eq!(
        kinds_of(&[texts(line("2. Usage of the Lamps"))]),
        [BlockKind::Paragraph; 3]
    );
    assert_eq!(
        kinds_of(&[texts(line("2. Usage of the Lamps").bold())]),
        [
            BlockKind::Paragraph,
            BlockKind::Heading,
            BlockKind::Paragraph
        ]
    );
}

#[test]
fn a_numbered_line_over_the_text_of_its_block_stays_the_title_it_was() {
    let block = vec![
        line("2.1 Usage of the Lamps"),
        full("Another text of the harbour"),
        line("goes on and ends."),
    ];
    let page = page_of(&[column(), block.clone()]);
    let whole = structured_plan_from_records(&[page], &[10.0], &[]);
    assert_eq!(whole[0][1].kind, BlockKind::Heading);

    assert_eq!(
        kinds_of(&[block]),
        [BlockKind::Heading, BlockKind::Paragraph]
    );
}

#[test]
fn a_text_cut_in_two_blocks_under_a_full_line_is_one_again() {
    let above = vec![full("The boats"), full("that leave")];
    let below = vec![full("Vienna in the evening"), line("and so on.")];

    assert_eq!(lines_of_blocks(&[above, below]), [4]);
}

#[test]
fn a_sentence_runs_on_into_the_bold_words_of_the_next_block() {
    let above = vec![full("The list"), full_up_to("of the boats stands", "of")];
    let below = |words: &str| vec![line(words).bold()];

    assert_eq!(lines_of_blocks(&[above.clone(), below("harbour.txt")]), [3]);
    assert_eq!(lines_of_blocks(&[above, below("Harbour lists")]), [2, 1]);
}

#[test]
fn a_circled_number_closed_by_the_mark_of_a_sentence_opens_nothing() {
    let almost_full = line(&full_up_to("that leave", "array").text[4..]);
    let below = line("\u{2776}. However, the second one is full");

    assert_eq!(lines_of_blocks(&[vec![almost_full, below]]), [2]);
}

#[test]
fn a_word_cut_at_the_end_of_a_block_keeps_its_hyphen_and_goes_on_in_the_next() {
    let cut = full_up_to("The boats wait for the", "har-");
    let page = page_of(&[column(), vec![cut.clone()], vec![line("bour master.")]]);

    let settled = settle_paragraphs(vec![page]).remove(0);

    assert_eq!(settled[1].raw_lines, [cut.text.as_str(), "bour master."]);
}

#[test]
fn a_ragged_text_cut_in_two_blocks_is_one_again_where_its_sentence_runs_on() {
    let blocks = |below: &str| {
        let page = page_of(&[
            vec![
                line("The harbour office keeps a list of every boat that leaves"),
                line("before noon and of the crew that is on board"),
            ],
            vec![line(below), line("opens for the first time in the morning")],
        ]);
        settle_paragraphs(vec![page]).remove(0).len()
    };

    assert_eq!(blocks("afterwards when the gate of the lower basin"), 1);
    assert_eq!(blocks("Afterwards when the gate of the lower basin"), 2);
}

#[test]
fn every_entry_of_an_index_stands_alone() {
    let mut page = vec![vec![
        line("boats of the harbour that leave before the gate"),
        line("opens at noon, 12").indented(2),
        line("crews, 14"),
    ]];
    page.extend((0..9).map(|entry| vec![line(&format!("lamps, {entry}")).below(20.0)]));

    let settled = settle_paragraphs(vec![page_of(&page)]).remove(0);

    let lines: Vec<usize> = settled.iter().map(|block| block.lines.len()).collect();
    assert_eq!(lines[..2], [2, 1]);
}

#[test]
fn an_entry_stands_alone_in_an_index_of_entries_over_several_lines() {
    let mut page = vec![
        vec![full_up_to("boats of the harbour", ", 288").below(20.0)],
        vec![line("bridges over the lower basin, 14")],
    ];
    page.extend((20..28).map(|number| {
        vec![
            full("crews of the boats").below(20.0),
            full("harbour before the gate").indented(2),
            line(&format!("basin opens, {number}")).indented(2),
        ]
    }));

    let settled = settle_paragraphs(vec![page_of(&page)]).remove(0);

    let lines: Vec<usize> = settled.iter().map(|block| block.lines.len()).collect();
    assert_eq!(lines[..3], [1, 1, 3]);
}

#[test]
fn an_entry_of_an_index_that_names_one_page_stands_alone() {
    let mut page = vec![
        vec![line("boats of the harbour 288").below(20.0)],
        vec![line("bridges over the lower basin that open")],
        vec![line("only at noon 14").indented(2)],
    ];
    page.extend((0..9).map(|entry| vec![line(&format!("lamps of pier {entry}"))]));

    let settled = settle_paragraphs(vec![page_of(&page)]).remove(0);

    let lines: Vec<usize> = settled.iter().map(|block| block.lines.len()).collect();
    assert_eq!(lines[..3], [1, 2, 1]);
}

#[test]
fn an_icon_beside_a_line_neither_opens_nor_shifts_it() {
    let mut blocks = page_of(&[
        column(),
        vec![
            full("The boats").indented(10),
            full("that leave").indented(10),
            full("before noon").indented(10),
        ],
    ]);
    let icon = StructuredSpanRecord {
        text: "\u{f0eb}".into(),
        size: 24.0,
        bbox: Some((80.0, 180.0, 104.0, 204.0)),
        ..Default::default()
    };
    let beside = &mut blocks[1].lines[1];
    beside.spans.insert(0, icon);
    beside.text.insert_str(0, "\u{f0eb} ");
    blocks[1].raw_lines[1].insert_str(0, "\u{f0eb} ");

    assert_eq!(settle_paragraphs(vec![blocks]).remove(0).len(), 2);
}

#[test]
fn both_parts_of_a_tagged_paragraph_keep_its_tag() {
    let mut page = page_of(&[
        column(),
        vec![
            line("The boats leave."),
            full("Another text"),
            full("goes on"),
        ],
    ]);
    page[1].role = Some(BlockRole::Paragraph);

    let settled = settle_paragraphs(vec![page]).remove(0);

    let roles: Vec<_> = settled.iter().map(|block| block.role).collect();
    let paragraph = Some(BlockRole::Paragraph);
    assert_eq!(roles, [None, paragraph, paragraph]);
}

fn items_among(texts: &[(usize, &str)]) -> Vec<bool> {
    let mut blocks = vec![column()];
    blocks.extend(
        texts
            .iter()
            .map(|&(indent, text)| vec![line(text).indented(indent)]),
    );
    let page = settle_paragraphs(vec![page_of(&blocks)]).remove(0);
    page[1..]
        .iter()
        .map(|block| block.role == Some(BlockRole::List))
        .collect()
}

#[test]
fn a_dash_or_a_number_opens_an_item_beside_another_at_its_edge() {
    for texts in [
        ["\u{2013} Usage", "\u{2013} Licence"],
        ["* Usage", "* Licence"],
        ["\u{2726} Usage", "\u{2726} Licence"],
        ["\u{25fb} Usage", "\u{25fb} Licence"],
        ["\u{1f5f2} Usage", "\u{1f5f2} Licence"],
        ["9. Usage", "10. Licence"],
        ["1) Usage", "2) Licence"],
    ] {
        assert_eq!(items_among(&[(0, texts[0]), (0, texts[1])]), [true; 2]);
        assert_eq!(
            items_among(&[(0, texts[0]), (0, "The boats leave."), (0, texts[1])]),
            [false; 3],
            "{texts:?}"
        );
        assert_eq!(
            items_among(&[(0, texts[0]), (4, "The boats leave."), (0, texts[1])]),
            [true, false, true],
            "{texts:?}"
        );
    }
}

#[test]
fn a_number_that_does_not_follow_the_one_above_opens_no_item() {
    assert_eq!(
        items_among(&[(0, "3. Usage"), (0, "7. Licence")]),
        [false; 2]
    );
    assert_eq!(
        items_among(&[(0, "3. Usage"), (0, "4) Licence")]),
        [false; 2]
    );
}

#[test]
fn a_dash_further_in_opens_an_item_under_an_item() {
    assert_eq!(
        items_among(&[(0, "\u{2022} Usage"), (3, "\u{2013} Licence")]),
        [true; 2]
    );
    assert_eq!(
        items_among(&[(0, "The boats leave."), (3, "\u{2013} Licence")]),
        [false; 2]
    );
}

#[test]
fn numbered_titles_over_paragraphs_with_an_indent_are_no_items() {
    let long = vec![full("The boats").indented(3), full("that leave")];
    let short = vec![line("Nobody waits.").indented(3)];
    let titled = |number: &str, text: &Vec<Set>| [vec![line(number)], text.clone()];
    let blocks = [
        titled("1. Usage", &long),
        titled("2. Licence", &short),
        titled("3. Support", &long),
    ]
    .concat();

    let page = settle_paragraphs(vec![page_of(&blocks)]).remove(0);

    assert_eq!(page.len(), 6);
    assert!(page.iter().all(|block| block.role.is_none()));
}

#[test]
fn a_dash_where_paragraphs_open_is_one_of_a_dialogue() {
    let blocks = [
        vec![full("The boats").indented(3), full("that leave")],
        vec![line("\u{2013} Good evening.").indented(3)],
        vec![line("\u{2013} Good night.").indented(3)],
    ];

    let page = settle_paragraphs(vec![page_of(&blocks)]).remove(0);

    assert!(page.iter().all(|block| block.role.is_none()));
}
