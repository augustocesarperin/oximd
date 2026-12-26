use super::{PathCollector, TextSpanOut};

type Bar = (f64, f64, f64);

pub(super) fn math_token(span: &TextSpanOut) -> bool {
    span.tex.is_none()
        && (span.math
            || span
                .text
                .starts_with(|c| matches!(c, '\u{1D400}'..='\u{1D7FF}' | 'ℎ' | '∂')))
}

pub(super) fn join(spans: &mut Vec<TextSpanOut>, paths: &PathCollector) {
    join_bar_segments(spans);
    if paths.stroke_count() == 0 {
        align_fences(spans);
        return;
    }
    let Some(mut read) = spans
        .iter()
        .position(|s| math_token(s) || s.text.starts_with(|c: char| c.is_ascii_digit()))
    else {
        return;
    };
    let bars = std::cell::LazyCell::new(|| {
        let mut lines: Vec<_> = paths.horizontal_strokes().collect();
        lines.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        lines
    });
    let mut write = read;
    while read < spans.len() {
        let rest = &spans[read..];
        let mut count = 1;
        if let Some((split, end, baseline)) = fraction(rest, || bars.as_slice(), None) {
            let numeric = !math_token(&rest[end])
                && rest[..end]
                    .iter()
                    .all(|s| !math_token(s) && s.text.bytes().all(|c| c.is_ascii_digit()));
            let mixed = numeric
                && write > 0
                && spans[write - 1]
                    .text
                    .ends_with(|c: char| c.is_ascii_digit())
                && (spans[write - 1].y - baseline).abs() < rest[0].size * 0.15;
            let (head, tail) = spans.split_at_mut(read + 1);
            let upper = &mut head[read];
            if mixed {
                upper.text.insert(0, ' ');
            }
            for (i, part) in tail[..end - 1].iter().enumerate() {
                if i + 1 == split {
                    upper.text.push('⁄');
                }
                upper.text.push_str(&part.text);
                upper.x = upper.x.min(part.x);
                upper.ink_x = upper.ink_x.min(part.ink_x);
                upper.end_x = upper.end_x.max(part.end_x);
                upper.ink_end_x = upper.ink_end_x.max(part.ink_end_x);
            }
            upper.math = !numeric;
            upper.move_to(baseline);
            count = end;
        } else if operand_token(&rest[0])
            && let Some((n, baseline, right, text)) =
                stacked(rest, &bars, write.checked_sub(1).map(|i| &spans[i]))
        {
            let left = rest[..n].iter().map(|s| s.x).fold(right, f64::min);
            let span = &mut spans[read];
            span.x = left;
            span.ink_x = left;
            span.text = text;
            span.math = true;
            span.move_to(baseline);
            span.end_x = right;
            span.ink_end_x = right;
            count = n;
        }
        if read != write {
            spans.swap(write, read);
        }
        write += 1;
        read += count;
    }
    spans.truncate(write);
    align_fences(spans);
}

fn join_bar_segments(spans: &mut Vec<TextSpanOut>) {
    let mut run = None;
    spans.dedup_by(|next, prev| {
        let (first, last) = run.unwrap_or((prev.y, prev.y));
        if !math_token(prev)
            || !matches!(prev.text.as_str(), "|" | "‖")
            || prev.text != next.text
            || prev.family != next.family
            || !math_token(next)
            || prev.size != next.size
            || prev.mcid != next.mcid
            || prev.sideways.is_some()
            || next.sideways.is_some()
            || (prev.x - next.x).abs() >= prev.size * 0.01
            || (last - next.y).abs() >= prev.size * 0.8
        {
            run = None;
            return false;
        }
        run = Some((first, next.y));
        let reaches_past_the_limits = prev.text == "‖" && (first - next.y).abs() > prev.size;
        prev.move_to(if reaches_past_the_limits {
            (first + next.y) * 0.5
        } else {
            prev.y.min(next.y)
        });
        true
    });
}

fn align_fences(spans: &mut [TextSpanOut]) {
    for i in 0..spans.len() {
        let open = &spans[i];
        if !math_token(open) || open.sideways.is_some() {
            continue;
        }
        let close = match open.text.as_str() {
            "|" => "|",
            "‖" => "‖",
            "(" => ")",
            "[" => "]",
            "{" => "}",
            _ => continue,
        };
        let Some(next) = spans.get(i + 1) else {
            continue;
        };
        let em = open.size;
        if !math_token(next)
            || !(0.5 * em..2. * em).contains(&(open.y - next.y).abs())
            || open.y < next.y && !matches!(open.text.as_str(), "|" | "‖")
            || (next.x - open.end_x).abs() > 0.5 * em
            || (next.size - em).abs() > 0.1 * em
        {
            continue;
        }
        let Some((j, _)) = spans
            .iter()
            .enumerate()
            .skip(i + 2)
            .take(96)
            .find(|(_, s)| {
                s.text == close
                    && s.math
                    && s.family == open.family
                    && s.mcid == open.mcid
                    && (s.y - open.y).abs() < 0.05 * em
                    && s.size == em
            })
        else {
            continue;
        };
        let end = &spans[j - 1];
        if (end.y - next.y).abs() < 0.1 * em
            && (spans[j].x - end.end_x).abs() < 0.5 * em
            && spans[i + 1..j].iter().all(|s| {
                s.x >= open.x
                    && s.end_x <= spans[j].x + 0.1 * em
                    && (s.y - next.y).abs() < em
                    && s.sideways.is_none()
            })
        {
            let baseline = next.y;
            spans[i].move_to(baseline);
            spans[j].move_to(baseline);
        }
    }
}

fn operand_end(spans: &[TextSpanOut], start: usize) -> Option<usize> {
    let first = spans.get(start)?;
    let number = first.text.starts_with(|c: char| c.is_ascii_digit());
    if start == 0 && !number && !math_token(first) {
        return None;
    }
    let mut decimal = false;
    let mut end = start;
    let mut right = first.x;
    for part in &spans[start..] {
        if (part.y - first.y).abs() > 0.05 * first.size
            || (part.x - right).abs() > 0.12 * first.size
        {
            break;
        }
        if end - start >= 8
            || part.invisible
            || part.sideways.is_some()
            || part.mcid != first.mcid
            || (part.size - first.size).abs() > 0.1 * first.size
            || part.text.is_empty()
        {
            return None;
        }
        if number && (!math_token(part) || part.text.contains('.')) {
            for b in part.text.bytes() {
                if b == b'.' && !decimal {
                    decimal = true;
                } else if !b.is_ascii_digit() {
                    return None;
                }
            }
        } else if !math_token(part) {
            if start == 0
                || end != start
                || part.text.chars().count() != 1
                || !part.text.starts_with(char::is_alphabetic)
            {
                return None;
            }
        } else if !part.text.chars().all(|c| c.is_alphanumeric() || c == '∂') {
            return None;
        }
        end += 1;
        right = part.end_x;
    }
    (end > start && !spans[end - 1].text.ends_with('.')).then_some(end)
}

fn fraction<'a>(
    spans: &[TextSpanOut],
    bars: impl FnOnce() -> &'a [Bar],
    parent: Option<Bar>,
) -> Option<(usize, usize, f64)> {
    let top = spans.first()?;
    let split = operand_end(spans, 0)?;
    let bottom = spans.get(split)?;
    let em = top.size;
    if !(0.85 * em..1.8 * em).contains(&(top.y - bottom.y))
        || (bottom.size - em).abs() > 0.1 * em
        || bottom.mcid != top.mcid
    {
        return None;
    }
    let end = operand_end(spans, split)?;
    let upper_right = spans[split - 1].end_x;
    let lower_right = spans[end - 1].end_x;
    let anchor = spans.get(end)?;
    if !math_token(top)
        && !math_token(bottom)
        && !math_token(anchor)
        && !bottom.text.starts_with(char::is_alphabetic)
        && (end != 2 || anchor.size <= em || !anchor.text.starts_with(char::is_alphabetic))
    {
        return None;
    }
    let mid = (top.y + bottom.y) * 0.5;
    if anchor.sideways.is_some()
        || anchor.invisible
        || (anchor.y - mid).abs() > 0.15 * em
        || !(0.85 * em..1.5 * em).contains(&anchor.size)
        || !(0.0..em).contains(&(anchor.x - upper_right.max(lower_right)))
    {
        return None;
    }
    let lines = bars();
    let from = lines.partition_point(|bar| bar.0 < mid - 1.5 * em);
    let width = (upper_right - top.x).max(lower_right - bottom.x);
    let mut matched = false;
    for &(height, x0, x1) in &lines[from..] {
        if height > mid + 1.5 * em {
            break;
        }
        if Some((height, x0, x1)) == parent {
            continue;
        }
        let encloses = x0 <= top.x.min(bottom.x) && x1 >= upper_right.max(lower_right);
        if encloses && x1 - x0 > width + em {
            return None;
        }
        let center = x0 + x1;
        matched |= (0.1 * em..0.4 * em).contains(&(height - mid))
            && (center - top.x - upper_right).abs() < 0.2 * em
            && (center - bottom.x - lower_right).abs() < 0.2 * em
            && (-0.1 * em..0.3 * em).contains(&(x1 - x0 - width))
            && x1 <= anchor.x;
    }
    matched.then_some((split, end, anchor.y))
}

fn math_anchor(span: &TextSpanOut) -> bool {
    matches!(
        span.text.trim(),
        "=" | "−" | "+" | "." | "<" | ">" | "≤" | "≥" | "≈" | "≠"
    )
}

fn operand_token(span: &TextSpanOut) -> bool {
    math_token(span)
        || !span.text.is_empty() && span.text.bytes().all(|b| b.is_ascii_digit())
        || span.italic && span.text.chars().count() == 1
}

fn script(parts: &[TextSpanOut], base: &TextSpanOut, body: &mut String) -> Option<usize> {
    let first = parts.first()?;
    let offset = (first.y - base.y) / base.size;
    if body.is_empty() || first.size >= base.size * 0.85 || !(0.1..0.65).contains(&offset.abs()) {
        return None;
    }
    let mut right = first.x;
    let mut text = String::new();
    let mut count = 0;
    for part in parts {
        if (part.y - first.y).abs() > 0.08 * base.size
            || (part.size - first.size).abs() > 0.08 * base.size
        {
            break;
        }
        if (part.x - right).abs() > 0.4 * base.size
            || !part
                .text
                .chars()
                .all(|c| c.is_alphanumeric() || "()+−-.,′".contains(c))
        {
            return None;
        }
        text.push_str(&part.text);
        right = part.end_x;
        count += 1;
    }
    if text.is_empty() || text.starts_with('(') != text.ends_with(')') {
        return None;
    }
    if offset > 0. && text == "′" {
        body.push('′');
    } else if offset > 0. && text.bytes().all(|b| b.is_ascii_digit()) {
        for digit in text.bytes() {
            body.push("⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth((digit - b'0') as usize)?);
        }
    } else {
        body.push(if offset > 0. { '^' } else { '_' });
        body.push('{');
        body.push_str(&text);
        body.push('}');
    }
    Some(count)
}

fn stacked(
    spans: &[TextSpanOut],
    bars: &[Bar],
    prev: Option<&TextSpanOut>,
) -> Option<(usize, f64, f64, String)> {
    let top = &spans[0];
    let em = top.size;
    let start = bars.partition_point(|bar| bar.0 < top.y - em);
    let &bar = bars[start..]
        .iter()
        .take_while(|bar| bar.0 < top.y - 0.25 * em)
        .find(|&&(_, l, r)| {
            top.x >= l - 0.05 * em && top.end_x <= r + 0.05 * em && r - l < 24. * em
        })?;
    let (y, l, r) = bar;
    let inside = |s: &&TextSpanOut| {
        s.x >= l - 0.05 * em
            && s.end_x <= r + 0.05 * em
            && (s.y - y).abs() < 1.45 * em
            && s.mcid == top.mcid
            && !s.invisible
            && s.sideways.is_none()
    };
    let n = spans.iter().take(97).take_while(inside).count();
    if !(2..=96).contains(&n) {
        return None;
    }
    let anchor = |s: &TextSpanOut| math_anchor(s) && (s.y - y + em * 0.25).abs() < 0.12 * em;
    let baseline = if let Some(a) = prev.filter(|s| anchor(s) && (0.0..em).contains(&(l - s.end_x)))
    {
        a.y
    } else if let Some(a) = spans
        .get(n)
        .filter(|s| anchor(s) && (0.0..em).contains(&(s.x - r)))
    {
        a.y
    } else {
        let next = spans.get(n)?;
        let adj = bars[start..]
            .iter()
            .take_while(|b| b.0 <= y + 0.05 * em)
            .any(|b| {
                (b.0 - y).abs() < 0.05 * em
                    && (0.0..em).contains(&(b.1 - r))
                    && (b.1 - next.x).abs() < 0.3 * em
                    && (next.y - top.y).abs() < 0.1 * em
            });
        if !adj {
            return None;
        }
        y - em * 0.25
    };
    let split = spans[..n].iter().position(|s| s.y < y)?;
    let (upper, lower) = spans[..n].split_at(split);
    if upper.is_empty()
        || lower.iter().any(|s| s.y >= y)
        || upper[0].x.min(lower[0].x) - l > 0.35 * em
        || !(1.1 * em..1.85 * em).contains(&(top.y - lower[0].y))
    {
        return None;
    }
    let operand = |parts: &[TextSpanOut]| -> Option<String> {
        let mathematical = parts.iter().any(math_token);
        let base = parts
            .iter()
            .find(|s| !matches!(s.text.as_str(), "|" | "‖"))?;
        let last = parts.last()?;
        if (parts[0].x + last.end_x - l - r).abs() > 0.25 * em || (base.size - em).abs() > 0.1 * em
        {
            return None;
        }
        let mut body = String::new();
        let mut i = 0;
        let mut right = parts[0].x;
        while i < parts.len() {
            let s = &parts[i];
            if !(-0.12 * em..0.6 * em).contains(&(s.x - right)) {
                return None;
            }
            let bar_segment =
                s.math && matches!(s.text.as_str(), "|" | "‖") && (s.y - base.y).abs() < em * 0.4;
            if bar_segment
                || (s.y - base.y).abs() < 0.08 * em
                    && (s.size - em).abs() < 0.1 * em
                    && (operand_token(s) || mathematical && s.text.chars().count() == 1)
                    && s.text
                        .chars()
                        .all(|c| c.is_alphanumeric() || "()+−-×·∂⟨⟩".contains(c))
            {
                body.push_str(&s.text);
            } else if let Some(len) = script(&parts[i..], base, &mut body) {
                i += len;
                right = parts[i - 1].end_x;
                continue;
            } else {
                let (cut, end, level) = fraction(&parts[i..], || bars, Some(bar))?;
                if (level - base.y).abs() > 0.08 * em {
                    return None;
                }
                body.push('(');
                for j in 0..end {
                    if j == cut {
                        body.push('⁄');
                    }
                    body.push_str(&parts[i + j].text);
                }
                body.push(')');
                i += end;
                right = parts[i - 1].end_x;
                continue;
            }
            right = s.end_x;
            i += 1;
        }
        Some(body)
    };
    let (a, b) = (operand(upper)?, operand(lower)?);
    let atom = |v: &str| v.chars().all(|c| c.is_alphanumeric() || c == '∂');
    let text = if atom(&a) && atom(&b) {
        format!("{a}⁄{b}")
    } else {
        format!("({a})⁄({b})")
    };
    Some((n, baseline, r, text))
}
