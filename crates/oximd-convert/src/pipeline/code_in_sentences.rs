//! Tells the code that a sentence runs onto from a listing set under the paragraph.
//!
//! Both may be lines set wholly in the code font. Their place tells them apart: the rest of a
//! sentence stands where the next line of its paragraph would, because its first word had no room
//! on the line above.

use std::ops::RangeInclusive;

use oximd_core::{
    Bbox, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, bbox_union, median,
    starts_with_list_marker, trim_closing_marks,
};

use super::{AdjacentFragmentMergeKind, table_processing::merge_adjacent_plain_blocks};

const NEXT_LINE_STEP: RangeInclusive<f64> = 0.94..=1.12;
const PROSE_STEP_EM: RangeInclusive<f64> = 0.8..=3.0;
const MIN_STEP_SAMPLES: usize = 4;
const SIZE_TOLERANCE: f64 = 0.1;
const MARGIN_TOLERANCE_EM: f64 = 0.5;
const FIRST_LINE_INDENT_EM: f64 = 3.0;
const HANGING_INDENT_EM: f64 = 2.5;
const WORD_SPACE_EM: f64 = 0.3;
const CODE_LINE_MIN_SHARE: f64 = 0.9;
const COLUMN_GAP: &str = "   ";
const SENTENCE_MIN_WORDS: usize = 3;
const DRAWN_RULE_MIN_SIGNS: usize = 5;

#[derive(Default)]
struct Face {
    chars: usize,
    letters: usize,
    words: usize,
    size: f64,
}

struct Ink<'a> {
    text: &'a str,
    bbox: Bbox,
    baseline: f64,
    first_word_width: f64,
    code: Face,
    prose: Face,
    ends_in_code: bool,
}

impl<'a> Ink<'a> {
    fn of(line: &'a StructuredLineRecord) -> Option<Self> {
        let mut ink: Option<Self> = None;
        let mut longest = 0;
        for span in line
            .spans
            .iter()
            .filter(|span| !span.text.trim().is_empty())
        {
            let bbox = span.bbox?;
            let ink = ink.get_or_insert(Self {
                text: line.text.trim(),
                bbox,
                baseline: bbox.3,
                first_word_width: first_word_width(line)?,
                code: Face::default(),
                prose: Face::default(),
                ends_in_code: false,
            });
            let chars = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
            if chars > longest {
                (longest, ink.baseline) = (chars, bbox.3);
            }
            ink.bbox = bbox_union(ink.bbox, bbox);
            ink.ends_in_code = span.is_monospace;
            let face = if span.is_monospace {
                &mut ink.code
            } else {
                &mut ink.prose
            };
            face.chars += chars;
            face.letters += span.text.chars().filter(|ch| ch.is_alphabetic()).count();
            face.words += (span.text.split_whitespace())
                .filter(|word| word.contains(char::is_alphabetic))
                .count();
            face.size = face.size.max(span.size);
        }
        ink
    }

    fn is_code(&self) -> bool {
        let chars = self.code.chars + self.prose.chars;
        self.code.chars as f64 >= chars as f64 * CODE_LINE_MIN_SHARE
    }

    fn size(&self) -> f64 {
        if self.code.chars > self.prose.chars {
            self.code.size
        } else {
            self.prose.size
        }
    }
}

fn first_word_width(line: &StructuredLineRecord) -> Option<f64> {
    let mut start = None;
    let mut end = 0.0;
    for span in line
        .spans
        .iter()
        .skip_while(|span| span.text.trim().is_empty())
    {
        let text = span.text.trim_start();
        if start.is_some() && text.len() < span.text.len() {
            break;
        }
        let (left, _, right, _) = span.bbox?;
        let word = text.split_whitespace().next()?;
        let share = word.chars().count() as f64 / text.trim_end().chars().count() as f64;
        end = left + (right - left) * share;
        start.get_or_insert(left);
        if word.len() < text.len() {
            break;
        }
    }
    start.map(|start| end - start)
}

fn close_to(size: f64, other: f64) -> bool {
    (size - other).abs() <= other * SIZE_TOLERANCE
}

fn is_pushed_down(upper: &Ink, lower: &Ink, right_edge: f64) -> bool {
    let breaks_a_word = upper.text.ends_with('-') && lower.text.starts_with(char::is_lowercase);
    let space = upper.size() * WORD_SPACE_EM;
    breaks_a_word || upper.bbox.2 + space + lower.first_word_width >= right_edge
}

fn closes_a_sentence(line: &Ink) -> bool {
    !line.ends_in_code && trim_closing_marks(line.text).ends_with(['.', '!', '?', ':'])
}

pub(super) fn holds_a_drawn_rule(text: &str) -> bool {
    let signs: Vec<char> = text.chars().collect();
    signs.chunk_by(|sign, next| sign == next).any(|run| {
        run.len() >= DRAWN_RULE_MIN_SIGNS && !run[0].is_alphanumeric() && !run[0].is_whitespace()
    })
}

fn leaves_a_sentence_open(paragraph: &[Ink]) -> bool {
    let sum = |count: fn(&Ink) -> usize| paragraph.iter().map(count).sum::<usize>();
    sum(|ink| ink.prose.letters) > sum(|ink| ink.code.letters)
        && sum(|ink| ink.prose.words) >= SENTENCE_MIN_WORDS
        && paragraph.last().is_some_and(|last| {
            !closes_a_sentence(last)
                && !last.text.contains(COLUMN_GAP)
                && !holds_a_drawn_rule(last.text)
        })
}

fn stands_at_the_margin(paragraph: &[Ink], line: &Ink) -> bool {
    let left = |lines: &[Ink]| lines.iter().map(|ink| ink.bbox.0).reduce(f64::min);
    let indent_from = |margin: f64| (line.bbox.0 - margin) / line.size();
    match paragraph {
        [] => false,
        [first] => {
            let hanging = if starts_with_list_marker(first.text) {
                HANGING_INDENT_EM
            } else {
                MARGIN_TOLERANCE_EM
            };
            (-FIRST_LINE_INDENT_EM..=hanging).contains(&indent_from(first.bbox.0))
        }
        [_, rest @ ..] => {
            left(rest).is_some_and(|margin| indent_from(margin).abs() <= MARGIN_TOLERANCE_EM)
        }
    }
}

fn has_a_size_of(paragraph: &[Ink], line: &Ink) -> bool {
    paragraph
        .iter()
        .any(|ink| close_to(line.code.size, ink.code.size))
        || paragraph.last().is_some_and(|last| {
            close_to(line.prose.size, last.prose.size) || close_to(line.code.size, last.prose.size)
        })
}

pub(super) struct ProseLayout {
    step_em: Option<f64>,
    lines: Vec<(Bbox, f64)>,
}

impl ProseLayout {
    pub(super) fn of(page: &StructuredPageRecord) -> Self {
        let mut steps = Vec::new();
        let mut lines = Vec::new();
        for block in page.iter().filter(|block| block.table_grid.is_none()) {
            let mut above: Option<Ink> = None;
            for line in &block.lines {
                let ink = Ink::of(line).filter(|ink| ink.prose.chars > ink.code.chars);
                if let (Some(above), Some(ink)) = (&above, &ink) {
                    if close_to(above.prose.size, ink.prose.size) {
                        steps.push((ink.baseline - above.baseline) / ink.prose.size);
                    }
                }
                lines.extend(ink.as_ref().map(|ink| (ink.bbox, ink.prose.size)));
                above = ink;
            }
        }
        steps.retain(|step| PROSE_STEP_EM.contains(step));
        Self {
            step_em: (steps.len() >= MIN_STEP_SAMPLES)
                .then(|| median(steps))
                .flatten(),
            lines,
        }
    }

    fn right_edge(&self, line: &Ink) -> f64 {
        let column = || {
            self.lines
                .iter()
                .filter(|((left, _, right, _), _)| *left < line.bbox.2 && *right > line.bbox.0)
        };
        let of_its_size = column()
            .filter(|(_, size)| close_to(*size, line.prose.size))
            .map(|((_, _, right, _), _)| *right)
            .fold(line.bbox.2, f64::max);
        let mut edges: Vec<f64> = column().map(|((_, _, right, _), _)| *right).collect();
        edges.sort_by(|a, b| b.total_cmp(a));
        let quarter = edges.get(edges.len() / 4).copied();
        quarter.map_or(of_its_size, |edge| edge.max(of_its_size))
    }

    pub(super) fn runs_on_over(&self, lines: &[StructuredLineRecord]) -> bool {
        let lines: Vec<Ink> = lines.iter().filter_map(Ink::of).collect();
        let Some(right_edge) = lines.first().map(|first| self.right_edge(first)) else {
            return false;
        };
        lines.len() > 1
            && lines.windows(2).all(|pair| {
                closes_a_sentence(&pair[0]) || is_pushed_down(&pair[0], &pair[1], right_edge)
            })
    }

    pub(super) fn lines_of_the_sentence(
        &self,
        paragraph: &[&StructuredLineRecord],
        code: &[&StructuredLineRecord],
    ) -> usize {
        let paragraph: Vec<Ink> = paragraph.iter().filter_map(|line| Ink::of(line)).collect();
        let code: Vec<Ink> = code.iter().map_while(|line| Ink::of(line)).collect();
        let (Some(last), Some(first)) = (paragraph.last(), code.first()) else {
            return 0;
        };
        let steps = paragraph
            .windows(2)
            .map(|pair| pair[1].baseline - pair[0].baseline);
        let step = median(steps).or(self.step_em.map(|step| step * last.prose.size));
        let follows = |upper: &Ink, lower: &Ink| {
            step.is_some_and(|step| {
                NEXT_LINE_STEP.contains(&((lower.baseline - upper.baseline) / step))
            })
        };
        let together = 1 + code
            .windows(2)
            .take_while(|pair| follows(&pair[0], &pair[1]))
            .count();
        let right_edge = self.right_edge(last);
        let goes_on = |upper: &Ink, line: &Ink| {
            follows(upper, line)
                && (line.bbox.0 - first.bbox.0).abs() <= line.size() * MARGIN_TOLERANCE_EM
                && is_pushed_down(upper, line, right_edge)
        };
        let runs_on = leaves_a_sentence_open(&paragraph)
            && stands_at_the_margin(&paragraph, first)
            && has_a_size_of(&paragraph, first)
            && std::iter::once(last)
                .chain(&code)
                .zip(&code[..together])
                .all(|(upper, line)| goes_on(upper, line));
        if runs_on { together } else { 0 }
    }

    pub(super) fn join_sentences(&self, page: StructuredPageRecord) -> StructuredPageRecord {
        let mut joined: StructuredPageRecord = Vec::with_capacity(page.len());
        for block in page {
            match joined
                .last_mut()
                .filter(|above| self.goes_on_in(above, &block))
            {
                Some(above) => {
                    *above = merge_adjacent_plain_blocks(
                        above,
                        &block,
                        AdjacentFragmentMergeKind::Continuation,
                    );
                }
                None => joined.push(block),
            }
        }
        joined
    }

    fn goes_on_in(&self, above: &StructuredBlockRecord, block: &StructuredBlockRecord) -> bool {
        let running_text = |block: &StructuredBlockRecord| {
            block.table_grid.is_none()
                && matches!(block.semantic_role.as_deref(), None | Some("paragraph"))
        };
        running_text(above) && running_text(block) && {
            let paragraph: Vec<_> = above.lines.iter().collect();
            let code: Vec<_> = (block.lines.iter())
                .take_while(|line| Ink::of(line).is_some_and(|ink| ink.is_code()))
                .collect();
            self.lines_of_the_sentence(&paragraph, &code) > 0
        }
    }
}
