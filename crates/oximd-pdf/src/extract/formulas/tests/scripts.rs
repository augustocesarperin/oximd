use super::*;

#[test]
fn a_script_goes_on_past_its_first_glyph() {
    let mut page = Page::default();
    page.place("i", &[('i', 100.0, 103.5)], 100.0, 10.0, true);
    page.place(
        "max",
        &[
            ('m', 103.5, 108.5),
            ('a', 108.5, 112.0),
            ('x', 112.0, 115.5),
        ],
        97.5,
        7.0,
        false,
    );
    assert_eq!(page.formulas(), ["i_{\\max}"]);
}

#[test]
fn a_word_with_a_mathematical_subscript_belongs_to_the_formula() {
    let mut page = Page::default();
    let end = page.set("Dist", 100.0, 100.0, 10.0, false);
    page.set("H", end, 98.5, 7.0, true);
    let end = page.set("(u,v)", end + 3.5, 100.0, 10.0, true);
    page.set("is", end + 3.5, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["\\mathrm{Dist}_{H}(u,v)"]);
}

#[test]
fn a_sign_set_larger_than_its_line_takes_no_word_of_it_for_a_script() {
    let mut page = Page::default();
    page.set("by a dire", 31.0, 112.0, 10.0, false);
    page.set("ct link", 76.0, 112.0, 10.0, false);
    page.set("is 2.5", 40.0, 100.0, 10.0, false);
    page.place("\u{00D7}", &[('\u{00D7}', 72.0, 74.0)], 102.5, 15.0, true);
    page.set("10", 76.0, 100.0, 10.0, false);
    page.set("8", 86.0, 104.0, 7.0, false);
    page.set("meters", 92.0, 100.0, 10.0, false);
    let formulas = page.formulas();
    assert!(
        formulas
            .iter()
            .all(|tex| !tex.contains("link") && !tex.contains("meters")),
        "{formulas:?}"
    );
}

#[test]
fn an_exponent_of_the_line_below_is_no_label_of_the_relation_above() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('=', 108.0, 115.8),
            ('b', 119.0, 124.0),
        ],
    );
    page.signs(88.0, 10.0, &[('x', 104.0, 109.0)]);
    page.signs(92.0, 7.0, &[('2', 110.1, 113.6)]);
    assert_eq!(page.formulas(), ["a=b", "x^{2}"]);
}

#[test]
fn an_index_as_large_as_its_letter_is_told_by_its_place() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('x', 100.0, 105.0),
            ('+', 112.0, 119.0),
            ('y', 122.0, 127.0),
        ],
    );
    page.signs(104.0, 5.0, &[('k', 105.0, 108.0)]);
    page.signs(105.4, 5.0, &[('j', 108.1, 110.0)]);
    assert_eq!(page.formulas(), ["x^{k^{j}}+y"]);
}

#[test]
fn scripts_set_one_after_the_other_keep_their_order() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('T', 100.0, 106.0)]);
    page.signs(104.0, 7.0, &[('a', 106.2, 109.7)]);
    page.signs(97.5, 7.0, &[('b', 110.0, 113.5)]);
    assert_eq!(page.formulas(), ["T^{a}{}_{b}"]);
}

#[test]
fn a_script_goes_on_after_the_long_scripts_of_its_own_letter() {
    let mut page = Page::default();
    page.signs(100.0, 10.9, &[('\u{2016}', 100.0, 105.0)]);
    page.signs(93.0, 8.0, &[('C', 105.0, 110.6)]);
    let mut at = 110.8;
    for sign in "2+b,1+c".chars() {
        page.signs(96.5, 6.0, &[(sign, at, at + 4.2)]);
        at += 4.2;
    }
    page.signs(
        93.0,
        8.0,
        &[
            ('(', at + 1.0, at + 4.0),
            ('T', at + 4.0, at + 9.0),
            (')', at + 9.0, at + 12.0),
        ],
    );
    assert_eq!(page.formulas(), ["\\|_{C^{2+b,1+c}(T)}"]);
}

#[test]
fn a_unit_raised_to_a_power_is_a_word_with_an_exponent() {
    let mut page = Page::default();
    page.set("day", 100.0, 100.0, 10.0, false);
    page.signs(103.6, 7.0, &[('\u{2212}', 115.0, 121.0)]);
    page.place("1", &[('1', 121.0, 124.5)], 103.6, 7.0, false);
    assert_eq!(page.formulas(), ["\\mathrm{day}^{-1}"]);
}

#[test]
fn a_word_with_an_italic_index_is_what_a_sign_acts_on() {
    let mut page = Page::default();
    let italic = |span: &mut TextSpanOut| span.italic = true;
    page.set("the group", 40.0, 100.0, 10.0, false);
    page.style(italic);
    page.set("BS", 88.0, 100.0, 10.0, false);
    page.style(italic);
    page.set("n", 98.5, 98.3, 7.0, false);
    page.style(italic);
    page.signs(100.0, 10.0, &[('\\', 102.5, 107.5), ('G', 107.5, 115.0)]);
    assert_eq!(page.formulas(), ["\\mathit{BS}_{n}\\setminus G"]);
}

#[test]
fn a_bracket_set_larger_than_the_exponent_it_stands_in_stays_there() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('e', 100.0, 104.7)]);
    page.set("Sim", 104.7, 104.3, 7.0, false);
    page.place("(", &[('(', 115.2, 119.1)], 103.5, 10.0, false);
    page.signs(104.3, 7.0, &[('H', 119.1, 126.0)]);
    page.place(")", &[(')', 126.0, 129.9)], 103.5, 10.0, false);
    page.signs(104.3, 7.0, &[('/', 129.9, 134.0), ('t', 134.0, 137.6)]);
    page.signs(100.0, 10.0, &[('+', 139.8, 147.6), ('b', 149.8, 154.8)]);
    assert_eq!(page.formulas(), ["e^{\\mathrm{Sim}(H)/t}+b"]);
}

#[test]
fn a_raised_number_after_the_stop_of_a_sentence_is_a_note() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('D', 100.0, 107.0)]);
    page.place(".", &[('.', 107.0, 109.8)], 100.0, 10.0, false);
    page.set("3", 110.2, 103.7, 7.0, false);
    let read: Vec<(String, bool)> = page
        .read()
        .into_iter()
        .map(|span| (span.text, span.tex.is_some()))
        .collect();
    assert_eq!(
        read,
        [("D.", true), ("3", false)].map(|(text, tex)| (text.to_string(), tex))
    );
}

#[test]
fn a_raised_number_that_opens_a_note_below_is_its_mark() {
    let read = |note: &str| {
        let mut page = Page::default();
        let at = page.italic("n", 100.0, 100.0, 10.0);
        page.set("2", at, 103.7, 7.0, false);
        page.set("in the text of this page", 114.0, 100.0, 10.0, false);
        page.signs(150.0, 10.0, &[('x', 100.0, 105.0)]);
        page.set("2", 100.0, 40.0, 6.0, false);
        page.set(note, 104.0, 38.0, 8.0, false);
        page.formulas()
    };
    assert_eq!(read("a note"), ["x"]);
}

#[test]
fn a_word_with_a_hyphen_stays_whole_as_an_index() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('L', 100.0, 106.8)]);
    page.set("cross-entropy", 106.8, 98.5, 7.0, false);
    assert_eq!(page.formulas(), ["L_{\\text{cross-entropy}}"]);
}

#[test]
fn an_italic_name_with_a_number_below_it_is_a_variable() {
    let read = |y: f64| {
        let mut page = Page::default();
        let at = page.italic("query", 100.0, 100.0, 10.0);
        page.set("1", at, y, 7.0, false);
        page.signs(150.0, 10.0, &[('x', 100.0, 105.0)]);
        page.formulas()
    };
    assert_eq!(read(98.5), ["\\mathit{query}_{1}", "x"]);
    assert_eq!(read(103.7), ["x"]);
}

#[test]
fn a_note_sign_raised_after_a_word_is_no_exponent() {
    let word = |name: &str| {
        let mut page = Page::default();
        let end = page.set(name, 100.0, 100.0, 10.0, false);
        (page, end)
    };
    let (mut page, x) = word("Foo");
    page.style(|span| span.bold = true);
    page.signs(103.6, 7.0, &[('\u{22C6}', x, x + 3.5)]);
    assert!(page.formulas().is_empty());

    let (mut page, x) = word("day");
    page.signs(
        103.6,
        7.0,
        &[('\u{2212}', x, x + 5.5), ('1', x + 5.5, x + 9.0)],
    );
    assert_eq!(page.formulas(), ["\\mathrm{day}^{-1}"]);
}

#[test]
fn an_integral_after_a_long_exponent_keeps_its_size() {
    let mut page = Page::default();
    page.signs(100.0, 12.0, &[('e', 40.0, 45.5)]);
    for step in 0..8 {
        let x = 45.5 + 4.5 * f64::from(step);
        page.signs(105.0, 8.0, &[('a', x, x + 4.5)]);
    }
    page.signs(109.3, 6.0, &[('c', 82.8, 86.2)]);
    page.signs(101.5, 6.0, &[('8', 82.7, 86.3)]);
    page.bar(82.7, 86.3, 107.0);
    page.signs(105.0, 8.0, &[('b', 87.5, 91.5)]);
    let shape = TallShape {
        top: 0,
        bottom: -2222,
        sign: TallSign::Operator('\u{222B}'),
    };
    page.tall('\u{222B}', (94.0, 105.0), 114.1, shape);
    page.signs(89.5, 8.0, &[('0', 99.0, 103.2)]);
    page.signs(112.0, 8.0, &[('1', 105.0, 109.2)]);
    page.signs(108.0, 12.0, &[('f', 112.0, 118.0)]);
    page.signs(91.8, 12.0, &[('g', 112.0, 118.0)]);
    page.bar(111.5, 118.5, 103.0);
    assert_eq!(
        page.formulas(),
        ["e^{aaaaaaaa\\frac{c}{8}b}\\int_{0}^{1}\\frac{f}{g}"]
    );
}
