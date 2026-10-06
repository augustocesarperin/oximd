use super::*;

#[test]
fn adjacent_fragment_assembly_does_not_merge_across_columns() {
    let mut left = record_block(
        0,
        "Table",
        vec!["Table"],
        Some((24.0, 20.0, 120.0, 40.0)),
        None,
        0.0,
    );
    left.line_sizes = vec![18.0];
    let mut right = record_block(
        1,
        "Contents",
        vec!["Contents"],
        Some((220.0, 42.0, 320.0, 62.0)),
        None,
        0.0,
    );
    right.line_sizes = vec![18.0];

    let page = assemble_adjacent_page_fragments(vec![left, right]);
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].text, "Table");
    assert_eq!(page[1].text, "Contents");
}

#[test]
fn two_column_plan_handles_middle_full_width_separator() {
    let layout = vec![
        (0, 20.0, 10.0, 320.0, 28.0),
        (1, 20.0, 40.0, 120.0, 58.0),
        (2, 210.0, 42.0, 310.0, 60.0),
        (3, 20.0, 70.0, 120.0, 88.0),
        (4, 210.0, 72.0, 310.0, 90.0),
        (5, 20.0, 102.0, 320.0, 120.0),
        (6, 20.0, 132.0, 120.0, 150.0),
        (7, 210.0, 134.0, 310.0, 152.0),
        (8, 20.0, 162.0, 120.0, 180.0),
        (9, 210.0, 164.0, 310.0, 182.0),
    ];

    let plan = build_two_column_plan(layout.as_slice()).expect("two-column plan");
    assert!(plan.reordered);
    assert_eq!(plan.band_count, 2);
    assert_eq!(plan.ordered_indices, vec![0, 1, 3, 2, 4, 5, 6, 8, 7, 9]);
}

#[test]
fn two_columns_of_short_lines_of_dialogue_are_read_one_after_the_other() {
    let layout = vec![
        (0, 36.0, 63.0, 301.0, 96.0),
        (1, 311.0, 63.0, 388.0, 73.0),
        (2, 311.0, 86.0, 562.0, 120.0),
        (3, 36.0, 110.0, 301.0, 166.0),
        (4, 319.0, 133.0, 400.0, 143.0),
        (5, 44.0, 179.0, 214.0, 189.0),
        (6, 44.0, 202.0, 230.0, 212.0),
        (7, 311.0, 202.0, 554.0, 224.0),
        (8, 44.0, 225.0, 153.0, 235.0),
        (9, 319.0, 237.0, 523.0, 247.0),
        (10, 36.0, 248.0, 300.0, 270.0),
        (11, 36.0, 710.0, 300.0, 732.0),
        (12, 319.0, 722.0, 340.0, 732.0),
    ];

    let plan = build_two_column_plan(layout.as_slice()).expect("two-column plan");

    assert_eq!(
        plan.ordered_indices,
        vec![0, 3, 5, 6, 8, 10, 11, 1, 2, 4, 7, 9, 12]
    );
}

#[test]
fn two_column_plan_reorders_interleaved_fixture_geometry() {
    let layout = vec![
        (0, 54.0, 612.0, 242.099899, 621.0),
        (1, 54.0, 642.0, 247.049896, 651.0),
        (2, 54.0, 672.0, 232.199905, 681.0),
        (3, 54.0, 718.0, 414.799927, 754.0),
        (4, 340.0, 612.0, 538.000488, 621.0),
        (5, 340.0, 672.0, 528.100464, 681.0),
        (6, 340.0, 642.0, 547.900513, 651.0),
        (7, 54.0, 562.0, 423.60025, 574.0),
        (8, 54.0, 457.0, 237.149902, 466.0),
        (9, 54.0, 487.0, 242.099899, 496.0),
        (10, 54.0, 517.0, 232.199905, 526.0),
        (11, 340.0, 457.0, 533.050476, 466.0),
        (12, 340.0, 487.0, 542.9505, 496.0),
        (13, 340.0, 517.0, 528.100464, 526.0),
        (14, 54.0, 64.0, 340.0, 74.0),
    ];

    let plan = build_two_column_plan(layout.as_slice()).expect("two-column plan");
    assert!(plan.reordered);
    assert_eq!(
        plan.ordered_indices,
        vec![14, 8, 9, 10, 11, 12, 13, 7, 0, 1, 2, 4, 6, 5, 3]
    );
}

#[test]
fn reading_order_handles_wide_column_layout_without_dropping_blocks() {
    let page = vec![
        record_block(
            0,
            "C3",
            vec!["C3"],
            Some((310.0, 10.0, 380.0, 24.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "C1",
            vec!["C1"],
            Some((10.0, 10.0, 80.0, 24.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "C2",
            vec!["C2"],
            Some((160.0, 10.0, 230.0, 24.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "C2b",
            vec!["C2b"],
            Some((160.0, 34.0, 230.0, 48.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "C1b",
            vec!["C1b"],
            Some((10.0, 34.0, 80.0, 48.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "C3b",
            vec!["C3b"],
            Some((310.0, 34.0, 380.0, 48.0)),
            None,
            0.0,
        ),
    ];
    let layout: Vec<(usize, f64, f64, f64, f64)> = page
        .iter()
        .filter_map(|block| {
            block
                .bbox
                .map(|bbox| (block.index, bbox.0, bbox.1, bbox.2, bbox.3))
        })
        .collect();
    assert!(layout_supports_xycut_reorder(layout.as_slice()));

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();
    assert_eq!(texts, vec!["C1", "C1b", "C2", "C2b", "C3", "C3b"]);
}

#[test]
fn three_columns_under_a_title_and_around_a_wide_caption_are_read_in_order() {
    let order = reading_order_of(&[
        ("Title", (40.0, 40.0, 560.0, 60.0)),
        ("A1", (40.0, 80.0, 200.0, 300.0)),
        ("C1", (400.0, 79.0, 560.0, 200.0)),
        ("B1", (220.0, 80.0, 380.0, 250.0)),
        ("C2", (400.0, 210.0, 560.0, 300.0)),
        ("B2", (220.0, 260.0, 380.0, 300.0)),
        ("A2", (40.0, 310.0, 200.0, 700.0)),
        ("Wide caption", (220.0, 310.0, 560.0, 330.0)),
        ("C3", (400.0, 340.0, 560.0, 700.0)),
        ("B3", (220.0, 340.0, 380.0, 700.0)),
    ]);
    assert_eq!(
        order,
        [
            "Title",
            "A1",
            "A2",
            "B1",
            "B2",
            "C1",
            "C2",
            "Wide caption",
            "B3",
            "C3"
        ]
    );
}

#[test]
fn small_cells_side_by_side_in_one_of_two_columns_are_read_row_by_row() {
    let order = reading_order_of(&[
        ("A1", (40.0, 80.0, 270.0, 300.0)),
        ("B1", (330.0, 80.0, 560.0, 200.0)),
        ("Name", (340.0, 220.0, 410.0, 232.0)),
        ("Value", (470.0, 220.0, 540.0, 232.0)),
        ("size", (340.0, 240.0, 410.0, 252.0)),
        ("four", (470.0, 240.0, 540.0, 252.0)),
        ("A2", (40.0, 310.0, 270.0, 700.0)),
        ("B2", (330.0, 270.0, 560.0, 700.0)),
    ]);
    assert_eq!(
        order,
        ["A1", "A2", "B1", "Name", "Value", "size", "four", "B2"]
    );
}

#[test]
fn columns_that_keep_narrowing_do_not_nest_without_end() {
    let blocks: Vec<(usize, f64, f64, f64, f64)> = (0..5_000)
        .map(|index| {
            let x = 1e300 * 0.8_f64.powi((index as i32 - 1).max(0));
            (index, x, 0.0, x, 10.0)
        })
        .collect();
    let plan = build_two_column_plan(&blocks);
    assert_eq!(plan.unwrap().ordered_indices.len(), blocks.len());
}

#[test]
fn reading_order_sorts_single_column_visual_blocks() {
    let page = vec![
        record_block(
            0,
            "url, bytes.NewBuffer(data))",
            vec!["url, bytes.NewBuffer(data))"],
            Some((77.0, 87.0, 361.7, 102.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "req, _:= http.NewRequest(\"POST\",",
            vec!["req, _:= http.NewRequest(\"POST\","],
            Some((77.0, 69.8, 350.0, 84.8)),
            None,
            0.0,
        ),
        record_block(
            2,
            "resp, _:= client.Do(req)",
            vec!["resp, _:= client.Do(req)"],
            Some((77.0, 294.0, 282.2, 309.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "req.AddCookie(&cookie)",
            vec!["req.AddCookie(&cookie)"],
            Some((77.0, 225.0, 289.7, 240.0)),
            None,
            0.0,
        ),
        record_block(
            8,
            "Value: \"cookievalue\"}",
            vec!["Value: \"cookievalue\"}"],
            Some((77.0, 190.5, 329.4, 205.5)),
            None,
            0.0,
        ),
        record_block(
            9,
            "req.Header.Set(\"Content-Type\", \"application/json\")",
            vec!["req.Header.Set(\"Content-Type\", \"application/json\")"],
            Some((77.0, 121.5, 409.0, 153.8)),
            None,
            0.0,
        ),
        record_block(
            10,
            "client:= &http.Client{Timeout: time.Second * 10}",
            vec!["client:= &http.Client{Timeout: time.Second * 10}"],
            Some((77.0, 259.5, 435.9, 274.5)),
            None,
            0.0,
        ),
        record_block(
            4,
            "}",
            vec!["}"],
            Some((77.0, 414.8, 84.2, 429.8)),
            None,
            0.0,
        ),
        record_block(
            5,
            "fmt.Printf(\"%s\\n\", body)",
            vec!["fmt.Printf(\"%s\\n\", body)"],
            Some((77.0, 397.5, 280.7, 412.5)),
            None,
            0.0,
        ),
        record_block(
            6,
            "body, _:= ioutil.ReadAll(resp.Body)",
            vec!["body, _:= ioutil.ReadAll(resp.Body)"],
            Some((77.0, 328.5, 357.2, 343.5)),
            None,
            0.0,
        ),
        record_block(
            7,
            "cookie:= http.Cookie{Name: \"cookiename\",",
            vec!["cookie:= http.Cookie{Name: \"cookiename\","],
            Some((77.0, 173.3, 401.7, 188.3)),
            None,
            0.0,
        ),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "req, _:= http.NewRequest(\"POST\",",
            "url, bytes.NewBuffer(data))",
            "req.Header.Set(\"Content-Type\", \"application/json\")",
            "cookie:= http.Cookie{Name: \"cookiename\",",
            "Value: \"cookievalue\"}",
            "req.AddCookie(&cookie)",
            "client:= &http.Client{Timeout: time.Second * 10}",
            "resp, _:= client.Do(req)",
            "body, _:= ioutil.ReadAll(resp.Body)",
            "fmt.Printf(\"%s\\n\", body)",
            "}",
        ]
    );
}

#[test]
fn reading_order_keeps_paragraph_columns_under_centered_title() {
    let block =
        |index, text: &str, bbox| record_block(index, text, vec![text], Some(bbox), None, 0.0);
    let page = vec![
        block(0, "Centered paper title", (106.0, 60.0, 506.0, 80.0)),
        block(1, "Left paragraph one.", (54.0, 100.0, 290.0, 200.0)),
        block(2, "Right paragraph one.", (322.0, 100.0, 558.0, 180.0)),
        block(3, "Right paragraph two.", (322.0, 190.0, 558.0, 300.0)),
        block(4, "Left paragraph two.", (54.0, 210.0, 290.0, 300.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "Centered paper title",
            "Left paragraph one.",
            "Left paragraph two.",
            "Right paragraph one.",
            "Right paragraph two.",
        ]
    );
}

#[test]
fn a_title_set_flush_right_above_two_columns_is_read_first() {
    let block =
        |index, text: &str, bbox| record_block(index, text, vec![text], Some(bbox), None, 0.0);
    let page = vec![
        block(0, "Index", (385.0, 69.0, 432.0, 94.0)),
        block(1, "accessibility, 59", (72.0, 211.0, 128.0, 222.0)),
        block(2, "accountability, 61", (72.0, 233.0, 136.0, 244.0)),
        block(3, "achievability, 60", (72.0, 255.0, 130.0, 266.0)),
        block(4, "Ambulance pattern, 312", (259.0, 211.0, 346.0, 222.0)),
        block(5, "analyzability, 62", (259.0, 233.0, 318.0, 244.0)),
        block(6, "Apache Camel, 186", (259.0, 255.0, 329.0, 266.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "Index",
            "accessibility, 59",
            "accountability, 61",
            "achievability, 60",
            "Ambulance pattern, 312",
            "analyzability, 62",
            "Apache Camel, 186",
        ]
    );
}

#[test]
fn reorder_keeps_top_to_bottom_order_on_a_full_letter_page() {
    let block =
        |index, text: &str, bbox| record_block(index, text, vec![text], Some(bbox), None, 0.0);
    let page = vec![
        block(0, "First paragraph.", (72.0, 60.0, 540.0, 120.0)),
        block(1, "Second paragraph.", (72.0, 240.0, 540.0, 300.0)),
        block(2, "Third paragraph.", (72.0, 480.0, 540.0, 540.0)),
        block(3, "Fourth paragraph.", (72.0, 690.0, 540.0, 750.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "First paragraph.",
            "Second paragraph.",
            "Third paragraph.",
            "Fourth paragraph.",
        ]
    );
}

#[test]
fn reading_order_sorts_single_column_with_table_block() {
    let page = vec![
        record_block(
            0,
            "package main",
            vec!["package main"],
            Some((77.0, 565.0, 158.0, 580.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "Chapter 1.1: Open /Close",
            vec!["Chapter 1.1: Open /Close"],
            Some((77.0, 90.0, 392.0, 120.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Flag Description\nO_RDONLY Open the file read-only.",
            vec!["Flag Description", "O_RDONLY Open the file read-only."],
            Some((79.0, 250.0, 441.0, 428.0)),
            Some(vec![
                vec!["Flag", "Description"],
                vec!["O_RDONLY", "Open the file read-only."],
            ]),
            0.63,
        ),
        record_block(
            3,
            "There are two main options for opening files.",
            vec!["There are two main options for opening files."],
            Some((77.0, 146.0, 529.0, 161.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "The example below demonstrates os.OpenFile.",
            vec!["The example below demonstrates os.OpenFile."],
            Some((77.0, 447.0, 528.0, 462.0)),
            None,
            0.0,
        ),
    ];

    let reordered = reorder_structured_page_for_reading(page);
    let texts: Vec<&str> = reordered.iter().map(|block| block.text.as_str()).collect();

    assert_eq!(
        texts,
        vec![
            "Chapter 1.1: Open /Close",
            "There are two main options for opening files.",
            "Flag Description\nO_RDONLY Open the file read-only.",
            "The example below demonstrates os.OpenFile.",
            "package main",
        ]
    );
}

#[test]
fn a_sidebar_beside_a_taller_column_keeps_its_place_before_it() {
    let lines =
        |word: &str| -> Vec<String> { (0..6).map(|n| format!("{word} line {n}")).collect() };
    let block = |index: usize, word: &str, bbox: (f64, f64, f64, f64)| {
        let raw = lines(word);
        let raw: Vec<&str> = raw.iter().map(String::as_str).collect();
        record_block(index, &raw.join("\n"), raw, Some(bbox), None, 0.0)
    };
    let page = vec![
        record_block(
            0,
            "Title",
            vec!["Title"],
            Some((57.0, 53.0, 149.0, 70.0)),
            None,
            0.0,
        ),
        block(1, "sidebar", (80.0, 128.0, 151.0, 431.0)),
        block(2, "main", (182.0, 96.0, 342.0, 231.0)),
        block(3, "more", (182.0, 236.0, 342.0, 427.0)),
    ];

    let reordered = reorder_structured_page_for_reading(page);

    let firsts: Vec<&str> = reordered
        .iter()
        .map(|block| block.raw_lines[0].as_str())
        .collect();
    assert_eq!(
        firsts,
        vec!["Title", "sidebar line 0", "main line 0", "more line 0"]
    );
}

#[test]
fn compile_extracted_outputs_preserves_single_column_visual_reading_order() {
    let page = vec![
        record_block(
            0,
            "url, bytes.NewBuffer(data))",
            vec!["url, bytes.NewBuffer(data))"],
            Some((77.0, 87.0, 361.7, 102.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "req, _:= http.NewRequest(\"POST\",",
            vec!["req, _:= http.NewRequest(\"POST\","],
            Some((77.0, 69.8, 350.0, 84.8)),
            None,
            0.0,
        ),
        record_block(
            2,
            "resp, _:= client.Do(req)",
            vec!["resp, _:= client.Do(req)"],
            Some((77.0, 294.0, 282.2, 309.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "req.AddCookie(&cookie)",
            vec!["req.AddCookie(&cookie)"],
            Some((77.0, 225.0, 289.7, 240.0)),
            None,
            0.0,
        ),
    ];
    let extracted = vec![page];
    let outputs =
        compile_extracted_document_outputs_for_request(extracted, &Options::default(), false)
            .expect("compile outputs");

    let req_pos = outputs
        .markdown
        .find("req, _:= http.NewRequest")
        .unwrap_or_else(|| panic!("request line\n{}", outputs.markdown));
    let url_pos = outputs
        .markdown
        .find("url, bytes.NewBuffer(data))")
        .unwrap_or_else(|| panic!("url continuation\n{}", outputs.markdown));
    let add_cookie_pos = outputs
        .markdown
        .find("req.AddCookie")
        .or_else(|| outputs.markdown.find("req. AddCookie"))
        .unwrap_or_else(|| panic!("cookie line\n{}", outputs.markdown));
    let resp_pos = outputs
        .markdown
        .find("resp, _:= client")
        .unwrap_or_else(|| panic!("resp line\n{}", outputs.markdown));

    assert!(req_pos < url_pos, "{}", outputs.markdown);
    assert!(url_pos < add_cookie_pos, "{}", outputs.markdown);
    assert!(add_cookie_pos < resp_pos, "{}", outputs.markdown);
}

#[test]
fn read_path_reorders_interleaved_multicolumn_fixture() {
    let request = ReadRequest {
        input_pdf: benchmark_fixture_path("multi-column-interleaved.pdf"),
        pdf_password: None,
        options: Options::default(),
    };
    let text = read_path(&request).expect("read path");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    let right_a = text.find("RIGHT_A").expect("RIGHT_A");
    let right_b = text.find("RIGHT_B").expect("RIGHT_B");
    let right_c = text.find("RIGHT_C").expect("RIGHT_C");
    let middle_break = text.find("MIDDLE_BREAK").expect("MIDDLE_BREAK");
    let left_d = text.find("LEFT_D").expect("LEFT_D");
    let left_e = text.find("LEFT_E").expect("LEFT_E");
    let left_f = text.find("LEFT_F").expect("LEFT_F");
    let right_d = text.find("RIGHT_D").expect("RIGHT_D");
    let right_e = text.find("RIGHT_E").expect("RIGHT_E");
    let right_f = text.find("RIGHT_F").expect("RIGHT_F");
    let outro = text.find("OUTRO_MARKER").expect("OUTRO_MARKER");

    assert!(left_a < left_b && left_b < left_c);
    assert!(left_c < right_a && right_a < right_b && right_b < right_c);
    assert!(right_c < middle_break);
    assert!(middle_break < left_d && left_d < left_e && left_e < left_f);
    assert!(left_f < right_d && right_d < right_e && right_e < right_f);
    assert!(right_f < outro);
}

#[test]
fn native_bundle_reorders_interleaved_multicolumn_fixture() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let text = pages[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn prepared_records_keep_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let text = prepared.transformed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn compiled_markdown_keeps_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let outputs =
        compile_prepared_document_outputs(prepared, &Options::default(), false, &[], false, None)
            .expect("compiled");
    let text = outputs.markdown;

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn pre_render_processors_keep_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let processed = apply_structured_pre_render_processors(
        prepared.transformed.as_slice(),
        should_preserve_book_context_for_content_mode(Options::default().content_mode.as_str()),
    );
    let text = processed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn post_pre_render_reorder_is_idempotent_for_interleaved_multicolumn_order() {
    let pages = extract_native_document_bundle_from_pdf_path(
        &benchmark_fixture_path("multi-column-interleaved.pdf"),
        None,
        false,
    )
    .expect("native bundle");
    let prepared = prepare_document_records(pages, &Options::default()).expect("prepared");
    let processed = apply_structured_pre_render_processors(
        prepared.transformed.as_slice(),
        should_preserve_book_context_for_content_mode(Options::default().content_mode.as_str()),
    );
    let processed = reorder_structured_document_for_reading(processed);
    let text = processed[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let left_a = text.find("LEFT_A").expect("LEFT_A");
    let left_b = text.find("LEFT_B").expect("LEFT_B");
    let left_c = text.find("LEFT_C").expect("LEFT_C");
    assert!(left_a < left_b && left_b < left_c, "{}", text);
}

#[test]
fn compact_positioned_table_blocks_do_not_promote_two_column_prose() {
    let page = vec![
        record_block(
            0,
            "Goal",
            vec!["Goal"],
            Some((50.0, 40.0, 130.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "This paragraph explains the purpose of the document in ordinary prose.",
            vec!["This paragraph explains the purpose of the document in ordinary prose."],
            Some((220.0, 40.0, 620.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Scope",
            vec!["Scope"],
            Some((50.0, 65.0, 130.0, 80.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "This section describes how the following material should be interpreted.",
            vec!["This section describes how the following material should be interpreted."],
            Some((220.0, 65.0, 620.0, 80.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "Notes",
            vec!["Notes"],
            Some((50.0, 90.0, 130.0, 105.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "The reader should keep this context in mind before reviewing examples.",
            vec!["The reader should keep this context in mind before reviewing examples."],
            Some((220.0, 90.0, 620.0, 105.0)),
            None,
            0.0,
        ),
    ];

    let processed = apply_basic_table_heuristics_to_page(page.as_slice(), false);

    assert_eq!(processed.len(), 6);
    assert!(processed.iter().all(|block| block.table_grid.is_none()));
}

#[test]
fn semantic_two_column_table_blocks_do_not_promote_parallel_prose_columns() {
    let page = vec![
        record_block(
            0,
            "The first paragraph introduces the broader topic and reads like normal prose.",
            vec!["The first paragraph introduces the broader topic and reads like normal prose."],
            Some((50.0, 40.0, 300.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            1,
            "The right column continues with another independent paragraph rather than a value.",
            vec![
                "The right column continues with another independent paragraph rather than a value.",
            ],
            Some((360.0, 40.0, 700.0, 55.0)),
            None,
            0.0,
        ),
        record_block(
            2,
            "Readers should not see this layout as a data table or a definition list.",
            vec!["Readers should not see this layout as a data table or a definition list."],
            Some((50.0, 70.0, 300.0, 85.0)),
            None,
            0.0,
        ),
        record_block(
            3,
            "The adjacent paragraph is aligned by page layout, not by tabular semantics.",
            vec!["The adjacent paragraph is aligned by page layout, not by tabular semantics."],
            Some((360.0, 70.0, 700.0, 85.0)),
            None,
            0.0,
        ),
        record_block(
            4,
            "Another ordinary sentence remains in the left column for normal reading order.",
            vec!["Another ordinary sentence remains in the left column for normal reading order."],
            Some((50.0, 100.0, 300.0, 115.0)),
            None,
            0.0,
        ),
        record_block(
            5,
            "This matching y position is not enough evidence to construct a Markdown table.",
            vec!["This matching y position is not enough evidence to construct a Markdown table."],
            Some((360.0, 100.0, 700.0, 115.0)),
            None,
            0.0,
        ),
        record_block(
            6,
            "The final line is still prose with punctuation and sentence rhythm.",
            vec!["The final line is still prose with punctuation and sentence rhythm."],
            Some((50.0, 130.0, 300.0, 145.0)),
            None,
            0.0,
        ),
        record_block(
            7,
            "The paired right-side line should stay as a separate paragraph block.",
            vec!["The paired right-side line should stay as a separate paragraph block."],
            Some((360.0, 130.0, 700.0, 145.0)),
            None,
            0.0,
        ),
    ];

    let processed = apply_basic_table_heuristics_to_page(page.as_slice(), false);

    assert_eq!(processed.len(), 8);
    assert!(processed.iter().all(|block| block.table_grid.is_none()));
}
