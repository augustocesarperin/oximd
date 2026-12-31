use super::*;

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
    let table = PdfTable {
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
    let mut table = PdfTable {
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

fn course_table(total_row_starts_at: f64, rules_of_every_row: &[f64]) -> PdfTable {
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

fn ruled_body(pieces: &mut Vec<TextPiece<'static>>) -> PdfTable {
    for (y, cells) in [
        (100.0, ["North", "Calm", "Wet"]),
        (114.0, ["South", "Dry", "Cold"]),
        (128.0, ["West", "Mild", "Warm"]),
    ] {
        for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
            pieces.push(piece(cell, x, y));
        }
    }
    PdfTable {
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
