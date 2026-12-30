use super::compose::compose;
use super::letters::PRODUCT_MAX_LETTERS;
use super::scripts::{is_pushed_away_from, is_script_of};
use super::structures::{
    cloned, extent, fold_apart, height, joined, remove, those_drawn_in, tight, words_of_the_text,
    wordy,
};
use super::*;

type Folded = Option<(Item, Vec<usize>)>;

enum Reading {
    Folded(Item, Vec<usize>),
    Blocked,
    Nothing,
}

const OPEN_TOP_BONUS: f64 = 1.0;

pub(super) fn fold_bars(items: &mut Vec<Item>, bars: Vec<Bar>) {
    let mut ranked: Vec<(f64, Bar)> = bars
        .into_iter()
        .map(|bar| {
            let bonus = if carries_something(items, bar) {
                0.0
            } else {
                OPEN_TOP_BONUS
            };
            (bar.x1 - bar.x0 - bonus, bar)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let bars: Vec<Bar> = ranked.into_iter().map(|(_, bar)| bar).collect();
    let mut blocked: Vec<Bar> = Vec::new();
    for (at, &bar) in bars.iter().enumerate() {
        if !fold_bar(items, bar, &bars, &[&bars[at + 1..], &blocked]) {
            blocked.push(bar);
        }
    }
    for bar in blocked {
        fold_bar(items, bar, &bars, &[]);
    }
}

fn carries_something(items: &[Item], bar: Bar) -> bool {
    items.iter().any(|item| {
        bar.covers(item.center(), item.center())
            && (-0.08..=0.9).contains(&((item.bottom - bar.y) / item.size))
    })
}

fn fold_bar(items: &mut Vec<Item>, bar: Bar, bars: &[Bar], waiting: &[&[Bar]]) -> bool {
    match read_bar(items, bar, bars, waiting) {
        Reading::Folded(item, consumed) => {
            remove(items, &consumed);
            items.push(item);
            true
        }
        Reading::Nothing => true,
        Reading::Blocked => false,
    }
}

fn read_bar(items: &[Item], bar: Bar, bars: &[Bar], waiting: &[&[Bar]]) -> Reading {
    let is_parted = |consumed: &[usize]| {
        waiting.iter().copied().flatten().any(|other| {
            consumed.iter().any(|&index| {
                let item = &items[index];
                other.covers(item.center(), item.center())
                    && (bar.y < other.y && other.y <= item.bottom + 0.08 * item.size
                        || bar.y > other.y && other.y >= item.top - 0.08 * item.size)
            })
        })
    };
    let mut is_blocked = false;
    for read in [
        read_with_its_sides,
        root_under,
        fraction_on,
        underline_on,
        overline_on,
    ] {
        let Some((item, consumed)) = read(items, bar) else {
            continue;
        };
        if takes_the_row_above(items, bar, &consumed, bars) {
            continue;
        }
        if !is_parted(&consumed) {
            return Reading::Folded(item, consumed);
        }
        is_blocked = true;
        if item.tex.starts_with("\\sqrt") {
            break;
        }
    }
    if is_blocked {
        Reading::Blocked
    } else {
        Reading::Nothing
    }
}

const SIDE_REACH_EM: f64 = 5.0;

fn read_with_its_sides(items: &[Item], bar: Bar) -> Folded {
    let mut around = Vec::new();
    let mut sides: [Vec<Item>; 2] = Default::default();
    for item in items {
        let reach = SIDE_REACH_EM * item.size;
        let (above, below) = (item.bottom - bar.y, bar.y - item.top);
        if above.max(below) > reach || item.x1 < bar.x0 - reach || item.x0 > bar.x1 + reach {
            continue;
        }
        let is_beside = !bar.covers(item.center(), item.center());
        let side = if is_beside {
            &mut around
        } else {
            &mut sides[usize::from(above > below)]
        };
        side.push(item.clone());
    }
    if !sides
        .iter_mut()
        .map(fold_apart)
        .fold(false, |any, folded| any | folded)
    {
        return None;
    }
    let [under, over] = sides;
    let trial = [around, under, over].concat();
    let (item, _) = root_under(&trial, bar)
        .or_else(|| fraction_on(&trial, bar).filter(|(_, sides)| are_alike(&trial, bar, sides)))?;
    let consumed = those_drawn_in(items, &item);
    Some((item, consumed))
}

fn are_alike(items: &[Item], bar: Bar, sides: &[usize]) -> bool {
    let largest = |above: bool| {
        sides
            .iter()
            .map(|&index| &items[index])
            .filter(|item| (item.base > bar.y) == above)
            .map(|item| item.size)
            .fold(0.0, f64::max)
    };
    let (over, under) = (largest(true), largest(false));
    over.min(under) >= SCRIPT_MAX_RATIO * over.max(under)
}

fn root_under(items: &[Item], bar: Bar) -> Folded {
    let radical = (0..items.len())
        .filter(|&index| {
            let sign = &items[index];
            sign.kind == Kind::Radical
                && (sign.x1 - bar.x0).abs() <= 0.35 * sign.size
                && (sign.top - bar.y).abs() <= 0.35 * sign.size
        })
        .min_by(|&a, &b| {
            (items[a].x1 - bar.x0)
                .abs()
                .total_cmp(&(items[b].x1 - bar.x0).abs())
        })?;
    let sign = &items[radical];
    let size = sign.size;
    let slack = 0.15 * size;
    let radicand: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            index != radical
                && item.x0 >= bar.x0 - slack
                && item.x1 <= bar.x1 + slack
                && item.base < bar.y
                && item.top <= bar.y + 0.3 * item.size
                && item.bottom >= sign.bottom - 0.2 * size
        })
        .collect();
    if radicand.is_empty() {
        return None;
    }
    let mut degree: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            index != radical
                && !radicand.contains(&index)
                && item.size <= 0.8 * size
                && item.x1 <= sign.x0 + 0.7 * sign.width()
                && item.x0 >= sign.x0 - 1.5 * size
                && item.bottom >= (sign.bottom + sign.top) / 2.0 - 0.2 * size
                && item.base <= sign.top
        })
        .collect();
    if extent(items, &degree).1 < sign.x0 - DEGREE_MAX_GAP_EM * size {
        degree.clear();
    }
    let inner = compose(cloned(items, &radicand));
    let (tex, plain) = if degree.is_empty() {
        (
            format!("\\sqrt{{{}}}", inner.tex),
            format!("\u{221A}({})", inner.operand),
        )
    } else {
        let degree = compose(cloned(items, &degree));
        (
            format!("\\sqrt[{}]{{{}}}", degree.tex, inner.tex),
            format!("\u{221A}[{}]({})", degree.operand, inner.operand),
        )
    };
    let consumed = [radicand, degree, vec![radical]].concat();
    let place = (inner.base, inner.size);
    let mut root = joined(items, &consumed, place, tex, plain);
    root.x1 = root.x1.max(bar.x1);
    root.bottom = sign.bottom;
    root.top = bar.y + 0.05 * size;
    Some((root, consumed))
}

const DEGREE_MAX_GAP_EM: f64 = 0.02;

fn bar_side(
    items: &[Item],
    near: &[usize],
    bar: Bar,
    above: bool,
    slack: f64,
) -> Option<Vec<usize>> {
    let inside = |item: &Item| item.x0 >= bar.x0 - slack && item.x1 <= bar.x1 + slack;
    let clear = |item: &Item| {
        if above {
            item.bottom >= bar.y - 0.08 * item.size
        } else {
            item.top <= bar.y + 0.08 * item.size
        }
    };
    let close = |item: &Item| {
        if above {
            item.bottom <= bar.y + 0.9 * item.size
        } else {
            item.top >= bar.y - 0.9 * item.size
        }
    };
    let candidates: Vec<usize> = near
        .iter()
        .copied()
        .filter(|&index| {
            let item = &items[index];
            item.kind != Kind::Accent && inside(item) && clear(item) && close(item)
        })
        .collect();
    let distance = |index: usize| {
        let item = &items[index];
        if above {
            item.bottom - bar.y
        } else {
            bar.y - item.top
        }
        .abs()
    };
    let mut anchor = candidates.iter().copied().min_by(|&a, &b| {
        distance(a)
            .total_cmp(&distance(b))
            .then_with(|| items[b].size.total_cmp(&items[a].size))
    })?;
    while let Some(larger) = larger_beside(items, &candidates, anchor) {
        anchor = larger;
    }
    let anchor = &items[anchor];
    let (low, high) = (
        anchor.base - 0.45 * anchor.size,
        anchor.base + 0.6 * anchor.size,
    );
    let band = |item: &Item| {
        item.base >= low
            && item.base <= high
            && SCRIPT_MAX_RATIO * item.size <= anchor.size
            && clear(item)
    };
    if near.iter().any(|&index| {
        let item = &items[index];
        let touch = if item.size <= SCRIPT_MAX_RATIO * anchor.size {
            slack
        } else {
            0.0
        };
        band(item) && !inside(item) && item.x1 > bar.x0 + touch && item.x0 < bar.x1 - touch
    }) {
        return None;
    }
    let (mut side, mut rest): (Vec<usize>, Vec<usize>) = near
        .iter()
        .copied()
        .filter(|&index| inside(&items[index]) && clear(&items[index]))
        .partition(|&index| band(&items[index]));
    let mut found = side.len();
    while found > 0 {
        let is_script = |index: &usize| {
            let small = &items[*index];
            side.iter().map(|&host| &items[host]).any(|host| {
                is_script_of(small, host)
                    || (small.base < host.base) == above && is_pushed_away_from(small, host)
            })
        };
        let (scripts, others): (Vec<usize>, Vec<usize>) = rest.into_iter().partition(is_script);
        found = scripts.len();
        side.extend(scripts);
        rest = others;
    }
    let (from, to) = extent(items, &side);
    let is_level = |item: &Item| {
        !inside(item)
            && !item.tall
            && (item.base - anchor.base).abs() <= 0.05 * anchor.size
            && (item.size - anchor.size).abs() <= 0.05 * anchor.size
    };
    let is_an_index = |item: &Item| {
        !inside(item)
            && item.size <= SCRIPT_MAX_RATIO * anchor.size
            && (item.base - anchor.base).abs() <= 0.6 * anchor.size
    };
    let reach = |item: &Item| {
        let share = if item.is_text_letter() {
            TEXT_GOES_ON_EM
        } else {
            FORMULA_GOES_ON_EM
        };
        share * anchor.size
    };
    let mut from_past_indices = from + slack;
    while let Some(index) = items.iter().find(|item| {
        is_an_index(item)
            && item.x0 < from_past_indices
            && (0.0..=slack + reach(item)).contains(&(from_past_indices - item.x1))
    }) {
        from_past_indices = index.x0;
    }
    let row_goes_on = near.iter().any(|&index| {
        let item = &items[index];
        is_level(item) && (item.x0 - to).max(from - item.x1) <= reach(item)
    }) || from_past_indices < from
        && items.iter().any(|item| {
            is_level(item) && (-slack..=reach(item)).contains(&(from_past_indices - item.x1))
        });
    (!row_goes_on).then_some(side)
}

fn larger_beside(items: &[Item], candidates: &[usize], index: usize) -> Option<usize> {
    let small = &items[index];
    let stands_beside = |a: &Item, b: &Item| {
        a.top.min(b.top) - a.bottom.max(b.bottom) >= 0.1 * a.size.min(b.size)
            && a.x1.min(b.x1) - a.x0.max(b.x0) <= 0.6 * a.width().min(b.width())
    };
    let is_beside_its_row = |large: &Item| {
        candidates
            .iter()
            .map(|&other| &items[other])
            .filter(|other| other.size == small.size && other.base == small.base)
            .any(|other| stands_beside(large, other) || is_script_of(other, large))
    };
    candidates
        .iter()
        .copied()
        .filter(|&other| {
            SCRIPT_MAX_RATIO * items[other].size > small.size && is_beside_its_row(&items[other])
        })
        .max_by(|&a, &b| items[a].size.total_cmp(&items[b].size))
}

const TEXT_GOES_ON_EM: f64 = 0.4;
const FORMULA_GOES_ON_EM: f64 = 0.2;

fn fraction_on(items: &[Item], bar: Bar) -> Folded {
    let size = items
        .iter()
        .filter(|item| {
            bar.covers(item.center(), item.center())
                && ((item.base - bar.y).abs() <= 1.5 * item.size
                    || gap_to(item, bar.y) <= 0.9 * item.size)
        })
        .map(|item| item.size)
        .fold(0.0, f64::max);
    let width = bar.x1 - bar.x0;
    if size <= 0.0 || width < 0.3 * size {
        return None;
    }
    let near: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            item.x1 > bar.x0 - item.size
                && item.x0 < bar.x1 + item.size
                && ((item.base - bar.y).abs() <= 2.5 * item.size.max(size)
                    || gap_to(item, bar.y) <= 0.9 * item.size)
        })
        .collect();
    let slack = 0.15 * size;
    let numerator = bar_side(items, &near, bar, true, slack)?;
    let denominator = bar_side(items, &near, bar, false, slack)?;
    if numerator.is_empty()
        || denominator.is_empty()
        || is_an_underline(items, bar, &numerator, &denominator)
    {
        return None;
    }
    let size = numerator
        .iter()
        .chain(&denominator)
        .map(|&index| items[index].size)
        .fold(0.0, f64::max);
    let (n0, n1) = extent(items, &numerator);
    let (d0, d1) = extent(items, &denominator);
    let wide = (n1 - n0).max(d1 - d0);
    if wide < width - (0.3 * size).max(1.5) || wide > width + 0.5 * size {
        return None;
    }
    let centre = (bar.x0 + bar.x1) / 2.0;
    let centred =
        |low: f64, high: f64| bar.is_seen || ((low + high) / 2.0 - centre).abs() <= 0.3 * size;
    if !centred(n0, n1) || !centred(d0, d1) {
        return None;
    }
    let sides = [&numerator, &denominator];
    let are_words = sides.map(|side| wordy(items, &without_scripts(items, side)));
    let is_one_phrase = |(side, is_wordy): (&Vec<usize>, bool)| {
        let gap = if is_wordy { PHRASE_MAX_GAP_EM } else { 1.0 };
        tight(items, side, gap * size)
    };
    if !sides.into_iter().zip(are_words).all(is_one_phrase) {
        return None;
    }
    let mathematical = numerator
        .iter()
        .chain(&denominator)
        .any(|&index| items[index].math || items[index].kind == Kind::Formula)
        || sides.iter().all(|side| {
            side.len() <= PRODUCT_MAX_LETTERS
                && side
                    .iter()
                    .all(|&index| items[index].italic && items[index].is_text_letter())
        });
    let neighbour = axis_neighbour(items, bar, slack);
    let stands_alone = neighbour.is_none() && !is_an_exponent(items, bar, size);
    let [over_words, under_words] = are_words;
    if stands_alone && (!mathematical || over_words && under_words)
        || !mathematical && (over_words || under_words)
    {
        return None;
    }
    let over = compose(cloned(items, &numerator));
    let under = compose(cloned(items, &denominator));
    let outer = neighbour.unwrap_or(over.size.max(under.size));
    let wrap = |operand: &str| {
        let is_simple = |ch: char| ch.is_alphanumeric() || matches!(ch, '\u{2202}' | '.');
        if operand.chars().all(is_simple) {
            operand.to_string()
        } else {
            format!("({operand})")
        }
    };
    let is_small = neighbour.is_some_and(|text| over.size.max(under.size) <= 0.8 * text);
    let command = if is_small { "\\tfrac" } else { "\\frac" };
    let tex = format!("{command}{{{}}}{{{}}}", over.tex, under.tex);
    let plain = format!("{}\u{2044}{}", wrap(&over.operand), wrap(&under.operand));
    let consumed = [numerator, denominator].concat();
    let place = (bar.y - AXIS_HEIGHT_EM * outer, outer);
    let mut fraction = joined(items, &consumed, place, tex, plain);
    fraction.x0 = fraction.x0.min(bar.x0);
    fraction.x1 = fraction.x1.max(bar.x1);
    Some((fraction, consumed))
}

const PHRASE_MAX_GAP_EM: f64 = 0.5;

fn without_scripts(items: &[Item], side: &[usize]) -> Vec<usize> {
    let size = side
        .iter()
        .map(|&index| items[index].size)
        .fold(0.0, f64::max);
    side.iter()
        .copied()
        .filter(|&index| items[index].size > SCRIPT_MAX_RATIO * size)
        .collect()
}

fn gap_to(item: &Item, y: f64) -> f64 {
    (item.bottom - y).max(y - item.top)
}

fn is_an_underline(items: &[Item], bar: Bar, above: &[usize], below: &[usize]) -> bool {
    let largest = above
        .iter()
        .map(|&index| &items[index])
        .max_by(|a, b| a.size.total_cmp(&b.size));
    let top = below
        .iter()
        .map(|&index| items[index].top)
        .fold(f64::NEG_INFINITY, f64::max);
    largest.is_some_and(|item| {
        let is_an_index = items.iter().any(|other| {
            item.size <= SCRIPT_MAX_RATIO * other.size
                && (other.base - item.base).abs() <= other.size
                && item.x0 - other.x1 <= 3.0 * other.size
                && other.x0 - item.x1 <= 3.0 * other.size
        });
        !is_an_index
            && item.base - bar.y < UNDERLINE_DROP_EM * item.size
            && bar.y - top > 0.25 * item.size
    })
}

const UNDERLINE_DROP_EM: f64 = 0.175;

fn takes_the_row_above(items: &[Item], bar: Bar, consumed: &[usize], bars: &[Bar]) -> bool {
    let (above, below): (Vec<usize>, Vec<usize>) = consumed
        .iter()
        .partition(|&&index| items[index].base > bar.y);
    let largest = below
        .iter()
        .map(|&index| &items[index])
        .max_by(|a, b| a.size.total_cmp(&b.size));
    let Some(letter) = largest.filter(|_| !above.is_empty()) else {
        return false;
    };
    let size = letter.size;
    let (x0, x1) = extent(items, &below);
    let is_close = bar.y - height(items, &below).1 <= OVERLINE_MAX_GAP_EM * size;
    let is_far_from_the_row_above = above
        .iter()
        .all(|&index| items[index].base - bar.y >= ROW_ABOVE_MIN_RISE_EM * size);
    let is_under_a_bar = |item: &Item| {
        bars.iter().any(|other| {
            (other.y - bar.y).abs() <= 0.1 * size && other.covers(item.center(), item.center())
        })
    };
    let row_goes_on = || {
        items.iter().any(|item| {
            let gap = (item.x0 - x1).max(x0 - item.x1);
            !item.tall
                && (item.base - letter.base).abs() <= 0.05 * size
                && (item.size - size).abs() <= 0.05 * size
                && (0.0..=ROW_MAX_GAP_EM * size).contains(&gap)
                && !is_under_a_bar(item)
        })
    };
    is_close
        && is_far_from_the_row_above
        && row_goes_on()
        && axis_neighbour(items, bar, 0.15 * size).is_none()
}

const OVERLINE_MAX_GAP_EM: f64 = 0.2;
const ROW_ABOVE_MIN_RISE_EM: f64 = 0.3;
const ROW_MAX_GAP_EM: f64 = 0.6;

fn is_an_exponent(items: &[Item], bar: Bar, size: f64) -> bool {
    items.iter().any(|item| {
        let rise = (bar.y - item.base) / item.size;
        item.math
            && size <= SCRIPT_MAX_RATIO * item.size
            && (-0.1..=0.5).contains(&((bar.x0 - item.x1) / item.size))
            && (0.4..=1.2).contains(&rise)
    })
}

fn axis_neighbour(items: &[Item], bar: Bar, slack: f64) -> Option<f64> {
    items
        .iter()
        .filter(|item| {
            let beside = item.x1 <= bar.x0 + slack || item.x0 >= bar.x1 - slack;
            let reach = (item.x1 - bar.x0).abs().min((item.x0 - bar.x1).abs());
            let on_axis =
                (item.base + AXIS_HEIGHT_EM * item.size - bar.y).abs() <= 0.12 * item.size;
            beside
                && on_axis
                && reach <= 1.5 * item.size
                && (item.math || matches!(item.kind, Kind::Sign | Kind::Delimiter | Kind::Formula))
        })
        .map(|item| item.size)
        .reduce(f64::max)
}

fn underline_on(items: &[Item], bar: Bar) -> Folded {
    let members: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            let gap = (item.bottom - bar.y) / item.size;
            item.x1 > bar.x0 + 0.05 * item.size
                && item.x0 < bar.x1 - 0.05 * item.size
                && (0.05..=0.3).contains(&gap)
        })
        .collect();
    let slack = 0.15 * items[*members.first()?].size;
    let (x0, x1) = extent(items, &members);
    let fits = (x0 - bar.x0).abs() <= slack && (x1 - bar.x1).abs() <= slack;
    if !fits || !members.iter().all(|&index| items[index].math) {
        return None;
    }
    let inner = compose(cloned(items, &members));
    let place = (inner.base, inner.size);
    let tex = format!("\\underline{{{}}}", inner.tex);
    let mut underlined = joined(items, &members, place, tex, inner.plain);
    underlined.bottom = bar.y;
    Some((underlined, members))
}

fn overline_on(items: &[Item], bar: Bar) -> Folded {
    let width = bar.x1 - bar.x0;
    let below = |item: &Item| item.top <= bar.y + 0.05 * item.size;
    let anchor = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            item.center() >= bar.x0
                && item.center() <= bar.x1
                && below(item)
                && item.top >= bar.y - 0.5 * item.size
        })
        .max_by(|&a, &b| {
            items[a]
                .size
                .total_cmp(&items[b].size)
                .then(items[a].top.total_cmp(&items[b].top))
        })?;
    let anchor = &items[anchor];
    let size = anchor.size;
    let slack = 0.15 * size;
    if width < 0.3 * size {
        return None;
    }
    let (low, high) = (anchor.base - 0.45 * size, anchor.base + 0.6 * size);
    let members: Vec<usize> = (0..items.len())
        .filter(|&index| {
            let item = &items[index];
            item.base >= low
                && item.base <= high
                && below(item)
                && item.x1 > bar.x0
                && item.x0 < bar.x1
        })
        .collect();
    if members
        .iter()
        .any(|&index| items[index].x0 < bar.x0 - slack || items[index].x1 > bar.x1 + slack)
    {
        return None;
    }
    let (m0, m1) = extent(items, &members);
    if m1 - m0 < 0.7 * width
        || !tight(items, &members, 0.8 * size)
        || words_of_the_text(items, &members, 2) > 1
    {
        return None;
    }
    if !members
        .iter()
        .any(|&index| items[index].math || items[index].kind == Kind::Formula)
    {
        return None;
    }
    let inner = compose(cloned(items, &members));
    let place = (inner.base, inner.size);
    let tex = format!("\\overline{{{}}}", inner.tex);
    let mut overlined = joined(items, &members, place, tex, inner.plain);
    overlined.x0 = overlined.x0.min(bar.x0);
    overlined.x1 = overlined.x1.max(bar.x1);
    overlined.top = bar.y;
    Some((overlined, members))
}
