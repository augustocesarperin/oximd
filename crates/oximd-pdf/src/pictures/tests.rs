use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

use image::{ColorType, write_buffer_with_format};
use lopdf::dictionary;

use super::*;

#[test]
fn an_image_drawn_on_two_pages_is_written_once_and_placed_on_both() {
    let mut doc = Document::with_version("1.7");
    let image = doc.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 24, "Height" => 24,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        (0..24 * 24).map(|at| at as u8).collect(),
    ));
    let pages = doc.new_object_id();
    let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages });
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)],
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let dir = std::env::temp_dir().join(format!("oximd-images-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("input.pdf");
    doc.save(&input).unwrap();
    let placed = |top| PlacedImage {
        object: image,
        bbox: (10.0, top, 110.0, top + 50.0),
        upright: true,
    };
    let pages = [
        PageSignals {
            images: vec![placed(100.0), placed(300.0)],
            ..PageSignals::default()
        },
        PageSignals {
            images: vec![placed(200.0)],
            ..PageSignals::default()
        },
    ];
    let output = dir.join("out.md");
    let exported = export_pdf_images(
        input.to_str().unwrap(),
        None,
        output.to_str().unwrap(),
        &pages,
    )
    .unwrap();
    let paths: Vec<Vec<(f64, &str)>> = exported
        .iter()
        .map(|page| {
            page.iter()
                .map(|image| (image.bbox.1, image.path.as_str()))
                .collect()
        })
        .collect();
    assert_eq!(
        paths,
        [
            vec![(100.0, "out_assets/img_001_01.png")],
            vec![(200.0, "out_assets/img_001_01.png")],
        ]
    );
    assert_eq!(fs::read_dir(dir.join("out_assets")).unwrap().count(), 1);
    let mut repeated = vec![pages[0].clone(); 3];
    for page in &mut repeated {
        page.sheet = Some((0., 0., 612., 792.));
    }
    repeated[0].images[0].bbox = (0., 0., 612., 792.);
    repeated[1].images[1].bbox = (20., 80., 580., 600.);
    let figures = export_pdf_images(
        input.to_str().unwrap(),
        None,
        dir.join("again.md").to_str().unwrap(),
        &repeated,
    )
    .unwrap();
    assert!(figures[0].is_empty() && figures[2].is_empty());
    assert_eq!(figures[1].len(), 1);
    assert_eq!(figures[1][0].bbox, repeated[1].images[1].bbox);
    let selected = write_selected_images_for_ocr(
        input.to_str().unwrap(),
        None,
        &pages,
        &dir,
        1.,
        |page, _| page == 1,
    )
    .unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].page, 1);
    assert!(
        write_selected_images_for_ocr("not-opened.pdf", None, &pages, &dir, 1., |_, _| false,)
            .unwrap()
            .is_empty()
    );
    fs::remove_dir_all(&dir).unwrap();
}

const UPRIGHT: &str = "q 100 0 0 50 20 30 cm /P Do Q";

const WRITTEN_OVER: &str = "q 40 0 0 40 20 30 cm /P Do Q 40 50 9 9 re f";

fn picture(
    doc: &mut Document,
    color: Object,
    samples: Vec<u8>,
    soft_mask: Option<ObjectId>,
) -> ObjectId {
    let mut entries = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => 24, "Height" => 24,
        "ColorSpace" => color, "BitsPerComponent" => 8,
    };
    if samples.starts_with(&[0xFF, 0xD8]) {
        entries.set("Filter", "DCTDecode");
    }
    if let Some(soft_mask) = soft_mask {
        entries.set("SMask", soft_mask);
    }
    doc.add_object(lopdf::Stream::new(entries, samples))
}

fn saved(mut doc: Document, pages: &[(ObjectId, &str)]) -> Vec<Vec<image::GrayImage>> {
    static SAVED: AtomicUsize = AtomicUsize::new(0);
    let tree = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for &(picture, content) in pages {
        let content = doc.add_object(lopdf::Stream::new(dictionary! {}, content.into()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => tree, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "P" => picture } },
        });
        kids.push(page.into());
    }
    let count = pages.len() as i64;
    doc.objects.insert(
        tree,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => count, "Kids" => kids }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let dir = std::env::temp_dir().join(format!(
        "oximd-picture-{}-{}",
        std::process::id(),
        SAVED.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let (input, output) = (dir.join("input.pdf"), dir.join("out.md"));
    doc.save(&input).unwrap();
    let (input, output) = (input.to_str().unwrap(), output.to_str().unwrap());
    let signals = crate::read_pdf(input, None).unwrap().page_signals;

    let exported = export_pdf_images(input, None, output, &signals).unwrap();

    let read = |image: &ExportedImage| image::open(dir.join(&image.path)).unwrap();
    let read = |page: &Vec<ExportedImage>| page.iter().map(|at| read(at).into_luma8()).collect();
    let saved = exported.iter().map(read).collect();
    fs::remove_dir_all(&dir).unwrap();
    saved
}

#[test]
fn a_picture_in_the_ink_of_a_printer_is_saved_in_the_shades_the_page_shows() {
    let tint = dictionary! {
        "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "N" => 1,
        "C0" => vec![1.into()], "C1" => vec![0.into()],
    };
    let black_ink = vec![
        Object::Name(b"Separation".to_vec()),
        Object::Name(b"Black".to_vec()),
        Object::Name(b"DeviceGray".to_vec()),
        Object::Dictionary(tint),
    ];

    let ink = |at| if at % 24 < 16 { 255 } else { 0 };
    let ink: Vec<u8> = (0..24 * 24).map(ink).collect();
    let mut jpeg = Cursor::new(Vec::new());
    write_buffer_with_format(&mut jpeg, &ink, 24, 24, ColorType::L8, ImageFormat::Jpeg).unwrap();

    for samples in [ink, jpeg.into_inner()] {
        let mut doc = Document::with_version("1.7");
        let picture = picture(&mut doc, black_ink.clone().into(), samples, None);

        let saved = &saved(doc, &[(picture, UPRIGHT)])[0][0];

        assert_eq!(saved.dimensions(), (200, 150));
        assert!(saved.pixels().all(|pixel| pixel.0[0] < 10));
    }
}

#[test]
fn a_picture_with_clear_parts_is_saved_as_each_page_shows_it() {
    let shades = (0..24 * 24).map(|at| (at % 24) as u8).collect();
    let is_clear = |at| at % 24 >= 12;
    let mask = (0..24 * 24).map(|at| if is_clear(at) { 0 } else { 255 });
    let mut doc = Document::with_version("1.7");
    let mask = picture(&mut doc, "DeviceGray".into(), mask.collect(), None);
    let picture = picture(&mut doc, "DeviceGray".into(), shades, Some(mask));
    let under_a_label = format!("{UPRIGHT} 0 g 90 30 10 50 re f");

    let saved = saved(doc, &[(picture, UPRIGHT), (picture, &under_a_label)]);

    let (alone, labeled) = (&saved[0][0], &saved[1][0]);
    assert!((150..160).contains(&alone.width()), "{}", alone.width());
    assert!(alone.get_pixel(75, 75).0[0] < 24);
    assert!(
        (240..=241).contains(&labeled.width()),
        "{}",
        labeled.width()
    );
    assert_eq!(labeled.get_pixel(180, 75).0, [255]);
    assert!(labeled.get_pixel(225, 75).0[0] < 10);
}

#[test]
fn a_picture_painted_upside_down_is_saved_as_the_page_shows_it() {
    let dark_above_light = [vec![0; 12 * 24], vec![200; 12 * 24]].concat();

    let mut doc = Document::with_version("1.7");
    let picture = picture(&mut doc, "DeviceGray".into(), dark_above_light, None);

    let saved = &saved(doc, &[(picture, "q 100 0 0 -50 20 80 cm /P Do Q")])[0][0];

    let shade = |y| saved.get_pixel(saved.width() / 2, y).0[0];
    assert!(shade(saved.height() / 4) > 190);
    assert!(shade(saved.height() * 3 / 4) < 10);
}

#[test]
fn a_picture_shown_both_ways_up_is_saved_both_ways() {
    let dark_above_light = [vec![0; 12 * 24], vec![200; 12 * 24]].concat();
    let mut doc = Document::with_version("1.7");
    let picture = picture(&mut doc, "DeviceGray".into(), dark_above_light, None);

    let saved = saved(
        doc,
        &[
            (picture, UPRIGHT),
            (picture, "q 100 0 0 -50 20 80 cm /P Do Q"),
        ],
    );

    let top_is_dark = |page: usize| {
        let image = &saved[page][0];
        image.get_pixel(image.width() / 2, image.height() / 4).0[0] < 10
    };
    assert_eq!([top_is_dark(0), top_is_dark(1)], [true, false]);
}

#[test]
fn each_page_of_a_long_book_keeps_its_own_picture() {
    let shades: Vec<u8> = (0..150).collect();
    let mut doc = Document::with_version("1.7");
    let pages: Vec<_> = shades
        .iter()
        .map(|&shade| {
            let samples = [vec![shade; 12 * 24], vec![255; 12 * 24]].concat();
            let picture = picture(&mut doc, "DeviceGray".into(), samples, None);
            (picture, UPRIGHT)
        })
        .collect();

    let saved = saved(doc, &pages);

    let shade_of = |page: &Vec<image::GrayImage>| page[0].get_pixel(9, 3).0[0];
    assert_eq!(saved.iter().map(shade_of).collect::<Vec<_>>(), shades);
}

#[test]
fn pictures_laid_over_each_other_are_one_figure() {
    let paper = (0.0, 0.0, 400.0, 600.0);
    let ink = (20.0, 20.0, 380.0, 580.0);
    let photo = (450.0, 0.0, 550.0, 100.0);

    let figures = made_of_pictures([ink, paper, photo].into_iter());

    assert_eq!(figures.collect::<Vec<_>>(), [paper]);
}

#[test]
fn the_tiles_of_a_picture_are_one_figure() {
    let tile = |x: f64, y: f64| (x, y, x + 100.0, y + 50.0);
    let tiles = [
        tile(0.0, 0.0),
        tile(100.0, 0.2),
        tile(0.0, 50.0),
        tile(100.0, 50.2),
    ];
    let near_by = tile(0.0, 110.0);

    let figures = made_of_pictures(tiles.into_iter().chain([near_by]));

    assert_eq!(figures.collect::<Vec<_>>(), [(0.0, 0.0, 200.0, 100.2)]);
}

#[test]
fn a_picture_mostly_inside_a_figure_is_not_saved_again() {
    let figure = [(100.0, 100.0, 300.0, 300.0)];

    assert!(is_shown_in(&figure, (90.0, 120.0, 150.0, 160.0)));
    assert!(!is_shown_in(&figure, (40.0, 120.0, 120.0, 160.0)));
}

#[test]
fn a_picture_with_less_ink_than_a_letter_is_left_out() {
    let mut doc = Document::with_version("1.7");
    let pictures = [0, 1, 24].map(|inked| {
        let samples = (0..24 * 24).map(|at| if at < inked { 0 } else { 200 });
        let gray = Object::Name(b"DeviceGray".to_vec());
        picture(&mut doc, gray, samples.collect(), None)
    });

    let saved = saved(doc, &pictures.map(|picture| (picture, WRITTEN_OVER)));

    assert_eq!(saved.iter().map(Vec::len).collect::<Vec<_>>(), [0, 0, 1]);
}

#[test]
fn a_blank_piece_of_a_scanned_page_is_left_out() {
    let blank = vec![0xFF; 3];
    let black_below = vec![0xFF, 0xF2, 0x6A, 0x05, 0xFF, 0xFF, 0xFF];
    let mut doc = Document::with_version("1.7");
    let pictures = [blank, black_below].map(|rows| {
        let fax = dictionary! {
            "K" => -1, "Columns" => 24, "Rows" => 24, "EndOfBlock" => false,
        };
        doc.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 24, "Height" => 24,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 1,
                "Filter" => "CCITTFaxDecode", "DecodeParms" => fax,
            },
            rows,
        ))
    });

    let saved = saved(doc, &pictures.map(|picture| (picture, WRITTEN_OVER)));

    assert_eq!(saved.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn a_picture_shown_on_many_pages_is_decoration_however_often_the_file_holds_it() {
    let mut doc = Document::with_version("1.7");
    let mut picture = |start: usize| {
        let samples = (start..start + 24 * 24).map(|at| at as u8).collect();
        picture(&mut doc, "DeviceGray".into(), samples, None)
    };
    let (figure, logo) = (picture(1), picture(0));
    let copies_of_the_logo = [picture(0), picture(0)];
    let mut pages = vec![(figure, UPRIGHT), (figure, UPRIGHT)];

    let shown = |pages: &[(ObjectId, &str)]| {
        let saved = saved(doc.clone(), pages);
        saved.iter().map(Vec::len).collect::<Vec<_>>()
    };

    pages.extend([logo; 3].map(|logo| (logo, UPRIGHT)));
    assert_eq!(shown(&pages), [1, 1, 0, 0, 0]);
    pages.truncate(3);
    pages.extend(copies_of_the_logo.map(|logo| (logo, UPRIGHT)));
    assert_eq!(shown(&pages), [1, 1, 0, 0, 0]);
}
