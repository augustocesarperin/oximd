use image::GrayImage;
use image::imageops::{rotate90, rotate180};
use oximd_core::Error;
use rayon::prelude::*;

use crate::find::Found;
use crate::letters::Allowed;
use crate::read::LineReader;
use crate::sideways;
use crate::{Finds, LineBox};

const LONG_LINE_ASPECT: f32 = 3.0;
const MIN_LONG_SHARE: f32 = 0.6;
const MIN_LINES: usize = 4;
const LINES_TRIED: usize = 5;
const SURE: f32 = 0.9;
const SURE_TURNED: f32 = 0.85;
const MIN_GAIN: f32 = 0.1;

pub(crate) struct Upright {
    pub(crate) page: GrayImage,
    pub(crate) found: Found,
    quarters: u8,
}

impl Upright {
    pub(crate) fn of(
        page: GrayImage,
        find: &Finds<'_>,
        reader: &LineReader,
    ) -> Result<Self, Error> {
        let found = find(&page)?;
        let mut upright = Self {
            page,
            found,
            quarters: 0,
        };
        if upright.found.lines.len() >= MIN_LINES
            && share_of_long_lines(&upright.found.lines) < MIN_LONG_SHARE
        {
            let page = rotate90(&upright.page);
            let found = find(&page)?;
            if share_of_long_lines(&found.lines) >= MIN_LONG_SHARE {
                upright = Self {
                    page,
                    found,
                    quarters: 1,
                };
            }
        }
        if upright.stands_on_its_head(reader)? {
            upright.page = rotate180(&upright.page);
            upright.found = find(&upright.page)?;
            upright.quarters += 2;
        }
        sideways::settle(&upright.page, &mut upright.found.lines, find, reader)?;
        Ok(upright)
    }

    fn stands_on_its_head(&self, reader: &LineReader) -> Result<bool, Error> {
        let mut longest = self.found.lines.clone();
        longest.retain(|place| place.length >= LONG_LINE_ASPECT * place.height);
        longest.sort_by(|a, b| b.length.total_cmp(&a.length));
        longest.truncate(LINES_TRIED);
        let certainty = |places: &[LineBox]| {
            let read = |place| {
                Ok(reader
                    .look(&self.page, place)?
                    .certainty(Allowed::EVERYTHING))
            };
            let certainties = places
                .par_iter()
                .map(read)
                .collect::<Result<Vec<_>, Error>>()?;
            Ok::<_, Error>(certainties.iter().sum::<f32>() / certainties.len().max(1) as f32)
        };
        let as_it_is = certainty(&longest)?;
        if longest.is_empty() || as_it_is >= SURE {
            return Ok(false);
        }
        let turned: Vec<LineBox> = longest.into_iter().map(LineBox::upside_down).collect();
        Ok(certainty(&turned)? >= SURE_TURNED.max(as_it_is + MIN_GAIN))
    }

    pub(crate) fn as_given(&self, place: LineBox) -> LineBox {
        let (width, height) = (self.page.width() as f32, self.page.height() as f32);
        let ((x, y), (cos, sin)) = (place.center, place.along);
        let (center, along) = match self.quarters {
            1 => ((y, width - x), (sin, -cos)),
            2 => ((width - x, height - y), (-cos, -sin)),
            3 => ((height - y, x), (-sin, cos)),
            _ => (place.center, place.along),
        };
        LineBox {
            center,
            along,
            ..place
        }
    }
}

fn share_of_long_lines(places: &[LineBox]) -> f32 {
    let area = |place: &LineBox| place.length * place.height;
    let all: f32 = places.iter().map(area).sum();
    let long = |place: &&LineBox| place.length >= LONG_LINE_ASPECT * place.height;
    places.iter().filter(long).map(area).sum::<f32>() / all.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(center: (f32, f32), along: (f32, f32), length: f32, height: f32) -> LineBox {
        LineBox {
            center,
            along,
            length,
            height,
        }
    }

    #[test]
    fn a_place_on_the_turned_page_is_found_again_on_the_page_as_given() {
        let dot = |page: &GrayImage| {
            let (x, y, _) = page
                .enumerate_pixels()
                .find(|(_, _, pixel)| pixel.0[0] == 0)
                .expect("a dot");
            (x as f32 + 0.5, y as f32 + 0.5)
        };
        let mut given = GrayImage::from_pixel(40, 60, image::Luma([255]));
        given.put_pixel(7, 13, image::Luma([0]));
        let mut page = given.clone();
        for quarters in 0..4 {
            let upright = Upright {
                page: page.clone(),
                found: Found::default(),
                quarters,
            };
            let line = upright.as_given(place(dot(&page), (1.0, 0.0), 10.0, 2.0));
            assert_eq!(line.center, dot(&given), "{quarters}");
            let along = [(1.0, 0.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 1.0)][quarters as usize];
            assert_eq!(line.along, along, "{quarters}");
            page = rotate90(&page);
        }
    }

    #[test]
    fn letters_of_a_page_on_its_side_are_no_long_lines() {
        let line = place((50.0, 50.0), (1.0, 0.0), 90.0, 10.0);
        let letter = place((50.0, 50.0), (1.0, 0.0), 10.0, 12.0);

        assert!(share_of_long_lines(&[line, line, letter]) > 0.9);
        assert!(share_of_long_lines(&[letter; 9]) < 0.1);
        assert!(share_of_long_lines(&[]) < 0.1);
    }
}
