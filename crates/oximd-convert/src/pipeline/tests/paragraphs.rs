use super::*;

use oximd_core::{BlockKind, BlockRole};

use crate::pipeline::prepare::tables::page_fragments::{
    AdjacentFragmentMergeKind, assemble_adjacent_page_fragments, merge_adjacent_plain_blocks,
};
use crate::pipeline::prepare::text_normalization::squeeze_spaces;

const COLUMN: [&str; 9] = [
    "The harbour office keeps a list of every boat that leaves before",
    "noon and of the crew that is on board when the gate opens for the",
    "first time.",
    "Most of the crews come back in the evening with the tide and write",
    "the hour of their return on the board beside the door of the old",
    "store.",
    "Nobody has to sign for the smaller boats which stay inside the",
    "harbour wall and are home long before the lamps on the pier are lit",
    "again.",
];

fn markdown_under_the_column(lines: &[(f64, &str)]) -> String {
    use crate::test_pdf::{Font, pdf_of_pages, text};

    let mut baseline = 90.0;
    let mut runs = Vec::new();
    for (index, line) in COLUMN.into_iter().enumerate() {
        runs.push(text(Font::Helvetica, 10.0, 72.0, baseline, line));
        baseline += if index % 3 == 2 { 20.0 } else { 12.0 };
    }
    for &(left, line) in lines {
        runs.push(text(Font::Helvetica, 10.0, left, baseline, line));
        baseline += 12.0;
    }
    markdown_of_pdf(&pdf_of_pages(&[runs]), Options::default())
}

fn paragraphs_under_the_column(lines: &[(f64, &str)]) -> Vec<String> {
    let markdown = markdown_under_the_column(lines);
    let paragraphs = markdown.trim().split("\n\n").skip(3);
    paragraphs.map(str::to_owned).collect()
}

#[test]
fn entries_that_hang_from_the_margin_stand_alone() {
    let entries = paragraphs_under_the_column(&[
        (
            72.0,
            "Alder, J. The harbour office keeps a list of every boat that leaves",
        ),
        (
            90.0,
            "before noon and of the crew that is on board when the gate",
        ),
        (90.0, "opens for the first time."),
        (
            72.0,
            "Birch, K. Most of the crews come back in the evening with the tide",
        ),
        (
            90.0,
            "and write the hour of their return on the board beside the door",
        ),
        (90.0, "of the old store."),
        (
            72.0,
            "Cedar, L. Nobody has to sign for the smaller boats which stay",
        ),
        (
            90.0,
            "inside the harbour wall and are home long before the lamps on",
        ),
        (90.0, "the pier are lit again."),
    ]);
    let openings: Vec<&str> = entries.iter().map(|entry| &entry[..9]).collect();
    assert_eq!(
        openings,
        ["Alder, J.", "Birch, K.", "Cedar, L."],
        "{entries:#?}"
    );
}

#[test]
fn a_line_that_leaves_room_for_the_next_word_ends_its_paragraph() {
    let paragraphs = paragraphs_under_the_column(&[
        (
            72.0,
            "The first crew leaves at dawn the harbour office keeps a list of",
        ),
        (
            72.0,
            "every boat that leaves before noon and of the crew that is on board",
        ),
        (72.0, "when the gate opens for the \"first time\""),
        (
            72.0,
            "The boats that stay behind are (as every year) painted white the",
        ),
        (
            72.0,
            "harbour office keeps a list of every boat that leaves before noon",
        ),
        (
            72.0,
            "and of the crew that is on board when the gate opens for the first",
        ),
        (72.0, "time and \"for the last time\""),
        (
            72.0,
            "The names are written on the board the harbour office keeps a list",
        ),
        (
            72.0,
            "of every boat that leaves before noon and of the crew that is on",
        ),
        (72.0, "board when the gate opens."),
    ]);
    let openings: Vec<&str> = paragraphs.iter().map(|text| &text[..9]).collect();
    assert_eq!(
        openings,
        ["The first", "The boats", "The names"],
        "{paragraphs:#?}"
    );
}

#[test]
fn items_with_a_number_in_brackets_stand_alone() {
    let items = paragraphs_under_the_column(&[
        (
            72.0,
            "(1) The harbour office keeps a list of every boat that leaves before",
        ),
        (
            92.0,
            "noon and of the crew that is on board when the gate opens for",
        ),
        (92.0, "the first time."),
        (
            72.0,
            "(2) Most of the crews come back in the evening with the tide and",
        ),
        (
            92.0,
            "write the hour of their return on the board beside the door of",
        ),
        (92.0, "the old store."),
        (
            72.0,
            "(3) Nobody has to sign for the smaller boats which stay inside the",
        ),
        (
            92.0,
            "harbour wall and are home long before the lamps on the pier",
        ),
        (92.0, "are lit again."),
    ]);
    let openings: Vec<&str> = items.iter().map(|item| &item[..3]).collect();
    assert_eq!(openings, ["(1)", "(2)", "(3)"], "{items:#?}");
}

#[test]
fn short_items_are_told_from_titles_by_the_items_beside_them() {
    for (items, written) in [
        (
            ["\u{2013} Usage", "\u{2013} Licence", "\u{2013} Support"],
            "- Usage\n- Licence\n- Support",
        ),
        (
            ["* Usage", "* Licence", "* Support"],
            "- Usage\n- Licence\n- Support",
        ),
        (
            ["1. TextViews", "2. ImageViews", "3. Buttons"],
            "1. TextViews\n2. ImageViews\n3. Buttons",
        ),
    ] {
        let lines = items.map(|item| (72.0, item));
        assert_eq!(paragraphs_under_the_column(&lines).join("\n\n"), written);
    }
}

#[test]
fn the_lines_of_an_address_stay_together() {
    let paragraphs = paragraphs_under_the_column(&[
        (72.0, "Harbour Office"),
        (72.0, "4 Quay Road"),
        (72.0, "Northern Field"),
        (72.0, "20457"),
    ]);
    assert_eq!(paragraphs.len(), 1, "{paragraphs:#?}");
}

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
    let markdown = render_document_markdown_records(&[vec![block]], &[10.0], &[]);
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
    let markdown = render_document_markdown_records(&[vec![block]], &[10.0], &[]);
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
    let markdown =
        render_document_markdown_records(&[vec![first], vec![second]], &[10.0, 10.0], &[]);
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
    let markdown = render_document_markdown_records(&[page], &[11.0], &[]);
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
        let audit = build_document_audit_records(&vec![page_of(text); 12], &[11.0; 12]);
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

    let markdown = render_document_markdown_records(&[page], &[11.0], &[]);
    let markdown = finalize(&markdown);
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

    let markdown = render_document_markdown_records(&[page], &[10.0], &[]);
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
        let semantics = classify_test_block(text, &lines, &[12.0], 12.0, 2);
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
fn a_text_joined_with_a_label_of_a_drawing_is_no_label() {
    let block = |no_title| StructuredBlockRecord {
        no_title,
        ..StructuredBlockRecord::of_plain_lines(vec!["Round trip".to_owned()], 10.0)
    };
    let joined = |above, below| {
        let kind = AdjacentFragmentMergeKind::Continuation;
        merge_adjacent_plain_blocks(&block(above), &block(below), kind).no_title
    };
    let label = Some(NoTitle::DrawingLabel);

    assert_eq!(joined(label, label), label);
    assert_eq!(joined(None, label), Some(NoTitle::PartOfAText));
    assert_eq!(joined(None, None), None);
}

#[test]
fn labels_of_a_figure_are_still_its_labels_when_they_are_joined() {
    let block = |role| StructuredBlockRecord {
        role,
        ..StructuredBlockRecord::of_plain_lines(vec!["Content".to_owned()], 10.0)
    };
    let label = Some(BlockRole::FigureText);

    for kind in [
        AdjacentFragmentMergeKind::Heading,
        AdjacentFragmentMergeKind::Continuation,
    ] {
        let joined = |above, below| merge_adjacent_plain_blocks(&block(above), &block(below), kind);

        assert_eq!(joined(label, label).role, label);
        assert_eq!(joined(None, label).role, None);
    }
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
