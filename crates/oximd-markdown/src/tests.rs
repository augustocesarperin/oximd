use super::*;
use oximd_core::StructuredSpanRecord;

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
                bbox: None,
            })
            .collect(),
        math_kind: None,
        math_tex: None,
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
fn table_render_propagates_empty_header_cells_for_markdown_colspan_fallback() {
    let grid = vec![
        vec!["Period".to_string(), "".to_string(), "Total".to_string()],
        vec!["Q1".to_string(), "North".to_string(), "10".to_string()],
    ];

    let lines = render_markdown_table(&grid);
    assert_eq!(lines[0], "| Period | Period | Total |");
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
fn finalize_markdown_collapses_footer_noise() {
    let markdown = "Hello\n\n--- -- 1\n";
    assert_eq!(finalize_markdown_output(markdown, false, 40), "Hello");
}

#[test]
fn finalize_markdown_repairs_common_c1_book_punctuation() {
    let markdown = "For starters, I\u{0090}ll quote \u{008d}architecture\u{008e}\u{0084}carefully.";
    assert_eq!(
        finalize_markdown_output(markdown, false, 40),
        "For starters, I'll quote \"architecture\"\u{2014}carefully."
    );
}

#[test]
fn hard_code_signal_ignores_plain_prose_parentheses() {
    assert!(!line_has_hard_code_signal_for_reflow(
        "Rust for Rustaceans picks up where The Rust Programming Language (\"the Rust book\") leaves off."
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
    let rendered = finalize_markdown_output_with_options(
        markdown,
        false,
        40,
        FinalizeMarkdownOptions {
            ..FinalizeMarkdownOptions::default()
        },
    );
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

    let rendered = finalize_markdown_output_with_options(
        markdown,
        false,
        40,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );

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
        finalize_markdown_output(markdown, true, 45),
        "Intro paragraph.\n\n7) Investment Committee:\n\n---\n\nNext paragraph."
    );
}

#[test]
fn finalize_markdown_unfences_backmatter_index_text() {
    let markdown = "# Index A\n\n```rust\nINDEX Fast Text, 188, 191 fit function, 304, 319, 330, 333\nModel building, 302-307 Model training, 343 tokenization, 193\nPostgres database, 159 Docker, 160 table creation, 161\n```\n";
    let rendered = finalize_markdown_output(markdown, false, 40);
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        })
        .collect()
}

#[test]
fn code_font_blocks_keep_their_fence_even_with_wordy_comments() {
    let lines = code_lines(
        &[
            "x = 1 // named variable",
            "*p = true // indirect variable",
            "person.name = \"bob\" // struct field",
            "count[x] = count[x] * scale // array or slice or map element",
        ],
        true,
    );
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    let document = format!("The value is updated by an assignment.\n\n{rendered}\n\nNext.\n");
    let finalized = finalize_markdown_output(&document, true, 40);
    assert!(
        finalized.contains("```\nx = 1 // named variable\n*p = true // indirect variable\n"),
        "{finalized}"
    );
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
fn finalize_markdown_unwraps_unclosed_prose_fence_at_eof() {
    let markdown = concat!(
        "```bash\n",
        "Ru st A ppLi c atioNs\n",
        "In the next page, scroll below to function code and upload a zip file.\n",
        "We have been successful in creating a serverless application in Rust.\n",
        "# Index A\n",
        "Amazon S3, 172 Application creation, 7, 8 AWS Lambda, 339, 340.\n"
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert!(!rendered.contains("```bash"));
    assert!(rendered.contains("serverless application in Rust"));
    assert!(rendered.contains("Amazon S3, 172"), "rendered={rendered}");
}

#[test]
fn finalize_markdown_removes_empty_trailing_fence_after_code() {
    let markdown = concat!("```rust\n", "fn main() {\n", "}\n", "```\n", "```\n");
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert_eq!(rendered.matches("```").count(), 2);
    assert!(rendered.ends_with("```"));
    assert!(!rendered.contains("```\n```"));
}

#[test]
fn finalize_markdown_promotes_inline_cover_title_and_subtitle() {
    let markdown = concat!(
        "**The Rustonomicon** Warning: This book is incomplete. See the issue tracker to check what's missing, and feel free to open a new issue **The Dark Arts of Unsafe Rust** there.\n\n",
        "Body starts here.\n"
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    let title = rendered
        .find("# The Rustonomicon")
        .unwrap_or_else(|| panic!("missing promoted title:\n{rendered}"));
    let warning = rendered
        .find("Warning: This book is incomplete")
        .unwrap_or_else(|| panic!("missing intro prose:\n{rendered}"));
    let subtitle = rendered
        .find("## The Dark Arts of Unsafe Rust")
        .unwrap_or_else(|| panic!("missing promoted subtitle:\n{rendered}"));
    assert!(
        title < warning && warning < subtitle,
        "cover title, intro, and subtitle should preserve reading order:\n{rendered}"
    );
    assert!(rendered.contains("open a new issue"));
    assert!(!rendered.starts_with("**The Rustonomicon** Warning"));
}

#[test]
fn finalize_markdown_repairs_readability_artifacts_outside_code_only() {
    let markdown = concat!(
        "Plain prose about the zone ’ s list and the \" Buddy System \" section.\n\n",
        "```rust\n",
        "let marker = \"zone ’ s \\\" Buddy \\\"\";\n",
        "```\n"
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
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
fn finalize_markdown_closes_unbalanced_code_fence_at_eof() {
    let markdown = concat!(
        "```rust\n",
        "fn main() {\n",
        "    println!(\"hi\");\n",
        "}\n"
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert!(rendered.ends_with("```"));
    assert_eq!(rendered.matches("```").count() % 2, 0);
}

#[test]
fn finalize_markdown_drops_trailing_empty_fence() {
    let markdown = concat!(
        "# Index\n\n",
        "Ownership, 7 borrowing, 10 references, 11.\n",
        "```\n"
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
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
    let rendered = finalize_markdown_output(markdown, false, 40);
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
    assert_eq!(
        finalize_markdown_output(markdown, false, 40),
        "Intro\n\n- one\n- two\n\nNext"
    );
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
    let rendered = finalize_markdown_output(markdown, false, 40);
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
    let rendered = finalize_markdown_output(markdown, false, 40);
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
fn finalize_markdown_joins_split_word_across_blank_reflow() {
    let markdown = concat!(
        "Signals allow a process to react. Every program uses them. They al\n\n",
        "low applications to perform tasks such as file I/O and process control.\n",
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert!(
        rendered.contains("They allow applications"),
        "rendered={rendered}"
    );
    assert!(!rendered.contains("They al low"));
    assert!(!rendered.contains("They al\n"));
}

#[test]
fn finalize_markdown_strips_roman_page_running_headers() {
    let markdown = concat!(
        "xxix PREFACE **Subject** In this book, I describe Linux.\n\n",
        "This paragraph stays.\n\n",
        "**xxxii**\n",
        "Preface\n\n",
        "extended attributes; i-node flags; and Linux-specific details.\n\n",
        "Preface **xxxiii**\n\n",
        "7. Sockets and network programming: IPC and network programming with sockets\n",
        "(Chapter 56 to Chapter 61).\n\n",
        "material. You'll find solutions in Appendix F. xxxiv Preface\n",
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert!(rendered.starts_with("**Subject**"), "rendered={rendered}");
    assert!(!rendered.contains("xxix PREFACE"));
    assert!(!rendered.contains("**xxxii**"));
    assert!(!rendered.contains("Preface **xxxiii**"));
    assert!(!rendered.contains("xxxiv Preface"));
    assert!(rendered.contains("extended attributes; i-node flags"));
    assert!(rendered.contains("material. You'll find solutions in Appendix F."));
}

#[test]
fn finalize_markdown_normalizes_spaced_numbered_prose_lines() {
    let markdown = concat!(
        "7.       Sockets        and             network                      programming:   IPC              and          network      programming   with           sockets\n",
        "(Chapter 56 to Chapter 61).\n\n",
        "8.       Advanced       I/O             topics:           terminals                 (Chapter         62);         alternative  I/O           models         (Chapter 63);\n",
        "for      programs       you             might             write      in order       to               consolidate               your          understanding  of the\n",
        "material.\n",
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert!(
        rendered.contains(
            "7. Sockets and network programming: IPC and network programming with sockets"
        ),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains(
            "8. Advanced I/O topics: terminals (Chapter 62); alternative I/O models (Chapter 63);"
        ),
        "rendered={rendered}"
    );
    assert!(
        rendered
            .contains("for programs you might write in order to consolidate your understanding"),
        "rendered={rendered}"
    );
    assert!(!rendered.contains("       "));
}

#[test]
fn finalize_markdown_compacts_false_tabular_heading_runs() {
    let markdown = concat!(
        "# Documento\n\n",
        "Este parágrafo já estabelece corpo normal antes do trecho tabular.\n\n",
        "ATENÇÃO!\n\n",
        "## JAN\n\n",
        "## FEV\n\n",
        "## MAR\n\n",
        "## ABR\n\n",
        "50.000 50.000 100.000 100.000\n\n",
        "Texto seguinte.\n",
    );
    let rendered = finalize_markdown_output(markdown, false, 40);
    assert!(rendered.contains("JAN FEV MAR ABR"), "rendered={rendered}");
    assert!(!rendered.contains("## JAN"), "rendered={rendered}");
    assert!(
        rendered.contains("50.000 50.000 100.000 100.000"),
        "rendered={rendered}"
    );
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "T h is is p r o s e".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "T h is is p r o s e".to_string(),
                size: 12.0,
                bold: false,
                italic: false,
                is_monospace: true,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "func main() {".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "func main() {".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "    fmt.Println(\"hi\")".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "    fmt.Println(\"hi\")".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "}".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "}".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "package main".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "package main".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "import \"os\"".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "import \"os\"".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "func main() {".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "func main() {".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "O_RDONLY, 0644)".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "O_RDONLY, 0644)".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "dW".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "dW".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "riting".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "riting".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "The examples are explained for additional clarification.".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "The examples are explained for additional clarification.".to_string(),
                size: 15.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
        finalize_markdown_output(markdown, true, 32),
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        })
        .collect::<Vec<_>>();

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    let finalized = finalize_markdown_output(&rendered.join("\n"), false, 40);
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "jq .items[0]".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "jq .items[0]".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: true,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
    }];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(rendered, vec!["# Architecture".to_string(), String::new()]);
}

#[test]
fn finalize_markdown_fences_split_c_preprocessor_continuation() {
    let input = "# include \"named\nPoint.h\"\n#include <stdlib.h>\n";
    let rendered = finalize_markdown_output(input, true, 45);

    assert!(
        rendered.contains("```c\n# include \"named\nPoint.h\"\n#include <stdlib.h>\n```"),
        "{rendered}"
    );
}

#[test]
fn finalize_markdown_fences_short_c_preprocessor_typedef_snippet() {
    let input = "Use a portable typedef header.\n\n#include <acmetypes.h>\n\ntypedef Uint_32 uint32_t; typedef Uint_16 uint16_t;\n\nstdint.h keeps code portable.";
    let rendered = finalize_markdown_output(input, true, 45);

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
    let rendered = finalize_markdown_output(input, true, 45);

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
        "When this program is compiled and executed on x86-64 Linux, it",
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
    })
    .collect::<Vec<_>>();

    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    assert!(rendered.contains("```c\nint main(void) {"), "{rendered}");
    assert!(
        rendered.contains("\n```\n\nWhen this program is compiled"),
        "{rendered}"
    );
    assert!(rendered.contains("prints the string 0x48"), "{rendered}");
}

#[test]
fn render_structured_payload_downgrades_prompt_marker_prose_artifact() {
    let lines = [
        "$",
        "for commands",
        "run",
        "as",
        "our",
        "regular",
        "user,",
        "and",
        "#",
        "for commands",
        "we",
    ]
    .into_iter()
    .map(|text| StructuredLineRecord {
        text: text.to_string(),
        spans: vec![StructuredSpanRecord {
            text: text.to_string(),
            size: 11.0,
            bold: false,
            italic: false,
            is_monospace: false,
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
    })
    .collect::<Vec<_>>();

    let rendered = render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "$ for commands run as our regular user, and # for commands we"
    );
    assert!(!rendered.iter().any(|line| line.starts_with("```")));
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
    }];
    let rendered = render_structured_payload_markdown(BlockKind::Furniture, None, 0, &lines, None);
    assert!(rendered.is_empty());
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: Some("display".to_string()),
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
        StructuredLineRecord {
            text: "nominal share capital up to 1 lakh".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "nominal share capital up to 1 lakh".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "i) Individual shareholders holding nominal share capital up to 1 lakh"
    );
}

#[test]
fn render_list_still_normalizes_hierarchical_markers() {
    let lines = vec![StructuredLineRecord {
        text: "i) Item".to_string(),
        spans: vec![StructuredSpanRecord {
            text: "i) Item".to_string(),
            size: 10.0,
            bold: false,
            italic: false,
            is_monospace: false,
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
    }];

    let rendered = render_structured_payload_markdown(BlockKind::List, None, 0, &lines, None);
    assert_eq!(rendered[0], "- Item");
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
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
                bbox: None,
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
                bbox: None,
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
            bbox: None,
        }],
        math_kind: None,
        math_tex: None,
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
                bbox: None,
            })
            .collect(),
            math_kind: None,
            math_tex: None,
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
                bbox: None,
            })
            .collect(),
            math_kind: None,
            math_tex: None,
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
                    bbox: None,
                })
                .collect(),
            math_kind: None,
            math_tex: None,
        },
    ];

    let rendered = render_structured_payload_markdown(BlockKind::Paragraph, None, 0, &lines, None);
    assert_eq!(
        rendered[0],
        "Zone's priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section \"Low On Memory Reclaiming\" in Chapter 17)."
    );
}

#[test]
fn finalize_markdown_output_strips_page_markers_and_running_book_headers() {
    let markdown = [
        "*Page 9*",
        "",
        "# Page 12",
        "",
        "## 2.1 INSTALLING",
        "",
        "## RUST",
        "",
        "### 2.1 Installing Rust",
        "",
        "Body paragraph.",
    ]
    .join("\n");

    let finalized = finalize_markdown_output_with_options(
        &markdown,
        true,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );
    assert!(!finalized.contains("*Page 9*"));
    assert!(!finalized.contains("# Page 12"));
    assert!(!finalized.contains("## 2.1 INSTALLING"));
    assert!(!finalized.contains("## RUST"));
    assert!(finalized.contains("### 2.1 Installing Rust"));
    assert!(finalized.contains("Body paragraph."));
}

#[test]
fn finalize_markdown_output_repairs_page_prefixed_headings_and_title_continuations() {
    let markdown = [
        "# Contents",
        "",
        "2 Getting Started 15",
        "",
        "# 2 Getting",
        "",
        "Started This chapter sets up the toolchain and walks through a first program.",
        "",
        "## Page 57 The loop keyword gives us an infinite loop.",
    ]
    .join("\n");

    let finalized = finalize_markdown_output_with_options(
        &markdown,
        true,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );

    assert!(finalized.contains("# 2 Getting Started"), "{finalized}");
    assert!(
        finalized.contains("This chapter sets up the toolchain and walks through a first program."),
        "{finalized}"
    );
    assert!(
        finalized.contains("## The loop keyword gives us an infinite loop."),
        "{finalized}"
    );
    assert!(!finalized.contains("## Page 57"));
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

    let finalized = finalize_markdown_output_with_options(
        &markdown,
        true,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );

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

#[test]
fn finalize_markdown_output_strips_repeated_running_headers_after_section_body() {
    let markdown = [
        "### 2.1 Installing Rust",
        "",
        "Body paragraph.",
        "",
        "**Target**",
        "",
        "x86_64-pc-windows-msvc",
        "",
        "## 2.1 INSTALLING",
        "",
        "## RUST",
        "",
        "**Tier 2** Body paragraph.",
    ]
    .join("\n");

    let finalized = finalize_markdown_output_with_options(
        &markdown,
        true,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );
    assert!(!finalized.contains("## 2.1 INSTALLING"));
    assert!(!finalized.contains("## RUST"));
    assert!(finalized.contains("### 2.1 Installing Rust"));
    assert!(finalized.contains("**Tier 2** Body paragraph."));
}

#[test]
fn finalize_markdown_output_normalizes_decorative_heading_lines() {
    let markdown = "2 Getting Started ───── ───────────── This first chapter gets us going with Rust and its tooling.";
    let finalized = finalize_markdown_output_with_options(
        markdown,
        true,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );
    assert!(finalized.contains("# 2 Getting Started"));
    assert!(finalized.contains("This first chapter gets us going with Rust and its tooling."));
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
fn finalize_markdown_output_repairs_fused_toc_bullet_prefixes() {
    let markdown = [
        "# Contents",
        "",
        "-1 Introduction",
        "-2.1 Installing Rust",
        "-PART 1: RUST LANGUAGE DISTINCTIVES",
    ]
    .join("\n");

    let finalized = finalize_markdown_output_with_options(
        markdown.as_str(),
        false,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );

    assert!(finalized.contains("- 1 Introduction"), "{finalized}");
    assert!(finalized.contains("- 2.1 Installing Rust"), "{finalized}");
    assert!(
        finalized.contains("- PART 1: RUST LANGUAGE DISTINCTIVES"),
        "{finalized}"
    );
    assert!(!finalized.contains("-1 Introduction"), "{finalized}");

    let default_finalized = finalize_markdown_output(markdown.as_str(), false, 45);
    assert!(
        default_finalized.contains("- 1 Introduction"),
        "{default_finalized}"
    );
}

#[test]
fn finalize_markdown_output_does_not_merge_plain_non_connector_heading() {
    let markdown = ["# Architecture Patterns", "", "Harry Percival"].join("\n");

    let finalized = finalize_markdown_output_with_options(
        markdown.as_str(),
        false,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );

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

    let finalized = finalize_markdown_output_with_options(
        markdown.as_str(),
        false,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );

    assert!(finalized.contains("```rust"), "{finalized}");
    assert!(finalized.contains("fn main() {"), "{finalized}");
}

#[test]
fn f18_finalize_keeps_c_preprocessor_out_of_atx_headings() {
    let input = "#define TLPI_HDR_H      /* Prevent */\n#include \"get_num.h\"\n# Architecture\n";
    let rendered = finalize_markdown_output(input, true, 45);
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
                bbox: None,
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
fn inline_code_containing_backticks_uses_a_longer_fence() {
    let line = styled_line(&[("Write ", false), ("`x`", true), (" here.", false)]);
    assert_eq!(
        render_structured_line_record(&line),
        "Write `` `x` `` here."
    );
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
    let rendered = finalize_markdown_output(markdown, false, 40);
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
    let rendered = finalize_markdown_output(markdown, false, 40);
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
fn short_paragraphs_that_end_a_sentence_stay_separate() {
    let markdown =
        "Alpha opens the report.\n\nThe middle page reads normally.\n\nOmega closes it.\n";
    let rendered = finalize_markdown_output(markdown, true, 45);
    assert_eq!(
        rendered,
        "Alpha opens the report.\n\nThe middle page reads normally.\n\nOmega closes it."
    );
}

#[test]
fn a_fragment_that_continues_an_open_sentence_is_rejoined() {
    let markdown =
        "The parser reads every token in the stream and\n\nstops at the end.\n\nNext paragraph.\n";
    let rendered = finalize_markdown_output(markdown, true, 45);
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
            "lseek(fd, 0, SEEK_END);         /* Next byte after the end of the file */",
            "lseek(fd, -1, SEEK_END);        /* Last byte of file */",
        ],
        true,
    );
    let rendered =
        render_structured_payload_markdown(BlockKind::Code, None, 0, &lines, None).join("\n");
    let document = format!("Some examples follow.\n\n{rendered}\n\nNext.\n");
    let finalized = finalize_markdown_output(&document, true, 40);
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
fn short_labels_are_unfenced_even_in_a_typewriter_face() {
    for label in ["for beginners", "Python PDF"] {
        let rendered = render_code_block(&[label], true);
        assert!(!rendered.contains("```"), "{rendered}");
        assert!(rendered.contains(label), "{rendered}");
    }
}

#[test]
fn sentence_fragments_guessed_as_code_are_unfenced() {
    for fragment in [
        "for translating business processes into a clear, robust",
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
fn an_unfenced_title_line_joins_the_heading_it_continues() {
    let rendered = render_code_block(&["Python PDF"], false);
    let document = format!("# Architecture Patterns with\n\n{rendered}\n\n## Jane Example\n");
    let finalized = finalize_markdown_output_with_options(
        &document,
        false,
        45,
        FinalizeMarkdownOptions {
            compact_for_ai: false,
            large_document_scale: false,
        },
    );
    assert!(
        finalized.starts_with("# Architecture Patterns with Python"),
        "{finalized}"
    );
    assert!(finalized.contains("## Jane Example"), "{finalized}");
}

#[test]
fn guessed_code_sheds_a_prose_tail() {
    let rendered = render_code_block(
        &[
            "let test_size: f64 = 0.5;",
            "// remaining code...",
            "Now we will need to convert the vectors to torch tensors so that we are",
            "able to perform computations on those tensors.",
        ],
        false,
    );
    assert!(
        rendered.contains("let test_size: f64 = 0.5;\n// remaining code...\n```"),
        "{rendered}"
    );
    assert!(!rendered.contains("code...\nNow we"), "{rendered}");
    assert!(
        rendered.contains("Now we will need to convert"),
        "{rendered}"
    );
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
    let finalized = finalize_markdown_output(&document, true, 40);
    assert!(
        finalized.contains(r"# Chapter 2 \| Quotes \[draft\] \<= 5"),
        "{finalized}"
    );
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
    let polished = polish_markdown_for_ai_readability(table);
    assert!(polished.ends_with(r"| ampm | am \| pm |"), "{polished}");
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
    assert_eq!(code_line_flags("$9.99 per month", 0.0), (false, false));
}

#[test]
fn tab_indented_code_counts_as_indented() {
    assert!(code_line_flags("\tfmt.Println(x)", 0.0).0);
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
fn heading_passes_keep_code_indentation_after_a_blank_line() {
    let markdown =
        "# Title\n\nIntro text here.\n\n```python\ndef f():\n    x = 1\n\n    return x\n```";
    let passes: [fn(&str) -> String; 3] = [
        |text| heading_repair::repair_markdown_heading_word_continuations(text, &[]),
        heading_repair::merge_leading_plain_title_continuation,
        heading_repair::compact_false_tabular_heading_runs,
    ];
    for pass in passes {
        assert!(
            pass(markdown).contains("\n    return x\n"),
            "{}",
            pass(markdown)
        );
    }
}

#[test]
fn paragraphs_split_at_a_blank_keep_their_word_boundary() {
    let merged = merge_fragmented_plain_markdown_blocks("We can\n\nuse this approach to parse it.");
    assert!(!merged.contains("canuse"), "{merged}");
}

#[test]
fn acronyms_are_not_roman_page_numbers() {
    for line in ["## XML", "- CLI", "Mix", "civil"] {
        assert!(!is_isolated_front_matter_page_marker_line(line), "{line}");
    }
    assert!(is_isolated_front_matter_page_marker_line("xii"));
    assert!(is_isolated_front_matter_page_marker_line("XIV"));
}

#[test]
fn compact_mode_keeps_two_tables_apart() {
    let markdown = "| a | b |\n| --- | --- |\n| 1 | 2 |\n\n| X | Y |\n| --- | --- |\n| 3 | 4 |";
    assert!(compact_markdown_for_ai(markdown).contains("| 1 | 2 |\n\n| X | Y |"));
}

#[test]
fn options_and_numbers_are_not_fused_bullets() {
    assert_eq!(
        normalize_fused_markdown_bullet_lines("-v, --verbose Print more"),
        "-v, --verbose Print more"
    );
    assert_eq!(
        normalize_fused_markdown_bullet_lines("-5 °C overnight"),
        "-5 °C overnight"
    );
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
}

#[test]
fn lowercase_headings_named_like_directives_stay_headings() {
    assert!(parse_markdown_heading_line("## error handling").is_some());
    assert!(parse_markdown_heading_line("# include <stdio.h>").is_none());
    assert!(parse_markdown_heading_line("# define MAX 10").is_none());
}

#[test]
fn task_list_boxes_survive_bullet_repair() {
    assert!(polish_markdown_for_ai_readability("- [ ] write  tests").contains("- [ ] write tests"));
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
    let finalized = finalize_markdown_output(markdown, false, 45);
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
fn a_bookmark_title_rejoins_a_heading_split_from_its_last_word() {
    let markdown = "# 3 Getting

Started This chapter covers the toolchain and the compiler.";
    let options = FinalizeMarkdownOptions::default();
    let without = finalize_markdown_output_with_titles(markdown, false, 45, options, &[]);
    assert!(
        without.starts_with(
            "# 3 Getting
"
        ),
        "{without}"
    );
    let titles = ["3 Getting Started".to_string()];
    let with = finalize_markdown_output_with_titles(markdown, false, 45, options, &titles);
    assert!(
        with.starts_with(
            "# 3 Getting Started
"
        ),
        "{with}"
    );
    assert!(with.contains("This chapter covers"), "{with}");
}

#[test]
fn a_heading_ending_in_a_preposition_takes_the_next_word() {
    let markdown = "# 4 Introduction to

Parsers This chapter builds a small parser by hand.";
    let finalized = finalize_markdown_output(markdown, false, 45);
    assert!(
        finalized.starts_with(
            "# 4 Introduction to Parsers
"
        ),
        "{finalized}"
    );
}

#[test]
fn a_running_header_with_a_page_number_is_dropped_after_its_section_heading() {
    let markdown = [
        "### Targeted Testing",
        "",
        "Pick the narrowest test that pins the change down.",
        "",
        "### TARGETED TESTING 193",
        "",
        "A second page of the same section follows here.",
    ]
    .join(
        "
",
    );
    let finalized = finalize_markdown_output(&markdown, false, 45);
    assert!(!finalized.contains("TARGETED TESTING 193"), "{finalized}");
    assert!(finalized.contains("### Targeted Testing"), "{finalized}");
    assert!(finalized.contains("A second page"), "{finalized}");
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
