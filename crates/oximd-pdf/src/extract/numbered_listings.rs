use super::*;
use oximd_core::bbox_union;

pub(super) fn push_listing(
    builder: &mut BlockBuilder,
    rows: &[Row],
    staggered: &[Option<f64>],
) -> Option<usize> {
    let (first, body) = rows.first()?.1.split_first()?;
    let first_number = number(first)?;
    let code = body.first()?;
    let size = code.size;
    if first.size > size * SCRIPT_MAX_SIZE_RATIO || !code.monospace {
        return None;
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
            || text.iter().any(|span| !span.monospace)
        {
            break;
        }
        previous = *y;
        numbered += u32::from(!continued);
        written += usize::from(!continued && !text.is_empty());
        parts.push((continued, text));
    }
    if numbered < 3 || written < 2 {
        return None;
    }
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
