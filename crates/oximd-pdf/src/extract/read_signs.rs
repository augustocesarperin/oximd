mod straight;

use std::ops::{Range, RangeInclusive};

use oximd_core::SignShape;

use super::TextSpanOut;
use super::formulas::{self, FormulaGlyph, Rules, is_an_accent};
use super::read_page::{ReadPage, ReadText, TextTurn, span_of};
use crate::unicode::{TallShape, TallSign, is_integral};

const LINE_ABOVE_EM: f64 = 0.93;
const LINE_BELOW_EM: f64 = 0.28;
const LETTER_GAP_EM: RangeInclusive<f64> = -0.3..=0.16;
const SAME_BASE_EM: f64 = 0.1;
const SAME_SIZE: RangeInclusive<f64> = 0.88..=1.14;
const SET_APART_EM: f64 = 0.15;
const SCRIPT_RATIOS: Range<f64> = 0.4..0.86;
const FIRST_SCRIPT: f64 = 0.7;
const SECOND_SCRIPT: f64 = 0.5;
const TWO_SCRIPT_SIZES: f64 = 1.15;
const USUAL_EDGE_OF_SCRIPT_SIZES: f64 = 0.61;
const ROW_REACH_EM: (f64, f64) = (4.0, 0.8);
const SHARED_SIZE: f64 = 0.92;
const MIN_SHARE_OF_LETTERS: f64 = 0.6;
const MIN_LETTERS_OF_A_WORD: usize = 3;
const MIN_LETTERS_OF_AN_UPRIGHT_WORD: usize = 5;
const BAR_ROOM_EM: f64 = 0.1;
const WORD_ROOM_EM: f64 = 0.3;

#[derive(Debug, Clone, PartialEq)]
pub struct ReadSign {
    pub text: String,
    pub shape: SignShape,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub baseline: f64,
    pub bottom: f64,
    pub size: f64,
    pub slanted: bool,
    pub bold: bool,
    pub math: bool,
}

impl ReadSign {
    fn center(&self) -> f64 {
        (self.left + self.right) / 2.0
    }

    fn middle(&self) -> f64 {
        (self.top + self.bottom) / 2.0
    }

    fn width(&self) -> f64 {
        self.right - self.left
    }

    fn is_tall(&self) -> bool {
        self.shape == SignShape::Tall
    }

    fn is_an_integral(&self) -> bool {
        self.is_tall() && self.text.starts_with(is_integral)
    }

    fn is_an_operator(&self) -> bool {
        let is_large = |ch| is_integral(ch) || is_a_large_operator(ch);
        self.is_tall() && self.text.starts_with(is_large)
    }

    fn is_an_accent(&self) -> bool {
        is_an_accent(&self.text)
    }

    fn goes_on_after(&self, before: &Self) -> bool {
        (self.slanted, self.bold, self.math) == (before.slanted, before.bold, before.math)
            && self.stands_right_after(before)
    }

    fn stands_right_after(&self, before: &Self) -> bool {
        let is_a_letter = |sign: &Self| !sign.is_tall() && !sign.is_an_accent();
        is_a_letter(self)
            && is_a_letter(before)
            && LETTER_GAP_EM.contains(&((self.left - before.right) / self.size))
            && (self.baseline - before.baseline).abs() <= SAME_BASE_EM * self.size
            && SAME_SIZE.contains(&(self.size / before.size))
    }

    fn tall_shape(&self) -> Option<TallShape> {
        if !self.is_tall() {
            return None;
        }
        let sign = match self.text.chars().next()? {
            '\u{221A}' => TallSign::Radical,
            ch if is_integral(ch) || is_a_large_operator(ch) => TallSign::Operator(ch),
            ch => TallSign::Delimiter(ch),
        };
        let height = (self.bottom - self.top) / self.size * 1000.0;
        Some(TallShape {
            top: height.clamp(0.0, f64::from(i16::MAX)) as i16,
            bottom: 0,
            sign,
        })
    }
}

fn is_a_large_operator(ch: char) -> bool {
    matches!(ch, '\u{220F}'..='\u{2211}' | '\u{22C0}'..='\u{22C3}' | '\u{2295}' | '\u{2297}')
}

pub(super) fn with_formulas(page: &ReadPage) -> Vec<TextSpanOut> {
    let (mut bars, mut signs): (Vec<ReadSign>, Vec<ReadSign>) = page
        .signs
        .iter()
        .cloned()
        .partition(|sign| sign.shape == SignShape::Bar);
    signs.sort_by(|a, b| a.left.total_cmp(&b.left));
    signs.iter_mut().for_each(straight::as_a_minus);
    let owners = owners(&page.texts, &signs);
    let sizes = settled_sizes(&signs, &page.texts);
    stand_on_their_lines(&mut signs, &owners, &page.texts, &sizes);
    straight::level_rows(&mut signs);
    straight::settle_names(&mut signs);
    straight::pair_fences(&mut signs);
    straight::part_small_fractions(&mut signs, &mut bars);
    straight::join_broken_bars(&mut bars, &signs);
    straight::fit_roots(&mut signs, &mut bars);
    straight::fit_bars(&mut bars, &signs);
    straight::end_integrals_at_their_bars(&mut signs, &bars);
    straight::level_operators(&mut signs, &bars);
    let is_seen_twice: Vec<bool> = page
        .texts
        .iter()
        .map(|text| straight::is_seen_as_a_sign(text, &signs, &bars))
        .collect();

    let mut layout = Layout::new(page.height);
    let mut free: Vec<ReadSign> = Vec::new();
    let mut of_text: Vec<Vec<ReadSign>> = vec![Vec::new(); page.texts.len()];
    for (sign, owner) in signs.into_iter().zip(owners) {
        match owner {
            Some(text) => of_text[text].push(sign),
            None => free.push(sign),
        }
    }
    for ((text, own), is_seen_twice) in page.texts.iter().zip(of_text).zip(is_seen_twice) {
        if text.code || text.turn != TextTurn::Level {
            layout.add_text(text, Vec::new());
        } else if is_seen_twice && !shows_its_letters(&text.text, &own) {
            free.extend(own);
        } else if reads_as_prose(&text.text, &own) {
            let text = in_the_case_seen(text, &own);
            layout.add_text(&text, letters_in_place(&text, &own));
        } else {
            free.extend(own);
        }
    }
    for word in words(free) {
        layout.add_signs(&word);
    }
    layout.with_formulas(&bars, &page.rules)
}

fn owners(texts: &[ReadText], signs: &[ReadSign]) -> Vec<Option<usize>> {
    let mut lines: Vec<usize> = (0..texts.len()).collect();
    lines.retain(|&at| texts[at].turn == TextTurn::Level && !texts[at].code);
    let distance = |sign: &ReadSign, at: usize| {
        let text = &texts[at];
        let (top, bottom) = (
            text.baseline - LINE_ABOVE_EM * text.size,
            text.baseline + LINE_BELOW_EM * text.size,
        );
        let middle = (sign.top + sign.bottom) / 2.0;
        let center = sign.center();
        let aside = (text.left - center).max(center - text.right).max(0.0);
        (aside <= WORD_ROOM_EM * text.size && (top..=bottom).contains(&middle))
            .then(|| aside + (sign.baseline - text.baseline).abs())
    };
    signs
        .iter()
        .map(|sign| {
            lines
                .iter()
                .filter_map(|&at| Some((at, distance(sign, at)?)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(at, _)| at)
        })
        .collect()
}

fn size_of_its_row(signs: &[ReadSign], at: usize) -> f64 {
    let sign = &signs[at];
    let is_near = |other: &&ReadSign| {
        let em = sign.size.max(other.size);
        !other.is_tall()
            && !other.is_an_accent()
            && (other.center() - sign.center()).abs() <= ROW_REACH_EM.0 * em
            && (other.baseline - sign.baseline).abs() <= ROW_REACH_EM.1 * em
    };
    let mut sizes: Vec<f64> = signs
        .iter()
        .filter(is_near)
        .map(|other| other.size)
        .collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    let shared = sizes
        .array_windows()
        .find(|[larger, next]| *next >= SHARED_SIZE * *larger)
        .map(|[larger, next]| (larger + next) / 2.0);
    shared
        .or_else(|| sizes.first().copied())
        .unwrap_or(sign.size)
}

fn edge_between_script_sizes(ratios: impl Iterator<Item = f64>) -> f64 {
    let mut ratios: Vec<f64> = ratios
        .filter(|ratio| SCRIPT_RATIOS.contains(ratio))
        .map(f64::ln)
        .collect();
    ratios.sort_by(f64::total_cmp);
    let spread = |part: &[f64]| {
        let middle = part.iter().sum::<f64>() / part.len() as f64;
        let distances = part.iter().map(|ratio| (ratio - middle).powi(2));
        (middle, distances.sum::<f64>())
    };
    let parted = (1..ratios.len())
        .map(|at| (spread(&ratios[..at]), spread(&ratios[at..])))
        .min_by(|a, b| (a.0.1 + a.1.1).total_cmp(&(b.0.1 + b.1.1)));
    match parted {
        Some(((low, _), (high, _))) if high - low >= TWO_SCRIPT_SIZES.ln() => {
            ((low + high) / 2.0).exp()
        }
        _ => USUAL_EDGE_OF_SCRIPT_SIZES,
    }
}

struct SettledSize {
    of_the_row: f64,
    share: f64,
}

fn settled_sizes(signs: &[ReadSign], texts: &[ReadText]) -> Vec<SettledSize> {
    let rows: Vec<f64> = (0..signs.len())
        .map(|at| size_of_its_row(signs, at))
        .collect();
    let usual = signs.iter().zip(&rows).filter(|(sign, _)| !sign.is_tall());
    let edge = edge_between_script_sizes(usual.map(|(sign, row)| sign.size / row));
    signs
        .iter()
        .zip(rows)
        .map(|(sign, of_the_row)| {
            let ratio = sign.size / of_the_row;
            let share = if sign.is_tall() || ratio >= SCRIPT_RATIOS.end {
                1.0
            } else if ratio >= edge {
                FIRST_SCRIPT
            } else {
                SECOND_SCRIPT
            };
            SettledSize {
                of_the_row: straight::size_of_the_text(sign, of_the_row, texts),
                share,
            }
        })
        .collect()
}

fn stand_on_their_lines(
    signs: &mut [ReadSign],
    owners: &[Option<usize>],
    texts: &[ReadText],
    sizes: &[SettledSize],
) {
    let mut on_line: Vec<(u64, f64)> = Vec::new();
    for ((sign, owner), size) in signs.iter().zip(owners).zip(sizes) {
        if let Some(text) = owner.map(|at| &texts[at])
            && size.share == 1.0
            && !sign.is_tall()
            && !sign.is_an_accent()
        {
            on_line.push((text.baseline.to_bits(), sign.baseline - text.baseline));
        }
    }
    on_line.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for ((sign, owner), size) in signs.iter_mut().zip(owners).zip(sizes) {
        sign.size = size.of_the_row * size.share;
        let Some(text) = owner.map(|at| &texts[at]) else {
            continue;
        };
        let line = text.baseline.to_bits();
        let from = on_line.partition_point(|entry| entry.0 < line);
        let to = on_line.partition_point(|entry| entry.0 <= line);
        let drop = on_line[from..to]
            .get((to - from) / 2)
            .map_or(0.0, |entry| entry.1);
        sign.baseline -= drop;
        sign.top -= drop;
        sign.bottom -= drop;
        if (sign.baseline - text.baseline).abs() <= SAME_BASE_EM / 2.0 * text.size {
            sign.baseline = text.baseline;
        }
        sign.size = text.size * size.share;
    }
}

fn shows_its_letters(text: &str, signs: &[ReadSign]) -> bool {
    let letters = text.trim().chars().count();
    let signs = signs.iter().filter(|sign| !sign.is_an_accent());
    let shown: usize = signs.map(|sign| sign.text.chars().count()).sum();
    shown as f64 >= MIN_SHARE_OF_LETTERS * letters as f64
}

fn reads_as_prose(text: &str, signs: &[ReadSign]) -> bool {
    if !shows_its_letters(text, signs) {
        return true;
    }
    let signs: Vec<&ReadSign> = signs.iter().filter(|sign| !sign.is_an_accent()).collect();
    let base = middle(signs.iter().map(|sign| sign.baseline).collect());
    let size = signs.iter().map(|sign| sign.size).fold(0.0, f64::max);
    let is_set_apart = |sign: &&ReadSign| {
        sign.is_tall()
            || sign.size < SCRIPT_RATIOS.end * size
            || (sign.baseline - base).abs() > SET_APART_EM * size
    };
    if signs.iter().any(is_set_apart) {
        return false;
    }
    let of_formulas = signs.iter().filter(|sign| sign.math).count();
    let slanted = signs.iter().filter(|sign| sign.slanted).count();
    let is_of_letters = |part: &str| !part.is_empty() && part.chars().all(char::is_alphabetic);
    let letters = text.trim().chars().count();
    let is_a_word = text.trim().split('-').all(is_of_letters)
        && (2 * of_formulas < signs.len() && letters >= MIN_LETTERS_OF_A_WORD
            || 2 * slanted < signs.len() && letters >= MIN_LETTERS_OF_AN_UPRIGHT_WORD);
    of_formulas == 0 || is_a_word
}

fn without_loose_spaces(tex: &str) -> String {
    let is_a_word = |group: &str| {
        let name = group
            .strip_prefix("\\mathrm{")
            .and_then(|rest| rest.split('}').next());
        name.is_some_and(|name| name.chars().count() > 1)
    };
    let mut out = String::with_capacity(tex.len());
    for (at, ch) in tex.char_indices() {
        let (before, after) = (&tex[..at], &tex[at + ch.len_utf8()..]);
        let word_before = before.rfind('\\').is_some_and(|from| {
            is_a_word(&before[from..]) && before[from..].find('}') == Some(at - from - 1)
        });
        if ch != '~' || word_before || is_a_word(after) {
            out.push(ch);
            continue;
        }
        let command = before.trim_end_matches(|ch: char| ch.is_ascii_alphabetic());
        if command.ends_with('\\') && after.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            out.push(' ');
        }
    }
    out
}

fn in_the_case_seen(text: &ReadText, signs: &[ReadSign]) -> ReadText {
    let read = text.text.trim();
    let seen: String = signs.iter().map(|sign| sign.text.as_str()).collect();
    let is_the_other_case = !read.is_empty()
        && read.chars().all(char::is_alphabetic)
        && read.to_lowercase() == seen.to_lowercase()
        && read.chars().zip(seen.chars()).all(|(a, b)| a != b);
    if is_the_other_case {
        ReadText {
            text: text.text.replace(read, &seen),
            ..text.clone()
        }
    } else {
        text.clone()
    }
}

fn middle(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let at = values.len() / 2;
    *values.select_nth_unstable_by(at, f64::total_cmp).1
}

struct Letter {
    text: String,
    left: f64,
    right: f64,
}

fn letters_in_place(text: &ReadText, signs: &[ReadSign]) -> Vec<Letter> {
    let letters: Vec<char> = text.text.trim().chars().collect();
    let signs: Vec<&ReadSign> = signs.iter().filter(|sign| !sign.is_an_accent()).collect();
    if signs.len() == letters.len() {
        let in_place = letters.iter().zip(signs).map(|(letter, sign)| Letter {
            text: letter.to_string(),
            left: sign.left,
            right: sign.right,
        });
        return in_place.collect();
    }
    let step = (text.right - text.left) / letters.len().max(1) as f64;
    let spread = letters.iter().enumerate().map(|(at, letter)| Letter {
        text: letter.to_string(),
        left: text.left + at as f64 * step,
        right: text.left + (at + 1) as f64 * step,
    });
    spread.collect()
}

fn words(signs: Vec<ReadSign>) -> Vec<Vec<ReadSign>> {
    let mut signs = signs;
    signs.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut words: Vec<Vec<ReadSign>> = Vec::new();
    for sign in signs {
        let word = words.iter_mut().rev().find(|word| {
            let last = word.last();
            last.is_some_and(|last| sign.goes_on_after(last))
        });
        match word {
            Some(word) => word.push(sign),
            None => words.push(vec![sign]),
        }
    }
    for word in &mut words {
        let base = middle(word.iter().map(|sign| sign.baseline).collect());
        for sign in word {
            sign.baseline = base;
        }
    }
    words
}

struct Layout {
    height: f64,
    spans: Vec<TextSpanOut>,
    glyphs: Vec<FormulaGlyph>,
}

impl Layout {
    fn new(height: f64) -> Self {
        Self {
            height,
            spans: Vec::new(),
            glyphs: Vec::new(),
        }
    }

    fn add_text(&mut self, text: &ReadText, letters: Vec<Letter>) {
        let seq = self.spans.len();
        let glyphs = letters.into_iter().map(|letter| FormulaGlyph {
            seq,
            text: letter.text,
            x0: letter.left,
            x1: letter.right,
            y: self.height - text.baseline,
            size: text.size,
            slanted: false,
            from_symbol: false,
            tall: None,
        });
        self.glyphs.extend(glyphs);
        self.spans.push(span_of(text, self.height, seq));
    }

    fn add_signs(&mut self, word: &[ReadSign]) {
        let (Some(first), Some(last)) = (word.first(), word.last()) else {
            return;
        };
        let seq = self.spans.len();
        let text = ReadText {
            text: word.iter().map(|sign| sign.text.as_str()).collect(),
            left: first.left,
            right: last.right,
            baseline: first.baseline,
            end_baseline: first.baseline,
            size: first.size,
            turn: TextTurn::Level,
            code: false,
        };
        self.spans.push(TextSpanOut {
            bold: first.bold,
            italic: first.slanted,
            math: first.math,
            family: u64::from(first.math),
            ..span_of(&text, self.height, seq)
        });
        let glyphs = word.iter().map(|sign| FormulaGlyph {
            seq,
            text: sign.text.clone(),
            x0: sign.left,
            x1: sign.right,
            y: self.height
                - if sign.is_tall() {
                    sign.bottom
                } else {
                    sign.baseline
                },
            size: sign.size,
            slanted: sign.slanted,
            from_symbol: false,
            tall: sign.tall_shape(),
        });
        self.glyphs.extend(glyphs);
    }

    fn with_formulas(
        mut self,
        bars: &[ReadSign],
        rules: &[(f64, f64, f64, f64)],
    ) -> Vec<TextSpanOut> {
        let bars = bars.iter().map(|bar| {
            let room = BAR_ROOM_EM * bar.size;
            let middle = (bar.top + bar.bottom) / 2.0;
            (bar.left - room, bar.right + room, self.height - middle)
        });
        let upright = rules.iter().filter(|rule| rule.0 == rule.2);
        let walls = upright.map(|rule| (rule.0, self.height - rule.3, self.height - rule.1));
        let rules = Rules::seen(bars, walls);
        formulas::read_formulas(&mut self.spans, &self.glyphs, &rules);
        for tex in self.spans.iter_mut().filter_map(|span| span.tex.as_mut()) {
            *tex = without_loose_spaces(tex);
        }
        self.spans
    }
}

#[cfg(test)]
mod tests {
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
}
