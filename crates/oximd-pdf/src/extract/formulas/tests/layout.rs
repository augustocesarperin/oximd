use super::*;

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
