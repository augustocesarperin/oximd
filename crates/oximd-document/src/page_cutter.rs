use std::cell::OnceCell;

use image::{Rgb, RgbImage, imageops};
use lopdf::ObjectId;
use oximd_core::{Bbox, PageSignals};

use crate::saved_picture::{self, SavedPicture};
use crate::{PageImage, PageImages};

const DPI: f32 = 216.0;
const PAPER: Rgb<u8> = Rgb([255; 3]);

pub(crate) struct PageCutter<'a> {
    input_pdf: &'a str,
    pdf_password: Option<&'a str>,
    pages: OnceCell<Option<PageImages>>,
    last_drawn: Option<(usize, PageImage)>,
}

impl<'a> PageCutter<'a> {
    pub(crate) fn new(input_pdf: &'a str, pdf_password: Option<&'a str>) -> Self {
        Self {
            input_pdf,
            pdf_password,
            pages: OnceCell::new(),
            last_drawn: None,
        }
    }

    fn pages(&self) -> Option<&PageImages> {
        let open = || PageImages::open(self.input_pdf, self.pdf_password, DPI).ok();
        self.pages.get_or_init(open).as_ref()
    }

    pub(crate) fn grays_of(&self, picture: ObjectId, size: (u32, u32)) -> Option<Vec<u8>> {
        self.pages()?.grays_of(picture, size)
    }

    pub(crate) fn cut(
        &mut self,
        page: usize,
        signals: &PageSignals,
        bbox: Bbox,
    ) -> Option<SavedPicture> {
        if self.last_drawn.as_ref().is_none_or(|(at, _)| *at != page) {
            let drawn = self.pages()?.image_turned(page, signals.turn).ok()?;
            self.last_drawn = Some((page, drawn));
        }
        let (_, drawn) = self.last_drawn.as_ref()?;
        saved_picture::for_a_screen(without_blank_margins(&drawn.crop(signals.sheet?, bbox)?)?)
    }
}

fn without_blank_margins(image: &RgbImage) -> Option<RgbImage> {
    let inked = image
        .enumerate_pixels()
        .filter(|(.., pixel)| **pixel != PAPER);
    let (left, top, right, bottom) = inked.fold(None, |box_, (x, y, _)| {
        let (l, t, r, b) = box_.unwrap_or((x, y, x, y));
        Some((x.min(l), y.min(t), x.max(r), y.max(b)))
    })?;
    let (width, height) = (right - left + 1, bottom - top + 1);
    Some(imageops::crop_imm(image, left, top, width, height).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_loses_its_blank_margins_and_a_blank_piece_is_no_picture() {
        let mut piece = RgbImage::from_pixel(10, 10, PAPER);
        assert!(without_blank_margins(&piece).is_none());

        piece.put_pixel(3, 4, Rgb([0; 3]));
        piece.put_pixel(5, 8, Rgb([200; 3]));

        let figure = without_blank_margins(&piece).unwrap();
        assert_eq!(figure.dimensions(), (3, 5));
    }
}
