use super::*;

#[test]
fn wrapped_urls_use_the_annotation_as_evidence_not_replacement_text() {
    let annotation = |target: &str| {
        Object::Dictionary(dictionary! {
            "Subtype" => "Link",
            "A" => dictionary! {"S" => "URI", "URI" => Object::string_literal(target)},
        })
    };
    let rows = extract_stream_with_page_boxes(
        b"BT /F1 12 Tf 70 700 Td (Read https://docs.test/ref) Tj 0 -14 Td (erence. Details follow.) Tj ET
          BT /F1 12 Tf 70 650 Td (Try https://example.test/a) Tj 0 -14 Td (different result.) Tj ET",
        1,
        vec![("MediaBox", rect([0,0,612,792])), ("Annots", vec![
            annotation("https://docs.test/reference"),
            annotation("https://example.test/advertising"),
        ])],
        vec![],
    );
    let lines: Vec<_> = rows[0].iter().flat_map(|b| &b.lines).collect();
    assert_eq!(
        lines[0].text,
        "Read https://docs.test/reference. Details follow."
    );
    assert_eq!(lines[0].spans.len(), 2);
    assert_eq!(lines[1].text, "Try https://example.test/a");
    assert_eq!(lines[2].text, "different result.");
}

#[test]
fn wrapped_urls_keep_a_continuous_typewriter_run_in_prose() {
    let rows = extract_stream(
        b"BT /F1 12 Tf 70 710 Td (See the manual at ) Tj /F3 12 Tf (https:) Tj
          12 -14 Td (//example.org/manual/) Tj 0 -14 Td (ref.html) Tj /F1 12 Tf (. More.) Tj ET
          BT /F3 12 Tf 70 620 Td (curl https://host.test/) Tj 0 -14 Td (echo next) Tj ET
          BT /F1 12 Tf 70 570 Td (A complete URL: ) Tj /F3 12 Tf (https://example.org/) Tj
          /F1 12 Tf 0 -14 Td (Continue here.) Tj ET",
    );
    let lines: Vec<_> = rows[0]
        .iter()
        .flat_map(|b| &b.lines)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "See the manual at https://example.org/manual/ref.html. More.",
            "curl https://host.test/",
            "echo next",
            "A complete URL: https://example.org/",
            "Continue here.",
        ]
    );
    assert!(rows[0].iter().all(|b| b.lines_in_step()));
}

#[test]
fn spans_keep_their_place_their_style_and_their_spaces() {
    let pages =
        extract_stream(b"BT /F1 12 Tf 40 700 Td [(fi) 0 (delity) -500] TJ /F2 12 Tf (word) Tj ET");
    let block = &pages[0][0];
    assert_eq!(block.text, "fidelity word");
    let spans = &block.lines[0].spans;
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0].bbox, Some((40.0, 80.0, 52.0, 92.0)));
    assert_eq!(spans[1].bbox, Some((52.0, 80.0, 88.0, 92.0)));
    assert_eq!(spans[2].bbox, Some((94.0, 80.0, 118.0, 92.0)));
    assert!(spans[2].bold);
    assert_eq!(
        spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        block.text
    );
}

#[test]
fn a_heading_stands_apart_from_the_wrapped_prose_below_it() {
    let pages = extract_stream(
        b"BT /F2 18 Tf 40 700 Td (Overview) Tj /F1 12 Tf 0 -18 Td (First prose line) Tj 0 -14 Td (continues here.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].text, "Overview");
    assert_eq!(pages[0][1].text, "First prose line\ncontinues here.");
}

#[test]
fn blank_lines_part_paragraphs() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 14 TL 40 700 Td (First paragraph.) Tj T* ( ) Tj T* (Second paragraph.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].text, "First paragraph.");
    assert_eq!(pages[0][1].text, "Second paragraph.");
}

#[test]
fn a_bold_run_in_title_that_wraps_stays_in_its_paragraph() {
    let pages = extract_stream(
        b"BT /F2 12 Tf 40 700 Td (With a focus on construction the output of a) Tj ET \
          BT /F2 12 Tf 40 686 Td (programmer) Tj /F1 12 Tf ( can rise by a factor of ten in studies.) Tj ET \
          BT /F1 12 Tf 40 672 Td (Since then many more studies agree with it.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "With a focus on construction the output of a\n\
             programmer can rise by a factor of ten in studies.\n\
             Since then many more studies agree with it."
        ]
    );
}

#[test]
fn a_word_broken_at_a_hyphen_keeps_its_two_lines_in_one_paragraph() {
    let pages = extract_stream(
        b"BT /F2 12 Tf 40 700 Td (The authors set the claim of their study in) Tj ET \
          BT /F2 12 Tf 40 686 Td (bold type to give it a little more empha-) Tj ET \
          BT /F2 12 Tf 40 672 Td (sis.) Tj /F1 12 Tf ( Then the plain text goes on as before.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "The authors set the claim of their study in\n\
             bold type to give it a little more empha-\n\
             sis. Then the plain text goes on as before."
        ]
    );
}

#[test]
fn a_bold_label_above_a_lettered_list_item_stays_apart() {
    let pages = extract_stream(
        b"BT /F2 12 Tf 40 700 Td (Trash) Tj ET \
          BT /F2 12 Tf 40 686 Td (m. Waste Segregation.) Tj /F1 12 Tf ( The office sorts all of its waste every day.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Trash",
            "m. Waste Segregation. The office sorts all of its waste every day."
        ]
    );
}

#[test]
fn a_line_of_the_other_column_between_two_lines_does_not_join_them() {
    let pages = extract_stream(
        b"BT /F1 8.9664 Tf 64 469 Td (Pre-training language models on large-scale unlabeled) Tj ET \
          BT /F1 8.9664 Tf 64 459.04 Td (the pre-trained models on GLUE benchmark, we can learn) Tj ET \
          BT /F1 8.9664 Tf 64 449.08 Td (how beneficial it is to transfer the knowledge from the model) Tj ET \
          BT /F1 8.9664 Tf 64 439.12 Td (trained on the dataset possessing that specific trait. We de-) Tj ET \
          BT /F1 8.9664 Tf 64 429.16 Td (fine and discuss three different characteristics in the) Tj ET \
          BT /F1 9.9626 Tf 360 462.12 Td (have attributed this success to the pre-trained models) Tj ET \
          BT /F1 9.9626 Tf 360 452.16 Td (learned the semantic dependencies among the tokens) Tj ET \
          BT /F1 9.9626 Tf 360 442.2 Td (and being able to model the complex co-occurrence) Tj ET \
          BT /F1 9.9626 Tf 360 432.24 Td (statistics of the tokens. While these justifications) Tj ET \
          BT /F1 9.9626 Tf 360 422.28 Td (are reasonable, it is unclear whether there are other) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| block.lines.iter().map(|line| line.text.as_str()))
        .collect();
    for expected in [
        "the pre-trained models on GLUE benchmark, we can learn",
        "how beneficial it is to transfer the knowledge from the model",
        "trained on the dataset possessing that specific trait. We de-",
        "and being able to model the complex co-occurrence",
    ] {
        assert!(
            lines.contains(&expected),
            "{expected:?} not a line of {lines:#?}"
        );
    }
}

#[test]
fn a_first_line_indent_starts_a_new_paragraph() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (The first paragraph runs on) Tj 0 -12 Td (and ends here.) Tj \
          15 -12 Td (A second paragraph starts) Tj -15 -12 Td (on the next line.) Tj ET",
    );
    assert_eq!(
        block_texts(&pages),
        [
            "The first paragraph runs on\nand ends here.",
            "A second paragraph starts\non the next line."
        ]
    );
}

#[test]
fn indented_lines_of_dialogue_are_paragraphs_of_their_own() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 12 TL 72 700 Td (Then he put all of the verses back into his) Tj \
          T* (pocket and said nothing more.) Tj 15 -12 Td (\"Go on,\" I said.) Tj \
          T* (\"I am done,\" he said.) Tj T* (Then he made a gesture to take them) Tj \
          -15 -12 Td (out again, but he did not do it at all.) Tj ET",
    );
    assert_eq!(
        block_texts(&pages),
        [
            "Then he put all of the verses back into his\npocket and said nothing more.",
            "\"Go on,\" I said.",
            "\"I am done,\" he said.",
            "Then he made a gesture to take them\nout again, but he did not do it at all."
        ]
    );
}

#[test]
fn a_hanging_list_indent_stays_in_its_item() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (- An item that wraps) Tj 15 -12 Td (onto a second line) Tj \
          -15 -12 Td (- Another item) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
}

#[test]
fn a_label_longer_than_any_word_beside_it_does_not_cut_its_item() {
    for label in ["/F2 10 Tf (Throughput:)", "/F3 10 Tf (read_to_end)"] {
        let stream = format!(
            "BT /F1 10 Tf 72 700 Td (\\225) Tj 12 0 Td {label} Tj \
             /F1 10 Tf [-400 (is)-400 (the)-400 (count)-400 (of)-400 (calls)] TJ \
             0 -12 Td [(that)-400 (end)-400 (in)-400 (one)-400 (second)] TJ ET"
        );
        let pages = extract_stream(stream.as_bytes());
        assert_eq!(pages[0].len(), 1, "{:?}", block_texts(&pages));
    }
}

#[test]
fn a_line_that_opens_with_a_label_opens_a_block() {
    let pages = extract_stream(
        b"BT /F2 10 Tf 72 700 Td (Trash) Tj \
          0 -12 Td (m. Waste Segregation and Bins.) Tj /F1 10 Tf ( The office sorts it) Tj \
          0 -12 Td (by kind and keeps each kind apart.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2, "{:?}", block_texts(&pages));
    assert_eq!(pages[0][0].text, "Trash");
}

#[test]
fn a_line_that_is_mostly_label_or_code_stays_in_its_paragraph() {
    for (first, second) in [
        (
            "/F2 10 Tf (Service agreements:) Tj /F1 10 Tf ( After the sale)",
            "/F1 10 Tf (decide what to track)",
        ),
        (
            "/F1 10 Tf (The call returns a reference, so the type of ) Tj /F3 10 Tf (count)",
            "/F1 10 Tf (is ) Tj /F3 10 Tf (&mut usize)",
        ),
        (
            "/F1 10 Tf (The program keeps the rows it reads in a)",
            "/F3 10 Tf (bufio.Scanner) Tj /F1 10 Tf (:)",
        ),
        (
            "/F3 10 Tf (remove_user {id: number}) Tj /F1 10 Tf ( is called with the)",
            "/F3 10 Tf (id) Tj /F1 10 Tf ( of the row to remove)",
        ),
        (
            "/F3 10 Tf (spawn_blocking) Tj /F1 10 Tf (. This function takes a)",
            "/F1 10 Tf (closure, starts it running on a thread of its own)",
        ),
    ] {
        let stream = format!("BT 72 700 Td {first} Tj 0 -12 Td {second} Tj ET");
        let pages = extract_stream(stream.as_bytes());
        assert_eq!(pages[0].len(), 1, "{:?}", block_texts(&pages));
    }
}

#[test]
fn a_title_or_a_listing_stays_apart_from_the_text_beside_it() {
    for (first, second) in [
        (
            "/F2 10 Tf (Chapter Four) Tj /F1 10 Tf ( Queues)",
            "/F1 10 Tf (a queue holds the calls that wait for a free worker)",
        ),
        (
            "/F1 10 Tf (The reader goes over the rows of the file as in)",
            "/F3 10 Tf (for row in reader.rows\\(\\))",
        ),
        (
            "/F1 10 Tf (The worker ends the calls that wait too long)",
            "/F2 10 Tf (Retries:) Tj /F1 10 Tf ( a call)",
        ),
        (
            "/F1 10 Tf (He changed the source file and then he was)",
            "/F1 8 Tf (a note set in the margin)",
        ),
    ] {
        let stream = format!("BT 72 700 Td {first} Tj 0 -12 Td {second} Tj ET");
        let pages = extract_stream(stream.as_bytes());
        assert_eq!(pages[0].len(), 2, "{:?}", block_texts(&pages));
    }
}

#[test]
fn a_paragraph_that_opens_in_larger_type_goes_on_in_the_text_size() {
    let pages = extract_stream(
        b"BT /F1 14 Tf 72 700 Td (The book shows how a program is put together from) Tj \
          0 -17 Td (the first line to the last, and why some of them) Tj \
          /F1 10 Tf 0 -15 Td (break where others hold, with the code to try on your own.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1, "{:?}", block_texts(&pages));
}

#[test]
fn a_note_set_on_a_line_of_the_text_does_not_go_on_in_it() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (He changed the source file that day) Tj \
          0 -12 Td /F1 8 Tf (Never rush a fix.) Tj /F1 10 Tf ( and then he found that he was late) Tj \
          0 -12 Td /F1 8 Tf (a note in the margin) Tj ET",
    );
    assert_eq!(pages[0].len(), 2, "{:?}", block_texts(&pages));
}

#[test]
fn an_indented_paragraph_opens_after_one_that_quotes_code() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (The call returns a reference, so the type of the count is) Tj \
          0 -12 Td (then ) Tj /F3 10 Tf (&mut usize) Tj /F1 10 Tf (.) Tj \
          /F1 10 Tf 15 -12 Td (The next call finds the entry and leaves it as it is, so) Tj \
          -15 -12 Td (nothing changes in the map and the count goes on as before.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2, "{:?}", block_texts(&pages));
}

#[test]
fn a_wider_gap_after_a_finished_sentence_starts_a_paragraph() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (One line of prose) Tj 0 -12 Td (and another line) Tj \
          0 -12 Td (ends the paragraph.) Tj 0 -17 Td (The next one begins) Tj \
          0 -12 Td (after a little space) Tj 0 -12 Td (and goes on) Tj 0 -12 Td (to the end.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert!(pages[0][1].text.starts_with("The next one begins"));
}

#[test]
fn a_wider_gap_inside_a_sentence_keeps_the_paragraph() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (One line of prose) Tj 0 -12 Td (and another line) Tj \
          0 -12 Td (that keeps going) Tj 0 -17 Td (past a taller line) Tj \
          0 -12 Td (and goes on) Tj 0 -12 Td (to the end.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
}

#[test]
fn tagged_elements_split_blocks_and_carry_their_role_through_the_role_map() {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let page = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let stream = b"/Title <</MCID 0>> BDC BT /F1 10 Tf 72 700 Td (Getting started) Tj ET EMC \
        /P <</MCID 1>> BDC BT /F1 10 Tf 72 688 Td (Install the tool and run it once.) Tj ET EMC";
    let contents = doc.add_object(Stream::new(dictionary! {}, stream.to_vec()));
    doc.objects.insert(
        page,
        Object::Dictionary(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => rect([0, 0, 612, 792]),
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => contents,
        }),
    );
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)],
        }),
    );
    let title = doc
        .add_object(dictionary! { "Type" => "StructElem", "S" => "Title", "Pg" => page, "K" => 0 });
    let body =
        doc.add_object(dictionary! { "Type" => "StructElem", "S" => "P", "Pg" => page, "K" => 1 });
    let root = doc.add_object(dictionary! {
        "Type" => "StructTreeRoot",
        "K" => vec![Object::Reference(title), Object::Reference(body)],
        "RoleMap" => dictionary! { "Title" => "H1" },
    });
    let catalog = doc.add_object(dictionary! {
        "Type" => "Catalog", "Pages" => pages, "StructTreeRoot" => root,
        "MarkInfo" => dictionary! { "Marked" => true },
    });
    doc.trailer.set("Root", catalog);

    let blocks: Vec<_> = extract_saved(doc, 1)
        .into_iter()
        .flatten()
        .map(|block| (block.text, block.role))
        .collect();
    assert_eq!(
        blocks,
        vec![
            ("Getting started".to_string(), Some(BlockRole::Heading(1))),
            (
                "Install the tool and run it once.".to_string(),
                Some(BlockRole::Paragraph)
            ),
        ]
    );
}

#[test]
fn an_epigraph_ends_at_its_attribution() {
    let pages = extract_stream(
        b"BT /F12 15 Tf 84 700 Td (Patterns for communication are patterns for parallelism.) Tj ET\n\
          BT /F1 15 Tf 346 678 Td (\\227Whit Morriss) Tj ET\n\
          BT /F1 15 Tf 76 652 Td (If your attitude toward concurrency has changed over the) Tj ET\n\
          BT /F1 15 Tf 76 634 Td (course of your career, you are not alone.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Patterns for communication are patterns for parallelism.\n\u{2014}Whit Morriss",
            "If your attitude toward concurrency has changed over the\ncourse of your career, you are not alone.",
        ]
    );
}
