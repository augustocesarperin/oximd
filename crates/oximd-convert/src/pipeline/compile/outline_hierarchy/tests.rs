use super::*;

fn block(text: &str) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index: 0,
        text: text.to_string(),
        raw_lines: text.lines().map(str::to_string).collect(),
        line_sizes: vec![10.0; text.lines().count()],
        lines: Vec::new(),
        bbox: None,
        ..Default::default()
    }
}

fn paragraph() -> BlockSemantics {
    BlockSemantics::of_kind(BlockKind::Paragraph)
}

#[test]
fn a_bookmark_can_confirm_a_title_wrapped_across_blocks() {
    let mut first = block("3.2 Bounds for the");
    first.bbox = Some((20., 50., 175., 60.));
    let mut second = block("Next Iteration");
    second.bbox = Some((40., 62., 155., 72.));
    let mut pages = vec![vec![
        first.clone(),
        second.clone(),
        block("We now show why."),
    ]];
    let outline = [entry("3.2 Bounds for the Next Iteration", 2)];
    assert_eq!(join_labels_to_outline_titles(&mut pages, &outline), 1);
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].bbox, Some((20., 50., 175., 72.)));
    let mut semantics = vec![vec![paragraph(), paragraph()]];
    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("3.2 Bounds for the Next Iteration")
    );

    second.bbox = Some((220., 50., 335., 60.));
    assert_eq!(
        join_labels_to_outline_titles(&mut [vec![first.clone(), second.clone()]], &outline),
        0
    );
    second.bbox = Some((40., 62., 155., 72.));
    second.role = Some(BlockRole::Code);
    assert_eq!(
        join_labels_to_outline_titles(&mut [vec![first, second]], &outline),
        0
    );
}

#[test]
fn a_matching_bookmark_can_restore_missing_word_boundaries_only() {
    for (printed, bookmark, expected) in [
        (
            "1.2 Nameof the File",
            "1.2 Name of\u{a0}the File",
            "1.2 Name of the File",
        ),
        (
            "1.2 Name of the File",
            "1.2 Nameof the File",
            "1.2 Name of the File",
        ),
        ("2.2 Re-entry", "2.2 Re Entry", "2.2 Re-entry"),
        ("2.3 Use HTTP", "2.3 Use H T T P", "2.3 Use HTTP"),
    ] {
        let pages = vec![vec![block(printed)]];
        let mut kinds = vec![vec![paragraph()]];
        let n = apply_pdf_outline_heading_levels(&pages, &mut kinds, &[entry(bookmark, 2)]);
        assert_eq!(n, 1);
        assert_eq!(kinds[0][0].heading_text.as_deref(), Some(expected));
    }
}

#[test]
fn a_label_printed_beside_its_title_joins_it_when_the_bookmark_names_both() {
    let mut label = block("Topic 2");
    label.line_sizes = vec![9.0];
    let mut pages = vec![vec![
        block("The first topic ends here."),
        label,
        block("The Page That Lost Its Header"),
        block("One of the habits of a careful reader is checking each page."),
    ]];
    let outline = [entry("Topic 2. The Page That Lost Its Header", 2)];

    assert_eq!(join_labels_to_outline_titles(&mut pages, &outline), 1);

    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "The first topic ends here.",
            "Topic 2.\nThe Page That Lost Its Header",
            "One of the habits of a careful reader is checking each page.",
        ]
    );
    assert_eq!(pages[0][1].raw_lines.len(), 2);
    assert_eq!(pages[0][1].line_sizes, [9.0, 10.0]);
    let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert_eq!(
        semantics[0][1].heading_text.as_deref(),
        Some("Topic 2. The Page That Lost Its Header")
    );
}

#[test]
fn a_chapter_label_above_a_title_bookmarked_without_it_joins_the_title() {
    let mut pages = vec![vec![
        block("Chapter 2"),
        block("Pages, blocks and\nlines"),
        block("One of the first things a converter does is read the page."),
    ]];
    let outline = [entry("Pages, blocks and lines", 1)];

    assert_eq!(join_labels_to_outline_titles(&mut pages, &outline), 1);

    assert_eq!(pages[0][0].text, "Chapter 2:\nPages, blocks and\nlines");
    let mut semantics = vec![vec![paragraph(), paragraph()]];
    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert_eq!(
        semantics[0][0].heading_text.as_deref(),
        Some("Chapter 2: Pages, blocks and lines")
    );
}

#[test]
fn a_section_number_or_an_index_entry_above_a_bookmarked_title_is_no_chapter_label() {
    for (label, title) in [
        ("2.1", "Reading the page"),
        ("listed methods, 290", "C"),
        ("Index entries 12", "C"),
    ] {
        let blocks = || vec![vec![block(label), block(title)]];
        let mut pages = blocks();

        assert_eq!(
            join_labels_to_outline_titles(&mut pages, &[entry(title, 2)]),
            0
        );
        assert_eq!(pages, blocks());
    }
}

#[test]
fn a_line_above_a_title_that_is_not_its_label_stays_apart() {
    let blocks = || {
        vec![vec![
            block("Case Study"),
            block("Reading with Care"),
            block("Chapter 3"),
            block("Pages and Columns"),
        ]]
    };
    for title in ["Reading with Care", "Chapter 2: Pages and Columns"] {
        let mut pages = blocks();

        assert_eq!(
            join_labels_to_outline_titles(&mut pages, &[entry(title, 2)]),
            0
        );
        assert_eq!(pages, blocks());
    }
}

#[test]
fn bookmarks_set_the_level_but_the_page_keeps_its_wording() {
    let pages = vec![vec![
        block("Some body text."),
        block(
            "6.8 Reading a Nested Table:
rows() and cells()",
        ),
    ]];
    let mut semantics = vec![vec![paragraph(), paragraph()]];
    let outline = [PdfOutlineEntry {
        title: "6.8 Reading a Nested Table: rows() and ce lls()".to_string(),
        level: 2,
        page: Some(1),
    }];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    let heading = &semantics[0][1];
    assert_eq!(heading.kind, BlockKind::Heading);
    assert_eq!(heading.heading_level, Some(2));
    assert_eq!(
        heading.heading_text.as_deref(),
        Some("6.8 Reading a Nested Table: rows() and cells()")
    );
    assert_eq!(semantics[0][0].kind, BlockKind::Paragraph);
}

#[test]
fn a_list_item_that_repeats_a_bookmarked_title_is_not_the_heading() {
    let pages = vec![vec![
        block("\u{2022} Fork-join parallelism"),
        block("\u{2022} Channels"),
        block("Fork-Join Parallelism"),
    ]];
    let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
    let outline = [entry("Fork-Join Parallelism", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    let kinds: Vec<BlockKind> = semantics[0]
        .iter()
        .map(|semantics| semantics.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            BlockKind::Paragraph,
            BlockKind::Paragraph,
            BlockKind::Heading
        ]
    );
}

fn entry(title: &str, level: usize) -> PdfOutlineEntry {
    PdfOutlineEntry {
        title: title.to_string(),
        level,
        page: Some(1),
    }
}

#[test]
fn a_bookmark_names_the_heading_and_not_the_running_head_above_it() {
    let mut running_head = block("Case Study");
    running_head.role = Some(BlockRole::Furniture);
    let pages = vec![vec![
        running_head,
        block("The aim of a page layout."),
        block("Case Study"),
    ]];
    let mut furniture = paragraph();
    furniture.kind = BlockKind::Furniture;
    let mut semantics = vec![vec![furniture, paragraph(), paragraph()]];
    let outline = [entry("Case Study", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert!(semantics[0][0].kind == BlockKind::Furniture);
    assert!(semantics[0][2].kind == BlockKind::Heading);
    assert_eq!(semantics[0][2].heading_level, Some(2));
}

#[test]
fn a_bookmark_with_a_chapter_label_names_the_title_without_the_label() {
    let pages = vec![vec![
        block("What Is Layout and Structure?"),
        block("There is a lot of doubt about what layout means."),
    ]];
    let mut semantics = vec![vec![paragraph(), paragraph()]];
    let outline = [entry("Chapter 1 What Is Layout and Structure?", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert_eq!(semantics[0][0].heading_level, Some(2));
}

#[test]
fn a_bookmark_without_a_number_names_the_title_printed_with_one() {
    let pages = vec![vec![
        block("Chapter 3 Moving Things"),
        block("3.1 Moving Things"),
        block("There are two ways to move a thing."),
    ]];
    let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
    let outline = [entry("Moving Things", 1), entry("Moving Things", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        2
    );
    assert_eq!(semantics[0][0].heading_level, Some(1));
    assert_eq!(semantics[0][1].heading_level, Some(2));

    let mut running_head = block("935 Moving Things");
    running_head.role = Some(BlockRole::Furniture);
    let pages = vec![vec![running_head, block("A.4 Moving Things")]];
    let mut semantics = vec![vec![paragraph(), paragraph()]];
    apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline);
    assert!(semantics[0][0].kind == BlockKind::Paragraph);
    assert_eq!(semantics[0][1].heading_level, Some(1));
}

#[test]
fn a_bookmark_prefers_its_whole_title_to_the_title_without_a_label() {
    let pages = vec![vec![block("Changes"), block("Version 2 Changes")]];
    let mut semantics = vec![vec![paragraph(), paragraph()]];
    let outline = [entry("Version 2 Changes", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert!(semantics[0][0].kind == BlockKind::Paragraph);
    assert_eq!(semantics[0][1].heading_level, Some(2));
}

#[test]
fn a_bookmark_names_the_largest_block_that_carries_its_title() {
    let mut tab = block("Reading with Care");
    tab.line_sizes = vec![8.0];
    let mut title = block("Reading with Care");
    title.line_sizes = vec![26.0];
    let pages = vec![vec![tab, title, block("A page can be read in two ways.")]];
    let mut semantics = vec![vec![paragraph(), paragraph(), paragraph()]];
    let outline = [entry("Chapter 2 Reading with Care", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert!(semantics[0][0].kind == BlockKind::Paragraph);
    assert_eq!(semantics[0][1].heading_level, Some(2));
}

#[test]
fn a_bookmarked_heading_taken_for_a_running_head_is_still_the_heading() {
    let mut heading = block("Conclusion");
    heading.role = Some(BlockRole::Furniture);
    let pages = vec![vec![heading, block("A good layout leaves room to grow.")]];
    let mut furniture = paragraph();
    furniture.kind = BlockKind::Furniture;
    let mut semantics = vec![vec![furniture, paragraph()]];
    let outline = [entry("Conclusion", 2)];

    assert_eq!(
        apply_pdf_outline_heading_levels(&pages, &mut semantics, &outline),
        1
    );
    assert!(semantics[0][0].kind == BlockKind::Heading);
    assert_eq!(semantics[0][0].heading_level, Some(2));
}

#[test]
fn a_block_led_by_the_whole_bookmarked_title_is_split_before_one_led_by_part_of_it() {
    let mut pages = vec![vec![
        block("Changes\nThe first change is small."),
        block("Version 2 Changes\nThe second release changed more."),
    ]];
    let outline = [entry("Version 2 Changes", 1)];

    assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Changes\nThe first change is small.",
            "Version 2 Changes",
            "The second release changed more."
        ]
    );
}

#[test]
fn a_bookmarked_title_on_the_first_lines_of_a_block_becomes_its_own_block() {
    let mut pages = vec![vec![
        block("Some body text."),
        block(
            "Working with Widgets
Written by A. Author
The body goes on here.",
        ),
    ]];
    let outline = [entry("Chapter 2. Working with Widgets", 1)];

    assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Some body text.",
            "Working with Widgets",
            "Written by A. Author
The body goes on here."
        ]
    );
    assert_eq!(
        pages[0].iter().map(|block| block.index).collect::<Vec<_>>(),
        [0, 1, 2]
    );
}

#[test]
fn a_title_split_over_two_lines_is_kept_together() {
    let mut pages = vec![vec![block(
        "Moving Data Between
Two Stores
First sentence.",
    )]];
    let outline = [entry("12.4 Moving Data Between Two Stores", 2)];

    assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
    assert_eq!(
        pages[0][0].text,
        "Moving Data Between
Two Stores"
    );
    assert_eq!(pages[0][1].text, "First sentence.");
}

#[test]
fn a_title_with_letters_of_a_math_alphabet_matches_its_plain_bookmark() {
    let mut pages = vec![vec![block(
        "3. Graded modules over ℂ[z1, . . . , zm]
Let θ ∈ ℳ(ℰ, ℰ∗) be a multiplier for Hilbert spaces.",
    )]];
    let outline = [entry("3. Graded modules over C[z1, …, zm]", 1)];

    assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 1);
    assert_eq!(pages[0][0].text, "3. Graded modules over ℂ[z1, . . . , zm]");
}

#[test]
fn a_title_that_only_appears_inside_a_block_does_not_split_it() {
    let original = "We now turn to
Working with Widgets
in detail.";
    let mut pages = vec![vec![block(original)]];
    let outline = [entry("Working with Widgets", 1)];

    assert_eq!(split_blocks_at_outline_titles(&mut pages, &outline), 0);
    assert_eq!(pages[0].len(), 1);
    assert_eq!(pages[0][0].text, original);
}

#[test]
fn a_long_lead_before_a_colon_is_part_of_the_title() {
    assert_eq!(
        title_keys("Chapter 6: Testing"),
        ["chapter6testing", "testing"]
    );
    assert_eq!(
        title_keys("2: Fundamental Concepts"),
        ["2fundamentalconcepts", "fundamentalconcepts"]
    );
    assert_eq!(
        title_keys("Appendix A. Support Scripts"),
        ["appendixasupportscripts", "supportscripts"]
    );
    assert_eq!(
        title_keys("6.8 Reading a Nested Table: rows()"),
        ["68readinganestedtablerows", "readinganestedtablerows"]
    );
}
