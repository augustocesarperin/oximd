use super::*;

#[derive(Clone, Copy)]
pub(super) struct ColumnRules {
    pub(super) inside_index: bool,
    pub(super) min_gutter_em: f64,
}

pub(super) const PAGE_COLUMNS: ColumnRules = ColumnRules {
    inside_index: false,
    min_gutter_em: GUTTER_MIN_EM,
};
pub(super) const NESTED_COLUMNS: ColumnRules = ColumnRules {
    inside_index: false,
    min_gutter_em: NESTED_GUTTER_MIN_EM,
};
pub(super) const INDEX_COLUMNS: ColumnRules = ColumnRules {
    inside_index: true,
    min_gutter_em: GUTTER_MIN_EM,
};
pub(super) const GUTTER_MIN_EM: f64 = 0.4;
pub(super) const NESTED_GUTTER_MIN_EM: f64 = 1.0;
pub(super) const INDEX_REFERENCED_SHARE: (usize, usize) = (3, 5);
pub(super) const INSIDE_INDEX_REFERENCED_SHARE: (usize, usize) = (1, 2);
pub(super) const COLUMN_MARGIN_TOLERANCE_EM: f64 = 0.25;
pub(super) const COLUMN_MIN_WORDS: usize = 3;
pub(super) const NARROW_COLUMN_MIN_WORDS: usize = 2;
pub(super) const EM_PER_WORD: f64 = 2.6;
pub(super) const COLUMN_MIN_SPLIT_LINES: usize = 3;
pub(super) const COLUMN_MIN_PROSE_LINES: usize = 2;
pub(super) const COLUMN_MAX_LINE_GAP_EM: f64 = 4.0;
pub(super) const COLUMN_FILL_TOLERANCE_EM: f64 = 0.5;
pub(super) const MAX_PAGE_REFERENCE_DIGITS: usize = 4;
pub(super) const INDEX_ENTRY_INDENT_EM: f64 = 0.5;
pub(super) const PARAGRAPH_PITCH_EM: f64 = 1.5;
pub(super) const MARGIN_MAX_SHARE: f64 = 0.3;
pub(super) const MARGIN_MAX_SIZE_RATIO: f64 = 0.9;

pub(super) fn column_runs(
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    rules: ColumnRules,
) -> Vec<ColumnRun> {
    let mut runs: Vec<ColumnRun> = Vec::new();
    let mut index = 0;
    let mut next_run: Option<(usize, Option<ColumnRun>)> = None;
    while index < lines.len() {
        let here = match next_run.take() {
            Some((at, run)) if at == index => run,
            _ => detect_column_run(lines, staggered, index, rules),
        };
        let run = here.or_else(|| {
            let below = detect_column_run(lines, staggered, index + 1, rules);
            let joined = below
                .as_ref()
                .and_then(|run| run.with_line_above(&lines[index].1));
            if joined.is_none() {
                next_run = Some((index + 1, below));
            }
            joined
        });
        match run {
            Some(run) => {
                index = run.end;
                runs.push(run);
            }
            None => index += 1,
        }
    }
    for at in 0..runs.len() {
        let floor = at.checked_sub(1).map_or(0, |before| runs[before].end);
        let ceiling = runs.get(at + 1).map_or(lines.len(), |after| after.start);
        let run = &mut runs[at];
        while run.start > floor {
            let line = run.start - 1;
            let Some(split) = run.split_beside(lines, staggered, line, run.start) else {
                break;
            };
            run.start = line;
            run.splits.insert(0, split);
        }
        while run.end < ceiling {
            let Some(split) = run.split_beside(lines, staggered, run.end, run.end - 1) else {
                break;
            };
            run.end += 1;
            run.splits.push(split);
        }
    }
    runs
}

pub(super) fn uninterrupted_columns(lines: &[Row], runs: &[ColumnRun]) -> Option<ColumnRun> {
    if runs.iter().any(|r| r.index) {
        return None;
    }
    let run = runs.iter().max_by_key(|r| r.end - r.start)?;
    if run.start == 0 && run.end == lines.len() {
        return None;
    }
    let size = dominant_line_style(&lines[run.start].1).size;
    let mut splits = Vec::with_capacity(lines.len());
    let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut end, mut start) = (f64::NEG_INFINITY, f64::INFINITY);
    for (_, spans) in lines {
        let split = run.clear_split(spans)?;
        for span in &spans[..split] {
            x0 = x0.min(span.x);
            end = end.max(span_end(span));
        }
        for span in &spans[split..] {
            start = start.min(span.x);
            x1 = x1.max(span_end(span));
        }
        if start - end < size {
            return None;
        }
        splits.push(split);
    }
    let width = x1 - x0;
    if width <= 0. || (end - x0).min(x1 - start) <= width * MARGIN_MAX_SHARE {
        return None;
    }
    Some(ColumnRun {
        start: 0,
        end: lines.len(),
        splits,
        gutter: run.gutter,
        index: false,
    })
}

pub(super) struct ColumnRun {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) splits: Vec<usize>,
    pub(super) gutter: f64,
    pub(super) index: bool,
}

impl ColumnRun {
    pub(super) fn crosses_gutter(&self, spans: &[&TextSpanOut]) -> bool {
        spans
            .iter()
            .any(|span| span.x < self.gutter && span_end(span) > self.gutter)
    }

    pub(super) fn split_beside(
        &self,
        lines: &[(f64, Vec<&TextSpanOut>)],
        staggered: &[Option<f64>],
        line: usize,
        neighbour: usize,
    ) -> Option<usize> {
        let (y, spans) = &lines[line];
        let size = dominant_line_style(spans).size;
        let near = |other: usize| (lines[other].0 - y).abs() <= size * PARAGRAPH_PITCH_EM;
        let outer = if line < neighbour {
            line.checked_sub(1)
        } else {
            Some(line + 1).filter(|&below| below < lines.len())
        };
        let continues_a_wide_line =
            outer.is_some_and(|outer| near(outer) && self.crosses_gutter(&lines[outer].1));
        if staggered[line].is_some()
            || spans.iter().all(|span| span.text.trim().is_empty())
            || (lines[neighbour].0 - y).abs() > size * COLUMN_MAX_LINE_GAP_EM
            || continues_a_wide_line
        {
            return None;
        }
        self.clear_split(spans)
    }

    fn clear_split(&self, spans: &[&TextSpanOut]) -> Option<usize> {
        let split = spans.partition_point(|span| span.x < self.gutter);
        if split == 0 {
            return Some(0);
        }
        let left_end = spans[..split]
            .iter()
            .map(|span| span_end(span))
            .fold(f64::NEG_INFINITY, f64::max);
        if left_end > self.gutter {
            return None;
        }
        if let Some(right) = spans.get(split) {
            let size = spans[split - 1].size.max(right.size);
            if right.x - left_end < size * GUTTER_MIN_EM {
                return None;
            }
        }
        Some(split)
    }

    pub(super) fn with_line_above(&self, spans: &[&TextSpanOut]) -> Option<Self> {
        let split = self.clear_split(spans)?;
        (split > 0 && split < spans.len()).then(|| Self {
            start: self.start - 1,
            end: self.end,
            splits: std::iter::once(split)
                .chain(self.splits.iter().copied())
                .collect(),
            gutter: self.gutter,
            index: self.index,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Band {
    pub(super) left: f64,
    pub(super) right: f64,
}

impl Band {
    pub(super) fn width(self) -> f64 {
        self.right - self.left
    }

    pub(super) fn center(self) -> f64 {
        (self.left + self.right) * 0.5
    }
}

pub(super) fn detect_column_run(
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    start: usize,
    rules: ColumnRules,
) -> Option<ColumnRun> {
    let spans = &lines.get(start)?.1;
    let size = dominant_line_style(spans).size;
    let offset = staggered.get(start).is_some_and(Option::is_some);
    gaps_between_spans(spans, size * rules.min_gutter_em).find_map(|(split, band)| {
        let (left, right) = spans.split_at(split);
        let index_only = if is_prose_split(spans, split, size, offset) {
            false
        } else if ends_in_a_page_number(&side_text(left))
            && ends_in_a_page_number(&side_text(right))
        {
            true
        } else {
            return None;
        };
        grow_column_run(lines, staggered, start, band, size, index_only, rules)
    })
}

pub(super) fn gaps_between_spans<'a>(
    spans: &'a [&TextSpanOut],
    min_gap: f64,
) -> impl Iterator<Item = (usize, Band)> + 'a {
    let mut reach = spans
        .first()
        .map_or(f64::NEG_INFINITY, |span| span_end(span));
    spans
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(move |(index, span)| {
            let band = Band {
                left: reach,
                right: span.x,
            };
            reach = reach.max(span_end(span));
            (band.width() >= min_gap).then_some((index, band))
        })
}

pub(super) fn is_prose_split(
    spans: &[&TextSpanOut],
    split: usize,
    size: f64,
    offset: bool,
) -> bool {
    let (left, right) = spans.split_at(split);
    if let (Some(before), Some(after)) = (left.last(), right.first()) {
        if one_listing_space(before, after) {
            return false;
        }
    }
    let all_monospace = |side: &[&TextSpanOut]| side.iter().all(|span| span.monospace);
    let fills = |side: &[&TextSpanOut]| {
        let (x0, x1) = side_extent(side);
        word_count(side, size) >= prose_words_for(x1 - x0, size, offset)
    };
    fills(left) && fills(right) && !(all_monospace(left) && all_monospace(right))
}

fn one_listing_space(before: &TextSpanOut, after: &TextSpanOut) -> bool {
    if !before.monospace || !after.monospace || before.family != after.family {
        return false;
    }
    let cells = before.text.chars().count() + after.text.chars().count();
    let ink = (span_end(before) - before.x) + (span_end(after) - after.x);
    let gap = after.x - span_end(before);
    cells > 0 && ink > 0.0 && (gap * cells as f64 / ink).round() <= 1.0
}

pub(super) fn prose_words_for(measure: f64, size: f64, offset: bool) -> usize {
    if !offset {
        return COLUMN_MIN_WORDS;
    }
    ((measure / size / EM_PER_WORD / 2.0) as usize).clamp(NARROW_COLUMN_MIN_WORDS, COLUMN_MIN_WORDS)
}

pub(super) fn grow_column_run(
    lines: &[(f64, Vec<&TextSpanOut>)],
    staggered: &[Option<f64>],
    start: usize,
    mut band: Band,
    size: f64,
    index_only: bool,
    rules: ColumnRules,
) -> Option<ColumnRun> {
    let (mut x_min, mut x_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut parts: Vec<(&[&TextSpanOut], &[&TextSpanOut])> = Vec::new();
    let mut prev_y = lines[start].0;
    let mut end = start;
    let mut offset_rows = 0;
    for (index, (y, spans)) in lines.iter().enumerate().skip(start) {
        if (prev_y - y).abs() > size * COLUMN_MAX_LINE_GAP_EM {
            break;
        }
        if spans.iter().all(|span| span.text.trim().is_empty()) {
            let (x0, x1) = side_extent(spans);
            if x1 <= band.left || x0 >= band.right {
                continue;
            }
            break;
        }
        let (left, right) = spans.split_at(spans.partition_point(|span| span.x < band.center()));
        let narrowed = Band {
            left: left
                .iter()
                .map(|span| span_end(span))
                .fold(band.left, f64::max),
            right: right
                .first()
                .map_or(band.right, |span| span.x.min(band.right)),
        };
        if narrowed.width() < size * rules.min_gutter_em {
            break;
        }
        band = narrowed;
        let (x0, x1) = side_extent(spans);
        x_min = x_min.min(x0);
        x_max = x_max.max(x1);
        parts.push((left, right));
        end = index + 1;
        offset_rows += usize::from(staggered[index].is_some());
        prev_y = *y;
    }

    let both_sides = || {
        parts
            .iter()
            .filter(|(left, right)| !left.is_empty() && !right.is_empty())
    };
    let right_margins: Vec<f64> = both_sides().map(|(_, right)| right[0].x).collect();
    let offset = offset_rows * 2 >= parts.len();
    let left_words = prose_words_for(band.left - x_min, size, offset);
    let right_words = prose_words_for(x_max - band.right, size, offset);
    let prose_lines = both_sides()
        .filter(|(left, right)| {
            word_count(left, size) >= left_words && word_count(right, size) >= right_words
        })
        .count();
    let left_lines: Vec<&[&TextSpanOut]> = parts
        .iter()
        .map(|(left, _)| *left)
        .filter(|left| !left.is_empty())
        .collect();
    let right_lines: Vec<&[&TextSpanOut]> = parts
        .iter()
        .map(|(_, right)| *right)
        .filter(|right| !right.is_empty())
        .collect();
    let width = x_max - x_min;
    let looks_like_columns =
        largest_aligned_group(&right_margins, size * COLUMN_MARGIN_TOLERANCE_EM)
            >= COLUMN_MIN_SPLIT_LINES
            && prose_lines >= COLUMN_MIN_PROSE_LINES
            && prose_lines * 2 >= both_sides().count()
            && width > 0.0
            && (0.3..=0.7).contains(&((band.center() - x_min) / width))
            && band.left - x_min >= width * 0.25
            && x_max - band.right >= width * 0.25
            && reads_as_running_text(&left_lines, band.left, size)
            && reads_as_running_text(&right_lines, x_max, size)
            && (offset || band.width() >= size || {
                let ordinary = both_sides()
                    .filter(|(left, right)| {
                        ordinary_word_gap(left, band.width(), size)
                            && ordinary_word_gap(right, band.width(), size)
                    })
                    .count();
                ordinary * 2 < right_margins.len()
            });
    let notes_in_a_margin =
        sets_notes_in_a_margin(&left_lines, &right_lines, band, x_min, x_max, size);
    let index_columns = width > 0.0
        && band.left - x_min >= width * 0.25
        && x_max - band.right >= width * 0.25
        && reads_as_index(&left_lines, size, rules.inside_index)
        && reads_as_index(&right_lines, size, rules.inside_index);
    let accepted = if index_only {
        index_columns
    } else {
        looks_like_columns || notes_in_a_margin || index_columns
    };
    accepted.then(|| ColumnRun {
        index: index_columns && !looks_like_columns && !notes_in_a_margin,
        start,
        end,
        splits: lines[start..end]
            .iter()
            .map(|(_, spans)| spans.partition_point(|span| span.x < band.center()))
            .collect(),
        gutter: band.center(),
    })
}

pub(super) fn sets_notes_in_a_margin(
    left_lines: &[&[&TextSpanOut]],
    right_lines: &[&[&TextSpanOut]],
    band: Band,
    x_min: f64,
    x_max: f64,
    size: f64,
) -> bool {
    let width = x_max - x_min;
    let (notes, text, notes_right) = if band.left - x_min <= width * MARGIN_MAX_SHARE {
        (left_lines, right_lines, band.left)
    } else if x_max - band.right <= width * MARGIN_MAX_SHARE {
        (right_lines, left_lines, x_max)
    } else {
        return false;
    };
    let note_size = dominant_size(notes);
    let beside_a_listing = mostly_monospace(text) && !mostly_monospace(notes);
    let right_starts: Vec<f64> = right_lines.iter().map(|spans| spans[0].x).collect();
    width > 0.0
        && text.len() >= COLUMN_MIN_SPLIT_LINES
        && note_size > 0.0
        && (beside_a_listing || note_size <= dominant_size(text) * MARGIN_MAX_SIZE_RATIO)
        && largest_aligned_group(&right_starts, size * COLUMN_MARGIN_TOLERANCE_EM)
            >= COLUMN_MIN_SPLIT_LINES
        && reads_as_running_text(notes, notes_right, note_size)
}

fn mostly_monospace(lines: &[&[&TextSpanOut]]) -> bool {
    let (code, all) = lines
        .iter()
        .flat_map(|spans| spans.iter())
        .map(|span| (span.monospace, visible_chars(span)))
        .fold((0, 0), |(code, all), (monospace, chars)| {
            (code + if monospace { chars } else { 0 }, all + chars)
        });
    code * 2 > all
}

pub(super) fn dominant_size(lines: &[&[&TextSpanOut]]) -> f64 {
    let mut sizes: Vec<(f64, usize)> = Vec::new();
    for span in lines.iter().flat_map(|spans| spans.iter()) {
        let chars = visible_chars(span);
        match sizes
            .iter_mut()
            .find(|(size, _)| (*size - span.size).abs() < 0.05)
        {
            Some((_, count)) => *count += chars,
            None => sizes.push((span.size, chars)),
        }
    }
    sizes
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map_or(0.0, |(size, _)| size)
}

fn ordinary_word_gap(spans: &[&TextSpanOut], width: f64, size: f64) -> bool {
    let mut spaces = 0;
    let mut as_wide = 0;
    for (_, gap) in gaps_between_spans(spans, size * 0.2) {
        spaces += 1;
        as_wide += usize::from(gap.width() >= width);
    }
    spaces >= COLUMN_MIN_WORDS - 1 && as_wide * 2 >= spaces
}

pub(super) fn reads_as_running_text(
    lines: &[&[&TextSpanOut]],
    column_right: f64,
    size: f64,
) -> bool {
    let text_of = |spans: &[&TextSpanOut]| -> String {
        spans.iter().map(|span| span.text.as_str()).collect()
    };
    let opens_lowercase = |spans: &[&TextSpanOut]| {
        text_of(spans)
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_some_and(char::is_lowercase)
    };
    let flowing = lines
        .iter()
        .enumerate()
        .filter(|(index, spans)| {
            side_extent(spans).1 >= column_right - size * COLUMN_FILL_TOLERANCE_EM
                || ends_sentence(&text_of(spans))
                || lines
                    .get(index + 1)
                    .is_some_and(|next| opens_lowercase(next))
        })
        .count();
    lines.len() >= COLUMN_MIN_SPLIT_LINES && flowing * 5 >= lines.len() * 3
}

pub(super) fn side_text(spans: &[&TextSpanOut]) -> String {
    let word_gaps = WordGaps::for_spans(dominant_line_style(spans).size, spans);
    let mut text = String::new();
    for (at, span) in spans.iter().enumerate() {
        if at > 0 && word_gaps.separates(span.x - span_end(spans[at - 1]), &text, &span.text) {
            text.push(' ');
        }
        text.push_str(&span.text);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn ends_in_a_page_number(text: &str) -> bool {
    let Some(last) = text.split_whitespace().next_back() else {
        return false;
    };
    let reference = last.trim_end_matches([',', '.', ';']);
    let parts: Vec<&str> = reference.split(['-', '\u{2013}']).collect();
    parts.len() <= 2
        && parts.iter().all(|part| {
            (1..=MAX_PAGE_REFERENCE_DIGITS).contains(&part.len())
                && part.chars().all(|ch| ch.is_ascii_digit())
        })
        && text.chars().any(char::is_alphabetic)
}

pub(super) fn reads_as_index(lines: &[&[&TextSpanOut]], size: f64, inside_index: bool) -> bool {
    if lines.len() < COLUMN_MIN_SPLIT_LINES {
        return false;
    }
    let texts: Vec<String> = lines.iter().map(|spans| side_text(spans)).collect();
    let referenced = texts
        .iter()
        .filter(|text| ends_in_a_page_number(text))
        .count();
    let multi_digit = texts
        .iter()
        .filter(|text| ends_in_a_page_number(text))
        .filter(|text| {
            text.trim_end_matches([',', '.', ';'])
                .rsplit(|ch: char| !ch.is_ascii_digit())
                .next()
                .is_some_and(|digits| digits.len() >= 2)
        })
        .count();
    let after_comma = texts
        .iter()
        .filter(|text| {
            text.rsplit_once(", ")
                .is_some_and(|(_, tail)| tail.starts_with(|ch: char| ch.is_ascii_digit()))
        })
        .count();
    let margin = lines
        .iter()
        .map(|spans| side_extent(spans).0)
        .fold(f64::INFINITY, f64::min);
    let entries: Vec<String> = lines
        .iter()
        .zip(&texts)
        .filter(|(spans, _)| side_extent(spans).0 <= margin + size * INDEX_ENTRY_INDENT_EM)
        .filter_map(|(_, text)| {
            text.split(|ch: char| !ch.is_alphanumeric())
                .find(|word| word.chars().any(char::is_alphabetic))
                .map(str::to_lowercase)
        })
        .collect();
    let pairs = entries.len().saturating_sub(1);
    let ascending = entries.windows(2).filter(|pair| pair[0] <= pair[1]).count();
    let (share, of) = if inside_index {
        INSIDE_INDEX_REFERENCED_SHARE
    } else {
        INDEX_REFERENCED_SHARE
    };
    referenced * of >= lines.len() * share
        && multi_digit * 2 >= referenced
        && after_comma * 3 >= lines.len()
        && pairs >= 2
        && ascending * 10 >= pairs * 7
}

pub(super) fn largest_aligned_group(positions: &[f64], tolerance: f64) -> usize {
    positions
        .iter()
        .map(|anchor| {
            positions
                .iter()
                .filter(|x| (*x - anchor).abs() <= tolerance)
                .count()
        })
        .max()
        .unwrap_or(0)
}

pub(super) fn word_count(spans: &[&TextSpanOut], size: f64) -> usize {
    let mut text = String::new();
    let mut reach: Option<f64> = None;
    for span in spans {
        if reach.is_some_and(|reach| span.x - reach >= size * 0.2) {
            text.push(' ');
        }
        text.push_str(&span.text);
        reach = Some(reach.map_or(span_end(span), |reach| reach.max(span_end(span))));
    }
    text.split_whitespace()
        .filter(|word| word.chars().filter(|ch| ch.is_alphabetic()).count() >= 2)
        .count()
}

pub(super) fn side_extent(spans: &[&TextSpanOut]) -> (f64, f64) {
    spans
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(x0, x1), span| {
            (x0.min(span.x), x1.max(span_end(span)))
        })
}
