use super::*;

struct CellLine<'p> {
    pieces: Vec<&'p TextPiece<'p>>,
    text: String,
    middle: f64,
    height: f64,
    width: f64,
    room_above: f64,
}

impl<'p> CellLine<'p> {
    fn of(pieces: Vec<&'p TextPiece<'p>>) -> Option<Self> {
        let visible: Vec<&TextPiece> = pieces.iter().copied().filter(|p| is_visible(p)).collect();
        let first = full_size(&visible).next()?;
        let (start, end) = run_extent(&visible);
        Some(Self {
            text: cell_text(pieces.clone()),
            middle: center(first.bbox).1,
            height: piece_height(first),
            width: end - start,
            room_above: f64::INFINITY,
            pieces,
        })
    }

    fn is_beside(&self, row: f64) -> bool {
        (self.middle - row).abs() <= self.height / 2.0
    }

    fn is_broken_off(&self) -> bool {
        let first_word = self.text.split_whitespace().next().unwrap_or_default();
        let letter = self.width / self.text.chars().count() as f64;
        letter * (first_word.chars().count() + 1) as f64 > self.room_above
    }

    fn is_cut_short(&self) -> bool {
        self.text.ends_with(['-', '–', '−', '+', ',', '(', '/'])
    }

    fn room_left(&self, widest: f64) -> f64 {
        if self.text.ends_with("..") || self.text.ends_with(". .") {
            f64::INFINITY
        } else if self.is_cut_short() {
            0.0
        } else {
            widest - self.width
        }
    }

    fn is_a_word_of_code(&self) -> bool {
        !self.text.contains(' ') && self.pieces.iter().all(|piece| piece.monospace)
    }

    fn is_an_entry(&self) -> bool {
        let without_remark = self.text.split(" (").next().unwrap_or_default();
        let is_whole = is_numeric_cell(without_remark) || self.is_a_word_of_code();
        !self.text.contains(char::is_alphanumeric) || is_whole && !self.is_cut_short()
    }

    fn goes_on(&self) -> bool {
        self.is_broken_off() && self.text.starts_with(char::is_lowercase)
    }

    fn begins(&self) -> bool {
        let may_go_on = self.is_broken_off() && self.is_a_word_of_code();
        let is_a_remark = self.text.starts_with(['(', '[']);
        !self.goes_on() && !may_go_on && !is_a_remark
    }
}

type Column<'p> = Vec<CellLine<'p>>;

pub(super) fn split_unruled_rows<'p>(
    band: Vec<Vec<&'p TextPiece<'p>>>,
    xs: &[f64],
    ruled_bands: usize,
) -> Cells<'p> {
    let columns: Vec<Column> = band
        .iter()
        .zip(xs.windows(2))
        .map(|(cell, sides)| lines_of(cell, sides[1] - sides[0]))
        .collect();
    let rows = rows_of_every_column(&columns, ruled_bands).or_else(|| rows_of_entries(&columns));
    match rows {
        Some(rows) => part(&columns, rows),
        None => vec![band],
    }
}

fn lines_of<'p>(cell: &[&'p TextPiece<'p>], cell_width: f64) -> Column<'p> {
    let mut lines: Column = text_lines(cell.to_vec())
        .into_iter()
        .filter_map(CellLine::of)
        .collect();
    let margins = text_size(cell.iter().copied()).unwrap_or_default();
    for next in 1..lines.len() {
        lines[next].room_above = lines[next - 1].room_left(cell_width - margins);
    }
    lines
}

fn rows_of_entries(columns: &[Column]) -> Option<Vec<f64>> {
    let mut entries: Vec<&CellLine> = columns
        .iter()
        .filter(|lines| lists_entries(lines))
        .flatten()
        .collect();
    entries.sort_by(|a, b| a.middle.total_cmp(&b.middle));
    entries.dedup_by(|next, above| {
        let begins = |line: &CellLine| line.is_beside(next.middle) && line.begins();
        next.is_beside(above.middle) || !columns.iter().flatten().any(begins)
    });
    let rows: Vec<f64> = entries.iter().map(|line| line.middle).collect();

    let filled = columns.iter().filter(|lines| !lines.is_empty()).count();
    let is_told = |&&row: &&f64| {
        let is_its_own = |line: &CellLine| line.is_beside(row) && !line.goes_on();
        let told_by = columns.iter().filter(|lines| lines.iter().any(is_its_own));
        told_by.count() >= filled.min(2)
    };
    (rows.iter().filter(is_told).count() >= 2).then_some(rows)
}

fn lists_entries(lines: &Column) -> bool {
    let entries = lines.iter().filter(|line| line.is_an_entry()).count();
    entries >= 2 && entries * 2 > lines.len()
}

fn rows_of_every_column(columns: &[Column], ruled_bands: usize) -> Option<Vec<f64>> {
    let mut filled = columns.iter().filter(|lines| !lines.is_empty());
    let rows: Vec<f64> = filled.next()?.iter().map(|line| line.middle).collect();
    let others: Vec<&Column> = filled.collect();
    let is_in_every_column = |&row: &f64| others.iter().all(|lines| has_line_beside(lines, row));
    (rows.len() > ruled_bands && !others.is_empty() && rows.iter().all(is_in_every_column))
        .then_some(rows)
}

fn has_line_beside(lines: &Column, row: f64) -> bool {
    lines.iter().any(|line| line.is_beside(row))
}

fn part<'p>(columns: &[Column<'p>], mut rows: Vec<f64>) -> Cells<'p> {
    let first = columns.iter().position(|lines| !lines.is_empty());
    let stand_for_all: Vec<bool> = columns
        .iter()
        .enumerate()
        .map(|(col, lines)| stands_for_all(lines, &rows, Some(col) == first))
        .collect();
    if let Some(col) = first.filter(|&col| !stand_for_all[col]) {
        let titles = titles_in(&columns[col], &rows);
        rows.extend(titles);
        rows.sort_by(f64::total_cmp);
    }

    let mut cells: Cells = vec![vec![Vec::new(); columns.len()]; rows.len()];
    for (col, lines) in columns.iter().enumerate() {
        let ends: Vec<f64> = rows
            .windows(2)
            .map(|pair| end_of_row(pair[0], lines, pair[1]))
            .collect();
        for line in lines {
            let row = ends.partition_point(|&end| end < line.middle);
            let its_rows = if stand_for_all[col] {
                0..rows.len()
            } else {
                row..row + 1
            };
            for row in its_rows {
                cells[row][col].extend(&line.pieces);
            }
        }
    }
    cells
}

fn stands_for_all(lines: &Column, rows: &[f64], is_first_column: bool) -> bool {
    let ([top, .., bottom], Some(first), Some(last)) = (rows, lines.first(), lines.last()) else {
        return false;
    };
    let middle = (first.middle + last.middle) / 2.0;
    let is_midway = (middle - (top + bottom) / 2.0).abs() <= first.height / 2.0;
    let beside = rows
        .iter()
        .filter(|&&row| has_line_beside(lines, row))
        .count();
    is_midway && beside <= usize::from(is_first_column)
}

fn titles_in(lines: &Column, rows: &[f64]) -> Vec<f64> {
    let is_title =
        |line: &&CellLine| !line.is_broken_off() && !rows.iter().any(|&row| line.is_beside(row));
    lines
        .iter()
        .filter(is_title)
        .map(|line| line.middle)
        .collect()
}

fn end_of_row(row: f64, lines: &Column, next: f64) -> f64 {
    let between = lines
        .iter()
        .map(|line| line.middle)
        .filter(|&middle| row < middle && middle < next);
    let stops: Vec<f64> = std::iter::once(row)
        .chain(between)
        .chain(std::iter::once(next))
        .collect();
    let gap = |pair: &&[f64]| pair[1] - pair[0];
    stops
        .windows(2)
        .max_by(|a, b| gap(a).total_cmp(&gap(b)))
        .map_or(row, |pair| pair[0])
}
