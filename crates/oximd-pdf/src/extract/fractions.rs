use super::{PathCollector, TextSpanOut};

type Bar = (f64, f64, f64);

pub(super) fn math_token(span: &TextSpanOut) -> bool {
    span.math
        || span
            .text
            .starts_with(|c| matches!(c, '\u{1D400}'..='\u{1D7FF}' | 'ℎ' | '∂'))
}

pub(super) fn join(spans: &mut Vec<TextSpanOut>, paths: &PathCollector) {
    let Some(mut read) = spans.iter().position(math_token) else {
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
        if let Some((split, end, baseline)) = fraction(rest, || bars.as_slice()) {
            let (head, tail) = spans.split_at_mut(read + 1);
            let upper = &mut head[read];
            for (i, part) in tail[..end - 1].iter().enumerate() {
                if i + 1 == split {
                    upper.text.push('⁄');
                }
                upper.text.push_str(&part.text);
                upper.x = upper.x.min(part.x);
                upper.end_x = upper.end_x.max(part.end_x);
            }
            upper.math = true;
            upper.y = baseline;
            count = end;
        }
        if read != write {
            spans.swap(write, read);
        }
        write += 1;
        read += count;
    }
    spans.truncate(write);
}

fn operand_end(spans: &[TextSpanOut], start: usize) -> Option<usize> {
    let first = spans.get(start)?;
    let mut end = start;
    let mut right = first.x;
    for part in &spans[start..] {
        if (part.y - first.y).abs() > 0.05 * first.size
            || (part.x - right).abs() > 0.12 * first.size
        {
            break;
        }
        if end - start >= 8
            || !math_token(part)
            || part.invisible
            || part.sideways.is_some()
            || part.mcid != first.mcid
            || (part.size - first.size).abs() > 0.1 * first.size
            || part.text.is_empty()
            || !part.text.chars().all(|c| c.is_alphanumeric() || c == '∂')
        {
            return None;
        }
        end += 1;
        right = part.end_x;
    }
    (end > start).then_some(end)
}

fn fraction<'a>(
    spans: &[TextSpanOut],
    bars: impl FnOnce() -> &'a [Bar],
) -> Option<(usize, usize, f64)> {
    let top = spans.first()?;
    let split = operand_end(spans, 0)?;
    let bottom = spans.get(split)?;
    let em = top.size;
    if !(em..1.8 * em).contains(&(top.y - bottom.y))
        || (bottom.size - em).abs() > 0.1 * em
        || bottom.mcid != top.mcid
    {
        return None;
    }
    let end = operand_end(spans, split)?;
    let upper_right = spans[split - 1].end_x;
    let lower_right = spans[end - 1].end_x;
    let anchor = spans.get(end)?;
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
