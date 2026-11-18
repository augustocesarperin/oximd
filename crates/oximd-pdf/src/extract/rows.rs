use super::*;

pub(super) const STAGGERED_ROW_EM: f64 = 0.7;
pub(super) const SCRIPT_MARK_MAX_CHARS: usize = 4;
pub(super) const SUPERSCRIPT_MAX_RISE_EM: f64 = 0.6;
pub(super) const SUBSCRIPT_MAX_DROP_EM: f64 = 0.4;
pub(super) const STAGGERED_GUTTER_EM: f64 = 1.0;
pub(super) type Row<'s> = (f64, Vec<&'s TextSpanOut>);

pub(super) fn take_side_titles<'s>(
    lines: &mut Vec<Row<'s>>,
    staggered: &mut Vec<Option<f64>>,
    body: f64,
) -> Vec<Vec<Row<'s>>> {
    let mut found: Vec<(usize, Vec<Row<'s>>)> = Vec::new();
    for at in 0..lines.len() {
        let Some((split, title_first)) = title_apart(&lines[at].1, body) else {
            continue;
        };
        let (left, right) = lines[at].1.split_at(split);
        if !clear_beneath(lines, at, if title_first { left } else { right }) {
            continue;
        }
        let (y, line_spans) = &mut lines[at];
        let right = line_spans.split_off(split);
        let title = if title_first {
            std::mem::replace(line_spans, right)
        } else {
            right
        };
        let on_its_own_baseline = |side_y: f64| {
            line_spans
                .iter()
                .all(|span| (span.y - *y).abs() <= (span.y - side_y).abs())
        };
        if staggered[at].is_some_and(on_its_own_baseline) {
            staggered[at] = None;
        }
        found.push((at, vec![(baseline_of(&title, *y), title)]));
    }
    for (at, title) in &mut found {
        let mut above = *at;
        while above > 0 && continues_title(&lines[above - 1], staggered[above - 1], &title[0]) {
            above -= 1;
            title.insert(0, std::mem::take(&mut lines[above]));
        }
        let mut below = *at;
        while below + 1 < lines.len()
            && continues_title(
                &lines[below + 1],
                staggered[below + 1],
                &title[title.len() - 1],
            )
        {
            below += 1;
            title.push(std::mem::take(&mut lines[below]));
        }
    }
    let mut titles: Vec<Vec<Row<'s>>> = Vec::new();
    for (_, title) in found {
        match titles.last_mut() {
            Some(last) if continues_title(&title[0], None, &last[last.len() - 1]) => {
                last.extend(title);
            }
            _ => titles.push(title),
        }
    }
    let kept: Vec<bool> = lines.iter().map(|(_, spans)| !spans.is_empty()).collect();
    let mut keep = kept.iter().copied();
    lines.retain(|_| keep.next().unwrap_or(true));
    let mut keep = kept.iter().copied();
    staggered.retain(|_| keep.next().unwrap_or(true));
    titles
}

pub(super) fn x_extent(spans: &[&TextSpanOut]) -> (f64, f64) {
    spans
        .iter()
        .fold((f64::MAX, f64::MIN), |(left, right), span| {
            (left.min(span.x), right.max(span_end(span)))
        })
}

pub(super) fn clear_beneath(lines: &[Row], at: usize, title: &[&TextSpanOut]) -> bool {
    let size = title.iter().map(|span| span.size).fold(0.0, f64::max);
    let (left, right) = x_extent(title);
    let base = baseline_of(title, lines[at].0);
    lines
        .iter()
        .filter(|(y, _)| base > *y && base - y <= size * TITLE_CLEAR_BENEATH_EM)
        .flat_map(|(_, spans)| spans)
        .all(|span| {
            span.size >= size * (1.0 - TITLE_SIZE_TOLERANCE)
                || span_end(span) <= left
                || span.x >= right
        })
}

pub(super) fn continues_title(row: &Row, staggered: Option<f64>, title: &Row) -> bool {
    let (y, spans) = row;
    let size = title.1.iter().map(|span| span.size).fold(0.0, f64::max);
    let ((left, right), (title_left, title_right)) = (x_extent(spans), x_extent(&title.1));
    !spans.is_empty()
        && staggered.is_none()
        && spans
            .iter()
            .all(|span| (span.size - size).abs() <= size * TITLE_SIZE_TOLERANCE)
        && left < title_right
        && title_left < right
        && (y - title.0).abs() <= size * TITLE_LINE_PITCH_EM
}

pub(super) const TITLE_SIZE_TOLERANCE: f64 = 0.05;
pub(super) const TITLE_LINE_PITCH_EM: f64 = 1.6;
pub(super) const TITLE_CLEAR_BENEATH_EM: f64 = 3.0;

pub(super) fn title_apart(line: &[&TextSpanOut], body: f64) -> Option<(usize, bool)> {
    if line.iter().any(|span| span.invisible) {
        return None;
    }
    let largest = |part: &[&TextSpanOut]| part.iter().map(|span| span.size).fold(0.0, f64::max);
    let tallest = largest(line);
    if tallest < body * TITLE_MIN_BODY_RATIO
        || !line
            .iter()
            .any(|span| tallest >= span.size * TITLE_APART_SIZE_RATIO)
    {
        return None;
    }
    (1..line.len()).find_map(|split| {
        let (left, right) = line.split_at(split);
        let reach = left
            .iter()
            .map(|span| span_end(span))
            .fold(f64::MIN, f64::max);
        let (left_size, right_size) = (largest(left), largest(right));
        let (large, small) = (left_size.max(right_size), left_size.min(right_size));
        let (title, text) = if left_size > right_size {
            (left, right)
        } else {
            (right, left)
        };
        let letters = |part: &[&TextSpanOut]| {
            part.iter()
                .flat_map(|span| span.text.chars())
                .filter(|ch| ch.is_alphabetic())
                .count()
        };
        let unbroken = title
            .windows(2)
            .all(|pair| pair[1].x - span_end(pair[0]) < large * TITLE_APART_GAP_EM);
        (small > 0.0
            && unbroken
            && letters(title) >= MIN_TITLE_LETTERS
            && letters(text) >= MIN_TEXT_LETTERS
            && large >= body * TITLE_MIN_BODY_RATIO
            && large >= small * TITLE_APART_SIZE_RATIO
            && right[0].x - reach >= large * TITLE_APART_GAP_EM)
            .then_some((split, left_size > right_size))
    })
}

pub(super) const TITLE_APART_SIZE_RATIO: f64 = 2.0;
pub(super) const TITLE_MIN_BODY_RATIO: f64 = 1.5;
pub(super) const MIN_TITLE_LETTERS: usize = 2;
pub(super) const MIN_TEXT_LETTERS: usize = 12;
pub(super) const TITLE_APART_GAP_EM: f64 = 1.0;

pub(super) fn baseline_of(part: &[&TextSpanOut], y: f64) -> f64 {
    part.iter().map(|span| span.y).reduce(f64::max).unwrap_or(y)
}

pub(super) fn attach_script_marks(
    lines: &mut Vec<(f64, Vec<&TextSpanOut>)>,
    staggered: &mut Vec<Option<f64>>,
) {
    for (line, side) in lines.iter_mut().zip(staggered.iter_mut()) {
        settle_staggered_marks(line, side);
    }
    let mut index = 0;
    while index < lines.len() {
        for host in [index + 1, index.wrapping_sub(1)] {
            if host < lines.len() {
                move_script_marks(lines, index, host);
            }
        }
        if lines[index].1.is_empty() {
            lines.remove(index);
            staggered.remove(index);
        } else {
            index += 1;
        }
    }
}

pub(super) fn settle_staggered_marks(line: &mut (f64, Vec<&TextSpanOut>), side: &mut Option<f64>) {
    let Some(side_y) = *side else {
        return;
    };
    let (row_y, spans) = std::mem::take(line);
    let (first, second): (Vec<_>, Vec<_>) = spans
        .into_iter()
        .partition(|span| (span.y - row_y).abs() <= (span.y - side_y).abs());
    let mut rows = [(row_y, first), (side_y, second)];
    move_script_marks(&mut rows, 0, 1);
    move_script_marks(&mut rows, 1, 0);
    let [(row_y, first), (side_y, second)] = rows;
    *line = match (first.is_empty(), second.is_empty()) {
        (true, false) => {
            *side = None;
            (side_y, second)
        }
        (false, true) => {
            *side = None;
            (row_y, first)
        }
        _ => (row_y, first.into_iter().chain(second).collect()),
    };
}

pub(super) fn move_script_marks(lines: &mut [(f64, Vec<&TextSpanOut>)], index: usize, host: usize) {
    let mut spans = std::mem::take(&mut lines[index].1);
    spans.sort_by(|a, b| compare_f64_asc(a.x, b.x));
    let host_spans = &lines[host].1;
    let size = dominant_line_style(host_spans).size;
    let mut kept = Vec::with_capacity(spans.len());
    let mut moved = Vec::new();
    for mark in touching_runs(spans) {
        if is_script_mark_of(&mark, host_spans, size) {
            moved.extend(mark);
        } else {
            kept.extend(mark);
        }
    }
    lines[host].1.extend(moved);
    lines[index].1 = kept;
}

pub(super) fn touching_runs(spans: Vec<&TextSpanOut>) -> Vec<Vec<&TextSpanOut>> {
    let mut runs: Vec<Vec<&TextSpanOut>> = Vec::new();
    for span in spans {
        match runs.last_mut() {
            Some(run)
                if run.last().is_some_and(|previous| {
                    span.x - span_end(previous) <= previous.size * SCRIPT_MAX_GAP_EM
                }) =>
            {
                run.push(span)
            }
            _ => runs.push(vec![span]),
        }
    }
    runs
}

pub(super) fn is_script_mark_of(marks: &[&TextSpanOut], host: &[&TextSpanOut], size: f64) -> bool {
    let mark_chars: usize = marks.iter().map(|span| visible_chars(span)).sum();
    let gap = size * SCRIPT_MAX_GAP_EM;
    let is_script = |span: &TextSpanOut| span.size <= size * SCRIPT_MAX_SIZE_RATIO;
    let (mut reach, right) = side_extent(marks);
    while let Some(script) = host
        .iter()
        .find(|span| is_script(span) && span.x < reach && (reach - span_end(span)).abs() <= gap)
    {
        reach = script.x;
    }
    let distance = |span: &&&TextSpanOut| (reach - span_end(span)).abs();
    let Some(base) = host
        .iter()
        .filter(|span| !is_script(span) && distance(span) <= gap)
        .min_by(|a, b| compare_f64_asc(distance(a), distance(b)))
    else {
        return (1..=SCRIPT_MARK_MAX_CHARS).contains(&mark_chars)
            && marks.iter().all(|span| {
                span.sideways.is_none()
                    && is_script(span)
                    && span.text.trim().bytes().all(|ch| ch.is_ascii_digit())
            })
            && host
                .iter()
                .min_by(|a, b| compare_f64_asc(a.x, b.x))
                .is_some_and(|word| {
                    let rise = (marks[0].y - word.y) / size;
                    !is_script(word)
                        && (right - word.x).abs() <= gap
                        && (0.0..=SUPERSCRIPT_MAX_RISE_EM).contains(&rise)
                        && word.text.trim_start().starts_with(char::is_alphabetic)
                });
    };
    let rise = (marks[0].y - base.y) / size;
    (1..=SCRIPT_MARK_MAX_CHARS).contains(&mark_chars)
        && marks
            .iter()
            .all(|span| span.sideways.is_none() && span.size <= size * SCRIPT_MAX_SIZE_RATIO)
        && (-SUBSCRIPT_MAX_DROP_EM..=SUPERSCRIPT_MAX_RISE_EM).contains(&rise)
}

pub(super) fn is_display_glyph(span: &TextSpanOut, text_size: f64) -> bool {
    let glyphs = span.text.trim();
    !span.invisible
        && text_size > 0.0
        && span.size > text_size * DISPLAY_GLYPH_MIN_RATIO
        && (1..=DISPLAY_GLYPH_MAX_CHARS).contains(&glyphs.chars().count())
        && glyphs.chars().all(char::is_alphanumeric)
}

pub(super) const DISPLAY_GLYPH_MAX_CHARS: usize = 4;
pub(super) fn beside_row(span: &TextSpanOut, row_y: f64, row: &[&TextSpanOut]) -> bool {
    let gutter = span.size * STAGGERED_GUTTER_EM;
    (span.y - row_y).abs() <= span.size * STAGGERED_ROW_EM
        && !span.text.trim().is_empty()
        && row.iter().any(|other| !other.text.trim().is_empty())
        && row
            .iter()
            .all(|other| span.x - span_end(other) >= gutter || other.x - span_end(span) >= gutter)
}

pub(super) fn overlaps_row(span: &TextSpanOut, row: &[&TextSpanOut], row_y: f64) -> bool {
    let slack = span.size * ROW_OVERLAP_SLACK_EM;
    row.iter()
        .filter(|other| (other.y - row_y).abs() <= other.size * SAME_BASELINE_EM)
        .any(|other| span.x + slack < span_end(other) && other.x + slack < span_end(span))
}

pub(super) const ROW_OVERLAP_SLACK_EM: f64 = 0.1;
