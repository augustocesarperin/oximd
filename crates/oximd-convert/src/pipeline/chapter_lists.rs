use oximd_core::{
    Division, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, opening_division,
};

const MIN_CHAPTERS: usize = 3;
const SAME_SIZE: f64 = 0.02;
const SAME_EDGE_EM: f64 = 0.3;

pub(super) fn list_chapters_named_in_a_row(pages: &mut [StructuredPageRecord]) -> usize {
    pages.iter_mut().map(list_page_chapters).sum()
}

fn list_page_chapters(page: &mut StructuredPageRecord) -> usize {
    let right_edge = page
        .iter()
        .filter_map(|block| block.bbox)
        .map(|bbox| bbox.2)
        .fold(0.0, f64::max);
    let mut listed = 0;
    let mut start = 0;
    while start < page.len() {
        let end = start + chapter_run(&page[start..], right_edge);
        let entries = page[start..end]
            .iter()
            .filter(|block| names_a_chapter(block))
            .count();
        if entries >= MIN_CHAPTERS {
            let blocks: Vec<StructuredBlockRecord> = page.drain(start..end).collect();
            page.insert(start, list_of(blocks));
            listed += entries;
            start += 1;
        } else {
            start = end.max(start + 1);
        }
    }
    if listed > 0 {
        for (index, block) in page.iter_mut().enumerate() {
            block.index = index;
        }
    }
    listed
}

fn chapter_run(blocks: &[StructuredBlockRecord], right_edge: f64) -> usize {
    let Some(first) = blocks.first().filter(|block| names_a_chapter(block)) else {
        return 0;
    };
    1 + blocks
        .windows(2)
        .take_while(|pair| {
            set_alike(first, &pair[1])
                && (names_a_chapter(&pair[1]) || wraps_into(&pair[0], &pair[1], right_edge))
        })
        .count()
}

fn names_a_chapter(block: &StructuredBlockRecord) -> bool {
    let words: Vec<&str> = block.text.split_whitespace().collect();
    let ends_in_a_page_number = words
        .last()
        .is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_digit()));
    if words.len() < 3 || ends_in_a_page_number {
        return false;
    }
    let numbered = words.get(1).is_some_and(|word| {
        let number = word.trim_end_matches([':', '.', '|']);
        !number.is_empty()
            && (number.bytes().all(|byte| byte.is_ascii_digit())
                || number.bytes().all(|byte| b"IVXLC".contains(&byte))
                || (number.len() == 1 && number.bytes().all(|byte| byte.is_ascii_uppercase())))
    });
    numbered
        && is_one_plain_line(block)
        && matches!(
            opening_division(&block.text),
            Some(Division::Chapter | Division::Part | Division::Appendix)
        )
}

fn is_one_plain_line(block: &StructuredBlockRecord) -> bool {
    block.lines.len() == 1
        && block.raw_lines.len() == 1
        && block.table_grid.is_none()
        && block.semantic_role.is_none()
        && !block.lines[0].spans.iter().any(|span| span.bold)
}

fn set_alike(first: &StructuredBlockRecord, other: &StructuredBlockRecord) -> bool {
    let (Some(a), Some(b)) = (first.bbox, other.bbox) else {
        return false;
    };
    let (Some(&size), Some(&other_size)) = (first.line_sizes.first(), other.line_sizes.first())
    else {
        return false;
    };
    is_one_plain_line(other)
        && (size - other_size).abs() <= size * SAME_SIZE
        && (a.0 - b.0).abs() <= size * SAME_EDGE_EM
}

fn wraps_into(
    above: &StructuredBlockRecord,
    below: &StructuredBlockRecord,
    right_edge: f64,
) -> bool {
    let (Some(upper), Some(lower)) = (above.bbox, below.bbox) else {
        return false;
    };
    let Some(word) = below.text.split_whitespace().next() else {
        return false;
    };
    let share = word.chars().count() as f64 / below.text.chars().count() as f64;
    upper.2 + (lower.2 - lower.0) * share > right_edge
}

fn list_of(blocks: Vec<StructuredBlockRecord>) -> StructuredBlockRecord {
    let mut list = StructuredBlockRecord::default();
    for block in blocks {
        let starts_an_entry = names_a_chapter(&block);
        list.bbox = match (list.bbox, block.bbox) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
            (a, b) => a.or(b),
        };
        for (mut line, size) in block.lines.into_iter().zip(block.line_sizes) {
            if starts_an_entry {
                line.text.insert_str(0, "- ");
                if let Some(span) = line.spans.first_mut() {
                    span.text.insert_str(0, "- ");
                }
                list.lines.push(line);
                list.line_sizes.push(size);
            } else if let Some(last) = list.lines.last_mut() {
                append_line(last, line);
            }
        }
    }
    list.raw_lines = list.lines.iter().map(|line| line.text.clone()).collect();
    list.text = list.raw_lines.join("\n");
    list
}

fn append_line(last: &mut StructuredLineRecord, line: StructuredLineRecord) {
    last.text.truncate(last.text.trim_end().len());
    last.text.push(' ');
    last.text.push_str(&line.text);
    if let Some(span) = last.spans.last_mut() {
        span.text.truncate(span.text.trim_end().len());
        span.text.push(' ');
    }
    last.spans.extend(line.spans);
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::StructuredSpanRecord;

    const LEADING: f64 = 42.0;
    const CHAR_WIDTH: f64 = 9.0;

    fn page(lines: &[(&str, bool)]) -> StructuredPageRecord {
        lines
            .iter()
            .enumerate()
            .map(|(index, &(text, bold))| {
                let top = index as f64 * LEADING;
                let right = 51.0 + CHAR_WIDTH * text.chars().count() as f64;
                let bbox = Some((51.0, top, right, top + 26.0));
                StructuredBlockRecord {
                    index,
                    text: text.to_string(),
                    raw_lines: vec![text.to_string()],
                    line_sizes: vec![20.0],
                    lines: vec![StructuredLineRecord {
                        text: text.to_string(),
                        spans: vec![StructuredSpanRecord {
                            text: text.to_string(),
                            size: 20.0,
                            bold,
                            italic: false,
                            is_monospace: false,
                            is_math: false,
                            bbox,
                        }],
                        math_kind: None,
                        math_tex: None,
                    }],
                    bbox,
                    ..Default::default()
                }
            })
            .collect()
    }

    fn listed(lines: &[(&str, bool)]) -> Vec<String> {
        let mut pages = vec![page(lines)];
        list_chapters_named_in_a_row(&mut pages);
        pages[0].iter().map(|block| block.text.clone()).collect()
    }

    #[test]
    fn chapters_named_one_after_another_in_body_type_are_a_list() {
        assert_eq!(
            listed(&[
                ("Summary Content List", true),
                (
                    "Chapter 1 : I. Building an Architecture to Support Domain",
                    false
                ),
                ("Modeling", false),
                ("Chapter 2 : 1. Domain Modeling", false),
                ("Chapter 3 : 2. Repository Pattern", false),
                ("This guide follows the book.", false),
            ]),
            [
                "Summary Content List",
                "- Chapter 1 : I. Building an Architecture to Support Domain Modeling\n\
                 - Chapter 2 : 1. Domain Modeling\n\
                 - Chapter 3 : 2. Repository Pattern",
                "This guide follows the book.",
            ]
        );
    }

    #[test]
    fn contents_entries_with_page_numbers_are_left_to_the_contents_rules() {
        let entries = [
            ("Chapter 1: How Web Applications Work . . . . 15", false),
            ("Chapter 2: The Anatomy of Web APIs . . . . 27", false),
            ("Chapter 3: API Insecurities . . . . 53", false),
        ];
        assert_eq!(listed(&entries), entries.map(|(text, _)| text));
    }

    #[test]
    fn bold_chapter_titles_and_a_pair_of_chapters_stay_as_they_are() {
        let bold = [
            ("Chapter 1 | Quiz and Test", true),
            ("Chapter 2 | Quiz and Test", true),
            ("Chapter 3 | Quiz and Test", true),
        ];
        assert_eq!(listed(&bold), bold.map(|(text, _)| text));

        let pair = [
            ("Chapter 1 covers the basics.", false),
            ("Chapter 2 covers the rest.", false),
        ];
        assert_eq!(listed(&pair), pair.map(|(text, _)| text));
    }
}
