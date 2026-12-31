use super::*;

#[test]
fn symbol_and_wingdings_codes_read_as_the_characters_they_draw() {
    let text = text_of(extract_stream(
        b"BT /F10 12 Tf 72 700 Td (u) Tj ET BT /F11 12 Tf 72 660 Td (a \\267 b) Tj ET",
    ));
    assert!(text.contains('\u{2776}'), "{text}");
    assert!(text.contains("\u{3B1} \u{2022} \u{3B2}"), "{text}");
}

#[test]
fn a_private_code_given_as_actual_text_for_a_symbol_font_reads_as_the_symbol() {
    let text = text_of(extract_stream(
        b"BT /F10 12 Tf 72 700 Td /Span <</ActualText <FEFFF075>>> BDC (u) Tj EMC ET \
          BT /F1 12 Tf 72 680 Td /Span <</ActualText <FEFFF075>>> BDC (u) Tj EMC ET",
    ));
    assert!(text.contains('\u{2776}'), "{text}");
    assert!(text.contains('\u{F075}'), "{text}");
}

#[test]
fn an_accent_drawn_under_or_over_the_next_letter_is_one_letter_with_it() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(A programa\xb8)500(c)8(\x98)500(ao em C)]TJ ET",
    ));
    assert_eq!(text, "A programa\u{e7}\u{e3}o em C");
}

#[test]
fn an_accent_placed_on_its_own_joins_the_first_letter_of_the_text_after_it() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(uma vari)]TJ 41.2 0.2 Td [(\xb4)]TJ -1.2 -0.2 Td [(avel em SEQ)]TJ 56.2 2 Td [(\xa8)]TJ -1.2 -2 Td [(U)]TJ 6.2 2 Td [(\x88)]TJ -1.2 -2 Td [(ENCIA)]TJ ET",
    ));
    assert_eq!(text, "uma vari\u{e1}vel em SEQ\u{dc}\u{ca}NCIA");
}

#[test]
fn an_accent_drawn_back_over_the_letter_before_it_is_one_letter_with_it() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(uma relac)417(\xb8)]TJ 46.2 0.2 Td [(\x98)]TJ -1.2 -0.2 Td [(ao das fac)417(\xb8as)]TJ ET",
    ));
    assert_eq!(text, "uma rela\u{e7}\u{e3}o das fa\u{e7}as");
}

#[test]
fn an_accent_over_a_letter_without_a_composed_form_keeps_its_mark() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(the value \x88)500(q of the sum)]TJ ET",
    ));
    assert_eq!(text, "the value q\u{302} of the sum");
}

#[test]
fn a_math_hat_stays_with_the_variable_and_not_its_comma() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td (\x88) Tj -0.7 0 Td /F7 10 Tf (p,) Tj 12 0 Td /F1 10 Tf (\x88) Tj -0.7 0 Td /F7 10 Tf (q) Tj ET",
    ));
    assert!(text.contains("p\u{302},"), "{text}");
    assert!(text.ends_with("q\u{302}"), "{text}");
}

#[test]
fn only_a_baseline_stroke_filling_the_gap_is_an_underscore() {
    for (stroke, expected) in [
        ("92.5 700.3 m 96 700.3 l S", "read_next"),
        ("92.5 703 m 96 703 l S", "read next"),
        ("72 699 m 116 699 l S", "read next"),
        ("", "read next"),
    ] {
        let stream = format!(
            "BT /F1 10 Tf 72 700 Td (read) Tj ET {stroke} BT /F1 10 Tf 96 700 Td (next) Tj ET"
        );
        assert_eq!(text_of(extract_stream(stream.as_bytes())), expected);
    }
}

#[test]
fn a_zero_and_slash_occupying_one_cell_compose_an_empty_set() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(S = ) (/) 417 (0) ( and 10/0 or 0/2)] TJ ET",
    ));
    assert_eq!(text, "S = ∅ and 10/0 or 0/2");
}

#[test]
fn a_tex_stroke_in_the_space_slot_is_not_a_word_break() {
    let mut widths = vec![Object::Integer(500); 95];
    widths[0] = Object::Integer(278);
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => dictionary! {
                        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ABCDEF+CMR10",
                        "FirstChar" => 32, "LastChar" => 126, "Widths" => widths,
                        "Encoding" => dictionary! {
                            "BaseEncoding" => "WinAnsiEncoding",
                            "Differences" => vec![Object::Integer(32), Object::Name(b"suppress".to_vec())],
                        },
                    },
                },
            }
        },
        b"BT /F1 10 Tf 72 700 Td [( )338(Luk)-330(ma)( )278(l)4(y)-330(Ll)]TJ ET",
    );
    assert_eq!(text_of(pages), "Łuk mały Ll");
}

#[test]
fn a_slash_or_a_bar_drawn_over_a_sign_reads_as_one_sign_with_it() {
    let mut widths = vec![Object::Integer(500); 30];
    widths[54 - 33] = Object::Integer(0);
    widths[55 - 33] = Object::Integer(0);
    widths[56 - 33] = Object::Integer(200);
    let names = [
        (33, "arrowright"),
        (50, "element"),
        (54, "negationslash"),
        (55, "mapstochar"),
        (56, "arrowhookleft"),
    ];
    let differences: Vec<Object> = names
        .into_iter()
        .flat_map(|(code, name)| [Object::Integer(code), Object::Name(name.into())])
        .collect();
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => helvetica(),
                    "F4" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type1",
                        "BaseFont" => "ABCDEF+Signs",
                        "FirstChar" => 33,
                        "LastChar" => 62,
                        "Widths" => widths,
                        "Encoding" => dictionary! { "Differences" => differences },
                    },
                },
            }
        },
        b"BT /F1 10 Tf 72 700 Td (when a ) Tj /F4 10 Tf (6) Tj /F1 10 Tf (= b, x ) Tj \
          /F4 10 Tf (62) Tj /F1 10 Tf ( S and f: x ) Tj /F4 10 Tf (7!) Tj /F1 10 Tf ( y or x ) Tj \
          /F4 10 Tf (8!) Tj /F1 10 Tf ( y) Tj ET",
    );
    assert_eq!(
        text_of(pages),
        "when a \u{2260} b, x \u{2209} S and f: x \u{21A6} y or x \u{21AA} y"
    );
}

#[test]
fn a_tilde_or_a_backquote_before_a_word_stays_a_character_of_its_own() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(cd ~)20(user and type `)20(a)20(` here)]TJ ET",
    ));
    assert_eq!(text, "cd ~user and type `a` here");
}

#[test]
fn a_tab_given_as_actual_text_stays_a_tab() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (1.1 What Is the Internet?) Tj /Span <</ActualText <FEFF0009>>> BDC ( ) Tj EMC (30) Tj ET",
    );
    let text: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(text, ["1.1 What Is the Internet?\t30"]);
}

#[test]
fn a_no_break_space_inside_actual_text_becomes_a_space_and_empty_actual_text_drops_its_glyphs() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td /Span <</ActualText <FEFF005800A00059>>> BDC (XY) Tj EMC ET \
          BT /F1 10 Tf 72 680 Td /Span <</ActualText <FEFF>>> BDC (ZZ) Tj EMC (kept) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["X Y", "kept"]);
}

#[test]
fn text_painted_twice_in_the_same_place_is_read_once() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 1 0 0 1 72 700 Tm (English: The quick brown fox) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 700 Tm (English: The quick brown fox) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 680 Tm (Bold by overprint) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72.3 680 Tm (Bold by overprint) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 660 Tm (the) Tj ET \
          BT /F1 10 Tf 1 0 0 1 120 660 Tm (the) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "English: The quick brown fox",
            "Bold by overprint",
            "the the"
        ]
    );
}

#[test]
fn a_narrow_letter_beside_its_equal_is_no_second_print_of_it() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 56 Tz 1 0 0 1 72 700 Tm (a) Tj 1 0 0 1 74.8 700 Tm (l) Tj \
          1 0 0 1 76.8 700 Tm (l) Tj ET \
          BT 1 0 0 1 72 680 Tm (l) Tj 1 0 0 1 72.3 680 Tm (l) Tj ET \
          BT 1 0 0 1 72 660 Tm (l) Tj 1 0 0 1 73.8 661.5 Tm (l) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["all", "l", "l"]);
}

#[test]
fn hebrew_drawn_left_to_right_is_read_right_to_left() {
    let pages = extract_stream(b"BT /F8 10 Tf 72 700 Td (2015 dcba) Tj ET");
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["\u{5e9}\u{5dc}\u{5d5}\u{5dd} 2015"]);
}

#[test]
fn a_right_to_left_line_keeps_its_spans_in_step_with_its_text() {
    let pages = extract_stream(
        b"BT /F8 10 Tf 1 0 0 1 72 700 Tm (11) Tj 1 0 0 1 82 700 Tm (6 ) Tj \
          1 0 0 1 97 700 Tm (dcba) Tj ET",
    );
    let line = &pages[0][0].lines[0];
    let joined: String = line.spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(line.text, "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 116");
    assert_eq!(joined, line.text);
}

#[test]
fn a_kashida_stretching_a_word_is_not_part_of_the_word() {
    let pages = extract_stream(b"BT /F8 10 Tf 72 700 Td (dceeba) Tj ET");
    assert_eq!(pages[0][0].lines[0].text, "\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
    let pages = extract_stream(
        b"BT /F8 10 Tf 1 0 0 1 72 700 Tm (dc) Tj 1 0 0 1 82 700 Tm (ee) Tj \
          1 0 0 1 92 700 Tm (ba) Tj ET",
    );
    let line = &pages[0][0].lines[0];
    assert_eq!(line.text, "\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
    let joined: String = line.spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(joined, line.text);
}

#[test]
fn actual_text_in_utf_16_is_read() {
    let input = b"/Span << /ActualText <FEFF0043006F00720072006500630074> >> BDC BT /F1 12 Tf 40 700 Td (wrong) Tj ET EMC";
    assert_eq!(text_of(extract_stream(input)), "Correct");
}

#[test]
fn actualtext_survives_nested_content_and_preserves_text_advance() {
    let input = b"BT /F1 12 Tf 40 700 Td /Span << /ActualText (AB) >> BDC (a) Tj /Span BMC (b) Tj EMC EMC (c) Tj ET";
    let pages = extract_stream(input);
    assert_eq!(pages[0][0].bbox.unwrap().2, 58.0);
    assert_eq!(text_of(pages).replace(' ', ""), "ABc");
}

#[test]
fn ligature_glyphs_decode_to_plain_letters() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => dictionary! {
                        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-Roman",
                        "Encoding" => dictionary! {
                            "Type" => "Encoding",
                            "BaseEncoding" => "WinAnsiEncoding",
                            "Differences" => vec![
                                128.into(),
                                Object::Name(b"fi".to_vec()),
                                Object::Name(b"fl".to_vec()),
                                Object::Name(b"uniFB00".to_vec()),
                            ],
                        },
                    },
                },
            }
        },
        b"BT /F1 10 Tf 72 700 Td (\x80nd the \x81ow of e\x82ort) Tj ET",
    );
    assert_eq!(text_of(pages), "find the flow of effort");
}

#[test]
fn leader_dots_and_control_marks_without_text_are_dropped() {
    let unmapped = "\u{FFFD}".to_string();
    let mut glyphs = vec![
        (65, "A".to_string()),
        (8, "\u{8}".to_string()),
        (200, unmapped.clone()),
        (200, unmapped.clone()),
        (200, unmapped.clone()),
        (201, unmapped.clone()),
        (49, "1".to_string()),
    ];
    crate::extract::clean_glyph_text(&mut glyphs);
    let text: String = glyphs.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text, "A\u{FFFD}1");
    assert_eq!(
        crate::extract::without_textless_marks(" \u{8}\u{FFFD}\u{FFFD}\u{FFFD}ok\u{FFFD}"),
        " ok\u{FFFD}"
    );
}

#[test]
fn a_line_break_in_actual_text_reads_as_a_space() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td /Span <</ActualText <FEFF004900530042004E000A>>> BDC (ISBN) Tj EMC ET",
    );
    let block = &pages[0][0];
    assert!(
        block.lines.iter().all(|line| !line.text.contains('\n')),
        "{block:?}"
    );
    assert_eq!(block.text.trim(), "ISBN");
}

#[test]
fn a_line_break_drawn_as_a_glyph_reads_as_a_space() {
    let mut glyphs = vec![
        (65, "end".to_string()),
        (10, "\n".to_string()),
        (13, "\r\n".to_string()),
        (66, "next".to_string()),
    ];
    crate::extract::clean_glyph_text(&mut glyphs);
    let text: String = glyphs.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text, "end   next");
}

#[test]
fn a_non_breaking_hyphen_reads_as_a_hyphen() {
    let mut glyphs = vec![
        (100, "docker".to_string()),
        (173, "\u{2011}".to_string()),
        (101, "compose".to_string()),
    ];
    crate::extract::clean_glyph_text(&mut glyphs);
    let text: String = glyphs.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text, "docker-compose");
}
