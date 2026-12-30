use std::ops::RangeInclusive;

use oximd_core::{OPERATOR_NAMES, SignShape};

use super::super::read_page::{ReadText, TextTurn};
use super::{ReadSign, middle};

const SAME_SIZE_AS_THE_TEXT: RangeInclusive<f64> = 0.85..=1.18;
const TEXT_REACH_EM: f64 = 6.0;
const ROW_SPREAD_EM: f64 = 0.1;
const ROW_GAP_EM: f64 = 2.0;
const MIN_SHARED_HEIGHT: f64 = 0.6;
const CONTENT_GAP_EM: f64 = 0.6;
const CLOSEST_EM: f64 = -0.15;
const FARTHEST_EM: f64 = 2.5;
const MAX_OVERHANG_EM: f64 = 1.5;
const MAX_STICKING_OUT_EM: f64 = 0.7;
const BESIDE_A_SIGN_EM: f64 = 0.3;
const BREAK_IN_A_BAR_EM: f64 = 2.2;
const SAME_LEVEL_EM: f64 = 0.12;
const TOUCH_EM: f64 = 0.05;
const ROOT_TO_BAR_EM: (f64, f64) = (0.9, 0.5);
const ROOT_DEPTH_EM: f64 = 0.3;
const BAR_OVER_EM: f64 = 0.1;
const LETTER_TO_EXPONENT: f64 = 1.25;
const EXPONENT_REACH_EM: f64 = 1.6;
const EXPONENT_RISE_EM: f64 = 0.15;
const SAME_CENTRE_EM: f64 = 0.15;
const SMALL_GAP_EM: (f64, f64) = (0.15, 0.3);
const MIN_WIDTH_EM: f64 = 0.2;
const AXIS_EM: f64 = 0.25;
const BESIDE_EM: f64 = 1.2;
const ON_ITS_AXIS_EM: f64 = 0.15;
const BAR_OFF_ITS_AXIS_EM: f64 = 0.3;
const OPERATOR_OFF_ITS_AXIS_EM: f64 = 0.45;

pub(super) fn size_of_the_text(sign: &ReadSign, size: f64, texts: &[ReadText]) -> f64 {
    let distance = |text: &ReadText| {
        let aside = (text.left - sign.right)
            .max(sign.left - text.right)
            .max(0.0);
        aside + (text.baseline - sign.baseline).abs()
    };
    texts
        .iter()
        .filter(|text| text.turn == TextTurn::Level && !text.code)
        .filter(|text| SAME_SIZE_AS_THE_TEXT.contains(&(size / text.size)))
        .map(|text| (distance(text), text.size))
        .filter(|(distance, size)| *distance <= TEXT_REACH_EM * size)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(size, |(_, size)| size)
}

pub(super) fn level_rows(signs: &mut [ReadSign]) {
    let mut order: Vec<usize> = (0..signs.len())
        .filter(|&at| !signs[at].is_tall() && !signs[at].is_an_accent())
        .collect();
    order.sort_by(|&a, &b| signs[a].left.total_cmp(&signs[b].left));
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for at in order {
        let sign = &signs[at];
        let goes_on = |row: &&mut Vec<usize>| {
            let last = &signs[row[row.len() - 1]];
            last.size == sign.size
                && sign.left - last.right <= ROW_GAP_EM * sign.size
                && (last.baseline - sign.baseline).abs() <= ROW_SPREAD_EM * sign.size
        };
        let nearest = rows.iter_mut().filter(goes_on).min_by(|a, b| {
            let off = |row: &[usize]| (signs[row[row.len() - 1]].baseline - sign.baseline).abs();
            off(a).total_cmp(&off(b))
        });
        match nearest {
            Some(row) => row.push(at),
            None => rows.push(vec![at]),
        }
    }
    for row in rows {
        let base = middle(row.iter().map(|&at| signs[at].baseline).collect());
        for at in row {
            if (signs[at].baseline - base).abs() <= 2.0 * ROW_SPREAD_EM * signs[at].size {
                signs[at].baseline = base;
            }
        }
    }
}

pub(super) fn pair_fences(signs: &mut [ReadSign]) {
    let mut order: Vec<usize> = (0..signs.len()).filter(|&at| signs[at].is_tall()).collect();
    order.sort_by(|&a, &b| signs[a].left.total_cmp(&signs[b].left));
    let mut open: Vec<usize> = Vec::new();
    for at in order {
        let sign = &signs[at];
        let opening = match sign.text.as_str() {
            "(" | "[" | "{" => {
                open.push(at);
                continue;
            }
            ")" => "(",
            "]" => "[",
            "}" => "{",
            _ => continue,
        };
        let faces = |&other: &usize| {
            let other = &signs[other];
            let shared = sign.bottom.min(other.bottom) - sign.top.max(other.top);
            let height = (sign.bottom - sign.top).min(other.bottom - other.top);
            other.text == opening && shared >= MIN_SHARED_HEIGHT * height
        };
        let Some(place) = open.iter().rposition(faces) else {
            continue;
        };
        let other = open[place];
        open.truncate(place);
        let top = (signs[at].top + signs[other].top) / 2.0;
        let bottom = (signs[at].bottom + signs[other].bottom) / 2.0;
        for at in [at, other] {
            (signs[at].top, signs[at].bottom) = (top, bottom);
        }
    }
}

pub(super) fn join_broken_bars(bars: &mut Vec<ReadSign>, signs: &[ReadSign]) {
    bars.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut at = 0;
    while at < bars.len() {
        match (at + 1..bars.len()).find(|&next| goes_on_over(&bars[at], &bars[next], signs)) {
            Some(next) => bars[at].right = bars.remove(next).right,
            None => at += 1,
        }
    }
}

fn goes_on_over(bar: &ReadSign, next: &ReadSign, signs: &[ReadSign]) -> bool {
    let em = bar.size;
    let level = (bar.middle() + next.middle()) / 2.0;
    let gap = bar.right..=next.left;
    let beside = || signs.iter().filter(|sign| gap.contains(&sign.center()));
    let stands_on_the_level =
        |sign: &ReadSign| sign.top < level - TOUCH_EM * em && level + TOUCH_EM * em < sign.bottom;
    next.left - bar.right <= BREAK_IN_A_BAR_EM * em
        && (bar.middle() - next.middle()).abs() <= SAME_LEVEL_EM * em
        && !beside().any(stands_on_the_level)
        && beside().any(|sign| (sign.top - level).max(level - sign.bottom) <= CONTENT_GAP_EM * em)
}

pub(super) fn fit_roots(signs: &mut [ReadSign], bars: &mut Vec<ReadSign>) {
    for at in 0..signs.len() {
        if signs[at].text != "\u{221A}" {
            continue;
        }
        let bar = match bar_of(&signs[at], bars) {
            Some(bar) => bar,
            None => match bar_over_the_next(at, signs) {
                Some(bar) => {
                    bars.push(bar);
                    bars.len() - 1
                }
                None => continue,
            },
        };
        let bar = &mut bars[bar];
        bar.left = bar.left.min(signs[at].right);
        let (level, em) = (bar.middle(), signs[at].size);
        let mut bottom = signs[at].bottom;
        let reach = level..=bottom + ROOT_DEPTH_EM * em;
        for (_, sign) in signs
            .iter_mut()
            .enumerate()
            .filter(|(other, _)| *other != at)
        {
            let is_held =
                (bar.left..=bar.right).contains(&sign.center()) && reach.contains(&sign.middle());
            if is_held {
                bottom = bottom.max(sign.bottom);
                sign.top = sign.top.max(level);
            }
        }
        let root = &mut signs[at];
        root.shape = SignShape::Tall;
        (root.right, root.top, root.bottom) = (bar.left, level, bottom);
    }
}

fn bar_of(root: &ReadSign, bars: &[ReadSign]) -> Option<usize> {
    let em = root.size;
    let distance = |bar: &ReadSign| {
        let (aside, above) = (bar.left - root.right, (bar.middle() - root.top).abs());
        let meets = bar.left >= root.center()
            && bar.right > root.right
            && aside <= ROOT_TO_BAR_EM.0 * em
            && above <= ROOT_TO_BAR_EM.1 * em;
        meets.then(|| aside.abs() + above)
    };
    (0..bars.len())
        .filter_map(|at| Some((at, distance(&bars[at])?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(at, _)| at)
}

fn bar_over_the_next(at: usize, signs: &[ReadSign]) -> Option<ReadSign> {
    let root = &signs[at];
    let em = root.size;
    let is_beside = |sign: &&ReadSign| {
        sign.center() > root.right
            && sign.left - root.right <= CONTENT_GAP_EM * em
            && (root.top..=root.bottom + ROOT_DEPTH_EM * em).contains(&sign.middle())
    };
    let after = || signs[at + 1..].iter();
    let first = after().find(is_beside)?;
    let last = match first.text.as_str() {
        "(" => after().find(|sign| sign.text == ")" && sign.left > first.left)?,
        text if text.chars().all(|ch| ch.is_ascii_digit()) => after()
            .filter(|sign| sign.text.chars().all(|ch| ch.is_ascii_digit()))
            .fold(
                first,
                |last, sign| if sign.goes_on_after(last) { sign } else { last },
            ),
        text if text.chars().all(char::is_alphabetic) => first,
        _ => return None,
    };
    let level = first.top.min(root.top) - BAR_OVER_EM * em;
    Some(ReadSign {
        text: String::new(),
        shape: SignShape::Bar,
        left: root.right,
        right: last.right,
        top: level,
        bottom: level,
        ..root.clone()
    })
}

pub(super) fn part_small_fractions(signs: &mut [ReadSign], bars: &mut Vec<ReadSign>) {
    for upper in 0..signs.len() {
        let Some(lower) = lower_figure(upper, signs) else {
            continue;
        };
        let (above, below) = (&signs[upper], &signs[lower]);
        let (left, right) = (above.left.min(below.left), above.right.max(below.right));
        let size = above.size.min(below.size);
        let level = (above.bottom + below.top) / 2.0;
        let is_parted = |bar: &ReadSign| {
            (above.middle()..below.middle()).contains(&bar.middle())
                && (bar.left..=bar.right).contains(&above.center())
        };
        if bars.iter().any(is_parted) {
            continue;
        }
        bars.push(ReadSign {
            text: String::new(),
            shape: SignShape::Bar,
            left,
            right,
            top: level,
            bottom: level,
            size,
            ..above.clone()
        });
        for at in [upper, lower] {
            let half = signs[at].width() / 2.0;
            let center = (left + right) / 2.0;
            (signs[at].left, signs[at].right) = (center - half, center + half);
            signs[at].size = size;
        }
        signs[upper].bottom = signs[upper].bottom.min(level);
        signs[lower].top = signs[lower].top.max(level);
    }
}

fn lower_figure(upper: usize, signs: &[ReadSign]) -> Option<usize> {
    let above = &signs[upper];
    let is_a_figure = |sign: &ReadSign| {
        sign.shape == SignShape::Usual && sign.text.chars().all(char::is_alphanumeric)
    };
    if !is_a_figure(above) {
        return None;
    }
    let is_the_letter = |sign: &&ReadSign| {
        is_a_figure(sign)
            && sign.size >= LETTER_TO_EXPONENT * above.size
            && sign.right <= above.center()
            && above.left - sign.right <= EXPONENT_REACH_EM * sign.size
            && sign.top <= above.bottom + EXPONENT_REACH_EM * sign.size
            && above.middle() < sign.middle()
    };
    let letter = signs
        .iter()
        .filter(is_the_letter)
        .max_by(|a, b| a.right.total_cmp(&b.right))?;
    let em = letter.size;
    (0..signs.len()).find(|&lower| {
        let below = &signs[lower];
        lower != upper
            && is_a_figure(below)
            && em >= LETTER_TO_EXPONENT * below.size
            && (above.center() - below.center()).abs() <= SAME_CENTRE_EM * em
            && (-SMALL_GAP_EM.0..=SMALL_GAP_EM.1).contains(&((below.top - above.bottom) / em))
            && below.baseline <= letter.baseline - EXPONENT_RISE_EM * em
    })
}

pub(super) fn settle_names(signs: &mut [ReadSign]) {
    let mut names: Vec<Vec<usize>> = Vec::new();
    for at in 0..signs.len() {
        let sign = &signs[at];
        if sign.shape != SignShape::Usual || !sign.text.chars().all(|ch| ch.is_ascii_lowercase()) {
            continue;
        }
        let goes_on = |name: &&mut Vec<usize>| {
            let last = &signs[name[name.len() - 1]];
            sign.stands_right_after(last)
        };
        match names.iter_mut().rev().find(goes_on) {
            Some(name) => name.push(at),
            None => names.push(vec![at]),
        }
    }
    for name in names {
        let slanted = name.iter().filter(|&&at| signs[at].slanted).count();
        let letters: String = name.iter().map(|&at| signs[at].text.as_str()).collect();
        if OPERATOR_NAMES.contains(&letters.as_str()) && 2 * slanted < name.len() {
            for at in name {
                (signs[at].slanted, signs[at].bold, signs[at].math) = (false, false, false);
            }
        }
    }
}

type Place = (f64, f64, f64, f64);

pub(super) fn fit_bars(bars: &mut [ReadSign], signs: &[ReadSign]) {
    let seen: Vec<ReadSign> = bars.to_vec();
    let letters: Vec<&ReadSign> = letters_of(signs);
    for (at, bar) in bars.iter_mut().enumerate() {
        let (mut around, mut walls): (Vec<&ReadSign>, Vec<&ReadSign>) = seen
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != at)
            .map(|(_, other)| other)
            .partition(|other| other.width() < bar.width());
        walls.retain(|wall| (wall.left..=wall.right).contains(&bar.center()));
        let highest = walls.iter().map(|wall| wall.bottom);
        let highest = highest.filter(|&y| y <= bar.top).fold(f64::MIN, f64::max);
        let lowest = walls.iter().map(|wall| wall.top);
        let lowest = lowest.filter(|&y| y >= bar.bottom).fold(f64::MAX, f64::min);
        around.extend(signs);
        around.retain(|sign| (highest..=lowest).contains(&((sign.top + sign.bottom) / 2.0)));
        let (above, below) = (held(&around, bar, true), held(&around, bar, false));
        let (Some(above), Some(below)) = (above, below) else {
            continue;
        };
        let (left, right) = (above.0.min(below.0), above.2.max(below.2));
        let fits = |gap: f64| (-MAX_OVERHANG_EM..=MAX_STICKING_OUT_EM).contains(&(gap / bar.size));
        if fits(bar.left - left) && fits(right - bar.right) {
            (bar.left, bar.right) = (left, right);
        }
        if let Some((_, axis)) = axis_beside(bar, &letters, BAR_OFF_ITS_AXIS_EM)
            && above.3 <= below.1
        {
            let room = ON_ITS_AXIS_EM * bar.size;
            let level = bar.middle().clamp(axis - room, axis + room);
            let level = level.clamp(above.3, below.1);
            (bar.top, bar.bottom) = (level, level);
        }
    }
}

fn letters_of(signs: &[ReadSign]) -> Vec<&ReadSign> {
    let is_a_letter = |sign: &&ReadSign| !sign.is_tall() && !sign.is_an_accent();
    signs.iter().filter(is_a_letter).collect()
}

fn axis_beside(sign: &ReadSign, letters: &[&ReadSign], most_off: f64) -> Option<(f64, f64)> {
    let axis = |letter: &&ReadSign| {
        let em = letter.size;
        let gap = (letter.left - sign.right).max(sign.left - letter.right);
        let axis = letter.baseline - AXIS_EM * em;
        let is_beside = SAME_SIZE_AS_THE_TEXT.contains(&(em / sign.size))
            && (-BAR_OVER_EM..=BESIDE_EM).contains(&(gap / em));
        (is_beside && (axis - sign.middle()).abs() <= most_off * em).then_some((gap, axis))
    };
    let axes = letters.iter().filter_map(axis);
    axes.min_by(|a, b| a.0.total_cmp(&b.0))
}

pub(super) fn level_operators(signs: &mut [ReadSign], bars: &[ReadSign]) {
    for at in 0..signs.len() {
        let sign = &signs[at];
        if !sign.is_an_operator() {
            continue;
        }
        let of_a_letter = axis_beside(sign, &letters_of(signs), OPERATOR_OFF_ITS_AXIS_EM);
        let of_a_bar = bars.iter().filter_map(|bar| {
            let gap = bar.left - sign.right;
            let is_after = bar.left > sign.center() && gap <= BESIDE_EM * sign.size;
            let off = (bar.middle() - sign.middle()).abs();
            (is_after && off <= OPERATOR_OFF_ITS_AXIS_EM * sign.size).then(|| (gap, bar.middle()))
        });
        let axis = of_a_letter
            .into_iter()
            .chain(of_a_bar)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, axis)) = axis {
            let drop = axis - sign.middle();
            signs[at].top += drop;
            signs[at].bottom += drop;
        }
    }
}

pub(super) fn end_integrals_at_their_bars(signs: &mut [ReadSign], bars: &[ReadSign]) {
    for sign in signs.iter_mut().filter(|sign| sign.is_an_integral()) {
        let hangs_over = |bar: &&ReadSign| {
            (sign.left..sign.right).contains(&bar.left)
                && bar.right > sign.right
                && (sign.top..=sign.bottom).contains(&bar.middle())
        };
        let start = bars.iter().filter(hangs_over).map(|bar| bar.left);
        let start = start.fold(sign.right, f64::min);
        sign.right = start.max(sign.left + MIN_WIDTH_EM * sign.size);
    }
}

fn held(signs: &[&ReadSign], bar: &ReadSign, above: bool) -> Option<Place> {
    let em = bar.size;
    let place = |sign: &ReadSign| (sign.left, sign.top, sign.right, sign.bottom);
    let mut rest: Vec<Place> = signs
        .iter()
        .filter(|sign| (bar.left..=bar.right).contains(&sign.center()))
        .map(|sign| place(sign))
        .filter(|&(_, top, _, bottom)| {
            let gap = if above {
                bar.top - bottom
            } else {
                top - bar.bottom
            };
            (CLOSEST_EM..=FARTHEST_EM).contains(&(gap / em))
        })
        .collect();
    let around = |a: Place, b: Place| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3));
    let nearest: Vec<Place> = rest
        .extract_if(.., |&mut (_, top, _, bottom)| {
            let gap = if above {
                bar.top - bottom
            } else {
                top - bar.bottom
            };
            gap <= CONTENT_GAP_EM * em
        })
        .collect();
    let mut whole = nearest.into_iter().reduce(around)?;
    loop {
        let joined: Vec<Place> = rest
            .extract_if(.., |place| place.1 < whole.3 && place.3 > whole.1)
            .collect();
        if joined.is_empty() {
            return Some(whole);
        }
        whole = joined.into_iter().fold(whole, around);
    }
}

pub(super) fn is_seen_as_a_sign(text: &ReadText, signs: &[ReadSign], bars: &[ReadSign]) -> bool {
    let middle = text.baseline - 0.3 * text.size;
    let room = BESIDE_A_SIGN_EM * text.size;
    signs.iter().chain(bars).any(|sign| {
        sign.left - room <= text.left
            && text.right <= sign.right + room
            && (sign.top - room..=sign.bottom + room).contains(&middle)
    })
}

pub(super) fn as_a_minus(sign: &mut ReadSign) {
    if sign.shape == SignShape::Usual && matches!(sign.text.as_str(), "\u{2013}" | "\u{2014}") {
        sign.text = "\u{2212}".to_string();
    }
}
