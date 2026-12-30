use std::fs::OpenOptions;
use std::sync::atomic::{AtomicUsize, Ordering};

use lopdf::{Document, Object, Stream, dictionary};
use oximd_core::{BlockRole, Error};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn extract_stream(stream: &[u8]) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
    extract_stream_pages(stream, 1)
}

fn extract_scan(text_layer: &str) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
    let picture = "q 612 0 0 792 0 0 cm BI /W 2 /H 1 /BPC 8 /CS /G ID ab EI Q";
    extract_stream(format!("{picture} {text_layer}").as_bytes())
}

fn extract_stream_pages(
    stream: &[u8],
    count: usize,
) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
    extract_stream_with_page_boxes(
        stream,
        count,
        vec![("MediaBox", rect([0, 0, 612, 792]))],
        Vec::new(),
    )
}

pub(super) fn extract_stream_with_page_boxes(
    stream: &[u8],
    count: usize,
    page_boxes: Vec<(&str, Vec<Object>)>,
    inherited_boxes: Vec<(&str, Vec<Object>)>,
) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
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
    let bold_code_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier-Bold",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(600); 256],
    });
    let italic_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Oblique",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let no_widths_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let no_widths_times_bold = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-Bold",
        "Encoding" => "WinAnsiEncoding",
    });
    let math_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ABCDEF+CMMI10",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let cjk_descriptor = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "ABCDEE+SimSun", "Flags" => 32,
        "AvgWidth" => 500, "MaxWidth" => 1008,
    });
    let cjk_text_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "ABCDEE+SimSun",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 32, "LastChar" => 126,
        "Widths" => vec![Object::Integer(500); 95], "FontDescriptor" => cjk_descriptor,
    });
    let hebrew_map = doc.add_object(Stream::new(
        dictionary! {},
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
          1 begincodespacerange <00> <FF> endcodespacerange \
          5 beginbfchar <61> <05E9> <62> <05DC> <63> <05D5> <64> <05DD> <65> <0640> endbfchar \
          endcmap end end"
            .to_vec(),
    ));
    let hebrew_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256], "ToUnicode" => hebrew_map,
    });
    let wingdings_map = doc.add_object(Stream::new(
        dictionary! {},
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
          1 begincodespacerange <00> <FF> endcodespacerange \
          1 beginbfchar <75> <F075> endbfchar endcmap end end"
            .to_vec(),
    ));
    let wingdings_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "HCJAJJ+Wingdings2",
        "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(800); 256], "ToUnicode" => wingdings_map,
    });
    let symbol_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "SymbolMT",
        "FirstChar" => 0, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let bullet_map = doc.add_object(Stream::new(
        dictionary! {},
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
          1 begincodespacerange <00> <FF> endcodespacerange \
          2 beginbfchar <1E> <25CF> <1F> <25CF> endbfchar endcmap end end"
            .to_vec(),
    ));
    let bullet_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "HCJAJJ+ZapfDingbatsStd",
        "FirstChar" => 30, "LastChar" => 31, "Widths" => vec![791.into(), 278.into()],
        "ToUnicode" => bullet_map,
    });
    let callout = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type3",
        "FontDescriptor" => dictionary! { "FontName" => "ABCDEF+NSAnnotations500-Mono" },
        "FirstChar" => 49, "LastChar" => 49, "Widths" => vec![Object::Integer(500)],
    });
    let contents = doc.add_object(Stream::new(dictionary! {}, stream.to_vec()));
    let mut page_dictionary = dictionary! {
        "Type" => "Page", "Parent" => pages,
        "Resources" => dictionary! {
            "Font" => dictionary! {
                "F1" => font, "F2" => bold_font, "F3" => code_font,
                "F4" => no_widths_font, "F5" => no_widths_times_bold,
                "F6" => bold_code_font, "F7" => math_font, "F8" => hebrew_font,
                "F9" => cjk_text_font, "F10" => wingdings_font, "F11" => symbol_font,
                "F12" => italic_font, "F13" => callout, "F14" => bullet_font,
            }
        },
        "Contents" => contents,
    };
    for (key, rect) in page_boxes {
        page_dictionary.set(key, rect);
    }
    let kids: Vec<Object> = (0..count)
        .map(|_| Object::Reference(doc.add_object(page_dictionary.clone())))
        .collect();
    let mut pages_dictionary = dictionary! {
        "Type" => "Pages", "Count" => count as i64, "Kids" => kids,
    };
    for (key, rect) in inherited_boxes {
        pages_dictionary.set(key, rect);
    }
    doc.objects
        .insert(pages, Object::Dictionary(pages_dictionary));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    extract_saved(doc, count)
}

fn extract_saved(doc: Document, count: usize) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
    with_saved(doc, |path| {
        crate::extract::extract_document_bundle(path, None, count).unwrap()
    })
}

/// Any value of a PDF may be an object of its own (ISO 32000-1, 7.3.10): each document is read as it
/// is and with every value apart, and must read the same.
pub(super) fn with_saved<T: PartialEq + std::fmt::Debug>(
    doc: Document,
    read: impl Fn(&str) -> T,
) -> T {
    let result = read_saved(doc.clone(), &read);
    assert_eq!(read_saved(with_every_value_apart(doc), &read), result);
    result
}

fn with_every_value_apart(mut doc: Document) -> Document {
    let ids: Vec<_> = doc.objects.keys().copied().collect();
    for id in ids {
        let mut object = doc.objects.remove(&id).unwrap();
        move_values_apart(&mut doc, &mut object);
        doc.objects.insert(id, object);
    }
    doc
}

fn move_values_apart(doc: &mut Document, object: &mut Object) {
    let values: Vec<&mut Object> = match object {
        Object::Array(items) => items.iter_mut().collect(),
        Object::Dictionary(dict) | Object::Stream(Stream { dict, .. }) => dict
            .iter_mut()
            .filter(|(key, _)| key.as_slice() != b"Type")
            .map(|(_, value)| value)
            .collect(),
        _ => return,
    };
    for value in values {
        if !matches!(value, Object::Reference(_)) {
            move_values_apart(doc, value);
            *value = doc
                .add_object(std::mem::replace(value, Object::Null))
                .into();
        }
    }
}

fn read_saved<T>(mut doc: Document, read: impl Fn(&str) -> T) -> T {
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
    let result = read(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    result
}

#[test]
fn an_image_is_recorded_where_it_is_painted() {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        vec![0, 255, 255, 0],
    ));
    let contents = doc.add_object(Stream::new(
        dictionary! {},
        b"q 200 0 0 100 50 600 cm /Im1 Do Q".to_vec(),
    ));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "MediaBox" => rect([0, 0, 612, 792]),
        "Resources" => dictionary! { "XObject" => dictionary! { "Im1" => image } },
        "Contents" => contents,
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)],
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let document = with_saved(doc, |path| {
        crate::extract::extract_document(path, None, 1).unwrap()
    });
    assert_eq!(
        document.pages[0].signals.images,
        [oximd_core::PlacedImage {
            object: image,
            bbox: (50.0, 92.0, 250.0, 192.0),
            upright: true,
        }]
    );
}

fn signals_of_a_page_shown_turned(rotate: i64, content: &str) -> oximd_core::PageSignals {
    let (mut doc, page) = single_page_document(image_resources, content.as_bytes());
    doc.get_dictionary_mut(page).unwrap().set("Rotate", rotate);
    let mut document = with_saved(doc, |path| {
        crate::extract::extract_document(path, None, 1).unwrap()
    });
    document.pages.remove(0).signals
}

#[test]
fn an_image_painted_mirrored_or_on_its_side_is_not_upright() {
    let is_upright = |matrix: &str| {
        signals_of_a_page_shown_turned(0, &format!("q {matrix} cm /Im1 Do Q")).images[0].upright
    };

    assert!(is_upright("200 0 0 100 50 600"));
    assert!(is_upright("200 4 -2 100 50 600"));
    assert!(!is_upright("200 0 0 -100 50 700"));
    assert!(!is_upright("-200 0 0 100 250 600"));
    assert!(!is_upright("0 200 -100 0 150 600"));
}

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

fn text_of(pages: Vec<Vec<oximd_core::StructuredBlockRecord>>) -> String {
    pages
        .into_iter()
        .flatten()
        .map(|block| block.text)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn rect(values: [i64; 4]) -> Vec<Object> {
    values.into_iter().map(Object::Integer).collect()
}

fn block_y_extent(block: &oximd_core::StructuredBlockRecord) -> (String, f64, f64) {
    let (_, top, _, bottom) = block.bbox.expect("native blocks carry a bbox");
    (block.text.clone(), top, bottom)
}

#[test]
fn symbol_and_wingdings_codes_read_as_the_characters_they_draw() {
    let text = text_of(extract_stream(
        b"BT /F10 12 Tf 72 700 Td (u) Tj ET BT /F11 12 Tf 72 660 Td (a \\267 b) Tj ET",
    ));
    assert!(text.contains('\u{2776}'), "{text}");
    assert!(text.contains("\u{3B1} \u{2022} \u{3B2}"), "{text}");
}

#[test]
fn listing_callouts_are_not_source_digits() {
    let text = text_of(extract_stream(
        b"BT /F13 10 Tf 52 700 Td (1) Tj ET BT /F3 10 Tf 62 700 Td ( count += 1;) Tj ET \
          BT /F3 10 Tf 62 680 Td (1 => false,) Tj ET \
          BT /F3 10 Tf 62 662 Td (return count;) Tj /F13 10 Tf (1) Tj ET \
          BT /F13 10 Tf 52 640 Td (1) Tj ET BT /F1 10 Tf 62 640 Td ( Explanation) Tj ET",
    ));
    assert!(
        text.contains("count += 1;") && text.contains("1 => false,"),
        "{text}"
    );
    assert_eq!(text.matches('❶').count(), 1, "{text}");
    assert!(text.contains("return count;"), "{text}");
    assert!(text.find('❶') > text.find("false"), "{text}");
}

#[test]
fn a_private_code_given_as_actual_text_for_a_symbol_font_reads_as_the_symbol() {
    let text = text_of(extract_stream(
        b"BT /F10 12 Tf 72 700 Td /Span <</ActualText <FEFFF075>>> BDC (u) Tj EMC ET \
          BT /F1 12 Tf 72 680 Td /Span <</ActualText <FEFFF075>>> BDC (u) Tj EMC ET",
    ));
    assert!(text.contains('\u{2776}'), "{text}");
    assert!(text.contains('\u{F075}'), "{text}");
}

#[test]
fn an_accent_drawn_under_or_over_the_next_letter_is_one_letter_with_it() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(A programa\xb8)500(c)8(\x98)500(ao em C)]TJ ET",
    ));
    assert_eq!(text, "A programa\u{e7}\u{e3}o em C");
}

#[test]
fn an_accent_placed_on_its_own_joins_the_first_letter_of_the_text_after_it() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(uma vari)]TJ 41.2 0.2 Td [(\xb4)]TJ -1.2 -0.2 Td [(avel em SEQ)]TJ 56.2 2 Td [(\xa8)]TJ -1.2 -2 Td [(U)]TJ 6.2 2 Td [(\x88)]TJ -1.2 -2 Td [(ENCIA)]TJ ET",
    ));
    assert_eq!(text, "uma vari\u{e1}vel em SEQ\u{dc}\u{ca}NCIA");
}

#[test]
fn an_accent_drawn_back_over_the_letter_before_it_is_one_letter_with_it() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(uma relac)417(\xb8)]TJ 46.2 0.2 Td [(\x98)]TJ -1.2 -0.2 Td [(ao das fac)417(\xb8as)]TJ ET",
    ));
    assert_eq!(text, "uma rela\u{e7}\u{e3}o das fa\u{e7}as");
}

#[test]
fn an_accent_over_a_letter_without_a_composed_form_keeps_its_mark() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(the value \x88)500(q of the sum)]TJ ET",
    ));
    assert_eq!(text, "the value q\u{302} of the sum");
}

#[test]
fn a_math_hat_stays_with_the_variable_and_not_its_comma() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td (\x88) Tj -0.7 0 Td /F7 10 Tf (p,) Tj 12 0 Td /F1 10 Tf (\x88) Tj -0.7 0 Td /F7 10 Tf (q) Tj ET",
    ));
    assert!(text.contains("p\u{302},"), "{text}");
    assert!(text.ends_with("q\u{302}"), "{text}");
}

#[test]
fn only_a_baseline_stroke_filling_the_gap_is_an_underscore() {
    for (stroke, expected) in [
        ("92.5 700.3 m 96 700.3 l S", "read_next"),
        ("92.5 703 m 96 703 l S", "read next"),
        ("72 699 m 116 699 l S", "read next"),
        ("", "read next"),
    ] {
        let stream = format!(
            "BT /F1 10 Tf 72 700 Td (read) Tj ET {stroke} BT /F1 10 Tf 96 700 Td (next) Tj ET"
        );
        assert_eq!(text_of(extract_stream(stream.as_bytes())), expected);
    }
}

#[test]
fn a_zero_and_slash_occupying_one_cell_compose_an_empty_set() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(S = ) (/) 417 (0) ( and 10/0 or 0/2)] TJ ET",
    ));
    assert_eq!(text, "S = ∅ and 10/0 or 0/2");
}

#[test]
fn a_tex_stroke_in_the_space_slot_is_not_a_word_break() {
    let mut widths = vec![Object::Integer(500); 95];
    widths[0] = Object::Integer(278);
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => dictionary! {
                        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ABCDEF+CMR10",
                        "FirstChar" => 32, "LastChar" => 126, "Widths" => widths,
                        "Encoding" => dictionary! {
                            "BaseEncoding" => "WinAnsiEncoding",
                            "Differences" => vec![Object::Integer(32), Object::Name(b"suppress".to_vec())],
                        },
                    },
                },
            }
        },
        b"BT /F1 10 Tf 72 700 Td [( )338(Luk)-330(ma)( )278(l)4(y)-330(Ll)]TJ ET",
    );
    assert_eq!(text_of(pages), "Łuk mały Ll");
}

#[test]
fn a_slash_or_a_bar_drawn_over_a_sign_reads_as_one_sign_with_it() {
    let mut widths = vec![Object::Integer(500); 30];
    widths[54 - 33] = Object::Integer(0);
    widths[55 - 33] = Object::Integer(0);
    widths[56 - 33] = Object::Integer(200);
    let names = [
        (33, "arrowright"),
        (50, "element"),
        (54, "negationslash"),
        (55, "mapstochar"),
        (56, "arrowhookleft"),
    ];
    let differences: Vec<Object> = names
        .into_iter()
        .flat_map(|(code, name)| [Object::Integer(code), Object::Name(name.into())])
        .collect();
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => helvetica(),
                    "F4" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type1",
                        "BaseFont" => "ABCDEF+Signs",
                        "FirstChar" => 33,
                        "LastChar" => 62,
                        "Widths" => widths,
                        "Encoding" => dictionary! { "Differences" => differences },
                    },
                },
            }
        },
        b"BT /F1 10 Tf 72 700 Td (when a ) Tj /F4 10 Tf (6) Tj /F1 10 Tf (= b, x ) Tj \
          /F4 10 Tf (62) Tj /F1 10 Tf ( S and f: x ) Tj /F4 10 Tf (7!) Tj /F1 10 Tf ( y or x ) Tj \
          /F4 10 Tf (8!) Tj /F1 10 Tf ( y) Tj ET",
    );
    assert_eq!(
        text_of(pages),
        "when a \u{2260} b, x \u{2209} S and f: x \u{21A6} y or x \u{21AA} y"
    );
}

#[test]
fn a_tilde_or_a_backquote_before_a_word_stays_a_character_of_its_own() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 72 700 Td [(cd ~)20(user and type `)20(a)20(` here)]TJ ET",
    ));
    assert_eq!(text, "cd ~user and type `a` here");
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
fn audit_snapshot_control_visible_text() {
    assert_eq!(
        text_of(extract_stream(b"BT /F1 12 Tf 40 700 Td (baseline) Tj ET")),
        "baseline"
    );
}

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
fn ai_structure_preserves_span_geometry_style_and_spacing() {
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
fn ai_structure_separates_heading_and_keeps_wrapped_prose() {
    let pages = extract_stream(
        b"BT /F2 18 Tf 40 700 Td (Overview) Tj /F1 12 Tf 0 -18 Td (First prose line) Tj 0 -14 Td (continues here.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].text, "Overview");
    assert_eq!(pages[0][1].text, "First prose line\ncontinues here.");
}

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
fn a_big_chapter_numeral_beside_its_label_reads_with_the_label() {
    let pages = extract_stream(
        b"BT /F1 16 Tf 67.2 659.9 Td (Chapter) Tj ET BT /F1 72 Tf 158 653.6 Td (1) Tj ET BT /F2 36 Tf 158 593.2 Td (Computer Networks) Tj ET BT /F1 10 Tf 63 472.6 Td (Today the converter reads every page that a document draws.) Tj ET",
    );
    let text = text_of(pages);
    assert!(text.lines().any(|line| line == "Chapter 1"), "{text}");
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
fn a_gap_before_a_dash_is_a_space_and_a_hyphen_has_none() {
    for (drawn, text) in [
        ("/F3 10 Tf (ls) Tj 18 0 Td (-l) Tj", "ls -l"),
        (
            "/F3 10 Tf (id\\(\\)) Tj 30 0 Td (->) Tj 18 0 Td (T) Tj",
            "id() -> T",
        ),
        ("/F1 10 Tf (self) Tj 20.5 0 Td (-made) Tj", "self-made"),
        ("/F1 10 Tf (self-) Tj 25.5 0 Td (made) Tj", "self-made"),
    ] {
        let stream = format!("BT 40 700 Td {drawn} ET");
        assert_eq!(block_texts(&extract_stream(stream.as_bytes())), [text]);
    }
}

#[test]
fn a_bullet_printed_twice_or_with_its_blank_is_one_bullet() {
    for (drawn, bullet) in [
        ("/F1 10 Tf -2 Tc (\\225\\225) Tj 0 Tc", "\u{2022}"),
        ("/F1 10 Tf (\\225) Tj 3 0 Td (\\225) Tj", "\u{2022}"),
        ("/F14 10 Tf (\\036\\037) Tj", "\u{25cf}"),
        (
            "/F14 10 Tf 7.91 0 Td (\\037) Tj -7.91 0 Td (\\036) Tj",
            "\u{25cf}",
        ),
        ("/F1 10 Tf (\\225\\225) Tj", "\u{2022}\u{2022}"),
    ] {
        let stream = format!("BT 40 700 Td {drawn} ET BT /F1 10 Tf 60 700 Td (A point) Tj ET");
        assert_eq!(
            block_texts(&extract_stream(stream.as_bytes())),
            [format!("{bullet} A point")]
        );
    }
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
fn ai_structure_blank_pdf_lines_separate_paragraphs() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 14 TL 40 700 Td (First paragraph.) Tj T* ( ) Tj T* (Second paragraph.) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
    assert_eq!(pages[0][0].text, "First paragraph.");
    assert_eq!(pages[0][1].text, "Second paragraph.");
}

#[test]
fn ai_structure_preserves_monospace_and_italic_font() {
    let pages = extract_stream(b"BT /F3 12 Tf 40 700 Td (let n = 42;) Tj ET");
    let block = &pages[0][0];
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
    let output = crate::apply_tables_to_page(&pages[0], &tables);
    assert_eq!(output.len(), 3);
    assert_eq!(output[0].text, "Before table.");
    assert_eq!(
        output[1].table_grid,
        Some(vec![
            vec!["Item".to_string(), "Value".to_string()],
            vec!["Alpha".to_string(), "10".to_string()],
            vec!["Beta".to_string(), "20".to_string()]
        ])
    );
    assert_eq!(output[2].text, "After table.");
    assert_eq!(
        output
            .iter()
            .map(|block| block.text.as_str())
            .collect::<String>()
            .matches("Alpha")
            .count(),
        1
    );
}

fn borderless_grids(pages: &[Vec<oximd_core::StructuredBlockRecord>]) -> Vec<Vec<Vec<String>>> {
    let found = crate::detect_tables_on_page(&pages[0]);
    let later = found.into_iter().map(|table| table.cells);
    table_grids(pages).into_iter().chain(later).collect()
}

#[test]
fn a_borderless_table_of_measured_values_is_found() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Tube) Tj 90 0 Td (Water) Tj 90 0 Td (Sugar) Tj           -180 -14 Td (1) Tj 90 0 Td (*8 ml) Tj 90 0 Td (6 ml) Tj           -180 -14 Td (2) Tj 90 0 Td (*12 ml) Tj 90 0 Td (0 ml) Tj           -180 -14 Td (3) Tj 90 0 Td (6 ml) Tj 90 0 Td (*2 ml) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0][2], vec!["2", "*12 ml", "0 ml"]);
}

#[test]
fn a_centred_heading_row_joins_the_borderless_table_below() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (Tube no.) Tj 84 0 Td (Water) Tj 90 0 Td (Sugar) Tj           -166 -14 Td (1) Tj 90 0 Td (8 ml) Tj 90 0 Td (6 ml) Tj           -180 -14 Td (2) Tj 90 0 Td (12 ml) Tj 90 0 Td (0 ml) Tj           -180 -14 Td (3) Tj 90 0 Td (6 ml) Tj 90 0 Td (2 ml) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0][0], vec!["Tube no.", "Water", "Sugar"]);
    assert_eq!(grids[0].len(), 4);
}

#[test]
fn rows_that_leave_columns_blank_stay_in_the_borderless_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Year) Tj 90 0 Td (Short) Tj 90 0 Td (Long) Tj           -180 -14 Td (1) Tj 90 0 Td (33.0%) Tj 90 0 Td (14.29%) Tj           -180 -14 Td (2) Tj 90 0 Td (44.45%) Tj 90 0 Td (24.49%) Tj           -180 -14 Td (3) Tj 90 0 Td (14.81%) Tj 90 0 Td (17.49%) Tj           -180 -14 Td (4) Tj 180 0 Td (8.93%) Tj           -180 -14 Td (5) Tj 180 0 Td (4.46%) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].len(), 6);
    assert_eq!(grids[0][5], vec!["5", "", "4.46%"]);
}

#[test]
fn a_sentence_below_a_borderless_table_is_not_a_sparse_row() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Year) Tj 90 0 Td (Short) Tj 90 0 Td (Long) Tj           -180 -14 Td (1) Tj 90 0 Td (33.0%) Tj 90 0 Td (14.29%) Tj           -180 -14 Td (2) Tj 90 0 Td (44.45%) Tj 90 0 Td (24.49%) Tj           -180 -14 Td (3) Tj 90 0 Td (14.81%) Tj 90 0 Td (17.49%) Tj           -180 -14 Td (The rates fall each year after the third.) Tj ET",
    );
    let grids = borderless_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].len(), 4);
}

#[test]
fn spaced_out_phrases_are_not_values() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (First) Tj 90 0 Td (a longer phrase of words) Tj           -90 -14 Td (Second) Tj 90 0 Td (another phrase of words) Tj           -90 -14 Td (Third) Tj 90 0 Td (one more phrase of words) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn ai_structure_indented_paragraphs_are_not_a_page_wide_table() {
    let pages = extract_stream(b"BT /F1 12 Tf 40 740 Td (Overview) Tj 20 -30 Td (One paragraph.) Tj -20 -30 Td (Details) Tj 20 -30 Td (Another paragraph.) Tj -20 -30 Td (Summary) Tj 20 -30 Td (Final paragraph.) Tj ET");
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn standard_14_font_without_widths_uses_builtin_metrics() {
    let pages =
        extract_stream(b"BT /F4 10 Tf 40 700 Td (Hello) Tj ET BT /F5 10 Tf 40 600 Td (Wide) Tj ET");
    let first = &pages[0][0];
    let second = &pages[0][1];
    let end_x = |block: &oximd_core::StructuredBlockRecord| block.lines[0].spans[0].bbox.unwrap().2;
    assert!(
        (end_x(first) - 62.78).abs() < 0.01,
        "{:?}",
        first.lines[0].spans
    );
    assert!(
        (end_x(second) - 62.78).abs() < 0.01,
        "{:?}",
        second.lines[0].spans
    );
}

#[test]
fn a_title_word_space_aligned_with_the_gutter_does_not_split_the_title() {
    let pages = extract_stream(
        b"BT /F1 24 Tf 60 780 Td (A wide headline) Tj 188 0 Td (about science) Tj ET \
          BT /F1 10 Tf \
          40 690 Td (The left column opens with text and) Tj 235 0 Td (The right column opens with text and) Tj \
          -235 -12 Td (continues with more text over here) Tj 235 0 Td (continues with more text over there) Tj \
          -235 -12 Td (until the first paragraph is done.) Tj 235 0 Td (until the second paragraph is done.) Tj ET",
    );
    assert_eq!(pages[0][0].text, "A wide headline about science");
}

#[test]
fn a_plot_beside_a_caption_does_not_break_the_page_gutter() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 740 Td (The left column opens with text and) Tj 235 0 Td (The right column opens with text and) Tj \
          -235 -12 Td (continues with more text over here) Tj 235 0 Td (continues with more text over there) Tj \
          -235 -12 Td (until the first paragraph is done.) Tj 235 0 Td (until the second paragraph is done.) Tj \
          -235 -12 Td (Another one follows it right away) Tj 235 0 Td (Another one follows it just as soon) Tj \
          -235 -12 Td (and says somewhat more about the) Tj 235 0 Td (and says somewhat more about those) Tj \
          -235 -12 Td (samples before the figure is shown.) Tj 235 0 Td (that remain at the end of the week.) Tj ET \
          BT /F1 10 Tf 40 620 Td (Figure 1: The effects on the samples) Tj ET \
          BT /F1 5 Tf 414 620 Td (Group A) Tj ET \
          BT /F1 5 Tf 414 613 Td (Group B) Tj ET \
          BT /F1 10 Tf 275 530 Td (Figure 2: The remainder) Tj ET",
    );
    let blocks = &pages[0];
    let position = |part: &str| {
        blocks
            .iter()
            .position(|block| block.text.contains(part))
            .unwrap()
    };
    assert_eq!(
        blocks[position("Figure 1:")].text,
        "Figure 1: The effects on the samples"
    );
    assert!(position("Figure 1:") < position("right column"));
    assert!(position("right column") < position("Group A"));
}

#[test]
fn a_space_inside_one_column_does_not_interrupt_reading_order() {
    let pages = extract_stream(
        b"BT /F1 12 Tf \
          40 740 Td (Intro sentence that runs across the full width of this page here.) Tj \
          0 -30 Td (The left column opens and) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (keeps the sentence going on) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until the left column ends.) Tj 280 0 Td (until the right column ends.) Tj ET \
          BT /F1 10 Tf 390 689 Td ( ) Tj ET",
    );
    let text = pages[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.find("left column ends").unwrap() < text.find("right column opens").unwrap(),
        "{text}"
    );
}

#[test]
fn two_column_rows_become_column_blocks_in_reading_order() {
    let pages = extract_stream(
        b"BT /F1 12 Tf \
          40 740 Td (Intro sentence that runs across the full width of this page here.) Tj \
          0 -30 Td (The left column opens and) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (keeps the sentence going on) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until it stops right here.) Tj 280 0 Td (until it also stops here.) Tj \
          -280 -100 Td (Outro.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Intro sentence that runs across the full width of this page here.",
            "The left column opens and\nkeeps the sentence going on\nfor as many lines as it needs\nto say what it has to say\nuntil it stops right here.",
            "The right column opens and\nkeeps its own sentence going\nfor as many lines as it takes\nto say something else again\nuntil it also stops here.",
            "Outro.",
        ]
    );
    let right = &pages[0][2];
    assert_eq!(right.bbox.unwrap().0, 320.0);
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

fn spans_of(stream: &[u8]) -> Vec<(String, i64)> {
    extract_stream(stream)[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| !span.text.trim().is_empty())
        .map(|span| {
            let left = span.bbox.expect("placed span").0;
            (span.text.trim().to_string(), left.round() as i64)
        })
        .collect()
}

#[test]
fn a_jump_to_another_column_inside_one_string_parts_the_cells() {
    let spread = spans_of(b"BT /F1 10 Tf 64 700 Td 40 Tc (21) Tj 0 Tc (a) Tj ET");
    assert_eq!(spread[0], ("2".to_string(), 64));
    assert!(
        spread[1].0.starts_with('1') && spread[1].1 > 100,
        "{spread:?}"
    );
    let spaced = spans_of(b"BT /F1 10 Tf 64 700 Td 40 Tw (Name Size) Tj ET");
    assert_eq!(spaced.len(), 2, "{spaced:?}");
    assert_eq!(spaced[1].0, "Size");
}

fn rows_set_in_one_string_each(space_behind: &str) -> Vec<u8> {
    let prose = |from: i32| -> String {
        (0..5)
            .map(|line| {
                let y = from - 13 * line;
                format!("1 0 0 1 72 {y} Tm (The company kept its costs low over the year.) Tj ")
            })
            .collect()
    };
    let rows: String = [
        "Research 8.31 7.64",
        "Services 1.12 0.98",
        "Reserves 2.89 2.53",
        "Products 4.05 3.76",
    ]
    .iter()
    .enumerate()
    .map(|(row, text)| {
        format!(
            "1 0 0 1 72 {} Tm ({text}{space_behind}) Tj ",
            605 - 15 * row
        )
    })
    .collect();
    format!(
        "BT /F1 10 Tf {} 10 Tw 1 0 0 1 127 620 Tm (2025 2024) Tj {rows} 0 Tw {} ET",
        prose(700),
        prose(530)
    )
    .into_bytes()
}

#[test]
fn a_row_set_in_one_string_is_read_in_its_columns() {
    let grids = table_grids(&extract_stream(&rows_set_in_one_string_each("")));

    assert_eq!(
        grids,
        [[
            ["", "2025", "2024"],
            ["Research", "8.31", "7.64"],
            ["Services", "1.12", "0.98"],
            ["Reserves", "2.89", "2.53"],
            ["Products", "4.05", "3.76"],
        ]]
    );
}

#[test]
fn a_row_with_spaces_behind_it_is_not_repeated_beside_its_table() {
    let pages = extract_stream(&rows_set_in_one_string_each("   "));

    let holding_a_row = pages
        .iter()
        .flatten()
        .filter(|block| block.text.contains("Research"));
    assert_eq!(holding_a_row.count(), 1);
}

#[test]
fn a_letterspaced_title_stays_in_one_piece() {
    let title = spans_of(b"BT /F1 10 Tf 64 700 Td 6 Tc (CHAPTER) Tj ET");
    assert_eq!(title.len(), 1, "{title:?}");
}

#[test]
fn an_operator_with_a_long_index_at_its_side_stays_inline() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 50 700 Td (y=) Tj \
          1 0 0 1 62 707 Tm /Span << /ActualText <FEFF2211> >> BDC (xx) Tj EMC \
          /F7 7 Tf 1 0 0 1 72 697 Tm (i=first) Tj \
          /F7 10 Tf 1 0 0 1 98 700 Tm (f) Tj ET",
    );
    let lines: Vec<_> = pages[0].iter().flat_map(|b| &b.lines).collect();
    assert_eq!(
        lines.len(),
        1,
        "{:?}",
        lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert_eq!(lines[0].text.replace(' ', ""), "y=∑i=firstf");
}

#[test]
fn wide_limits_do_not_interleave_with_the_next_operand() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 40 700 Td (y=) Tj \
        1 0 0 1 61 709 Tm /Span << /ActualText <FEFF2211> >> BDC (xx) Tj EMC \
        /F7 7 Tf 1 0 0 1 47 688 Tm (i=first) Tj 1 0 0 1 78 688 Tm (mn) Tj \
        /F7 10 Tf 1 0 0 1 76 700 Tm (w) Tj ET",
    );
    assert_eq!(text_of(pages).replace(' ', ""), "y=∑i=firstmnw");
}

#[test]
fn tx_math_extension_delimiters_keep_their_math_font() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {"Font"=> dictionary! {"F1" => dictionary! {
                "Type"=>"Font", "Subtype"=>"Type1","BaseFont"=>"ABCDEF+txexs",
                "FirstChar"=>0,"LastChar"=>255, "Widths"=>vec![Object::Integer(500); 256],
            }}}
        },
        b"BT /F1 10 Tf 42 700 Td /Span << /ActualText <FEFF2A01> >> BDC (x) Tj EMC ET",
    );
    assert!(pages[0][0].lines[0].spans[0].is_math);
}

#[test]
fn limits_and_tall_parentheses_stay_on_the_operator_line() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 52 718 Td (Separate paragraph above.) Tj ET \
          BT /F7 10 Tf 50 700 Td (y=) Tj \
          1 0 0 1 62 717 Tm (\\() Tj \
          /F7 7 Tf 1 0 0 1 68 712 Tm (n) Tj \
          /F7 10 Tf 1 0 0 1 68 710 Tm /Span << /ActualText <FEFF2211> >> BDC (xx) Tj EMC \
          /F7 7 Tf 1 0 0 1 68 689 Tm (i=1) Tj \
          /F7 10 Tf 1 0 0 1 79 700 Tm (x) Tj \
          1 0 0 1 85 717 Tm (\\)) Tj \
          1 0 0 1 92 700 Tm (+z) Tj ET \
          BT /F1 10 Tf 50 675 Td (Following sentence.) Tj ET",
    );
    let lines: Vec<_> = pages[0].iter().flat_map(|b| &b.lines).collect();
    assert_eq!(
        lines.len(),
        3,
        "{:?}",
        lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    let formula = lines[1].text.replace(' ', "");
    assert!(
        formula.starts_with("y=(∑") && formula.ends_with("x)+z"),
        "{formula}"
    );
    assert!(
        formula.contains('n') && formula.contains("i=1"),
        "{formula}"
    );
}

#[test]
fn a_tall_integral_and_its_limits_follow_their_expression() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 50 700 Td (A=) Tj \
          1 0 0 1 62 713 Tm /Span << /ActualText <FEFF222B> >> BDC (x) Tj EMC \
          /F7 7 Tf 1 0 0 1 71 710 Tm (b) Tj \
          1 0 0 1 67 692 Tm (a) Tj \
          /F7 10 Tf 1 0 0 1 77 700 Tm (f) Tj 5 0 Td (dx) Tj ET \
          BT /F1 10 Tf 50 684 Td (The next line stays separate.) Tj ET",
    );
    let lines = pages[0].iter().flat_map(|b| &b.lines).collect::<Vec<_>>();
    assert_eq!(
        lines.len(),
        2,
        "{:?}",
        lines.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert_eq!(lines[0].text.replace(' ', ""), "A=∫abfdx");
    assert_eq!(lines[0].spans[0].tex.as_deref(), Some("A=\\int_{a}^{b}fdx"));
    assert_eq!(lines[1].text, "The next line stays separate.");
}

#[test]
fn stacked_math_bar_segments_read_as_one_delimiter_but_not_in_a_listing() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 48 708 Td (|) Tj 0 -6 Td (|) Tj \
          5 -2 Td (x) Tj 5 8 Td (|) Tj 0 -6 Td (|) Tj ET \
          BT /F3 10 Tf 48 650 Td (|) Tj 0 -6 Td (|) Tj ET",
    );
    let text = text_of(pages);
    assert_eq!(text.matches('|').count(), 4, "{text}");
    assert!(text.replace(' ', "").contains("|x|"), "{text}");
}

#[test]
fn tall_norm_fences_stay_with_the_middle_row() {
    let mut stream = String::from("BT /F7 10 Tf 40 700 Td (A=) Tj ");
    for (x, dy) in [(52, -5), (62, 5)] {
        for n in -3..=3 {
            stream.push_str(&format!(
                "1 0 0 1 {x} {} Tm /Span << /ActualText <FEFF2016> >> BDC (x) Tj EMC ",
                700 + n * dy
            ));
        }
        if x == 52 {
            stream.push_str("1 0 0 1 57 700 Tm (x) Tj ");
        }
    }
    stream.push_str("ET");
    assert_eq!(
        text_of(extract_stream(stream.as_bytes())).replace(' ', ""),
        "A=‖x‖"
    );
}

#[test]
fn a_mixed_fraction_in_prose_requires_a_drawn_bar() {
    let read = |bar: &str| {
        let stream = format!(
            "BT /F1 11 Tf 50 700 Td (1) Tj /F1 8 Tf 7 5 Td (1) Tj ET {bar} BT /F1 8 Tf 57 695 Td (2) Tj /F1 11 Tf 8 5 Td (feet) Tj ET"
        );
        text_of(extract_stream(stream.as_bytes()))
    };
    let text = read("57 702 m 61.45 702 l S");
    assert!(text.contains("1 1⁄2"), "{text}");
    assert!(!read("").contains('⁄'));
}

#[test]
fn math_bars_do_not_migrate_to_the_neighbouring_column() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 30 703 Td (Printed at left.) Tj ET \
          BT /F7 10 Tf 310 700 Td (A=) Tj 12 8 Td (|) Tj 0 -6 Td (|) Tj \
          5 -2 Td (x) Tj 5 8 Td (|) Tj 0 -6 Td (|) Tj 5 -2 Td (,) Tj ET",
    );
    let lines: Vec<_> = pages[0].iter().flat_map(|block| &block.raw_lines).collect();
    assert!(
        lines.iter().any(|l| l.replace(' ', "").contains("A=|x|,")),
        "{lines:?}"
    );
}

#[test]
fn raised_scripts_beside_bars_do_not_detach_the_delimiters() {
    for foot in [2, 3] {
        let bar = format!("(|) Tj 0 -6 Td (|) Tj 5 -{foot} Td");
        let stream = format!(
            "BT /F7 10 Tf 310 700 Td (A=) Tj 12 {} Td {bar} (x) Tj \
             /F7 7 Tf 5 5 Td (2) Tj /F7 10 Tf 4 {} Td {bar} (,) Tj ET",
            foot + 6,
            foot + 1,
        );
        let pages = extract_stream(stream.as_bytes());
        let lines: Vec<_> = pages[0].iter().flat_map(|block| &block.raw_lines).collect();
        assert!(
            lines.iter().any(|l| l.replace(' ', "").contains("A=|x2|,")),
            "{foot}: {lines:?}"
        );
    }
}

#[test]
fn a_drawn_fraction_follows_the_expression_not_the_two_nearest_rows() {
    let read = |stroke: &str| {
        let stream = format!(
            "BT /F7 10 Tf 52.5 707 Td (a) Tj ET {stroke} \
             BT /F7 10 Tf 50 693 Td [(b)3(c)] TJ 12 7 Td (x=y) Tj ET"
        );
        extract_stream(stream.as_bytes())[0]
            .iter()
            .flat_map(|b| &b.raw_lines)
            .map(|s| s.replace(' ', ""))
            .collect::<Vec<_>>()
    };
    assert_eq!(read("50 702.5 m 60 702.5 l S"), ["a⁄bcx=y"]);
    assert_eq!(
        read("50 702.5 m 60 702.5 l S 40 692 m 120 692 l S"),
        ["a⁄bcx=y"]
    );
    for stroke in ["", "50 702.5 m 180 702.5 l S", "50 710 m 60 710 l S"] {
        assert!(!read(stroke).join("").contains('⁄'));
    }
    let pages = extract_stream(
        b"BT /F7 10 Tf 50 707 Td [(d)2(v)] TJ ET 60 702.5 m 50 702.5 l S \
          BT /F7 10 Tf 50 693 Td [(d)3(t)] TJ 13 7 Td (=a) Tj ET",
    );
    let formula = &pages[0][0].lines[0].spans[0];
    assert!(formula.is_math);
    assert_eq!(formula.text.replace(' ', ""), "dv⁄dt=a");
    assert_eq!(formula.tex.as_deref(), Some("\\frac{dv}{dt}=a"));
}

#[test]
fn a_series_may_start_with_a_fraction_before_the_first_operator() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 55 707 Td (1) Tj ET 50 702.5 m 65 702.5 l S \
          BT /F1 10 Tf 50 693 Td (2) Tj /F7 10 Tf 5 0 Td (+) Tj /F1 10 Tf 5 0 Td (3) Tj \
          8 7 Td (+) Tj ET",
    );
    assert!(
        pages[0]
            .iter()
            .flat_map(|b| &b.raw_lines)
            .any(|s| s.contains("1⁄(2+3)"))
    );
}

#[test]
fn decimal_fractions_can_use_unmarked_text_fonts() {
    let read = |rule: &str| {
        let stream = format!(
            "BT /F1 10 Tf 50 704.5 Td (3.5) Tj ET {rule} \
             BT /F1 10 Tf 55 695.5 Td (K) Tj /F1 12 Tf 12 4.5 Td (,) Tj ET"
        );
        extract_stream(stream.as_bytes())[0]
            .iter()
            .flat_map(|b| &b.lines)
            .flat_map(|l| &l.spans)
            .any(|s| s.is_math && s.text.trim() == "3.5⁄K")
    };
    assert!(read("50 702.5 m 65 702.5 l S"));
    assert!(!read("50 702.5 m 80 702.5 l S"));
    assert!(!read(""));
}

#[test]
fn a_centered_fraction_has_two_local_script_baselines() {
    let extract = |left: f64, rule: &str| {
        let stream = format!(
            "BT /F7 10 Tf 42 700 Td (=) Tj ET {rule} \
             BT /F7 10 Tf {left} 707 Td (4) Tj /F7 8 Tf 5 3 Td (2.5) Tj ET \
             BT /F7 10 Tf 50 693 Td (a+b+c) Tj /F7 8 Tf 25 -2 Td (ij) Tj ET"
        );
        extract_stream(stream.as_bytes())[0]
            .iter()
            .flat_map(|b| &b.raw_lines)
            .map(|s| s.replace(' ', ""))
            .collect::<String>()
    };
    let rule = "50 702.5 m 83 702.5 l S";
    assert_eq!(extract(58., rule), "=(4^{2.5})⁄(a+b+c_{ij})");
    assert!(!extract(51., rule).contains('⁄'));
    assert!(!extract(58., "").contains('⁄'));
}

#[test]
fn a_span_set_in_a_math_font_is_marked_as_math() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (where the input ) Tj /F7 10 Tf (x) Tj /F1 10 Tf ( grows quickly) Tj ET",
    );
    let spans: Vec<(&str, bool)> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .map(|span| (span.text.trim(), span.is_math))
        .collect();
    assert!(spans.contains(&("x", true)), "{spans:?}");
    assert!(
        spans.iter().filter(|(_, math)| *math).count() == 1,
        "{spans:?}"
    );
}

#[test]
fn a_formula_set_close_to_the_words_around_it_keeps_its_spaces() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td [(the cost of) -110] TJ /F7 10 Tf (x) Tj \
          /F1 10 Tf [-110 (and ) (\\() -110] TJ /F7 10 Tf (y) Tj /F1 10 Tf [-110 (\\).)] TJ ET",
    );
    assert_eq!(pages[0][0].lines[0].text, "the cost of x and (y).");
}

#[test]
fn a_page_crowded_beyond_reason_keeps_its_text_without_formulas() {
    let formulas_after = |letters: usize| {
        let row = "x".repeat(letters);
        let stream = format!("BT /F7 10 Tf 50 700 Td ({row}) Tj 0 -50 Td (a=b) Tj ET");
        let pages = extract_stream(stream.as_bytes());
        let line = pages[0].last().unwrap().lines.last().unwrap().clone();
        assert_eq!(line.text.replace(' ', ""), "a=b");
        line.spans.into_iter().find_map(|span| span.tex)
    };
    assert_eq!(formulas_after(10).as_deref(), Some("a=b"));
    assert_eq!(formulas_after(30_000), None);
}

#[test]
fn a_mark_set_in_a_math_font_between_two_digits_is_part_of_the_number_or_the_list() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 64 700 Td (x) Tj /F1 10 Tf ( is 0) Tj /F7 10 Tf (.) Tj /F1 10 Tf (5 of 1) Tj \
          /F7 10 Tf (,) Tj /F1 10 Tf (024) Tj /F7 10 Tf (,) Tj /F1 10 Tf (576 in [0) Tj \
          /F7 10 Tf (,) Tj /F1 10 Tf [-170 (1])] TJ ET",
    );
    let spans: Vec<(&str, bool)> = pages[0][0].lines[0]
        .spans
        .iter()
        .map(|span| (span.text.as_str(), span.is_math))
        .collect();
    assert_eq!(
        spans,
        [
            ("x", true),
            (" is 0.5 of 1,024,576 in [0", false),
            (",", false),
            ("1]", false)
        ]
    );
}

#[test]
fn a_comma_in_an_index_marks_a_formula() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (A) Tj -1.5 Ts /F1 7 Tf (1) Tj /F7 7 Tf (,) Tj /F1 7 Tf (1) Tj ET \
          BT 4 Ts /F1 7 Tf 71 700 Td (0) Tj /F7 7 Tf (,) Tj /F1 7 Tf (2) Tj ET \
          BT /F1 10 Tf 64 600 Td (B) Tj /F1 7 Tf 30 -5 Td (4) Tj /F7 7 Tf (,) Tj /F1 7 Tf (5) Tj ET",
    );
    let spans = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans);
    let marks: Vec<(&str, bool)> = spans
        .filter(|span| span.text.contains(','))
        .map(|span| (span.text.as_str(), span.is_math))
        .collect();
    assert_eq!(marks, [(",", true); 3]);
}

#[test]
fn prose_set_in_a_math_named_font_is_not_math() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 64 700 Td (They are responsible for designing and implementing highly scalable) Tj ET \
          BT /F7 10 Tf 64 688 Td (and robust systems. They work closely with software development) Tj ET \
          BT /F1 10 Tf 64 676 Td (teams, providing insights into design ) Tj /F7 10 Tf (x) Tj ET",
    );
    let math: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(math, ["x"]);
}

#[test]
fn the_apostrophes_and_dashes_of_prose_set_in_a_math_named_font_are_not_math() {
    let pages = extract_stream(
        b"BT /F7 10 Tf 64 700 Td (This shows how the service) Tj (\\222) Tj (s load grows over the years) Tj \
          (\\226) Tj (and what it costs) Tj ET",
    );
    let math: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(math, [""; 0]);
}

#[test]
fn prose_drawn_letter_by_letter_in_a_math_named_font_is_not_math() {
    let pages = extract_stream(b"BT 64 700 Td /F7 10 Tf [(H)(i)(s)(t)(o)(r)(i)(c)(a)(l)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(c)(o)(n)(t)(e)(x)(t)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(a)(n)(d)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(o)(r)(i)(g)(i)(n)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(o)(f)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(t)(h)(e)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(r)(o)(l)(e)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(T)(y)(p)(e)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(o)(f)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(t)(e)(a)(m)(s)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(i)(n)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(d)(i)(f)(f)(e)(r)(e)(n)(t)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(c)(o)(m)(p)(a)(n)(i)(e)(s)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(R)(o)(l)(e)(s)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(a)(n)(d)] TJ /F1 10 Tf ( ) Tj /F7 10 Tf [(r)(e)(s)(p)(o)(n)(s)(i)(b)(i)(l)(i)(t)(i)(e)(s)] TJ /F1 10 Tf ( ) Tj ET");
    let math = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .count();
    assert_eq!(math, 0);
}

#[test]
fn identifiers_written_in_a_math_font_stay_math() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 64 700 Td (The overlap section computes ) Tj /F7 10 Tf (col.overlap) Tj /F1 10 Tf ( for every column; if it is larger than ) Tj /F7 10 Tf (col.min) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (overlap) Tj ET \
          BT /F1 10 Tf 64 688 Td (it belongs to a range of ) Tj /F7 10 Tf (n) Tj /F1 10 Tf ( \\() Tj /F7 10 Tf (winners) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (set) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (size) Tj /F1 10 Tf (\\) columns with the highest ) Tj /F7 10 Tf (boosted) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (overlap) Tj ET",
    );
    let math: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.trim())
        .collect();
    assert!(
        math.contains(&"col.overlap") && math.iter().any(|text| text.contains("winners set size")),
        "{math:?}"
    );
}

#[test]
fn a_long_run_of_words_in_a_math_font_is_prose() {
    let pages = extract_stream(b"BT 64 700 Td /F7 10 Tf (infrastructure) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (demands,) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (SREs) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (rigorously) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (analyze) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (system) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (data,) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (usage) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (trends,) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (business) Tj /F1 10 Tf ( ) Tj /F7 10 Tf (estimates) Tj /F1 10 Tf ( ) Tj ET");
    let math = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .count();
    assert_eq!(math, 0);
}

#[test]
fn an_identifier_drawn_letter_by_letter_in_a_math_font_stays_math() {
    let pages = extract_stream(
        b"BT 64 700 Td /F1 10 Tf (The overlap section computes ) Tj /F7 10 Tf [(c)(o)(l)(.)(o)(v)(e)(r)(l)(a)(p)] TJ /F1 10 Tf ( for every column and compares it with ) Tj /F7 10 Tf [(m)(i)(n)(o)(v)(e)(r)(l)(a)(p)] TJ /F1 10 Tf ( each time.) Tj ET",
    );
    let math = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .count();
    assert!(math > 0);
}

#[test]
fn an_index_that_spells_a_word_is_no_sign_of_prose() {
    let terms = ["Y", "D", "X", "Z", "U", "V"].map(|letter| {
        format!("/F7 10 Tf ({letter}) Tj /F7 7 Tf -1.5 Ts (it) Tj 0 Ts /F1 10 Tf ( = ) Tj ")
    });
    let stream = format!("BT 64 700 Td {}/F7 10 Tf (T) Tj ET", terms.concat());
    let pages = extract_stream(stream.as_bytes());
    let tex: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter_map(|span| span.tex.as_deref())
        .collect();
    assert_eq!(tex, ["Y_{it}=D_{it}=X_{it}=Z_{it}=U_{it}=V_{it}=T"]);
}

#[test]
fn a_long_formula_of_single_letters_stays_math() {
    let pages = extract_stream(
        b"BT 64 700 Td /F1 10 Tf (We sum the terms ) Tj /F7 10 Tf (a) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (b) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (c) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (d) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (e) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (f) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (g) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (h) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (i) Tj /F1 10 Tf ( + ) Tj /F7 10 Tf (j) Tj /F1 10 Tf ( + ) Tj /F1 10 Tf (to get the total.) Tj ET",
    );
    let math: String = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_math)
        .map(|span| span.text.replace(' ', ""))
        .collect();
    assert!(math.starts_with("a+b+c+d+e+f+g+h+i+j"), "{math}");
}

#[test]
fn a_listing_spaced_with_no_break_spaces_is_written_with_plain_spaces() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (fn main\\(\\) {) Tj ET \
          BT /F3 10 Tf 72 688 Td /Span <</ActualText <FEFF00A000A000A000A0>>> BDC (    ) Tj EMC (let x = 1;) Tj ET \
          BT /F3 10 Tf 72 676 Td (}) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["fn main() {", "    let x = 1;", "}"]);
}

#[test]
fn a_tab_given_as_actual_text_stays_a_tab() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (1.1 What Is the Internet?) Tj /Span <</ActualText <FEFF0009>>> BDC ( ) Tj EMC (30) Tj ET",
    );
    let text: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(text, ["1.1 What Is the Internet?\t30"]);
}

#[test]
fn a_bullet_drawn_as_a_dot_starts_its_list_item() {
    let dot = |cy: f64| {
        format!(
            "79 {cy} m 79 {a} 78.1 {b} 77 {b} c 75.9 {b} 75 {a} 75 {cy} c \
             75 {c} 75.9 {d} 77 {d} c 78.1 {d} 79 {c} 79 {cy} c f ",
            a = cy + 1.1,
            b = cy + 2.0,
            c = cy - 1.1,
            d = cy - 2.0
        )
    };
    let stream = format!(
        "{}{}BT /F1 10 Tf 90 700 Td (Out-of-bounds array access) Tj ET \
         BT /F1 10 Tf 90 684 Td (Integer division by zero) Tj ET \
         BT /F1 10 Tf 72 660 Td (A ratio 3 \\267 4 is not a list.) Tj ET",
        dot(703.5),
        dot(687.5)
    );
    let pages = extract_stream(stream.as_bytes());
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "\u{2022} Out-of-bounds array access",
            "\u{2022} Integer division by zero",
            "A ratio 3 \u{b7} 4 is not a list."
        ]
    );
}

fn circle_path(cx: f64, cy: f64, r: f64, paint: &str) -> String {
    let k = r * 0.55;
    format!(
        "{} {cy} m {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c \
         {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c {paint} ",
        cx + r,
        cx + r,
        cy + k,
        cx + k,
        cy + r,
        cy + r,
        cx - k,
        cy + r,
        cx - r,
        cy + k,
        cx - r,
        cx - r,
        cy - k,
        cx - k,
        cy - r,
        cy - r,
        cx + k,
        cy - r,
        cx + r,
        cy - k,
        cx + r
    )
}

fn bullet_lines(stream: &str) -> Vec<String> {
    extract_stream(stream.as_bytes())[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.clone())
        .collect()
}

#[test]
fn a_ring_bullet_drawn_as_two_circles_gives_one_bullet() {
    let stream = format!(
        "{}{}{}{}BT /F1 10 Tf 1 0 0 1 90 700 Tm (Out-of-bounds array access) Tj ET \
         BT /F1 10 Tf 1 0 0 1 90 684 Tm (Integer division by zero) Tj ET",
        circle_path(77.0, 703.5, 2.0, "f"),
        circle_path(77.0, 703.5, 1.0, "f"),
        circle_path(77.0, 687.5, 2.0, "f"),
        circle_path(77.0, 687.5, 1.0, "f")
    );
    assert_eq!(
        bullet_lines(&stream),
        [
            "\u{2022} Out-of-bounds array access",
            "\u{2022} Integer division by zero"
        ]
    );
}

#[test]
fn a_bullet_filled_and_stroked_is_still_a_bullet() {
    let stream = format!(
        "{}{}BT /F1 10 Tf 1 0 0 1 90 700 Tm (Out-of-bounds array access) Tj ET \
         BT /F1 10 Tf 1 0 0 1 90 684 Tm (Integer division by zero) Tj ET",
        circle_path(77.0, 703.5, 2.0, "B"),
        circle_path(77.0, 687.5, 2.0, "B")
    );
    assert_eq!(
        bullet_lines(&stream),
        [
            "\u{2022} Out-of-bounds array access",
            "\u{2022} Integer division by zero"
        ]
    );
}

#[test]
fn each_bullet_item_keeps_its_wrapped_lines_and_starts_its_own_block() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 1 0 0 1 72 760 Tm (The advent of personal computers transformed word processing.) Tj ET \
          BT /F1 10 Tf 1 0 0 1 90 732 Tm (\\225 ) Tj /F2 12 Tf 1 0 0 1 108 732 Tm (WordStar \\(1978\\)) Tj \
          /F1 12 Tf 1 0 0 1 195 732 Tm (: Developed for the CP/M operating system, was one of) Tj ET \
          BT /F1 12 Tf 1 0 0 1 108 718 Tm (the first widely used word processing programs. It featured) Tj ET \
          BT /F1 12 Tf 1 0 0 1 108 704 Tm (features like cut, copy, and paste.) Tj ET \
          BT /F1 10 Tf 1 0 0 1 90 690 Tm (\\225 ) Tj /F2 12 Tf 1 0 0 1 108 690 Tm (Microsoft Word \\(1983\\)) Tj \
          /F1 12 Tf 1 0 0 1 230 690 Tm (: Microsoft launched Word in 1983, introducing) Tj ET \
          BT /F1 12 Tf 1 0 0 1 108 676 Tm (a graphical user interface and mouse support.) Tj ET",
    );
    let firsts: Vec<(String, usize)> = pages[0]
        .iter()
        .map(|block| {
            (
                block.raw_lines[0].chars().take(6).collect(),
                block.raw_lines.len(),
            )
        })
        .collect();
    let expected = [("The ad", 1), ("\u{2022} Word", 3), ("\u{2022} Micr", 2)]
        .map(|(start, lines)| (start.to_string(), lines));
    assert_eq!(firsts, expected);
}

#[test]
fn dots_in_a_figure_are_not_bullets() {
    let dot = |x: f64, cy: f64| {
        format!(
            "{r} {cy} m {r} {a} {m} {b} {x} {b} c {l} {b} {xl} {a} {xl} {cy} c \
             {xl} {c} {l} {d} {x} {d} c {m} {d} {r} {c} {r} {cy} c f ",
            r = x + 2.0,
            m = x + 1.1,
            l = x - 1.1,
            xl = x - 2.0,
            a = cy + 1.1,
            b = cy + 2.0,
            c = cy - 1.1,
            d = cy - 2.0
        )
    };
    let stream = format!(
        "BT /F1 10 Tf 72 740 Td (Body text sets the size of this page for the reader here.) Tj ET \
         BT /F1 10 Tf 72 726 Td (More body text keeps the size of this page for the reader.) Tj ET \
         {}BT /F1 10 Tf 1 0 0 1 90 700 Tm (u4) Tj ET \
         {}BT /F1 10 Tf 1 0 0 1 90 680 Tm (w4) Tj ET \
         {}BT /F1 7 Tf 1 0 0 1 220 700 Tm (Approximate, N=5, E=0.0003) Tj ET \
         {}BT /F1 7 Tf 1 0 0 1 220 690 Tm (Analytic solution of the model) Tj ET \
         {}BT /F1 10 Tf 1 0 0 1 90 650 Tm (A lone dot before words is not a list) Tj ET \
         300 623.5 m 324 623.5 l S {}BT /F1 10 Tf 1 0 0 1 332 620 Tm (Approximate, N=10) Tj ET \
         300 603.5 m 324 603.5 l S {}BT /F1 10 Tf 1 0 0 1 332 600 Tm (Approximate, N=15) Tj ET",
        dot(80.0, 703.5),
        dot(80.0, 683.5),
        dot(212.0, 702.5),
        dot(212.0, 692.5),
        dot(80.0, 653.5),
        dot(312.0, 623.5),
        dot(312.0, 603.5)
    );
    let pages = extract_stream(stream.as_bytes());
    let bullets = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .filter(|line| line.text.contains('\u{2022}'))
        .count();
    assert_eq!(bullets, 0);
}

#[test]
fn rotated_mirrored_or_degenerate_text_is_not_italic() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 0 1 -1 0 300 400 Tm (rotated words read upward) Tj ET \
          BT /F1 10 Tf -1 0 0 1 300 300 Tm (mirrored words) Tj ET \
          BT /F1 10 Tf 0 0 0 0 100 100 Tm (flattened words) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 700 Tm (upright words) Tj ET",
    );
    let italic: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.italic)
        .map(|span| span.text.as_str())
        .collect();
    assert!(italic.is_empty(), "{italic:?}");
}

#[test]
fn a_no_break_space_inside_actual_text_becomes_a_space_and_empty_actual_text_drops_its_glyphs() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td /Span <</ActualText <FEFF005800A00059>>> BDC (XY) Tj EMC ET \
          BT /F1 10 Tf 72 680 Td /Span <</ActualText <FEFF>>> BDC (ZZ) Tj EMC (kept) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["X Y", "kept"]);
}

#[test]
fn text_painted_twice_in_the_same_place_is_read_once() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 1 0 0 1 72 700 Tm (English: The quick brown fox) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 700 Tm (English: The quick brown fox) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 680 Tm (Bold by overprint) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72.3 680 Tm (Bold by overprint) Tj ET \
          BT /F1 10 Tf 1 0 0 1 72 660 Tm (the) Tj ET \
          BT /F1 10 Tf 1 0 0 1 120 660 Tm (the) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(
        lines,
        [
            "English: The quick brown fox",
            "Bold by overprint",
            "the the"
        ]
    );
}

#[test]
fn a_narrow_letter_beside_its_equal_is_no_second_print_of_it() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 56 Tz 1 0 0 1 72 700 Tm (a) Tj 1 0 0 1 74.8 700 Tm (l) Tj \
          1 0 0 1 76.8 700 Tm (l) Tj ET \
          BT 1 0 0 1 72 680 Tm (l) Tj 1 0 0 1 72.3 680 Tm (l) Tj ET \
          BT 1 0 0 1 72 660 Tm (l) Tj 1 0 0 1 73.8 661.5 Tm (l) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["all", "l", "l"]);
}

#[test]
fn hebrew_drawn_left_to_right_is_read_right_to_left() {
    let pages = extract_stream(b"BT /F8 10 Tf 72 700 Td (2015 dcba) Tj ET");
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines, ["\u{5e9}\u{5dc}\u{5d5}\u{5dd} 2015"]);
}

#[test]
fn a_right_to_left_line_keeps_its_spans_in_step_with_its_text() {
    let pages = extract_stream(
        b"BT /F8 10 Tf 1 0 0 1 72 700 Tm (11) Tj 1 0 0 1 82 700 Tm (6 ) Tj \
          1 0 0 1 97 700 Tm (dcba) Tj ET",
    );
    let line = &pages[0][0].lines[0];
    let joined: String = line.spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(line.text, "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 116");
    assert_eq!(joined, line.text);
}

#[test]
fn a_kashida_stretching_a_word_is_not_part_of_the_word() {
    let pages = extract_stream(b"BT /F8 10 Tf 72 700 Td (dceeba) Tj ET");
    assert_eq!(pages[0][0].lines[0].text, "\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
    let pages = extract_stream(
        b"BT /F8 10 Tf 1 0 0 1 72 700 Tm (dc) Tj 1 0 0 1 82 700 Tm (ee) Tj \
          1 0 0 1 92 700 Tm (ba) Tj ET",
    );
    let line = &pages[0][0].lines[0];
    assert_eq!(line.text, "\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
    let joined: String = line.spans.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(joined, line.text);
}

#[test]
fn half_width_latin_of_a_cjk_font_is_not_monospace() {
    let pages = extract_stream(
        b"BT /F9 10 Tf 72 700 Td (Agenda 2030) Tj ET \
          BT /F3 10 Tf 72 680 Td (let x = 1;) Tj ET",
    );
    let monospace: Vec<(&str, bool)> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .map(|span| (span.text.trim(), span.is_monospace))
        .collect();
    assert_eq!(monospace, [("Agenda 2030", false), ("let x = 1;", true)]);
}

#[test]
fn text_slanted_by_its_matrix_is_italic() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 1 0 0 1 72 700 Tm (Panic is for errors that ) Tj \
          1 0 0.25 1 186 700 Tm (should never happen) Tj \
          1 0 0 1 286 700 Tm (.) Tj ET",
    );
    let italic: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .filter(|span| span.italic)
        .map(|span| span.text.trim())
        .collect();
    assert_eq!(italic, ["should never happen"]);
}

#[test]
fn headings_side_by_side_over_two_columns_stay_with_their_column() {
    let pages = extract_stream(
        b"BT /F1 16 Tf 40 740 Td (1. Left Topic) Tj 280 0 Td (2. Right Topic) Tj ET \
          BT /F1 12 Tf 40 712 Td (The left column opens and) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (keeps the sentence going on) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until it stops right here.) Tj 280 0 Td (until it also stops here.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "1. Left Topic",
            "The left column opens and\nkeeps the sentence going on\nfor as many lines as it needs\nto say what it has to say\nuntil it stops right here.",
            "2. Right Topic",
            "The right column opens and\nkeeps its own sentence going\nfor as many lines as it takes\nto say something else again\nuntil it also stops here.",
        ]
    );
}

#[test]
fn lines_above_two_columns_split_at_the_gutter_even_when_one_side_is_short() {
    let pages = extract_stream(
        b"BT /F1 16 Tf 40 740 Td (Notes) Tj ET \
          BT /F1 12 Tf 320 740 Td (and the right column ends here.) Tj ET \
          BT /F1 12 Tf 40 718 Td (The left column opens and) Tj ET \
          BT /F1 16 Tf 320 718 Td (Next Part) Tj ET \
          BT /F1 12 Tf 40 704 Td (keeps the sentence going on) Tj 280 0 Td (The right column opens and) Tj \
          -280 -14 Td (still keeps the sentence going) Tj 280 0 Td (keeps its own sentence going) Tj \
          -280 -14 Td (for as many lines as it needs) Tj 280 0 Td (for as many lines as it takes) Tj \
          -280 -14 Td (to say what it has to say) Tj 280 0 Td (to say something else again) Tj \
          -280 -14 Td (until it stops right here.) Tj 280 0 Td (until it also stops here.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert!(
        texts.iter().all(|text| !text.contains("Notes and")),
        "{texts:?}"
    );
    let at = |needle: &str| texts.iter().position(|text| text.contains(needle)).unwrap();
    assert!(at("Notes") < at("until it stops right here."), "{texts:?}");
    assert!(
        at("until it stops right here.") < at("right column ends here."),
        "{texts:?}"
    );
    assert!(
        at("right column ends here.") <= at("Next Part"),
        "{texts:?}"
    );
}

#[test]
fn a_sidebar_set_a_little_lower_keeps_its_own_lines() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 170 700 Td (The main column holds) Tj 0 -14 Td (the longer lines that) Tj \
          0 -14 Td (the reader follows on) Tj 0 -14 Td (to the end of it all) Tj \
          0 -14 Td (on the page after it.) Tj ET \
          BT /F1 10 Tf 30 696 Td (Sidebars that carry) Tj 0 -14 Td (some shorter notes) Tj \
          0 -14 Td (are set alongside) Tj 0 -14 Td (the running text of) Tj 0 -14 Td (many a new book.) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Sidebars that carry\nsome shorter notes\nare set alongside\nthe running text of\nmany a new book.",
            "The main column holds\nthe longer lines that\nthe reader follows on\nto the end of it all\non the page after it.",
        ]
    );
}

#[test]
fn aligned_single_spaces_in_a_fixed_pitch_listing_are_not_a_gutter() {
    let text = text_of(extract_stream(
        b"BT /F1 6 Tf 28 710 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf \
          40 710 Td (Read all three inputs) Tj 132 0 Td (in the same order.) Tj \
          -132 -12 Td (Keep all three values) Tj 132 0 Td (in the same array.) Tj \
          -132 -12 Td (Send all three values) Tj 132 0 Td (to the next stage.) Tj ET",
    ));
    assert!(
        text.contains("Read all three inputs in the same order."),
        "{text}"
    );
}

#[test]
fn a_narrow_gutter_still_separates_columns() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 740 Td (A heading line that crosses the gutter of the page) Tj \
          0 -24 Td (Left one alpha words here) Tj 131 0 Td (Right one alpha words here) Tj \
          -131 -12 Td (Left two betas words here) Tj 131 0 Td (Right two betas words here) Tj \
          -131 -12 Td (Left six gamma words here) Tj 131 0 Td (Right six gamma words here) Tj \
          -131 -12 Td (Left ten delta words here) Tj 131 0 Td (Right ten delta words here) Tj \
          -131 -12 Td (Left one sigma words here) Tj 131 0 Td (Right one sigma words) Tj ET",
    );
    let texts: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "A heading line that crosses the gutter of the page",
            "Left one alpha words here\nLeft two betas words here\nLeft six gamma words here\nLeft ten delta words here\nLeft one sigma words here",
            "Right one alpha words here\nRight two betas words here\nRight six gamma words here\nRight ten delta words here\nRight one sigma words",
        ]
    );
}

fn side_by_side(size: f64, columns: &[(f64, &[&str])]) -> String {
    let rows = columns
        .iter()
        .map(|(_, lines)| lines.len())
        .max()
        .unwrap_or(0);
    (0..rows)
        .flat_map(|row| {
            columns.iter().filter_map(move |(x, lines)| {
                let y = 700.0 - row as f64 * size * 1.2;
                let line = lines.get(row)?;
                Some(format!("BT /F1 {size} Tf {x} {y} Td ({line}) Tj ET "))
            })
        })
        .collect()
}

const HARBOUR: [&str; 5] = [
    "The harbour wakes before the sun does",
    "and the first boats leave while the",
    "streets behind the docks stay silent",
    "for another hour or so each morning,",
    "until the first nets are carried in.",
];
const MARKET: [&str; 5] = [
    "Markets open later on the high square",
    "where farmers bring fruit and bread",
    "from villages scattered over the hills",
    "that close the valley to the north",
    "and keep the wind out of its streets.",
];
const STATION: [&str; 5] = [
    "Trains arrive at noon with the papers",
    "and the few visitors who come to walk",
    "along the old walls until the evening",
    "bells call everyone back for dinner",
    "in the one inn that has a warm stove.",
];
const THEATRE: [&str; 5] = [
    "The theatre opens its doors at eight",
    "and fills with people from the whole",
    "region who talk until the lights are",
    "dimmed and the first actor walks in",
    "to tell them what the play is about.",
];

#[test]
fn three_columns_of_text_are_read_one_after_the_other() {
    let stream = side_by_side(
        8.0,
        &[(54.0, &HARBOUR), (226.0, &MARKET), (398.0, &STATION)],
    );
    let pages = extract_stream(stream.as_bytes());
    assert_eq!(
        block_texts(&pages),
        [HARBOUR, MARKET, STATION].map(|lines| lines.join("\n"))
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
fn columns_of_an_invisible_ocr_layer_are_read_one_after_the_other() {
    let stream = side_by_side(6.0, &[(54.0, &HARBOUR), (226.0, &MARKET)]);
    let pages = extract_scan(&stream.replace("/F1", "3 Tr /F3"));
    assert_eq!(
        block_texts(&pages),
        [HARBOUR, MARKET].map(|lines| lines.join("\n"))
    );
}

#[test]
fn four_columns_of_text_are_read_one_after_the_other() {
    let stream = side_by_side(
        6.0,
        &[
            (54.0, &HARBOUR),
            (182.0, &MARKET),
            (310.0, &STATION),
            (438.0, &THEATRE),
        ],
    );
    let pages = extract_stream(stream.as_bytes());
    assert_eq!(
        block_texts(&pages),
        [HARBOUR, MARKET, STATION, THEATRE].map(|lines| lines.join("\n"))
    );
}

#[test]
fn word_gaps_that_line_up_inside_one_of_two_columns_do_not_split_it() {
    let left = [
        "The harbour wakes before the sun does",
        "and the first boats leave while the",
        "streets behind the docks stay silent",
        "for another hour or so each morning",
        "before the gulls come back to land",
        "and the nets are hung along the pier",
        "where children run between the poles",
        "until the school bell calls them in.",
    ];
    let mut stream = side_by_side(8.0, &[(54.0, &left)]);
    let right = [
        ("Markets open later", "on the high square"),
        ("where farmers come", "with fruit and bread"),
        ("from many villages", "spread over the hills"),
    ];
    for row in 0..left.len() {
        let y = 700.0 - row as f64 * 9.6;
        stream += &match right.get(row) {
            Some((start, end)) => format!(
                "BT /F1 8 Tf 320 {y} Td ({start}) Tj ET BT /F1 8 Tf 397 {y} Td ({end}) Tj ET "
            ),
            None => {
                format!("BT /F1 8 Tf 320 {y} Td (that close the valley to the north side,) Tj ET ")
            }
        };
    }
    let texts = block_texts(&extract_stream(stream.as_bytes()));
    assert!(
        texts.iter().any(|text| text.contains(
            "Markets open later on the high square\nwhere farmers come with fruit and bread"
        )),
        "{texts:?}"
    );
}

#[test]
fn word_spaces_as_wide_as_the_shared_gutter_stay_in_one_column() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td [(left) -510 (side) -510 (has) -510 (text) -470 (and) -510 (more) -510 (words) -510 (here)] TJ \
          0 -12 Td [(left) -510 (side) -510 (has) -510 (text) -470 (so) -510 (more) -510 (words) -510 (fit)] TJ \
          0 -12 Td [(left) -510 (side) -510 (has) -510 (text) -470 (to) -510 (show) -510 (the) -510 (point.)] TJ ET",
    );
    let text = text_of(pages);
    assert!(text.contains("has text and more words here"), "{text}");
    assert!(text.contains("has text to show the point."), "{text}");
}

#[test]
fn justified_word_gaps_that_line_up_are_not_a_gutter() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td (Left one alpha words here) Tj 131 0 Td (and then more words here) Tj \
          -131 -12 Td (Left two betas words here) Tj 136 0 Td (and then more words here) Tj \
          -136 -12 Td (Left six gamma words here) Tj 141 0 Td (and then more words here) Tj ET",
    );
    let text = text_of(pages);
    assert!(
        text.contains("Left one alpha words here and then more words here"),
        "{text}"
    );
    assert!(
        text.contains("Left six gamma words here and then more words here"),
        "{text}"
    );
}

#[test]
fn a_back_of_book_index_is_read_one_column_after_the_other() {
    let left = [
        "abstraction layers, 5, 38",
        "accessor methods, 112",
        "addition operator, 26",
        "aliases for modules, 152",
        "alice.py example, 197-199",
        "arguments, keyword, 134",
        "arithmetic rounding, 26",
        "assertion messages, 210",
    ];
    let right = [
        "bullets in a game, 246-252",
        "collision checks, 268",
        "deleting old bullets, 250",
        "firing more bullets, 249",
        "making larger bullets, 270",
        "settings for bullets, 247",
        "speeding up bullets, 271",
        "buttons that start, 280",
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (l, r)) in left.iter().zip(right).enumerate() {
        let y = 700 - 11 * row;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({l}) Tj 1 0 0 1 300 {y} Tm ({r}) Tj "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let entries: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(entries.len(), left.len() + right.len(), "{entries:?}");
    let expected: Vec<&str> = left.iter().chain(&right).copied().collect();
    assert_eq!(entries, expected);
}

#[test]
fn an_index_set_with_page_numbers_apart_and_offset_columns_is_read_by_column() {
    let left = [
        ("accessibility, ", "59"),
        ("accidental complexity, ", "354"),
        ("accountability, ", "61"),
        ("achievability, ", "60"),
        ("ACID transactions, ", "132"),
        ("adaptability, ", "62"),
        ("administrators (network), ", "129"),
        ("ADR-tools, ", "285"),
    ];
    let right = [
        ("Ambulance pattern, ", "312"),
        ("analyzability, ", "62"),
        ("animations provided by tools, ", "321"),
        ("Apache Camel, ", "186"),
        ("Apache Ignite, ", "213"),
        ("Apache Kafka, ", "146"),
        ("Apache ODE, ", "186"),
        ("Apache Zookeeper, ", "157"),
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, ((lt, lp), (rt, rp))) in left.iter().zip(right).enumerate() {
        let y = 400.0 - 10.8 * row as f64;
        let side = y + 2.5;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm [({lt}) -20 ({lp})] TJ 1 0 0 1 260 {side} Tm [({rt}) -20 ({rp})] TJ "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let text = text_of(pages);
    let position = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} in {text}"))
    };
    assert!(
        position("ADR-tools") < position("Ambulance pattern"),
        "{text}"
    );
}

#[test]
fn an_index_entry_whose_page_number_wraps_onto_an_indented_line_stays_one_block() {
    let left: [(f64, &str); 8] = [
        (72.0, "alternative constructor for, 251"),
        (72.0, "classmethod vs. staticmethod decorators,"),
        (84.0, "252"),
        (72.0, "formatted displays, 253"),
        (72.0, "functional, 32, 49, 62, 75, 108,"),
        (84.0, "110"),
        (72.0, "overriding class attributes, 267"),
        (72.0, "private attributes, 262"),
    ];
    let right = [
        "Ambulance pattern, 312",
        "analyzability, 62",
        "animations provided by tools, 321",
        "Apache Camel, 186",
        "Apache Ignite, 213",
        "Apache Kafka, 146",
        "Apache ODE, 186",
        "Apache Zookeeper, 157",
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, ((x, entry), other)) in left.iter().zip(right).enumerate() {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "1 0 0 1 {x} {y} Tm ({entry}) Tj 1 0 0 1 300 {y} Tm ({other}) Tj "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert!(
        blocks.contains(&"classmethod vs. staticmethod decorators,\n252"),
        "{blocks:?}"
    );
    assert!(blocks.contains(&"formatted displays, 253"), "{blocks:?}");
    assert!(
        blocks.contains(&"functional, 32, 49, 62, 75, 108,\n110"),
        "{blocks:?}"
    );
}

#[test]
fn an_index_set_in_three_columns_is_read_one_column_after_the_other() {
    let columns = [
        [
            "checklists for it, 484",
            "coding standards, 483",
            "comparison of kinds, 495",
            "costs of defects, 490",
            "egos of programmers, 490",
            "formal inspections, 491",
        ],
        [
            "definition of terms, 485",
            "layout with braces, 738",
            "nested too deeply, 333",
            "rewriting a routine, 437",
            "testing by units, 512",
            "tracing with a log, 523",
        ],
        [
            "Pareto Principle, 592",
            "passing parameters, 333",
            "patterns of design, 103",
            "peer reviews, 480",
            "performance goals, 587",
            "pointers to nothing, 323",
        ],
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for row in 0..6 {
        let y = 700.0 - 10.8 * row as f64;
        for (column, entries) in columns.iter().enumerate() {
            let x = 72.0 + 142.0 * column as f64;
            stream.push_str(&format!("1 0 0 1 {x} {y} Tm ({}) Tj ", entries[row]));
        }
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    let expected: Vec<&str> = columns.iter().flatten().copied().collect();
    assert_eq!(blocks, expected);
}

#[test]
fn an_index_column_full_of_cross_references_is_still_split_from_its_neighbour() {
    let first: [(f64, &str); 10] = [
        (72.0, "objects, 85"),
        (80.0, "classes and, 86"),
        (80.0, "identifying, 88. See"),
        (88.0, "also inheritance"),
        (72.0, "offensive programming, 206"),
        (72.0, "operating systems"),
        (80.0, "costs of, 590. See"),
        (88.0, "also performance"),
        (72.0, "optimization, 840"),
        (72.0, "oracles, software, 851"),
    ];
    let second = [
        "definition of, 485",
        "layout with braces, 738",
        "nested too deeply, 333",
        "rewriting a loop, 437",
        "testing by units, 512",
        "timing of runs, 515",
        "tracing with a log, 523",
        "tuning for speed, 587",
        "typing of names, 590",
        "unrolling of loops, 618",
    ];
    let third = [
        "Pareto Principle, 592",
        "passing parameters, 333",
        "patterns of design, 103",
        "peer reviews, 480",
        "performance goals, 587",
        "pointers to data, 323",
        "portability of code, 98",
        "postconditions, 221",
        "precedence of signs, 734",
        "preconditions, 221",
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, ((x, entry), (middle, last))) in
        first.iter().zip(second.iter().zip(third)).enumerate()
    {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "1 0 0 1 {x} {y} Tm ({entry}) Tj 1 0 0 1 214 {y} Tm ({middle}) Tj 1 0 0 1 356 {y} Tm ({last}) Tj "
        ));
    }
    stream.push_str("ET");
    let text = extract_stream(stream.as_bytes())[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(
        at("oracles, software, 851") < at("definition of, 485"),
        "{text}"
    );
    assert!(
        at("unrolling of loops, 618") < at("Pareto Principle, 592"),
        "{text}"
    );
}

#[test]
fn an_index_whose_letters_are_kerned_apart_is_still_read_by_column() {
    let left = [
        "abstract classes, 86",
        "access routines, 340",
        "accuracy of numbers, 464",
        "Ada, a language, 63",
        "adaptability, 464",
        "aliasing of names, 336",
    ];
    let right = [
        "parameters by name, 179",
        "parentheses, extra, 737",
        "Pareto Principle, 592",
        "passing parameters, 333",
        "patterns of design, 103",
        "peer reviews, 480",
    ];
    let kerned = |entry: &str| {
        entry
            .chars()
            .map(|ch| format!("({ch})"))
            .collect::<Vec<_>>()
            .join(" 12 ")
    };
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (entry, other)) in left.iter().zip(right).enumerate() {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({entry}) Tj 1 0 0 1 300 {y} Tm [{}] TJ ",
            kerned(other)
        ));
    }
    stream.push_str("ET");
    let text = extract_stream(stream.as_bytes())[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(
        at("aliasing of names, 336") < at("parameters by name, 179"),
        "{text}"
    );
}

#[test]
fn an_index_entry_keeps_its_wrapped_page_number_set_in_another_font() {
    let left: [(&str, f64, f64, &str); 10] = [
        ("F1", 9.0, 72.0, "special characters, 211"),
        ("F1", 9.0, 72.0, "specification, architectural, 43"),
        ("F3", 7.5, 72.0, "functional, 32, 49, 62, 75, 108,"),
        ("F1", 9.0, 84.0, "110"),
        ("F1", 9.0, 72.0, "interface of a module, 75"),
        ("F2", 11.0, 72.0, "T"),
        ("F1", 9.0, 72.0, "tables of decisions, 12"),
        ("F1", 9.0, 72.0, "technical debt, 14, 210"),
        ("F1", 9.0, 72.0, "technology radar, 305"),
        ("F1", 9.0, 72.0, "testability of parts, 81"),
    ];
    let right = [
        "Ambulance pattern, 312",
        "analyzability, 62",
        "animations provided by tools, 321",
        "Apache Camel, 186",
        "Apache Ignite, 213",
        "Apache Kafka, 146",
        "Apache ODE, 186",
        "Apache Zookeeper, 157",
        "application services, 131",
        "architecture by teams, 94",
    ];
    let mut stream = String::from("BT ");
    for (row, ((font, size, x, entry), other)) in left.iter().zip(right).enumerate() {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "/{font} {size} Tf 1 0 0 1 {x} {y} Tm ({entry}) Tj /F1 9 Tf 1 0 0 1 320 {y} Tm ({other}) Tj "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert!(
        blocks.contains(&"functional, 32, 49, 62, 75, 108,\n110"),
        "{blocks:?}"
    );
    assert!(blocks.contains(&"interface of a module, 75"), "{blocks:?}");
    assert!(blocks.contains(&"T"), "{blocks:?}");
}

#[test]
fn equations_side_by_side_ending_in_small_numbers_are_not_an_index() {
    let rows = [
        ("R1: A + B -> C, 1", "R5: A + D -> B, 2"),
        ("R2: A + C -> D, 2", "R6: B + C -> A, 1"),
        ("R3: B + C -> A, 1", "R7: C + D -> B, 2"),
        ("R4: C + D -> B, 2", "R8: D + A -> C, 1"),
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (left, right)) in rows.iter().enumerate() {
        let y = 700 - 11 * row;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({left}) Tj 1 0 0 1 200 {y} Tm ({right}) Tj "
        ));
    }
    stream.push_str("ET");
    let blocks: Vec<String> = extract_stream(stream.as_bytes())[0]
        .iter()
        .map(|block| block.text.clone())
        .collect();
    assert!(
        blocks.iter().all(|block| !block.starts_with("R5")),
        "{blocks:?}"
    );
}

#[test]
fn a_table_whose_rows_end_in_figures_is_not_read_as_an_index() {
    let rows = [
        ("ADDPS x,x", "1 3 0.5"),
        ("ANDPS x,x", "1 1 0.33"),
        ("CMPPS x,x", "1 4 0.5"),
        ("DIVPS x,x", "1 11 4"),
        ("MAXPS x,x", "1 4 1"),
        ("MULPS x,x", "1 4 0.5"),
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (name, figures)) in rows.iter().enumerate() {
        let y = 700 - 11 * row;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({name}) Tj 1 0 0 1 300 {y} Tm ({figures}) Tj "
        ));
    }
    stream.push_str("ET");
    let text = text_of(extract_stream(stream.as_bytes()));
    assert!(
        text.replace(" | ", " ").contains("ADDPS x,x 1 3 0.5"),
        "{text}"
    );
}

#[test]
fn table_rows_are_not_mistaken_for_columns() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td (Alpha row label one) Tj 191 0 Td (Bravo value with five words) Tj \
          -191 -12 Td (Charlie row label two) Tj 191 0 Td (Delta value with five words) Tj \
          -191 -12 Td (Echo row label three) Tj 191 0 Td (Foxtrot value with four) Tj \
          -191 -12 Td (Golf row label four) Tj 191 0 Td (Hotel value with four) Tj ET",
    );
    let text = text_of(pages).replace(" | ", " ");
    assert!(
        text.contains("Alpha row label one Bravo value with five words"),
        "{text}"
    );
    assert!(
        text.contains("Golf row label four Hotel value with four"),
        "{text}"
    );
}

#[test]
fn tightly_tracked_words_keep_their_spaces() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(A)12 (n)-200 (ol)20 (d)-200 (c)15 (a)20 (t)-200 (t)15 (oo)20 (k)-200 (i)10 (t)-200 (h)10 (ome)] TJ ET",
    );
    assert_eq!(text_of(pages), "An old cat took it home");
}

#[test]
fn whole_words_set_close_by_justification_keep_their_spaces() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(The)-170 (discipline)-170 (of)-170 (data)-170 (abstraction)] TJ ET",
    );
    assert_eq!(text_of(pages), "The discipline of data abstraction");
}

#[test]
fn justified_gaps_straddling_the_word_threshold_keep_kerning() {
    let pages = extract_stream(
        b"BT /F1 9.9626 Tf 54 700 Td \
          [(The)-200(tie-breaking)-199(strate)15(gy)-200(using)-200(the)-199(perfect)-200(heuristic)] TJ ET",
    );
    assert_eq!(
        text_of(pages),
        "The tie-breaking strategy using the perfect heuristic"
    );
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td [(Provi)-150(de)-200(simple)-199(classes)-200(here)] TJ ET",
    );
    assert_eq!(text_of(pages), "Provide simple classes here");
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td [(The)-171(guides)-199(and)-199(the)-200(examples)] TJ ET",
    );
    assert_eq!(text_of(pages), "The guides and the examples");
}

#[test]
fn invisible_text_positions_do_not_imply_typesetting_adjustments() {
    let pages =
        extract_scan("BT /F1 10 Tf 3 Tr 40 700 Td [(value)-200(ABCD)-199(EFGH)-200(here)] TJ ET");
    assert_eq!(text_of(pages), "value ABCDEFGH here");
    let pages = extract_page_with_resources(
        image_resources,
        b"q 612 0 0 792 0 0 cm /Im1 Do Q \
          BT /F1 10 Tf 3 Tr 40 700 Td [(here )268(now)] TJ ET",
    );
    assert_eq!(text_of(pages), "here now");
}

#[test]
fn kerned_citations_keep_the_narrow_spaces_between_names_and_years() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(2001;)-195(Taylor)40(,)-195(V)25(ale,)-195(and)-196(Morris)-195(2007.)-195(We)-195(now)-196(see)] TJ ET",
    );
    assert_eq!(
        text_of(pages),
        "2001; Taylor, Vale, and Morris 2007. We now see"
    );
}

#[test]
fn a_close_gap_inside_a_word_of_a_wider_set_line_is_not_a_space() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td \
          [(Provi)-150 (de)-300 (simple)-300 (classes)-300 (here)] TJ ET",
    );
    assert_eq!(text_of(pages), "Provide simple classes here");
}

#[test]
fn letters_drawn_one_by_one_with_even_gaps_stay_one_word() {
    let pages =
        extract_stream(b"BT /F1 10 Tf 40 700 Td [(w)-150 (o)-150 (r)-150 (d)-150 (s)] TJ ET");
    assert_eq!(text_of(pages), "words");
}

#[test]
fn single_wide_gap_line_is_not_split_into_columns() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 40 700 Td (Some words on the left.) Tj 280 0 Td (Some words on the right.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
    assert_eq!(
        pages[0][0].text,
        "Some words on the left. Some words on the right."
    );
}

#[test]
fn audit_snapshot_preserve_existing_ocr_text() {
    assert_eq!(
        text_of(extract_scan(
            "BT /F1 12 Tf 3 Tr 40 700 Td (existing OCR text) Tj ET"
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
    assert_eq!(pages[0][0].bbox.unwrap().2, 64.0);
}

#[test]
fn actualtext_survives_nested_content_and_preserves_text_advance() {
    let input = b"BT /F1 12 Tf 40 700 Td /Span << /ActualText (AB) >> BDC (a) Tj /Span BMC (b) Tj EMC EMC (c) Tj ET";
    let pages = extract_stream(input);
    assert_eq!(pages[0][0].bbox.unwrap().2, 58.0);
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
    let error = crate::extract_document_bundle(path, Some("wrong"), 1).unwrap_err();
    assert!(matches!(error, Error::WrongPassword), "{error}");
    let pages = crate::extract_document_bundle(path, Some("123456"), 1).unwrap();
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
fn text_after_an_inline_image_is_extracted() {
    let mut stream = b"BT /F1 12 Tf 40 700 Td (Before the image.) Tj ET\n".to_vec();
    stream.extend_from_slice(b"q 100 0 0 2 40 650 cm BI /IM true /W 1 /H 1 /BPC 1 ID ");
    stream.extend_from_slice(&[0x00, 0xff, b'E', b'I', 0x0a, b')']);
    stream.extend_from_slice(b"\nEI Q\nBT /F1 12 Tf 40 600 Td (After the image.) Tj ET");
    assert_eq!(
        text_of(extract_stream(&stream)),
        "Before the image.\nAfter the image."
    );
}

#[test]
fn rules_painted_with_an_image_of_one_pixel_draw_a_table() {
    let rule = |width: f64, height: f64, x: f64, y: f64| {
        format!("q {width} 0 0 {height} {x} {y} cm BI /IM true /W 1 /H 1 /BPC 1 ID \0 EI Q\n")
    };
    let mut stream = String::new();
    for y in [640.0, 660.0, 680.0, 700.0] {
        stream += &rule(300.0, 0.5, 72.0, y);
    }
    for x in [72.0, 172.0, 272.0, 372.0] {
        stream += &rule(0.5, 60.0, x, 640.0);
    }
    let rows = [
        ["Name", "Qty", "Price"],
        ["Apple", "3", "1.20"],
        ["Pear", "5", "0.90"],
    ];
    for (row, y) in rows.iter().zip([686, 666, 646]) {
        for (cell, x) in row.iter().zip([76, 176, 276]) {
            stream += &format!("BT /F1 10 Tf {x} {y} Td ({cell}) Tj ET\n");
        }
    }

    let grids = table_grids(&extract_stream(stream.as_bytes()));

    assert_eq!(
        grids,
        [rows.map(|row| row.map(str::to_string).to_vec()).to_vec()]
    );
}

#[test]
fn inline_image_markers_inside_strings_are_text() {
    assert_eq!(
        text_of(extract_stream(
            b"BT /F1 12 Tf 40 700 Td (BI ID EI) Tj 0 -20 Td (Next line.) Tj ET"
        )),
        "BI ID EI\nNext line."
    );
}

fn table_grids(pages: &[Vec<oximd_core::StructuredBlockRecord>]) -> Vec<Vec<Vec<String>>> {
    pages
        .iter()
        .flatten()
        .filter_map(|block| block.table_grid.clone())
        .collect()
}

const RULED_TABLE: &[u8] = b"BT /F1 10 Tf 72 730 Td (Prices this week.) Tj ET
0.5 w 72 640 300 60 re S
72 680 m 372 680 l 72 660 m 372 660 l S
171.75 640 0.5 60 re f 271.75 640 0.5 60 re f
BT /F1 10 Tf 76 686 Td (Name) Tj 100 0 Td (Qty) Tj 100 0 Td (Price) Tj ET
BT /F1 10 Tf 76 666 Td (Apple) Tj 100 0 Td (3) Tj 100 0 Td (1.20) Tj ET
BT /F1 10 Tf 76 646 Td (Pear) Tj 100 0 Td (5) Tj 100 0 Td (0.80) Tj ET
BT /F1 10 Tf 72 610 Td (Prices change daily.) Tj ET";

#[test]
fn ruled_grid_becomes_a_table_in_reading_order() {
    let pages = extract_stream(RULED_TABLE);
    let grid = |rows: &[[&str; 3]]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.to_string()).collect())
            .collect()
    };
    assert_eq!(
        table_grids(&pages),
        vec![grid(&[
            ["Name", "Qty", "Price"],
            ["Apple", "3", "1.20"],
            ["Pear", "5", "0.80"],
        ])]
    );
    let texts: Vec<String> = pages[0].iter().map(|block| block.text.clone()).collect();
    assert_eq!(texts.first().map(String::as_str), Some("Prices this week."));
    assert_eq!(
        texts.last().map(String::as_str),
        Some("Prices change daily.")
    );
    assert_eq!(texts.len(), 3);
}

#[test]
fn framed_text_box_is_not_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 72 680 m 372 680 l S
BT /F1 10 Tf 80 686 Td (Note) Tj ET
BT /F1 10 Tf 80 660 Td (Keep the receipt until the warranty ends.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn bar_chart_is_not_a_table() {
    let pages = extract_stream(
        b"72 600 m 372 600 l S 72 600 m 72 700 l S
100 600 30 80 re f 160 600 30 40 re f 220 600 30 60 re f
BT /F1 10 Tf 105 685 Td (80) Tj 60 -40 Td (40) Tj 60 20 Td (60) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn shaded_rows_and_column_rules_form_a_table() {
    let pages = extract_stream(
        b"0.9 g 72 680 300 20 re f 72 640 300 20 re f 0 g
0.25 w 172 700 m 172 620 l S 272 700 m 272 620 l S
BT /F1 10 Tf 76 686 Td (Region) Tj 100 0 Td (Sites) Tj 100 0 Td (Staff) Tj ET
BT /F1 10 Tf 76 666 Td (North) Tj 100 0 Td (12) Tj 100 0 Td (340) Tj ET
BT /F1 10 Tf 76 646 Td (South) Tj 100 0 Td (9) Tj 100 0 Td (215) Tj ET
BT /F1 10 Tf 76 626 Td (East) Tj 100 0 Td (4) Tj 100 0 Td (88) Tj ET",
    );
    let grids = table_grids(&pages);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].len(), 4);
    assert_eq!(grids[0][3], vec!["East", "4", "88"]);
}

#[test]
fn bar_chart_with_value_labels_inside_the_plot_is_not_a_table() {
    let pages = extract_stream(
        b"72 600 m 372 600 l S 72 600 m 72 700 l S
100 600 30 80 re f 130 600 30 40 re f 160 600 30 60 re f 190 600 30 20 re f
BT /F1 8 Tf 105 683 Td (80) Tj 30 -40 Td (40) Tj 30 20 Td (60) Tj 30 -40 Td (20) Tj ET
BT /F1 8 Tf 100 590 Td (Q1) Tj 30 0 Td (Q2) Tj 30 0 Td (Q3) Tj 30 0 Td (Q4) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

pub(super) fn single_page_document(
    resources: impl FnOnce(&mut Document) -> lopdf::Dictionary,
    content: &[u8],
) -> (Document, lopdf::ObjectId) {
    let mut doc = Document::with_version("1.7");
    let resources = resources(&mut doc);
    let pages = doc.new_object_id();
    let contents = doc.add_object(Stream::new(dictionary! {}, content.to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => contents,
        "Resources" => resources, "MediaBox" => rect([0, 0, 612, 792]),
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] },
        ),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    (doc, page)
}

fn extract_page_with_resources(
    resources: impl FnOnce(&mut Document) -> lopdf::Dictionary,
    content: &[u8],
) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
    extract_saved(single_page_document(resources, content).0, 1)
}

fn signals_of(
    resources: impl FnOnce(&mut Document) -> lopdf::Dictionary,
    content: &[u8],
) -> crate::PageExtractSignals {
    let (doc, page) = single_page_document(resources, content);
    crate::extract::measure_page_signals(&doc, page, &Default::default()).unwrap()
}

pub(super) fn image_resources(doc: &mut Document) -> lopdf::Dictionary {
    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        vec![0],
    ));
    dictionary! {
        "Font" => dictionary! { "F1" => helvetica() },
        "XObject" => dictionary! { "Im1" => image },
    }
}

pub(super) fn helvetica() -> lopdf::Dictionary {
    dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    }
}

fn page_with_code_in_a_text_font(more: &str) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
    let font = |name: &str| {
        let widths: Vec<Object> = (0..95).map(|code| (300 + code * 37 % 400).into()).collect();
        dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name,
            "Encoding" => "WinAnsiEncoding", "FirstChar" => 32, "LastChar" => 126,
            "Widths" => widths,
        }
    };
    let line = |font: &str, y: i32, text: &str| {
        format!("BT /{font} 3 Tf 1 0 0 1 40 {y} Tm ({text}) Tj ET\n")
    };
    let prose = (0..60).map(|row| {
        line(
            "F1",
            780 - row * 4,
            "Each routine keeps one decision to itself, and the rest of the program never learns it.",
        )
    });
    let code = (0..110).map(|row| {
        let text = if row % 2 == 0 {
            "if slices.size > 0 {"
        } else {
            "update_sales_data()"
        };
        line("F2", 530 - row * 4, text)
    });
    let mut content: String = prose.chain(code).collect();
    content.push_str(more);
    extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => font("Georgia"), "F2" => font("LiberationSerif-Bold"),
                    "F3" => font("Georgia-Bold"),
                },
            }
        },
        content.as_bytes(),
    )
}

#[test]
fn the_font_most_code_is_written_in_is_the_code_font_whatever_its_widths() {
    let pages =
        page_with_code_in_a_text_font("BT /F2 3 Tf 40 82 Td [(siz )290(e_t)-300(count;)] TJ ET");

    let spans = || {
        pages[0]
            .iter()
            .flat_map(|block| &block.lines)
            .flat_map(|line| &line.spans)
    };
    assert!(spans().any(|span| span.text.contains("sales")));
    assert!(pages[0].iter().any(|b| b.text.contains("size_t count;")));
    for span in spans().filter(|span| !span.text.trim().is_empty()) {
        assert_eq!(
            span.is_monospace,
            !span.text.contains("routine"),
            "{}",
            span.text
        );
    }
}

#[test]
fn a_title_set_in_the_family_of_the_code_is_no_code() {
    let pages = page_with_code_in_a_text_font(
        "BT /F2 4 Tf 1 0 0 1 40 74 Tm (A Small Experiment) Tj ET \
         BT /F2 4 Tf 1 0 0 1 40 58 Tm ($ find . | sort -n) Tj ET \
         BT /F3 4 Tf 1 0 0 1 40 42 Tm (How the ) Tj /F2 4 Tf (sorting) Tj /F3 4 Tf ( goes) Tj ET",
    );
    let set_as_code = |text: &str| {
        pages[0]
            .iter()
            .flat_map(|block| &block.lines)
            .flat_map(|line| &line.spans)
            .find(|span| span.text.contains(text))
            .map(|span| span.is_monospace)
    };
    assert_eq!(set_as_code("Experiment"), Some(false));
    assert_eq!(set_as_code("find"), Some(true));
    assert_eq!(set_as_code("sorting"), Some(true));
    assert_eq!(set_as_code("update_sales_data"), Some(true));
}

fn labelled_axes_form() -> Stream {
    Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => rect([0, 0, 230, 180]),
            "Resources" => dictionary! { "Font" => dictionary! { "F9" => helvetica() } },
        },
        b"40 30 150 120 re S \
          BT /F9 10 Tf 42 16 Td (10) Tj 11 4 Td /F9 7 Tf (1) Tj ET \
          BT /F9 10 Tf 108 16 Td (10) Tj 11 4 Td /F9 7 Tf (2) Tj ET \
          BT /F9 10 Tf 174 16 Td (10) Tj 11 4 Td /F9 7 Tf (3) Tj ET \
          BT /F9 10 Tf 94 3 Td (Time) Tj ET \
          BT /F9 10 Tf 22 30 Td (20) Tj ET \
          BT /F9 10 Tf 22 90 Td (40) Tj ET \
          BT /F9 10 Tf 22 148 Td (60) Tj ET \
          BT /F9 10 Tf 0 1 -1 0 12 56 Tm (Volume) Tj ET \
          BT /F9 12 Tf 48 166 Td (Recorded samples) Tj ET \
          BT /F9 10 Tf 154 120 Td (Control) Tj ET"
            .to_vec(),
    )
}

#[test]
fn drawn_labels_are_grouped_only_within_their_graphics_scope() {
    let labels = "BT /F1 10 Tf 146 614 Td (A) Tj ET BT /F1 10 Tf 90 510 Td (B) Tj ET BT /F1 10 Tf 200 510 Td (C) Tj ET BT /F1 10 Tf 150 557 Td (D) Tj ET";
    let points = labels.replace("(A)", "([0,1])").replace("(B)", "([1,0])");
    let triangle = "150 610 m 100 520 l 200 520 l h S";
    for (labels, path, expected) in [
        (points.as_str(), triangle, true),
        (points.as_str(), "100 520 100 90 re S", false),
        (labels, triangle, false),
    ] {
        let pages = extract_stream(format!("q q {labels} {path} Q Q").as_bytes());
        assert_eq!(
            pages[0].iter().any(|b| b.text.contains(" · C · D")),
            expected
        );
    }
}

#[test]
fn vector_form_uses_page_and_form_transformations() {
    let (doc, _) = single_page_document(
        |doc| {
            let mut form = labelled_axes_form();
            form.dict.set(
                "Matrix",
                vec![1.into(), 0.into(), 0.into(), 1.into(), 10.into(), 0.into()],
            );
            dictionary! {"XObject"=>dictionary!{"Plot"=>doc.add_object(form)}}
        },
        b"q 2 0 0 2 50 300 cm /Plot Do Q",
    );
    let doc = with_saved(doc, |path| {
        crate::extract::extract_document(path, None, 1).unwrap()
    });
    let signal = &doc.pages[0].signals;
    assert_eq!(signal.vector_forms, [(70., 132., 530., 492.)]);
    assert!(signal.images.is_empty());
}

#[test]
fn a_mark_reaches_only_as_far_as_the_clip_lets_it_show() {
    let (doc, _) = single_page_document(
        |_| dictionary! {},
        b"q 100 600 50 40 re W n 0 620 m 500 620 l S 300 300 9 9 re f Q 10 10 20 20 re f",
    );
    let doc = with_saved(doc, |path| {
        crate::extract::extract_document(path, None, 1).unwrap()
    });
    let marks = doc.pages[0].signals.marks.iter().map(|mark| mark.bbox);
    assert_eq!(
        marks.collect::<Vec<_>>(),
        [(100., 172., 150., 172.), (10., 762., 30., 782.)]
    );
}

#[test]
fn letters_that_the_clip_hides_are_not_text_of_the_page() {
    let page = text_of(extract_stream(
        b"q 100 600 200 40 re W n \
          BT /F1 10 Tf 110 610 Td (Shown) Tj 0 -60 Td (Cropped away) Tj ET Q \
          BT /F1 10 Tf 110 480 Td (After) Tj ET",
    ));
    assert_eq!(page, "Shown\nAfter");
}

#[test]
fn a_line_is_read_whole_when_the_clip_shows_any_of_it() {
    for (clip, shown, expected) in [
        ("112 613 2 2", "(.) Tj", "."),
        (
            "100 616 300 9",
            "(Only the tops show) Tj",
            "Only the tops show",
        ),
        (
            "100 600 60 40",
            "[(A line that) 0 ( the edge) 0 ( cuts off)] TJ",
            "A line that the edge cuts off",
        ),
        (
            "170 600 300 40",
            "[(A line that) 0 ( starts) 0 ( outside)] TJ",
            "A line that starts outside",
        ),
        (
            "100 600 15 40",
            "(a) Tj /F1 6 Tf 4 Ts (2) Tj /F1 10 Tf 0 Ts ( and more) Tj",
            "a2 and more",
        ),
        (
            "90 600 40 40",
            "0 1 -1 0 110 610 Tm [(A turned) 0 ( line)] TJ",
            "A turned line",
        ),
    ] {
        let stream = format!("q {clip} re W n BT /F1 10 Tf 110 610 Td {shown} ET Q");
        assert_eq!(text_of(extract_stream(stream.as_bytes())), expected);
    }
}

#[test]
fn a_clip_of_curves_reaches_as_far_as_they_bend() {
    for lens in [
        "130 660 170 660 200 600 c 170 540 130 540 100 600 c",
        "150 680 200 600 v 150 520 100 600 y",
    ] {
        let stream = format!(
            "q 100 600 m {lens} W n BT /F1 10 Tf 130 620 Td (In a lens) Tj \
             0 30 Td (Over the lens) Tj ET Q"
        );
        assert_eq!(text_of(extract_stream(stream.as_bytes())), "In a lens");
    }
}

#[test]
fn a_hidden_text_layer_is_read_whatever_the_clip() {
    let page = text_of(extract_scan(
        "q 0 0 1 1 re W n BT /F1 10 Tf 3 Tr 110 610 Td (Words of a scan) Tj ET Q",
    ));
    assert_eq!(page, "Words of a scan");
}

#[test]
fn a_form_shows_only_what_its_box_holds() {
    let pages = extract_page_with_resources(
        |doc| {
            let cropped = Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Form",
                    "BBox" => rect([0, 0, 300, 100]),
                    "Resources" => dictionary! { "Font" => dictionary! { "F9" => helvetica() } },
                },
                b"BT /F9 10 Tf 10 50 Td (Inside) Tj 0 200 Td (Outside) Tj ET".to_vec(),
            );
            dictionary! { "XObject" => dictionary! { "Crop" => doc.add_object(cropped) } }
        },
        b"q 1 0 0 1 50 400 cm /Crop Do Q",
    );
    assert_eq!(text_of(pages), "Inside");
}

#[test]
fn an_arrow_and_a_circle_are_oblique_and_a_box_with_round_corners_is_not() {
    use oximd_core::MarkKind::{Oblique, Straight};

    let (doc, _) = single_page_document(
        |_| dictionary! {},
        b"100 600 m 105 604 l S \
          100 500 m 180 500 l 186 500 192 506 192 512 c 192 540 l 100 540 l h f \
          200 300 m 200 320 220 340 240 340 c S \
          10 10 20 20 re f",
    );
    let doc = with_saved(doc, |path| {
        crate::extract::extract_document(path, None, 1).unwrap()
    });
    let marks = doc.pages[0].signals.marks.iter().map(|mark| mark.kind);
    assert_eq!(
        marks.collect::<Vec<_>>(),
        [Oblique, Straight, Oblique, Straight]
    );
}

#[test]
fn plot_labels_are_not_recreated_outside_the_crop() {
    let pages = extract_page_with_resources(
        |doc| dictionary! { "XObject" => dictionary! { "Plot" => doc.add_object(labelled_axes_form()) } },
        b"q 1 0 0 1 500 490 cm /Plot Do Q",
    );
    assert!(
        pages[0]
            .iter()
            .all(|b| b.role != Some(BlockRole::FigureText))
    );
    let text = text_of(pages);
    assert!(!text.contains("Control"));
    assert!(text.contains("Time"));
}

#[test]
fn a_plots_axes_keep_their_ticks_and_do_not_interrupt_the_body() {
    let form = labelled_axes_form();
    let pages = extract_page_with_resources(
        |doc| dictionary! { "Font" => dictionary! { "F9" => helvetica() }, "XObject" => dictionary! { "Plot" => doc.add_object(form) } },
        b"q 1 0 0 1 58 490 cm /Plot Do Q \
          BT /F9 11 Tf 55 462 Td (Figure 1: Volume over time) Tj ET \
          BT /F9 11 Tf 55 426 Td (This paragraph continues after the chart.) Tj ET",
    );
    let blocks = &pages[0];
    let plot = blocks
        .iter()
        .position(|b| b.role == Some(BlockRole::FigureText))
        .expect("plot labels");
    assert!(
        blocks[plot].text.contains("Time: 10¹, 10², 10³"),
        "{:?}",
        blocks[plot].text
    );
    assert!(blocks[plot].text.contains("Volume: 20, 40, 60"));
    assert!(blocks[plot].text.contains("Recorded samples"));
    assert!(blocks[plot].text.contains("Control"));
    assert!(blocks[plot + 1].text.starts_with("Figure 1:"));
    assert_eq!(
        blocks.last().unwrap().text,
        "This paragraph continues after the chart."
    );
    assert!(blocks.iter().all(|b| b.lines_in_step()));
}

#[test]
fn form_xobject_uses_its_own_fonts_and_matrix() {
    let form = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => rect([0, 0, 300, 800]),
            "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 100.into(), 0.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F9" => helvetica() } },
        },
        b"BT /F9 12 Tf 0 700 Td (Inside the form.) Tj ET".to_vec(),
    );
    let pages = extract_page_with_resources(
        |doc| dictionary! { "XObject" => dictionary! { "Fm1" => doc.add_object(form) } },
        b"q /Fm1 Do Q",
    );
    let record = &pages[0][0];
    assert_eq!(record.text, "Inside the form.");
    assert_eq!(record.bbox.map(|bbox| bbox.0), Some(100.0));
}

#[test]
fn a_form_that_draws_itself_is_drawn_once() {
    let pages = extract_page_with_resources(
        |doc| {
            let id = doc.new_object_id();
            let mut body = b"BT /F9 12 Tf 72 700 Td (Drawn once.) Tj ET ".to_vec();
            body.extend(b"/Self Do ".repeat(100));
            let form = Stream::new(
                dictionary! {
                    "Type" => "XObject", "Subtype" => "Form",
                    "BBox" => rect([0, 0, 600, 800]),
                    "Resources" => dictionary! {
                        "Font" => dictionary! { "F9" => helvetica() },
                        "XObject" => dictionary! { "Self" => Object::Reference(id) },
                    },
                },
                body,
            );
            doc.objects.insert(id, Object::Stream(form));
            dictionary! { "XObject" => dictionary! { "Self" => Object::Reference(id) } }
        },
        b"/Self Do",
    );
    assert_eq!(text_of(pages), "Drawn once.");
}

#[test]
fn missing_xobject_does_not_lose_the_page() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! { "F1" => helvetica() },
                "XObject" => dictionary! { "Gone" => Object::Reference((999, 0)) },
            }
        },
        b"/Gone Do BT /F1 12 Tf 72 700 Td (Still here.) Tj ET",
    );
    assert_eq!(text_of(pages), "Still here.");
}

#[test]
fn text_matrix_scale_sets_the_font_size() {
    let pages =
        extract_stream(b"BT /F1 1 Tf 12 0 0 12 72 700 Tm [(Ker)-30(ning)-250(works)] TJ ET");
    let record = &pages[0][0];
    assert_eq!(record.text, "Kerning works");
    assert_eq!(record.line_sizes, vec![12.0]);
}

#[test]
fn current_transformation_scale_sets_the_font_size() {
    let pages = extract_stream(b"q 2 0 0 2 0 0 cm BT /F1 5 Tf 36 350 Td (Scaled) Tj ET Q");
    let record = &pages[0][0];
    assert_eq!(record.line_sizes, vec![10.0]);
    assert_eq!(record.bbox.map(|bbox| bbox.3 - bbox.1), Some(10.0));
}

#[test]
fn word_gaps_follow_glyph_geometry_not_space_characters() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (b) Tj 3 Tc (y) Tj 0 Tc -5 Tw (cal ling) Tj 0 Tw ( the) Tj ET",
    );
    assert_eq!(text_of(pages), "by calling the");
}

#[test]
fn a_tj_backstep_can_cancel_a_trailing_space_without_moving_text() {
    let extract = |stream: &[u8]| {
        extract_page_with_resources(
            |_| dictionary! { "Font" => dictionary! { "F1" => helvetica() } },
            stream,
        )
    };
    let pages = extract(b"BT /F1 10 Tf 40 700 Td [(siz )268(e_t)-278(and )40(more)] TJ ET");
    let reference = extract(b"BT /F1 10 Tf 40 700 Td [(siz)-10(e_t)-278(and )40(more)] TJ ET");
    assert_eq!(pages[0][0].text, "size_t and more");
    assert!((pages[0][0].bbox.unwrap().2 - reference[0][0].bbox.unwrap().2).abs() < 0.001);
}

#[test]
fn a_drawn_space_is_judged_by_the_space_of_its_own_font() {
    let mut widths: Vec<lopdf::Object> = vec![400.into(); 91];
    widths[0] = 157.into();
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F7" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type1",
                        "BaseFont" => "Condensed",
                        "FirstChar" => 32,
                        "LastChar" => 122,
                        "Widths" => widths,
                    },
                },
            }
        },
        b"BT /F7 10 Tf 72 700 Td -0.83 Tw (see a warning) Tj ET",
    );
    assert_eq!(text_of(pages), "see a warning");
}

#[test]
fn char_spacing_wide_enough_for_a_word_gap_separates_words() {
    let pages = extract_stream(b"BT /F1 10 Tf 72 700 Td 2.5 Tc (go) Tj ET");
    assert_eq!(text_of(pages), "g o");
}

#[test]
fn type3_widths_are_scaled_by_the_font_matrix() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F3" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type3",
                        "FontMatrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), 0.into()],
                        "FontBBox" => vec![0.into(), 0.into(), 0.into(), 0.into()],
                        "FirstChar" => 97,
                        "LastChar" => 99,
                        "Widths" => vec![0.5.into(), 0.5.into(), 0.5.into()],
                        "Encoding" => dictionary! {
                            "Type" => "Encoding",
                            "Differences" => vec![97.into(), "a".into(), "b".into(), "c".into()],
                        },
                        "CharProcs" => dictionary! {},
                        "Resources" => dictionary! {},
                    },
                },
            }
        },
        b"BT /F3 1 Tf 12 0 0 12 72 700 Tm [(a) 30 (b) 30 (c) -400 (a)] TJ ET",
    );
    assert_eq!(text_of(pages), "abc a");
}

#[test]
fn a_font_drawn_in_pixels_is_sized_by_its_letters() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F3" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type3",
                        "FontMatrix" => vec![1.into(), 0.into(), 0.into(), (-1).into(), 0.into(), 0.into()],
                        "FontBBox" => vec![0.into(), 0.into(), 0.into(), 0.into()],
                        "FirstChar" => 82,
                        "LastChar" => 116,
                        "Widths" => vec![Object::Integer(40); 35],
                        "Encoding" => dictionary! {
                            "Type" => "Encoding",
                            "BaseEncoding" => "WinAnsiEncoding",
                        },
                        "CharProcs" => dictionary! {},
                        "Resources" => dictionary! {},
                    },
                },
            }
        },
        b"BT /F3 0.12 Tf 72 700 Td [(Rep) -3333 (ort) -25000 (of)] TJ ET",
    );
    assert_eq!(text_of(pages), "Report of");
}

#[test]
fn a_drawn_sign_of_its_own_font_keeps_the_size_it_is_set_in() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => helvetica(),
                    "F3" => dictionary! {
                        "Type" => "Font",
                        "Subtype" => "Type3",
                        "FontMatrix" => vec![0.0285.into(), 0.into(), 0.into(), (-0.0285).into(), 0.into(), 0.into()],
                        "FontBBox" => vec![3.into(), (-25).into(), 29.into(), 0.into()],
                        "FirstChar" => 0,
                        "LastChar" => 0,
                        "Widths" => vec![Object::Integer(32)],
                        "CharProcs" => dictionary! {},
                        "Resources" => dictionary! {},
                    },
                },
            }
        },
        b"BT /F1 8 Tf 72 700 Td (62 length = ) Tj /F3 8 Tf (\x00) Tj /F1 8 Tf (recv_line) Tj ET",
    );
    let sizes: Vec<f64> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .map(|span| span.size)
        .collect();
    assert!(
        sizes.iter().all(|size| (size - 8.0).abs() < 0.05),
        "{sizes:?}"
    );
}

#[test]
fn a_subscript_is_measured_from_the_letter_it_is_set_on() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (The cost q) Tj /F1 5 Tf 2.7 Ts (i) Tj /F1 10 Tf 0 Ts ( of r) Tj \
          /F1 7 Tf -1.5 Ts (w) Tj /F1 10 Tf 0 Ts (, which grows.) Tj ET \
          BT /F1 10 Tf 330 697.5 Td (and the other column goes on.) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert!(
        lines.iter().any(|line| line.contains("of rw, which")),
        "{lines:?}"
    );
}

#[test]
fn a_superscript_after_a_subscript_is_measured_from_the_letter_both_are_set_on() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Returns on investments r) Tj /F1 8 Tf -1.2 Ts (t) Tj \
          4.9 Ts (p) Tj /F1 10 Tf 0 Ts ( and on a new one) Tj ET",
    );
    let lines: Vec<&str> = pages[0]
        .iter()
        .flat_map(|block| &block.lines)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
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
fn text_drawn_inside_a_form_counts_as_native_text() {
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

#[test]
fn tab_and_no_break_space_glyphs_become_plain_spaces() {
    let pages = extract_stream(b"BT /F1 10 Tf 72 700 Td (if\tx\t\tx\xa0=\xa01;) Tj ET");
    assert_eq!(text_of(pages), "if x x = 1;");
}

#[test]
fn ligature_glyphs_decode_to_plain_letters() {
    let pages = extract_page_with_resources(
        |_| {
            dictionary! {
                "Font" => dictionary! {
                    "F1" => dictionary! {
                        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-Roman",
                        "Encoding" => dictionary! {
                            "Type" => "Encoding",
                            "BaseEncoding" => "WinAnsiEncoding",
                            "Differences" => vec![
                                128.into(),
                                Object::Name(b"fi".to_vec()),
                                Object::Name(b"fl".to_vec()),
                                Object::Name(b"uniFB00".to_vec()),
                            ],
                        },
                    },
                },
            }
        },
        b"BT /F1 10 Tf 72 700 Td (\x80nd the \x81ow of e\x82ort) Tj ET",
    );
    assert_eq!(text_of(pages), "find the flow of effort");
}

fn embedded_font(base_font: &str, widths: Vec<Object>) -> lopdf::Dictionary {
    dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base_font,
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 32,
        "Widths" => widths,
    }
}

fn monospace_flags(font: lopdf::Dictionary, text: &[u8]) -> Vec<bool> {
    let mut content = b"BT /F1 9 Tf 72 700 Td (".to_vec();
    content.extend_from_slice(text);
    content.extend_from_slice(b") Tj ET");
    let pages = extract_page_with_resources(
        move |_| dictionary! { "Font" => dictionary! { "F1" => font } },
        &content,
    );
    let block = &pages[0][0];
    block.lines[0]
        .spans
        .iter()
        .map(|span| span.is_monospace)
        .collect()
}

#[test]
fn a_font_whose_glyphs_share_one_width_is_monospace() {
    let widths = (32..127).map(|_| Object::Integer(600)).collect();
    let flags = monospace_flags(embedded_font("ABCDEF+Lexicon", widths), b"def f(x):");
    assert!(!flags.is_empty() && flags.iter().all(|&mono| mono));
}

#[test]
fn a_font_whose_letters_share_one_width_is_monospace_despite_odd_symbols() {
    let widths = (32..256)
        .map(|code| Object::Integer(if code >= 160 { 364 } else { 500 }))
        .collect();
    let flags = monospace_flags(embedded_font("ABCDEF+Lexicon", widths), b"git checkout");
    assert!(!flags.is_empty() && flags.iter().all(|&mono| mono));
}

#[test]
fn a_proportional_font_is_not_monospace() {
    let widths = (32..127)
        .map(|code| Object::Integer(if code == 105 || code == 108 { 278 } else { 556 }))
        .collect();
    let flags = monospace_flags(embedded_font("ABCDEF+Lexicon", widths), b"little");
    assert!(flags.iter().all(|&mono| !mono));
}

#[test]
fn a_fixed_pitch_flag_that_the_widths_deny_is_no_proof_of_code() {
    let varied = (32..127)
        .map(|code| Object::Integer(250 + code % 40 * 10))
        .collect();
    let mut font = embedded_font("ABCDEF+Lexicon", varied);
    font.set("FontDescriptor", dictionary! { "Flags" => 33 });
    let flags = monospace_flags(font, b"Best practices");
    assert!(!flags.is_empty() && flags.iter().all(|&mono| !mono));
}

#[test]
fn a_font_of_formula_signs_is_not_monospace_whatever_its_flags_and_widths_say() {
    let mut font = embedded_font("ABCDEF+CMSY10", vec![Object::Integer(500); 95]);
    font.set("FontDescriptor", dictionary! { "Flags" => 5 });
    let flags = monospace_flags(font, b"* a");
    assert!(!flags.is_empty() && flags.iter().all(|&mono| !mono));
}

#[test]
fn monospace_runs_of_spaces_keep_code_indentation() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 12 TL 72 700 Td (fn main() {) Tj T* (    let x = 1;) Tj T* (}) Tj ET",
    );
    let block = &pages[0][0];
    assert_eq!(block.raw_lines, ["fn main() {", "    let x = 1;", "}"]);
}

#[test]
fn proportional_runs_of_spaces_collapse() {
    let pages = extract_stream(b"BT /F4 10 Tf 72 700 Td (wide    gap) Tj ET");
    assert_eq!(pages[0][0].text, "wide gap");
}

pub(super) fn block_texts(pages: &[Vec<oximd_core::StructuredBlockRecord>]) -> Vec<String> {
    pages[0].iter().map(|block| block.text.clone()).collect()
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
fn indented_code_lines_stay_in_one_block() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (fn main() {) Tj 24 -12 Td (let x = 1;) Tj -24 -12 Td (}) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
}

#[test]
fn syntax_highlighted_bold_code_lines_stay_in_one_block() {
    let pages = extract_stream(
        b"BT /F6 10 Tf 72 700 Td ($ cargo run) Tj /F3 10 Tf 0 -12 Td (   Updating index) Tj           /F6 10 Tf 0 -12 Td (fn main_loop() {) Tj /F3 10 Tf 0 -12 Td (}) Tj ET",
    );
    assert_eq!(block_texts(&pages).len(), 1, "{:?}", block_texts(&pages));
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
fn a_table_with_a_wrapped_header_is_not_mistaken_for_columns() {
    let pages = extract_stream(
        b"BT /F1 10 Tf \
          40 700 Td (Observed returns on the firm's) Tj 240 0 Td (Observed returns on a new investment) Tj \
          -240 -12 Td (portfolio over time) Tj 240 0 Td (for the firm in question) Tj \
          -240 -20 Td (2012 10%) Tj 240 0 Td (7%) Tj \
          -240 -20 Td (2013 6%) Tj 240 0 Td (8%) Tj \
          -240 -20 Td (2014 7%) Tj 240 0 Td (5%) Tj \
          -240 -20 Td (2015 3%) Tj 240 0 Td (2%) Tj ET",
    );
    let text = text_of(pages).replace(" | ", " ");
    assert!(text.contains("2013 6% 8%"), "{text}");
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

#[test]
fn numbered_proportional_code_is_identified_by_the_nested_body() {
    let page = extract_stream(
        b"BT /F1 6 Tf 30 700 Td (1) Tj 0 -10 Td (2) Tj 0 -10 Td (3) Tj 0 -10 Td (4) Tj 0 -10 Td (5) Tj ET \
          BT /F1 9 Tf 50 700 Td (module Test {) Tj 10 -10 Td (scope {) Tj 10 -10 Td (use pkg.part;) Tj \
          -10 -10 Td (}) Tj -10 -10 Td (}) Tj ET"
    );
    assert_eq!(page[0].len(), 1);
    assert_eq!(page[0][0].role, Some(BlockRole::Code));
    assert_eq!(
        page[0][0].raw_lines,
        ["module Test {", "scope {", "use pkg.part;", "}", "}"]
    );
}

#[test]
fn small_sequential_numbers_beside_prose_do_not_imply_code() {
    let page = extract_stream(
        b"BT /F1 6 Tf 30 700 Td (1) Tj 0 -10 Td (2) Tj 0 -10 Td (3) Tj ET \
          BT /F1 9 Tf 50 700 Td (The first term.) Tj 10 -10 Td (The second term.) Tj -10 -10 Td (The third term.) Tj ET"
    );
    assert!(
        page[0]
            .iter()
            .all(|block| block.role != Some(BlockRole::Code))
    );
    assert!(text_of(page).contains("2 The second term."));
}

#[test]
fn numbered_code_keeps_its_columns_when_a_space_moves_the_pen() {
    let page = extract_stream(
        b"BT /F3 10 Tf 40 700 Td (1) Tj 6 Tw ( run() {) Tj \
        0 -12 Td (2) Tj 18 Tw ( start;) Tj \
        0 -12 Td /F1 10 Tf (3) Tj 23 Tw ( work;) Tj \
        0 -12 Td /F3 10 Tf (4) Tj 18 Tw ( end;) Tj \
        0 -12 Td /F1 10 Tf (5) Tj 7 Tw ( }) Tj \
        0 -18 Td 0 Tw (This is the explanation.) Tj ET",
    );
    let listing = &page[0][0];
    assert_eq!(listing.role, Some(BlockRole::Code));
    assert_eq!(
        listing.raw_lines,
        ["1 run() {", "2   start;", "3   work;", "4   end;", "5 }"]
    );
    assert_eq!(page[0][1].text, "This is the explanation.");
}

#[test]
fn aligned_numbers_and_wide_spaces_do_not_make_prose_code() {
    let page = extract_stream(
        b"BT /F1 10 Tf 40 700 Td 12 Tw (1) Tj ( North) Tj \
        0 -12 Td (2) Tj ( East) Tj 0 -12 Td (3) Tj ( West) Tj ET",
    );
    assert!(page[0].iter().all(|b| b.role != Some(BlockRole::Code)));
}

#[test]
fn aligned_fixed_width_data_has_no_nested_code_columns() {
    let page = extract_stream(
        b"BT /F3 10 Tf 40 700 Td 12 Tw (1) Tj ( North) Tj \
        0 -12 Td (2) Tj 13 Tw ( East) Tj 0 -12 Td (3) Tj 12 Tw ( West) Tj ET",
    );
    assert!(page[0].iter().all(|b| b.role != Some(BlockRole::Code)));
}

#[test]
fn a_typeset_algorithm_keeps_its_gutter_scripts_and_nested_body() {
    let pages = extract_stream(
        b"BT /F1 7 Tf 40 700 Td (1:) Tj 0 -12 Td (2:) Tj 0 -12 Td (3:) Tj \
          0 -12 Td (4:) Tj 0 -12 Td (5:) Tj ET \
          BT /F1 10 Tf 53 700 Td (Input: x) Tj 0 -24 Td (while x) Tj \
          10 -12 Td (x := y) Tj /F1 7 Tf -2 Ts (i) Tj 0 Ts \
          /F1 10 Tf -10 -12 Td (z := x) Tj 0 -12 Td (Ordinary prose.) Tj ET",
    );
    let block = &pages[0][0];
    assert_eq!(block.role, Some(BlockRole::Code));
    assert_eq!(
        block.raw_lines,
        [
            "1: Input: x",
            "2:",
            "3: while x",
            "4:   x := y_i",
            "5: z := x"
        ]
    );
    assert!(block.lines.iter().all(|l| l.has_exact_positioned_text()));
    assert_eq!(pages[0][1].text, "Ordinary prose.");
}

#[test]
fn numbered_prose_with_a_nested_item_is_not_an_algorithm() {
    let pages = extract_stream(
        b"BT /F1 7 Tf 40 700 Td (1:) Tj 0 -12 Td (2:) Tj 0 -12 Td (3:) Tj 0 -12 Td (4:) Tj ET \
          BT /F1 10 Tf 53 700 Td (Examples.) Tj 12 -12 Td (A := B.) Tj \
          0 -12 Td (Discussion.) Tj -12 -12 Td (Conclusion.) Tj ET",
    );
    assert!(pages[0].iter().all(|b| b.role != Some(BlockRole::Code)));
}

#[test]
fn a_numbered_listing_uses_the_gutter_to_recover_logical_lines() {
    let pages = extract_stream(
        b"BT /F1 6 Tf 43 700 Td (9) Tj -3 -24 Td (10) Tj 0 -12 Td (11) Tj 0 -12 Td (12) Tj ET \
          BT /F3 10 Tf 60 700 Td (def sum_values\\(first,) Tj \
          0 -12 Td /F1 6 Tf /Span << /ActualText <FEFF21AA> >> BDC (x) Tj EMC \
          /F3 10 Tf 12 0 Td (second\\):) Tj \
          12 -12 Td (return first + second) Tj \
          -24 -24 Td (print\\(sum_values\\(2, 3\\)\\)) Tj ET \
          BT /F1 10 Tf 40 626 Td (The output is five.) Tj ET",
    );
    let page = &pages[0];
    assert_eq!(
        page[0].raw_lines,
        [
            "def sum_values(first, second):",
            "return first + second",
            "",
            "print(sum_values(2, 3))",
        ]
    );
    assert_eq!(page[0].role, Some(BlockRole::Code));
    assert_eq!(page[0].lines[1].spans[0].bbox.unwrap().0, 84.0);
    assert_eq!(page[1].text, "The output is five.");
}

#[test]
fn a_line_number_drawn_digit_by_digit_is_still_one_number() {
    let pages = extract_stream(
        b"BT /F1 6 Tf 43 700 Td (9) Tj -3 -12 Td (1) Tj 3 0 Td (0) Tj -3 -12 Td (1) Tj 3 0 Td (1) Tj ET \
          BT /F3 10 Tf 60 700 Td (if ready {) Tj 12 -12 Td (start\\(\\);) Tj -12 -12 Td (}) Tj ET",
    );
    assert_eq!(pages[0][0].raw_lines, ["if ready {", "start();", "}"]);
    assert_eq!(pages[0][0].role, Some(BlockRole::Code));
}

#[test]
fn numbers_in_the_face_of_the_code_but_beside_its_columns_are_line_numbers() {
    let listing = |size: u8, x: f64| {
        extract_stream(
            format!(
                "BT /F3 {size} Tf {x} 700 Td (1) Tj 0 -14 Td (2) Tj 0 -14 Td (3) Tj ET \
                 BT /F3 10 Tf 72 700 Td (fn run\\(\\) {{) Tj 12 -14 Td (start\\(\\);) Tj \
                 -12 -14 Td (}}) Tj ET"
            )
            .as_bytes(),
        )
    };
    for (size, x) in [(9, 55.8), (10, 55.0)] {
        let pages = listing(size, x);
        assert_eq!(pages[0][0].raw_lines, ["fn run() {", "start();", "}"]);
    }
    assert!(text_of(listing(10, 54.0)).contains("2 start();"));
}

#[test]
fn numbers_written_into_a_listing_with_tabs_stay() {
    let text = text_of(extract_stream(
        b"BT /F3 10 Tf 40 700 Td (28 fn keep\\(\\) {) Tj 0 -12 Td (29 ) Tj 0 -12 Td (30 ) Tj \
          0 -12 Td (31 ) Tj 0 -12 Td (32 }) Tj ET \
          BT /F3 10 Tf 88 688 Td (let size = count\\(\\);) Tj 0 -12 Td (sizes.insert\\(size\\);) Tj \
          0 -12 Td (show\\(size\\);) Tj ET",
    ));
    for line in [
        "28 fn keep() {",
        "29 let size",
        "30 sizes.insert",
        "31 show",
        "32 }",
    ] {
        assert!(text.contains(line), "{text}");
    }
}

#[test]
fn a_listing_loses_all_of_its_numbers_or_none() {
    let numbered = |first: &str, last: &str| {
        let row = |y: u32, number: u32, code: &str| {
            format!(
                "BT /F3 10 Tf 40 {y} Td ({number}) Tj ET BT /F3 10 Tf 61 {y} Td ({code}) Tj ET "
            )
        };
        let whole = |y: u32, line: &str| format!("BT /F3 10 Tf 40 {y} Td ({line}) Tj ET ");
        [
            whole(700, first),
            row(688, 2, "start\\(\\);"),
            row(676, 3, "wait\\(\\);"),
            row(664, 4, "stop\\(\\);"),
            whole(652, last),
        ]
        .concat()
    };
    for (first, last) in [("1 fn run\\(\\) {", "S }"), ("fn run\\(\\) {", "5 }")] {
        let text = text_of(extract_stream(numbered(first, last).as_bytes()));
        for line in ["2 start();", "3 wait();", "4 stop();"] {
            assert!(text.contains(line), "{text}");
        }
    }
    let text = text_of(extract_stream(numbered("fn run\\(\\) {", "}").as_bytes()));
    assert!(text.contains("\nstart();\nwait();\nstop();"), "{text}");
}

#[test]
fn numbers_beside_numbers_in_the_face_of_the_code_stay() {
    for rows in [&["1 2 3"][..], &["1 2 3", "2 4 6", "3 6 9"]] {
        let table: String = rows
            .iter()
            .flat_map(|row| row.split(' '))
            .enumerate()
            .map(|(n, cell)| {
                let (x, y) = (40 + 27 * (n % 3), 700 - 12 * (n / 3));
                format!("BT /F3 10 Tf {x} {y} Td ({cell}) Tj ET ")
            })
            .collect();
        let code = "BT /F3 10 Tf 40 600 Td (\\(pair 1 \\(pair 2 3\\)\\)) Tj ET";
        let text = text_of(extract_stream((table + code).as_bytes()));
        for row in rows {
            assert!(text.contains(row), "{text}");
        }
    }
}

#[test]
fn line_numbers_as_large_as_the_code_leave_it_and_its_blank_lines_stay() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj 0 -12 Td (4) Tj \
          0 -12 Td (5) Tj ET \
          BT /F3 10 Tf 54.99 700 Td (fn total\\(\\) {) Tj 12 -12 Td (let count = 0;) Tj \
          0 -24 Td (count) Tj -12 -12 Td (}) Tj ET \
          BT /F1 10 Tf 40 626 Td (The total is zero.) Tj ET",
    );
    let page = &pages[0];
    assert_eq!(
        page[0].raw_lines,
        ["fn total() {", "let count = 0;", "", "count", "}"]
    );
    assert_eq!(page[0].role, Some(BlockRole::Code));
    assert_eq!(page[1].text, "The total is zero.");
}

#[test]
fn a_blank_first_line_keeps_the_listing_that_goes_on_from_the_page_before() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 45 700 Td (8) Tj 0 -12 Td (9) Tj -5 -12 Td (10) Tj 0 -12 Td (11) Tj ET \
          BT /F3 10 Tf 60 688 Td (open\\(\\);) Tj 0 -12 Td (read\\(\\);) Tj \
          0 -12 Td (close\\(\\);) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
    assert_eq!(
        pages[0][0].raw_lines,
        ["", "open();", "read();", "close();"]
    );
}

#[test]
fn a_line_of_code_too_long_for_its_listing_is_one_line_again() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj 0 -24 Td (3) Tj ET \
          BT /F3 10 Tf 55 700 Td (total = add\\(first, second,) Tj 20 -12 Td (third\\)) Tj \
          -20 -12 Td (send\\(total, \"monthly report.) Tj 20 -12 Td (txt\"\\)) Tj \
          -20 -12 Td (close\\(\\)) Tj ET",
    );
    assert_eq!(
        pages[0][0].raw_lines,
        [
            "total = add(first, second, third)",
            "send(total, \"monthly report.txt\")",
            "close()",
        ]
    );
}

#[test]
fn a_number_left_over_from_a_line_of_code_is_not_a_line_number() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf 55 700 Td (train --classes) Tj 20 -12 Td (700) Tj \
          -20 -12 Td (train --depth 18) Tj 0 -12 Td (train --help) Tj ET",
    );
    assert_eq!(
        text_of(pages),
        "train --classes 700\ntrain --depth 18\ntrain --help"
    );
}

#[test]
fn a_word_that_runs_over_the_edge_does_not_widen_its_listing() {
    let numbers: String = (3..=9)
        .map(|line| format!(" 0 -12 Td ({line}) Tj"))
        .collect();
    let calls = " 0 -12 Td (total\\(\\);) Tj".repeat(7);
    let stream = format!(
        "BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj{numbers} ET \
         BT /F3 10 Tf 60 700 Td (// The totals are kept) Tj 20 -12 Td (between runs.) Tj \
         -20 0 Td{calls} 0 -12 Td (https://example.org/a/very/long/path) Tj ET"
    );
    let pages = extract_stream(stream.as_bytes());
    assert_eq!(pages[0].len(), 1);
    assert_eq!(pages[0][0].raw_lines.len(), 9);
    assert_eq!(
        pages[0][0].raw_lines[0],
        "// The totals are kept between runs."
    );
}

#[test]
fn a_comment_broken_word_by_word_at_the_edge_stays_in_its_line_of_code() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -60 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf 60 700 Td (store\\(total, amount\\) // keep) Tj \
          160 -12 Td (everything) Tj 0 -12 Td (to) Tj 0 -12 Td (5) Tj 0 -12 Td (digits) Tj \
          -160 -12 Td (print\\(total\\)) Tj 0 -12 Td (close\\(\\)) Tj ET",
    );
    assert_eq!(
        text_of(pages),
        "store(total, amount) // keep everything to 5 digits\nprint(total)\nclose()"
    );
}

#[test]
fn lines_with_room_above_them_are_not_the_rest_of_a_numbered_step() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -24 Td (2) Tj 0 -24 Td (3) Tj ET \
          BT /F3 10 Tf 55 700 Td (FROM golang) Tj 0 -12 Td (WORKDIR /app) Tj \
          0 -12 Td (COPY . .) Tj 0 -12 Td (RUN go build ./cmd/server) Tj \
          0 -12 Td (CMD ./app) Tj ET",
    );
    let lines: Vec<&String> = pages[0].iter().flat_map(|block| &block.raw_lines).collect();
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!(lines[1], "WORKDIR /app");
}

#[test]
fn a_listing_of_one_line_loses_its_number_too() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 730 Td (Install the tool first:) Tj 0 -30 Td (1) Tj \
          0 -30 Td (Then run it once.) Tj ET \
          BT /F3 10 Tf 55 700 Td (npm install -g tool) Tj ET",
    );
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(
        blocks,
        [
            "Install the tool first:",
            "npm install -g tool",
            "Then run it once.",
        ]
    );
    assert_eq!(pages[0][1].role, Some(BlockRole::Code));
}

#[test]
fn the_end_of_a_listing_on_top_of_the_next_page_loses_its_numbers() {
    let rows = "BT /F1 10 Tf 40 700 Td (41) Tj 0 -12 Td (42) Tj 0 -30 Td (Then run it.) Tj ET \
                BT /F3 10 Tf 85 700 Td (close the_report;) Tj -20 -12 Td (}) Tj ET";
    let under = |text: &str| extract_stream(format!("{text} {rows}").as_bytes());
    let head = "BT /F1 10 Tf 40 760 Td (The tool) Tj 400 0 Td (March 2020) Tj ET";
    let pages = under(head);
    let listing = pages[0]
        .iter()
        .find(|block| block.text.contains("the_report"))
        .expect("the listing");
    assert_eq!(listing.text, "close the_report;\n}");
    assert_eq!(listing.role, Some(BlockRole::Code));

    let paragraph = "BT /F1 10 Tf 40 760 Td (Rows of the table are told) Tj \
                     0 -12 Td (by their number, and each) Tj 0 -12 Td (has a value.) Tj ET";
    assert!(text_of(under(paragraph)).contains("41 close the_report;"));
}

#[test]
fn the_page_number_under_a_listing_of_one_line_is_not_its_next_line() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 40 70 Td (1) Tj 480 -40 Td (2) Tj ET \
          BT /F3 10 Tf 74 70 Td (npm install -g tool) Tj ET",
    );
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(blocks, ["npm install -g tool", "2"]);
}

#[test]
fn a_numbered_list_that_opens_with_commands_keeps_its_numbers() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj \
          15 0 Td (Write what the change does and save it.) Tj ET \
          BT /F3 10 Tf 55 700 Td (git add src) Tj 0 -12 Td (git commit) Tj ET",
    ));
    assert!(
        text.contains("1 git add src") && text.contains("2 git commit"),
        "{text}"
    );
}

#[test]
fn a_bold_number_before_a_name_in_the_code_face_is_a_heading_number() {
    let text = text_of(extract_stream(
        b"BT /F2 10 Tf 40 700 Td (1) Tj ET BT /F6 10 Tf 55 700 Td (git commit) Tj ET \
          BT /F1 10 Tf 40 680 Td (This command saves the change.) Tj ET",
    ));
    assert!(text.contains("1 git commit"), "{text}");
}

#[test]
fn numbers_beside_single_names_are_values_not_line_numbers() {
    let text = text_of(extract_stream(
        b"BT /F1 10 Tf 40 700 Td (1) Tj 0 -12 Td (2) Tj 0 -12 Td (3) Tj ET \
          BT /F3 10 Tf 60 700 Td (EPERM) Tj 0 -12 Td (ENOENT) Tj 0 -12 Td (ESRCH) Tj ET",
    ));
    assert!(text.contains("2 ENOENT"), "{text}");
}

#[test]
fn ordinary_numbers_beside_fixed_pitch_values_are_not_line_numbers() {
    for numbers in [
        "(1) Tj 0 -12 Td (5) Tj 0 -12 Td (6) Tj",
        "(1) Tj 0 -12 Td (2) Tj",
    ] {
        let stream = format!(
            "BT /F1 6 Tf 40 700 Td {numbers} ET \
             BT /F3 10 Tf 60 700 Td (first) Tj 0 -12 Td (second) Tj 0 -12 Td (third) Tj ET"
        );
        let text = text_of(extract_stream(stream.as_bytes()));
        assert!(text.contains("1 first"), "{text}");
    }
}

#[test]
fn a_listing_keeps_its_blank_lines_in_one_block() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (int total;) Tj 0 -12 Td (int count;) Tj \
          0 -24 Td (total = 0;) Tj 0 -12 Td (count = 0;) Tj ET",
    );
    let blocks = &pages[0];
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].raw_lines,
        vec!["int total;", "int count;", "", "total = 0;", "count = 0;"]
    );
}

#[test]
fn a_blank_line_drawn_as_a_space_stays_in_its_listing() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (int total;) Tj 0 -12 Td (int count;) Tj 0 -12 Td ( ) Tj \
          0 -12 Td (total = 0;) Tj 0 -12 Td (count = 0;) Tj ET",
    );
    assert_eq!(pages[0].len(), 1);
    assert_eq!(
        pages[0][0].raw_lines,
        vec!["int total;", "int count;", "", "total = 0;", "count = 0;"]
    );
}

#[test]
fn a_line_of_code_that_ends_a_paragraph_of_wide_lines_has_no_blank_line_above_it() {
    let pages = extract_stream(
        b"BT /F1 12 Tf 72 700 Td (A worker asks the record for its value, and the) Tj \
          0 -21 Td (call that finds no value there will return) Tj \
          0 -21 Td /F3 9.6 Tf (STATUS_SETTING_NOT_FOUND) Tj /F1 12 Tf (.) Tj ET",
    );
    assert_eq!(pages[0].len(), 1, "{:?}", pages[0]);
    assert_eq!(
        pages[0][0].raw_lines,
        [
            "A worker asks the record for its value, and the",
            "call that finds no value there will return",
            "STATUS_SETTING_NOT_FOUND."
        ]
    );
}

#[test]
fn a_wide_break_still_ends_a_listing() {
    let pages = extract_stream(
        b"BT /F3 10 Tf 72 700 Td (int total;) Tj 0 -12 Td (int count;) Tj \
          0 -60 Td (total = 0;) Tj 0 -12 Td (count = 0;) Tj ET",
    );
    assert_eq!(pages[0].len(), 2);
}

fn expected_grid(rows: &[[&str; 3]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| row.iter().map(|cell| cell.to_string()).collect())
        .collect()
}

#[test]
fn cell_shading_inset_from_the_borders_adds_no_columns() {
    let pages = extract_stream(
        b"0.9 g 77 662 90 13 re f* 177 662 90 13 re f* 277 662 90 13 re f*
0 g 72 640 300 0.5 re f* 72 660 300 0.5 re f* 72 680 300 0.5 re f* 72 700 300 0.5 re f*
72 640 0.5 60 re f* 172 640 0.5 60 re f* 272 640 0.5 60 re f* 372 640 0.5 60 re f*
BT /F1 10 Tf 80 686 Td (Name) Tj 100 0 Td (Qty) Tj 100 0 Td (Price) Tj ET
BT /F1 10 Tf 80 666 Td (Apple) Tj 100 0 Td (3) Tj 100 0 Td (1.20) Tj ET
BT /F1 10 Tf 80 646 Td (Pear) Tj 100 0 Td (5) Tj 100 0 Td (0.80) Tj ET",
    );
    assert_eq!(
        table_grids(&pages),
        vec![expected_grid(&[
            ["Name", "Qty", "Price"],
            ["Apple", "3", "1.20"],
            ["Pear", "5", "0.80"],
        ])]
    );
}

#[test]
fn a_table_drawn_only_with_shaded_cells_is_still_found() {
    let pages = extract_stream(
        b"0.8 g 72 680 100 20 re f 172 680 100 20 re f 272 680 100 20 re f
0.95 g 72 660 100 20 re f 172 660 100 20 re f 272 660 100 20 re f
0.8 g 72 640 100 20 re f 172 640 100 20 re f 272 640 100 20 re f 0 g
BT /F1 10 Tf 80 686 Td (Name) Tj 100 0 Td (Qty) Tj 100 0 Td (Price) Tj ET
BT /F1 10 Tf 80 666 Td (Apple) Tj 100 0 Td (3) Tj 100 0 Td (1.20) Tj ET
BT /F1 10 Tf 80 646 Td (Pear) Tj 100 0 Td (5) Tj 100 0 Td (0.80) Tj ET",
    );
    assert_eq!(table_grids(&pages).len(), 1);
}

#[test]
fn shaded_panels_holding_running_text_are_not_a_table() {
    let pages = extract_stream(
        b"0.9 g 72 600 140 100 re f 222 600 140 100 re f 72 490 140 100 re f 222 490 140 100 re f 0 g
BT /F1 6 Tf 76 690 Td (A thumbnail of a page holds a paragraph of running text that keeps going on) Tj ET
BT /F1 6 Tf 226 690 Td (Another thumbnail shows its own paragraph of running text set very small) Tj ET
BT /F1 6 Tf 76 580 Td (A third panel carries yet another long sentence of ordinary page text) Tj ET
BT /F1 6 Tf 226 580 Td (The last panel ends the figure with one more long run of body text) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_framed_miniature_of_a_page_is_not_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 740 Td (The figure below shows sample pages from the collection.) Tj ET
BT /F1 10 Tf 72 726 Td (Each sample is drawn at a small scale inside a thin frame.) Tj ET
0.5 w 72 600 300 100 re S 172 600 m 172 700 l S 272 600 m 272 700 l S 72 650 m 372 650 l S
BT /F1 3 Tf 76 680 Td (tiny page text) Tj 100 0 Td (more tiny text) Tj 100 0 Td (and more) Tj ET
BT /F1 3 Tf 76 630 Td (tiny page text) Tj 100 0 Td (more tiny text) Tj 100 0 Td (and more) Tj ET
BT /F1 10 Tf 72 580 Td (The text continues after the figure at the normal size.) Tj ET
BT /F1 10 Tf 72 566 Td (It keeps going for one more line of ordinary prose.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_grid_reaching_far_off_the_page_is_not_a_table() {
    let pages = extract_stream(
        b"0.5 w -20000 640 m 372 640 l S -20000 660 m 372 660 l S -20000 680 m 372 680 l S
-20000 640 m -20000 680 l S 172 640 m 172 680 l S 372 640 m 372 680 l S
BT /F1 10 Tf 76 666 Td (Body text runs here) Tj 100 0 Td (and keeps going) Tj ET
BT /F1 10 Tf 76 646 Td (over two lines) Tj 100 0 Td (of ordinary prose.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn prose_lines_running_across_a_frame_are_not_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 222 600 m 222 700 l S 72 650 m 372 650 l S
BT /F1 10 Tf 76 680 Td (This sentence runs straight across the middle line of the frame.) Tj ET
BT /F1 10 Tf 76 666 Td (So does this one, as body text set under a decorative box.) Tj ET
BT /F1 10 Tf 76 630 Td (A third line of prose also crosses from one side to the other.) Tj ET
BT /F1 10 Tf 76 616 Td (And the last line keeps running across the divider as well.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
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
fn stripes_that_split_one_listing_into_alternating_columns_are_not_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 162 600 m 162 700 l S
0.95 g 72 680 300 20 re f 72 640 300 20 re f 72 600 300 20 re f 0 g
BT /F1 10 Tf 76 686 Td (def total items:) Tj ET
BT /F1 10 Tf 170 666 Td (count = 0) Tj ET
BT /F1 10 Tf 76 646 Td (for item in items:) Tj ET
BT /F1 10 Tf 170 626 Td (count += item) Tj ET
BT /F1 10 Tf 76 606 Td (return count) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_ruled_form_with_an_empty_answer_column_is_a_table() {
    let pages = extract_stream(
        b"0.5 w 72 600 300 100 re S 172 600 m 172 700 l S
72 680 m 372 680 l 72 660 m 372 660 l 72 640 m 372 640 l 72 620 m 372 620 l S
BT /F1 10 Tf 176 686 Td (Answer) Tj ET
BT /F1 10 Tf 76 666 Td (Name) Tj ET
BT /F1 10 Tf 76 646 Td (Date) Tj ET
BT /F1 10 Tf 76 626 Td (Signature) Tj ET
BT /F1 10 Tf 76 606 Td (Witness) Tj ET",
    );
    assert_eq!(table_grids(&pages).len(), 1);
}

#[test]
fn a_form_between_rules_with_a_blank_column_is_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 54 760 Td (This long sentence runs across the whole width of the page so the table is narrow beside it.) Tj 0 -20 Td (Record what you see in the table below.) Tj 0 -14 Td (Each row names one sample.) Tj 0 -14 Td (Write down the colour you observe.) Tj 0 -14 Td (Leave a cell empty when unsure.) Tj ET \
0.8 w 54 640 m 274 640 l S 0.8 w 54 520 m 274 520 l S
BT /F1 8 Tf 58 628 Td (Sample) Tj 30 0 Td (Observed colour) Tj ET
BT /F1 8 Tf 58 608 Td (A1) Tj 0 -18 Td (B2) Tj 0 -18 Td (C3) Tj 0 -18 Td (D4) Tj 0 -18 Td (Blank) Tj ET \
BT /F1 10 Tf 54 480 Td (Then compare the rows with each other.) Tj 0 -14 Td (Note the largest change.) Tj 0 -14 Td (Discuss why the control differs.) Tj 0 -14 Td (Keep the samples for next week.) Tj ET",
    );
    let grids = table_grids(&pages);
    assert_eq!(grids.len(), 1, "{grids:?}");
    assert_eq!(grids[0][0], vec!["Sample", "Observed colour"]);
    assert_eq!(grids[0][5], vec!["Blank", ""]);
}

#[test]
fn a_ruled_box_with_one_heading_over_a_list_is_no_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 54 760 Td (This long sentence runs across the whole width of the page so the table is narrow beside it.) Tj 0 -20 Td (Record what you see in the table below.) Tj 0 -14 Td (Each row names one sample.) Tj 0 -14 Td (Write down the colour you observe.) Tj 0 -14 Td (Leave a cell empty when unsure.) Tj ET \
0.8 w 54 640 m 274 640 l S 0.5 w 54 622 m 274 622 l S 0.8 w 54 520 m 274 520 l S
BT /F1 8 Tf 58 628 Td (Samples to bring) Tj ET
BT /F1 8 Tf 58 608 Td (A1) Tj 0 -18 Td (B2) Tj 0 -18 Td (C3) Tj 0 -18 Td (D4) Tj 0 -18 Td (Control) Tj ET \
BT /F1 10 Tf 54 480 Td (Then compare the rows with each other.) Tj 0 -14 Td (Note the largest change.) Tj 0 -14 Td (Discuss why the control differs.) Tj 0 -14 Td (Keep the samples for next week.) Tj ET",
    );
    assert!(table_grids(&pages).is_empty());
}

#[test]
fn a_contents_page_is_not_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (Getting Started) Tj 300 0 Td (1) Tj           -300 -14 Td (Ownership and Borrowing) Tj 300 0 Td (17) Tj           -300 -14 Td (Error Handling) Tj 300 0 Td (42) Tj           -300 -14 Td (Concurrency) Tj 300 0 Td (63) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn index_columns_are_not_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (heap 36) Tj 150 0 Td (literal 82, 84) Tj           -150 -14 Td (iterator 12-14) Tj 150 0 Td (macro 90) Tj           -150 -14 Td (lifetime 51, 58) Tj 150 0 Td (module 7) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn index_letter_headings_do_not_make_it_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (G) Tj 150 0 Td (hash map, 88) Tj           -150 -14 Td (generics, 120) Tj 150 0 Td (heap, 36) Tj           -150 -14 Td (glob imports, 75) Tj 150 0 Td (hygiene, 301) Tj           -150 -14 Td (graph, 64) Tj 150 0 Td (hyper, 210) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn text_parked_off_the_page_is_dropped() {
    let pages = extract_stream(
        b"BT /F1 20 Tf -500 740 Td (Left Half Of The Spread) Tj ET           BT /F1 20 Tf 160 740 Td (2. Section Title) Tj ET",
    );
    assert_eq!(text_of(pages), "2. Section Title");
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

#[test]
fn leader_dots_and_control_marks_without_text_are_dropped() {
    let unmapped = "\u{FFFD}".to_string();
    let mut glyphs = vec![
        (65, "A".to_string()),
        (8, "\u{8}".to_string()),
        (200, unmapped.clone()),
        (200, unmapped.clone()),
        (200, unmapped.clone()),
        (201, unmapped.clone()),
        (49, "1".to_string()),
    ];
    crate::extract::clean_glyph_text(&mut glyphs);
    let text: String = glyphs.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text, "A\u{FFFD}1");
    assert_eq!(
        crate::extract::without_textless_marks(" \u{8}\u{FFFD}\u{FFFD}\u{FFFD}ok\u{FFFD}"),
        " ok\u{FFFD}"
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

#[test]
fn a_line_break_in_actual_text_reads_as_a_space() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td /Span <</ActualText <FEFF004900530042004E000A>>> BDC (ISBN) Tj EMC ET",
    );
    let block = &pages[0][0];
    assert!(
        block.lines.iter().all(|line| !line.text.contains('\n')),
        "{block:?}"
    );
    assert_eq!(block.text.trim(), "ISBN");
}

#[test]
fn a_line_break_drawn_as_a_glyph_reads_as_a_space() {
    let mut glyphs = vec![
        (65, "end".to_string()),
        (10, "\n".to_string()),
        (13, "\r\n".to_string()),
        (66, "next".to_string()),
    ];
    crate::extract::clean_glyph_text(&mut glyphs);
    let text: String = glyphs.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text, "end   next");
}

#[test]
fn a_non_breaking_hyphen_reads_as_a_hyphen() {
    let mut glyphs = vec![
        (100, "docker".to_string()),
        (173, "\u{2011}".to_string()),
        (101, "compose".to_string()),
    ];
    crate::extract::clean_glyph_text(&mut glyphs);
    let text: String = glyphs.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(text, "docker-compose");
}
