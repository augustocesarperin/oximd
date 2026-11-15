use super::*;

pub(super) fn spans_to_blocks(
    spans: &[TextSpanOut],
    mcid_order: Option<&std::collections::BTreeMap<u32, TaggedContent>>,
    page_top: f64,
    link_targets: &[&str],
) -> Vec<oximd_core::StructuredBlockRecord> {
    if spans.is_empty() {
        return Vec::new();
    }
    let band = text_band(spans);
    let in_margin = |span: &TextSpanOut| {
        band.is_some_and(|(left, right)| {
            span.sideways.is_some()
                && (span.x + span.size * 0.5 <= left || span.x - span.size * 0.5 >= right)
        })
    };
    let mut ordered: Vec<_> = spans
        .iter()
        .filter(|span| !in_margin(span))
        .map(|s| (s.y, s))
        .collect();
    let stacks = position_math(&mut ordered);
    ordered.sort_unstable_by(|&a, &b| reading_order(a, b, mcid_order));
    let body = body_size(spans).unwrap_or(0.0);
    let PageRows {
        mut lines,
        mut staggered,
        ornaments,
    } = page_rows(ordered, body);
    attach_script_marks(&mut lines, &mut staggered);
    for (_, line_spans) in &mut lines {
        line_spans.sort_by(|a, b| left_to_right(a, b));
        limits::put_sign_first(line_spans, &stacks);
    }
    let side_titles = take_side_titles(&mut lines, &mut staggered, body);

    let mut builder = BlockBuilder {
        page_top,
        prose_pitch_em: typical_prose_pitch_em(&lines),
        tags: mcid_order,
        link_targets,
        ..BlockBuilder::default()
    };
    push_flow(&mut builder, &lines, &staggered, PAGE_COLUMNS, 0);
    builder.flush();
    for title in &side_titles {
        for (y, title_spans) in title {
            builder.push_line(*y, title_spans);
        }
        builder.flush();
    }
    let flow_blocks = builder.blocks.len();
    for span in spans.iter().filter(|span| in_margin(span)).chain(ornaments) {
        builder.push_line(span.y, &[span]);
        builder.flush();
    }
    let mut blocks = builder.finish();
    for block in &mut blocks[flow_blocks..] {
        block.semantic_role = Some("furniture".to_string());
    }
    blocks
}

/// Most glyph origins are baselines. Math extension fonts instead place tall
/// integrals at their top and build long delimiters from overlapping strokes.
/// Use the neighbours' baseline for layout, leaving the positions used for
/// subscripts and superscripts intact.
fn position_math(ordered: &mut [(f64, &TextSpanOut)]) -> Vec<limits::Stack> {
    let mut stacks = Vec::new();
    for i in 1..ordered.len() {
        let base = ordered[i - 1].1;
        let part = ordered[i].1;
        if !fractions::math_token(base)
            || part.sideways.is_some()
            || base.sideways.is_some()
            || part.size > base.size * SCRIPT_MAX_SIZE_RATIO
            || !(0.18 * base.size..0.7 * base.size).contains(&(part.y - base.y))
            || (part.x - base.end_x).abs() > 0.35 * base.size
        {
            continue;
        }
        if part.text.bytes().all(|b| b.is_ascii_digit()) || part.text == "′" {
            let mut end = part.x;
            for (level, s) in ordered[i..].iter_mut().take(8) {
                if (s.x - end).abs() > base.size * 0.25
                    || (s.y - part.y).abs() > 0.05 * base.size
                    || (s.size - part.size).abs() > 0.05 * base.size
                    || !(s.text == "′" || s.text.bytes().all(|b| b.is_ascii_digit()))
                {
                    break;
                }
                *level = base.y;
                end = s.end_x;
            }
            continue;
        }
        if !part.math || part.text != "(" {
            continue;
        }
        let Some(tail) = ordered[i..]
            .iter()
            .take(12)
            .position(|(_, s)| s.text == ")")
        else {
            continue;
        };
        if ordered[i..=i + tail].iter().all(|(_, s)| {
            (s.size - part.size).abs() < 0.05 * base.size
                && (s.y - part.y).abs() < 0.05 * base.size
                && s.sideways.is_none()
                && s.text
                    .chars()
                    .all(|c| c.is_alphanumeric() || "()+−-".contains(c))
        }) {
            for (level, _) in &mut ordered[i..=i + tail] {
                *level = base.y;
            }
        }
    }
    for index in 0..ordered.len() {
        let op = ordered[index].1;
        if !op.math || op.sideways.is_some() {
            continue;
        }
        if matches!(op.text.as_str(), "|" | "‖") {
            let left = index.checked_sub(1).map(|i| ordered[i].1);
            let right = ordered.get(index + 1).map(|&(_, span)| span);
            let baseline = left
                .map(|s| (s, op.x - span_end(s)))
                .into_iter()
                .chain(right.map(|s| (s, s.x - span_end(op))))
                .filter(|(s, gap)| {
                    s.size == op.size
                        && gap.abs() <= op.size * SCRIPT_MAX_GAP_EM
                        && (s.y - op.y).abs() <= op.size * SAME_BASELINE_EM
                })
                .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
            if let Some((neighbour, _)) = baseline {
                ordered[index].0 = neighbour.y;
            }
            continue;
        }
        if matches!(
            op.text.as_str(),
            "∑" | "∏" | "⋃" | "⋂" | "⨁" | "⨂" | "⋁" | "⋀"
        ) {
            if let Some(stack) = limits::stack(ordered, index) {
                stacks.push(stack);
                continue;
            }
        } else if !matches!(op.text.as_str(), "∫" | "∮") {
            continue;
        }
        if index == 0 {
            continue;
        }
        let before = ordered[index - 1].1;
        let size = op.size;
        if (before.size - size).abs() > size * 0.1
            || !(size * SAME_BASELINE_EM..=size * 2.).contains(&(op.y - before.y))
            || !(-size * 0.1..=size).contains(&(op.x - span_end(before)))
        {
            continue;
        }
        let rest = &ordered[index + 1..];
        let count = rest
            .iter()
            .take_while(|(_, s)| s.size <= size * SCRIPT_MAX_SIZE_RATIO)
            .count();
        let Some(&(_, after)) = rest.get(count) else {
            continue;
        };
        if count == 0
            || after.sideways.is_some()
            || (after.y - before.y).abs() > size * 0.1
            || (after.size - size).abs() > size * 0.1
            || !(0.0..=size * 5.0).contains(&(after.x - span_end(op)))
            || after.x
                - rest[..count]
                    .iter()
                    .map(|(_, s)| span_end(s))
                    .fold(span_end(op), f64::max)
                > size * 2.
        {
            continue;
        }
        if rest[..count].iter().all(|(_, s)| {
            s.sideways.is_none()
                && s.x >= op.x
                && span_end(s) <= after.x + size * 0.1
                && (s.y - before.y).abs() <= size * 1.5
        }) {
            for (baseline, _) in &mut ordered[index..=index + count] {
                *baseline = before.y;
            }
        }
    }
    stacks
}

fn reading_order(
    (a_y, a): (f64, &TextSpanOut),
    (b_y, b): (f64, &TextSpanOut),
    mcid_order: Option<&std::collections::BTreeMap<u32, TaggedContent>>,
) -> std::cmp::Ordering {
    if let Some(order) = mcid_order {
        let ao = a.mcid.and_then(|m| order.get(&m)).map(|tag| tag.position);
        let bo = b.mcid.and_then(|m| order.get(&m)).map(|tag| tag.position);
        match (ao, bo) {
            (Some(ai), Some(bi)) if ai != bi => return ai.cmp(&bi),
            (Some(_), None) => return std::cmp::Ordering::Less,
            (None, Some(_)) => return std::cmp::Ordering::Greater,
            _ => {}
        }
    }
    compare_f64_desc(a_y, b_y).then_with(|| left_to_right(a, b))
}

fn left_to_right(a: &TextSpanOut, b: &TextSpanOut) -> std::cmp::Ordering {
    compare_f64_asc(a.x, b.x).then_with(|| a.seq.cmp(&b.seq))
}

struct PageRows<'s> {
    lines: Vec<(f64, Vec<&'s TextSpanOut>)>,
    staggered: Vec<Option<f64>>,
    ornaments: Vec<&'s TextSpanOut>,
}

fn page_rows<'s>(ordered: Vec<(f64, &'s TextSpanOut)>, body: f64) -> PageRows<'s> {
    let mut lines: Vec<(f64, Vec<&TextSpanOut>)> = Vec::new();
    let mut staggered: Vec<Option<f64>> = Vec::new();
    let mut ornaments: Vec<&TextSpanOut> = Vec::new();
    for (baseline, span) in ordered {
        if let (Some((y, bucket)), Some(side_y)) = (lines.last_mut(), staggered.last_mut()) {
            let row_size = bucket.iter().map(|other| other.size).fold(0.0, f64::max);
            let display_glyph = is_display_glyph(span, row_size.max(body));
            if display_glyph
                && (baseline - *y).abs() <= span.size * SAME_BASELINE_EM
                && overlaps_row(span, bucket, *y)
            {
                ornaments.push(span);
                continue;
            }
            let tolerance = if display_glyph {
                row_size * DISPLAY_GLYPH_BASELINE_EM
            } else {
                span.size * SAME_BASELINE_EM
            };
            let on_baseline = |base: f64| (baseline - base).abs() <= tolerance;
            let joins_side_row =
                side_y.is_some_and(|side| on_baseline(side) && !overlaps_row(span, bucket, *y));
            if on_baseline(*y) || joins_side_row {
                bucket.push(span);
                continue;
            }
            if side_y.is_none() && !display_glyph && beside_row(span, *y, bucket) {
                *side_y = Some(baseline);
                bucket.push(span);
                continue;
            }
        }
        lines.push((baseline, vec![span]));
        staggered.push(None);
    }
    PageRows {
        lines,
        staggered,
        ornaments,
    }
}

pub(super) fn push_flow(
    builder: &mut BlockBuilder,
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    rules: ColumnRules,
    depth: usize,
) {
    let mut runs = if depth <= MAX_NESTED_COLUMN_DEPTH {
        column_runs(lines, staggered, rules)
    } else {
        Vec::new()
    };
    if depth == 0 {
        if let Some(page) = uninterrupted_columns(lines, &runs) {
            runs = vec![page];
        }
    }
    if rules.inside_index {
        runs.retain(|run| run.index);
    }
    let mut runs = runs.into_iter().peekable();
    let mut entry = String::new();
    let mut index = 0;
    while index < lines.len() {
        if let Some(run) = runs.next_if(|run| run.start == index) {
            builder.flush();
            entry.clear();
            let outer = std::mem::replace(&mut builder.index_entries, run.index);
            let inner_rules = if run.index {
                INDEX_COLUMNS
            } else {
                NESTED_COLUMNS
            };
            for left in [true, false] {
                let side: Vec<(f64, Vec<&TextSpanOut>)> = lines[run.start..run.end]
                    .iter()
                    .zip(&run.splits)
                    .map(|((y, line_spans), &split)| {
                        let part = if left {
                            &line_spans[..split]
                        } else {
                            &line_spans[split..]
                        };
                        (baseline_of(part, *y), part.to_vec())
                    })
                    .filter(|(_, part)| !part.is_empty())
                    .collect();
                push_flow(
                    builder,
                    &side,
                    &vec![None; side.len()],
                    inner_rules,
                    depth + 1,
                );
                builder.flush();
            }
            builder.index_entries = outer;
            index = run.end;
            continue;
        }
        let end = runs.peek().map_or(lines.len(), |run| run.start);
        if !builder.index_entries {
            if let Some(count) =
                numbered_listings::push_listing(builder, &lines[index..end], &staggered[index..end])
            {
                index += count;
                continue;
            }
        }
        let (y, line_spans) = &lines[index];
        match staggered[index] {
            Some(side_y) => {
                let (upper, lower): (Vec<&TextSpanOut>, Vec<&TextSpanOut>) = line_spans
                    .iter()
                    .copied()
                    .partition(|span| (span.y - y).abs() <= (span.y - side_y).abs());
                builder.push_line(*y, &upper);
                builder.push_line(side_y, &lower);
            }
            None => builder.push_line(*y, line_spans),
        }
        if builder.index_entries {
            entry.push(' ');
            entry.push_str(&side_text(line_spans));
            if ends_in_a_page_number(&entry) && !entry.trim_end().ends_with(',') {
                builder.flush();
                entry.clear();
            }
        }
        index += 1;
    }
}

pub(super) const MAX_NESTED_COLUMN_DEPTH: usize = 2;
pub(super) const DISPLAY_GLYPH_BASELINE_EM: f64 = 1.0;

pub(super) fn text_band(spans: &[TextSpanOut]) -> Option<(f64, f64)> {
    let chars = |sideways: bool| -> usize {
        spans
            .iter()
            .filter(|span| span.sideways.is_some() == sideways)
            .map(visible_chars)
            .sum()
    };
    if chars(false) <= chars(true) {
        return None;
    }
    Some(
        spans
            .iter()
            .filter(|span| span.sideways.is_none())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(left, right), span| {
                (left.min(span.x), right.max(span_end(span)))
            }),
    )
}
