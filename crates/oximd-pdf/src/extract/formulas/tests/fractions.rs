use super::*;

#[test]
fn a_bar_between_two_rows_reads_as_a_fraction() {
    let mut page = Page::default();
    page.set("x", 80.0, 98.5, 10.0, true);
    page.set("=", 88.0, 98.5, 10.0, false);
    page.set("a", 100.0, 105.0, 10.0, true);
    page.set("b", 100.0, 93.0, 10.0, true);
    page.bars.push(Bar {
        x0: 99.0,
        x1: 106.0,
        y: 101.0,
        is_seen: false,
    });
    assert_eq!(page.formulas(), ["x=\\frac{a}{b}"]);
}

#[test]
fn a_fraction_reads_its_denominator_from_the_sum_whose_script_nears_the_bar() {
    let mut page = Page::default();
    page.place("m", &[('m', 115.0, 124.0)], 107.7, 10.0, true);
    page.place(
        "ij",
        &[('i', 124.0, 126.5), ('j', 126.5, 129.5)],
        106.0,
        7.0,
        true,
    );
    let sum = TallShape {
        top: 0,
        bottom: -1000,
        sign: TallSign::Operator('\u{2211}'),
    };
    page.tall('\u{2211}', (100.0, 111.5), 101.0, sum);
    page.place("n", &[('n', 111.5, 116.0)], 98.0, 7.0, true);
    page.place(
        "k=1",
        &[
            ('k', 111.5, 115.5),
            ('=', 115.5, 121.5),
            ('1', 121.5, 125.5),
        ],
        89.5,
        7.0,
        true,
    );
    page.place("m", &[('m', 127.0, 136.0)], 93.0, 10.0, true);
    page.place(
        "ik",
        &[('i', 136.0, 138.6), ('k', 138.6, 142.6)],
        91.2,
        7.0,
        true,
    );
    page.bars.push(Bar {
        x0: 100.0,
        x1: 144.0,
        y: 103.0,
        is_seen: false,
    });
    assert_eq!(page.formulas(), ["\\frac{m_{ij}}{\\sum_{k=1}^{n}m_{ik}}"]);
}

#[test]
fn a_fraction_of_text_letters_reads_by_the_sign_on_its_axis_past_the_letter_beside_it() {
    let mut page = Page::default();
    page.set("d", 60.0, 100.0, 10.0, false);
    page.set("=", 70.0, 100.0, 10.0, true);
    page.set("N", 78.0, 100.0, 10.0, false);
    page.set("L", 86.0, 107.0, 10.0, false);
    page.set("R", 86.0, 93.0, 10.0, false);
    page.bars.push(Bar {
        x0: 85.5,
        x1: 91.5,
        y: 102.5,
        is_seen: false,
    });
    let formulas = page.formulas();
    assert!(
        formulas
            .iter()
            .any(|tex| tex.contains("\\frac{") && tex.contains('L') && tex.contains('R')),
        "{formulas:?}"
    );
}

#[test]
fn a_bar_drawn_twice_makes_one_fraction() {
    let mut page = Page::default();
    page.signs(105.0, 10.0, &[('a', 100.0, 105.0)]);
    page.signs(93.0, 10.0, &[('b', 100.0, 105.0)]);
    page.bar(99.0, 106.0, 101.0);
    page.bar(99.0, 106.1, 101.1);
    assert_eq!(page.formulas(), ["\\frac{a}{b}"]);
}

#[test]
fn a_fraction_raised_near_the_line_above_leaves_that_line_alone() {
    let mut page = Page::default();
    page.set("r", 156.0, 112.0, 10.0, false);
    page.signs(100.0, 10.0, &[('\u{3C1}', 150.0, 155.2)]);
    page.place("3", &[('3', 156.4, 159.8)], 108.5, 5.0, false);
    page.place("2", &[('2', 156.4, 159.8)], 103.4, 5.0, false);
    page.bar(156.4, 159.8, 107.6);
    assert_eq!(page.formulas(), ["\\rho^{\\frac{3}{2}}"]);
}

#[test]
fn a_fraction_finds_its_numerator_when_only_an_index_of_it_nears_the_bar() {
    let mut page = Page::default();
    page.signs(105.8, 10.0, &[('q', 100.0, 105.0)]);
    page.signs(103.0, 7.0, &[('i', 105.0, 108.0), (',', 108.0, 110.0)]);
    page.signs(93.0, 10.0, &[('b', 102.5, 107.5)]);
    page.bar(100.0, 110.5, 100.0);
    assert_eq!(page.formulas(), ["\\frac{q_{i,}}{b}"]);
}

#[test]
fn a_fraction_is_a_script_even_when_its_height_pushes_it_away() {
    let mut page = Page::default();
    page.signs(
        116.7,
        10.0,
        &[
            ('a', 100.0, 105.0),
            ('\u{2208}', 109.2, 116.5),
            ('B', 120.0, 127.0),
        ],
    );
    page.signs(100.0, 10.0, &[('\u{3B3}', 98.0, 103.6)]);
    page.signs(98.6, 7.0, &[('n', 103.6, 108.0)]);
    page.signs(110.0, 6.0, &[('m', 110.0, 115.5)]);
    page.signs(
        104.2,
        6.0,
        &[
            ('m', 105.2, 111.0),
            ('+', 111.0, 116.5),
            ('1', 116.5, 120.5),
        ],
    );
    page.bar(105.2, 120.5, 108.9);
    assert_eq!(page.formulas(), ["a\\in B", "\\gamma_{n}^{\\frac{m}{m+1}}"]);
}

#[test]
fn a_fraction_smaller_than_the_line_it_stands_in_is_a_small_one() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.0), ('y', 113.0, 118.0)]);
    page.signs(103.9, 7.0, &[('a', 107.0, 110.5)]);
    page.signs(96.6, 7.0, &[('b', 107.0, 110.5)]);
    page.bar(106.8, 110.7, 102.5);
    assert_eq!(page.formulas(), ["x\\tfrac{a}{b}y"]);
}

#[test]
fn the_plain_text_of_a_fraction_tells_where_its_scripts_begin_and_end() {
    let mut page = Page::default();
    page.signs(105.0, 10.0, &[('x', 100.0, 105.0)]);
    page.signs(108.6, 7.0, &[('2', 105.0, 108.5)]);
    page.signs(93.0, 10.0, &[('y', 100.0, 105.0)]);
    page.signs(91.5, 7.0, &[('i', 105.0, 107.0)]);
    page.bar(99.5, 109.0, 101.0);
    assert_eq!(page.texts(), ["x\u{B2}\u{2044}(y_{i})"]);
}

#[test]
fn a_limit_that_only_touches_the_end_of_a_bar_leaves_the_fraction_whole() {
    let mut page = Page::default();
    page.signs(107.0, 10.0, &[('1', 102.0, 107.0)]);
    page.signs(93.0, 10.0, &[('M', 100.3, 108.6)]);
    page.bar(100.0, 109.3, 103.3);
    page.signs(96.7, 10.0, &[('\u{2211}', 111.3, 121.9)]);
    page.signs(111.0, 7.0, &[('M', 113.7, 119.5)]);
    page.signs(
        91.0,
        7.0,
        &[
            ('m', 109.1, 114.2),
            ('=', 115.1, 119.7),
            ('1', 120.6, 124.1),
        ],
    );
    page.signs(100.0, 10.0, &[('Z', 124.1, 129.7)]);
    assert_eq!(page.formulas(), ["\\frac{1}{M}", "\\sum_{m=1}^{M}", "Z"]);
}

#[test]
fn a_bar_over_the_next_line_takes_no_part_of_a_row_that_goes_on() {
    let mut page = Page::default();
    page.signs(112.6, 10.0, &[('f', 100.0, 105.0)]);
    page.signs(111.2, 7.0, &[('1', 105.0, 108.6)]);
    page.signs(
        112.6,
        10.0,
        &[
            ('(', 109.0, 112.9),
            ('p', 112.9, 117.9),
            (')', 117.9, 121.8),
        ],
    );
    page.signs(100.0, 10.0, &[('D', 108.0, 116.3)]);
    page.signs(
        98.2,
        7.0,
        &[
            ('i', 116.3, 118.6),
            ('j', 118.6, 121.9),
            ('k', 121.9, 125.9),
        ],
    );
    page.bar(108.0, 126.4, 108.3);
    assert_eq!(page.formulas(), ["f_{1}(p)", "\\overline{D_{ijk}}"]);
}

#[test]
fn a_product_divided_by_a_variable_belongs_to_the_formula() {
    let mut page = Page::default();
    let at = page.set("the ratio", 100.0, 100.0, 10.0, false);
    let at = page.italic("La", at + 2.5, 100.0, 10.0);
    let at = page.set("/", at, 100.0, 10.0, false);
    let at = page.italic("R", at, 100.0, 10.0);
    page.set("grows", at + 2.5, 100.0, 10.0, false);
    page.signs(200.0, 10.0, &[('(', 100.0, 103.9)]);
    assert_eq!(page.formulas(), ["La/R"]);
}

#[test]
fn the_smallest_index_of_a_low_denominator_stays_in_the_fraction() {
    let mut page = Page::default();
    page.signs(107.7, 10.0, &[('1', 104.0, 109.0)]);
    page.signs(91.6, 10.0, &[('x', 101.0, 106.0)]);
    page.signs(89.1, 7.0, &[('i', 106.0, 108.8)]);
    page.signs(87.6, 5.0, &[('j', 108.8, 111.4)]);
    page.bar(100.5, 112.0, 101.0);
    assert_eq!(page.formulas(), ["\\frac{1}{x_{i_{j}}}"]);
}

#[test]
fn a_fraction_of_two_determinants_keeps_their_rows() {
    let mut page = Page::default();
    for (y, rows) in [(118.0, ["cb", "fe"]), (88.0, ["ab", "de"])] {
        for x in [100.0, 127.0] {
            page.tall('|', (x, x + 3.0), y + 21.2, delimiter('|', -2480));
        }
        for (row, letters) in rows.iter().enumerate() {
            let base = y + 12.0 - 12.0 * row as f64;
            for (letter, x) in letters.chars().zip([105.0, 120.0]) {
                page.signs(base, 10.0, &[(letter, x, x + 5.0)]);
            }
        }
    }
    page.bar(100.0, 130.0, 112.0);
    let determinant = |rows: &str| format!("\\begin{{vmatrix}}{rows}\\end{{vmatrix}}");
    let expected = format!(
        "\\frac{{{}}}{{{}}}",
        determinant("c & b \\\\ f & e"),
        determinant("a & b \\\\ d & e")
    );
    assert_eq!(page.formulas(), [expected]);
}

#[test]
fn a_line_over_one_side_of_a_fraction_is_told_from_the_bar_of_it() {
    let over = |letters: &str, x: f64, y: f64| {
        let mut page = Page::default();
        page.set(letters, x, y, 10.0, true);
        page
    };
    let mut page = over("AB", 100.4, 106.8);
    page.set("CD", 100.4, 92.3, 10.0, true);
    page.bar(100.4, 110.4, 115.0);
    page.bar(100.0, 110.8, 102.5);
    page.bar(100.0, 110.8, 100.5);
    assert_eq!(page.formulas(), ["\\frac{\\overline{AB}}{\\overline{CD}}"]);

    let mut page = over("AB", 100.0, 106.8);
    page.set("c", 102.5, 93.1, 10.0, true);
    page.bar(100.0, 110.0, 102.5);
    page.bar(100.0, 110.0, 115.0);
    assert_eq!(page.formulas(), ["\\frac{\\overline{AB}}{c}"]);

    let mut page = over("1", 100.0, 106.8);
    page.set("z", 100.2, 93.1, 10.0, true);
    page.bar(100.2, 105.2, 98.9);
    page.bar(100.0, 105.4, 102.5);
    assert_eq!(page.formulas(), ["\\frac{1}{\\overline{z}}"]);

    let mut page = over("AB", 100.0, 106.8);
    page.set("c", 102.5, 93.1, 10.0, true);
    page.bar(100.0, 110.0, 102.5);
    page.bar(98.8, 111.2, 115.0);
    assert_eq!(page.formulas(), ["\\overline{\\frac{AB}{c}}"]);
}

#[test]
fn a_rule_under_the_head_of_a_group_of_columns_is_no_fraction() {
    let mut page = Page::default();
    page.set("Tanks and Temples", 105.75, 105.0, 9.0, false);
    page.bar(100.0, 188.0, 100.0);
    let mut x = 100.0;
    for (name, way) in [
        ("PSNR", '\u{2191}'),
        ("SSIM", '\u{2191}'),
        ("LPIPS", '\u{2193}'),
    ] {
        let end = page.set(name, x, 90.0, 9.0, false);
        page.signs(90.0, 9.0, &[(way, end, end + 4.5)]);
        x = end + 4.5 + 8.0;
    }
    let formulas = page.formulas();
    assert!(
        !formulas.iter().any(|tex| tex.contains("frac")),
        "{formulas:?}"
    );
}

#[test]
fn a_line_over_a_letter_of_the_next_row_makes_no_fraction() {
    let mut page = Page::default();
    let row = |first: char, last: char| {
        [
            (first, 100.0, 108.3),
            ('\u{2282}', 111.5, 119.3),
            (last, 122.0, 129.0),
        ]
    };
    page.signs(112.0, 10.0, &row('D', 'R'));
    page.signs(100.0, 10.0, &row('E', 'S'));
    page.bar(100.0, 108.3, 108.2);
    assert_eq!(page.formulas(), ["D\\subset R", "\\overline{E}\\subset S"]);
}

#[test]
fn two_fractions_side_by_side_stay_fractions() {
    let mut page = Page::default();
    page.signs(104.3, 10.0, &[('f', 102.0, 107.5), ('g', 115.0, 119.8)]);
    page.signs(90.6, 10.0, &[('(', 100.0, 103.9), ('a', 103.9, 109.2)]);
    page.signs(90.6, 10.0, &[('(', 111.6, 115.5), ('b', 115.5, 119.8)]);
    page.bar(100.0, 109.2, 100.0);
    page.bar(111.6, 123.1, 100.0);
    page.signs(90.6, 10.0, &[('c', 119.8, 123.1)]);
    assert_eq!(page.formulas(), ["\\frac{f}{(a}\\frac{g}{(bc}"]);
}

#[test]
fn a_fraction_of_two_fractions_reads_from_the_inside_out() {
    let mut page = Page::default();
    for (y, sign) in [(718.9, 'a'), (702.2, 'b'), (684.6, 'c'), (667.8, 'd')] {
        let row = [
            ('E', 255.2, 263.2),
            ('[', 263.9, 266.9),
            ('Y', 266.9, 273.2),
            ('|', 282.7, 285.7),
            ('D', 288.8, 297.8),
            ('=', 304.2, 312.7),
            (sign, 315.7, 321.2),
            (',', 321.2, 324.2),
            ('T', 326.0, 332.4),
            ('=', 339.0, 347.5),
            ('1', 350.5, 356.0),
            (']', 356.0, 359.0),
        ];
        page.signs(y, 10.9, &row);
        let indices = [('i', 273.2, 276.1), ('t', 276.1, 279.2)];
        page.signs(y - 1.6, 8.0, &indices);
        page.signs(y - 1.6, 8.0, &[('i', 297.8, 300.7), ('t', 332.4, 335.5)]);
    }
    page.bar(255.19, 358.99, 712.37);
    page.bar(254.0, 358.99, 697.9);
    page.bar(255.19, 358.99, 678.03);
    page.place(
        "exp",
        &[
            ('e', 202.2, 207.0),
            ('x', 207.0, 212.8),
            ('p', 212.8, 218.9),
        ],
        695.2,
        10.9,
        false,
    );
    page.signs(
        695.2,
        10.9,
        &[('(', 218.9, 223.1), ('\u{3B2}', 223.1, 229.3)],
    );
    page.signs(693.5, 8.0, &[('4', 229.3, 233.5)]);
    page.signs(695.2, 10.9, &[(')', 234.0, 238.3), ('=', 241.3, 249.8)]);
    page.signs(695.2, 10.9, &[('=', 362.0, 370.5)]);
    page.signs(702.6, 10.9, &[('g', 375.0, 380.2)]);
    page.signs(700.9, 8.0, &[('T', 380.2, 385.1)]);
    page.signs(687.7, 10.9, &[('g', 374.7, 379.9)]);
    page.signs(686.0, 8.0, &[('C', 379.9, 386.0)]);
    page.bar(374.73, 387.03, 697.9);
    let row = |sign: char| format!("E[Y_{{it}}~|~D_{{i}}={sign},T_{{t}}=1]");
    let [a, b, c, d] = ['a', 'b', 'c', 'd'].map(row);
    assert_eq!(
        page.formulas(),
        [format!(
            "\\exp(\\beta_{{4}})=\\frac{{\\frac{{{a}}}{{{b}}}}}{{\\frac{{{c}}}{{{d}}}}}=\\frac{{g_{{T}}}}{{g_{{C}}}}"
        )]
    );
}

#[test]
fn a_fraction_finds_its_row_from_the_index_of_an_index() {
    let mut page = Page::default();
    page.signs(108.5, 10.0, &[('a', 100.0, 105.3), ('W', 111.7, 118.9)]);
    page.signs(112.1, 7.0, &[('T', 105.3, 110.5)]);
    page.signs(103.9, 7.0, &[('b', 118.9, 123.1)]);
    page.signs(103.0, 5.0, &[('1', 124.1, 127.4)]);
    page.signs(108.5, 10.0, &[('c', 128.4, 133.6)]);
    page.bar(100.0, 133.6, 100.0);
    page.signs(90.6, 10.0, &[('A', 111.0, 118.5)]);
    page.signs(93.5, 7.0, &[('2', 118.5, 122.4)]);
    assert_eq!(page.formulas(), ["\\frac{a^{T}W_{b_{1}}c}{A^{2}}"]);
}

#[test]
fn a_loose_accent_near_the_bar_is_not_the_row_of_the_denominator() {
    let mut page = Page::default();
    page.signs(106.0, 10.0, &[('c', 118.0, 123.0)]);
    page.bar(100.0, 141.0, 100.0);
    page.signs(92.0, 10.0, &[('\u{02C6}', 100.0, 105.0)]);
    page.signs(88.0, 10.9, &[('b', 106.0, 111.0), ('+', 113.0, 121.0)]);
    page.signs(88.0, 10.9, &[('\u{03C3}', 123.0, 129.0)]);
    page.signs(84.9, 8.0, &[('x', 129.0, 134.0), ('i', 134.0, 137.0)]);
    page.signs(84.9, 8.0, &[('j', 137.0, 141.0)]);
    let read = page.formulas();
    assert_eq!(read.len(), 1, "{read:?}");
    assert!(read[0].starts_with("\\frac{c}{"), "{read:?}");
    assert!(read[0].ends_with("b+\\sigma_{xij}}"), "{read:?}");
}

#[test]
fn words_that_are_indices_leave_a_fraction_a_fraction() {
    let mut page = Page::default();
    page.signs(104.2, 10.0, &[('r', 101.0, 105.5)]);
    page.place(
        "src",
        &[
            ('s', 105.5, 108.3),
            ('r', 108.3, 110.6),
            ('c', 110.6, 113.7),
        ],
        102.7,
        7.0,
        false,
    );
    page.bar(100.0, 116.8, 100.0);
    page.signs(90.7, 10.0, &[('V', 100.0, 105.8)]);
    page.place(
        "sys",
        &[
            ('s', 105.8, 108.6),
            ('y', 108.6, 112.1),
            ('s', 112.1, 114.9),
        ],
        89.2,
        7.0,
        false,
    );
    assert_eq!(
        page.formulas(),
        ["\\frac{r_{\\mathrm{src}}}{V_{\\mathrm{sys}}}"]
    );
}

#[test]
fn an_exponent_raised_by_its_own_index_stays_in_the_denominator() {
    let mut page = Page::default();
    page.signs(104.7, 10.9, &[('x', 108.0, 114.0)]);
    page.bar(100.0, 121.7, 100.0);
    page.signs(85.0, 10.9, &[('M', 100.0, 110.5)]);
    page.signs(82.1, 8.0, &[('t', 110.5, 113.6)]);
    page.signs(91.6, 8.0, &[('u', 111.7, 116.3)]);
    page.signs(88.7, 6.0, &[('k', 116.6, 120.6)]);
    page.signs(94.3, 6.0, &[('n', 116.6, 120.0)]);
    assert_eq!(page.formulas(), ["\\frac{x}{M_{t}^{u_{k}^{n}}}"]);
}

#[test]
fn an_exponent_of_the_next_row_is_no_index_of_a_denominator() {
    let mut page = Page::default();
    page.signs(108.2, 12.0, &[('Q', 109.0, 118.0)]);
    page.bar(107.0, 122.5, 100.0);
    page.signs(90.0, 12.0, &[('N', 107.8, 117.2)]);
    page.signs(88.2, 8.0, &[('r', 117.2, 121.0)]);
    page.signs(73.8, 12.0, &[('K', 100.0, 110.0)]);
    page.signs(
        78.7,
        8.0,
        &[('\u{2212}', 110.8, 117.4), ('b', 117.4, 122.2)],
    );
    assert_eq!(page.formulas(), ["\\frac{Q}{N_{r}}", "K^{-b}"]);
}
