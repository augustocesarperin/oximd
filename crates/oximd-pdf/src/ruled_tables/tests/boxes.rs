use super::*;

#[test]
fn a_ruled_column_of_short_lines_is_a_one_column_table() {
    let edges = [100.0, 118.0, 136.0, 154.0, 172.0];
    let horizontal: Vec<Ruling> = edges.iter().map(|&y| ruling(y, 40.0, 330.0)).collect();
    let vertical = vec![ruling(40.0, 100.0, 172.0), ruling(330.0, 100.0, 172.0)];
    let lines = ["Overview", "First area", "Second area", "Third area"];
    let pieces: Vec<TextPiece> = lines
        .iter()
        .zip(edges)
        .map(|(line, y)| piece(line, 45.0, y + 4.0))
        .collect();

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(
        table.cells,
        lines
            .iter()
            .map(|line| vec![line.to_string()])
            .collect::<Vec<_>>()
    );
}

fn read_box_of_rows(rows: &[&[(f64, &'static str)]]) -> Vec<Vec<Vec<String>>> {
    let page_top = 792.0;
    let edges: Vec<f64> = (0..=rows.len())
        .map(|row| 100.0 + 18.0 * row as f64)
        .collect();
    let bottom = edges[rows.len()];
    let mut paths = PathCollector::default();
    let sides = [72.0, 300.0].map(|x| ((x, 100.0), (x, bottom)));
    for (from, to) in edges.iter().map(|&y| ((72.0, y), (300.0, y))).chain(sides) {
        paths.move_to((from.0, page_top - from.1));
        paths.line_to((to.0, page_top - to.1));
        paths.stroke();
    }
    let cells = rows.iter().zip(&edges);
    let pieces = cells
        .flat_map(|(row, y)| row.iter().map(move |&(x, text)| piece(text, x, y + 4.0)))
        .collect();
    let tables = detect(&paths, page_top, None, &with_prose_below(pieces));
    tables.into_iter().map(|table| table.cells).collect()
}

#[test]
fn a_box_with_rules_between_its_rows_only_keeps_its_columns_apart() {
    let tables = read_box_of_rows(&[
        &[(78.0, "Plant"), (240.0, "Seeds")],
        &[(78.0, "Bean"), (240.0, "1,200")],
        &[(78.0, "Winter wheat"), (240.0, "9,850")],
        &[(78.0, "Pea"), (240.0, "730")],
    ]);

    assert_eq!(
        tables,
        [[
            ["Plant", "Seeds"],
            ["Bean", "1,200"],
            ["Winter wheat", "9,850"],
            ["Pea", "730"],
        ]]
    );
}

#[test]
fn a_box_with_one_entry_in_each_row_stays_a_list() {
    let tables = read_box_of_rows(&[
        &[(78.0, "Overview")],
        &[(78.0, "First area")],
        &[(78.0, "Second area")],
        &[(78.0, "Third area")],
    ]);

    assert_eq!(
        tables,
        [[
            ["Overview"],
            ["First area"],
            ["Second area"],
            ["Third area"]
        ]]
    );
}

#[test]
fn a_blank_in_one_row_of_a_ruled_list_parts_no_columns() {
    let tables = read_box_of_rows(&[
        &[(78.0, "Overview")],
        &[(78.0, "First area")],
        &[(78.0, "Second area"), (240.0, "new")],
        &[(78.0, "Third area")],
    ]);

    assert_eq!(
        tables,
        [[
            ["Overview"],
            ["First area"],
            ["Second area new"],
            ["Third area"]
        ]]
    );
}

#[test]
fn a_ruled_column_of_code_lines_is_no_table() {
    let edges = [100.0, 118.0, 136.0, 154.0, 172.0];
    let horizontal: Vec<Ruling> = edges.iter().map(|&y| ruling(y, 40.0, 330.0)).collect();
    let vertical = vec![ruling(40.0, 100.0, 172.0), ruling(330.0, 100.0, 172.0)];
    let pieces: Vec<TextPiece> = ["fn main() {", "let x = 1;", "run(x);", "}"]
        .iter()
        .zip(edges)
        .map(|(line, y)| TextPiece {
            monospace: true,
            ..piece(line, 45.0, y + 4.0)
        })
        .collect();

    assert!(table_from_grid(&horizontal, &vertical, &pieces).is_none());
}

#[test]
fn a_ruled_box_of_wrapped_prose_is_no_table() {
    let edges = [100.0, 118.0, 172.0, 190.0];
    let horizontal: Vec<Ruling> = edges.iter().map(|&y| ruling(y, 40.0, 330.0)).collect();
    let vertical = vec![ruling(40.0, 100.0, 190.0), ruling(330.0, 100.0, 190.0)];
    let pieces = vec![
        piece("Note", 45.0, 104.0),
        piece("The body of the box runs", 45.0, 122.0),
        piece("over several lines of", 45.0, 136.0),
        piece("ordinary prose", 45.0, 150.0),
        piece("End", 45.0, 176.0),
    ];

    assert!(table_from_grid(&horizontal, &vertical, &pieces).is_none());
}

#[test]
fn a_single_ruled_row_whose_cells_all_wrap_stays_one_row() {
    let (horizontal, vertical) = column_rules_without_row_rules();
    let pieces = vec![
        piece("Recipe", 45.0, 104.0),
        piece("Crates", 85.0, 104.0),
        piece("Tags", 255.0, 104.0),
        piece("Make", 45.0, 122.0),
        piece("bitflags-", 85.0, 122.0),
        piece("no-std-", 255.0, 122.0),
        piece("bits", 45.0, 136.0),
        piece("badge", 85.0, 136.0),
        piece("badge", 255.0, 136.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(table.cells.len(), 2);
    assert_eq!(table.cells[1][0], "Make bits");
}

#[test]
fn a_cell_that_wraps_alone_stays_one_row() {
    let (horizontal, vertical) = column_rules_without_row_rules();
    let pieces = vec![
        piece("No.", 45.0, 104.0),
        piece("Member", 85.0, 104.0),
        piece("Votes", 255.0, 104.0),
        piece("1", 45.0, 122.0),
        piece("A long member name that", 85.0, 122.0),
        piece("wraps over three lines", 85.0, 136.0),
        piece("inside its own cell", 85.0, 150.0),
        piece("410", 255.0, 122.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(table.cells.len(), 2);
    assert_eq!(table.cells[1][0], "1");
    assert_eq!(table.cells[1][2], "410");
}
