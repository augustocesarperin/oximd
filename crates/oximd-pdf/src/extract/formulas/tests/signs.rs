use super::*;

#[test]
fn a_letter_the_page_joined_with_its_accent_keeps_the_accent() {
    let mut page = Page::default();
    page.place("s\u{303}", &[('s', 100.0, 105.0)], 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["\\tilde{s}"]);
}

#[test]
fn an_accent_over_a_lone_letter_of_a_text_font_is_a_math_accent() {
    let mut page = Page::default();
    page.set("=", 92.0, 100.0, 10.0, true);
    page.set("v", 100.0, 100.0, 10.0, false);
    if let Some(span) = page.spans.last_mut() {
        span.italic = true;
    }
    page.place("\u{2C6}", &[('\u{2C6}', 100.5, 104.5)], 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["=\\hat{v}"]);
}

#[test]
fn three_centred_dots_in_a_row_read_as_one_sign() {
    let mut page = Page::default();
    page.set("x", 100.0, 100.0, 10.0, true);
    page.place(
        "\u{22C5}\u{22C5}\u{22C5}",
        &[
            ('\u{22C5}', 106.7, 109.5),
            ('\u{22C5}', 111.2, 114.0),
            ('\u{22C5}', 115.7, 118.5),
        ],
        100.0,
        10.0,
        true,
    );
    page.place("y", &[('y', 120.2, 125.2)], 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["x\\cdots y"]);
}

#[test]
fn the_slash_of_not_over_a_relation_negates_it() {
    let mut page = Page::default();
    let places = [
        ('x', 100.0, 105.0),
        ('\u{0338}', 108.0, 108.0),
        ('=', 108.0, 115.0),
        ('y', 118.0, 123.0),
    ];
    page.place("x\u{0338}=y", &places, 100.0, 10.0, true);
    let places = [
        ('a', 140.0, 145.0),
        ('\u{0338}', 148.0, 148.0),
        ('\u{2208}', 148.0, 154.0),
        ('B', 157.0, 163.0),
    ];
    page.place("a\u{0338}\u{2208}B", &places, 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["x\\neq y", "a\\notin B"]);
}

#[test]
fn a_relation_the_page_text_reads_as_negated_stays_negated() {
    let mut page = Page::default();
    let places = [
        ('M', 100.0, 108.0),
        ('\u{0338}', 111.0, 111.0),
        ('\u{2208}', 111.0, 117.0),
        ('N', 120.0, 128.0),
    ];
    page.place("M\u{2209}N", &places, 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["M\\notin N"]);
}

#[test]
fn the_pieces_of_a_long_arrow_read_as_one_arrow() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('\u{2212}', 108.0, 115.8),
            ('\u{2192}', 114.1, 124.1),
            ('b', 127.0, 132.0),
        ],
    );
    assert_eq!(page.formulas(), ["a\\longrightarrow b"]);
}

#[test]
fn signs_drawn_over_each_other_read_as_one_relation() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('\u{2208}', 108.0, 114.7),
            ('/', 108.9, 113.9),
            ('B', 118.0, 125.0),
        ],
    );
    page.signs(80.0, 10.0, &[('a', 100.0, 105.0)]);
    page.signs(78.7, 10.0, &[('=', 108.0, 115.8)]);
    page.signs(81.6, 10.0, &[('\u{223C}', 108.0, 115.8)]);
    page.signs(80.0, 10.0, &[('b', 119.0, 124.0)]);
    assert_eq!(page.formulas(), ["a\\notin B", "a\\cong b"]);
}

#[test]
fn three_dots_in_a_column_or_on_a_slope_read_as_one_sign() {
    let mut page = Page::default();
    for step in [0.0, 1.0, 2.0] {
        let y = 108.0 - 4.0 * step;
        page.signs(y, 10.0, &[('.', 100.0, 102.8)]);
        let x = 140.0 + 4.5 * step;
        page.signs(y, 10.0, &[('.', x, x + 2.8)]);
    }
    assert_eq!(page.formulas(), ["\\vdots", "\\ddots"]);
}

#[test]
fn a_bar_across_the_stem_of_an_h_makes_one_letter() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[('\u{AF}', 100.2, 105.2), ('h', 100.0, 105.8)],
    );
    assert_eq!(page.formulas(), ["\\hbar"]);
}

#[test]
fn a_bar_right_under_a_letter_underlines_it() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('S', 100.0, 106.0)]);
    page.bar(99.9, 106.5, 98.6);
    page.signs(88.0, 10.0, &[('T', 100.0, 106.0)]);
    assert_eq!(page.formulas(), ["\\underline{S}", "T"]);

    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('\u{2126}', 100.0, 107.2)]);
    page.bar(100.0, 107.2, 98.7);
    assert_eq!(page.formulas(), ["\\underline{\\Omega}"]);
}

#[test]
fn a_bold_letter_keeps_its_weight_under_an_accent() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 60.0, 65.0)]);
    page.place("d\u{302}", &[('d', 100.0, 105.6)], 100.0, 10.0, false);
    page.style(|span| span.bold = true);
    assert_eq!(page.formulas(), ["x", "\\hat{\\mathbf{d}}"]);
}

#[test]
fn the_symbol_font_has_the_two_phis_the_other_way_round() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[('\u{3C6}', 100.0, 105.0), ('\u{3D5}', 105.5, 110.5)],
    );
    for glyph in &mut page.glyphs {
        glyph.from_symbol = true;
    }
    assert_eq!(page.formulas(), ["\\phi\\varphi"]);
}

#[test]
fn a_sign_drawn_with_the_arrow_it_opens_takes_the_place_of_both() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.0)]);
    page.set("\u{21A6}", 107.8, 100.0, 10.0, true);
    if let Some(bar) = page.glyphs.last().cloned() {
        page.glyphs.push(FormulaGlyph {
            text: "\u{2192}".to_string(),
            x1: 117.8,
            ..bar
        });
    }
    page.signs(100.0, 10.0, &[('y', 120.6, 125.6)]);
    assert_eq!(page.formulas(), ["x\\mapsto y"]);
}

#[test]
fn a_sign_that_is_its_own_negation_is_not_negated_again() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('y', 100.0, 105.0),
            ('\u{2260}', 107.8, 115.6),
            ('x', 118.4, 123.4),
        ],
    );
    assert_eq!(page.formulas(), ["y\\neq x"]);
}

#[test]
fn an_acute_accent_typed_after_a_variable_is_a_prime() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('m', 100.0, 107.2),
            ('=', 113.3, 121.1),
            ('n', 123.9, 128.9),
        ],
    );
    page.place("\u{B4}", &[('\u{B4}', 107.3, 110.7)], 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["m'=n"]);
}

#[test]
fn an_exponent_right_before_a_root_is_not_its_degree() {
    let root = |degree: (f64, f64)| {
        let mut page = Page::default();
        let radical = TallShape {
            top: 40,
            bottom: -1160,
            sign: TallSign::Radical,
        };
        page.signs(100.0, 10.0, &[('a', 100.0, 105.0)]);
        page.signs(103.6, 7.0, &[('3', degree.0, degree.1)]);
        page.tall('\u{221A}', (109.5, 119.5), 108.0, radical);
        page.signs(100.0, 10.0, &[('x', 119.5, 124.5)]);
        page.bar(119.5, 124.5, 108.4);
        page
    };
    assert_eq!(root((105.0, 108.5)).formulas(), ["a^{3}\\sqrt{x}"]);
    assert_eq!(root((110.0, 113.5)).formulas(), ["a\\sqrt[3]{x}"]);
    assert_eq!(root((110.0, 113.5)).texts(), ["a \u{221A}[3](x)"]);
}

#[test]
fn a_rule_over_words_with_a_variable_draws_no_line_over_them() {
    let mut page = Page::default();
    let at = page.set("the cost of", 100.0, 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[('x', at + 2.5, at + 7.5)]);
    page.bar(100.0, at + 7.5, 109.0);
    assert_eq!(page.formulas(), ["x"]);
}

#[test]
fn the_rules_of_a_frame_are_no_lines_over_or_under_its_formula() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('x', 100.0, 105.7),
            ('=', 108.5, 116.3),
            ('5', 119.0, 124.0),
        ],
    );
    page.frame((96.6, 127.4), (96.8, 109.6));
    assert_eq!(page.formulas(), ["x=5"]);
}

#[test]
fn two_lines_over_a_letter_are_both_kept() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.7)]);
    page.bar(100.0, 105.7, 106.0);
    page.bar(100.0, 105.7, 108.0);
    assert_eq!(page.formulas(), ["\\overline{\\overline{x}}"]);
}

#[test]
fn an_arrow_drawn_in_steps_reads_as_one() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('X', 100.0, 108.5),
            ('\u{2504}', 111.3, 116.3),
            ('\u{2504}', 116.3, 121.3),
            ('\u{21E2}', 121.3, 126.3),
            ('Y', 129.1, 135.0),
        ],
    );
    assert_eq!(page.formulas(), ["X\\dashrightarrow Y"]);

    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('y', 100.0, 105.0),
            ('\u{2190}', 107.8, 117.8),
            ('\u{21A4}', 117.8, 117.8),
            ('x', 120.6, 125.6),
        ],
    );
    assert_eq!(page.formulas(), ["y\u{21A4}x"]);

    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('h', 100.0, 105.8),
            ('\u{2504}', 108.0, 113.0),
            ('1', 115.2, 120.2),
        ],
    );
    assert_eq!(page.formulas(), ["h-1"]);
}

#[test]
fn a_root_that_hangs_from_its_bar_holds_what_stands_under_it() {
    let mut page = Page::default();
    page.signs(108.4, 10.0, &[('\u{221A}', 100.0, 108.3)]);
    page.bar(108.3, 114.3, 108.6);
    page.signs(100.0, 10.0, &[('n', 108.3, 114.3), ('x', 115.0, 120.7)]);
    assert_eq!(page.formulas(), ["\\sqrt{n}x"]);
}

#[test]
fn the_marks_over_a_letter_are_named_as_drawn() {
    for (mark, tex) in [
        ('\u{20DB}', "\\dddot{x}"),
        ('\u{20D6}', "\\overleftarrow{x}"),
        ('\u{20D1}', "\\overset{\\rightharpoonup}{x}"),
    ] {
        let mut page = Page::default();
        page.signs(100.0, 10.0, &[('x', 100.0, 105.7), (mark, 100.4, 105.3)]);
        assert_eq!(page.formulas(), [tex]);
    }
}

#[test]
fn a_wide_accent_over_a_word_covers_the_whole_word() {
    let mut page = Page::default();
    page.place(
        "MSPE",
        &[
            ('M', 100.0, 109.2),
            ('S', 109.2, 114.8),
            ('P', 114.8, 121.6),
            ('E', 121.6, 128.4),
        ],
        100.0,
        10.0,
        false,
    );
    page.signs(103.0, 10.0, &[('^', 107.0, 121.4)]);
    page.signs(100.0, 10.0, &[('=', 131.2, 139.0), ('c', 141.8, 146.1)]);
    assert_eq!(page.formulas(), ["\\widehat{\\mathrm{MSPE}}=c"]);
}
