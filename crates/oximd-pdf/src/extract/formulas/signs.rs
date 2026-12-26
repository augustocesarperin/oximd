use oximd_core::is_relation;

use super::structures::{height, joined, remove, rows_of};
use super::*;

pub(super) fn join_negations(items: &mut Vec<Item>) {
    let is_stroke = |item: &Item| item.first_char() == NEGATION_SLASH;
    let mut used = vec![false; items.len()];
    let mut made = Vec::new();
    for slash in 0..items.len() {
        let mark = &items[slash];
        let drawn_over = mark.math && mark.plain == "/";
        if !is_stroke(mark) && !drawn_over {
            continue;
        }
        let struck = |item: &Item| {
            item.kind == Kind::Sign
                && !is_stroke(item)
                && (item.base - mark.base).abs() <= 0.2 * mark.size
                && if drawn_over {
                    is_relation(item.first_char())
                        && (item.center() - mark.center()).abs() <= 0.1 * mark.size
                } else {
                    mark.x0 >= item.x0 - 0.2 * mark.size && mark.x0 <= item.x1
                }
        };
        let relation = (0..items.len())
            .filter(|&index| index != slash && !used[index] && struck(&items[index]))
            .min_by(|&a, &b| {
                (items[a].x0 - mark.x0)
                    .abs()
                    .total_cmp(&(items[b].x0 - mark.x0).abs())
            });
        let Some(relation) = relation else {
            continue;
        };
        let base = &items[relation];
        let sign = base.first_char();
        let pair = [relation, slash];
        let plain = unicode_normalization::char::compose(sign, NEGATION_SLASH)
            .map_or_else(|| format!("{}{NEGATION_SLASH}", base.plain), String::from);
        let place = (base.base, base.size);
        made.push(Item {
            kind: Kind::Sign,
            ..joined(items, &pair, place, negated(sign, &base.tex), plain)
        });
        pair.iter().for_each(|&index| used[index] = true);
    }
    let consumed: Vec<usize> = (0..items.len()).filter(|&index| used[index]).collect();
    remove(items, &consumed);
    items.extend(made);
}

pub(super) fn join_pieces(items: &mut Vec<Item>) {
    let mut pieces: Vec<usize> = (0..items.len())
        .filter(|&index| matches!(items[index].kind, Kind::Piece(_)))
        .collect();
    if pieces.is_empty() {
        return;
    }
    pieces.sort_by(|&a, &b| items[b].top.total_cmp(&items[a].top));
    let mut stacks: Vec<Vec<usize>> = Vec::new();
    for &index in &pieces {
        let piece = &items[index];
        let stack = stacks.iter_mut().find(|stack| {
            let last = &items[stack[stack.len() - 1]];
            (last.x0 - piece.x0).abs() <= 0.2 * last.size
                && last.base - piece.base <= reach_of_a_piece(last, piece) * last.size
        });
        match stack {
            Some(stack) => stack.push(index),
            None => stacks.push(vec![index]),
        }
    }
    let mut signs = Vec::with_capacity(stacks.len());
    for stack in &stacks {
        let sign = stack
            .iter()
            .map(|&index| &items[index])
            .find(|item| !matches!(item.kind, Kind::Piece(PiecePart::Extender)))
            .unwrap_or(&items[stack[0]])
            .tex
            .chars()
            .next()
            .unwrap_or('|');
        signs.push(tall_sign(items, stack, sign));
    }
    remove(items, &pieces);
    items.extend(signs);
}

fn reach_of_a_piece(above: &Item, piece: &Item) -> f64 {
    use PiecePart::{Bottom, Extender, Top};
    match (above.kind, piece.kind) {
        (Kind::Piece(Bottom), _) | (_, Kind::Piece(Top)) => f64::NEG_INFINITY,
        (Kind::Piece(Extender), Kind::Piece(Extender)) => 0.7,
        (Kind::Piece(Extender), _) => 1.5,
        _ => 2.0,
    }
}

const TOUCHING_PIECES_EM: f64 = 0.1;
const HANGING_PIECE_MIN_EM: f64 = 0.5;
const END_PIECE_EM: f64 = 0.6;

fn height_of_the_stack(items: &[Item], stack: &[usize], sign: char) -> (f64, f64) {
    let ends = match stack {
        [first, second, .., last] if sign != '\u{221A}' => Some((*first, *second, *last)),
        _ => None,
    };
    let is_part = |index: usize, part: PiecePart| items[index].kind == Kind::Piece(part);
    match ends.filter(|&(first, _, last)| {
        is_part(first, PiecePart::Top) && is_part(last, PiecePart::Bottom)
    }) {
        Some((first, second, last)) => {
            let em = items[first].size;
            let step = items[first].base - items[second].base;
            if (items[first].bottom - items[second].top).abs() <= TOUCHING_PIECES_EM * em {
                height(items, stack)
            } else if step >= HANGING_PIECE_MIN_EM * em {
                (items[last].base - step, items[first].base)
            } else {
                (items[last].base, items[first].base + END_PIECE_EM * em)
            }
        }
        None => height(items, stack),
    }
}

fn tall_sign(items: &[Item], stack: &[usize], sign: char) -> Item {
    let first = &items[stack[0]];
    let (bottom, top) = height_of_the_stack(items, stack, sign);
    let (kind, tex) = if sign == '\u{221A}' {
        (Kind::Radical, "\\surd".to_string())
    } else {
        let tex = delimiter_tex(sign, (top - bottom) / first.size);
        (Kind::Delimiter, tex)
    };
    Item {
        kind,
        tall: true,
        bottom,
        top,
        ..joined(
            items,
            stack,
            (first.base, first.size),
            tex,
            sign.to_string(),
        )
    }
}

pub(super) fn join_bar_segments(items: &mut Vec<Item>) {
    let mut segments: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            item.math && item.kind == Kind::Sign && matches!(item.first_char(), '|' | '\u{2016}')
        })
        .collect();
    segments.sort_by(|&a, &b| {
        let (a, b) = (&items[a], &items[b]);
        a.x0.total_cmp(&b.x0).then(b.base.total_cmp(&a.base))
    });
    let mut stacks: Vec<Vec<usize>> = Vec::new();
    for index in segments {
        let goes_on = |stack: &Vec<usize>| {
            let (last, next) = (&items[stack[stack.len() - 1]], &items[index]);
            last.plain == next.plain
                && last.size == next.size
                && (last.x0 - next.x0).abs() < 0.01 * last.size
                && (0.05..0.8).contains(&((last.base - next.base) / last.size))
        };
        match stacks.last_mut().filter(|stack| goes_on(stack)) {
            Some(stack) => stack.push(index),
            None => stacks.push(vec![index]),
        }
    }
    stacks.retain(|stack| stack.len() > 1);
    let signs: Vec<Item> = stacks
        .iter()
        .map(|stack| tall_sign(items, stack, items[stack[0]].first_char()))
        .collect();
    remove(items, &stacks.concat());
    items.extend(signs);
}

#[derive(Clone, Copy, PartialEq)]
enum Dots {
    Row,
    Column,
    Slope,
}

impl Dots {
    fn follow(self, dot: &Item, next: &Item) -> bool {
        let em = dot.size;
        let gap = (next.x0 - dot.x1) / em;
        let (right, down) = ((next.x0 - dot.x0) / em, (dot.base - next.base) / em);
        next.plain == dot.plain
            && (next.size - em).abs() <= 0.05 * em
            && match self {
                Dots::Row => down.abs() <= 0.05 && (-0.05..=0.35).contains(&gap),
                Dots::Column => right.abs() <= 0.05 && (0.25..=0.5).contains(&down),
                Dots::Slope => (0.2..=0.6).contains(&right) && (0.25..=0.5).contains(&down),
            }
    }

    fn sign(self, dot: &Item) -> char {
        match self {
            Dots::Row if dot.plain == "." => '\u{2026}',
            Dots::Row => '\u{22EF}',
            Dots::Column => '\u{22EE}',
            Dots::Slope => '\u{22F1}',
        }
    }
}

pub(super) fn join_dots(items: &mut Vec<Item>) {
    let is_dot = |item: &Item| {
        matches!(
            item.plain.as_str(),
            "." | "\u{22C5}" | "\u{00B7}" | "\u{2219}"
        )
    };
    let dots: Vec<usize> = rows_of(items, |item| is_dot(item)).concat();
    let mut used = vec![false; items.len()];
    let mut made = Vec::new();
    for way in [Dots::Row, Dots::Column, Dots::Slope] {
        for (at, &first) in dots.iter().enumerate() {
            let mut run = vec![first];
            while run.len() < 3 {
                let last = &items[run[run.len() - 1]];
                let next = dots[at + 1..]
                    .iter()
                    .take_while(|&&next| last.base - items[next].base <= 0.6 * last.size)
                    .find(|&&next| !used[next] && way.follow(last, &items[next]));
                let Some(&next) = next.filter(|_| !used[first]) else {
                    break;
                };
                run.push(next);
            }
            if run.len() < 3 {
                continue;
            }
            run.iter().for_each(|&index| used[index] = true);
            let (dot, last) = (&items[first], &items[run[2]]);
            let sign = way.sign(dot).to_string();
            made.push(Item {
                kind: Kind::Sign,
                math: way != Dots::Row || run.iter().any(|&index| items[index].math),
                ..joined(items, &run, (last.base, dot.size), tex_of(&sign), sign)
            });
        }
    }
    let consumed: Vec<usize> = (0..items.len()).filter(|&index| used[index]).collect();
    remove(items, &consumed);
    items.extend(made);
}

const COMPOSITE_SIGNS: [(&str, char); 22] = [
    ("\u{2212}\u{2192}", '\u{27F6}'),
    ("\u{2190}\u{2212}", '\u{27F5}'),
    ("\u{2190}\u{2192}", '\u{27F7}'),
    ("=\u{21D2}", '\u{27F9}'),
    ("\u{21D0}=", '\u{27F8}'),
    ("\u{21D0}\u{21D2}", '\u{27FA}'),
    ("\u{21A6}\u{2192}", '\u{21A6}'),
    ("\u{21A6}\u{2212}\u{2192}", '\u{27FC}'),
    ("\u{21AA}\u{2192}", '\u{21AA}'),
    ("\u{2190}\u{21A9}", '\u{21A9}'),
    ("\u{2190}\u{21A4}", '\u{21A4}'),
    ("\u{2190}\u{2212}\u{21A4}", '\u{27FB}'),
    ("\u{2907}\u{21D2}", '\u{2907}'),
    ("\u{2907}=\u{21D2}", '\u{27FE}'),
    ("\u{21D0}\u{2906}", '\u{2906}'),
    ("\u{21D0}=\u{2906}", '\u{27FD}'),
    ("\u{2504}\u{21E2}", '\u{21E2}'),
    ("\u{21E0}\u{2504}", '\u{21E0}'),
    ("|=", '\u{22A8}'),
    ("\u{2223}=", '\u{22A8}'),
    ("\u{25B7}\u{25C1}", '\u{22C8}'),
    ("\u{22B3}\u{22B2}", '\u{22C8}'),
];
const JOINED_SIGNS_OVERLAP_EM: f64 = 0.05;
const STRETCHED_ARROW_OVERLAP_EM: f64 = 0.2;

const STEP_OF_AN_ARROW: char = '\u{2504}';

pub(super) fn join_arrows(items: &mut Vec<Item>) {
    for dash in items
        .iter_mut()
        .filter(|item| item.first_char() == STEP_OF_AN_ARROW)
    {
        dash.tex = "-".to_string();
    }
    let is_part = |ch: char| COMPOSITE_SIGNS.iter().any(|(parts, _)| parts.contains(ch));
    let rows = rows_of(items, |item| {
        item.kind == Kind::Sign && is_part(item.first_char())
    });
    let overlap = |a: &Item, b: &Item| (a.x1 - b.x0) / a.size;
    let touch = |&a: &usize, &b: &usize| {
        let (a, b) = (&items[a], &items[b]);
        let (first, second) = (a.first_char(), b.first_char());
        let slack = 0.1 * a.size;
        let opens_with_a_bar =
            matches!(first, '\u{21A6}' | '\u{2907}') && (a.x0 - b.x0).abs() <= slack;
        let is_drawn_in_steps = (matches!(second, '\u{21A4}' | '\u{2906}')
            || [first, second].contains(&STEP_OF_AN_ARROW))
            && (a.x1 - b.x0).abs() <= slack;
        a.size == b.size
            && (overlap(a, b) > JOINED_SIGNS_OVERLAP_EM || opens_with_a_bar || is_drawn_in_steps)
    };
    let chains: Vec<Vec<usize>> = rows
        .iter()
        .flat_map(|row| row.chunk_by(touch))
        .filter(|chain| chain.len() > 1)
        .map(<[usize]>::to_vec)
        .collect();
    let mut consumed = Vec::new();
    let mut made = Vec::new();
    for chain in chains {
        let mut drawn: Vec<char> = chain
            .iter()
            .map(|&index| items[index].first_char())
            .collect();
        drawn.dedup();
        let drawn: String = drawn.into_iter().collect();
        let Some(&(_, sign)) = COMPOSITE_SIGNS.iter().find(|(parts, _)| *parts == drawn) else {
            continue;
        };
        let stretched = chain.len() > 2
            || overlap(&items[chain[0]], &items[chain[1]]) > STRETCHED_ARROW_OVERLAP_EM;
        let tex = match sign {
            '\u{27F6}' if stretched => "\\xrightarrow".to_string(),
            '\u{27F5}' if stretched => "\\xleftarrow".to_string(),
            sign => tex_of(&sign.to_string()),
        };
        let first = &items[chain[0]];
        made.push(Item {
            kind: Kind::Sign,
            ..joined(
                items,
                &chain,
                (first.base, first.size),
                tex,
                sign.to_string(),
            )
        });
        consumed.extend(chain);
    }
    for over in (0..items.len()).filter(|&index| items[index].plain == "\u{223C}") {
        let tilde = &items[over];
        let under = (0..items.len()).find(|&index| {
            let item = &items[index];
            item.plain == "="
                && item.size == tilde.size
                && (item.center() - tilde.center()).abs() <= 0.03 * item.size
                && (0.05 * item.size..=0.5 * item.size).contains(&(tilde.base - item.base))
        });
        if let Some(under) = under.filter(|under| !consumed.contains(under)) {
            let base = (items[under].base, tilde.size);
            let pair = [over, under];
            made.push(Item {
                kind: Kind::Sign,
                ..joined(
                    items,
                    &pair,
                    base,
                    "\\cong".to_string(),
                    "\u{2245}".to_string(),
                )
            });
            consumed.extend(pair);
        }
    }
    remove(items, &consumed);
    items.extend(made);
}

const HANGING_SIGN_DROP_EM: (f64, f64) = (0.45, 1.6);
const HANGING_SIGN_REACH_EM: f64 = 4.5;

pub(super) fn hang_tall_signs(items: &mut [Item]) {
    let mut signs: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let sign = &items[index];
            !sign.tall && matches!(sign.kind, Kind::Operator | Kind::Integral)
        })
        .collect();
    signs.sort_by(|&a, &b| items[b].x0.total_cmp(&items[a].x0));
    for index in signs {
        let sign = &items[index];
        let em = sign.size;
        let reach = sign.x1 - 0.15 * em..=sign.x1 + HANGING_SIGN_REACH_EM * em;
        let beside_a_hanging_one = items.iter().find(|item| {
            item.kind == sign.kind
                && item.tall
                && item.size == em
                && (item.top - sign.base).abs() <= 0.02 * em
                && reach.contains(&item.x0)
        });
        let beside = |item: &Item| item.x0 <= sign.x1 + em && item.x1 >= sign.x0 - em;
        let (mut stands_on_a_row, mut has_an_index) = (false, false);
        let mut after: Option<&Item> = None;
        for item in items.iter().filter(|item| item.kind != sign.kind) {
            let drop = (sign.base - item.base) / em;
            if item.size <= 0.85 * em {
                has_an_index |= beside(item) && (0.0..=3.0).contains(&drop);
            } else if (item.size - em).abs() <= 0.1 * em {
                stands_on_a_row |= beside(item) && drop.abs() <= 0.2;
                let (low, high) = HANGING_SIGN_DROP_EM;
                if (low..=high).contains(&drop)
                    && reach.contains(&item.x0)
                    && after.is_none_or(|nearest| item.x0 < nearest.x0)
                {
                    after = Some(item);
                }
            }
        }
        let axis = after
            .filter(|_| has_an_index && !stands_on_a_row)
            .map(|item| item.base + AXIS_HEIGHT_EM * em)
            .or(beside_a_hanging_one.map(|item| (item.top + item.bottom) / 2.0));
        if let Some(axis) = axis {
            let sign = &mut items[index];
            sign.top = sign.base;
            sign.bottom = 2.0 * axis - sign.top;
            sign.tall = true;
        }
    }
}

const ROOT_DEPTH_EM: f64 = 0.96;

pub(super) fn hang_roots(items: &mut [Item], bars: &[Bar]) {
    for sign in items
        .iter_mut()
        .filter(|item| item.kind == Kind::Radical && !item.tall)
    {
        let em = sign.size;
        let hangs = bars.iter().any(|bar| {
            (bar.x0 - sign.x1).abs() <= 0.15 * em && (bar.y - sign.base).abs() <= 0.1 * em
        });
        if hangs {
            sign.top = sign.base;
            sign.bottom = sign.base - ROOT_DEPTH_EM * em;
            sign.tall = true;
        }
    }
}

const NEXT_LETTER_REACH_EM: f64 = 4.0;
const OWN_AXIS_SLACK_EM: f64 = 0.4;
const OTHER_AXIS_SLACK_EM: f64 = 0.2;
const TEXT_MIN_RATIO: f64 = 0.76;
const BESIDE_EM: f64 = 0.5;

pub(super) fn centre_tall_signs(items: &mut [Item]) {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let is_centred = |sign: &Item| {
        sign.tall && matches!(sign.kind, Kind::Delimiter | Kind::Operator | Kind::Integral)
    };
    let size_of_the_row = |sign: &Item| {
        let axis = (sign.top + sign.bottom) / 2.0;
        let reach = NEXT_LETTER_REACH_EM * sign.size;
        let from = order.partition_point(|&other| items[other].x0 < sign.x0 - reach);
        let to = order.partition_point(|&other| items[other].x0 <= sign.x1 + reach);
        let mut size = None;
        for item in order[from..to].iter().map(|&other| &items[other]) {
            let is_a_letter = matches!(item.kind, Kind::Letter | Kind::Digit | Kind::Sign);
            let off = (item.base + AXIS_HEIGHT_EM * item.size - axis).abs() / item.size;
            if !is_a_letter || item.tall || off > OWN_AXIS_SLACK_EM {
                continue;
            }
            if (item.size - sign.size).abs() <= 0.05 * sign.size {
                return sign.size;
            }
            let gap = (item.x0 - sign.x1).max(sign.x0 - item.x1);
            let is_of_the_row =
                gap <= BESIDE_EM * sign.size || item.size >= TEXT_MIN_RATIO * sign.size;
            if off <= OTHER_AXIS_SLACK_EM && is_of_the_row {
                size = Some(item.size.max(size.unwrap_or(0.0)));
            }
        }
        size.unwrap_or(sign.size)
    };
    let sizes: Vec<(usize, f64)> = (0..items.len())
        .filter(|&index| is_centred(&items[index]))
        .map(|index| (index, size_of_the_row(&items[index])))
        .collect();
    for (index, size) in sizes {
        let sign = &mut items[index];
        sign.size = size;
        sign.base = (sign.top + sign.bottom) / 2.0 - AXIS_HEIGHT_EM * size;
    }
}

pub(super) fn level_tall_fences(items: &mut [Item]) {
    let is_an_operand =
        |item: &Item| !item.tall && matches!(item.kind, Kind::Letter | Kind::Digit | Kind::Formula);
    let levels: Vec<(usize, f64)> = (0..items.len())
        .filter(|&index| items[index].tall && items[index].kind == Kind::Delimiter)
        .filter_map(|index| {
            let fence = &items[index];
            let em = fence.size;
            let gap = |item: &Item| (item.x0 - fence.x1).max(fence.x0 - item.x1);
            items
                .iter()
                .filter(|item| {
                    is_an_operand(item)
                        && (item.size - em).abs() <= 0.1 * em
                        && (item.base - fence.base).abs() <= 0.4 * em
                        && gap(item) <= em
                })
                .min_by(|a, b| {
                    let is_built = |item: &Item| item.kind == Kind::Formula;
                    is_built(a)
                        .cmp(&is_built(b))
                        .then(gap(a).total_cmp(&gap(b)))
                })
                .map(|item| (index, item.base))
        })
        .collect();
    for (index, base) in levels {
        items[index].base = base;
    }
}

pub(super) fn shrink_fences(items: &mut [Item]) {
    let mut shrunk = Vec::new();
    for open in 0..items.len() {
        let fence = &items[open];
        let em = fence.size;
        let Some(closing) = closing_bracket(fence).filter(|_| fence.top - fence.bottom <= 1.5 * em)
        else {
            continue;
        };
        let is_a_twin = |item: &Item| {
            item.size == em
                && (item.base - fence.base).abs() <= 0.05 * em
                && (item.plain == closing || item.plain == fence.plain)
        };
        let mut twins: Vec<usize> = (0..items.len())
            .filter(|&index| {
                index != open && items[index].x0 >= fence.x1 && is_a_twin(&items[index])
            })
            .collect();
        twins.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
        let mut depth = 1;
        let close = twins.into_iter().find(|&index| {
            depth += if items[index].plain == closing { -1 } else { 1 };
            depth == 0
        });
        let Some(close) = close else {
            continue;
        };
        let is_large = |item: &Item| item.size > SCRIPT_MAX_RATIO * em;
        let on_the_row = |item: &Item, reach: f64| (item.base - fence.base).abs() <= reach * em;
        let inside: Vec<&Item> = items
            .iter()
            .filter(|item| {
                item.x0 >= fence.x1 - 0.1 * em
                    && item.x1 <= items[close].x0 + 0.1 * em
                    && on_the_row(item, 0.4)
                    && !is_a_twin(item)
            })
            .collect();
        let row = inside.iter().find(|item| on_the_row(item, 0.1));
        let host = items
            .iter()
            .filter(|item| {
                is_large(item)
                    && item.x1 <= fence.x0 + 0.1 * em
                    && item.x1 >= fence.x0 - EXPONENT_REACH_EM * em
                    && on_the_row(item, 0.8)
                    && !is_a_twin(item)
            })
            .max_by(|a, b| a.x1.total_cmp(&b.x1));
        if let (Some(row), Some(host)) = (row, host)
            && !inside.iter().any(|item| is_large(item))
            && (host.base - row.base).abs() >= 0.15 * em
        {
            shrunk.extend([open, close].map(|index| (index, row.base, row.size)));
        }
    }
    for (index, base, size) in shrunk {
        items[index].base = base;
        items[index].size = size;
    }
}

const EXPONENT_REACH_EM: f64 = 8.0;

fn closing_bracket(item: &Item) -> Option<&'static str> {
    if !matches!(item.kind, Kind::Delimiter | Kind::Sign) {
        return None;
    }
    match item.plain.as_str() {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        _ => None,
    }
}

fn closing_fence(item: &Item) -> Option<&'static str> {
    if !item.math || !matches!(item.kind, Kind::Sign | Kind::Delimiter) {
        return None;
    }
    Some(match item.plain.as_str() {
        "(" => ")",
        "[" => "]",
        "{" => "}",
        "|" => "|",
        "\u{2016}" => "\u{2016}",
        "\u{27E8}" => "\u{27E9}",
        _ => return None,
    })
}

pub(super) fn settle_fences(items: &mut [Item]) {
    let has_a_known_place = |item: &Item| item.tall && item.glyphs.len() == 1;
    let mut settled = vec![false; items.len()];
    for open in 0..items.len() {
        let fence = &items[open];
        let Some(closing) =
            closing_fence(fence).filter(|_| !settled[open] && !has_a_known_place(fence))
        else {
            continue;
        };
        let em = fence.size;
        let close = (0..items.len())
            .filter(|&index| {
                let item = &items[index];
                index != open
                    && !settled[index]
                    && item.math
                    && !has_a_known_place(item)
                    && item.plain == closing
                    && item.x0 >= fence.x1
                    && item.size == em
                    && (item.base - fence.base).abs() < 0.05 * em
            })
            .min_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
        let Some(close) = close else {
            continue;
        };
        let holds_its_own_row = items.iter().any(|item| {
            (item.base - fence.base).abs() <= 0.05 * em
                && (-0.1..=0.3).contains(&((item.x0 - fence.x1) / em))
        });
        if holds_its_own_row {
            continue;
        }
        let row: Vec<&Item> = items
            .iter()
            .filter(|item| {
                item.x0 >= fence.x1 - 0.1 * em
                    && item.x1 <= items[close].x0 + 0.1 * em
                    && item.size > SCRIPT_MAX_RATIO * em
                    && (-0.05..=2.0).contains(&((fence.base - item.base) / em))
            })
            .collect();
        let first = row.iter().min_by(|a, b| a.x0.total_cmp(&b.x0));
        let last = row.iter().max_by(|a, b| a.x1.total_cmp(&b.x1));
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        let base = first.base;
        if first.x0 - fence.x1 <= 0.5 * em
            && items[close].x0 - last.x1 <= 0.5 * em
            && (base - fence.base).abs() > 0.2 * em
            && row.iter().all(|item| (item.base - base).abs() <= 0.1 * em)
        {
            for index in [open, close] {
                items[index].base = base;
                settled[index] = true;
            }
        }
    }
}
