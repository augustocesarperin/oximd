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
    let contents = doc.add_object(Stream::new(dictionary! {}, stream.to_vec()));
    let page_dictionary = dictionary! {
        "Type" => "Page", "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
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
