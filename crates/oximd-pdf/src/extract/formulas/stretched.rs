use super::compose::compose;
use super::structures::{
    cloned, extent, fold_apart, height, joined, remove, rows_of, those_drawn_in,
};
use super::*;

const BRACE_HEIGHT_EM: f64 = 0.12;
const TOUCH_EM: f64 = 0.1;
const GROUP_REACH_EM: f64 = 4.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Brace {
    Over,
    Under,
}

impl Brace {
    fn drawn_by(item: &Item) -> Option<Self> {
        match item.first_char() {
            _ if !item.math || item.kind != Kind::Sign => None,
            '\u{23DE}' => Some(Brace::Over),
            '\u{23DF}' => Some(Brace::Under),
            _ => None,
        }
    }

    fn command(self) -> &'static str {
        match self {
            Brace::Over => "\\overbrace{",
            Brace::Under => "\\underbrace{",
        }
    }

    fn gap(self, sign: &Item, item: &Item) -> f64 {
        match self {
            Brace::Over => sign.bottom - item.top,
            Brace::Under => item.bottom - sign.top,
        }
    }
}

pub(super) fn brace_of(item: &Item) -> Option<Brace> {
    [Brace::Over, Brace::Under]
        .into_iter()
        .find(|brace| item.kind == Kind::Formula && item.tex.starts_with(brace.command()))
}

pub(super) fn take_braces(items: &mut Vec<Item>, bars: &mut Vec<Bar>) -> Vec<Item> {
    let mut consumed = Vec::new();
    let mut made = Vec::new();
    for row in rows_of(items, |item| Brace::drawn_by(item).is_some()) {
        let mut rest = &row[..];
        while let Some(&first) = rest.first() {
            let (parts, after) = rest.split_at(parts_of_a_brace(items, rest));
            rest = after;
            let (sign, em, base) = (&items[first].plain, items[first].size, items[first].base);
            let slack = TOUCH_EM * em;
            let (x0, x1) = extent(items, parts);
            let leaders = (0..items.len()).filter(|&index| {
                let item = &items[index];
                item.plain == "\u{23AF}"
                    && (item.base - base).abs() <= slack
                    && item.x0 >= x0
                    && item.x1 <= x1
            });
            let parts: Vec<usize> = parts.iter().copied().chain(leaders).collect();
            let brace = Item {
                kind: Kind::Sign,
                bottom: base,
                top: base + BRACE_HEIGHT_EM * em,
                ..joined(items, &parts, (base, em), sign.clone(), sign.clone())
            };
            bars.retain(|bar| {
                (bar.y - base).abs() > 2.0 * slack
                    || bar.x0 < brace.x0 - slack
                    || bar.x1 > brace.x1 + slack
            });
            consumed.extend(parts);
            made.push(brace);
        }
    }
    remove(items, &consumed);
    made
}

fn parts_of_a_brace(items: &[Item], row: &[usize]) -> usize {
    let touch = |a: usize, b: usize| {
        let (a, b) = (&items[a], &items[b]);
        a.size == b.size && (b.x0 - a.x1).abs() <= TOUCH_EM * a.size
    };
    let sign = |index: usize| items[index].first_char();
    if let Some(&[left, middle, next, right]) = row.first_chunk::<4>()
        && sign(left) == sign(right)
        && sign(middle) == sign(next)
        && sign(left) != sign(middle)
        && touch(middle, next)
    {
        return 4;
    }
    1 + row
        .windows(2)
        .take_while(|pair| sign(pair[0]) == sign(pair[1]) && touch(pair[0], pair[1]))
        .count()
}

pub(super) fn fold_braces(items: &mut Vec<Item>, mut braces: Vec<Item>) {
    braces.sort_by(|a, b| a.width().total_cmp(&b.width()));
    for sign in braces {
        match held_by(items, &sign) {
            Some(held) => {
                let group = those_drawn_in(items, &held);
                remove(items, &group);
                items.push(Item {
                    x0: held.x0.min(sign.x0),
                    x1: held.x1.max(sign.x1),
                    bottom: held.bottom.min(sign.bottom),
                    top: held.top.max(sign.top),
                    glyphs: [held.glyphs, sign.glyphs].concat(),
                    ..held
                });
            }
            None => items.push(sign),
        }
    }
}

fn held_by(items: &[Item], sign: &Item) -> Option<Item> {
    let brace = Brace::drawn_by(sign)?;
    let em = sign.size;
    let slack = 0.15 * em;
    let mut along: Vec<Item> = items
        .iter()
        .filter(|item| {
            item.x0 >= sign.x0 - slack
                && item.x1 <= sign.x1 + slack
                && (-slack..=GROUP_REACH_EM * em).contains(&brace.gap(sign, item))
        })
        .cloned()
        .collect();
    fold_apart(&mut along);
    let anchor = along
        .iter()
        .filter(|item| brace.gap(sign, item) <= em)
        .max_by(|a, b| {
            let nearer = brace.gap(sign, b).total_cmp(&brace.gap(sign, a));
            a.size.total_cmp(&b.size).then(nearer)
        })?;
    let is_near = |item: &Item| (item.base - anchor.base).abs() <= 0.9 * anchor.size;
    let near: Vec<usize> = (0..along.len())
        .filter(|&index| is_near(&along[index]))
        .collect();
    let (low, high) = height(&along, &near);
    let group: Vec<usize> = (0..along.len())
        .filter(|&index| is_near(&along[index]) || (low..=high).contains(&along[index].base))
        .collect();
    let (x0, x1) = extent(&along, &group);
    if ((x0 + x1) / 2.0 - sign.center()).abs() > 0.5 * em {
        return None;
    }
    let inner = compose(cloned(&along, &group));
    let tex = format!("{}{}}}", brace.command(), inner.tex);
    let place = (inner.base, inner.size);
    Some(joined(&along, &group, place, tex, inner.plain))
}

pub(super) fn fold_arrows_over(items: &mut Vec<Item>) {
    let mut used = vec![false; items.len()];
    let mut made = Vec::new();
    for arrow in 0..items.len() {
        let sign = &items[arrow];
        let command = match sign.first_char() {
            '\u{2192}' | '\u{27F6}' => "overrightarrow",
            '\u{2190}' | '\u{27F5}' => "overleftarrow",
            '\u{2194}' | '\u{27F7}' => "overleftrightarrow",
            _ => continue,
        };
        if used[arrow] || !sign.math {
            continue;
        }
        let em = sign.size;
        let below: Vec<usize> = (0..items.len())
            .filter(|&index| {
                let item = &items[index];
                !used[index]
                    && (0.2 * em..=1.3 * em).contains(&(sign.base - item.base))
                    && item.x0 >= sign.x0 - 0.3 * em
                    && item.x1 <= sign.x1 + 0.3 * em
                    && (sign.x0..=sign.x1).contains(&item.center())
            })
            .collect();
        let is_under_it = |&index: &usize| {
            let letter = &items[index];
            letter.math
                && letter.kind == Kind::Letter
                && letter.size == em
                && (0.3 * em..=0.8 * em).contains(&(sign.base - letter.base))
        };
        if !below.iter().any(is_under_it) {
            continue;
        }
        let (x0, x1) = extent(items, &below);
        let is_as_wide = (x0 - sign.x0).abs() <= 0.3 * em && (x1 - sign.x1).abs() <= 0.3 * em;
        let is_centred = ((x0 + x1) / 2.0 - sign.center()).abs() <= 0.15 * em;
        if !(is_as_wide || below.len() == 1 && is_centred) {
            continue;
        }
        let inner = compose(cloned(items, &below));
        let tex = format!("\\{command}{{{}}}", inner.tex);
        let members = [below, vec![arrow]].concat();
        let place = (inner.base, inner.size);
        made.push(joined(items, &members, place, tex, inner.plain));
        members.into_iter().for_each(|index| used[index] = true);
    }
    let consumed: Vec<usize> = (0..items.len()).filter(|&index| used[index]).collect();
    remove(items, &consumed);
    items.extend(made);
}
