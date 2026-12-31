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
mod tests;
