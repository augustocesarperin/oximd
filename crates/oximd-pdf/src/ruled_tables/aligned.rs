//! Reads tables without rules from text that lines up in columns over several rows.

use super::*;

pub(super) const MAX_CLOSING_BLANK: f64 = 6.0;
pub(super) const MIN_ALIGNED_TABLE_ROWS: usize = 4;
pub(super) const MIN_ALIGNED_TABLE_CELLS: usize = 3;
pub(super) const MAX_ALIGNED_MEAN_CELL_WORDS: f64 = 3.0;
pub(super) const ALIGNED_TABLE_SCORE: f64 = 0.7;
pub(super) fn is_labelled(grid: &[Vec<String>]) -> bool {
    let has_word = |cell: &String| {
        cell.split(|ch: char| !ch.is_alphabetic())
            .any(|run| run.chars().count() >= 2)
    };
    let header = grid
        .first()
        .is_some_and(|row| row.iter().filter(|cell| has_word(cell)).count() * 2 >= row.len());
    let columns = grid.first().map_or(0, Vec::len);
    let label_column = (0..columns)
        .any(|col| grid.iter().filter(|row| has_word(&row[col])).count() * 2 >= grid.len());
    header || label_column
}

pub(super) fn aligned_tables(pieces: &[TextPiece]) -> Vec<NativeTable> {
    let page_pieces = pieces.iter().filter(|piece| is_visible(piece)).count();
    let rows = text_rows(pieces.iter().filter(|piece| is_visible(piece)).collect());
    let sized: Vec<(f64, Vec<f64>)> = rows
        .iter()
        .map(|row| {
            let size = text_size(row.iter().copied()).unwrap_or_default();
            (size, cell_starts(row, size))
        })
        .collect();
    let splits = |index: usize| sized[index].1.len() >= MIN_ALIGNED_TABLE_CELLS;
    let follows = |index: usize| {
        index > 0
            && row_extent(&rows[index]).0 - row_extent(&rows[index - 1]).1
                <= sized[index].0 * MAX_ALIGNED_ROW_GAP_EM
    };
    let mut tables = Vec::new();
    let mut index = 0;
    while index < rows.len() {
        if !splits(index) {
            index += 1;
            continue;
        }
        let start = index;
        while index + 1 < rows.len() && splits(index + 1) && follows(index + 1) {
            index += 1;
        }
        let end = index + 1;
        index = end;
        if end - start < MIN_ALIGNED_TABLE_ROWS
            || is_a_formula(&rows[start..end])
            || shares_a_page_gutter(&rows, &sized, start, end, follows)
        {
            continue;
        }
        let bbox = rows[start..end].iter().flatten().fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, piece| {
                (
                    b.0.min(piece.bbox.0 - TEXT_MARGIN),
                    b.1.min(piece.bbox.1 - TEXT_MARGIN),
                    b.2.max(piece.bbox.2 + TEXT_MARGIN),
                    b.3.max(piece.bbox.3 + TEXT_MARGIN),
                )
            },
        );
        let bbox = with_closing_blanks(bbox, pieces);
        tables.extend(
            table_in(
                bbox,
                false,
                pieces,
                page_pieces,
                MAX_ALIGNED_MEAN_CELL_WORDS,
                TableType::Aligned,
            )
            .filter(|table| is_labelled(&table.cells) && !is_book_index(&table.cells))
            .map(|table| NativeTable {
                score: table.score.min(ALIGNED_TABLE_SCORE),
                ..table
            }),
        );
    }
    tables
}

fn is_a_formula(rows: &[Vec<&TextPiece>]) -> bool {
    let letters = |math: bool| -> usize {
        let pieces = rows.iter().flatten().filter(|piece| piece.math == math);
        pieces.map(|piece| piece.text.chars().count()).sum()
    };
    letters(true) > letters(false)
}

pub(super) fn with_closing_blanks(bbox: Bbox, pieces: &[TextPiece]) -> Bbox {
    let right = pieces
        .iter()
        .filter(|piece| !is_visible(piece) && overlaps(piece.bbox, bbox))
        .map(|piece| piece.bbox.2)
        .fold(bbox.2, f64::max);
    (
        bbox.0,
        bbox.1,
        right.min(bbox.2 + MAX_CLOSING_BLANK),
        bbox.3,
    )
}

pub(super) fn shares_a_page_gutter(
    rows: &[Vec<&TextPiece>],
    sized: &[(f64, Vec<f64>)],
    start: usize,
    end: usize,
    follows: impl Fn(usize) -> bool,
) -> bool {
    let inner_starts: Vec<f64> = sized[start..end]
        .iter()
        .flat_map(|(_, starts)| starts.iter().skip(1).copied())
        .collect();
    let neighbours = [
        start.checked_sub(1).filter(|_| follows(start)),
        Some(end).filter(|&next| next < sized.len() && follows(next)),
    ];
    neighbours.into_iter().flatten().any(|neighbour| {
        let starts = &sized[neighbour].1;
        starts.len() == 2
            && !is_pair_of_titles(&rows[neighbour], starts)
            && inner_starts
                .iter()
                .any(|&inner| (inner - starts[1]).abs() <= SNAP)
    })
}

pub(super) fn is_pair_of_titles(row: &[&TextPiece], starts: &[f64]) -> bool {
    let text = cell_text(row.to_vec());
    let opens_lowercase = |piece: &&TextPiece| {
        let opening = piece.text.trim_start().chars().next();
        starts.contains(&piece.bbox.0) && opening.is_some_and(char::is_lowercase)
    };
    text.split_whitespace().count() as f64 <= 2.0 * MAX_ALIGNED_MEAN_CELL_WORDS
        && !text.contains(|ch: char| ch == ',' || ch.is_ascii_digit())
        && !row.iter().any(opens_lowercase)
}

pub(super) fn cell_starts(row: &[&TextPiece], size: f64) -> Vec<f64> {
    let mut spans: Vec<(f64, f64)> = row
        .iter()
        .filter(|piece| !piece.monospace)
        .map(|piece| (piece.bbox.0, piece.bbox.2))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(&(first_start, first_end)) = spans.first() else {
        return Vec::new();
    };
    let mut starts = vec![first_start];
    let mut reach = first_end;
    for &(start, end) in &spans[1..] {
        if start - reach >= size * MIN_GUTTER_EM {
            starts.push(start);
        }
        reach = reach.max(end);
    }
    starts
}
