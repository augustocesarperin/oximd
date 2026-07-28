use std::fs::OpenOptions;
use std::sync::atomic::{AtomicUsize, Ordering};

use lopdf::{Document, Object, Stream, dictionary};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

fn extract_stream(stream: &[u8]) -> Vec<Vec<oximd_core::StructuredBlockInput>> {
    extract_stream_pages(stream, 1)
}

fn extract_stream_pages(stream: &[u8], count: usize) -> Vec<Vec<oximd_core::StructuredBlockInput>> {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let bold_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Bold",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let code_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier-Oblique",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(600); 256],
    });
    let contents = doc.add_object(Stream::new(dictionary! {}, stream.to_vec()));
    let page_dictionary = dictionary! {
        "Type" => "Page", "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! {
            "Font" => dictionary! { "F1" => font, "F2" => bold_font, "F3" => code_font }
        },
        "Contents" => contents,
    };
    let kids: Vec<Object> = (0..count)
        .map(|_| Object::Reference(doc.add_object(page_dictionary.clone())))
        .collect();
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => count as i64, "Kids" => kids,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let path = std::env::temp_dir().join(format!(
        "oximd-contract-audit-{}-{}.pdf",
        std::process::id(),
        NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed),
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    doc.save_to(&mut file).unwrap();
    drop(file);
    let result = crate::extract::extract_document_bundle(path.to_str().unwrap(), None, count);
    std::fs::remove_file(&path).unwrap();
    result.unwrap()
}

fn text_of(pages: Vec<Vec<oximd_core::StructuredBlockInput>>) -> String {
    pages
        .into_iter()
        .flatten()
        .map(|block| block.1)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn audit_snapshot_control_visible_text() {
    assert_eq!(
        text_of(extract_stream(b"BT /F1 12 Tf 40 700 Td (baseline) Tj ET")),
        "baseline"
    );
}

#[test]
fn ai_structure_preserves_span_geometry_style_and_spacing() {
    let pages =
        extract_stream(b"BT /F1 12 Tf 40 700 Td [(fi) 0 (delity) -500] TJ /F2 12 Tf (word) Tj ET");
    let block = oximd_core::StructuredBlockRecord::from_wire(&pages[0][0]);
    assert_eq!(block.text, "fidelity word");
    let spans = &block.lines[0].spans;
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0].bbox, Some((40.0, 700.0, 52.0, 712.0)));
    assert_eq!(spans[1].bbox, Some((52.0, 700.0, 88.0, 712.0)));
    assert_eq!(spans[2].bbox, Some((94.0, 700.0, 118.0, 712.0)));
    assert!(spans[2].bold);
    assert_eq!(
        spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        block.text
    );
}

#[test]
fn ai_structure_separates_heading_and_keeps_wrapped_prose() {
    let pages = extract_stream(
        b"BT /F2 18 Tf 40 700 Td (Overview) Tj /F1 12 Tf 0 -18 Td (First prose line) Tj 0 -14 Td (continues here.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].1, "Overview");
    assert_eq!(pages[0][1].1, "First prose line\ncontinues here.");
}

#[test]
fn ai_structure_blank_pdf_lines_separate_paragraphs() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 14 TL 40 700 Td (First paragraph.) Tj T* ( ) Tj T* (Second paragraph.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].1, "First paragraph.");
    assert_eq!(pages[0][1].1, "Second paragraph.");
}

#[test]
fn ai_structure_preserves_monospace_and_italic_font() {
    let pages = extract_stream(b"BT /F3 12 Tf 40 700 Td (let n = 42;) Tj ET");
    let block = oximd_core::StructuredBlockRecord::from_wire(&pages[0][0]);
    assert!(
        block.lines[0]
            .spans
            .iter()
            .all(|span| span.is_monospace && span.italic)
    );
}

#[test]
fn ai_structure_tables_preserve_surrounding_text_without_duplicates() {
    let pages = extract_stream(b"BT /F1 12 Tf 40 760 Td (Before table.) Tj 0 -30 Td (Item) Tj 140 0 Td (Value) Tj -140 -14 Td (Alpha) Tj 140 0 Td (10) Tj -140 -14 Td (Beta) Tj 140 0 Td (20) Tj -140 -30 Td (After table.) Tj ET");
    let tables = crate::detect_tables_on_page(&pages[0]);
    assert_eq!(tables.len(), 1);
    assert_eq!(
        tables[0].cells,
        vec![
            vec!["Item", "Value"],
            vec!["Alpha", "10"],
            vec!["Beta", "20"]
        ]
    );
    let output = crate::apply_tables_to_page(&pages[0], &tables);
    assert_eq!(output.len(), 3);
    assert_eq!(output[0].1, "Before table.");
    assert!(output[1].6.is_some());
    assert_eq!(output[2].1, "After table.");
    assert_eq!(
        output
            .iter()
            .map(|block| block.1.as_str())
            .collect::<String>()
            .matches("Alpha")
            .count(),
        1
    );
}

#[test]
fn ai_structure_indented_paragraphs_are_not_a_page_wide_table() {
    let pages = extract_stream(b"BT /F1 12 Tf 40 740 Td (Overview) Tj 20 -30 Td (One paragraph.) Tj -20 -30 Td (Details) Tj 20 -30 Td (Another paragraph.) Tj -20 -30 Td (Summary) Tj 20 -30 Td (Final paragraph.) Tj ET");
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn audit_snapshot_preserve_existing_ocr_text() {
    assert_eq!(
        text_of(extract_stream(
            b"BT /F1 12 Tf 3 Tr 40 700 Td (existing OCR text) Tj ET"
        )),
        "existing OCR text"
    );
}

#[test]
fn audit_snapshot_actualtext_utf16be() {
    let input = b"/Span << /ActualText <FEFF0043006F00720072006500630074> >> BDC BT /F1 12 Tf 40 700 Td (wrong) Tj ET EMC";
    assert_eq!(text_of(extract_stream(input)), "Correct");
}

#[test]
fn audit_snapshot_q_restores_font_size() {
    let input = b"BT /F1 12 Tf 40 700 Td (a) Tj q /F1 24 Tf (b) Tj Q (c) Tj ET";
    let pages = extract_stream(input);
    assert_eq!(pages[0][0].5.unwrap().2, 64.0);
}

#[test]
fn actualtext_survives_nested_content_and_preserves_text_advance() {
    let input = b"BT /F1 12 Tf 40 700 Td /Span << /ActualText (AB) >> BDC (a) Tj /Span BMC (b) Tj EMC EMC (c) Tj ET";
    let pages = extract_stream(input);
    assert_eq!(pages[0][0].5.unwrap().2, 58.0);
    assert_eq!(text_of(pages).replace(' ', ""), "ABc");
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
    assert!(serial.iter().all(|page| page[0].1 == "parallel page"));
    assert_eq!(serial, parallel);
}

#[test]
fn encrypted_pdf_reports_unsupported_scheme() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/pdf-regression/dummy-encrypted.pdf"
    );
    let error = crate::probe_page_signals(path, None, 1).unwrap_err();
    assert!(
        error.contains("encryption scheme that is not supported"),
        "{error}"
    );
    let error = crate::extract_document_bundle(path, Some("123456"), 1).unwrap_err();
    assert!(
        error.contains("encryption scheme that is not supported"),
        "{error}"
    );
}
