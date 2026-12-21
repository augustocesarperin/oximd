use oximd_core::{
    Bbox, FIGURE_TEXT_ROLE, PageSignals, StructuredBlockRecord, StructuredLineRecord,
    StructuredPageRecord, StructuredSpanRecord, bbox_union, has_caption_label,
};

fn caption_below(page: &StructuredPageRecord, b: Bbox) -> Option<Bbox> {
    caption_within(page, b, 64.)
}

fn caption_within(page: &StructuredPageRecord, b: Bbox, gap: f64) -> Option<Bbox> {
    let mid = (b.0 + b.2) / 2.;
    page.iter()
        .filter_map(|block| {
            let a = block.bbox?;
            (a.0 < mid
                && mid < a.2
                && (0.0..gap).contains(&(a.1 - b.3))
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
    if block.raw_lines.len() == block.lines.len()
        && block.line_sizes.len() == block.lines.len()
        && let Some(row) = labels(&block.lines[j..], size)
    {
        block.raw_lines.truncate(j);
        block.raw_lines.push(row.text.clone());
        block.line_sizes.truncate(j);
        block.line_sizes.push(size);
        block.lines.truncate(j);
        block.lines.push(row);
        block.text = block.raw_lines.join("\n");
        block.semantic_role = Some(FIGURE_TEXT_ROLE.into());
    }
    Some((area.0 - 3., area.1 - 3., area.2 + 3., area.3 + 3.))
}

fn panels(page: &mut StructuredPageRecord, signal: &mut PageSignals) {
    let Some(sheet) = signal.sheet else { return };
    let mut groups = Vec::<(Bbox, Bbox, usize)>::new();
    for block in page.iter() {
        if block.semantic_role.as_deref() != Some(oximd_core::DIAGRAM_LABELS_ROLE) {
            continue;
        }
        let Some(b) = block.bbox else { continue };
        let Some(caption) = caption_below(page, b) else {
            continue;
        };
        if let Some((_, area, count)) = groups.iter_mut().find(|(cap, _, _)| *cap == caption) {
            *count += 1;
            *area = bbox_union(*area, b);
        } else {
            groups.push((caption, b, 1));
        }
    }
    for (cap, mut b, count) in groups {
        let overlaps = |a: Bbox| a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1;
        if signal.images.iter().any(|im| overlaps(im.bbox))
            || page.iter().any(|block| {
                block.bbox.is_some_and(overlaps)
                    && block.semantic_role.as_deref() != Some(oximd_core::DIAGRAM_LABELS_ROLE)
            })
        {
            continue;
        }
        if count > 1
            && let Some(labels) = page.iter_mut().find(|block| {
                block
                    .bbox
                    .is_some_and(|a| a.1 >= b.3 && a.3 < cap.1 && a.0 >= cap.0 && a.2 <= cap.2)
                    && block.table_grid.is_none()
                    && block.lines.len() == 1
                    && block.text.trim_start().starts_with("(a)")
                    && block
                        .text
                        .split_whitespace()
                        .filter(|s| matches!(s.as_bytes(), [b'(', b'a'..=b'z', b')']))
                        .count()
                        == count
            })
        {
            b = bbox_union(b, labels.bbox.unwrap());
            labels.semantic_role = Some(oximd_core::DIAGRAM_LABELS_ROLE.into());
        }
        let crop = (
            (b.0 - 4.).max(sheet.0),
            (b.1 - 4.).max(sheet.1),
            (b.2 + 4.).min(sheet.2),
            (b.3 + 4.).min(cap.1),
        );
        if oximd_core::bbox_contains(crop, b) {
            signal.composite_figures.push(crop);
        }
    }
}

pub(super) fn settle_labels(
    pages: &mut [StructuredPageRecord],
    signals: &[PageSignals],
    exports: &[Vec<oximd_document::ExportedImage>],
) {
    for (i, page) in pages.iter_mut().enumerate() {
        if !page
            .iter()
            .any(|b| b.semantic_role.as_deref() == Some(oximd_core::DIAGRAM_LABELS_ROLE))
        {
            continue;
        }
        let mut index = 0;
        page.retain_mut(|block| {
            if block.semantic_role.as_deref() == Some(oximd_core::DIAGRAM_LABELS_ROLE) {
                if let (Some(b), Some(images)) = (block.bbox, exports.get(i))
                    && images.iter().any(|im| {
                        oximd_core::bbox_contains(im.bbox, b)
                            && signals
                                .get(i)
                                .is_some_and(|s| s.composite_figures.contains(&im.bbox))
                    })
                {
                    return false;
                }
                block.semantic_role = Some(FIGURE_TEXT_ROLE.to_owned());
            }
            block.index = index;
            index += 1;
            true
        });
    }
}

fn image_grid(page: &StructuredPageRecord, signal: &PageSignals) -> Option<Bbox> {
    let sheet = signal.sheet?;
    if signal.images.len() < 4 || !signal.composite_figures.is_empty() {
        return None;
    }
    let boxes = || signal.images.iter().map(|image| image.bbox);
    let area = boxes().reduce(bbox_union)?;
    if !oximd_core::bbox_contains(sheet, area) {
        return None;
    }
    let caption = caption_below(page, area);
    let mut crop = if let Some(cap) = caption {
        let gap = cap.1 - area.3;
        if area.0 < cap.0 - gap || area.2 > cap.2 + gap {
            return None;
        }
        (
            area.0.min(cap.0).max(sheet.0),
            (area.1 - gap).max(sheet.1),
            area.2.max(cap.2).min(sheet.2),
            area.3.max(cap.1 - 2.),
        )
    } else {
        if signal.images.len() <= oximd_document::MAX_IMAGES_PER_PAGE
            || boxes().any(|b| b.2 - b.0 < 24. || b.3 - b.1 < 24.)
        {
            return None;
        }
        area
    };
    let left = boxes().map(|b| b.0).fold(f64::NEG_INFINITY, f64::max);
    let top = boxes().map(|b| b.1).fold(f64::NEG_INFINITY, f64::max);
    if !boxes().any(|b| b.2 <= left && b.3 <= top) {
        return None;
    }
    for block in page {
        let Some(b) = block.bbox else { continue };
        if b.0 >= crop.2 || b.2 <= crop.0 || b.1 >= crop.3 || b.3 <= crop.1 {
            continue;
        }
        let line_height = (b.3 - b.1) / block.lines.len().max(1) as f64;
        if area.1 - b.3 > line_height * 0.5 {
            crop.1 = crop.1.max((area.1 + b.3) * 0.5);
            continue;
        }
        if caption.is_none()
            || !oximd_core::bbox_contains(crop, b)
            || block.table_grid.is_some()
            || has_caption_label(&block.text)
            || block.lines.len() > 2
            || block
                .lines
                .iter()
                .flat_map(|line| &line.spans)
                .filter_map(|span| span.bbox)
                .any(|s| s.2 - s.0 > (crop.2 - crop.0) / 2.)
        {
            return None;
        }
    }
    Some(crop)
}

fn diagram_area(
    page: &StructuredPageRecord,
    nodes: Bbox,
    caption: Bbox,
    frames: &[Bbox],
) -> Option<Bbox> {
    let mut area = nodes;
    let mut labels = false;
    for block in page {
        let Some(b) = block.bbox else { continue };
        if b.2 <= nodes.0 || b.0 >= nodes.2 || b.3 <= nodes.1 || b.1 >= nodes.3 {
            continue;
        }
        if b.1 < nodes.1
            || b.3 > nodes.3
            || block.table_grid.is_some()
            || has_caption_label(&block.text)
        {
            return None;
        }
        area = bbox_union(area, b);
        labels = true;
    }
    if !labels {
        return None;
    }
    let labeled = area;
    for &(l, t, r, b) in frames {
        if l < labeled.2 && r > labeled.0 && t < labeled.3 && b > labeled.1 && b < caption.1 {
            area = bbox_union(area, (l, t - 1., r, b));
        }
    }
    for block in page {
        let Some(b) = block.bbox else { continue };
        if b.1 < area.3 || b.1 >= caption.1 || b.0 >= area.2 || b.2 <= area.0 {
            continue;
        }
        let line_height = (b.3 - b.1) / block.lines.len().max(1) as f64;
        let explains_the_nodes =
            !block.raw_lines.is_empty() && block.raw_lines.iter().all(|s| s.contains('='));
        if b.1 - area.3 > line_height || block.table_grid.is_some() || !explains_the_nodes {
            return None;
        }
        area = bbox_union(area, b);
    }
    let room_for_descenders = ((caption.1 - area.3) * 0.5).min(6.);
    Some((
        area.0 - 2.,
        area.1,
        area.2 + 2.,
        area.3 + room_for_descenders,
    ))
}

pub(super) fn identify(page: &mut StructuredPageRecord, signal: &mut PageSignals) {
    panels(page, signal);
    let mut graphs: Vec<(Bbox, Bbox)> = Vec::new();
    for &nodes in &signal.node_diagrams {
        let Some(cap) = caption_within(page, nodes, 64f64.max((nodes.3 - nodes.1) * 2.)) else {
            continue;
        };
        if let Some((_, area)) = graphs.iter_mut().find(|(c, _)| *c == cap) {
            *area = bbox_union(*area, nodes);
        } else {
            graphs.push((cap, nodes));
        }
    }
    let regions: Vec<_> = graphs
        .into_iter()
        .filter_map(|(cap, b)| diagram_area(page, b, cap, &signal.node_frames))
        .collect();
    for &region in signal.vector_forms.iter().chain(&regions) {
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
        if let Some(cap) = caption_below(page, region) {
            signal.composite_figures.push(region);
            let Some(graph) = regions
                .iter()
                .copied()
                .find(|&b| overlaps(b) && caption_below(page, b) == Some(cap))
            else {
                continue;
            };
            for block in page.iter_mut().filter(|b| b.semantic_role.is_none()) {
                if block.bbox == Some(cap) && has_caption_label(&block.text) {
                    block.semantic_role = Some("caption".into());
                } else if block.bbox.is_some_and(|b| {
                    oximd_core::bbox_contains(region, b) || oximd_core::bbox_contains(graph, b)
                }) {
                    block.semantic_role = Some(FIGURE_TEXT_ROLE.into());
                }
            }
        }
    }
    if let Some(grid) = image_grid(page, signal) {
        signal.composite_figures.push(grid);
        return;
    }
    if signal.images.is_empty() || signal.images.len() > oximd_document::MAX_IMAGES_PER_PAGE {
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn captioned_panels_stay_together_without_absorbing_prose() {
        let mut signal = PageSignals {
            sheet: Some((0., 0., 500., 600.)),
            ..Default::default()
        };
        for (x, y) in [(40., 40.), (140., 40.), (40., 100.), (140., 100.)] {
            signal.images.push(oximd_core::PlacedImage {
                bbox: (x, y, x + 80., y + 50.),
                object: (1, 0),
                upright: true,
            });
        }
        let mut page = vec![StructuredBlockRecord {
            text: "Figure 2: Overview".into(),
            bbox: Some((30., 160., 250., 170.)),
            ..Default::default()
        }];
        assert_eq!(image_grid(&page, &signal), Some((30., 30., 250., 158.)));
        page.push(StructuredBlockRecord {
            text: "Authors".into(),
            bbox: Some((40., 26., 120., 34.)),
            ..Default::default()
        });
        page.push(StructuredBlockRecord {
            text: "(right-split wave 4)".into(),
            bbox: Some((40., 91., 120., 99.)),
            ..Default::default()
        });
        identify(&mut page, &mut signal);
        assert_eq!(signal.composite_figures, [(30., 37., 250., 158.)]);
        assert!(page.iter().all(|block| block.semantic_role.is_none()));
        signal.composite_figures.clear();
        page.push(StructuredBlockRecord {
            text: "A paragraph across the page".into(),
            bbox: Some((30., 92., 470., 99.)),
            ..Default::default()
        });
        assert!(image_grid(&page, &signal).is_none());
        assert!(image_grid(&vec![], &signal).is_none());
    }

    #[test]
    fn dense_gallery_is_not_discarded_or_confused_with_tiny_glyphs() {
        let mut signal = PageSignals {
            sheet: Some((0., 0., 500., 600.)),
            ..Default::default()
        };
        for i in 0..=oximd_document::MAX_IMAGES_PER_PAGE {
            let x = 40. * (i % 8) as f64;
            let y = 40. * (i / 8) as f64;
            signal.images.push(oximd_core::PlacedImage {
                bbox: (x, y, x + 35., y + 35.),
                object: (i as u32 + 1, 0),
                upright: true,
            });
        }
        let page = Vec::new();
        assert!(image_grid(&page, &signal).is_some());
        for image in &mut signal.images {
            image.bbox.2 = image.bbox.0 + 5.;
        }
        assert!(image_grid(&page, &signal).is_none());
    }

    #[test]
    fn caption_selects_a_vector_figure_without_raster_images() {
        let mut page = vec![StructuredBlockRecord {
            bbox: Some((50., 220., 240., 232.)),
            text: "Fig. 2. Measurements".into(),
            ..Default::default()
        }];
        page.push(StructuredBlockRecord {
            bbox: Some((80., 100., 210., 116.)),
            text: "Activity".into(),
            ..Default::default()
        });
        let plot = (60., 60., 230., 210.);
        let mut signal = PageSignals {
            sheet: Some((0., 0., 612., 792.)),
            vector_forms: vec![plot, plot, (340., 60., 540., 210.)],
            ..Default::default()
        };
        identify(&mut page, &mut signal);
        assert_eq!(signal.composite_figures, [plot]);
        assert!(page[1].semantic_role.is_none());
        page[0].text = "Table 2. Measurements".into();
        signal.composite_figures.clear();
        identify(&mut page, &mut signal);
        assert!(signal.composite_figures.is_empty());
    }

    #[test]
    fn keep_labels_until_the_diagram_has_been_exported() {
        let mut page = vec![
            StructuredBlockRecord {
                text: "A · B · C · D".into(),
                semantic_role: Some(oximd_core::DIAGRAM_LABELS_ROLE.into()),
                bbox: Some((40., 40., 180., 150.)),
                ..Default::default()
            },
            StructuredBlockRecord {
                text: "Figure 1: Map".into(),
                bbox: Some((30., 160., 250., 170.)),
                ..Default::default()
            },
        ];
        let mut signal = PageSignals {
            sheet: Some((0., 0., 500., 600.)),
            ..Default::default()
        };
        identify(&mut page, &mut signal);
        let bbox = signal.composite_figures[0];
        let mut pages = vec![page.clone()];
        settle_labels(&mut pages, std::slice::from_ref(&signal), &[]);
        assert_eq!(pages[0][0].text, "A · B · C · D");
        let mut pages = vec![page];
        settle_labels(
            &mut pages,
            &[signal],
            &[vec![oximd_document::ExportedImage {
                bbox,
                path: "map.png".into(),
            }]],
        );
        assert_eq!(pages[0].len(), 1);
        assert_eq!(pages[0][0].text, "Figure 1: Map");
    }

    #[test]
    fn panels_with_a_common_caption_include_their_equations_only() {
        let blocks = |top: f64, text: &str| StructuredBlockRecord {
            text: text.into(),
            raw_lines: vec![text.into()],
            bbox: Some((40., top, 280., top + 12.)),
            ..Default::default()
        };
        let mut page = vec![
            blocks(32., "first second"),
            blocks(69., "third fourth"),
            blocks(102., "P(A) = 0.5"),
            blocks(124., "Figure 1: Network"),
            blocks(151., "Next paragraph"),
        ];
        let mut signal = PageSignals {
            sheet: Some((0., 0., 400., 700.)),
            node_diagrams: vec![(30., 24., 100., 58.), (140., 65., 290., 95.)],
            node_frames: vec![(272., 60., 300., 86.), (30., 18., 101., 60.)],
            ..Default::default()
        };
        identify(&mut page, &mut signal);
        assert_eq!(signal.composite_figures, [(28., 17., 302., 119.)]);
        assert!(
            page[..3]
                .iter()
                .all(|b| b.semantic_role.as_deref() == Some(FIGURE_TEXT_ROLE))
        );
        assert!(page[4].semantic_role.is_none());
    }

    #[test]
    fn an_existing_form_keeps_titles_outside_the_network() {
        let title = (100., 85., 210., 94.);
        let nodes = (75., 100., 245., 172.);
        let frame = (70., 82., 250., 175.);
        let mut page: Vec<_> = [
            (title, "Time"),
            ((68., 104., 222., 116.), "hour minute"),
            ((50., 184., 260., 196.), "Figure 1: State"),
        ]
        .into_iter()
        .map(|(bbox, text)| StructuredBlockRecord {
            bbox: Some(bbox),
            text: text.into(),
            ..Default::default()
        })
        .collect();
        let mut signal = PageSignals {
            sheet: Some((0., 0., 300., 400.)),
            vector_forms: vec![frame],
            node_diagrams: vec![nodes],
            ..Default::default()
        };
        identify(&mut page, &mut signal);
        assert_eq!(signal.composite_figures, [frame]);
        assert_eq!(page[0].semantic_role.as_deref(), Some(FIGURE_TEXT_ROLE));
        assert_eq!(page[1].semantic_role.as_deref(), Some(FIGURE_TEXT_ROLE));
    }
}
