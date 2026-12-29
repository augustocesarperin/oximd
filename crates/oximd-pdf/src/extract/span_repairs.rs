use super::*;

const SAME_LINE_MAX_GAP_EM: f64 = 1.0;
const SAME_LINE_MAX_RISE_EM: f64 = 0.5;

pub(super) fn take_hidden_text(
    spans: &mut Vec<TextSpanOut>,
    hidden_letters: &[bool],
) -> Vec<String> {
    let goes_on = |before: &TextSpanOut, next: &TextSpanOut| {
        let (across, up) = (next.x - before.end_x, next.y - before.end_y);
        let (gap, rise) = match next.sideways {
            Some(_) => (up, across),
            None => (across, up),
        };
        gap.abs() <= next.size * SAME_LINE_MAX_GAP_EM
            && rise.abs() <= next.size * SAME_LINE_MAX_RISE_EM
    };
    let is_blank = |span: &TextSpanOut| span.text.trim().is_empty();
    let is_hidden = |span: &TextSpanOut| hidden_letters.get(span.seq) == Some(&true);
    let mut shows = Vec::with_capacity(spans.len());
    let mut passages = Vec::new();
    let mut passage = String::new();
    for line in spans.chunk_by(goes_on) {
        if line.iter().all(|span| span.clipped) {
            shows.extend(iter::repeat_n(false, line.len()));
            continue;
        }
        let hides = line.iter().any(is_hidden);
        let is_seen = !hides || line.iter().any(|span| !is_blank(span) && !is_hidden(span));
        shows.extend(line.iter().map(|span| is_seen && !is_hidden(span)));
        let mut end = f64::MAX;
        for span in line {
            if is_hidden(span) || is_blank(span) {
                if span.x - end > WORD_GAP_EM * span.size {
                    passage.push(' ');
                }
                passage.push_str(&span.text);
                end = span.end_x;
            } else {
                passages.push(std::mem::take(&mut passage));
            }
        }
        passage.push(' ');
    }
    passages.push(passage);
    let mut shows = shows.into_iter();
    spans.retain(|_| shows.next().unwrap_or(true));
    passages
        .iter()
        .map(|passage| passage.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|passage| !passage.is_empty())
        .collect()
}

pub(super) fn drop_overprinted_spans(spans: &mut Vec<TextSpanOut>) {
    let keep: Vec<bool> = {
        let mut cells: rustc_hash::FxHashMap<(&str, i64, i64), Vec<usize>> =
            rustc_hash::FxHashMap::default();
        spans
            .iter()
            .enumerate()
            .map(|(index, span)| {
                let text = span.text.trim();
                let reach = span.size * OVERPRINT_TOLERANCE_EM;
                if text.is_empty() || reach.is_nan() || reach <= 0.0 {
                    return true;
                }
                let (cell_x, cell_y) = (
                    (span.x / reach).floor() as i64,
                    (span.y / reach).floor() as i64,
                );
                let (run_x, run_y) = (span.end_x - span.x, span.end_y - span.y);
                let width = run_x.hypot(run_y);
                let is_the_letter_beside = |other: &TextSpanOut| {
                    let (dx, dy) = (other.x - span.x, other.y - span.y);
                    (dx * run_x + dy * run_y).abs() * 2.0 > width * width
                        && (dx * run_y - dy * run_x).abs() <= SAME_LINE_EM * span.size * width
                };
                let overprints = |other: &TextSpanOut| {
                    other.sideways == span.sideways
                        && (other.size - span.size).abs() <= span.size * OVERPRINT_SIZE_TOLERANCE
                        && (other.x - span.x).abs() <= reach
                        && (other.y - span.y).abs() <= reach
                        && !is_the_letter_beside(other)
                };
                let repeated = (-1..=1).any(|dx| {
                    (-1..=1).any(|dy| {
                        cells
                            .get(&(text, cell_x + dx, cell_y + dy))
                            .is_some_and(|indices| {
                                indices.iter().any(|&other| overprints(&spans[other]))
                            })
                    })
                });
                if !repeated {
                    cells.entry((text, cell_x, cell_y)).or_default().push(index);
                }
                !repeated
            })
            .collect()
    };
    let mut flags = keep.into_iter();
    spans.retain(|_| flags.next().unwrap_or(true));
}

pub(super) fn join_drop_caps(spans: &mut Vec<TextSpanOut>) {
    let Some(body) = body_size(spans.iter()) else {
        return;
    };
    let letters: Vec<usize> = (0..spans.len())
        .filter(|&index| {
            let span = &spans[index];
            span.sideways.is_none()
                && span.size > body * DISPLAY_GLYPH_MIN_RATIO
                && is_opening_letter(&span.text)
        })
        .take(MAX_DROP_CAPS)
        .collect();
    for letter in letters {
        let beside = lines_beside_drop_cap(spans, letter, body);
        let [first, others @ ..] = beside.as_slice() else {
            continue;
        };
        let left = spans[letter].x;
        let others_start = others
            .iter()
            .map(|&line| spans[line].x)
            .fold(f64::INFINITY, f64::min);
        let text = std::mem::take(&mut spans[letter].text);
        let opening = &mut spans[*first];
        let is_a_word = opening.x - others_start >= opening.size * WORD_GAP_EM;
        let space = if is_a_word { " " } else { "" };
        opening.text = format!("{}{space}{}", text.trim(), opening.text);
        opening.blanks.clear();
        for line in beside {
            spans[line].x = left;
            spans[line].ink_x = left;
        }
    }
    spans.retain(|span| !span.text.is_empty());
}

pub(super) fn is_opening_letter(text: &str) -> bool {
    let mut chars = text
        .trim()
        .trim_start_matches([
            '"', '\'', '\u{201c}', '\u{2018}', '\u{ab}', '\u{bf}', '\u{a1}',
        ])
        .chars();
    chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
}

pub(super) fn lines_beside_drop_cap(spans: &[TextSpanOut], letter: usize, body: f64) -> Vec<usize> {
    let cap = &spans[letter];
    let edge = span_end(cap);
    let mut touching: Vec<usize> = (0..spans.len())
        .filter(|&index| {
            let line = &spans[index];
            let gap = (line.x - edge) / line.size;
            line.sideways.is_none()
                && visible_chars(line) > 0
                && line.size >= body * DROP_CAP_LINE_MIN_BODY
                && cap.size > line.size * DISPLAY_GLYPH_MIN_RATIO
                && line.y >= cap.y - line.size * SAME_BASELINE_EM
                && line.y <= cap.y + cap.size
                && (-SCRIPT_MAX_GAP_EM..=DROP_CAP_MAX_GAP_EM).contains(&gap)
        })
        .collect();
    touching.sort_by(|&a, &b| compare_f64_asc(spans[a].x, spans[b].x));
    let mut lines: Vec<usize> = Vec::new();
    for index in touching {
        let line = &spans[index];
        let starts_a_line = lines
            .iter()
            .all(|&other| (spans[other].y - line.y).abs() > line.size * SAME_BASELINE_EM);
        if starts_a_line {
            lines.push(index);
        }
    }
    lines.sort_by(|&a, &b| compare_f64_desc(spans[a].y, spans[b].y));
    let [first, second, ..] = lines.as_slice() else {
        return Vec::new();
    };
    let (first, size) = (&spans[*first], spans[*second].size);
    let top = |span: &TextSpanOut| span.y + span.size * CAP_HEIGHT_EM;
    let level = (top(cap) - top(first)).abs() <= size * DROP_CAP_TOP_TOLERANCE_EM;
    let raised = top(cap) > top(first)
        && lines
            .iter()
            .any(|&line| (spans[line].y - cap.y).abs() <= size * SAME_BASELINE_EM);
    let goes_on_below = spans.iter().any(|below| {
        (below.size - size).abs() <= size * DROP_CAP_SIZE_TOLERANCE
            && (0.5..=DROP_CAP_MAX_PITCH_EM).contains(&((cap.y - below.y) / size))
            && (cap.x - size..=first.x + size).contains(&below.x)
    });
    if (level || raised) && goes_on_below {
        lines
    } else {
        Vec::new()
    }
}

pub(super) const MAX_DROP_CAPS: usize = 256;
pub(super) const DROP_CAP_LINE_MIN_BODY: f64 = 0.7;
pub(super) const DROP_CAP_MAX_GAP_EM: f64 = 1.0;
pub(super) const DROP_CAP_TOP_TOLERANCE_EM: f64 = 0.6;
pub(super) const DROP_CAP_MAX_PITCH_EM: f64 = 3.0;
pub(super) const DROP_CAP_SIZE_TOLERANCE: f64 = 0.15;
pub(super) const CAP_HEIGHT_EM: f64 = 0.7;

pub(super) const OVERPRINT_TOLERANCE_EM: f64 = 0.2;
pub(super) const OVERPRINT_SIZE_TOLERANCE: f64 = 0.05;
pub(super) const SAME_LINE_EM: f64 = 0.05;

pub(super) fn drawn_bullets(spans: &[TextSpanOut], paths: &PathCollector) -> Vec<TextSpanOut> {
    let dots = paths.bullet_candidates();
    if dots.is_empty() {
        return Vec::new();
    }
    let Some(body) = body_size(spans.iter()) else {
        return Vec::new();
    };
    let mut by_baseline: Vec<&TextSpanOut> =
        spans.iter().filter(|span| span.y.is_finite()).collect();
    by_baseline.sort_by(|a, b| compare_f64_asc(a.y, b.y));
    let tallest = spans.iter().map(|span| span.size).fold(0.0, f64::max);
    let items: Vec<(Bbox, &TextSpanOut)> = dots
        .iter()
        .filter_map(|&dot| Some((dot, bulleted_item(&by_baseline, tallest, dot, body)?)))
        .filter(|&(dot, _)| !paths.crosses(dot))
        .collect();
    let mut bulleted = std::collections::HashSet::new();
    items
        .iter()
        .filter(|((x0, y0, ..), item)| {
            items.iter().any(|((other_x0, other_y0, ..), _)| {
                (other_x0 - x0).abs() <= item.size * BULLET_COLUMN_TOLERANCE_EM
                    && (other_y0 - y0).abs() >= item.size
            })
        })
        .filter(|(_, item)| bulleted.insert(item.seq))
        .map(|&((x0, _, x1, _), item)| TextSpanOut {
            text: "\u{2022}".to_string(),
            callout: false,
            x: x0,
            ink_x: x0,
            ink_end_x: x1,
            leading_space: 0.0,
            end_x: x1,
            bold: false,
            italic: false,
            monospace: false,
            math: false,
            tex: None,
            blanks: Vec::new(),
            ..item.clone()
        })
        .collect()
}

pub(super) fn bulleted_item<'a>(
    by_baseline: &[&'a TextSpanOut],
    tallest: f64,
    (x0, y0, x1, y1): Bbox,
    body: f64,
) -> Option<&'a TextSpanOut> {
    let middle = (y0 + y1) / 2.0;
    let item = *baseline_window(by_baseline, middle - tallest * BULLET_CENTER_MAX_EM, middle)
        .iter()
        .filter(|span| {
            let diameter = (x1 - x0).max(y1 - y0) / span.size;
            let height = (middle - span.y) / span.size;
            span.sideways.is_none()
                && span.x >= x1
                && span.x - x1 <= span.size * BULLET_GAP_MAX_EM
                && (BULLET_CENTER_MIN_EM..=BULLET_CENTER_MAX_EM).contains(&height)
                && (BULLET_MIN_EM..=BULLET_MAX_EM).contains(&diameter)
        })
        .min_by(|a, b| compare_f64_asc(a.x, b.x).then(a.seq.cmp(&b.seq)))?;
    let tolerance = item.size * SAME_BASELINE_EM;
    let line = baseline_window(by_baseline, item.y - tolerance, item.y + tolerance);
    let mut after: Vec<&TextSpanOut> = line
        .iter()
        .copied()
        .filter(|span| span.x >= item.x)
        .collect();
    after.sort_by(|a, b| compare_f64_asc(a.x, b.x).then(a.seq.cmp(&b.seq)));
    let mut end = item.x;
    let letters: usize = after
        .into_iter()
        .take_while(|span| {
            let joined = span.x - end <= item.size * BULLET_GAP_MAX_EM;
            end = end.max(span_end(span));
            joined
        })
        .map(|span| span.text.chars().filter(|ch| ch.is_alphabetic()).count())
        .sum();
    let text_before = line
        .iter()
        .any(|span| span.x < x0 && span_end(span) > x0 - item.size * BULLET_GAP_MAX_EM);
    (item.size >= body * BULLET_ITEM_MIN_BODY && letters >= BULLET_ITEM_MIN_LETTERS && !text_before)
        .then_some(item)
}

pub(super) fn baseline_window<'s, 'a>(
    by_baseline: &'s [&'a TextSpanOut],
    low: f64,
    high: f64,
) -> &'s [&'a TextSpanOut] {
    let start = by_baseline.partition_point(|span| span.y < low);
    let end = by_baseline.partition_point(|span| span.y <= high);
    &by_baseline[start..end.max(start)]
}

pub(super) const BULLET_GAP_MAX_EM: f64 = 3.0;
pub(super) const BULLET_CENTER_MIN_EM: f64 = 0.1;
pub(super) const BULLET_CENTER_MAX_EM: f64 = 0.55;
pub(super) const BULLET_MIN_EM: f64 = 0.15;
pub(super) const BULLET_MAX_EM: f64 = 0.6;
pub(super) const BULLET_COLUMN_TOLERANCE_EM: f64 = 0.1;
pub(super) const BULLET_ITEM_MIN_BODY: f64 = 0.9;
pub(super) const BULLET_ITEM_MIN_LETTERS: usize = 6;

pub(super) fn unflag_prose_set_in_math_fonts(spans: &mut [TextSpanOut]) {
    for run in math_runs(spans) {
        if !reads_as_prose(&run.words) {
            continue;
        }
        for index in run.spans {
            let span = &mut spans[index];
            if span.text.chars().all(|ch| {
                ch.is_alphabetic()
                    || ch.is_whitespace()
                    || ch.is_ascii_punctuation()
                    || PRINTED_PUNCTUATION.contains(&ch)
            }) {
                span.math = false;
            }
        }
    }
}

const PRINTED_PUNCTUATION: [char; 7] = [
    '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2013}', '\u{2014}', '\u{2026}',
];

/// TeX takes the point and the comma between two digits from a math font. In an index they are the
/// mark of a formula.
pub(super) fn settle_marks_between_digits(spans: &mut Vec<TextSpanOut>) {
    let mut settled: Vec<TextSpanOut> = Vec::with_capacity(spans.len());
    let mut base = 0;
    for span in spans.drain(..) {
        if base + 1 == settled.len()
            && let [.., before, mark] = &mut settled[..]
            && stands_between_digits(before, mark, &span)
        {
            let is_in_a_number = span.x - span_end(mark) <= span.size * WORD_GAP_MAX_EM;
            if is_in_a_number && before.mcid == span.mcid {
                before.text.push_str(&mark.text);
                before.text.push_str(&span.text);
                before.end_x = span.end_x;
                before.end_y = span.end_y;
                before.ink_end_x = span.ink_end_x;
                settled.pop();
                base -= 1;
                continue;
            }
            mark.math = false;
        }
        if !settled
            .get(base)
            .is_some_and(|base| is_script_of(base, &span))
        {
            base = settled.len();
        }
        settled.push(span);
    }
    *spans = settled;
}

fn is_script_of(base: &TextSpanOut, span: &TextSpanOut) -> bool {
    span.size <= base.size * SCRIPT_MAX_SIZE_RATIO
        && (span.y - base.y).abs() <= base.size
        && span.x >= span_end(base) - base.size * SCRIPT_MAX_GAP_EM
}

fn stands_between_digits(before: &TextSpanOut, mark: &TextSpanOut, after: &TextSpanOut) -> bool {
    let is_beside = |a: &TextSpanOut, b: &TextSpanOut, max_gap: f64| {
        a.sideways == b.sideways
            && (a.size - b.size).abs() <= a.size * OVERPRINT_SIZE_TOLERANCE
            && (a.y - b.y).abs() <= a.size * SAME_LINE_EM
            && (b.x - span_end(a)).abs() <= a.size * max_gap
    };
    (mark.math || mark.family != before.family)
        && matches!(mark.text.as_str(), "." | ",")
        && before.family == after.family
        && !before.math
        && !after.math
        && before.text.ends_with(|ch: char| ch.is_ascii_digit())
        && after.text.starts_with(|ch: char| ch.is_ascii_digit())
        && is_beside(before, mark, WORD_GAP_MAX_EM)
        && is_beside(mark, after, SCRIPT_MAX_GAP_EM)
}

pub(super) struct MathRun {
    pub(super) spans: Vec<usize>,
    pub(super) words: Vec<String>,
}

pub(super) fn math_runs(spans: &[TextSpanOut]) -> Vec<MathRun> {
    let mut runs: Vec<(Vec<usize>, String)> = Vec::new();
    let mut previous: Option<&TextSpanOut> = None;
    let mut base: Option<&TextSpanOut> = None;
    for (index, span) in spans.iter().enumerate() {
        if !span.math {
            if span.text.chars().any(char::is_alphanumeric) {
                (previous, base) = (None, None);
            }
            continue;
        }
        let is_beside = |before: &TextSpanOut| {
            (span.x - span_end(before)).abs() <= before.size * WORD_GAP_MAX_EM
        };
        let is_an_index = base.is_some_and(|base| is_script_of(base, span))
            && [base, previous].into_iter().flatten().any(is_beside);
        let goes_on = previous.is_some_and(|before| {
            (span.y - before.y).abs() <= before.size * SAME_BASELINE_EM && is_beside(before)
        });
        if previous.is_none() {
            runs.push((Vec::new(), String::new()));
        }
        let (members, text) = runs.last_mut().expect("a run was opened");
        members.push(index);
        previous = Some(span);
        if is_an_index {
            text.push(' ');
            continue;
        }
        if !goes_on {
            text.push(' ');
        }
        text.push_str(&span.text);
        base = Some(span);
    }
    runs.into_iter()
        .map(|(spans, text)| MathRun {
            spans,
            words: text
                .split(|ch: char| !ch.is_alphabetic())
                .filter(|word| !word.is_empty())
                .map(str::to_lowercase)
                .collect(),
        })
        .collect()
}

pub(super) fn reads_as_prose(words: &[String]) -> bool {
    let long_words = words
        .iter()
        .filter(|word| word.chars().count() >= PROSE_WORD_MIN_LETTERS)
        .count();
    let joining = words
        .iter()
        .filter(|word| JOINING_WORDS.contains(&word.as_str()))
        .count();
    long_words >= PROSE_MIN_WORDS || (words.len() >= PROSE_MIN_WORDS && joining * 5 >= words.len())
}

pub(super) const PROSE_WORD_MIN_LETTERS: usize = 3;
pub(super) const PROSE_MIN_WORDS: usize = 5;
pub(super) const WORD_GAP_MAX_EM: f64 = 0.15;
pub(super) const JOINING_WORDS: [&str; 40] = [
    "the", "and", "of", "to", "in", "is", "for", "that", "with", "as", "on", "are", "be", "by",
    "this", "an", "or", "it", "from", "at", "which", "we", "they", "their", "can", "not", "de",
    "que", "do", "da", "em", "um", "uma", "para", "com", "os", "no", "na", "se", "por",
];
