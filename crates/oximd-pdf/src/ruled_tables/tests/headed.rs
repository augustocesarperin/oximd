use super::*;

#[test]
fn values_shaded_one_by_one_do_not_close_the_cells_beside_them() {
    let page_top = 792.0;
    let mut paths = PathCollector::default();
    for (from, to) in [
        ((40.0, 82.0), (330.0, 82.0)),
        ((40.0, 97.0), (330.0, 97.0)),
        ((40.0, 181.0), (330.0, 181.0)),
        ((40.0, 82.0), (40.0, 181.0)),
        ((330.0, 82.0), (330.0, 181.0)),
    ] {
        paths.move_to((from.0, page_top - from.1));
        paths.line_to((to.0, page_top - to.1));
        paths.stroke();
    }
    for row in 0..6 {
        let top = page_top - 97.0 - 14.0 * f64::from(row);
        let bottom = top - 14.0;
        for (x0, x1) in [(190.0, 240.0), (290.0, 330.0)] {
            paths.rectangle([(x0, bottom), (x1, bottom), (x1, top), (x0, top)]);
            paths.fill();
        }
    }
    let rows = [
        ["From", "to", "One", "Two", "Three", "Four"],
        ["0", "50", "3", "4", "5", "6"],
        ["50", "100", "7", "8", "9", "10"],
        ["100", "150", "11", "12", "13", "14"],
        ["150", "200", "15", "16", "17", "18"],
        ["200", "250", "19", "20", "21", "22"],
        ["250", "300", "23", "24", "25", "26"],
    ];
    let pieces: Vec<TextPiece> = rows
        .iter()
        .enumerate()
        .flat_map(|(row, cells)| {
            let y = 84.0 + 14.0 * row as f64;
            let columns = [45.0, 95.0, 145.0, 195.0, 245.0, 295.0];
            cells
                .iter()
                .zip(columns)
                .map(move |(text, x)| piece(text, x, y))
        })
        .collect();

    let tables = detect(
        &paths,
        page_top,
        None,
        &with_prose_below_from(pieces, 260.0),
    );

    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells, rows);
}

#[test]
fn a_table_under_a_bar_of_filled_header_cells_is_read_row_by_row() {
    let tables = read_under_a_header_bar(
        &HEADER_CELLS,
        Some(182.0),
        vec![
            piece("margins", 75.0, 137.0),
            piece("sets the space around the text,", 175.0, 137.0),
            piece("on both sides", 175.0, 149.0),
            piece("fonts", 75.0, 166.0),
            piece("names the fonts", 175.0, 166.0),
            piece("a note below", 75.0, 188.0),
        ],
    );

    assert_eq!(
        tables,
        [vec![
            vec!["Setting", "What it does"],
            vec!["colors", "picks the colors of the page"],
            vec!["margins", "sets the space around the text, on both sides"],
            vec!["fonts", "names the fonts"],
        ]]
    );
}

#[test]
fn text_that_runs_across_the_columns_ends_a_table_under_a_header_bar() {
    let tables = read_under_a_header_bar(
        &HEADER_CELLS,
        None,
        vec![
            piece("fonts", 75.0, 137.0),
            piece("names the fonts", 175.0, 137.0),
            piece("Source: the settings of this program", 75.0, 154.0),
            piece("the text of the page goes on below the table", 72.0, 171.0),
            piece("and takes the whole width of the bar above it", 72.0, 185.0),
        ],
    );

    assert_eq!(
        tables,
        [vec![
            vec!["Setting", "What it does"],
            vec!["colors", "picks the colors of the page"],
            vec!["fonts", "names the fonts"],
        ]]
    );
}

#[test]
fn a_title_set_across_the_columns_stays_between_the_rows_it_parts() {
    let tables = read_under_a_header_bar(
        &HEADER_CELLS,
        None,
        vec![
            piece("Settings of", 75.0, 137.0),
            piece("the printed page", 133.0, 137.0),
            piece("fonts", 75.0, 154.0),
            piece("names the fonts", 175.0, 154.0),
        ],
    );

    assert_eq!(tables[0][2], ["Settings of the printed page", ""]);
    assert_eq!(tables[0][3], ["fonts", "names the fonts"]);
}

#[test]
fn a_cell_of_a_header_bar_with_no_text_in_or_under_it_is_no_column() {
    let tables = read_under_a_header_bar(
        &[(72.0, 172.0), (172.0, 432.0), (432.0, 450.0)],
        None,
        vec![
            piece("fonts", 75.0, 137.0),
            piece("names the fonts", 175.0, 137.0),
        ],
    );

    assert!(tables[0].iter().all(|row| row.len() == 2), "{tables:?}");
}

#[test]
fn rows_shaded_in_turn_belong_to_the_table_that_starts_above_them() {
    let page_top = 792.0;
    let mut paths = PathCollector::default();
    for top in [134.0, 170.0] {
        for (x0, x1) in HEADER_CELLS {
            let (top, bottom) = (page_top - top, page_top - top - 16.0);
            paths.rectangle([(x0, bottom), (x1, bottom), (x1, top), (x0, top)]);
            paths.fill();
        }
    }
    for rule in [98.0, 115.0] {
        paths.move_to((72.0, page_top - rule));
        paths.line_to((432.0, page_top - rule));
        paths.stroke();
    }
    let pieces = with_prose_below_from(
        vec![
            piece("Table 4. The settings and what they do", 72.0, 82.0),
            piece("Setting", 75.0, 101.0),
            piece("What it does", 175.0, 101.0),
            piece("colors", 75.0, 119.0),
            piece("picks the colors of the page", 175.0, 119.0),
            piece("margins", 75.0, 137.0),
            piece("sets the space around the text", 175.0, 137.0),
            piece("fonts", 75.0, 155.0),
            piece("names the fonts", 175.0, 155.0),
            piece("lines", 75.0, 173.0),
            piece("sets the lines apart", 175.0, 173.0),
        ],
        205.0,
    );

    let tables = detect(&paths, page_top, None, &pieces);

    assert_eq!(tables.len(), 1);
    assert_eq!(
        tables[0].cells,
        [
            ["Setting", "What it does"],
            ["colors", "picks the colors of the page"],
            ["margins", "sets the space around the text"],
            ["fonts", "names the fonts"],
            ["lines", "sets the lines apart"],
        ]
    );
}

#[test]
fn a_paragraph_under_a_table_that_ends_in_a_short_line_stays_out_of_it() {
    let tables = read_under_a_header_bar(
        &HEADER_CELLS,
        None,
        vec![
            piece("fonts", 75.0, 137.0),
            piece("names the fonts", 175.0, 137.0),
            piece("the text of the page goes on below the table", 72.0, 157.0),
            piece("and takes the whole width of the bar above it", 72.0, 171.0),
            piece("to end here.", 72.0, 185.0),
        ],
    );

    assert_eq!(tables[0].len(), 3, "{tables:?}");
}

#[test]
fn a_tall_filled_box_is_no_header_bar() {
    let page_top = 792.0;
    let mut paths = PathCollector::default();
    for (x0, x1) in HEADER_CELLS {
        let (top, bottom) = (page_top - 100.0, page_top - 180.0);
        paths.rectangle([(x0, bottom), (x1, bottom), (x1, top), (x0, top)]);
        paths.fill();
    }
    let pieces = with_prose_below_from(
        vec![
            piece("A note set in a box", 75.0, 104.0),
            piece("beside a picture", 175.0, 104.0),
            piece("of the same page", 175.0, 121.0),
        ],
        200.0,
    );

    assert!(detect(&paths, page_top, None, &pieces).is_empty());
}

#[test]
fn shaded_stripes_split_by_plain_rows_make_one_table() {
    let row = |pieces: &mut Vec<TextPiece<'static>>, cells: [&'static str; 3], y: f64| {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    };
    let mut pieces = Vec::new();
    row(&mut pieces, ["Region", "Growth", "Units"], 100.0);
    row(&mut pieces, ["Coast", "7.5%", "12"], 114.0);
    row(&mut pieces, ["North", "4.1%", "20"], 128.0);
    row(&mut pieces, ["East", "9.4%", "31"], 142.0);
    row(&mut pieces, ["South", "2.0%", "8"], 156.0);
    row(&mut pieces, ["West", "1.2%", "17"], 170.0);
    pieces.push(piece("Source: national office", 52.0, 190.0));
    let stripe = |top: f64, bottom: f64, rows: [[&str; 3]; 2]| PdfTable {
        bbox: Some((50.0, top, 300.0, bottom)),
        cells: rows
            .iter()
            .map(|row| row.iter().map(|cell| cell.to_string()).collect())
            .collect(),
        score: 0.8,
        table_type: TableType::Ruled,
    };
    let tables = vec![
        stripe(
            140.0,
            168.0,
            [["East", "9.4%", "31"], ["South", "2.0%", "8"]],
        ),
        stripe(
            98.0,
            126.0,
            [["Region", "Growth", "Units"], ["Coast", "7.5%", "12"]],
        ),
    ];

    let joined = join_stacked_tables(tables, &pieces);

    assert_eq!(joined.len(), 1);
    assert_eq!(
        joined[0].cells,
        vec![
            vec!["Region", "Growth", "Units"],
            vec!["Coast", "7.5%", "12"],
            vec!["North", "4.1%", "20"],
            vec!["East", "9.4%", "31"],
            vec!["South", "2.0%", "8"],
            vec!["West", "1.2%", "17"],
        ]
    );
    assert_eq!(joined[0].bbox, Some((50.0, 98.0, 300.0, 180.0)));
}
