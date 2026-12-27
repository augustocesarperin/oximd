use super::*;

mod unruled_rows;

fn circle(paths: &mut PathCollector, x: f64, y: f64) {
    paths.move_to((x + 2.0, y));
    paths.curve_to((x, y + 2.0));
    paths.curve_to((x - 2.0, y));
    paths.curve_to((x, y - 2.0));
    paths.curve_to((x + 2.0, y));
    paths.fill();
}

#[test]
fn a_page_with_more_dots_than_a_list_could_have_offers_none_as_bullets() {
    let mut list = PathCollector::default();
    for row in 0..3_i32 {
        circle(&mut list, 80.0, 700.0 - 16.0 * f64::from(row));
    }
    assert_eq!(list.bullet_candidates().len(), 3);

    let mut chart = PathCollector::default();
    for point in 0..2000_i32 {
        circle(
            &mut chart,
            f64::from(point % 50) * 6.0,
            f64::from(point / 50) * 6.0,
        );
    }
    assert!(chart.bullet_candidates().is_empty());
}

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

fn ruling(pos: f64, start: f64, end: f64) -> Ruling {
    Ruling { pos, start, end }
}

fn table_from_grid(hs: &[Ruling], vs: &[Ruling], pieces: &[TextPiece]) -> Option<NativeTable> {
    grid_table(hs, vs, pieces, false, None)
}

fn spans(rulings: &[Ruling]) -> Vec<(f64, f64)> {
    rulings.iter().map(|r| (r.start, r.end)).collect()
}

#[test]
fn nearly_collinear_rulings_merge_regardless_of_order() {
    let merged = merge_collinear(vec![
        ruling(100.0, 300.0, 360.0),
        ruling(100.0, 200.0, 230.0),
        ruling(100.4, 150.0, 360.0),
    ]);
    assert_eq!(spans(&merged), vec![(150.0, 360.0)]);
}

#[test]
fn separate_runs_on_one_line_stay_separate() {
    let merged = merge_collinear(vec![ruling(50.0, 0.0, 40.0), ruling(50.0, 80.0, 120.0)]);
    assert_eq!(spans(&merged), vec![(0.0, 40.0), (80.0, 120.0)]);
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

#[test]
fn a_partial_rule_keeps_the_shared_heading_with_both_columns() {
    let hs = [
        ruling(40., 40., 200.),
        ruling(58., 40., 200.),
        ruling(68., 40., 200.),
        ruling(78., 40., 200.),
    ];
    let mut vs = [
        ruling(40., 40., 78.),
        ruling(100., 40., 78.),
        ruling(150., 49., 78.),
        ruling(200., 40., 78.),
    ];
    let pieces = [
        sized("Total", (132., 40., 148., 47.), 7.),
        sized("score", (152., 40., 168., 47.), 7.),
        sized("Zone", (45., 50., 68., 57.), 7.),
        sized("Early", (107., 50., 138., 57.), 7.),
        sized("Late", (160., 50., 186., 57.), 7.),
        sized("East", (45., 60., 68., 67.), 7.),
        sized("12", (110., 60., 120., 67.), 7.),
        sized("18", (155., 60., 165., 67.), 7.),
        sized("West", (45., 70., 68., 77.), 7.),
        sized("22", (110., 70., 120., 77.), 7.),
        sized("30", (155., 70., 165., 77.), 7.),
    ];
    let table = table_from_grid(&hs, &vs, &pieces).unwrap();
    assert_eq!(
        table.cells[0],
        ["Zone", "Total score Early", "Total score Late"]
    );
    assert_eq!(table.cells[2], ["West", "22", "30"]);
    vs[2].start = 40.;
    let separate = table_from_grid(&hs, &vs, &pieces).unwrap();
    assert_eq!(separate.cells[0], ["Zone", "Total Early", "score Late"]);
}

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
fn rotated_groups_keep_each_measure_on_its_own_baseline() {
    let rules = [10., 40., 76., 112., 126.].map(|y| ruling(y, 10., 163.));
    let dividers = [65., 95.].map(|x| ruling(x, 40., 112.));
    let centered = |text: &'static str, x: f64, y| piece(text, x - 2.5 * text.len() as f64, y);
    let mut parts = vec![centered("Speed", 125., 11.)];
    for (text, x) in [
        ("ID", 20.),
        ("T", 50.),
        ("N", 80.),
        ("Min", 110.),
        ("Max", 140.),
    ] {
        parts.push(centered(text, x, 26.));
    }
    for (name, top) in [("A", 40.), ("B", 76.)] {
        for (s, y) in [("1", top + 8.), (name, top + 15.)] {
            parts.push(TextPiece {
                sideways: Some(SidewaysText::RunsUp),
                ..sized(s, (20., y, 20., y + 7.), 7.)
            });
        }
        parts.push(centered("42", 80., top + 13.));
        for (i, (time, min, max)) in [
            ("1", "3.2", "4.5"),
            ("2", "2.9", "5.1"),
            ("3", "3.1", "5.0"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = top + 1. + i as f64 * 12.;
            parts.extend([
                centered(time, 50., y),
                centered(min, 110., y),
                centered(max, 140., y),
            ]);
        }
    }
    parts.extend([
        centered("All", 35., 114.),
        centered("84", 80., 114.),
        centered("2.9", 110., 114.),
        centered("5.1", 140., 114.),
    ]);
    let tables = rule_bounded_tables(&rules, &dividers, &parts);
    assert_eq!(tables.len(), 1);
    let cells = &tables[0].cells;
    assert_eq!(cells.len(), 8);
    assert_eq!(cells[0], ["ID", "T", "N", "Speed Min", "Speed Max"]);
    assert_eq!(cells[1], ["A1", "1", "42", "3.2", "4.5"]);
    assert_eq!(cells[5], ["B1", "2", "42", "2.9", "5.1"]);
    assert_eq!(cells[7], ["All", "", "84", "2.9", "5.1"]);

    let ends: Vec<_> = rules[1..].iter().collect();
    assert!(measures::grouped(&rules[0], &ends, &dividers[..1], &parts).is_none());
    parts.push(centered("18", 80., 41.));
    assert!(measures::grouped(&rules[0], &ends, &dividers, &parts).is_none());
}

#[test]
fn tight_columns_align_across_rule_groups_without_a_clear_gutter() {
    let rules = [30., 46., 76., 106.].map(|y| ruling(y, 20., 180.));
    let mut pieces = vec![
        sized("Latency", (80., 33., 112., 43.), 10.),
        sized("I/O", (116., 33., 128., 43.), 10.),
        sized("Size", (148., 33., 174., 43.), 10.),
    ];
    for (row, name) in ["Top", "Low", "Mean", "Min"].into_iter().enumerate() {
        let y = 48. + 15. * row as f64;
        pieces.push(piece(name, 50., y));
        pieces.push(sized("3s", (90., y, 102., y + 10.), 10.));
        pieces.push(sized("800MB/s", (106., y, 138., y + 10.), 10.));
        pieces.push(sized("1k", (162., y, 174., y + 10.), 10.));
    }
    for (text, x, y) in [("Hot", 25., 54.), ("Re-", 25., 85.), ("run", 35., 85.)] {
        pieces.push(TextPiece {
            sideways: Some(SidewaysText::RunsUp),
            ..sized(text, (x, y, x, y + 10.), 10.)
        });
    }
    let tables = rule_bounded_tables(&rules, &[], &pieces);
    assert_eq!(tables[0].cells[0], ["", "", "Latency", "I/O", "Size"]);
    assert_eq!(
        tables[0].cells[3],
        ["Re-run", "Mean", "3s", "800MB/s", "1k"]
    );
    assert_eq!(tables[0].cells[4][0], "");

    pieces[17].bbox.0 += 5.;
    pieces[17].bbox.2 += 5.;
    let ends: Vec<_> = rules[1..].iter().collect();
    assert!(grouped_rows(&rules[0], &ends, &pieces, &ends).is_none());
}

#[test]
fn partial_rules_bound_the_inner_groups_not_the_baselines() {
    let rules = [
        ruling(10., 20., 310.),
        ruling(30., 20., 310.),
        ruling(60., 25., 235.),
        ruling(90., 20., 310.),
    ];
    let mut pieces = vec![
        piece("Group", 25., 15.),
        piece("Name", 90., 15.),
        piece("Text", 155., 15.),
        piece("Type", 250., 15.),
        piece("one", 25., 40.),
        piece("two", 25., 70.),
        piece("outer", 250., 55.),
    ];
    for y in [32., 47., 62., 77.] {
        pieces.extend([piece("fn()", 90., y), piece("action", 155., y)]);
    }
    let tables = rule_bounded_tables(&rules, &[], &pieces);
    assert_eq!(tables[0].cells[1], ["one", "fn()", "action", "outer"]);
    assert_eq!(tables[0].cells[3], ["two", "fn()", "action", ""]);
    assert_eq!(tables[0].cells.len(), 5);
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
fn a_table_between_rules_takes_its_columns_from_the_gutters() {
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(162.0, 50.0, 350.0),
    ];
    let rows = [
        ["Name", "Size", "Count"],
        ["alpha", "12", "3"],
        ["beta", "40", "7"],
        ["gamma", "8", "1"],
    ];
    let mut pieces = Vec::new();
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
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[0], ["Name", "Size", "Count"]);
    assert_eq!(tables[0].cells[3], ["gamma", "8", "1"]);
}

#[test]
fn grid_support_counts_empty_slots_and_coalesced_measurements() {
    let grid = vec![
        vec!["Model".into(), "Precision".into(), "Recall".into()],
        vec!["A".into(), "20% 40%".into(), "".into()],
        vec!["B".into(), "0.25 0.5".into(), "80%".into()],
    ];
    assert_eq!(grid_support(&grid), 6. / 9.);
}

#[test]
fn spanning_titles_and_centered_dividers_preserve_measurements() {
    let mut pieces = vec![
        piece("Combined", 113., 99.),
        piece("Mean", 185., 102.),
        piece("A", 115., 112.),
        piece("B", 145., 112.),
        piece("Other groups", 125., 154.),
    ];
    for (y, label) in [(126., "A"), (140., "B"), (168., "C"), (182., "D")] {
        for (x, value) in [
            (55., label),
            (105., "10.2%"),
            (135., "21.0%"),
            (182., "15.6%"),
        ] {
            pieces.push(piece(value, x, y));
        }
    }
    let pieces = with_prose_below(pieces);
    let table = table_in(
        (50., 100., 220., 198.),
        true,
        &pieces,
        pieces.len(),
        5.,
        TableType::RuleBounded,
    )
    .unwrap();
    assert_eq!(table.cells[0], ["", "Combined / A", "Combined / B", "Mean"]);
    assert_eq!(table.cells[2], ["B", "10.2%", "21.0%", "15.6%"]);
    assert_eq!(table.cells[3], ["Other groups", "", "", ""]);
    assert!(table.bbox.unwrap().1 <= 99.);
}

#[test]
fn a_spanning_group_label_does_not_merge_the_value_columns() {
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(155.0, 50.0, 350.0),
        ruling(202.0, 50.0, 350.0),
    ];
    let mut pieces = grid_pieces(
        &[
            ["Method", "Steps", "Width", "Gain"],
            ["Alpha", "2000", "10", "0.3%"],
            ["Beta", "1000", "20", "1.1%"],
            ["Gamma", "500", "10", "1.4%"],
        ],
        102.,
    );
    pieces.push(piece("Evaluation with shorter sequences", 50., 158.));
    for (y, label) in [(172., "Delta"), (186., "Epsilon")] {
        for (text, x) in [(label, 50.), ("200", 120.), ("8", 190.), ("2.4%", 260.)] {
            pieces.push(piece(text, x, y));
        }
    }
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[0], ["Method", "Steps", "Width", "Gain"]);
    assert_eq!(
        tables[0].cells[4],
        ["Evaluation with shorter sequences", "", "", ""]
    );
    assert_eq!(tables[0].cells[6], ["Epsilon", "200", "8", "2.4%"]);
}

#[test]
fn a_note_across_the_foot_of_a_table_does_not_close_its_columns() {
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(176.0, 50.0, 350.0),
    ];
    let mut pieces = Vec::new();
    for (y, cells) in [
        (103.0, ["Language", "Straight", "Tuned"]),
        (118.0, ["Java", "3.69", "2.97"]),
        (132.0, ["Python", "2.27", "1.97"]),
        (146.0, ["Ruby", "4.13", "2.35"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    pieces.push(piece(
        "Note: Measured with a count of one hundred, on one core.",
        52.0,
        160.0,
    ));
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 4);
    assert_eq!(tables[0].cells[3], ["Ruby", "4.13", "2.35"]);
    assert!(tables[0].bbox.unwrap().3 < 160.0);
}

#[test]
fn a_table_between_rules_ends_before_the_caption_of_the_next_one() {
    let rules: Vec<Ruling> = [100.0, 115.0, 162.0, 200.0, 215.0, 248.0]
        .iter()
        .map(|&y| ruling(y, 50.0, 350.0))
        .collect();
    let mut pieces = Vec::new();
    three_column_band(
        &mut pieces,
        &[
            ["Age", "Chain", "Cause"],
            ["5-6 years", "17.9", "9.5"],
            ["6-7 years", "17.5", "9.2"],
            ["7-8 years", "10.8", "11.3"],
        ],
    );
    pieces.push(piece("Table 2", 52.0, 172.0));
    pieces.push(piece("Regression analyses", 52.0, 184.0));
    for (y, cells) in [
        (203.0, ["Dependent", "Estimate", "Error"]),
        (218.0, ["Intercept", "-4.77", "1.80"]),
        (232.0, ["Efficiency", "7.37", "2.70"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 180.0, 290.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below_from(pieces, 270.0));
    assert_eq!(tables.len(), 2);
    assert_eq!(tables[0].cells.len(), 4);
    assert_eq!(tables[1].cells[0], ["Dependent", "Estimate", "Error"]);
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
fn a_title_over_several_columns_is_not_cut_at_their_gutters() {
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(129.0, 50.0, 350.0),
        ruling(176.0, 50.0, 350.0),
    ];
    let mut pieces = vec![
        piece("P", 130.0, 103.0),
        piece("article size distributi", 135.0, 103.0),
        piece("on", 250.0, 103.0),
    ];
    for (y, cells) in [
        (117.0, ["Index", "Mean", "Widest"]),
        (132.0, ["MRF-15", "2.5", "8"]),
        (146.0, ["MRF-25", "2.0", "7"]),
        (160.0, ["MRF-35", "1.5", "5"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables[0].cells[0], ["", "Particle size distribution", ""]);
}

#[test]
fn chart_gridlines_with_floating_value_labels_are_not_a_table() {
    let rules: Vec<Ruling> = (0..6)
        .map(|line| ruling(100.0 + 20.0 * line as f64, 50.0, 350.0))
        .collect();
    let labels = [
        ("35", 60.0, 104.0),
        ("31", 120.0, 126.0),
        ("28", 180.0, 146.0),
        ("22", 240.0, 164.0),
        ("Region", 52.0, 166.0),
        ("17", 300.0, 186.0),
    ];
    let pieces = labels
        .iter()
        .map(|&(text, x, y)| piece(text, x, y))
        .collect();
    assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).is_empty());
}

#[test]
fn a_centered_group_label_belongs_to_the_first_value_not_the_middle_one() {
    let rules = [100.0, 120.0, 160.0, 220.0, 240.0].map(|y| ruling(y, 50.0, 350.0));
    let pieces = [
        piece("Region", 52.0, 105.0),
        piece("Station", 200.0, 105.0),
        piece("Abbey", 200.0, 125.0),
        piece("Elm", 200.0, 145.0),
        piece("North", 52.0, 185.0),
        piece("Ash", 200.0, 165.0),
        piece("Brook", 200.0, 185.0),
        piece("Valley", 200.0, 205.0),
        piece("South", 52.0, 225.0),
        piece("River", 200.0, 225.0),
    ];
    let tables = rule_bounded_tables(&rules, &[], &pieces);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 7);
    assert_eq!(tables[0].cells[1], ["", "Abbey"]);
    assert_eq!(tables[0].cells[3], ["North", "Ash"]);
    assert_eq!(tables[0].cells[4], ["", "Brook"]);
    assert_eq!(tables[0].cells[6], ["South", "River"]);
}

#[test]
fn two_text_columns_between_rules_need_a_ruled_off_header() {
    let mut pieces = Vec::new();
    for row in 0..5 {
        let y = 103.0 + 14.0 * row as f64;
        pieces.push(piece("left entry", 52.0, y));
        pieces.push(piece("right entry", 200.0, y));
    }
    let pieces = with_prose_below(pieces);
    let open = [ruling(100.0, 50.0, 350.0), ruling(175.0, 50.0, 350.0)];
    assert!(rule_bounded_tables(&open, &[], &pieces).is_empty());
    let booktabs = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(175.0, 50.0, 350.0),
    ];
    assert_eq!(rule_bounded_tables(&booktabs, &[], &pieces).len(), 1);
}

#[test]
fn two_columns_between_rules_too_short_to_span_page_columns_are_a_table() {
    let mut pieces = Vec::new();
    for (row, value) in ["31", "7", "19", "4", "22"].into_iter().enumerate() {
        let y = 103.0 + 14.0 * row as f64;
        pieces.push(piece("entry", 52.0, y));
        pieces.push(piece(value, 120.0, y));
    }
    for line in 0..12 {
        pieces.push(piece(
            "running text that fills the full measure of the page from margin to margin, with more",
            50.0,
            220.0 + 14.0 * line as f64,
        ));
    }
    let narrow = [ruling(100.0, 50.0, 160.0), ruling(175.0, 50.0, 160.0)];
    let tables = rule_bounded_tables(&narrow, &[], &pieces);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[4], ["entry", "22"]);
}

#[test]
fn a_long_cell_close_to_the_next_column_keeps_the_column_apart() {
    let rows = [
        ("Material", "Value"),
        ("first", "10"),
        ("second", "30"),
        ("longlonglonglonglong", "100"),
        ("third", "150"),
    ];
    let mut pieces = Vec::new();
    for (row, (name, value)) in rows.iter().enumerate() {
        let y = if row == 0 {
            103.0
        } else {
            104.0 + 14.0 * row as f64
        };
        pieces.push(piece(name, 52.0, y));
        pieces.push(piece(value, 156.0, y));
    }
    let rules = [
        ruling(100.0, 50.0, 200.0),
        ruling(115.0, 50.0, 200.0),
        ruling(176.0, 50.0, 200.0),
    ];
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[3], ["longlonglonglonglong", "100"]);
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

#[test]
fn rules_framing_the_whole_page_are_not_a_table() {
    let mut pieces = Vec::new();
    for row in 0..6 {
        let y = 103.0 + 14.0 * row as f64;
        for (cell, x) in ["term", "12", "note"].iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let rules = [ruling(100.0, 50.0, 350.0), ruling(190.0, 50.0, 350.0)];
    assert!(rule_bounded_tables(&rules, &[], &pieces).is_empty());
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

const HEADER_CELLS: [(f64, f64); 2] = [(72.0, 172.0), (172.0, 432.0)];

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
    let stripe = |top: f64, bottom: f64, rows: [[&str; 3]; 2]| NativeTable {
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

#[test]
fn a_row_without_a_label_below_a_labelled_table_stays_out() {
    let mut pieces = Vec::new();
    for (y, cells) in [
        (100.0, ["Region", "Growth", "Units"]),
        (114.0, ["Coast", "7.5%", "12"]),
        (128.0, ["North", "4.1%", "20"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    pieces.push(piece("July", 150.0, 142.0));
    pieces.push(piece("October", 250.0, 142.0));
    let table = NativeTable {
        bbox: Some((50.0, 98.0, 300.0, 140.0)),
        cells: vec![
            vec!["Region".into(), "Growth".into(), "Units".into()],
            vec!["Coast".into(), "7.5%".into(), "12".into()],
            vec!["North".into(), "4.1%".into(), "20".into()],
        ],
        score: 0.8,
        table_type: TableType::Ruled,
    };

    let joined = join_stacked_tables(vec![table], &pieces);

    assert_eq!(joined[0].cells.len(), 3);
}

#[test]
fn a_line_of_words_under_a_column_of_numbers_stays_out_of_the_table() {
    let mut pieces = Vec::new();
    for (y, cells) in [
        (100.0, ["North", "32", "22"]),
        (114.0, ["South", "37", "20"]),
        (128.0, ["Note", "Spring", "Autumn"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let mut table = NativeTable {
        bbox: Some((50.0, 98.0, 300.0, 126.0)),
        cells: vec![
            vec!["North".into(), "32".into(), "22".into()],
            vec!["South".into(), "37".into(), "20".into()],
        ],
        score: 0.8,
        table_type: TableType::Ruled,
    };
    let rows = text_rows(pieces.iter().collect());

    extend_with_trailing_rows(&mut table, &rows);

    assert_eq!(table.cells.len(), 2);
}

#[test]
fn a_table_between_rules_replaces_the_smaller_table_inside_it() {
    let table = |bbox: Bbox, rows: usize, columns: usize| NativeTable {
        bbox: Some(bbox),
        cells: vec![vec!["1".to_string(); columns]; rows],
        score: 0.8,
        table_type: TableType::Ruled,
    };
    let mut tables = vec![table((50.0, 120.0, 300.0, 160.0), 3, 4)];

    add_widening(
        &mut tables,
        vec![
            table((50.0, 90.0, 300.0, 200.0), 8, 4),
            table((40.0, 300.0, 200.0, 340.0), 2, 2),
        ],
    );
    add_widening(&mut tables, vec![table((50.0, 140.0, 300.0, 260.0), 9, 4)]);

    let boxes: Vec<Option<Bbox>> = tables.iter().map(|table| table.bbox).collect();
    assert_eq!(
        boxes,
        vec![
            Some((50.0, 90.0, 300.0, 200.0)),
            Some((40.0, 300.0, 200.0, 340.0)),
        ]
    );
}

#[test]
fn a_fill_inset_inside_a_cell_adds_no_column() {
    let mut paths = PathCollector::default();
    for (x0, x1) in [(72.0, 172.0), (172.0, 232.0), (232.0, 302.0)] {
        paths.rectangle([(x0, 200.0), (x1, 200.0), (x1, 215.0), (x0, 215.0)]);
        paths.fill();
        paths.rectangle([
            (x0 + 5.0, 200.5),
            (x1 - 5.0, 200.5),
            (x1 - 5.0, 214.0),
            (x0 + 5.0, 214.0),
        ]);
        paths.fill();
    }
    paths.rectangle([(72.0, 240.0), (302.0, 240.0), (302.0, 270.0), (72.0, 270.0)]);
    paths.fill();
    paths.rectangle([(72.0, 240.0), (302.0, 240.0), (302.0, 255.0), (72.0, 255.0)]);
    paths.fill();

    let mut xs: Vec<i64> = paths
        .shading_edges()
        .filter(|edge| edge.from.0 == edge.to.0)
        .map(|edge| edge.from.0 as i64)
        .collect();
    xs.sort_unstable();
    xs.dedup();
    let horizontal = paths
        .shading_edges()
        .filter(|edge| edge.from.1 == edge.to.1)
        .count();

    assert_eq!(xs, vec![72, 172, 232, 302]);
    assert_eq!(horizontal, 10);
}

fn course_table(total_row_starts_at: f64, rules_of_every_row: &[f64]) -> NativeTable {
    let rows = [100.0, 115.0, 130.0, 145.0, 160.0, 175.0];
    let horizontal: Vec<Ruling> = rows.iter().map(|&y| ruling(y, 50.0, 450.0)).collect();
    let mut vertical: Vec<Ruling> = [50.0, 350.0, 400.0, 450.0]
        .iter()
        .chain(rules_of_every_row)
        .map(|&x| ruling(x, 100.0, 175.0))
        .collect();
    vertical.push(ruling(total_row_starts_at, 160.0, 175.0));
    let mut pieces = vec![
        piece("Total of credits", 260.0, 162.0),
        piece("33", 355.0, 162.0),
    ];
    for (row, (course, credits, sector)) in [
        ("Labour Economics", "12", "SECS"),
        ("European Labour Law", "9", "IUS"),
        ("Data Analysis", "6", "STAT"),
        ("Information Systems", "6", "INF"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 102.0 + 15.0 * row as f64;
        pieces.push(piece(course, 55.0, y));
        pieces.push(piece(credits, 355.0, y));
        pieces.push(piece(sector, 405.0, y));
    }
    table_from_grid(&horizontal, &vertical, &pieces).expect("course table")
}

#[test]
fn a_cell_divided_in_one_row_only_adds_no_column_to_the_others() {
    let table = course_table(250.0, &[]);
    assert_eq!(table.cells[0], ["Labour Economics", "12", "SECS"]);
    assert_eq!(table.cells[4], ["Total of credits", "33", ""]);
}

#[test]
fn a_column_ruled_in_every_row_stays_though_no_row_fills_it_beside_its_neighbour() {
    let table = course_table(250.0, &[250.0]);
    assert_eq!(table.cells[0], ["Labour Economics", "", "12", "SECS"]);
    assert_eq!(table.cells[4], ["", "Total of credits", "33", ""]);
}

#[test]
fn value_columns_of_a_table_ruled_in_bands_stay_apart() {
    let horizontal: Vec<Ruling> = [100.0, 130.0, 160.0, 190.0]
        .iter()
        .map(|&y| ruling(y, 50.0, 300.0))
        .collect();
    let mut vertical: Vec<Ruling> = [50.0, 150.0, 200.0, 300.0]
        .iter()
        .map(|&x| ruling(x, 100.0, 190.0))
        .collect();
    vertical.push(ruling(250.0, 100.0, 130.0));
    let pieces = [
        piece("FLDZ", 55.0, 105.0),
        piece("1", 160.0, 105.0),
        piece("7", 260.0, 105.0),
        piece("FNSTSW", 55.0, 140.0),
        piece("3", 160.0, 140.0),
        piece("2", 210.0, 140.0),
        piece("FLDCW", 55.0, 170.0),
        piece("3", 160.0, 170.0),
        piece("1", 210.0, 170.0),
    ];
    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("port table");
    assert_eq!(table.cells[0], ["FLDZ", "1", "", "7"]);
    assert_eq!(table.cells[1], ["FNSTSW", "3", "2", ""]);
}

#[test]
fn levels_of_a_call_tree_keep_their_columns() {
    let horizontal: Vec<Ruling> = (0..=5)
        .map(|row| ruling(100.0 + 15.0 * row as f64, 50.0, 450.0))
        .collect();
    let vertical = [
        ruling(50.0, 100.0, 175.0),
        ruling(80.0, 100.0, 175.0),
        ruling(110.0, 145.0, 160.0),
        ruling(350.0, 100.0, 175.0),
        ruling(450.0, 100.0, 175.0),
    ];
    let mut pieces = Vec::new();
    for (row, (x, method, time)) in [
        (55.0, "main", "3000"),
        (85.0, "First", "2340"),
        (85.0, "Second", "360"),
        (115.0, "Helper", "200"),
        (85.0, "Third", "120"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 102.0 + 15.0 * row as f64;
        pieces.push(piece(method, x, y));
        pieces.push(piece(time, 355.0, y));
    }
    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("call tree");
    assert_eq!(table.cells[2], ["", "Second", "", "360"]);
    assert_eq!(table.cells[3], ["", "", "Helper", "200"]);
}

#[test]
fn joining_columns_does_not_make_a_diagram_full_enough_for_a_table() {
    let horizontal: Vec<Ruling> = (0..=8)
        .map(|row| ruling(100.0 + 15.0 * row as f64, 50.0, 450.0))
        .collect();
    let mut vertical: Vec<Ruling> = [50.0, 100.0, 450.0]
        .iter()
        .map(|&x| ruling(x, 100.0, 220.0))
        .collect();
    let mut pieces: Vec<TextPiece> = (0..6)
        .map(|row| piece("RAM", 55.0, 102.0 + 15.0 * row as f64))
        .collect();
    for (row, x) in [(0, 150.0), (2, 250.0), (4, 350.0), (6, 400.0)] {
        let y = 100.0 + 15.0 * row as f64;
        vertical.push(ruling(x, y, y + 15.0));
        pieces.push(piece("CPU", x + 5.0, y + 2.0));
    }
    assert!(table_from_grid(&horizontal, &vertical, &pieces).is_none());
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
    let mut table = NativeTable {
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
    let mut table = NativeTable {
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

fn ruled_body(pieces: &mut Vec<TextPiece<'static>>) -> NativeTable {
    for (y, cells) in [
        (100.0, ["North", "Calm", "Wet"]),
        (114.0, ["South", "Dry", "Cold"]),
        (128.0, ["West", "Mild", "Warm"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    NativeTable {
        bbox: Some((50.0, 98.0, 300.0, 140.0)),
        cells: vec![
            vec!["North".into(), "Calm".into(), "Wet".into()],
            vec!["South".into(), "Dry".into(), "Cold".into()],
            vec!["West".into(), "Mild".into(), "Warm".into()],
        ],
        score: 1.0,
        table_type: TableType::Ruled,
    }
}

#[test]
fn column_titles_just_above_a_ruled_grid_head_it() {
    let mut pieces = vec![piece("Morning", 150.0, 84.0), piece("Evening", 250.0, 84.0)];
    let mut table = ruled_body(&mut pieces);
    let rows = text_rows(pieces.iter().collect());

    extend_with_header_above(&mut table, &rows);

    assert_eq!(table.cells[0], vec!["", "Morning", "Evening"]);
    assert_eq!(table.cells.len(), 4);
}

#[test]
fn titles_between_a_caption_and_a_table_without_rules_head_it() {
    let mut pieces = with_prose_below_from(
        vec![
            piece("running text of the other column", -200.0, 84.0),
            piece("Table 2. Seasons by region", 52.0, 70.0),
            piece("Region", 52.0, 84.0),
            piece("Morning", 150.0, 84.0),
            piece("Evening light", 244.0, 84.0),
        ],
        220.0,
    );
    let mut table = ruled_body(&mut pieces);
    table.table_type = TableType::Aligned;

    let joined = join_stacked_tables(vec![table], &pieces);

    assert_eq!(joined[0].cells[0], ["Region", "Morning", "Evening light"]);
    assert_eq!(joined[0].cells.len(), 4);
    assert!(joined[0].bbox.unwrap().2 >= 309.0);
}

#[test]
fn a_caption_whose_last_word_passes_a_gutter_does_not_head_the_grid() {
    let mut pieces = vec![
        piece("A caption of the", 126.0, 84.0),
        piece("kinds", 212.0, 84.0),
    ];
    let mut table = ruled_body(&mut pieces);
    let rows = text_rows(pieces.iter().collect());

    extend_with_header_above(&mut table, &rows);

    assert_eq!(table.cells.len(), 3);
}

#[test]
fn the_last_line_of_a_paragraph_above_a_ruled_grid_stays_out() {
    let mut pieces = vec![
        piece("The readings below were", 52.0, 70.0),
        piece("taken at", 150.0, 84.0),
        piece("dawn", 250.0, 84.0),
    ];
    let mut table = ruled_body(&mut pieces);
    let rows = text_rows(pieces.iter().collect());

    extend_with_header_above(&mut table, &rows);

    assert_eq!(table.cells.len(), 3);
}

#[test]
fn columns_come_from_the_body_when_a_long_header_crosses_them() {
    let mut pieces = vec![
        piece("Item", 52.0, 100.0),
        piece("First group name", 120.0, 100.0),
        piece("Second", 230.0, 100.0),
    ];
    for (y, cells) in [
        (114.0, ["Count", "12", "40", "7"]),
        (128.0, ["Used", "10", "38", "5"]),
        (142.0, ["Kept", "9", "31", "2"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 120.0, 175.0, 230.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let rows = text_rows(pieces.iter().collect());

    let gutters = body_gutters(&rows, 10.0).unwrap();

    assert_eq!(gutters.len(), 3);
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
fn a_sentence_running_across_the_columns_is_not_their_header() {
    let mut pieces = vec![piece(
        "Now the first worker is idle again so it steals the oldest task left",
        52.0,
        103.0,
    )];
    for row in 1..5 {
        let y = 104.0 + 14.0 * row as f64;
        for (cell, x) in ["task", "12", "done"].iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    let rules = [ruling(100.0, 50.0, 400.0), ruling(175.0, 50.0, 400.0)];
    assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).is_empty());
}

#[test]
fn a_contents_page_between_rules_is_not_a_table() {
    let mut pieces = Vec::new();
    three_column_band(
        &mut pieces,
        &[
            ["1", "Getting Started", "1"],
            ["2", "Ownership", "14"],
            ["3", "Structs", "29"],
            ["4", "Enums", "41"],
        ],
    );
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(162.0, 50.0, 350.0),
    ];
    assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).is_empty());
}

#[test]
fn a_contents_page_set_in_two_columns_is_not_a_table() {
    let pieces = grid_pieces(
        &[
            ["Setup", "176", "Scripts", "188"],
            ["Users", "176", "Roles", "189"],
            ["Models", "177", "Sessions", "194"],
            ["Items", "180", "Summary", "204"],
        ],
        14.0,
    );
    assert!(aligned_tables(&with_prose_below(pieces)).is_empty());
}

#[test]
fn a_column_of_quantities_or_ranks_does_not_make_a_contents_page() {
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(162.0, 50.0, 350.0),
    ];
    for rows in [
        [
            ["SSP100", "1", "2.22"],
            ["SSP28", "1", "1.42"],
            ["SSP4S", "1", "0.64"],
            ["SSP9S", "1", "0.85"],
        ],
        [
            ["1", "Norway", "52.6"],
            ["2", "Sweden", "52.2"],
            ["3", "Finland", "50.0"],
            ["4", "Iceland", "50.0"],
        ],
        [
            ["Intro to Business", "1201", "3"],
            ["Macroeconomics", "2101", "3"],
            ["Composition", "1101", "4"],
            ["College Algebra", "1111", "4"],
        ],
    ] {
        let mut pieces = Vec::new();
        three_column_band(&mut pieces, &rows);
        let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
        assert_eq!(tables.len(), 1, "{rows:?}");
        assert_eq!(tables[0].cells[3], rows[3]);
    }
}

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

#[test]
fn rules_between_the_rows_keep_the_first_and_the_last_row() {
    let (rules, pieces) = scores_ruled_between_rows(50.0);
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below_from(pieces, 240.0));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 5);
    assert_eq!(tables[0].cells[0], ["2019 Average", "0.26", "2.06"]);
    assert_eq!(tables[0].cells[4], ["2023 Average", "0.10", "2.29"]);
}

#[test]
fn text_away_from_rows_ruled_apart_is_no_row_of_theirs() {
    let (rules, mut pieces) = scores_ruled_between_rows(50.0);
    pieces.retain(|piece| (110.0..180.0).contains(&piece.bbox.1));
    pieces.push(piece("Average scores by year", 52.0, 105.0));
    pieces.push(piece("Source: school district", 52.0, 185.0));
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below_from(pieces, 240.0));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 3);
}

#[test]
fn an_outer_row_that_runs_on_past_the_rule_pitch_is_not_cut() {
    let (rules, mut pieces) = scores_ruled_between_rows(50.0);
    pieces.push(piece("and every later year", 52.0, 197.0));
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below_from(pieces, 240.0));
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells.len(), 4);
    assert_eq!(tables[0].cells[0], ["2019 Average", "0.26", "2.06"]);
}

#[test]
fn a_table_beside_a_ruled_chart_is_still_found() {
    let (mut rules, mut pieces) = scores_ruled_between_rows(400.0);
    for y in [100.0, 150.0, 200.0] {
        rules.push(ruling(y, 50.0, 350.0));
    }
    for (text, x, y) in [
        ("+0.34", 120.0, 115.0),
        ("+0.36", 280.0, 115.0),
        ("-0.05", 90.0, 130.0),
        ("-0.03", 240.0, 130.0),
    ] {
        pieces.push(piece(text, x, y));
    }
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below_from(pieces, 240.0));
    assert!(
        tables
            .iter()
            .any(|table| table.cells.iter().any(|row| row[0] == "2021 Average"))
    );
}

#[test]
fn boxes_drawn_inside_the_rules_make_a_diagram() {
    let mut pieces = Vec::new();
    three_column_band(
        &mut pieces,
        &[
            ["stack", "queue", "heap"],
            ["frame", "task", "block"],
            ["frame", "task", "block"],
            ["frame", "task", "block"],
        ],
    );
    let pieces = with_prose_below(pieces);
    let rules = [
        ruling(100.0, 50.0, 350.0),
        ruling(115.0, 50.0, 350.0),
        ruling(162.0, 50.0, 350.0),
    ];
    let boxes: Vec<Ruling> = [48.0, 140.0, 240.0, 330.0]
        .iter()
        .map(|&x| ruling(x, 118.0, 158.0))
        .collect();
    assert_eq!(rule_bounded_tables(&rules, &[], &pieces).len(), 1);
    assert!(rule_bounded_tables(&rules, &boxes, &pieces).is_empty());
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

#[test]
fn lines_aligned_across_columns_split_a_band_without_row_rules() {
    let (horizontal, vertical) = column_rules_without_row_rules();
    let pieces = vec![
        piece("No.", 45.0, 104.0),
        piece("Member", 85.0, 104.0),
        piece("Votes", 255.0, 104.0),
        piece("1", 45.0, 122.0),
        piece("Northern alliance", 85.0, 122.0),
        piece("410", 255.0, 122.0),
        piece("2", 45.0, 136.0),
        piece("River district", 85.0, 136.0),
        piece("party", 85.0, 148.0),
        piece("385", 255.0, 136.0),
        piece("3", 45.0, 162.0),
        piece("Coastal union", 85.0, 162.0),
        piece("97", 255.0, 162.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(
        table.cells,
        vec![
            vec!["No.", "Member", "Votes"],
            vec!["1", "Northern alliance", "410"],
            vec!["2", "River district party", "385"],
            vec!["3", "Coastal union", "97"],
        ]
    );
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

fn grid_of(rows: &[f64], columns: &[f64]) -> (Vec<Ruling>, Vec<Ruling>) {
    let (left, right) = (columns[0], columns[columns.len() - 1]);
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    let horizontal = rows.iter().map(|&y| ruling(y, left, right)).collect();
    let vertical = columns.iter().map(|&x| ruling(x, top, bottom)).collect();
    (horizontal, vertical)
}

#[test]
fn rows_ruled_off_in_groups_follow_their_values() {
    let (horizontal, vertical) = grid_of(&[100., 118., 164., 210.], &[40., 140., 200., 260., 330.]);
    let rows = [
        (104., ["Pay from", "None", "One", "Two"]),
        (121., ["0 to 99", "0", "10", "20"]),
        (135., ["100 to 199", "5", "", "25"]),
        (149., ["200 to 299", "7", "17", "27"]),
        (167., ["300 to 399", "9", "19", "29"]),
        (181., ["400 to 499", "11", "21", "31"]),
        (195., ["500 and over", "13", "23", "33"]),
    ];
    let pieces: Vec<TextPiece> = rows
        .iter()
        .flat_map(|(y, cells)| {
            cells
                .iter()
                .zip([45., 145., 205., 265.])
                .filter(|(text, _)| !text.is_empty())
                .map(|(text, x)| piece(text, x, *y))
        })
        .collect();

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(table.cells, rows.map(|(_, cells)| cells));
}

#[test]
fn column_rules_of_the_same_height_join_the_grid_their_neighbours_start() {
    let horizontal = vec![ruling(106.0, 40.0, 120.0), ruling(182.0, 40.0, 120.0)];
    let mut vertical: Vec<Ruling> = [40.0, 120.0, 200.0, 260.0, 330.0]
        .into_iter()
        .map(|x| ruling(x, 80.0, 200.0))
        .collect();
    vertical.push(ruling(500.0, 300.0, 400.0));
    let grids = connected_grids(&horizontal, &vertical);
    assert_eq!(grids.len(), 1);
    let positions: Vec<f64> = grids[0].1.iter().map(|ruling| ruling.pos).collect();
    assert_eq!(positions, [40.0, 120.0, 200.0, 260.0, 330.0]);
}

#[test]
fn same_height_lines_of_a_diagram_do_not_extend_a_grid() {
    let horizontal = vec![
        ruling(100.0, 40.0, 120.0),
        ruling(130.0, 40.0, 120.0),
        ruling(160.0, 40.0, 120.0),
    ];
    let vertical: Vec<Ruling> = [40.0, 120.0, 200.0, 280.0]
        .into_iter()
        .map(|x| ruling(x, 100.0, 160.0))
        .collect();
    let pieces = vec![
        piece("Box A", 50.0, 110.0),
        piece("Tunnel", 210.0, 112.0),
        piece("Box C", 50.0, 140.0),
        piece("B", 130.0, 140.0),
        piece("E", 290.0, 140.0),
    ];
    let tables = grid_tables(&horizontal, &vertical, &pieces, None);
    assert!(
        tables.iter().all(|table| columns(table) < 3),
        "{:?}",
        tables.iter().map(|table| &table.cells).collect::<Vec<_>>()
    );
}

#[test]
fn a_ruled_table_beside_another_keeps_its_own_columns() {
    let horizontal = vec![
        ruling(100.0, 40.0, 120.0),
        ruling(200.0, 40.0, 120.0),
        ruling(100.0, 300.0, 400.0),
        ruling(200.0, 300.0, 400.0),
    ];
    let vertical: Vec<Ruling> = [40.0, 120.0, 300.0, 400.0]
        .into_iter()
        .map(|x| ruling(x, 100.0, 200.0))
        .collect();
    assert_eq!(connected_grids(&horizontal, &vertical).len(), 2);
}

#[test]
fn rows_under_section_underlines_follow_the_values_of_their_line() {
    let horizontal = vec![ruling(106.0, 40.0, 120.0), ruling(182.0, 40.0, 120.0)];
    let vertical: Vec<Ruling> = [40.0, 120.0, 200.0, 260.0, 330.0]
        .into_iter()
        .map(|x| ruling(x, 80.0, 200.0))
        .collect();
    let pieces = vec![
        piece("Logic", 45.0, 84.0),
        piece("instructions", 45.0, 94.0),
        piece("PAND PANDN", 45.0, 110.0),
        piece("POR PXOR", 45.0, 122.0),
        piece("v,v", 125.0, 122.0),
        piece("1", 205.0, 122.0),
        piece("p015", 265.0, 122.0),
        piece("PTEST", 45.0, 134.0),
        piece("v,m", 125.0, 134.0),
        piece("2", 205.0, 134.0),
        piece("p0 p5", 265.0, 134.0),
        piece("PSLLW/D/Q", 45.0, 146.0),
        piece("PSRAW/D/Q", 45.0, 158.0),
        piece("mm,mm", 125.0, 158.0),
        piece("1", 205.0, 158.0),
        piece("p0", 265.0, 158.0),
        piece("Strings", 45.0, 170.0),
        piece("PCMPESTRI", 45.0, 186.0),
        piece("x,x,i", 125.0, 186.0),
        piece("8", 205.0, 186.0),
        piece("6p05", 265.0, 186.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(
        table.cells,
        vec![
            vec!["Logic instructions", "", "", ""],
            vec!["PAND PANDN POR PXOR", "v,v", "1", "p015"],
            vec!["PTEST", "v,m", "2", "p0 p5"],
            vec!["PSLLW/D/Q PSRAW/D/Q", "mm,mm", "1", "p0"],
            vec!["Strings", "", "", ""],
            vec!["PCMPESTRI", "x,x,i", "8", "6p05"],
        ]
    );
}

#[test]
fn double_rule_connects_header_to_the_rest_of_the_table() {
    let horizontal = [100., 114., 116.4, 131., 146.].map(|y| ruling(y, 40., 280.));
    let vertical: Vec<_> = [40., 120., 200., 280.]
        .into_iter()
        .flat_map(|x| [ruling(x, 100.2, 113.8), ruling(x, 116.6, 145.8)])
        .collect();
    let pieces = [
        piece("Kind", 48., 102.),
        piece("Before", 125., 102.),
        piece("After", 205., 102.),
        piece("Alpha", 48., 119.),
        piece("10", 125., 119.),
        piece("5", 205., 119.),
        piece("Beta", 48., 133.),
        piece("20", 125., 133.),
        piece("4", 205., 133.),
    ];
    let tables = grid_tables(&horizontal, &vertical, &pieces, None);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].cells[0], ["Kind", "Before", "After"]);
    assert_eq!(tables[0].cells.len(), 3);
}

#[test]
fn shared_stub_follows_aligned_rows_of_measurements() {
    let horizontal = [100., 115., 161.].map(|y| ruling(y, 40., 360.));
    let vertical = [40., 120., 200., 280., 360.].map(|x| ruling(x, 100., 161.));
    let mut pieces = vec![
        piece("Group", 45., 102.),
        piece("Trial", 125., 102.),
        piece("Min", 205., 102.),
        piece("Max", 285., 102.),
        piece("Set A", 45., 133.),
    ];
    for (y, label, min, max) in [
        (118., "One", "1", "3"),
        (133., "Two", "2", "5"),
        (148., "Three", "4", "8"),
    ] {
        pieces.extend([
            piece(label, 125., y),
            piece(min, 205., y),
            piece(max, 285., y),
        ]);
    }
    let table = table_from_grid(&horizontal, &vertical, &pieces).unwrap();
    assert_eq!(table.cells[1], ["Set A", "One", "1", "3"]);
    assert_eq!(table.cells[3], ["Set A", "Three", "4", "8"]);
}

#[test]
fn cells_that_all_wrap_together_stay_one_row() {
    let (horizontal, vertical) = column_rules_without_row_rules();
    let pieces = vec![
        piece("Source", 45.0, 104.0),
        piece("Description", 85.0, 104.0),
        piece("Year", 255.0, 104.0),
        piece("Green", 45.0, 122.0),
        piece("A program that teaches", 85.0, 122.0),
        piece("2005", 255.0, 122.0),
        piece("schools", 45.0, 136.0),
        piece("children to sort waste", 85.0, 136.0),
        piece("program", 45.0, 150.0),
        piece("and save energy", 85.0, 150.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(table.cells.len(), 2);
    assert_eq!(table.cells[1][0], "Green schools program");
    assert_eq!(table.cells[1][2], "2005");
}

#[test]
fn a_table_that_rules_off_its_rows_keeps_wrapped_rows_whole() {
    let horizontal: Vec<Ruling> = [100.0, 118.0, 132.0, 146.0, 174.0, 188.0]
        .into_iter()
        .map(|y| ruling(y, 40.0, 330.0))
        .collect();
    let vertical: Vec<Ruling> = [40.0, 160.0, 250.0, 330.0]
        .into_iter()
        .map(|x| ruling(x, 100.0, 188.0))
        .collect();
    let pieces = vec![
        piece("Recipe", 45.0, 104.0),
        piece("Crates", 165.0, 104.0),
        piece("Tags", 255.0, 104.0),
        piece("Sort a list", 45.0, 121.0),
        piece("rayon", 165.0, 121.0),
        piece("parallel", 255.0, 121.0),
        piece("Hash a file", 45.0, 135.0),
        piece("ring", 165.0, 135.0),
        piece("crypto", 255.0, 135.0),
        piece("Draw a fractal", 45.0, 149.0),
        piece("threadpool", 165.0, 149.0),
        piece("science", 255.0, 149.0),
        piece("in parallel", 45.0, 161.0),
        piece("image", 165.0, 161.0),
        piece("render", 255.0, 161.0),
        piece("Walk a tree", 45.0, 177.0),
        piece("walkdir", 165.0, 177.0),
        piece("files", 255.0, 177.0),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(table.cells.len(), 5);
    assert_eq!(
        table.cells[3],
        vec![
            "Draw a fractal in parallel",
            "threadpool image",
            "science render"
        ]
    );
}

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
fn a_sentence_between_two_tables_of_one_width_keeps_them_apart() {
    let page_top = 792.0;
    let mut paths = PathCollector::default();
    let mut pieces = Vec::new();
    let fields = [
        ["#", "Field", "Meaning"],
        ["1", "serial", "number of the lamp"],
        ["2", "installationMoment1", "day it was set up"],
        ["3", "maker", "who built it"],
        ["4", "year", "when it was built"],
    ];
    for (top, meaning) in [(100.0, 208.0), (228.0, 200.0)] {
        for row in 0..=fields.len() {
            let y = page_top - (top + 18.0 * row as f64);
            paths.move_to((72.0, y));
            paths.line_to((432.0, y));
            paths.stroke();
        }
        for (row, cells) in fields.iter().enumerate() {
            let y = top + 18.0 * row as f64 + 4.0;
            let longest = if meaning < 208.0 { 16 } else { 19 };
            let field = &cells[1][..cells[1].len().min(longest)];
            pieces.push(piece(cells[0], 78.0, y));
            pieces.push(piece(field, 100.0, y));
            pieces.push(piece(cells[2], meaning, y));
        }
    }
    let between = "The fields in the second table describe the parts of one lamp";
    pieces.push(piece(between, 78.0, 208.0));

    let tables = detect(
        &paths,
        page_top,
        None,
        &with_prose_below_from(pieces, 340.0),
    );

    let shapes: Vec<_> = tables
        .iter()
        .map(|table| (table.cells.len(), columns(table)))
        .collect();
    assert_eq!(shapes, [(5, 3), (5, 3)], "{tables:?}");
}

fn read_between_rules(rows: &[(&'static str, &'static str)]) -> Vec<Vec<Vec<String>>> {
    let bottom = 84.0 + 18.0 * rows.len() as f64;
    let rules = [60.0, 80.0, bottom].map(|y| ruling(y, 50.0, 350.0));
    let mut pieces = vec![piece("Lamps", 50.0, 66.0)];
    for (row, (mark, text)) in rows.iter().enumerate() {
        let y = 84.0 + 18.0 * row as f64;
        pieces.push(piece(mark, 60.0, y));
        pieces.push(piece(text, 100.0, y));
    }
    let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
    tables.into_iter().map(|table| table.cells).collect()
}

#[test]
fn a_list_between_two_rules_is_no_table() {
    let tables = read_between_rules(&[
        ("1", "install the lamps"),
        ("\u{2022}", "red lamp"),
        ("\u{2022}", "green lamp"),
        ("\u{2022}", "blue lamp"),
    ]);

    assert!(tables.is_empty(), "{tables:?}");
}

#[test]
fn a_table_that_explains_its_marks_stays_a_table() {
    let tables = read_between_rules(&[
        ("Mark", "Meaning"),
        ("\u{2022}", "lamp on"),
        ("\u{25e6}", "lamp off"),
        ("\u{25a0}", "no lamp"),
    ]);

    assert_eq!(
        tables,
        [[
            ["Lamps", ""],
            ["Mark", "Meaning"],
            ["\u{2022}", "lamp on"],
            ["\u{25e6}", "lamp off"],
            ["\u{25a0}", "no lamp"],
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

fn covered_by_trying_every_pair(fills: &[(Bbox, Vec<Segment>)]) -> Vec<bool> {
    use super::paths::{area, pads};
    fills
        .iter()
        .enumerate()
        .map(|(index, (bbox, _))| {
            fills.iter().enumerate().any(|(other, (outer, _))| {
                other != index
                    && pads(*bbox, *outer)
                    && (area(*outer) > area(*bbox)
                        || (area(*outer) == area(*bbox) && other < index))
            })
        })
        .collect()
}

#[test]
fn covering_fills_tried_from_the_left_agree_with_trying_every_pair() {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |range: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % range
    };
    for _ in 0..5_000 {
        let mut boxes: Vec<Bbox> = Vec::new();
        for _ in 0..(1 + next(12)) {
            let bbox = match (boxes.last().copied(), next(4)) {
                (Some((x0, y0, x1, y1)), 0 | 1) => {
                    let inset = |extent: f64, step: u64| -2.5 + extent * step as f64 / 40.0;
                    let (w, h) = (x1 - x0, y1 - y0);
                    (
                        x0 + inset(w, next(14)),
                        y0 + inset(h, next(14)),
                        x1 - inset(w, next(14)),
                        y1 - inset(h, next(14)),
                    )
                }
                (Some(bbox), 2) => bbox,
                _ => {
                    let (x0, y0) = (next(40) as f64 * 2.5, next(40) as f64 * 2.5);
                    (
                        x0,
                        y0,
                        x0 + 8.0 + next(30) as f64 * 2.5,
                        y0 + 8.0 + next(30) as f64 * 2.5,
                    )
                }
            };
            boxes.push(if next(50) == 0 {
                (f64::NAN, bbox.1, bbox.2, bbox.3)
            } else {
                bbox
            });
        }
        let paths = PathCollector {
            fills: boxes
                .iter()
                .enumerate()
                .map(|(index, &bbox)| {
                    let mark = index as f64;
                    (
                        bbox,
                        vec![Segment {
                            from: (mark, 0.0),
                            to: (mark, 1.0),
                        }],
                    )
                })
                .collect(),
            ..PathCollector::default()
        };
        let kept: Vec<f64> = paths
            .shading_edges()
            .map(|segment| segment.from.0)
            .collect();
        let expected: Vec<f64> = covered_by_trying_every_pair(&paths.fills)
            .into_iter()
            .enumerate()
            .filter(|&(_, covered)| !covered)
            .map(|(index, _)| index as f64)
            .collect();
        assert_eq!(kept, expected, "{boxes:?}");
    }
}
