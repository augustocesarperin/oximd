//! Reads tables with a row set on a bar of filled cells, one for each column, and no rules between
//! the rows: the bar is the header row, or the first of the rows shaded in turn when rows of the
//! same columns stand right above it. The cells of the bar are the columns. The table ends at a
//! rule drawn across it, at a wide gap, or at text that runs past the bar or from one column into
//! the next.

use super::*;
use oximd_core::bbox_union;

const MIN_BAR_EM: f64 = 1.1;
const MAX_BAR_EM: f64 = 3.0;
const MAX_WRAP_EM: f64 = 1.45;
const MAX_ROW_GAP_EM: f64 = 2.0;
const MIN_COLUMN_GAP_EM: f64 = 0.5;
const MAX_TITLE_LINES: usize = 2;
const MIN_SHADED_ROWS: usize = 3;
const MIN_RULE_SHARE: f64 = 0.8;
const HEADED_TABLE_SCORE: f64 = 0.8;

struct Row<'p> {
    pieces: Vec<&'p TextPiece<'p>>,
    is_title: bool,
}

pub(super) fn headed_tables(
    paths: &PathCollector,
    page_top: f64,
    horizontal: &[Ruling],
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    let (visible, drawn_spaces): (Vec<&TextPiece>, Vec<&TextPiece>) =
        pieces.iter().partition(|piece| is_visible(piece));
    let bars = filled_bars(paths, page_top);
    let mut tables: Vec<NativeTable> = Vec::new();
    for columns in bars.iter().filter(|bar| bar.len() >= 2) {
        let read = |table: &NativeTable| table.bbox.is_some_and(|b| overlaps(b, columns[0]));
        if tables.iter().any(read) {
            continue;
        }
        let Some(bar) = columns.iter().copied().reduce(bbox_union) else {
            continue;
        };
        let lines = Lines {
            bar,
            columns,
            horizontal,
            shading: edges_of_shading(&bars, bar),
            size: 0.0,
        };
        tables.extend(headed_table(lines, &visible, &drawn_spaces));
    }
    tables
}

fn filled_bars(paths: &PathCollector, page_top: f64) -> Vec<Vec<Bbox>> {
    let mut cells: Vec<Bbox> = paths
        .fills
        .iter()
        .map(|&((x0, y0, x1, y1), _)| (x0, page_top - y1, x1, page_top - y0))
        .filter(|cell| {
            [cell.0, cell.1, cell.2, cell.3]
                .iter()
                .all(|v| v.is_finite())
        })
        .collect();
    cells.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    let mut bars: Vec<Vec<Bbox>> = Vec::new();
    for cell in cells {
        match bars.last_mut() {
            Some(bar) if bar.last().is_some_and(|last| goes_on(last, &cell)) => bar.push(cell),
            _ => bars.push(vec![cell]),
        }
    }
    bars
}

fn edges_of_shading(bars: &[Vec<Bbox>], bar: Bbox) -> Vec<f64> {
    bars.iter()
        .filter(|cells| {
            (cells[0].0 - bar.0).abs() <= SNAP && (cells[cells.len() - 1].2 - bar.2).abs() <= SNAP
        })
        .flat_map(|cells| [cells[0].1, cells[0].3])
        .collect()
}

fn goes_on(last: &Bbox, cell: &Bbox) -> bool {
    (cell.1 - last.1).abs() <= SNAP
        && (cell.3 - last.3).abs() <= SNAP
        && (cell.0 - last.2).abs() <= SNAP
}

fn headed_table(
    mut lines: Lines,
    pieces: &[&TextPiece],
    drawn_spaces: &[&TextPiece],
) -> Option<NativeTable> {
    let (bar, columns) = (lines.bar, lines.columns);
    let on_the_bar: Vec<&TextPiece> = pieces
        .iter()
        .copied()
        .filter(|piece| {
            let (x, y) = center(piece.bbox);
            (bar.0..=bar.2).contains(&x) && (bar.1..=bar.3).contains(&y)
        })
        .collect();
    lines.size = text_size(on_the_bar.iter().copied())?;
    let filled = columns_filled(&on_the_bar, columns);
    if !(MIN_BAR_EM..=MAX_BAR_EM).contains(&((bar.3 - bar.1) / lines.size))
        || filled < 2
        || filled * 2 < columns.len()
    {
        return None;
    }
    let mut rows = lines.rows_above(pieces);
    let shaded = !rows.is_empty();
    let bar_rows = if shaded {
        text_rows(on_the_bar)
    } else {
        vec![on_the_bar]
    };
    lines.add_rows(&mut rows, bar_rows.into_iter());
    rows.extend(lines.rows_below(pieces));
    if rows.len() < if shaded { MIN_SHADED_ROWS } else { 2 } {
        return None;
    }
    let extent = rows
        .iter()
        .flat_map(|row| &row.pieces)
        .map(|piece| piece.bbox)
        .reduce(bbox_union)?;
    let cells_of = |row: &Row| -> Vec<String> {
        let first = row
            .pieces
            .iter()
            .min_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
        let title_column = first
            .filter(|_| row.is_title)
            .and_then(|piece| column_of(piece, columns));
        let spaces = drawn_spaces
            .iter()
            .filter(|space| row.pieces.iter().any(|piece| same_line(piece, space)));
        let mut cells: Vec<Vec<&TextPiece>> = vec![Vec::new(); columns.len()];
        for &piece in row.pieces.iter().chain(spaces) {
            if let Some(column) = title_column.or_else(|| column_of(piece, columns)) {
                cells[column].push(piece);
            }
        }
        cells.into_iter().map(cell_text).collect()
    };
    let top = if shaded {
        extent.1 - TEXT_MARGIN
    } else {
        bar.1
    };
    Some(NativeTable {
        bbox: Some((bar.0, top, bar.2, extent.3.max(bar.3) + TEXT_MARGIN)),
        cells: without_empty_columns(rows.iter().map(cells_of).collect()),
        score: HEADED_TABLE_SCORE,
        table_type: "headed",
    })
}

fn column_of(piece: &TextPiece, columns: &[Bbox]) -> Option<usize> {
    columns
        .iter()
        .rposition(|cell| piece.bbox.0 >= cell.0 - SNAP)
}

fn columns_filled(line: &[&TextPiece], columns: &[Bbox]) -> usize {
    (0..columns.len())
        .filter(|&column| {
            line.iter()
                .any(|piece| column_of(piece, columns) == Some(column))
        })
        .count()
}

struct Lines<'a> {
    bar: Bbox,
    columns: &'a [Bbox],
    horizontal: &'a [Ruling],
    shading: Vec<f64>,
    size: f64,
}

impl Lines<'_> {
    fn rows_above<'p>(&self, pieces: &[&'p TextPiece<'p>]) -> Vec<Row<'p>> {
        let above = pieces
            .iter()
            .copied()
            .filter(|piece| center(piece.bbox).1 < self.bar.1)
            .collect();
        let lines = text_rows(above);
        let mut edge = self.bar.1;
        let mut first = lines.len();
        let mut below_the_header = true;
        for (index, line) in lines.iter().enumerate().rev() {
            let (top, bottom) = heights(line);
            let ruled_off = self.ruled_across(bottom, edge);
            if edge - bottom > self.size * MAX_ROW_GAP_EM
                || self.runs_past(line)
                || runs_across(line, self.columns)
                || (ruled_off && !below_the_header)
            {
                break;
            }
            below_the_header &= !ruled_off;
            edge = top;
            if columns_filled(line, self.columns) >= 2 {
                first = index;
            }
        }
        let mut rows = Vec::new();
        self.add_rows(&mut rows, lines.into_iter().skip(first));
        rows
    }

    fn rows_below<'p>(&self, pieces: &[&'p TextPiece<'p>]) -> Vec<Row<'p>> {
        let below = pieces
            .iter()
            .copied()
            .filter(|piece| center(piece.bbox).1 > self.bar.3)
            .collect();
        let mut rows: Vec<Row> = Vec::new();
        let mut held: Vec<Vec<&TextPiece>> = Vec::new();
        let mut edge = self.bar.3;
        for line in text_rows(below) {
            let (top, bottom) = heights(&line);
            if top - edge > self.size * MAX_ROW_GAP_EM
                || self.runs_past(&line)
                || self.ruled_across(edge, top)
            {
                break;
            }
            edge = edge.max(bottom);
            if runs_across(&line, self.columns) {
                if held.len() == MAX_TITLE_LINES {
                    break;
                }
                held.push(line);
                continue;
            }
            if !held.is_empty() && columns_filled(&line, self.columns) < 2 {
                break;
            }
            rows.extend(held.drain(..).map(|title| Row {
                pieces: title,
                is_title: true,
            }));
            self.add_rows(&mut rows, std::iter::once(line));
        }
        rows
    }

    fn add_rows<'p>(
        &self,
        rows: &mut Vec<Row<'p>>,
        lines: impl Iterator<Item = Vec<&'p TextPiece<'p>>>,
    ) {
        for line in lines {
            match rows.last_mut() {
                Some(row) if !row.is_title && self.wraps(row, &line) => row.pieces.extend(line),
                _ => rows.push(Row {
                    pieces: line,
                    is_title: false,
                }),
            }
        }
    }

    fn wraps(&self, row: &Row, line: &[&TextPiece]) -> bool {
        let (above, bottom) = (heights(&row.pieces).1, heights(line).1);
        bottom - above <= self.size * MAX_WRAP_EM
            && !self
                .shading
                .iter()
                .any(|edge| (above - SNAP..bottom).contains(edge))
    }

    fn runs_past(&self, line: &[&TextPiece]) -> bool {
        line.iter()
            .any(|piece| piece.bbox.0 < self.bar.0 - SNAP || piece.bbox.2 > self.bar.2 + self.size)
    }

    fn ruled_across(&self, from: f64, to: f64) -> bool {
        let (left, right) = (self.bar.0, self.bar.2);
        self.horizontal.iter().any(|rule| {
            (from - SNAP..=to + SNAP).contains(&rule.pos)
                && rule.end.min(right) - rule.start.max(left) >= (right - left) * MIN_RULE_SHARE
        })
    }
}

fn heights(line: &[&TextPiece]) -> (f64, f64) {
    line.iter()
        .fold((f64::MAX, f64::MIN), |(top, bottom), piece| {
            (top.min(piece.bbox.1), bottom.max(piece.bbox.3))
        })
}

fn runs_across(line: &[&TextPiece], columns: &[Bbox]) -> bool {
    let mut line = line.to_vec();
    line.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    columns[1..].iter().any(|column| {
        let edge = column.0;
        line.iter()
            .any(|piece| piece.bbox.0 < edge - SNAP && piece.bbox.2 > edge + SNAP)
            || line.windows(2).any(|pair| {
                pair[0].bbox.2 <= edge + SNAP
                    && pair[1].bbox.0 >= edge - SNAP
                    && same_line(pair[0], pair[1])
                    && pair[1].bbox.0 - pair[0].bbox.2 < pair[1].size * MIN_COLUMN_GAP_EM
            })
    })
}

fn without_empty_columns(mut cells: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let columns = cells.first().map_or(0, Vec::len);
    let filled: Vec<bool> = (0..columns)
        .map(|column| cells.iter().any(|row| !row[column].is_empty()))
        .collect();
    for row in &mut cells {
        let mut columns = filled.iter();
        row.retain(|_| columns.next().is_some_and(|&filled| filled));
    }
    cells
}
