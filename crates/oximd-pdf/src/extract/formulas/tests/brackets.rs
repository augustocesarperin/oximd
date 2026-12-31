use super::*;

#[test]
fn rows_after_a_tall_left_brace_read_as_cases() {
    let mut page = Page::default();
    let brace = TallShape {
        top: 40,
        bottom: -2960,
        sign: TallSign::Delimiter('{'),
    };
    page.tall('{', (95.0, 100.0), 117.6, brace);
    page.set("1", 105.0, 106.0, 10.0, false);
    page.place(
        "x>0",
        &[
            ('x', 125.0, 130.0),
            ('>', 131.0, 136.0),
            ('0', 137.0, 142.0),
        ],
        106.0,
        10.0,
        true,
    );
    page.set("0", 105.0, 94.0, 10.0, false);
    page.place(
        "x\u{2264}0",
        &[
            ('x', 125.0, 130.0),
            ('\u{2264}', 131.0, 136.0),
            ('0', 137.0, 142.0),
        ],
        94.0,
        10.0,
        true,
    );
    assert_eq!(
        page.formulas(),
        ["\\begin{cases}1 & x>0 \\\\ 0 & x\\leq0\\end{cases}"]
    );
}

#[test]
fn tall_braces_set_on_a_baseline_of_their_own_stay_the_formulas() {
    let mut page = Page::default();
    let brace = |sign| TallShape {
        top: 40,
        bottom: -2000,
        sign: TallSign::Delimiter(sign),
    };
    page.tall('{', (95.0, 100.0), 108.0, brace('{'));
    let row = [
        ('x', 102.0, 107.0),
        (':', 108.0, 111.0),
        ('x', 113.0, 118.0),
        ('>', 120.0, 125.0),
        ('0', 127.0, 132.0),
    ];
    page.place("x:x>0", &row, 100.0, 10.0, true);
    page.tall('}', (134.0, 139.0), 108.0, brace('}'));
    let formulas = page.formulas();
    let holds = |brace: &str| formulas.iter().any(|tex| tex.contains(brace));
    assert!(holds("\\{") && holds("\\}"), "{formulas:?}");
}

#[test]
fn braces_of_a_math_font_keep_the_words_they_enclose_in_the_formula() {
    let mut page = Page::default();
    let at = page.set("{u|u\u{2264}1", 60.0, 100.0, 10.0, true);
    let at = page.set(" on ", at, 100.0, 10.0, false);
    page.set("\u{0393}}", at, 100.0, 10.0, true);
    let formulas = page.formulas();
    let holds = |brace: &str| formulas.iter().any(|tex| tex.contains(brace));
    assert!(holds("\\{") && holds("\\}"), "{formulas:?}");
}

#[test]
fn a_comma_between_brackets_does_not_end_a_formula() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('f', 100.0, 105.0),
            ('(', 105.0, 108.9),
            ('x', 108.9, 114.0),
            (',', 114.0, 116.8),
            ('y', 119.5, 124.5),
            (')', 124.5, 128.4),
        ],
    );
    assert_eq!(page.formulas(), ["f(x,y)"]);
}

#[test]
fn a_word_right_before_a_tall_bracket_is_the_function_of_it() {
    let mut page = Page::default();
    let bracket = |sign| TallShape {
        top: 40,
        bottom: -1160,
        sign: TallSign::Delimiter(sign),
    };
    page.set("the", 70.0, 100.0, 10.0, false);
    page.set("Var", 89.0, 100.0, 10.0, false);
    page.tall('(', (105.7, 110.0), 108.0, bracket('('));
    page.signs(100.0, 10.0, &[('x', 110.0, 115.0)]);
    page.tall(')', (115.0, 119.3), 108.0, bracket(')'));
    assert_eq!(page.formulas(), ["\\mathrm{Var}\\big(x\\big)"]);
}

#[test]
fn what_stands_after_all_the_rows_of_a_brace_is_not_one_of_them() {
    let mut page = Page::default();
    let brace = TallShape {
        top: 40,
        bottom: -2960,
        sign: TallSign::Delimiter('{'),
    };
    page.tall('{', (95.0, 100.0), 117.6, brace);
    for (letter, y) in [('a', 108.0), ('b', 94.0)] {
        let row = [
            (letter, 102.0, 107.0),
            ('=', 110.0, 117.8),
            ('0', 121.0, 126.0),
        ];
        page.signs(y, 10.0, &row);
    }
    page.signs(101.0, 10.0, &[(',', 127.0, 129.8), ('x', 140.0, 145.0)]);
    assert_eq!(
        page.formulas(),
        ["\\begin{cases}a=0 \\\\ b=0\\end{cases},\\quad x"]
    );
}

#[test]
fn a_fraction_beside_the_tall_brace_that_opens_its_row_is_still_read() {
    let mut page = Page::default();
    let brace = TallShape {
        top: 0,
        bottom: -3590,
        sign: TallSign::Delimiter('{'),
    };
    page.tall('{', (159.1, 168.0), 195.9, brace);
    page.signs(189.3, 10.0, &[('d', 171.0, 176.2)]);
    page.signs(175.6, 10.0, &[('d', 169.2, 174.4), ('t', 174.4, 178.0)]);
    page.bar(169.2, 178.1, 184.9);
    page.signs(182.4, 10.0, &[('u', 179.2, 184.9)]);
    page.signs(182.4, 10.0, &[('=', 187.6, 195.4), ('0', 198.2, 203.2)]);
    page.signs(163.2, 10.0, &[('u', 169.2, 174.9)]);
    page.signs(163.2, 10.0, &[('=', 177.7, 185.5), ('0', 188.3, 193.3)]);
    assert_eq!(
        page.formulas(),
        ["\\begin{cases}\\frac{d}{dt}u=0 \\\\ u=0\\end{cases}"]
    );
}

#[test]
fn a_bracket_raised_to_a_capital_belongs_to_the_formula() {
    let mut page = Page::default();
    page.place("(", &[('(', 100.0, 103.9)], 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[('\u{B7}', 103.9, 106.7)]);
    page.place(")", &[(')', 106.7, 110.6)], 100.0, 10.0, false);
    page.place("H", &[('H', 110.6, 115.6)], 103.6, 7.0, false);
    assert_eq!(page.formulas(), ["(\\cdot)^{\\mathrm{H}}"]);
}

#[test]
fn the_pieces_of_a_brace_give_its_height_whether_they_hang_or_sit() {
    let piece = |part, bottom| TallShape {
        top: 0,
        bottom,
        sign: TallSign::Piece('{', part),
    };
    for places in [
        [130.0, 121.0, 103.0],
        [124.0, 112.0, 94.0],
        [119.0, 116.0, 98.0],
    ] {
        let mut page = Page::default();
        let parts = [PiecePart::Top, PiecePart::Middle, PiecePart::Bottom];
        for (part, y) in parts.into_iter().zip(places) {
            page.tall('{', (95.0, 103.9), y, piece(part, -900));
        }
        page.signs(118.0, 10.0, &[('a', 106.0, 111.0)]);
        page.signs(100.0, 10.0, &[('b', 106.0, 111.0)]);
        assert_eq!(
            page.formulas(),
            ["\\begin{cases}a \\\\ b\\end{cases}"],
            "{places:?}"
        );
    }
}

#[test]
fn a_matrix_keeps_every_row_between_brackets_built_of_pieces_that_sit() {
    let mut page = Page::default();
    for (sign, x) in [('[', 95.0), (']', 112.0)] {
        let piece = |part, top, bottom| TallShape {
            top,
            bottom,
            sign: TallSign::Piece(sign, part),
        };
        let extender = piece(PiecePart::Extender, 635, -12);
        for (y, shape) in [
            (112.0, piece(PiecePart::Top, 600, -22)),
            (106.0, extender),
            (100.0, extender),
            (94.0, extender),
            (88.0, piece(PiecePart::Bottom, 620, 0)),
        ] {
            page.tall(sign, (x, x + 2.4), y, shape);
        }
    }
    for (letter, y) in [('a', 110.0), ('b', 98.0), ('c', 86.0)] {
        page.signs(y + 2.0, 10.0, &[(letter, 102.0, 107.0)]);
    }
    assert_eq!(
        page.formulas(),
        ["\\begin{bmatrix}a \\\\ b \\\\ c\\end{bmatrix}"]
    );
}

#[test]
fn a_bracket_of_code_between_two_signs_of_a_formula_is_not_lost() {
    let mut page = Page::default();
    page.set("(1", 100.0, 100.0, 10.0, false);
    page.signs(
        100.0,
        10.0,
        &[('\u{2212}', 112.2, 120.0), ('\u{3B1}', 122.2, 128.6)],
    );
    page.set(")", 128.6, 100.0, 10.0, false);
    page.style(|span| span.monospace = true);
    page.signs(
        100.0,
        10.0,
        &[('\u{22C5}', 135.8, 138.6), ('k', 140.8, 146.0)],
    );
    let texts: Vec<String> = page.read().into_iter().map(|span| span.text).collect();
    assert_eq!(texts, ["(1 \u{2212} \u{3B1}", ")", "\u{22C5} k"]);
}

#[test]
fn a_tall_bracket_off_the_axis_stands_on_the_row_of_what_it_holds() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('y', 80.0, 85.0), ('=', 87.8, 95.6)]);
    page.tall('(', (98.4, 103.0), 111.0, delimiter('(', -1160));
    page.signs(100.0, 10.0, &[('x', 103.0, 108.0)]);
    page.tall(')', (108.0, 112.6), 111.0, delimiter(')', -1160));
    assert_eq!(page.formulas(), ["y=\\big(x\\big)"]);
}

#[test]
fn a_condition_in_brackets_after_a_letter_keeps_its_distance() {
    let mut page = Page::default();
    page.signs(
        100.0,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('(', 107.6, 111.5),
            ('0', 111.5, 116.5),
            ('<', 119.3, 127.1),
            ('a', 129.9, 134.9),
            (')', 134.9, 138.8),
        ],
    );
    assert_eq!(page.formulas(), ["a~(0<a)"]);
}

#[test]
fn the_text_beside_the_rows_of_a_brace_is_not_one_of_them() {
    let mut page = Page::default();
    page.tall('{', (95.0, 100.0), 117.6, delimiter('{', -2960));
    for (y, value, sign) in [(107.2, "1", '>'), (92.8, "0", '\u{2264}')] {
        page.set(value, 105.0, y, 10.0, false);
        page.signs(
            y,
            10.0,
            &[
                ('x', 125.0, 130.0),
                (sign, 131.0, 136.0),
                ('0', 137.0, 142.0),
            ],
        );
    }
    page.set("other words", 165.0, 104.0, 10.0, false);
    page.set("of the text", 165.0, 92.0, 10.0, false);
    assert_eq!(
        page.formulas(),
        ["\\begin{cases}1 & x>0 \\\\ 0 & x\\leq0\\end{cases}"]
    );
}

fn sum_of_two(page: &mut Page) {
    sum_of_two_at(page, 100.0);
}

fn sum_of_two_at(page: &mut Page, x: f64) {
    let row = [('x', 0.0, 5.7), ('+', 7.9, 15.7), ('y', 17.9, 23.0)];
    page.signs(100.0, 10.0, &row.map(|(ch, x0, x1)| (ch, x + x0, x + x1)));
}

#[test]
fn a_brace_lying_under_or_over_a_group_holds_it_and_its_label() {
    const DOWN: char = '\u{23DE}';
    const UP: char = '\u{23DF}';
    let tips = |[first, second, third, fourth]: [char; 4]| {
        [
            (first, 100.0, 104.5),
            (second, 107.0, 111.5),
            (third, 111.5, 116.0),
            (fourth, 118.5, 123.0),
        ]
    };
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('a', 84.0, 89.0), ('=', 91.8, 99.0)]);
    sum_of_two(&mut page);
    page.signs(93.6, 10.0, &tips([UP, DOWN, DOWN, UP]));
    page.bar(104.5, 107.0, 94.2);
    page.bar(116.0, 118.5, 94.2);
    page.signs(84.0, 7.0, &[('n', 109.4, 113.6)]);
    assert_eq!(page.formulas(), ["a=\\underbrace{x+y}_{n}"]);

    let mut page = Page::default();
    sum_of_two(&mut page);
    page.signs(111.0, 10.0, &tips([DOWN, UP, UP, DOWN]));
    page.set("two", 106.3, 115.4, 7.0, false);
    assert_eq!(page.formulas(), ["\\overbrace{x+y}^{\\mathrm{two}}"]);
}

#[test]
fn a_row_that_opens_with_a_star_or_a_bracket_is_kept_apart_from_the_end_of_the_last() {
    let mut page = Page::default();
    page.tall('(', (95.0, 100.0), 117.6, delimiter('(', -2960));
    page.signs(107.2, 10.0, &[('x', 102.0, 107.0)]);
    page.signs(92.8, 10.0, &[('\u{2217}', 102.0, 107.0)]);
    page.tall(')', (109.0, 114.0), 117.6, delimiter(')', -2960));
    assert_eq!(
        page.formulas(),
        ["\\begin{pmatrix}x \\\\ {}*\\end{pmatrix}"]
    );
}

#[test]
fn a_bracket_drawn_a_little_off_the_axis_stands_on_the_row_of_its_letters() {
    let mut page = Page::default();
    page.tall('[', (147.0, 151.2), 109.3, delimiter('[', -1760));
    page.signs(
        100.0,
        10.0,
        &[
            ('=', 137.0, 144.0),
            ('W', 151.4, 160.0),
            (',', 163.5, 165.5),
            ('V', 167.0, 175.0),
        ],
    );
    page.signs(98.6, 7.0, &[('y', 160.0, 163.1), ('u', 175.0, 178.5)]);
    page.tall(']', (179.0, 183.2), 109.3, delimiter(']', -1760));
    assert_eq!(page.formulas(), ["=\\Big[W_{y},V_{u}\\Big]"]);
}

#[test]
fn a_brace_close_under_a_fraction_is_no_part_of_it() {
    let mut page = Page::default();
    let row = [
        ('x', 84.0, 89.0),
        ('=', 91.8, 99.0),
        ('1', 100.0, 105.0),
        ('\u{2212}', 107.2, 115.0),
    ];
    page.signs(100.0, 10.0, &row);
    page.signs(106.8, 10.0, &[('c', 118.7, 123.0)]);
    page.signs(93.2, 10.0, &[('A', 117.2, 124.7)]);
    page.bar(117.2, 124.7, 102.5);
    let tips = [
        ('\u{23DF}', 100.0, 104.5),
        ('\u{23DE}', 107.8, 112.3),
        ('\u{23DE}', 112.3, 116.8),
        ('\u{23DF}', 120.2, 124.7),
    ];
    page.signs(89.0, 10.0, &tips);
    page.signs(80.0, 7.0, &[('n', 110.2, 114.4)]);
    assert_eq!(page.formulas(), ["x=\\underbrace{1-\\frac{c}{A}}_{n}"]);
}

#[test]
fn a_power_of_tall_brackets_stays_over_the_brace_that_holds_them() {
    let mut page = Page::default();
    page.tall('(', (100.0, 106.0), 111.1, delimiter('(', -1760));
    sum_of_two_at(&mut page, 106.0);
    page.tall(')', (129.0, 135.0), 111.1, delimiter(')', -1760));
    page.signs(109.1, 7.0, &[('n', 135.0, 139.5)]);
    let tips = [
        ('\u{23DF}', 100.0, 104.5),
        ('\u{23DE}', 115.2, 119.7),
        ('\u{23DE}', 119.7, 124.2),
        ('\u{23DF}', 135.0, 139.5),
    ];
    page.signs(89.0, 10.0, &tips);
    page.signs(80.0, 7.0, &[('k', 117.6, 121.8)]);
    assert_eq!(page.formulas(), ["\\underbrace{\\Big(x+y\\Big)^{n}}_{k}"]);
}

#[test]
fn the_leaders_of_a_brace_drawn_as_glyphs_belong_to_it() {
    let mut page = Page::default();
    sum_of_two(&mut page);
    page.signs(
        93.6,
        10.0,
        &[
            ('\u{23DF}', 100.0, 104.5),
            ('\u{23AF}', 104.5, 107.0),
            ('\u{23DE}', 107.0, 111.5),
            ('\u{23DE}', 111.5, 116.0),
            ('\u{23AF}', 116.0, 118.5),
            ('\u{23DF}', 118.5, 123.0),
        ],
    );
    page.signs(84.0, 7.0, &[('n', 109.4, 113.6)]);
    assert_eq!(page.formulas(), ["\\underbrace{x+y}_{n}"]);
}

#[test]
fn a_long_exponent_in_one_row_of_a_brace_leaves_the_other_row_in_it() {
    let mut page = Page::default();
    let brace = TallShape {
        top: 40,
        bottom: -2440,
        sign: TallSign::Delimiter('{'),
    };
    page.tall('{', (95.0, 102.5), 114.9, brace);
    page.signs(106.0, 10.0, &[('a', 105.5, 110.8), ('b', 152.9, 157.3)]);
    let exponent: Vec<_> = (0..10)
        .map(|at| 110.8 + 4.2 * f64::from(at))
        .map(|x| ('n', x, x + 4.2))
        .collect();
    page.signs(109.6, 7.0, &exponent);
    page.signs(94.5, 10.0, &[('c', 132.5, 139.7), ('d', 147.2, 152.5)]);
    page.signs(98.1, 7.0, &[('m', 139.7, 146.8)]);
    for (sign, y) in [('\u{2265}', 106.0), ('<', 94.5)] {
        let condition = [
            ('a', 180.0, 185.3),
            (sign, 188.0, 195.8),
            ('t', 198.6, 202.2),
        ];
        page.signs(y, 10.0, &condition);
    }
    assert_eq!(
        page.formulas(),
        ["\\begin{cases}a^{nnnnnnnnnn}b & a\\geq t \\\\ c^{m}d & a<t\\end{cases}"]
    );
}
