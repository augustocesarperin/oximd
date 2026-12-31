mod bullets;
mod columns;
mod drawings;
mod fonts;
mod formulas;
mod hidden_text;
mod index_pages;
mod letters;
mod lines;
mod listings;
mod pages;
mod paragraphs;
mod scans;
mod spaces;
mod tables;
mod titles;

use std::fs::OpenOptions;
use std::sync::atomic::{AtomicUsize, Ordering};

use lopdf::{Document, Object, Stream, dictionary};
use oximd_core::{BlockRole, Error};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

fn extract_stream(stream: &[u8]) -> Vec<Vec<oximd_core::StructuredBlockRecord>> {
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

fn extract_stream_with_page_boxes(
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
        crate::extract::extract_blocks(path, None, count).unwrap()
    })
}

/// Any value of a PDF may be an object of its own (ISO 32000-1, 7.3.10): each document is read as it
/// is and with every value apart, and must read the same.
fn with_saved<T: PartialEq + std::fmt::Debug>(doc: Document, read: impl Fn(&str) -> T) -> T {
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

fn signals_of_a_page_shown_turned(rotate: i64, content: &str) -> oximd_core::PageSignals {
    let (mut doc, page) = single_page_document(image_resources, content.as_bytes());
    doc.get_dictionary_mut(page).unwrap().set("Rotate", rotate);
    let mut document = with_saved(doc, |path| {
        crate::extract::extract_document(path, None, 1).unwrap()
    });
    document.pages.remove(0).signals
}

fn text_of(pages: Vec<Vec<oximd_core::StructuredBlockRecord>>) -> String {
    pages
        .into_iter()
        .flatten()
        .map(|block| block.text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn rect(values: [i64; 4]) -> Vec<Object> {
    values.into_iter().map(Object::Integer).collect()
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

fn single_page_document(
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

fn image_resources(doc: &mut Document) -> lopdf::Dictionary {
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

fn helvetica() -> lopdf::Dictionary {
    dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    }
}

fn block_texts(pages: &[Vec<oximd_core::StructuredBlockRecord>]) -> Vec<String> {
    pages[0].iter().map(|block| block.text.clone()).collect()
}
