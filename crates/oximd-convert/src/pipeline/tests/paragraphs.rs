use super::*;

#[test]
fn numbered_steps_inside_a_paragraph_block_stay_list_items() {
    let block = multiline_block(
        0,
        vec![
            (
                "step; add any table rows that hold such cells, to the",
                10.0,
                false,
            ),
            ("region.", 10.0, false),
            (
                "3. Find any other headers that also can name a cell found in the",
                10.0,
                false,
            ),
            (
                "last step and add the rows holding those headers.",
                10.0,
                false,
            ),
            (
                "4. Repeat steps 2 and 3 using the headers found in step 3",
                10.0,
                false,
            ),
            ("until nothing changes.", 10.0, false),
        ],
        Some((72.0, 100.0, 500.0, 180.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![block]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("\n3. Find any other headers"),
        "{markdown}"
    );
    assert!(markdown.contains("\n4. Repeat steps 2 and 3"), "{markdown}");
}

#[test]
fn a_number_that_wraps_mid_sentence_stays_in_its_paragraph() {
    let block = multiline_block(
        0,
        vec![
            ("The results of the second run appear in Table", 10.0, false),
            (
                "3. They show a clear trend over the whole period.",
                10.0,
                false,
            ),
        ],
        Some((72.0, 100.0, 500.0, 130.0)),
    );
    let markdown =
        render_document_markdown_records(&[vec![block]], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        markdown.contains("appear in Table 3. They show a clear trend"),
        "{markdown}"
    );
}

#[test]
fn a_numbered_step_cut_by_the_page_break_continues_on_the_next_page() {
    let first = multiline_block(
        0,
        vec![
            (
                "The steps of the analysis follow from the definitions given in the",
                10.0,
                false,
            ),
            ("section.", 10.0, false),
            (
                "2. Find any cells under that header, which is a table layout",
                10.0,
                false,
            ),
        ],
        Some((72.0, 600.0, 500.0, 640.0)),
    );
    let second = multiline_block(
        0,
        vec![(
            "step; add any table rows that hold such cells.",
            10.0,
            false,
        )],
        Some((72.0, 60.0, 500.0, 72.0)),
    );
    let markdown = render_document_markdown_records(
        &[vec![first], vec![second]],
        &[10.0, 10.0],
        4,
        1.15,
        true,
        false,
        &[],
    );
    assert!(
        markdown.contains(
            "2. Find any cells under that header, which is a table layout step; add any table rows"
        ),
        "{markdown}"
    );
}

#[test]
fn an_icon_glyph_beside_a_paragraph_neither_shows_nor_splits_it() {
    let page = vec![
        record_block(
            0,
            "The default branch is main and",
            vec!["The default branch is main and"],
            Some((120.0, 85.0, 535.0, 97.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "\u{f05a}",
            vec!["\u{f05a}"],
            Some((66.0, 90.0, 90.0, 114.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "you may see another name.",
            vec!["you may see another name."],
            Some((120.0, 99.0, 383.0, 111.0)),
            None,
            0.0,
        ),
    ];
    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    assert_eq!(
        markdown.trim(),
        "The default branch is main and you may see another name."
    );
}

#[test]
fn short_words_of_other_languages_are_not_broken_english_words() {
    for text in [
        "A linguagem de programação com base em tipos de dados permite que o programa use a \
         memória e se encerre sem erro, com variáveis e funções de cada módulo.",
        "El sistema de control con todos los datos en un solo lugar permite que se use de forma \
         segura, y el usuario puede leer el texto en el archivo de salida.",
        "Le monde en développement a besoin de programmes de qualité, et dans le cas présent \
         il faut en particulier que tous les pays en aient les moyens.",
        "Il programma con i dati e le funzioni di un modulo si apre con un comando, ed è per \
         questo che al termine il re dei linguaggi se ne va e te lo lascia.",
        "Das Programm an der Stelle, an der er es beendet, zeigt, wie er die Daten an den \
         Speicher gibt und was er danach an das System schreibt.",
    ] {
        let audit = build_document_audit_records(&vec![page_of(text); 12], &[11.0; 12], None);
        let spacing = &audit.pages[0].spacing;

        assert_eq!(spacing.suspicious_split_count, 0, "{:?}", spacing.samples);
        assert!(!audit.ocr_recommended, "{text}");
    }
}

#[test]
fn squeeze_spaces_collapses_unicode_whitespace_without_regex() {
    assert_eq!(squeeze_spaces(" \tA\u{00A0}\nB\u{2003} C  "), "A B C");
}

#[test]
fn squeeze_spaces_repairs_common_c1_book_punctuation() {
    assert_eq!(
        squeeze_spaces("I\u{0090}ll quote \u{008d}architecture\u{008e}\u{0084}carefully"),
        "I'll quote \"architecture\"\u{2014}carefully"
    );
}

#[test]
fn squeeze_spaces_does_not_apply_corpus_specific_portuguese_repairs() {
    assert_eq!(
        squeeze_spaces("por to do o apoio for am essenciais em momentos difíce is"),
        "por to do o apoio for am essenciais em momentos difíce is"
    );
    assert_eq!(
        squeeze_spaces("Nem to do grafo admite um méto do no can to superior."),
        "Nem to do grafo admite um méto do no can to superior."
    );
    assert_eq!(
        squeeze_spaces("Uma árvore 𝑇 é acíclica conexa, is to 𝑇 é, sem ciclos."),
        "Uma árvore 𝑇 é acíclica conexa, is to 𝑇 é, sem ciclos."
    );
    assert_eq!(
        squeeze_spaces("Is to ocorre após uma divisão."),
        "Is to ocorre após uma divisão."
    );
    assert_eq!(
        squeeze_spaces("what teams do is keep to do lists"),
        "what teams do is keep to do lists"
    );
}

#[test]
fn render_document_markdown_records_normalizes_curly_quote_prose_from_realistic_blocks() {
    let page = vec![
        record_block(
            0,
            "unsigned long  nr_active  Number of pages in the zone ’ s active list.",
            vec!["unsigned long  nr_active  Number of pages in the zone ’ s active list."],
            Some((132.0, 403.25, 466.66, 440.74)),
            Some(vec![
                vec![
                    "unsigned long",
                    "nr_active",
                    "Number of pages in the zone ’ s active list.",
                ],
                vec![
                    "unsigned long",
                    "nr_inactive",
                    "Number of pages in the zone ’ s inactive list.",
                ],
            ]),
            0.82,
        ),
        multiline_block(
            1,
            vec![(
                "Zone ’ s priority ranging between 12 and 0 (used by the page frame reclaiming algorithm, see the section “ Low On Memory Reclaiming ” in Chapter 17).",
                11.0,
                false,
            )],
            Some((228.0, 150.0, 497.0, 178.0)),
        ),
        multiline_block(
            2,
            vec![(
                "section “ The Buddy System Algorithmlater” in this chapter).",
                11.0,
                false,
            )],
            Some((228.0, 200.0, 497.0, 220.0)),
        ),
    ];

    let markdown = render_document_markdown_records(&[page], &[11.0], 4, 1.15, true, false, &[]);
    let markdown = finalize_markdown_output(&markdown, true, 45);
    assert!(
        markdown.contains("Number of pages in the zone's active list."),
        "{markdown}"
    );
    assert!(markdown.contains("Zone's priority ranging"), "{markdown}");
    assert!(
        markdown.contains("\"Low On Memory Reclaiming\""),
        "{markdown}"
    );
}

#[test]
fn adjacent_fragment_assembly_merges_strong_prose_continuations() {
    let left = record_block(
        0,
        "This paragraph continues",
        vec!["This paragraph continues"],
        Some((24.0, 20.0, 220.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "into the next block without a new section marker.",
        vec!["into the next block without a new section marker."],
        Some((24.0, 40.0, 320.0, 58.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);

    let semantics = classify_test_block(
        page[0].text.as_str(),
        page[0].raw_lines.as_slice(),
        page[0].line_sizes.as_slice(),
        11.0,
        1.15,
        1,
    );
    assert_eq!(semantics.kind, BlockKind::Paragraph);
}

#[test]
fn adjacent_fragment_assembly_keeps_a_hyphenated_continuation_line() {
    let left = record_block(
        0,
        "Memory node (see the earlier section \"Non-Uniform Mem-",
        vec!["Memory node (see the earlier section \"Non-Uniform Mem-"],
        Some((24.0, 20.0, 320.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "ory Access (NUMA)\").",
        vec!["ory Access (NUMA)\")."],
        Some((24.0, 41.0, 180.0, 59.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec![
            "Memory node (see the earlier section \"Non-Uniform Mem-",
            "ory Access (NUMA)\").",
        ]
    );
}

#[test]
fn adjacent_fragment_assembly_keeps_a_hyphen_before_a_numeric_suffix() {
    let left = record_block(
        0,
        "Power-of-",
        vec!["Power-of-"],
        Some((24.0, 20.0, 120.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "2 order pages remain reserved.",
        vec!["2 order pages remain reserved."],
        Some((24.0, 41.0, 240.0, 59.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec!["Power-of-", "2 order pages remain reserved."]
    );
}

#[test]
fn adjacent_fragment_assembly_keeps_an_open_clause_continuation_line() {
    let left = record_block(
        0,
        "See the section \"The Buddy System Algorithm\"",
        vec!["See the section \"The Buddy System Algorithm\""],
        Some((24.0, 20.0, 280.0, 38.0)),
        None,
        0.0,
    );
    let right = record_block(
        1,
        "later in this chapter).",
        vec!["later in this chapter)."],
        Some((24.0, 42.0, 180.0, 60.0)),
        None,
        0.0,
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].raw_lines,
        vec![
            "See the section \"The Buddy System Algorithm\"",
            "later in this chapter).",
        ]
    );
}

#[test]
fn adjacent_fragment_assembly_keeps_monospace_spaced_prose_separate() {
    let left = monospace_block(
        0,
        vec!["I n tr o du c tio n"],
        Some((24.0, 20.0, 220.0, 38.0)),
    );
    let right = monospace_block(
        1,
        vec!["T h is is p r o s e"],
        Some((24.0, 40.0, 220.0, 58.0)),
    );

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 2);

    let markdown = render_document_markdown_records(&[page], &[10.0], 4, 1.15, true, false, &[]);
    assert!(
        !markdown.contains("```"),
        "monospace prose must not be merged into a fake code fence: {markdown}"
    );
}

#[test]
fn ai_structure_long_list_items_are_not_demoted_to_paragraphs() {
    for text in [
        "\u{2022} Solve compatibility problems between libraries produced by different compilers.",
        "- Preserve the meaning of each instruction without repeating the page decorations.",
    ] {
        let lines = vec![text.to_string()];
        let semantics = classify_test_block(text, &lines, &[12.0], 12.0, 1.15, 2);
        assert_eq!(semantics.kind, BlockKind::List, "{text}");
    }
}

fn generated_texts(alphabet: &[char], count: usize, max_len: u64) -> Vec<String> {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    (0..count)
        .map(|_| {
            let len = next() % (max_len + 1);
            (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect()
        })
        .collect()
}

fn squeeze_char_by_char(text: &str) -> String {
    let mut squeezed = String::new();
    let mut last_was_space = false;
    for ch in text.trim().chars() {
        let replaced: Vec<char> = match oximd_core::control_char_text(ch) {
            Some(replacement) => replacement.chars().collect(),
            None => vec![ch],
        };
        for ch in replaced {
            if ch.is_whitespace() {
                if !last_was_space {
                    squeezed.push(' ');
                }
                last_was_space = true;
            } else {
                squeezed.push(ch);
                last_was_space = false;
            }
        }
    }
    squeezed.trim().to_string()
}

#[test]
fn squeeze_spaces_agrees_with_a_char_by_char_squeeze() {
    let alphabet = [
        ' ', ' ', 'a', 'Z', '7', '.', '\t', '\n', '\r', '\u{0B}', '\u{0C}', '\u{1F}', '\u{7F}',
        '\u{85}', '\u{96}', '\u{97}', '\u{A0}', 'é', '\u{2003}', '\u{2028}',
    ];
    for text in generated_texts(&alphabet, 20_000, 24) {
        assert_eq!(
            squeeze_spaces(&text),
            squeeze_char_by_char(&text),
            "{text:?}"
        );
    }
}
