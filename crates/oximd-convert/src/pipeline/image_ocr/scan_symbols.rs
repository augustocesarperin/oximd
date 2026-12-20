use image::{GrayImage, imageops};
use oximd_core::{
    Bbox, StructuredBlockRecord as Block, StructuredLineRecord as Line, StructuredPageRecord,
    StructuredSpanRecord as Span, bbox_union, number_blocks,
};
use oximd_document::PageImage;

struct Mark {
    bounds: Bbox,
    mask: GrayImage,
}

fn mark(image: &PageImage, sheet: Bbox, area: Bbox) -> Option<Mark> {
    let tile = image.crop(sheet, area)?;
    let mut mask = imageops::grayscale(&tile);
    let (mut left, mut top) = mask.dimensions();
    let (mut right, mut bottom) = (0, 0);
    for (x, y, p) in mask.enumerate_pixels_mut() {
        if p[0] < 205 {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
            p[0] = 255;
        } else {
            p[0] = 0;
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    let scale = image.points_per_pixel;
    let x = |v: u32| area.0 + f64::from(v) * scale;
    let y = |v: u32| area.1 + f64::from(v) * scale;
    Some(Mark {
        bounds: (x(left), y(top), x(right), y(bottom)),
        mask: imageops::crop_imm(&mask, left, top, right - left, bottom - top).to_image(),
    })
}

fn mirrors(a: &GrayImage, b: &GrayImage) -> bool {
    let (w, h) = a.dimensions();
    if w < 4 || h < 12 || w > h || w.abs_diff(b.width()) > w / 4 || h.abs_diff(b.height()) > h / 6 {
        return false;
    }
    let b = imageops::resize(b, w, h, imageops::FilterType::Triangle);
    let (mut mass, mut same, mut reflected) = (0u64, 0u64, 0u64);
    for (x, y, q) in b.enumerate_pixels() {
        let p = a.get_pixel(x, y)[0];
        mass += u64::from(p) + u64::from(q[0]);
        same += u64::from(p.abs_diff(q[0]));
        reflected += u64::from(a.get_pixel(w - 1 - x, y)[0].abs_diff(q[0]));
    }
    reflected * 4 < mass && reflected * 2 < same
}

fn ellipsis(image: &PageImage, sheet: Bbox, area: Bbox, em: f64) -> Option<Bbox> {
    let ink = mark(image, sheet, area)?;
    let b = ink.bounds;
    if !(0.38..=1.4).contains(&((b.2 - b.0) / em)) || b.3 - b.1 > em * 0.22 {
        return None;
    }
    let mut dots = Vec::new();
    let mut prev = false;
    for x in 0..ink.mask.width() {
        let filled = (0..ink.mask.height()).any(|y| ink.mask.get_pixel(x, y)[0] > 0);
        if filled && !prev {
            dots.push(x);
        }
        prev = filled;
    }
    let [a, c, d] = dots.as_slice() else {
        return None;
    };
    ((c - a).abs_diff(d - c) <= 2).then_some(b)
}

fn append(block: &mut Block, line: Line) {
    let area = line.spans.iter().filter_map(|s| s.bbox).reduce(bbox_union);
    if let Some(b) = area {
        block.bbox = Some(block.bbox.map_or(b, |a| bbox_union(a, b)));
    }
    block
        .line_sizes
        .push(line.spans.first().map_or(0., |s| s.size));
    block.raw_lines.push(line.text.clone());
    block.lines.push(line);
}

fn symbol(text: &str, bbox: Bbox, em: f64) -> Line {
    Line {
        text: text.into(),
        spans: vec![Span {
            text: text.into(),
            size: em,
            is_monospace: true,
            bbox: Some(bbox),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn comment(block: &Block) -> bool {
    block.lines.len() == 1
        && block.table_grid.is_none()
        && (block.text.trim_start().starts_with("//")
            || block.text.trim_start().starts_with("／／"))
}

fn opening(block: &Block) -> Option<Bbox> {
    let lines = block.lines.as_slice();
    if block.table_grid.is_some()
        || lines.len() < 2
        || !lines[lines.len() - 2].text.trim_end().ends_with(')')
    {
        return None;
    }
    let last = lines.last()?;
    if last.text.trim() != "{" {
        return None;
    }
    last.spans.first()?.bbox
}

fn check_comment(image: &PageImage, sheet: Bbox, note: &Block, em: f64) -> Option<String> {
    let han = |c: char| matches!(c, '㐀'..='䶿'|'一'..='鿿');
    let original = note.lines[0].text.trim_start().strip_prefix("／／")?;
    if original.chars().filter(|&c| han(c)).count() < 4 {
        return None;
    }
    let (x, y, r, b) = note.bbox?;
    let read = |pad: f64| {
        let tile = image.crop(
            sheet,
            (x + 1.2 * em, y - pad * em, r + pad * em, b + pad * em),
        )?;
        let (value, confidence) = crate::extraction::ocr::read_code_symbol(&tile)?;
        (confidence >= 0.99).then_some(value)
    };
    let first = read(0.2)?;
    if read(0.3)? != first {
        return None;
    }
    let mut letters = first.chars().filter(|c| !c.is_whitespace());
    let mut changed = false;
    let mut result = String::from("//");
    for ch in original.chars() {
        let next = if ch.is_whitespace() {
            ch
        } else {
            letters.next()?
        };
        if next != ch {
            if changed || !han(ch) || !han(next) {
                return None;
            }
            changed = true;
        }
        result.push(next);
    }
    (changed && letters.next().is_none()).then_some(result)
}

// A scanned page can omit punctuation from its hidden text layer. Require a
// visible mirror of the printed opening brace, never infer it from nesting.
fn recover(
    block: &mut Block,
    note: &Block,
    limit: f64,
    sheet: Bbox,
    image: &PageImage,
) -> Option<()> {
    let (x, y, r, b) = opening(block)?;
    let em = b - y;
    let (nx, ny, _, bottom) = note.bbox?;
    let edge = block.bbox?.2;
    if nx <= x
        || ny < b - em * 0.25
        || ny > b + em
        || limit < bottom + em
        || !(4.0..=36.).contains(&em)
    {
        return None;
    }
    let first = mark(
        image,
        sheet,
        (x - em * 0.3, y - em * 0.12, r + em * 0.3, b + em * 0.22),
    )?;
    let last = mark(
        image,
        sheet,
        (
            x - em * 0.5,
            bottom + em * 0.32,
            edge,
            (limit - em * 0.12).min(bottom + 2.5 * em),
        ),
    )?;
    if (last.bounds.0 - first.bounds.0).abs() > em * 0.25 || !mirrors(&first.mask, &last.mask) {
        return None;
    }
    let mut body = note.lines[0].clone();
    if let Some(verified) = check_comment(image, sheet, note, em) {
        if body
            .spans
            .iter()
            .flat_map(|span| span.text.chars())
            .eq(body.text.chars())
            && verified.chars().count() == body.text.chars().count()
        {
            let mut letters = verified.chars();
            for span in &mut body.spans {
                span.text = letters.by_ref().take(span.text.chars().count()).collect();
            }
            body.text = verified;
        } else {
            body = symbol(&verified, note.bbox?, body.spans.first()?.size);
        }
    } else if let Some(rest) = body.text.trim_start().strip_prefix("／／") {
        body.text = format!("//{rest}");
        if let Some(span) = body.spans.first_mut() {
            span.text = span.text.replacen("／／", "//", 1);
        }
    }
    if let Some(dots) = ellipsis(
        image,
        sheet,
        (x - em * 0.3, b + em * 0.3, nx - em * 0.25, bottom),
        em,
    ) {
        let prefix = symbol("... ", dots, em);
        body.text.insert_str(0, &prefix.text);
        body.spans.splice(0..0, prefix.spans);
    }
    append(block, body);
    append(block, symbol("}", last.bounds, em));
    block.text = block.raw_lines.join("\n");
    block.semantic_role = Some("code".into());
    Some(())
}

pub(super) fn repair<'a>(
    page: &mut StructuredPageRecord,
    sheet: Bbox,
    image: impl Fn() -> Option<&'a PageImage>,
) -> bool {
    let mut changed = false;
    for i in (0..page.len().saturating_sub(1)).rev() {
        if opening(&page[i]).is_none() || !page.get(i + 1).is_some_and(comment) {
            continue;
        }
        let Some(img) = image() else { break };
        let limit = page
            .get(i + 2)
            .and_then(|b| b.bbox)
            .map_or(sheet.3, |b| b.1);
        let (head, tail) = page.split_at_mut(i + 1);
        if recover(&mut head[i], &tail[0], limit, sheet, img).is_none() {
            continue;
        }
        page.remove(i + 1);
        changed = true;
        if i == 0 || !page[i - 1].text.trim_end().ends_with(';') || page[i - 1].table_grid.is_some()
        {
            continue;
        }
        let Some((left, _, right, baseline)) = page[i - 1].bbox else {
            continue;
        };
        let Some((x, y, r, _)) = page[i].bbox else {
            continue;
        };
        let em = page[i].lines[0].spans.first().map_or(0., |s| s.size);
        if (left - x).abs() > em * 0.5 || !(1.3..=4.0).contains(&((y - baseline) / em)) {
            continue;
        }
        let Some(dots) = ellipsis(
            img,
            sheet,
            (
                left - em * 0.3,
                baseline + em * 0.35,
                r.max(right),
                y - em * 0.25,
            ),
            em,
        ) else {
            continue;
        };
        let next = page.remove(i);
        let prior = &mut page[i - 1];
        append(prior, symbol("...", dots, em));
        for line in next.lines {
            append(prior, line);
        }
        prior.text = prior.raw_lines.join("\n");
        prior.semantic_role = Some("code".into());
    }
    if changed {
        number_blocks(page);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_must_match_the_actual_glyph() {
        let mut opening = GrayImage::new(10, 32);
        for y in 0..32 {
            let x = match y {
                0..=3 | 28..=31 => 7,
                14..=17 => 0,
                _ => 4,
            };
            for d in 0..3 {
                opening.put_pixel(x + d, y, image::Luma([255]));
            }
        }
        assert!(mirrors(&opening, &imageops::flip_horizontal(&opening)));
        assert!(!mirrors(&opening, &opening));
        assert!(!mirrors(&opening, &GrayImage::new(10, 32)));
    }
}
