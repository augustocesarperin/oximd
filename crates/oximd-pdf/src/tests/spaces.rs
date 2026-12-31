use super::*;

#[test]
fn a_gap_before_a_dash_is_a_space_and_a_hyphen_has_none() {
    for (drawn, text) in [
        ("/F3 10 Tf (ls) Tj 18 0 Td (-l) Tj", "ls -l"),
        (
            "/F3 10 Tf (id\\(\\)) Tj 30 0 Td (->) Tj 18 0 Td (T) Tj",
            "id() -> T",
        ),
        ("/F1 10 Tf (self) Tj 20.5 0 Td (-made) Tj", "self-made"),
        ("/F1 10 Tf (self-) Tj 25.5 0 Td (made) Tj", "self-made"),
    ] {
        let stream = format!("BT 40 700 Td {drawn} ET");
        assert_eq!(block_texts(&extract_stream(stream.as_bytes())), [text]);
    }
}

#[test]
fn a_letterspaced_title_stays_in_one_piece() {
    let title = spans_of(b"BT /F1 10 Tf 64 700 Td 6 Tc (CHAPTER) Tj ET");
    assert_eq!(title.len(), 1, "{title:?}");
}

#[test]
fn tightly_tracked_words_keep_their_spaces() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(A)12 (n)-200 (ol)20 (d)-200 (c)15 (a)20 (t)-200 (t)15 (oo)20 (k)-200 (i)10 (t)-200 (h)10 (ome)] TJ ET",
    );
    assert_eq!(text_of(pages), "An old cat took it home");
}

#[test]
fn whole_words_set_close_by_justification_keep_their_spaces() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(The)-170 (discipline)-170 (of)-170 (data)-170 (abstraction)] TJ ET",
    );
    assert_eq!(text_of(pages), "The discipline of data abstraction");
}

#[test]
fn justified_gaps_straddling_the_word_threshold_keep_kerning() {
    let pages = extract_stream(
        b"BT /F1 9.9626 Tf 54 700 Td \
          [(The)-200(tie-breaking)-199(strate)15(gy)-200(using)-200(the)-199(perfect)-200(heuristic)] TJ ET",
    );
    assert_eq!(
        text_of(pages),
        "The tie-breaking strategy using the perfect heuristic"
    );
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td [(Provi)-150(de)-200(simple)-199(classes)-200(here)] TJ ET",
    );
    assert_eq!(text_of(pages), "Provide simple classes here");
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td [(The)-171(guides)-199(and)-199(the)-200(examples)] TJ ET",
    );
    assert_eq!(text_of(pages), "The guides and the examples");
}

#[test]
fn invisible_text_positions_do_not_imply_typesetting_adjustments() {
    let pages =
        extract_scan("BT /F1 10 Tf 3 Tr 40 700 Td [(value)-200(ABCD)-199(EFGH)-200(here)] TJ ET");
    assert_eq!(text_of(pages), "value ABCDEFGH here");
    let pages = extract_page_with_resources(
        image_resources,
        b"q 612 0 0 792 0 0 cm /Im1 Do Q \
          BT /F1 10 Tf 3 Tr 40 700 Td [(here )268(now)] TJ ET",
    );
    assert_eq!(text_of(pages), "here now");
}

#[test]
fn kerned_citations_keep_the_narrow_spaces_between_names_and_years() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(2001;)-195(Taylor)40(,)-195(V)25(ale,)-195(and)-196(Morris)-195(2007.)-195(We)-195(now)-196(see)] TJ ET",
    );
    assert_eq!(
        text_of(pages),
        "2001; Taylor, Vale, and Morris 2007. We now see"
    );
}

#[test]
fn a_close_gap_inside_a_word_of_a_wider_set_line_is_not_a_space() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(Provi)-150 (de)-300 (simple)-300 (classes)-300 (here)] TJ ET",
    );
    assert_eq!(text_of(pages), "Provide simple classes here");
}

#[test]
fn letters_drawn_one_by_one_with_even_gaps_stay_one_word() {
    let pages =
        extract_stream(b"BT /F1 10 Tf 40 700 Td [(w)-150 (o)-150 (r)-150 (d)-150 (s)] TJ ET");
    assert_eq!(text_of(pages), "words");
}

#[test]
fn word_gaps_follow_glyph_geometry_not_space_characters() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (b) Tj 3 Tc (y) Tj 0 Tc -5 Tw (cal ling) Tj 0 Tw ( the) Tj ET",
    );
    assert_eq!(text_of(pages), "by calling the");
}

#[test]
fn a_tj_backstep_can_cancel_a_trailing_space_without_moving_text() {
    let extract = |stream: &[u8]| {
        extract_page_with_resources(
            |_| dictionary! { "Font" => dictionary! { "F1" => helvetica() } },
            stream,
        )
    };
    let pages = extract(b"BT /F1 10 Tf 40 700 Td [(siz )268(e_t)-278(and )40(more)] TJ ET");
    let reference = extract(b"BT /F1 10 Tf 40 700 Td [(siz)-10(e_t)-278(and )40(more)] TJ ET");
    assert_eq!(pages[0][0].text, "size_t and more");
    assert!((pages[0][0].bbox.unwrap().2 - reference[0][0].bbox.unwrap().2).abs() < 0.001);
}

#[test]
fn a_drawn_space_is_judged_by_the_space_of_its_own_font() {
    let mut widths: Vec<lopdf::Object> = vec![400.into(); 91];
    widths[0] = 157.into();
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F7" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type1",
                        "BaseFont" => "Condensed",
                        "FirstChar" => 32,
                        "LastChar" => 122,
                        "Widths" => widths,
                    },
                },
            }
        },
        b"BT /F7 10 Tf 72 700 Td -0.83 Tw (see a warning) Tj ET",
    );
    assert_eq!(text_of(pages), "see a warning");
}

#[test]
fn char_spacing_wide_enough_for_a_word_gap_separates_words() {
    let pages = extract_stream(b"BT /F1 10 Tf 72 700 Td 2.5 Tc (go) Tj ET");
    assert_eq!(text_of(pages), "g o");
}

#[test]
fn tab_and_no_break_space_glyphs_become_plain_spaces() {
    let pages = extract_stream(b"BT /F1 10 Tf 72 700 Td (if\tx\t\tx\xa0=\xa01;) Tj ET");
    assert_eq!(text_of(pages), "if x x = 1;");
}

#[test]
fn monospace_runs_of_spaces_keep_code_indentation() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 12 TL 72 700 Td (fn main() {) Tj T* (    let x = 1;) Tj T* (}) Tj ET",
    );
    let block = &pages[0][0];
    assert_eq!(block.raw_lines, ["fn main() {", "    let x = 1;", "}"]);
}

#[test]
fn proportional_runs_of_spaces_collapse() {
    let pages = extract_stream(b"BT /F4 10 Tf 72 700 Td (wide    gap) Tj ET");
    assert_eq!(pages[0][0].text, "wide gap");
}
