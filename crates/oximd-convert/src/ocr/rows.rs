use image::RgbImage;
use oximd_ocr::ReadLine;

pub(super) fn recover(
    lines: &mut Vec<ReadLine>,
    pixels: &RgbImage,
    mut read: impl FnMut(&RgbImage) -> Option<ReadLine>,
) {
    let vertical = |line: &ReadLine| {
        line.place.along.1.abs() > 0.98 && line.place.length > 3.0 * line.place.height
    };
    let digits = |line: &ReadLine| {
        line.words
            .iter()
            .map(|word| word.text.bytes().filter(u8::is_ascii_digit).count())
            .sum::<usize>()
    };
    let columns: Vec<_> = lines.iter().filter(|l| vertical(l)).collect();
    if columns.len() < 3 || columns.iter().filter(|l| digits(l) >= 3).count() < 2 {
        return;
    }
    let mut left = f32::INFINITY;
    let mut right = 0_f32;
    let mut top = f32::INFINITY;
    let mut bottom = 0_f32;
    for col in &columns {
        let place = col.place;
        let (x, y) = place.center;
        left = left.min(x - place.height / 2.);
        right = right.max(x + place.height / 2.);
        top = top.min(y - place.length / 2.);
        bottom = bottom.max(y + place.length / 2.);
    }
    if columns
        .iter()
        .any(|c| c.place.length < (bottom - top) * 0.75)
        || !lines.iter().any(|l| {
            l.place.along.0 > 0.98
                && (l.place.center.1 < top || l.place.center.1 > bottom)
                && l.text().contains(char::is_alphabetic)
        })
    {
        return;
    }
    let pad = (right - left) / columns.len() as f32 * 0.3;
    let x = (left - pad) as u32;
    let end = ((right + pad).ceil() as u32).min(pixels.width());
    let top = (top as u32).min(pixels.height());
    let bottom = (bottom.ceil() as u32).min(pixels.height());
    if end <= x || bottom <= top || end - x > 2048 || bottom - top > 4096 {
        return;
    }
    let in_group = |l: &ReadLine| {
        let (cx, cy) = l.place.center;
        vertical(l) || (cx >= x as f32 && cx < end as f32 && cy >= top as f32 && cy < bottom as f32)
    };
    if lines.iter().filter(|l| in_group(l)).any(|l| {
        let mut letters = l
            .words
            .iter()
            .flat_map(|w| w.text.chars())
            .filter(|c| c.is_alphabetic());
        letters
            .next()
            .is_some_and(|first| letters.any(|next| next != first))
    }) {
        return;
    }
    let mut bands = Vec::new();
    let mut opening = None;
    for y in top..=bottom {
        let ink = y < bottom
            && (x..end)
                .filter(|&i| pixels.get_pixel(i, y).0[1] < 128)
                .nth(1)
                .is_some();
        if ink {
            opening.get_or_insert(y);
        } else if let Some(start) = opening.take() {
            bands.push((start, y));
        }
    }
    if !(3..=48).contains(&bands.len()) {
        return;
    }
    let pitch = (bottom - top) as f32 / bands.len() as f32;
    if bands
        .windows(2)
        .any(|pair| ((pair[1].0 - pair[0].0) as f32 - pitch).abs() > pitch * 0.25)
    {
        return;
    }
    let mut rows = Vec::with_capacity(bands.len());
    for (a, b) in bands {
        let pad = ((b - a) / 6).max(1);
        let y = a.saturating_sub(pad);
        let height = b.saturating_add(pad).min(pixels.height()) - y;
        let tile = image::imageops::crop_imm(pixels, x, y, end - x, height).to_image();
        let Some(mut line) = read(&tile) else {
            return;
        };
        if line.confidence < 0.8 || digits(&line) < 2 {
            return;
        }
        line.place.center.0 += x as f32;
        line.place.center.1 += y as f32;
        rows.push(line);
    }
    if rows.iter().map(digits).sum::<usize>()
        < lines
            .iter()
            .filter(|l| in_group(l))
            .map(digits)
            .sum::<usize>()
    {
        return;
    }
    lines.retain(|l| !in_group(l));
    lines.extend(rows);
}

#[cfg(test)]
mod tests {
    use super::*;

    use image::Rgb;
    use oximd_ocr::{LineBox, ReadWord};

    fn line(x: f32, y: f32, text: &str, vertical: bool) -> ReadLine {
        ReadLine {
            place: LineBox {
                center: (x, y),
                along: if vertical { (0., 1.) } else { (1., 0.) },
                length: 80.,
                height: 14.,
            },
            words: vec![ReadWord {
                text: text.into(),
                start: 2.,
                end: 78.,
            }],
            confidence: 0.95,
            code: false,
        }
    }

    #[test]
    fn upright_numeric_rows_outvote_independently_rotated_columns() {
        let mut image = RgbImage::from_pixel(160, 140, Rgb([255; 3]));
        let mut original = vec![
            line(60., 14., "The prices", false),
            line(46., 80., "1234", true),
            line(66., 80., "XXXX", true),
            line(86., 80., "5678", true),
        ];
        for y in [43, 63, 83, 103] {
            for row in y..y + 14 {
                for x in [44, 45, 46, 64, 65, 66, 84, 85, 86] {
                    image.put_pixel(x, row, Rgb([0; 3]));
                }
            }
        }
        recover(&mut original, &image, |_| None);
        assert_eq!(original[1].text(), "1234");
        let mut guesses = ["1 x 5", "2 x 6", "3 x 7", "4 x 8"].into_iter();
        recover(&mut original, &image, |_| {
            Some(line(30., 10., guesses.next().unwrap(), false))
        });
        assert_eq!(
            original.iter().map(ReadLine::text).collect::<Vec<_>>(),
            ["The prices", "1 x 5", "2 x 6", "3 x 7", "4 x 8"]
        );
        assert!(original[4].place.center.1 > 90.);
    }

    #[test]
    fn text_on_a_rotated_page_is_not_a_numeric_grid() {
        let mut lines = vec![
            line(30., 55., "12345", true),
            line(48., 55., "67890", true),
            line(66., 55., "12345", true),
        ];
        recover(&mut lines, &RgbImage::new(100, 100), |_| {
            panic!("not a grid")
        });
        assert_eq!(lines.len(), 3);
    }
}
