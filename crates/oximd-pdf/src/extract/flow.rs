use super::*;

const MAX_WORD_STEP_EM: f64 = 0.5;
const MIN_SLOPE: f64 = 0.005;

pub(super) fn spans_to_blocks(
    spans: &mut [TextSpanOut],
    tags: Option<&PageTags>,
    paths: &PathCollector,
    page_top: f64,
    link_targets: &[&str],
    code_pitch_em: Option<f64>,
) -> (Vec<oximd_core::StructuredBlockRecord>, Vec<Bbox>) {
    let stacks = position_math(spans);
    level_scanned_words(spans);
    level_sloping_lines(spans);
    let (turned, level): (Vec<_>, Vec<_>) = spans.iter().partition(|span| span.sideways.is_some());
    let band = text_band(&level, &turned);
    let (mut left_out, beside): (Vec<_>, Vec<_>) = turned_blocks(&turned, tags, page_top)
        .into_iter()
        .partition(|block| stands_outside(block, band));
    let body = body_size(level.iter().copied()).unwrap_or(0.0);
    let PageLayout {
        mut regions,
        ornaments,
    } = PageLayout::of(&level, body, &DrawnLines::of(paths));
    let columns = regions
        .iter()
        .filter_map(|region| {
            let spans = region.rows.iter().flat_map(|(_, line)| line);
            spans.map(|span| ink_box(span, page_top)).reduce(bbox_union)
        })
        .collect();
    let mut opening_titles = Vec::with_capacity(regions.len());
    let mut side_titles = Vec::new();
    for Region { rows, .. } in &mut regions {
        for (_, line) in rows.iter_mut() {
            limits::put_sign_first(line, &stacks);
        }
        let (opening, others): (Vec<_>, Vec<_>) = take_side_titles(rows, body)
            .into_iter()
            .partition(|title| opens(title, rows));
        opening_titles.push(opening);
        side_titles.extend(others);
    }

    let mut builder = BlockBuilder {
        page_top,
        prose_pitch_em: typical_prose_pitch_em(&regions),
        code_pitch_em,
        tags,
        link_targets,
        ..BlockBuilder::default()
    };
    for (region, titles) in regions.iter().zip(&opening_titles) {
        push_titles(&mut builder, titles);
        push_region(&mut builder, region);
    }
    push_titles(&mut builder, &side_titles);
    let flow_blocks = builder.blocks.len();
    for span in ornaments {
        builder.push_line(span.y, &[span]);
        builder.flush();
    }
    let mut blocks = builder.finish();
    let ornaments = blocks.split_off(flow_blocks);
    left_out.extend(ornaments);
    for block in &mut left_out {
        block.leave_out(oximd_core::LeftOutReason::Margin);
    }
    plots::insert(&mut blocks, beside);
    blocks.append(&mut left_out);
    number_blocks(&mut blocks);
    (blocks, columns)
}

fn opens(title: &[Row], rows: &[Row]) -> bool {
    let [(baseline, line), ..] = title else {
        return false;
    };
    let height = line.iter().map(|span| span.size).fold(0.0, f64::max) * CAP_HEIGHT_EM;
    rows.first()
        .is_none_or(|(first, _)| baseline + height >= *first)
}

fn push_titles(builder: &mut BlockBuilder, titles: &[Vec<Row>]) {
    for title in titles {
        for (y, line) in title {
            builder.push_line(*y, line);
        }
        builder.flush();
    }
}

fn push_region(builder: &mut BlockBuilder, region: &Region) {
    builder.index_entries = region.index;
    let mut entry = String::new();
    let mut rows = region.rows.as_slice();
    while let Some(((y, line), below)) = rows.split_first() {
        if !region.index
            && let Some(count) = numbered_listings::push_listing(builder, rows)
        {
            rows = &rows[count..];
            continue;
        }
        builder.push_line(*y, line);
        rows = below;
        if region.index {
            entry.push(' ');
            entry.push_str(&side_text(line));
            if ends_in_a_page_number(&entry) && !entry.trim_end().ends_with(',') {
                builder.flush();
                entry.clear();
            }
        }
    }
    builder.flush();
    builder.index_entries = false;
}

/// Some scanners set each word on the foot of its box, so a `g` or a `p` takes it lower than its
/// neighbours, and a quotation mark stands higher. The words of a line share the height of the
/// highest that has letters.
fn level_scanned_words(spans: &mut [TextSpanOut]) {
    let is_scanned = |span: &TextSpanOut| span.invisible && span.sideways.is_none();
    let has_letters = |span: &TextSpanOut| span.text.contains(char::is_alphabetic);
    let continues_the_line = |word: &TextSpanOut, next: &TextSpanOut| {
        let size = word.size.min(next.size);
        is_scanned(word)
            && is_scanned(next)
            && next.x >= span_end(word) - ROW_OVERLAP_SLACK_EM * size
            && (next.y - word.y).abs() <= MAX_WORD_STEP_EM * size
    };
    let lines = spans.chunk_by_mut(continues_the_line);
    for line in lines.filter(|line| line.len() > 1) {
        let highest = line
            .iter()
            .max_by(|a, b| {
                let by_letters = has_letters(a).cmp(&has_letters(b));
                by_letters.then(a.y.total_cmp(&b.y))
            })
            .map(|word| word.y);
        for word in line {
            word.level = highest.unwrap_or(word.level);
        }
    }
}

fn level_sloping_lines(spans: &mut [TextSpanOut]) {
    let slopes = |span: &TextSpanOut| span.sideways.is_none() && span.slope().abs() > MIN_SLOPE;
    let continues_the_line = |word: &TextSpanOut, next: &TextSpanOut| {
        let run = next.x - word.x;
        let off_the_line = next.y - word.y - word.slope() * run;
        slopes(word)
            && slopes(next)
            && run > 0.0
            && off_the_line.abs() <= SAME_BASELINE_EM * word.size.min(next.size)
    };
    for line in spans.chunk_by_mut(continues_the_line) {
        let start = line[0].level;
        for word in line {
            word.level = start;
        }
    }
}

/// Most glyph origins are baselines. Math extension fonts instead place tall
/// integrals at their top and build long delimiters from overlapping strokes.
/// Use the neighbours' baseline for layout, leaving the positions used for
/// subscripts and superscripts intact.
fn position_math(spans: &mut [TextSpanOut]) -> Vec<limits::Stack> {
    let level = |span: &TextSpanOut| span.sideways.is_none();
    let mut ordered: Vec<(f64, &TextSpanOut)> = spans
        .iter()
        .filter(|span| level(span))
        .map(|span| (span.y, span))
        .collect();
    let stacks = level_math(&mut ordered);
    let levels: Vec<f64> = ordered.into_iter().map(|(y, _)| y).collect();
    for (span, y) in spans.iter_mut().filter(|span| level(span)).zip(levels) {
        span.level = y;
    }
    stacks
}

fn level_math(ordered: &mut [(f64, &TextSpanOut)]) -> Vec<limits::Stack> {
    let mut stacks = Vec::new();
    for i in 1..ordered.len() {
        let base = ordered[i - 1].1;
        let part = ordered[i].1;
        if !fractions::math_token(base)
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
        if !fractions::math_token(op) {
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
            s.x >= op.x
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

fn text_band(level: &[&TextSpanOut], turned: &[&TextSpanOut]) -> Option<(f64, f64)> {
    let chars =
        |spans: &[&TextSpanOut]| -> usize { spans.iter().copied().map(visible_chars).sum() };
    (chars(level) > chars(turned)).then(|| side_extent(level))
}

fn stands_outside(block: &oximd_core::StructuredBlockRecord, band: Option<(f64, f64)>) -> bool {
    band.zip(block.bbox)
        .is_some_and(|((left, right), bbox)| bbox.2 <= left || bbox.0 >= right)
}
