use super::{ReadPage, ReadText, StructuredBlockRecord};
use image::RgbImage;
use oximd_core::{Bbox, BlockRole, StructuredLineRecord, StructuredSpanRecord, bbox_union};
use oximd_pdf::TextTurn;

pub(super) struct Numbered {
    pub(super) rows: ReadPage,
    pub(super) first: usize,
    pub(super) independent: bool,
}

impl Numbered {
    pub(super) fn continues(&self, next: usize, above: Bbox, area: Bbox) -> bool {
        let tolerance = (area.2 - area.0) * 0.01;
        let pitch = (area.3 - area.1) / self.rows.texts.len() as f64;
        self.first == next
            && (above.0 - area.0).abs() <= tolerance
            && (above.2 - area.2).abs() <= tolerance
            && (above.3 - area.1).abs() <= pitch * 0.4
    }
}

/// A screenshot has no font information. Require both a regularly spaced
/// counter and independent signs of source code before discarding the counter.
pub(super) fn numbered(page: &ReadPage, pixels: Option<&RgbImage>) -> Option<Numbered> {
    let anchor = page
        .texts
        .iter()
        .filter(|word| word.turn == TextTurn::Level && word.right < page.width * 0.2)
        .min_by(|a, b| a.right.total_cmp(&b.right))?;
    anchor.text.trim().parse::<usize>().ok()?;
    let edge = anchor.right + anchor.size * 0.5;
    let (mut labels, body): (Vec<_>, Vec<_>) =
        page.texts.iter().partition(|word| word.right <= edge);
    if labels.len() < 4 || body.is_empty() {
        return None;
    }
    labels.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
    let mut upright = labels
        .iter()
        .enumerate()
        .filter(|(_, w)| w.turn == TextTurn::Level);
    let (i, first_label) = upright.next()?;
    let (j, last_label) = upright.next_back()?;
    let first = first_label
        .text
        .trim()
        .parse::<usize>()
        .ok()?
        .checked_sub(i)?;
    let pitch = (last_label.baseline - first_label.baseline) / (j - i) as f64;
    let start = first_label.baseline - i as f64 * pitch;
    if pitch < anchor.size * 0.75 || pitch > anchor.size * 2.0 || pitch <= 0.0 {
        return None;
    }
    let baseline = |i: usize| start + i as f64 * pitch;
    let mut confirmed = 0;
    for (i, label) in labels.iter().enumerate() {
        let mark = label.text.trim();
        let distance = (label.baseline - baseline(i)).abs();
        if label.turn == TextTurn::Level {
            if mark.parse::<usize>().ok()? != first.checked_add(i)?
                || distance > pitch * 0.4
                || (label.right - anchor.right).abs() > anchor.size * 0.55
            {
                return None;
            }
            confirmed += 1;
        } else if mark.chars().count() > 2
            || distance > pitch * 0.8
            || (label.right - anchor.right).abs() > anchor.size
        {
            return None;
        }
    }
    if confirmed < 4 {
        return None;
    }
    let mut rows = vec![Vec::new(); labels.len()];
    let origin = body
        .iter()
        .filter(|w| w.turn == TextTurn::Level)
        .map(|w| w.left)
        .reduce(f64::min)?;
    if origin < edge + anchor.size * 0.5 {
        return None;
    }
    let mut rotated_marks = Vec::new();
    for word in body {
        if word.turn != TextTurn::Level {
            let mark = word.text.trim();
            if word.left.max(word.right) < origin
                && (matches!(mark.as_bytes(), [b'0'..=b'9'])
                    || !mark.chars().any(char::is_alphanumeric)
                    || mark.contains('□') && mark.chars().all(|c| c == '□' || c.is_ascii_digit()))
            {
                continue;
            }
            if mark.chars().count() != 1 || word.size >= pitch * 0.7 || rotated_marks.len() >= 6 {
                return None;
            }
            let index = ((word.baseline - start) / pitch).round() as usize;
            rotated_marks.push((index, word.left));
            continue;
        }
        let row = ((word.baseline - start) / pitch).round() as usize;
        if (word.baseline - baseline(row)).abs() > pitch * 0.4 {
            return None;
        }
        rows.get_mut(row)?.push(word);
    }
    let mut strong = 0;
    let mut written = 0;
    let mut texts = Vec::with_capacity(rows.len());
    for (i, mut row) in rows.into_iter().enumerate() {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
        let text = row
            .iter()
            .map(|word| word.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let signal = oximd_markdown::code_line_signals(&text, 0.0);
        strong += usize::from(signal.is_strong && signal.structural);
        written += usize::from(!text.is_empty());
        texts.push(ReadText {
            text,
            left: row.first().map_or(origin, |w| w.left),
            right: row.last().map_or(origin, |w| w.right),
            baseline: baseline(i),
            end_baseline: baseline(i),
            size: anchor.size,
            turn: TextTurn::Level,
            code: false,
        });
    }
    let independent = strong >= 2 && strong * 4 >= written;
    if !independent && first <= 1 {
        return None;
    }
    let pixels = pixels
        .filter(|p| page.width == f64::from(p.width()) && page.height == f64::from(p.height()));
    let left = edge + pitch * 0.4;
    for (index, x) in rotated_marks {
        let row = texts.get_mut(index)?;
        if !row.text.is_empty() {
            return None;
        }
        let (mark, at) = read_indented_mark(pixels?, left, row.baseline, pitch)?;
        if (at - x).abs() > pitch * 0.55 {
            return None;
        }
        row.text = mark;
        row.left = at;
        row.right = at + pitch / 2.;
    }
    if let Some(pixels) = pixels {
        for row in texts.iter_mut().filter(|row| row.text.is_empty()).take(4) {
            if let Some(mark) = read_isolated_mark(pixels, origin, row.baseline, pitch) {
                row.text = mark;
                row.right = origin + pitch / 2.0;
            } else if let Some((mark, at)) = read_indented_mark(pixels, left, row.baseline, pitch) {
                row.text = mark;
                row.left = at;
                row.right = at + pitch / 2.;
            }
        }
    }
    Some(Numbered {
        first,
        independent,
        rows: ReadPage {
            width: page.width,
            height: page.height,
            texts,
            signs: Vec::new(),
            rules: Vec::new(),
        },
    })
}

fn read_isolated_mark(pixels: &RgbImage, x: f64, y: f64, pitch: f64) -> Option<String> {
    let width = pitch.round() as u32;
    if !(4..=256).contains(&width) {
        return None;
    }
    let read = |left: f64, top: f64| {
        let x = (x - left * pitch) as u32;
        let y = (y - top * pitch) as u32;
        let height = width.min(pixels.height().saturating_sub(y));
        if x.checked_add(width)? > pixels.width() || (height as f64) < pitch * 0.8 {
            return None;
        }
        let tile = image::imageops::crop_imm(pixels, x, y, width, height).to_image();
        crate::extraction::ocr::read_code_symbol(&tile)
    };
    let (a, first) = read(0.25, 0.8)?;
    if a.len() != 1 || !a.as_bytes()[0].is_ascii_punctuation() || first < 0.90 {
        return None;
    }
    let (b, second) = read(0.1, 0.72)?;
    (a == b && second >= 0.90 && first.max(second) >= 0.98).then_some(a)
}

/// Locate the last ink band on a sparse row. The vertical guides to its
/// left are UI, not part of the glyph. Reject long runs and border noise.
fn isolated_ink(pixels: &RgbImage, left: u32, y: f64, pitch: f64) -> Option<(u32, u32, u32, u32)> {
    if !(4.0..=256.).contains(&pitch) {
        return None;
    }
    let top = (y - 0.78 * pitch) as u32;
    let end = ((y + 0.24 * pitch) as u32).min(pixels.height());
    let ink = |x| {
        (top..end)
            .filter(|&iy| pixels.get_pixel(x, iy).0[1] < 155)
            .nth(1)
            .is_some()
    };
    let right = (left..pixels
        .width()
        .min(left.saturating_add((pitch * 12.) as u32)))
        .rev()
        .find(|&x| ink(x))?;
    let x = (left..right)
        .rev()
        .take_while(|&x| ink(x))
        .last()
        .unwrap_or(right);
    let extent = |row| (x..=right).any(|col| pixels.get_pixel(col, row).0[1] < 155);
    let y0 = (top..end).find(|&row| extent(row))?;
    let y1 = (top..end).rev().find(|&row| extent(row))?;
    let (w, h) = (right + 1 - x, y1 + 1 - y0);
    (w >= 2 && f64::from(w) < pitch * 0.5 && f64::from(h) >= pitch * 0.3).then_some((x, y0, w, h))
}

fn read_indented_mark(pixels: &RgbImage, left: f64, y: f64, pitch: f64) -> Option<(String, f64)> {
    let (x, top, w, h) = isolated_ink(pixels, left as u32, y, pitch)?;
    if x < 2 || x + w + 2 > pixels.width() {
        return None;
    }
    let glyph = image::imageops::crop_imm(pixels, x - 2, top, w + 4, h).to_image();
    let read = |pad| {
        let mut tile = RgbImage::from_pixel(w + 4 + 2 * pad, h + 2 * pad, image::Rgb([255; 3]));
        image::imageops::overlay(&mut tile, &glyph, i64::from(pad), i64::from(pad));
        crate::extraction::ocr::read_code_symbol(&tile)
    };
    let (a, first) = read(h / 5)?;
    if a.len() != 1 || !a.as_bytes()[0].is_ascii_punctuation() || first < 0.9 {
        return None;
    }
    let (b, second) = read(3 * h / 10)?;
    (a == b && second >= 0.90 && first.max(second) >= 0.98).then_some((a, f64::from(x)))
}

pub(super) fn code_block(page: ReadPage) -> StructuredBlockRecord {
    let mut block = StructuredBlockRecord {
        role: Some(BlockRole::Code),
        ..Default::default()
    };
    for row in page.texts {
        let bbox = (row.left, row.baseline - row.size, row.right, row.baseline);
        block.bbox = Some(block.bbox.map_or(bbox, |prior| bbox_union(prior, bbox)));
        block.line_sizes.push(row.size);
        block.raw_lines.push(row.text.clone());
        block.lines.push(StructuredLineRecord {
            text: row.text.clone(),
            spans: vec![StructuredSpanRecord {
                text: row.text,
                size: row.size,
                is_monospace: true,
                bbox: Some(bbox),
                ..Default::default()
            }],
            ..Default::default()
        });
    }
    block.text = block.raw_lines.join("\n");
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(page: &ReadPage, pixels: Option<&RgbImage>) -> Option<ReadPage> {
        numbered(page, pixels)
            .filter(|l| l.independent)
            .map(|l| l.rows)
    }

    fn screenshot(rows: &[&str]) -> ReadPage {
        let mut texts = Vec::new();
        for (i, line) in rows.iter().enumerate() {
            let baseline = 20.0 + 25.0 * i as f64;
            texts.push(ReadText {
                text: (i + 1).to_string(),
                left: 10.0,
                right: 20.0,
                baseline,
                end_baseline: baseline,
                size: 18.0,
                turn: TextTurn::Level,
                code: false,
            });
            let content = line.trim_start();
            if !content.is_empty() {
                let left = 60.0 + (line.len() - content.len()) as f64 * 10.0;
                texts.push(ReadText {
                    text: content.to_string(),
                    left,
                    right: left + content.len() as f64 * 10.0,
                    baseline: baseline + 1.0,
                    end_baseline: baseline + 1.0,
                    size: 18.0,
                    turn: TextTurn::Level,
                    code: false,
                });
            }
        }
        ReadPage {
            width: 700.0,
            height: 25.0 * rows.len() as f64,
            texts,
            signs: Vec::new(),
            rules: Vec::new(),
        }
    }

    #[test]
    fn a_numbered_screenshot_keeps_lines_gaps_indentation_and_literal_text() {
        let mut page = screenshot(&[
            "#include <stdio.h>",
            "int main(void) {",
            "",
            "    printf(\"sd\");",
            "    return 0;",
            "}",
        ]);
        page.texts[2].turn = TextTurn::Down;
        page.texts[2].baseline -= 8.0;
        page.texts.reverse();
        let listing = read(&page, None).expect("numbered source");
        let block = code_block(listing);
        assert_eq!(block.role, Some(BlockRole::Code));
        assert_eq!(
            block.raw_lines,
            [
                "#include <stdio.h>",
                "int main(void) {",
                "",
                "printf(\"sd\");",
                "return 0;",
                "}"
            ]
        );
        assert_eq!(
            oximd_markdown::listing_indents(&block.lines),
            [0, 0, 0, 4, 4, 0]
        );
    }

    #[test]
    fn the_counter_is_measured_from_upright_numbers_not_rotated_glyphs() {
        let mut page = screenshot(&[
            "int main() {",
            "    int a;",
            "    int b;",
            "    a = 1;",
            "    b = 2;",
            "    printf(\"total\");",
            "    a++;",
            "    a += b;",
            "    b++;",
            "    return a;",
            "}",
        ]);
        for (i, label) in page.texts.iter_mut().step_by(2).enumerate().take(8) {
            if i == 2 {
                continue;
            }
            label.turn = TextTurn::Down;
            label.baseline -= 12.;
            label.right -= 9.;
            if i == 7 {
                label.text = "OO".into();
            }
        }
        let listing = read(&page, None).expect("consistent numbered gutter");
        assert_eq!(listing.texts.len(), 11);
        assert_eq!(listing.texts[7].text, "a += b;");
        page.texts[14].text = "folded text".into();
        assert!(read(&page, None).is_none());
    }

    #[test]
    fn contiguous_image_tiles_require_a_continuous_counter() {
        let head = screenshot(&["int main() {", "    int i = 0;", "    i++;", "    i++;"]);
        let mut tail = screenshot(&["    a +", "    b +", "    c;", "}"]);
        for (i, word) in tail.texts.iter_mut().step_by(2).enumerate() {
            word.text = (i + 5).to_string();
        }
        let upper = numbered(&head, None).expect("source code");
        let lower = numbered(&tail, None).expect("continuation");
        assert!(upper.independent);
        assert!(!lower.independent);
        let upper_area = (20., 40., 300., 80.);
        assert!(lower.continues(5, upper_area, (20., 79.5, 300., 120.)));
        assert!(!lower.continues(5, upper_area, (20., 92., 300., 132.)));
        assert!(!lower.continues(5, upper_area, (40., 80., 320., 120.)));
        assert!(!lower.continues(6, upper_area, (20., 80., 300., 120.)));
    }

    #[test]
    fn a_lone_glyph_may_be_indented_away_from_the_first_column() {
        let mut pixels = RgbImage::from_pixel(220, 48, image::Rgb([255; 3]));
        for y in 14..32 {
            for x in 126..133 {
                pixels.put_pixel(x, y, image::Rgb([12; 3]));
            }
        }
        assert_eq!(isolated_ink(&pixels, 62, 34., 30.), Some((126, 14, 7, 18)));
        assert!(isolated_ink(&pixels, 62, 5., 12.).is_none());
        for y in 14..32 {
            for x in 133..168 {
                pixels.put_pixel(x, y, image::Rgb([12; 3]));
            }
        }
        assert!(isolated_ink(&pixels, 62, 34., 30.).is_none());
    }

    #[test]
    fn symbols_in_the_fold_margin_do_not_belong_to_the_code() {
        let mut page = screenshot(&[
            "int main() {",
            "",
            "    printf(\"ok\");",
            "    return 0;",
            "}",
        ]);
        page.texts.push(ReadText {
            text: "□□".into(),
            left: 38.,
            right: 38.,
            baseline: 46.,
            end_baseline: 80.,
            size: 17.,
            turn: TextTurn::Down,
            code: false,
        });
        let listing = read(&page, None).expect("the fold controls are outside the listing");
        assert!(listing.texts[1].text.is_empty());
        page.texts.last_mut().unwrap().text = "note".into();
        assert!(read(&page, None).is_none());
    }

    #[test]
    fn a_numbered_table_and_a_broken_counter_are_not_listings() {
        let table = screenshot(&["Four days", "Ten days", "One month", "Two months"]);
        assert!(read(&table, None).is_none());
        let mut broken = screenshot(&["int main(void) {", "    int x = 1;", "    return x;", "}"]);
        broken.texts[4].text = "73".into();
        assert!(read(&broken, None).is_none());
    }
}
