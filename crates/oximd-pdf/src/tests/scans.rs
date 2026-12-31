use super::*;

#[test]
fn a_scan_with_its_text_behind_the_picture_is_told_from_a_page_with_a_photo() {
    let behind = |image: &str, text: &str| {
        let content = format!("q {image} cm /Im1 Do Q BT /F1 10 Tf 72 700 Td {text} ET");
        signals_of_a_page_shown_turned(0, &content).text_behind_a_picture
    };
    let whole_page = "612 0 0 792 0 0";

    assert!(behind(whole_page, "3 Tr (Words of a scan) Tj"));
    assert!(!behind(whole_page, "0 Tr (Words of a scan) Tj"));
    assert!(!behind("300 0 0 400 0 0", "3 Tr (Words of a scan) Tj"));
    assert!(!behind(whole_page, ""));
}

#[test]
fn a_page_with_little_text_is_read_as_it_is_shown() {
    let image = "q 200 0 0 100 50 600 cm /Im1 Do Q";
    let placed = |rotate, content: &str| {
        let signals = signals_of_a_page_shown_turned(rotate, content);
        (signals.turn, signals.sheet, signals.images[0].bbox)
    };
    let as_stored = (
        0,
        Some((0.0, 0.0, 612.0, 792.0)),
        (50.0, 92.0, 250.0, 192.0),
    );

    assert_eq!(placed(0, image), as_stored);
    assert_eq!(
        placed(90, image),
        (
            90,
            Some((0.0, 0.0, 792.0, 612.0)),
            (600.0, 50.0, 700.0, 250.0)
        )
    );
    assert_eq!(
        placed(180, image),
        (
            180,
            Some((0.0, 0.0, 612.0, 792.0)),
            (362.0, 600.0, 562.0, 700.0)
        )
    );
    assert_eq!(
        placed(-90, image),
        (
            270,
            Some((0.0, 0.0, 792.0, 612.0)),
            (92.0, 362.0, 192.0, 562.0)
        )
    );
    let with_text = |text: &str| {
        placed(
            90,
            &format!("BT /F1 10 Tf 50 500 Td ({text}) Tj ET {image}"),
        )
    };
    assert_eq!(with_text("l."), placed(90, image));
    assert_eq!(
        with_text("These words run level on the sheet that the file holds."),
        as_stored
    );
}

#[test]
fn an_invisible_ocr_layer_is_not_code_whatever_its_font_widths() {
    let pages = extract_scan("BT 3 Tr /F3 12 Tf 40 700 Td (The scanned page) Tj ET");
    assert!(
        pages[0][0].lines[0]
            .spans
            .iter()
            .all(|span| !span.is_monospace),
        "{:?}",
        pages[0][0]
    );
}

#[test]
fn the_text_layer_of_a_scan_is_read() {
    assert_eq!(
        text_of(extract_scan(
            "BT /F1 12 Tf 3 Tr 40 700 Td (existing OCR text) Tj ET"
        )),
        "existing OCR text"
    );
}

fn signals_of(
    resources: impl FnOnce(&mut Document) -> lopdf::Dictionary,
    content: &[u8],
) -> crate::PageExtractSignals {
    let (doc, page) = single_page_document(resources, content);
    crate::extract::measure_page_signals(&doc, page, &Default::default()).unwrap()
}

#[test]
fn sampled_pages_spread_across_the_document() {
    assert_eq!(crate::extract::sample_page_indexes(120, 3), vec![0, 40, 80]);
    assert_eq!(crate::extract::sample_page_indexes(2, 3), vec![0, 1]);
    assert_eq!(crate::extract::sample_page_indexes(1, 3), vec![0]);
    assert!(crate::extract::sample_page_indexes(0, 3).is_empty());
}

fn page_signals(text_chars: usize, image_coverage: f64) -> crate::PageExtractSignals {
    crate::PageExtractSignals {
        inline_images: 0,
        image_coverage,
        text_chars,
        replacement_chars: 0,
        curve_count: 0,
    }
}

#[test]
fn one_cover_page_does_not_make_the_sample_scanned() {
    let cover_then_text = [
        page_signals(28, 0.9),
        page_signals(2400, 0.0),
        page_signals(3100, 0.0),
    ];
    assert!(!crate::sample_needs_ocr(&cover_then_text));
    let mostly_images = [
        page_signals(0, 1.0),
        page_signals(12, 0.9),
        page_signals(2400, 0.0),
    ];
    assert!(crate::sample_needs_ocr(&mostly_images));
    assert!(crate::sample_needs_ocr(&[page_signals(0, 1.0)]));
    assert!(crate::sample_needs_ocr(&[]));
}

#[test]
fn a_blank_page_does_not_need_ocr() {
    let signals = signals_of(|_| dictionary! {}, b"");
    assert!(!signals.likely_needs_ocr());
}

fn helvetica_resources(_: &mut Document) -> lopdf::Dictionary {
    dictionary! { "Font" => dictionary! { "F1" => helvetica() } }
}

fn outlined_glyphs(text: &str) -> Vec<u8> {
    let mut content = String::from(text);
    for glyph in 0..400 {
        let x = 20 + glyph % 40 * 14;
        let y = 100 + glyph / 40 * 60;
        content.push_str(&format!(
            "{x} {y} m {x} {y} {x} {y} {x} {y} c {x} {y} {x} {y} {x} {y} c \
             {x} {y} {x} {y} {x} {y} c {x} {y} {x} {y} {x} {y} c \
             {x} {y} {x} {y} {x} {y} c {x} {y} {x} {y} {x} {y} c \
             {x} {y} {x} {y} {x} {y} c {x} {y} {x} {y} {x} {y} c f "
        ));
    }
    content.into_bytes()
}

#[test]
fn a_page_of_text_drawn_as_outlines_needs_ocr() {
    let drawn = signals_of(
        helvetica_resources,
        &outlined_glyphs("BT /F1 10 Tf 40 760 Td (and .org) Tj ET "),
    );
    assert!(drawn.likely_needs_ocr());
    let written = signals_of(
        helvetica_resources,
        &outlined_glyphs(
            "BT /F1 10 Tf 40 760 Td (A chart page keeps enough real text to read without OCR.) Tj ET ",
        ),
    );
    assert!(!written.likely_needs_ocr());
}

#[test]
fn a_page_covered_by_an_image_without_text_needs_ocr() {
    let signals = signals_of(image_resources, b"q 612 0 0 792 0 0 cm /Im1 Do Q");
    assert!(signals.image_coverage > 0.99);
    assert!(signals.likely_needs_ocr());
}

#[test]
fn a_small_logo_beside_a_short_title_does_not_need_ocr() {
    let signals = signals_of(
        image_resources,
        b"q 60 0 0 60 72 700 cm /Im1 Do Q BT /F1 18 Tf 150 720 Td (Annual Report) Tj ET",
    );
    assert!(signals.image_coverage < 0.02);
    assert!(!signals.likely_needs_ocr());
}

#[test]
fn text_drawn_inside_a_form_counts_as_text_of_the_page() {
    let signals = signals_of(
        |doc| {
            let form = doc.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0, 0, 612, 792]),
                    "Resources" => dictionary! { "Font" => dictionary! { "F9" => helvetica() } },
                },
                b"BT /F9 11 Tf 72 700 Td (A full paragraph of real text drawn by a form XObject.) Tj ET"
                    .to_vec(),
            ));
            dictionary! { "XObject" => dictionary! { "Fm1" => form } }
        },
        b"/Fm1 Do",
    );
    assert!(signals.text_chars > 40);
    assert!(!signals.likely_needs_ocr());
}

#[test]
fn a_page_sized_inline_image_without_text_needs_ocr() {
    let signals = signals_of(
        |_| dictionary! {},
        b"q 612 0 0 792 0 0 cm BI /W 1 /H 1 /BPC 8 /CS /G ID \x80 EI Q",
    );
    assert_eq!(signals.inline_images, 1);
    assert!(signals.image_coverage > 0.99);
    assert!(signals.likely_needs_ocr());
}
