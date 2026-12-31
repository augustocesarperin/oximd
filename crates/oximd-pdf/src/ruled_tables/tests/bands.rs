use super::*;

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
fn a_table_between_rules_replaces_the_smaller_table_inside_it() {
    let table = |bbox: Bbox, rows: usize, columns: usize| PdfTable {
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
