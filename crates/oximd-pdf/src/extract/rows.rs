use super::*;

pub(super) const SCRIPT_MARK_MAX_CHARS: usize = 4;
pub(super) const SUPERSCRIPT_MAX_RISE_EM: f64 = 0.6;
pub(super) const SUBSCRIPT_MAX_DROP_EM: f64 = 0.4;
pub(super) const DISPLAY_GLYPH_BASELINE_EM: f64 = 1.0;
pub(super) type Row<'s> = (f64, Vec<&'s TextSpanOut>);

pub(super) fn strict_rows<'s>(
    mut spans: Vec<&'s TextSpanOut>,
    body: f64,
    ornaments: &mut Vec<&'s TextSpanOut>,
) -> Vec<Row<'s>> {
    spans.sort_unstable_by(|a, b| {
        compare_f64_desc(a.level, b.level).then_with(|| left_to_right(a, b))
    });
    let mut rows: Vec<Row> = Vec::new();
    for span in spans {
        let mut beside = vec![span];
        if let Some((y, row)) = rows.last_mut() {
            let row_size = row.iter().map(|other| other.size).fold(0.0, f64::max);
            let display_glyph = is_display_glyph(span, row_size.max(body));
            let drop = (span.level - *y).abs();
            let on_the_line = span.size * SAME_BASELINE_EM;
            if display_glyph && drop <= on_the_line && overlaps_row(span, row, *y) {
                ornaments.push(span);
                continue;
            }
            let tolerance = if display_glyph {
                row_size * DISPLAY_GLYPH_BASELINE_EM
            } else {
                on_the_line
            };
            if drop <= tolerance {
                row.push(span);
                continue;
            }
            let same_line = span.level + span.size * SAME_LINE_EM;
            beside.extend(row.extract_if(.., |other| {
                other.level <= same_line && other.text.trim().chars().all(is_bullet_glyph)
            }));
        }
        rows.push((span.level, beside));
    }
    attach_script_marks(&mut rows);
    for (_, row) in &mut rows {
        row.sort_by(|a, b| left_to_right(a, b));
    }
    set_icons_apart(&mut rows);
    rows
}

fn set_icons_apart(rows: &mut Vec<Row>) {
    let mut icons: Vec<Row> = Vec::new();
    for (y, row) in rows.iter_mut() {
        let Some(at) = row.iter().position(|span| is_icon_beside(span, row)) else {
            continue;
        };
        let icon = row.remove(at);
        let levels = row.iter().map(|span| span.level);
        *y = levels
            .filter(|level| level <= y)
            .reduce(f64::max)
            .unwrap_or(*y);
        icons.push((icon.level, vec![icon]));
    }
    if !icons.is_empty() {
        icons.append(rows);
        icons.sort_by(|a, b| compare_f64_desc(a.0, b.0));
        *rows = icons;
    }
}

fn is_icon_beside(span: &TextSpanOut, row: &[&TextSpanOut]) -> bool {
    let gap = span.size * SET_APART_GAP_EM;
    let is_word_or_bullet = |ch: char| ch.is_alphanumeric() || is_bullet_glyph(ch);
    !span.invisible
        && !span.text.contains(is_word_or_bullet)
        && letters(row) >= MIN_TEXT_LETTERS
        && row
            .iter()
            .filter(|other| !std::ptr::eq(**other, span))
            .all(|other| {
                span.size >= other.size * SET_APART_SIZE_RATIO
                    && (span.ink_x - ink_end(other) >= gap || other.ink_x - ink_end(span) >= gap)
            })
}

pub(super) fn left_to_right(a: &TextSpanOut, b: &TextSpanOut) -> std::cmp::Ordering {
    compare_f64_asc(a.ink_x, b.ink_x).then_with(|| a.seq.cmp(&b.seq))
}

pub(super) fn take_side_titles<'s>(lines: &mut Vec<Row<'s>>, body: f64) -> Vec<Vec<Row<'s>>> {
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
        found.push((at, vec![(baseline_of(&title, *y), title)]));
    }
    for (at, title) in &mut found {
        let mut above = *at;
        while above > 0 && continues_title(&lines[above - 1], &title[0]) {
            above -= 1;
            title.insert(0, std::mem::take(&mut lines[above]));
        }
        let mut below = *at;
        while below + 1 < lines.len() && continues_title(&lines[below + 1], &title[title.len() - 1])
        {
            below += 1;
            title.push(std::mem::take(&mut lines[below]));
        }
    }
    let mut titles: Vec<Vec<Row<'s>>> = Vec::new();
    for (_, title) in found {
        match titles.last_mut() {
            Some(last) if continues_title(&title[0], &last[last.len() - 1]) => {
                last.extend(title);
            }
            _ => titles.push(title),
        }
    }
    lines.retain(|(_, spans)| !spans.is_empty());
    titles
}

pub(super) fn side_extent(spans: &[&TextSpanOut]) -> (f64, f64) {
    extent(spans.iter().map(|span| (span.ink_x, ink_end(span))))
}

pub(super) fn extent(reaches: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
    reaches.fold((f64::INFINITY, f64::NEG_INFINITY), |all, one| {
        (all.0.min(one.0), all.1.max(one.1))
    })
}

pub(super) fn clear_beneath(lines: &[Row], at: usize, title: &[&TextSpanOut]) -> bool {
    let size = title.iter().map(|span| span.size).fold(0.0, f64::max);
    let (left, right) = side_extent(title);
    let base = baseline_of(title, lines[at].0);
    lines
        .iter()
        .filter(|(y, _)| base > *y && base - y <= size * TITLE_CLEAR_BENEATH_EM)
        .flat_map(|(_, spans)| spans)
        .all(|span| {
            span.size >= size * (1.0 - TITLE_SIZE_TOLERANCE)
                || ink_end(span) <= left
                || span.ink_x >= right
        })
}

pub(super) fn continues_title(row: &Row, title: &Row) -> bool {
    let (y, spans) = row;
    let size = title.1.iter().map(|span| span.size).fold(0.0, f64::max);
    let ((left, right), (title_left, title_right)) = (side_extent(spans), side_extent(&title.1));
    !spans.is_empty()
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
            .any(|span| tallest >= span.size * SET_APART_SIZE_RATIO)
    {
        return None;
    }
    (1..line.len()).find_map(|split| {
        let (left, right) = line.split_at(split);
        let reach = left
            .iter()
            .map(|span| ink_end(span))
            .fold(f64::MIN, f64::max);
        let (left_size, right_size) = (largest(left), largest(right));
        let (large, small) = (left_size.max(right_size), left_size.min(right_size));
        let (title, text) = if left_size > right_size {
            (left, right)
        } else {
            (right, left)
        };
        let unbroken = title
            .windows(2)
            .all(|pair| pair[1].ink_x - ink_end(pair[0]) < large * SET_APART_GAP_EM);
        (small > 0.0
            && unbroken
            && letters(title) >= MIN_TITLE_LETTERS
            && letters(text) >= MIN_TEXT_LETTERS
            && large >= body * TITLE_MIN_BODY_RATIO
            && large >= small * SET_APART_SIZE_RATIO
            && right[0].ink_x - reach >= large * SET_APART_GAP_EM)
            .then_some((split, left_size > right_size))
    })
}

pub(super) const SET_APART_SIZE_RATIO: f64 = 2.0;
pub(super) const TITLE_MIN_BODY_RATIO: f64 = 1.5;
pub(super) const MIN_TITLE_LETTERS: usize = 2;
pub(super) const MIN_TEXT_LETTERS: usize = 12;
pub(super) const SET_APART_GAP_EM: f64 = 1.0;

pub(super) fn letters(spans: &[&TextSpanOut]) -> usize {
    spans
        .iter()
        .flat_map(|span| span.text.chars())
        .filter(|ch| ch.is_alphabetic())
        .count()
}

pub(super) fn baseline_of(part: &[&TextSpanOut], y: f64) -> f64 {
    part.iter().map(|span| span.y).reduce(f64::max).unwrap_or(y)
}

pub(super) fn attach_script_marks(lines: &mut Vec<Row>) {
    let mut index = 0;
    while index < lines.len() {
        for host in [index + 1, index.wrapping_sub(1)] {
            if host < lines.len() {
                move_script_marks(lines, index, host);
            }
        }
        if lines[index].1.is_empty() {
            lines.remove(index);
        } else {
            index += 1;
        }
    }
}

pub(super) fn move_script_marks(lines: &mut [Row], index: usize, host: usize) {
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
    let (mut reach, right) = extent(marks.iter().map(|span| (span.x, span_end(span))));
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
                is_script(span) && span.text.trim().bytes().all(|ch| ch.is_ascii_digit())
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
            .all(|span| span.size <= size * SCRIPT_MAX_SIZE_RATIO)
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

pub(super) fn overlaps_row(span: &TextSpanOut, row: &[&TextSpanOut], row_y: f64) -> bool {
    let slack = span.size * ROW_OVERLAP_SLACK_EM;
    row.iter()
        .filter(|other| (other.y - row_y).abs() <= other.size * SAME_BASELINE_EM)
        .any(|other| span.ink_x + slack < ink_end(other) && other.ink_x + slack < ink_end(span))
}

pub(super) const ROW_OVERLAP_SLACK_EM: f64 = 0.1;
