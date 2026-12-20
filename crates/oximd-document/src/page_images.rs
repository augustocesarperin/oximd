use std::panic::{AssertUnwindSafe, catch_unwind};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::RgbImage;
use oximd_core::{Bbox, Error};

const POINTS_PER_INCH: f32 = 72.0;
const MAX_SIDE: f32 = 4096.0;

pub struct PageImages {
    pdf: Pdf,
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
        (right > left && bottom > top).then(|| {
            image::imageops::crop_imm(&self.pixels, left, top, right - left, bottom - top)
                .to_image()
        })
    }
}

impl PageImages {
    pub fn open(input_pdf: &str, pdf_password: Option<&str>, dpi: f32) -> Result<Self, Error> {
        let bytes = std::fs::read(input_pdf)?;
        let pdf = Pdf::new_with_password(bytes, pdf_password.unwrap_or_default())
            .map_err(|err| Error::Ocr(format!("drawing {input_pdf}: {err:?}")))?;
        Ok(Self { pdf, dpi })
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    pub fn image(&self, page: usize) -> Result<PageImage, Error> {
        self.drawn(page, |dimensions| fitting_scale(dimensions, self.dpi))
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
        let page = self.pdf.pages().get(page)?;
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
        let pixels = drawn
            .data()
            .iter()
            .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
            .collect();
        Some(PageImage {
            pixels: RgbImage::from_raw(drawn.width().into(), drawn.height().into(), pixels)?,
            points_per_pixel: 1.0 / f64::from(scale),
        })
    }
}

fn fitting_scale((width, height): (f32, f32), dpi: f32) -> f32 {
    (dpi / POINTS_PER_INCH).min(MAX_SIDE / width.max(height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Document, Object, Stream, dictionary};

    fn pdf_with_a_black_left_half() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let content = doc.add_object(Stream::new(dictionary! {}, b"0 0 100 400 re f".to_vec()));
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 400.into()],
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

    #[test]
    fn a_page_is_drawn_at_the_resolution_asked_for() {
        let pages = PageImages {
            pdf: Pdf::new(pdf_with_a_black_left_half()).expect("pdf"),
            dpi: 144.0,
        };

        let image = pages.image(0).expect("image");

        assert_eq!(pages.page_count(), 1);
        assert_eq!(image.pixels.dimensions(), (400, 800));
        assert_eq!(image.points_per_pixel, 0.5);
        assert_eq!(image.pixels.get_pixel(100, 400).0, [0, 0, 0]);
        assert_eq!(image.pixels.get_pixel(300, 400).0, [255, 255, 255]);
        assert!(pages.image(1).is_err());
    }

    #[test]
    fn a_page_is_drawn_to_the_size_asked_for() {
        let pages = PageImages {
            pdf: Pdf::new(pdf_with_a_black_left_half()).expect("pdf"),
            dpi: 144.0,
        };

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
