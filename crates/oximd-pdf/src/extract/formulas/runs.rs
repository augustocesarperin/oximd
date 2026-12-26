use oximd_core::{is_binary_operator, is_relation};

use super::compose::compose_read;
use super::letters::{PRODUCT_MAX_LETTERS, is_a_compound_hyphen, is_unknown_letter};
use super::scripts::{Parent, reaches, script_parents};
use super::*;

pub(super) fn formula_runs(items: &[Item], rules: &Rules) -> Vec<Formula> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let parents = script_parents(items, &order);
    let reach = reaches(items, &parents);
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); items.len()];
    for (child, parent) in parents.iter().enumerate() {
        if let Some((parent, _)) = parent {
            children[*parent].push(child);
        }
    }
    let mut roots: Vec<usize> = (0..items.len())
        .filter(|&index| parents[index].is_none())
        .collect();
    roots.sort_by(|&a, &b| {
        items[b]
            .base
            .total_cmp(&items[a].base)
            .then(items[a].x0.total_cmp(&items[b].x0))
    });
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row_base = f64::NAN;
    let mut row_size = 0.0f64;
    for index in roots {
        let item = &items[index];
        match rows.last_mut() {
            Some(row) if (item.base - row_base).abs() <= 0.2 * row_size.max(item.size) => {
                row.push(index);
                row_size = row_size.max(item.size);
            }
            _ => {
                rows.push(vec![index]);
                row_base = item.base;
                row_size = item.size;
            }
        }
    }
    let mut formulas = Vec::new();
    for mut row in rows {
        row.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
        let is_one_cell = |&a: &usize, &b: &usize| {
            let (gap, before) = ((reach[a], items[b].x0), &items[a]);
            !rules.part(gap, before.base, before.size)
                && !lies_between_columns(items, gap, before.base, before.size)
        };
        let runs = row.chunk_by(is_one_cell).flat_map(|cell| {
            row_runs(items, cell, &children, &reach)
                .into_iter()
                .flat_map(move |run| enclosed(items, cell, run))
                .map(move |run| (cell, run))
        });
        for (cell, run) in runs {
            let mut members = Vec::new();
            let mut stack: Vec<usize> = run.clone();
            while let Some(index) = stack.pop() {
                members.push(index);
                stack.extend(children[index].iter().copied());
            }
            let x0 = members
                .iter()
                .map(|&index| items[index].x0)
                .fold(f64::INFINITY, f64::min);
            let x1 = members
                .iter()
                .map(|&index| items[index].x1)
                .fold(f64::NEG_INFINITY, f64::max);
            let glyphs = members
                .iter()
                .flat_map(|&index| items[index].glyphs.iter().copied())
                .collect();
            members.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
            let place: FxHashMap<usize, usize> = members
                .iter()
                .enumerate()
                .map(|(position, &index)| (index, position))
                .collect();
            let read: Vec<Parent> = members
                .iter()
                .map(|&index| {
                    parents[index].and_then(|(parent, side)| {
                        place.get(&parent).map(|&position| (position, side))
                    })
                })
                .collect();
            let mut composed = compose_read(
                members.iter().map(|&index| items[index].clone()).collect(),
                &read,
            );
            composed.tex = oximd_core::without_nested_small_fractions(&composed.tex);
            if !composed.tex.is_empty()
                && holds_math(items, &run, &members)
                && !lacks_an_operand(items, cell, &run, &members)
            {
                formulas.push(Formula {
                    composed,
                    x0,
                    x1,
                    glyphs,
                });
            }
        }
    }
    formulas
}

const COLUMN_MIN_ROWS: usize = 3;
const COLUMN_EDGE_EM: f64 = 1.5;
const GUTTER_MIN_EM: f64 = 0.7;
const ROW_STEP_EM: (f64, f64) = (0.6, 2.5);

fn lies_between_columns(items: &[Item], (left, right): (f64, f64), base: f64, size: f64) -> bool {
    if !(QUAD_EM..=RUN_MAX_GAP_EM).contains(&((right - left) / size)) {
        return false;
    }
    let middle = (left + right) / 2.0;
    let edge = COLUMN_EDGE_EM * size;
    let (least, most) = ROW_STEP_EM;
    let mut rows = [0; 2];
    for way in [1.0, -1.0] {
        let distance = |item: &Item| way * (item.base - base) / size;
        let mut near: Vec<&Item> = items
            .iter()
            .filter(|item| {
                item.x1 >= left - edge && item.x0 <= right + edge && distance(item) > least
            })
            .collect();
        near.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        let mut reached = [0.0; 2];
        for row in near.chunk_by(|a, b| distance(b) - distance(a) <= 0.1) {
            let (before, after): (Vec<&Item>, Vec<&Item>) =
                row.iter().partition(|item| item.center() <= middle);
            let end = before
                .iter()
                .map(|item| item.x1)
                .fold(f64::NEG_INFINITY, f64::max);
            let start = after
                .iter()
                .map(|item| item.x0)
                .fold(f64::INFINITY, f64::min);
            let at = distance(row[0]);
            let last = f64::max(reached[0], reached[1]);
            if start - end < GUTTER_MIN_EM * size || at - last > most {
                break;
            }
            for (column, is_filled) in [!before.is_empty(), !after.is_empty()]
                .into_iter()
                .enumerate()
            {
                if is_filled && at - reached[column] > least {
                    rows[column] += 1;
                    reached[column] = at;
                }
            }
        }
    }
    rows.iter().all(|&rows| rows >= COLUMN_MIN_ROWS)
}

#[derive(Clone, Copy, PartialEq)]
enum Weight {
    Strong,
    Weak(f64),
    Text,
}

pub(super) fn bracket(item: &Item) -> Option<bool> {
    match item.plain.as_str() {
        "(" | "[" | "{" | "\u{27E8}" => Some(true),
        ")" | "]" | "}" | "\u{27E9}" => Some(false),
        _ => None,
    }
}

fn is_an_abbreviation(items: &[Item], row: &[usize]) -> bool {
    let Some(&[first, dot, second, end]) = row.first_chunk::<4>() else {
        return false;
    };
    let is_upright = |index: usize| items[index].is_text_letter() && !items[index].italic;
    let glued = |a: usize, b: usize| items[b].x0 - items[a].x1 <= LETTER_GAP_EM * items[b].size;
    is_upright(first)
        && is_upright(second)
        && items[dot].plain == "."
        && items[end].plain == "."
        && glued(first, dot)
        && glued(dot, second)
        && glued(second, end)
}

fn holds_words(items: &[Item], stretch: &[usize]) -> bool {
    let latin = |ch: char| ch.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&ch);
    let text_letter = |index: usize| items[index].kind == Kind::Letter && !items[index].math;
    if (0..stretch.len()).any(|at| is_an_abbreviation(items, &stretch[at..])) {
        return true;
    }
    let mut at = 0;
    while at < stretch.len() {
        let mut end = at + 1;
        if text_letter(stretch[at]) {
            let size = items[stretch[at]].size;
            while end < stretch.len()
                && text_letter(stretch[end])
                && items[stretch[end]].x0 - items[stretch[end - 1]].x1 <= LETTER_GAP_EM * size
            {
                end += 1;
            }
            let word: String = stretch[at..end]
                .iter()
                .map(|&index| items[index].plain.as_str())
                .collect();
            if end - at > 1 && word.chars().all(latin) && !OPERATOR_NAMES.contains(&word.as_str()) {
                return true;
            }
        }
        at = end;
    }
    false
}

fn enclosed(items: &[Item], row: &[usize], mut run: Vec<usize>) -> Vec<Vec<usize>> {
    run.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let (Some(first), Some(last)) = (
        run.first()
            .and_then(|&index| row.iter().position(|&other| other == index)),
        run.last()
            .and_then(|&index| row.iter().position(|&other| other == index)),
    ) else {
        return vec![run];
    };
    let mut open = Vec::new();
    let mut closing = Vec::new();
    for (position, &index) in run.iter().enumerate() {
        match bracket(&items[index]) {
            Some(true) => open.push(position),
            Some(false) if open.pop().is_none() => closing.push(position),
            _ => {}
        }
    }
    let of_the_text = |position: usize| {
        let item = &items[run[position]];
        item.kind == Kind::Sign && !item.math
    };
    let mut cuts = Vec::new();
    let mut depth = 0usize;
    for at in last + 1..row.len() {
        match bracket(&items[row[at]]) {
            Some(true) => depth += 1,
            Some(false) if depth > 0 => depth -= 1,
            Some(false) => {
                let Some(position) = open.pop() else { break };
                if of_the_text(position) && holds_words(items, &row[last + 1..at]) {
                    cuts.push(position);
                }
            }
            None => {}
        }
    }
    depth = 0;
    let mut closing = closing.into_iter();
    for at in (0..first).rev() {
        match bracket(&items[row[at]]) {
            Some(false) => depth += 1,
            Some(true) if depth > 0 => depth -= 1,
            Some(true) => {
                let Some(position) = closing.next() else {
                    break;
                };
                if of_the_text(position) && holds_words(items, &row[at + 1..first]) {
                    cuts.push(position);
                }
            }
            None => {}
        }
    }
    let is_near = |before: usize, after: usize| {
        let (before, after) = (&items[row[before]], &items[row[after]]);
        after.x0 - before.x1 <= RUN_MAX_GAP_EM * after.size
    };
    if first > 0 && is_near(first - 1, first) {
        cuts.extend(closing.filter(|&position| of_the_text(position)));
    }
    if last + 1 < row.len() && is_near(last, last + 1) {
        cuts.extend(open.into_iter().filter(|&position| of_the_text(position)));
    }
    if cuts.is_empty() {
        return vec![run];
    }
    let mut pieces = vec![Vec::new()];
    for (position, &index) in run.iter().enumerate() {
        if cuts.contains(&position) {
            pieces.push(Vec::new());
        } else if let Some(piece) = pieces.last_mut() {
            piece.push(index);
        }
    }
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

fn lacks_an_operand(items: &[Item], row: &[usize], run: &[usize], members: &[usize]) -> bool {
    let is_a_figure = |&index: &usize| matches!(items[index].kind, Kind::Digit | Kind::Sign);
    if members.len() > run.len() || !run.iter().all(is_a_figure) {
        return false;
    }
    let place =
        |index: Option<&usize>| index.and_then(|index| row.iter().position(|other| other == index));
    let (Some(first), Some(last)) = (place(run.first()), place(run.last())) else {
        return false;
    };
    let joins = |at: usize| {
        let sign = items[row[at]].first_char();
        is_relation(sign) || is_binary_operator(sign)
    };
    let is_near = |before: usize, after: usize| {
        let (before, after) = (&items[row[before]], &items[row[after]]);
        after.x0 - before.x1 <= RUN_MAX_GAP_EM * after.size
    };
    let starts_loose = first > 0
        && is_near(first - 1, first)
        && joins(first)
        && !QUANTITY_PREFIXES.contains(&items[row[first]].first_char());
    let ends_loose = last + 1 < row.len() && is_near(last, last + 1) && joins(last);
    starts_loose || ends_loose
}

const QUANTITY_PREFIXES: [char; 13] = [
    '<', '>', '\u{2264}', '\u{2265}', '\u{2A7D}', '\u{2A7E}', '\u{2248}', '\u{223C}', '\u{00D7}',
    '\u{00B1}', '-', '\u{2212}', '+',
];

const NUMBER_SIGNS: [char; 4] = ['+', '-', '\u{2212}', '\u{00B1}'];

const PROSE_MARKS: [char; 27] = [
    '.', ',', ';', ':', '!', '?', '\'', '"', '(', ')', '[', ']', '{', '}', '\u{27E8}', '\u{27E9}',
    '-', '\u{2010}', '\u{2013}', '\u{2014}', '/', '&', '%', '\u{2022}', '\u{2018}', '\u{2019}',
    '\u{2026}',
];

fn holds_math(items: &[Item], run: &[usize], members: &[usize]) -> bool {
    if members.len() > run.len() {
        return true;
    }
    let mut row = run.to_vec();
    row.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let mut at = 0;
    while at < row.len() {
        let item = &items[row[at]];
        match item.kind {
            Kind::Letter => {
                let mut end = at + 1;
                while end < row.len()
                    && items[row[end]].kind == Kind::Letter
                    && items[row[end]].x0 - items[row[end - 1]].x1 <= LETTER_GAP_EM * item.size
                {
                    end += 1;
                }
                let word: String = row[at..end]
                    .iter()
                    .map(|&index| items[index].plain.as_str())
                    .collect();
                let is_of_one_font = row[at..end]
                    .iter()
                    .all(|&index| items[index].math == item.math);
                if end - at == 1
                    || !is_of_one_font
                    || !word.chars().all(|ch| ch.is_ascii_alphabetic())
                    || OPERATOR_NAMES.contains(&word.as_str())
                {
                    return true;
                }
                at = end;
            }
            Kind::Digit => at += 1,
            Kind::Sign if item.math && item.plain == "{" => return true,
            Kind::Sign if PROSE_MARKS.contains(&item.first_char()) => at += 1,
            _ => return true,
        }
    }
    false
}

pub(super) fn signs_of_prose(items: &[Item], formulas: &[Formula]) -> FxHashSet<usize> {
    let read: FxHashSet<usize> = formulas
        .iter()
        .flat_map(|formula| formula.glyphs.iter().copied())
        .collect();
    let is_beside_another = |sign: &Item| {
        items.iter().any(|other| {
            let gap = (other.x0 - sign.x1).max(sign.x0 - other.x1);
            matches!(other.kind, Kind::Digit | Kind::Letter | Kind::Sign)
                && (sign.base - other.base).abs() <= 0.5 * sign.size
                && (-0.1 * sign.size..=OPERATOR_JOIN_GAP_EM * sign.size).contains(&gap)
        })
    };
    let is_an_index = |sign: &Item| {
        items.iter().any(|host| {
            sign.size <= SCRIPT_MAX_RATIO * host.size && (sign.base - host.base).abs() <= host.size
        })
    };
    let is_prose = |item: &Item| {
        let sign = item.first_char();
        let separates = matches!(sign, ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']');
        (is_relation(sign) || is_binary_operator(sign) || separates && !is_an_index(item))
            && is_beside_another(item)
    };
    items
        .iter()
        .filter(|item| item.math && item.kind == Kind::Sign)
        .filter(|item| !item.glyphs.iter().any(|glyph| read.contains(glyph)))
        .filter(|item| is_prose(item))
        .flat_map(|item| item.glyphs.iter().copied())
        .collect()
}

struct Unit {
    members: Vec<usize>,
    weight: Weight,
    start: f64,
    end: f64,
    size: f64,
}

impl Unit {
    fn sign(&self, items: &[Item]) -> Option<char> {
        let item = &items[self.members[0]];
        (self.members.len() == 1 && item.kind == Kind::Sign).then(|| item.first_char())
    }

    fn is_punctuation(&self, items: &[Item]) -> bool {
        self.sign(items)
            .is_some_and(|sign| PUNCTUATION.contains(&sign))
            && items[self.members[0]].plain.chars().count() == 1
    }
}

fn row_runs(
    items: &[Item],
    row: &[usize],
    children: &[Vec<usize>],
    reach: &[f64],
) -> Vec<Vec<usize>> {
    let mut units = units_of(items, row, children, reach);
    set_apart_prose(items, &mut units, children);
    lift_indexed_words(items, &mut units, children);
    lift_lone_bold_letters(items, &mut units);
    tie_marks_to_words(items, &mut units);
    let joins: Vec<bool> = (0..units.len())
        .map(|at| joins_operands(items, &units, at))
        .collect();
    let gap_before = |at: usize| units[at].start - units[at - 1].end;
    let stands_between = |at: usize| {
        let is_an_operand = |other: usize| units.get(other).is_none_or(|unit| !is_text(unit));
        joins[at] && at.checked_sub(1).is_none_or(is_an_operand) && is_an_operand(at + 1)
    };
    let reaches_over = |gap: f64, left: usize| {
        let gap = if stands_between(left) || stands_between(left + 1) {
            gap.max(OPERATOR_JOIN_GAP_EM)
        } else {
            gap
        };
        gap_before(left + 1) <= gap * units[left].size
    };
    let is_a_product = |at: usize| {
        let letter = &items[units[at].members[0]];
        is_text(&units[at])
            && letter.is_text_letter()
            && letter.italic
            && !letter.mono
            && units[at].members.len() <= PRODUCT_MAX_LETTERS
    };
    let is_a_slash = |at: usize| units[at].sign(items) == Some('/');
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    while start < units.len() {
        let mut end = start;
        let mut depth = 0i32;
        while end < units.len() && units[end].weight != Weight::Text {
            if end > start {
                let (gap, size) = (gap_before(end), units[end - 1].size);
                let least = match units[end - 1].sign(items) {
                    Some(':') => LETTER_GAP_EM,
                    _ => WORD_SPACE_EM,
                };
                let ends_a_clause = depth <= 0
                    && units[end - 1].is_punctuation(items)
                    && !joins[end - 1]
                    && gap >= least * size
                    && gap < QUAD_EM * size;
                if gap > RUN_MAX_GAP_EM * size || ends_a_clause {
                    break;
                }
            }
            depth += match bracket(&items[units[end].members[0]]) {
                Some(true) => 1,
                Some(false) => -1,
                None => 0,
            };
            end += 1;
        }
        let is_strong = |at: &usize| units[*at].weight == Weight::Strong;
        let first = (start..end).find(is_strong);
        let last = (start..end).rev().find(is_strong);
        let (Some(first), Some(last)) = (first, last) else {
            start = end.max(start + 1);
            continue;
        };
        let mut from = first;
        while from > start
            && let Weight::Weak(gap) = units[from - 1].weight
            && reaches_over(gap, from - 1)
            && !is_an_article(items, &units, from - 1)
        {
            from -= 1;
        }
        let mut to = last;
        while to + 1 < end
            && let Weight::Weak(gap) = units[to + 1].weight
            && reaches_over(gap, to)
        {
            to += 1;
        }
        let is_near = |left: usize, gap: f64| gap_before(left + 1) <= gap * units[left].size;
        let is_unary = |at: usize| {
            units[at].sign(items).is_some_and(is_binary_operator)
                && !(is_a_product(at - 1) && at + 1 < units.len() && !is_near(at, LETTER_GAP_EM))
        };
        if from > 0
            && (joins[from]
                && !is_unary(from)
                && is_near(from - 1, OPERATOR_JOIN_GAP_EM)
                && is_an_operand(items, &units, from - 1)
                || is_a_slash(from) && is_a_product(from - 1) && is_near(from - 1, THIN_SPACE_EM))
        {
            from -= 1;
        }
        if to + 1 < units.len()
            && (joins[to]
                && is_near(to, OPERATOR_JOIN_GAP_EM)
                && is_an_operand(items, &units, to + 1)
                || is_a_slash(to) && is_a_product(to + 1) && is_near(to, THIN_SPACE_EM))
        {
            to += 1;
        }
        while from < first && units[from].is_punctuation(items) {
            from += 1;
        }
        to = closing_bracket(items, &units, from, to).unwrap_or(to);
        let is_a_hyphen = |at: usize| {
            matches!(units[at].sign(items), Some('-' | '\u{2010}'))
                && !items[units[at].members[0]].math
                && gap_before(at) <= GLUED_EM * units[at].size
        };
        while to > from && (is_a_hyphen(to) || is_an_ending(items, &units, to)) {
            to -= 1;
        }
        match runs.last_mut() {
            Some((_, last)) if from <= *last => *last = to.max(*last),
            _ => runs.push((from, to)),
        }
        start = end.max(to + 1);
    }
    runs.into_iter()
        .map(|(from, to)| {
            units[from..=to]
                .iter()
                .flat_map(|unit| unit.members.iter().copied())
                .collect()
        })
        .collect()
}

fn is_text(unit: &Unit) -> bool {
    unit.weight == Weight::Text
}

fn is_a_lone_upright_letter(items: &[Item], unit: &Unit) -> bool {
    let letter = &items[unit.members[0]];
    unit.members.len() == 1
        && matches!(unit.weight, Weight::Weak(_))
        && letter.is_text_letter()
        && !(letter.italic || letter.bold || letter.mono)
}

fn is_an_article(items: &[Item], units: &[Unit], at: usize) -> bool {
    let gap = |left: usize| (units[left + 1].start - units[left].end) / units[left].size;
    let is_an_operand = units[at + 1].sign(items).is_some_and(|sign| {
        (is_relation(sign) || is_binary_operator(sign)) && !NUMBER_SIGNS.contains(&sign)
    });
    at > 0
        && !is_an_operand
        && is_a_lone_upright_letter(items, &units[at])
        && gap(at) > LETTER_GAP_EM
        && gap(at - 1) > LETTER_GAP_EM
        && is_text(&units[at - 1])
}

fn is_an_ending(items: &[Item], units: &[Unit], at: usize) -> bool {
    let gap = (units[at].start - units[at - 1].end) / units[at].size;
    is_a_lone_upright_letter(items, &units[at])
        && bracket(&items[units[at - 1].members[0]]) == Some(false)
        && gap <= GLUED_EM
}

fn units_of(items: &[Item], row: &[usize], children: &[Vec<usize>], reach: &[f64]) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut index = 0;
    while index < row.len() {
        let item = &items[row[index]];
        let is_alike = |other: &Item| {
            other.mono == item.mono
                && (other.mono || item.is_text_letter() && other.is_text_letter())
        };
        let mut end = index + 1;
        while end < row.len()
            && (is_alike(&items[row[end]])
                && items[row[end]].x0 - items[row[end - 1]].x1 <= LETTER_GAP_EM * item.size
                || end >= index + 2 && is_a_compound_hyphen(items, row, end)
                || end > index + 2 && is_a_compound_hyphen(items, row, end - 1))
        {
            end += 1;
        }
        let members = row[index..end].to_vec();
        let weight = if item.mono || item.is_text_letter() {
            weight_of_word(items, &members, children)
        } else {
            weight_of(items, members[0], children)
        };
        let ends = members.iter().map(|&index| reach[index]);
        units.push(Unit {
            start: item.x0,
            end: ends.fold(f64::NEG_INFINITY, f64::max),
            size: item.size.max(items[row[end - 1]].size),
            members,
            weight,
        });
        index = end;
    }
    units
}

fn is_joining_sign(item: &Item) -> bool {
    let sign = item.first_char();
    item.math
        && item.kind == Kind::Sign
        && sign != '\u{2217}'
        && (is_relation(sign) || is_binary_operator(sign))
}

fn weight_of_word(items: &[Item], members: &[usize], children: &[Vec<usize>]) -> Weight {
    let word: String = members
        .iter()
        .map(|&index| items[index].plain.as_str())
        .collect();
    let first = &items[members[0]];
    let is_a_variable = members.len() == 1 && (first.bold || first.italic);
    let has_an_index = members.iter().any(|&letter| {
        let scripts = || children[letter].iter().map(|&child| &items[child]);
        let has_an_operand =
            || scripts().any(|script| matches!(script.kind, Kind::Digit | Kind::Letter));
        let is_an_index = |script: &Item| {
            let names_a_place = is_a_variable
                || first.italic && script.kind == Kind::Digit
                || (script.math || script.italic) && script.kind == Kind::Letter;
            names_a_place && script.base < items[letter].base
                || is_joining_sign(script)
                    && (is_a_variable
                        || NUMBER_SIGNS.contains(&script.first_char())
                        || has_an_operand())
        };
        let is_a_layer = scripts().any(|script| bracket(script) == Some(true))
            && scripts().any(|script| script.math && script.kind == Kind::Letter);
        is_a_layer || scripts().any(is_an_index)
    });
    if has_an_index {
        Weight::Strong
    } else if first.mono {
        Weight::Text
    } else if OPERATOR_NAMES.contains(&word.as_str()) && !first.italic {
        Weight::Weak(SIGN_JOIN_GAP_EM)
    } else if word.chars().filter(|&ch| !is_combining_mark(ch)).count() == 1 {
        Weight::Weak(LETTER_JOIN_GAP_EM)
    } else {
        Weight::Text
    }
}

fn weight_of(items: &[Item], index: usize, children: &[Vec<usize>]) -> Weight {
    let item = &items[index];
    let strong = match item.kind {
        Kind::Formula | Kind::Operator | Kind::Integral | Kind::Radical => true,
        Kind::Delimiter => item.tall,
        Kind::Letter | Kind::Digit => item.math,
        Kind::Sign => item.math && !WEAK_SIGNS.contains(&item.first_char()),
        Kind::Accent | Kind::Piece(_) => false,
        Kind::NoteMark => return Weight::Text,
    };
    if item.kind == Kind::Sign && !item.math && SIGNS_OF_PROSE.contains(&item.first_char()) {
        return Weight::Text;
    }
    let is_transposed = bracket(item) == Some(false)
        && matches!(children[index][..], [child] if items[child].plain.chars().all(char::is_uppercase));
    if strong || is_transposed || children[index].iter().any(|&child| items[child].math) {
        Weight::Strong
    } else {
        Weight::Weak(SIGN_JOIN_GAP_EM)
    }
}

const SIGNS_OF_PROSE: [char; 10] = [
    '\u{2014}', '?', '\u{2047}', '"', '\u{201C}', '\u{201D}', '\u{201E}', '\u{2018}', '\u{00AB}',
    '\u{00BB}',
];

fn set_apart_prose(items: &[Item], units: &mut [Unit], children: &[Vec<usize>]) {
    for at in 1..units.len().saturating_sub(1) {
        let is_an_apostrophe = matches!(units[at].sign(items), Some('\'' | '\u{2019}'))
            && !items[units[at].members[0]].math;
        let letter = &items[units[at + 1].members[0]];
        if is_an_apostrophe
            && letter.is_text_letter()
            && !letter.italic
            && units[at + 1].start - units[at].end <= GLUED_EM * units[at].size
        {
            units[at].weight = Weight::Text;
            units[at + 1].weight = Weight::Text;
        }
    }
    for at in 0..units.len().saturating_sub(3) {
        let row: Vec<usize> = units[at..at + 4]
            .iter()
            .map(|unit| unit.members[0])
            .collect();
        if units[at..at + 4].iter().all(|unit| unit.members.len() == 1)
            && is_an_abbreviation(items, &row)
        {
            for unit in &mut units[at..at + 4] {
                unit.weight = Weight::Text;
            }
        }
    }
    for at in 1..units.len().saturating_sub(1) {
        let is_a_slash = units[at].sign(items) == Some('/') && !items[units[at].members[0]].math;
        let is_a_word = |unit: &Unit| {
            let letter = &items[unit.members[0]];
            unit.members.len() > 1 && letter.is_text_letter() && !letter.italic
        };
        let glued = units[at].start - units[at - 1].end <= GLUED_EM * units[at].size
            && units[at + 1].start - units[at].end <= GLUED_EM * units[at].size;
        if is_a_slash && glued && units[at - 1].weight == Weight::Text && is_a_word(&units[at + 1])
        {
            units[at].weight = Weight::Text;
            units[at + 1].weight = Weight::Text;
        }
    }
    for at in (0..units.len().saturating_sub(1)).rev() {
        let is_a_function = units[at].weight == Weight::Weak(SIGN_JOIN_GAP_EM)
            && units[at].members.len() > 1
            && units[at]
                .members
                .iter()
                .all(|&letter| children[letter].is_empty());
        let next = &units[at + 1];
        let ends = next.is_punctuation(items) || bracket(&items[next.members[0]]) == Some(false);
        if is_a_function && (ends || next.weight == Weight::Text) {
            units[at].weight = Weight::Text;
        }
    }
}

fn lift_indexed_words(items: &[Item], units: &mut [Unit], children: &[Vec<usize>]) {
    let has_an_index = |unit: &Unit| {
        unit.members.iter().any(|&letter| {
            let is_an_index = |&child: &usize| items[child].base < items[letter].base;
            children[letter].iter().any(is_an_index)
        })
    };
    let acts = |unit: &Unit| is_joining_sign(&items[unit.members[0]]);
    for at in 0..units.len() {
        let word = &units[at];
        let is_near = |before: &Unit, after: &Unit| {
            after.start - before.end <= OPERATOR_JOIN_GAP_EM * after.size
        };
        let follows = at > 0 && acts(&units[at - 1]) && is_near(&units[at - 1], word);
        let precedes = units
            .get(at + 1)
            .is_some_and(|next| acts(next) && is_near(word, next));
        if word.weight == Weight::Text
            && items[word.members[0]].is_text_letter()
            && (follows || precedes)
            && has_an_index(word)
        {
            units[at].weight = Weight::Strong;
        }
    }
}

fn lift_lone_bold_letters(items: &[Item], units: &mut [Unit]) {
    let is_a_bold_word = |unit: Option<&Unit>| {
        unit.is_some_and(|unit| unit.weight == Weight::Text && items[unit.members[0]].bold)
    };
    for at in 0..units.len() {
        let item = &items[units[at].members[0]];
        let is_lone = units[at].members.len() == 1
            && item.bold
            && item.is_text_letter()
            && units[at].weight == Weight::Weak(LETTER_JOIN_GAP_EM)
            && !is_a_bold_word(at.checked_sub(1).map(|before| &units[before]))
            && !is_a_bold_word(units.get(at + 1));
        if is_lone {
            units[at].weight = if marks_of(&item.plain).is_empty() {
                Weight::Weak(SIGN_JOIN_GAP_EM)
            } else {
                Weight::Strong
            };
        }
    }
}

fn tie_marks_to_words(items: &[Item], units: &mut [Unit]) {
    let glued = |left: &Unit, right: &Unit| right.start - left.end <= GLUED_EM * left.size;
    let opens = |unit: &Unit| {
        let item = &items[unit.members[0]];
        matches!(item.kind, Kind::Sign | Kind::Delimiter)
            && OPENING_SIGNS.contains(&item.first_char())
    };
    let gap_before = |unit: &Unit| match items[unit.members[0]].kind {
        Kind::Delimiter => THIN_SPACE_EM,
        _ => GLUED_EM,
    };
    let closes = |unit: &Unit| {
        unit.sign(items)
            .is_some_and(|ch| CLOSING_SIGNS.contains(&ch))
    };
    let is_unread = |unit: &Unit| {
        let mut letters = unit
            .members
            .iter()
            .flat_map(|&index| items[index].plain.chars());
        letters.any(is_unknown_letter)
    };
    for at in 1..units.len() {
        if closes(&units[at])
            && units[at - 1].weight == Weight::Text
            && glued(&units[at - 1], &units[at])
        {
            units[at].weight = Weight::Text;
        }
    }
    for at in 0..units.len().saturating_sub(1) {
        if opens(&units[at + 1])
            && units[at].weight == Weight::Text
            && units[at + 1].weight != Weight::Text
            && !is_unread(&units[at])
            && units[at + 1].start - units[at].end <= gap_before(&units[at + 1]) * units[at].size
        {
            units[at].weight = Weight::Weak(gap_before(&units[at + 1]));
        }
    }
    for at in (0..units.len().saturating_sub(1)).rev() {
        if opens(&units[at])
            && units[at + 1].weight == Weight::Text
            && glued(&units[at], &units[at + 1])
        {
            units[at].weight = Weight::Text;
        }
    }
    for at in 1..units.len() {
        let word = &items[units[at].members[0]];
        let before = &units[at - 1];
        let multiplies = {
            let factor = &items[before.members[0]];
            factor.kind == Kind::Digit && !factor.italic && glued(before, &units[at])
        };
        let is_a_term = at > 1
            && units[at - 2].weight != Weight::Text
            && before
                .sign(items)
                .is_some_and(|sign| is_relation(sign) || is_binary_operator(sign))
            && [&units[at - 1], &units[at]]
                .into_iter()
                .zip([&units[at - 2], before])
                .all(|(unit, left)| unit.start - left.end <= OPERATOR_JOIN_GAP_EM * left.size);
        if units[at].weight == Weight::Text
            && word.italic
            && !word.mono
            && units[at].members.len() <= PRODUCT_MAX_LETTERS
            && (is_a_term
                || (before.weight == Weight::Strong
                    || multiplies
                    || bracket(&items[before.members[0]]) == Some(false))
                    && units[at].start - before.end <= THIN_SPACE_EM * before.size)
        {
            units[at].weight = Weight::Weak(THIN_SPACE_EM);
        }
    }
}

fn closing_bracket(items: &[Item], units: &[Unit], from: usize, to: usize) -> Option<usize> {
    let sign = |unit: &Unit| {
        let item = &items[unit.members[0]];
        let is_sign = matches!(item.kind, Kind::Sign | Kind::Delimiter);
        bracket(item).filter(|_| is_sign).map(|opens| (opens, item))
    };
    let mut open: Vec<&Item> = Vec::new();
    for unit in &units[from..=to] {
        match sign(unit) {
            Some((true, item)) => open.push(item),
            Some((false, _)) => drop(open.pop()),
            None => {}
        }
    }
    let holds_words = open.iter().any(|item| item.math && item.plain == "{");
    for at in to + 1..units.len() {
        let gap = units[at].start - units[at - 1].end;
        if open.is_empty()
            || gap > RUN_MAX_GAP_EM * units[at].size
            || units[at].weight == Weight::Text && !holds_words
        {
            return None;
        }
        match sign(&units[at]) {
            Some((true, item)) => open.push(item),
            Some((false, _)) => drop(open.pop()),
            None => {}
        }
        if open.is_empty() {
            return Some(at);
        }
    }
    None
}

fn joins_operands(items: &[Item], units: &[Unit], at: usize) -> bool {
    let Some(sign) = units[at].sign(items) else {
        return false;
    };
    let stands_off =
        at > 0 && units[at].start - units[at - 1].end >= COLON_OF_A_MAP_GAP_EM * units[at].size;
    match sign {
        ':' => stands_off,
        '\\' => items[units[at].members[0]].math,
        _ => is_relation(sign) || is_binary_operator(sign),
    }
}

fn is_an_operand(items: &[Item], units: &[Unit], at: usize) -> bool {
    let unit = &units[at];
    if unit.weight != Weight::Text {
        return matches!(unit.weight, Weight::Weak(_)) && !unit.is_punctuation(items);
    }
    let face = |unit: &Unit| {
        let letter = &items[unit.members[0]];
        (letter.family, letter.bold, letter.italic)
    };
    let is_a_word = |unit: &Unit| {
        let letter = &items[unit.members[0]];
        unit.weight == Weight::Text && letter.is_text_letter() && !letter.mono
    };
    let is_alike = |other: &Unit| is_a_word(other) && face(other) == face(unit);
    let goes_on = at
        .checked_sub(1)
        .is_some_and(|before| is_alike(&units[before]))
        || units.get(at + 1).is_some_and(is_alike);
    if !is_a_word(unit) || goes_on {
        return false;
    }
    let letters = |alike: bool| {
        units
            .iter()
            .enumerate()
            .filter(|&(other, word)| other != at && is_a_word(word) && is_alike(word) == alike)
            .map(|(_, word)| word.members.len())
            .sum::<usize>()
    };
    let (alike, others) = (letters(true), letters(false));
    alike == 0 || alike < others
}
