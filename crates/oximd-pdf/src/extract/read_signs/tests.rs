use super::*;
use crate::extract::lay_out_read_page;

const SIZE: f64 = 10.0;
const LINE: f64 = 100.0;

fn word(text: &str, left: f64) -> ReadText {
    ReadText {
        text: format!("{text} "),
        left,
        right: left + 5.0 * text.chars().count() as f64,
        baseline: LINE,
        end_baseline: LINE,
        size: SIZE,
        turn: TextTurn::Level,
        code: false,
    }
}

fn sign(text: &str, left: f64, baseline: f64, size: f64) -> ReadSign {
    ReadSign {
        text: text.to_string(),
        shape: SignShape::Usual,
        left,
        right: left + 0.5 * size,
        top: baseline - 0.7 * size,
        baseline,
        bottom: baseline,
        size,
        slanted: false,
        bold: false,
        math: false,
    }
}

fn variable(text: &str, left: f64, baseline: f64, size: f64) -> ReadSign {
    ReadSign {
        slanted: true,
        math: true,
        ..sign(text, left, baseline, size)
    }
}

fn letters(text: &str, left: f64) -> Vec<ReadSign> {
    let place = |at: usize| left + 5.0 * at as f64;
    text.chars()
        .enumerate()
        .map(|(at, letter)| sign(&letter.to_string(), place(at), LINE, SIZE))
        .collect()
}

fn shown(texts: Vec<ReadText>, signs: Vec<ReadSign>) -> String {
    let blocks = lay_out_read_page(&ReadPage {
        width: 600.0,
        height: 800.0,
        texts,
        signs,
        rules: Vec::new(),
    });
    let spans = blocks
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans);
    let pieces: Vec<String> = spans
        .map(|span| match &span.tex {
            Some(tex) => format!("${tex}$"),
            None => span.text.trim().to_string(),
        })
        .collect();
    pieces.join(" ")
}

#[test]
fn small_letters_read_as_capitals_are_small_again() {
    let texts = vec![word("COS", 50.0), word("OF", 80.0)];
    let mut signs = letters("cos", 50.0);
    signs.extend(letters("OF", 80.0));

    assert_eq!(shown(texts, signs), "cos OF");
}

#[test]
fn a_formula_seen_sign_by_sign_stands_between_the_words_of_the_reader() {
    let texts = vec![word("where", 50.0), word("x2", 80.0), word("grows", 95.0)];
    let mut signs = letters("where", 50.0);
    signs.extend([
        variable("x", 80.0, LINE, SIZE),
        sign("2", 85.0, LINE - 3.6, 7.0),
    ]);
    signs.extend(letters("grows", 95.0));

    assert_eq!(shown(texts, signs), "where $x^{2}$ grows");
}

#[test]
fn a_letter_beside_the_narrow_place_of_its_word_is_not_written_twice() {
    let mut narrow = word("u", 80.0);
    (narrow.left, narrow.right) = (83.0, 84.0);
    let mut signs = letters("where", 50.0);
    signs.push(variable("u", 80.0, LINE, SIZE));
    signs.extend(letters("grows", 95.0));

    let texts = vec![word("where", 50.0), narrow, word("grows", 95.0)];

    assert_eq!(shown(texts, signs), "where $u$ grows");
}

#[test]
fn a_word_keeps_the_letters_of_the_reader() {
    let texts = vec![word("a", 40.0), word("função", 50.0), word("x", 85.0)];
    let mut signs = letters("a", 40.0);
    signs.extend(letters("funcao", 50.0));
    signs.push(sign("~", 70.0, LINE, SIZE));
    signs.push(variable("x", 85.0, LINE, SIZE));

    assert_eq!(shown(texts, signs), "a função $x$");
}

#[test]
fn one_letter_mistaken_for_a_variable_leaves_a_word_whole() {
    let mut signs = letters("letter", 50.0);
    signs[2].math = true;
    signs[2].slanted = true;
    signs.push(variable("y", 85.0, LINE, SIZE));

    let texts = vec![word("letter", 50.0), word("y", 85.0)];

    assert_eq!(shown(texts, signs), "letter $y$");
}

#[test]
fn a_word_with_most_of_its_letters_unseen_is_the_one_of_the_reader() {
    let texts = vec![word("between", 50.0), word("y", 90.0)];
    let mut signs = letters("be", 50.0);
    signs.push(variable("y", 90.0, LINE, SIZE));

    assert_eq!(shown(texts, signs), "between $y$");
}

#[test]
fn a_fraction_is_what_stands_above_and_below_its_bar() {
    let signs = vec![
        variable("y", 60.0, LINE, SIZE),
        sign("=", 69.0, LINE, SIZE),
        variable("a", 80.5, LINE - 6.8, SIZE),
        variable("b", 80.5, LINE + 6.9, SIZE),
        bar(80.0, 86.0, LINE - 2.5),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$y=\frac{a}{b}$");
}

fn bar(left: f64, right: f64, middle: f64) -> ReadSign {
    ReadSign {
        shape: SignShape::Bar,
        right,
        top: middle - 0.2,
        bottom: middle + 0.2,
        ..sign("", left, LINE, SIZE)
    }
}

fn tall(text: &str, left: f64, top: f64, bottom: f64) -> ReadSign {
    ReadSign {
        shape: SignShape::Tall,
        top,
        bottom,
        math: true,
        ..sign(text, left, LINE, SIZE)
    }
}

#[test]
fn a_bar_wider_than_its_numbers_still_parts_them() {
    let signs = vec![
        variable("y", 50.0, LINE, SIZE),
        sign("=", 59.0, LINE, SIZE),
        sign("1", 72.0, LINE - 6.8, SIZE),
        sign("3", 72.0, LINE + 6.9, SIZE),
        bar(69.0, 80.0, LINE - 2.5),
        variable("x", 82.0, LINE, SIZE),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$y=\frac{1}{3}x$");
}

#[test]
fn a_root_that_sticks_out_of_its_bar_stays_in_the_fraction() {
    let signs = vec![
        variable("y", 40.0, LINE, SIZE),
        sign("=", 49.0, LINE, SIZE),
        variable("a", 71.0, LINE - 6.8, SIZE),
        ReadSign {
            right: 66.0,
            ..tall("\u{221A}", 58.0, LINE - 0.5, LINE + 11.0)
        },
        bar(66.0, 85.0, LINE - 0.5),
        sign("1", 67.0, LINE + 9.0, SIZE),
        sign("+", 72.0, LINE + 9.0, SIZE),
        variable("b", 79.0, LINE + 9.0, SIZE),
        bar(62.0, 85.0, LINE - 2.5),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$y=\frac{a}{\sqrt{1+b}}$");
}

#[test]
fn a_root_that_ends_on_the_line_and_misses_its_bar_holds_what_stands_under_it() {
    let signs = vec![
        tall("\u{221A}", 40.0, LINE - 9.0, LINE - 1.0),
        variable("x", 48.0, LINE, SIZE),
        sign("2", 53.2, LINE - 3.6, 7.0),
        sign("+", 59.0, LINE, SIZE),
        ReadSign {
            bottom: LINE + 2.4,
            ..variable("y", 66.0, LINE, SIZE)
        },
        sign("2", 71.2, LINE - 3.6, 7.0),
        bar(50.0, 74.0, LINE - 10.0),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\sqrt{x^{2}+y^{2}}$");
}

#[test]
fn an_integral_and_a_fraction_printed_lower_than_their_line_stay_on_it() {
    let signs = vec![
        sign("=", 40.0, LINE, SIZE),
        ReadSign {
            right: 56.0,
            ..tall("\u{222B}", 49.0, LINE - 10.0, LINE + 11.0)
        },
        variable("a", 60.0, LINE - 6.0, SIZE),
        variable("b", 60.0, LINE + 9.0, SIZE),
        bar(60.0, 65.0, LINE - 0.5),
        sign("+", 70.0, LINE, SIZE),
        variable("c", 78.0, LINE, SIZE),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$=\int\frac{a}{b}+c$");
}

#[test]
fn a_denominator_that_is_not_centred_stays_in_the_fraction() {
    let signs = vec![
        variable("a", 40.0, LINE - 6.8, SIZE),
        sign("+", 48.0, LINE - 6.8, SIZE),
        variable("b", 56.0, LINE - 6.8, SIZE),
        sign("4", 52.0, LINE + 7.4, SIZE),
        bar(40.0, 61.0, LINE - 2.5),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\frac{a+b}{4}$");
}

#[test]
fn a_letter_read_on_the_bar_of_a_fraction_is_the_fraction_again() {
    let signs = vec![
        variable("a", 40.0, LINE - 7.5, SIZE),
        sign("2", 40.0, LINE + 9.0, SIZE),
        bar(40.0, 45.0, LINE - 2.5),
    ];

    assert_eq!(shown(vec![word("3", 40.0)], signs), r"$\frac{a}{2}$");
}

#[test]
fn an_integral_that_hangs_over_the_bar_of_a_fraction_goes_before_it() {
    let signs = vec![
        ReadSign {
            right: 53.0,
            ..tall("\u{222B}", 40.0, LINE - 14.0, LINE + 8.0)
        },
        variable("d", 60.0, LINE - 6.8, SIZE),
        variable("x", 65.0, LINE - 6.8, SIZE),
        sign("1", 50.0, LINE + 7.4, SIZE),
        sign("+", 59.0, LINE + 7.4, SIZE),
        variable("x", 68.0, LINE + 7.4, SIZE),
        bar(48.0, 74.0, LINE - 2.5),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\int\frac{dx}{1+x}$");
}

#[test]
fn a_root_without_a_bar_holds_the_number_or_the_letter_after_it() {
    let signs = vec![
        sign("2", 40.0, LINE, SIZE),
        tall("\u{221A}", 46.0, LINE - 7.0, LINE),
        sign("1", 52.0, LINE, SIZE),
        sign("5", 57.0, LINE, SIZE),
        sign("+", 65.0, LINE, SIZE),
        variable("x", 73.0, LINE, SIZE),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$2\sqrt{15}+x$");
}

#[test]
fn a_fraction_bar_printed_in_two_pieces_is_one() {
    let signs = vec![
        variable("d", 57.0, LINE - 6.8, SIZE),
        variable("x", 62.0, LINE - 6.8, SIZE),
        sign("1", 40.0, LINE + 7.4, SIZE),
        sign("+", 49.0, LINE + 7.4, SIZE),
        variable("x", 58.0, LINE + 7.4, SIZE),
        sign("+", 67.0, LINE + 7.4, SIZE),
        variable("y", 78.0, LINE + 7.4, SIZE),
        bar(40.0, 57.0, LINE - 2.5),
        bar(73.0, 83.0, LINE - 2.7),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\frac{dx}{1+x+y}$");
}

#[test]
fn two_fractions_with_a_sign_between_them_stay_two() {
    let signs = vec![
        variable("a", 42.0, LINE - 6.8, SIZE),
        variable("b", 42.0, LINE + 6.9, SIZE),
        bar(41.0, 48.0, LINE - 2.5),
        sign("+", 52.0, LINE, SIZE),
        variable("c", 62.0, LINE - 6.8, SIZE),
        variable("d", 62.0, LINE + 6.9, SIZE),
        bar(61.0, 68.0, LINE - 2.5),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\frac{a}{b}+\frac{c}{d}$");
}

#[test]
fn two_small_figures_over_each_other_in_an_exponent_are_a_fraction() {
    let signs = vec![
        variable("x", 40.0, LINE, SIZE),
        sign("3", 45.6, LINE - 6.4, 5.0),
        sign("2", 45.8, LINE - 2.3, 5.0),
        sign("+", 52.0, LINE, SIZE),
        variable("y", 60.0, LINE, SIZE),
        sign("3", 65.2, LINE - 3.6, 7.0),
        sign("2", 65.2, LINE + 2.4, 7.0),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$x^{\frac{3}{2}}+y_{2}^{3}$");
}

#[test]
fn letters_set_well_apart_in_an_old_book_are_a_product_and_no_words() {
    assert_eq!(without_loose_spaces(r"2~(1+x)~y"), "2(1+x)y");
    assert_eq!(
        without_loose_spaces(r"\pi~x+\alpha~(x)"),
        r"\pi x+\alpha(x)"
    );
    assert_eq!(
        without_loose_spaces(r"x~\mathrm{for}~y~\mathrm{d}~x"),
        r"x~\mathrm{for}~y\mathrm{d}x"
    );
}

#[test]
fn a_differential_whose_letters_seem_upright_stays_in_the_formula() {
    let mut signs = letters("xdy", 40.0);
    signs.iter_mut().for_each(|letter| letter.math = true);
    signs[0].slanted = true;
    signs.push(ReadSign {
        math: true,
        ..sign("=", 58.0, LINE, SIZE)
    });
    signs.push(variable("z", 67.0, LINE, SIZE));

    assert_eq!(shown(vec![word("xdy", 40.0)], signs), "$xdy=z$");
}

#[test]
fn an_upright_word_beside_a_formula_is_a_word_whatever_its_letters_seem() {
    let mut signs = letters("semi-area", 40.0);
    signs.iter_mut().for_each(|letter| letter.math = true);
    signs[1].slanted = true;
    signs.push(ReadSign {
        math: true,
        ..sign("=", 88.0, LINE, SIZE)
    });
    signs.push(variable("x", 97.0, LINE, SIZE));

    assert_eq!(
        shown(vec![word("semi-area", 40.0)], signs),
        r"$\text{semi-area}=x$"
    );
}

#[test]
fn the_upright_letters_of_a_name_are_the_name_of_a_function() {
    let of_a_formula = |letter: ReadSign| ReadSign {
        math: true,
        ..letter
    };
    let mut signs: Vec<ReadSign> = letters("log", 50.0).into_iter().map(of_a_formula).collect();
    signs[1].slanted = true;
    signs.push(of_a_formula(sign("=", 40.0, LINE, SIZE)));
    signs.push(variable("x", 67.0, LINE, SIZE));

    assert_eq!(shown(Vec::new(), signs), r"$=\log x$");
}

#[test]
fn a_power_at_the_end_of_a_numerator_stays_in_the_fraction() {
    let signs = vec![
        sign("1", 60.0, LINE - 6.8, SIZE),
        sign("+", 66.0, LINE - 6.8, SIZE),
        variable("x", 73.0, LINE - 6.8, SIZE),
        sign("2", 78.2, LINE - 10.4, 7.0),
        variable("b", 68.0, LINE + 6.9, SIZE),
        bar(59.0, 80.5, LINE - 2.5),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\frac{1+x^{2}}{b}$");
}

#[test]
fn signs_a_little_off_their_line_and_size_are_one_row() {
    let signs = vec![
        variable("y", 50.0, LINE, SIZE),
        sign("=", 58.0, LINE + 0.6, 9.4),
        sign("(", 66.0, LINE - 0.5, 10.4),
        variable("a", 70.0, LINE - 0.4, 9.6),
        sign("+", 78.0, LINE + 0.7, 10.3),
        sign("1", 86.0, LINE - 0.6, 9.5),
        sign(")", 91.0, LINE + 0.4, 10.2),
    ];

    assert_eq!(shown(vec![word("Let", 20.0)], signs), "Let $y=(a+1)$");
}

#[test]
fn tall_brackets_of_a_pair_stand_level() {
    let signs = vec![
        tall("{", 50.0, LINE - 13.0, LINE + 8.0),
        sign("1", 58.0, LINE - 6.8, SIZE),
        variable("x", 58.0, LINE + 6.9, SIZE),
        bar(57.5, 63.5, LINE - 2.5),
        tall("}", 65.0, LINE - 14.0, LINE + 2.0),
    ];

    let shown = shown(Vec::new(), signs);

    assert!(!shown.contains('^'), "{shown}");
}

#[test]
fn a_long_dash_in_a_formula_is_a_minus() {
    let signs = vec![
        variable("a", 50.0, LINE, SIZE),
        ReadSign {
            right: 68.0,
            ..sign("\u{2014}", 58.0, LINE, SIZE)
        },
        variable("b", 71.0, LINE, SIZE),
    ];

    assert_eq!(shown(Vec::new(), signs), "$a-b$");
}

#[test]
fn a_text_read_where_a_sign_stands_is_not_written_twice() {
    let mut again = word("=", 64.5);
    again.right = 66.0;
    let mut first = word("y=", 50.0);
    first.right = 64.0;
    let mut brace = word("Us", 81.0);
    brace.right = 81.0;
    let signs = vec![
        variable("y", 50.0, LINE, SIZE),
        sign("=", 60.0, LINE, SIZE),
        variable("x", 69.0, LINE, SIZE),
        tall("}", 80.0, LINE - 12.0, LINE + 6.0),
    ];

    let shown = shown(vec![first, again, brace], signs);

    assert_eq!(shown.matches('=').count(), 1, "{shown}");
    assert!(!shown.contains("Us"), "{shown}");
}

#[test]
fn a_tall_sum_takes_its_limits() {
    let sum = ReadSign {
        shape: SignShape::Tall,
        left: 60.0,
        right: 74.0,
        top: LINE - 9.5,
        bottom: LINE + 4.5,
        math: true,
        ..sign("\u{2211}", 60.0, LINE, SIZE)
    };
    let signs = vec![
        sum,
        variable("n", 65.0, LINE - 12.0, 7.0),
        variable("i", 61.0, LINE + 12.0, 7.0),
        sign("=", 64.5, LINE + 12.0, 7.0),
        sign("1", 70.0, LINE + 12.0, 7.0),
        variable("x", 76.0, LINE, SIZE),
        variable("i", 81.0, LINE + 1.5, 7.0),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\sum_{i=1}^{n}x_{i}$");
}

#[test]
fn scripts_of_scripts_are_told_by_the_sizes_a_page_shows() {
    for (first, second) in [(7.0, 5.0), (7.5, 6.25)] {
        let signs = vec![
            variable("p", 60.0, LINE, SIZE),
            variable("a", 65.0, LINE + 1.5, first),
            sign("2", 68.8, LINE + 2.8, second),
            variable("q", 80.0, LINE, SIZE),
            variable("b", 85.0, LINE + 1.5, first),
            sign("1", 88.8, LINE + 2.8, second),
        ];

        assert_eq!(shown(Vec::new(), signs), r"$p_{a_{2}}\quad q_{b_{1}}$");
    }
}

#[test]
fn an_accent_stands_over_its_letter() {
    let signs = vec![
        variable("x", 60.0, LINE, SIZE),
        ReadSign {
            left: 60.5,
            right: 65.0,
            ..sign("\u{2C6}", 60.0, LINE, SIZE)
        },
        sign("=", 68.0, LINE, SIZE),
        sign("1", 76.0, LINE, SIZE),
    ];

    assert_eq!(shown(Vec::new(), signs), r"$\hat{x}=1$");
}
