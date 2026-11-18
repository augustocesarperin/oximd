use super::*;
use oximd_core::bbox_union;

mod algorithms;

pub(super) fn push_listing(
    builder: &mut BlockBuilder,
    rows: &[Row],
    staggered: &[Option<f64>],
) -> Option<usize> {
    let (first, body) = rows.first()?.1.split_first()?;
    if matches!(first.text.trim(), "1" | "1:" | "//") {
        if let Some(count) = algorithms::push_algorithm(builder, rows, staggered) {
            return Some(count);
        }
    }
    let first_number = number(first)?;
    let code = body.first()?;
    let size = code.size;
    if first.size > size * SCRIPT_MAX_SIZE_RATIO {
        return push_spaced_listing(builder, rows, staggered, first_number, size);
    }
    let edge = span_end(first);
    let mut numbered = 0;
    let mut written = 0;
    let mut parts = Vec::new();
    let mut previous = rows[0].0;
    for ((y, spans), side) in rows.iter().zip(staggered) {
        if side.is_some() || (previous - y).abs() > size * 2.0 {
            break;
        }
        let Some((label, rest)) = spans.split_first() else {
            break;
        };
        let (continued, text) = if let Some(line) = number(label) {
            if first_number.checked_add(numbered) != Some(line)
                || (span_end(label) - edge).abs() > first.size * COLUMN_MARGIN_TOLERANCE_EM
                || label.size != first.size
            {
                break;
            }
            (false, rest)
        } else if let Some(text) = after_arrow(spans, size) {
            (true, text)
        } else {
            break;
        };
        if text.first().is_some_and(|span| span.x - edge < first.size)
            || text.iter().any(|span| {
                if code.monospace {
                    !span.monospace
                } else {
                    (span.size - size).abs() > size * 0.1
                }
            })
        {
            break;
        }
        previous = *y;
        numbered += u32::from(!continued);
        written += usize::from(!continued && !text.is_empty());
        parts.push((continued, text));
    }
    if numbered < 3 || written < 2 || !code.monospace && !structured_source(&parts) {
        return None;
    }
    let grid = (!code.monospace).then(|| character_grid(&parts)).flatten();
    let mut lines: Vec<BuiltLine> = Vec::with_capacity(numbered as usize);
    let count = parts.len();
    for (continued, spans) in parts {
        if spans.is_empty() {
            let last = lines.last()?;
            lines.push(BuiltLine {
                record: Default::default(),
                size,
                bbox: last.bbox,
                monospace: true,
                element: last.element,
            });
            continue;
        }
        let (mut record, bbox) = builder.line_record(spans, size)?;
        if let Some((left, step)) = grid {
            space_characters(&mut record, spans, left, step);
        }
        if continued {
            let last = lines.last_mut()?;
            if last.record.text.is_empty() {
                return None;
            }
            if !last.record.text.ends_with(' ') && !record.text.starts_with(' ') {
                last.record.text.push(' ');
                last.record.spans.last_mut()?.text.push(' ');
            }
            last.record.text.push_str(&record.text);
            last.record.spans.append(&mut record.spans);
            last.bbox = bbox_union(last.bbox, bbox);
        } else {
            lines.push(BuiltLine {
                record,
                size,
                bbox,
                monospace: true,
                element: builder.line_element(spans),
            });
        }
    }
    builder.flush();
    builder.push_block(lines);
    builder.blocks.last_mut()?.semantic_role = Some("code".into());
    Some(count)
}

fn push_spaced_listing(
    builder: &mut BlockBuilder,
    rows: &[Row],
    staggered: &[Option<f64>],
    start: u32,
    size: f64,
) -> Option<usize> {
    let first = &rows[0].1;
    if !first[1].monospace || first[1].leading_space < size || size <= 0. {
        return None;
    }
    let edge = span_end(first[0]);
    let mut positions = Vec::new();
    let mut mono = 0;
    let mut previous = rows[0].0;
    for ((y, spans), side) in rows.iter().zip(staggered) {
        let [label, body, ..] = spans.as_slice() else {
            break;
        };
        if side.is_some()
            || number(label).and_then(|n| n.checked_sub(start)) != Some(positions.len() as u32)
            || (span_end(label) - edge).abs() > size * COLUMN_MARGIN_TOLERANCE_EM
            || (!positions.is_empty() && !(0.8..=2.0).contains(&((previous - y) / size)))
            || body.leading_space < size
            || (body.size - size).abs() > size * 0.1
        {
            break;
        }
        positions.push(body.x + body.leading_space);
        mono += usize::from(body.monospace);
        previous = *y;
    }
    let count = positions.len();
    if count < 3 || mono * 2 <= count {
        return None;
    }
    let tolerance = size * 0.5;
    let columns = indent_columns(positions.clone(), tolerance)?;
    let mut lines = Vec::with_capacity(count);
    for ((_, spans), x) in rows.iter().zip(positions) {
        let (mut record, bbox) = builder.line_record(spans, size)?;
        let depth = columns.partition_point(|&column| column + tolerance < x);
        if depth > 0 {
            let label = record.spans.first_mut()?;
            if !record.text.starts_with(&label.text)
                || !label.text.trim().bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let spaces = "  ".repeat(depth);
            record.text.insert_str(label.text.len(), &spaces);
            label.text.push_str(&spaces);
        }
        lines.push(BuiltLine {
            record,
            size,
            bbox,
            monospace: true,
            element: builder.line_element(spans),
        });
    }
    builder.flush();
    builder.push_block(lines);
    builder.blocks.last_mut()?.semantic_role = Some("code".into());
    Some(count)
}

fn indent_columns(mut columns: Vec<f64>, tolerance: f64) -> Option<Vec<f64>> {
    columns.sort_unstable_by(f64::total_cmp);
    columns.dedup_by(|a, b| (*a - *b).abs() <= tolerance);
    (2..=21).contains(&columns.len()).then_some(columns)
}

fn number(span: &TextSpanOut) -> Option<u32> {
    let text = span.text.trim();
    if !text.as_bytes().first()?.is_ascii_digit() {
        return None;
    }
    text.parse().ok()
}

fn after_arrow<'a>(spans: &'a [&'a TextSpanOut], size: f64) -> Option<&'a [&'a TextSpanOut]> {
    let split = spans.iter().position(|span| span.monospace)?;
    let (prefix, text) = spans.split_at(split);
    if prefix.is_empty() || prefix.iter().any(|span| span.size >= size) {
        return None;
    }
    let mark: String = prefix.iter().map(|span| span.text.trim()).collect();
    matches!(mark.as_str(), "↪" | "↳" | "→" | ",→").then_some(text)
}

fn structured_source(rows: &[(bool, &[&TextSpanOut])]) -> bool {
    let mut opened = false;
    let mut member_paths = 0;
    for (_, spans) in rows {
        let Some(first) = spans.first() else { continue };
        let text: String = spans.iter().map(|s| s.text.trim()).collect();
        if opened && first.text.trim_start().starts_with('}') {
            return true;
        }
        opened |= text.ends_with('{') || text.contains('{') && text.ends_with(';');
        if let Some((_, value)) = text.split_once(':') {
            let mut parts = value.split('.');
            if (0..2).all(|_| {
                parts.next().is_some_and(|part| {
                    !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_')
                })
            }) && parts.next().is_some_and(|part| !part.is_empty())
            {
                member_paths += 1;
            }
        }
    }
    member_paths >= 3
}

/// Typeset listings can space each character separately on a regular grid
/// even when the underlying font has variable glyph widths.
fn character_grid(rows: &[(bool, &[&TextSpanOut])]) -> Option<(f64, f64)> {
    let mut advances = Vec::new();
    let mut left = f64::INFINITY;
    for (_, row) in rows {
        if let Some(first) = row.first() {
            left = left.min(first.x);
        }
        for pair in row.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let step = b.x - a.x;
            if a.text.chars().count() == 1
                && b.text.chars().count() == 1
                && a.text.starts_with(char::is_alphabetic)
                && b.text.starts_with(char::is_alphabetic)
                && step > 0.
                && step < a.size
            {
                advances.push(step);
            }
        }
    }
    if advances.len() < 8 {
        return None;
    }
    let mid = advances.len() / 2;
    let step = *advances.select_nth_unstable_by(mid, f64::total_cmp).1;
    (step.is_finite() && step > 0.).then_some((left, step))
}

fn space_characters(
    line: &mut oximd_core::StructuredLineRecord,
    spans: &[&TextSpanOut],
    left: f64,
    step: f64,
) {
    if line.spans.len() != spans.len() || !spans.iter().all(|s| s.text.chars().count() == 1) {
        return;
    }
    let indent = ((spans[0].x - left) / step).round().clamp(0., 128.) as usize;
    line.text.clear();
    for (i, (printed, span)) in line.spans.iter_mut().zip(spans).enumerate() {
        let spaces = if i == 0 {
            indent
        } else {
            usize::from(span.x - span_end(spans[i - 1]) > step * 0.85)
        };
        printed.text.clear();
        printed.text.extend(std::iter::repeat_n(' ', spaces));
        printed.text.push_str(&span.text);
        line.text.push_str(&printed.text);
    }
}
