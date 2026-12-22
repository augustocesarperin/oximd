use std::cell::OnceCell;

use image::{Rgb, RgbImage};
use oximd_core::{Bbox, PageSignals};

use crate::page_images::piece_of;
use crate::saved_picture::{self, SavedPicture};
use crate::{PageImage, PageImages};

pub(crate) const DPI: f32 = 216.0;
const PAPER: Rgb<u8> = Rgb([255; 3]);

pub(crate) struct PageCutter<'a> {
    pages: Option<&'a PageImages>,
    page: usize,
    signals: &'a PageSignals,
    drawn: OnceCell<Option<PageImage>>,
}

impl<'a> PageCutter<'a> {
    pub(crate) fn new(
        pages: Option<&'a PageImages>,
        page: usize,
        signals: &'a PageSignals,
    ) -> Self {
        Self {
            pages,
            page,
            signals,
            drawn: OnceCell::new(),
        }
    }

    pub(crate) fn cut(&self, bbox: Bbox) -> Option<SavedPicture> {
        let draw = || self.pages?.image_turned(self.page, self.signals.turn).ok();
        let drawn = self.drawn.get_or_init(draw).as_ref()?;
        let piece = drawn.crop(self.signals.sheet?, bbox)?;
        saved_picture::for_a_screen(without_blank_margins(&piece)?)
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
    let size = (right - left + 1, bottom - top + 1);
    Some(piece_of(image, (left, top), size))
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
