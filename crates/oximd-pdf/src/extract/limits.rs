//! Math extension fonts place the origin of a large operator at its top.
//! Restore its baseline from the expression, keeping the limits' own positions.

use super::{SCRIPT_MAX_SIZE_RATIO, TextSpanOut, span_end};

const MAX_LIMIT_SPANS: usize = 48;

pub(super) struct Stack {
    first: usize,
    op: usize,
    last: usize,
}

pub(super) fn stack(ordered: &mut [(f64, &TextSpanOut)], at: usize) -> Option<Stack> {
    let op = ordered[at].1;
    let size = op.size;
    let small = |s: &TextSpanOut| s.size <= size * SCRIPT_MAX_SIZE_RATIO && s.sideways.is_none();
    let upper = ordered[..at]
        .iter()
        .rev()
        .take_while(|(_, s)| small(s))
        .count();
    let lower = ordered[at + 1..]
        .iter()
        .take_while(|(_, s)| small(s))
        .count();
    if lower == 0 || upper + lower > MAX_LIMIT_SPANS {
        return None;
    }
    let start = at - upper;
    let end = at + lower;
    let mut before = start.checked_sub(1)?;
    let left = ordered[before].1;
    let right = ordered.get(end + 1)?.1;
    let base = right.y;
    let normal = |s: &TextSpanOut| {
        s.sideways.is_none()
            && (s.size - size).abs() < size * 0.1
            && (s.y - base).abs() < size * 0.1
    };
    if !normal(right) || !(0.45 * size..1.6 * size).contains(&(op.y - base)) {
        return None;
    }
    let pair = if !normal(left) && left.text == "(" && left.math && left.y > op.y {
        before = before.checked_sub(1)?;
        let close = (end + 1..ordered.len().min(end + 65)).find(|&i| {
            let s = ordered[i].1;
            s.text == ")"
                && s.family == left.family
                && (s.y - left.y).abs() < size * 0.1
                && s.x > right.x
        })?;
        if !normal(ordered[before].1)
            || !(0.0..=size).contains(&(left.x - span_end(ordered[before].1)))
            || ordered[end + 1..close]
                .iter()
                .any(|(_, s)| (s.y - base).abs() > size * 0.85)
        {
            return None;
        }
        Some((start - 1, close))
    } else if normal(left) {
        None
    } else {
        return None;
    };
    let lo = span_end(left) - size * 0.15;
    let hi = right.x + size * 0.15;
    if op.x < lo || span_end(op) > hi || hi - lo > size * 9.0 {
        return None;
    }
    let centered = |limits: &[(f64, &TextSpanOut)], sign: f64| {
        let mut min = hi;
        let mut max = lo;
        let mut clear = true;
        for &(_, s) in limits {
            if !(size * 0.5..=size * 1.8).contains(&((s.y - base) * sign)) {
                return false;
            }
            clear &= (s.y - base).abs() >= size;
            min = min.min(s.x);
            max = max.max(span_end(s));
        }
        let overhang = if clear { size } else { 0.0 };
        min >= lo - overhang
            && max <= hi + overhang
            && (min + max - op.x - span_end(op)).abs() <= size
    };
    if !centered(&ordered[at + 1..=end], -1.) || upper != 0 && !centered(&ordered[start..at], 1.) {
        return None;
    }
    if let Some((open, close)) = pair {
        ordered[open].0 = base;
        ordered[close].0 = base;
    }
    for (y, _) in &mut ordered[start..=end] {
        *y = base;
    }
    Some(Stack {
        first: ordered[start].1.seq,
        op: op.seq,
        last: ordered[end].1.seq,
    })
}

pub(super) fn put_sign_first(line: &mut [&TextSpanOut], stacks: &[Stack]) {
    if stacks.is_empty() {
        return;
    }
    for index in 0..line.len() {
        let seq = line[index].seq;
        let Ok(n) = stacks.binary_search_by_key(&seq, |stack| stack.op) else {
            continue;
        };
        let stack = &stacks[n];
        let belongs = |s: &&TextSpanOut| (stack.first..=stack.last).contains(&s.seq);
        let reach = MAX_LIMIT_SPANS + 2;
        let lo = index.saturating_sub(reach);
        let hi = line.len().min(index + reach + 1);
        let start = lo
            + line[lo..index]
                .iter()
                .position(belongs)
                .unwrap_or(index - lo);
        let end = index + line[index..hi].iter().rposition(belongs).unwrap_or(0);
        line[start..=end].sort_by_key(|s| {
            if s.seq < stack.first {
                0
            } else if s.seq == stack.op {
                1
            } else if s.seq <= stack.last {
                2
            } else {
                3
            }
        });
    }
}
