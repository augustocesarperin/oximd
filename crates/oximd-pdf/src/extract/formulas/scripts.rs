use oximd_core::is_binary_operator;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Side {
    Sub,
    Sup,
}

pub(super) type Parent = Option<(usize, Side)>;

const SCRIPT_START_REACH_EM: f64 = 0.35;
const NEXT_SCRIPT_REACH_EM: f64 = 0.3;
const SCRIPTS_REACH_EM: f64 = 6.0;

pub(super) fn is_script_of(small: &Item, big: &Item) -> bool {
    script_side(small, big, big.size, big.x1).is_some()
        || script_of_the_same_size(small, big).is_some()
}

fn script_side(small: &Item, big: &Item, text: f64, reach: f64) -> Option<Side> {
    let follows_punctuation = big.kind == Kind::Sign && PUNCTUATION.contains(&big.first_char());
    if follows_punctuation || small.size > big.size.min(text) * SCRIPT_MAX_RATIO {
        return None;
    }
    let size = big.size;
    let (from, to) = if big.kind == Kind::Integral {
        (big.x0, big.x1 + INTEGRAL_SCRIPT_REACH_EM * size)
    } else {
        (
            big.x0 + 0.4 * big.width(),
            (big.x1 + SCRIPT_START_REACH_EM * size).max(reach + NEXT_SCRIPT_REACH_EM * size),
        )
    };
    if small.x0 < from || small.x0 > to {
        return None;
    }
    let rise = (small.base - big.base) / size;
    let (high, low) = if !big.tall && matches!(big.kind, Kind::Letter | Kind::Digit | Kind::Sign) {
        (0.6, 0.55)
    } else {
        (
            ((big.top - big.base) / size).max(0.7),
            ((big.base - big.bottom) / size).max(0.0) + 0.5,
        )
    };
    let own_depth = (small.base - small.bottom) / size;
    let own_height = (small.top - small.base) / size;
    if (0.12..=high.max(own_depth + 0.45)).contains(&rise) {
        Some(Side::Sup)
    } else if (0.08..=low.max(own_height - 0.25)).contains(&-rise) && small.plain != "\u{2032}" {
        Some(Side::Sub)
    } else {
        None
    }
}

fn script_of_the_same_size(small: &Item, big: &Item) -> Option<Side> {
    let size = big.size;
    let is_operand = matches!(big.kind, Kind::Letter | Kind::Digit | Kind::Formula)
        || matches!(big.first_char(), ')' | ']' | '}');
    if !(small.smallest && big.smallest && is_operand)
        || (small.size - size).abs() > 0.02 * size
        || !(-0.15..=0.2).contains(&((small.x0 - big.x1) / size))
    {
        return None;
    }
    let rise = (small.base - big.base) / size;
    if (0.2..=0.5).contains(&rise) {
        Some(Side::Sup)
    } else if (-0.5..=-0.09).contains(&rise) {
        Some(Side::Sub)
    } else {
        None
    }
}

pub(super) fn is_pushed_away_from(small: &Item, big: &Item) -> bool {
    let is_glued = (-0.1..=0.15).contains(&((small.x0 - big.x1) / big.size));
    let rise = (small.base - big.base) / big.size;
    small.math
        && big.math
        && !is_binary_operator(big.first_char())
        && small.size <= SCRIPT_MAX_RATIO * big.size
        && is_glued
        && (0.5..=0.95).contains(&rise.abs())
}

fn script_pushed_away(items: &[Item], before: &[usize], small: usize, widest: f64) -> Parent {
    let item = &items[small];
    let rise = |big: usize| (item.base - items[big].base) / items[big].size;
    before
        .iter()
        .copied()
        .rev()
        .take_while(|&big| items[big].x0 >= item.x0 - widest)
        .filter(|&big| is_pushed_away_from(item, &items[big]))
        .min_by(|&a, &b| rise(a).abs().total_cmp(&rise(b).abs()))
        .map(|big| {
            (
                big,
                if rise(big) > 0.0 {
                    Side::Sup
                } else {
                    Side::Sub
                },
            )
        })
}

fn text_size(items: &[Item], before: &[usize], parents: &[Parent], index: usize) -> f64 {
    let item = &items[index];
    before
        .iter()
        .rev()
        .take_while(|&&other| items[other].x0 >= item.x0 - TEXT_LOOK_BACK_EM * item.size)
        .find(|&&other| {
            let near = &items[other];
            parents[other].is_none()
                && near.x1 <= item.x0 + 0.1 * near.size
                && (near.base - item.base).abs() <= 0.5 * item.size
        })
        .map_or(item.size, |&other| items[other].size)
}

pub(super) fn script_parents(items: &[Item], order: &[usize]) -> Vec<Parent> {
    let widest = order
        .iter()
        .map(|&index| items[index].width() + 0.4 * items[index].size)
        .fold(0.0, f64::max);
    let mut parents = vec![None; items.len()];
    let mut reach: Vec<f64> = items.iter().map(|item| item.x1).collect();
    let mut text_sizes: Vec<Option<f64>> = vec![None; items.len()];
    for (position, &small) in order.iter().enumerate() {
        let item = &items[small];
        let before = &order[..position];
        let mut best = continued_script(items, before, &parents, &reach, small, LETTER_GAP_EM);
        let is_glued = best.is_some();
        for (at, &big) in before.iter().enumerate().rev() {
            if is_glued || items[big].x0 < item.x0 - widest - SCRIPTS_REACH_EM * item.size {
                break;
            }
            let text = *text_sizes[big]
                .get_or_insert_with(|| text_size(items, &order[..at], &parents, big));
            let side = script_side(item, &items[big], text, reach[big]).or_else(|| {
                script_of_the_same_size(item, &items[big])
                    .filter(|_| !goes_back_to_the_row(items, &parents, big, item))
            });
            if let Some(side) = side
                && best.is_none_or(|(other, _)| items[big].x1 > items[other].x1)
            {
                best = Some((big, side));
            }
        }
        if best.is_none() {
            best = continued_script(items, before, &parents, &reach, small, 0.5)
                .or_else(|| script_pushed_away(items, before, small, widest));
        }
        parents[small] = best;
        let mut link = best;
        while let Some((parent, _)) = link {
            reach[parent] = reach[parent].max(items[small].x1);
            link = parents[parent];
        }
    }
    parents
}

fn goes_back_to_the_row(items: &[Item], parents: &[Parent], big: usize, small: &Item) -> bool {
    let mut link = parents[big];
    while let Some((above, _)) = link {
        if (items[above].base - small.base).abs() <= 0.06 * small.size {
            return true;
        }
        link = parents[above];
    }
    false
}

pub(super) fn reaches(items: &[Item], parents: &[Parent]) -> Vec<f64> {
    let mut reach: Vec<f64> = items.iter().map(|item| item.x1).collect();
    for (index, item) in items.iter().enumerate() {
        let mut link = parents[index];
        while let Some((parent, _)) = link {
            reach[parent] = reach[parent].max(item.x1);
            link = parents[parent];
        }
    }
    reach
}

fn continued_script(
    items: &[Item],
    before: &[usize],
    parents: &[Parent],
    reach: &[f64],
    small: usize,
    max_gap: f64,
) -> Parent {
    let item = &items[small];
    let size = item.size;
    before
        .iter()
        .rev()
        .take_while(|&&other| items[other].x0 >= item.x0 - 10.0 * size)
        .filter(|&&other| {
            let neighbour = &items[other];
            parents[other].is_some()
                && (neighbour.size - size).abs() <= 0.05 * size
                && (neighbour.base - item.base).abs() <= 0.1 * size
                && neighbour.x1 <= item.x0 + 0.1 * size
                && item.x0 - reach[other] <= max_gap * size
        })
        .max_by(|&&a, &&b| reach[a].total_cmp(&reach[b]))
        .and_then(|&other| parents[other])
}
