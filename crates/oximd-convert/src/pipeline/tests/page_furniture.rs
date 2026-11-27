use super::*;

#[test]
fn page_furniture_is_not_merged_into_its_neighbour() {
    let tab_piece = |index: usize, text: &str, top: f64| {
        let mut block = record_block(
            index,
            text,
            vec![text],
            Some((396.0, top, 404.0, top + 7.0)),
            None,
            0.0,
        );
        block.line_sizes = vec![6.5];
        block.semantic_role = Some("furniture".to_string());
        block
    };
    let page = vec![
        tab_piece(0, "Cr", 170.0),
        tab_piece(1, "ea", 177.5),
        tab_piece(2, "ting T", 185.0),
    ];

    let assembled = assemble_adjacent_page_fragments(page);

    assert_eq!(assembled.len(), 3, "{assembled:?}");
    assert!(
        assembled
            .iter()
            .all(|block| block.semantic_role.as_deref() == Some("furniture"))
    );
}

#[test]
fn a_page_number_that_closes_an_index_entry_is_not_furniture() {
    let texts = [
        "specification, architectural, 43",
        "functional, 32, 49, 62, 75, 108,",
        "110",
        "interface, 75",
    ];
    let page: Vec<StructuredBlockRecord> = texts
        .iter()
        .enumerate()
        .map(|(row, text)| {
            let top = 211.0 + 10.8 * row as f64;
            record_block(
                row,
                text,
                vec![text],
                Some((72.0, top, 230.0, top + 9.0)),
                None,
                0.0,
            )
        })
        .collect();
    let headings = super::super::structured_output::HeadingRules {
        max_levels: 6,
        size_ratio: 1.2,
        caps_to_headings: false,
    };
    let (semantics, _) = super::super::structured_output::classify_pages(
        &[page],
        &[9.0],
        headings,
        super::super::structured_output::MaterializedRoles::Apply,
    );
    let kinds: Vec<BlockKind> = semantics[0].iter().map(|block| block.kind).collect();
    assert_eq!(kinds, vec![BlockKind::Paragraph; 4]);
}

#[test]
fn a_running_head_seen_once_is_furniture_where_running_heads_sit() {
    let page = |head: &str, heading: Option<&str>| {
        let mut blocks = vec![
            set_lines(0, &[head], 10.0, true, (419.0, 32.0, 516.0)),
            set_lines(1, &RUNNING_TEXT, 10.0, false, (126.0, 90.0, 516.0)),
        ];
        if let Some(title) = heading {
            blocks.push(set_lines(2, &[title], 14.0, true, (126.0, 300.0, 272.0)));
            blocks.push(set_lines(
                3,
                &RUNNING_TEXT,
                10.0,
                false,
                (126.0, 330.0, 516.0),
            ));
        }
        blocks
    };
    let mut pages = vec![
        page("Clean Architecture", None),
        page("The Greater Value", Some("The Greater Value")),
        page("Clean Architecture", None),
        page("Food for Thought", None),
        page("Clean Architecture", None),
        page("Case Study", None),
    ];

    super::super::page_furniture::mark_repeated_page_furniture(&mut pages);

    let heads: Vec<Option<&str>> = pages
        .iter()
        .map(|page| page[0].semantic_role.as_deref())
        .collect();
    assert_eq!(heads, [Some("furniture"); 6]);
    assert_eq!(pages[1][2].semantic_role, None);
}

#[test]
fn a_line_in_the_running_head_slot_that_runs_on_into_the_text_below_stays() {
    let head = |text: &str| set_lines(0, &[text], 10.0, true, (419.0, 32.0, 516.0));
    let body = || set_lines(1, &RUNNING_TEXT, 10.0, false, (126.0, 90.0, 516.0));
    let mut pages: Vec<StructuredPageRecord> = [
        "Clean Architecture",
        "The Greater Value",
        "Clean Architecture",
        "Food for Thought",
        "Clean Architecture",
        "Case Study",
    ]
    .iter()
    .map(|text| vec![head(text), body()])
    .collect();
    pages[3] = vec![
        set_lines(
            0,
            &["Editorial Director K.K. Neelakantan"],
            10.0,
            true,
            (72.0, 32.0, 400.0),
        ),
        set_lines(
            1,
            &["Marcia Horton", "Senior Editor"],
            10.0,
            false,
            (72.0, 44.0, 400.0),
        ),
        body(),
    ];

    super::super::page_furniture::mark_repeated_page_furniture(&mut pages);

    assert_eq!(pages[1][0].semantic_role.as_deref(), Some("furniture"));
    assert_eq!(pages[3][0].semantic_role, None);
}

#[test]
fn a_running_head_just_under_a_line_above_a_large_title_is_furniture() {
    let head = |text: &str| set_lines(0, &[text], 10.0, false, (72.0, 32.0, 200.0));
    let body = || set_lines(1, &RUNNING_TEXT, 10.0, false, (72.0, 90.0, 516.0));
    let mut pages: Vec<StructuredPageRecord> = (0..6)
        .map(|_| vec![head("Definition of terms"), body()])
        .collect();
    pages[0] = vec![
        head("Introduction"),
        set_lines(
            1,
            &["4. Instruction tables"],
            22.0,
            true,
            (72.0, 53.8, 300.0),
        ),
        set_lines(2, &RUNNING_TEXT, 10.0, false, (72.0, 140.0, 516.0)),
    ];

    super::super::page_furniture::mark_repeated_page_furniture(&mut pages);

    assert_eq!(pages[0][0].semantic_role.as_deref(), Some("furniture"));
    assert_eq!(pages[0][1].semantic_role, None);
}

#[test]
fn a_heading_repeated_at_a_few_page_tops_makes_no_running_head_slot() {
    let page = |first: &str| {
        vec![
            set_lines(0, &[first], 20.0, true, (72.0, 47.0, 400.0)),
            set_lines(1, &RUNNING_TEXT, 20.0, false, (72.0, 104.0, 540.0)),
            set_lines(2, &RUNNING_TEXT, 20.0, false, (72.0, 650.0, 540.0)),
        ]
    };
    let mut pages: Vec<StructuredPageRecord> = (0..20)
        .map(|number| match number % 7 {
            0 => page("Key Takeaways"),
            _ => {
                let word = char::from(b'a' + number as u8).to_string().repeat(4);
                page(&format!("Filtering {word} Apples"))
            }
        })
        .collect();

    super::super::page_furniture::mark_repeated_page_furniture(&mut pages);

    let kept = pages
        .iter()
        .filter(|page| page[0].text.starts_with("Filtering"))
        .all(|page| page[0].semantic_role.is_none());
    assert!(kept);
}

#[test]
fn a_title_repeated_in_the_side_margin_page_after_page_is_page_furniture() {
    let page = |label: &str| {
        vec![
            set_lines(0, &RUNNING_TEXT, 10.0, false, (178.0, 90.0, 536.0)),
            set_lines(1, &[label], 5.5, true, (60.0, 140.0, 120.0)),
            set_lines(2, &RUNNING_TEXT, 10.0, false, (178.0, 142.0, 536.0)),
        ]
    };
    let pages = vec![
        page("SEAM TYPES"),
        page("SEAM TYPES"),
        page("SEAM TYPES"),
        page("KEY POINT"),
        page("SEAM TYPES"),
    ];

    let plan = structured_plan_from_records(&pages, &[10.0; 5], 4, 1.15, true, &[]);

    let kinds: Vec<BlockKind> = plan.iter().map(|page| page[1].kind).collect();
    assert_eq!(
        kinds,
        [
            BlockKind::Furniture,
            BlockKind::Furniture,
            BlockKind::Furniture,
            BlockKind::Paragraph,
            BlockKind::Furniture,
        ]
    );
}

#[test]
fn numeric_values_in_the_body_survive_but_the_page_number_does_not() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let pdf = pdf_of_pages(&[vec![
        text(Font::HelveticaBold, 22.0, 65.0, 70.0, "Annual report"),
        text(Font::Helvetica, 12.0, 65.0, 130.0, "Income for the year"),
        text(Font::HelveticaBold, 22.0, 65.0, 220.0, "2024"),
        text(Font::Helvetica, 12.0, 65.0, 320.0, "Baseline year"),
        text(Font::Helvetica, 12.0, 65.0, 370.0, "2020"),
        text(Font::Helvetica, 6.0, 200.0, 410.0, "23"),
        text(Font::Helvetica, 12.0, 65.0, 480.0, "Target sales:"),
        text(Font::Helvetica, 12.0, 65.0, 540.0, "150"),
        text(
            Font::Helvetica,
            12.0,
            65.0,
            620.0,
            "Results are provisional.",
        ),
        text(Font::Helvetica, 9.0, 300.0, 752.0, "37"),
    ]]);
    let md = markdown_of_pdf(&pdf, Options::default());
    for value in ["2024", "2020", "150"] {
        assert!(md.contains(value), "{md}");
    }
    assert!(!md.contains("37"), "{md}");
    assert!(!md.lines().any(|line| line.trim() == "23"), "{md}");
}

#[test]
fn numbers_alone_on_their_lines_inside_the_text_are_not_page_numbers() {
    use crate::test_pdf::{Font, pdf_of_pages, text};
    let sentence = |baseline: f64, words: &str| text(Font::Helvetica, 12.0, 65.0, baseline, words);
    let pdf = pdf_of_pages(&[vec![
        sentence(130.0, "The program prints two seeds and ends."),
        text(Font::Courier, 9.6, 65.0, 200.0, "5577006791947779410"),
        text(Font::Courier, 9.6, 65.0, 212.0, "8674665223082153551"),
        sentence(270.0, "The chart gives the end of every process."),
        text(Font::Helvetica, 10.0, 65.0, 310.0, "0 24 27 30"),
        sentence(370.0, "The scores of the two runs follow."),
        sentence(410.0, "69 86 86"),
        sentence(424.0, "66 84 84"),
        sentence(620.0, "Both runs ended without an error."),
        text(Font::Helvetica, 9.0, 300.0, 752.0, "37"),
    ]]);

    let md = markdown_of_pdf(&pdf, Options::default());

    for value in [
        "5577006791947779410",
        "8674665223082153551",
        "0 24 27 30",
        "69 86 86",
        "66 84 84",
    ] {
        assert!(md.contains(value), "{value} is missing from {md}");
    }
    assert!(!md.contains("37"), "{md}");
}

#[test]
fn a_small_number_between_the_lines_of_a_paragraph_is_taken_out_of_it() {
    use super::super::page_furniture::leave_out_detached_scripts;
    let set = |index: usize, top: f64, lines: Vec<(&str, f64, bool)>| {
        let bottom = top + 12.0 * lines.len() as f64;
        multiline_block(index, lines, Some((72.0, top, 400.0, bottom)))
    };
    let text = |line| (line, 10.0, false);
    let mut pages = vec![vec![
        set(0, 100.0, RUNNING_TEXT.map(text).to_vec()),
        set(
            1,
            220.0,
            vec![
                text("The square of the side n"),
                ("2", 6.0, false),
                text("grows faster than the side."),
            ],
        ),
        set(
            2,
            300.0,
            vec![
                ("A note is set small, and", 7.0, false),
                ("1994", 7.0, false),
                ("is as large as its words.", 7.0, false),
            ],
        ),
        set(
            3,
            380.0,
            vec![("1", 12.0, true), ("The Way Home", 24.0, true)],
        ),
        set(4, 460.0, vec![("30", 5.0, false), ("20", 5.0, false)]),
        set(5, 560.0, RUNNING_TEXT.map(text).to_vec()),
    ]];

    let taken = leave_out_detached_scripts(&mut pages);

    let script = LeftOutReason::DetachedScript;
    let lines: Vec<_> = taken
        .iter()
        .map(|line| (line.page, line.text.as_str(), line.reason))
        .collect();
    assert_eq!(lines, [(1, "2", script)]);
    let texts: Vec<_> = pages[0][1..5]
        .iter()
        .map(|block| (block.text.as_str(), block.left_out))
        .collect();
    assert_eq!(
        texts,
        [
            (
                "The square of the side n\ngrows faster than the side.",
                None
            ),
            (
                "A note is set small, and\n1994\nis as large as its words.",
                None
            ),
            ("1\nThe Way Home", None),
            ("30\n20", Some(script)),
        ]
    );
    assert!(pages[0].iter().all(StructuredBlockRecord::lines_in_step));
}

#[test]
fn turning_off_header_and_footer_removal_keeps_the_running_head() {
    let pdf = pdf_with_a_running_head_and_page_numbers(6);

    let removed = markdown_of_pdf(&pdf, Options::default());
    let kept = markdown_of_pdf(
        &pdf,
        Options {
            remove_headers_footers: false,
            ..Options::default()
        },
    );

    assert!(
        removed.contains("Line 3 of page 2 carries ordinary prose."),
        "{removed}"
    );
    assert!(!removed.contains("Stream Processing Notes"), "{removed}");
    assert_eq!(kept.matches("Stream Processing Notes").count(), 6, "{kept}");
}

#[test]
fn numeric_graph_labels_are_not_running_page_numbers() {
    let mut pages: Vec<_> = (1..=5)
        .map(|n| {
            let mut labels = multiline_block(
                0,
                vec![("1 3 5 1 3 5", 10., false)],
                Some((130., 60., 420., 72.)),
            );
            labels.semantic_role = Some(oximd_core::FIGURE_TEXT_ROLE.into());
            let body = multiline_block(
                1,
                vec![("Discussion of the network and its edges.", 10., false)],
                Some((80., 120., 500., 620.)),
            );
            let page = multiline_block(
                2,
                vec![(&n.to_string(), 10., false)],
                Some((300., 690., 310., 702.)),
            );
            vec![labels, body, page]
        })
        .collect();
    crate::pipeline::page_furniture::mark_standalone_page_number_blocks(&mut pages);
    let pages = crate::pipeline::page_furniture::remove_repeated_page_furniture(pages);
    for page in pages {
        assert_eq!(
            page[0].semantic_role.as_deref(),
            Some(oximd_core::FIGURE_TEXT_ROLE)
        );
        assert_eq!(page[2].semantic_role.as_deref(), Some("furniture"));
    }
}
