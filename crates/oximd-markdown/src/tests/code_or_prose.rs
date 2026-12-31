use super::*;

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
fn finalize_markdown_output_keeps_short_real_code_fences() {
    let markdown = ["```rust", "fn main() {", "}", "```"].join("\n");

    let finalized = finalize(&markdown);

    assert!(finalized.contains("```rust"), "{finalized}");
    assert!(finalized.contains("fn main() {"), "{finalized}");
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
        code_block_markdown(&lines, false).trim(),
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
        code_block_markdown(&[form], true).trim(),
        format!("```\n{form}\n```")
    );
}

#[test]
fn short_labels_are_unfenced_even_in_a_typewriter_face() {
    for label in ["for beginners", "Python PDF"] {
        let rendered = code_block_markdown(&[label], true);
        assert!(!rendered.contains("```"), "{rendered}");
        assert!(rendered.contains(label), "{rendered}");
    }
}

fn render_in_the_known_code_font(lines: &[StructuredLineRecord]) -> String {
    crate::render_structured_payload_markdown(BlockKind::Code, None, 0, lines, None, true)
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
        let rendered = code_block_markdown(&[fragment], false);
        assert!(!rendered.contains("```"), "{rendered}");
    }
    let rendered = code_block_markdown(&["braces and {", "(}). Rust"], false);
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
    let rendered = code_block_markdown(&lines, false);
    assert!(
        rendered.contains(&format!("{}\n```", lines.join("\n"))),
        "{rendered}"
    );
}

#[test]
fn guessed_code_sheds_a_prose_tail() {
    let rendered = code_block_markdown(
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
    let rendered = code_block_markdown(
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
