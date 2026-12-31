use super::*;

#[test]
fn punctuation_followed_by_a_space_between_words_ends_a_formula() {
    let mut page = Page::default();
    page.place(
        "x,",
        &[('x', 100.0, 105.0), (',', 105.0, 107.8)],
        100.0,
        10.0,
        true,
    );
    page.place("y", &[('y', 111.0, 116.0)], 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["x,", "y"]);
}

#[test]
fn greek_capitals_from_a_text_font_read_as_mathematics() {
    let mut page = Page::default();
    page.place("\u{394}", &[('\u{394}', 100.0, 107.0)], 100.0, 10.0, false);
    page.place("x", &[('x', 107.5, 112.5)], 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["\\Delta x"]);
}

#[test]
fn a_bracket_that_touches_a_word_stays_with_the_word() {
    let mut page = Page::default();
    page.set("q", 80.0, 100.0, 10.0, true);
    page.set("(Pu", 88.0, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["q"]);
}

#[test]
fn a_name_that_touches_the_bracket_of_its_argument_joins_the_formula() {
    let mut page = Page::default();
    page.set("Fix(", 100.0, 100.0, 10.0, false);
    page.set("Q", 120.0, 100.0, 10.0, true);
    page.set(")", 125.0, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["\\mathrm{Fix}(Q)"]);
}

#[test]
fn a_bracket_that_opens_a_word_after_a_formula_stays_with_the_word() {
    let mut page = Page::default();
    page.set("x", 100.0, 100.0, 10.0, true);
    page.set("(see", 108.0, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["x"]);
}

#[test]
fn the_space_between_a_word_and_a_letter_of_a_formula_is_kept() {
    let mut page = Page::default();
    let brace = TallShape {
        top: 40,
        bottom: -2960,
        sign: TallSign::Delimiter('{'),
    };
    page.tall('{', (95.0, 100.0), 117.6, brace);
    page.set("1", 105.0, 106.0, 10.0, false);
    page.place(
        "if",
        &[('i', 125.0, 128.0), ('f', 128.0, 131.0)],
        106.0,
        10.0,
        false,
    );
    page.place(
        "x>0",
        &[
            ('x', 134.3, 139.3),
            ('>', 140.3, 145.3),
            ('0', 146.3, 151.3),
        ],
        106.0,
        10.0,
        true,
    );
    page.set("0", 105.0, 94.0, 10.0, false);
    page.place(
        "if",
        &[('i', 125.0, 128.0), ('f', 128.0, 131.0)],
        94.0,
        10.0,
        false,
    );
    page.place(
        "x\u{2264}0",
        &[
            ('x', 134.3, 139.3),
            ('\u{2264}', 140.3, 145.3),
            ('0', 146.3, 151.3),
        ],
        94.0,
        10.0,
        true,
    );
    assert_eq!(
        page.formulas(),
        ["\\begin{cases}1 & \\text{if }x>0 \\\\ 0 & \\text{if }x\\leq0\\end{cases}"]
    );
}

#[test]
fn a_letter_after_the_stretched_space_of_a_relation_belongs_to_the_formula() {
    let mut page = Page::default();
    page.set("x", 100.0, 100.0, 10.0, true);
    page.set("\u{2282}", 108.0, 100.0, 10.0, true);
    page.set("J", 117.0, 100.0, 10.0, false);
    if let Some(span) = page.spans.last_mut() {
        span.italic = true;
    }
    page.set("holds", 128.0, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["x\\subset J"]);
}

#[test]
fn words_alone_in_a_math_font_make_no_formula() {
    let mut page = Page::default();
    page.set("Latency", 100.0, 100.0, 10.0, true);
    page.set("(performance monitoring)", 100.0, 80.0, 10.0, true);
    assert_eq!(page.formulas(), Vec::<String>::new());
}

#[test]
fn a_formula_inside_parentheses_of_prose_leaves_them_to_the_text() {
    let mut page = Page::default();
    page.set("only 10 (", 40.0, 100.0, 10.0, false);
    page.set("=", 87.0, 100.0, 10.0, true);
    page.set("1 Mbps/100 kbps)", 95.0, 100.0, 10.0, false);
    let formulas = page.formulas();
    assert!(
        formulas.iter().all(|tex| !tex.contains('(')),
        "{formulas:?}"
    );
}

#[test]
fn a_formula_before_parentheses_of_prose_keeps_its_glyphs() {
    let mut page = Page::default();
    let at = page.set("where ", 40.0, 100.0, 10.0, false);
    let at = page.set("y=2x", at, 100.0, 10.0, true);
    page.set("(for all x)", at + 1.0, 100.0, 10.0, false);
    let formulas = page.formulas();
    assert!(formulas.iter().any(|tex| tex == "y=2x"), "{formulas:?}");
    assert!(
        formulas
            .iter()
            .all(|tex| !tex.contains('(') && !tex.contains(')')),
        "{formulas:?}"
    );
}

#[test]
fn a_colon_with_space_before_it_belongs_to_a_map_and_one_without_to_the_text() {
    let read = |x: f64| {
        let mut page = Page::default();
        page.set("T", 100.0, 100.0, 10.0, false);
        page.place(":", &[(':', x, x + 2.8)], 100.0, 10.0, false);
        page.signs(100.0, 10.0, &[('Q', x + 5.6, x + 12.6)]);
        page.formulas()
    };
    assert_eq!(read(107.8), ["\\mathrm{T}:Q"]);
    assert_eq!(read(105.0), ["Q"]);
}

#[test]
fn letters_a_formula_borrows_from_the_italic_of_an_upright_text_are_variables() {
    let mut page = Page::default();
    let italic = |span: &mut TextSpanOut| span.italic = true;
    page.set("where", 40.0, 100.0, 10.0, false);
    page.set("h", 68.0, 100.0, 10.0, false);
    page.style(italic);
    page.set("(", 73.0, 100.0, 10.0, false);
    page.set("Lr", 78.0, 100.0, 10.0, false);
    page.style(italic);
    page.set(")", 88.0, 100.0, 10.0, false);
    page.set("follows", 97.0, 100.0, 10.0, false);
    page.signs(80.0, 10.0, &[('=', 60.0, 67.8)]);
    for (vector, x) in [('E', 80.0), ('v', 100.0), ('B', 120.0)] {
        page.signs(80.0, 10.0, &[(vector, x, x + 6.0)]);
        page.style(|span| span.bold = true);
    }
    let formulas = page.formulas();
    assert!(formulas.contains(&"h(Lr)".to_string()), "{formulas:?}");
}

#[test]
fn only_a_space_as_wide_as_that_of_a_text_is_kept_between_letters() {
    let read = |gap: f64| {
        let mut page = Page::default();
        let next = 105.0 + gap;
        page.signs(100.0, 10.0, &[('a', 100.0, 105.0), ('b', next, next + 5.0)]);
        page.formulas()
    };
    assert_eq!(read(1.7), ["ab"]);
    assert_eq!(read(2.5), ["a~b"]);
    assert_eq!(read(10.0), ["a\\quad b"]);
}

#[test]
fn names_set_in_upright_letters_keep_their_face_in_a_formula() {
    let read = |name: &str| {
        let mut page = Page::default();
        let at = page.set(name, 100.0, 100.0, 10.0, false);
        page.signs(100.0, 10.0, &[('z', at + 0.2, at + 5.2)]);
        page.formulas()
    };
    assert_eq!(read("d"), ["\\mathrm{d}z"]);
    assert_eq!(read("log"), ["\\log z"]);
    assert_eq!(read("Re"), ["\\operatorname{Re}z"]);
}

#[test]
fn a_name_in_the_letters_of_code_stays_code_as_an_index() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.0)]);
    page.set("in", 105.2, 98.0, 7.0, false);
    page.style(|span| span.monospace = true);
    assert_eq!(page.formulas(), ["x_{\\texttt{in}}"]);
}

#[test]
fn a_hyphen_after_a_letter_stays_with_the_words_it_opens() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('{', 95.0, 100.0), ('X', 100.0, 107.0)]);
    let at = page.set("-part of ", 107.3, 100.0, 10.0, false);
    page.signs(
        100.0,
        10.0,
        &[('m', at, at + 8.0), ('}', at + 8.0, at + 13.0)],
    );
    assert_eq!(page.formulas(), ["\\{X\\text{-part of }m\\}"]);
}

#[test]
fn an_italic_letter_that_ends_an_upright_word_is_no_variable() {
    let mut page = Page::default();
    let at = page.set("a time of one second", 100.0, 100.0, 10.0, false);
    page.set("s", at, 100.0, 10.0, false);
    page.style(|span| span.italic = true);
    page.set("and the size", at + 8.0, 100.0, 10.0, false);
    page.set("n", at + 70.0, 100.0, 10.0, false);
    page.style(|span| span.italic = true);
    page.signs(100.0, 10.0, &[('=', at + 77.8, at + 85.6)]);
    page.set("5", at + 88.4, 100.0, 10.0, false);
    page.set("for all", at + 96.0, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["n=5"]);
}

#[test]
fn a_sign_larger_than_its_operands_does_not_set_the_size_of_the_formula() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('Z', 100.0, 106.0)]);
    page.signs(102.5, 15.0, &[('\u{22C5}', 108.0, 109.7)]);
    page.signs(100.0, 10.0, &[('c', 112.0, 116.5)]);
    let read: Vec<(Option<String>, f64, f64)> = page
        .read()
        .into_iter()
        .map(|span| (span.tex, span.size, span.y))
        .collect();
    assert_eq!(read, [(Some("Z\\cdot c".to_string()), 10.0, 100.0)]);
}

#[test]
fn a_relation_between_a_word_and_a_number_is_part_of_the_text() {
    let mut page = Page::default();
    let at = page.set("the size", 100.0, 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[('=', at + 2.8, at + 10.6)]);
    page.set("5", at + 13.4, 100.0, 10.0, false);
    let read: Vec<(String, bool)> = page
        .read()
        .into_iter()
        .map(|span| (span.text, span.math))
        .collect();
    let is_plain = |text: &str| (text.to_string(), false);
    assert_eq!(read, ["the size", "=", "5"].map(is_plain));
}

#[test]
fn an_abbreviation_before_a_formula_stays_text() {
    let mut page = Page::default();
    let at = page.set("i.e.", 100.0, 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[('x', at + 2.0, at + 7.0)]);
    assert_eq!(page.formulas(), ["x"]);
}

#[test]
fn a_unit_with_a_slash_is_no_function() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('R', 100.0, 107.0)]);
    page.set("bits/sec", 109.5, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["R"]);
}

#[test]
fn a_dash_or_a_question_mark_of_the_text_ends_a_formula() {
    for (sign, wanted) in [("\u{2014}", vec!["x", "y"]), ("?", vec!["x", "y"])] {
        let mut page = Page::default();
        page.signs(100.0, 10.0, &[('x', 100.0, 105.0)]);
        let at = page.set(sign, 105.0, 100.0, 10.0, false);
        page.signs(100.0, 10.0, &[('y', at, at + 5.0)]);
        assert_eq!(page.formulas(), wanted, "{sign}");
    }
}

#[test]
fn a_formula_leaves_the_rest_of_the_text_it_was_cut_from() {
    let mut page = Page::default();
    let at = page.set("where f(", 100.0, 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[('x', at, at + 5.0)]);
    page.set(") holds", at + 5.0, 100.0, 10.0, false);
    let texts: Vec<String> = page.read().into_iter().map(|span| span.text).collect();
    assert_eq!(texts, ["where ", "f(x)", " holds"]);
}

#[test]
fn commas_of_a_math_font_between_numbers_are_part_of_the_text() {
    let mut page = Page::default();
    page.set("0", 100.0, 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[(',', 105.0, 107.8)]);
    page.set("1", 109.5, 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[(',', 114.5, 117.3)]);
    page.set("1", 119.0, 100.0, 10.0, false);
    let read = page.read();
    assert!(read.iter().all(|span| span.tex.is_none() && !span.math));
}

#[test]
fn a_set_of_pairs_of_numbers_is_a_formula() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('{', 100.0, 105.0)]);
    let mut at = 105.0;
    for pair in ["(0", "0)", "(1", "0)"] {
        at = page.set(pair, at, 100.0, 10.0, false);
        if pair != "0)" || at < 140.0 {
            page.signs(100.0, 10.0, &[(',', at, at + 2.8)]);
            at += 4.5;
        }
    }
    page.signs(100.0, 10.0, &[('}', at, at + 5.0)]);
    assert_eq!(page.formulas(), ["\\{(0,0),(1,0)\\}"]);
}

#[test]
fn the_genitive_after_a_formula_stays_in_the_text() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.0)]);
    page.set("\u{2019}s end", 105.0, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["x"]);
}

#[test]
fn the_name_of_a_function_without_an_argument_is_a_word() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.0)]);
    page.set("log, and", 107.5, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["x"]);
}

#[test]
fn a_row_of_code_with_a_sign_of_a_math_font_is_no_formula() {
    let mut page = Page::default();
    let code = |span: &mut TextSpanOut| span.monospace = true;
    let at = page.set("if (a ", 100.0, 100.0, 10.0, false);
    page.style(code);
    page.signs(100.0, 10.0, &[('<', at, at + 7.8)]);
    page.set("b)", at + 12.0, 100.0, 10.0, false);
    page.style(code);
    let read = page.read();
    assert!(read.iter().all(|span| span.tex.is_none() && !span.math));
}

#[test]
fn a_function_and_the_bracket_set_off_from_it_stay_together() {
    let read = |first: char| {
        let mut page = Page::default();
        page.signs(
            100.0,
            10.0,
            &[
                (first, 100.0, 105.0),
                ('(', 108.0, 111.9),
                ('x', 111.9, 116.9),
                (')', 116.9, 120.8),
            ],
        );
        page.formulas()
    };
    assert_eq!(read('f'), ["f(x)"]);
    assert_eq!(read('2'), ["2~(x)"]);
}

#[test]
fn a_colon_followed_by_a_space_ends_a_formula() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('x', 100.0, 105.0),
            (':', 105.0, 107.8),
            ('y', 109.8, 114.8),
        ],
    );
    assert_eq!(page.formulas(), ["x:", "y"]);
}

#[test]
fn an_article_before_a_signed_number_is_a_word_and_a_factor_is_not() {
    let read = |letter: &str, sign: char| {
        let mut page = Page::default();
        let at = page.set("with", 100.0, 100.0, 10.0, false);
        let at = page.set(letter, at + 2.5, 100.0, 10.0, false);
        let row = [(sign, at + 2.3, at + 8.0), ('y', at + 10.2, at + 15.2)];
        page.signs(100.0, 10.0, &row);
        page.formulas()
    };
    assert_eq!(read("a", '\u{2212}'), ["-y"]);
    assert_eq!(read("K", '\u{22C5}'), ["\\mathrm{K}\\cdot y"]);
}

#[test]
fn the_plural_of_a_name_in_brackets_stays_in_the_text() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('\u{27E8}', 100.0, 103.9),
            ('x', 103.9, 108.9),
            ('\u{27E9}', 108.9, 112.8),
        ],
    );
    page.set("s", 112.8, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["\\langle x\\rangle"]);
}

#[test]
fn short_italic_words_are_products_beside_numbers_and_operators() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.0), ('=', 107.8, 115.6)]);
    let at = page.set("2", 118.4, 100.0, 10.0, false);
    let at = page.italic("aq", at, 100.0, 10.0);
    page.signs(100.0, 10.0, &[('+', at + 2.2, at + 10.0)]);
    page.italic("ap", at + 12.2, 100.0, 10.0);
    assert_eq!(page.formulas(), ["x=2aq+ap"]);
}

#[test]
fn two_italic_letters_are_a_product_and_three_are_a_name() {
    let read = |word: &str| {
        let mut page = Page::default();
        page.signs(100.0, 10.0, &[('x', 100.0, 105.0), ('=', 107.8, 115.6)]);
        page.italic(word, 118.4, 100.0, 10.0);
        page.formulas()
    };
    assert_eq!(read("dy"), ["x=dy"]);
    assert_eq!(read("RTT"), ["x=\\mathit{RTT}"]);
}

#[test]
fn a_name_drawn_as_one_glyph_reads_like_one_drawn_letter_by_letter() {
    let mut page = Page::default();
    page.whole("arg", 100.0, 115.0, 100.0, 10.0);
    page.whole("max", 116.7, 136.0, 100.0, 10.0);
    page.signs(92.0, 7.0, &[('x', 124.6, 128.1)]);
    page.signs(100.0, 10.0, &[('f', 140.0, 145.0)]);
    assert_eq!(page.formulas(), ["\\arg\\max_{x}f"]);
}

const BULLET: (char, f64, f64) = ('\u{2022}', 90.0, 95.0);

#[test]
fn an_abbreviation_or_the_letter_of_a_figure_in_italics_is_no_formula() {
    let mut page = Page::default();
    page.signs(140.0, 10.0, &[BULLET]);
    let x = page.set("datasets, ", 100.0, 100.0, 10.0, false);
    let x = page.italic("e.g.", x, 100.0, 10.0);
    page.set(", some words", x, 100.0, 10.0, false);
    let x = page.set("see Fig. 1(", 100.0, 80.0, 10.0, false);
    let x = page.italic("a", x, 80.0, 10.0);
    page.set(") for more", x, 80.0, 10.0, false);
    assert!(page.formulas().is_empty());
}

#[test]
fn greek_words_are_text_and_loose_greek_letters_are_mathematics() {
    let mut page = Page::default();
    page.signs(140.0, 10.0, &[BULLET]);
    page.set("\u{3BA}\u{3B1}\u{3B9} \u{3B7}", 100.0, 100.0, 10.0, false);
    assert!(page.formulas().is_empty());

    let mut page = Page::default();
    page.signs(400.0, 10.0, &[BULLET]);
    for (row, letter) in "\u{3B1}\u{3B2}\u{3B3}\u{3B4}\u{3B8}\u{3BB}"
        .chars()
        .enumerate()
    {
        let y = 300.0 - 20.0 * row as f64;
        page.set(&letter.to_string(), 100.0, y, 10.0, false);
    }
    page.set(
        "\u{3BB}\u{3CC}\u{3B3}\u{3BF}\u{3C2}",
        100.0,
        100.0,
        10.0,
        false,
    );
    let read = [
        "\\alpha", "\\beta", "\\gamma", "\\delta", "\\theta", "\\lambda",
    ];
    assert_eq!(page.formulas(), read);

    let mut page = Page::default();
    page.signs(140.0, 10.0, &[BULLET]);
    page.set("\u{3B1}\u{3B2}\u{3B3}", 100.0, 100.0, 10.0, false);
    page.glyphs
        .iter_mut()
        .for_each(|glyph| glyph.from_symbol = true);
    assert_eq!(page.formulas(), ["\\alpha\\beta\\gamma"]);
}

#[test]
fn a_lone_greek_capital_of_a_text_font_is_mathematics() {
    for letter in ['\u{2206}', '\u{0394}'] {
        let mut page = Page::default();
        page.signs(140.0, 10.0, &[BULLET]);
        let x = page.set("the image of ", 100.0, 100.0, 10.0, false);
        let x = page.set(&letter.to_string(), x, 100.0, 10.0, false);
        page.set(" is one", x, 100.0, 10.0, false);
        assert_eq!(page.formulas(), ["\\Delta"], "{letter:?}");
    }
}
