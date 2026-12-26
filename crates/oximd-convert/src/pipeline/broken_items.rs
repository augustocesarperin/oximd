use std::collections::HashSet;

use oximd_core::{
    BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, bbox_union,
    is_bullet_glyph, median, number_blocks, trim_closing_marks,
};

const MAX_ORDINAL_DIGITS: usize = 2;
const MAX_NAME_CHARS: usize = 80;
const SAME_EDGE_EM: f64 = 0.6;
const MAX_GAP_EM: f64 = 1.0;
const MAX_WORD_GAP_EM: f64 = 1.5;

type LineAt = (usize, usize);

#[derive(Default)]
struct Pieces {
    numbers: HashSet<LineAt>,
    joined: HashSet<LineAt>,
}

pub(super) fn join_lone_bullets(pages: &mut [StructuredPageRecord]) {
    for page in pages {
        for block in page.iter_mut() {
            let is_text = block.table_grid.is_none()
                && !matches!(block.role, Some(BlockRole::Code | BlockRole::Heading(_)));
            let count = block.lines.len();
            if is_text {
                join_bullets(&mut block.lines);
            }
            if block.lines.len() != count {
                refresh_text(block);
            }
        }
        page.retain(|block| {
            !block.text.is_empty() || !block.lines.is_empty() || block.table_grid.is_some()
        });
    }
}

fn join_bullets(lines: &mut Vec<StructuredLineRecord>) {
    let mut marker: Option<char> = None;
    let mut remaining = lines.len();
    lines.retain_mut(|line| {
        remaining -= 1;
        if let Some(bullet) = marker.take() {
            line.open_with(&format!("{bullet} "));
        } else if remaining > 0 {
            marker = lone_bullet(line.text.trim());
        }
        marker.is_none()
    });
}

fn lone_bullet(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let sign = chars.next().filter(|&ch| {
        is_bullet_glyph(ch) || matches!(ch, '\u{b7}' | '-' | '\u{2014}' | '\u{2013}')
    });
    sign.filter(|_| chars.next().is_none())
}

fn refresh_text(block: &mut StructuredBlockRecord) {
    let size = |line: &StructuredLineRecord| {
        let printed = line
            .spans
            .iter()
            .filter(|span| span.size > 0.0 && !span.text.trim().is_empty());
        median(printed.map(|span| span.size)).unwrap_or(0.0)
    };
    block.line_sizes = block.lines.iter().map(size).collect();
    block.raw_lines = block
        .lines
        .iter()
        .map(|line| line.text.trim().to_owned())
        .collect();
    block.text = block.raw_lines.join("\n");
}

pub(super) fn rejoin_items_drawn_in_pieces(pages: &mut [StructuredPageRecord]) -> usize {
    let mut last_number = 0;
    pages
        .iter_mut()
        .map(|page| rejoin_page_items(page, &mut last_number))
        .sum()
}

fn rejoin_page_items(page: &mut StructuredPageRecord, last_number: &mut u32) -> usize {
    let pieces = find_pieces(page, last_number);
    if pieces.joined.is_empty() {
        return 0;
    }
    let mut rebuilt: StructuredPageRecord = Vec::with_capacity(page.len());
    for (at, block) in page.drain(..).enumerate() {
        let is_piece = |line: usize| {
            pieces.numbers.contains(&(at, line)) || pieces.joined.contains(&(at, line))
        };
        if !(0..block.lines.len()).any(is_piece) {
            rebuilt.push(block);
            continue;
        }
        let sizes = block.line_sizes;
        for (index, (line, size)) in block.lines.into_iter().zip(sizes).enumerate() {
            let starts_a_block = index == 0 || pieces.numbers.contains(&(at, index));
            match rebuilt.last_mut() {
                Some(last) if pieces.joined.contains(&(at, index)) => {
                    join_to_last_line(last, line, size);
                }
                Some(last) if !starts_a_block => push_line(last, line, size),
                _ => {
                    let mut started = StructuredBlockRecord::default();
                    push_line(&mut started, line, size);
                    rebuilt.push(started);
                }
            }
        }
    }
    number_blocks(&mut rebuilt);
    *page = rebuilt;
    pieces.joined.len()
}

fn find_pieces(page: &[StructuredBlockRecord], last_number: &mut u32) -> Pieces {
    let mut pieces = Pieces::default();
    let mut two_above: Option<&StructuredLineRecord> = None;
    let mut above: Option<(LineAt, &StructuredLineRecord)> = None;
    for (at, block) in page.iter().enumerate() {
        if !is_plain_text(block) {
            above = None;
            two_above = None;
            continue;
        }
        for (index, (line, &size)) in block.lines.iter().zip(&block.line_sizes).enumerate() {
            if let Some((place, previous)) = above {
                let number = number_alone(previous).filter(|&number| {
                    (number == 1 || number == *last_number + 1)
                        && !two_above.is_some_and(leaves_a_sentence_open)
                });
                let names_a_number = number.is_some() && is_bold_name(line);
                let defines_a_name = is_definition(line) && is_bold_name(previous);
                if (names_a_number || defines_a_name) && sits_right_below(previous, line, size) {
                    pieces.joined.insert((at, index));
                    if let Some(number) = number.filter(|_| names_a_number) {
                        pieces.numbers.insert(place);
                        *last_number = number;
                    }
                }
            }
            two_above = above.map(|(_, previous)| previous);
            above = Some(((at, index), line));
        }
    }
    pieces
}

fn is_plain_text(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none()
        && block.role.is_none()
        && block.lines.len() == block.raw_lines.len()
        && block.lines.len() == block.line_sizes.len()
        && block.lines.iter().all(|line| line.math_kind.is_none())
}

fn is_definition(line: &StructuredLineRecord) -> bool {
    line.text
        .strip_prefix(": ")
        .is_some_and(|rest| rest.starts_with(char::is_alphabetic))
}

fn number_alone(line: &StructuredLineRecord) -> Option<u32> {
    let number = line.text.trim().strip_suffix('.')?;
    ((1..=MAX_ORDINAL_DIGITS).contains(&number.len())
        && number.bytes().all(|byte| byte.is_ascii_digit()))
    .then(|| number.parse().ok())
    .flatten()
}

fn leaves_a_sentence_open(line: &StructuredLineRecord) -> bool {
    !is_bold_name(line) && !trim_closing_marks(&line.text).ends_with(['.', '!', '?', ':', ';'])
}

fn is_bold_name(line: &StructuredLineRecord) -> bool {
    let set_in_columns = line.spans.windows(2).any(|pair| {
        pair[0]
            .bbox
            .zip(pair[1].bbox)
            .is_some_and(|(left, right)| right.0 - left.2 > pair[0].size * MAX_WORD_GAP_EM)
    });
    !set_in_columns
        && line.text.chars().count() <= MAX_NAME_CHARS
        && line.text.contains(char::is_alphabetic)
        && line
            .spans
            .iter()
            .all(|span| span.bold || span.text.trim().is_empty())
}

fn sits_right_below(above: &StructuredLineRecord, line: &StructuredLineRecord, size: f64) -> bool {
    let (Some(above), Some(below)) = (above.bbox(), line.bbox()) else {
        return false;
    };
    (above.0 - below.0).abs() <= size * SAME_EDGE_EM
        && below.1 > above.1
        && below.1 - above.3 <= size * MAX_GAP_EM
}

fn push_line(block: &mut StructuredBlockRecord, line: StructuredLineRecord, size: f64) {
    block.bbox = block.bbox.into_iter().chain(line.bbox()).reduce(bbox_union);
    block.raw_lines.push(line.text.clone());
    block.line_sizes.push(size);
    block.lines.push(line);
    block.text = block.raw_lines.join("\n");
}

pub(super) fn append_line(last: &mut StructuredLineRecord, line: StructuredLineRecord, gap: &str) {
    last.text.truncate(last.text.trim_end().len());
    last.text.push_str(gap);
    last.text.push_str(&line.text);
    if let Some(span) = last.spans.last_mut() {
        span.text.truncate(span.text.trim_end().len());
        span.text.push_str(gap);
    }
    last.spans.extend(line.spans);
}

fn join_to_last_line(block: &mut StructuredBlockRecord, line: StructuredLineRecord, size: f64) {
    let (Some(last), Some(raw)) = (block.lines.last_mut(), block.raw_lines.last_mut()) else {
        return push_line(block, line, size);
    };
    block.bbox = block.bbox.into_iter().chain(line.bbox()).reduce(bbox_union);
    let gap = if is_definition(&line) { "" } else { " " };
    append_line(last, line, gap);
    raw.clone_from(&last.text);
    if let Some(known) = block.line_sizes.last_mut() {
        *known = known.max(size);
    }
    block.text = block.raw_lines.join("\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::{StructuredLineRecord, StructuredSpanRecord};

    const LEADING: f64 = 28.0;

    fn block(first_line: usize, x: f64, lines: &[(&str, bool)]) -> StructuredBlockRecord {
        let top = first_line as f64 * LEADING;
        let line = |index: usize, text: &str, bold: bool| {
            let y = top + index as f64 * LEADING;
            StructuredLineRecord {
                text: text.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: text.to_string(),
                    size: 20.0,
                    bold,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: Some((x, y, x + 9.0 * text.len() as f64, y + 26.0)),
                    tex: None,
                }],
                math_kind: None,
                math_tex: None,
            }
        };
        let raw_lines: Vec<String> = lines.iter().map(|(text, _)| text.to_string()).collect();
        StructuredBlockRecord {
            text: raw_lines.join("\n"),
            line_sizes: vec![20.0; lines.len()],
            lines: lines
                .iter()
                .enumerate()
                .map(|(index, &(text, bold))| line(index, text, bold))
                .collect(),
            raw_lines,
            bbox: Some((x, top, 520.0, top + lines.len() as f64 * LEADING)),
            ..Default::default()
        }
    }

    fn texts(page: Vec<StructuredBlockRecord>) -> Vec<String> {
        let mut pages = vec![page];
        rejoin_items_drawn_in_pieces(&mut pages);
        pages[0].iter().map(|block| block.text.clone()).collect()
    }

    #[test]
    fn a_lone_bullet_line_joins_the_item_after_it() {
        let mut pages = vec![vec![block(0, 51.0, &[("•", false), ("Item", false)])]];

        join_lone_bullets(&mut pages);

        let item = &pages[0][0];
        assert_eq!(item.text, "• Item");
        assert_eq!(item.lines[0].text, "• Item");
        assert_eq!(item.line_sizes.len(), 1);
    }

    #[test]
    fn a_lone_bullet_stands_before_the_formula_that_opens_its_item() {
        let mut item = block(0, 51.0, &[("•", false), ("x + 1", false)]);
        item.lines[1].spans[0].tex = Some("x+1".into());
        let mut pages = vec![vec![item]];

        join_lone_bullets(&mut pages);

        let line = &pages[0][0].lines[0];
        let spans: Vec<(&str, Option<&str>)> = (line.spans.iter())
            .map(|span| (span.text.as_str(), span.tex.as_deref()))
            .collect();
        assert_eq!(line.text, "• x + 1");
        assert_eq!(spans, [("• ", None), ("x + 1", Some("x+1"))]);
    }

    #[test]
    fn a_number_a_bold_name_and_its_definition_on_three_lines_are_one_item() {
        let page = vec![
            block(0, 51.0, &[("Key Reading Steps", true)]),
            block(2, 51.0, &[("1.", false)]),
            block(
                3,
                51.0,
                &[
                    ("Table Detection", true),
                    (": Finding the rows and", false),
                    ("columns of a grid.", false),
                    ("2.", false),
                ],
            ),
            block(
                7,
                51.0,
                &[
                    ("Heading Levels", true),
                    (": Ranking titles by size.", false),
                ],
            ),
        ];

        assert_eq!(
            texts(page),
            [
                "Key Reading Steps",
                "1. Table Detection: Finding the rows and\ncolumns of a grid.",
                "2. Heading Levels: Ranking titles by size.",
            ]
        );
    }

    #[test]
    fn a_definition_in_a_block_of_its_own_joins_the_bold_name_above_it() {
        let mut pages = vec![vec![
            block(0, 51.0, &[("Cohesion", true)]),
            block(1, 51.0, &[(": High cohesion helps.", false)]),
        ]];

        rejoin_items_drawn_in_pieces(&mut pages);

        assert_eq!(pages[0].len(), 1);
        assert_eq!(pages[0][0].text, "Cohesion: High cohesion helps.");
        assert_eq!(pages[0][0].raw_lines.len(), 1);
        assert_eq!(pages[0][0].line_sizes.len(), 1);
        let styles: Vec<(&str, bool)> = pages[0][0].lines[0]
            .spans
            .iter()
            .map(|span| (span.text.as_str(), span.bold))
            .collect();
        assert_eq!(
            styles,
            [("Cohesion", true), (": High cohesion helps.", false)]
        );
    }

    #[test]
    fn a_bold_table_header_takes_no_definition() {
        let mut header = block(0, 51.0, &[("Convention Example Meaning", true)]);
        let cell = |text: &str, x: f64| StructuredSpanRecord {
            text: text.to_string(),
            size: 20.0,
            bold: true,
            italic: false,
            is_monospace: false,
            is_math: false,
            bbox: Some((x, 0.0, x + 90.0, 26.0)),
            tex: None,
        };
        header.lines[0].spans = vec![
            cell("Convention ", 51.0),
            cell("Example ", 200.0),
            cell("Meaning", 340.0),
        ];
        let page = vec![header, block(1, 51.0, &[(": or {} /user/:id", false)])];

        assert_eq!(
            texts(page),
            ["Convention Example Meaning", ": or {} /user/:id"]
        );
    }

    #[test]
    fn a_figure_number_wrapped_above_a_bold_name_is_not_an_item_number() {
        let figure = block(
            0,
            51.0,
            &[
                ("The data lives on three nodes as shown in Figure 6-", false),
                ("2.", false),
            ],
        );
        let page = vec![figure, block(2, 51.0, &[("Ideal situation", true)])];
        let before: Vec<String> = page.iter().map(|block| block.text.clone()).collect();

        assert_eq!(texts(page), before);
    }

    #[test]
    fn item_numbers_go_on_from_the_page_before() {
        let mut pages = vec![
            vec![
                block(0, 51.0, &[("1.", false)]),
                block(1, 51.0, &[("Unit of Work", true)]),
            ],
            vec![
                block(0, 51.0, &[("It commits or rolls back.", false)]),
                block(1, 51.0, &[("2.", false)]),
                block(2, 51.0, &[("Aggregate", true)]),
                block(3, 51.0, &[("7.", false)]),
                block(4, 51.0, &[("Pages", true)]),
            ],
        ];

        rejoin_items_drawn_in_pieces(&mut pages);

        let second: Vec<&str> = pages[1].iter().map(|block| block.text.as_str()).collect();
        assert_eq!(
            second,
            ["It commits or rolls back.", "2. Aggregate", "7.", "Pages"]
        );
    }

    #[test]
    fn a_number_that_ends_a_wrapped_sentence_or_stands_elsewhere_is_left_alone() {
        let page = vec![
            block(
                0,
                51.0,
                &[
                    ("See Software Engineering, Prentice Hall, p.", false),
                    ("23.", false),
                ],
            ),
            block(3, 51.0, &[("A good design is cheap to change.", false)]),
            block(5, 300.0, &[("7.", false)]),
            block(6, 51.0, &[("Figure text", true)]),
        ];
        let before: Vec<String> = page.iter().map(|block| block.text.clone()).collect();

        assert_eq!(texts(page), before);
    }
}
