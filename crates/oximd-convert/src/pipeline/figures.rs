use oximd_core::{
    Bbox, FIGURE_TEXT_ROLE, PageSignals, StructuredBlockRecord, StructuredLineRecord,
    StructuredPageRecord, StructuredSpanRecord, bbox_union, has_caption_label,
};

fn caption_below(page: &StructuredPageRecord, b: Bbox) -> Option<Bbox> {
    let mid = (b.0 + b.2) / 2.;
    page.iter()
        .filter_map(|block| {
            let a = block.bbox?;
            (a.0 < mid
                && mid < a.2
                && (0.0..64.).contains(&(a.1 - b.3))
                && has_caption_label(&block.text)
                && block
                    .text
                    .trim_start()
                    .get(..3)?
                    .eq_ignore_ascii_case("fig"))
            .then_some(a)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn bounds(spans: &[StructuredSpanRecord]) -> Option<Bbox> {
    spans.iter().filter_map(|s| s.bbox).reduce(bbox_union)
}

fn labels(lines: &[StructuredLineRecord], size: f64) -> Option<StructuredLineRecord> {
    let mut groups: Vec<(Bbox, String)> = Vec::new();
    for line in lines {
        let mut start = 0;
        let spans = &line.spans;
        for i in 1..=spans.len() {
            if i < spans.len() && spans[i].bbox?.0 - spans[i - 1].bbox?.2 < size * 0.9 {
                continue;
            }
            let run = &spans[start..i];
            start = i;
            let b = bounds(run)?;
            let s = run.iter().map(|s| s.text.as_str()).collect::<String>();
            let text = s.trim();
            if text.is_empty() {
                continue;
            }
            if let Some((prev, value)) = groups.iter_mut().find(|(a, _)| {
                (a.0 + a.2 - b.0 - b.2).abs() < size
                    && (0.5 * size..1.6 * size).contains(&(b.3 - a.3))
            }) {
                *prev = bbox_union(*prev, b);
                value.push(' ');
                value.push_str(text);
            } else {
                groups.push((b, text.to_owned()));
            }
        }
    }
    groups.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
    if groups.len() < 3 || groups.windows(2).any(|pair| pair[0].0.2 > pair[1].0.0) {
        return None;
    }
    let mut line = StructuredLineRecord::default();
    let n = groups.len();
    for (idx, (b, mut text)) in groups.into_iter().enumerate() {
        if idx + 1 < n {
            text.push_str("; ");
        }
        line.text.push_str(&text);
        line.spans.push(StructuredSpanRecord {
            text,
            size,
            bbox: Some(b),
            ..Default::default()
        });
    }
    Some(line)
}

fn diagram(
    page: &StructuredPageRecord,
    idx: usize,
    signal: &PageSignals,
) -> Option<(Bbox, StructuredLineRecord)> {
    let block = &page[idx];
    let b = block.bbox?;
    let cap = caption_below(page, b)?;
    let height = b.3 - b.1;
    if cap.1 - b.3 > height * 0.4
        || block.lines.is_empty()
        || block
            .lines
            .iter()
            .any(|line| bounds(&line.spans).is_none_or(|t| t.1 < b.1 + height * 0.65))
    {
        return None;
    }
    let mut images = signal.images.iter().map(|im| im.bbox).filter(|a| {
        a.0 >= b.0 && a.2 <= b.2 && a.1 >= b.1 && a.3 <= b.3 && a.3 - a.1 >= height * 0.4
    });
    let first = images.next()?;
    if !images.any(|a| a.2 < first.0 || a.0 > first.2) {
        return None;
    }
    let size = block.lines.first()?.spans.first()?.size;
    let row = labels(&block.lines, size)?;
    let region = (
        b.0 - 2.,
        b.1 - 2.,
        b.2 + 2.,
        (cap.1 - 2.).min(b.3 + size * 1.5),
    );
    Some((region, row))
}

#[test]
fn second_line_belongs_to_the_label_above_it() {
    let glyph = |x: f64, y: f64, text: &str| StructuredSpanRecord {
        bbox: Some((x, y, x + 12., y + 8.)),
        text: text.into(),
        size: 8.,
        ..Default::default()
    };
    let mut rows = [
        StructuredLineRecord {
            spans: vec![
                glyph(10., 0., "A"),
                glyph(35., 0., "B"),
                glyph(60., 0., "C"),
            ],
            ..Default::default()
        },
        StructuredLineRecord {
            spans: vec![glyph(35., 9., "2.1")],
            ..Default::default()
        },
    ];
    assert_eq!(labels(&rows, 8.).unwrap().text, "A; B 2.1; C");
    rows[1].spans[0] = glyph(41., 9., "2.1");
    assert!(labels(&rows, 8.).is_none());
}

fn chart(page: &mut StructuredPageRecord, b: Bbox) -> Option<Bbox> {
    let cap = caption_below(page, b)?;
    let w = b.2 - b.0;
    let h = b.3 - b.1;
    let mut ticks = 0;
    let mut area = b;
    let mut axis = None;
    for (i, block) in page.iter().enumerate() {
        let Some(a) = block.bbox else { continue };
        if a.0 < b.0 - w * 0.18
            || a.2 > b.2 + w * 0.12
            || a.1 < b.1 - h * 0.45
            || a.3 >= cap.1
            || block.table_grid.is_some()
        {
            continue;
        }
        for (j, line) in block.lines.iter().enumerate() {
            let Some(t) = bounds(&line.spans) else {
                continue;
            };
            if t.2 < b.0 && t.3 > b.1 && t.1 < b.3 && line.text.trim().parse::<f64>().is_ok() {
                ticks += 1;
            }
            if (b.3..b.3 + h * 0.24).contains(&t.3)
                && t.2 - t.0 > w * 0.6
                && line.text.contains(char::is_alphabetic)
            {
                axis.get_or_insert((i, j));
            }
        }
        area = bbox_union(area, a);
    }
    if ticks < 3 {
        return None;
    }
    let (i, j) = axis?;
    let block = &mut page[i];
    let size = block.lines[j].spans.first()?.size;
    if block.raw_lines.len() == block.lines.len() && block.line_sizes.len() == block.lines.len() {
        if let Some(row) = labels(&block.lines[j..], size) {
            block.raw_lines.truncate(j);
            block.raw_lines.push(row.text.clone());
            block.line_sizes.truncate(j);
            block.line_sizes.push(size);
            block.lines.truncate(j);
            block.lines.push(row);
            block.text = block.raw_lines.join("\n");
            block.semantic_role = Some(FIGURE_TEXT_ROLE.into());
        }
    }
    Some((area.0 - 3., area.1 - 3., area.2 + 3., area.3 + 3.))
}

pub(super) fn identify(page: &mut StructuredPageRecord, signal: &mut PageSignals) {
    for &region in &signal.vector_forms {
        let overlaps =
            |b: Bbox| b.0 < region.2 && b.2 > region.0 && b.1 < region.3 && b.3 > region.1;
        if region.2 - region.0 < 36.
            || region.3 - region.1 < 24.
            || !signal
                .sheet
                .is_some_and(|sheet| oximd_core::bbox_contains(sheet, region))
            || signal.images.iter().any(|image| overlaps(image.bbox))
            || signal.composite_figures.iter().copied().any(overlaps)
            || page
                .iter()
                .any(|block| block.table_grid.is_some() && block.bbox.is_some_and(overlaps))
        {
            continue;
        }
        if caption_below(page, region).is_some() {
            signal.composite_figures.push(region);
        }
    }
    if signal.images.is_empty() || signal.images.len() > 40 {
        return;
    }
    for i in 0..page.len() {
        if page[i].table_grid.is_none() {
            continue;
        }
        if let Some((region, row)) = diagram(page, i, signal) {
            signal.composite_figures.push(region);
            page[i] = StructuredBlockRecord {
                index: page[i].index,
                bbox: page[i].bbox,
                text: row.text.clone(),
                raw_lines: vec![row.text.clone()],
                line_sizes: vec![row.spans[0].size],
                lines: vec![row],
                semantic_role: Some(FIGURE_TEXT_ROLE.into()),
                ..Default::default()
            };
        }
    }
    for im in &signal.images {
        let b = im.bbox;
        if (b.2 - b.0) * (b.3 - b.1) < 7200.
            || signal
                .composite_figures
                .iter()
                .any(|&a| oximd_core::bbox_contains(a, b))
        {
            continue;
        }
        if let Some(region) = chart(page, b) {
            signal.composite_figures.push(region);
        }
    }
}

#[test]
fn caption_selects_a_vector_figure_without_raster_images() {
    let mut page = vec![StructuredBlockRecord {
        bbox: Some((50., 220., 240., 232.)),
        text: "Fig. 2. Measurements".into(),
        ..Default::default()
    }];
    let plot = (60., 60., 230., 210.);
    let mut signal = PageSignals {
        sheet: Some((0., 0., 612., 792.)),
        vector_forms: vec![plot, plot, (340., 60., 540., 210.)],
        ..Default::default()
    };
    identify(&mut page, &mut signal);
    assert_eq!(signal.composite_figures, [plot]);
    page[0].text = "Table 2. Measurements".into();
    signal.composite_figures.clear();
    identify(&mut page, &mut signal);
    assert!(signal.composite_figures.is_empty());
}
