use super::*;

#[test]
fn a_superscript_sorted_before_its_letter_still_joins_it() {
    let pieces = [
        sized("E = mc", (100.0, 100.0, 130.0, 110.0), 10.0),
        sized("2", (130.0, 97.0, 133.0, 103.0), 6.0),
    ];
    assert_eq!(cell_text(pieces.iter().collect()), "E = mc2");
}

#[test]
fn subscripts_in_a_cell_stay_with_their_letters() {
    let pieces = [
        sized("x", (208.5, 158.4, 213.0, 167.4), 9.0),
        sized("00", (213.0, 163.4, 221.0, 170.0), 6.6),
        sized("y", (226.0, 158.4, 230.5, 167.4), 9.0),
        sized("00", (230.5, 163.4, 238.4, 170.0), 6.6),
        sized("New patch", (208.5, 171.5, 250.0, 180.5), 9.0),
    ];
    assert_eq!(cell_text(pieces.iter().collect()), "x00 y00 New patch");
}

#[test]
fn separate_runs_on_one_line_stay_separate() {
    let merged = merge_collinear(vec![ruling(50.0, 0.0, 40.0), ruling(50.0, 80.0, 120.0)]);
    assert_eq!(spans(&merged), vec![(0.0, 40.0), (80.0, 120.0)]);
}

#[test]
fn subscripts_below_a_row_are_not_a_row_of_their_own() {
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(162.0, 50.0, 350.0),
    ];
    let mut pieces = Vec::new();
    three_column_band(
        &mut pieces,
        &[
            ["Entry", "Reagent", "Yield"],
            ["1", "NaBH", "68"],
            ["2", "CeCl", "95"],
            ["3", "BuMe", "78"],
        ],
    );
    for row in 1..=3 {
        let top = 110.0 + 14.0 * row as f64;
        pieces.push(sized("4", (170.0, top, 173.0, top + 6.0), 6.0));
    }
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 4);
    assert_eq!(tables[0].cells[1], ["1", "NaBH4", "68"]);
}

#[test]
fn a_space_drawn_between_two_words_of_a_cell_parts_them_however_narrow() {
    let drawn_space = TextPiece {
        bbox: (95.1, 137.0, 96.8, 147.0),
        ..piece(" ", 95.1, 137.0)
    };
    let tables = read_under_a_header_bar(
        &HEADER_CELLS,
        None,
        vec![
            piece("line", 75.0, 137.0),
            drawn_space,
            piece("height", 96.9, 137.0),
            piece("sets the lines apart", 175.0, 137.0),
        ],
    );

    assert_eq!(tables[0][2], ["line height", "sets the lines apart"]);
}

#[test]
fn words_on_both_sides_of_a_column_gutter_split_into_two_cells() {
    let mut pieces = Vec::new();
    for (y, cells) in [
        (100.0, ["North", "32", "220"]),
        (114.0, ["South", "37", "205"]),
        (128.0, ["East", "41", "198"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let mut table = PdfTable {
        bbox: Some((50.0, 98.0, 300.0, 140.0)),
        cells: vec![
            vec!["North".into(), "32".into(), "220".into()],
            vec!["South".into(), "37 205".into(), "".into()],
            vec!["East".into(), "41".into(), "198".into()],
        ],
        score: 0.8,
        table_type: TableType::Ruled,
    };
    let rows = text_rows(pieces.iter().collect());

    split_merged_rows(&mut table, &rows);

    assert_eq!(table.cells[1], vec!["South", "37", "205"]);
}

#[test]
fn a_cell_wrapped_onto_a_second_line_stays_one_row() {
    let row = |cells: [&str; 3]| cells.iter().map(|cell| cell.to_string()).collect();
    let grid = vec![
        row(["Name", "Kind", "Meaning"]),
        row(["", "", "unit"]),
        row(["alpha", "flag", "Set when the value is"]),
        row(["", "", "known in advance"]),
        row(["beta", "flag", "Unset"]),
        row(["", "word", "Kept"]),
        row(["gamma", "flag", "Done"]),
    ];

    let joined = join_wrapped_rows(grid);

    assert_eq!(
        joined,
        vec![
            row(["Name", "Kind", "Meaning"]),
            row(["", "", "unit"]),
            row(["alpha", "flag", "Set when the value is known in advance"]),
            row(["beta", "flag", "Unset"]),
            row(["", "word", "Kept"]),
            row(["gamma", "flag", "Done"]),
        ]
    );
}

fn row_texts(pieces: &[TextPiece]) -> Vec<String> {
    text_rows(pieces.iter().collect())
        .into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| {
                a.bbox
                    .1
                    .total_cmp(&b.bbox.1)
                    .then(a.bbox.0.total_cmp(&b.bbox.0))
            });
            row.iter()
                .map(|piece| piece.text)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn a_cell_centred_beside_two_line_cells_shares_their_row() {
    let pieces = vec![
        piece("Observed", 150.0, 100.0),
        piece("Expected", 250.0, 100.0),
        piece("Period", 52.0, 105.5),
        piece("returns", 150.0, 111.0),
        piece("returns", 250.0, 111.0),
        piece("2012", 52.0, 128.0),
        piece("10%", 150.0, 128.0),
        piece("7%", 250.0, 128.0),
    ];

    assert_eq!(
        row_texts(&pieces),
        vec!["Observed Expected Period returns returns", "2012 10% 7%"]
    );
}

#[test]
fn a_smaller_margin_note_between_two_body_lines_stays_apart() {
    let mut note = piece("See also", 20.0, 106.0);
    note.bbox.3 = note.bbox.1 + 8.0;
    note.size = 8.0;
    let pieces = vec![
        piece("The cache keeps", 150.0, 100.0),
        note,
        piece("recent entries", 150.0, 111.0),
    ];

    assert_eq!(
        row_texts(&pieces),
        vec!["The cache keeps", "See also", "recent entries"]
    );
}

#[test]
fn labels_at_staggered_heights_in_separate_columns_stay_apart() {
    let pieces = vec![
        piece("59", 52.0, 100.0),
        piece("71", 150.0, 105.5),
        piece("55", 250.0, 111.0),
    ];

    assert_eq!(row_texts(&pieces), vec!["59", "71", "55"]);
}

#[test]
fn the_first_line_of_a_wrapped_row_below_a_table_stays_out() {
    let mut pieces = Vec::new();
    for (y, cells) in [
        (100.0, ["North", "7.5%", "Calm"]),
        (114.0, ["South", "4.1%", "Wet"]),
        (128.0, ["West", "9.4%", "Set when"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    pieces.push(piece("known", 250.0, 142.0));
    let mut table = PdfTable {
        bbox: Some((50.0, 98.0, 300.0, 126.0)),
        cells: vec![
            vec!["North".into(), "7.5%".into(), "Calm".into()],
            vec!["South".into(), "4.1%".into(), "Wet".into()],
        ],
        score: 0.8,
        table_type: TableType::Ruled,
    };
    let rows = text_rows(pieces.iter().collect());

    extend_with_trailing_rows(&mut table, &rows);

    assert_eq!(table.cells.len(), 2);
}

#[test]
fn space_glyphs_keep_the_words_of_a_cell_apart() {
    let mut pieces = Vec::new();
    three_column_band(
        &mut pieces,
        &[
            ["Name", "Size", "Count"],
            ["alpha", "12", "3"],
            ["beta", "40", "7"],
        ],
    );
    pieces.push(piece("call", 52.0, 146.0));
    pieces.push(TextPiece {
        bbox: (72.0, 146.0, 73.0, 156.0),
        text: " ",
        size: 10.0,
        monospace: false,
        math: false,
        sideways: None,
    });
    pieces.push(piece("stack", 73.5, 146.0));
    pieces.push(piece("9", 150.0, 146.0));
    pieces.push(piece("2", 250.0, 146.0));
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(162.0, 50.0, 350.0),
    ];
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables[0].cells[3], ["call stack", "9", "2"]);
}

#[test]
fn a_script_of_a_script_in_a_label_is_no_line_of_its_own() {
    let (horizontal, vertical) = column_rules_without_row_rules();
    let pieces = vec![
        piece("Sign", 45.0, 104.0),
        piece("Meaning", 85.0, 104.0),
        piece("Unit", 255.0, 104.0),
        piece("k", 45.0, 122.0),
        sized("P", (50.0, 126.5, 54.0, 133.5), 7.0),
        sized("a", (54.0, 131.5, 56.5, 136.5), 5.0),
        piece("Rate of growth", 85.0, 122.0),
        piece("per hour", 255.0, 122.0),
        piece("n", 45.0, 141.0),
        piece("Cells at the start", 85.0, 141.0),
        piece("none", 255.0, 141.0),
        piece("t", 45.0, 160.0),
        piece("Time to double", 85.0, 160.0),
        piece("hours", 255.0, 160.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(table.cells.len(), 4);
    assert_eq!(table.cells[1], ["kPa", "Rate of growth", "per hour"]);
}
