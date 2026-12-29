use super::*;
use oximd_core::StructuredSpanRecord;

fn render_structured_payload_markdown(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    super::render_structured_payload_markdown(
        kind,
        heading_level,
        heading_line_count,
        lines,
        table_grid,
        false,
    )
}

fn finalize(markdown: &str) -> String {
    finalize_markdown_output(markdown, false)
}

#[test]
fn a_literal_pipe_is_escaped_only_when_writing_the_table() {
    let rows = vec![vec!["Key".to_string()], vec!["A|B".to_string()]];
    assert_eq!(
        render_blocks(&[Block::Table(rows)]),
        "| Key |\n| --- |\n| A\\|B |"
    );
}

#[test]
fn prose_retains_numbers_and_horizontal_rules() {
    use super::text_repair::normalize_simple_rendered_line_text as normalize;
    for value in ["2024", "150", "-5", "Page 12", "-----"] {
        assert_eq!(normalize(value, BlockKind::Paragraph), value);
    }
    assert_eq!(normalize("-", BlockKind::Paragraph), "");
}

#[test]
fn compact_spacing_respects_paragraphs_sections_and_literal_fences() {
    let code = "````md\n# Example\n\n```\n\n\n  text  \n````";
    let input =
        format!("## Setup\n\nFirst.\n\nSecond.\n\n{code}\n\nDone.\n\n## Next\n\n{code}\n\n## End");
    let expected =
        format!("## Setup\nFirst.\n\nSecond.\n{code}\nDone.\n\n## Next\n{code}\n\n## End");
    assert_eq!(compact_markdown_for_ai(&input), expected);
    assert_eq!(compact_markdown_for_ai(&expected), expected);
}

#[test]
fn ai_structure_compaction_keeps_code_whitespace() {
    let code = "```rust\nlet text = r#\"trailing spaces  \n\n\n    indented\"#;\n```";
    let input = format!("# Heading\n\n- First item\n\n- Second item\n\n{code}");
    let output = compact_markdown_for_ai(&input);
    assert!(output.starts_with("# Heading\n- First item\n- Second item\n"));
    assert!(output.ends_with(code), "{output}");
}

#[test]
fn ai_structure_renders_exact_span_spacing_without_splitting_words() {
    let line = StructuredLineRecord {
        text: "fidelity word".to_string(),
        spans: ["fi", "delity ", "word"]
            .into_iter()
            .enumerate()
            .map(|(index, text)| StructuredSpanRecord {
                text: text.to_string(),
                size: 12.0,
                bold: index == 2,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            })
            .collect(),
        ..Default::default()
    };
    assert_eq!(render_structured_line_record(&line), "fidelity **word**");

    let mut styled = line;
    styled.spans[1].bold = true;
    assert_eq!(render_structured_line_record(&styled), "fi**delity word**");
    styled.spans[2].bold = false;
    assert_eq!(render_structured_line_record(&styled), "fi**delity** word");
}

#[test]
fn table_render_has_separator() {
    let grid = vec![
        vec!["A".to_string(), "B".to_string()],
        vec!["1".to_string(), "2".to_string()],
    ];
    let lines = render_markdown_table(&grid);
    assert_eq!(lines[0], "| A | B |");
    assert!(lines[1].contains("---"));
}

#[test]
fn table_render_right_aligns_numeric_cells_with_punctuation() {
    let grid = vec![
        vec!["Label".to_string(), "Value".to_string()],
        vec!["North".to_string(), "$1,234.50".to_string()],
        vec!["South".to_string(), "(5.0%)".to_string()],
        vec!["West".to_string(), "- 42".to_string()],
    ];

    let lines = render_markdown_table(&grid);
    assert_eq!(lines[1], "| :--- | ---: |");
}

#[test]
fn an_empty_header_cell_stays_empty_instead_of_copying_its_neighbour() {
    let grid = vec![
        vec!["Period".to_string(), "".to_string(), "Total".to_string()],
        vec!["Q1".to_string(), "North".to_string(), "10".to_string()],
    ];

    let lines = render_markdown_table(&grid);

    assert_eq!(lines[0], "| Period |  | Total |");
}

#[test]
fn a_first_row_of_figures_keeps_its_empty_cells_empty() {
    let grid = vec![
        ["FSTP", "m80", "17", "8", "5", ""]
            .map(String::from)
            .to_vec(),
        ["FXCH", "r", "1", "0", "0.25", "P0123"]
            .map(String::from)
            .to_vec(),
    ];

    let lines = render_markdown_table(&grid);

    assert_eq!(lines[0], "| FSTP | m80 | 17 | 8 | 5 |  |");
}

#[test]
fn table_render_keeps_multiline_cells_llm_readable() {
    let grid = vec![
        vec!["Queue".to_string(), "Status".to_string()],
        vec!["alpha".to_string(), "manual\nreview | needed".to_string()],
    ];

    let lines = render_markdown_table(&grid);
    assert_eq!(lines[2], "| alpha | manual<br>review \\| needed |");
}

#[test]
fn table_render_preserves_cell_text() {
    let lines = render_markdown_table(&[
        vec![
            "Queue".to_string(),
            "Owner".to_string(),
            "ETA".to_string(),
            "Status note".to_string(),
        ],
        vec![
            "alpha-run".to_string(),
            "Maya".to_string(),
            "12:30".to_string(),
            "manual review needed".to_string(),
        ],
        vec![
            "beta-run".to_string(),
            "Leon".to_string(),
            "".to_string(),
            "waiting on upstream ack".to_string(),
        ],
    ]);

    assert!(
        lines
            .iter()
            .any(|line| line.contains("| alpha-run | Maya | 12:30 | manual review needed |")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("| beta-run | Leon |  | waiting on upstream ack |")),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|line| line.contains("May a")));
    assert!(!lines.iter().any(|line| line.contains("up stream")));
}

#[test]
fn finalize_markdown_repairs_common_c1_book_punctuation() {
    let markdown = "For starters, I\u{0090}ll quote \u{008d}architecture\u{008e}\u{0084}carefully.";
    assert_eq!(
        finalize(markdown),
        "For starters, I'll quote \"architecture\"\u{2014}carefully."
    );
}

#[test]
fn hard_code_signal_ignores_plain_prose_parentheses() {
    assert!(!line_has_hard_code_signal_for_reflow(
        "This guide picks up where The Converter Handbook (\"the handbook\") leaves off."
    ));
    assert!(line_has_hard_code_signal_for_reflow(
        "value.push_str(foo.bar())"
    ));
}

#[test]
fn finalize_markdown_can_preserve_cover_cluster_when_routing_disables_it() {
    let markdown = concat!(
        "# Clean Architecture\n\n",
        "About This E-Book\n\n",
        "Copyright 2025 Pearson Education\n\n",
        "# Chapter 1 What Is Design?\n\n",
        "Body paragraph.\n",
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("# Clean Architecture"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("# Chapter 1 What Is Design?"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("About This E-Book"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("Copyright 2025 Pearson Education"),
        "rendered={rendered}"
    );
}

#[test]
fn finalize_markdown_keeps_early_non_toc_table_after_title_context() {
    let markdown = concat!(
        "# Performance Report\n\n",
        "This report compares current measurements.\n\n",
        "| Metric | Value |\n",
        "|:--- | ---: |\n",
        "| Throughput | 120 |\n",
        "| Error rate | 0.1 |\n\n",
        "**Foreword**\n\n",
        "The report explains how these values were measured.\n",
    );

    let rendered = finalize(markdown);

    assert!(
        rendered.contains("| Metric | Value |"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("| Throughput | 120 |"),
        "rendered={rendered}"
    );
    assert!(rendered.contains("**Foreword**"), "rendered={rendered}");
}

#[test]
fn finalize_markdown_keeps_numbered_list_and_page_break_separate() {
    let markdown = "Intro paragraph.\n\n7)  Investment Committee:\n\n---\n\nNext paragraph.\n";
    assert_eq!(
        finalize(markdown),
        "Intro paragraph.\n\n7) Investment Committee:\n\n---\n\nNext paragraph."
    );
}

#[test]
fn finalize_markdown_unfences_backmatter_index_text() {
    let markdown = "# Index A\n\n```rust\nINDEX Fast Text, 188, 191 fit function, 304, 319, 330, 333\nModel building, 302-307 Model training, 343 tokenization, 193\nPostgres database, 159 Docker, 160 table creation, 161\n```\n";
    let rendered = finalize(markdown);
    assert!(!rendered.contains("```rust\nINDEX Fast Text"));
    assert!(rendered.contains("INDEX Fast Text, 188, 191"));
}

fn code_lines(texts: &[&str], monospace: bool) -> Vec<StructuredLineRecord> {
    texts
        .iter()
        .map(|text| StructuredLineRecord {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size: 9.0,
                bold: false,
                italic: false,
                is_monospace: monospace,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        })
        .collect()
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
fn code_font_blocks_keep_their_fence_even_with_wordy_comments() {
    let lines = code_lines(
        &[
            "x = 1 // named variable",
            "*p = true // indirect variable",
            "person.name = \"bob\" // struct field",
            "total[i] = total[i] * factor // element of a list or a map",
        ],
        true,
    );
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    let document = format!("The value is updated by an assignment.\n\n{rendered}\n\nNext.\n");
    let finalized = finalize(&document);
    assert!(
        finalized.contains("```\nx = 1 // named variable\n*p = true // indirect variable\n"),
        "{finalized}"
    );
}

#[test]
fn a_command_with_options_stays_in_its_code_block() {
    let lines = code_lines(&["samplectl serve -d -p 8000:8000 example/advisor"], true);
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(rendered.starts_with("```"), "{rendered}");
}

#[test]
fn a_sentence_that_mentions_an_option_is_no_command() {
    let lines = code_lines(
        &[
            "The same profile can be used for every process of a machine",
            "through a single flag of the agent, --profile-default. Then the name given in",
            "the settings is needed only by the others.",
        ],
        true,
    );
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(!rendered.contains("```"), "{rendered}");
}

#[test]
fn prose_guessed_as_code_without_a_code_font_renders_as_a_paragraph() {
    let lines = code_lines(
        &[
            "Arity refers to the number of arguments that a function takes, and",
            "currying turns a function of several arguments into a chain of calls.",
        ],
        false,
    );
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(!rendered.contains("```"), "{rendered}");
    assert!(rendered.contains("Arity refers to the number of arguments"));
}

#[test]
fn text_after_a_second_bold_run_on_the_first_line_is_kept() {
    let markdown = concat!(
        "**Executive** firms suffer from a load of rules that is getting in **Summary** the way of ",
        "doing business, and the laws enacted over the years have created barriers to ideas, money ",
        "and the creation of jobs.\n\n",
        "Body starts here.\n"
    );

    let rendered = finalize(markdown);

    assert!(rendered.contains("the creation of jobs"), "{rendered}");
}

#[test]
fn finalize_markdown_repairs_readability_artifacts_outside_code_only() {
    let markdown = concat!(
        "Plain prose about the zone ’ s list and the \" Buddy System \" section.\n\n",
        "```rust\n",
        "let marker = \"zone ’ s \\\" Buddy \\\"\";\n",
        "```\n"
    );
    let rendered = finalize(markdown);
    assert!(rendered.contains("the zone's list"), "{rendered}");
    assert!(
        rendered.contains("the \"Buddy System\" section"),
        "{rendered}"
    );
    assert!(
        rendered.contains("let marker = \"zone ’ s \\\" Buddy \\\"\";"),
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
fn finalize_markdown_fences_code_blocks() {
    let markdown = concat!(
        "Intro paragraph.\n\n",
        "package main\n",
        "import \"os\"\n\n",
        "func main() {\n",
        "    fmt.Println(\"hi\")\n",
        "}\n\n",
        "Next paragraph.\n",
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains(
            "```go\npackage main\nimport \"os\"\n\nfunc main() {\n    fmt.Println(\"hi\")\n}\n```"
        ),
        "Expected fenced code block in markdown output, rendered={rendered}"
    );
}

#[test]
fn finalize_markdown_does_not_fence_lists() {
    let markdown = "Intro\n\n- one\n- two\n\nNext\n";
    assert_eq!(finalize(markdown), "Intro\n\n- one\n- two\n\nNext");
}

#[test]
fn finalize_markdown_does_not_fence_intro_paragraph() {
    let markdown = concat!(
        "Introduction\n",
        "Go is the most exciting new mainstream programming language to appear in\n",
        "recent decades. Like modern network operations, Go has taken aim at 21st\n",
        "century infrastructures, particularly in the cloud.\n",
        "The Go programming language is a modern language released in 2009 by an\n",
        "internal team at Google. As an engineered language (rather than something\n",
        "that evolved over time), Go comes with several key advantages. It uses a\n",
    );
    let rendered = finalize(markdown);
    assert!(
        !rendered.contains("```"),
        "plain intro prose must not be fenced as code"
    );
}

#[test]
fn finalize_markdown_keeps_normal_opening_without_toc_cluster() {
    let markdown = concat!(
        "# Programming Rust\n\n",
        "## Chapter 1: A Tour of Rust\n\n",
        "Rust is a systems programming language focused on safety, speed, and concurrency.\n\n",
        "This opening paragraph should remain because it is real body content.\n",
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("# Programming Rust"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("## Chapter 1: A Tour of Rust"),
        "rendered={rendered}"
    );
    assert!(rendered.contains("Rust is a systems programming language"));
}

#[test]
fn a_year_can_close_an_author_reference_but_does_not_extend_a_closed_sentence() {
    let vocab = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "A different interpretation (Ramos et al.",
            "2022; Ruiz 2024) explains why.",
            &vocab
        )
        .as_deref(),
        Some("A different interpretation (Ramos et al. 2022; Ruiz 2024) explains why.")
    );
    for (a, b) in [
        ("Ramos et al.", "2022; Ruiz 2024) explains why."),
        (
            "A different interpretation (Ramos et al.",
            "2022 marks the next step.",
        ),
        (
            "A different interpretation (Ramos et al.",
            "123) example list",
        ),
    ] {
        assert_eq!(join_paragraph_continuation(a, b, &vocab), None);
    }
}

#[test]
fn a_word_hyphenated_across_a_page_break_is_rejoined_when_the_book_uses_it_whole() {
    let vocabulary = Vocabulary::of_lines(["Consequently, the figure shows it."]);
    assert_eq!(
        join_paragraph_continuation(
            "Few experts share what they have learned. Conse-",
            "quently, programmers have little to go on.",
            &vocabulary,
        )
        .as_deref(),
        Some(
            "Few experts share what they have learned. Consequently, programmers have little to go on."
        )
    );
    assert_eq!(
        join_paragraph_continuation("as shown in Fig-", "ure 5-3, the parts", &vocabulary)
            .as_deref(),
        Some("as shown in Figure 5-3, the parts")
    );
}

#[test]
fn a_word_cut_by_a_page_break_closes_up_like_one_cut_by_a_line_end() {
    let vocabulary =
        Vocabulary::of_lines(["The speed is high and the temperature of the disk low."]);
    for (previous, current, expected) in [
        (
            "The disk runs at high-",
            "temperature for hours.",
            "The disk runs at high-temperature for hours.",
        ),
        (
            "The chance of that is van-",
            "ishingly small.",
            "The chance of that is vanishingly small.",
        ),
        (
            "Ele preserva a estru-",
            "tura do documento.",
            "Ele preserva a estrutura do documento.",
        ),
    ] {
        assert_eq!(
            join_paragraph_continuation(previous, current, &vocabulary).as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn halves_that_make_no_known_word_are_not_fused_across_a_page_break() {
    let vocabulary = Vocabulary::of_lines(["The next chapter will show the rest."]);
    assert_eq!(
        join_paragraph_continuation(
            "one of the hardest parts of any pro-",
            "will show",
            &vocabulary
        )
        .as_deref(),
        Some("one of the hardest parts of any pro- will show")
    );
}

#[test]
fn a_hyphen_across_a_page_break_stays_when_the_joined_word_is_not_in_the_book() {
    let vocabulary =
        Vocabulary::of_lines(["Good architecture is largely independent of the machine."]);
    assert_eq!(
        join_paragraph_continuation(
            "Good architecture is largely machine-",
            "and language-independent.",
            &vocabulary,
        )
        .as_deref(),
        Some("Good architecture is largely machine- and language-independent.")
    );
}

fn line_of_fonts(parts: &[(&str, bool)]) -> StructuredLineRecord {
    StructuredLineRecord {
        text: parts.iter().map(|(text, _)| *text).collect(),
        spans: parts
            .iter()
            .map(|(text, monospace)| StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                is_monospace: *monospace,
                ..StructuredSpanRecord::default()
            })
            .collect(),
        ..StructuredLineRecord::default()
    }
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
fn prose_that_quotes_code_inline_stays_one_paragraph() {
    let lines = vec![
        line_of_fonts(&[("Rust will infer the types of its arguments, along", false)]),
        line_of_fonts(&[
            ("with its return type. In this case, ", false),
            ("crossbeam::scope", true),
            (" calls the", false),
        ]),
        line_of_fonts(&[
            ("closure, passing as the ", false),
            ("spawner", true),
            (" argument a value the", false),
        ]),
        line_of_fonts(&[
            ("The argument ", false),
            ("|spawner| { ... }", true),
            (" is a closure that", false),
        ]),
        line_of_fonts(&[("waits for all such threads to finish.", false)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    let written: Vec<&String> = rendered
        .iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(written.len(), 1, "{rendered:?}");
    assert!(!written[0].starts_with("```"), "{rendered:?}");
}

#[test]
fn a_paragraph_whose_every_line_quotes_code_is_not_fenced() {
    let lines = vec![
        line_of_fonts(&[
            ("renamed our looping variable. The expression ", false),
            ("Complex { re:", true),
        ]),
        line_of_fonts(&[
            ("0.0, im: 0.0 }", true),
            (" is the way we write complex zero using the", false),
        ]),
        line_of_fonts(&[
            ("num", true),
            (" crate's ", false),
            ("Complex", true),
            (" type. ", false),
            ("Complex", true),
            (" is a Rust structure type (or", false),
        ]),
        line_of_fonts(&[("struct), defined like this:", false)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line.starts_with("```")),
        "{rendered:?}"
    );
}

#[test]
fn a_listing_with_a_note_beside_its_lines_stays_fenced() {
    let lines = vec![
        line_of_fonts(&[("class EmployeeList {", true)]),
        line_of_fonts(&[
            ("The abstraction of these    ", false),
            ("    Employee FirstItem();", true),
        ]),
        line_of_fonts(&[
            ("routines is at the list level.    ", false),
            ("    Employee LastItem();", true),
        ]),
        line_of_fonts(&[("}", true)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    let item = rendered
        .iter()
        .position(|line| line.contains("Employee FirstItem();"))
        .expect("the listing line is kept");
    let fences_before = rendered[..item]
        .iter()
        .filter(|line| line.starts_with("```"))
        .count();
    assert_eq!(fences_before % 2, 1, "{rendered:?}");
}

#[test]
fn an_indented_paragraph_that_quotes_code_is_not_fenced() {
    let lines = vec![
        line_of_fonts(&[("        names are separated by spaces.", false)]),
        line_of_fonts(&[(
            "        names may be quoted with '...'; the quotes are dropped;",
            false,
        )]),
        line_of_fonts(&[(
            "                inside '...', '' stands for ' and a space is kept.",
            false,
        )]),
        line_of_fonts(&[(
            "        there can be any number of names of any length;",
            false,
        )]),
        line_of_fonts(&[
            ("                returns ", false),
            ("EMPTY", true),
            (" if no name was read at all.", false),
        ]),
        line_of_fonts(&[("        a name must be copied to be kept;", false)]),
        line_of_fonts(&[
            ("        undefined if called before ", false),
            ("readnames", true),
            (" is called.", false),
        ]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line.starts_with("```")),
        "{rendered:?}"
    );
}

#[test]
fn a_sentence_that_quotes_code_is_not_fenced_at_the_end() {
    let text = "Some words before.\n\nenum variant that holds a `Shape::Square` variant; then the pattern binds its two inner `u32` values. The second arm also matches a `Message::Resize` enum variant, but the inner enum matches `Shape::Circle` instead. We can state both conditions in one `match` expression.\n\nSome words after.";
    assert_eq!(crate::code_fences::fence_code_blocks(text), text);
}

#[test]
fn a_paragraph_whose_lines_open_with_code_and_go_on_in_words_is_not_fenced() {
    let lines = vec![
        line_of_fonts(&[("A type may leave its size open. To allow it,", false)]),
        line_of_fonts(&[
            ("declare it as ", false),
            ("struct Cell<T: ?Sized> { inner: Box<T> }", true),
            (", and then", false),
        ]),
        line_of_fonts(&[
            ("struct Cell<T: ?Sized> { ... }", true),
            (" takes both kinds. The ", false),
            ("?Sized", true),
        ]),
        line_of_fonts(&[("part is the only new thing here.", false)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line.starts_with("```")),
        "{rendered:?}"
    );
}

#[test]
fn a_sentence_whose_last_line_is_mostly_code_is_not_fenced() {
    for (code, close) in [
        ("Error::MissingField", " error."),
        ("Reader<File>", ":"),
        ("== 0", ")."),
        ("parse::<Row>()", " and "),
    ] {
        let lines = vec![
            line_of_fonts(&[("This does the same for the whole file. If a row", false)]),
            line_of_fonts(&[("is cut short, the call gives back an", false)]),
            line_of_fonts(&[(code, true), (close, false)]),
        ];
        let rendered =
            render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
        let written: Vec<&String> = rendered
            .iter()
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert_eq!(written.len(), 1, "{rendered:?}");
        assert!(!written[0].starts_with("```"), "{rendered:?}");
    }
}

#[test]
fn a_listing_below_a_sentence_is_fenced_though_its_lines_end_in_the_text_font() {
    let lines = vec![
        line_of_fonts(&[("The loop below goes over the rows of the file", false)]),
        line_of_fonts(&[("let mut total = 0;", true), (" // rows so far", false)]),
        line_of_fonts(&[("for row in rows {", true), (" \u{2776}", false)]),
        line_of_fonts(&[("    total += 1;", true)]),
        line_of_fonts(&[("}", true)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    let open = rendered
        .iter()
        .position(|line| line.starts_with("```"))
        .expect("the listing is fenced");
    assert!(
        rendered[open + 1].starts_with("let mut total"),
        "{rendered:?}"
    );
}

#[test]
fn monospaced_diagnostics_keep_their_lines_without_a_language() {
    let lines = [
        "Check failed: (received == expected),",
        "function compareResults, file example.cc, line 16.",
    ]
    .map(|text| line_of_fonts(&[(text, true)]));
    let rendered = render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None);
    assert_eq!(
        rendered,
        [
            "```",
            lines[0].text.as_str(),
            lines[1].text.as_str(),
            "```",
            ""
        ]
    );
}

#[test]
fn prose_that_holds_a_formula_with_braces_is_not_fenced() {
    let lines = vec![
        line_of_fonts(&[("Assume the reader keeps a set of rules R = {r", false)]),
        line_of_fonts(&[("i}ni=1 and the costs C = {c(r)} that go with", false)]),
        line_of_fonts(&[("them, so that each rule is weighed the same way.", false)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    let written: Vec<&String> = rendered
        .iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(written.len(), 1, "{rendered:?}");
    assert!(!written[0].starts_with("```"), "{rendered:?}");
}

#[test]
fn notation_set_in_the_text_font_is_no_code_by_itself() {
    let lines = [
        "We weigh each rule by its two sides,",
        "w(r) = a(r) + b(r)",
        "W(R) = {w(r)} \u{2264} 1",
        "and keep the rules that weigh the least.",
    ]
    .map(|text| line_of_fonts(&[(text, false)]));
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(!rendered.join("\n").contains("```"), "{rendered:?}");
}

#[test]
fn the_address_in_a_reference_is_a_link_not_a_listing() {
    let line = line_of_fonts(&[
        ("Manual. ", false),
        ("https://docs.example/", true),
        ("data/reference.html?name=alpha#part", true),
        (". Read today.", false),
    ]);
    assert!(quotes_code_inline(&line));
    let md = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &[line], None);
    assert_eq!(
        md[0],
        "Manual. <https://docs.example/data/reference.html?name=alpha#part>. Read today."
    );
    for source in [
        "curl https://host.test/foo",
        "url = \"https://host.test/foo\"",
    ] {
        assert!(!quotes_code_inline(&line_of_fonts(&[(source, true)])));
    }
}

#[test]
fn the_rest_of_a_link_cut_at_a_line_end_is_not_fenced() {
    for (opens, rest) in [
        ("https://example.", vec!["org/notes/tables?id=4QxT2."]),
        (
            "https:",
            vec!["//example.org/collections/", "notes/831/items/1.0042."],
        ),
    ] {
        let mut lines = vec![
            line_of_fonts(&[(
                "Lee, K. Notes on reading tables. In Proceedings of the",
                false,
            )]),
            line_of_fonts(&[("Workshop on Layout, 2021. URL ", false), (opens, true)]),
        ];
        lines.extend(rest.iter().map(|piece| line_of_fonts(&[(piece, true)])));
        lines.push(line_of_fonts(&[(
            "Mori, T. A second paper with its own title, 2020.",
            false,
        )]));
        let rendered =
            render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
        assert!(
            !rendered.iter().any(|line| line.starts_with("```")),
            "{rendered:?}"
        );
    }
}

#[test]
fn a_listing_inside_prose_is_still_fenced() {
    let lines = vec![
        line_of_fonts(&[("Here is the loop that renders each band in turn:", false)]),
        line_of_fonts(&[("for (i, band) in bands.into_iter().enumerate() {", true)]),
        line_of_fonts(&[("    let top = rows_per_band * i;", true)]),
        line_of_fonts(&[("}", true)]),
        line_of_fonts(&[("Each thread gets its own band of pixels.", false)]),
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        rendered.iter().any(|line| line.starts_with("```")),
        "{rendered:?}"
    );
    assert!(
        rendered
            .iter()
            .any(|line| line.contains("let top = rows_per_band * i;")),
        "{rendered:?}"
    );
}

#[test]
fn the_finished_text_keeps_every_title_and_every_table_row() {
    for text in [
        "## 5 Acknowledgments\n\nWe thank the reviewers.",
        "**CLI**\n\nThe tool also runs without a window.",
        "`cxx`\n\nThis crate joins two languages.",
        "### Challenges\n\nWrite one.\n\n### CHALLENGES\n\nWrite another.",
        "## LEACH\n\n## LEACH and its limits\n\nEvery node takes a turn.",
        "| Task | First | Second | Note |\n| --- | --- | --- | --- |\n| LOP | - - - - | - - - - - - | The best of all eight runs is shown here. |",
    ] {
        assert_eq!(finalize(text), text);
    }
}

#[test]
fn finalize_markdown_normalizes_spaced_numbered_prose_lines() {
    let markdown = concat!(
        "7.       Tables         and             figures:                     rules,         grids            and          the          figures       drawn          as      images\n",
        "(Chapter 56 to Chapter 61).\n\n",
        "8.       Advanced       PDF             topics:           fonts                     (Chapter         62);         tagged       PDF           pages          (Chapter 63);\n",
        "for      readers        who             want              to         check what     each             chapter                   has           taught them    so that\n",
        "material.\n",
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("7. Tables and figures: rules, grids and the figures drawn as images"),
        "rendered={rendered}"
    );
    assert!(
        rendered
            .contains("8. Advanced PDF topics: fonts (Chapter 62); tagged PDF pages (Chapter 63);"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("for readers who want to check what each chapter has taught them"),
        "rendered={rendered}"
    );
    assert!(!rendered.contains("       "));
}

#[test]
fn render_structured_payload_does_not_fence_monospace_spaced_prose() {
    let lines = vec![
        StructuredLineRecord {
            text: "I n tr o du c tio n".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "I n tr o du c tio n".to_string(),
                size: 12.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "T h is is p r o s e".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "T h is is p r o s e".to_string(),
                size: 12.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line == "```"),
        "spaced prose should stay prose even when spans are monospace"
    );
}

#[test]
fn render_structured_payload_fences_monospace_code_block() {
    let lines = vec![
        StructuredLineRecord {
            text: "package main".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "package main".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "func main() {".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "func main() {".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "    fmt.Println(\"hi\")".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "    fmt.Println(\"hi\")".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "}".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "}".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(rendered.first().map(String::as_str), Some("```go"));
}

#[test]
fn render_structured_payload_splits_mixed_prose_and_code() {
    let lines = vec![
        StructuredLineRecord {
            text: "on the os.File object to render the I/O unusable.".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "on the os.File object to render the I/O unusable.".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "package main".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "package main".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "import \"os\"".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "import \"os\"".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "func main() {".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "func main() {".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "on the os.File object to render the I/O unusable."
    );
    assert!(rendered.iter().any(|line| line == "```go"));
    assert!(rendered.iter().any(|line| line == "package main"));
}

#[test]
fn render_structured_payload_fences_single_anchor_code_with_continuation() {
    let lines = vec![
        StructuredLineRecord {
            text: "file, err := os.OpenFile(path,".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "file, err := os.OpenFile(path,".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "O_RDONLY, 0644)".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "O_RDONLY, 0644)".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(rendered.first().map(String::as_str), Some("```"));
    assert!(rendered.iter().any(|line| line == "O_RDONLY, 0644)"));
}

#[test]
fn render_structured_payload_does_not_fence_short_toc_fragments() {
    let lines = vec![
        StructuredLineRecord {
            text: "1.5 File Tree Walk".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "1.5 File Tree Walk".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "dW".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "dW".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "riting".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "riting".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line == "```"),
        "TOC fragments should remain prose"
    );
}

#[test]
fn render_structured_payload_does_not_treat_go_prose_as_keyword_code() {
    let lines = vec![
        StructuredLineRecord {
            text: "Go is the most exciting new mainstream programming language.".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "Go is the most exciting new mainstream programming language.".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "The examples are explained for additional clarification.".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "The examples are explained for additional clarification.".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line == "```"),
        "capitalized prose about Go must stay prose"
    );
}

#[test]
fn finalize_markdown_output_promotes_bold_chapter_leads() {
    let markdown = "**Chapter 10.2: Command-line Arguments** Command-line arguments are useful.\n";
    assert_eq!(
        finalize(markdown),
        "## Chapter 10.2: Command-line Arguments\n\nCommand-line arguments are useful."
    );
}

#[test]
fn render_structured_payload_does_not_treat_semicolon_prose_as_code() {
    let lines = vec![
        StructuredLineRecord {
            text: "Go programming; however, the examples are explained for additional".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "Go programming; however, the examples are explained for additional"
                    .to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "language itself. This book's approach is practical; readers are encouraged to"
                .to_string(),
            spans: vec![StructuredSpanRecord {
                text:
                    "language itself. This book's approach is practical; readers are encouraged to"
                        .to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(
        !rendered.iter().any(|line| line == "```"),
        "semicolon prose must stay prose"
    );
}

#[test]
fn render_and_finalize_do_not_fence_real_intro_excerpt() {
    let texts = [
        "I ntroduc tion",
        "Go is the most excitingnew mainstream programming language to appear in",
        "recent decades. Like modernnetwork operations, Go has taken aim at 21st",
        "century infrastructures, particularly in the cloud. This book illustrates how to",
        "apply Go programming to network operations. The topics cover commonuse",
        "cases through examples that are designed to act as a guide and serve as a",
        "reference.",
        "The reader is assumed to have alreadygained a fundamental understanding of",
        "Go programming; however, the examples are explained for additional",
        "clarification. The focus is on using Go for network operations, not on the",
        "language itself. This book's approach is practical; readers are encouraged to",
        "experiment with the examples and piece together their own programs to gain",
        "hands-on experience.",
    ];
    let lines = texts
        .iter()
        .map(|text| StructuredLineRecord {
            text: (*text).to_string(),
            spans: vec![StructuredSpanRecord {
                text: (*text).to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        })
        .collect::<Vec<_>>();

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    let finalized = finalize(&rendered.join("\n"));
    assert!(
        !finalized.contains("```"),
        "real intro excerpt must not be fenced"
    );
}

#[test]
fn render_structured_payload_drops_stray_quote_line() {
    let lines = vec![StructuredLineRecord {
        text: "\"".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "\"".to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert!(rendered.is_empty());
}

#[test]
fn render_structured_payload_formats_heading() {
    let lines = vec![StructuredLineRecord {
        text: "Introduction".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "Introduction".to_string(),
            size: 14.0,
            bold: true,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];
    let rendered = render_structured_payload_markdown(BlockKind::Heading, Some(2), 1, &lines, None);
    assert_eq!(rendered[0], "## Introduction");
}

#[test]
fn render_structured_payload_respects_explicit_code_kind() {
    let lines = vec![
        StructuredLineRecord {
            text: "curl https://example.com".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "curl https://example.com".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "jq .items[0]".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "jq .items[0]".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None);
    assert_eq!(rendered[0], "```bash");
    assert_eq!(rendered[1], "curl https://example.com");
    assert_eq!(rendered[2], "jq .items[0]");
    assert_eq!(rendered[3], "```");
}

#[test]
fn render_structured_payload_fences_c_preprocessor_lines_as_code() {
    let lines = [
        "# include \"point.h\"",
        "# include <stdlib.h>",
        "struct Point {",
        "double x,y;};",
    ]
    .into_iter()
    .map(|text| StructuredLineRecord {
        text: text.to_string(),
        spans: vec![StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    })
    .collect::<Vec<_>>();

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(rendered[0], "```c");
    assert_eq!(rendered[1], "# include \"point.h\"");
    assert_eq!(rendered[2], "# include <stdlib.h>");
    assert_eq!(rendered[5], "```");
}

#[test]
fn render_structured_payload_keeps_hash_headings_out_of_code_fences() {
    let lines = vec![StructuredLineRecord {
        text: "# Architecture".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "# Architecture".to_string(),
            size: 12.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered,
        vec!["\\# Architecture".to_string(), String::new()]
    );
}

#[test]
fn finalize_markdown_fences_split_c_preprocessor_continuation() {
    let input = "# include \"named\nPoint.h\"\n#include <stdlib.h>\n";
    let rendered = finalize(input);

    assert!(
        rendered.contains("```c\n# include \"named\nPoint.h\"\n#include <stdlib.h>\n```"),
        "{rendered}"
    );
}

#[test]
fn finalize_markdown_fences_short_c_preprocessor_typedef_snippet() {
    let input = "Use a portable typedef header.\n\n#include <acmetypes.h>\n\ntypedef Uint_32 uint32_t; typedef Uint_16 uint16_t;\n\nstdint.h keeps code portable.";
    let rendered = finalize(input);

    assert!(
        rendered.contains(
            "```c\n#include <acmetypes.h>\n\ntypedef Uint_32 uint32_t; typedef Uint_16 uint16_t;\n```"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("\n\nstdint.h keeps code portable."),
        "{rendered}"
    );
}

#[test]
fn finalize_markdown_moves_c_signature_into_following_fence() {
    let input = "void say_hi()\n```c\n{\n#endif\n```\n";
    let rendered = finalize(input);

    assert!(
        rendered.contains("```c\nvoid say_hi()\n{\n#endif\n```"),
        "{rendered}"
    );
}

#[test]
fn render_structured_payload_splits_explicit_mixed_code_and_prose() {
    let lines = [
        "int main(void) {",
        "printf(\"0x48\\n\");",
        "}",
        "Once this program is built and started on a 64-bit machine, it",
        "prints the string 0x48\\n and terminates normally.",
    ]
    .into_iter()
    .map(|text| StructuredLineRecord {
        text: text.to_string(),
        spans: vec![StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    })
    .collect::<Vec<_>>();

    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(rendered.contains("```c\nint main(void) {"), "{rendered}");
    assert!(
        rendered.contains("\n```\n\nOnce this program is built"),
        "{rendered}"
    );
    assert!(rendered.contains("prints the string 0x48"), "{rendered}");
}

#[test]
fn render_structured_payload_skips_furniture_like_blocks() {
    let lines = vec![StructuredLineRecord {
        text: "Table of Contents".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "Table of Contents".to_string(),
            size: 10.0,
            bold: true,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];
    let rendered = render_structured_payload_markdown(BlockKind::Furniture, None, 0, &lines, None);
    assert!(rendered.is_empty());
}

#[test]
fn a_number_next_to_display_math_stays_beside_it() {
    let mut lines = [
        styled_line(&[("2", false)]),
        StructuredLineRecord {
            text: "x = y".to_string(),
            math_kind: Some(MathKind::Display),
            math_tex: Some("x = y".to_string()),
            ..Default::default()
        },
    ];
    let rendered = render_structured_payload_markdown(BlockKind::Math, None, 0, &lines, None);
    assert_eq!(rendered, ["2", "", "$$x = y$$", ""]);
    lines[0].spans.clear();
    let value =
        render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines[..1], None);
    assert_eq!(value, ["2", ""]);
}

#[test]
fn render_structured_payload_keeps_display_math_on_separate_blocks() {
    let lines = vec![
        StructuredLineRecord {
            text: "Before math".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "Before math".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            math_kind: Some(MathKind::Display),
            math_tex: Some("$$\\int_0^1 x^2 dx = 1/3$$".to_string()),
        },
        StructuredLineRecord {
            text: "After math".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "After math".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(rendered[0], "Before math");
    assert_eq!(rendered[2], "$$\\int_0^1 x^2 dx = 1/3$$");
    assert_eq!(rendered[4], "After math");
}

#[test]
fn render_paragraph_preserves_hierarchical_markers() {
    let lines = vec![
        StructuredLineRecord {
            text: "i) Individual shareholders holding".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "i) Individual shareholders holding".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
        StructuredLineRecord {
            text: "nominal share capital up to 1 lakh".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "nominal share capital up to 1 lakh".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "i) Individual shareholders holding nominal share capital up to 1 lakh"
    );
}

#[test]
fn a_roman_number_that_opens_an_item_stays_in_it() {
    let lines = vec![StructuredLineRecord {
        text: "i) Item".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "i) Item".to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(rendered[0], "- i) Item");
}

#[test]
fn render_list_preserves_uppercase_section_markers() {
    let lines = vec![StructuredLineRecord {
        text: "C. Shares held by Custodian for GDRs & ADRs -".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "C. Shares held by Custodian for GDRs & ADRs -".to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(rendered[0], "C. Shares held by Custodian for GDRs & ADRs -");
}

#[test]
fn render_multiline_list_preserves_entry_breaks() {
    let lines = vec![
        StructuredLineRecord {
            text: "- 2 Getting Started ... 8".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "- 2 Getting Started ... 8".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "- 2.1 Installing Rust ... 9".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "- 2.1 Installing Rust ... 9".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            math_kind: None,
            math_tex: None,
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "- 2 Getting Started ... 8\n- 2.1 Installing Rust ... 9"
    );
}

#[test]
fn an_address_cut_at_the_first_line_of_an_item_goes_on_in_it() {
    let lines = [
        "\u{2022} A checklist is at http://",
        "www.example.org/a-page.html",
        "for whoever wants to read on.",
    ]
    .map(|line| styled_line(&[(line, false)]));

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "- A checklist is at <http://www.example.org/a-page.html> for whoever wants to read on."
    );
}

#[test]
fn normalize_spaces_collapses_unicode_whitespace_without_regex() {
    assert_eq!(
        normalize_spaces("  i)\tIndividual\u{00a0}shareholders  "),
        "i) Individual shareholders"
    );
}

#[test]
fn render_markdown_table_normalizes_cell_prose_spacing() {
    let lines = render_markdown_table(&[
        vec![
            "unsigned long".to_string(),
            "nr_active".to_string(),
            "Number of pages in the zone ’ s active list.".to_string(),
        ],
        vec![
            "unsigned long".to_string(),
            "nr_inactive".to_string(),
            "Number of pages in the zone ’ s inactive list.".to_string(),
        ],
    ]);
    assert_eq!(
        lines[0],
        "| unsigned long | nr\\_active | Number of pages in the zone's active list. |"
    );
    assert_eq!(
        lines[2],
        "| unsigned long | nr\\_inactive | Number of pages in the zone's inactive list. |"
    );
}

#[test]
fn render_markdown_table_keeps_valid_hyphenated_compounds() {
    let lines = render_markdown_table(&[vec![
        "unsigned long".to_string(),
        "wait_table_bits".to_string(),
        "Power-of-2 order of the size of the wait queue hash table array.".to_string(),
    ]]);
    assert_eq!(
        lines[0],
        "| unsigned long | wait\\_table\\_bits | Power-of-2 order of the size of the wait queue hash table array. |"
    );
}

#[test]
fn render_paragraph_normalizes_curly_quote_prose_spacing() {
    let lines = vec![StructuredLineRecord {
        text: "Zone ’ s priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section “ Low On Memory Reclaiming ” in Chapter 17).".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "Zone ’ s priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section “ Low On Memory Reclaiming ” in Chapter 17).".to_string(),
            size: 11.0,
            bold: false,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        }],
        ..Default::default()
    }];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "Zone's priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section \"Low On Memory Reclaiming\" in Chapter 17)."
    );
}

#[test]
fn render_paragraph_normalizes_tokenized_quote_and_apostrophe_spans() {
    let lines = vec![
        StructuredLineRecord {
            text: "Zone ’ s priority ranging between 12 and 0 (used by the page".to_string(),
            spans: vec![
                "Zone", "’", "s", "priority", "ranging", "between", "12", "and", "0", "(used",
                "by", "the", "page",
            ]
            .into_iter()
            .map(|text| StructuredSpanRecord {
                text: text.to_string(),
                size: 9.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            })
            .collect(),
            ..Default::default()
        },
        StructuredLineRecord {
            text: "frame reclaiming algorithm, see the section “ Low On".to_string(),
            spans: vec![
                "frame",
                "reclaiming",
                "algorithm,",
                "see",
                "the",
                "section",
                "“",
                "Low",
                "On",
            ]
            .into_iter()
            .map(|text| StructuredSpanRecord {
                text: text.to_string(),
                size: 9.0,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
                tex: None,
            })
            .collect(),
            ..Default::default()
        },
        StructuredLineRecord {
            text: "Memory Reclaiming ” in Chapter 17).".to_string(),
            spans: vec!["Memory", "Reclaiming", "”", "in", "Chapter", "17)."]
                .into_iter()
                .map(|text| StructuredSpanRecord {
                    text: text.to_string(),
                    size: 9.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: None,
                    tex: None,
                })
                .collect(),
            ..Default::default()
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "Zone's priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section \"Low On Memory Reclaiming\" in Chapter 17)."
    );
}

#[test]
fn finalize_markdown_output_does_not_merge_short_code_fragments_across_blocks() {
    let markdown = [
        "\"fmt\"",
        "\"regexp\"",
        "",
        "below.",
        "host.do main .tld",
        "",
        "fmt. Prin tln (result)",
        "",
        "data := `# host.do main.tld #`",
    ]
    .join("\n");

    let finalized = finalize(&markdown);

    assert!(
        !finalized.contains("\"fmt\" \"regexp\" below"),
        "{finalized}"
    );
    assert!(!finalized.contains("tldfmt"), "{finalized}");
    assert!(finalized.contains("\"fmt\"\n\"regexp\""), "{finalized}");
    assert!(
        finalized.contains("below. host.do main .tld"),
        "{finalized}"
    );
    assert!(finalized.contains("fmt. Prin tln (result)"), "{finalized}");
    assert!(
        finalized.contains("data := `# host.do main.tld #`"),
        "{finalized}"
    );
}

#[test]
fn defragment_orphans_does_not_attach_code_literals_to_output_blocks() {
    let markdown = [
        "\"fmt\"",
        "\"regexp\"",
        "",
        "below.",
        "host.do main .tld",
        "",
        "fmt. Prin tln (result)",
    ]
    .join("\n");

    let defragmented = defragment_orphans_text(&markdown, 45);

    assert!(!defragmented.contains("\"regexp\" below"), "{defragmented}");
    assert!(!defragmented.contains("tldfmt"), "{defragmented}");
}

fn math_line(parts: &[(&str, f64, bool, f64)]) -> StructuredLineRecord {
    let mut x = 0.0;
    let spans: Vec<StructuredSpanRecord> = parts
        .iter()
        .map(|&(text, size, is_math, baseline)| {
            let width = text.chars().count() as f64 * size * 0.5;
            let span = StructuredSpanRecord {
                text: text.to_string(),
                size,
                is_math,
                bbox: Some((x, baseline - size, x + width, baseline)),
                ..Default::default()
            };
            x += width;
            span
        })
        .collect();
    StructuredLineRecord {
        text: parts.iter().map(|part| part.0).collect(),
        spans,
        ..Default::default()
    }
}

#[test]
fn the_variable_sets_the_baseline_even_next_to_a_larger_label() {
    let line = math_line(&[
        ("Panel ", 11.0, false, 100.0),
        ("Score ", 7.0, false, 99.0),
        ("z", 7.0, true, 99.0),
        ("2", 4.5, false, 99.9),
    ]);
    assert_eq!(render_structured_line_record(&line), "Panel Score $z_{2}$");
}

#[test]
fn math_baseline_is_not_a_long_index_or_an_oversized_delimiter() {
    let line = math_line(&[
        ("(", 19.0, true, 106.0),
        ("x", 10.0, true, 100.0),
        ("weekday", 7.0, false, 102.0),
        (")", 19.0, true, 106.0),
        (" = ", 10.0, false, 100.0),
        ("z", 10.0, true, 100.0),
    ]);
    assert_eq!(display_tex(&line).as_deref(), Some("(x_{weekday})=z"));
}

#[test]
fn math_scripts_keep_their_own_indices_and_do_not_swallow_siblings() {
    let line = math_line(&[
        ("Y", 10.0, true, 100.0),
        ("(", 7.0, true, 95.0),
        ("N", 7.0, true, 103.0),
        ("u", 7.0, true, 95.0),
        ("j", 5.0, true, 104.0),
        ("i", 5.0, true, 96.1),
        (")", 7.0, true, 95.0),
        (" = ", 10.0, false, 100.0),
        ("G", 10.0, true, 100.0),
        ("σ", 7.0, true, 101.2),
        ("r", 5.0, true, 102.2),
    ]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("Y_{N_{j}}^{(u_{i})}=G_{\\sigma_{r}}")
    );
}

#[test]
fn a_variable_with_a_lowered_index_becomes_inline_math() {
    let line = math_line(&[
        ("where the input ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        ("i", 7.0, true, 102.0),
        (" grows", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "where the input $x_{i}$ grows"
    );
}

#[test]
fn operators_between_math_pieces_stay_in_the_formula() {
    let line = math_line(&[
        ("so ", 10.0, false, 100.0),
        ("F", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (") ", 10.0, false, 100.0),
        ("\u{2264}", 10.0, true, 100.0),
        (" ", 10.0, false, 100.0),
        ("\u{03B1}", 10.0, true, 100.0),
        (" holds.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "so $F(x)\\leq\\alpha$ holds."
    );
}

#[test]
fn the_number_a_relation_compares_against_stays_in_the_formula() {
    let line = math_line(&[
        ("so that ", 10.0, false, 100.0),
        ("\u{03B1}", 10.0, true, 100.0),
        (" > ", 10.0, true, 100.0),
        ("0 holds, and ", 10.0, false, 100.0),
        ("p", 10.0, true, 100.0),
        (" \u{2264} ", 10.0, true, 100.0),
        ("0.05.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "so that $\\alpha>0$ holds, and $p\\leq0.05$."
    );
}

#[test]
fn a_lone_relation_from_a_math_font_leaves_the_number_after_it_as_text() {
    let line = math_line(&[
        ("Thus, Fan-in", 10.0, false, 100.0),
        (" ", 10.0, false, 100.0),
        ("=", 10.0, true, 100.0),
        (" 3, and if N", 10.0, false, 100.0),
        (" ", 10.0, false, 100.0),
        ("+", 10.0, true, 100.0),
        (" 1 holds.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "Thus, Fan-in = 3, and if N + 1 holds."
    );
}

#[test]
fn a_bound_or_approximation_takes_its_whole_number_without_an_operand() {
    let line = math_line(&[
        ("only 2 ", 10.0, false, 100.0),
        ("\u{223C}", 10.0, true, 100.0),
        ("4 nodes and ", 10.0, false, 100.0),
        (">", 10.0, true, 100.0),
        ("0 counts, at ", 10.0, false, 100.0),
        ("\u{2248}", 10.0, true, 100.0),
        ("1", 10.0, false, 100.0),
        ("00 pc.", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "only 2 $\\sim4$ nodes and $>0$ counts, at $\\approx100$ pc."
    );
}

#[test]
fn a_number_after_a_formula_without_a_relation_stays_text() {
    let line = math_line(&[
        ("take ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (" 2 times, or ", 10.0, false, 100.0),
        ("n", 10.0, true, 100.0),
        (" = ", 10.0, true, 100.0),
        ("0th order", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "take $x$ 2 times, or $n=$ 0th order"
    );
}

#[test]
fn a_raised_index_becomes_a_power() {
    let line = math_line(&[
        ("the cost is ", 10.0, false, 100.0),
        ("n", 10.0, true, 100.0),
        ("2", 7.0, false, 96.0),
        (" steps", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "the cost is $n^{2}$ steps"
    );
}

#[test]
fn an_index_on_a_greek_letter_sits_right_after_it() {
    let line = math_line(&[
        ("denoted by ", 10.0, false, 100.0),
        ("\u{03C6}", 10.0, true, 100.0),
        ("F", 7.0, true, 102.0),
        (" here", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "denoted by $\\varphi_{F}$ here"
    );
}

#[test]
fn a_line_marked_as_inline_math_still_wraps_its_math_spans() {
    let mut line = math_line(&[
        ("ture, ", 10.0, false, 100.0),
        ("\u{03C9}", 10.0, true, 100.0),
        (" = ", 10.0, false, 100.0),
        ("d", 10.0, true, 100.0),
        ("\u{03BB}", 10.0, true, 100.0),
        (". Then it holds.", 10.0, false, 100.0),
    ]);
    line.math_kind = Some(MathKind::Inline);
    line.math_tex = Some(line.text.clone());
    assert_eq!(
        render_structured_line_record(&line),
        "ture, $\\omega=d\\lambda$. Then it holds."
    );
}

#[test]
fn a_lone_angle_bracket_from_a_math_font_stays_text() {
    let line = math_line(&[
        ("the value of the final ", 10.0, false, 100.0),
        ("\u{27E8}", 10.0, true, 100.0),
        ("exp", 10.0, false, 100.0),
        ("\u{27E9}", 10.0, true, 100.0),
        (" is returned", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "the value of the final \u{27E8}exp\u{27E9} is returned"
    );
}

#[test]
fn a_sign_alone_in_a_math_font_stays_text() {
    for (sign, text) in [
        ("\u{2212}", "a point is \u{2212}1 for a saddle"),
        ("\u{2019}", "a point is \u{2019}1 for a saddle"),
        ("\u{2032}", "a point is \u{2032}1 for a saddle"),
    ] {
        let line = math_line(&[
            ("a point is ", 10.0, false, 100.0),
            (sign, 10.0, true, 100.0),
            ("1 for a saddle", 10.0, false, 100.0),
        ]);
        assert_eq!(render_structured_line_record(&line), text);
    }
}

#[test]
fn brackets_with_only_punctuation_between_them_stay_text() {
    let line = math_line(&[
        ("then finds the ", 10.0, false, 100.0),
        ("\u{27E8}", 10.0, true, 100.0),
        ("key", 10.0, false, 100.0),
        ("\u{27E9}", 10.0, true, 100.0),
        (", ", 10.0, false, 100.0),
        ("\u{27E8}", 10.0, true, 100.0),
        ("kind", 10.0, false, 100.0),
        ("\u{27E9}", 10.0, true, 100.0),
        (" pair", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "then finds the \u{27E8}key\u{27E9}, \u{27E8}kind\u{27E9} pair"
    );
}

#[test]
fn a_paragraph_with_an_inline_formula_takes_its_continuation() {
    let joined = join_paragraph_continuation(
        "so the value $x_{i}$ grows without the",
        "optimization that the next page describes.",
        &Vocabulary::default(),
    );
    assert_eq!(
        joined.as_deref(),
        Some("so the value $x_{i}$ grows without the optimization that the next page describes.")
    );
}

#[test]
fn a_line_that_opens_with_a_formula_and_a_stop_is_no_list_item() {
    let vocabulary = Vocabulary::default();
    let join = |previous, current| join_paragraph_continuation(previous, current, &vocabulary);
    assert_eq!(
        join("The limit of the plot stands at", "$D=0.1$. One release").as_deref(),
        Some("The limit of the plot stands at $D=0.1$. One release")
    );
    assert_eq!(
        join("$D=0.1$. One release is over it, so", "it is read again.").as_deref(),
        Some("$D=0.1$. One release is over it, so it is read again.")
    );
    assert_eq!(join("a) The first choice of", "the reader is kept."), None);
}

#[test]
fn a_formula_takes_in_the_bracket_it_left_open() {
    let line = math_line(&[
        ("where ", 10.0, false, 100.0),
        ("z", 10.0, true, 100.0),
        (" ", 10.0, false, 100.0),
        ("\u{223C}", 10.0, true, 100.0),
        (" ", 10.0, false, 100.0),
        ("N", 10.0, true, 100.0),
        ("(0, ", 10.0, false, 100.0),
        ("1).", 10.0, false, 100.0),
        (" Then it holds", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "where $z\\sim N(0,1)$. Then it holds"
    );
}

#[test]
fn a_bullet_set_in_a_math_font_stays_a_bullet() {
    let line = math_line(&[
        ("\u{2022}", 10.0, true, 100.0),
        (" First item of the list", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "\u{2022} First item of the list"
    );
}

#[test]
fn a_display_equation_line_becomes_latex_with_its_number_as_a_tag() {
    let line = math_line(&[
        ("Cal", 10.0, true, 100.0),
        ("M", 7.0, true, 102.0),
        ("(", 10.0, false, 100.0),
        ("\u{03C6}", 10.0, true, 100.0),
        ("F", 7.0, true, 102.0),
        (") = ", 10.0, false, 100.0),
        ("F", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (")      (3)", 10.0, false, 100.0),
    ]);
    let (math, all) = math_share(&line);
    assert!(math * 10 >= all * 6, "{math}/{all}");
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("Cal_{M}(\\varphi_{F})=F(x)\\tag{3}")
    );
}

#[test]
fn a_formula_is_written_compactly_but_keeps_its_words_apart() {
    let line = math_line(&[
        ("\u{03C0}", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("\u{03BE}", 10.0, true, 100.0),
        ("): = \u{2212}", 10.0, false, 100.0),
        ("cQ", 10.0, true, 100.0),
        (" + ", 10.0, false, 100.0),
        ("p", 10.0, true, 100.0),
        (" min(", 10.0, false, 100.0),
        ("Q, \u{03BE}", 10.0, true, 100.0),
        ("), \u{2264} ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        ("      (1)", 10.0, false, 100.0),
    ]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("\\pi(\\xi):=-cQ+p\\min(Q,\\xi),\\leq x\\tag{1}")
    );
}

#[test]
fn a_display_formula_is_written_on_one_line_between_its_delimiters() {
    let line = StructuredLineRecord {
        text: "x = 1".to_string(),
        math_kind: Some(MathKind::Display),
        math_tex: Some("x=1".to_string()),
        ..Default::default()
    };
    assert_eq!(render_structured_line_record(&line), "$$x=1$$");
}

#[test]
fn a_script_set_in_several_fonts_stays_one_script() {
    let line = math_line(&[
        ("S", 10.0, true, 100.0),
        ("(", 10.0, false, 100.0),
        ("e", 10.0, true, 100.0),
        ("j", 7.0, true, 96.0),
        ("2", 7.0, false, 96.0),
        ("\u{03C0}", 7.0, true, 96.0),
        ("\u{03B8}", 7.0, true, 96.0),
        (") + ", 10.0, false, 100.0),
        ("I", 10.0, true, 100.0),
        ("a", 7.0, true, 103.0),
        ("+", 7.0, false, 103.0),
        ("x", 10.0, true, 100.0),
    ]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("S(e^{j2\\pi\\theta})+I_{a+}x")
    );
}

#[test]
fn prose_with_a_little_math_is_mostly_not_math() {
    let line = math_line(&[
        ("so the value of ", 10.0, false, 100.0),
        ("x", 10.0, true, 100.0),
        (" grows with every step we take", 10.0, false, 100.0),
    ]);
    let (math, all) = math_share(&line);
    assert!(math * 10 < all * 6, "{math}/{all}");
}

#[test]
fn a_display_block_is_not_joined_to_the_paragraph_before_it() {
    assert_eq!(
        join_paragraph_continuation(
            "admits the Calabi homomorphism:",
            "$$",
            &Vocabulary::default()
        ),
        None
    );
}

#[test]
fn a_display_formula_on_one_line_is_not_joined_to_its_neighbours() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "the directed information is defined as",
            "$$I(x\\rightarrow y)=\\sum_{i}I(x;y_{i})$$",
            &vocabulary
        ),
        None
    );
    assert_eq!(
        join_paragraph_continuation(
            "$$I(x\\rightarrow y)=\\sum_{i}I(x;y_{i})$$",
            "where the sum runs over every step",
            &vocabulary
        ),
        None
    );
}

#[test]
fn display_formulas_one_after_another_are_not_fenced_as_code() {
    let text = "First of all, we have\n\n$$I(y\\rightarrow e)=I(y,e_{i}|e)$$\n\n$$i=1$$\n\n$$=h(e_{i}|e)-h(e_{i}|e,y)$$\n\n$$i=1$$\n\nThen, according to Lemma 1, it holds.\n";
    assert_eq!(crate::code_fences::fence_code_blocks(text), text.trim_end());
}

#[test]
fn a_display_formula_is_not_taken_for_an_orphan_fragment() {
    let text = "**KL-Divergence Loss Random Samples Encoder**\n\n$$Tower \u{1D478}(\u{1D49B}|\u{1D47F},\u{1D480})$$\n\nwhere the noise is white.";
    assert_eq!(crate::text_repair::defragment_orphans_text(text, 80), text);
}

#[test]
fn a_paragraph_continued_with_inline_code_is_joined() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "Loads the whole page",
            "text into a new `String` with `read_to_string`.",
            &vocabulary
        )
        .as_deref(),
        Some("Loads the whole page text into a new `String` with `read_to_string`.")
    );
    assert_eq!(
        join_paragraph_continuation(
            "A new vector is made when the program",
            "calls `Vec::new()` with no capacity.",
            &vocabulary
        )
        .as_deref(),
        Some("A new vector is made when the program calls `Vec::new()` with no capacity.")
    );
    assert_eq!(
        join_paragraph_continuation("Then the program", "let v = Vec::new();", &vocabulary),
        None
    );
}

#[test]
fn a_sentence_goes_on_in_words_that_code_also_uses() {
    let vocabulary = Vocabulary::default();
    for (previous, current) in [
        (
            "To read the whole file at once you can",
            "use `read_to_string`. The text comes back in one piece.",
        ),
        (
            "The report is light, with a single",
            "class of note and two small records that hold the rows.",
        ),
        (
            "The old scheme was dropped and there is no plan",
            "for replacement.",
        ),
        (
            "The value is dropped when nobody holds it, the same as",
            "vec.truncate(0).",
        ),
        (
            "A reader that finds nothing has little to do;",
            "a writer, however, has to wait for its turn.",
        ),
        (
            "The first call fills the cache, so the second",
            "returns at once; the third one has to ask again;",
        ),
    ] {
        assert_eq!(
            join_paragraph_continuation(previous, current, &vocabulary),
            Some(format!("{previous} {current}")),
            "{previous} | {current}"
        );
    }
}

#[test]
fn a_statement_of_code_does_not_go_on_the_sentence_before_it() {
    let vocabulary = Vocabulary::default();
    for code in [
        "use std::fmt;",
        "import os",
        "class Reader {",
        "for item in items:",
        "total = count + 1;",
        "release(reader); release(writer);",
        "let total = 0",
        "import numpy as np",
        "class Reader extends Stream",
    ] {
        assert_eq!(
            join_paragraph_continuation("Then the program", code, &vocabulary),
            None,
            "{code}"
        );
    }
}

#[test]
fn an_item_that_opens_with_a_letter_keeps_it() {
    assert_eq!(
        normalize_list_line_text("a. To begin with"),
        "- a. To begin with"
    );
    assert_eq!(normalize_list_line_text("b) To go on"), "- b) To go on");
}

#[test]
fn the_lines_of_an_item_are_written_as_one() {
    let written = |lines: &[&str]| {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        normalize_rendered_lines_text(&lines, BlockKind::List)
    };

    assert_eq!(
        written(&["\u{2022} Tests of the service", "layer.", "\u{2022} Lists"]),
        "- Tests of the service layer.\n- Lists"
    );
    assert_eq!(
        written(&["1. It goes on.", "Even after a full stop", "it does."]),
        "1. It goes on. Even after a full stop it does."
    );
}

#[test]
fn an_item_has_no_space_before_a_closing_mark() {
    for (item, written) in [
        ("- Normal Form (*BCNF* )", "- Normal Form (*BCNF*)"),
        ("- Check if ( *n + 1* ) holds", "- Check if (*n + 1*) holds"),
        ("- [ ] Call the mill", "- [ ] Call the mill"),
        ("- Set `row [ 0 ]`", "- Set `row [ 0 ]`"),
    ] {
        assert_eq!(normalize_list_line_text(item), written);
    }
}

#[test]
fn an_item_keeps_the_brackets_that_are_spaced_on_both_sides() {
    for item in [
        "- if [ -e notes.txt ]; then",
        "- if (ready) \\{ print(total); \\}",
        "- a point is \\{ x: T \\}",
        "- while ( c ) read the next",
    ] {
        assert_eq!(normalize_list_line_text(item), item);
    }
}

#[test]
fn one_blank_line_parts_two_blocks_and_code_keeps_all_of_its_own() {
    let code = "```\nfirst\n\n\nsecond\n```";
    assert_eq!(
        finalize(&format!("One.\n\n\n\nTwo.\n\n\n{code}")),
        format!("One.\n\nTwo.\n\n{code}")
    );
}

#[test]
fn every_bullet_glyph_becomes_a_markdown_item() {
    for glyph in oximd_core::BULLET_GLYPHS {
        assert_eq!(
            normalize_list_line_text(&format!("{glyph}  Who should read this book")),
            "- Who should read this book",
            "{glyph:?}"
        );
    }
    assert_eq!(
        normalize_list_line_text("\u{2014} a dash item"),
        "- a dash item"
    );
    assert_eq!(normalize_list_line_text("\\* a star item"), "- a star item");
    for (styled, written) in [
        ("**\u{2013}** Learn it", "- Learn it"),
        ("**\u{2013} Learn it**", "- **Learn it**"),
        ("*\\* Learn* it", "- *Learn* it"),
        ("* Learn it", "- Learn it"),
        ("**\u{2013}5 degrees**", "**\u{2013}5 degrees**"),
        ("**Learn** it", "**Learn** it"),
    ] {
        assert_eq!(normalize_list_line_text(styled), written);
    }
    assert_eq!(
        normalize_list_line_text("\u{25a0}tombstone"),
        "\u{25a0}tombstone"
    );
}

#[test]
fn an_item_keeps_a_sign_that_is_no_bullet() {
    for (line, written) in [
        ("\u{2726} Learn it", "- \u{2726} Learn it"),
        ("**\u{2610}** Learn it", "- **\u{2610}** Learn it"),
        ("\u{2022} Learn it", "- Learn it"),
        ("\u{2192}", "\u{2192}"),
    ] {
        assert_eq!(first_list_line_text(line), written);
    }
    assert_eq!(
        normalize_list_line_text("\u{2192} Save it"),
        "\u{2192} Save it"
    );
}

#[test]
fn the_open_shapes_of_a_checklist_are_bullets() {
    for sign in ['\u{274d}', '\u{274f}', '\u{2751}', '\u{25b8}', '\u{25d8}'] {
        assert_eq!(
            first_list_line_text(&format!("{sign} Is it tested?")),
            "- Is it tested?"
        );
    }
}

#[test]
fn a_long_continuation_on_the_next_page_is_still_joined() {
    let vocabulary = Vocabulary::default();
    let previous = "It makes the old printer rattle and hum for a while. The clerk then";
    let current = format!(
        "gets up, walks over to the shelf and asks the two of us to wait there.{}",
        " We walk in and sit down at the long table by the window.".repeat(30)
    );
    assert_eq!(
        join_paragraph_continuation(previous, &current, &vocabulary),
        Some(format!("{previous} {current}"))
    );
}

#[test]
fn the_lines_of_an_index_block_stay_one_entry_each() {
    let lines = |texts: &[&str]| {
        texts
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&[
                "Brooks, Fred, 701",
                "share of pages read, by kind of",
                "project, 653",
                "browsers, 709",
                "brute-force attacks, 629"
            ]),
            BlockKind::Paragraph
        ),
        "Brooks, Fred, 701\n\nshare of pages read, by kind of project, 653\n\nbrowsers, 709\n\nbrute-force attacks, 629"
    );
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&[
                "The count rose from 120 to 709",
                "during the following year."
            ]),
            BlockKind::Paragraph
        ),
        "The count rose from 120 to 709 during the following year."
    );
}

#[test]
fn an_index_entry_that_starts_like_a_heading_or_a_list_is_escaped() {
    let lines: Vec<String> = [
        "!r conversion field, 11",
        "# operator, 14",
        "+ operator, 9, 12, 36",
    ]
    .iter()
    .map(|text| text.to_string())
    .collect();
    assert_eq!(
        normalize_rendered_lines_text(&lines, BlockKind::Paragraph),
        "!r conversion field, 11\n\n\\# operator, 14\n\n\\+ operator, 9, 12, 36"
    );
}

#[test]
fn an_index_entry_that_starts_with_a_hash_does_not_close_the_index() {
    let entries = [
        "!r conversion field, 11",
        "@ operator, 383",
        "# operator, 14",
        "@abstractclassmethod, 329",
        "% operator, 11",
        "@abstractmethod, 326",
        "@property decorator, 604",
        "*= operator, 38, 388",
        "[:] operator, 225",
        "*args, 29",
        "[] (square brackets), 6, 22, 35, 371",
        "*extra, 60",
        "^ operator, 258, 288",
        "+= operator, 38, 388",
        "_ (underscore), 28, 264",
        "+ELLIPSIS directive, 7",
    ];
    let lines = code_lines(&entries, false);
    let body = render_structured_payload_markdown(BlockKind::Paragraph, None, 751, &lines, None)
        .join("\n");
    let document = format!("# Index\n\n{body}\n");
    let finalized = finalize(&document);
    assert!(!finalized.contains("```"), "{finalized}");
    assert!(finalized.contains("\\# operator, 14"), "{finalized}");
}

#[test]
fn a_number_alone_on_a_line_stays_in_its_paragraph() {
    for number in ["163", "-5", "on page", "page 12"] {
        let lines = ["The library holds", number, "maps of the coast."].map(str::to_string);
        assert_eq!(
            normalize_rendered_lines_text(&lines, BlockKind::Paragraph),
            format!("The library holds {number} maps of the coast.")
        );
    }
}

#[test]
fn a_page_number_wrapped_onto_its_own_line_stays_with_its_index_entry() {
    let lines = |texts: &[&str]| {
        texts
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&[
                "actual productivity (of development teams),",
                "335",
                "adaptability, 62"
            ]),
            BlockKind::Paragraph
        ),
        "actual productivity (of development teams), 335\n\nadaptability, 62"
    );
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&["actual productivity (of development teams),", "335"]),
            BlockKind::Paragraph
        ),
        "actual productivity (of development teams), 335"
    );
}

#[test]
fn a_paragraph_that_starts_with_a_hash_is_not_a_heading() {
    let lines = vec!["# (hash), 270, 607".to_string()];
    assert_eq!(
        normalize_rendered_lines_text(&lines, BlockKind::Paragraph),
        "\\# (hash), 270, 607"
    );
    let scene_break = vec!["#".to_string()];
    assert_eq!(
        normalize_rendered_lines_text(&scene_break, BlockKind::Paragraph),
        "\\#"
    );
    for (line, escaped) in [("#", "\\#"), ("# (hash), 270, 607", "\\# (hash), 270, 607")] {
        assert_eq!(
            render_structured_payload_markdown(
                BlockKind::Paragraph,
                None,
                0,
                &code_lines(&[line], false),
                None
            ),
            [escaped, ""]
        );
    }
    let directive = vec!["#define directive, 607".to_string()];
    assert_eq!(
        normalize_rendered_lines_text(&directive, BlockKind::Paragraph),
        "#define directive, 607"
    );
}

#[test]
fn an_index_entry_does_not_take_the_next_entry() {
    let vocabulary = Vocabulary::default();
    for (previous, current) in [
        ("browsers, 709", "brute-force attacks, 629"),
        ("buffer overflow, 713\u{2013}714", "bus, switching via, 348"),
        ("abstraction, 5, 38", "accessor methods, 112"),
    ] {
        assert_eq!(
            join_paragraph_continuation(previous, current, &vocabulary),
            None,
            "{previous} | {current}"
        );
    }
    assert_eq!(
        join_paragraph_continuation(
            "The count rose from 120 to 709",
            "during the following year.",
            &vocabulary
        )
        .as_deref(),
        Some("The count rose from 120 to 709 during the following year.")
    );
}

#[test]
fn a_row_of_figures_does_not_take_the_next_paragraph() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "All 82-83 72.4 73.5 73.4 76.8",
            "to avoid this at any cost in order to have clear numbers.",
            &vocabulary
        ),
        None
    );
    assert_eq!(
        join_paragraph_continuation(
            "In 2019 the revenue of the company grew by 12.5",
            "percent over the previous year.",
            &vocabulary
        )
        .as_deref(),
        Some("In 2019 the revenue of the company grew by 12.5 percent over the previous year.")
    );
}

#[test]
fn portuguese_prose_is_joined_across_the_page_break() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "A regra mais importante da construção",
            "é aplicada quando o valor muda.",
            &vocabulary
        )
        .as_deref(),
        Some("A regra mais importante da construção é aplicada quando o valor muda.")
    );
    assert_eq!(
        join_paragraph_continuation(
            "Na construção da função lógica usa std::mem::take e",
            "depois devolve o valor antigo.",
            &vocabulary
        )
        .as_deref(),
        Some("Na construção da função lógica usa std::mem::take e depois devolve o valor antigo.")
    );
}

#[test]
fn wrapped_chinese_and_japanese_lines_join_without_a_space() {
    let lines = |texts: &[&str]| {
        texts
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&["它还旨在加强世界和平与自", "由。我们认识到消除贫困。"]),
            BlockKind::Paragraph
        ),
        "它还旨在加强世界和平与自由。我们认识到消除贫困。"
    );
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&["日本語の文章は改行を", "またいで続きます。"]),
            BlockKind::Paragraph
        ),
        "日本語の文章は改行をまたいで続きます。"
    );
    assert_eq!(
        normalize_rendered_lines_text(
            &lines(&["한국어는 띄어쓰기를", "사용합니다."]),
            BlockKind::Paragraph
        ),
        "한국어는 띄어쓰기를 사용합니다."
    );
}

#[test]
fn a_caseless_script_continues_across_the_page_break() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "所有国家和所有利益攸关方将携手合作，我们决心让人",
            "类摆脱贫困和匮乏。",
            &vocabulary
        )
        .as_deref(),
        Some("所有国家和所有利益攸关方将携手合作，我们决心让人类摆脱贫困和匮乏。")
    );
    assert_eq!(
        join_paragraph_continuation(
            "وقد اتفقت جميع الدول الأعضاء في الأمم المتحدة على",
            "خطة التنمية المستدامة.",
            &vocabulary
        )
        .as_deref(),
        Some("وقد اتفقت جميع الدول الأعضاء في الأمم المتحدة على خطة التنمية المستدامة.")
    );
    assert_eq!(
        join_paragraph_continuation(
            "这是第一句话，到这里就结束了。",
            "这是第二句话。",
            &vocabulary
        ),
        None
    );
    assert_eq!(
        join_paragraph_continuation("图1 结构示意图", "本节介绍系统的结构。", &vocabulary),
        None
    );
}

#[test]
fn a_paragraph_that_mentions_code_is_joined() {
    let vocabulary = Vocabulary::default();
    for (previous, current) in [
        (
            "reason, as with a reader::Page, where the type",
            "makes sure that the last block of a page is written.",
        ),
        (
            "list of blocks, like finding the first and last on the",
            "same page (Blocks::bounds), or where you need a shared",
        ),
        (
            "Main Library\", and its .source() can hold an io::Error",
            "with details about the exact disk fault that caused it.",
        ),
    ] {
        assert_eq!(
            join_paragraph_continuation(previous, current, &vocabulary),
            Some(format!("{previous} {current}")),
            "{previous} | {current}"
        );
    }
}

#[test]
fn a_text_line_that_starts_with_tildes_does_not_open_a_code_block() {
    let document = "Some text first.\n\n~~~ session $ ruby pages.rb Type a file name to read: book.pdf\n\nThe rest of the chapter stays prose.\n\n```\ncode();\n~~~ inside code stays as written\n```\n";
    let finalized = finalize(document);
    assert!(
        finalized.contains("\\~~~ session $ ruby pages.rb"),
        "{finalized}"
    );
    assert!(
        finalized.contains("\n~~~ inside code stays as written\n"),
        "{finalized}"
    );
}

#[test]
fn a_long_paragraph_that_mentions_code_is_not_fenced() {
    let document = "The second way is to make each field of the reader *replaceable*. You can\n\n\"swap\" a page out by putting an empty one in its place (which is what Page::take does), and you can do the same with many other kinds of value. For instance, a `Vec` or `HashMap` is taken by putting their cheap empty values in their place\u{2014}std::mem::take does this for you. It works well when your types have a sensible \"empty\" value but grows tiresome if every field must be wrapped in an `Option` and every use of those fields followed by a matching `unwrap`. A third way is to keep the data inside a `ManuallyDrop`, which hands out the inner value, so no unwrap is needed. You can also\n\nuse ManuallyDrop::take in drop to own the value at the end. The\nmain cost of this way is that ManuallyDrop::take is unsafe. Nothing stops you from using the value inside the `ManuallyDrop` once you have called `take`, or from calling `take` twice. If you do, the program quietly does something undefined, and the result is wrong.\n\nIn the end, pick the way that suits the reader best. The second way is the safe default, and the others are worth it only when the code fills up with `Option`s. The `ManuallyDrop` way is a good fit when the code is short enough to check its safety by eye, and you are sure you can do so.\n";
    let finalized = finalize(document);
    assert!(!finalized.contains("```"), "{finalized}");
}

#[test]
fn a_call_with_a_long_string_is_not_joined_into_prose() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "When the server starts it logs",
            "logger.info(\"Starting the server on the given port now\")",
            &vocabulary
        ),
        None
    );
}

#[test]
fn code_lines_are_still_not_joined_into_prose() {
    let vocabulary = Vocabulary::default();
    for (previous, current) in [
        ("Then we create the vector", "let v = Vec::new();"),
        ("and the call looks like", "value.push_str(foo.bar())"),
        ("the closure is written as", "move |x| { x + 1 }"),
        (
            "the handler is registered with",
            "app.route(\"/users\", users::user_factory(app))",
        ),
    ] {
        assert_eq!(
            join_paragraph_continuation(previous, current, &vocabulary),
            None,
            "{previous} | {current}"
        );
    }
}

#[test]
fn a_line_of_dialogue_is_not_joined_to_the_one_before_it() {
    let vocabulary = Vocabulary::default();
    assert_eq!(
        join_paragraph_continuation(
            "He's just a \"kind clerk.\"",
            "\"Any of the green tea you have, thanks,\" I say to the clerk.",
            &vocabulary
        ),
        None
    );
    assert_eq!(
        join_paragraph_continuation("He said \"wait", "\"and then left.", &vocabulary),
        Some("He said \"wait \"and then left.".to_string())
    );
}

#[test]
fn a_citation_in_brackets_is_not_escaped() {
    let line = math_line(&[("as shown in [9] and [12], it holds.", 10.0, false, 100.0)]);
    assert_eq!(
        render_structured_line_record(&line),
        "as shown in [9] and [12], it holds."
    );
}

#[test]
fn text_shaped_like_a_link_stays_text() {
    let line = math_line(&[
        ("see [click]", 10.0, false, 100.0),
        ("(here) and [^1]", 10.0, false, 100.0),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "see [click\\](here) and \\[^1]"
    );
}

#[test]
fn an_emphasis_run_that_wraps_joins_into_one_run() {
    let parts = [
        "***With a focus on structure, the output can improve***".to_string(),
        "***markedly*** A small trial showed it.".to_string(),
    ];

    assert_eq!(
        normalize_joined_parts(&parts),
        "***With a focus on structure, the output can improve markedly*** A small trial showed it."
    );
}

#[test]
fn different_emphasis_runs_on_two_lines_stay_apart() {
    let parts = [
        "**bold end**".to_string(),
        "*italic start* and more".to_string(),
    ];

    assert_eq!(
        normalize_joined_parts(&parts),
        "**bold end** *italic start* and more"
    );
}

#[test]
fn normalize_joined_parts_collapses_between_fragments() {
    let parts = vec![
        "  Before   math".to_string(),
        "\tand  after  ".to_string(),
        "  section".to_string(),
    ];
    assert_eq!(
        normalize_joined_parts(&parts),
        "Before math and after section"
    );
}

#[test]
fn safe_join_texts_skips_empty_prefix_without_leading_space() {
    let parts = vec![
        String::new(),
        String::new(),
        "Alpha".to_string(),
        "Beta".to_string(),
    ];
    assert_eq!(safe_join_texts(&parts), "Alpha Beta");
}

#[test]
fn finalize_markdown_output_does_not_merge_plain_non_connector_heading() {
    let markdown = ["# Architecture Patterns", "", "Harry Percival"].join("\n");

    let finalized = finalize(&markdown);

    assert!(
        finalized.starts_with("# Architecture Patterns"),
        "{finalized}"
    );
    assert!(finalized.contains("Harry Percival"), "{finalized}");
    assert!(
        !finalized.starts_with("# Architecture Patterns Harry"),
        "{finalized}"
    );
}

#[test]
fn finalize_markdown_output_keeps_short_real_code_fences() {
    let markdown = ["```rust", "fn main() {", "}", "```"].join("\n");

    let finalized = finalize(&markdown);

    assert!(finalized.contains("```rust"), "{finalized}");
    assert!(finalized.contains("fn main() {"), "{finalized}");
}

#[test]
fn f18_finalize_keeps_c_preprocessor_out_of_atx_headings() {
    let input = "#define TLPI_HDR_H      /* Prevent */\n#include \"get_num.h\"\n# Architecture\n";
    let rendered = finalize(input);
    assert!(
        !rendered
            .lines()
            .any(|line| line.starts_with("# define ") || line.starts_with("# include ")),
        "preprocessor must not become ATX: {rendered}"
    );
    assert!(
        rendered.contains("#define TLPI_HDR_H") || rendered.contains("```"),
        "{rendered}"
    );
    assert!(
        rendered
            .lines()
            .any(|line| line == "# Architecture" || line.starts_with("# Architecture")),
        "{rendered}"
    );
}

#[test]
fn f18_parse_rejects_tight_hash_directives() {
    assert!(parse_markdown_heading_line("#define FOO").is_none());
    assert!(parse_markdown_heading_line("# include <stdio.h>").is_none());
    assert!(parse_markdown_heading_line("# Architecture").is_some());
    assert_eq!(
        parse_markdown_heading_line("## 1.2.1 File I/O"),
        Some((2, "1.2.1 File I/O"))
    );
}

#[test]
fn a_hyphen_that_hangs_at_a_line_end_keeps_its_space() {
    for (text, expected) in [
        ("pre-\nand post-processing", "pre- and post-processing"),
        (
            "single-\nor double-precision",
            "single- or double-precision",
        ),
        ("from mid-\nto late-summer", "from mid- to late-summer"),
        ("a how-\nto manual", "a how-to manual"),
        ("drag-\nand-drop", "drag-and-drop"),
    ] {
        assert_eq!(fix_hyphenation_text(text), expected);
    }
}

#[test]
fn a_spaced_hyphen_before_a_coordinated_word_is_kept() {
    assert_eq!(
        fix_hyphenation_text("pre- and post-processing"),
        "pre- and post-processing"
    );
}

#[test]
fn dashes_operators_and_file_names_keep_their_spacing() {
    for text in [
        "collections \u{2014} Container datatypes",
        "pages 3 \u{2013} 5",
        "the ? operator returns early",
        "files ending in .rs and ./configure",
        "Python 3 - the latest",
    ] {
        assert_eq!(normalize_spaces(&tighten_punctuation_spacing(text)), text);
    }
    assert_eq!(
        tighten_punctuation_spacing("a list , with ( stray ) spaces ."),
        "a list, with (stray) spaces."
    );
}

#[test]
fn the_words_of_a_formula_keep_the_space_they_open_with() {
    for text in [
        "$\\{n\\in N:n\\text{ is even}\\}$",
        "$A\\textit{ such that }x>0$",
    ] {
        assert_eq!(tighten_punctuation_spacing(text), text);
    }
}

fn styled_line(parts: &[(&str, bool)]) -> StructuredLineRecord {
    StructuredLineRecord {
        text: parts.iter().map(|(text, _)| *text).collect(),
        spans: parts
            .iter()
            .map(|&(text, is_monospace)| StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace,
                is_math: false,
                bbox: None,
                tex: None,
            })
            .collect(),
        math_kind: None,
        math_tex: None,
    }
}

#[test]
fn monospace_words_inside_prose_become_inline_code() {
    let line = styled_line(&[
        ("First, if your type implements ", false),
        ("Drop", true),
        (", call ", false),
        ("a_b*c", true),
        (" first.", false),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "First, if your type implements `Drop`, call `a_b*c` first."
    );
}

#[test]
fn the_mark_that_opens_an_item_takes_no_style() {
    let in_code = styled_line(&[("\u{2022}", true), (" ", true), ("Runs first", false)]);
    assert_eq!(
        render_structured_line_record(&in_code),
        "\u{2022} Runs first"
    );
    let mut in_bold = styled_line(&[("\u{2022} Learn the basics", false)]);
    in_bold.spans[0].bold = true;
    assert_eq!(
        render_structured_line_record(&in_bold),
        "\u{2022} **Learn the basics**"
    );
    let named = styled_line(&[("The ", false), ("\u{2022}", true), (" key", false)]);
    assert_eq!(render_structured_line_record(&named), "The `\u{2022}` key");
}

#[test]
fn a_sign_between_two_words_of_a_sentence_keeps_the_style_of_its_line() {
    for (line, written) in [
        ("* price * count", "*\\* price \\* count*"),
        ("- final version", "*- final version*"),
    ] {
        let mut wrapped = styled_line(&[(line, false)]);
        wrapped.spans[0].italic = true;
        assert_eq!(render_structured_line_record(&wrapped), written);
    }
}

#[test]
fn the_code_words_of_a_title_stay_marked_as_code() {
    let title = |parts: &[(&str, bool)]| {
        let line = [styled_line(parts)];
        render_structured_payload_markdown(BlockKind::Heading, Some(3), 1, &line, None).remove(0)
    };
    assert_eq!(
        title(&[
            ("Where The ", false),
            ("?", true),
            (" Goes , and [Why]", false)
        ]),
        "### Where The `?` Goes, and [Why]"
    );
    assert_eq!(title(&[("open()", true)]), "### open()");
}

#[test]
fn the_fence_of_inline_code_is_no_run_of_backticks_in_the_code() {
    let written = |code| {
        let line = styled_line(&[("Write ", false), (code, true), (" here.", false)]);
        render_structured_line_record(&line)
    };
    assert_eq!(written("x"), "Write `x` here.");
    assert_eq!(written("`x`"), "Write `` `x` `` here.");
    assert_eq!(written("``x''"), "Write ` ``x'' ` here.");
    assert_eq!(written("a`b``c"), "Write ```a`b``c``` here.");
}

#[test]
fn a_line_set_entirely_in_monospace_is_not_wrapped() {
    let line = styled_line(&[("let total = 5;", true)]);
    assert_eq!(render_structured_line_record(&line), "let total = 5;");
}

#[test]
fn only_closing_punctuation_is_pulled_onto_the_previous_word() {
    assert_eq!(
        tighten_punctuation_spacing("count := 0 and x , y ."),
        "count := 0 and x, y."
    );
}

#[test]
fn command_output_ending_in_index_keeps_later_code_fenced() {
    let markdown = concat!(
        "```bash\n$ cargo run\n    Updating crates.io index\n```\n\n",
        "Next, define a structure for the form values:\n\n",
        "```rust\nstruct GcdParameters {\n    n: u64,\n}\n```\n"
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("```rust\nstruct GcdParameters {\n    n: u64,\n}\n```"),
        "{rendered}"
    );
}

#[test]
fn space_before_punctuation_is_tightened_in_prose_only() {
    let markdown = concat!(
        "Hello , world . Then compare if a != b ; or not ?\n\n",
        "Run `cargo build --release ,` first.\n\n",
        "```rust\nlet server = HttpServer::new(app)\n    .bind(\"127.0.0.1:3000\")\n    .run();\n```\n\n",
        "```\n.sublime-build\n```"
    );
    let rendered = finalize(markdown);
    assert!(
        rendered.contains("Hello, world. Then compare if a != b; or not?"),
        "{rendered}"
    );
    assert!(rendered.contains("`cargo build --release ,`"), "{rendered}");
    assert!(
        rendered.contains(
            "let server = HttpServer::new(app)\n    .bind(\"127.0.0.1:3000\")\n    .run();\n```"
        ),
        "{rendered}"
    );
    assert!(rendered.contains("```\n.sublime-build\n```"), "{rendered}");
}

#[test]
fn a_mark_that_stands_alone_in_a_cell_or_an_item_keeps_its_space() {
    for line in [
        "| 1 | ? | 24 |",
        "| Nr | : | 32 | 64 |",
        "| a | . | . | . | b |",
        "* ? asks for one more",
        "3. : opens the block",
    ] {
        assert_eq!(tighten_space_before_punctuation(line), line);
    }
    for (line, tightened) in [
        ("- the end .", "- the end."),
        ("| is it ? | yes |", "| is it? | yes |"),
        ("5 , 6 and 7 .", "5, 6 and 7."),
        ("from `a` . . . to `z`", "from `a` ... to `z`"),
        ("- Preface . . . . . 9", "- Preface ..... 9"),
    ] {
        assert_eq!(tighten_space_before_punctuation(line), tightened);
    }
}

#[test]
fn the_space_before_an_ellipsis_is_kept() {
    for text in [
        "the bits 0, 1, 2, ..., 100",
        "the first value and ... the last",
        "commit, push, etc ...)",
        "(one, two, ...). Next",
    ] {
        assert_eq!(tighten_punctuation_spacing(text), text);
    }
    assert_eq!(
        tighten_punctuation_spacing("Index . . . . 7"),
        "Index .... 7"
    );
    assert_eq!(tighten_punctuation_spacing("Model. . . . 3"), "Model.... 3");
}

#[test]
fn a_dash_set_against_a_word_or_a_number_opens_no_item() {
    for line in [
        "-verbose Print every step",
        "-0.5 Simulation Theory, accurate -0.8 Theory",
    ] {
        assert_eq!(finalize(line), line);
    }
}

#[test]
fn short_paragraphs_that_end_a_sentence_stay_separate() {
    let markdown =
        "Alpha opens the report.\n\nThe middle page reads normally.\n\nOmega closes it.\n";
    let rendered = finalize(markdown);
    assert_eq!(
        rendered,
        "Alpha opens the report.\n\nThe middle page reads normally.\n\nOmega closes it."
    );
}

#[test]
fn a_fragment_that_continues_an_open_sentence_is_rejoined() {
    let markdown =
        "The parser reads every token in the stream and\n\nstops at the end.\n\nNext paragraph.\n";
    let rendered = finalize(markdown);
    assert!(
        rendered
            .starts_with("The parser reads every token in the stream and stops at the end.\n\n"),
        "{rendered}"
    );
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

fn render_code_block(texts: &[&str], monospace: bool) -> String {
    render_structured_payload_markdown(
        BlockKind::Code,
        None,
        0,
        &code_lines(texts, monospace),
        None,
    )
    .join("\n")
}

#[test]
fn a_numbered_algorithm_is_one_fence_even_in_a_text_font() {
    let lines = [
        "   // Loop",
        "1  Input: a collection of items with weights and values",
        "2  best ∶= 0",
        "3  while more do",
        "4    best ∶= max(best, value)",
        "5  return best",
    ];
    assert_eq!(
        render_code_block(&lines, false).trim(),
        format!("```\n{}\n```", lines.join("\n"))
    );
    assert!(!oximd_core::is_numbered_algorithm([
        "1: x ← y",
        "2: if x",
        "4: x ← 0",
        "5: return"
    ]));
}

#[test]
fn nested_symbolic_calls_keep_their_block_without_a_language() {
    let form = "(assert! (rule (parent ?x ?y) (child ?y ?x)))";
    assert_eq!(
        render_code_block(&[form], true).trim(),
        format!("```\n{form}\n```")
    );
}

#[test]
fn short_labels_are_unfenced_even_in_a_typewriter_face() {
    for label in ["for beginners", "Python PDF"] {
        let rendered = render_code_block(&[label], true);
        assert!(!rendered.contains("```"), "{rendered}");
        assert!(rendered.contains(label), "{rendered}");
    }
}

fn render_in_the_known_code_font(lines: &[StructuredLineRecord]) -> String {
    super::render_structured_payload_markdown(BlockKind::Code, None, 0, lines, None, true)
        .join("\n")
}

#[test]
fn a_block_in_the_code_font_of_the_document_keeps_its_fence() {
    for listing in [
        &["DROP USER [ IF EXISTS ] name [, ...]"][..],
        &["public final void clearListing(Address address)"],
        &["loaded 3 files, skipped 2 files, failed 0 files"],
        &["Without the cache: 2.1 sec", "With the cache: 0.4 sec"],
        &[
            "Compared: the first copy at 0010 with the second",
            "  the first copy opens at the entry point.",
        ],
    ] {
        let rendered = render_in_the_known_code_font(&code_lines(listing, true));
        assert_eq!(rendered.matches("```").count(), 2, "{rendered}");
        assert!(
            rendered.contains(&format!("\n{}\n```", listing.join("\n"))),
            "{rendered}"
        );
    }
}

#[test]
fn the_end_of_a_sentence_in_the_code_font_is_no_listing() {
    let mut lines = code_lines(&["wordlists/general/admin-panels.txt"], true);
    lines[0].text.push('.');
    lines[0].spans.push(StructuredSpanRecord {
        text: ".".to_string(),
        size: 9.0,
        ..Default::default()
    });
    let rendered = render_in_the_known_code_font(&lines);
    assert!(!rendered.contains("```"), "{rendered}");
}

#[test]
fn names_in_the_code_font_joined_by_a_word_of_the_text_are_no_listing() {
    let mut lines = code_lines(&["loadInBackground and refreshAfterWrite"], true);
    let whole = lines[0].spans.remove(0);
    let piece = |text: &str, is_monospace| StructuredSpanRecord {
        text: text.to_string(),
        is_monospace,
        ..whole.clone()
    };
    lines[0].spans = vec![
        piece("loadInBackground", true),
        piece(" and ", false),
        piece("refreshAfterWrite", true),
    ];
    let rendered = render_in_the_known_code_font(&lines);
    assert!(!rendered.contains("```"), "{rendered}");
}

#[test]
fn sentence_fragments_guessed_as_code_are_unfenced() {
    for fragment in [
        "for turning the parts of a book into a clean, steady",
        "while events are processed without interrupting the flow of",
        "type.",
        "for software performance?",
    ] {
        let rendered = render_code_block(&[fragment], false);
        assert!(!rendered.contains("```"), "{rendered}");
    }
    let rendered = render_code_block(&["braces and {", "(}). Rust"], false);
    assert!(!rendered.contains("```"), "{rendered}");
}

#[test]
fn indented_steps_are_not_a_prose_tail() {
    let lines = [
        "walk(tree) {",
        "  let node = root;",
        "  while there are still nodes left to visit",
        "    for each branch of the current node",
        "      visit(branch);",
        "}",
    ];
    let rendered = render_code_block(&lines, false);
    assert!(
        rendered.contains(&format!("{}\n```", lines.join("\n"))),
        "{rendered}"
    );
}

#[test]
fn guessed_code_sheds_a_prose_tail() {
    let rendered = render_code_block(
        &[
            "let test_size: f64 = 0.5;",
            "// remaining code...",
            "Now we have to turn the lists into arrays of numbers so that we are",
            "able to run the sums on those arrays.",
        ],
        false,
    );
    assert!(
        rendered.contains("let test_size: f64 = 0.5;\n// remaining code...\n```"),
        "{rendered}"
    );
    assert!(!rendered.contains("code...\nNow we"), "{rendered}");
    assert!(rendered.contains("Now we have to turn"), "{rendered}");
}

#[test]
fn guessed_code_sheds_a_prose_lead_in() {
    let rendered = render_code_block(
        &[
            "things in each section of the statement:",
            "for (i = 0, j = 10; i < 100; i++,",
            "     j++)",
            "printf(\"%d, %d\\n\", i, j);",
        ],
        false,
    );
    assert!(
        rendered.contains("things in each section of the statement:"),
        "{rendered}"
    );
    assert!(!rendered.contains("```c\nthings in"), "{rendered}");
    assert!(!rendered.contains("```\nthings in"), "{rendered}");
    assert!(
        rendered.contains("for (i = 0, j = 10; i < 100; i++,"),
        "{rendered}"
    );
}

#[test]
fn heading_markup_is_escaped_once_through_finalize() {
    let lines = code_lines(&["Chapter 2 | Quotes [draft] <= 5"], false);
    let heading =
        render_structured_payload_markdown(BlockKind::Heading, Some(1), 1, &lines, None).join("\n");
    let document = format!("{heading}\n\nThe chapter opens with a short note.\n");
    let finalized = finalize(&document);
    assert!(
        finalized.contains(r"# Chapter 2 \| Quotes [draft] \<= 5"),
        "{finalized}"
    );
}

#[test]
fn a_preposition_is_not_a_loop_header() {
    for text in [
        "for our data.",
        "for primitive actions (steps). The score s =",
        "for an evaluation on hardware are as follows:",
        "for use in production.",
    ] {
        assert!(!code_line_signals(text, 0.0).is_code, "{text}");
    }
    for text in [
        "for i in range(n):",
        "for (int i=0; i<n; i++)",
        "for x in xs {",
        "for i := range keys {",
        "for f in *.md; do",
        "for k, v in table.items():",
        "for (;;) {",
    ] {
        assert!(code_line_signals(text, 0.0).is_code, "{text}");
    }
}

#[test]
fn a_leading_keyword_needs_code_syntax_after_it() {
    for code in [
        "use std::fmt;",
        "for item in items:",
        "return a + b;",
        "match value {",
        "import os",
        "if err != nil {",
        "def build(rows, columns, totals):",
        "await page.goto(url)",
    ] {
        assert!(starts_with_code_keyword(code), "{code}");
    }
    for prose in [
        "mod tempor invidunt ut labore et dolore magna aliquyam erat, sed diam volup-",
        "for the reader who wants to skip ahead, the summary is at the end",
        "use the len() function to get the length of any sequence",
        "match the order of the arguments (see the previous section)",
        "for now we leave the branch alone; it comes back in the next chapter",
    ] {
        assert!(!starts_with_code_keyword(prose), "{prose}");
    }
}

#[test]
fn rendering_joins_soft_hyphens_and_keeps_hard_ones() {
    assert_eq!(fix_hyphenation_text("pre\u{AD}\nsentation"), "presentation");
    assert_eq!(fix_hyphenation_text("well-\nknown"), "well-known");
    assert_eq!(
        fix_hyphenation_text("Power-\nof-2 sizing"),
        "Power-of-2 sizing"
    );
    assert_eq!(
        fix_hyphenation_text("pre- and post-processing"),
        "pre- and post-processing"
    );
}

#[test]
fn a_contents_entry_ends_with_its_page_number() {
    assert!(ends_with_page_number("1. Tutorial 1"));
    assert!(ends_with_page_number("Preface xi"));
    assert!(ends_with_page_number("Introduction.........7"));
    assert!(!ends_with_page_number("The Go Programming Language"));
    assert!(!ends_with_page_number("Public"));
    assert!(!ends_with_page_number("2016"));
}

#[test]
fn an_escaped_pipe_stays_inside_its_table_cell() {
    let table = "| rule | expands to |\n| --- | --- |\n| ampm | am \\| pm |";
    let finished = finalize(table);
    assert!(finished.ends_with(r"| ampm | am \| pm |"), "{finished}");
}

#[test]
fn a_section_that_starts_with_the_word_index_keeps_its_code() {
    let markdown = "## Index Signatures\n\n```\nlet a: {[key: number]: boolean}\n```\n\n#### Type aliases\n\n```\ntype Age = number\n```";
    assert_eq!(drop_code_fences_in_backmatter_index(markdown), markdown);
}

#[test]
fn the_book_index_loses_its_fences_until_the_next_heading_at_its_level() {
    let markdown = "### Index\n\n```\nalpha, 12\n```\n\n#### Symbols\n\n```\nbeta, 40\n```\n\n### Colophon\n\n```\nkept\n```";
    let cleaned = drop_code_fences_in_backmatter_index(markdown);
    assert_eq!(cleaned.matches("```").count(), 2);
    assert!(cleaned.contains("```\nkept\n```"));
}

#[test]
fn index_named_sections_keep_their_code_unless_they_list_page_numbers() {
    let markdown = "## Choosing an index\n\n```sql\nCREATE INDEX idx ON users (email);\n```";
    assert_eq!(drop_code_fences_in_backmatter_index(markdown), markdown);
}

#[test]
fn a_parameter_named_index_does_not_open_the_index_of_the_book() {
    let markdown = "`INDEX`\n\nRebuilds the named index.\n\n#### Examples\n\n```sql\nREINDEX TABLE orders;\n```\n\n### RESET\n\n```sql\nRESET timezone;\n```";
    assert_eq!(drop_code_fences_in_backmatter_index(markdown), markdown);
}

#[test]
fn a_heading_inside_a_dropped_index_fence_does_not_reopen_code() {
    let markdown = "## Index\n```\n# symbols, 3\n## A\nalpha, 12\n```\nprose";
    let cleaned = drop_code_fences_in_backmatter_index(markdown);
    assert!(!cleaned.contains("```"));
}

#[test]
fn roman_page_numbers_must_be_well_formed() {
    assert_eq!(page_reference("Preface xii"), Some(0));
    assert_eq!(page_reference("The war was civil"), None);
    assert!(!ends_with_page_number("He fell ill"));
}

#[test]
fn prose_naming_a_tool_is_not_a_shell_command() {
    assert!(!looks_like_shell_command_signal(
        "Python is a great language."
    ));
    assert!(!looks_like_shell_command_signal(
        "docker images are built from layers."
    ));
    assert!(looks_like_shell_command_signal("python main.py"));
    assert!(looks_like_shell_command_signal("docker run -it ubuntu"));
    assert!(looks_like_shell_command_signal("cd src"));
    assert!(looks_like_shell_command_signal("PS> cargo CHECK"));
    assert!(looks_like_shell_command_signal("(git status && echo ok)"));
    assert!(!looks_like_shell_command_signal("Cargo check"));
    assert!(!looks_like_shell_command_signal("python"));
    assert!(!looks_like_shell_command_signal("docker images are useful"));
    assert!(looks_like_shell_command_signal(
        "docker run image cmd --help"
    ));
}

#[test]
fn words_starting_with_int_are_not_c_types() {
    assert!(!code_detection::looks_like_c_family_code_line(
        "Internet Explorer (IE) support;"
    ));
    assert!(code_detection::looks_like_c_family_code_line(
        "int32_t count(void);"
    ));
}

#[test]
fn dollar_amounts_are_not_prompts() {
    let signals = code_line_signals("$9.99 per month", 0.0);
    assert!(!signals.is_code && !signals.is_strong);
}

#[test]
fn tab_indented_code_counts_as_indented() {
    assert!(code_line_signals("\tfmt.Println(x)", 0.0).is_code);
}

#[test]
fn unfenced_labels_cannot_turn_into_headings() {
    let rendered = render_code_block(&["# Run the tests."], true);
    assert!(
        !rendered.lines().any(|line| line.starts_with("# ")),
        "{rendered}"
    );
}

#[test]
fn paragraphs_split_at_a_blank_keep_their_word_boundary() {
    let vocabulary = Vocabulary::of_lines(["We can read this table to check it."]);
    let merged = join_paragraph_continuation("We can", "read this table to check it.", &vocabulary)
        .unwrap_or_default();
    assert!(!merged.contains("canread"), "{merged}");
}

#[test]
fn compact_mode_keeps_two_tables_apart() {
    let markdown = "| a | b |\n| --- | --- |\n| 1 | 2 |\n\n| X | Y |\n| --- | --- |\n| 3 | 4 |";
    assert!(compact_markdown_for_ai(markdown).contains("| 1 | 2 |\n\n| X | Y |"));
}

#[test]
fn urls_leave_sentence_punctuation_outside_the_link() {
    assert_eq!(
        linkify_urls_text("Visit https://example.com."),
        "Visit <https://example.com>."
    );
    assert_eq!(
        linkify_urls_text("(see https://x.org/a)"),
        "(see <https://x.org/a>)"
    );
    assert_eq!(
        linkify_urls_text("see *https://x.org/a/fulltext*. Then"),
        "see *<https://x.org/a/fulltext>*. Then"
    );
}

#[test]
fn urls_inside_inline_code_are_not_linked() {
    assert_eq!(
        linkify_urls_text("Run `git clone https://x.org/r` or see https://x.org \\`now\\`."),
        "Run `git clone https://x.org/r` or see <https://x.org> \\`now\\`."
    );
}

#[test]
fn lowercase_headings_named_like_directives_stay_headings() {
    assert!(parse_markdown_heading_line("## error handling").is_some());
    assert!(parse_markdown_heading_line("# include <stdio.h>").is_none());
    assert!(parse_markdown_heading_line("# define MAX 10").is_none());
}

#[test]
fn bordered_box_rows_keep_an_empty_first_cell() {
    assert_eq!(
        table_rendering::box_row_cells("│    │ 5 │ x │"),
        Some(vec![String::new(), "5".to_string(), "x".to_string()])
    );
}

#[test]
fn a_sentence_after_a_numbered_heading_keeps_its_first_word() {
    let markdown = "## 1 Introduction

When I started this project, nothing worked at all.";
    let finalized = finalize(markdown);
    assert!(
        finalized.contains(
            "## 1 Introduction
"
        ),
        "{finalized}"
    );
    assert!(finalized.contains("When I started"), "{finalized}");
}

#[test]
fn a_chapter_label_in_any_language_is_a_heading_but_not_when_only_numbers_follow_it() {
    for title in [
        "Capítulo 3 Ponteiros",
        "CAPÍTULO 5. FUNÇÕES",
        "Chapter 4 \u{2014} Concurrency",
    ] {
        assert!(is_promotable_bold_heading(title), "{title}");
    }
    assert!(!is_promotable_bold_heading("CAPÍTULO 4. 4.1."));
}

#[test]
fn a_numbered_bold_lead_becomes_a_heading_before_a_carried_over_sentence() {
    let promoted =
        heading_repair::promote_bold_heading_leads("**6.2. Hiring Plans** they had no plans yet.");
    assert!(promoted.starts_with("## 6.2. Hiring Plans\n"), "{promoted}");
    assert!(promoted.contains("they had no plans yet."), "{promoted}");
    let kept = heading_repair::promote_bold_heading_leads("**Rust** is a systems language.");
    assert_eq!(kept, "**Rust** is a systems language.");
}

#[test]
fn a_numbered_bold_lead_ranks_like_the_other_numbered_headings() {
    let promoted = heading_repair::promote_bold_heading_leads(
        "# A Study of Engines\n\n## 1. Introduction\n\nProse.\n\n**2. Method** They ran it twice.",
    );
    assert!(promoted.contains("\n## 2. Method\n"), "{promoted}");
}

#[test]
fn code_that_shows_a_fence_is_wrapped_in_a_longer_one() {
    let block = render_code_block(&["```js", "const total = items.length;", "```"], true);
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

#[test]
fn sentences_with_formulas_are_not_guessed_as_code() {
    let sentences = [
        "Hence, $||x_{2}||\\leq f(s)$.\n\nNext, for $y_{1}$, take $y_{1}:=y_{11}+y_{12}$, where",
        "(i) $||\\hat{b}(s)-b(s)||\\leq 1$, and (ii) $h(s):=g(s)$,\n\nwhere $d:=\\min(D)$.",
    ];
    for text in sentences {
        assert_eq!(fence_code_blocks(text), text);
    }
    let shell = "for name in $(ls); do\n    echo \"${name}_{$USER}\";\ndone";
    assert!(fence_code_blocks(shell).starts_with("```"));
}

#[test]
fn text_moved_into_a_guessed_code_block_loses_its_markdown_escapes() {
    let code = [
        "#include <stdio.h>",
        "int main(void) {",
        "    int total = a * b;",
        "    printf(\"%d\\n\", total);",
        "    return re.match(\"a\\{2,3\\}\", text);",
        "}",
    ];
    let escaped: Vec<String> = code
        .iter()
        .map(|line| crate::text_repair::escape_markdown_text(line))
        .collect();
    let fenced = crate::code_fences::fence_code_blocks(&escaped.join("\n"));
    assert!(fenced.contains(&code.join("\n")), "{fenced}");
}

fn emphasized(runs: &[(&str, bool, bool)]) -> String {
    let spans = runs
        .iter()
        .map(|&(text, bold, italic)| StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold,
            italic,
            is_monospace: false,
            is_math: false,
            bbox: None,
            tex: None,
        })
        .collect();
    render_structured_line_record(&StructuredLineRecord {
        text: runs.iter().map(|run| run.0).collect(),
        spans,
        math_kind: None,
        math_tex: None,
    })
}

#[test]
fn a_style_that_changes_inside_a_word_or_path_is_nested() {
    assert_eq!(
        emphasized(&[
            ("/api/v2/", false, true),
            ("internal", true, true),
            ("/users", false, true),
            (" is open", false, false),
        ]),
        "*/api/v2/**internal**/users* is open"
    );
    assert_eq!(
        emphasized(&[("goto", true, true), ("s", true, false)]),
        "***goto*s**"
    );
    assert_eq!(
        emphasized(&[
            ("do", true, true),
            ("-", true, false),
            ("switch", true, true),
            ("-", true, false),
            ("if", true, true),
        ]),
        "***do*-*switch*-*if***"
    );
}

#[test]
fn punctuation_styled_alone_against_a_word_gets_no_marks() {
    assert_eq!(
        emphasized(&[
            ("behind tunneling", false, false),
            ("\u{2014}", true, false),
            ("a key concept", false, false),
        ]),
        "behind tunneling\u{2014}a key concept"
    );
    assert_eq!(
        emphasized(&[
            ("Press ", false, false),
            ("+", true, false),
            (" to zoom", false, false),
        ]),
        "Press **+** to zoom"
    );
}

#[test]
fn styles_apart_by_a_space_or_with_nothing_in_common_keep_their_own_marks() {
    assert_eq!(
        emphasized(&[("Using ", true, false), ("goto", true, true)]),
        "**Using** ***goto***"
    );
    assert_eq!(
        emphasized(&[("Left", true, false), (": a diagram", false, false)]),
        "**Left**: a diagram"
    );
    assert_eq!(
        emphasized(&[("A", false, true), ("B", true, false)]),
        "*A***B**"
    );
}

#[test]
fn a_table_cell_that_holds_only_a_vertical_bar_keeps_it() {
    let grid = [
        ["Operator", "Meaning"],
        ["&", "And"],
        ["|", "Or"],
        ["||", "Or else"],
    ]
    .map(|row| row.map(str::to_string).to_vec())
    .to_vec();
    let rendered = render_markdown_table(&grid).join("\n");
    assert!(rendered.contains("| \\| | Or |"), "{rendered}");
    assert!(rendered.contains("| \\|\\| | Or else |"), "{rendered}");
}

fn line_with_formulas(parts: &[(&str, bool)]) -> StructuredLineRecord {
    let places: Vec<(&str, f64, bool, f64)> = parts
        .iter()
        .map(|&(text, _)| (text, 10.0, false, 100.0))
        .collect();
    let mut line = math_line(&places);
    for (span, &(text, is_a_formula)) in line.spans.iter_mut().zip(parts) {
        span.is_math = is_a_formula;
        span.tex = is_a_formula.then(|| text.to_string());
    }
    line
}

#[test]
fn words_in_a_display_keep_the_spaces_around_and_between_them() {
    let display = |parts: &[(&str, bool)]| display_tex(&line_with_formulas(parts));
    assert_eq!(
        display(&[
            ("D\\cdot2^{r}", true),
            (" ", false),
            ("XOR", false),
            (" ", false),
            ("R=nG", true),
        ])
        .as_deref(),
        Some("D\\cdot2^{r}\\text{ XOR }R=nG")
    );
    assert_eq!(
        display(&[
            ("loss", false),
            (" ", false),
            ("rate ", false),
            ("=x", true),
            (" if", false),
            (" ", false),
        ])
        .as_deref(),
        Some("\\text{loss rate }=x\\text{ if}")
    );
}

#[test]
fn a_command_and_the_foreign_letter_after_it_stay_apart() {
    let line = line_with_formulas(&[("x\\mapsto \u{434}", true)]);
    assert_eq!(render_structured_line_record(&line), "$x\\mapsto \u{434}$");
}

#[test]
fn the_words_of_a_sentence_stay_outside_its_formulas() {
    let line = line_with_formulas(&[
        ("where ", false),
        ("\\frac{a}{b}", true),
        (" is the rate of ", false),
        ("x_{1}", true),
        (".", false),
    ]);
    assert_eq!(
        render_structured_line_record(&line),
        "where $\\frac{a}{b}$ is the rate of $x_{1}$."
    );
}

#[test]
fn a_number_after_an_exponent_that_is_a_sign_stays_text() {
    let mut line = line_with_formulas(&[("\\mathrm{Cl}^{-}", true), (" 102 mmol", false)]);
    line.spans[0].text = "Cl\u{2212}".to_string();
    assert_eq!(
        render_structured_line_record(&line),
        "$\\mathrm{Cl}^{-}$ 102 mmol"
    );
}

#[test]
fn the_number_of_an_equation_may_end_in_a_letter() {
    let line = line_with_formulas(&[("x=y", true), (" (10a)", false)]);
    assert_eq!(display_tex(&line).as_deref(), Some("x=y\\tag{10a}"));
    let line = line_with_formulas(&[("x=y", true), (" (odd)", false)]);
    assert!(display_tex(&line).is_some_and(|tex| !tex.contains("\\tag")));
}

#[test]
fn a_raised_mark_after_a_formula_is_no_exponent_of_it() {
    let mut line =
        line_with_formulas(&[("so is ", false), ("x", true), ("3", false), (".", false)]);
    line.spans[2].size = 6.0;
    line.spans[2].bbox = Some((35.0, 90.0, 38.0, 96.0));
    assert_eq!(render_structured_line_record(&line), "so is $x$3.");
}

#[test]
fn words_drawn_letter_by_letter_are_one_word_in_a_display() {
    let line = line_with_formulas(&[("x=y", true), (" i", false), ("f ", false), ("z", true)]);
    assert_eq!(display_tex(&line).as_deref(), Some("x=y\\text{ if }z"));
}

#[test]
fn words_of_a_display_keep_their_face() {
    let display = |style: fn(&mut StructuredSpanRecord)| {
        let mut line = line_with_formulas(&[("x=", true), ("rate", false)]);
        style(&mut line.spans[1]);
        display_tex(&line).unwrap()
    };
    assert_eq!(display(|_| {}), "x=\\text{rate}");
    assert_eq!(display(|span| span.italic = true), "x=\\textit{rate}");
    assert_eq!(display(|span| span.bold = true), "x=\\textbf{rate}");
}

#[test]
fn names_of_functions_and_bold_letters_of_a_display_are_commands() {
    let mut line = line_with_formulas(&[("x=", true), ("log ", false), ("y+", true), ("v", false)]);
    line.spans[3].bold = true;
    assert_eq!(display_tex(&line).as_deref(), Some("x=\\log y+\\mathbf{v}"));
}

#[test]
fn signs_of_tex_inside_words_are_escaped_and_kept_as_written() {
    let line = line_with_formulas(&[("x=", true), ("over 5% of a_rate", false)]);
    assert_eq!(
        display_tex(&line).as_deref(),
        Some("x=\\text{over 5\\% of a\\_rate}")
    );
}

#[test]
fn the_stop_before_the_number_of_an_equation_goes_with_the_sentence() {
    let line = line_with_formulas(&[("x=y", true), (". (7)", false)]);
    assert_eq!(display_tex(&line).as_deref(), Some("x=y\\tag{7}"));
}

#[test]
fn a_line_opens_with_words_when_a_whole_word_stands_before_its_formula() {
    for (parts, wanted) in [
        (&[("where ", false), ("x=y", true)][..], true),
        (&[("no formula", false)], true),
        (&[("x=y", true), (" where", false)], false),
        (&[("log ", false), ("x=y", true)], false),
        (&[("rate", false), ("=x", true)], false),
        (&[("a ", false), ("=x", true)], false),
    ] {
        assert_eq!(
            opens_with_words(&line_with_formulas(parts)),
            wanted,
            "{parts:?}"
        );
    }
}
