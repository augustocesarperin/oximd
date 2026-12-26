use std::collections::{HashMap, HashSet};
use std::ops::Range;

use oximd_core::{
    BlockKind, BlockRole, StructuredBlockRecord, StructuredPageRecord, StructuredSpanRecord,
    number_blocks,
};

const MARK_MAX_SIZE_RATIO: f64 = 0.8;
const MARK_MIN_RISE_RATIO: f64 = 0.15;
const MARK_MAX_GAP_RATIO: f64 = 0.5;
const LEAD_CHARS: usize = 12;
const SURE_LEAD_CHARS: usize = 6;
const WORD_SIGNS: &str = ".,;:!?()]}>'\"’”»…%*";
const CALLER_MIN_SIZE_RATIO: f64 = 0.95;
const SAME_EDGE_MAX_RATIO: f64 = 0.5;

struct NoteMark {
    lead: Vec<char>,
    number: String,
    label: String,
}

struct Call<'a> {
    block: usize,
    lead: Vec<char>,
    number: &'a str,
    may_be_a_power: bool,
}

#[derive(Default)]
pub(super) struct PageNoteLinks {
    marks: HashMap<usize, Vec<NoteMark>>,
    notes: HashMap<usize, (String, String)>,
}

fn raised_citations_above<'a>(
    blocks: impl IntoIterator<Item = &'a StructuredBlockRecord>,
    top: f64,
    size: f64,
) -> impl Iterator<Item = &'a StructuredSpanRecord> {
    blocks
        .into_iter()
        .flat_map(|other| &other.lines)
        .flat_map(|line| line.spans.windows(2))
        .filter(move |pair| {
            pair[0].size > size
                && pair[0].bbox.is_some_and(|b| b.3 < top)
                && is_raised_mark(&pair[0], &pair[1])
        })
        .map(|pair| &pair[1])
}

pub(super) fn is_called_from_above(
    above: &[StructuredBlockRecord],
    note: &StructuredBlockRecord,
) -> bool {
    let (Some(number), Some((left, top, _, _)), Some(&size)) =
        (note_number(&note.text), note.bbox, note.line_sizes.first())
    else {
        return false;
    };
    let is_an_item_beside_it = move |other: &StructuredBlockRecord| {
        note_number(&other.text).is_some()
            && other
                .bbox
                .is_some_and(|bbox| (bbox.0 - left).abs() <= size * SAME_EDGE_MAX_RATIO)
    };
    let callers = above
        .iter()
        .filter(move |other| !is_an_item_beside_it(other));
    raised_citations_above(callers, top, size * CALLER_MIN_SIZE_RATIO)
        .any(|mark| mark.text.trim() == number)
}

fn cited_label(
    above: &[StructuredBlockRecord],
    mark: &StructuredSpanRecord,
    body: &StructuredSpanRecord,
) -> bool {
    let number = mark.text.trim();
    if !(1..=3).contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (Some(raised), Some(host)) = (mark.bbox, body.bbox) else {
        return false;
    };
    mark.size < body.size
        && raised.3 > host.1
        && raised_label_position(raised, host, body.size)
        && raised_citations_above(above, host.1, body.size).any(|citation| {
            citation.text.trim() == number
                && (mark.size <= body.size * MARK_MAX_SIZE_RATIO || mark.size <= citation.size)
        })
}

pub(super) fn starts_with_cited_label(
    above: &[StructuredBlockRecord],
    block: &StructuredBlockRecord,
) -> bool {
    let Some(line) = block.lines.first() else {
        return false;
    };
    let [mark, body, ..] = line.spans.as_slice() else {
        return false;
    };
    note_number(&block.text).is_some() && cited_label(above, mark, body)
}

pub(super) fn reattach_note_labels(page: &mut StructuredPageRecord) {
    let mut joins = Vec::new();
    for (index, pair) in page.windows(2).enumerate() {
        let (label, note) = (&pair[0], &pair[1]);
        let number = label.text.trim();
        if !(1..=3).contains(&number.len())
            || !number.bytes().all(|b| b.is_ascii_digit())
            || label.table_grid.is_some()
            || note.table_grid.is_some()
            || note.raw_lines.is_empty()
            || !note.text.starts_with(|ch: char| {
                ch.is_alphabetic() || ('\u{e000}'..='\u{f8ff}').contains(&ch)
            })
        {
            continue;
        }
        let Some(mark) = label.lines.first().and_then(|l| l.spans.first()) else {
            continue;
        };
        let Some(body) = note.lines.first().and_then(|l| l.spans.first()) else {
            continue;
        };
        if mark.text.trim() == number && cited_label(&page[..index], mark, body) {
            joins.push(index);
        }
    }
    if joins.is_empty() {
        return;
    }
    for index in joins.into_iter().rev() {
        let label = page.remove(index);
        let note = &mut page[index];
        let mut mark = label.lines[0].spans[0].clone();
        mark.text = format!("{} ", label.text.trim());
        note.raw_lines[0].insert_str(0, &mark.text);
        note.lines[0].text.insert_str(0, &mark.text);
        note.text.insert_str(0, &mark.text);
        note.lines[0].spans.insert(0, mark);
        if let (Some(a), Some(b)) = (label.bbox, note.bbox) {
            note.bbox = Some(oximd_core::bbox_union(a, b));
        }
        note.role = Some(BlockRole::Footnote);
    }
    number_blocks(page);
}

/// A series of small numbered paragraphs can be a list. Split it as notes only
/// when their labels occur as raised marks in the larger text above.
pub(super) fn separate_cited_notes(page: &mut StructuredPageRecord) {
    let mut groups = Vec::new();
    for (index, block) in page.iter().enumerate() {
        if block.raw_lines.len() < 2
            || block.table_grid.is_some()
            || matches!(
                block.role,
                Some(BlockRole::Code | BlockRole::Math | BlockRole::Furniture)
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
        let cited: HashSet<_> = raised_citations_above(&page[..index], top, size)
            .map(|mark| mark.text.trim())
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
            tail.role = Some(BlockRole::Footnote);
            page.insert(index + 1, tail);
        }
        page[index].role = Some(BlockRole::Footnote);
    }
    number_blocks(page);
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
    let calls: Vec<Call> = page
        .iter()
        .zip(kinds)
        .enumerate()
        .filter(|(_, (_, kind))| {
            matches!(
                kind,
                BlockKind::Paragraph
                    | BlockKind::List
                    | BlockKind::Caption
                    | BlockKind::Heading
                    | BlockKind::Table
            )
        })
        .flat_map(|(index, (block, _))| calls_in(index, block))
        .collect();
    for (number, note) in notes {
        let Some(call) = calls
            .iter()
            .filter(|call| call.number == number)
            .min_by_key(|call| call.may_be_a_power)
        else {
            continue;
        };
        let label = unique_label(number, used_labels);
        links
            .notes
            .insert(note, (number.to_string(), label.clone()));
        links.marks.entry(call.block).or_default().push(NoteMark {
            lead: call.lead.clone(),
            number: number.to_string(),
            label,
        });
    }
    links
}

fn calls_in(index: usize, block: &StructuredBlockRecord) -> Vec<Call<'_>> {
    let mut calls = Vec::new();
    let mut read = String::new();
    let mut shown = String::new();
    for line in &block.lines {
        for (at, span) in line.spans.iter().enumerate() {
            if at > 0 && ends_in_a_word(&read) && is_raised_mark(&line.spans[at - 1], span) {
                calls.push(Call {
                    block: index,
                    lead: last_letters(&shown),
                    number: span.text.trim(),
                    may_be_a_power: ends_in_a_symbol(&read),
                });
            }
            read.push_str(&span.text);
            shown.push_str(span.tex.as_ref().unwrap_or(&span.text));
        }
    }
    calls
}

fn last_letters(text: &str) -> Vec<char> {
    let backwards = text.chars().rev().filter(|ch| ch.is_alphanumeric());
    let mut letters: Vec<char> = backwards.take(LEAD_CHARS).collect();
    letters.reverse();
    letters
}

fn ends_in_a_word(text: &str) -> bool {
    text.trim_end()
        .ends_with(|ch: char| ch.is_alphabetic() || WORD_SIGNS.contains(ch))
}

fn ends_in_a_symbol(text: &str) -> bool {
    let letters = text.trim_end().chars().rev();
    (1..=2).contains(&letters.take_while(|ch| ch.is_alphabetic()).count())
}

fn note_number(text: &str) -> Option<&str> {
    let mut words = text.split_whitespace();
    let (number, word) = (words.next()?, words.next()?);
    let number = number.strip_suffix('.').unwrap_or(number);
    let numbered = (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    (numbered && word.contains(char::is_alphabetic)).then_some(number)
}

pub(super) fn is_raised_label(mark: &StructuredSpanRecord, body: &StructuredSpanRecord) -> bool {
    let (Some(host), Some(raised)) = (body.bbox, mark.bbox) else {
        return false;
    };
    mark.size <= body.size * MARK_MAX_SIZE_RATIO && raised_label_position(raised, host, body.size)
}

fn raised_label_position(raised: oximd_core::Bbox, host: oximd_core::Bbox, size: f64) -> bool {
    raised.3 <= host.3 - size * MARK_MIN_RISE_RATIO
        && (host.0 - raised.2).abs() <= size * MARK_MAX_GAP_RATIO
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
            .filter(|mark| lines.iter_mut().any(|line| link_call(line, mark)))
            .map(|mark| mark.label.clone())
            .collect()
    }

    pub(super) fn note_label(&self, block: usize) -> Option<(&str, &str)> {
        self.notes
            .get(&block)
            .map(|(number, label)| (number.as_str(), label.as_str()))
    }
}

fn link_call(line: &mut String, mark: &NoteMark) -> bool {
    let Some(place) = place_of(mark, line) else {
        return false;
    };
    line.replace_range(place, &format!("[^{}]", mark.label));
    true
}

fn place_of(mark: &NoteMark, line: &str) -> Option<Range<usize>> {
    let letters: Vec<(usize, char)> = line
        .char_indices()
        .filter(|(_, ch)| ch.is_alphanumeric())
        .collect();
    (1..=mark.lead.len()).rev().find_map(|length| {
        let lead = mark.lead[mark.lead.len() - length..].iter().copied();
        let wanted: Vec<char> = lead.chain(mark.number.chars()).collect();
        letters
            .windows(wanted.len())
            .filter(|run| run.iter().map(|(_, ch)| ch).eq(&wanted))
            .find_map(|run| {
                let (letter_at, letter) = run[length - 1];
                let number = run[length].0..run[length].0 + mark.number.len();
                let signs = &line[letter_at + letter.len_utf8()..number.start];
                let is_whole = line.get(number.clone()) == Some(mark.number.as_str())
                    && !line[number.end..].starts_with(|ch: char| ch.is_ascii_digit());
                let is_a_power = signs.contains(['^', '_', '{'])
                    || signs.ends_with('$') && opens_a_formula(&line[..number.start]);
                let is_apart = signs.contains(char::is_whitespace) && length < SURE_LEAD_CHARS;
                (is_whole && !is_a_power && !is_apart)
                    .then(|| line[..number.start].trim_end().len()..number.end)
            })
    })
}

fn opens_a_formula(line: &str) -> bool {
    let marks = line.match_indices('$');
    marks.filter(|(at, _)| !line[..*at].ends_with('\\')).count() % 2 == 1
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
