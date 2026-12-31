use super::*;
use crate::unicode;
use lopdf::{Document, Object, ObjectId, dictionary};

fn font_page(encoding: Object) -> (Document, ObjectId) {
    let mut doc = Document::with_version("1.7");
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1",
        "BaseFont" => "Helvetica", "Encoding" => encoding,
    });
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
    });
    (doc, page)
}

fn shown(doc: &Document, page: ObjectId, bytes: &[u8]) -> String {
    let fonts = unicode::FontMaps::from_page(doc, page, &unicode::FontCache::default());
    let glyphs = fonts.glyphs("F1", bytes);
    glyphs.into_iter().map(|(_, glyph)| glyph).collect()
}

fn decode(encoding: Object, bytes: &[u8]) -> String {
    let (doc, page) = font_page(encoding);
    shown(&doc, page, bytes)
}

#[test]
fn winansi_bytes_are_read() {
    assert_eq!(
        decode(Object::Name(b"WinAnsiEncoding".to_vec()), &[0x80]),
        "\u{20ac}"
    );
}

#[test]
fn macroman_is_not_read_as_winansi() {
    assert_eq!(
        decode(Object::Name(b"MacRomanEncoding".to_vec()), &[0x80]),
        "\u{00c4}"
    );
}

#[test]
fn the_base_encoding_comes_before_the_differences() {
    let encoding = dictionary! {
        "BaseEncoding" => "MacRomanEncoding",
        "Differences" => vec![Object::Integer(129), Object::Name(b"A".to_vec())],
    };
    assert_eq!(
        decode(Object::Dictionary(encoding), &[0x80, 0x81]),
        "\u{00c4}A"
    );
}

const MATH_FONT_PROGRAM: &[u8] = b"%!PS-AdobeFont-1.0: SYNSY10\n/Encoding 256 array\n0 1 255 {1 index exch /.notdef put} for\ndup 0 /minus put\ndup 33 /arrowright put\ndup 49 /infinity put\ndup 50/element put\nreadonly def\ncurrentfile eexec\n";

const COMPACT_FONT_PROGRAM: &[u8] = &[
    1, 0, 4, 1, 0, 1, 1, 1, 2, b'A', 0, 1, 1, 1, 13, 28, 0, 35, 15, 28, 0, 31, 16, 28, 0, 40, 17,
    0, 0, 0, 0, 0, 2, 59, 61, 0, 0, 13, 0, 16, 0, 3, 1, 1, 2, 3, 4, 14, 14, 14,
];

fn decode_with_program(program: &[u8], encoding: Option<Object>, bytes: &[u8]) -> String {
    let mut doc = Document::with_version("1.7");
    let (key, kind) = if program == COMPACT_FONT_PROGRAM {
        ("FontFile3", dictionary! { "Subtype" => "Type1C" })
    } else {
        ("FontFile", dictionary! {})
    };
    let file = doc.add_object(lopdf::Stream::new(kind, program.to_vec()));
    let descriptor = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "SYNSY10", "Flags" => 4, key => file,
    });
    let mut font = dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "SYNSY10",
        "FontDescriptor" => descriptor,
    };
    if let Some(encoding) = encoding {
        font.set("Encoding", encoding);
    }
    let font = doc.add_object(font);
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
    });
    shown(&doc, page, bytes)
}

#[test]
fn a_font_without_an_encoding_uses_the_encoding_of_its_program() {
    assert_eq!(
        decode_with_program(MATH_FONT_PROGRAM, None, b"N!+1\x002"),
        "N\u{2192}+\u{221e}\u{2212}\u{2208}"
    );
}

#[test]
fn a_compact_font_without_an_encoding_uses_the_encoding_of_its_program() {
    assert_eq!(
        decode_with_program(COMPACT_FONT_PROGRAM, None, b"x;y=z"),
        "x,y/z"
    );
}

#[test]
fn differences_apply_over_the_program_encoding() {
    let encoding = dictionary! {
        "Differences" => vec![Object::Integer(49), Object::Name(b"one".to_vec())],
    };
    assert_eq!(
        decode_with_program(MATH_FONT_PROGRAM, Some(Object::Dictionary(encoding)), b"!1"),
        "\u{2192}1"
    );
}

#[test]
fn a_named_encoding_overrides_the_program_encoding() {
    let encoding = Object::Name(b"WinAnsiEncoding".to_vec());
    assert_eq!(
        decode_with_program(MATH_FONT_PROGRAM, Some(encoding), b"!1"),
        "!1"
    );
}

#[test]
fn a_monospace_and_an_italic_font_are_told() {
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
fn the_font_size_comes_back_with_the_graphics_state() {
    let input = b"BT /F1 12 Tf 40 700 Td (a) Tj q /F1 24 Tf (b) Tj Q (c) Tj ET";
    let pages = extract_stream(input);
    assert_eq!(pages[0][0].bbox.unwrap().2, 64.0);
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
