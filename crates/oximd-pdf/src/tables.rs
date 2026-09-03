use oximd_core::{StructuredBlockRecord, StructuredLineRecord};
use rayon::prelude::*;

type Bbox = (f64, f64, f64, f64);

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
        .filter(|block| block.table_grid.is_none())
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
                    .reduce(union_bbox),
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
        if let Some(cell) = cells.last_mut() {
            if bbox.0 - cell.bbox.2 <= size * 1.25 {
                cell.text.push_str(&span.text);
                cell.bbox = union_bbox(cell.bbox, bbox);
                continue;
            }
        }
        cells.push(Cell {
            bbox,
            text: span.text.clone(),
        });
    }
    let bbox = cells.iter().map(|cell| cell.bbox).reduce(union_bbox)?;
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
        && gap <= header.size.max(first.size) * 2.5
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
        || gap <= size * 0.35
        || gap > size * 2.0
        || !row.cells.iter().skip(1).any(|cell| value_cell(&cell.text))
    {
        return None;
    }
    let mut cells = vec![String::new(); template.cells.len()];
    let mut previous: Option<usize> = None;
    for cell in &row.cells {
        let column = template.cells.iter().position(|column| {
            (column.bbox.0 - cell.bbox.0).abs() <= size * 0.6
                || (column.bbox.2 - cell.bbox.2).abs() <= size * 0.6
        })?;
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
        && gap > size * 0.35
        && gap <= size * 2.0
        && above.cells.iter().zip(&below.cells).all(|(a, b)| {
            (a.bbox.0 - b.bbox.0).abs() <= size * 0.6 || (a.bbox.2 - b.bbox.2).abs() <= size * 0.6
        })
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

fn union_bbox(a: Bbox, b: Bbox) -> Bbox {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

fn line_bbox(line: &StructuredLineRecord) -> Option<Bbox> {
    line.spans
        .iter()
        .filter_map(|span| span.bbox)
        .reduce(union_bbox)
}

fn contains(outer: Bbox, inner: Bbox) -> bool {
    inner.0 >= outer.0 - 0.5
        && inner.1 >= outer.1 - 0.5
        && inner.2 <= outer.2 + 0.5
        && inner.3 <= outer.3 + 0.5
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
    for input in page {
        let block = input.clone();
        if block.table_grid.is_some() || block.lines.is_empty() {
            out.push(block);
            continue;
        }
        let mut remaining = Vec::new();
        for line in &block.lines {
            let table_index = line_bbox(line).and_then(|bbox| {
                tables
                    .iter()
                    .position(|table| table.bbox.is_some_and(|region| contains(region, bbox)))
            });
            let Some(table_index) = table_index else {
                remaining.push(line.clone());
                continue;
            };
            append_text_run(&mut out, &block, &mut remaining);
            let output_index = *inserted[table_index].get_or_insert_with(|| {
                let table = &tables[table_index];
                let raw_lines: Vec<_> = table.cells.iter().map(|row| row.join(" | ")).collect();
                let index = out.len();
                out.push(StructuredBlockRecord {
                    index,
                    text: raw_lines.join("\n"),
                    raw_lines,
                    line_sizes: Vec::new(),
                    lines: Vec::new(),
                    bbox: table.bbox,
                    table_grid: Some(table.cells.clone()),
                    table_type: Some(table.table_type.to_string()),
                    table_score: table.score,
                    semantic_role: Some("table".to_string()),
                });
                index
            });
            out[output_index].lines.push(line.clone());
            out[output_index]
                .line_sizes
                .push(line.spans.first().map_or(12.0, |span| span.size));
        }
        append_text_run(&mut out, &block, &mut remaining);
    }
    out.into_iter()
        .enumerate()
        .map(|(index, mut block)| {
            block.index = index;
            block
        })
        .collect()
}

fn append_text_run(
    out: &mut Vec<StructuredBlockRecord>,
    source: &StructuredBlockRecord,
    lines: &mut Vec<StructuredLineRecord>,
) {
    if lines.is_empty() {
        return;
    }
    let mut block = source.clone();
    block.lines = std::mem::take(lines);
    block.raw_lines = block.lines.iter().map(|line| line.text.clone()).collect();
    block.text = block.raw_lines.join("\n");
    block.line_sizes = block
        .lines
        .iter()
        .map(|line| line.spans.first().map_or(12.0, |span| span.size))
        .collect();
    block.bbox = block.lines.iter().filter_map(line_bbox).reduce(union_bbox);
    out.push(block);
}
