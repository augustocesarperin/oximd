use super::*;

#[test]
fn a_dense_grid_can_be_half_the_size_of_the_adjoining_column() {
    let mut lines = Vec::new();
    for y in [40., 52., 58., 64., 70., 76., 82.] {
        lines.push(Segment {
            from: (40., -y),
            to: (200., -y),
        });
    }
    for x in [40., 90., 130., 170., 200.] {
        let y = if x == 170. { 46. } else { 40. };
        lines.push(Segment {
            from: (x, -y),
            to: (x, -82.),
        });
    }
    let mut pieces = vec![sized("Scores", (144., 40., 161., 45.), 5.)];
    let data = [
        ["Area", "Sites", "First", "Last"],
        ["Valley", "40", "36", "38"],
        ["Ridge", "27", "25", "26"],
        ["Plain", "18", "16", "17"],
        ["Hills", "41", "35", "39"],
        ["Total", "126", "", ""],
    ];
    for (i, row) in data.into_iter().enumerate() {
        let y = 46.5 + 6. * i as f64;
        for (cell, x) in row.into_iter().zip([44., 94., 134., 174.]) {
            if !cell.is_empty() {
                pieces.push(sized(cell, (x, y, x + 16., y + 5.), 5.));
            }
        }
    }
    for i in 0..8 {
        pieces.push(piece(
            "The other column is filled by the text of the report.",
            220.,
            45. + 12. * i as f64,
        ));
    }
    let tables = detect_in(&lines, 0., None, &pieces, None);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[1], data[1]);
    assert_eq!(tables[0].cells[5], data[5]);
    for p in pieces.iter_mut().filter(|p| p.bbox.0 < 200.) {
        p.size = 3.;
    }
    assert!(detect_in(&lines, 0., None, &pieces, None).is_empty());
}

#[test]
fn rows_aligned_in_columns_without_rules_are_a_table() {
    let pieces = with_prose_below(grid_pieces(
        &[
            ["Model", "Alpha", "Beta", "Gamma"],
            ["first", "0.12", "0.54", "1.30"],
            ["second", "0.08", "0.61", "1.12"],
            ["third", "0.15", "0.47", "1.41"],
            ["fourth", "0.11", "0.58", "1.25"],
        ],
        60.0,
    ));
    let tables = aligned_tables(&pieces);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 5);
    assert_eq!(tables[0].cells[2], ["second", "0.08", "0.61", "1.12"]);
}

#[test]
fn terms_of_a_formula_that_line_up_are_no_table() {
    let mut pieces = grid_pieces(
        &[
            ["dx", "= ab", "+ cd", "+ 1"],
            ["dy", "= ac", "+ bd", "+ 2"],
            ["dz", "= ad", "+ bc", "+ 3"],
            ["dt", "= bc", "+ ad", "+ 4"],
        ],
        60.0,
    );
    for term in pieces.iter_mut().filter(|piece| piece.bbox.0 < 260.0) {
        term.math = true;
    }

    assert!(aligned_tables(&with_prose_below(pieces)).is_empty());
}

#[test]
fn a_title_set_beside_the_numbers_it_heads_is_put_over_them() {
    let mut pieces = vec![
        piece("Saccharometer", 94.0, 60.0),
        piece("DI Water", 207.0, 60.0),
        piece("Glucose", 293.0, 60.0),
        piece("Yeast", 426.0, 60.0),
    ];
    for (row, values) in [
        ["1", "8 ml", "6 ml", "0 ml"],
        ["2", "12 ml", "0 ml", "2 ml"],
        ["3", "6 ml", "6 ml", "2 ml"],
        ["4", "2 ml", "6 ml", "6 ml"],
    ]
    .into_iter()
    .enumerate()
    {
        let y = 74.0 + 14.0 * row as f64;
        pieces.extend(
            values
                .into_iter()
                .zip([74.0, 194.0, 271.0, 404.0])
                .map(|(value, x)| piece(value, x, y)),
        );
    }

    let tables = aligned_tables(&with_prose_below(pieces));

    assert_eq!(tables.len(), 1);
    assert_eq!(
        tables[0].cells[0],
        ["Saccharometer", "DI Water", "Glucose", "Yeast"]
    );
    assert_eq!(tables[0].cells[2], ["2", "12 ml", "0 ml", "2 ml"]);
}

#[test]
fn a_row_of_values_or_a_line_of_text_is_not_a_title_beside_its_values() {
    let grid = |rows: &[&[&str]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.to_string()).collect())
            .collect()
    };
    let values = grid(&[
        &["PREFETCHT0", "1", "", "1"],
        &["LFENCE", "", "1", "9"],
        &["MFENCE", "", "1", "23"],
    ]);
    let text_over_output = grid(&[&["This time it ends at 2:", ""], &["", "1"], &["", "2"]]);

    for before in [values, text_over_output] {
        let mut after = before.clone();
        put_titles_over_their_values(&mut after);
        assert_eq!(after, before);
    }
}

#[test]
fn a_blank_closing_a_row_lies_inside_the_aligned_table() {
    let mut pieces = grid_pieces(
        &[
            ["Model", "Alpha", "Beta", "Gamma"],
            ["first", "0.12", "0.54", "1.30"],
            ["second", "0.08", "0.61", "1.12"],
            ["third", "0.15", "0.47", "1.41"],
            ["fourth", "0.11", "0.58", "1.25"],
        ],
        60.0,
    );
    let (_, top, right, bottom) = pieces[3].bbox;
    pieces.push(sized(" ", (right, top, right + 3.0, bottom), 10.0));

    let tables = aligned_tables(&with_prose_below(pieces));

    assert!(tables[0].bbox.is_some_and(|bbox| bbox.2 >= right + 3.0));
}

#[test]
fn three_columns_of_running_text_are_not_a_table() {
    let line = "words that keep running on";
    let pieces = with_prose_below(
        (0..6)
            .flat_map(|row| {
                let y = 60.0 + 14.0 * row as f64;
                [
                    piece(line, 40.0, y),
                    piece(line, 200.0, y),
                    piece(line, 360.0, y),
                ]
            })
            .collect(),
    );
    assert!(aligned_tables(&pieces).is_empty());
}

#[test]
fn an_index_set_in_columns_is_not_a_table() {
    let pieces = with_prose_below(grid_pieces(
        &[
            ["alpha term 5, 7", "beta 365", "gamma 19, 21", "delta 179"],
            ["epsilon 309", "zeta 43", "eta 340", "theta 218"],
            ["iota 254", "kappa 220, 222", "lambda 83", "mu 92"],
            ["nu entry 312", "café 161", "xi 88", "omicron 230"],
        ],
        60.0,
    ));
    assert!(aligned_tables(&pieces).is_empty());
}

#[test]
fn an_index_whose_entries_refer_to_ranges_of_pages_is_not_a_table() {
    let pieces = with_prose_below(grid_pieces(
        &[
            [
                "alpha term 5–7",
                "beta 365",
                "gamma, 19-21",
                "delta 179–181",
            ],
            ["epsilon 309–311", "zeta 43–44", "eta, 340–343", "theta 218"],
            ["iota 254–256", "kappa 220–222", "lambda 83", "mu 92–95"],
            [
                "nu entry 312–314",
                "café 161–170",
                "xi 88–90",
                "omicron 230",
            ],
        ],
        60.0,
    ));
    assert!(aligned_tables(&pieces).is_empty());
}

#[test]
fn a_table_beside_a_column_of_prose_does_not_take_the_prose() {
    let mut pieces = Vec::new();
    for row in 0..8 {
        let y = 60.0 + 14.0 * row as f64;
        pieces.push(piece("right column prose runs on", 300.0, y));
        if row == 0 || row == 7 {
            pieces.push(piece("left column prose", 50.0, y));
            continue;
        }
        let cells = if row == 1 {
            ["Name", "Size", "Cost"]
        } else {
            ["12", "34", "56"]
        };
        for (text, x) in cells.into_iter().zip([50.0, 100.0, 150.0]) {
            pieces.push(piece(text, x, y));
        }
    }
    assert!(aligned_tables(&with_prose_below(pieces)).is_empty());
}

#[test]
fn short_titles_over_two_halves_of_a_table_are_not_page_columns() {
    let mut pieces = vec![
        piece("Fall", 120.0, 46.0),
        piece("semester", 145.0, 46.0),
        piece("Spring semester", 260.0, 46.0),
    ];
    pieces.extend(grid_pieces(
        &[
            ["1201", "Business", "2102", "Management"],
            ["2101", "Economics", "2103", "Statistics"],
            ["1101", "Writing", "1113", "Speech"],
            ["1102", "History", "1140", "Computers"],
        ],
        60.0,
    ));
    let tables = aligned_tables(&with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(
        tables[0].cells[0],
        ["1201", "Business", "2102", "Management"]
    );
}

#[test]
fn index_columns_beside_a_short_entry_are_not_a_table() {
    let mut pieces = vec![
        piece("expressions", 120.0, 46.0),
        piece("boolean syntax,", 260.0, 46.0),
    ];
    pieces.extend(grid_pieces(
        &[
            ["naming, 268", "C++", "see also", "redesign"],
            ["zeros, 432", "macros", "string", "tables"],
            ["boss test", "inline, 184", "of data", "using"],
            ["bottom-up", "layout", "arrays, 299", "control"],
        ],
        60.0,
    ));
    assert!(aligned_tables(&with_prose_below(pieces)).is_empty());
}

#[test]
fn figures_centred_under_each_other_open_a_column_close_to_the_labels() {
    let mut pieces = Vec::new();
    for (row, (label, likely, unlikely, unknown)) in [
        ("Listening to a speech", "118", "27", "12"),
        ("Sitting in a traffic jam", "60", "82", "15"),
        ("Driving at night on a road", "90", "47", "15"),
        ("Giving a speech", "4", "140", "8"),
        ("Getting out of bed", "121", "29", "2"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 60.0 + 14.0 * row as f64;
        pieces.push(piece(label, 50.0, y));
        for (value, middle) in [(likely, 192.5), (unlikely, 250.0), (unknown, 310.0)] {
            pieces.push(piece(value, middle - value.len() as f64 * 2.5, y));
        }
    }
    let tables = aligned_tables(&with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(
        tables[0].cells[2],
        ["Driving at night on a road", "90", "47", "15"]
    );
}

#[test]
fn a_wide_title_can_share_the_axis_of_a_numeric_column() {
    let mut pieces = vec![piece("A", 50., 40.), piece("Days", 75., 40.)];
    for (y, value) in [(54., "2"), (68., "14"), (82., "9"), (96., "37")] {
        pieces.push(piece("1000", 50., y));
        pieces.push(piece(value, 85. - value.len() as f64 * 2.5, y));
    }
    let rows = text_rows(pieces.iter().collect());
    assert_eq!(column_gutters(&rows, 10.), Some(vec![72.5]));
    pieces[1] = piece("D", 75., 40.);
    let rows = text_rows(pieces.iter().collect());
    assert_eq!(column_gutters(&rows, 10.), None);
    pieces.push(piece("ays", 79.8, 40.));
    let rows = text_rows(pieces.iter().collect());
    assert_eq!(column_gutters(&rows, 10.), Some(vec![72.5]));
}

#[test]
fn a_title_set_between_the_names_and_the_figures_opens_no_column() {
    let mut pieces = vec![
        piece("Rank", 40.0, 46.0),
        piece("Country", 148.0, 46.0),
        piece("Share", 258.0, 46.0),
    ];
    for (row, (rank, name, share)) in [
        ("1", "Norway", "52"),
        ("2", "Sweden", "48"),
        ("3", "Finland", "50"),
        ("4", "Cape Verde", "47"),
        ("5", "South Africa", "40"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 60.0 + 14.0 * row as f64;
        pieces.push(piece(rank, 47.0, y));
        pieces.push(piece(name, 80.0, y));
        pieces.push(piece(share, 265.0, y));
    }
    let tables = aligned_tables(&with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[4], ["4", "Cape Verde", "47"]);
}

#[test]
fn a_number_in_a_title_opens_no_column_the_figures_do_not_share() {
    let mut pieces = vec![
        piece("(n of", 180.0, 46.0),
        piece("562)", 209.0, 46.0),
        piece("(n 140)", 272.5, 46.0),
    ];
    for (row, (label, total, few)) in [
        ("Any in this category", "42", "131"),
        ("Where I was in my cycle", "20", "19"),
        ("Unprotected sex before", "118", "10"),
        ("My partner could not", "8", "4"),
        ("I thought I was too old", "2", "1"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 60.0 + 14.0 * row as f64;
        pieces.push(piece(label, 40.0, y));
        for (value, middle) in [(total, 192.0), (few, 290.0)] {
            pieces.push(piece(value, middle - value.len() as f64 * 2.5, y));
        }
    }
    let rules = [44.0, 58.0, 128.0].map(|y| ruling(y, 40.0, 320.0));
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[0], ["", "(n of 562)", "(n 140)"]);
    assert_eq!(tables[0].cells[2], ["Where I was in my cycle", "20", "19"]);
}

#[test]
fn rows_of_bare_figures_are_chart_labels_not_a_table() {
    let pieces = with_prose_below(grid_pieces(
        &[
            ["9", "9", "0", "0"],
            ["201", "201", "202", "202"],
            ["1/", "3/", "1/", "3/"],
            ["0", "0", "0", "0"],
        ],
        60.0,
    ));
    assert!(aligned_tables(&pieces).is_empty());
}

#[test]
fn three_aligned_rows_are_too_few_for_a_table() {
    let pieces = with_prose_below(grid_pieces(
        &[
            ["Model", "Alpha", "Beta", "Gamma"],
            ["first", "0.12", "0.54", "1.30"],
            ["second", "0.08", "0.61", "1.12"],
        ],
        60.0,
    ));
    assert!(aligned_tables(&pieces).is_empty());
}

#[test]
fn aligned_monospaced_code_is_not_split_into_columns() {
    let mut pieces = Vec::new();
    for (row, (name, code)) in [
        ("Add", "b = a + 5"),
        ("Sub", "b = a - 5"),
        ("Mul", "b = a * 5"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 104.0 + 14.0 * row as f64;
        pieces.push(piece(name, 52.0, y));
        for (word, x) in code.split(' ').zip([150.0, 159.0, 168.0, 177.0, 186.0]) {
            pieces.push(TextPiece {
                bbox: (x, y, x + 5.0, y + 10.0),
                text: word,
                size: 10.0,
                monospace: true,
                math: false,
                sideways: None,
            });
        }
    }
    let rules = [ruling(100.0, 50.0, 200.0), ruling(150.0, 50.0, 200.0)];
    let columns = column_gutters(&text_rows(pieces.iter().collect()), 10.0).map_or(0, |g| g.len());
    assert_eq!(columns, 1);
    assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).len() <= 1);
}
