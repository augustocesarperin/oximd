use image::GrayImage;

use crate::{LineBox, paper};

const INK: f32 = 0.5;
const MIN_INK: usize = 2;
const EDGE_SHARE: f32 = 0.2;
const MAX_LENGTH: f32 = 2.0;
const ROOM: f32 = 0.5;
const BRACKETS: &str = "{}()[];,";

pub(crate) fn find(page: &GrayImage, row: &LineBox) -> Option<LineBox> {
    let (width, height) = (row.length as usize, row.height as usize);
    if width == 0 || height == 0 || width > page.width() as usize {
        return None;
    }
    if !(0.0..page.height() as f32).contains(&row.center.1) {
        return None;
    }
    let ink = paper::laid_flat(page, row, (width, height), width).into_data();
    let edge = (height as f32 * EDGE_SHARE) as usize;
    let holds_ink = |&x: &usize| {
        let dark = (edge..height - edge).filter(|y| ink[y * width + x] > INK);
        dark.count() >= MIN_INK
    };
    let first = (0..width).find(holds_ink)?;
    let last = (0..width).rfind(holds_ink)?;
    let length = (last - first + 1) as f32;
    (length <= MAX_LENGTH * row.height).then(|| LineBox {
        center: row.at(first as f32 + length / 2.0, row.height / 2.0),
        length: length + ROOM * row.height,
        ..*row
    })
}

pub(crate) fn are_brackets(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|ch| BRACKETS.contains(ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> LineBox {
        LineBox {
            center: (100.0, 50.0),
            along: (1.0, 0.0),
            length: 160.0,
            height: 20.0,
        }
    }

    fn page(marks: &[(u32, u32, u32, u32)]) -> GrayImage {
        GrayImage::from_fn(200, 100, |x, y| {
            let dark = |&(left, top, right, bottom): &(u32, u32, u32, u32)| {
                (left..right).contains(&x) && (top..bottom).contains(&y)
            };
            image::Luma([if marks.iter().any(dark) { 0 } else { 255 }])
        })
    }

    #[test]
    fn a_sign_alone_in_its_row_is_found_where_it_stands() {
        let below_the_line_above = (150, 38, 154, 43);

        let place = find(&page(&[(40, 42, 48, 58), below_the_line_above]), &row());

        let place = place.expect("a sign");
        assert_eq!((place.center, place.length), ((44.0, 50.0), 18.0));
    }

    #[test]
    fn an_empty_row_and_a_row_of_words_hold_no_lone_sign() {
        assert!(find(&page(&[]), &row()).is_none());
        assert!(find(&page(&[(40, 42, 48, 58), (90, 42, 98, 58)]), &row()).is_none());
        let below_the_page = LineBox {
            center: (100.0, 130.0),
            ..row()
        };
        assert!(find(&page(&[(40, 90, 48, 100)]), &below_the_page).is_none());
    }
}
