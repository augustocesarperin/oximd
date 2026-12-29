use super::*;

const PAGE: Bbox = (0.0, 0.0, 612.0, 792.0);
const SIZE: f64 = 10.0;
const SALES: [[&str; 3]; 5] = [
    ["", "2025", "2024"],
    ["Net sales", "1,204", "1,115"],
    ["Cost of sales", "803", "764"],
    ["Research", "112", "98"],
    ["Operating income", "289", "253"],
];

fn placed(text: &str, left: f64, baseline: f64) -> TextPiece<'_> {
    let width = text.chars().count() as f64 * SIZE * 0.5;
    TextPiece {
        bbox: (left, baseline - SIZE, left + width, baseline),
        text,
        size: SIZE,
        monospace: false,
        math: false,
        sideways: None,
    }
}

fn prose(from: f64) -> Vec<TextPiece<'static>> {
    let line = "The company kept its costs low over the whole year and paid back what it owed.";
    (0..6)
        .map(|row| placed(line, 72.0, from + f64::from(row) * 13.0))
        .collect()
}

fn page_with_sales() -> Vec<TextPiece<'static>> {
    let rows = SALES.iter().enumerate().flat_map(|(row, texts)| {
        let baseline = 236.0 + row as f64 * 15.0;
        let ends = [None, Some(370.0), Some(460.0)];
        let filled = texts.iter().zip(ends).filter(|(text, _)| !text.is_empty());
        filled.map(move |(text, end)| {
            let left = end.map_or(72.0, |end| end - text.len() as f64 * SIZE * 0.5);
            placed(text, left, baseline)
        })
    });
    let mut pieces = prose(100.0);
    pieces.extend(rows);
    pieces.extend(prose(330.0));
    pieces
}

fn drawn(cells: Vec<Vec<String>>) -> NativeTable {
    NativeTable {
        bbox: Some((70.0, 224.0, 465.0, 300.0)),
        cells,
        score: 1.0,
        table_type: TableType::Ruled,
    }
}

fn cells_with(tables: Vec<NativeTable>, pieces: &[TextPiece]) -> Vec<Vec<Vec<String>>> {
    with_learned_tables(
        tables,
        pieces,
        &PathCollector::default(),
        792.0,
        PAGE,
        &[PAGE],
    )
    .into_iter()
    .map(|table| table.cells)
    .collect()
}

fn texts_of(lines: &[Vec<Run>]) -> Vec<Vec<String>> {
    lines
        .iter()
        .map(|line| line.iter().map(|run| cell_text(run.clone())).collect())
        .collect()
}

#[test]
fn a_grid_that_joins_columns_gives_way_to_what_the_model_reads() {
    let joined = SALES
        .iter()
        .map(|[name, new, old]| vec![name.to_string(), format!("{new} {old}")])
        .collect();

    assert_eq!(cells_with(vec![drawn(joined)], &page_with_sales()), [SALES]);
}

#[test]
fn a_table_of_ours_gives_way_only_to_one_that_keeps_more_lines_apart() {
    let pieces = page_with_sales();
    let lines = lines_of(&pieces, &[]);
    let whole = drawn(
        SALES
            .iter()
            .map(|row| row.map(str::to_string).to_vec())
            .collect(),
    );
    let mut mixed = whole.clone();
    let below = std::mem::take(&mut mixed.cells[2][0]);
    mixed.cells[1][0].push_str(&below);

    assert!(keeps_more_apart(&whole, &mixed, &lines));
    assert!(!keeps_more_apart(&mixed, &whole, &lines));
    assert!(!keeps_more_apart(&whole, &whole, &lines));
}

#[test]
fn a_paragraph_that_goes_on_below_the_text_beside_its_title_is_no_row() {
    let title = placed("Move a step out", 72.0, 100.0);
    let goes_on = placed("goes into a routine and is called from there", 72.0, 113.0);
    let beside = placed("What is done in two places", 180.0, 100.0);
    let name = placed("Net sales", 72.0, 126.0);
    let of_the_year = placed("of the year", 72.0, 139.0);

    assert!(runs_under_its_neighbour(&[
        vec![&title, &goes_on],
        vec![&beside]
    ]));
    assert!(!runs_under_its_neighbour(&[
        vec![&name, &of_the_year],
        vec![&beside]
    ]));
}

#[test]
fn what_was_found_to_be_two_columns_of_text_is_no_table() {
    let read = |columns: &[Bbox]| {
        with_learned_tables(
            Vec::new(),
            &page_with_sales(),
            &PathCollector::default(),
            792.0,
            PAGE,
            columns,
        )
    };
    let names = (72.0, 224.0, 160.0, 300.0);
    let figures = (340.0, 224.0, 465.0, 300.0);

    assert_eq!(read(&[(72.0, 90.0, 465.0, 400.0)]).len(), 1);
    assert!(read(&[names, figures]).is_empty());
}

#[test]
fn a_grid_drawn_around_every_cell_stays_as_it_is_drawn() {
    let mut cells: Vec<Vec<String>> = SALES
        .iter()
        .map(|row| row.map(str::to_string).to_vec())
        .collect();
    cells.push(vec![String::new(); 3]);

    assert_eq!(
        cells_with(vec![drawn(cells.clone())], &page_with_sales()),
        [cells]
    );
}

#[test]
fn numbers_a_space_apart_stand_in_columns_of_their_own() {
    let pieces = [
        placed("Growth", 72.0, 100.0),
        placed("0.50", 105.0, 100.0),
        placed("0.75", 128.0, 100.0),
        placed("Sales", 72.0, 115.0),
        placed("1", 105.0, 115.0),
        placed("204", 113.0, 115.0),
        placed("2.5", 131.0, 115.0),
        placed("Pages 12", 72.0, 130.0),
        placed("13", 115.0, 130.0),
    ];

    assert_eq!(
        texts_of(&lines_of(&pieces, &[])),
        [
            vec!["Growth 0.50", "0.75"],
            vec!["Sales", "1 204", "2.5"],
            vec!["Pages 12 13"],
        ]
    );
}

#[test]
fn a_long_text_that_all_but_touches_the_next_column_stays_out_of_it() {
    let pieces = [
        placed("Range", 72.0, 100.0),
        placed("1..10", 150.0, 100.0),
        placed("RangeInclusive", 72.0, 115.0),
        placed("1..=9", 145.0, 115.0),
        placed("Option", 72.0, 130.0),
        placed("Some", 145.0, 130.0),
        placed("Vec", 72.0, 145.0),
        placed("iter", 145.0, 145.0),
    ];
    let crossed: Vec<TextPiece> = pieces
        .iter()
        .map(|piece| TextPiece {
            bbox: piece.bbox,
            ..placed(piece.text, 0.0, 0.0)
        })
        .chain([placed("A note that runs over both columns", 72.0, 160.0)])
        .collect();

    assert_eq!(
        texts_of(&lines_of(&pieces, &[]))[1],
        ["RangeInclusive", "1..=9"]
    );
    assert_eq!(
        texts_of(&lines_of(&crossed, &[]))[1],
        ["RangeInclusive 1..=9"]
    );
}

#[test]
fn a_drawn_line_parts_two_texts_that_touch() {
    let pieces = [
        placed("CachingResolver", 72.0, 100.0),
        placed("Keeps", 147.0, 100.0),
        placed("views", 174.0, 100.0),
    ];
    let line = Ruling {
        pos: 147.0,
        start: 80.0,
        end: 120.0,
    };

    assert_eq!(
        texts_of(&lines_of(&pieces, &[line])),
        [["CachingResolver", "Keeps views"]]
    );
}

#[test]
fn a_word_cut_in_two_by_kerning_stays_whole_over_the_edge_of_a_column() {
    let pieces = [
        placed("Emulating numbers", 87.0, 100.0),
        placed("Par", 72.0, 115.0),
        placed("t One", 87.0, 115.0),
        placed("How the names are read", 87.0, 130.0),
    ];

    assert_eq!(texts_of(&lines_of(&pieces, &[]))[1], ["Part One"]);
}

#[test]
fn the_words_of_code_lines_below_each_other_are_no_columns() {
    let mut pieces = Vec::new();
    for (row, words) in [["a", "+", "b"], ["a", "-", "b"], ["a", "*", "b"]]
        .into_iter()
        .enumerate()
    {
        for (word, left) in words.into_iter().zip([72.0, 82.0, 92.0]) {
            let mut piece = placed(word, left, 100.0 + 13.0 * row as f64);
            piece.monospace = true;
            pieces.push(piece);
        }
    }

    assert_eq!(
        texts_of(&lines_of(&pieces, &[])),
        [["a + b"], ["a - b"], ["a * b"]]
    );
}

#[test]
fn the_even_blanks_of_a_justified_cell_part_no_columns() {
    let mut pieces = vec![placed("cache", 72.0, 100.0), placed("scope", 72.0, 128.0)];
    for (word, left) in [
        ("Name", 200.0),
        ("of", 227.0),
        ("the", 244.0),
        ("manager", 266.0),
    ] {
        pieces.push(placed(word, left, 100.0));
    }
    pieces.push(placed("to be used with it.", 200.0, 113.0));
    pieces.push(placed("Where the value is", 200.0, 128.0));
    let grid = drawn(vec![
        vec![
            "cache".to_string(),
            "Name of the manager to be used with it.".to_string(),
        ],
        vec!["scope".to_string(), "Where the value is".to_string()],
    ]);
    let grid = NativeTable {
        bbox: Some((70.0, 85.0, 305.0, 135.0)),
        ..grid
    };

    let area = grid.bbox.expect("an area");
    let (kept, parted) = lines_kept_apart(&grid, area, &lines_of(&pieces, &[]));
    assert_eq!((kept, parted), (2, 2));
}

#[test]
fn contents_of_which_a_line_was_read_wrong_are_still_no_table() {
    let cells = |rows: &[[&str; 2]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.map(str::to_string).to_vec())
            .collect()
    };
    let contents = cells(&[
        ["1. The first step", "3"],
        ["What it takes", "5 8"],
        ["", "12"],
        ["2. The second step", "14"],
        ["Notes", ""],
        ["Further reading", "15"],
    ]);
    let sizes = cells(&[
        ["Oak", "20"],
        ["Birch", "15"],
        ["Pine", "31"],
        ["Elm", "4"],
        ["Ash", "8"],
    ]);

    assert!(ends_in_rising_pages(&contents));
    assert!(!ends_in_rising_pages(&sizes));
}

#[test]
fn a_list_of_figures_with_pages_counted_by_chapter_is_no_table() {
    let entries = |texts: &[&str]| -> Vec<Vec<String>> {
        let row = |(at, text): (usize, &&str)| vec![format!("Figure {at}."), text.to_string()];
        texts.iter().enumerate().map(row).collect()
    };
    let figures = entries(&[
        "Order of the bytes ........ 1-6",
        "The registers ........ 2-9",
        "The stack ........ 2-11",
        "How a call returns ........ 10-3",
        "The flags ........A-2",
    ]);
    let ages = entries(&["0-1", "2-3", "4-12", "13-19", "20-64"]);

    assert!(ends_in_rising_pages(&figures));
    assert!(!ends_in_rising_pages(&ages));
}

#[test]
fn a_list_of_numbered_exercises_is_no_table() {
    let cells = |rows: &[[&str; 2]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.map(str::to_string).to_vec())
            .collect()
    };
    let exercises = cells(&[
        ["", "and say why it is so."],
        ["4.10", "Write a program that counts the leaves of a tree."],
        [
            "4.11 4.12",
            "Show that every tree has as many roots as it needs.",
        ],
        ["5.1", "Plant one."],
    ]);
    let steps = cells(&[
        ["1.", "Dig a hole as deep as the roots."],
        ["2.", "Put the tree in and fill the hole."],
    ]);
    let ports = cells(&[
        ["21", "FTP, a service that moves files"],
        ["22", "SSH, a service that opens a remote shell"],
        ["25", "SMTP, a service that sends mail"],
    ]);
    let titled = cells(&[
        ["Case", "What it tests"],
        ["1", "A forest without any tree in it"],
        ["2", "A forest with only one tree in it"],
    ]);
    let heights = cells(&[["1.5", "20 m"], ["1.7", "24 m"], ["1.9", "31 m"]]);

    assert!(is_a_numbered_list(&exercises));
    assert!(is_a_numbered_list(&steps));
    assert!(!is_a_numbered_list(&ports));
    assert!(!is_a_numbered_list(&titled));
    assert!(!is_a_numbered_list(&heights));
}

#[test]
fn a_page_with_more_texts_than_the_model_takes_is_left_to_the_rules() {
    let at = |count: usize| -> Vec<TextPiece<'static>> {
        (0..count)
            .map(|index| placed("x", (index % 20) as f64 * 30.0, (index / 20) as f64 * 20.0))
            .collect()
    };

    assert_eq!(lines_of(&at(MAX_TEXTS), &[]).len(), MAX_TEXTS / 20);
    assert!(lines_of(&at(MAX_TEXTS + 1), &[]).is_empty());
}

#[test]
fn neither_prose_nor_a_list_asks_the_model() {
    let mut pieces = prose(100.0);
    for (row, mark) in ["1.", "2.", "3.", "4."].into_iter().enumerate() {
        let baseline = 200.0 + row as f64 * 13.0;
        pieces.push(placed(mark, 72.0, baseline));
        pieces.push(placed("Keep what the page says.", 100.0, baseline));
    }

    assert!(!leaves_parted_lines(&lines_of(&pieces, &[]), &[], &[PAGE]));
    assert!(leaves_parted_lines(
        &lines_of(&page_with_sales(), &[]),
        &[],
        &[PAGE]
    ));
}

#[test]
fn titles_parted_from_their_numbers_do_not_ask_the_model() {
    let mut pieces = vec![placed("24", 72.0, 80.0), placed("Testing", 120.0, 80.0)];
    pieces.extend(prose(100.0));
    pieces.push(placed("4.2", 72.0, 200.0));
    pieces.push(placed("Tools for tests", 120.0, 200.0));
    pieces.extend(prose(220.0));
    pieces.push(placed("4.3", 72.0, 320.0));
    pieces.push(placed("Records of tests", 120.0, 320.0));

    assert!(!leaves_parted_lines(&lines_of(&pieces, &[]), &[], &[PAGE]));
}

#[test]
fn terms_that_open_their_paragraphs_do_not_ask_the_model() {
    let terms = ["Owner", "Access mask", "Group", "Desired access"];
    let mut pieces = Vec::new();
    for (row, term) in terms.into_iter().enumerate() {
        let baseline = 100.0 + row as f64 * 26.0;
        let text = 72.0 + term.len() as f64 * SIZE * 0.5 + 12.0;
        pieces.push(placed(term, 72.0, baseline));
        pieces.push(placed("The one that the caller asks for", text, baseline));
    }

    assert!(!leaves_parted_lines(&lines_of(&pieces, &[]), &[], &[PAGE]));
}

#[test]
fn a_row_left_out_of_a_table_of_ours_asks_the_model() {
    let pieces = page_with_sales();
    let lines = lines_of(&pieces, &[]);
    let from = |top: f64, is_well_drawn| Reading {
        area: (70.0, top, 465.0, 300.0),
        missed: 0,
        is_well_drawn,
    };

    assert!(leaves_parted_lines(&lines, &[from(240.0, false)], &[PAGE]));
    assert!(!leaves_parted_lines(&lines, &[from(220.0, false)], &[PAGE]));
    assert!(!leaves_parted_lines(&lines, &[from(240.0, true)], &[PAGE]));
}

#[test]
fn code_with_signs_in_its_margin_does_not_ask_the_model() {
    let mut pieces = Vec::new();
    for (row, sign) in ["\u{2776}", "\u{2777}", "?", "?"].into_iter().enumerate() {
        let baseline = 100.0 + row as f64 * 13.0;
        pieces.push(placed(sign, 72.0, baseline));
        pieces.push(TextPiece {
            monospace: true,
            ..placed("total = total + price", 100.0, baseline)
        });
    }

    assert!(!leaves_parted_lines(&lines_of(&pieces, &[]), &[], &[PAGE]));
}

#[test]
fn the_blank_between_two_columns_of_text_does_not_ask_the_model() {
    let mut pieces = Vec::new();
    for row in 0..8 {
        let baseline = 100.0 + f64::from(row) * 13.0;
        pieces.push(placed("The company kept its costs low", 72.0, baseline));
        pieces.push(placed("and paid back what it still owed", 320.0, baseline));
    }
    let lines = lines_of(&pieces, &[]);
    let columns = [(72.0, 80.0, 250.0, 200.0), (320.0, 80.0, 500.0, 200.0)];

    assert!(leaves_parted_lines(&lines, &[], &[PAGE]));
    assert!(!leaves_parted_lines(&lines, &[], &columns));
}

const TREES: [[&str; 2]; 3] = [["Name", "Size"], ["Oak", "20"], ["Birch", "15"]];

fn trees() -> Vec<TextPiece<'static>> {
    let rows = TREES.iter().zip([100.0, 120.0, 140.0]);
    rows.flat_map(|([name, size], y)| [placed(name, 72.0, y), placed(size, 200.0, y)])
        .collect()
}

fn read_as_trees(pieces: &[TextPiece]) -> Option<NativeTable> {
    let runs: Vec<Run> = pieces.iter().map(|piece| vec![piece]).collect();
    let seen = SeenTable {
        bbox: extent(pieces[..6].iter().map(|piece| piece.bbox)),
        cells: (0..3)
            .map(|row| vec![vec![2 * row], vec![2 * row + 1]])
            .collect(),
        heading_rows: 1,
        certainty: 0.9,
    };
    table_of(&seen, &runs, pieces)
}

#[test]
fn what_the_model_leaves_out_of_a_table_goes_to_the_nearest_cell() {
    let mut pieces = trees();
    pieces.push(placed("m", 212.0, 120.0));

    let table = read_as_trees(&pieces).expect("a table");

    assert_eq!(
        table.cells,
        [["Name", "Size"], ["Oak", "20 m"], ["Birch", "15"]]
    );
}

fn read_as_a_list_of_trees(baselines: [f64; 6], left_out: [TextPiece<'static>; 2]) -> NativeTable {
    let names = ["Name", "Oak", "Ash", "Elm", "Birch", "Pine"];
    let sizes = ["Size", "20", "18", "21", "15", "31"];
    let mut pieces: Vec<TextPiece> = baselines
        .iter()
        .zip(names.iter().zip(sizes))
        .flat_map(|(&y, (name, size))| [placed(name, 72.0, y), placed(size, 200.0, y)])
        .collect();
    pieces.extend(left_out);
    let seen = SeenTable {
        bbox: extent(pieces[..12].iter().map(|piece| piece.bbox)),
        cells: (0..6)
            .map(|row| vec![vec![2 * row], vec![2 * row + 1]])
            .collect(),
        heading_rows: 1,
        certainty: 0.9,
    };
    let runs: Vec<Run> = lines_of(&pieces, &[]).concat();
    let place = |piece: usize| {
        let holds = |run: &Run| run.iter().any(|&held| std::ptr::eq(held, &pieces[piece]));
        runs.iter().position(holds).expect("a run")
    };
    let cells = seen
        .cells
        .iter()
        .map(|row| row.iter().map(|cell| vec![place(cell[0])]).collect())
        .collect();
    table_of(&SeenTable { cells, ..seen }, &runs, &pieces).expect("a table")
}

#[test]
fn a_line_the_model_leaves_out_between_two_rows_is_a_row_of_its_own() {
    let table = read_as_a_list_of_trees(
        [100.0, 115.0, 130.0, 180.0, 195.0, 210.0],
        [
            placed("Trees that ", 72.0, 155.0),
            placed("lose their leaves", 127.0, 155.0),
        ],
    );

    assert_eq!(table.cells[2], ["Ash", "18"]);
    assert_eq!(table.cells[3], ["Trees that lose their leaves", ""]);
    assert_eq!(table.cells[4], ["Elm", "21"]);
}

#[test]
fn a_row_the_model_leaves_out_keeps_its_columns() {
    let table = read_as_a_list_of_trees(
        [100.0, 115.0, 130.0, 160.0, 175.0, 190.0],
        [placed("Lime", 72.0, 145.0), placed("28", 200.0, 145.0)],
    );

    assert_eq!(table.cells[3], ["Lime", "28"]);
}

#[test]
fn a_note_of_two_lines_the_model_leaves_out_stays_together() {
    let table = read_as_a_list_of_trees(
        [100.0, 115.0, 130.0, 160.0, 175.0, 190.0],
        [
            placed("grows", 100.0, 130.0),
            placed("slowly", 100.0, 141.0),
        ],
    );

    assert_eq!(table.cells[2], ["Ash grows slowly", "18"]);
}

#[test]
fn a_wrapped_line_the_model_leaves_out_stays_with_its_cell() {
    let table = read_as_a_list_of_trees(
        [100.0, 115.0, 130.0, 160.0, 175.0, 190.0],
        [
            placed("of the ", 72.0, 142.0),
            placed("north", 107.0, 142.0),
        ],
    );

    assert_eq!(table.cells[2], ["Ash of the north", "18"]);
    assert_eq!(table.cells[3], ["Elm", "21"]);
}

#[test]
fn the_running_title_is_no_row_of_a_table_at_the_top_of_the_page() {
    let first_row_below = |above: Option<TextPiece<'static>>| {
        let mut pieces = trees();
        pieces.push(placed("Forests", 130.0, 80.0));
        pieces.extend(above);
        let runs: Vec<Run> = pieces.iter().map(|piece| vec![piece]).collect();
        let seen = SeenTable {
            bbox: extent(pieces[..7].iter().map(|piece| piece.bbox)),
            cells: vec![
                vec![vec![6], vec![]],
                vec![vec![0], vec![1]],
                vec![vec![2], vec![3]],
                vec![vec![4], vec![5]],
            ],
            heading_rows: 1,
            certainty: 0.9,
        };
        table_of(&seen, &runs, &pieces)
            .expect("a table")
            .cells
            .remove(0)
    };

    assert_eq!(first_row_below(None), ["Name", "Size"]);
    assert_eq!(
        first_row_below(Some(placed("Trees of the north", 72.0, 40.0))),
        ["Forests", ""]
    );
}

#[test]
fn a_listing_is_no_table() {
    let mut pieces = trees();
    for piece in &mut pieces {
        piece.monospace = true;
    }

    assert!(read_as_trees(&pieces).is_none());
}
