use std::ops::Range;

use oximd_core::{
    Bbox, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, StructuredSpanRecord,
    bbox_union,
};

use super::text_frame::TextFrame;

const MIN_FRAME_LINES: usize = 3;
const MIN_NOTE_PAGES: usize = 3;
const MIN_NOTE_LETTERS: usize = 2;
const MIN_NOTE_GAP_EM: f64 = 1.0;
const SAME_SIZE: f64 = 0.05;
const MAX_NOTE_GAP_EM: f64 = 0.8;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

struct NotePart {
    side: Side,
    lines: Vec<StructuredLineRecord>,
    bbox: Bbox,
    size: f64,
    block: usize,
    cut: Option<Cut>,
}

#[derive(Clone)]
struct Cut {
    line: usize,
    spans: Range<usize>,
    opens_prose: bool,
}

type Note = Vec<NotePart>;

pub(super) fn set_margin_notes_apart(pages: &mut [StructuredPageRecord]) {
    let placed: Vec<Vec<(Bbox, usize)>> = pages
        .iter()
        .map(|page| {
            page.iter()
                .filter(|block| block.table_grid.is_none() && block.lines.len() >= MIN_FRAME_LINES)
                .filter_map(|block| Some((block.bbox?, block.text.chars().count())))
                .collect()
        })
        .collect();
    let frames = TextFrame::of_spread(&placed);
    let notes: Vec<Vec<Note>> = pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            frames[index % 2].map_or_else(Vec::new, |frame| notes_beside_text(page, frame))
        })
        .collect();
    let shares_a_line = |notes: &&Vec<Note>| notes.iter().flatten().any(|part| part.cut.is_some());
    if notes.iter().filter(shares_a_line).count() < MIN_NOTE_PAGES {
        return;
    }
    for (page, notes) in pages.iter_mut().zip(notes) {
        if !notes.is_empty() {
            move_out(page, notes);
        }
    }
}

fn notes_beside_text(page: &StructuredPageRecord, frame: TextFrame) -> Vec<Note> {
    let mut parts: Vec<NotePart> = Vec::new();
    for (index, block) in page.iter().enumerate() {
        if block.table_grid.is_some() {
            continue;
        }
        if let Some(bbox) = block.bbox.filter(|bbox| frame.leaves_out(*bbox)) {
            if block.semantic_role.is_none() {
                parts.push(NotePart {
                    side: if frame.is_left_of_text(bbox) {
                        Side::Left
                    } else {
                        Side::Right
                    },
                    lines: block.lines.clone(),
                    bbox,
                    size: block.line_sizes.first().copied().unwrap_or_default(),
                    block: index,
                    cut: None,
                });
            }
            continue;
        }
        for (line_index, line) in block.lines.iter().enumerate() {
            for (side, spans) in note_spans(line, frame) {
                let note = &line.spans[spans.clone()];
                let Some(bbox) = union_of(note) else {
                    continue;
                };
                parts.push(NotePart {
                    side,
                    lines: vec![line_of(note.to_vec())],
                    bbox,
                    size: note.iter().map(|span| span.size).fold(0.0, f64::max),
                    block: index,
                    cut: Some(Cut {
                        line: line_index,
                        opens_prose: line_index == 0 && is_mostly_prose(line, &spans),
                        spans,
                    }),
                });
            }
        }
    }
    parts.sort_by(|a, b| a.bbox.1.total_cmp(&b.bbox.1));
    let mut notes: Vec<Note> = Vec::new();
    for part in parts {
        let above = notes
            .iter_mut()
            .find(|note| note.last().is_some_and(|last| part.goes_on_from(last)));
        match above {
            Some(note) => note.push(part),
            None => notes.push(vec![part]),
        }
    }
    notes
        .retain(|note| !is_label_of_a_paragraph(note) && (note.len() > 1 || note[0].cut.is_some()));
    notes
}

fn is_label_of_a_paragraph(note: &[NotePart]) -> bool {
    matches!(
        note,
        [NotePart { side: Side::Left, cut: Some(cut), .. }] if cut.opens_prose
    )
}

impl NotePart {
    fn goes_on_from(&self, above: &Self) -> bool {
        self.side == above.side
            && (self.size - above.size).abs() <= above.size * SAME_SIZE
            && self.bbox.1 - above.bbox.3 <= above.size * MAX_NOTE_GAP_EM
    }
}

fn is_mostly_prose(line: &StructuredLineRecord, note: &Range<usize>) -> bool {
    let chars = |monospace: bool| -> usize {
        line.spans
            .iter()
            .enumerate()
            .filter(|(index, span)| !note.contains(index) && span.is_monospace == monospace)
            .map(|(_, span)| span.text.trim().len())
            .sum()
    };
    chars(false) > chars(true)
}

fn note_spans(line: &StructuredLineRecord, frame: TextFrame) -> Vec<(Side, Range<usize>)> {
    let spans = &line.spans;
    let shown: Vec<usize> = (0..spans.len())
        .filter(|&index| !spans[index].text.trim().is_empty() && spans[index].bbox.is_some())
        .collect();
    let in_text = |index: &usize| {
        spans[*index]
            .bbox
            .is_some_and(|bbox| !frame.leaves_out(bbox))
    };
    let (Some(mut first), Some(mut last)) = (
        shown.iter().position(in_text),
        shown.iter().rposition(in_text),
    ) else {
        return Vec::new();
    };
    let close = |left: usize, right: usize| match (spans[left].bbox, spans[right].bbox) {
        (Some(a), Some(b)) => b.0 - a.2 < spans[left].size.max(spans[right].size) * MIN_NOTE_GAP_EM,
        _ => false,
    };
    while first > 0 && close(shown[first - 1], shown[first]) {
        first -= 1;
    }
    while last + 1 < shown.len() && close(shown[last], shown[last + 1]) {
        last += 1;
    }
    let (start, end) = (shown[first], shown[last]);
    [
        (Side::Left, 0..start, start),
        (Side::Right, end + 1..spans.len(), end),
    ]
    .into_iter()
    .filter(|(side, note, text)| is_note(&spans[note.clone()], &spans[*text], *side))
    .map(|(side, note, _)| (side, note))
    .collect()
}

fn is_note(note: &[StructuredSpanRecord], text: &StructuredSpanRecord, side: Side) -> bool {
    let letters = note
        .iter()
        .flat_map(|span| span.text.chars())
        .filter(|ch| ch.is_alphabetic())
        .count();
    let (Some(bbox), Some(text_box)) = (union_of(note), text.bbox) else {
        return false;
    };
    let gap = match side {
        Side::Left => text_box.0 - bbox.2,
        Side::Right => bbox.0 - text_box.2,
    };
    letters >= MIN_NOTE_LETTERS
        && gap >= text.size * MIN_NOTE_GAP_EM
        && note
            .iter()
            .filter(|span| !span.text.trim().is_empty())
            .all(|span| set_unlike(span, text))
}

fn set_unlike(note: &StructuredSpanRecord, text: &StructuredSpanRecord) -> bool {
    (note.size - text.size).abs() > text.size * SAME_SIZE
        || (note.bold, note.italic, note.is_monospace)
            != (text.bold, text.italic, text.is_monospace)
}

fn union_of(spans: &[StructuredSpanRecord]) -> Option<Bbox> {
    spans
        .iter()
        .filter(|span| !span.text.trim().is_empty())
        .filter_map(|span| span.bbox)
        .reduce(bbox_union)
}

fn move_out(page: &mut StructuredPageRecord, notes: Vec<Note>) {
    let mut cuts: Vec<(usize, Cut)> = notes
        .iter()
        .flatten()
        .filter_map(|part| Some((part.block, part.cut.clone()?)))
        .collect();
    cuts.sort_by_key(|(block, cut)| std::cmp::Reverse((*block, cut.line, cut.spans.start)));
    for (block, cut) in cuts {
        let line = &mut page[block].lines[cut.line];
        line.spans.drain(cut.spans);
        *line = line_of(std::mem::take(&mut line.spans));
        resettle(&mut page[block]);
    }
    let mut moved = vec![false; page.len()];
    let mut after: Vec<StructuredPageRecord> = vec![Vec::new(); page.len()];
    for note in notes {
        let last = note.iter().map(|part| part.block).max().unwrap_or_default();
        for part in note.iter().filter(|part| part.cut.is_none()) {
            moved[part.block] = true;
        }
        after[last].push(note_block(note));
    }
    let blocks = page.drain(..).zip(moved).zip(after);
    let mut rebuilt: StructuredPageRecord = blocks
        .flat_map(|((block, moved), notes)| (!moved).then_some(block).into_iter().chain(notes))
        .collect();
    for (index, block) in rebuilt.iter_mut().enumerate() {
        block.index = index;
    }
    *page = rebuilt;
}

fn line_of(spans: Vec<StructuredSpanRecord>) -> StructuredLineRecord {
    StructuredLineRecord {
        text: spans.iter().map(|span| span.text.as_str()).collect(),
        spans,
        ..Default::default()
    }
}

fn note_block(note: Note) -> StructuredBlockRecord {
    let mut block = StructuredBlockRecord::default();
    for part in note {
        block
            .line_sizes
            .extend(std::iter::repeat_n(part.size, part.lines.len()));
        block.lines.extend(part.lines);
    }
    resettle(&mut block);
    block
}

fn resettle(block: &mut StructuredBlockRecord) {
    block.raw_lines = block.lines.iter().map(|line| line.text.clone()).collect();
    block.text = block.raw_lines.join("\n");
    block.bbox = block
        .lines
        .iter()
        .filter_map(|line| union_of(&line.spans))
        .reduce(bbox_union)
        .or(block.bbox);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(left: f64, top: f64, text: &str, bold: bool) -> StructuredSpanRecord {
        StructuredSpanRecord {
            text: text.to_string(),
            size: 10.0,
            bold,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: Some((left, top, left + 5.0 * text.len() as f64, top + 10.0)),
        }
    }

    fn block(lines: Vec<Vec<StructuredSpanRecord>>) -> StructuredBlockRecord {
        let mut block = StructuredBlockRecord {
            line_sizes: vec![10.0; lines.len()],
            lines: lines.into_iter().map(line_of).collect(),
            ..Default::default()
        };
        resettle(&mut block);
        block
    }

    const TEXT: &str = "A routine keeps one decision to itself and nothing else.";

    fn pages_with(count: usize, label: &str, bold: bool, at: usize) -> Vec<StructuredPageRecord> {
        let line = |top: f64| vec![span(150.0, top, TEXT, false)];
        let mut beside: Vec<Vec<StructuredSpanRecord>> = [200.0, 212.0, 224.0].map(line).to_vec();
        let top = 200.0 + 12.0 * at as f64;
        beside[at].insert(0, span(60.0, top, label, bold));
        let page = vec![
            block((0..6).map(|row| line(100.0 + 12.0 * row as f64)).collect()),
            block(beside),
        ];
        vec![page; count]
    }

    fn texts(page: &StructuredPageRecord) -> Vec<&str> {
        page.iter().map(|block| block.text.as_str()).collect()
    }

    #[test]
    fn a_note_beside_the_text_leaves_its_line_and_keeps_its_own_lines_together() {
        let mut pages = pages_with(3, "Hiding", true, 1);
        for page in &mut pages {
            page.push(block(vec![vec![span(60.0, 224.0, "in depth", true)]]));
        }
        set_margin_notes_apart(&mut pages);

        for page in &pages {
            assert!(!page[1].text.contains("Hiding"));
            assert_eq!(texts(page)[2..], ["Hiding\nin depth"]);
            assert!(page.iter().all(StructuredBlockRecord::lines_in_step));
        }
    }

    #[test]
    fn what_is_part_of_the_line_stays_in_it() {
        for (reason, before) in [
            ("a number", pages_with(3, "4-1.", true, 1)),
            ("set like the text", pages_with(3, "Hiding", false, 1)),
            ("the label of a paragraph", pages_with(3, "NOTE", true, 0)),
            (
                "not a habit of the document",
                pages_with(2, "Hiding", true, 1),
            ),
        ] {
            let mut pages = before.clone();
            set_margin_notes_apart(&mut pages);
            assert_eq!(pages, before, "{reason}");
        }
    }

    #[test]
    fn a_file_name_beside_a_listing_is_a_note_and_a_mark_set_close_to_a_line_is_not() {
        let code = |left: f64, top: f64, text: &str| StructuredSpanRecord {
            is_monospace: true,
            ..span(left, top, text, false)
        };
        let name = StructuredSpanRecord {
            italic: true,
            ..span(60.0, 200.0, "count.py", false)
        };
        let paragraph = (0..6).map(|row| vec![span(150.0, 100.0 + 12.0 * row as f64, TEXT, false)]);
        let page = vec![
            block(paragraph.collect()),
            block(vec![
                vec![name, code(150.0, 200.0, "  n = 0")],
                vec![span(140.0, 212.0, "1 ", true), code(150.0, 212.0, "n += 1")],
                vec![code(150.0, 224.0, "print(n)")],
            ]),
        ];
        let mut pages = vec![page; 3];
        set_margin_notes_apart(&mut pages);
        assert_eq!(
            texts(&pages[0])[1..],
            ["  n = 0\n1 n += 1\nprint(n)", "count.py"]
        );
    }
}
