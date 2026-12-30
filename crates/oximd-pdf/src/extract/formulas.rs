use oximd_core::OPERATOR_NAMES;
use rustc_hash::{FxHashMap, FxHashSet};
use unicode_normalization::char::decompose_canonical;

use super::*;
use crate::unicode::{PiecePart, TallShape, TallSign, is_integral};

mod accents;
mod arrays;
mod bars;
mod compose;
mod labels;
mod letters;
mod rules;
mod runs;
mod scripts;
mod signs;
mod stretched;
mod structures;
#[cfg(test)]
mod tests;

use compose::Composed;
use rules::Bar;
pub(super) use rules::Rules;
use runs::{formula_runs, signs_of_prose};

#[derive(Clone, Debug)]
pub(super) struct FormulaGlyph {
    pub(super) seq: usize,
    pub(super) text: String,
    pub(super) x0: f64,
    pub(super) x1: f64,
    pub(super) y: f64,
    pub(super) size: f64,
    pub(super) slanted: bool,
    pub(super) from_symbol: bool,
    pub(super) tall: Option<TallShape>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Letter,
    Digit,
    Sign,
    Operator,
    Integral,
    Delimiter,
    Radical,
    Accent,
    Piece(PiecePart),
    Formula,
    NoteMark,
}

#[derive(Clone, Debug)]
struct Item {
    tex: String,
    plain: String,
    x0: f64,
    x1: f64,
    base: f64,
    bottom: f64,
    top: f64,
    size: f64,
    kind: Kind,
    math: bool,
    bold: bool,
    italic: bool,
    mono: bool,
    family: u64,
    smallest: bool,
    tall: bool,
    glyphs: Vec<usize>,
}

impl Item {
    fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    fn center(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }

    fn first_char(&self) -> char {
        self.plain.chars().next().unwrap_or(' ')
    }

    fn is_text_letter(&self) -> bool {
        self.kind == Kind::Letter && !self.math
    }
}

struct Formula {
    composed: Composed,
    x0: f64,
    x1: f64,
    glyphs: Vec<usize>,
}

impl Formula {
    fn span(self, first: &TextSpanOut) -> TextSpanOut {
        TextSpanOut {
            text: self.composed.plain,
            x: self.x0,
            ink_x: self.x0,
            ink_end_x: self.x1,
            leading_space: 0.0,
            y: self.composed.base,
            level: self.composed.base,
            end_x: self.x1,
            end_y: self.composed.base,
            sideways: None,
            callout: false,
            size: self.composed.size,
            bold: false,
            italic: false,
            monospace: false,
            math: true,
            family: first.family,
            unmapped_subset: None,
            invisible: false,
            clipped: first.clipped,
            mcid: first.mcid,
            seq: first.seq,
            tex: Some(self.composed.tex),
            blanks: Vec::new(),
        }
    }
}

const AXIS_HEIGHT_EM: f64 = 0.25;
const INTEGRAL_SCRIPT_REACH_EM: f64 = 1.0;
const SCRIPT_MAX_RATIO: f64 = 0.9;
const TEXT_LOOK_BACK_EM: f64 = 3.0;
const RUN_MAX_GAP_EM: f64 = 1.2;
const SIGN_JOIN_GAP_EM: f64 = 0.35;
const LETTER_JOIN_GAP_EM: f64 = 0.2;
const LETTER_GAP_EM: f64 = 0.15;
const SMALLEST_SCRIPT_MAX_RATIO: f64 = 0.66;
const GLUED_EM: f64 = 0.06;
const CLOSING_SIGNS: [char; 12] = [
    ')', ']', '}', ',', '.', ';', ':', '-', '\u{2010}', '\u{2019}', '\'', '"',
];
const OPENING_SIGNS: [char; 6] = ['(', '[', '{', '-', '\u{2010}', '\u{2018}'];

const WEAK_SIGNS: [char; 18] = [
    '\u{2212}', '-', '\u{2032}', '\u{2022}', '\u{2020}', '\u{2021}', '\u{00A7}', '\u{00B6}',
    '\u{2217}', '\u{00B7}', '\u{2026}', '\u{2013}', '\u{2014}', '*', ',', '.', ';', ':',
];
const OPERATOR_JOIN_GAP_EM: f64 = 0.6;
const PUNCTUATION: [char; 4] = [',', '.', ';', ':'];
const COLON_OF_A_MAP_GAP_EM: f64 = 0.08;
const THIN_SPACE_EM: f64 = 0.2;
const WORD_SPACE_EM: f64 = 0.2;
const QUAD_EM: f64 = 0.8;

pub(super) fn read_formulas(spans: &mut Vec<TextSpanOut>, glyphs: &[FormulaGlyph], rules: &Rules) {
    let offsets = glyph_offsets(spans, glyphs);
    let Some((mut items, code)) = atoms(spans, glyphs, &offsets, &rules.bars) else {
        return;
    };
    structures::fold(&mut items, rules.without_frames());
    let formulas = formula_runs(&items, rules);
    let mut prose = signs_of_prose(&items, &formulas);
    prose.extend(code.into_iter().flat_map(|item| item.glyphs));
    let of_formulas: FxHashSet<usize> = glyphs
        .iter()
        .enumerate()
        .filter(|(index, _)| !prose.contains(index))
        .map(|(_, glyph)| glyph.seq)
        .collect();
    let set_in_prose: FxHashSet<usize> = prose
        .iter()
        .map(|&index| glyphs[index].seq)
        .filter(|seq| !of_formulas.contains(seq))
        .collect();
    for span in spans.iter_mut() {
        span.math &= !set_in_prose.contains(&span.seq);
    }
    if !formulas.is_empty() {
        splice(spans, glyphs, &offsets, formulas);
    }
}

fn glyph_offsets(spans: &[TextSpanOut], glyphs: &[FormulaGlyph]) -> Vec<Option<(usize, usize)>> {
    let by_seq: FxHashMap<usize, usize> = spans
        .iter()
        .enumerate()
        .map(|(index, span)| (span.seq, index))
        .collect();
    let mut offsets = vec![None; glyphs.len()];
    let mut start = 0;
    while start < glyphs.len() {
        let seq = glyphs[start].seq;
        let end = start
            + glyphs[start..]
                .iter()
                .take_while(|glyph| glyph.seq == seq)
                .count();
        if let Some(&span) = by_seq.get(&seq) {
            let text = spans[span].text.as_str();
            let mut at = 0;
            let mut found = Vec::with_capacity(end - start);
            for index in start..end {
                let glyph = &glyphs[index];
                if index > start && is_drawn_over(&glyphs[index - 1], glyph) {
                    found.push(None);
                    continue;
                }
                at += text[at..].len() - text[at..].trim_start().len();
                let shown = if text[at..].starts_with(glyph.text.as_str()) {
                    Some(glyph.text.len())
                } else {
                    composed_with(&text[at..], &glyph.text)
                };
                match shown {
                    Some(length) => {
                        let marks: usize = text[at + length..]
                            .chars()
                            .take_while(|&ch| is_combining_mark(ch) && ch != NEGATION_SLASH)
                            .map(char::len_utf8)
                            .sum();
                        found.push(Some((at, at + length + marks)));
                        at += length + marks;
                    }
                    None if is_an_accent(&glyph.text) => found.push(None),
                    None => break,
                }
            }
            if found.len() == end - start && text[at..].trim().is_empty() {
                offsets[start..end].copy_from_slice(&found);
            }
        }
        start = end;
    }
    offsets
}

fn is_drawn_over(before: &FormulaGlyph, glyph: &FormulaGlyph) -> bool {
    let mark = |ch: char| before.text.chars().eq([ch]);
    glyph.text == "\u{2192}" && (mark(MAPS_TO) || mark(HOOKED_ARROW))
}

fn negated(sign: char, tex: &str) -> String {
    unicode_normalization::char::compose(sign, NEGATION_SLASH)
        .map(|ch| tex_of(&ch.to_string()))
        .filter(|command| command.starts_with('\\'))
        .unwrap_or_else(|| format!("\\not{tex}"))
}

fn is_combining_mark(ch: char) -> bool {
    matches!(ch, '\u{0300}'..='\u{036F}' | '\u{20D0}'..='\u{20FF}')
}

pub(super) fn is_an_accent(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|ch| accent_command(ch, true).is_some() || is_combining_mark(ch))
        && chars.next().is_none()
}

fn composed_with(text: &str, glyph: &str) -> Option<usize> {
    let shown = text.chars().next()?;
    let mut glyph_chars = glyph.chars();
    let letter = glyph_chars.next()?;
    if glyph_chars.next().is_some() {
        return None;
    }
    let mut parts = Vec::new();
    decompose_canonical(shown, |part| parts.push(part));
    (parts.len() > 1
        && parts[0] == letter
        && parts[1..].iter().all(|&part| is_combining_mark(part)))
    .then(|| shown.len_utf8())
}

fn atoms(
    spans: &[TextSpanOut],
    glyphs: &[FormulaGlyph],
    offsets: &[Option<(usize, usize)>],
    bars: &[Bar],
) -> Option<(Vec<Item>, Vec<Item>)> {
    let by_seq: FxHashMap<usize, &TextSpanOut> =
        spans.iter().map(|span| (span.seq, span)).collect();
    let body = most_common_size(glyphs);
    let smallest = SMALLEST_SCRIPT_MAX_RATIO * body;
    let mut items = Vec::new();
    for (index, glyph) in glyphs.iter().enumerate() {
        let Some(span) = by_seq.get(&glyph.seq) else {
            continue;
        };
        if span.invisible || span.sideways.is_some() {
            continue;
        }
        let Some((start, end)) = offsets[index] else {
            continue;
        };
        if let Some(mut item) = atom(index, glyph, span, &span.text[start..end]) {
            item.smallest = item.size <= smallest;
            if let Some(next) = glyphs.get(index + 1).filter(|next| next.seq == glyph.seq)
                && is_drawn_over(glyph, next)
            {
                item.x1 = item.x1.max(next.x1);
            }
            items.push(item);
        }
    }
    letters::mark_greek(&mut items);
    if !items.iter().any(|item| item.math) {
        return None;
    }
    letters::mark_notes(&mut items, bars, body);
    let code = letters::take_code_rows(&mut items);
    letters::drop_code(&mut items);
    letters::mark_borrowed(&mut items);
    Some((items, code))
}

fn most_common_size(glyphs: &[FormulaGlyph]) -> f64 {
    let mut uses: FxHashMap<u64, usize> = FxHashMap::default();
    for glyph in glyphs {
        *uses.entry((glyph.size * 10.0).round() as u64).or_default() += 1;
    }
    uses.into_iter()
        .max_by_key(|&(size, count)| (count, size))
        .map_or(0.0, |(size, _)| size as f64 / 10.0)
}

fn atom(index: usize, glyph: &FormulaGlyph, span: &TextSpanOut, shown: &str) -> Option<Item> {
    let math = span.math && !span.monospace;
    let text = glyph.text.as_str();
    let first = text.chars().next()?;
    let single = text.chars().nth(1).is_none();
    let size = glyph.size;
    if !(size.is_finite() && size > 0.0 && glyph.x0.is_finite() && glyph.x1.is_finite()) {
        return None;
    }
    let (kind, tex, bottom, top, tall) = match glyph.tall {
        Some(shape) => {
            let bottom = glyph.y + f64::from(shape.bottom) / 1000.0 * size;
            let top = glyph.y + f64::from(shape.top) / 1000.0 * size;
            let (kind, tex) = match shape.sign {
                TallSign::Delimiter(ch) => {
                    (Kind::Delimiter, delimiter_tex(ch, (top - bottom) / size))
                }
                TallSign::Operator(ch) => (
                    operator_kind(ch).unwrap_or(Kind::Operator),
                    tex_of(&ch.to_string()),
                ),
                TallSign::Radical => (Kind::Radical, "\\surd".to_string()),
                TallSign::Piece(ch, part) => (Kind::Piece(part), ch.to_string()),
            };
            (kind, tex, bottom, top, true)
        }
        None => {
            let kind = if single && accent_command(first, math).is_some() {
                Kind::Accent
            } else if text
                .chars()
                .all(|ch| ch.is_alphabetic() || !math && letters::is_unknown_letter(ch))
            {
                Kind::Letter
            } else if single && first.is_ascii_digit() {
                Kind::Digit
            } else if let Some(kind) = single.then(|| operator_kind(first)).flatten() {
                kind
            } else if single && first == '\u{221A}' && math {
                Kind::Radical
            } else {
                Kind::Sign
            };
            let tex = match kind {
                Kind::Accent => accent_command(first, math).unwrap_or_default().to_string(),
                Kind::Radical => "\\surd".to_string(),
                _ if glyph.from_symbol && first == '\u{03C6}' => "\\phi".to_string(),
                _ if glyph.from_symbol && first == '\u{03D5}' => "\\varphi".to_string(),
                _ => tex_of(text),
            };
            let (depth, height) = if kind == Kind::Accent {
                (0.45, 0.75)
            } else {
                ink_reach(oximd_core::unstyled_char(first))
            };
            (
                kind,
                tex,
                glyph.y + depth * size,
                glyph.y + height * size,
                false,
            )
        }
    };
    let is_negated = kind == Kind::Sign
        && marks_of(shown).contains(&NEGATION_SLASH)
        && !marks_of(text).contains(&NEGATION_SLASH);
    Some(Item {
        tex: if is_negated {
            negated(first, &tex)
        } else {
            tex
        },
        plain: shown.to_string(),
        x0: glyph.x0.min(glyph.x1),
        x1: glyph.x0.max(glyph.x1),
        base: glyph.y,
        bottom,
        top,
        size,
        kind,
        math: math || glyph.from_symbol && is_greek(first) && !span.monospace,
        bold: span.bold,
        italic: span.italic || glyph.slanted,
        mono: span.monospace,
        family: span.family,
        smallest: false,
        tall,
        glyphs: vec![index],
    })
}

fn marks_of(shown: &str) -> Vec<char> {
    let mut marks = Vec::new();
    for ch in shown.chars() {
        decompose_canonical(ch, |part| {
            if is_combining_mark(part) {
                marks.push(part);
            }
        });
    }
    marks
}

fn is_greek(ch: char) -> bool {
    matches!(ch,
        '\u{0391}'..='\u{03A9}' | '\u{03B1}'..='\u{03C9}' | '\u{03D0}'..='\u{03F6}'
        | '\u{2126}' | '\u{2206}')
}

fn tex_of(text: &str) -> String {
    oximd_core::tex_of_text(text).trim_end().to_string()
}

fn operator_kind(ch: char) -> Option<Kind> {
    match ch {
        _ if is_integral(ch) => Some(Kind::Integral),
        '\u{220F}'..='\u{2211}' | '\u{22C0}'..='\u{22C3}' | '\u{2A00}'..='\u{2A06}' => {
            Some(Kind::Operator)
        }
        _ => None,
    }
}

fn accent_command(ch: char, math: bool) -> Option<&'static str> {
    Some(match ch {
        '\u{02C6}' => "\\hat",
        '^' if math => "\\widehat",
        '^' => "\\hat",
        '\u{02DC}' => "\\tilde",
        '~' if math => "\\widetilde",
        '~' => "\\tilde",
        '\u{00AF}' | '\u{02C9}' => "\\bar",
        '\u{02D9}' => "\\dot",
        '\u{00A8}' => "\\ddot",
        '\u{02C7}' => "\\check",
        '\u{02D8}' => "\\breve",
        '\u{00B4}' | '\u{02CA}' => "\\acute",
        '`' | '\u{02CB}' => "\\grave",
        '\u{02DA}' => "\\mathring",
        '\u{20D0}' => "\\overset{\\leftharpoonup}",
        '\u{20D1}' => "\\overset{\\rightharpoonup}",
        '\u{20D6}' => "\\overleftarrow",
        '\u{20D7}' => "\\vec",
        '\u{20DB}' => "\\dddot",
        '\u{20DC}' => "\\ddddot",
        '\u{20E1}' => "\\overleftrightarrow",
        _ => return None,
    })
}

const SIZED_DELIMITERS: [&str; 22] = [
    "(",
    ")",
    "[",
    "]",
    "\\{",
    "\\}",
    "|",
    "\\|",
    "/",
    "\\backslash",
    "\\langle",
    "\\rangle",
    "\\lfloor",
    "\\rfloor",
    "\\lceil",
    "\\rceil",
    "\\uparrow",
    "\\downarrow",
    "\\Uparrow",
    "\\Downarrow",
    "\\updownarrow",
    "\\Updownarrow",
];

fn delimiter_tex(ch: char, height: f64) -> String {
    let name = match ch {
        '{' => "\\{".to_string(),
        '}' => "\\}".to_string(),
        '\\' => "\\backslash".to_string(),
        '\u{2016}' => "\\|".to_string(),
        other => oximd_core::tex_symbol(other).map_or_else(|| other.to_string(), str::to_string),
    };
    let size = if height <= 1.05 || !SIZED_DELIMITERS.contains(&name.as_str()) {
        ""
    } else if height <= 1.5 {
        "\\big"
    } else if height <= 2.1 {
        "\\Big"
    } else if height <= 2.7 {
        "\\bigg"
    } else {
        "\\Bigg"
    };
    format!("{size}{name}")
}

fn ink_reach(ch: char) -> (f64, f64) {
    match ch {
        'a' | 'c' | 'e' | 'm' | 'n' | 'o' | 'r' | 's' | 'u' | 'v' | 'w' | 'x' | 'z' => (0.0, 0.45),
        '\u{03B1}' | '\u{03B5}' | '\u{03B9}' | '\u{03BA}' | '\u{03BD}' | '\u{03BF}'
        | '\u{03C0}' | '\u{03C3}' | '\u{03C4}' | '\u{03C5}' | '\u{03C9}' | '\u{03F5}'
        | '\u{03D6}' => (0.0, 0.45),
        'g' | 'p' | 'q' | 'y' => (-0.2, 0.45),
        '\u{03B3}' | '\u{03B7}' | '\u{03BC}' | '\u{00B5}' | '\u{03C1}' | '\u{03C2}'
        | '\u{03C7}' | '\u{03F1}' | '\u{03C6}' => (-0.2, 0.45),
        '\u{03B4}'
        | '\u{03B8}'
        | '\u{03BB}'
        | '\u{03D1}'
        | '\u{2202}'
        | '\u{2126}'
        | '\u{2206}'
        | '\u{0391}'..='\u{03A9}' => (0.0, 0.7),
        'f' | 'j' => (-0.2, 0.7),
        'A'..='Z' | '0'..='9' | 'b' | 'd' | 'h' | 'i' | 'k' | 'l' | 't' => (0.0, 0.7),
        '(' | ')' | '[' | ']' | '{' | '}' | '|' | '/' | '\\' | '\u{27E8}' | '\u{27E9}' => {
            (-0.25, 0.75)
        }
        '=' | '\u{2261}' | '\u{223C}' | '\u{2248}' | '\u{2243}' | '\u{2245}' => (0.1, 0.4),
        '+' | '-' | '\u{2212}' | '\u{00B1}' | '\u{2213}' | '\u{00D7}' | '\u{22C5}' | '\u{00B7}' => {
            (0.0, 0.55)
        }
        '\u{2190}'..='\u{21FF}' | '\u{27F5}'..='\u{27FF}' => (0.0, 0.5),
        '\u{2217}' | '\u{22C6}' => (0.0, 0.5),
        '.' | ',' => (-0.2, 0.12),
        ':' | ';' => (-0.2, 0.43),
        '\'' | '\u{2032}' => (0.3, 0.75),
        _ => (-0.2, 0.7),
    }
}

fn splice(
    spans: &mut Vec<TextSpanOut>,
    glyphs: &[FormulaGlyph],
    offsets: &[Option<(usize, usize)>],
    formulas: Vec<Formula>,
) {
    let mut taken = vec![false; glyphs.len()];
    let mut starts: FxHashMap<usize, Formula> = FxHashMap::default();
    for formula in formulas {
        for &glyph in &formula.glyphs {
            taken[glyph] = true;
        }
        if let Some(&first) = formula.glyphs.iter().min() {
            starts.insert(first, formula);
        }
    }
    let mut shown: FxHashMap<usize, Vec<usize>> = FxHashMap::default();
    for (index, glyph) in glyphs.iter().enumerate() {
        if offsets[index].is_some() {
            shown.entry(glyph.seq).or_default().push(index);
        }
    }
    shown.retain(|_, indices| indices.iter().any(|&index| taken[index]));
    let mut out = Vec::with_capacity(spans.len() + starts.len());
    for span in spans.drain(..) {
        let Some(indices) = shown.get(&span.seq) else {
            out.push(span);
            continue;
        };
        let mut at = 0;
        while at < indices.len() {
            let first = indices[at];
            if taken[first] {
                out.extend(starts.remove(&first).map(|formula| formula.span(&span)));
                at += 1;
                continue;
            }
            let end = at
                + indices[at..]
                    .iter()
                    .take_while(|&&glyph| !taken[glyph])
                    .count();
            let from = at
                .checked_sub(1)
                .and_then(|before| offsets[indices[before]])
                .map_or(0, |(_, to)| to);
            let to = indices
                .get(end)
                .and_then(|&next| offsets[next])
                .map_or(span.text.len(), |(from, _)| from);
            let mut part = span.clone();
            part.text = span.text[from..to].to_string();
            part.blanks
                .retain(|blank| (from + 1..to).contains(&blank.next_byte));
            for blank in &mut part.blanks {
                blank.next_byte -= from;
            }
            if end < indices.len() {
                part.end_x = glyphs[indices[end - 1]].x1;
                part.ink_end_x = part.end_x;
            }
            if at > 0 {
                part.x = glyphs[first].x0;
                part.ink_x = part.x;
                part.leading_space = 0.0;
            }
            out.push(part);
            at = end;
        }
    }
    *spans = out;
}
