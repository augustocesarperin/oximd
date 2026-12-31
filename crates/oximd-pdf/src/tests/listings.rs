use super::*;

#[test]
fn listing_callouts_are_not_source_digits() {
    let text = text_of(extract_stream(
        b"BT /F13 10 Tf 52 700 Td (1) Tj ET BT /F3 10 Tf 62 700 Td ( count += 1;) Tj ET \
          BT /F3 10 Tf 62 680 Td (1 => false,) Tj ET \
          BT /F3 10 Tf 62 662 Td (return count;) Tj /F13 10 Tf (1) Tj ET \
          BT /F13 10 Tf 52 640 Td (1) Tj ET BT /F1 10 Tf 62 640 Td ( Explanation) Tj ET",
    ));
    assert!(
        text.contains("count += 1;") && text.contains("1 => false,"),
        "{text}"
    );
    assert_eq!(text.matches('❶').count(), 1, "{text}");
    assert!(text.contains("return count;"), "{text}");
    assert!(text.find('❶') > text.find("false"), "{text}");
}

#[test]
fn a_listing_spaced_with_no_break_spaces_is_written_with_plain_spaces() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (fn main\\(\\) {) Tj ET \
          BT /F3 10 Tf 72 688 Td /Span <</ActualText <FEFF00A000A000A000A0>>> BDC (    ) Tj EMC (let x = 1;) Tj ET \
          BT /F3 10 Tf 72 676 Td (}) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["fn main() {", "    let x = 1;", "}"]);
}

#[test]
fn indented_code_lines_stay_in_one_block() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (fn main() {) Tj 24 -12 Td (let x = 1;) Tj -24 -12 Td (}) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
}

#[test]
fn syntax_highlighted_bold_code_lines_stay_in_one_block() {
    let pages = extract_stream(
        b"BT /F6 10 Tf 72 700 Td ($ cargo run) Tj /F3 10 Tf 0 -12 Td (   Updating index) Tj           /F6 10 Tf 0 -12 Td (fn main_loop() {) Tj /F3 10 Tf 0 -12 Td (}) Tj ET",
    );
    assert_eq!(block_texts(&pages).len(), 1, "{:?}", block_texts(&pages));
}

#[test]
fn numbered_proportional_code_is_identified_by_the_nested_body() {
    let page = extract_stream(
        b"BT /F1 6 Tf 30 700 Td (1) Tj 0 -10 Td (2) Tj 0 -10 Td (3) Tj 0 -10 Td (4) Tj 0 -10 Td (5) Tj ET \
          BT /F1 9 Tf 50 700 Td (module Test {) Tj 10 -10 Td (scope {) Tj 10 -10 Td (use pkg.part;) Tj \
          -10 -10 Td (}) Tj -10 -10 Td (}) Tj ET"
    );
    assert_eq!(page[0].len(), 1);
    assert_eq!(page[0][0].role, Some(BlockRole::Code));
    assert_eq!(
        page[0][0].raw_lines,
        ["module Test {", "scope {", "use pkg.part;", "}", "}"]
    );
}

#[test]
fn small_sequential_numbers_beside_prose_do_not_imply_code() {
    let page = extract_stream(
        b"BT /F1 6 Tf 30 700 Td (1) Tj 0 -10 Td (2) Tj 0 -10 Td (3) Tj ET \
          BT /F1 9 Tf 50 700 Td (The first term.) Tj 10 -10 Td (The second term.) Tj -10 -10 Td (The third term.) Tj ET"
    );
    assert!(
        page[0]
            .iter()
            .all(|block| block.role != Some(BlockRole::Code))
    );
    assert!(text_of(page).contains("2 The second term."));
}

#[test]
fn numbered_code_keeps_its_columns_when_a_space_moves_the_pen() {
    let page = extract_stream(
        b"BT /F3 10 Tf 40 700 Td (1) Tj 6 Tw ( run() {) Tj \
        0 -12 Td (2) Tj 18 Tw ( start;) Tj \
        0 -12 Td /F1 10 Tf (3) Tj 23 Tw ( work;) Tj \
        0 -12 Td /F3 10 Tf (4) Tj 18 Tw ( end;) Tj \
        0 -12 Td /F1 10 Tf (5) Tj 7 Tw ( }) Tj \
        0 -18 Td 0 Tw (This is the explanation.) Tj ET",
    );
    let listing = &page[0][0];
    assert_eq!(listing.role, Some(BlockRole::Code));
    assert_eq!(
        listing.raw_lines,
        ["1 run() {", "2   start;", "3   work;", "4   end;", "5 }"]
    );
    assert_eq!(page[0][1].text, "This is the explanation.");
}

#[test]
fn aligned_numbers_and_wide_spaces_do_not_make_prose_code() {
    let page = extract_stream(
        b"BT /F1 10 Tf 40 700 Td 12 Tw (1) Tj ( North) Tj \
        0 -12 Td (2) Tj ( East) Tj 0 -12 Td (3) Tj ( West) Tj ET",
    );
    assert!(page[0].iter().all(|b| b.role != Some(BlockRole::Code)));
}

#[test]
fn aligned_fixed_width_data_has_no_nested_code_columns() {
    let page = extract_stream(
        b"BT /F3 10 Tf 40 700 Td 12 Tw (1) Tj ( North) Tj \
        0 -12 Td (2) Tj 13 Tw ( East) Tj 0 -12 Td (3) Tj 12 Tw ( West) Tj ET",
    );
    assert!(page[0].iter().all(|b| b.role != Some(BlockRole::Code)));
}

#[test]
fn a_typeset_algorithm_keeps_its_gutter_scripts_and_nested_body() {
    let pages = extract_stream(
        b"BT /F1 7 Tf 40 700 Td (1:) Tj 0 -12 Td (2:) Tj 0 -12 Td (3:) Tj \
          0 -12 Td (4:) Tj 0 -12 Td (5:) Tj ET \
          BT /F1 10 Tf 53 700 Td (Input: x) Tj 0 -24 Td (while x) Tj \
          10 -12 Td (x := y) Tj /F1 7 Tf -2 Ts (i) Tj 0 Ts \
          /F1 10 Tf -10 -12 Td (z := x) Tj 0 -12 Td (Ordinary prose.) Tj ET",
    );
    let block = &pages[0][0];
    assert_eq!(block.role, Some(BlockRole::Code));
    assert_eq!(
        block.raw_lines,
        [
            "1: Input: x",
            "2:",
            "3: while x",
            "4:   x := y_i",
            "5: z := x"
        ]
    );
    assert!(block.lines.iter().all(|l| l.has_exact_positioned_text()));
    assert_eq!(pages[0][1].text, "Ordinary prose.");
}

#[test]
fn numbered_prose_with_a_nested_item_is_not_an_algorithm() {
    let pages = extract_stream(
        b"BT /F1 7 Tf 40 700 Td (1:) Tj 0 -12 Td (2:) Tj 0 -12 Td (3:) Tj 0 -12 Td (4:) Tj ET \
          BT /F1 10 Tf 53 700 Td (Examples.) Tj 12 -12 Td (A := B.) Tj \
          0 -12 Td (Discussion.) Tj -12 -12 Td (Conclusion.) Tj ET",
    );
    assert!(pages[0].iter().all(|b| b.role != Some(BlockRole::Code)));
}

#[test]
fn a_numbered_listing_uses_the_gutter_to_recover_logical_lines() {
    let pages = extract_stream(
        b"BT /F1 6 Tf 43 700 Td (9) Tj -3 -24 Td (10) Tj 0 -12 Td (11) Tj 0 -12 Td (12) Tj ET \
          BT /F3 10 Tf 60 700 Td (def sum_values\\(first,) Tj \
          0 -12 Td /F1 6 Tf /Span << /ActualText <FEFF21AA> >> BDC (x) Tj EMC \
          /F3 10 Tf 12 0 Td (second\\):) Tj \
          12 -12 Td (return first + second) Tj \
          -24 -24 Td (print\\(sum_values\\(2, 3\\)\\)) Tj ET \
          BT /F1 10 Tf 40 626 Td (The output is five.) Tj ET",
    );
    let page = &pages[0];
    assert_eq!(
        page[0].raw_lines,
        [
            "def sum_values(first, second):",
            "return first + second",
            "",
            "print(sum_values(2, 3))",
        ]
    );
    assert_eq!(page[0].role, Some(BlockRole::Code));
    assert_eq!(page[0].lines[1].spans[0].bbox.unwrap().0, 84.0);
    assert_eq!(page[1].text, "The output is five.");
}

#[test]
fn a_line_number_drawn_digit_by_digit_is_still_one_number() {
    let pages = extract_stream(
        b"BT /F1 6 Tf 43 700 Td (9) Tj -3 -12 Td (1) Tj 3 0 Td (0) Tj -3 -12 Td (1) Tj 3 0 Td (1) Tj ET \
          BT /F3 10 Tf 60 700 Td (if ready {) Tj 12 -12 Td (start\\(\\);) Tj -12 -12 Td (}) Tj ET",
    );
    assert_eq!(pages[0][0].raw_lines, ["if ready {", "start();", "}"]);
    assert_eq!(pages[0][0].role, Some(BlockRole::Code));
}

#[test]
fn numbers_in_the_face_of_the_code_but_beside_its_columns_are_line_numbers() {
    let listing = |size: u8, x: f64| {
        extract_stream(
            format!(
                "BT /F3 {size} Tf {x} 700 Td (1) Tj 0 -14 Td (2) Tj 0 -14 Td (3) Tj ET \
                 BT /F3 10 Tf 72 700 Td (fn run\\(\\) {{) Tj 12 -14 Td (start\\(\\);) Tj \
                 -12 -14 Td (}}) Tj ET"
            )
            .as_bytes(),
        )
    };
    for (size, x) in [(9, 55.8), (10, 55.0)] {
        let pages = listing(size, x);
        assert_eq!(pages[0][0].raw_lines, ["fn run() {", "start();", "}"]);
    }
    assert!(text_of(listing(10, 54.0)).contains("2 start();"));
}

#[test]
fn numbers_written_into_a_listing_with_tabs_stay() {
    let text = text_of(extract_stream(
        b"BT /F3 10 Tf 40 700 Td (28 fn keep\\(\\) {) Tj 0 -12 Td (29 ) Tj 0 -12 Td (30 ) Tj \
          0 -12 Td (31 ) Tj 0 -12 Td (32 }) Tj ET \
          BT /F3 10 Tf 88 688 Td (let size = count\\(\\);) Tj 0 -12 Td (sizes.insert\\(size\\);) Tj \
          0 -12 Td (show\\(size\\);) Tj ET",
    ));
    for line in [
        "28 fn keep() {",
        "29 let size",
        "30 sizes.insert",
        "31 show",
        "32 }",
    ] {
        assert!(text.contains(line), "{text}");
    }
}

#[test]
fn a_listing_loses_all_of_its_numbers_or_none() {
    let numbered = |first: &str, last: &str| {
        let row = |y: u32, number: u32, code: &str| {
            format!(
                "BT /F3 10 Tf 40 {y} Td ({number}) Tj ET BT /F3 10 Tf 61 {y} Td ({code}) Tj ET "
            )
        };
        let whole = |y: u32, line: &str| format!("BT /F3 10 Tf 40 {y} Td ({line}) Tj ET ");
        [
            whole(700, first),
            row(688, 2, "start\\(\\);"),
            row(676, 3, "wait\\(\\);"),
            row(664, 4, "stop\\(\\);"),
            whole(652, last),
        ]
        .concat()
    };
    for (first, last) in [("1 fn run\\(\\) {", "S }"), ("fn run\\(\\) {", "5 }")] {
        let text = text_of(extract_stream(numbered(first, last).as_bytes()));
        for line in ["2 start();", "3 wait();", "4 stop();"] {
            assert!(text.contains(line), "{text}");
        }
    }
    let text = text_of(extract_stream(numbered("fn run\\(\\) {", "}").as_bytes()));
    assert!(text.contains("\nstart();\nwait();\nstop();"), "{text}");
}

#[test]
fn numbers_beside_numbers_in_the_face_of_the_code_stay() {
    for rows in [&["1 2 3"][..], &["1 2 3", "2 4 6", "3 6 9"]] {
        let table: String = rows
            .iter()
            .flat_map(|row| row.split(' '))
            .enumerate()
            .map(|(n, cell)| {
                let (x, y) = (40 + 27 * (n % 3), 700 - 12 * (n / 3));
                format!("BT /F3 10 Tf {x} {y} Td ({cell}) Tj ET ")
            })
            .collect();
        let code = "BT /F3 10 Tf 40 600 Td (\\(pair 1 \\(pair 2 3\\)\\)) Tj ET";
        let text = text_of(extract_stream((table + code).as_bytes()));
        for row in rows {
            assert!(text.contains(row), "{text}");
        }
    }
}

#[test]
fn line_numbers_as_large_as_the_code_leave_it_and_its_blank_lines_stay() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj 0 -12 Td (4) Tj \
          0 -12 Td (5) Tj ET \
          BT /F3 10 Tf 54.99 700 Td (fn total\\(\\) {) Tj 12 -12 Td (let count = 0;) Tj \
          0 -24 Td (count) Tj -12 -12 Td (}) Tj ET \
          BT /F1 10 Tf 40 626 Td (The total is zero.) Tj ET",
    );
    let page = &pages[0];
    assert_eq!(
        page[0].raw_lines,
        ["fn total() {", "let count = 0;", "", "count", "}"]
    );
    assert_eq!(page[0].role, Some(BlockRole::Code));
    assert_eq!(page[1].text, "The total is zero.");
}

#[test]
fn a_blank_first_line_keeps_the_listing_that_goes_on_from_the_page_before() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 45 700 Td (8) Tj 0 -12 Td (9) Tj -5 -12 Td (10) Tj 0 -12 Td (11) Tj ET \
          BT /F3 10 Tf 60 688 Td (open\\(\\);) Tj 0 -12 Td (read\\(\\);) Tj \
          0 -12 Td (close\\(\\);) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
    assert_eq!(
        pages[0][0].raw_lines,
        ["", "open();", "read();", "close();"]
    );
}

#[test]
fn a_line_of_code_too_long_for_its_listing_is_one_line_again() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj 0 -24 Td (3) Tj ET \
          BT /F3 10 Tf 55 700 Td (total = add\\(first, second,) Tj 20 -12 Td (third\\)) Tj \
          -20 -12 Td (send\\(total, \"monthly report.) Tj 20 -12 Td (txt\"\\)) Tj \
          -20 -12 Td (close\\(\\)) Tj ET",
    );
    assert_eq!(
        pages[0][0].raw_lines,
        [
            "total = add(first, second, third)",
            "send(total, \"monthly report.txt\")",
            "close()",
        ]
    );
}

#[test]
fn a_number_left_over_from_a_line_of_code_is_not_a_line_number() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf 55 700 Td (train --classes) Tj 20 -12 Td (700) Tj \
          -20 -12 Td (train --depth 18) Tj 0 -12 Td (train --help) Tj ET",
    );
    assert_eq!(
        text_of(pages),
        "train --classes 700\ntrain --depth 18\ntrain --help"
    );
}

#[test]
fn a_word_that_runs_over_the_edge_does_not_widen_its_listing() {
    let numbers: String = (3..=9)
        .map(|line| format!(" 0 -12 Td ({line}) Tj"))
        .collect();
    let calls = " 0 -12 Td (total\\(\\);) Tj".repeat(7);
    let stream = format!(
        "BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj{numbers} ET \
         BT /F3 10 Tf 60 700 Td (// The totals are kept) Tj 20 -12 Td (between runs.) Tj \
         -20 0 Td{calls} 0 -12 Td (https://example.org/a/very/long/path) Tj ET"
    );
    let pages = extract_stream(stream.as_bytes());
    assert_eq!(pages[0].len(), 1);
    assert_eq!(pages[0][0].raw_lines.len(), 9);
    assert_eq!(
        pages[0][0].raw_lines[0],
        "// The totals are kept between runs."
    );
}

#[test]
fn a_comment_broken_word_by_word_at_the_edge_stays_in_its_line_of_code() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -60 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf 60 700 Td (store\\(total, amount\\) // keep) Tj \
          160 -12 Td (everything) Tj 0 -12 Td (to) Tj 0 -12 Td (5) Tj 0 -12 Td (digits) Tj \
          -160 -12 Td (print\\(total\\)) Tj 0 -12 Td (close\\(\\)) Tj ET",
    );
    assert_eq!(
        text_of(pages),
        "store(total, amount) // keep everything to 5 digits\nprint(total)\nclose()"
    );
}

#[test]
fn lines_with_room_above_them_are_not_the_rest_of_a_numbered_step() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj 0 -24 Td (3) Tj ET \
          BT /F3 10 Tf 55 700 Td (FROM golang) Tj 0 -12 Td (WORKDIR /app) Tj \
          0 -12 Td (COPY . .) Tj 0 -12 Td (RUN go build ./cmd/server) Tj \
          0 -12 Td (CMD ./app) Tj ET",
    );
    let lines: Vec<&String> = pages[0].iter().flat_map(|block| &block.raw_lines).collect();
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!(lines[1], "WORKDIR /app");
}

#[test]
fn a_listing_of_one_line_loses_its_number_too() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 730 Td (Install the tool first:) Tj 0 -30 Td (1) Tj \
          0 -30 Td (Then run it once.) Tj ET \
          BT /F3 10 Tf 55 700 Td (npm install -g tool) Tj ET",
    );
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        blocks,
        [
            "Install the tool first:",
            "npm install -g tool",
            "Then run it once.",
        ]
    );
    assert_eq!(pages[0][1].role, Some(BlockRole::Code));
}

#[test]
fn the_end_of_a_listing_on_top_of_the_next_page_loses_its_numbers() {
    let rows = "BT /F1 10 Tf 40 700 Td (41) Tj 0 -12 Td (42) Tj 0 -30 Td (Then run it.) Tj ET \
                BT /F3 10 Tf 85 700 Td (close the_report;) Tj -20 -12 Td (}) Tj ET";
    let under = |text: &str| extract_stream(format!("{text} {rows}").as_bytes());
    let head = "BT /F1 10 Tf 40 760 Td (The tool) Tj 400 0 Td (March 2020) Tj ET";
    let pages = under(head);
    let listing = pages[0]
        .iter()
        .find(|block| block.text.contains("the_report"))
        .expect("the listing");
    assert_eq!(listing.text, "close the_report;\n}");
    assert_eq!(listing.role, Some(BlockRole::Code));

    let paragraph = "BT /F1 10 Tf 40 760 Td (Rows of the table are told) Tj \
                     0 -12 Td (by their number, and each) Tj 0 -12 Td (has a value.) Tj ET";
    assert!(text_of(under(paragraph)).contains("41 close the_report;"));
}

#[test]
fn the_page_number_under_a_listing_of_one_line_is_not_its_next_line() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 70 Td (1) Tj 480 -40 Td (2) Tj ET \
          BT /F3 10 Tf 74 70 Td (npm install -g tool) Tj ET",
    );
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(blocks, ["npm install -g tool", "2"]);
}

#[test]
fn a_numbered_list_that_opens_with_commands_keeps_its_numbers() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj \
          15 0 Td (Write what the change does and save it.) Tj ET \
          BT /F3 10 Tf 55 700 Td (git add src) Tj 0 -12 Td (git commit) Tj ET",
    ));
    assert!(
        text.contains("1 git add src") && text.contains("2 git commit"),
        "{text}"
    );
}

#[test]
fn a_bold_number_before_a_name_in_the_code_face_is_a_heading_number() {
    let text = text_of(extract_stream(
        b"BT /F2 10 Tf 40 700 Td (1) Tj ET BT /F6 10 Tf 55 700 Td (git commit) Tj ET \
          BT /F1 10 Tf 40 680 Td (This command saves the change.) Tj ET",
    ));
    assert!(text.contains("1 git commit"), "{text}");
}

#[test]
fn numbers_beside_single_names_are_values_not_line_numbers() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf 60 700 Td (EPERM) Tj 0 -12 Td (ENOENT) Tj 0 -12 Td (ESRCH) Tj ET",
    ));
    assert!(text.contains("2 ENOENT"), "{text}");
}

#[test]
fn ordinary_numbers_beside_fixed_pitch_values_are_not_line_numbers() {
    for numbers in [
        "(1) Tj 0 -12 Td (5) Tj 0 -12 Td (6) Tj",
        "(1) Tj 0 -12 Td (2) Tj",
    ] {
        let stream = format!(
            "BT /F1 6 Tf 40 700 Td {numbers} ET \
             BT /F3 10 Tf 60 700 Td (first) Tj 0 -12 Td (second) Tj 0 -12 Td (third) Tj ET"
        );
        let text = text_of(extract_stream(stream.as_bytes()));
        assert!(text.contains("1 first"), "{text}");
    }
}

#[test]
fn a_listing_keeps_its_blank_lines_in_one_block() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (int total;) Tj 0 -12 Td (int count;) Tj \
          0 -24 Td (total = 0;) Tj 0 -12 Td (count = 0;) Tj ET",
    );
    let blocks = &pages[0];
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].raw_lines,
        vec!["int total;", "int count;", "", "total = 0;", "count = 0;"]
    );
}

#[test]
fn a_blank_line_drawn_as_a_space_stays_in_its_listing() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (int total;) Tj 0 -12 Td (int count;) Tj 0 -12 Td ( ) Tj \
          0 -12 Td (total = 0;) Tj 0 -12 Td (count = 0;) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
    assert_eq!(
        pages[0][0].raw_lines,
        vec!["int total;", "int count;", "", "total = 0;", "count = 0;"]
    );
}

#[test]
fn a_line_of_code_that_ends_a_paragraph_of_wide_lines_has_no_blank_line_above_it() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 72 700 Td (A worker asks the record for its value, and the) Tj \
          0 -21 Td (call that finds no value there will return) Tj \
          0 -21 Td /F3 9.6 Tf (STATUS_SETTING_NOT_FOUND) Tj /F1 12 Tf (.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1, "{:?}", pages[0]);
    assert_eq!(
        pages[0][0].raw_lines,
        [
            "A worker asks the record for its value, and the",
            "call that finds no value there will return",
            "STATUS_SETTING_NOT_FOUND."
        ]
    );
}

#[test]
fn a_wide_break_still_ends_a_listing() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (int total;) Tj 0 -12 Td (int count;) Tj \
          0 -60 Td (total = 0;) Tj 0 -12 Td (count = 0;) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
}
