use super::*;

#[test]
fn a_literal_pipe_is_escaped_only_when_writing_the_table() {
    let rows = vec![vec!["Key".to_string()], vec!["A|B".to_string()]];
    assert_eq!(
        render_blocks(&[Block::Table(rows)]),
        "| Key |\n| --- |\n| A\\|B |"
    );
}

#[test]
fn table_render_has_separator() {
    let grid = vec![
        vec!["A".to_string(), "B".to_string()],
        vec!["1".to_string(), "2".to_string()],
    ];
    let lines = render_markdown_table(&grid);
    assert_eq!(lines[0], "| A | B |");
    assert!(lines[1].contains("---"));
}

#[test]
fn table_render_right_aligns_numeric_cells_with_punctuation() {
    let grid = vec![
        vec!["Label".to_string(), "Value".to_string()],
        vec!["North".to_string(), "$1,234.50".to_string()],
        vec!["South".to_string(), "(5.0%)".to_string()],
        vec!["West".to_string(), "- 42".to_string()],
    ];

    let lines = render_markdown_table(&grid);
    assert_eq!(lines[1], "| :--- | ---: |");
}

#[test]
fn an_empty_header_cell_stays_empty_instead_of_copying_its_neighbour() {
    let grid = vec![
        vec!["Period".to_string(), "".to_string(), "Total".to_string()],
        vec!["Q1".to_string(), "North".to_string(), "10".to_string()],
    ];

    let lines = render_markdown_table(&grid);

    assert_eq!(lines[0], "| Period |  | Total |");
}

#[test]
fn a_first_row_of_figures_keeps_its_empty_cells_empty() {
    let grid = vec![
        ["FSTP", "m80", "17", "8", "5", ""]
            .map(String::from)
            .to_vec(),
        ["FXCH", "r", "1", "0", "0.25", "P0123"]
            .map(String::from)
            .to_vec(),
    ];

    let lines = render_markdown_table(&grid);

    assert_eq!(lines[0], "| FSTP | m80 | 17 | 8 | 5 |  |");
}

#[test]
fn table_render_keeps_multiline_cells_llm_readable() {
    let grid = vec![
        vec!["Queue".to_string(), "Status".to_string()],
        vec!["alpha".to_string(), "manual\nreview | needed".to_string()],
    ];

    let lines = render_markdown_table(&grid);
    assert_eq!(lines[2], "| alpha | manual<br>review \\| needed |");
}

#[test]
fn table_render_preserves_cell_text() {
    let lines = render_markdown_table(&[
        vec![
            "Queue".to_string(),
            "Owner".to_string(),
            "ETA".to_string(),
            "Status note".to_string(),
        ],
        vec![
            "alpha-run".to_string(),
            "Maya".to_string(),
            "12:30".to_string(),
            "manual review needed".to_string(),
        ],
        vec![
            "beta-run".to_string(),
            "Leon".to_string(),
            "".to_string(),
            "waiting on upstream ack".to_string(),
        ],
    ]);

    assert!(
        lines
            .iter()
            .any(|line| line.contains("| alpha-run | Maya | 12:30 | manual review needed |")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("| beta-run | Leon |  | waiting on upstream ack |")),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|line| line.contains("May a")));
    assert!(!lines.iter().any(|line| line.contains("up stream")));
}

#[test]
fn finalize_markdown_keeps_early_non_toc_table_after_title_context() {
    let markdown = concat!(
        "# Performance Report\n\n",
        "This report compares current measurements.\n\n",
        "| Metric | Value |\n",
        "|:--- | ---: |\n",
        "| Throughput | 120 |\n",
        "| Error rate | 0.1 |\n\n",
        "**Foreword**\n\n",
        "The report explains how these values were measured.\n",
    );

    let rendered = finalize(markdown);

    assert!(
        rendered.contains("| Metric | Value |"),
        "rendered={rendered}"
    );
    assert!(
        rendered.contains("| Throughput | 120 |"),
        "rendered={rendered}"
    );
    assert!(rendered.contains("**Foreword**"), "rendered={rendered}");
}

#[test]
fn render_markdown_table_normalizes_cell_prose_spacing() {
    let lines = render_markdown_table(&[
        vec![
            "unsigned long".to_string(),
            "nr_active".to_string(),
            "Number of pages in the zone ’ s active list.".to_string(),
        ],
        vec![
            "unsigned long".to_string(),
            "nr_inactive".to_string(),
            "Number of pages in the zone ’ s inactive list.".to_string(),
        ],
    ]);
    assert_eq!(
        lines[0],
        "| unsigned long | nr\\_active | Number of pages in the zone's active list. |"
    );
    assert_eq!(
        lines[2],
        "| unsigned long | nr\\_inactive | Number of pages in the zone's inactive list. |"
    );
}

#[test]
fn render_markdown_table_keeps_valid_hyphenated_compounds() {
    let lines = render_markdown_table(&[vec![
        "unsigned long".to_string(),
        "wait_table_bits".to_string(),
        "Power-of-2 order of the size of the wait queue hash table array.".to_string(),
    ]]);
    assert_eq!(
        lines[0],
        "| unsigned long | wait\\_table\\_bits | Power-of-2 order of the size of the wait queue hash table array. |"
    );
}

#[test]
fn an_escaped_pipe_stays_inside_its_table_cell() {
    let table = "| rule | expands to |\n| --- | --- |\n| ampm | am \\| pm |";
    let finished = finalize(table);
    assert!(finished.ends_with(r"| ampm | am \| pm |"), "{finished}");
}

#[test]
fn compact_mode_keeps_two_tables_apart() {
    let markdown = "| a | b |\n| --- | --- |\n| 1 | 2 |\n\n| X | Y |\n| --- | --- |\n| 3 | 4 |";
    assert!(compact_markdown_for_ai(markdown).contains("| 1 | 2 |\n\n| X | Y |"));
}

#[test]
fn bordered_box_rows_keep_an_empty_first_cell() {
    assert_eq!(
        table_rendering::box_row_cells("│    │ 5 │ x │"),
        Some(vec![String::new(), "5".to_string(), "x".to_string()])
    );
}

#[test]
fn a_table_cell_that_holds_only_a_vertical_bar_keeps_it() {
    let grid = [
        ["Operator", "Meaning"],
        ["&", "And"],
        ["|", "Or"],
        ["||", "Or else"],
    ]
    .map(|row| row.map(str::to_string).to_vec())
    .to_vec();
    let rendered = render_markdown_table(&grid).join("\n");
    assert!(rendered.contains("| \\| | Or |"), "{rendered}");
    assert!(rendered.contains("| \\|\\| | Or else |"), "{rendered}");
}
