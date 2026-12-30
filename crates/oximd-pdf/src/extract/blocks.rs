use super::*;
use oximd_core::{Bbox, bbox_union};

pub(super) const SMALL_CAPS_MIN_RATIO: f64 = 1.15;
pub(super) const SMALL_CAPS_MIN_LETTERS: usize = 4;
pub(super) const TRACKED_WORD_GAP_EM: f64 = 0.12;
pub(super) const MIN_LETTER_GAPS: usize = 3;
pub(super) const WHOLE_WORD_CHARS: usize = 3;
pub(super) const MIN_CLOSE_WORD_GAPS: usize = 2;
#[derive(Clone)]
pub(super) struct BuiltLine {
    pub(super) record: oximd_core::StructuredLineRecord,
    pub(super) size: f64,
    pub(super) bbox: Bbox,
    pub(super) monospace: bool,
    pub(super) element: Option<TaggedElement>,
}

#[derive(Default)]
pub(super) struct BlockBuilder<'a> {
    pub(super) tags: Option<&'a PageTags>,
    pub(super) link_targets: &'a [&'a str],
    pub(super) blocks: Vec<oximd_core::StructuredBlockRecord>,
    pub(super) lines: Vec<BuiltLine>,
    pub(super) prev_y: Option<f64>,
    pub(super) prev_style: Option<LineStyle>,
    pub(super) page_top: f64,
    pub(super) prose_pitch_em: Option<f64>,
    pub(super) code_pitch_em: Option<f64>,
    pub(super) code_pitch: Option<f64>,
    pub(super) index_entries: bool,
}

fn in_logical_order(
    spans: &[oximd_core::StructuredSpanRecord],
) -> (String, Vec<oximd_core::StructuredSpanRecord>) {
    let visual: Vec<(char, usize)> = spans
        .iter()
        .enumerate()
        .flat_map(|(index, span)| span.text.chars().map(move |ch| (ch, index)))
        .collect();
    let logical = in_reading_order(&visual);
    let text = logical.iter().map(|&(ch, _)| ch).collect();
    let spans = logical
        .chunk_by(|a, b| a.1 == b.1)
        .map(|run| oximd_core::StructuredSpanRecord {
            text: run.iter().map(|&(ch, _)| ch).collect(),
            ..spans[run[0].1].clone()
        })
        .collect();
    (text, spans)
}

pub(super) fn screen_down_bbox(span: &TextSpanOut, page_top: f64) -> Bbox {
    (
        span.x,
        page_top - (span.y + span.size),
        span.end_x,
        page_top - span.y,
    )
}

impl BlockBuilder<'_> {
    pub(super) fn line_element(&self, line_spans: &[&TextSpanOut]) -> Option<TaggedElement> {
        let tags = self.tags?;
        let mut weights: Vec<(TaggedElement, usize)> = Vec::new();
        for span in line_spans {
            let Some(element) = span.mcid.and_then(|mcid| *tags.get(&mcid)?) else {
                continue;
            };
            match weights.iter_mut().find(|(e, _)| *e == element) {
                Some((_, weight)) => *weight += visible_chars(span),
                None => weights.push((element, visible_chars(span))),
            }
        }
        weights
            .into_iter()
            .max_by_key(|(_, weight)| *weight)
            .map(|(element, _)| element)
    }

    pub(super) fn is_at_the_page_top(&self) -> bool {
        let above: usize = self.blocks.iter().map(|block| block.lines.len()).sum();
        above + self.lines.len() <= 2
    }

    pub(super) fn awaits_page_numbers(&self) -> bool {
        self.index_entries
            && self
                .lines
                .last()
                .is_some_and(|line| line.record.text.trim_end().ends_with(','))
    }

    pub(super) fn push_line(&mut self, y: f64, line_spans: &[&TextSpanOut]) {
        if line_spans.iter().all(|span| span.text.trim().is_empty()) {
            if !self.prev_style.is_some_and(|style| style.monospace) {
                self.flush();
            }
            return;
        }
        let code;
        let mut line_spans = line_spans;
        if line_spans.iter().any(|span| span.callout) {
            code = line_spans
                .iter()
                .copied()
                .filter(|span| !span.callout)
                .collect::<Vec<_>>();
            if code.iter().all(|s| s.text.trim().is_empty()) {
                if self.prev_style.is_some_and(|s| s.monospace)
                    && self.prev_y.is_some_and(|previous| {
                        (previous - y).abs() <= line_spans[0].size * MAX_LINE_PITCH_EM
                    })
                {
                    return;
                }
            } else if code.iter().all(|s| s.monospace || s.text.trim().is_empty()) {
                line_spans = &code;
            }
        }
        let style = dominant_line_style(line_spans);
        let element = self.line_element(line_spans);
        let Some((mut record, bbox)) = self.line_record(line_spans, style.size) else {
            return;
        };
        if !self.index_entries
            && let (Some(previous), Some(prev_y)) = (self.lines.last_mut(), self.prev_y)
            && wrapped_links::continues(previous, &record, prev_y - y, self.link_targets)
        {
            let above = &mut previous.record;
            above.text.truncate(above.text.trim_end().len());
            above.text.push_str(record.text.trim_start());
            if let Some(last) = above.spans.last_mut() {
                last.text.truncate(last.text.trim_end().len());
            }
            if let Some(first) = record.spans.first_mut() {
                first
                    .text
                    .drain(..first.text.len() - first.text.trim_start().len());
            }
            above.spans.extend(record.spans);
            previous.bbox = bbox_union(previous.bbox, bbox);
            self.prev_y = Some(y);
            self.prev_style = Some(style);
            return;
        }
        self.break_before(y, line_spans, style, element);
        self.prev_y = Some(y);
        self.prev_style = Some(style);
        self.lines.push(BuiltLine {
            record,
            size: style.size,
            bbox,
            monospace: style.monospace,
            element,
        });
    }

    fn break_before(
        &mut self,
        y: f64,
        line_spans: &[&TextSpanOut],
        style: LineStyle,
        element: Option<TaggedElement>,
    ) {
        let element_changed = self
            .lines
            .last()
            .is_some_and(|line| match (line.element, element) {
                (Some(previous), Some(current)) => {
                    previous != current
                        && !(previous.role == TagRole::TableCell
                            && current.role == TagRole::TableCell)
                }
                _ => false,
            });
        let opens_item = line_spans
            .iter()
            .find(|span| !span.text.trim().is_empty())
            .is_some_and(|span| span.text.trim_start().starts_with(is_bullet_glyph));
        let after_epigraph = match self.lines.as_slice() {
            [.., quote, attribution] => {
                let next_left = line_spans
                    .iter()
                    .map(|span| span.x)
                    .fold(f64::INFINITY, f64::min);
                closes_an_epigraph(quote, attribution, next_left)
            }
            _ => false,
        };
        let finishes_a_word = !style.monospace
            && self
                .lines
                .last()
                .is_some_and(|line| finishes_a_broken_word(line, line_spans));
        let opens_with_a_label = !finishes_a_word
            && label_end(line_spans).is_some()
            && !self
                .lines
                .last()
                .is_some_and(|line| ends_in_an_open_bold_run(&line.record));
        if element_changed || opens_item || after_epigraph || opens_with_a_label {
            self.flush();
        }
        let Some(prev) = self.prev_y else {
            return;
        };
        let gap = (prev - y).abs();
        let run_in_continues = self
            .lines
            .last()
            .is_some_and(|line| continues_run_in(&line.record, line_spans));
        let wraps = wraps_in_plain_text(&self.lines, line_spans);
        let style_changed = !wraps
            && !finishes_a_word
            && self.prev_style.is_some_and(|previous| {
                let both_code = previous.monospace && style.monospace;
                sizes_differ(previous.size, style.size)
                    || (previous.bold != style.bold && !both_code && !run_in_continues)
                    || previous.monospace != style.monospace
                    || previous.small_caps != style.small_caps
            });
        let paragraph_gap = !style.monospace
            && self
                .prose_pitch_em
                .is_some_and(|pitch| gap / style.size > pitch * PARAGRAPH_GAP_RATIO)
            && self
                .lines
                .last()
                .is_some_and(|line| ends_sentence(&line.record.text));
        let same_listing = style.monospace
            && !style_changed
            && self.prev_style.is_some_and(|previous| previous.monospace);
        if same_listing && gap <= style.size * MAX_LINE_PITCH_EM {
            self.code_pitch = Some(gap);
        }
        let paragraph_size = self
            .prev_style
            .filter(|previous| wraps && style.monospace && !previous.monospace)
            .map_or(style.size, |previous| previous.size.max(style.size));
        match self.blank_lines_within_listing(gap, style.size) {
            Some(blank) if same_listing => self.push_blank_lines(blank, style.size),
            _ if gap > paragraph_size * MAX_LINE_PITCH_EM
                || ((style_changed || paragraph_gap) && !self.awaits_page_numbers()) =>
            {
                self.flush()
            }
            _ => {}
        }
    }

    pub(super) fn line_record(
        &self,
        line_spans: &[&TextSpanOut],
        size: f64,
    ) -> Option<(oximd_core::StructuredLineRecord, Bbox)> {
        let word_gaps = WordGaps::for_spans(size, line_spans);
        let mut text = String::new();
        let mut spans: Vec<oximd_core::StructuredSpanRecord> = Vec::new();
        let mut bbox: Option<Bbox> = None;
        let mut last_end: Option<f64> = None;
        for (at, span) in line_spans.iter().enumerate() {
            if let Some(end) = last_end {
                let beside_a_formula = span.tex.is_some() || line_spans[at - 1].tex.is_some();
                let raised_label = spans.len() == 1
                    && line_spans[0].size <= span.size * SCRIPT_MAX_SIZE_RATIO
                    && line_spans[0].y > span.y
                    && text.bytes().all(|ch| ch.is_ascii_digit())
                    && span.text.starts_with(char::is_alphabetic);
                let gap = span.x - end;
                if raised_label
                    || word_gaps.separates(gap, &text, &span.text)
                    || beside_a_formula && word_gaps.parts_a_formula(gap, &text, &span.text)
                {
                    text.push(' ');
                    if let Some(previous) = spans.last_mut() {
                        previous.text.push(' ');
                    }
                }
            }
            text.push_str(&span.text);
            last_end = Some(span_end(span));
            let span_bbox = screen_down_bbox(span, self.page_top);
            bbox = Some(bbox.map_or(span_bbox, |line| bbox_union(line, span_bbox)));
            spans.push(oximd_core::StructuredSpanRecord {
                text: span.text.clone(),
                size: span.size,
                bold: span.bold,
                italic: span.italic,
                is_monospace: span.monospace,
                is_math: span.math,
                bbox: Some(span_bbox),
                tex: span.tex.clone(),
            });
        }
        let bbox = bbox?;
        if text.contains('⁄') {
            for (span, source) in spans.iter_mut().zip(line_spans) {
                span.is_math = source.tex.is_some() || fractions::math_token(source);
            }
        }
        if reads_right_to_left(&text) {
            (text, spans) = in_logical_order(&spans);
        }
        if text.contains(KASHIDA) {
            text.retain(|ch| ch != KASHIDA);
            for span in &mut spans {
                span.text.retain(|ch| ch != KASHIDA);
            }
            spans.retain(|span| !span.text.is_empty());
        }
        let record = oximd_core::StructuredLineRecord {
            text,
            spans,
            ..Default::default()
        };
        Some((record, bbox))
    }

    pub(super) fn blank_lines_within_listing(&self, gap: f64, size: f64) -> Option<usize> {
        if gap <= size * MAX_LINE_PITCH_EM {
            return None;
        }
        let usual_em = self.code_pitch_em.unwrap_or(DEFAULT_CODE_PITCH_EM);
        let pitch = self.code_pitch.unwrap_or(size * usual_em);
        let steps = (gap / pitch).round();
        let whole = (gap - steps * pitch).abs() <= pitch * LISTING_PITCH_TOLERANCE;
        let blank = (steps as usize).checked_sub(1)?;
        let fewest = usize::from(self.code_pitch_em.is_none());
        (whole && (fewest..=MAX_LISTING_BLANK_LINES).contains(&blank)).then_some(blank)
    }

    pub(super) fn push_blank_lines(&mut self, count: usize, size: f64) {
        let Some(last) = self.lines.last() else {
            return;
        };
        let (x, _, _, bottom) = last.bbox;
        let element = last.element;
        let blank = BuiltLine {
            record: Default::default(),
            size,
            bbox: (x, bottom, x, bottom),
            monospace: true,
            element,
        };
        self.lines.extend(std::iter::repeat_n(blank, count));
    }

    pub(super) fn flush(&mut self) {
        let starts = if self.index_entries {
            Vec::new()
        } else {
            paragraph_starts(&self.lines)
        };
        let line_count = self.lines.len();
        let mut lines = std::mem::take(&mut self.lines).into_iter();
        let mut taken = 0;
        for end in starts.into_iter().chain(std::iter::once(line_count)) {
            let paragraph: Vec<BuiltLine> = lines.by_ref().take(end - taken).collect();
            taken = end;
            self.push_block(paragraph);
        }
        self.prev_y = None;
        self.prev_style = None;
        self.code_pitch = None;
    }

    pub(super) fn push_block(&mut self, lines: Vec<BuiltLine>) {
        let Some(bbox) = lines.iter().map(|line| line.bbox).reduce(bbox_union) else {
            return;
        };
        let raw_lines: Vec<String> = lines.iter().map(|line| line.record.text.clone()).collect();
        let role = lines
            .first()
            .and_then(|line| line.element)
            .filter(|element| lines.iter().all(|line| line.element == Some(*element)))
            .map(|element| element.role.into());
        let block = oximd_core::StructuredBlockRecord {
            text: raw_lines.join("\n"),
            line_sizes: lines.iter().map(|line| line.size).collect(),
            raw_lines,
            lines: lines.into_iter().map(|line| line.record).collect(),
            bbox: Some(bbox),
            role,
            ..Default::default()
        };
        self.blocks.push(block);
    }

    pub(super) fn finish(mut self) -> Vec<oximd_core::StructuredBlockRecord> {
        self.flush();
        number_blocks(&mut self.blocks);
        self.blocks
    }
}

pub(super) const KASHIDA: char = '\u{0640}';
const MAX_LINE_PITCH_EM: f64 = 1.8;
pub(super) const PARAGRAPH_GAP_RATIO: f64 = 1.25;
pub(super) const DEFAULT_CODE_PITCH_EM: f64 = 1.2;
pub(super) const LISTING_PITCH_TOLERANCE: f64 = 0.3;
pub(super) const MAX_LISTING_BLANK_LINES: usize = 2;
pub(super) const MIN_PITCH_SAMPLES: usize = 4;

pub(super) fn typical_prose_pitch_em(regions: &[Region]) -> Option<f64> {
    let mut pitches: Vec<f64> = regions
        .iter()
        .flat_map(|region| region.rows.windows(2))
        .filter_map(|pair| {
            let (above_y, above) = &pair[0];
            let (y, spans) = &pair[1];
            let above = dominant_line_style(above);
            let line = dominant_line_style(spans);
            let same_size = (above.size - line.size).abs() <= line.size * 0.15;
            let pitch = (above_y - y).abs() / line.size.max(1.0);
            let prose = !above.monospace && !line.monospace;
            (prose && same_size && (0.8..=3.0).contains(&pitch)).then_some(pitch)
        })
        .collect();
    if pitches.len() < MIN_PITCH_SAMPLES {
        return None;
    }
    let middle = pitches.len() / 2;
    let (_, median, _) = pitches.select_nth_unstable_by(middle, |a, b| compare_f64_asc(*a, *b));
    Some(*median)
}

pub(super) fn continues_run_in(
    previous: &oximd_core::StructuredLineRecord,
    line: &[&TextSpanOut],
) -> bool {
    let opens_with_a_word = |text: &str| {
        text.split_whitespace().next().is_some_and(|word| {
            word.starts_with(char::is_lowercase)
                && word.chars().filter(|ch| ch.is_alphabetic()).count() >= 2
                && !word.ends_with(['.', ')', ':'])
        })
    };
    let head = line.iter().find(|span| !span.text.trim().is_empty());
    ends_in_an_open_bold_run(previous)
        && head.is_some_and(|head| head.bold && opens_with_a_word(&head.text))
}

fn ends_in_an_open_bold_run(line: &oximd_core::StructuredLineRecord) -> bool {
    line.spans
        .iter()
        .rev()
        .find(|span| !span.text.trim().is_empty())
        .is_some_and(|tail| tail.bold)
        && !ends_sentence(&line.text)
        && line.text.split_whitespace().count() >= RUN_IN_MIN_WORDS
}

fn finishes_a_broken_word(above: &BuiltLine, line: &[&TextSpanOut]) -> bool {
    let broken = above
        .record
        .text
        .trim_end()
        .strip_suffix(['-', '\u{2010}', '\u{00AD}'])
        .and_then(|rest| rest.chars().next_back())
        .is_some_and(char::is_lowercase);
    let left = line
        .iter()
        .filter(|span| !span.text.trim().is_empty())
        .map(|span| span.x)
        .fold(f64::INFINITY, f64::min);
    let under = left <= above.bbox.0 + above.size
        && left >= above.bbox.0 - FIRST_LINE_INDENT_EM * above.size;
    broken
        && under
        && line
            .iter()
            .flat_map(|span| span.text.chars())
            .find(|ch| !ch.is_whitespace())
            .is_some_and(char::is_lowercase)
}

const FIRST_LINE_INDENT_EM: f64 = 3.0;

fn label_end(spans: &[&TextSpanOut]) -> Option<usize> {
    let opening = spans
        .iter()
        .position(|span| span.text.chars().any(char::is_alphabetic))?;
    let end = opening
        + spans[opening..]
            .iter()
            .take_while(|span| span.bold || visible_chars(span) == 0)
            .count();
    let closes_a_label = spans[opening..end]
        .iter()
        .rev()
        .find(|span| visible_chars(span) > 0)
        .is_some_and(|span| span.text.trim_end().ends_with(['.', ':']));
    let text_follows = spans[end..].iter().any(|span| visible_chars(span) > 0);
    (closes_a_label && text_follows).then_some(end)
}

pub(super) const RUN_IN_MIN_WORDS: usize = 4;

fn wraps_in_plain_text(above: &[BuiltLine], line: &[&TextSpanOut]) -> bool {
    let visible = |text: &str| !text.trim().is_empty();
    let letters = |text: &str| text.chars().filter(|ch| ch.is_alphabetic()).count();
    let Some(previous) = above.last() else {
        return false;
    };
    let spans = &previous.record.spans;
    let tail = spans.iter().rev().find(|span| visible(&span.text));
    let head = line.iter().find(|span| visible(&span.text));
    let last = line.iter().rev().find(|span| visible(&span.text));
    let (Some(tail), Some(head), Some(last)) = (tail, head, last) else {
        return false;
    };
    let plain_above: usize = spans
        .iter()
        .filter(|span| !span.bold && !span.is_monospace)
        .map(|span| letters(&span.text))
        .sum();
    let plain_here: usize = line
        .iter()
        .filter(|span| !span.bold && !span.monospace)
        .map(|span| letters(&span.text))
        .sum();
    let size_above = spans
        .iter()
        .rev()
        .find(|span| visible(&span.text) && !span.bold && !span.is_monospace)
        .map(|span| span.size);
    let size_here = line
        .iter()
        .find(|span| visible(&span.text) && !span.bold && !span.monospace)
        .map(|span| span.size);
    let same_size = size_above
        .zip(size_here)
        .is_none_or(|(above, here)| !sizes_differ(above, here));
    let set_above_in = |size: f64| {
        spans
            .iter()
            .any(|span| visible(&span.text) && !sizes_differ(span.size, size))
    };
    let goes_on_in_smaller_type = size_above
        .zip(size_here)
        .is_some_and(|(size_above, here)| here < size_above && !set_above_in(here))
        && above.len() >= 2
        && head.text.trim_start().starts_with(char::is_lowercase);
    let closes_in_plain_text =
        !last.bold && !last.monospace && last.text.trim_end().ends_with(['.', ',', ':', ';', ')']);
    let column_right = above
        .iter()
        .map(|line| line.bbox.2)
        .chain(line.iter().map(|span| span_end(span)))
        .fold(f64::NEG_INFINITY, f64::max);
    let no_room_for_the_next_word =
        previous.bbox.2 + head.size * WORD_GAP_EM + first_word_width(line) >= column_right;
    plain_above >= PLAIN_TEXT_MIN_LETTERS
        && (plain_here >= PLAIN_TEXT_MIN_LETTERS || closes_in_plain_text)
        && (same_size || goes_on_in_smaller_type)
        && (tail.bold || !head.bold)
        && no_room_for_the_next_word
        && !ends_sentence(&previous.record.text)
}

pub(super) fn first_word_width(line: &[&TextSpanOut]) -> f64 {
    let mut word: Option<(f64, f64)> = None;
    for span in line.iter().skip_while(|span| span.text.trim().is_empty()) {
        if word.is_some_and(|(_, end)| span.ink_x - end >= span.size * WORD_GAP_EM) {
            break;
        }
        let (start, _) = *word.get_or_insert((span.ink_x, span.ink_x));
        let text = span.text.trim_end();
        let written = text
            .trim_start()
            .chars()
            .take_while(|ch| !ch.is_whitespace());
        let share = written.count() as f64 / text.trim_start().chars().count().max(1) as f64;
        word = Some((start, span.ink_x + (ink_end(span) - span.ink_x) * share));
        if share < 1.0 || span.text.ends_with(char::is_whitespace) {
            break;
        }
    }
    word.map_or(0.0, |(start, end)| end - start)
}

const PLAIN_TEXT_MIN_LETTERS: usize = 2;
const SIZE_CHANGE_SHARE: f64 = 0.15;

pub(super) fn sizes_differ(a: f64, b: f64) -> bool {
    (a - b).abs() > a.min(b) * SIZE_CHANGE_SHARE
}

fn closes_an_epigraph(quote: &BuiltLine, attribution: &BuiltLine, next_left: f64) -> bool {
    let opens_with_a_name = attribution
        .record
        .text
        .trim_start()
        .strip_prefix(['\u{2014}', '\u{2015}'])
        .is_some_and(|name| name.trim_start().starts_with(char::is_uppercase));
    let quote_is_italic = quote
        .record
        .spans
        .iter()
        .filter(|span| !span.text.trim().is_empty())
        .all(|span| span.italic);
    opens_with_a_name
        && quote_is_italic
        && attribution.bbox.0 - next_left > attribution.size * ATTRIBUTION_INDENT_EM
}

const ATTRIBUTION_INDENT_EM: f64 = 4.0;

pub(super) fn ends_sentence(text: &str) -> bool {
    trim_closing_marks(text).ends_with(['.', '!', '?', ':'])
}

pub(super) const PARAGRAPH_INDENT_MIN_EM: f64 = 0.8;
pub(super) const PARAGRAPH_INDENT_MAX_EM: f64 = 4.0;
pub(super) const MARGIN_TOLERANCE_EM: f64 = 0.3;
pub(super) const PARAGRAPH_END_SHORT_EM: f64 = 1.0;

pub(super) fn paragraph_starts(lines: &[BuiltLine]) -> Vec<usize> {
    if lines.len() < 2 || lines.iter().all(|line| line.monospace) {
        return Vec::new();
    }
    let left = lines
        .iter()
        .map(|line| line.bbox.0)
        .fold(f64::INFINITY, f64::min);
    let right = lines
        .iter()
        .map(|line| line.bbox.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let indent = |line: &BuiltLine| (line.bbox.0 - left) / line.size.max(1.0);
    let at_margin = |line: &BuiltLine| indent(line) < MARGIN_TOLERANCE_EM;
    let ends_a_paragraph = |line: &BuiltLine| {
        right - line.bbox.2 >= line.size * PARAGRAPH_END_SHORT_EM
            && ends_sentence(&line.record.text)
    };
    let lines_at_margin = lines.iter().filter(|line| at_margin(line)).count();
    (1..lines.len())
        .filter(|&index| {
            let line = &lines[index];
            let previous = &lines[index - 1];
            let next_returns = lines.get(index + 1).map_or(lines_at_margin >= 2, at_margin);
            (PARAGRAPH_INDENT_MIN_EM..=PARAGRAPH_INDENT_MAX_EM).contains(&indent(line))
                && (at_margin(previous) && next_returns || ends_a_paragraph(previous))
                && !opens_like_a_list_item(&previous.record.text)
        })
        .collect()
}

pub(super) fn opens_like_a_list_item(text: &str) -> bool {
    let text = text.trim_start();
    if text.starts_with(|ch| is_bullet_glyph(ch) || matches!(ch, '\u{2013}' | '-' | '*')) {
        return true;
    }
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits) && text[digits..].starts_with(['.', ')'])
}

fn draws_word_by_word<'a>(pieces: impl IntoIterator<Item = &'a str>, gaps: &[f64]) -> bool {
    let (mut words, mut chars) = (0, 0);
    let mut has_letters = false;
    for (at, piece) in pieces.into_iter().enumerate() {
        if piece.contains(char::is_whitespace) {
            return false;
        }
        if piece.is_empty() {
            continue;
        }
        if at == 0 || gaps.get(at - 1).is_none_or(|gap| *gap > 0.0) {
            words += 1;
        }
        has_letters |= piece.chars().any(char::is_alphabetic);
        chars += piece.chars().filter(|ch| ch.is_alphanumeric()).count();
    }
    has_letters && chars >= words * WHOLE_WORD_CHARS
}

const JUSTIFIED_GAP_ROUNDING_EM: f64 = 0.0015;

fn close_word_gap(size: f64, gaps: &[f64], typeset: bool) -> Option<f64> {
    let ordinary = size * WORD_GAP_EM;
    let tolerance = size * JUSTIFIED_GAP_ROUNDING_EM;
    let (mut total, mut close, mut near) = (0, 0, 0);
    for &gap in gaps {
        if gap >= size * TRACKED_WORD_GAP_EM {
            total += 1;
            close += usize::from(gap < ordinary);
            near += usize::from((gap - ordinary).abs() <= tolerance);
        }
    }
    if total >= MIN_CLOSE_WORD_GAPS && close * 2 > total {
        Some(size * TRACKED_WORD_GAP_EM)
    } else if typeset && near >= MIN_CLOSE_WORD_GAPS {
        Some(ordinary - tolerance)
    } else {
        None
    }
}

pub(crate) struct WordGaps {
    size: f64,
    threshold: f64,
    letter_gap: f64,
}

impl WordGaps {
    pub(super) fn for_spans(size: f64, spans: &[&TextSpanOut]) -> Self {
        Self::new(
            size,
            spans.iter().map(|span| match span.tex {
                Some(_) => "",
                None => span.text.as_str(),
            }),
            spans.windows(2).map(|pair| pair[1].x - span_end(pair[0])),
            spans.iter().all(|s| !s.invisible),
        )
    }

    pub(crate) fn new<'a>(
        size: f64,
        pieces: impl IntoIterator<Item = &'a str>,
        gaps: impl IntoIterator<Item = f64>,
        typeset: bool,
    ) -> Self {
        let gaps: Vec<f64> = gaps.into_iter().collect();
        let mut tight: Vec<f64> = gaps
            .iter()
            .copied()
            .filter(|gap| gap.abs() < size * MIN_WORD_GAP_EM)
            .collect();
        let ordinary = size * WORD_GAP_EM;
        let (threshold, letter_gap) = if tight.len() >= MIN_LETTER_GAPS {
            let mid = tight.len() / 2;
            let (_, gap, _) = tight.select_nth_unstable_by(mid, f64::total_cmp);
            (size * TRACKED_WORD_GAP_EM, *gap)
        } else {
            let gap = close_word_gap(size, &gaps, typeset)
                .filter(|_| draws_word_by_word(pieces, &gaps))
                .unwrap_or(ordinary);
            (gap, 0.)
        };
        Self {
            size,
            threshold,
            letter_gap,
        }
    }

    fn parts_a_formula(&self, gap: f64, left: &str, right: &str) -> bool {
        let joins = |ch: char| ch.is_whitespace() || "-/\u{2013}\u{2014}".contains(ch);
        let opens = |ch: char| joins(ch) || "([{\u{201C}\u{2018}".contains(ch);
        let closes = |ch: char| joins(ch) || ")]},.;:!?\u{201D}\u{2019}'\"".contains(ch);
        gap >= self.size * FORMULA_WORD_GAP_EM
            && !left.ends_with(opens)
            && !right.starts_with(closes)
    }

    pub(crate) fn separates(&self, gap: f64, left: &str, right: &str) -> bool {
        if left.ends_with(' ') || right.starts_with(' ') {
            return false;
        }
        let beside_a_hyphen = left.ends_with('-') || right.starts_with('-');
        gap >= self.size * WORD_GAP_EM
            || !beside_a_hyphen
                && gap > self.size * MIN_WORD_GAP_EM
                && gap - self.letter_gap >= self.threshold
    }
}

const FORMULA_WORD_GAP_EM: f64 = 0.1;
const SAME_SIZE_TOLERANCE: f64 = 0.05;

#[derive(Clone, Copy)]
pub(super) struct LineStyle {
    pub(super) size: f64,
    pub(super) bold: bool,
    pub(super) monospace: bool,
    pub(super) small_caps: bool,
}

pub(super) fn dominant_line_style(spans: &[&TextSpanOut]) -> LineStyle {
    let text = label_end(spans).map_or(spans, |end| &spans[end..]);
    let mut styles: Vec<(&TextSpanOut, usize)> = Vec::new();
    for &span in text {
        let letters = visible_chars(span);
        let same_style = |(first, _): &&mut (&TextSpanOut, usize)| {
            first.bold == span.bold
                && first.monospace == span.monospace
                && (first.size - span.size).abs() <= span.size * SAME_SIZE_TOLERANCE
        };
        match styles.iter_mut().find(same_style) {
            Some((_, total)) => *total += letters,
            None => styles.push((span, letters)),
        }
    }
    let Some((main, _)) = styles.into_iter().max_by_key(|&(_, letters)| letters) else {
        return LineStyle {
            size: 12.0,
            bold: false,
            monospace: false,
            small_caps: false,
        };
    };
    let full = spans
        .iter()
        .filter(|span| visible_chars(span) > 0)
        .map(|span| span.size)
        .fold(main.size, f64::max);
    let letters: Vec<char> = spans
        .iter()
        .flat_map(|span| span.text.chars())
        .filter(|ch| ch.is_alphabetic())
        .collect();
    LineStyle {
        size: main.size,
        bold: main.bold,
        monospace: main.monospace,
        small_caps: full > main.size * SMALL_CAPS_MIN_RATIO
            && letters.len() >= SMALL_CAPS_MIN_LETTERS
            && letters.iter().all(|ch| ch.is_uppercase()),
    }
}
