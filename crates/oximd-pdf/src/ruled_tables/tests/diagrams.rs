use super::*;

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
