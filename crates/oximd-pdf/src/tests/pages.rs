use super::*;

fn block_y_extent(block: &oximd_core::StructuredBlockRecord) -> (String, f64, f64) {
    let (_, top, _, bottom) = block.bbox.expect("a place");
    (block.text.clone(), top, bottom)
}

#[test]
fn a_malformed_operator_does_not_drop_the_rest_of_the_page() {
    let text = text_of(extract_stream(
        b"BT /F1 12 Tf 72 700 Td (Before the bad operator.) Tj (x) (y) (z) \" 0 -20 Td (After it.) Tj ET",
    ));
    assert!(text.contains("Before the bad operator."), "{text}");
    assert!(text.contains("After it."), "{text}");
}

#[test]
fn block_bboxes_are_screen_down_from_the_page_top() {
    let pages = extract_stream_with_page_boxes(
        b"BT /F1 12 Tf 40 500 Td (Top line.) Tj 0 -400 Td (Bottom line.) Tj ET",
        1,
        vec![("MediaBox", rect([0, 0, 420, 595]))],
        Vec::new(),
    );
    assert_eq!(
        pages[0].iter().map(block_y_extent).collect::<Vec<_>>(),
        vec![
            ("Top line.".to_string(), 83.0, 95.0),
            ("Bottom line.".to_string(), 483.0, 495.0),
        ]
    );
}

#[test]
fn crop_box_and_inherited_media_box_define_the_page_top() {
    let pages = extract_stream_with_page_boxes(
        b"BT /F1 10 Tf 50 700 Td (Cropped page.) Tj ET",
        1,
        vec![("CropBox", rect([0, 0, 612, 750]))],
        vec![("MediaBox", rect([0, 0, 612, 792]))],
    );
    assert_eq!(
        block_y_extent(&pages[0][0]),
        ("Cropped page.".to_string(), 40.0, 50.0)
    );
}

#[test]
fn inherited_media_box_defines_the_page_top() {
    let pages = extract_stream_with_page_boxes(
        b"BT /F1 10 Tf 50 700 Td (Inherited box.) Tj ET",
        1,
        Vec::new(),
        vec![("MediaBox", rect([0, 0, 612, 792]))],
    );
    assert_eq!(
        block_y_extent(&pages[0][0]),
        ("Inherited box.".to_string(), 82.0, 92.0)
    );
}

#[test]
fn plain_text_is_read() {
    assert_eq!(
        text_of(extract_stream(b"BT /F1 12 Tf 40 700 Td (baseline) Tj ET")),
        "baseline"
    );
}

#[test]
fn parallel_and_serial_extraction_preserve_all_pages() {
    let input = b"BT /F1 12 Tf 40 700 Td (parallel page) Tj ET";
    let serial_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let parallel_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    let serial = serial_pool.install(|| extract_stream_pages(input, 25));
    let parallel = parallel_pool.install(|| extract_stream_pages(input, 25));
    assert_eq!(serial.len(), 25);
    assert!(serial.iter().all(|page| page[0].text == "parallel page"));
    assert_eq!(serial, parallel);
}

#[test]
fn an_aes_encrypted_pdf_opens_only_with_its_password() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/dummy-encrypted.pdf"
    );
    let error = crate::probe_page_signals(path, None, 1).unwrap_err();
    assert!(matches!(error, Error::PasswordRequired), "{error}");
    let error = crate::extract_blocks(path, Some("wrong"), 1).unwrap_err();
    assert!(matches!(error, Error::WrongPassword), "{error}");
    let pages = crate::extract_blocks(path, Some("123456"), 1).unwrap();
    assert!(format!("{pages:?}").contains("Dummy PDF file"));
}

#[test]
fn open_errors_say_what_went_wrong() {
    let dir = std::env::temp_dir().join(format!("oximd-open-errors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let missing = dir.join("missing.pdf");
    assert!(matches!(
        crate::open_document(missing.to_str().unwrap(), None),
        Err(Error::NotFound(_))
    ));
    let not_pdf = dir.join("notes.pdf");
    std::fs::write(&not_pdf, b"PK a zip archive renamed to pdf").unwrap();
    assert!(matches!(
        crate::open_document(not_pdf.to_str().unwrap(), None),
        Err(Error::NotPdf)
    ));
    let mut doc = lopdf::Document::with_version("1.7");
    let pages = doc.add_object(lopdf::dictionary! { "Type" => "Pages", "Kids" => Vec::<lopdf::Object>::new(), "Count" => 0 });
    let catalog = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let pageless = dir.join("pageless.pdf");
    doc.save(&pageless).unwrap();
    assert!(matches!(
        crate::open_document(pageless.to_str().unwrap(), None),
        Err(Error::Damaged(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn text_parked_off_the_page_is_dropped() {
    let pages = extract_stream(
        b"BT /F1 20 Tf -500 740 Td (Left Half Of The Spread) Tj ET           BT /F1 20 Tf 160 740 Td (2. Section Title) Tj ET",
    );
    assert_eq!(text_of(pages), "2. Section Title");
}
