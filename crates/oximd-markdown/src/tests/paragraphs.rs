use super::*;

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
fn spans_are_written_with_their_own_spaces_and_whole_words() {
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
fn finalize_markdown_repairs_common_c1_book_punctuation() {
    let markdown = "For starters, I\u{0090}ll quote \u{008d}architecture\u{008e}\u{0084}carefully.";
    assert_eq!(
        finalize(markdown),
        "For starters, I'll quote \"architecture\"\u{2014}carefully."
    );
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
fn normalize_spaces_collapses_unicode_whitespace_without_regex() {
    assert_eq!(
        normalize_spaces("  i)\tIndividual\u{00a0}shareholders  "),
        "i) Individual shareholders"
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
fn one_blank_line_parts_two_blocks_and_code_keeps_all_of_its_own() {
    let code = "```\nfirst\n\n\nsecond\n```";
    assert_eq!(
        finalize(&format!("One.\n\n\n\nTwo.\n\n\n{code}")),
        format!("One.\n\nTwo.\n\n{code}")
    );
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
fn only_closing_punctuation_is_pulled_onto_the_previous_word() {
    assert_eq!(
        tighten_punctuation_spacing("count := 0 and x , y ."),
        "count := 0 and x, y."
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
fn paragraphs_split_at_a_blank_keep_their_word_boundary() {
    let vocabulary = Vocabulary::of_lines(["We can read this table to check it."]);
    let merged = join_paragraph_continuation("We can", "read this table to check it.", &vocabulary)
        .unwrap_or_default();
    assert!(!merged.contains("canread"), "{merged}");
}
