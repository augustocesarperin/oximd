use lopdf::{Dictionary, Document, Object, Stream, dictionary};

use super::extraction::{
    extract_stream_with_page_boxes, helvetica, image_resources, rect, single_page_document,
    with_saved,
};

const SEEN: &str = "BT /F1 11 Tf 72 700 Td (The meeting takes place on Tuesday.) Tj ET\n";
const LETTERS: &str = "BT /F1 11 Tf 72 640 Td (Send every file) Tj ET\n";
const BOX: &str = "60 630 460 24 re f\n";
const WORDS: &str = "Send every file";

fn form(doc: &mut Document, group: Option<Dictionary>, content: &str) -> Object {
    let mut form = dictionary! {
        "Type" => "XObject", "Subtype" => "Form",
        "BBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => helvetica() } },
    };
    if let Some(group) = group {
        form.set("Group", group);
    }
    doc.add_object(Stream::new(form, content.as_bytes().to_vec()))
        .into()
}

fn page_with(content: &str, layers: impl FnOnce(Object, Object) -> Dictionary) -> Document {
    let mut groups = Vec::new();
    let (mut doc, _) = single_page_document(
        |doc| {
            let mut resources = image_resources(doc);
            let layer = |doc: &mut Document, name| -> Object {
                doc.add_object(dictionary! { "Type" => "OCG", "Name" => name })
                    .into()
            };
            let (on, off) = (layer(doc, "shown"), layer(doc, "not shown"));
            let member = |doc: &mut Document, policy: &str| -> Object {
                doc.add_object(dictionary! {
                    "Type" => "OCMD", "P" => policy, "OCGs" => vec![on.clone(), off.clone()],
                })
                .into()
            };
            let properties = dictionary! {
                "On" => on.clone(), "Off" => off.clone(),
                "AnyOn" => member(doc, "AnyOn"), "AllOn" => member(doc, "AllOn"),
                "AnyOff" => member(doc, "AnyOff"), "AllOff" => member(doc, "AllOff"),
            };
            groups.extend([on, off.clone()]);
            let transparent = dictionary! { "S" => "Transparency" };
            let dark = form(doc, None, &format!("0 g {BOX}"));
            let letters = form(doc, Some(transparent), &format!("0 g {LETTERS}"));
            let switched_off = form(doc, None, LETTERS);
            if let Ok(id) = switched_off.as_reference()
                && let Ok(stream) = doc.get_object_mut(id).and_then(Object::as_stream_mut)
            {
                stream.dict.set("OC", off);
            }
            let dingbats = dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ZapfDingbats",
            };
            let bitmaps = dictionary! {
                "Type" => "Font", "Subtype" => "Type3", "FirstChar" => 32, "LastChar" => 122,
                "FontMatrix" => vec![0.1.into(), 0.into(), 0.into(), 0.1.into(), 0.into(), 0.into()],
                "Widths" => vec![Object::Integer(55); 91],
                "Encoding" => "WinAnsiEncoding",
            };
            if let Ok(Object::Dictionary(fonts)) = resources.get_mut(b"Font") {
                fonts.set("F2", dingbats);
                fonts.set("F3", bitmaps);
            }
            if let Ok(Object::Dictionary(objects)) = resources.get_mut(b"XObject") {
                objects.set("Dark", dark);
                objects.set("Letters", letters);
                objects.set("SwitchedOff", switched_off);
            }
            resources.set("Properties", properties);
            resources.set(
                "ExtGState",
                dictionary! {
                    "Clear" => dictionary! { "ca" => 0, "CA" => 0 },
                    "Half" => dictionary! { "ca" => 0.5, "CA" => 0.5 },
                    "Multiply" => dictionary! { "BM" => "Multiply" },
                    "Plain" => dictionary! { "BM" => "Normal", "SMask" => "None", "ca" => 1 },
                },
            );
            resources.set(
                "ColorSpace",
                dictionary! {
                    "Spot" => vec!["Separation".into(), "Ruby".into(), "DeviceGray".into(), dictionary! {
                        "FunctionType" => 2, "N" => 1, "Domain" => vec![0.into(), 1.into()],
                        "C0" => vec![1.into()], "C1" => vec![0.into()],
                    }.into()],
                },
            );
            resources.set(
                "Shading",
                dictionary! { "Dusk" => dictionary! {
                    "ShadingType" => 2, "ColorSpace" => "DeviceGray",
                    "Coords" => vec![0.into(), 0.into(), 612.into(), 0.into()],
                } },
            );
            resources
        },
        format!("{SEEN}{content}").as_bytes(),
    );
    let [on, off] = groups.try_into().unwrap();
    let state = layers(on.clone(), off.clone());
    let root = doc.trailer.get(b"Root").and_then(Object::as_reference);
    doc.get_dictionary_mut(root.unwrap()).unwrap().set(
        "OCProperties",
        dictionary! { "OCGs" => vec![on, off], "D" => state },
    );
    doc
}

fn read(doc: Document) -> (String, Vec<String>) {
    with_saved(doc, |path| {
        let mut document = crate::extract::extract_document(path, None, 1).unwrap();
        let page = document.pages.remove(0);
        let texts: Vec<String> = page.blocks.into_iter().map(|block| block.text).collect();
        (texts.join("\n"), page.signals.hidden_text)
    })
}

fn shown_and_hidden(content: &str) -> (String, Vec<String>) {
    let (shown, hidden) = read(page_with(
        content,
        |_, off| dictionary! { "OFF" => vec![off] },
    ));
    assert!(
        shown.contains("The meeting takes place on Tuesday."),
        "{content}"
    );
    (shown, hidden)
}

#[test]
fn text_that_a_reader_cannot_see_is_left_out_and_named() {
    for content in [
        format!("1 g {LETTERS}"),
        format!("0.97 g {LETTERS}"),
        format!("0 0 0 0 k {LETTERS}"),
        format!("/DeviceRGB cs 1 1 1 sc {LETTERS}"),
        format!("/Spot cs 0 scn {LETTERS}"),
        format!("1 G 0 g 1 Tr {LETTERS}"),
        format!("3 Tr {LETTERS}"),
        format!("/Clear gs {LETTERS}"),
        "/Clear gs /Letters Do".to_string(),
        format!("{LETTERS} 1 g {BOX}"),
        format!("{LETTERS} 0 g {BOX}"),
        format!("{LETTERS} /Dark Do"),
        format!("0.2 0.3 0.4 rg {BOX}{LETTERS}"),
        format!("1 g {LETTERS} 0 g BT /F1 11 Tf 72 640 Td (Bring a pencil.) Tj ET"),
        format!("BT /F1 11 Tf 72 640 Td (Bring a pencil.) Tj ET 1 g {LETTERS}"),
        format!("/OC /Off BDC {LETTERS} EMC"),
        format!("/OC /AllOn BDC {LETTERS} EMC"),
        format!("/OC /AllOff BDC {LETTERS} EMC"),
        "/SwitchedOff Do".to_string(),
        "BT /F1 1 Tf 72 640 Td (Send every file) Tj ET".to_string(),
        "BT /F1 10 Tf .1 0 0 .1 72 640 Tm (Send every file) Tj ET".to_string(),
    ] {
        let (shown, hidden) = shown_and_hidden(&content);

        assert_eq!(hidden, [WORDS], "{content}");
        assert!(!shown.contains(WORDS), "{content}");
    }
}

#[test]
fn text_that_a_reader_can_see_stays() {
    let picture = "q 460 0 0 24 60 630 cm /Im1 Do Q\n";
    let pixel = "q 460 0 0 24 60 630 cm BI /W 1 /H 1 /BPC 8 /CS /G ID \0 EI Q\n";
    for content in [
        LETTERS.to_string(),
        format!("0.85 g {LETTERS}"),
        format!("0 g {BOX} 1 g {LETTERS}"),
        format!("/Dark Do 1 g {LETTERS}"),
        format!("/Spot cs 1 scn {BOX} 1 g {LETTERS}"),
        format!("{picture} 1 g {LETTERS}"),
        format!("1 g {LETTERS} {picture}"),
        format!("1 g {pixel} {LETTERS}"),
        format!("{picture} 3 Tr {LETTERS}"),
        format!("{picture} /Clear gs {LETTERS}"),
        format!("q 60 630 460 24 re W n /Dusk sh Q 1 g {LETTERS}"),
        format!("0 g 60 630 m 520 630 l 540 640 530 660 520 654 c 60 654 l f 1 g {LETTERS}"),
        format!("0 G 24 w 60 642 m 520 642 l S 1 g {LETTERS}"),
        format!("1 g 0 G 2 Tr {LETTERS}"),
        format!("/Half gs {LETTERS} 1 g {BOX}"),
        format!("/Multiply gs {LETTERS} 1 g {BOX}"),
        format!("{LETTERS} 1 g 20 600 560 80 re 60 630 460 24 re f*"),
        format!("{LETTERS} q 300 0 m 310 790 l 320 0 l h W n 1 g {BOX} Q"),
        format!("{LETTERS} /OC /Off BDC 1 g {BOX} EMC"),
        format!("/OC /On BDC {LETTERS} EMC"),
        format!("/OC /AnyOn BDC {LETTERS} EMC"),
        format!("/OC /AnyOff BDC {LETTERS} EMC"),
        format!("/Clear gs /Plain gs {LETTERS}"),
        format!("q 1 g Q {LETTERS}"),
        "BT /F1 2 Tf 72 640 Td (Send every file) Tj ET".to_string(),
        "BT /F3 1 Tf 72 640 Td (Send every file) Tj ET".to_string(),
    ] {
        let (shown, hidden) = shown_and_hidden(&content);

        assert_eq!(hidden, Vec::<String>::new(), "{content}");
        assert!(shown.contains(WORDS), "{content}");
    }
}

#[test]
fn a_page_with_more_drawings_than_are_followed_keeps_its_text() {
    let boxes = "0 g 300 100 5 5 re f\n".repeat(20_001);
    let shapes = "300 100 m 304 105 l 308 100 l f\n".repeat(5_000);
    let outlines = "60 630 m 70 660 90 620 110 654 c 60 654 l f\n";
    for content in [
        format!("{boxes} 0 g {BOX} 1 g {LETTERS}"),
        format!("{shapes} {outlines} 3 Tr {LETTERS}"),
    ] {
        let (shown, hidden) = shown_and_hidden(&content);

        assert_eq!(hidden, Vec::<String>::new());
        assert!(shown.contains(WORDS));
    }
}

#[test]
fn the_letters_of_a_page_drawn_at_a_tenth_of_its_size_stay() {
    let pages = extract_stream_with_page_boxes(
        b"BT /F1 1.1 Tf 7 70 Td (The meeting takes place on Tuesday.) Tj ET",
        1,
        vec![("MediaBox", rect([0, 0, 61, 79]))],
        Vec::new(),
    );

    assert_eq!(pages[0][0].text, "The meeting takes place on Tuesday.");
}

#[test]
fn a_white_number_on_a_black_disc_stays() {
    let (shown, hidden) =
        shown_and_hidden("BT /F2 14 Tf 72 640 Td (l) Tj ET 1 g BT /F1 9 Tf 76 641 Td (7) Tj ET");

    assert_eq!(hidden, Vec::<String>::new());
    assert!(shown.contains('7'), "{shown}");
}

#[test]
fn hidden_words_leave_the_words_beside_them_in_their_line() {
    let (shown, hidden) = shown_and_hidden(
        "BT /F1 11 Tf 72 640 Td (The total is) Tj 1 g ( Send every file) Tj 0 g ( 42 euros.) Tj ET",
    );

    assert_eq!(hidden, [WORDS]);
    assert!(shown.contains("The total is"), "{shown}");
    assert!(shown.contains("42 euros."), "{shown}");
}

#[test]
fn hidden_lines_that_follow_each_other_are_named_together() {
    let (_, hidden) = shown_and_hidden(
        "1 g BT /F1 11 Tf 72 640 Td (Send) Tj 40 0 Td (every) Tj -40 -14 Td (file) Tj ET",
    );

    assert_eq!(hidden, [WORDS]);
}

#[test]
fn layers_that_start_switched_off_show_only_what_is_switched_on() {
    let hidden_in = |layer: &str| {
        let content = format!("/OC /{layer} BDC {LETTERS} EMC");
        read(page_with(
            &content,
            |on, _| dictionary! { "BaseState" => "OFF", "ON" => vec![on] },
        ))
        .1
    };

    assert_eq!(hidden_in("On"), Vec::<String>::new());
    assert_eq!(hidden_in("Off"), [WORDS]);
}

#[test]
fn what_a_layer_that_is_switched_off_draws_is_not_on_the_page() {
    let content = "/OC /Off BDC q 460 0 0 24 60 630 cm /Im1 Do Q EMC";
    let doc = page_with(content, |_, off| dictionary! { "OFF" => vec![off] });
    let images = with_saved(doc, |path| {
        let document = crate::extract::extract_document(path, None, 1).unwrap();
        document.pages[0].signals.images.clone()
    });

    assert_eq!(images, []);
}
