use super::*;
use oximd_core::bbox_union;

pub(super) const MAX_STACKED_GAP_ROWS: usize = 2;
pub(super) const MAX_TRAILING_ROWS: usize = 2;
pub(super) const MAX_HEADER_OVERHANG_EM: f64 = 3.0;
pub(super) fn join_stacked_tables(
    mut tables: Vec<NativeTable>,
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    if tables.is_empty() {
        return tables;
    }
    let rows = text_rows(pieces.iter().filter(|piece| is_visible(piece)).collect());
    tables.sort_by(|a, b| table_top(a).total_cmp(&table_top(b)));
    let mut joined: Vec<NativeTable> = Vec::new();
    for table in tables {
        if let Some(upper) = joined.last_mut() {
            if let Some(gap_rows) = rows_joining(upper, &table, &rows) {
                let mut cells = upper.cells.clone();
                cells.extend(gap_rows);
                cells.extend(table.cells.iter().cloned());
                if !lists_page_numbers(&cells) {
                    upper.score = upper.score.min(table.score).min(grid_support(&cells));
                    upper.cells = cells;
                    upper.bbox = upper.bbox.zip(table.bbox).map(|(a, b)| bbox_union(a, b));
                    continue;
                }
            }
        }
        joined.push(table);
    }
    for table in &mut joined {
        split_merged_rows(table, &rows);
        extend_with_trailing_rows(table, &rows);
        extend_with_header_above(table, &rows);
    }
    joined
}

pub(super) fn extend_with_header_above(table: &mut NativeTable, rows: &[Vec<&TextPiece>]) {
    let Some(mut bbox) = table.bbox else {
        return;
    };
    let Some(gutters) = table_gutters(table, rows) else {
        return;
    };
    let mut above = rows
        .iter()
        .filter(|row| row_extent(row).1 <= bbox.1 + SNAP)
        .map(|row| -> Vec<&TextPiece> {
            let over_the_table =
                |piece: &&&TextPiece| piece.bbox.0 < bbox.2 && bbox.0 < piece.bbox.2;
            row.iter().filter(over_the_table).copied().collect()
        })
        .filter(|row| !row.is_empty())
        .rev();
    let Some(row) = above.next() else {
        return;
    };
    let (top, bottom) = row_extent(&row);
    let size = text_size(row.iter().copied()).unwrap_or_default();
    let alone = above.next().is_none_or(|earlier| {
        top - row_extent(&earlier).1 > size * MAX_ALIGNED_ROW_GAP_EM
            || is_numbered_caption(&earlier, size)
    });
    if bbox.1 - bottom > size * MAX_ALIGNED_ROW_GAP_EM || !alone {
        return;
    }
    if table.table_type != "ruled" {
        let overhang = size * MAX_HEADER_OVERHANG_EM;
        let (left, right) = row.iter().fold((bbox.0, bbox.2), |(left, right), piece| {
            (left.min(piece.bbox.0), right.max(piece.bbox.2))
        });
        bbox.0 = left.max(bbox.0 - overhang);
        bbox.2 = right.min(bbox.2 + overhang);
    }
    let Some(cells) = row_cells(&row, bbox, &gutters) else {
        return;
    };
    let mut pieces: Vec<&&TextPiece> = row.iter().filter(|piece| is_visible(piece)).collect();
    pieces.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    let cells_apart = pieces.windows(2).all(|pair| {
        let gutter_between = gutters
            .iter()
            .any(|&gutter| pair[0].bbox.2 <= gutter && gutter <= pair[1].bbox.0);
        !gutter_between || pair[1].bbox.0 - pair[0].bbox.2 >= size * MIN_GUTTER_EM
    });
    if !cells_apart || cells.iter().any(|cell| is_numeric_cell(cell)) {
        return;
    }
    table.cells.insert(0, cells);
    bbox.1 = top;
    table.bbox = Some(bbox);
}

pub(super) fn split_merged_rows(table: &mut NativeTable, rows: &[Vec<&TextPiece>]) {
    let (Some(bbox), Some(gutters)) = (table.bbox, table_gutters(table, rows)) else {
        return;
    };
    let splits: Vec<Vec<String>> = rows_within(rows, bbox)
        .filter_map(|row| row_cells(row, bbox, &gutters))
        .collect();
    for index in 0..table.cells.len() {
        let current = &table.cells[index];
        let Some(split) = splits.iter().find(|split| {
            split.len() == current.len()
                && filled(split) > filled(current)
                && words(split).eq(words(current))
        }) else {
            continue;
        };
        let others: Vec<Vec<String>> = table
            .cells
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index)
            .map(|(_, cells)| cells.clone())
            .collect();
        if keeps_column_kinds(&others, split) {
            table.cells[index] = split.clone();
        }
    }
}

pub(super) fn filled(cells: &[String]) -> usize {
    cells.iter().filter(|cell| !cell.is_empty()).count()
}

pub(super) fn words(cells: &[String]) -> impl Iterator<Item = &str> {
    cells.iter().flat_map(|cell| cell.split_whitespace())
}

pub(super) fn table_top(table: &NativeTable) -> f64 {
    table.bbox.map_or(f64::INFINITY, |bbox| bbox.1)
}

pub(super) fn columns(table: &NativeTable) -> usize {
    table.cells.first().map_or(0, Vec::len)
}

pub(super) fn rows_within<'r, 'p>(
    rows: &'r [Vec<&'p TextPiece<'p>>],
    bbox: Bbox,
) -> impl Iterator<Item = &'r Vec<&'p TextPiece<'p>>> {
    rows.iter().filter(move |row| {
        let (top, bottom) = row_extent(row);
        let middle = (top + bottom) / 2.0;
        bbox.1 <= middle && middle <= bbox.3
    })
}

pub(super) fn table_gutters(table: &NativeTable, rows: &[Vec<&TextPiece>]) -> Option<Vec<f64>> {
    let bbox = table.bbox?;
    let inside: Vec<Vec<&TextPiece>> = rows_within(rows, bbox).cloned().collect();
    let size = text_size(inside.iter().flatten().copied())?;
    (0..inside.len().saturating_sub(1)).find_map(|header_rows| {
        column_gutters(&inside[header_rows..], size)
            .filter(|gutters| gutters.len() + 1 == columns(table))
    })
}

pub(super) fn row_cells(row: &[&TextPiece], bbox: Bbox, gutters: &[f64]) -> Option<Vec<String>> {
    let fits = row.iter().all(|piece| {
        piece.bbox.0 >= bbox.0 - SNAP
            && piece.bbox.2 <= bbox.2 + SNAP
            && !gutters
                .iter()
                .any(|&gutter| piece.bbox.0 < gutter && gutter < piece.bbox.2)
    });
    if !fits {
        return None;
    }
    let mut cells: Vec<Vec<&TextPiece>> = vec![Vec::new(); gutters.len() + 1];
    for &piece in row {
        cells[gutters.partition_point(|&gutter| gutter < center(piece.bbox).0)].push(piece);
    }
    let cells: Vec<String> = cells.into_iter().map(cell_text).collect();
    (cells.iter().filter(|cell| !cell.is_empty()).count() >= 2).then_some(cells)
}

pub(super) fn rows_joining(
    upper: &NativeTable,
    lower: &NativeTable,
    rows: &[Vec<&TextPiece>],
) -> Option<Vec<Vec<String>>> {
    let (above, below) = (upper.bbox?, lower.bbox?);
    let same_sides = (above.0 - below.0).abs() <= BAND_EXTENT_TOLERANCE
        && (above.2 - below.2).abs() <= BAND_EXTENT_TOLERANCE;
    if !same_sides || columns(upper) != columns(lower) || columns(upper) < 2 || below.1 < above.3 {
        return None;
    }
    let gutters = table_gutters(lower, rows).or_else(|| table_gutters(upper, rows))?;
    let gap = (above.0, above.3, above.2, below.1);
    let gap_rows: Vec<&Vec<&TextPiece>> = rows_within(rows, gap).collect();
    if gap_rows.len() > MAX_STACKED_GAP_ROWS {
        return None;
    }
    gap_rows
        .into_iter()
        .map(|row| {
            row_cells(row, above, &gutters).filter(|cells| keeps_labels(&upper.cells, cells))
        })
        .collect()
}

pub(super) fn keeps_column_kinds(table: &[Vec<String>], row: &[String]) -> bool {
    row.iter().enumerate().all(|(column, cell)| {
        let mut above = table
            .iter()
            .skip(1)
            .filter_map(|cells| cells.get(column))
            .filter(|cell| !cell.is_empty())
            .peekable();
        cell.is_empty()
            || above.peek().is_none()
            || is_numeric_cell(cell)
            || !above.all(|cell| is_numeric_cell(cell))
    })
}

pub(super) fn keeps_labels(table: &[Vec<String>], row: &[String]) -> bool {
    let labelled = table
        .iter()
        .filter(|cells| cells.first().is_some_and(|cell| !cell.is_empty()))
        .count();
    row.first().is_some_and(|cell| !cell.is_empty()) || labelled * 2 < table.len()
}

pub(super) fn extend_with_trailing_rows(table: &mut NativeTable, rows: &[Vec<&TextPiece>]) {
    let Some(mut bbox) = table.bbox else {
        return;
    };
    let Some(gutters) = table_gutters(table, rows) else {
        return;
    };
    let table_bottom = bbox.3;
    let below: Vec<&Vec<&TextPiece>> = rows
        .iter()
        .filter(|row| row_extent(row).0 >= table_bottom - SNAP)
        .collect();
    for (index, &row) in below.iter().enumerate().take(MAX_TRAILING_ROWS) {
        let (top, bottom) = row_extent(row);
        let size = text_size(row.iter().copied()).unwrap_or_default();
        if top - bbox.3 > size * MAX_ALIGNED_ROW_GAP_EM {
            return;
        }
        let continued = below.get(index + 1).is_some_and(|next| {
            row_extent(next).0 - bottom <= size * MAX_ALIGNED_ROW_GAP_EM
                && next.iter().all(|piece| piece.bbox.0 > gutters[0])
        });
        let crowded = rows.iter().any(|other| {
            let (other_top, other_bottom) = row_extent(other);
            let middle = (other_top + other_bottom) / 2.0;
            !std::ptr::eq(other, row)
                && bbox.3 < middle
                && middle <= bottom
                && other
                    .iter()
                    .any(|piece| piece.bbox.0 < bbox.2 && bbox.0 < piece.bbox.2)
        });
        if continued || crowded {
            return;
        }
        let Some(cells) = row_cells(row, bbox, &gutters) else {
            return;
        };
        let mut extended = table.cells.clone();
        extended.push(cells);
        let row = &extended[extended.len() - 1];
        if !keeps_labels(&table.cells, row)
            || !keeps_column_kinds(&table.cells, row)
            || lists_page_numbers(&extended)
        {
            return;
        }
        table.cells = extended;
        bbox.3 = bottom;
        table.bbox = Some(bbox);
    }
}

pub(super) fn add_where_free(tables: &mut Vec<NativeTable>, found: Vec<NativeTable>) {
    let taken: Vec<Bbox> = tables.iter().filter_map(|table| table.bbox).collect();
    tables.extend(found.into_iter().filter(|table| {
        table
            .bbox
            .is_some_and(|bbox| !taken.iter().any(|other| overlaps(bbox, *other)))
    }));
}

pub(super) fn add_widening(tables: &mut Vec<NativeTable>, found: Vec<NativeTable>) {
    for table in found {
        let Some(outer) = table.bbox else {
            continue;
        };
        let overlapping: Vec<usize> = (0..tables.len())
            .filter(|&index| tables[index].bbox.is_some_and(|bbox| overlaps(bbox, outer)))
            .collect();
        let widens = overlapping.iter().all(|&index| {
            let inner = &tables[index];
            inner.bbox.is_some_and(|bbox| contains(outer, bbox))
                && columns(inner) <= columns(&table)
                && inner.cells.len() < table.cells.len()
        });
        if !widens {
            continue;
        }
        for index in overlapping.into_iter().rev() {
            tables.remove(index);
        }
        tables.push(table);
    }
}
