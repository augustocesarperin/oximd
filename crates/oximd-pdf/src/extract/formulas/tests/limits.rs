use super::*;

#[test]
fn the_limits_set_under_and_over_a_large_operator_belong_to_it() {
    let mut page = Page::default();
    let sum = TallShape {
        top: 0,
        bottom: -1400,
        sign: TallSign::Operator('\u{2211}'),
    };
    page.tall('\u{2211}', (100.0, 114.4), 109.5, sum);
    page.place(
        "i=1",
        &[
            ('i', 103.0, 105.5),
            ('=', 105.5, 110.0),
            ('1', 110.0, 113.5),
        ],
        89.0,
        7.0,
        true,
    );
    page.place("n", &[('n', 105.45, 108.95)], 111.0, 7.0, true);
    page.set("x", 116.0, 100.0, 10.0, true);
    assert_eq!(page.formulas(), ["\\sum_{i=1}^{n}x"]);
}

const SUM: TallShape = TallShape {
    top: 0,
    bottom: -1400,
    sign: TallSign::Operator('\u{2211}'),
};

#[test]
fn an_arrow_drawn_in_many_pieces_stretches_under_its_label() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('\u{2212}', 108.0, 115.8),
            ('\u{2212}', 112.0, 119.8),
            ('\u{2192}', 116.0, 126.0),
            ('b', 129.0, 134.0),
        ],
    );
    page.signs(107.4, 7.0, &[('f', 115.3, 118.7)]);
    assert_eq!(page.formulas(), ["a\\xrightarrow{f}b"]);
}

#[test]
fn a_label_belongs_to_the_word_or_to_the_words_it_is_centred_under() {
    let labelled = |x: f64| {
        let mut page = Page::default();
        page.set("arg", 100.0, 100.0, 10.0, false);
        page.set("max", 116.7, 100.0, 10.0, false);
        page.signs(92.0, 7.0, &[('x', x, x + 3.5)]);
        page.signs(100.0, 10.0, &[('f', 134.0, 139.0)]);
        page.formulas()
    };
    assert_eq!(labelled(122.4), ["\\arg\\max_{x}f"]);
    assert_eq!(labelled(114.1), ["\\underset{x}{\\arg\\max}f"]);
}

#[test]
fn each_sum_takes_the_rows_set_under_it() {
    let mut page = Page::default();
    page.tall('\u{2211}', (100.0, 114.4), 109.5, SUM);
    page.tall('\u{2211}', (117.0, 131.4), 109.5, SUM);
    page.signs(89.0, 7.0, &[('i', 106.2, 108.2), ('k', 122.5, 125.9)]);
    page.signs(82.0, 7.0, &[('j', 106.0, 108.4)]);
    page.signs(100.0, 10.0, &[('x', 134.0, 139.0)]);
    assert_eq!(page.formulas(), ["\\sum_{\\substack{i\\\\j}}\\sum_{k}x"]);
}

#[test]
fn a_small_sign_centred_over_a_relation_or_a_letter_stands_on_it() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('=', 108.0, 115.8),
            ('g', 119.0, 124.0),
        ],
    );
    page.signs(105.9, 7.0, &[('!', 110.9, 112.9)]);
    page.signs(106.0, 7.0, &[('\u{2218}', 119.75, 123.25)]);
    assert_eq!(page.formulas(), ["a\\overset{!}{=}\\overset{\\circ}{g}"]);
}

#[test]
fn an_operator_hung_from_the_row_it_opens_takes_its_limit() {
    let mut page = Page::default();
    page.signs(109.5, 10.0, &[('\u{2211}', 100.0, 114.4)]);
    page.signs(89.0, 7.0, &[('i', 106.2, 108.2)]);
    page.signs(100.0, 10.0, &[('x', 116.0, 121.0)]);
    assert_eq!(page.formulas(), ["\\sum_{i}x"]);
}

#[test]
fn a_limit_over_an_arrow_is_a_direct_limit() {
    let mut page = Page::default();
    page.set("lim", 100.0, 100.0, 10.0, false);
    page.signs(
        94.9,
        10.0,
        &[('\u{2212}', 100.0, 107.8), ('\u{2192}', 105.0, 115.0)],
    );
    page.signs(100.0, 10.0, &[('H', 116.7, 124.7)]);
    assert_eq!(page.formulas(), ["\\varinjlim H"]);
}

#[test]
fn a_label_stands_on_one_side_of_its_sign() {
    let mut page = Page::default();
    page.set("max", 100.0, 100.0, 10.0, false);
    page.set("enc", 102.25, 96.9, 7.0, true);
    page.signs(100.0, 7.0, &[('\u{02C6}', 104.0, 107.0)]);
    let texts = page.texts().concat();
    assert_eq!(texts.matches('n').count(), 1, "{texts}");
}

fn sum_with_its_limits(page: &mut Page, y: f64) {
    page.tall('\u{2211}', (100.0, 114.4), y + 9.5, SUM);
    page.signs(
        y - 11.0,
        7.0,
        &[
            ('i', 103.0, 105.5),
            ('=', 105.5, 110.0),
            ('1', 110.0, 113.5),
        ],
    );
    page.signs(y + 11.0, 7.0, &[('n', 105.45, 108.95)]);
    page.signs(y, 10.0, &[('x', 116.0, 121.0)]);
}

#[test]
fn the_limits_of_a_sum_stay_with_it_under_a_root_and_over_a_bar() {
    let radical = TallShape {
        top: 40,
        bottom: -2960,
        sign: TallSign::Radical,
    };
    let mut page = Page::default();
    page.tall('\u{221A}', (90.0, 100.0), 117.4, radical);
    page.bar(100.0, 121.0, 117.6);
    sum_with_its_limits(&mut page, 100.0);
    assert_eq!(page.formulas(), ["\\sqrt{\\sum_{i=1}^{n}x}"]);

    let mut page = Page::default();
    sum_with_its_limits(&mut page, 120.0);
    page.bar(100.0, 121.0, 106.5);
    page.signs(95.0, 10.0, &[('m', 106.0, 115.0)]);
    assert_eq!(page.formulas(), ["\\frac{\\sum_{i=1}^{n}x}{m}"]);
}

#[test]
fn a_fraction_in_the_limit_of_a_sum_stays_in_the_limit() {
    let mut page = Page::default();
    page.tall('\u{2211}', (100.0, 114.4), 109.5, SUM);
    page.signs(89.0, 7.0, &[('i', 106.0, 108.4)]);
    page.signs(111.0, 5.0, &[('2', 105.7, 108.7)]);
    page.signs(117.0, 5.0, &[('n', 105.4, 109.0)]);
    page.bar(105.2, 109.2, 115.7);
    page.signs(100.0, 10.0, &[('x', 116.0, 121.0)]);
    assert_eq!(page.formulas(), ["\\sum_{i}^{\\frac{n}{2}}x"]);
}

#[test]
fn an_arrow_over_two_letters_belongs_to_them() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('A', 100.0, 107.5), ('B', 107.5, 115.1)]);
    page.signs(
        106.8,
        10.0,
        &[('\u{2212}', 100.0, 107.8), ('\u{2192}', 105.1, 115.1)],
    );
    page.signs(100.0, 10.0, &[('=', 118.0, 125.8), ('u', 128.6, 134.3)]);
    assert_eq!(page.formulas(), ["\\overrightarrow{AB}=u"]);

    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[('[', 97.2, 100.0), ('h', 100.0, 105.8), (']', 109.4, 112.2)],
    );
    page.signs(98.5, 7.0, &[('t', 105.8, 108.9)]);
    page.signs(
        106.8,
        10.0,
        &[('\u{2212}', 99.4, 105.0), ('\u{2192}', 101.0, 109.4)],
    );
    assert_eq!(page.formulas(), ["[\\overrightarrow{h_{t}}]"]);
}

#[test]
fn tall_brackets_of_a_limit_belong_to_it() {
    let mut page = Page::default();
    page.set("sup", 98.5, 100.0, 10.0, false);
    let limit = [
        ('t', 90.0, 93.0),
        ('\u{2208}', 94.5, 99.5),
        ('0', 106.2, 110.2),
        (',', 110.2, 112.2),
        ('1', 113.4, 117.4),
    ];
    page.signs(90.0, 7.0, &limit);
    page.tall('[', (101.5, 106.2), 97.3, delimiter('[', -1160));
    page.tall(']', (117.4, 122.1), 97.3, delimiter(']', -1160));
    page.signs(100.0, 10.0, &[('f', 124.0, 129.0)]);
    assert_eq!(page.formulas(), ["\\sup_{t\\in\\big[0,1\\big]}f"]);
}

#[test]
fn a_name_drawn_as_one_glyph_is_not_cut_for_a_label_of_words() {
    let mut page = Page::default();
    page.whole("argmax", 100.0, 130.0, 100.0, 10.0);
    page.set("all", 109.75, 91.5, 7.0, false);
    page.signs(100.0, 10.0, &[('x', 133.0, 138.0)]);
    let formulas = page.formulas();
    assert!(
        !formulas.iter().any(|tex| tex.contains("\\max")),
        "{formulas:?}"
    );
}

fn integral_with_its_limits(page: &mut Page, y: f64, low: char, high: char) {
    let shape = TallShape {
        top: 0,
        bottom: -2222,
        sign: TallSign::Operator('\u{222B}'),
    };
    page.tall('\u{222B}', (100.0, 105.0), y + 13.7, shape);
    page.signs(y - 9.1, 7.0, &[(low, 105.0, 108.6)]);
    page.signs(y + 10.7, 7.0, &[(high, 107.5, 110.4)]);
    page.signs(y, 10.0, &[('f', 112.0, 117.0)]);
}

#[test]
fn the_limits_of_an_integral_are_not_those_of_the_integral_of_the_next_row() {
    let mut page = Page::default();
    integral_with_its_limits(&mut page, 128.7, '0', 't');
    integral_with_its_limits(&mut page, 100.0, 'a', 'b');
    assert_eq!(page.formulas(), ["\\int_{0}^{t}f", "\\int_{a}^{b}f"]);
}

#[test]
fn a_limit_between_two_sums_belongs_to_the_nearer_one() {
    let mut page = Page::default();
    let small = TallShape {
        top: 0,
        bottom: -1000,
        sign: TallSign::Operator('\u{2211}'),
    };
    page.tall('\u{2211}', (100.0, 110.5), 145.0, small);
    page.signs(142.2, 7.0, &[('n', 110.5, 114.7)]);
    page.signs(134.6, 7.0, &[('m', 110.5, 116.6)]);
    page.signs(137.5, 10.0, &[('x', 118.0, 123.7)]);
    page.tall('\u{2211}', (100.6, 115.0), 119.5, SUM);
    page.signs(121.7, 7.0, &[('k', 105.8, 109.8)]);
    page.signs(99.0, 7.0, &[('i', 106.4, 109.2)]);
    page.signs(110.0, 10.0, &[('y', 116.7, 121.6)]);
    assert_eq!(page.formulas(), ["\\sum_{m}^{n}x", "\\sum_{i}^{k}y"]);
}

#[test]
fn an_exponent_of_the_next_row_is_no_second_row_of_a_limit() {
    let mut page = Page::default();
    page.tall('\u{2211}', (100.0, 114.4), 139.5, SUM);
    page.signs(119.0, 7.0, &[('t', 105.7, 108.7)]);
    page.signs(130.0, 10.0, &[('x', 116.0, 121.7)]);
    page.signs(107.6, 7.0, &[('v', 105.4, 109.0)]);
    page.signs(103.6, 10.0, &[('z', 100.4, 105.4), ('w', 111.0, 118.2)]);
    assert_eq!(page.formulas(), ["\\sum_{t}x", "z^{v}w"]);
}

#[test]
fn the_upper_limit_of_the_next_row_is_no_second_row_of_a_limit() {
    let mut page = Page::default();
    sum_with_its_limits(&mut page, 133.0);
    sum_with_its_limits(&mut page, 100.0);
    assert_eq!(page.formulas(), ["\\sum_{i=1}^{n}x", "\\sum_{i=1}^{n}x"]);

    let mut page = Page::default();
    sum_with_its_limits(&mut page, 146.0);
    page.signs(127.4, 7.0, &[('j', 105.8, 108.6)]);
    page.tall('\u{2211}', (100.0, 114.4), 121.0, SUM);
    page.signs(111.5, 10.0, &[('y', 116.0, 121.0)]);
    assert_eq!(
        page.formulas(),
        ["\\sum_{\\substack{i=1\\\\j}}^{n}x", "\\sum y"]
    );
}
