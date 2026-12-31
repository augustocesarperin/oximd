use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::stream::{ImageColorSpace, ImageDecodeParams};
use hayro::hayro_syntax::object::{ObjectIdentifier, Stream};
use hayro::hayro_syntax::page::{Page, Rotation};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::{Rgb, RgbImage, imageops};
use lopdf::{Document, ObjectId};
use oximd_core::{Bbox, Error};

use crate::open_document;

const POINTS_PER_INCH: f32 = 72.0;
const MAX_SIDE: f32 = 4096.0;

pub struct PageImages {
    pdf: Pdf,
    places: Vec<Option<usize>>,
    dpi: f32,
}

pub struct PageImage {
    pub pixels: RgbImage,
    pub points_per_pixel: f64,
}

impl PageImage {
    pub fn crop(&self, sheet: Bbox, bbox: Bbox) -> Option<RgbImage> {
        let (w, h) = self.pixels.dimensions();
        let x = |v: f64| (((v - sheet.0) / self.points_per_pixel).round() as u32).min(w);
        let y = |v: f64| (((v - sheet.1) / self.points_per_pixel).round() as u32).min(h);
        let (left, top, right, bottom) = (x(bbox.0), y(bbox.1), x(bbox.2), y(bbox.3));
        (right > left && bottom > top)
            .then(|| piece_of(&self.pixels, (left, top), (right - left, bottom - top)))
    }
}

pub(crate) fn piece_of(
    image: &RgbImage,
    (left, top): (u32, u32),
    (width, height): (u32, u32),
) -> RgbImage {
    let mut piece = RgbImage::new(width, height);
    let bytes = |pixels: u32| 3 * pixels as usize;
    let rows = image
        .chunks_exact(bytes(image.width()))
        .skip(top as usize)
        .map(|row| &row[bytes(left)..bytes(left + width)]);
    for (to, from) in piece.chunks_exact_mut(bytes(width)).zip(rows) {
        to.copy_from_slice(from);
    }
    piece
}

impl PageImages {
    pub fn open(input_pdf: &str, pdf_password: Option<&str>, dpi: f32) -> Result<Self, Error> {
        let doc = open_document(input_pdf, pdf_password).ok();
        Self::of(doc.as_ref(), input_pdf, pdf_password, dpi)
    }

    pub(crate) fn of(
        doc: Option<&Document>,
        input_pdf: &str,
        pdf_password: Option<&str>,
        dpi: f32,
    ) -> Result<Self, Error> {
        let bytes = std::fs::read(input_pdf)?;
        let pdf = Pdf::new_with_password(bytes, pdf_password.unwrap_or_default())
            .map_err(|err| Error::Ocr(format!("drawing {input_pdf}: {err:?}")))?;
        let places = match doc {
            Some(doc) => places_of_pages(doc, &pdf),
            None => (0..pdf.pages().len()).map(Some).collect(),
        };
        Ok(Self { pdf, places, dpi })
    }

    pub fn page_count(&self) -> usize {
        self.places.len()
    }

    fn page(&self, page: usize) -> Option<&Page<'_>> {
        self.pdf.pages().get((*self.places.get(page)?)?)
    }

    pub(crate) fn grays_of(
        &self,
        picture: ObjectId,
        (width, height): (u32, u32),
    ) -> Option<Vec<u8>> {
        let decode = || {
            let id = ObjectIdentifier::new(picture.0, i32::from(picture.1));
            let stream = self.pdf.xref().get::<Stream<'_>>(id)?;
            let wanted = ImageDecodeParams {
                is_indexed: false,
                bpc: None,
                num_components: Some(1),
                target_dimension: None,
                width,
                height,
            };
            let decoded = stream.decoded_image(&wanted).ok()?;
            let is_gray = matches!(decoded.image_data?.color_space, Some(ImageColorSpace::Gray));
            is_gray.then(|| decoded.data.into_owned())
        };
        catch_unwind(AssertUnwindSafe(decode)).ok().flatten()
    }

    pub fn image(&self, page: usize) -> Result<PageImage, Error> {
        self.drawn(page, |dimensions| fitting_scale(dimensions, self.dpi))
    }

    pub fn image_turned(&self, page: usize, turn: u32) -> Result<PageImage, Error> {
        let mut image = self.image(page)?;
        let shown = match self.page(page).map(Page::rotation) {
            None | Some(Rotation::None) => 0,
            Some(Rotation::Horizontal) => 90,
            Some(Rotation::Flipped) => 180,
            Some(Rotation::FlippedHorizontal) => 270,
        };
        image.pixels = match (turn + 360 - shown) % 360 {
            90 => imageops::rotate90(&image.pixels),
            180 => imageops::rotate180(&image.pixels),
            270 => imageops::rotate270(&image.pixels),
            _ => image.pixels,
        };
        Ok(image)
    }

    pub fn image_within(&self, page: usize, longest_side: f32) -> Result<PageImage, Error> {
        self.drawn(page, |(width, height)| longest_side / width.max(height))
    }

    fn drawn(&self, page: usize, scale: impl Fn((f32, f32)) -> f32) -> Result<PageImage, Error> {
        catch_unwind(AssertUnwindSafe(|| self.draw(page, scale)))
            .ok()
            .flatten()
            .ok_or_else(|| Error::Ocr(format!("page {} could not be drawn", page + 1)))
    }

    fn draw(&self, page: usize, scale: impl Fn((f32, f32)) -> f32) -> Option<PageImage> {
        let page = self.page(page)?;
        let scale = scale(page.render_dimensions());
        let drawn = hayro::render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let mut pixels = RgbImage::new(drawn.width().into(), drawn.height().into());
        for (to, from) in pixels.pixels_mut().zip(drawn.data()) {
            *to = Rgb([from.r, from.g, from.b]);
        }
        Some(PageImage {
            pixels,
            points_per_pixel: 1.0 / f64::from(scale),
        })
    }
}

fn places_of_pages(doc: &Document, pdf: &Pdf) -> Vec<Option<usize>> {
    let drawn = pdf.pages().iter().enumerate();
    let places: HashMap<_, _> = drawn
        .filter_map(|(at, page)| Some((page.raw().obj_id()?, at)))
        .map(|(id, at)| ((id.obj_number, id.gen_number), at))
        .collect();
    let place = |(number, generation)| places.get(&(number, i32::from(generation))).copied();
    doc.page_iter().map(place).collect()
}

fn fitting_scale((width, height): (f32, f32), dpi: f32) -> f32 {
    (dpi / POINTS_PER_INCH).min(MAX_SIDE / width.max(height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Object, dictionary};

    fn pdf_with_a_black_left_half(shown_turned: i64) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let content = doc.add_object(lopdf::Stream::new(
            dictionary! {},
            b"0 0 100 400 re f".to_vec(),
        ));
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 400.into()],
            "Rotate" => shown_turned,
        });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).expect("pdf");
        bytes
    }

    fn pages_of(pdf: Vec<u8>, dpi: f32) -> PageImages {
        let doc = Document::load_mem(&pdf).expect("pdf");
        let pdf = Pdf::new(pdf).expect("pdf");
        let places = places_of_pages(&doc, &pdf);
        PageImages { pdf, places, dpi }
    }

    #[test]
    fn a_piece_of_a_page_has_the_pixels_of_its_place() {
        let page = RgbImage::from_fn(7, 5, |x, y| Rgb([x as u8, y as u8, 9]));

        let piece = piece_of(&page, (2, 1), (4, 3));

        let expected = RgbImage::from_fn(4, 3, |x, y| Rgb([x as u8 + 2, y as u8 + 1, 9]));
        assert!(piece == expected);
    }

    #[test]
    fn a_page_the_file_has_lost_does_not_move_the_others() {
        let mut doc = Document::load_mem(&pdf_with_a_black_left_half(0)).expect("pdf");
        let lost = doc.new_object_id();
        let tree = doc.catalog().unwrap().get(b"Pages").unwrap();
        let tree = tree.as_reference().unwrap();
        let tree = doc.get_dictionary_mut(tree).unwrap();
        let kids = tree.get_mut(b"Kids").unwrap().as_array_mut().unwrap();
        kids.insert(0, lost.into());
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).expect("pdf");

        let pages = pages_of(pdf, 72.0);

        assert_eq!(pages.page_count(), 2);
        assert!(pages.image(0).is_err());
        let image = pages.image(1).expect("image");
        assert_eq!(image.pixels.get_pixel(50, 200).0, [0, 0, 0]);
    }

    #[test]
    fn a_page_is_drawn_at_the_resolution_asked_for() {
        let pages = pages_of(pdf_with_a_black_left_half(0), 144.0);

        let image = pages.image(0).expect("image");

        assert_eq!(pages.page_count(), 1);
        assert_eq!(image.pixels.dimensions(), (400, 800));
        assert_eq!(image.points_per_pixel, 0.5);
        assert_eq!(image.pixels.get_pixel(100, 400).0, [0, 0, 0]);
        assert_eq!(image.pixels.get_pixel(300, 400).0, [255, 255, 255]);
        assert!(pages.image(1).is_err());
    }

    #[test]
    fn a_page_is_turned_as_asked_for_however_it_is_shown() {
        for shown in [0, 90, 180, 270] {
            let pages = pages_of(pdf_with_a_black_left_half(shown), 72.0);
            let is_black = |turn, x, y| {
                let drawn = pages.image_turned(0, turn).expect("image");
                drawn.pixels.get_pixel(x, y).0 == [0; 3]
            };

            assert!(is_black(0, 50, 300) && !is_black(0, 150, 300));
            assert!(is_black(90, 300, 50) && !is_black(90, 300, 150));
            assert!(is_black(180, 150, 300) && !is_black(180, 50, 300));
            assert!(is_black(270, 300, 150) && !is_black(270, 300, 50));
        }
    }

    #[test]
    fn a_page_is_drawn_to_the_size_asked_for() {
        let pages = pages_of(pdf_with_a_black_left_half(0), 144.0);

        let image = pages.image_within(0, 100.0).expect("image");

        assert_eq!(image.pixels.dimensions(), (50, 100));
        assert_eq!(image.points_per_pixel, 4.0);
    }

    #[test]
    fn a_page_as_wide_as_a_poster_is_drawn_no_larger_than_a_reader_needs() {
        let side = fitting_scale((1771.5, 2372.25), 300.0) * 2372.25;

        assert!((side - MAX_SIDE).abs() < 1.0);
        assert_eq!(fitting_scale((612.0, 792.0), 144.0), 2.0);
    }

    #[test]
    fn crop_uses_the_pdf_origin_and_clips_to_the_sheet() {
        let page = PageImage {
            pixels: RgbImage::new(50, 60),
            points_per_pixel: 0.5,
        };
        let sheet = (110., 0., 135., 30.);
        assert_eq!(
            page.crop(sheet, (115., 1., 120., 4.)).unwrap().dimensions(),
            (10, 6)
        );
        assert_eq!(
            page.crop(sheet, (105., 28., 115., 40.))
                .unwrap()
                .dimensions(),
            (10, 4)
        );
        assert!(page.crop(sheet, (50., 0., 55., 10.)).is_none());
    }
}
