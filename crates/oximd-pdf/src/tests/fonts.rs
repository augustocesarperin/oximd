use crate::{structure, unicode};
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

fn decode(encoding: Object, bytes: &[u8]) -> String {
    let (doc, page) = font_page(encoding);
    let fonts = unicode::FontMaps::from_page(&doc, page, &unicode::FontCache::default());
    unicode::resolve_show_string(&fonts, "F1", bytes)
}

#[test]
fn audit_control_winansi() {
    assert_eq!(
        decode(Object::Name(b"WinAnsiEncoding".to_vec()), &[0x80]),
        "\u{20ac}"
    );
}

#[test]
fn audit_named_macroman_must_not_decode_as_winansi() {
    assert_eq!(
        decode(Object::Name(b"MacRomanEncoding".to_vec()), &[0x80]),
        "\u{00c4}"
    );
}

#[test]
fn audit_base_encoding_must_apply_before_differences() {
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
    let fonts = unicode::FontMaps::from_page(&doc, page, &unicode::FontCache::default());
    unicode::resolve_show_string(&fonts, "F1", bytes)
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

fn page_two_order(first_page_order: [i64; 2]) -> Vec<u32> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let page1 = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id });
    let page2 = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => 2,
            "Kids" => vec![Object::Reference(page1), Object::Reference(page2)],
        }),
    );
    let root = doc.new_object_id();
    let first = doc.add_object(dictionary! {
        "Type" => "StructElem", "S" => "P", "P" => root, "Pg" => page1,
        "K" => first_page_order.into_iter().map(Object::Integer).collect::<Vec<_>>(),
    });
    let second = doc.add_object(dictionary! {
        "Type" => "StructElem", "S" => "P", "P" => root, "Pg" => page2,
        "K" => vec![Object::Integer(0), Object::Integer(1)],
    });
    doc.objects.insert(
        root,
        Object::Dictionary(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => vec![Object::Reference(first), Object::Reference(second)],
        }),
    );
    let catalog = doc.add_object(dictionary! {
        "Type" => "Catalog", "Pages" => pages_id, "StructTreeRoot" => root,
    });
    doc.trailer.set("Root", catalog);
    let orders = structure::mcid_reading_order(&doc).unwrap();
    let ranks = &orders[&page2];
    let mut page_two = vec![0, 1];
    page_two.sort_by_key(|mcid| ranks[mcid].position);
    page_two
}

#[test]
fn audit_control_tagged_order() {
    assert_eq!(page_two_order([0, 1]), vec![0, 1]);
}

#[test]
fn audit_page_two_order_must_not_depend_on_page_one() {
    assert_eq!(page_two_order([1, 0]), page_two_order([0, 1]));
}
