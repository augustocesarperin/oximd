use super::*;

#[test]
fn compact_mode_keeps_the_white_space_of_code() {
    let code = "```rust\nlet text = r#\"trailing spaces  \n\n\n    indented\"#;\n```";
    let input = format!("# Heading\n\n- First item\n\n- Second item\n\n{code}");
    let output = compact_markdown_for_ai(&input);
    assert!(output.starts_with("# Heading\n- First item\n- Second item\n"));
    assert!(output.ends_with(code), "{output}");
}

fn positioned_code(lines: &[(&str, f64, f64)]) -> Vec<StructuredLineRecord> {
    lines
        .iter()
        .map(|&(text, x, top)| StructuredLineRecord {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: Some((x, top, x + 6.0 * text.chars().count() as f64, top + 10.0)),
                tex: None,
            }],
            ..Default::default()
        })
        .collect()
}

#[test]
fn repeated_margins_survive_a_scan_without_font_metrics() {
    let mut lines = positioned_code(&[
        ("if (flag)", 40.0, 100.0),
        ("x = a;", 65.0, 112.0),
        ("else", 41.0, 124.0),
        ("x = b;", 64.0, 136.0),
    ]);
    for l in &mut lines {
        l.spans[0].is_monospace = false;
    }
    assert_eq!(listing_indents(&lines), [0, 4, 0, 4]);
    lines[3].spans[0].bbox.as_mut().unwrap().0 = 76.;
    assert_eq!(listing_indents(&lines), [0; 4]);
}

#[test]
fn a_single_nested_statement_follows_the_scanned_column_grid() {
    let mut lines = positioned_code(&[
        ("void update() {", 20., 10.),
        ("int k = 0;", 43., 22.),
        ("while (k < n)", 45., 34.),
        ("k += step;", 69., 46.),
        ("return;", 44., 58.),
        ("}", 21., 70.),
    ]);
    for line in &mut lines {
        line.spans[0].is_monospace = false;
    }
    assert_eq!(listing_indents(&lines), [0, 4, 4, 8, 4, 0]);
    lines[3].spans[0].bbox.as_mut().unwrap().0 = 82.;
    assert_eq!(listing_indents(&lines), [0; 6]);
}

#[test]
fn a_listing_indented_by_position_keeps_its_indentation() {
    let lines = positioned_code(&[
        ("fn main() {", 72.0, 100.0),
        ("let x = 1;", 96.0, 112.0),
        ("if x > 0 {", 96.0, 124.0),
        ("print(x);", 120.0, 136.0),
        ("}", 96.0, 148.0),
        ("}", 72.0, 160.0),
    ]);
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered
            .contains("fn main() {\n    let x = 1;\n    if x > 0 {\n        print(x);\n    }\n}"),
        "{rendered}"
    );
}

#[test]
fn a_listing_drawn_letter_by_letter_keeps_its_indentation() {
    let line = |text: &str, x: f64, top: f64| StructuredLineRecord {
        text: text.to_string(),
        spans: (0_u32..)
            .zip(text.chars())
            .map(|(column, letter)| {
                let left = x + 6.0 * f64::from(column);
                StructuredSpanRecord {
                    text: letter.to_string(),
                    size: 10.0,
                    is_monospace: true,
                    bbox: Some((left, top, left + 6.0, top + 10.0)),
                    ..Default::default()
                }
            })
            .collect(),
        ..Default::default()
    };
    let lines = [
        line("for tree in forest:", 72.0, 100.0),
        line("water(tree)", 96.0, 112.0),
    ];
    assert_eq!(listing_indents(&lines), [0, 4]);
}

#[test]
fn listings_without_measurable_offsets_are_left_as_written() {
    let render = |lines: &[StructuredLineRecord]| {
        render_structured_payload_markdown(BlockKind::Code, None, 0, lines, None).join("\n")
    };
    let single = positioned_code(&[("let x = compute(1, 2);", 96.0, 100.0)]);
    assert!(
        render(&single).contains("\nlet x = compute(1, 2);"),
        "{}",
        render(&single)
    );

    let flush = positioned_code(&[
        ("fn main() {", 72.0, 100.0),
        ("run();", 72.0, 112.0),
        ("}", 72.0, 124.0),
    ]);
    assert!(
        render(&flush).contains("fn main() {\nrun();\n}"),
        "{}",
        render(&flush)
    );

    let mut zero_width = positioned_code(&[
        ("fn main() {", 72.0, 100.0),
        ("run();", 96.0, 112.0),
        ("}", 72.0, 124.0),
    ]);
    for line in &mut zero_width {
        for span in &mut line.spans {
            span.bbox = span.bbox.map(|(x0, y0, _, y1)| (x0, y0, x0, y1));
        }
    }
    assert!(
        render(&zero_width).contains("fn main() {\nrun();\n}"),
        "{}",
        render(&zero_width)
    );

    let tabbed = positioned_code(&[
        ("fn main() {", 72.0, 100.0),
        ("\trun();", 72.0, 112.0),
        ("}", 72.0, 124.0),
    ]);
    assert!(
        render(&tabbed).contains("fn main() {\n\trun();\n}"),
        "{}",
        render(&tabbed)
    );
}

#[test]
fn one_far_aligned_line_does_not_flatten_the_whole_listing() {
    let lines = positioned_code(&[
        ("fn main() {", 72.0, 100.0),
        ("let total = add(1,", 96.0, 112.0),
        ("2);", 342.0, 124.0),
        ("if total > 0 {", 96.0, 136.0),
        ("print(total);", 120.0, 148.0),
        ("}", 96.0, 160.0),
        ("}", 72.0, 172.0),
    ]);
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains(
            "fn main() {\n    let total = add(1,\n2);\n    if total > 0 {\n        print(total);\n    }\n}"
        ),
        "{rendered}"
    );
}

#[test]
fn figure_labels_far_apart_are_not_reindented() {
    let lines = positioned_code(&[
        ("y = f(x) for each x {", 72.0, 100.0),
        ("0.00005", 600.0, 112.0),
        ("0.00003", 600.0, 124.0),
    ]);
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains("y = f(x) for each x {\n0.00005\n0.00003"),
        "{rendered}"
    );
}

#[test]
fn a_label_set_smaller_beside_a_listing_does_not_move_its_margin() {
    let mut lines = positioned_code(&[
        ("src/greet", 60.0, 90.0),
        ("fn main() {", 72.0, 100.0),
        ("greet();", 96.0, 112.0),
        ("}", 72.0, 124.0),
    ]);
    for span in &mut lines[0].spans {
        span.size = 9.0;
    }
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains("src/greet\nfn main() {\n    greet();\n}"),
        "{rendered}"
    );
}

#[test]
fn larger_signs_inside_a_listing_line_keep_its_indent() {
    let span = |text: &str, x: f64, top: f64, size: f64| StructuredSpanRecord {
        text: text.to_string(),
        size,
        bold: false,
        italic: false,
        is_monospace: true,
        is_math: false,
        bbox: Some((x, top, x + 6.0 * text.chars().count() as f64, top + size)),
        tex: None,
    };
    let line = |spans: Vec<StructuredSpanRecord>| StructuredLineRecord {
        text: spans.iter().map(|span| span.text.as_str()).collect(),
        spans,
        ..Default::default()
    };
    let lines = vec![
        line(vec![span("(define (twice f)", 72.0, 100.0, 10.0)]),
        line(vec![
            span("(join ", 84.0, 112.0, 10.0),
            span("\u{27E8}??\u{27E9}", 120.0, 112.0, 12.0),
            span(" f))", 144.0, 112.0, 10.0),
        ]),
        line(vec![span("(define (thrice f)", 72.0, 124.0, 10.0)]),
        line(vec![
            span("(join ", 84.0, 136.0, 10.0),
            span("\u{27E8}??\u{27E9}", 120.0, 136.0, 12.0),
            span(" f f))", 144.0, 136.0, 10.0),
        ]),
    ];
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains("(define (twice f)\n  (join \u{27E8}??\u{27E9} f))\n(define (thrice f)"),
        "{rendered}"
    );
}

#[test]
fn spaces_that_open_a_listing_line_count_where_it_starts() {
    let span = |text: &str, x: f64, top: f64| StructuredSpanRecord {
        text: text.to_string(),
        size: 10.0,
        bold: false,
        italic: false,
        is_monospace: true,
        is_math: false,
        bbox: Some((x, top, x + 6.0 * text.chars().count() as f64, top + 10.0)),
        tex: None,
    };
    let line = |spans: Vec<StructuredSpanRecord>| StructuredLineRecord {
        text: spans.iter().map(|span| span.text.as_str()).collect(),
        spans,
        ..Default::default()
    };
    let lines = vec![
        line(vec![
            span("  ", 54.0, 100.0),
            span("let sizes = [1, 2,", 66.0, 100.0),
        ]),
        line(vec![span("3, 4];", 66.0, 112.0)]),
        line(vec![
            span("  ", 54.0, 124.0),
            span("let total = 10;", 66.0, 124.0),
        ]),
    ];
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains("  let sizes = [1, 2,\n  3, 4];\n  let total = 10;"),
        "{rendered}"
    );
}

#[test]
fn a_listing_with_a_line_number_gutter_is_not_reindented() {
    let lines = positioned_code(&[
        (" 8 optional arguments:", 66.0, 100.0),
        (" 9 -h, --help show help", 66.0, 112.0),
        ("10 -c COMPANY, --company", 60.0, 124.0),
        ("linkedin profile page URL.", 246.0, 136.0),
    ]);
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains(" 8 optional arguments:\n 9 -h, --help show help\n10 -c COMPANY, --company\nlinkedin profile page URL."),
        "{rendered}"
    );
}

#[test]
fn a_listing_continued_on_a_page_with_another_margin_keeps_its_indentation() {
    let lines = positioned_code(&[
        ("fn a() {", 90.0, 600.0),
        ("let y = 2;", 114.0, 612.0),
        ("let z = 3;", 96.0, 80.0),
        ("}", 72.0, 92.0),
    ]);
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(
        rendered.contains("fn a() {\n    let y = 2;\n    let z = 3;\n}"),
        "{rendered}"
    );
}

#[test]
fn finalize_markdown_drops_trailing_empty_fence() {
    let markdown = concat!(
        "# Index\n\n",
        "Ownership, 7 borrowing, 10 references, 11.\n",
        "```\n"
    );
    let rendered = finalize(markdown);
    assert!(!rendered.ends_with("```"));
    assert!(rendered.contains("Ownership, 7"));
}

#[test]
fn a_remark_opens_with_its_mark_apart_from_the_code() {
    let remarks: [&[(&str, bool)]; 8] = [
        &[
            ("(save n) ", true),
            ("; keep the old value of ", false),
            ("n", true),
        ],
        &[("(save n)", true), ("  ; keep the old value", false)],
        &[(";; set up the smaller sum", false)],
        &[("run --all ", true), ("# builds every part", false)],
        &[("next();", true), (" // the word after it", false)],
        &[("next(); ", true), ("/", false), ("/ the word", false)],
        &[("…", false)],
        &[("done ", true), (". . . ; as before", false)],
    ];
    for line in remarks {
        assert!(holds_a_remark(&line_of_fonts(line)), "{line:?}");
    }
    let others: [&[(&str, bool)]; 6] = [
        &[("sort", true), ("; then read the rest", false)],
        &[
            ("La commande ", false),
            ("sort", true),
            (" ; puis la suite", false),
        ],
        &[("sort ", true), ("reads the whole file", false)],
        &[("next(); // the word after it", true)],
        &[("The file #2 is read last", false)],
        &[("... and the loop ends here", false)],
    ];
    for line in others {
        assert!(!holds_a_remark(&line_of_fonts(line)), "{line:?}");
    }
}

#[test]
fn aligned_comments_in_a_code_font_stay_inside_one_fence() {
    let lines = code_lines(
        &[
            "lseek(fd, 0, SEEK_SET);         /* Start of file */",
            "lseek(fd, 0, SEEK_END);         /* One past the final byte */",
            "lseek(fd, -1, SEEK_END);        /* Last byte of file */",
        ],
        true,
    );
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    let document = format!("Some examples follow.\n\n{rendered}\n\nNext.\n");
    let finalized = finalize(&document);
    assert!(
        finalized.contains(
            "```\nlseek(fd, 0, SEEK_SET);         /* Start of file */\nlseek(fd, 0, SEEK_END);"
        ),
        "{finalized}"
    );
}

#[test]
fn tab_indented_code_counts_as_indented() {
    assert!(code_line_signals("\tfmt.Println(x)", 0.0).is_code);
}

#[test]
fn code_that_shows_a_fence_is_wrapped_in_a_longer_one() {
    let block = code_block_markdown(&["```js", "const total = items.length;", "```"], true);
    let markdown = format!("Before the listing.\n\n{block}\nAfter the listing.");
    let finalized = finalize(&markdown);
    assert!(
        finalized.contains("````\n```js\nconst total = items.length;\n```\n````\n"),
        "{finalized}"
    );
    assert!(
        finalized.ends_with("````\n\nAfter the listing."),
        "{finalized}"
    );
}
