use super::*;

pub(super) const MIN_BAND_PIECES: usize = 4;
pub(super) const MIN_ALIGNED_GUTTER_EM: f64 = 0.3;
pub(super) const MIN_ALIGNED_ROWS: usize = 3;
pub(super) const MIN_ALIGNED_ROW_SHARE: f64 = 0.6;
pub(super) const MAX_BAND_CODE_SHARE: f64 = 0.5;
pub(super) const MAX_BAND_CELL_WORDS: usize = 16;
pub(super) const MIN_COMPLETE_ROW_SHARE: f64 = 0.75;
pub(super) const MIN_BAND_OCCUPANCY: f64 = 0.5;
pub(super) const MAX_BAND_PAGE_SHARE: f64 = 0.6;
pub(super) const MIN_PAGE_REFERENCES: usize = 3;
pub(super) const MAX_SPANNING_HEADER_WORDS: usize = 10;
pub(super) const MAX_PAGE_NUMBER_DIGITS: usize = 4;
pub(super) const MIN_INDEX_ENTRY_SHARE: f64 = 0.6;
pub(super) const MAX_HEADER_ROWS: usize = 3;
pub(super) const MAX_FORM_LABEL_WORDS: usize = 4;
pub(super) const MIN_FORM_GUTTER_EM: f64 = 0.6;
pub(super) const INTERLOCKED_LINE_SHARE: f64 = 0.25;
pub(super) const SCRIPT_SIZE_SHARE: f64 = 0.9;
pub(super) const MAX_CENTRING_OFFSET: f64 = 0.2;
pub(super) const MAX_CELL_SIZE_DIFFERENCE: f64 = 0.05;
pub(super) fn is_numeric_cell(cell: &str) -> bool {
    cell.chars().any(|c| c.is_ascii_digit())
        && cell
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace() || ".,%+-−–()$€£¥*".contains(c))
}

pub(super) fn is_book_index(grid: &[Vec<String>]) -> bool {
    let entries: Vec<&str> = grid
        .iter()
        .flatten()
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .collect();
    let indexed = entries
        .iter()
        .filter(|entry| ends_in_page_numbers(entry))
        .count();
    entries.len() >= MIN_PAGE_REFERENCES
        && indexed as f64 >= entries.len() as f64 * MIN_INDEX_ENTRY_SHARE
}

pub(super) fn ends_in_page_numbers(entry: &str) -> bool {
    let term_end = entry
        .char_indices()
        .rfind(|&(_, ch)| !(ch.is_ascii_digit() || matches!(ch, ',' | ' ' | '-' | '–')))
        .map_or(0, |(at, ch)| at + ch.len_utf8());
    let pages = &entry[term_end..];
    term_end > 0
        && entry[..term_end].chars().any(char::is_alphabetic)
        && pages.split([',', ' ']).any(|page| {
            let page = page.trim_matches(['-', '–']);
            !page.is_empty() && page.len() <= MAX_PAGE_NUMBER_DIGITS && page.parse::<u32>().is_ok()
        })
}

pub(super) fn lists_page_numbers(grid: &[Vec<String>]) -> bool {
    let columns = grid.first().map_or(0, Vec::len);
    let entries = |col: usize| {
        grid.iter()
            .map(move |row| row[col].trim())
            .filter(|cell| !cell.is_empty())
    };
    let counts_pages = |col: usize| {
        let pages: Option<Vec<u32>> = entries(col)
            .map(|cell| {
                (cell.len() <= MAX_PAGE_NUMBER_DIGITS)
                    .then(|| cell.parse().ok())
                    .flatten()
            })
            .collect();
        pages.is_some_and(|pages| {
            pages.len() >= MIN_PAGE_REFERENCES
                && pages.first() < pages.last()
                && pages.windows(2).all(|pair| pair[0] <= pair[1])
        })
    };
    let holds_titles = |col: usize| !entries(col).any(is_numeric_cell);
    let titles_beside_pages = columns > 0
        && columns.is_multiple_of(2)
        && (0..columns)
            .step_by(2)
            .all(|col| holds_titles(col) && counts_pages(col + 1));
    titles_beside_pages
        || columns == 2 && counts_pages(0) && holds_titles(1)
        || columns > 2 && counts_pages(columns - 1) && (1..columns - 1).all(holds_titles)
}

fn is_a_marked_list(grid: &[Vec<String>]) -> bool {
    let is_mark = |ch: char| is_bullet_glyph(ch) || ch.is_ascii_digit() || matches!(ch, '.' | ')');
    let marks = || {
        grid.iter()
            .filter(|row| filled(row) == 2)
            .map(|row| row[0].as_str())
    };
    grid.first().is_some_and(|row| row.len() == 2)
        && marks().any(|mark| mark.contains(is_bullet_glyph))
        && marks().all(|mark| mark.chars().all(is_mark))
}

pub(super) fn row_extent(row: &[&TextPiece]) -> (f64, f64) {
    row.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(top, bottom), piece| (top.min(piece.bbox.1), bottom.max(piece.bbox.3)),
    )
}

pub(super) fn table_in(
    bbox: Bbox,
    header_ruled_off: bool,
    pieces: &[TextPiece],
    page_pieces: usize,
    max_mean_words: f64,
    table_type: &'static str,
) -> Option<NativeTable> {
    let inside: Vec<&TextPiece> = pieces
        .iter()
        .filter(|piece| {
            let (x, y) = center(piece.bbox);
            bbox.0 <= x && x <= bbox.2 && bbox.1 <= y && y <= bbox.3
        })
        .collect();
    let visible = inside.iter().filter(|piece| is_visible(piece)).count();
    if visible < MIN_BAND_PIECES || visible as f64 > page_pieces as f64 * MAX_BAND_PAGE_SHARE {
        return None;
    }
    let chars = |piece: &&TextPiece| piece.text.chars().filter(|ch| !ch.is_whitespace()).count();
    let code_chars: usize = inside
        .iter()
        .filter(|piece| piece.monospace)
        .map(chars)
        .sum();
    let all_chars: usize = inside.iter().map(chars).sum();
    if code_chars as f64 > all_chars as f64 * MAX_BAND_CODE_SHARE {
        return None;
    }
    let mut rows: Vec<Vec<&TextPiece>> = text_rows(inside)
        .into_iter()
        .filter(|row| row.iter().any(|piece| is_visible(piece)))
        .collect();
    if rows.len() < 2 {
        return None;
    }
    let size = text_size(rows.iter().flatten().copied())?;
    let mut bbox = bbox;
    if let Some(note) = closing_note(&rows, size) {
        bbox.3 = (row_extent(&rows[note - 1]).1 + row_extent(&rows[note]).0) / 2.0;
        rows.truncate(note);
    }
    if rows[1..].iter().any(|row| is_numbered_caption(row, size)) {
        return None;
    }
    let runs: Vec<_> = rows.iter().map(|row| unbroken_runs(row, size)).collect();
    let left = rows
        .iter()
        .flatten()
        .filter(|p| is_visible(p))
        .map(|p| p.bbox.0)
        .fold(f64::MAX, f64::min);
    let labels: Vec<_> = runs
        .iter()
        .map(|row| {
            header_ruled_off
                && row.len() == 1
                && row[0].iter().any(|p| (p.bbox.0 - left).abs() <= SNAP)
                && words(&[cell_text(row[0].clone())]).count() <= MAX_SPANNING_HEADER_WORDS
        })
        .collect();
    let measures = header_ruled_off
        .then(|| measurement_gutters(&rows, &runs, size))
        .flatten();
    let gutters = grouped_value_gutters(&rows, &labels, size)
        .into_iter()
        .chain(body_gutters(&rows, size))
        .chain(measures.iter().cloned())
        .max_by_key(Vec::len);
    let gutters = gutters.or_else(|| {
        header_ruled_off
            .then(|| form_gutters(&rows, size))
            .flatten()
    })?;
    let measured = measures.as_ref() == Some(&gutters);
    let header = measured.then(|| paired_headings(&runs, &gutters)).flatten();
    let skip = if header.is_some() { 2 } else { 0 };
    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    grid.extend(header);
    for (i, (row, label)) in runs.into_iter().zip(labels).enumerate().skip(skip) {
        let mut cells: Vec<Vec<&TextPiece>> = vec![Vec::new(); gutters.len() + 1];
        if measured && is_section_label(&rows, i, &row, &gutters, size) {
            cells[0].extend(&rows[i]);
        } else {
            for run in row {
                let (left, right) = run_extent(&run);
                let anchor = if label { left } else { (left + right) / 2.0 };
                cells[gutters.partition_point(|&gutter| gutter < anchor)].extend(run);
            }
        }
        grid.push(cells.into_iter().map(cell_text).collect());
    }
    put_titles_over_their_values(&mut grid);
    let filled: Vec<usize> = grid
        .iter()
        .flatten()
        .filter(|cell| !cell.is_empty())
        .map(|cell| cell.split_whitespace().count())
        .collect();
    let columns = grid[0].len();
    let mean_words = filled.iter().sum::<usize>() as f64 / filled.len().max(1) as f64;
    let every_column_used = (0..columns).all(|col| grid.iter().any(|row| !row[col].is_empty()));
    let complete_rows = grid
        .iter()
        .filter(|row| row.iter().filter(|cell| !cell.is_empty()).count() >= 2)
        .count();
    let rows_fill_columns = complete_rows as f64 >= grid.len() as f64 * MIN_COMPLETE_ROW_SHARE
        && filled.len() as f64 >= (grid.len() * columns) as f64 * MIN_BAND_OCCUPANCY;
    let blank_form = header_ruled_off
        && grid.len() > MIN_ALIGNED_ROWS
        && grid[0].iter().all(|cell| !cell.is_empty())
        && grid[1..].iter().all(|row| {
            row.iter().filter(|cell| !cell.is_empty()).count() == 1
                && row[0].split_whitespace().count() <= MAX_FORM_LABEL_WORDS
        });
    bbox.1 = bbox.1.min(row_extent(&rows[0]).0);
    bbox.3 = bbox.3.max(row_extent(rows.last()?).1);
    (every_column_used
        && (rows_fill_columns || blank_form)
        && (columns > 2 || header_ruled_off)
        && !lists_page_numbers(&grid)
        && !is_a_marked_list(&grid)
        && mean_words <= max_mean_words
        && filled.iter().all(|&words| words <= MAX_BAND_CELL_WORDS))
    .then(|| {
        let cells = join_wrapped_rows(grid);
        NativeTable {
            bbox: Some(bbox),
            score: grid_support(&cells),
            cells,
            table_type,
        }
    })
}

pub(super) fn grid_support(grid: &[Vec<String>]) -> f64 {
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    let slots = width * grid.len();
    let supported = grid
        .iter()
        .flatten()
        .filter(|cell| {
            if cell.trim().is_empty() {
                return false;
            }
            let mut values = cell
                .split_whitespace()
                .filter(|s| s.contains(['.', ',', '%']) && is_numeric_cell(s));
            let Some(first) = values.next() else {
                return true;
            };
            let Some(second) = values.next() else {
                return true;
            };
            !(first.ends_with('%') && second.ends_with('%')
                || cell.split_whitespace().all(is_numeric_cell))
        })
        .count();
    supported as f64 / slots.max(1) as f64
}

pub(super) fn run_extent(run: &[&TextPiece]) -> (f64, f64) {
    run.iter().fold((f64::MAX, f64::MIN), |(left, right), p| {
        (left.min(p.bbox.0), right.max(p.bbox.2))
    })
}

fn is_section_label(
    rows: &[Vec<&TextPiece>],
    i: usize,
    runs: &[Vec<&TextPiece>],
    gutters: &[f64],
    size: f64,
) -> bool {
    let numeric = |row: usize| rows[row].iter().any(|p| is_numeric_cell(p.text.trim()));
    if i == 0 || i + 1 >= rows.len() || numeric(i) || !numeric(i - 1) || !numeric(i + 1) {
        return false;
    }
    let (left, right) = run_extent(&rows[i]);
    gutters.iter().any(|&x| left < x && x < right)
        && rows[i]
            .iter()
            .any(|p| p.text.chars().any(char::is_alphabetic))
        && runs
            .windows(2)
            .all(|pair| run_extent(&pair[1]).0 - run_extent(&pair[0]).1 < size * MIN_FORM_GUTTER_EM)
}

fn measurement_gutters(
    rows: &[Vec<&TextPiece>],
    runs: &[Vec<Vec<&TextPiece>>],
    size: f64,
) -> Option<Vec<f64>> {
    let values: Vec<_> = rows
        .iter()
        .zip(runs)
        .filter(|(_, line)| {
            line.len() >= 3
                && line
                    .iter()
                    .filter(|run| run.iter().any(|p| is_numeric_cell(p.text.trim())))
                    .nth(1)
                    .is_some()
        })
        .map(|(row, _)| row.clone())
        .collect();
    if values.len() < MIN_ALIGNED_ROWS {
        return None;
    }
    let gutters = column_gutters(&values, size)?;
    if gutters.len() < 2 {
        return None;
    }
    let complete = values
        .iter()
        .filter(|row| {
            let mut occupied = vec![false; gutters.len() + 1];
            for piece in row.iter().filter(|p| is_visible(p)) {
                occupied[gutters.partition_point(|&x| x < center(piece.bbox).0)] = true;
            }
            occupied.iter().all(|&used| used)
        })
        .count();
    (complete >= MIN_ALIGNED_ROWS && complete as f64 >= values.len() as f64 * MIN_ALIGNED_ROW_SHARE)
        .then_some(gutters)
}

fn paired_headings(runs: &[Vec<Vec<&TextPiece>>], gutters: &[f64]) -> Option<Vec<String>> {
    let [top, sub, ..] = runs else {
        return None;
    };
    if top
        .iter()
        .chain(sub)
        .flatten()
        .any(|p| is_numeric_cell(p.text.trim()))
    {
        return None;
    }
    let mut result = vec![String::new(); gutters.len() + 1];
    let mut children = sub.iter().peekable();
    let mut spanning = false;
    for parent in top {
        let (left, right) = run_extent(parent);
        let title = cell_text(parent.clone());
        let mut covered = 0;
        while let Some(child) = children.peek().copied() {
            let (a, b) = run_extent(child);
            let x = (a + b) / 2.0;
            if x < left - SNAP {
                return None;
            }
            if x > right + SNAP {
                break;
            }
            children.next();
            let slot = &mut result[gutters.partition_point(|&g| g < x)];
            if !slot.is_empty() {
                return None;
            }
            *slot = format!("{title} / {}", cell_text(child.clone()));
            covered += 1;
        }
        if covered == 0 {
            let slot = &mut result[gutters.partition_point(|&g| g < (left + right) / 2.0)];
            if !slot.is_empty() {
                return None;
            }
            *slot = title;
        }
        spanning |= covered > 1;
    }
    (spanning && children.next().is_none()).then_some(result)
}

pub(super) fn put_titles_over_their_values(grid: &mut [Vec<String>]) {
    if grid[0].len() <= 2 || grid[0].iter().any(|cell| is_numeric_cell(cell)) {
        return;
    }
    let mut col = 0;
    while col + 1 < grid[0].len() {
        let heads = |title: usize, values: usize| {
            grid.iter().enumerate().all(|(row, cells)| {
                cells[title].is_empty() == (row > 0) && cells[values].is_empty() == (row == 0)
            })
        };
        if heads(col, col + 1) || heads(col + 1, col) {
            for row in grid.iter_mut() {
                let beside = row.remove(col + 1);
                row[col].push_str(&beside);
            }
        }
        col += 1;
    }
}

pub(super) fn unbroken_runs<'p>(
    row: &[&'p TextPiece<'p>],
    size: f64,
) -> Vec<Vec<&'p TextPiece<'p>>> {
    let mut pieces = row.to_vec();
    pieces.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    let mut runs: Vec<Vec<&TextPiece>> = Vec::new();
    let mut reach = f64::MIN;
    for piece in pieces {
        match runs.last_mut() {
            Some(run) if piece.bbox.0 - reach < size * MIN_ALIGNED_GUTTER_EM => run.push(piece),
            _ => runs.push(vec![piece]),
        }
        reach = reach.max(piece.bbox.2);
    }
    runs
}

fn closing_note(rows: &[Vec<&TextPiece>], size: f64) -> Option<usize> {
    let note = rows.iter().position(|row| {
        let text = cell_text(row.clone());
        let label = text.split_once(':').map_or("", |(label, _)| label);
        ["note", "notes", "source", "sources"]
            .iter()
            .any(|word| label.eq_ignore_ascii_case(word))
    })?;
    let runs_across = |row: &Vec<&TextPiece>| unbroken_runs(row, size).len() == 1;
    (note >= MIN_ALIGNED_ROWS && rows[note..].iter().all(runs_across)).then_some(note)
}

pub(super) fn is_numbered_caption(row: &[&TextPiece], size: f64) -> bool {
    let text = cell_text(row.to_vec());
    let numbered = text
        .split_whitespace()
        .nth(1)
        .is_some_and(|label| label.starts_with(|ch: char| ch.is_ascii_digit()));
    numbered
        && text.starts_with(char::is_uppercase)
        && opens_a_caption(&text)
        && cell_starts(row, size).len() == 1
}

pub(super) fn join_wrapped_rows(grid: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let labelled = grid
        .iter()
        .filter(|row| row.first().is_some_and(|cell| !cell.is_empty()))
        .count();
    if labelled * 2 <= grid.len() {
        return grid;
    }
    let mut joined: Vec<Vec<String>> = Vec::with_capacity(grid.len());
    for row in grid {
        let wraps = joined.len() > 1
            && joined.last().is_some_and(|above: &Vec<String>| {
                row.first().is_some_and(String::is_empty)
                    && filled(&row) > 0
                    && 2 * filled(&row) <= filled(above)
                    && row
                        .iter()
                        .zip(above)
                        .all(|(cell, above)| cell.is_empty() || !above.is_empty())
            });
        match joined.last_mut() {
            Some(above) if wraps => {
                for (target, cell) in above.iter_mut().zip(row) {
                    if cell.is_empty() {
                        continue;
                    }
                    if !target.ends_with(['-', '\u{2010}']) {
                        target.push(' ');
                    }
                    target.push_str(&cell);
                }
            }
            _ => joined.push(row),
        }
    }
    joined
}

pub(super) fn text_rows<'p>(pieces: Vec<&'p TextPiece<'p>>) -> Vec<Vec<&'p TextPiece<'p>>> {
    let lines = text_lines(pieces);
    let mut rows: Vec<Vec<&TextPiece>> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let taken = match &lines[index..] {
            [above, middle, below, ..] if centered_between(above, middle, below) => 3,
            _ => 1,
        };
        rows.push(lines[index..index + taken].concat());
        index += taken;
    }
    rows
}

pub(super) fn text_lines<'p>(mut pieces: Vec<&'p TextPiece<'p>>) -> Vec<Vec<&'p TextPiece<'p>>> {
    pieces.sort_by(|a, b| center(a.bbox).1.total_cmp(&center(b.bbox).1));
    let mut lines: Vec<Vec<&TextPiece>> = Vec::new();
    for piece in pieces {
        match lines.last_mut() {
            Some(line) if same_line(line[0], piece) => line.push(piece),
            _ => lines.push(vec![piece]),
        }
    }
    join_script_lines(&mut lines);
    lines
}

pub(super) fn join_script_lines(lines: &mut Vec<Vec<&TextPiece>>) {
    let mut index = 0;
    while index < lines.len() {
        let marks = &lines[index];
        let host = [index.checked_sub(1), Some(index + 1)]
            .into_iter()
            .flatten()
            .filter(|&host| host < lines.len() && marks.iter().any(|mark| is_visible(mark)))
            .find(|&host| {
                marks.iter().filter(|mark| is_visible(mark)).all(|mark| {
                    lines[host]
                        .iter()
                        .any(|text| mark.size < text.size && script_of(mark, text))
                })
            });
        match host {
            Some(host) => {
                let marks = std::mem::take(&mut lines[index]);
                lines[host].extend(marks);
                lines.remove(index);
            }
            None => index += 1,
        }
    }
}

pub(super) fn centered_between(
    above: &[&TextPiece],
    middle: &[&TextPiece],
    below: &[&TextPiece],
) -> bool {
    let middle_of = |line: &[&TextPiece]| {
        let (top, bottom) = row_extent(line);
        (top + bottom) / 2.0
    };
    let height = middle
        .iter()
        .map(|piece| piece.bbox.3 - piece.bbox.1)
        .fold(0.0, f64::max);
    let midway = (middle_of(above) + middle_of(below)) / 2.0;
    let size_of = |line: &[&TextPiece]| line.iter().map(|piece| piece.size).fold(0.0, f64::max);
    let same_size = |line: &[&TextPiece]| {
        (size_of(line) - size_of(middle)).abs() <= size_of(middle) * MAX_CELL_SIZE_DIFFERENCE
    };
    same_size(above)
        && same_size(below)
        && (middle_of(middle) - midway).abs() <= height * MAX_CENTRING_OFFSET
        && interlocks(above, middle)
        && interlocks(middle, below)
        && shares_columns(above, below)
        && !shares_columns(above, middle)
        && !shares_columns(middle, below)
}

pub(super) fn shares_columns(a: &[&TextPiece], b: &[&TextPiece]) -> bool {
    full_size(a).any(|first| {
        full_size(b).any(|second| first.bbox.0 < second.bbox.2 && second.bbox.0 < first.bbox.2)
    })
}

pub(super) fn full_size<'l>(
    line: &'l [&'l TextPiece<'l>],
) -> impl Iterator<Item = &'l TextPiece<'l>> {
    let size = line.iter().map(|piece| piece.size).fold(0.0, f64::max);
    line.iter()
        .copied()
        .filter(move |piece| piece.size >= size * SCRIPT_SIZE_SHARE)
}

pub(super) fn interlocks(above: &[&TextPiece], below: &[&TextPiece]) -> bool {
    let bottom = above
        .iter()
        .map(|piece| piece.bbox.3)
        .fold(f64::MIN, f64::max);
    let top = below
        .iter()
        .map(|piece| piece.bbox.1)
        .fold(f64::MAX, f64::min);
    let height = below
        .iter()
        .map(|piece| piece.bbox.3 - piece.bbox.1)
        .fold(0.0, f64::max);
    bottom - top >= height * INTERLOCKED_LINE_SHARE
}

pub(super) fn is_visible(piece: &TextPiece) -> bool {
    !piece.text.trim().is_empty()
}

pub(super) fn form_gutters(rows: &[Vec<&TextPiece>], size: f64) -> Option<Vec<f64>> {
    let (header, body) = rows.split_first()?;
    let mut header: Vec<&TextPiece> = header
        .iter()
        .copied()
        .filter(|piece| is_visible(piece))
        .collect();
    header.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    let gutters: Vec<f64> = header
        .windows(2)
        .filter(|pair| pair[1].bbox.0 - pair[0].bbox.2 >= size * MIN_FORM_GUTTER_EM)
        .map(|pair| (pair[0].bbox.2 + pair[1].bbox.0) / 2.0)
        .collect();
    let first = *gutters.first()?;
    body.iter()
        .flatten()
        .all(|piece| piece.bbox.2 < first)
        .then_some(gutters)
}

/// A group label spanning multiple columns is part of the output, but not
/// evidence against the gutter shared by the rows of values.
fn grouped_value_gutters(rows: &[Vec<&TextPiece>], labels: &[bool], size: f64) -> Option<Vec<f64>> {
    let data = labels.iter().filter(|&&label| !label).count();
    if data == rows.len()
        || data < MIN_ALIGNED_ROWS
        || (data as f64) < rows.len() as f64 * MIN_COMPLETE_ROW_SHARE
    {
        return None;
    }
    let values: Vec<_> = rows
        .iter()
        .zip(labels)
        .filter(|(_, label)| !**label)
        .map(|(row, _)| row.clone())
        .collect();
    column_gutters(&values, size)
}

pub(super) fn body_gutters(rows: &[Vec<&TextPiece>], size: f64) -> Option<Vec<f64>> {
    let mut best = column_gutters(rows, size);
    for header_rows in 1..=MAX_HEADER_ROWS.min(rows.len() - 1) {
        let header = cell_text(rows[header_rows - 1].clone());
        let body = &rows[header_rows..];
        if header.split_whitespace().count() > MAX_SPANNING_HEADER_WORDS
            || (best.is_some() && body.len() < MIN_ALIGNED_ROWS)
        {
            break;
        }
        if let Some(gutters) = column_gutters(body, size) {
            if best.as_ref().is_none_or(|best| gutters.len() > best.len()) {
                best = Some(gutters);
            }
        }
    }
    best
}

pub(super) fn column_gutters(rows: &[Vec<&TextPiece>], size: f64) -> Option<Vec<f64>> {
    let mut spans: Vec<(f64, f64)> = rows
        .iter()
        .flatten()
        .filter(|piece| is_visible(piece))
        .map(|piece| (piece.bbox.0, piece.bbox.2))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gutters = Vec::new();
    let mut reach = spans.first()?.1;
    for &(start, end) in &spans[1..] {
        let gap = start - reach;
        let wide = gap >= size * MIN_GUTTER_EM;
        if wide || gap >= size * MIN_ALIGNED_GUTTER_EM && starts_a_column(rows, start, size) {
            gutters.push((reach + start) / 2.0);
        }
        reach = reach.max(end);
    }
    (!gutters.is_empty()).then_some(gutters)
}

pub(super) fn starts_a_column(rows: &[Vec<&TextPiece>], left: f64, size: f64) -> bool {
    let first_runs: Vec<(Bbox, bool)> = rows
        .iter()
        .filter_map(|row| {
            let mut pieces: Vec<_> = row
                .iter()
                .copied()
                .filter(|p| is_visible(p) && p.bbox.0 >= left - SNAP)
                .collect();
            pieces.sort_unstable_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
            let (first, rest) = pieces.split_first()?;
            if first.monospace {
                return None;
            }
            let mut bounds = first.bbox;
            for piece in rest {
                if piece.bbox.0 - bounds.2 >= size * MIN_ALIGNED_GUTTER_EM {
                    break;
                }
                bounds.2 = bounds.2.max(piece.bbox.2);
            }
            Some((bounds, is_numeric_cell(first.text.trim())))
        })
        .collect();
    let figures: Vec<_> = first_runs
        .iter()
        .filter_map(|(bbox, numeric)| numeric.then_some(*bbox))
        .collect();
    let fills_enough_rows = |aligned: usize| {
        aligned >= MIN_ALIGNED_ROWS && aligned as f64 >= rows.len() as f64 * MIN_ALIGNED_ROW_SHARE
    };
    let starts_here = |start: f64| (start - left).abs() <= SNAP;
    let figures_share = |edge: fn(Bbox) -> f64| {
        let mut edges: Vec<f64> = figures.iter().copied().map(edge).collect();
        edges.sort_by(f64::total_cmp);
        let Some(&median) = edges.get(edges.len() / 2) else {
            return false;
        };
        let aligned = figures
            .iter()
            .filter(|&&figure| (edge(figure) - median).abs() <= SNAP)
            .count();
        fills_enough_rows(aligned)
            && first_runs
                .iter()
                .any(|(bbox, _)| starts_here(bbox.0) && (edge(*bbox) - median).abs() <= SNAP)
    };
    let starting_here = first_runs
        .iter()
        .filter(|(bbox, _)| starts_here(bbox.0))
        .count();
    fills_enough_rows(starting_here)
        || figures_share(|bbox| bbox.2)
        || figures_share(|bbox| center(bbox).0)
}

pub(super) fn text_size<'p>(pieces: impl Iterator<Item = &'p TextPiece<'p>>) -> Option<f64> {
    weighted_median(pieces.map(|piece| (piece.size, piece.text.chars().count())))
}

pub(super) fn cell_text(mut pieces: Vec<&TextPiece>) -> String {
    pieces.sort_by(|a, b| {
        center(a.bbox)
            .1
            .total_cmp(&center(b.bbox).1)
            .then(a.bbox.0.total_cmp(&b.bbox.0))
    });
    let mut lines: Vec<Vec<&TextPiece>> = Vec::new();
    for piece in pieces {
        match lines.last_mut() {
            Some(line)
                if same_line(line[0], piece)
                    || line.iter().any(|other| script_of(other, piece)) =>
            {
                line.push(piece)
            }
            _ => lines.push(vec![piece]),
        }
    }
    let mut text = String::new();
    for mut line in lines {
        line.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
        let word_gaps = WordGaps::new(
            line[0].size,
            line.iter().map(|piece| piece.text),
            line.windows(2).map(|pair| pair[1].bbox.0 - pair[0].bbox.2),
            false,
        );
        let mut previous: Option<&TextPiece> = None;
        for piece in line {
            let separate = match previous {
                Some(previous) => {
                    word_gaps.separates(piece.bbox.0 - previous.bbox.2, &text, piece.text)
                }
                None if text.ends_with(['-', '\u{2010}', '\u{AD}']) => {
                    text.push('\n');
                    false
                }
                None => !text.is_empty(),
            };
            if separate {
                text.push(' ');
            }
            text.push_str(piece.text);
            previous = Some(piece);
        }
    }
    text.split('\n')
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn same_line(a: &TextPiece, b: &TextPiece) -> bool {
    let height = (a.bbox.3 - a.bbox.1).min(b.bbox.3 - b.bbox.1);
    (center(a.bbox).1 - center(b.bbox).1).abs() <= height / 2.0
}

pub(super) fn script_of(a: &TextPiece, b: &TextPiece) -> bool {
    let (small, large) = if a.size < b.size { (a, b) } else { (b, a) };
    let gap = small.bbox.0 - large.bbox.2;
    small.size <= large.size * SCRIPT_MAX_SIZE_RATIO
        && small.bbox.1 < large.bbox.3
        && small.bbox.3 > large.bbox.1
        && (-SCRIPT_GAP_EM..=SCRIPT_GAP_EM).contains(&(gap / large.size))
}

pub(super) const SCRIPT_GAP_EM: f64 = 0.15;
