use oximd_core::{Bbox, StructuredBlockRecord, StructuredLineRecord, bbox_union, number_blocks};
use rayon::prelude::*;

const MAX_CELL_BLANK_EM: f64 = 1.25;
const MIN_ROW_PITCH_EM: f64 = 0.35;
const MAX_ROW_PITCH_EM: f64 = 2.0;
const MAX_HEADER_PITCH_EM: f64 = 2.5;
const MAX_COLUMN_SHIFT_EM: f64 = 0.6;

#[derive(Debug, Clone)]
pub struct NativeTable {
    pub bbox: Option<Bbox>,
    pub cells: Vec<Vec<String>>,
    pub score: f64,
    pub table_type: &'static str,
}

struct Cell {
    bbox: Bbox,
    text: String,
}

struct Row {
    cells: Vec<Cell>,
    bbox: Bbox,
    size: f64,
}

pub fn extract_tables_from_pages(
    pages: &[Vec<StructuredBlockRecord>],
) -> Vec<(usize, Vec<NativeTable>)> {
    pages
        .par_iter()
        .enumerate()
        .filter_map(|(page_index, page)| {
            let tables = detect_tables_on_page(page);
            (!tables.is_empty()).then_some((page_index, tables))
        })
        .collect()
}

pub fn detect_tables_on_page(page: &[StructuredBlockRecord]) -> Vec<NativeTable> {
    let mut rows: Vec<Row> = page
        .iter()
        .filter(|block| {
            block.table_grid.is_none() && block.semantic_role.as_deref() != Some("code")
        })
        .flat_map(|block| block.lines.iter())
        .filter_map(positioned_row)
        .collect();
    rows.sort_by(|a, b| {
        a.bbox
            .1
            .total_cmp(&b.bbox.1)
            .then(a.bbox.0.total_cmp(&b.bbox.0))
    });
    let mut tables = Vec::new();
    let mut start = 0;
    let mut claimed = 0;
    while start < rows.len() {
        if rows[start].cells.len() < 2 {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < rows.len() && rows_align(&rows[end - 1], &rows[end]) {
            end += 1;
        }
        let run = &rows[start..end];
        let numeric_rows = run
            .iter()
            .filter(|row| row.cells.iter().skip(1).any(|cell| value_cell(&cell.text)))
            .count();
        if run.len() >= 3 && numeric_rows >= run.len() - 1 && !lists_page_references(run) {
            let first = match start.checked_sub(1) {
                Some(above) if above >= claimed && heads_columns(&rows[above], run) => above,
                _ => start,
            };
            let mut cells: Vec<Vec<String>> = rows[first..end]
                .iter()
                .map(|row| {
                    row.cells
                        .iter()
                        .map(|cell| cell.text.trim().to_string())
                        .collect()
                })
                .collect();
            let template = &rows[end - 1];
            while let Some(sparse) = rows
                .get(end)
                .and_then(|row| sparse_cells(template, &rows[end - 1], row))
            {
                cells.push(sparse);
                end += 1;
            }
            tables.push(NativeTable {
                bbox: rows[first..end]
                    .iter()
                    .map(|row| row.bbox)
                    .reduce(bbox_union),
                cells,
                score: numeric_rows as f64 / run.len() as f64,
                table_type: "spatial",
            });
            claimed = end;
        }
        start = end;
    }
    tables
}

fn positioned_row(line: &StructuredLineRecord) -> Option<Row> {
    let mut spans: Vec<_> = line.spans.iter().collect();
    if spans.iter().all(|span| span.text.trim().is_empty())
        || spans.iter().any(|span| span.bbox.is_none())
    {
        return None;
    }
    spans.sort_by(|a, b| a.bbox.unwrap().0.total_cmp(&b.bbox.unwrap().0));
    let size = spans
        .iter()
        .map(|span| span.size)
        .fold(0.0, f64::max)
        .max(1.0);
    let mut cells: Vec<Cell> = Vec::new();
    for span in spans {
        let bbox = span.bbox?;
        if ![bbox.0, bbox.1, bbox.2, bbox.3]
            .iter()
            .all(|v| v.is_finite())
        {
            return None;
        }
        if let Some(cell) = cells.last_mut()
            && bbox.0 - cell.bbox.2 <= size * MAX_CELL_BLANK_EM
        {
            cell.text.push_str(&span.text);
            cell.bbox = bbox_union(cell.bbox, bbox);
            continue;
        }
        cells.push(Cell {
            bbox,
            text: span.text.clone(),
        });
    }
    let bbox = cells.iter().map(|cell| cell.bbox).reduce(bbox_union)?;
    Some(Row { cells, bbox, size })
}

fn heads_columns(header: &Row, run: &[Row]) -> bool {
    let Some(first) = run.first() else {
        return false;
    };
    let gap = first.bbox.1 - header.bbox.1;
    let extent = |column: usize| {
        run.iter()
            .map(|row| row.cells[column].bbox)
            .fold((f64::MAX, f64::MIN), |(left, right), bbox| {
                (left.min(bbox.0), right.max(bbox.2))
            })
    };
    header.cells.len() == first.cells.len()
        && gap > 0.0
        && gap <= header.size.max(first.size) * MAX_HEADER_PITCH_EM
        && header.cells.iter().enumerate().all(|(column, cell)| {
            let after_previous = column
                .checked_sub(1)
                .is_none_or(|previous| cell.bbox.0 >= extent(previous).1);
            let before_next =
                column + 1 >= first.cells.len() || cell.bbox.2 <= extent(column + 1).0;
            after_previous && before_next
        })
}

fn sparse_cells(template: &Row, above: &Row, row: &Row) -> Option<Vec<String>> {
    let size = template.size.max(row.size);
    let gap = row.bbox.1 - above.bbox.1;
    if row.cells.len() < 2
        || row.cells.len() >= template.cells.len()
        || !follows_at(gap, size)
        || !row.cells.iter().skip(1).any(|cell| value_cell(&cell.text))
    {
        return None;
    }
    let mut cells = vec![String::new(); template.cells.len()];
    let mut previous: Option<usize> = None;
    for cell in &row.cells {
        let column = template
            .cells
            .iter()
            .position(|column| in_one_column(column, cell, size))?;
        if previous.is_some_and(|previous| column <= previous) {
            return None;
        }
        previous = Some(column);
        cells[column] = cell.text.trim().to_string();
    }
    (!cells[0].is_empty()).then_some(cells)
}

fn rows_align(above: &Row, below: &Row) -> bool {
    let size = above.size.max(below.size);
    let gap = below.bbox.1 - above.bbox.1;
    above.cells.len() == below.cells.len()
        && follows_at(gap, size)
        && above
            .cells
            .iter()
            .zip(&below.cells)
            .all(|(a, b)| in_one_column(a, b, size))
}

fn follows_at(gap: f64, size: f64) -> bool {
    gap > size * MIN_ROW_PITCH_EM && gap <= size * MAX_ROW_PITCH_EM
}

fn in_one_column(a: &Cell, b: &Cell, size: f64) -> bool {
    let shift = size * MAX_COLUMN_SHIFT_EM;
    (a.bbox.0 - b.bbox.0).abs() <= shift || (a.bbox.2 - b.bbox.2).abs() <= shift
}

fn lists_page_references(run: &[Row]) -> bool {
    let contents = run.iter().all(|row| row.cells.len() == 2)
        && run
            .iter()
            .map(|row| row.cells[1].text.trim().parse::<u32>().ok())
            .collect::<Option<Vec<_>>>()
            .is_some_and(|pages| pages.windows(2).all(|pair| pair[0] <= pair[1]));
    let cells = run.iter().map(|row| row.cells.len()).sum::<usize>();
    let entries = run
        .iter()
        .flat_map(|row| &row.cells)
        .filter(|cell| ends_with_page_references(&cell.text))
        .count();
    let index = entries * 4 >= cells * 3;
    contents || index
}

fn ends_with_page_references(text: &str) -> bool {
    let text = text.trim();
    let pages_start = text
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| ch.is_ascii_digit() || matches!(ch, ',' | ' ' | '-' | '\u{2013}'))
        .last()
        .map_or(text.len(), |(index, _)| index);
    let (term, pages) = text.split_at(pages_start);
    term.chars().any(char::is_alphabetic) && pages.chars().any(|ch| ch.is_ascii_digit())
}

const MAX_VALUE_CELL_WORDS: usize = 3;
const MAX_VALUE_CELL_CHARS: usize = 24;

fn value_cell(text: &str) -> bool {
    let text = text.trim();
    text.chars().any(|ch| ch.is_ascii_digit())
        && text.split_whitespace().count() <= MAX_VALUE_CELL_WORDS
        && text.chars().count() <= MAX_VALUE_CELL_CHARS
}

fn contains(outer: Bbox, inner: Bbox) -> bool {
    inner.0 >= outer.0 - 0.5
        && inner.1 >= outer.1 - 0.5
        && inner.2 <= outer.2 + 0.5
        && inner.3 <= outer.3 + 0.5
}

/// A baseline can cross a column boundary. Use the same positioned pieces the
/// table detector read instead of copying the entire row into both outputs.
fn table_fragments(
    line: &StructuredLineRecord,
    tables: &[NativeTable],
    parts: &mut Vec<(Option<usize>, StructuredLineRecord)>,
) {
    let owner = |bbox| {
        tables
            .iter()
            .position(|table| table.bbox.is_some_and(|region| contains(region, bbox)))
    };
    let whole = line.bbox().and_then(owner);
    if whole.is_some()
        || line.spans.len() < 2
        || line.math_tex.is_some()
        || line.math_kind.is_some()
    {
        parts.push((whole, line.clone()));
        return;
    }
    let mut start = 0;
    let mut current = line.spans[0].bbox.and_then(owner);
    for at in 1..=line.spans.len() {
        let next = line
            .spans
            .get(at)
            .and_then(|span| span.bbox)
            .and_then(owner);
        if current == next && at < line.spans.len() {
            continue;
        }
        if start == 0 && (at == line.spans.len() || !line.has_exact_positioned_text()) {
            parts.push((whole, line.clone()));
            return;
        }
        let spans = &line.spans[start..at];
        let text: String = spans.iter().map(|span| span.text.as_str()).collect();
        if !text.trim().is_empty() {
            parts.push((
                current,
                StructuredLineRecord {
                    text: text.trim().to_owned(),
                    spans: spans.to_vec(),
                    ..Default::default()
                },
            ));
        }
        start = at;
        current = next;
    }
}

pub fn apply_tables_to_page(
    page: &[StructuredBlockRecord],
    tables: &[NativeTable],
) -> Vec<StructuredBlockRecord> {
    if tables.is_empty() {
        return page.to_vec();
    }
    let mut out: Vec<StructuredBlockRecord> = Vec::new();
    let mut inserted: Vec<Option<usize>> = vec![None; tables.len()];
    let mut parts = Vec::new();
    for block in page {
        if block.table_grid.is_some()
            || block.lines.is_empty()
            || block.semantic_role.as_deref() == Some("code")
        {
            out.push(block.clone());
            continue;
        }
        let mut remaining = Vec::new();
        for line in &block.lines {
            table_fragments(line, tables, &mut parts);
        }
        for (table_index, line) in parts.drain(..) {
            let Some(table_index) = table_index else {
                remaining.push(line);
                continue;
            };
            let output_index = *inserted[table_index].get_or_insert_with(|| {
                append_text_run(&mut out, block, &mut remaining);
                let table = &tables[table_index];
                let raw_lines: Vec<_> = table.cells.iter().map(|row| row.join(" | ")).collect();
                let index = out.len();
                out.push(StructuredBlockRecord {
                    index,
                    text: raw_lines.join("\n"),
                    raw_lines,
                    bbox: table.bbox,
                    table_grid: Some(table.cells.clone()),
                    table_type: Some(table.table_type.to_string()),
                    table_score: table.score,
                    semantic_role: Some("table".to_string()),
                    ..Default::default()
                });
                index
            });
            out[output_index]
                .line_sizes
                .push(line.spans.first().map_or(12.0, |span| span.size));
            out[output_index].lines.push(line);
        }
        append_text_run(&mut out, block, &mut remaining);
    }
    number_blocks(&mut out);
    out
}

fn append_text_run(
    out: &mut Vec<StructuredBlockRecord>,
    source: &StructuredBlockRecord,
    lines: &mut Vec<StructuredLineRecord>,
) {
    if lines.is_empty() {
        return;
    }
    let mut block = StructuredBlockRecord {
        lines: std::mem::take(lines),
        semantic_role: source.semantic_role.clone(),
        left_out: source.left_out,
        table_type: source.table_type.clone(),
        table_score: source.table_score,
        ..Default::default()
    };
    block.raw_lines = block.lines.iter().map(|line| line.text.clone()).collect();
    block.text = block.raw_lines.join("\n");
    block.line_sizes = block
        .lines
        .iter()
        .map(|line| line.spans.first().map_or(12.0, |span| span.size))
        .collect();
    block.bbox = block
        .lines
        .iter()
        .filter_map(StructuredLineRecord::bbox)
        .reduce(bbox_union);
    out.push(block);
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::StructuredSpanRecord;

    fn line(y: f64, parts: &[(f64, &str)]) -> StructuredLineRecord {
        StructuredLineRecord {
            text: parts.iter().map(|(_, text)| *text).collect(),
            spans: parts
                .iter()
                .map(|(x, text)| StructuredSpanRecord {
                    text: text.to_string(),
                    bbox: Some((*x, y, *x + 5. * text.trim_end().len() as f64, y + 10.)),
                    size: 10.,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn table(x: f64, key: &str, value: &str) -> NativeTable {
        NativeTable {
            bbox: Some((x, 20., x + 150., 45.)),
            cells: vec![
                vec![key.into(), value.into()],
                vec!["Test".into(), "41".into()],
            ],
            score: 1.,
            table_type: "rule_bounded",
        }
    }

    #[test]
    fn table_spans_beside_prose_belong_only_to_their_table() {
        let page = vec![StructuredBlockRecord {
            lines: vec![
                line(
                    21.,
                    &[(10., "The report "), (300., "Task "), (380., "Gain")],
                ),
                line(
                    33.,
                    &[(10., "continues here. "), (300., "Test "), (380., "41")],
                ),
            ],
            ..Default::default()
        }];
        let out = apply_tables_to_page(&page, &[table(290., "Task", "Gain")]);
        let tables: Vec<_> = out.iter().filter(|b| b.table_grid.is_some()).collect();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].lines[0].text, "Task Gain");
        assert_eq!(tables[0].lines[1].text, "Test 41");
        let prose = out
            .iter()
            .filter(|b| b.table_grid.is_none())
            .collect::<Vec<_>>();
        assert!(
            prose
                .iter()
                .all(|b| b.bbox.unwrap().2 < 150. && b.lines_in_step())
        );
        let text = prose
            .iter()
            .map(|b| b.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            text.split_whitespace().collect::<Vec<_>>().join(" "),
            "The report continues here."
        );
    }

    #[test]
    fn a_box_around_an_explicit_listing_is_not_a_table() {
        let page = vec![StructuredBlockRecord {
            text: "let n = 41;\nlet m = 42;".into(),
            lines: vec![
                line(21., &[(10., "let n = "), (90., "41;")]),
                line(33., &[(10., "let m = "), (90., "42;")]),
            ],
            semantic_role: Some("code".into()),
            ..Default::default()
        }];
        let output = apply_tables_to_page(&page, &[table(0., "Item", "Value")]);
        assert_eq!(output[0].semantic_role.as_deref(), Some("code"));
        assert_eq!(output[0].text, page[0].text);
        assert!(output[0].table_grid.is_none());
    }

    #[test]
    fn adjacent_tables_can_share_both_physical_baselines() {
        let page = vec![StructuredBlockRecord {
            lines: vec![
                line(
                    21.,
                    &[
                        (10., "Item "),
                        (90., "Price "),
                        (300., "Task "),
                        (380., "Gain"),
                    ],
                ),
                line(
                    33.,
                    &[(10., "Test "), (90., "41 "), (300., "Test "), (380., "41")],
                ),
            ],
            ..Default::default()
        }];
        let out = apply_tables_to_page(
            &page,
            &[table(0., "Item", "Price"), table(290., "Task", "Gain")],
        );
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].lines[0].text, "Item Price");
        assert_eq!(out[1].lines[0].text, "Task Gain");
        assert!(
            out.iter()
                .all(|b| b.table_grid.is_some() && b.lines.len() == 2)
        );
    }
}
