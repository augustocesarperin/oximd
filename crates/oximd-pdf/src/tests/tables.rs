use super::*;

#[test]
fn a_table_leaves_the_text_around_it_whole_and_writes_it_once() {
    let pages = extract_stream(b"BT /F1 12 Tf 40 760 Td (Before table.) Tj 0 -30 Td (Item) Tj 140 0 Td (Value) Tj -140 -14 Td (Alpha) Tj 140 0 Td (10) Tj -140 -14 Td (Beta) Tj 140 0 Td (20) Tj -140 -30 Td (After table.) Tj ET");
    let tables = crate::detect_tables_on_page(&pages[0]);
    let output = crate::apply_tables_to_page(&pages[0], &tables);
    assert_eq!(output.len(), 3);
    assert_eq!(output[0].text, "Before table.");
    assert_eq!(
        output[1].table_grid,
        Some(vec![
            vec!["Item".to_string(), "Value".to_string()],
            vec!["Alpha".to_string(), "10".to_string()],
            vec!["Beta".to_string(), "20".to_string()]
        ])
    );
    assert_eq!(output[2].text, "After table.");
    assert_eq!(
        output
            .iter()
            .map(|block| block.text.as_str())
            .collect::<String>()
            .matches("Alpha")
            .count(),
        1
    );
}

fn borderless_grids(pages: &[Vec<oximd_core::StructuredBlockRecord>]) -> Vec<Vec<Vec<String>>> {
    let found = crate::detect_tables_on_page(&pages[0]);
    let later = found.into_iter().map(|table| table.cells);
    table_grids(pages).into_iter().chain(later).collect()
}

#[test]
fn a_borderless_table_of_measured_values_is_found() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Tube) Tj 90 0 Td (Water) Tj 90 0 Td (Sugar) Tj           -180 -14 Td (1) Tj 90 0 Td (*8 ml) Tj 90 0 Td (6 ml) Tj           -180 -14 Td (2) Tj 90 0 Td (*12 ml) Tj 90 0 Td (0 ml) Tj           -180 -14 Td (3) Tj 90 0 Td (6 ml) Tj 90 0 Td (*2 ml) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0][2], vec!["2", "*12 ml", "0 ml"]);
}

#[test]
fn a_centred_heading_row_joins_the_borderless_table_below() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (Tube no.) Tj 84 0 Td (Water) Tj 90 0 Td (Sugar) Tj           -166 -14 Td (1) Tj 90 0 Td (8 ml) Tj 90 0 Td (6 ml) Tj           -180 -14 Td (2) Tj 90 0 Td (12 ml) Tj 90 0 Td (0 ml) Tj           -180 -14 Td (3) Tj 90 0 Td (6 ml) Tj 90 0 Td (2 ml) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0][0], vec!["Tube no.", "Water", "Sugar"]);
    assert_eq!(grids[0].len(), 4);
}

#[test]
fn rows_that_leave_columns_blank_stay_in_the_borderless_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Year) Tj 90 0 Td (Short) Tj 90 0 Td (Long) Tj           -180 -14 Td (1) Tj 90 0 Td (33.0%) Tj 90 0 Td (14.29%) Tj           -180 -14 Td (2) Tj 90 0 Td (44.45%) Tj 90 0 Td (24.49%) Tj           -180 -14 Td (3) Tj 90 0 Td (14.81%) Tj 90 0 Td (17.49%) Tj           -180 -14 Td (4) Tj 180 0 Td (8.93%) Tj           -180 -14 Td (5) Tj 180 0 Td (4.46%) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].len(), 6);
    assert_eq!(grids[0][5], vec!["5", "", "4.46%"]);
}

#[test]
fn a_sentence_below_a_borderless_table_is_not_a_sparse_row() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Year) Tj 90 0 Td (Short) Tj 90 0 Td (Long) Tj           -180 -14 Td (1) Tj 90 0 Td (33.0%) Tj 90 0 Td (14.29%) Tj           -180 -14 Td (2) Tj 90 0 Td (44.45%) Tj 90 0 Td (24.49%) Tj           -180 -14 Td (3) Tj 90 0 Td (14.81%) Tj 90 0 Td (17.49%) Tj           -180 -14 Td (The rates fall each year after the third.) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].len(), 4);
}

#[test]
fn spaced_out_phrases_are_not_values() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (First) Tj 90 0 Td (a longer phrase of words) Tj           -90 -14 Td (Second) Tj 90 0 Td (another phrase of words) Tj           -90 -14 Td (Third) Tj 90 0 Td (one more phrase of words) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn indented_paragraphs_are_not_a_page_wide_table() {
    let pages = extract_stream(b"BT /F1 12 Tf 40 740 Td (Overview) Tj 20 -30 Td (One paragraph.) Tj -20 -30 Td (Details) Tj 20 -30 Td (Another paragraph.) Tj -20 -30 Td (Summary) Tj 20 -30 Td (Final paragraph.) Tj ET");
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn a_jump_to_another_column_inside_one_string_parts_the_cells() {
    let spread = spans_of(b"BT /F1 10 Tf 64 700 Td 40 Tc (21) Tj 0 Tc (a) Tj ET");
    assert_eq!(spread[0], ("2".to_string(), 64));
    assert!(
        spread[1].0.starts_with('1') && spread[1].1 > 100,
        "{spread:?}"
    );
    let spaced = spans_of(b"BT /F1 10 Tf 64 700 Td 40 Tw (Name Size) Tj ET");
    assert_eq!(spaced.len(), 2, "{spaced:?}");
    assert_eq!(spaced[1].0, "Size");
}

fn rows_set_in_one_string_each(space_behind: &str) -> Vec<u8> {
    let prose = |from: i32| -> String {
        (0..5)
            .map(|line| {
                let y = from - 13 * line;
                format!("1 0 0 1 72 {y} Tm (The company kept its costs low over the year.) Tj ")
            })
            .collect()
    };
    let rows: String = [
        "Research 8.31 7.64",
        "Services 1.12 0.98",
        "Reserves 2.89 2.53",
        "Products 4.05 3.76",
    ]
    .iter()
    .enumerate()
    .map(|(row, text)| {
        format!(
            "1 0 0 1 72 {} Tm ({text}{space_behind}) Tj ",
            605 - 15 * row
        )
    })
    .collect();
    format!(
        "BT /F1 10 Tf {} 10 Tw 1 0 0 1 127 620 Tm (2025 2024) Tj {rows} 0 Tw {} ET",
        prose(700),
        prose(530)
    )
    .into_bytes()
}

#[test]
fn a_row_set_in_one_string_is_read_in_its_columns() {
    let grids = table_grids(&extract_stream(&rows_set_in_one_string_each("")));

    assert_eq!(
        grids,
        [[
            ["", "2025", "2024"],
            ["Research", "8.31", "7.64"],
            ["Services", "1.12", "0.98"],
            ["Reserves", "2.89", "2.53"],
            ["Products", "4.05", "3.76"],
        ]]
    );
}

#[test]
fn a_row_with_spaces_behind_it_is_not_repeated_beside_its_table() {
    let pages = extract_stream(&rows_set_in_one_string_each("   "));

    let holding_a_row = pages
        .iter()
        .flatten()
        .filter(|block| block.text.contains("Research"));
    assert_eq!(holding_a_row.count(), 1);
}

#[test]
fn rules_painted_with_an_image_of_one_pixel_draw_a_table() {
    let rule = |width: f64, height: f64, x: f64, y: f64| {
        format!("q {width} 0 0 {height} {x} {y} cm BI /IM true /W 1 /H 1 /BPC 1 ID \0 EI Q\n")
    };
    let mut stream = String::new();
    for y in [640.0, 660.0, 680.0, 700.0] {
        stream += &rule(300.0, 0.5, 72.0, y);
    }
    for x in [72.0, 172.0, 272.0, 372.0] {
        stream += &rule(0.5, 60.0, x, 640.0);
    }
    let rows = [
        ["Name", "Qty", "Price"],
        ["Apple", "3", "1.20"],
        ["Pear", "5", "0.90"],
    ];
    for (row, y) in rows.iter().zip([686, 666, 646]) {
        for (cell, x) in row.iter().zip([76, 176, 276]) {
            stream += &format!("BT /F1 10 Tf {x} {y} Td ({cell}) Tj ET\n");
        }
    }

    let grids = table_grids(&extract_stream(stream.as_bytes()));

    assert_eq!(
        grids,
        [rows.map(|row| row.map(str::to_string).to_vec()).to_vec()]
    );
}

fn table_grids(pages: &[Vec<oximd_core::StructuredBlockRecord>]) -> Vec<Vec<Vec<String>>> {
    pages
        .iter()
        .flatten()
        .filter_map(|block| block.table_grid.clone())
        .collect()
}

const RULED_TABLE: &[u8] = b"BT /F1 10 Tf 72 730 Td (Prices this week.) Tj ET
0.5 w 72 640 300 60 re S
72 680 m 372 680 l 72 660 m 372 660 l S
171.75 640 0.5 60 re f 271.75 640 0.5 60 re f
BT /F1 10 Tf 76 686 Td (Name) Tj 100 0 Td (Qty) Tj 100 0 Td (Price) Tj ET
BT /F1 10 Tf 76 666 Td (Apple) Tj 100 0 Td (3) Tj 100 0 Td (1.20) Tj ET
BT /F1 10 Tf 76 646 Td (Pear) Tj 100 0 Td (5) Tj 100 0 Td (0.80) Tj ET
BT /F1 10 Tf 72 610 Td (Prices change daily.) Tj ET";

#[test]
fn ruled_grid_becomes_a_table_in_reading_order() {
    let pages = extract_stream(RULED_TABLE);
    let grid = |rows: &[[&str; 3]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.to_string()).collect())
            .collect()
    };
    assert_eq!(
        table_grids(&pages),
        vec![grid(&[
            ["Name", "Qty", "Price"],
            ["Apple", "3", "1.20"],
            ["Pear", "5", "0.80"],
        ])]
    );
    let texts: Vec<String> = pages[0].iter().map(|block| block.text.clone()).collect();
    assert_eq!(texts.first().map(String::as_str), Some("Prices this week."));
    assert_eq!(
        texts.last().map(String::as_str),
        Some("Prices change daily.")
    );
    assert_eq!(texts.len(), 3);
}

#[test]
fn framed_text_box_is_not_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 72 680 m 372 680 l S
BT /F1 10 Tf 80 686 Td (Note) Tj ET
BT /F1 10 Tf 80 660 Td (Keep the receipt until the warranty ends.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn bar_chart_is_not_a_table() {
    let pages = extract_stream(
        b"72 600 m 372 600 l S 72 600 m 72 700 l S
100 600 30 80 re f 160 600 30 40 re f 220 600 30 60 re f
BT /F1 10 Tf 105 685 Td (80) Tj 60 -40 Td (40) Tj 60 20 Td (60) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn shaded_rows_and_column_rules_form_a_table() {
    let pages = extract_stream(
        b"0.9 g 72 680 300 20 re f 72 640 300 20 re f 0 g
0.25 w 172 700 m 172 620 l S 272 700 m 272 620 l S
BT /F1 10 Tf 76 686 Td (Region) Tj 100 0 Td (Sites) Tj 100 0 Td (Staff) Tj ET
BT /F1 10 Tf 76 666 Td (North) Tj 100 0 Td (12) Tj 100 0 Td (340) Tj ET
BT /F1 10 Tf 76 646 Td (South) Tj 100 0 Td (9) Tj 100 0 Td (215) Tj ET
BT /F1 10 Tf 76 626 Td (East) Tj 100 0 Td (4) Tj 100 0 Td (88) Tj ET",
    );
    let grids = table_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].len(), 4);
    assert_eq!(grids[0][3], vec!["East", "4", "88"]);
}

#[test]
fn bar_chart_with_value_labels_inside_the_plot_is_not_a_table() {
    let pages = extract_stream(
        b"72 600 m 372 600 l S 72 600 m 72 700 l S
100 600 30 80 re f 130 600 30 40 re f 160 600 30 60 re f 190 600 30 20 re f
BT /F1 8 Tf 105 683 Td (80) Tj 30 -40 Td (40) Tj 30 20 Td (60) Tj 30 -40 Td (20) Tj ET
BT /F1 8 Tf 100 590 Td (Q1) Tj 30 0 Td (Q2) Tj 30 0 Td (Q3) Tj 30 0 Td (Q4) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_table_with_a_wrapped_header_is_not_mistaken_for_columns() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td (Observed returns on the firm's) Tj 240 0 Td (Observed returns on a new investment) Tj \
          -240 -12 Td (portfolio over time) Tj 240 0 Td (for the firm in question) Tj \
          -240 -20 Td (2012 10%) Tj 240 0 Td (7%) Tj \
          -240 -20 Td (2013 6%) Tj 240 0 Td (8%) Tj \
          -240 -20 Td (2014 7%) Tj 240 0 Td (5%) Tj \
          -240 -20 Td (2015 3%) Tj 240 0 Td (2%) Tj ET",
    );
    let text = text_of(pages).replace(" | ", " ");
    assert!(text.contains("2013 6% 8%"), "{text}");
}

fn expected_grid(rows: &[[&str; 3]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| row.iter().map(|cell| cell.to_string()).collect())
        .collect()
}

#[test]
fn cell_shading_inset_from_the_borders_adds_no_columns() {
    let pages = extract_stream(
        b"0.9 g 77 662 90 13 re f* 177 662 90 13 re f* 277 662 90 13 re f*
0 g 72 640 300 0.5 re f* 72 660 300 0.5 re f* 72 680 300 0.5 re f* 72 700 300 0.5 re f*
72 640 0.5 60 re f* 172 640 0.5 60 re f* 272 640 0.5 60 re f* 372 640 0.5 60 re f*
BT /F1 10 Tf 80 686 Td (Name) Tj 100 0 Td (Qty) Tj 100 0 Td (Price) Tj ET
BT /F1 10 Tf 80 666 Td (Apple) Tj 100 0 Td (3) Tj 100 0 Td (1.20) Tj ET
BT /F1 10 Tf 80 646 Td (Pear) Tj 100 0 Td (5) Tj 100 0 Td (0.80) Tj ET",
    );
    assert_eq!(
        table_grids(&pages),
        vec![expected_grid(&[
            ["Name", "Qty", "Price"],
            ["Apple", "3", "1.20"],
            ["Pear", "5", "0.80"],
        ])]
    );
}

#[test]
fn a_table_drawn_only_with_shaded_cells_is_still_found() {
    let pages = extract_stream(
        b"0.8 g 72 680 100 20 re f 172 680 100 20 re f 272 680 100 20 re f
0.95 g 72 660 100 20 re f 172 660 100 20 re f 272 660 100 20 re f
0.8 g 72 640 100 20 re f 172 640 100 20 re f 272 640 100 20 re f 0 g
BT /F1 10 Tf 80 686 Td (Name) Tj 100 0 Td (Qty) Tj 100 0 Td (Price) Tj ET
BT /F1 10 Tf 80 666 Td (Apple) Tj 100 0 Td (3) Tj 100 0 Td (1.20) Tj ET
BT /F1 10 Tf 80 646 Td (Pear) Tj 100 0 Td (5) Tj 100 0 Td (0.80) Tj ET",
    );
    assert_eq!(table_grids(&pages).len(), 1);
}

#[test]
fn shaded_panels_holding_running_text_are_not_a_table() {
    let pages = extract_stream(
        b"0.9 g 72 600 140 100 re f 222 600 140 100 re f 72 490 140 100 re f 222 490 140 100 re f 0 g
BT /F1 6 Tf 76 690 Td (A thumbnail of a page holds a paragraph of running text that keeps going on) Tj ET
BT /F1 6 Tf 226 690 Td (Another thumbnail shows its own paragraph of running text set very small) Tj ET
BT /F1 6 Tf 76 580 Td (A third panel carries yet another long sentence of ordinary page text) Tj ET
BT /F1 6 Tf 226 580 Td (The last panel ends the figure with one more long run of body text) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_framed_miniature_of_a_page_is_not_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 740 Td (The figure below shows sample pages from the collection.) Tj ET
BT /F1 10 Tf 72 726 Td (Each sample is drawn at a small scale inside a thin frame.) Tj ET
0.5 w 72 600 300 100 re S 172 600 m 172 700 l S 272 600 m 272 700 l S 72 650 m 372 650 l S
BT /F1 3 Tf 76 680 Td (tiny page text) Tj 100 0 Td (more tiny text) Tj 100 0 Td (and more) Tj ET
BT /F1 3 Tf 76 630 Td (tiny page text) Tj 100 0 Td (more tiny text) Tj 100 0 Td (and more) Tj ET
BT /F1 10 Tf 72 580 Td (The text continues after the figure at the normal size.) Tj ET
BT /F1 10 Tf 72 566 Td (It keeps going for one more line of ordinary prose.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_grid_reaching_far_off_the_page_is_not_a_table() {
    let pages = extract_stream(
        b"0.5 w -20000 640 m 372 640 l S -20000 660 m 372 660 l S -20000 680 m 372 680 l S
-20000 640 m -20000 680 l S 172 640 m 172 680 l S 372 640 m 372 680 l S
BT /F1 10 Tf 76 666 Td (Body text runs here) Tj 100 0 Td (and keeps going) Tj ET
BT /F1 10 Tf 76 646 Td (over two lines) Tj 100 0 Td (of ordinary prose.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn prose_lines_running_across_a_frame_are_not_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 222 600 m 222 700 l S 72 650 m 372 650 l S
BT /F1 10 Tf 76 680 Td (This sentence runs straight across the middle line of the frame.) Tj ET
BT /F1 10 Tf 76 666 Td (So does this one, as body text set under a decorative box.) Tj ET
BT /F1 10 Tf 76 630 Td (A third line of prose also crosses from one side to the other.) Tj ET
BT /F1 10 Tf 76 616 Td (And the last line keeps running across the divider as well.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn stripes_that_split_one_listing_into_alternating_columns_are_not_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 162 600 m 162 700 l S
0.95 g 72 680 300 20 re f 72 640 300 20 re f 72 600 300 20 re f 0 g
BT /F1 10 Tf 76 686 Td (def total items:) Tj ET
BT /F1 10 Tf 170 666 Td (count = 0) Tj ET
BT /F1 10 Tf 76 646 Td (for item in items:) Tj ET
BT /F1 10 Tf 170 626 Td (count += item) Tj ET
BT /F1 10 Tf 76 606 Td (return count) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_ruled_form_with_an_empty_answer_column_is_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 172 600 m 172 700 l S
72 680 m 372 680 l 72 660 m 372 660 l 72 640 m 372 640 l 72 620 m 372 620 l S
BT /F1 10 Tf 176 686 Td (Answer) Tj ET
BT /F1 10 Tf 76 666 Td (Name) Tj ET
BT /F1 10 Tf 76 646 Td (Date) Tj ET
BT /F1 10 Tf 76 626 Td (Signature) Tj ET
BT /F1 10 Tf 76 606 Td (Witness) Tj ET",
    );
    assert_eq!(table_grids(&pages).len(), 1);
}

#[test]
fn a_form_between_rules_with_a_blank_column_is_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 54 760 Td (This long sentence runs across the whole width of the page so the table is narrow beside it.) Tj 0 -20 Td (Record what you see in the table below.) Tj 0 -14 Td (Each row names one sample.) Tj 0 -14 Td (Write down the colour you observe.) Tj 0 -14 Td (Leave a cell empty when unsure.) Tj ET \
0.8 w 54 640 m 274 640 l S 0.8 w 54 520 m 274 520 l S
BT /F1 8 Tf 58 628 Td (Sample) Tj 30 0 Td (Observed colour) Tj ET
BT /F1 8 Tf 58 608 Td (A1) Tj 0 -18 Td (B2) Tj 0 -18 Td (C3) Tj 0 -18 Td (D4) Tj 0 -18 Td (Blank) Tj ET \
BT /F1 10 Tf 54 480 Td (Then compare the rows with each other.) Tj 0 -14 Td (Note the largest change.) Tj 0 -14 Td (Discuss why the control differs.) Tj 0 -14 Td (Keep the samples for next week.) Tj ET",
    );
    let grids = table_grids(&pages);
    assert_eq!(grids.len(), 1, "{grids:?}");
    assert_eq!(grids[0][0], vec!["Sample", "Observed colour"]);
    assert_eq!(grids[0][5], vec!["Blank", ""]);
}

#[test]
fn a_ruled_box_with_one_heading_over_a_list_is_no_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 54 760 Td (This long sentence runs across the whole width of the page so the table is narrow beside it.) Tj 0 -20 Td (Record what you see in the table below.) Tj 0 -14 Td (Each row names one sample.) Tj 0 -14 Td (Write down the colour you observe.) Tj 0 -14 Td (Leave a cell empty when unsure.) Tj ET \
0.8 w 54 640 m 274 640 l S 0.5 w 54 622 m 274 622 l S 0.8 w 54 520 m 274 520 l S
BT /F1 8 Tf 58 628 Td (Samples to bring) Tj ET
BT /F1 8 Tf 58 608 Td (A1) Tj 0 -18 Td (B2) Tj 0 -18 Td (C3) Tj 0 -18 Td (D4) Tj 0 -18 Td (Control) Tj ET \
BT /F1 10 Tf 54 480 Td (Then compare the rows with each other.) Tj 0 -14 Td (Note the largest change.) Tj 0 -14 Td (Discuss why the control differs.) Tj 0 -14 Td (Keep the samples for next week.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_contents_page_is_not_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Getting Started) Tj 300 0 Td (1) Tj           -300 -14 Td (Ownership and Borrowing) Tj 300 0 Td (17) Tj           -300 -14 Td (Error Handling) Tj 300 0 Td (42) Tj           -300 -14 Td (Concurrency) Tj 300 0 Td (63) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}
