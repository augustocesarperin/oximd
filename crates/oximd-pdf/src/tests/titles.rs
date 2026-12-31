use super::*;

#[test]
fn a_large_opening_letter_belongs_to_the_first_line_beside_it() {
    let pages = extract_stream(
        b"BT /F1 30 Tf 72 680 Td (T) Tj /F1 10 Tf 16 14 Td (HE PAGES of this guide have been the start) Tj 0 -14 Td (of the first course on documents since 1990.) Tj -16 -14 Td (The next line goes back to the margin.) Tj ET",
    );
    assert_eq!(
        block_texts(&pages),
        [
            "THE PAGES of this guide have been the start\nof the first course on documents since 1990.\nThe next line goes back to the margin."
        ]
    );
}

#[test]
fn a_large_opening_letter_that_rises_above_the_first_line_still_opens_it() {
    let pages = extract_stream(
        b"BT /F1 77 Tf 296 670 Td (I) Tj ET \
          BT /F1 10.5 Tf 339 702 Td (ndia suffers from rules) Tj 0 -16 Td (that keep getting in) Tj 0 -16 Td (the way of business.) Tj -32 -16 Td (The laws and rules have grown since then.) Tj ET",
    );
    let text = text_of(pages);
    assert!(text.starts_with("India suffers from rules"), "{text}");
    assert!(!text.contains("\nI\n"), "{text}");
}

#[test]
fn a_large_title_beside_a_column_of_text_is_a_block_of_its_own() {
    let pages = extract_stream(
        b"BT /F1 34 Tf 99 700 Td (Executive) Tj 0 -44 Td (Summary) Tj ET \
          BT /F1 10.5 Tf 307 702 Td (India suffers from rules) Tj 0 -16 Td (that keep getting in) Tj 0 -16 Td (the way of business.) Tj 0 -16 Td (The laws have grown since.) Tj 0 -16 Td (They add uncertainty.) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert_eq!(blocks[0], "Executive\nSummary");
    assert!(
        blocks[1].starts_with("India suffers from rules\nthat keep"),
        "{blocks:?}"
    );
}

#[test]
fn a_title_beside_the_text_may_set_its_number_a_little_larger() {
    let pages = extract_stream(
        b"BT /F1 36 Tf 99 700 Td (III.) Tj /F1 33 Tf 0 -42 Td (Growing) Tj 0 -42 Td (pains) Tj ET \
          BT /F1 10.5 Tf 307 703 Td (Every rule that we add) Tj 0 -16 Td (makes the next one harder) Tj 0 -16 Td (to explain to a newcomer.) Tj 0 -16 Td (Some of them could go) Tj 0 -16 Td (and nobody would notice.) Tj 0 -16 Td (The rest should stay) Tj 0 -16 Td (where it can be found.) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert_eq!(blocks[0], "III.\nGrowing\npains", "{blocks:?}");
    assert!(
        blocks[1].starts_with("Every rule that we add\nmakes the next"),
        "{blocks:?}"
    );
}

#[test]
fn a_large_number_in_the_margin_is_no_title_beside_the_text() {
    let pages = extract_stream(
        b"BT /F1 30 Tf 30 700 Td (3) Tj /F1 10 Tf 42 0 Td (Faults are simple to find when new trouble) Tj 0 -12 Td (appears after each small step is added.) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert!(blocks.iter().all(|block| block.trim() != "3"), "{blocks:?}");
}

#[test]
fn a_paragraph_beside_a_tiny_margin_number_keeps_its_place_whatever_the_page_holds() {
    let mut stream = b"BT /F1 1.3 Tf 20 20 Td ".to_vec();
    stream.extend(
        std::iter::repeat_n(&b"(tiny hidden print of the page) Tj 0 -1.5 Td "[..], 60).flatten(),
    );
    stream.extend_from_slice(b"ET BT /F1 4.3 Tf 134 700 Td (3) Tj /F1 10 Tf 44 0 Td (Faults are simple to find when new trouble) Tj 0 -12 Td (appears after each small step is added.) Tj ET");
    let pages = extract_stream(&stream);
    let blocks = block_texts(&pages);
    let errors = blocks
        .iter()
        .position(|block| block.contains("Faults are simple"))
        .expect("paragraph");
    assert!(
        blocks[errors].contains("appears after each small"),
        "{blocks:?}"
    );
}

#[test]
fn titles_beside_the_text_keep_their_own_lines_and_stay_apart_from_each_other() {
    let pages = extract_stream(
        b"BT /F1 24 Tf 60 700 Td (OUR IMPACT ON) Tj 0 -30 Td (THE GOALS) Tj ET \
          BT /F1 10 Tf 330 670 Td (Our work in Spain is committed to) Tj 0 -14 Td (an inclusive and global action that) Tj 0 -14 Td (leaves nobody behind at all times.) Tj 0 -14 Td (We fight the causes of hunger here.) Tj 0 -14 Td (We support the women who lead.) Tj 0 -14 Td (We promote work for everybody.) Tj 0 -14 Td (We keep a strict neutrality always.) Tj ET \
          BT /F1 24 Tf 60 572 Td (WHEREVER WE ACT) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert_eq!(blocks[0], "OUR IMPACT ON\nTHE GOALS");
    assert_eq!(blocks[blocks.len() - 1], "WHEREVER WE ACT");
}

#[test]
fn the_titles_of_two_columns_on_one_row_are_not_taken_for_one_title() {
    let pages = extract_stream(
        b"BT /F1 20 Tf 40 700 Td (WHEREVER WE ACT) Tj 290 0 Td (OUR GOALS) Tj /F1 9 Tf 150 0 Td (Page notes for the reader here) Tj ET \
          BT /F1 9 Tf 40 680 Td (We respect these principles in every country.) Tj 290 0 Td (Our work in Spain is committed to all.) Tj ET \
          BT /F1 9 Tf 40 668 Td (We keep a strict neutrality at all times.) Tj 290 0 Td (We fight the causes of hunger here.) Tj ET \
          BT /F1 9 Tf 40 656 Td (We check where every resource goes to.) Tj 290 0 Td (We support the women who lead it.) Tj ET \
          BT /F1 9 Tf 40 644 Td (We report what we do to everybody.) Tj 290 0 Td (We promote work for everybody else.) Tj ET \
          BT /F1 9 Tf 40 632 Td (We answer for it to the people we serve.) Tj 290 0 Td (We stand by them until they are safe.) Tj ET \
          BT /F1 9 Tf 40 620 Td (We learn from every year of our work.) Tj 290 0 Td (We leave when others can go on alone.) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert!(
        blocks
            .iter()
            .all(|block| !(block.contains("WHEREVER WE ACT") && block.contains("OUR GOALS"))),
        "{blocks:?}"
    );
}

#[test]
fn a_title_atop_its_own_column_of_text_stays_with_that_column() {
    let pages = extract_stream(
        b"BT /F1 20 Tf 40 700 Td (WHO WE ARE) Tj ET \
          BT /F1 9 Tf 40 680 Td (We are a humanitarian group that) Tj 0 -12 Td (fights the causes of hunger and) Tj 0 -12 Td (its effects in every country.) Tj 0 -12 Td (Our work does not follow any) Tj 0 -12 Td (political or religious line.) Tj ET \
          BT /F1 9 Tf 320 702 Td (Our work in Spain is committed to all) Tj 0 -12 Td (the people who need it the most and) Tj 0 -12 Td (leaves nobody behind at any time.) Tj 0 -12 Td (We fight the causes of hunger here) Tj 0 -12 Td (and support the women who lead it.) Tj 0 -12 Td (We promote work for everybody.) Tj ET",
    );
    let blocks = block_texts(&pages);
    let title = blocks
        .iter()
        .position(|block| block.starts_with("WHO WE ARE"))
        .expect("title");
    let text = blocks
        .iter()
        .position(|block| block.contains("We are a humanitarian group"))
        .expect("text");
    assert!(title < text, "{blocks:?}");
}

#[test]
fn a_large_opening_letter_in_one_column_leaves_the_other_column_alone() {
    let pages = extract_stream(
        b"BT /F1 45 Tf 72 652 Td (\x93W) Tj /F1 10 Tf 46 26 Td (E study how programs) Tj 0 -13 Td (read and write files) Tj 0 -13 Td (on every system call) Tj -46 -13 Td (made by a process that runs.) Tj 0 -13 Td (It also explains the buffers.) Tj ET \
          BT /F1 10 Tf 320 678 Td (The second column starts here) Tj 0 -13 Td (and talks about other things,) Tj 0 -13 Td (line after line, at the same) Tj 0 -13 Td (heights as the first column,) Tj 0 -13 Td (until the page comes to its end.) Tj ET",
    );
    assert_eq!(
        block_texts(&pages),
        [
            "\u{201c}WE study how programs\nread and write files\non every system call\nmade by a process that runs.\nIt also explains the buffers.",
            "The second column starts here\nand talks about other things,\nline after line, at the same\nheights as the first column,\nuntil the page comes to its end."
        ]
    );
}

#[test]
fn a_one_letter_word_set_large_keeps_the_space_after_it() {
    let pages = extract_stream(
        b"BT /F1 30 Tf 72 680 Td (A) Tj /F1 10 Tf 20 14 Td (plan by the two editors offers) Tj -4 -14 Td (a short and simple answer.) Tj -16 -14 Td (The editors want a team for each part.) Tj ET",
    );
    assert_eq!(
        block_texts(&pages),
        [
            "A plan by the two editors offers\na short and simple answer.\nThe editors want a team for each part."
        ]
    );
}

#[test]
fn a_large_appendix_letter_beside_a_two_line_title_is_not_an_opening_letter() {
    let pages = extract_stream(
        b"BT /F1 60 Tf 72 640 Td (B) Tj /F1 20 Tf 36 26 Td (Installing the Compiler) Tj 0 -26 Td (and Its Tools) Tj /F1 9 Tf -36 -60 Td (This appendix explains how to install the compiler on every system that it supports.) Tj ET",
    );
    let text = block_texts(&pages).join("\n");
    assert!(!text.contains("BInstalling"), "{text}");
}

#[test]
fn a_giant_chapter_number_behind_a_title_stays_out_of_its_lines() {
    let pages = extract_stream(
        b"BT /F2 36 Tf 112 516 Td (What Is Layout) Tj ET BT /F1 150 Tf 231 463 Td (1) Tj ET BT /F2 36 Tf 83 480 Td (and Struc) Tj (ture?) Tj ET",
    );
    let text = text_of(pages);
    assert!(text.contains("What Is Layout"), "{text}");
    assert!(text.contains("and Structure?"), "{text}");
}

#[test]
fn a_giant_glyph_drawn_behind_a_title_is_page_furniture() {
    let pages = extract_stream(
        b"BT /F2 36 Tf 112 516 Td (What Is Layout) Tj ET BT /F1 150 Tf 231 463 Td (1) Tj ET BT /F2 36 Tf 83 480 Td (and Struc) Tj (ture?) Tj ET",
    );
    let blocks: Vec<_> = pages
        .into_iter()
        .flatten()
        .map(|block| (block.text, block.role))
        .collect();
    assert!(
        blocks.contains(&("1".to_string(), Some(BlockRole::Furniture))),
        "{blocks:?}"
    );
}

#[test]
fn a_giant_chapter_number_beside_a_title_stays_out_of_its_lines() {
    let pages = extract_stream(
        b"BT /F2 18 Tf 358 668 Td (Lists and) Tj ET BT /F2 18 Tf 330 648 Td (Dictionaries) Tj ET BT /F1 160 Tf 139 606 Td (2) Tj ET",
    );
    let blocks: Vec<String> = pages
        .into_iter()
        .flatten()
        .map(|block| block.text)
        .collect();
    assert!(
        blocks.iter().any(|text| text.contains("Dictionaries")),
        "{blocks:?}"
    );
    assert!(
        blocks
            .iter()
            .all(|text| !(text.contains('2') && text.contains("Dictionaries"))),
        "{blocks:?}"
    );
}

#[test]
fn a_big_chapter_numeral_beside_its_label_reads_with_the_label() {
    let pages = extract_stream(
        b"BT /F1 16 Tf 67.2 659.9 Td (Chapter) Tj ET BT /F1 72 Tf 158 653.6 Td (1) Tj ET BT /F2 36 Tf 158 593.2 Td (Computer Networks) Tj ET BT /F1 10 Tf 63 472.6 Td (Today the converter reads every page that a document draws.) Tj ET",
    );
    let text = text_of(pages);
    assert!(text.lines().any(|line| line == "Chapter 1"), "{text}");
}

#[test]
fn a_heading_in_small_capitals_is_not_merged_into_the_paragraph_below() {
    let pages = extract_stream(
        b"BT /F1 14 Tf 72 740 Td (3. R) Tj /F1 11 Tf (ESULTS AND ) Tj /F1 14 Tf (F) Tj /F1 11 Tf (INDINGS) Tj ET \
          BT /F1 11 Tf 72 716 Td (Partners were asked to describe what changed.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "3. RESULTS AND FINDINGS",
            "Partners were asked to describe what changed.",
        ]
    );
}
