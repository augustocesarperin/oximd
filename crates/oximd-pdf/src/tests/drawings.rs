use super::*;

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
fn inline_image_markers_inside_strings_are_text() {
    assert_eq!(
        text_of(extract_stream(
            b"BT /F1 12 Tf 40 700 Td (BI ID EI) Tj 0 -20 Td (Next line.) Tj ET"
        )),
        "BI ID EI\nNext line."
    );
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
