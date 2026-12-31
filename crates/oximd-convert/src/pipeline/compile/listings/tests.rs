use super::*;

use oximd_core::{MathKind, StructuredSpanRecord};

use super::group_typeset_algorithms;
use crate::pipeline::tests::compile_extracted_document_outputs;

fn block(role: BlockRole, lines: &[(f64, f64, &str)]) -> StructuredBlockRecord {
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .map(|&(left, baseline, text)| StructuredLineRecord {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: role == BlockRole::Code,
                is_math: false,
                bbox: Some((
                    left,
                    baseline - 10.0,
                    left + 6.0 * text.len() as f64,
                    baseline,
                )),
                tex: None,
            }],
            ..Default::default()
        })
        .collect();
    let raw_lines: Vec<String> = lines.iter().map(|(.., text)| text.to_string()).collect();
    StructuredBlockRecord {
        text: raw_lines.join("\n"),
        raw_lines,
        line_sizes: vec![10.0; lines.len()],
        bbox: records
            .iter()
            .filter_map(|line| line.spans[0].bbox)
            .reduce(bbox_union),
        lines: records,
        role: Some(role),
        ..Default::default()
    }
}

fn two_routines(gap: f64) -> Vec<StructuredBlockRecord> {
    vec![
        block(
            BlockRole::Code,
            &[(72.0, 100.0, "read();"), (72.0, 112.0, "sort();")],
        ),
        block(
            BlockRole::Code,
            &[
                (72.0, 112.0 + gap, "print();"),
                (72.0, 124.0 + gap, "stop();"),
            ],
        ),
    ]
}

#[test]
fn numbered_closer_keeps_its_listing_when_the_font_changes() {
    for (left, baseline, tail, joins) in [
        (20., 76., "6 >", true),
        (20., 76., "6 });", true),
        (20., 76., "9 }", false),
        (20., 76., "6 seconds", false),
        (95., 76., "6 }", false),
        (20., 92., "6 }", false),
    ] {
        let code = block(
            BlockRole::Code,
            &[(20., 50., "4 run() {"), (20., 62., "5 step();")],
        );
        let body = block(
            BlockRole::Paragraph,
            &[
                (left, baseline, tail),
                (left, baseline + 12., "New paragraph."),
            ],
        );
        let mut pages = vec![vec![code, body]];
        rejoin_listings_split_at_blank_lines(&mut pages);
        let page = &pages[0];
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].text.ends_with(tail), joins);
        assert_eq!(page[1].text == "New paragraph.", joins);
        assert!(page.iter().all(StructuredBlockRecord::lines_in_step));
        if joins {
            assert_eq!(page[0].bbox.unwrap().3, 76.);
            assert_eq!(page[1].bbox.unwrap().1, 78.);
        }
    }
}

#[test]
fn a_scanned_function_ends_at_its_matching_brace() {
    let mut page = vec![
        block(
            BlockRole::Paragraph,
            &[(20., 10., "while (active) {"), (40., 20., "if (more) {")],
        ),
        block(BlockRole::Paragraph, &[(60., 30., "++index;")]),
        block(
            BlockRole::Paragraph,
            &[(40., 40., "}"), (40., 50., "consume();")],
        ),
        block(BlockRole::Paragraph, &[(20., 60., "}")]),
        block(
            BlockRole::Paragraph,
            &[(20., 70., "Now consider the next example.")],
        ),
    ];
    let joined = join_scanned_code(page.clone());
    assert_eq!(joined.len(), 2);
    assert!(is_listing(&joined[0]) && joined[0].lines_in_step());
    assert_eq!(joined[0].lines.len(), 6);
    page[1] = block(
        BlockRole::Paragraph,
        &[(20., 30., "A paragraph interrupts this listing.")],
    );
    assert_eq!(join_scanned_code(page).len(), 5);
}

#[test]
fn successive_closers_stop_at_the_first_line_of_prose() {
    let code = block(
        BlockRole::Code,
        &[(20., 50., "4 loop {"), (20., 62., "5 step();")],
    );
    let body = block(
        BlockRole::Paragraph,
        &[
            (20., 76., "6 }"),
            (20., 88., "7 >"),
            (20., 100., "8 }"),
            (20., 112., "9 more steps remain."),
        ],
    );
    let mut pages = vec![vec![code, body]];
    rejoin_listings_split_at_blank_lines(&mut pages);
    assert!(pages[0][0].text.ends_with("6 }\n7 >\n8 }"));
    assert_eq!(pages[0][1].text, "9 more steps remain.");
}

#[test]
fn aligned_equations_with_arrows_do_not_become_a_listing() {
    let mut equations = block(
        BlockRole::Paragraph,
        &[
            (12., 50., "Mappings"),
            (25., 62., "A ← B"),
            (40., 74., "B ← C"),
            (25., 86., "A ← C"),
        ],
    );
    equations.lines[1].math_kind = Some(MathKind::Display);
    let mut page = vec![equations];
    let original = page.clone();
    group_typeset_algorithms(&mut page);
    assert_eq!(page, original);
}

#[test]
fn nested_typeset_steps_survive_as_one_listing_in_every_output() {
    let mut algorithm = block(
        BlockRole::Paragraph,
        &[
            (12., 50., "Visit"),
            (25., 62., "x ← root"),
            (25., 74., "while active"),
            (40., 86., "if any branches of the current node are ready"),
            (55., 98., "x ← next[x]"),
            (40., 110., "emit x"),
            (25., 122., "return x"),
        ],
    );
    for i in [2, 3] {
        algorithm.lines[i].spans[0].bold = true;
    }
    let tail = algorithm.split_off_lines(4);
    let caption = block(BlockRole::Paragraph, &[(12., 161., "Figure 2: Traversal.")]);
    let opts = oximd_core::Options {
        export_json: true,
        export_chunks: true,
        ai_rag: true,
        ..Default::default()
    };
    let (md, json, chunks) =
        compile_extracted_document_outputs(vec![vec![algorithm, tail, caption]], &opts).unwrap();
    let listing = "Visit\n  x ← root\n  while active\n    if any branches of the current node are ready\n      x ← next[x]\n    emit x\n  return x";
    assert!(md.contains(&format!("{listing}\n```")), "{md}");
    assert!(md.contains("Figure 2: Traversal."), "{md}");
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(doc["pages"][0]["blocks"][0]["text"], listing);
    let rag: serde_json::Value = serde_json::from_str(&chunks).unwrap();
    assert_eq!(rag["chunks"][0]["kind"], "code");
    assert!(rag["chunks"][0]["text"].as_str().unwrap().contains(listing));
}

#[test]
fn a_listing_is_joined_over_the_blank_lines_its_document_uses() {
    let mut half_lines = vec![two_routines(18.0), two_routines(18.0)];
    rejoin_listings_split_at_blank_lines(&mut half_lines);
    assert_eq!(half_lines[0].len(), 1);
    assert_eq!(
        half_lines[0][0].text,
        "read();\nsort();\n\nprint();\nstop();"
    );
    assert!(half_lines[0][0].lines_in_step());

    let mut whole_lines = vec![two_routines(24.0), two_routines(24.0), two_routines(18.0)];
    rejoin_listings_split_at_blank_lines(&mut whole_lines);
    let blocks: Vec<usize> = whole_lines.iter().map(Vec::len).collect();
    assert_eq!(blocks, [1, 1, 2]);
}

#[test]
fn a_listing_is_joined_over_blank_lines_its_pages_stretch_apart() {
    let mut pages: Vec<StructuredPageRecord> =
        [16.8, 18.0, 19.2, 20.4, 21.6].map(two_routines).into();
    rejoin_listings_split_at_blank_lines(&mut pages);
    let blocks: Vec<usize> = pages.iter().map(Vec::len).collect();
    assert_eq!(blocks, [1, 1, 1, 1, 1]);
}

#[test]
fn the_next_line_of_a_listing_belongs_to_it_in_any_size() {
    for (gap, blocks) in [(12.0, 1), (24.0, 3)] {
        let mut cut = block(BlockRole::Code, &[(72.0, 112.0 + gap, "--snip--")]);
        cut.lines[0].spans[0].size = 8.0;
        let mut page = two_routines(2.0 * gap);
        page.insert(1, cut);
        let mut pages = vec![page];
        rejoin_listings_split_at_blank_lines(&mut pages);
        assert_eq!(pages[0].len(), blocks, "{gap}");
    }
}

#[test]
fn a_name_in_another_size_over_a_listing_is_no_line_of_it() {
    let mut name = block(BlockRole::Code, &[(72.0, 75.0, "settings.toml")]);
    name.lines[0].spans[0].size = 11.0;
    let mut page = two_routines(12.0);
    page.insert(0, name);
    let mut pages = vec![page];
    rejoin_listings_split_at_blank_lines(&mut pages);
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    let listing = "read();\nsort();\nprint();\nstop();";
    assert_eq!(texts, ["settings.toml", listing]);
}

#[test]
fn a_note_in_the_margin_does_not_split_the_listing_it_stands_beside() {
    let mut page = two_routines(12.0);
    page.insert(1, block(BlockRole::Paragraph, &[(20.0, 112.0, "Beware")]));
    let mut pages = vec![page];
    rejoin_listings_split_at_blank_lines(&mut pages);
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(texts, ["read();\nsort();\nprint();\nstop();", "Beware"]);
}

#[test]
fn a_listing_goes_on_over_the_page_at_its_own_indent() {
    let prose = |left: f64| {
        block(
            BlockRole::Paragraph,
            &[(left, 60.0, "The routine is short.")],
        )
    };
    let pages = vec![
        vec![
            prose(50.0),
            block(BlockRole::Code, &[(50.0, 700.0, "while (busy) {")]),
            block(BlockRole::Furniture, &[(50.0, 760.0, "12")]),
        ],
        vec![
            block(
                BlockRole::Code,
                &[(104.0, 80.0, "work();"), (80.0, 92.0, "}")],
            ),
            prose(80.0),
        ],
    ];
    let kinds = [
        vec![BlockKind::Paragraph, BlockKind::Code, BlockKind::Furniture],
        vec![BlockKind::Code, BlockKind::Paragraph],
    ];

    let turns = listings_over_page_breaks(&pages, &kinds);

    assert_eq!(turns[1].taken, Some(0));
    let (listing, lines) = turns[0].continued.as_ref().unwrap();
    assert_eq!(*listing, 1);
    let lefts: Vec<f64> = lines
        .iter()
        .filter_map(|line| line.spans[0].bbox)
        .map(|(left, ..)| left)
        .collect();
    assert_eq!(lefts, [50.0, 74.0, 50.0]);
    assert!(lines[1].spans[0].bbox.unwrap().1 >= 700.0);
}

#[test]
fn a_label_that_keeps_the_box_of_the_listing_it_was_split_from_still_stands_beside_it() {
    let mut label = block(BlockRole::Paragraph, &[(20.0, 112.0, "Beware")]);
    label.bbox = Some((20.0, 90.0, 200.0, 112.0));
    let mut page = two_routines(12.0);
    page.insert(1, label);
    let mut pages = vec![page];
    rejoin_listings_split_at_blank_lines(&mut pages);
    assert_eq!(pages[0].len(), 2);
}

#[test]
fn plain_code_is_not_a_source_label() {
    let mut line = StructuredLineRecord {
        text: "example.org/ch/sample".into(),
        spans: vec![Default::default()],
        ..Default::default()
    };
    assert!(!source_path(&line));
    line.spans[0].italic = true;
    assert!(source_path(&line));
    line.text = "total/count".into();
    assert!(!source_path(&line));
}
