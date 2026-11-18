use std::borrow::Cow;

use super::*;

struct Step<'a> {
    numbered: bool,
    spans: Cow<'a, [&'a TextSpanOut]>,
}

impl Step<'_> {
    fn body_x(&self) -> Option<f64> {
        self.spans.get(usize::from(self.numbered)).map(|s| s.x)
    }
}

pub(super) fn push_algorithm(
    builder: &mut BlockBuilder,
    rows: &[Row],
    staggered: &[Option<f64>],
) -> Option<usize> {
    let start = usize::from(rows.first()?.1.first()?.text.trim() == "//");
    let (first, body) = rows.get(start)?.1.split_first()?;
    let size = body.iter().map(|s| s.size).fold(0., f64::max);
    if !matches!(first.text.trim(), "1" | "1:")
        || first.size <= 0.
        || first.size > size * SCRIPT_MAX_SIZE_RATIO
        || body.first()?.monospace
    {
        return None;
    }
    let colon = first.text.trim().ends_with(':');
    let edge = span_end(first);
    let tolerance = size * COLUMN_MARGIN_TOLERANCE_EM;
    let mut steps: Vec<Step> = Vec::new();
    let (mut count, mut width) = (0usize, 0);
    let (mut consumed, mut keep) = (0, 0);
    for (i, ((y, spans), side)) in rows.iter().zip(staggered).enumerate() {
        let Some(head) = spans.first() else { break };
        if side.is_some() || i > consumed + 2 || i > 0 && (rows[i - 1].0 - y).abs() > 2.5 * size {
            break;
        }
        let numbered = (span_end(head) - edge).abs() <= tolerance;
        if numbered {
            let label = head.text.trim();
            if label.ends_with(':') != colon
                || label
                    .strip_suffix(':')
                    .unwrap_or(label)
                    .parse::<usize>()
                    .ok()
                    != Some(count + 1)
                || (head.size - first.size).abs() > tolerance
                || spans
                    .get(1)
                    .is_some_and(|s| s.x - span_end(head) < tolerance)
            {
                break;
            }
            count += 1;
            width = label.len();
            consumed = i + 1;
            keep = steps.len() + 1;
        } else if head.x < edge + tolerance {
            break;
        } else if let Some(last) = steps.last_mut() {
            if is_script_mark_of(spans, &last.spans, size) {
                let row = last.spans.to_mut();
                row.extend_from_slice(spans);
                row.sort_by(|a, b| a.x.total_cmp(&b.x));
                if last.numbered {
                    consumed = i + 1;
                }
                continue;
            }
        }
        steps.push(Step {
            numbered,
            spans: Cow::Borrowed(spans),
        });
    }
    if count < 4 {
        return None;
    }
    steps.truncate(keep);
    let tolerance = size * 0.5;
    let columns = indent_columns(
        steps
            .iter()
            .filter(|s| s.numbered)
            .filter_map(Step::body_x)
            .collect(),
        tolerance,
    )?;
    let mut lines = Vec::with_capacity(steps.len());
    for step in steps {
        let (mut record, bbox) = builder.line_record(&step.spans, size)?;
        if record.spans.len() != step.spans.len() {
            return None;
        }
        if let Some(x) = step.body_x() {
            let depth = columns.partition_point(|&left| left + tolerance < x);
            let first = &mut record.spans.first_mut()?.text;
            let indent = 1 + 2 * depth;
            if step.numbered {
                *first = format!("{:<width$}{}", first.trim(), " ".repeat(indent));
            } else {
                first.insert_str(0, &" ".repeat(width + indent));
            }
            let from = usize::from(step.numbered);
            mark_scripts(&step.spans[from..], &mut record.spans[from..], size);
            record.text = record.spans.iter().map(|s| s.text.as_str()).collect();
        }
        lines.push(BuiltLine {
            record,
            size,
            bbox,
            monospace: true,
            element: builder.line_element(&step.spans),
        });
    }
    if !oximd_core::is_numbered_algorithm(lines.iter().map(|l| l.record.text.as_str())) {
        return None;
    }
    builder.flush();
    builder.push_block(lines);
    builder.blocks.last_mut()?.semantic_role = Some("code".into());
    Some(consumed)
}

fn mark_scripts(
    spans: &[&TextSpanOut],
    printed: &mut [oximd_core::StructuredSpanRecord],
    size: f64,
) {
    let Some(base) = spans.iter().max_by(|a, b| a.size.total_cmp(&b.size)) else {
        return;
    };
    let mut previous = None;
    for (span, out) in spans.iter().zip(printed) {
        let rise = (span.y - base.y) / size;
        let marker = if span.size > size * SCRIPT_MAX_SIZE_RATIO || span.text == "′" {
            None
        } else if (0.1..=SUPERSCRIPT_MAX_RISE_EM).contains(&rise) {
            Some('^')
        } else if (0.1..=SUBSCRIPT_MAX_DROP_EM).contains(&-rise) {
            Some('_')
        } else {
            None
        };
        if let Some(mark) = marker.filter(|_| marker != previous) {
            out.text.insert(0, mark);
        }
        previous = marker;
    }
}
