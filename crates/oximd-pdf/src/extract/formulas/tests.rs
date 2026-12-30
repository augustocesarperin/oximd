use super::rules::Wall;
use super::*;

#[derive(Default)]
struct Page {
    spans: Vec<TextSpanOut>,
    glyphs: Vec<FormulaGlyph>,
    bars: Vec<Bar>,
    walls: Vec<Wall>,
}

impl Page {
    fn set(&mut self, text: &str, x: f64, y: f64, size: f64, math: bool) -> f64 {
        let mut at = x;
        let mut places = Vec::new();
        for ch in text.chars() {
            places.push((ch, at, at + 0.5 * size));
            at += 0.5 * size;
        }
        self.place(text, &places, y, size, math);
        at
    }

    fn place(&mut self, text: &str, places: &[(char, f64, f64)], y: f64, size: f64, math: bool) {
        let seq = self.spans.len();
        for &(ch, x0, x1) in places.iter().filter(|(ch, _, _)| !ch.is_whitespace()) {
            self.glyphs.push(FormulaGlyph {
                seq,
                text: ch.to_string(),
                x0,
                x1,
                y,
                size,
                slanted: false,
                from_symbol: false,
                tall: None,
            });
        }
        self.spans.push(TextSpanOut {
            text: text.to_string(),
            x: places[0].1,
            ink_x: places[0].1,
            ink_end_x: places[places.len() - 1].2,
            leading_space: 0.0,
            y,
            level: y,
            end_x: places[places.len() - 1].2,
            end_y: y,
            sideways: None,
            callout: false,
            size,
            bold: false,
            italic: false,
            monospace: false,
            math,
            family: 0,
            unmapped_subset: None,
            invisible: false,
            clipped: false,
            mcid: None,
            seq,
            tex: None,
            blanks: Vec::new(),
        });
    }

    fn tall(&mut self, ch: char, (x0, x1): (f64, f64), y: f64, shape: TallShape) {
        self.place(&ch.to_string(), &[(ch, x0, x1)], y, 10.0, true);
        if let Some(glyph) = self.glyphs.last_mut() {
            glyph.tall = Some(shape);
        }
    }

    fn signs(&mut self, y: f64, size: f64, places: &[(char, f64, f64)]) {
        for &place in places {
            self.place(&place.0.to_string(), &[place], y, size, true);
        }
    }

    fn style(&mut self, style: impl Fn(&mut TextSpanOut)) {
        self.spans.last_mut().into_iter().for_each(style);
    }

    fn italic(&mut self, text: &str, x: f64, y: f64, size: f64) -> f64 {
        let end = self.set(text, x, y, size, false);
        self.style(|span| span.italic = true);
        end
    }

    fn bar(&mut self, x0: f64, x1: f64, y: f64) {
        self.bars.push(Bar {
            x0,
            x1,
            y,
            is_seen: false,
        });
    }

    fn wall(&mut self, x: f64, y0: f64, y1: f64) {
        self.walls.push(Wall { x, y0, y1 });
    }

    fn frame(&mut self, (x0, x1): (f64, f64), (y0, y1): (f64, f64)) {
        self.bar(x0, x1, y0);
        self.bar(x0, x1, y1);
        self.wall(x0, y0, y1);
        self.wall(x1, y0, y1);
    }

    fn whole(&mut self, text: &str, x0: f64, x1: f64, y: f64, size: f64) {
        self.place("x", &[('x', x0, x1)], y, size, false);
        if let (Some(glyph), Some(span)) = (self.glyphs.last_mut(), self.spans.last_mut()) {
            glyph.text = text.to_string();
            span.text = text.to_string();
        }
    }

    fn read(mut self) -> Vec<TextSpanOut> {
        let rules = Rules::new(self.bars, self.walls);
        read_formulas(&mut self.spans, &self.glyphs, &rules);
        self.spans
    }

    fn texts(self) -> Vec<String> {
        self.read()
            .into_iter()
            .filter(|span| span.tex.is_some())
            .map(|span| span.text)
            .collect()
    }

    fn formulas(self) -> Vec<String> {
        self.read()
            .into_iter()
            .filter_map(|span| span.tex)
            .collect()
    }
}

fn delimiter(ch: char, bottom: i16) -> TallShape {
    TallShape {
        top: 40,
        bottom,
        sign: TallSign::Delimiter(ch),
    }
}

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
fn a_word_with_a_mathematical_subscript_belongs_to_the_formula() {
    let mut page = Page::default();
    let end = page.set("Dist", 100.0, 100.0, 10.0, false);
    page.set("H", end, 98.5, 7.0, true);
    let end = page.set("(u,v)", end + 3.5, 100.0, 10.0, true);
    page.set("is", end + 3.5, 100.0, 10.0, false);
    assert_eq!(page.formulas(), ["\\mathrm{Dist}_{H}(u,v)"]);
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

const SUM: TallShape = TallShape {
    top: 0,
    bottom: -1400,
    sign: TallSign::Operator('\u{2211}'),
};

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
fn a_bold_letter_keeps_its_weight_under_an_accent() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 60.0, 65.0)]);
    page.place("d\u{302}", &[('d', 100.0, 105.6)], 100.0, 10.0, false);
    page.style(|span| span.bold = true);
    assert_eq!(page.formulas(), ["x", "\\hat{\\mathbf{d}}"]);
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
fn an_operator_hung_from_the_row_it_opens_takes_its_limit() {
    let mut page = Page::default();
    page.signs(109.5, 10.0, &[('\u{2211}', 100.0, 114.4)]);
    page.signs(89.0, 7.0, &[('i', 106.2, 108.2)]);
    page.signs(100.0, 10.0, &[('x', 116.0, 121.0)]);
    assert_eq!(page.formulas(), ["\\sum_{i}x"]);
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
fn a_unit_raised_to_a_power_is_a_word_with_an_exponent() {
    let mut page = Page::default();
    page.set("day", 100.0, 100.0, 10.0, false);
    page.signs(103.6, 7.0, &[('\u{2212}', 115.0, 121.0)]);
    page.place("1", &[('1', 121.0, 124.5)], 103.6, 7.0, false);
    assert_eq!(page.formulas(), ["\\mathrm{day}^{-1}"]);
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
fn a_bracket_raised_to_a_capital_belongs_to_the_formula() {
    let mut page = Page::default();
    page.place("(", &[('(', 100.0, 103.9)], 100.0, 10.0, false);
    page.signs(100.0, 10.0, &[('\u{B7}', 103.9, 106.7)]);
    page.place(")", &[(')', 106.7, 110.6)], 100.0, 10.0, false);
    page.place("H", &[('H', 110.6, 115.6)], 103.6, 7.0, false);
    assert_eq!(page.formulas(), ["(\\cdot)^{\\mathrm{H}}"]);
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
fn a_word_with_a_hyphen_stays_whole_as_an_index() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('L', 100.0, 106.8)]);
    page.set("cross-entropy", 106.8, 98.5, 7.0, false);
    assert_eq!(page.formulas(), ["L_{\\text{cross-entropy}}"]);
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
fn a_label_stands_on_one_side_of_its_sign() {
    let mut page = Page::default();
    page.set("max", 100.0, 100.0, 10.0, false);
    page.set("enc", 102.25, 96.9, 7.0, true);
    page.signs(100.0, 7.0, &[('\u{02C6}', 104.0, 107.0)]);
    let texts = page.texts().concat();
    assert_eq!(texts.matches('n').count(), 1, "{texts}");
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
fn a_rule_between_two_cells_parts_their_formulas() {
    let mut page = Page::default();
    for (x, index) in [(100.0, '1'), (122.9, '2'), (145.8, '3')] {
        page.signs(100.0, 12.0, &[('a', x, x + 6.0)]);
        page.signs(98.0, 8.0, &[(index, x + 6.0, x + 10.5)]);
    }
    page.wall(116.7, 82.0, 96.4);
    page.wall(116.7, 96.4, 110.8);
    page.wall(139.6, 82.0, 110.8);
    assert_eq!(page.formulas(), ["a_{1}", "a_{2}", "a_{3}"]);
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
fn two_lines_over_a_letter_are_both_kept() {
    let mut page = Page::default();
    page.signs(100.0, 10.0, &[('x', 100.0, 105.7)]);
    page.bar(100.0, 105.7, 106.0);
    page.bar(100.0, 105.7, 108.0);
    assert_eq!(page.formulas(), ["\\overline{\\overline{x}}"]);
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
fn a_staircase_of_letters_does_not_nest_without_end() {
    let mut page = Page::default();
    for step in 0..4000 {
        page.signs(
            20.0,
            10.0,
            &[('x', 6.0 * step as f64, 6.0 * step as f64 + 5.0)],
        );
    }
    for step in 0..3900 {
        let x = 100.0 + 2.5 * step as f64;
        page.signs(200.0 + 1.5 * step as f64, 5.0, &[('x', x, x + 2.5)]);
    }
    let letters: usize = page
        .read()
        .iter()
        .map(|span| span.text.chars().count())
        .sum();
    assert_eq!(letters, 7900);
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
fn a_sum_drawn_larger_than_its_text_leaves_the_rows_around_it_alone() {
    let mut page = Page::default();
    page.set("the words of the row above", 60.0, 109.5, 8.0, false);
    page.set("the words of the row below", 60.0, 90.5, 8.0, false);
    let shape = TallShape {
        top: 0,
        bottom: -1000,
        sign: TallSign::Operator('\u{2211}'),
    };
    page.tall('\u{2211}', (100.0, 110.5), 107.0, shape);
    page.signs(104.5, 6.0, &[('n', 110.6, 114.8)]);
    page.signs(96.5, 6.0, &[('i', 110.6, 112.9)]);
    page.signs(100.0, 8.0, &[('x', 116.2, 120.8)]);
    assert_eq!(page.formulas(), ["\\sum_{i}^{n}x"]);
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

#[test]
fn formulas_on_both_sides_of_a_gutter_are_two() {
    let mut page = Page::default();
    for row in 0..7 {
        let y = 100.0 + 12.0 * f64::from(row);
        if row == 3 {
            page.set("the last", 150.0, y, 10.0, false);
            page.signs(y, 10.0, &[('x', 195.0, 200.0), ('y', 210.0, 215.0)]);
            page.set("is first", 220.0, y, 10.0, false);
        } else {
            page.set("words left", 150.0, y, 10.0, false);
            page.set("words right", 210.0, y, 10.0, false);
        }
    }
    assert_eq!(page.formulas(), ["x", "y"]);

    let mut page = Page::default();
    for y in [76.0, 88.0, 112.0, 124.0] {
        page.set("some words that go on over it", 150.0, y, 10.0, false);
    }
    page.signs(100.0, 10.0, &[('x', 195.0, 200.0), ('y', 210.0, 215.0)]);
    assert_eq!(page.formulas(), ["x\\quad y"]);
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

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.roll(choices.len())]
    }

    fn pick_place<'a>(&mut self, x: &'a mut f64, y: &'a mut f64) -> &'a mut f64 {
        if self.roll(2) == 0 { x } else { y }
    }

    fn scatter(&mut self, glyphs: usize) -> Page {
        let mut page = Page::default();
        for _ in 0..glyphs {
            let mut x = 100.0 + 2.5 * self.roll(60) as f64;
            let mut y = 100.0 + 2.5 * self.roll(24) as f64;
            if self.roll(200) == 0 {
                let nowhere = self.pick(&[f64::NAN, f64::INFINITY, -1e300, 1e300]);
                *self.pick_place(&mut x, &mut y) = nowhere;
            }
            let size = self.pick(&[5.0, 7.0, 10.0]);
            match self.roll(9) {
                0 => page.bar(x, x + 2.5 * self.roll(30) as f64, y),
                1 | 2 => {
                    let sign = self.pick(&[
                        TallSign::Delimiter('('),
                        TallSign::Delimiter('{'),
                        TallSign::Delimiter(']'),
                        TallSign::Operator('\u{2211}'),
                        TallSign::Operator('\u{222B}'),
                        TallSign::Radical,
                        TallSign::Piece('(', PiecePart::Top),
                        TallSign::Piece('(', PiecePart::Extender),
                        TallSign::Piece('(', PiecePart::Bottom),
                    ]);
                    let shape = TallShape {
                        top: 40,
                        bottom: self.pick(&[-960, -1760, -2960]),
                        sign,
                    };
                    page.tall('(', (x, x + 5.0), y, shape);
                }
                3 | 4 => {
                    let sign = self.pick(&[
                        '=', '+', '\u{2212}', '(', ')', '|', ',', '.', '\u{2208}', '\u{2192}',
                        '\u{221A}', '\u{02C6}', '\u{00AF}', '\u{2032}',
                    ]);
                    page.signs(y, size, &[(sign, x, x + 0.6 * size)]);
                }
                5 => {
                    page.set("where it is", x, y, size, false);
                }
                _ => {
                    let letters = self.pick(&["x", "i", "ab", "12", "max", "\u{3B1}"]);
                    let math = self.roll(3) > 0;
                    page.set(letters, x, y, size, math);
                }
            }
        }
        page
    }
}

#[test]
fn no_layout_loses_or_doubles_a_letter() {
    let letters = |spans: &[TextSpanOut]| {
        let mut letters: Vec<char> = spans
            .iter()
            .flat_map(|span| span.text.chars())
            .map(|ch| oximd_core::raised_digit(ch).unwrap_or(ch))
            .filter(char::is_ascii_alphanumeric)
            .collect();
        letters.sort_unstable();
        letters
    };
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    for round in 0..4000 {
        let glyphs = 1 + dice.roll(40);
        let page = dice.scatter(glyphs);
        let before = letters(&page.spans);
        let read = page.read();
        let shown: Vec<_> = read.iter().map(|span| (&span.text, &span.tex)).collect();
        assert_eq!(letters(&read), before, "page {round}: {shown:?}");
        for tex in read.iter().filter_map(|span| span.tex.as_deref()) {
            let mut depth = 0;
            for (at, brace) in tex.match_indices(['{', '}']) {
                if !tex[..at].ends_with('\\') {
                    depth += if brace == "{" { 1 } else { -1 };
                }
                assert!(depth >= 0, "page {round}: {tex}");
            }
            assert_eq!(depth, 0, "page {round}: {tex}");
        }
    }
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
