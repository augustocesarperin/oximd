mod aligned;
mod bands;
mod boxes;
mod diagrams;
mod grids;
mod headed;
mod rulings;
mod text;
mod unruled_rows;

use super::*;

fn sized(text: &str, bbox: Bbox, size: f64) -> TextPiece<'_> {
    TextPiece {
        bbox,
        text,
        size,
        monospace: false,
        math: false,
        sideways: None,
    }
}

fn ruling(pos: f64, start: f64, end: f64) -> Ruling {
    Ruling { pos, start, end }
}

fn table_from_grid(hs: &[Ruling], vs: &[Ruling], pieces: &[TextPiece]) -> Option<PdfTable> {
    grid_table(hs, vs, pieces, false, None)
}

fn spans(rulings: &[Ruling]) -> Vec<(f64, f64)> {
    rulings.iter().map(|r| (r.start, r.end)).collect()
}

fn piece(text: &str, x: f64, y: f64) -> TextPiece<'_> {
    let width = text.chars().count() as f64 * 5.0;
    TextPiece {
        bbox: (x, y, x + width, y + 10.0),
        text,
        size: 10.0,
        monospace: false,
        math: false,
        sideways: None,
    }
}

fn with_prose_below(pieces: Vec<TextPiece<'static>>) -> Vec<TextPiece<'static>> {
    with_prose_below_from(pieces, 220.0)
}

fn with_prose_below_from(mut pieces: Vec<TextPiece<'static>>, top: f64) -> Vec<TextPiece<'static>> {
    for line in 0..24 {
        pieces.push(piece(
            "plain running text of the page",
            50.0,
            top + 14.0 * line as f64,
        ));
    }
    pieces
}

fn grid_pieces(rows: &[[&'static str; 4]], top: f64) -> Vec<TextPiece<'static>> {
    rows.iter()
        .enumerate()
        .flat_map(|(row, cells)| {
            let y = top + 14.0 * row as f64;
            cells
                .iter()
                .zip([50.0, 120.0, 190.0, 260.0])
                .map(move |(text, x)| piece(text, x, y))
        })
        .collect()
}

fn three_column_band(pieces: &mut Vec<TextPiece<'static>>, rows: &[[&'static str; 3]]) {
    for (row, cells) in rows.iter().enumerate() {
        let y = if row == 0 {
            103.0
        } else {
            104.0 + 14.0 * row as f64
        };
        for (cell, x) in cells.iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
}

fn read_under_a_header_bar(
    cells: &[(f64, f64)],
    closing_rule: Option<f64>,
    rows: Vec<TextPiece<'static>>,
) -> Vec<Vec<Vec<String>>> {
    let page_top = 792.0;
    let mut paths = PathCollector::default();
    for &(x0, x1) in cells {
        let (top, bottom) = (page_top - 100.0, page_top - 115.0);
        paths.rectangle([(x0, bottom), (x1, bottom), (x1, top), (x0, top)]);
        paths.fill();
    }
    if let Some(rule) = closing_rule {
        paths.move_to((72.0, page_top - rule));
        paths.line_to((432.0, page_top - rule));
        paths.stroke();
    }
    let mut pieces = vec![
        piece("Setting", 75.0, 102.5),
        piece("What it does", 175.0, 102.5),
        piece("colors", 75.0, 120.0),
        piece("picks the colors of the page", 175.0, 120.0),
    ];
    pieces.extend(rows);
    detect(
        &paths,
        page_top,
        None,
        &with_prose_below_from(pieces, 260.0),
    )
    .into_iter()
    .map(|table| table.cells)
    .collect()
}

const HEADER_CELLS: [(f64, f64); 2] = [(72.0, 172.0), (172.0, 432.0)];

fn scores_ruled_between_rows(left: f64) -> (Vec<Ruling>, Vec<TextPiece<'static>>) {
    let rules = [120.0, 140.0, 160.0, 180.0]
        .map(|y| ruling(y, left, left + 300.0))
        .into();
    let mut pieces = Vec::new();
    for (row, cells) in [
        ["2019 Average", "0.26", "2.06"],
        ["2020 Average", "0.65", "2.01"],
        ["2021 Average", "0.16", "2.35"],
        ["2022 Average", "0.39", "2.05"],
        ["2023 Average", "0.10", "2.29"],
    ]
    .into_iter()
    .enumerate()
    {
        for (cell, x) in cells.into_iter().zip([2.0, 130.0, 240.0]) {
            pieces.push(piece(cell, left + x, 105.0 + 20.0 * row as f64));
        }
    }
    (rules, pieces)
}

fn column_rules_without_row_rules() -> (Vec<Ruling>, Vec<Ruling>) {
    let horizontal = vec![
        ruling(100.0, 40.0, 330.0),
        ruling(118.0, 40.0, 330.0),
        ruling(176.0, 40.0, 330.0),
    ];
    let vertical = vec![
        ruling(40.0, 100.0, 176.0),
        ruling(80.0, 100.0, 176.0),
        ruling(250.0, 100.0, 176.0),
        ruling(330.0, 100.0, 176.0),
    ];
    (horizontal, vertical)
}

fn grid_of(rows: &[f64], columns: &[f64]) -> (Vec<Ruling>, Vec<Ruling>) {
    let (left, right) = (columns[0], columns[columns.len() - 1]);
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    let horizontal = rows.iter().map(|&y| ruling(y, left, right)).collect();
    let vertical = columns.iter().map(|&x| ruling(x, top, bottom)).collect();
    (horizontal, vertical)
}
