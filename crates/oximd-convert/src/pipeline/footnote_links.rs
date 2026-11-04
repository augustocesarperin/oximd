use std::collections::{HashMap, HashSet};

use oximd_core::{BlockKind, StructuredPageRecord, StructuredSpanRecord};

const MARK_MAX_SIZE_RATIO: f64 = 0.8;
const MARK_MIN_RISE_RATIO: f64 = 0.15;
const MARK_MAX_GAP_RATIO: f64 = 0.5;
const WORD_SPLIT_MAX_GAP_RATIO: f64 = 0.1;

struct NoteMark {
    word: String,
    number: String,
    label: String,
    mid_word: bool,
}

#[derive(Default)]
pub(super) struct PageNoteLinks {
    marks: HashMap<usize, Vec<NoteMark>>,
    notes: HashMap<usize, (String, String)>,
}

/// A series of small numbered paragraphs can be a list. Split it as notes only
/// when their labels occur as raised marks in the larger text above.
pub(super) fn separate_cited_notes(page: &mut StructuredPageRecord) {
    let mut groups = Vec::new();
    for (index, block) in page.iter().enumerate() {
        if block.raw_lines.len() < 2
            || block.table_grid.is_some()
            || matches!(
                block.semantic_role.as_deref(),
                Some("code" | "math" | "furniture")
            )
            || note_number(&block.raw_lines[0]).is_none()
        {
            continue;
        }
        let Some((_, top, _, _)) = block.bbox else {
            continue;
        };
        let Some(&size) = block.line_sizes.first() else {
            continue;
        };
        let labels: Vec<_> = block
            .raw_lines
            .iter()
            .enumerate()
            .filter_map(|(at, line)| Some((at, note_number(line)?)))
            .collect();
        if labels.len() < 2 {
            continue;
        }
        let cited: HashSet<_> = page[..index]
            .iter()
            .flat_map(|other| &other.lines)
            .flat_map(|line| line.spans.windows(2))
            .filter(|pair| {
                pair[0].size > size
                    && pair[0].bbox.is_some_and(|b| b.3 < top)
                    && is_raised_mark(&pair[0], &pair[1])
            })
            .map(|pair| pair[1].text.trim())
            .collect();
        if labels.iter().all(|(_, label)| cited.contains(label)) {
            groups.push((
                index,
                labels.into_iter().map(|(at, _)| at).collect::<Vec<_>>(),
            ));
        }
    }
    if groups.is_empty() {
        return;
    }
    for (index, starts) in groups.into_iter().rev() {
        for at in starts.into_iter().skip(1).rev() {
            let mut tail = page[index].split_off_lines(at);
            tail.semantic_role = Some("footnote".into());
            page.insert(index + 1, tail);
        }
        page[index].semantic_role = Some("footnote".into());
    }
    for (index, block) in page.iter_mut().enumerate() {
        block.index = index;
    }
}

pub(super) fn find_note_links(
    pages: &[StructuredPageRecord],
    kinds: &[Vec<BlockKind>],
) -> Vec<PageNoteLinks> {
    let mut used_labels: HashMap<String, usize> = HashMap::new();
    pages
        .iter()
        .zip(kinds)
        .map(|(page, kinds)| link_page(page, kinds, &mut used_labels))
        .collect()
}

fn link_page(
    page: &StructuredPageRecord,
    kinds: &[BlockKind],
    used_labels: &mut HashMap<String, usize>,
) -> PageNoteLinks {
    let notes: HashMap<&str, usize> = page
        .iter()
        .zip(kinds)
        .enumerate()
        .filter(|(_, (_, kind))| **kind == BlockKind::Footnote)
        .filter_map(|(index, (block, _))| note_number(&block.text).map(|number| (number, index)))
        .collect();
    let mut links = PageNoteLinks::default();
    if notes.is_empty() {
        return links;
    }
    for (index, (block, kind)) in page.iter().zip(kinds).enumerate() {
        if !matches!(
            kind,
            BlockKind::Paragraph | BlockKind::List | BlockKind::Caption
        ) {
            continue;
        }
        for line in &block.lines {
            for (at, pair) in line.spans.windows(2).enumerate() {
                let (before, mark) = (&pair[0], &pair[1]);
                let number = mark.text.trim();
                let Some(&note) = notes.get(number) else {
                    continue;
                };
                let Some(word) = attached_word(before) else {
                    continue;
                };
                let mid_word = at > 0 && spans_touch(&line.spans[at - 1], before);
                if links.notes.contains_key(&note) || !is_raised_mark(before, mark) {
                    continue;
                }
                let label = unique_label(number, used_labels);
                links
                    .notes
                    .insert(note, (number.to_string(), label.clone()));
                links.marks.entry(index).or_default().push(NoteMark {
                    word: word.to_string(),
                    number: number.to_string(),
                    label,
                    mid_word,
                });
            }
        }
    }
    links
}

fn note_number(text: &str) -> Option<&str> {
    let mut words = text.split_whitespace();
    let (number, word) = (words.next()?, words.next()?);
    let number = number.strip_suffix('.').unwrap_or(number);
    let numbered = (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    (numbered && word.starts_with(char::is_alphabetic)).then_some(number)
}

fn attached_word(before: &StructuredSpanRecord) -> Option<&str> {
    if before.text.ends_with(char::is_whitespace) {
        return None;
    }
    before
        .text
        .split_whitespace()
        .last()
        .filter(|word| word.chars().last().is_some_and(|ch| !ch.is_ascii_digit()))
}

fn spans_touch(left: &StructuredSpanRecord, right: &StructuredSpanRecord) -> bool {
    let (Some(left_box), Some(right_box)) = (left.bbox, right.bbox) else {
        return false;
    };
    !left.text.ends_with(char::is_whitespace)
        && !right.text.starts_with(char::is_whitespace)
        && (right_box.0 - left_box.2).abs() <= left.size * WORD_SPLIT_MAX_GAP_RATIO
}

pub(super) fn is_raised_label(mark: &StructuredSpanRecord, body: &StructuredSpanRecord) -> bool {
    let (Some(host), Some(raised)) = (body.bbox, mark.bbox) else {
        return false;
    };
    mark.size <= body.size * MARK_MAX_SIZE_RATIO
        && raised.3 <= host.3 - body.size * MARK_MIN_RISE_RATIO
        && (host.0 - raised.2).abs() <= body.size * MARK_MAX_GAP_RATIO
}

pub(super) fn is_raised_mark(before: &StructuredSpanRecord, mark: &StructuredSpanRecord) -> bool {
    let (Some(host), Some(raised)) = (before.bbox, mark.bbox) else {
        return false;
    };
    mark.size <= before.size * MARK_MAX_SIZE_RATIO
        && raised.3 <= host.3 - before.size * MARK_MIN_RISE_RATIO
        && (raised.0 - host.2).abs() <= before.size * MARK_MAX_GAP_RATIO
}

fn unique_label(number: &str, used_labels: &mut HashMap<String, usize>) -> String {
    let uses = used_labels.entry(number.to_string()).or_insert(0);
    *uses += 1;
    match *uses {
        1 => number.to_string(),
        nth => format!("{number}-{nth}"),
    }
}

impl PageNoteLinks {
    pub(super) fn link_marks(
        &self,
        block: usize,
        lines: &mut [String],
        notes: &HashSet<String>,
    ) -> Vec<String> {
        let Some(marks) = self.marks.get(&block) else {
            return Vec::new();
        };
        marks
            .iter()
            .filter(|mark| notes.contains(&mark.label))
            .filter(|mark| {
                let straight = straight_quotes(&mark.word);
                [mark.word.as_str(), straight.as_str()].iter().any(|word| {
                    let anchor = format!("{word}{}", mark.number);
                    let linked = format!("{word}[^{}]", mark.label);
                    lines
                        .iter_mut()
                        .any(|line| replace_anchor(line, &anchor, &linked, mark.mid_word))
                })
            })
            .map(|mark| mark.label.clone())
            .collect()
    }

    pub(super) fn note_label(&self, block: usize) -> Option<(&str, &str)> {
        self.notes
            .get(&block)
            .map(|(number, label)| (number.as_str(), label.as_str()))
    }
}

fn straight_quotes(word: &str) -> String {
    word.chars()
        .map(|ch| match ch {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            other => other,
        })
        .collect()
}

fn replace_anchor(line: &mut String, anchor: &str, linked: &str, mid_word: bool) -> bool {
    let found = line.match_indices(anchor).find(|(start, _)| {
        let end = start + anchor.len();
        let before = line[..*start].chars().next_back();
        let after = line[end..].chars().next();
        (mid_word || !before.is_some_and(char::is_alphanumeric))
            && !after.is_some_and(|ch| ch.is_ascii_digit())
    });
    let Some((start, _)) = found else {
        return false;
    };
    line.replace_range(start..start + anchor.len(), linked);
    true
}

pub(super) fn rewritten_note(lines: &[String], number: &str, label: &str) -> Option<Vec<String>> {
    let text = lines
        .iter()
        .map(|line| line.strip_prefix('>').unwrap_or(line).trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let rest = text.strip_prefix(number)?;
    let body = rest.strip_prefix('.').unwrap_or(rest).strip_prefix(' ')?;
    Some(vec![
        format!("[^{label}]: {}", body.trim_start()),
        String::new(),
    ])
}
