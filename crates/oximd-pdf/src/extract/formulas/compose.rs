use oximd_core::is_relation;

use super::letters::is_a_compound_hyphen;
use super::runs::bracket;
use super::scripts::{Parent, Side, script_parents};
use super::*;

#[derive(Clone, Debug, Default)]
pub(super) struct Composed {
    pub(super) tex: String,
    pub(super) plain: String,
    pub(super) operand: String,
    pub(super) base: f64,
    pub(super) size: f64,
}

pub(super) fn compose(items: Vec<Item>) -> Composed {
    compose_nested(items, 0)
}

pub(super) fn compose_read(items: Vec<Item>, parents: &[Parent]) -> Composed {
    compose_row(items, parents, 0)
}

const MAX_NESTED_SCRIPTS: usize = 6;

fn compose_nested(mut items: Vec<Item>, depth: usize) -> Composed {
    items.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let order: Vec<usize> = (0..items.len()).collect();
    let parents = if depth < MAX_NESTED_SCRIPTS {
        script_parents(&items, &order)
    } else {
        vec![None; items.len()]
    };
    compose_row(items, &parents, depth)
}

fn compose_row(items: Vec<Item>, parents: &[Parent], depth: usize) -> Composed {
    if items.is_empty() {
        return Composed::default();
    }
    let mut scripts: Vec<[Vec<usize>; 2]> = vec![[Vec::new(), Vec::new()]; items.len()];
    for index in 0..items.len() {
        let mut link = parents[index];
        while let Some((parent, side)) = link {
            if parents[parent].is_none() {
                scripts[parent][usize::from(side == Side::Sup)].push(index);
                break;
            }
            link = parents[parent];
        }
    }
    let roots: Vec<usize> = (0..items.len())
        .filter(|&index| parents[index].is_none())
        .collect();
    let size = size_of_operands(&items, &roots);
    let base = baseline(&items, &roots, size);
    let mut pieces: Vec<Piece> = Vec::new();
    let mut plain = String::new();
    let mut operand = String::new();
    let mut position = 0;
    let mut previous_end: Option<f64> = None;
    let mut previous_spacing = Spacing::Other;
    let mut after_a_name = false;
    let mut after_a_letter = false;
    let mut after_a_formula = false;
    while position < roots.len() {
        let first = &items[roots[position]];
        let mut end = position + 1;
        let hyphenated = opens_a_hyphenated_word(&items, &roots[position..]);
        if is_word_letter(first) || hyphenated {
            while end < roots.len()
                && (is_word_letter(&items[roots[end]])
                    && items[roots[end]].bold == first.bold
                    && items[roots[end]].mono == first.mono
                    && items[roots[end]].x0 - items[roots[end - 1]].x1 <= LETTER_GAP_EM * size
                    || end >= position + 2 && is_a_compound_hyphen(&items, &roots, end))
            {
                end += 1;
            }
        }
        let unit = &roots[position..end];
        let spacing = spacing_of(&items, unit);
        let mut space = Space::None;
        if let Some(previous) = previous_end {
            let gap = first.x0 - previous;
            let beside_a_formula = after_a_formula || is_built(first);
            let word_space = match (previous_spacing, spacing) {
                (Spacing::Other, _) | (_, Spacing::Other) => f64::INFINITY,
                (Spacing::Ordinary, Spacing::Ordinary) if beside_a_formula => f64::INFINITY,
                (Spacing::Ordinary | Spacing::Word, Spacing::Ordinary)
                    if after_a_name
                        && bracket(first) == Some(true)
                        && !(after_a_letter && holds_a_relation(&items, &roots[position..])) =>
                {
                    ARGUMENT_SPACE_EM
                }
                (Spacing::Ordinary, Spacing::Ordinary) => LETTER_SPACE_EM,
                _ => WORD_SPACE_EM,
            };
            space = if gap >= 1.6 * size {
                Space::DoubleQuad
            } else if gap >= QUAD_EM * size {
                Space::Quad
            } else if gap >= word_space * size {
                Space::Word
            } else {
                Space::None
            };
            let seen = if beside_a_formula {
                GLUED_EM
            } else {
                LETTER_GAP_EM
            };
            if gap >= seen * size {
                plain.push(' ');
                operand.push(' ');
            }
        }
        previous_spacing = spacing;
        after_a_formula = is_built(first);
        let (mut tex, unit_plain) = unit_tex(&items, unit);
        let word = (unit.len() > 1 && (hyphenated || tex.starts_with("\\mathrm{")))
            .then(|| unit_plain.clone());
        plain.push_str(&unit_plain);
        operand.push_str(&unit_plain);
        for (at, [subs, sups]) in script_stacks(&items, unit, &scripts)
            .into_iter()
            .enumerate()
        {
            if at > 0 {
                tex.push_str("{}");
            }
            if !subs.is_empty() {
                let sub = compose_nested(subs, depth + 1);
                tex.push_str(&format!("_{{{}}}", sub.tex));
                plain.push_str(&sub.plain);
                operand.push_str(&format!("_{{{}}}", sub.operand));
            }
            if !sups.is_empty() {
                let sup = compose_nested(sups, depth + 1);
                if sup.tex.chars().all(|ch| ch == '\'') {
                    tex.push_str(&sup.tex);
                } else {
                    tex.push_str(&format!("^{{{}}}", sup.tex));
                }
                plain.push_str(&sup.plain);
                operand.push_str(&raised(&sup.operand));
            }
        }
        previous_end = Some(
            unit.iter()
                .flat_map(|&index| {
                    std::iter::once(index)
                        .chain(scripts[index][0].iter().chain(&scripts[index][1]).copied())
                })
                .map(|index| items[index].x1)
                .fold(f64::NEG_INFINITY, f64::max),
        );
        let has_scripts = unit
            .iter()
            .any(|&index| !scripts[index].iter().all(Vec::is_empty));
        after_a_letter = first.kind == Kind::Letter && unit.len() == 1;
        after_a_name = first.kind == Kind::Letter && has_scripts || after_a_letter;
        pieces.push(Piece {
            space,
            tex,
            word: word.filter(|_| !has_scripts),
        });
        position = end;
    }
    Composed {
        tex: tex_of_pieces(&pieces),
        plain,
        operand,
        base,
        size,
    }
}

fn holds_a_relation(items: &[Item], opened: &[usize]) -> bool {
    let mut depth = 0;
    for &index in opened {
        let item = &items[index];
        match bracket(item) {
            Some(true) => depth += 1,
            Some(false) => depth -= 1,
            None if item.kind == Kind::Sign && is_relation(item.first_char()) => return true,
            None => {}
        }
        if depth == 0 {
            return false;
        }
    }
    false
}

const LETTER_SPACE_EM: f64 = 0.24;
const ARGUMENT_SPACE_EM: f64 = 0.35;

#[derive(Clone, Copy, PartialEq)]
enum Space {
    None,
    Word,
    Quad,
    DoubleQuad,
}

struct Piece {
    space: Space,
    tex: String,
    word: Option<String>,
}

fn tex_of_pieces(pieces: &[Piece]) -> String {
    let mut tex = String::new();
    let mut at = 0;
    while at < pieces.len() {
        let piece = &pieces[at];
        let words = pieces[at..]
            .iter()
            .enumerate()
            .take_while(|(next, piece)| {
                piece.word.is_some() && (*next == 0 || piece.space == Space::Word)
            })
            .count();
        let end = at + words.max(1);
        let is_spaced_before = piece.space == Space::Word && !tex.is_empty();
        let is_spaced_after = pieces
            .get(end)
            .is_some_and(|next| next.space == Space::Word);
        match piece.space {
            Space::DoubleQuad => push_tex(&mut tex, "\\qquad"),
            Space::Quad => push_tex(&mut tex, "\\quad"),
            Space::Word if words == 0 && !tex.ends_with(" }") => push_tex(&mut tex, "~"),
            _ => {}
        }
        if words > 1 || words == 1 && (is_spaced_before || is_spaced_after) {
            let phrase: Vec<&str> = pieces[at..end]
                .iter()
                .filter_map(|piece| piece.word.as_deref())
                .collect();
            let [before, after] =
                [is_spaced_before, is_spaced_after].map(|spaced| if spaced { " " } else { "" });
            tex.push_str(&format!("\\text{{{before}{}{after}}}", phrase.join(" ")));
        } else {
            push_tex(&mut tex, &piece.tex);
        }
        at = end;
    }
    tex
}

fn is_built(item: &Item) -> bool {
    matches!(item.kind, Kind::Formula | Kind::Delimiter)
}

fn opens_a_hyphenated_word(items: &[Item], roots: &[usize]) -> bool {
    let [hyphen, letter, next, ..] = roots else {
        return false;
    };
    let (hyphen, letter, next) = (&items[*hyphen], &items[*letter], &items[*next]);
    let glued = |a: &Item, b: &Item| b.x0 - a.x1 <= LETTER_GAP_EM * a.size;
    !hyphen.math
        && matches!(hyphen.plain.as_str(), "-" | "\u{2010}")
        && is_word_letter(letter)
        && is_word_letter(next)
        && !letter.mono
        && glued(hyphen, letter)
        && glued(letter, next)
}

fn script_stacks(
    items: &[Item],
    unit: &[usize],
    scripts: &[[Vec<usize>; 2]],
) -> Vec<[Vec<Item>; 2]> {
    let mut own: Vec<(usize, &Item)> = unit
        .iter()
        .flat_map(|&index| scripts[index].iter().enumerate())
        .flat_map(|(side, members)| members.iter().map(move |&member| (side, &items[member])))
        .collect();
    own.sort_by(|(_, a), (_, b)| a.x0.total_cmp(&b.x0));
    let may_be_staggered = items[unit[0]].kind != Kind::Integral;
    let mut stacks: Vec<[Vec<Item>; 2]> = vec![Default::default()];
    let mut ends = [f64::NEG_INFINITY; 2];
    for (side, item) in own {
        let last = stacks.len() - 1;
        let starts_over = may_be_staggered
            && stacks[last][side].is_empty()
            && !stacks[last][1 - side].is_empty()
            && item.x0 >= ends[1 - side] + 0.02 * item.size;
        if starts_over {
            stacks.push(Default::default());
            ends = [f64::NEG_INFINITY; 2];
        }
        ends[side] = ends[side].max(item.x1);
        let last = stacks.len() - 1;
        stacks[last][side].push(item.clone());
    }
    stacks
}

fn raised(script: &str) -> String {
    let digit = |ch: char| {
        "\u{2070}\u{B9}\u{B2}\u{B3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}"
            .chars()
            .nth(ch.to_digit(10)? as usize)
    };
    if script.chars().all(|ch| ch == '\u{2032}') {
        return script.to_string();
    }
    script
        .chars()
        .map(digit)
        .collect::<Option<String>>()
        .unwrap_or_else(|| format!("^{{{script}}}"))
}

fn size_of_operands(items: &[Item], roots: &[usize]) -> f64 {
    let largest = |wanted: fn(&Item) -> bool| {
        roots
            .iter()
            .map(|&index| &items[index])
            .filter(|item| wanted(item))
            .map(|item| item.size)
            .reduce(f64::max)
    };
    largest(|item| matches!(item.kind, Kind::Letter | Kind::Digit | Kind::Formula))
        .or_else(|| largest(|_| true))
        .unwrap_or_default()
}

fn baseline(items: &[Item], roots: &[usize], size: f64) -> f64 {
    let mut bases: Vec<f64> = roots
        .iter()
        .map(|&index| &items[index])
        .filter(|item| item.size >= 0.9 * size && !item.tall && item.kind != Kind::Accent)
        .map(|item| item.base)
        .collect();
    if bases.is_empty() {
        bases = roots.iter().map(|&index| items[index].base).collect();
    }
    bases.sort_by(f64::total_cmp);
    bases[bases.len() / 2]
}

#[derive(Clone, Copy)]
enum Spacing {
    Word,
    Ordinary,
    Other,
}

fn spacing_of(items: &[Item], unit: &[usize]) -> Spacing {
    let first = &items[unit[0]];
    if unit.len() > 1 {
        let word: String = unit
            .iter()
            .map(|&index| items[index].plain.as_str())
            .collect();
        return if OPERATOR_NAMES.contains(&word.as_str()) && !first.italic {
            Spacing::Other
        } else {
            Spacing::Word
        };
    }
    match first.kind {
        Kind::Letter | Kind::Digit | Kind::Formula => Spacing::Ordinary,
        Kind::Sign | Kind::Delimiter
            if matches!(first.first_char(), '(' | ')' | '[' | ']' | '{' | '}' | '|') =>
        {
            Spacing::Ordinary
        }
        _ => Spacing::Other,
    }
}

pub(super) fn is_word_letter(item: &Item) -> bool {
    item.mono || item.is_text_letter() && item.plain.chars().all(|ch| ch.is_ascii_alphabetic())
}

fn is_a_product_of_two(word: &str) -> bool {
    word.chars().count() == 2 && word.contains(char::is_lowercase)
}

fn unit_tex(items: &[Item], unit: &[usize]) -> (String, String) {
    let first = &items[unit[0]];
    if is_word_letter(first) || unit.len() > 1 {
        let word: String = unit
            .iter()
            .map(|&index| items[index].plain.as_str())
            .collect();
        let tex = if first.mono {
            format!("\\texttt{{{}}}", oximd_core::escaped_text(&word))
        } else if word.contains(['-', '\u{2010}']) {
            let style = match (first.bold, first.italic) {
                (true, _) => "textbf",
                (_, true) => "textit",
                _ => "text",
            };
            format!("\\{style}{{{word}}}")
        } else if first.bold {
            format!("\\mathbf{{{word}}}")
        } else if first.italic && unit.len() > 1 && !is_a_product_of_two(&word) {
            format!("\\mathit{{{word}}}")
        } else if word == "mod" {
            "\\bmod".to_string()
        } else if matches!(word.as_str(), "Re" | "Im" | "tr") {
            format!("\\operatorname{{{word}}}")
        } else if OPERATOR_NAMES.contains(&word.as_str()) {
            format!("\\{word}")
        } else if first.italic {
            word.clone()
        } else {
            format!("\\mathrm{{{word}}}")
        };
        return (tex, word);
    }
    let tex = match first.kind {
        Kind::Accent => format!("{}{{}}", first.tex),
        Kind::Letter | Kind::Digit => {
            let letter = match first.bold {
                true if first.tex.starts_with('\\') => format!("\\boldsymbol{{{}}}", first.tex),
                true => format!("\\mathbf{{{}}}", first.tex),
                false => first.tex.clone(),
            };
            marks_of(&first.plain)
                .into_iter()
                .filter_map(oximd_core::tex_accent)
                .fold(letter, |letter, accent| format!("{accent}{{{letter}}}"))
        }
        _ => first.tex.clone(),
    };
    (tex, first.plain.clone())
}

pub(super) fn push_tex(tex: &mut String, piece: &str) {
    let name_end = tex.trim_end_matches(|ch: char| ch.is_ascii_alphabetic());
    let ends_in_command = name_end.len() < tex.len() && name_end.ends_with('\\');
    if ends_in_command && piece.starts_with(char::is_alphabetic) {
        tex.push(' ');
    }
    tex.push_str(piece);
}
