use super::*;

fn rows_of_band<const COLUMNS: usize>(
    xs: &[f64],
    lines: &[(f64, [&str; COLUMNS])],
) -> Vec<Vec<String>> {
    let column = |col: usize| {
        lines
            .iter()
            .filter(move |(_, cells)| !cells[col].is_empty())
            .map(move |&(y, cells)| {
                let text = cells[col].trim_matches('`');
                TextPiece {
                    monospace: text.len() < cells[col].len(),
                    ..piece(text, xs[col] + 5.0, y)
                }
            })
            .collect()
    };
    let pieces: [Vec<TextPiece>; COLUMNS] = std::array::from_fn(column);
    let band = pieces.iter().map(|cell| cell.iter().collect()).collect();
    split_unruled_rows(band, xs, 2)
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect()
}

#[test]
fn each_line_of_a_column_of_values_is_a_row() {
    let xs = [40., 140., 220., 280.];
    let lines = [
        (120., ["0 to 99", "None", "20"]),
        (134., ["100 to 199", "", "25"]),
        (148., ["200 to 299", "7 (9 at night)", "30"]),
        (162., ["300 to 399", "9 (11 at night)", "35"]),
    ];

    assert_eq!(rows_of_band(&xs, &lines), lines.map(|(_, cells)| cells));
    let without_the_last_column = lines.map(|(y, [range, value, _])| (y, [range, value, "", ""]));
    assert_eq!(
        rows_of_band(&[40., 140., 220., 280., 330.], &without_the_last_column),
        without_the_last_column.map(|(_, cells)| cells)
    );
}

#[test]
fn two_numbers_among_the_lines_of_a_sentence_tell_no_rows() {
    let lines = [
        (120., ["A press with", "Made from the end of"]),
        (131., ["Rollers and a", "1961"]),
        (142., ["Table that moves", "until the summer of"]),
        (153., ["On rails", "1974"]),
        (164., ["and on wheels", ""]),
    ];

    assert_eq!(rows_of_band(&[40., 140., 250.], &lines).len(), 1);
}

#[test]
fn a_number_alone_in_its_column_tells_no_rows() {
    let lines = [
        (120., ["5.", "Work out what is due on the", ""]),
        (134., ["", "Whole of line 4", "5."]),
    ];

    assert_eq!(rows_of_band(&[40., 80., 230., 280.], &lines).len(), 1);
}

#[test]
fn values_alone_in_their_band_are_rows() {
    let lines = [
        (120., ["", "1,000 1,025 101", ""]),
        (134., ["", "1,025 1,050 104", ""]),
    ];

    assert_eq!(
        rows_of_band(&[40., 100., 190., 330.], &lines),
        lines.map(|(_, cells)| cells)
    );
}

#[test]
fn a_value_over_another_beside_nothing_more_stays_in_its_row() {
    let lines = [(120., ["main", "3000", "1"]), (134., ["", "", "3"])];

    assert_eq!(
        rows_of_band(&[40., 140., 200., 260.], &lines),
        [["main", "3000", "1 3"]]
    );
}

#[test]
fn a_label_midway_between_rows_is_given_to_each() {
    let xs = [40., 160., 260., 330.];
    let two = [
        (120., ["", "under 40", "15"]),
        (127., ["Alone", "", ""]),
        (134., ["", "40 or more", "17"]),
    ];
    assert_eq!(
        rows_of_band(&xs, &two),
        [["Alone", "under 40", "15"], ["Alone", "40 or more", "17"]]
    );

    let three = [
        (150., ["", "both under 40", "30"]),
        (164., ["Together", "one of them", "33"]),
        (178., ["", "neither", "36"]),
    ];
    assert_eq!(
        rows_of_band(&xs, &three),
        [
            ["Together", "both under 40", "30"],
            ["Together", "one of them", "33"],
            ["Together", "neither", "36"],
        ]
    );
}

#[test]
fn a_value_beside_the_middle_one_of_three_rows_is_of_that_row() {
    let lines = [
        (120., ["Nickel", "5.3", ""]),
        (134., ["Rhodium", "4.57", "5.70"]),
        (148., ["Palladium", "4.61", ""]),
    ];

    assert_eq!(
        rows_of_band(&[40., 140., 200., 260.], &lines),
        lines.map(|(_, cells)| cells)
    );
}

#[test]
fn short_entries_centred_in_their_cell_start_rows() {
    let (horizontal, vertical) = grid_of(&[100., 118., 178., 196.], &[40., 90., 140., 190., 330.]);
    let pieces = [
        piece("From", 45., 104.),
        piece("To", 110., 104.),
        piece("Moves", 153., 104.),
        piece("Found by", 195., 104.),
        piece("c1", 60., 141.),
        piece("e1", 110., 120.),
        piece("20", 160., 120.),
        piece("b4", 110., 134.),
        piece("20", 160., 134.),
        piece("e4", 110., 148.),
        piece("21", 160., 148.),
        piece("e7", 110., 162.),
        piece("22", 160., 162.),
        piece("a search by machine", 195., 141.),
        piece("d3", 60., 182.),
        piece("a5", 110., 182.),
        piece("21", 160., 182.),
        piece("its author", 195., 182.),
    ];

    let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

    assert_eq!(
        table.cells,
        [
            ["From", "To", "Moves", "Found by"],
            ["c1", "e1", "20", "a search by machine"],
            ["c1", "b4", "20", "a search by machine"],
            ["c1", "e4", "21", "a search by machine"],
            ["c1", "e7", "22", "a search by machine"],
            ["d3", "a5", "21", "its author"],
        ]
    );
}

#[test]
fn a_title_beside_no_value_is_a_row_of_its_own() {
    let xs = [40., 180., 250., 330.];
    let lines = [
        (120., ["Kinds of payer, all ages", "", ""]),
        (134., ["counted", "", ""]),
        (148., ["Shop . . . . . . . . . . .", "8", "160"]),
        (162., ["larger payers", "", ""]),
        (176., ["Factory...................", "21", "610"]),
        (190., ["all others", "", ""]),
        (204., ["Stall", "2", "40"]),
    ];
    assert_eq!(
        rows_of_band(&xs, &lines),
        [
            ["Kinds of payer, all ages counted", "", ""],
            ["Shop . . . . . . . . . . .", "8", "160"],
            ["larger payers", "", ""],
            ["Factory...................", "21", "610"],
            ["all others", "", ""],
            ["Stall", "2", "40"],
        ]
    );

    let above_rows_without_a_label = [
        (120., ["Moves", "", ""]),
        (134., ["", "r", "1"]),
        (148., ["", "m", "2"]),
        (162., ["", "m", "4"]),
    ];
    assert_eq!(
        rows_of_band(&xs, &above_rows_without_a_label),
        above_rows_without_a_label.map(|(_, cells)| cells)
    );
}

#[test]
fn a_line_between_two_rows_goes_to_the_one_it_stands_closer_to() {
    let lines = [
        (120., ["LOAD", "4", "Longer from"]),
        (131., ["", "", "a far page"]),
        (159., ["", "", "Shorter when"]),
        (170., ["JUMP", "9", "foreseen"]),
    ];

    assert_eq!(
        rows_of_band(&[40., 110., 170., 330.], &lines),
        [
            ["LOAD", "4", "Longer from a far page"],
            ["JUMP", "9", "Shorter when foreseen"],
        ]
    );
}

#[test]
fn names_stacked_nearer_the_row_below_go_with_it() {
    let lines = [
        (120., ["MULQ", "x,x,i", "18"]),
        (133., ["LASTED,", "", ""]),
        (144., ["NEXTED", "", ""]),
        (155., ["", "x,x", "2"]),
    ];

    assert_eq!(
        rows_of_band(&[40., 95., 150., 200.], &lines),
        [["MULQ", "x,x,i", "18"], ["LASTED, NEXTED", "x,x", "2"]]
    );
}

#[test]
fn a_value_in_parentheses_under_another_one_stays_in_its_cell() {
    let lines = [
        (120., ["copy", "22.2", "126.9"]),
        (134., ["", "(7.9)", "(52.5)"]),
        (150., ["share", "3.5", "3.6"]),
        (164., ["", "(2.4)", "(2.5)"]),
    ];

    assert_eq!(
        rows_of_band(&[40., 140., 200., 260.], &lines),
        [
            ["copy", "22.2 (7.9)", "126.9 (52.5)"],
            ["share", "3.5 (2.4)", "3.6 (2.5)"],
        ]
    );
}

#[test]
fn a_value_that_goes_on_under_itself_stays_in_one_row() {
    let xs = [40., 140., 200., 260.];
    let ranges = [
        (102., ["", "0 -", "1,000 -"]),
        (109., ["Pay", "", ""]),
        (116., ["", "999", "1,999"]),
    ];
    assert_eq!(
        rows_of_band(&xs, &ranges),
        [["Pay", "0 -\n999", "1,000 -\n1,999"]]
    );

    let registers = [
        (102., ["Free to use", "`R8-R11,`", "`RSI,`"]),
        (116., ["Without saving", "`XMM0`", "`RDI`"]),
    ];
    assert_eq!(rows_of_band(&xs, &registers).len(), 1);
}

#[test]
fn a_sentence_beside_two_values_is_not_cut_between_them() {
    let lines = [
        (122., ["1", "A scheme that shows the whole", "12"]),
        (136., ["", "village how to sort its waste", "15"]),
    ];

    assert_eq!(rows_of_band(&[40., 80., 250., 330.], &lines).len(), 1);
}

#[test]
fn each_word_of_code_in_a_column_starts_a_row() {
    let lines = [
        (120., ["`MAX_AREA`", "Largest area that a process", "•"]),
        (131., ["", "may take in the whole memory", ""]),
        (142., ["`MAX_FILES`", "Files it may open (at once)", ""]),
        (153., ["`MAX_LOAD`", "Share of the processor that", "•"]),
        (164., ["", "it may use", ""]),
    ];

    assert_eq!(
        rows_of_band(&[40., 120., 280., 330.], &lines),
        [
            [
                "MAX_AREA",
                "Largest area that a process may take in the whole memory",
                "•"
            ],
            ["MAX_FILES", "Files it may open (at once)", ""],
            ["MAX_LOAD", "Share of the processor that it may use", "•"],
        ]
    );
}

#[test]
fn values_in_the_code_font_are_rows() {
    let lines = [(120., ["`4096`", "`2.05`"]), (134., ["`16384`", "`2.06`"])];

    assert_eq!(
        rows_of_band(&[40., 140., 220.], &lines),
        [["4096", "2.05"], ["16384", "2.06"]]
    );
}

#[test]
fn words_of_code_stacked_in_two_cells_stay_in_one_row() {
    let lines = [
        (120., ["`ReadAll`", "None", "`ReadAll`"]),
        (134., ["`WriteAll`", "", "`WriteAll`"]),
    ];

    assert_eq!(
        rows_of_band(&[40., 110., 160., 230.], &lines),
        [["ReadAll WriteAll", "None", "ReadAll WriteAll"]]
    );
}

#[test]
fn lines_level_in_every_column_are_rows_even_where_code_could_go_on() {
    let lines = [
        (120., ["`open(){`", "`open(){`"]),
        (130., ["`print(\"main-open\");`", "`print(\"side-open\");`"]),
        (140., ["`}`", "`}`"]),
    ];

    assert_eq!(rows_of_band(&[40., 160., 280.], &lines).len(), 3);
}

#[test]
fn a_row_that_wraps_in_every_column_stays_whole_among_the_others() {
    let lines = [
        (120., ["Input can be read", "r", "`IN`"]),
        (134., ["Output can be sent", "w", "`OUT`"]),
        (148., ["The peer closed its", "rw", "`IN | OUT |`"]),
        (162., ["end of the socket", "", "`HANGUP`"]),
    ];

    let rows = rows_of_band(&[40., 160., 200., 260.], &lines);

    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[2],
        [
            "The peer closed its end of the socket",
            "rw",
            "IN | OUT | HANGUP"
        ]
    );
}

#[test]
fn a_name_after_a_slash_goes_with_the_one_before_it() {
    let lines = [
        (120., ["`POLL /`", "29", "I/O possible"]),
        (134., ["`IO`", "", ""]),
        (148., ["`KILL`", "9", "Sure kill"]),
    ];

    assert_eq!(
        rows_of_band(&[40., 120., 160., 260.], &lines),
        [
            ["POLL / IO", "29", "I/O possible"],
            ["KILL", "9", "Sure kill"]
        ]
    );
}

#[test]
fn a_word_of_code_cut_at_the_edge_of_its_cell_starts_no_row() {
    let lines = [
        (120., ["`Poll::Pend`", "Tells that it is not done"]),
        (134., ["`ing`", "Wakes the task later"]),
    ];

    assert_eq!(rows_of_band(&[40., 100., 280.], &lines).len(), 1);
}

#[test]
fn a_column_of_marks_tells_the_rows() {
    let xs = [40., 120., 160., 200., 330.];
    let lines = [
        (120., ["chmod", "•", "", "The same for its kin that"]),
        (131., ["", "", "", "takes an open file"]),
        (142., ["mkdir", "", "", ""]),
        (145., ["", "", "•", ""]),
        (156., ["rename", "•", "•", ""]),
    ];

    assert_eq!(
        rows_of_band(&xs, &lines),
        [
            [
                "chmod",
                "•",
                "",
                "The same for its kin that takes an open file"
            ],
            ["mkdir", "", "•", ""],
            ["rename", "•", "•", ""],
        ]
    );
}

#[test]
fn text_alone_in_its_band_is_one_row() {
    let sentence = [
        (120., ["", "The rate is given for each"]),
        (131., ["", "Month of the year in which"]),
        (142., ["", "It was paid"]),
    ];
    let listing = [
        (120., ["", "`let total = 0;`"]),
        (131., ["", "`for line in lines`"]),
        (142., ["", "`total += line;`"]),
    ];

    for lines in [sentence, listing] {
        assert_eq!(rows_of_band(&[40., 100., 240.], &lines).len(), 1);
    }
}
