use super::*;
use oximd_core::{BlockRole, bbox_union};

mod algorithms;

const GUTTER_EM: f64 = 0.6;

const SHORT_LISTING_GUTTER_EM: f64 = 4.0;

const MAX_OVERFULL_SHARE: f64 = 0.1;

const OFF_COLUMN: f64 = 0.1;

const OTHER_SIZE: f64 = 0.05;

#[derive(Clone, Copy, PartialEq)]
enum Gutter {
    Number,
    Arrow,
    Empty,
}

/// A right-aligned counter beside a listing numbers logical lines, including empty ones. The
/// rest of a line too long for its row has no counter of its own.
pub(super) fn push_listing(builder: &mut BlockBuilder, rows: &[Row]) -> Option<usize> {
    let first = *rows.first()?.1.first()?;
    if matches!(first.text.trim(), "1" | "1:" | "//")
        && let Some(count) = algorithms::push_algorithm(builder, rows)
    {
        return Some(count);
    }
    let LineNumber {
        number: first_number,
        end: edge,
        ..
    } = line_number(&rows.first()?.1)?;
    let code = *rows
        .iter()
        .find_map(|(_, spans)| line_number(spans)?.after.first())?;
    let size = code.size;
    let gutter = first.size * GUTTER_EM;
    let small = first.size <= size * SCRIPT_MAX_SIZE_RATIO;
    let alike = first.monospace && (first.size - size).abs() <= size * OTHER_SIZE;
    if !small
        && (alike && shares_its_columns(first, code) || !code.monospace || code.x - edge < gutter)
    {
        return push_spaced_listing(builder, rows, first_number, size);
    }
    let in_gutter =
        |label: &LineNumber| (label.end - edge).abs() <= first.size * COLUMN_MARGIN_TOLERANCE_EM;
    let mut next = first_number;
    let mut parts = Vec::new();
    let mut previous = rows[0].0;
    for (y, spans) in rows {
        if spans.is_empty() || (previous - y).abs() > size * 2.0 {
            break;
        }
        let (mark, text) = if let Some(label) = line_number(spans).filter(in_gutter) {
            if label.number != next || label.size != first.size {
                break;
            }
            (Gutter::Number, label.after)
        } else if let Some(text) = after_arrow(spans, size) {
            (Gutter::Arrow, text)
        } else if code.monospace {
            (Gutter::Empty, spans.as_slice())
        } else {
            break;
        };
        if text.first().is_some_and(|span| span.x - edge < gutter)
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
        if mark == Gutter::Number {
            next = next.checked_add(1)?;
        }
        parts.push((mark, text));
    }
    let goes_on_as_a_list = rows
        .get(parts.len())
        .and_then(|(_, spans)| line_number(spans))
        .is_some_and(|label| label.number == next && in_gutter(&label));
    let count_above = builder
        .lines
        .last()
        .and_then(|line| leading_number(&line.record.text));
    let count_below = rows.get(parts.len()).and_then(|(_, spans)| count_of(spans));
    let counts_beyond = count_above.is_some_and(|count| count.checked_add(1) == Some(first_number))
        || count_below == Some(next);
    if first.monospace && counts_beyond {
        return None;
    }
    let ends_the_page_before = first_number > 1 && builder.is_at_the_page_top();
    let starts_here = first_number == 1 && code.x - edge <= first.size * SHORT_LISTING_GUTTER_EM;
    let short = !small
        && !alike
        && !first.bold
        && !goes_on_as_a_list
        && (starts_here || ends_the_page_before);
    parts.truncate(rows_held_together(&parts, code.x + code.leading_space));
    let numbered = || parts.iter().filter(|(mark, _)| *mark == Gutter::Number);
    let long =
        numbered().count() >= 3 && numbered().filter(|(_, text)| !text.is_empty()).count() >= 2;
    if !(long || short)
        || !code.monospace && !structured_source(&parts)
        || !small && lists_values(&parts)
    {
        return None;
    }
    let grid = (!code.monospace).then(|| character_grid(&parts)).flatten();
    let mut lines: Vec<BuiltLine> = Vec::with_capacity(parts.len());
    let count = parts.len();
    for (mark, spans) in parts {
        if spans.is_empty() {
            let last = lines.last();
            lines.push(BuiltLine {
                record: Default::default(),
                size,
                bbox: last.map_or(screen_down_bbox(code, builder.page_top), |line| line.bbox),
                monospace: true,
                element: last.and_then(|line| line.element),
            });
            continue;
        }
        let (mut record, bbox) = builder.line_record(spans, size)?;
        if let Some((left, step)) = grid {
            space_characters(&mut record, spans, left, step);
        }
        if mark != Gutter::Number {
            let last = lines.last_mut()?;
            if last.record.text.is_empty() {
                return None;
            }
            if !last.record.text.ends_with(' ')
                && !record.text.starts_with(' ')
                && (mark == Gutter::Arrow || !breaks_unspaced(&last.record.text, &record.text))
            {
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
    builder.blocks.last_mut()?.role = Some(BlockRole::Code);
    Some(count)
}

fn push_spaced_listing(
    builder: &mut BlockBuilder,
    rows: &[Row],
    start: u32,
    size: f64,
) -> Option<usize> {
    let [label, body, ..] = rows.first()?.1.as_slice() else {
        return None;
    };
    if !body.monospace || body.leading_space < size || size <= 0. {
        return None;
    }
    let edge = span_end(label);
    let mut positions = Vec::new();
    let mut mono = 0;
    let mut previous = rows[0].0;
    for (y, spans) in rows {
        let [label, body, ..] = spans.as_slice() else {
            break;
        };
        if number(label).and_then(|n| n.checked_sub(start)) != Some(positions.len() as u32)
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
    builder.blocks.last_mut()?.role = Some(BlockRole::Code);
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

struct LineNumber<'a> {
    number: u32,
    size: f64,
    end: f64,
    after: &'a [&'a TextSpanOut],
}

fn line_number<'a>(row: &'a [&'a TextSpanOut]) -> Option<LineNumber<'a>> {
    let first = *row.first()?;
    number(first)?;
    let is_its_next_digit = |pair: &&[&TextSpanOut]| {
        let gap = pair[1].x + pair[1].leading_space - span_end(pair[0]);
        pair[1].size == first.size
            && number(pair[1]).is_some()
            && gap <= first.size * COLUMN_MARGIN_TOLERANCE_EM
    };
    let more = row.windows(2).take_while(is_its_next_digit).count();
    let (digits, after) = row.split_at(more + 1);
    let text: String = digits.iter().map(|span| span.text.trim()).collect();
    Some(LineNumber {
        number: text.parse().ok()?,
        size: first.size,
        end: span_end(digits[more]),
        after,
    })
}

fn count_of(row: &[&TextSpanOut]) -> Option<u32> {
    line_number(row)
        .map(|label| label.number)
        .or_else(|| leading_number(&row.first()?.text))
}

fn leading_number(text: &str) -> Option<u32> {
    text.split_whitespace().next()?.parse().ok()
}

fn shares_its_columns(label: &TextSpanOut, code: &TextSpanOut) -> bool {
    let column = (span_end(label) - label.x) / label.text.chars().count() as f64;
    !is_off_column(code.x + code.leading_space - label.x, column)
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

fn rows_held_together(rows: &[(Gutter, &[&TextSpanOut])], left: f64) -> usize {
    let mut ends: Vec<f64> = rows
        .iter()
        .filter_map(|(_, spans)| spans.last())
        .map(|span| span_end(span))
        .collect();
    ends.sort_unstable_by(f64::total_cmp);
    let overfull = (ends.len() as f64 * MAX_OVERFULL_SHARE) as usize;
    let Some(&right) = ends.iter().rev().nth(overfull) else {
        return rows.len();
    };
    let column = column_width(rows);
    let torn = rows.windows(2).position(|pair| {
        let [(_, above), (mark, below)] = [pair[0], pair[1]];
        let hangs = column.is_some_and(|column| starts_off_column(below, left, column));
        mark == Gutter::Empty && !hangs && has_room_for(above, below, right)
    });
    torn.map_or(rows.len(), |last| last + 1)
}

fn column_width(rows: &[(Gutter, &[&TextSpanOut])]) -> Option<f64> {
    let (narrowest, widest) = rows
        .iter()
        .flat_map(|(_, spans)| *spans)
        .filter_map(|span| {
            let count = span.text.trim().chars().count();
            (count > 1).then_some((span.end_x - span.x - span.leading_space) / count as f64)
        })
        .fold((f64::INFINITY, 0.0), |(low, high), width| {
            (f64::min(low, width), f64::max(high, width))
        });
    (widest > 0. && widest - narrowest <= widest * OFF_COLUMN).then_some(widest)
}

fn starts_off_column(row: &[&TextSpanOut], left: f64, column: f64) -> bool {
    row.first()
        .is_some_and(|first| is_off_column(first.x + first.leading_space - left, column))
}

fn is_off_column(way: f64, column: f64) -> bool {
    let columns = way / column;
    (columns - columns.round()).abs() > OFF_COLUMN
}

fn has_room_for(above: &[&TextSpanOut], below: &[&TextSpanOut], right: f64) -> bool {
    let (Some(last), Some(first)) = (above.last(), below.first()) else {
        return true;
    };
    let advance = (span_end(first) - first.x) / first.text.chars().count().max(1) as f64;
    let word = first.text.split_whitespace().next().unwrap_or_default();
    span_end(last) + advance * (word.chars().count() + 1) as f64 <= right
}

fn breaks_unspaced(left: &str, right: &str) -> bool {
    left.ends_with([
        '(', '[', '{', '.', '/', '-', '_', '*', '$', '@', '#', '\\', '~',
    ]) || right.starts_with([',', ';', ':', '.', ')', ']', '}', '?', '!', '('])
}

fn lists_values(rows: &[(Gutter, &[&TextSpanOut])]) -> bool {
    let is_a_name = |text: &str| text.trim().chars().all(|c| c.is_alphanumeric() || c == '_');
    let mut spans = rows.iter().flat_map(|(_, spans)| *spans);
    rows.iter()
        .all(|(_, spans)| matches!(spans, [name] if is_a_name(&name.text)))
        || spans.all(|span| number(span).is_some())
}

fn structured_source(rows: &[(Gutter, &[&TextSpanOut])]) -> bool {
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
fn character_grid(rows: &[(Gutter, &[&TextSpanOut])]) -> Option<(f64, f64)> {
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
