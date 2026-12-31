use super::*;

#[test]
fn a_raised_note_mark_stays_in_its_line() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (The rule is stated in the next) Tj 0 -14 Td (chapter of this book.) Tj /F1 7 Tf 5 Ts (4) Tj /F1 12 Tf 0 Ts ( It holds) Tj 0 -14 Td (for every case we meet.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1, "{:?}", pages[0]);
    let lines: Vec<&str> = pages[0][0].text.lines().collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[1].starts_with("chapter of this book.4"), "{lines:?}");
}

#[test]
fn a_lowered_index_stays_in_its_line() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (Each value x) Tj /F1 7 Tf -3 Ts (i) Tj /F1 12 Tf 0 Ts ( is read once,) Tj 0 -14 Td (then stored for later use.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1, "{:?}", pages[0]);
    let lines: Vec<&str> = pages[0][0].text.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("Each value xi"), "{lines:?}");
}

#[test]
fn two_exponents_on_one_line_each_stay_with_their_base() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (rate N) Tj /F1 7 Tf 5 Ts (-1/2) Tj /F1 12 Tf 0 Ts ( and M) Tj /F1 7 Tf 5 Ts (-1/2) Tj /F1 12 Tf 0 Ts ( hold) Tj 0 -14 Td (for every case we meet.) Tj ET",
    );
    let lines: Vec<String> = pages[0]
        .iter()
        .flat_map(|block| block.text.lines().map(str::to_owned).collect::<Vec<_>>())
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("rate N-1/2 and M-1/2"), "{lines:?}");
}

#[test]
fn an_exponent_far_from_the_start_of_its_line_stays_in_it() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (of) Tj ( simulations is at worst O) Tj (N) Tj /F1 7 Tf 5 Ts (-1/2) Tj /F1 12 Tf 0 Ts (, which holds) Tj 0 -14 Td (for every case we meet.) Tj ET",
    );
    let text = text_of(pages);
    assert!(text.contains("ON-1/2, which holds"), "{text}");
    assert!(!text.lines().any(|line| line.trim() == "-1/2"), "{text}");
}

#[test]
fn a_note_label_at_the_start_of_a_line_is_not_a_script_mark() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (Body text closes the page.) Tj ET BT /F1 7 Tf 40 680 Td (4) Tj /F1 10 Tf -4 Ts ( The note explains the claim.) Tj ET",
    );
    let text = text_of(pages);
    assert!(!text.contains("4The"), "{text}");
}

#[test]
fn a_letter_of_sideways_margin_text_is_not_a_script_mark() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (First item of the list.) Tj ET BT /F1 8 Tf 0 1 -1 0 179 706 Tm (A) Tj ET BT /F1 12 Tf 40 686 Td (Second item of the list.) Tj ET",
    );
    let text = text_of(pages);
    assert!(!text.contains("list.A"), "{text}");
}

#[test]
fn a_large_bullet_set_apart_from_its_item_stays_on_its_line() {
    let pages = extract_stream(
        b"BT /F1 24 Tf 72 700 Td (\x95) Tj /F1 10 Tf 40 0 Td (Does this plan leave room for everyone?) Tj 0 -14 Td (And who writes the parts that remain?) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert!(
        blocks
            .iter()
            .any(|block| block.starts_with("\u{2022}") && block.contains("Does this plan leave")),
        "{blocks:?}"
    );
}

#[test]
fn a_word_of_an_invisible_ocr_layer_set_large_stays_in_its_line() {
    let pages = extract_scan(
        "BT 3 Tr /F1 26 Tf 72 700 Td (Does) Tj /F1 10 Tf 110 0 Td (this plan leave room for everyone?) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert_eq!(blocks.len(), 1, "{blocks:?}");
}

#[test]
fn text_of_body_size_beside_tiny_figure_labels_keeps_its_place() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Body line one of the paragraph) Tj 0 -12 Td (body line two of the paragraph) Tj 0 -12 Td (body line three ends it here.) Tj ET \
          BT /F1 4.6 Tf 413 700 Td (LGB GIN) Tj 0 -7 Td (LGB GCN) Tj ET",
    );
    let blocks = block_texts(&pages);
    assert!(
        blocks[0].starts_with("Body line one of the paragraph"),
        "{blocks:?}"
    );
}

#[test]
fn an_icon_beside_a_note_is_not_glued_into_its_text() {
    let pages = extract_stream(
        b"BT /F1 10.5 Tf 120 377.1 Td (Users of RHEL and derivatives like) Tj ET BT /F1 24 Tf 66 364.28 Td (*) Tj ET BT /F1 10.5 Tf 120 361.32 Td (enable the EPEL repository) Tj ET",
    );
    let text = text_of(pages);
    assert!(
        text.lines()
            .any(|line| line == "enable the EPEL repository"),
        "{text}"
    );
}

#[test]
fn an_invisible_ocr_word_of_an_odd_size_keeps_its_place_in_the_text() {
    let pages = extract_scan(
        "BT 3 Tr /F1 3 Tf 100 500 Td (technical show but for) Tj ET BT 3 Tr /F1 8 Tf 110 500 Td (sake) Tj ET",
    );
    let blocks: Vec<_> = pages
        .into_iter()
        .flatten()
        .map(|block| (block.text, block.role))
        .collect();
    assert!(
        blocks
            .iter()
            .any(|(text, role)| text.contains("sake") && role.is_none()),
        "{blocks:?}"
    );
}

#[test]
fn text_after_a_small_raised_bullet_stays_on_its_line() {
    let pages = extract_stream(
        b"BT /F1 4.8 Tf 111 502 Td (\x95) Tj ET BT /F1 10 Tf 120 500 Td (Use) Tj ( spaces instead of tabs.) Tj ET BT /F1 10 Tf 102 486 Td (Then the next point.) Tj ET",
    );
    let text = text_of(pages);
    assert!(
        text.lines()
            .any(|line| line.starts_with('\u{2022}') && line.contains("Use spaces")),
        "{text}"
    );
}

#[test]
fn text_with_a_lowered_index_stays_beside_its_raised_bullet() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 111 502 Td (\x95) Tj ET BT /F1 10 Tf 120 500 Td (The set L) Tj /F1 7 Tf -1.5 Ts (1) Tj /F1 10 Tf 0 Ts ( holds the rest.) Tj ET",
    );
    assert_eq!(block_texts(&pages), ["\u{2022} The set L1 holds the rest."]);
}

#[test]
fn the_words_of_a_scan_stay_in_order_where_their_heights_differ() {
    let pages = extract_scan(
        "BT 3 Tr /F1 12 Tf 50 497 Td (The) Tj /F1 10 Tf 30 3 Td (dead) Tj /F1 8 Tf 35 -3.1 Td (came) Tj ET",
    );
    assert_eq!(block_texts(&pages).join(" "), "The dead came");
}

#[test]
fn the_words_of_a_scan_stay_in_order_where_each_stands_on_the_foot_of_its_box() {
    let line = |words: &str, height: f64| {
        let mut left = 60.0;
        let mut stream = String::new();
        for (at, word) in words.split(' ').enumerate() {
            let foot = match word {
                "\"" => 4.6,
                _ if word.contains(['g', 'p', 'y', 'q', ',']) => -3.0,
                _ => 0.0,
            };
            let y = height - 0.3 * at as f64 + foot;
            stream += &format!("BT 1 0 0 1 {left} {y} Tm ({word}) Tj ET ");
            left += 5.0 * word.len() as f64 + 6.0;
        }
        stream
    };
    let first = "Some grey \" horses stood by the gate of a";
    let second = "quiet farm, and nobody came to open it.";
    let stream = format!(
        "3 Tr /F1 10 Tf {}{}",
        line(first, 700.0),
        line(second, 688.0)
    );

    let pages = extract_scan(&stream);

    assert_eq!(block_texts(&pages), [format!("{first}\n{second}")]);
}

#[test]
fn a_note_set_on_a_slope_is_read_line_by_line() {
    let line = |words: &str, height: f64| {
        let mut along = 0.0;
        let mut stream = String::new();
        for word in words.split(' ') {
            let (x, y) = (60.0 + along, height - 0.1 * along);
            stream += &format!("BT 1 -0.1 0.1 1 {x} {y} Tm ({word}) Tj ET ");
            along += 5.0 * word.len() as f64 + 6.0;
        }
        stream
    };
    let first = "Hang the wet coat on the hook by the door";
    let second = "and leave your boots on the mat, please.";
    let stream = format!("/F1 10 Tf {}{}", line(first, 700.0), line(second, 688.0));

    let pages = extract_stream(stream.as_bytes());

    assert_eq!(block_texts(&pages), [format!("{first}\n{second}")]);
}

#[test]
fn a_note_with_small_capitals_in_its_first_line_keeps_its_number() {
    let pages = extract_stream(
        b"BT /F1 6 Tf 102 634 Td (1) Tj /F1 9 Tf ( ) Tj 11 -3 Td (The plan came from the S) Tj /F1 7 Tf (TRIPS) Tj /F1 9 Tf ( language of that year.) Tj ET",
    );
    let note = &block_texts(&pages)[0];
    assert!(
        note.starts_with('1') && note.contains("The plan came"),
        "{note}"
    );
}

#[test]
fn a_large_bullet_stays_on_the_line_of_an_item_with_a_raised_sign() {
    let pages = extract_stream(
        b"BT /F1 14 Tf 45 700 Td (\x95) Tj /F1 9 Tf 17 0 Td (Acme) Tj /F1 7 Tf 3.6 Ts (\xae) Tj /F1 9 Tf 0 Ts ( readers of any size) Tj ET \
          BT /F1 14 Tf 45 685 Td (\x95) Tj /F1 9 Tf 17 0 Td (Acme) Tj /F1 7 Tf 3.6 Ts (\xae) Tj /F1 9 Tf 0 Ts ( writers of any size) Tj ET",
    );
    assert_eq!(
        block_texts(&pages),
        [
            "\u{2022} Acme\u{ae} readers of any size",
            "\u{2022} Acme\u{ae} writers of any size"
        ]
    );
}

#[test]
fn a_note_beside_a_listing_stays_out_of_its_lines_though_the_code_is_set_smaller() {
    let pages = extract_stream(
        b"BT /F1 8 Tf 36 700 Td (The two sizes are read) Tj ET \
          BT /F3 7 Tf 144 700 Td (let width) Tj 42 0 Td (= first_of_pair\\(header, 0\\)) Tj ET \
          BT /F1 8 Tf 36 690 Td (from the first fields of) Tj ET \
          BT /F3 7 Tf 144 690 Td (let depth) Tj 42 0 Td (= second_of_pair\\(header, 1\\)) Tj ET \
          BT /F1 8 Tf 36 680 Td (the header, which every) Tj ET \
          BT /F3 7 Tf 144 680 Td (let total) Tj 42 0 Td (= width * depth) Tj ET \
          BT /F1 8 Tf 36 670 Td (picture file opens with.) Tj ET \
          BT /F3 7 Tf 144 670 Td (end) Tj ET \
          BT /F1 10 Tf 144 640 Td (The total is the room the picture takes in memory) Tj \
          0 -12 Td (once it is read, whatever it takes on the disk, and) Tj \
          0 -12 Td (a header that asks for more than there is is wrong.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "The two sizes are read\nfrom the first fields of\nthe header, which every\npicture file opens with.",
            "let width = first_of_pair(header, 0)\n\
             let depth = second_of_pair(header, 1)\n\
             let total = width * depth\n\
             end",
            "The total is the room the picture takes in memory\n\
             once it is read, whatever it takes on the disk, and\n\
             a header that asks for more than there is is wrong.",
        ]
    );
}

#[test]
fn a_note_in_the_margin_stays_out_of_the_body_lines_it_shares_a_baseline_with() {
    let pages = extract_stream(
        b"BT /F1 8 Tf 92 700 Td (For details on) Tj ET \
          BT /F1 10 Tf 178 700 Td (Construction is a large part of software work and) Tj ET \
          BT /F1 8 Tf 92 690 Td (how project size) Tj ET \
          BT /F1 10 Tf 178 688 Td (takes most of the time spent on a typical project.) Tj ET \
          BT /F1 8 Tf 92 680 Td (affects the time) Tj ET \
          BT /F1 10 Tf 178 676 Td (Anything that takes up that much project time is) Tj ET \
          BT /F1 8 Tf 92 670 Td (spent, see 27.5.) Tj ET \
          BT /F1 10 Tf 178 664 Td (bound to affect the success of the whole project.) Tj ET \
          BT /F1 10 Tf 178 652 Td (Construction is where the real work gets done.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "For details on\nhow project size\naffects the time\nspent, see 27.5.",
            "Construction is a large part of software work and\n\
             takes most of the time spent on a typical project.\n\
             Anything that takes up that much project time is\n\
             bound to affect the success of the whole project.\n\
             Construction is where the real work gets done.",
        ]
    );
}

#[test]
fn sideways_text_in_the_margin_is_page_furniture() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (The body text opens here and runs on across the line.) Tj ET \
          BT /F1 10 Tf 64 688 Td (It keeps going on the next line of the same column.) Tj ET \
          BT /F1 20 Tf 0 1 -1 0 32 232 Tm (arXiv:2109.03537v2  [cs.CL]  18 Feb 2022) Tj ET",
    );
    let stamp = pages[0]
        .iter()
        .find(|block| block.text.contains("arXiv"))
        .expect("stamp block");
    assert_eq!(stamp.role, Some(BlockRole::Furniture));
    let body = pages[0]
        .iter()
        .find(|block| block.text.contains("body text"))
        .expect("body block");
    assert_eq!(body.role, None);
}

fn turned_lines(matrix: &str, origins: [(i64, i64); 3]) -> Vec<String> {
    let lines = [
        "State law sets the helmet rule for riders",
        "Alabama asks for a helmet under sixteen",
        "Alaska leaves the choice to each rider",
    ];
    let stream: String = lines
        .iter()
        .zip(origins)
        .map(|(line, (x, y))| format!("BT /F1 10 Tf {matrix} {x} {y} Tm ({line}) Tj ET "))
        .collect();
    text_of(extract_stream(stream.as_bytes()))
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn a_page_turned_on_its_side_is_read_line_by_line() {
    let expected = [
        "State law sets the helmet rule for riders",
        "Alabama asks for a helmet under sixteen",
        "Alaska leaves the choice to each rider",
    ];
    let running_up = turned_lines("0 1 -1 0", [(100, 72), (112, 72), (124, 72)]);
    let running_down = turned_lines("0 -1 1 0", [(500, 700), (488, 700), (476, 700)]);
    assert_eq!(running_up, expected);
    assert_eq!(running_down, expected);
}

#[test]
fn a_page_set_entirely_sideways_keeps_its_text() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 0 1 -1 0 100 72 Tm (A landscape table caption runs up the page.) Tj ET \
          BT /F1 10 Tf 0 1 -1 0 120 72 Tm (Its first row of values follows right after it.) Tj ET",
    );
    assert!(
        pages[0]
            .iter()
            .all(|block| block.role != Some(BlockRole::Furniture)),
        "{:?}",
        pages[0]
    );
}

#[test]
fn a_raised_number_just_before_its_affiliation_is_part_of_the_line() {
    let pages = extract_stream(
        b"BT /F1 7 Tf 80 704 Td (2) Tj /F1 10 Tf 4 -4 Td (North Campus) Tj \
          /F1 7 Tf -4 -10 Td (3) Tj /F1 10 Tf 4 -4 Td (South Campus) Tj ET",
    );
    let text = text_of(pages);
    assert!(
        text.contains("2 North Campus") && text.contains("3 South Campus"),
        "{text}"
    );
}
