use super::*;

pub(super) fn spans_to_blocks(
    spans: &[TextSpanOut],
    mcid_order: Option<&std::collections::BTreeMap<u32, TaggedContent>>,
    page_top: f64,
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
    let mut ordered: Vec<&TextSpanOut> = spans.iter().filter(|span| !in_margin(span)).collect();
    ordered.sort_by(|a, b| reading_order(a, b, mcid_order));
    let body = body_size(spans).unwrap_or(0.0);
    let PageRows {
        mut lines,
        mut staggered,
        ornaments,
    } = page_rows(ordered, body);
    attach_script_marks(&mut lines, &mut staggered);
    for (_, line_spans) in &mut lines {
        line_spans.sort_by(|a, b| left_to_right(a, b));
    }
    let side_titles = take_side_titles(&mut lines, &mut staggered, body);

    let mut builder = BlockBuilder {
        page_top,
        prose_pitch_em: typical_prose_pitch_em(&lines),
        tags: mcid_order,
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

fn reading_order(
    a: &TextSpanOut,
    b: &TextSpanOut,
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
    compare_f64_desc(a.y, b.y).then_with(|| left_to_right(a, b))
}

fn left_to_right(a: &TextSpanOut, b: &TextSpanOut) -> std::cmp::Ordering {
    compare_f64_asc(a.x, b.x).then_with(|| a.seq.cmp(&b.seq))
}

struct PageRows<'s> {
    lines: Vec<(f64, Vec<&'s TextSpanOut>)>,
    staggered: Vec<Option<f64>>,
    ornaments: Vec<&'s TextSpanOut>,
}

fn page_rows<'s>(ordered: Vec<&'s TextSpanOut>, body: f64) -> PageRows<'s> {
    let mut lines: Vec<(f64, Vec<&TextSpanOut>)> = Vec::new();
    let mut staggered: Vec<Option<f64>> = Vec::new();
    let mut ornaments: Vec<&TextSpanOut> = Vec::new();
    for span in ordered {
        if let (Some((y, bucket)), Some(side_y)) = (lines.last_mut(), staggered.last_mut()) {
            let row_size = bucket.iter().map(|other| other.size).fold(0.0, f64::max);
            let display_glyph = is_display_glyph(span, row_size.max(body));
            if display_glyph
                && (span.y - *y).abs() <= span.size * SAME_BASELINE_EM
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
            let on_baseline = |base: f64| (span.y - base).abs() <= tolerance;
            let joins_side_row =
                side_y.is_some_and(|side| on_baseline(side) && !overlaps_row(span, bucket, *y));
            if on_baseline(*y) || joins_side_row {
                bucket.push(span);
                continue;
            }
            if side_y.is_none() && !display_glyph && beside_row(span, *y, bucket) {
                *side_y = Some(span.y);
                bucket.push(span);
                continue;
            }
        }
        lines.push((span.y, vec![span]));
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
