use super::*;

#[derive(Clone)]
struct LayoutBlock {
    index: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl LayoutBlock {
    fn x_center(&self) -> f64 {
        (self.x0 + self.x1) * 0.5
    }

    fn y_center(&self) -> f64 {
        (self.y0 + self.y1) * 0.5
    }
}

#[derive(Clone)]
pub(super) struct TwoColumnPlan {
    pub(super) ordered_indices: Vec<usize>,
    pub(super) has_columns: bool,
    pub(super) reordered: bool,
    pub(super) band_count: usize,
}

fn sort_by_reading_position(blocks: &mut [LayoutBlock]) {
    blocks.sort_by(|left, right| {
        left.y0
            .total_cmp(&right.y0)
            .then_with(|| left.x0.total_cmp(&right.x0))
            .then_with(|| left.index.cmp(&right.index))
    });
}

const NESTED_COLUMN_MIN_WIDTH: f64 = 0.6;
const COLUMN_MIN_PAGE_SHARE: f64 = 0.1;
const EVEN_COLUMNS_MIN_RATIO: f64 = 0.6;
const FULL_WIDTH_SHARE: f64 = 0.52;
const MIN_LEFT_EDGE_JUMP_SHARE: f64 = 0.16;
const MIN_CENTER_GAP_SHARE: f64 = 0.12;
const SIDE_TOLERANCE_SHARE: f64 = 0.03;
const MIN_SIDE_OVERLAP: f64 = 0.25;

pub(super) fn build_two_column_plan(
    blocks: &[(usize, f64, f64, f64, f64)],
) -> Option<TwoColumnPlan> {
    let layout_blocks: Vec<LayoutBlock> = blocks
        .iter()
        .copied()
        .map(|(index, x0, y0, x1, y1)| LayoutBlock {
            index,
            x0,
            y0,
            x1,
            y1,
        })
        .collect();
    plan_columns(layout_blocks, None)
}

fn plan_columns(
    layout_blocks: Vec<LayoutBlock>,
    page_column_width: Option<f64>,
) -> Option<TwoColumnPlan> {
    let min_side_blocks = if page_column_width.is_some() { 1 } else { 2 };
    let block_count = layout_blocks.len();
    if block_count < 2 * min_side_blocks {
        return None;
    }
    let current_order: Vec<usize> = layout_blocks.iter().map(|block| block.index).collect();
    let (page_x0, page_x1) = horizontal_extent(&layout_blocks);
    let page_width = page_x1 - page_x0;
    if page_width <= 1e-6 {
        return None;
    }
    let split_x = column_split(&layout_blocks, page_x0, page_x1)?;
    let (mut left, mut right, mut full_width) = sides_of(layout_blocks, split_x, page_width);
    if left.len() < min_side_blocks || right.len() < min_side_blocks {
        return None;
    }
    if page_column_width.is_some_and(|width| {
        [&left, &right]
            .iter()
            .any(|side| extent_width(side) < width * NESTED_COLUMN_MIN_WIDTH)
    }) {
        return None;
    }
    let column_width = page_column_width.unwrap_or_else(|| {
        typical_width(left.iter().chain(right.iter())).max(page_width * COLUMN_MIN_PAGE_SHARE)
    });
    sort_by_reading_position(&mut left);
    sort_by_reading_position(&mut right);
    sort_by_reading_position(&mut full_width);
    if !sides_run_together(&left, &right) {
        return None;
    }
    let (ordered, band_count) = order_bands(&left, &right, &full_width, column_width)?;
    if ordered.len() != block_count {
        return None;
    }
    Some(TwoColumnPlan {
        reordered: ordered != current_order,
        ordered_indices: ordered,
        has_columns: true,
        band_count,
    })
}

fn horizontal_extent(blocks: &[LayoutBlock]) -> (f64, f64) {
    blocks.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(left, right), block| (left.min(block.x0), right.max(block.x1)),
    )
}

fn column_split(blocks: &[LayoutBlock], page_x0: f64, page_x1: f64) -> Option<f64> {
    let page_width = page_x1 - page_x0;
    let mut x_centers: Vec<f64> = blocks
        .iter()
        .filter(|block| block.x1 - block.x0 < page_width * FULL_WIDTH_SHARE)
        .map(LayoutBlock::x_center)
        .collect();
    x_centers.sort_by(|a, b| a.total_cmp(b));
    let mut left_edges: Vec<f64> = blocks.iter().map(|block| block.x0).collect();
    left_edges.sort_by(|a, b| a.total_cmp(b));
    let largest_left_edge_gap = left_edges
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .fold(0.0, f64::max);
    if largest_left_edge_gap < page_width * MIN_LEFT_EDGE_JUMP_SHARE {
        return None;
    }
    let (left_center, right_center) =
        x_centers
            .windows(2)
            .map(|pair| (pair[0], pair[1]))
            .reduce(|widest, pair| {
                if pair.1 - pair.0 > widest.1 - widest.0 {
                    pair
                } else {
                    widest
                }
            })?;
    if right_center - left_center < page_width * MIN_CENTER_GAP_SHARE {
        return None;
    }
    Some(
        gutter_between(blocks, left_center, right_center)
            .filter(|&gutter| {
                let (left_width, right_width) = (gutter - page_x0, page_x1 - gutter);
                left_width.min(right_width) >= left_width.max(right_width) * EVEN_COLUMNS_MIN_RATIO
            })
            .unwrap_or((left_center + right_center) / 2.0),
    )
}

fn sides_of(
    blocks: Vec<LayoutBlock>,
    split_x: f64,
    page_width: f64,
) -> (Vec<LayoutBlock>, Vec<LayoutBlock>, Vec<LayoutBlock>) {
    let tolerance = page_width * SIDE_TOLERANCE_SHARE;
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut full_width = Vec::new();
    for block in blocks {
        let block_width = block.x1 - block.x0;
        let is_wide_full_width =
            block_width >= page_width * FULL_WIDTH_SHARE && block.x0 < split_x - tolerance;
        if is_wide_full_width {
            full_width.push(block);
        } else if block.x1 <= split_x + tolerance {
            left.push(block);
        } else if block.x0 >= split_x - tolerance {
            right.push(block);
        } else {
            full_width.push(block);
        }
    }
    (left, right, full_width)
}

fn sides_run_together(left: &[LayoutBlock], right: &[LayoutBlock]) -> bool {
    let (Some(left_first), Some(left_last), Some(right_first), Some(right_last)) =
        (left.first(), left.last(), right.first(), right.last())
    else {
        return false;
    };
    let overlap = left_last.y1.min(right_last.y1) - left_first.y0.max(right_first.y0);
    let min_span = (left_last.y1 - left_first.y0).min(right_last.y1 - right_first.y0);
    min_span > 1e-6 && overlap >= min_span * MIN_SIDE_OVERLAP
}

fn order_bands(
    left: &[LayoutBlock],
    right: &[LayoutBlock],
    full_width: &[LayoutBlock],
    column_width: f64,
) -> Option<(Vec<usize>, usize)> {
    let mut ordered = Vec::with_capacity(left.len() + right.len() + full_width.len());
    let (mut left_next, mut right_next) = (0, 0);
    let mut band_top = f64::NEG_INFINITY;
    let mut band_count = 0;
    for separator in full_width.iter().map(Some).chain(std::iter::once(None)) {
        let band_bottom = separator.map_or(f64::INFINITY, |separator| separator.y0);
        let left_band = take_band(left, &mut left_next, band_top, band_bottom)?;
        let right_band = take_band(right, &mut right_next, band_top, band_bottom)?;
        if !left_band.is_empty() || !right_band.is_empty() {
            band_count += 1;
            ordered.extend(order_column_band(left_band, right_band, column_width));
        }
        if let Some(separator) = separator {
            ordered.push(separator.index);
            band_top = separator.y1;
        }
    }
    Some((ordered, band_count))
}

fn take_band(
    side: &[LayoutBlock],
    next: &mut usize,
    top: f64,
    bottom: f64,
) -> Option<Vec<LayoutBlock>> {
    let mut band = Vec::new();
    while let Some(block) = side.get(*next) {
        let center = block.y_center();
        if center < top {
            return None;
        }
        if center >= bottom {
            break;
        }
        band.push(block.clone());
        *next += 1;
    }
    Some(band)
}

fn gutter_between(blocks: &[LayoutBlock], left_center: f64, right_center: f64) -> Option<f64> {
    let left_edge = blocks
        .iter()
        .filter(|block| block.x_center() <= left_center)
        .map(|block| block.x1)
        .fold(f64::NEG_INFINITY, f64::max);
    let right_edge = blocks
        .iter()
        .filter(|block| block.x_center() >= right_center)
        .map(|block| block.x0)
        .fold(f64::INFINITY, f64::min);
    (left_edge < right_edge).then_some((left_edge + right_edge) / 2.0)
}

fn order_column_band(
    left_band: Vec<LayoutBlock>,
    right_band: Vec<LayoutBlock>,
    column_width: f64,
) -> Vec<usize> {
    let mut order = order_column(left_band, column_width);
    order.extend(order_column(right_band, column_width));
    order
}

fn order_column(mut blocks: Vec<LayoutBlock>, column_width: f64) -> Vec<usize> {
    sort_by_reading_position(&mut blocks);
    let in_place = blocks.iter().map(|block| block.index).collect();
    plan_columns(blocks, Some(column_width)).map_or(in_place, |plan| plan.ordered_indices)
}

fn extent_width(blocks: &[LayoutBlock]) -> f64 {
    let (left, right) = blocks.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(left, right), block| (left.min(block.x0), right.max(block.x1)),
    );
    right - left
}

fn typical_width<'a>(blocks: impl Iterator<Item = &'a LayoutBlock>) -> f64 {
    let mut sized: Vec<(f64, f64)> = blocks
        .map(|block| (block.x1 - block.x0, block.y1 - block.y0))
        .collect();
    sized.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sized.iter().map(|&(_, height)| height).sum::<f64>() / 2.0;
    let mut reached = 0.0;
    sized
        .into_iter()
        .find_map(|(width, height)| {
            reached += height;
            (reached >= half).then_some(width)
        })
        .unwrap_or(0.0)
}

fn build_xycut_reading_order(blocks: &[(usize, f64, f64, f64, f64)]) -> Option<Vec<usize>> {
    if blocks.len() < 4 {
        return None;
    }

    let spans: Vec<LayoutSpan> = blocks
        .iter()
        .copied()
        .map(|(index, x0, y0, x1, y1)| {
            LayoutSpan::new(index, x0 as f32, y0 as f32, x1 as f32, y1 as f32)
        })
        .collect();
    let groups = XYCutStrategy::new().partition_region(spans.as_slice());
    if groups.is_empty() {
        return None;
    }

    let mut ordered = Vec::with_capacity(blocks.len());
    for group in groups {
        ordered.extend(group.into_iter().map(|span| span.sequence));
    }

    if ordered.len() != blocks.len() {
        return None;
    }

    let mut seen = vec![false; blocks.len()];
    for &index in &ordered {
        if index >= blocks.len() || seen[index] {
            return None;
        }
        seen[index] = true;
    }

    Some(ordered)
}

pub(super) fn layout_supports_xycut_reorder(blocks: &[(usize, f64, f64, f64, f64)]) -> bool {
    if blocks.len() < 6 {
        return false;
    }

    let mut layout_blocks: Vec<LayoutBlock> = blocks
        .iter()
        .copied()
        .map(|(index, x0, y0, x1, y1)| LayoutBlock {
            index,
            x0,
            y0,
            x1,
            y1,
        })
        .collect();
    sort_by_reading_position(&mut layout_blocks);

    let page_x0 = layout_blocks
        .iter()
        .map(|block| block.x0)
        .fold(f64::INFINITY, f64::min);
    let page_x1 = layout_blocks
        .iter()
        .map(|block| block.x1)
        .fold(f64::NEG_INFINITY, f64::max);
    let page_width = page_x1 - page_x0;
    if page_width <= 1e-6 {
        return false;
    }

    let row_fragment_limit = max_same_row_fragment_count(layout_blocks.as_slice());
    if row_fragment_limit > 3 {
        return false;
    }

    let mut column_centers: Vec<f64> = Vec::new();
    let merge_distance = (page_width * 0.08).max(24.0);
    for block in &layout_blocks {
        let center = block.x_center();
        if let Some(existing) = column_centers
            .iter_mut()
            .find(|existing| (center - **existing).abs() <= merge_distance)
        {
            *existing = (*existing + center) * 0.5;
        } else {
            column_centers.push(center);
        }
    }

    column_centers.len() >= 3
}

fn max_same_row_fragment_count(blocks: &[LayoutBlock]) -> usize {
    let mut max_count = 0usize;
    let mut index = 0usize;
    while index < blocks.len() {
        let row_center = blocks[index].y_center();
        let row_height = (blocks[index].y1 - blocks[index].y0).abs().max(8.0);
        let row_tolerance = (row_height * 0.75).max(6.0);
        let mut count = 1usize;
        let mut cursor = index + 1;
        while cursor < blocks.len()
            && (blocks[cursor].y_center() - row_center).abs() <= row_tolerance
        {
            count += 1;
            cursor += 1;
        }
        max_count = max_count.max(count);
        index = cursor;
    }
    max_count
}

const SIDE_BY_SIDE_OVERLAP: f64 = 0.5;
const COLUMN_MIN_LINES: usize = 3;

fn build_single_column_visual_order(
    records: &[StructuredBlockRecord],
    blocks: &[(usize, f64, f64, f64, f64)],
) -> Option<Vec<usize>> {
    if blocks.len() < 4 || records.len() != blocks.len() {
        return None;
    }
    if build_two_column_plan(blocks).is_some() {
        return None;
    }
    let mut layout_blocks: Vec<LayoutBlock> = blocks
        .iter()
        .copied()
        .map(|(index, x0, y0, x1, y1)| LayoutBlock {
            index,
            x0,
            y0,
            x1,
            y1,
        })
        .collect();
    let current_order: Vec<usize> = (0..blocks.len()).collect();

    let page_x0 = layout_blocks
        .iter()
        .map(|block| block.x0)
        .fold(f64::INFINITY, f64::min);
    let page_x1 = layout_blocks
        .iter()
        .map(|block| block.x1)
        .fold(f64::NEG_INFINITY, f64::max);
    let page_width = page_x1 - page_x0;
    if page_width <= 1e-6 {
        return None;
    }

    let indent_limit = (page_width * 0.28).clamp(56.0, 160.0);
    let mut far_from_left_edge_count = 0usize;
    for block in &layout_blocks {
        if block.x0 <= page_x0 + indent_limit {
            continue;
        }
        far_from_left_edge_count += 1;

        let row_height = (block.y1 - block.y0).abs().max(8.0);
        let row_tolerance = (row_height * 0.85).max(7.0);
        let has_left_row_anchor = layout_blocks.iter().any(|other| {
            other.index != block.index
                && other.x0 <= page_x0 + indent_limit
                && (other.y_center() - block.y_center()).abs() <= row_tolerance
        });
        let lines = |index: usize| {
            records
                .get(index)
                .map_or(0, |record| record.raw_lines.len())
        };
        let beside_a_column = layout_blocks.iter().any(|other| {
            let overlap = block.y1.min(other.y1) - block.y0.max(other.y0);
            let shorter = (block.y1 - block.y0).min(other.y1 - other.y0);
            other.index != block.index
                && other.x1 <= block.x0
                && overlap >= shorter * SIDE_BY_SIDE_OVERLAP
                && lines(other.index) >= COLUMN_MIN_LINES
                && lines(block.index) >= COLUMN_MIN_LINES
        });
        if !has_left_row_anchor || beside_a_column {
            return None;
        }
    }
    if far_from_left_edge_count > 2 {
        return None;
    }

    sort_by_reading_position(&mut layout_blocks);
    let ordered: Vec<usize> = layout_blocks.into_iter().map(|block| block.index).collect();
    (ordered != current_order).then_some(ordered)
}

pub(super) fn reorder_structured_page_for_reading(
    records: StructuredPageRecord,
) -> StructuredPageRecord {
    if records.len() < 4 {
        return records;
    }
    if records
        .iter()
        .any(|block| block.bbox.is_none() || block.text.trim().is_empty())
    {
        return records;
    }
    let layout: Vec<(usize, f64, f64, f64, f64)> = records
        .iter()
        .enumerate()
        .filter_map(|(index, block)| {
            block
                .bbox
                .map(|bbox| (index, bbox.0, bbox.1, bbox.2, bbox.3))
        })
        .collect();
    let ordered_indices = if let Some(visual_order) =
        build_single_column_visual_order(records.as_slice(), layout.as_slice())
    {
        Some(visual_order)
    } else if let Some(plan) = build_two_column_plan(&layout) {
        if plan.reordered {
            Some(plan.ordered_indices)
        } else {
            None
        }
    } else if !layout_supports_xycut_reorder(layout.as_slice()) {
        None
    } else {
        build_xycut_reading_order(layout.as_slice())
            .filter(|order| order.iter().enumerate().any(|(idx, &value)| idx != value))
    };
    let Some(mut ordered_indices) = ordered_indices else {
        return records;
    };

    if ordered_indices.len() != records.len() {
        return records;
    }
    if let Some(title) = single_line_block_above_the_rest(records.as_slice()) {
        ordered_indices.retain(|&index| index != title);
        ordered_indices.insert(0, title);
    }
    let mut seen = vec![false; records.len()];
    for &index in &ordered_indices {
        if index >= records.len() || seen[index] {
            return records;
        }
        seen[index] = true;
    }

    let mut slots: Vec<Option<StructuredBlockRecord>> = records.into_iter().map(Some).collect();
    let mut ordered = Vec::with_capacity(slots.len());
    for index in ordered_indices {
        ordered.extend(slots[index].take());
    }
    for (index, block) in ordered.iter_mut().enumerate() {
        block.index = index;
    }
    ordered
}

fn single_line_block_above_the_rest(records: &[StructuredBlockRecord]) -> Option<usize> {
    let top = |record: &StructuredBlockRecord| record.bbox.map_or(f64::INFINITY, |bbox| bbox.1);
    let (index, first) = records
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| top(a).total_cmp(&top(b)))?;
    let bottom = first.bbox?.3;
    let single_line = first.lines.len() <= 1 && first.raw_lines.len() <= 1;
    let above_the_rest = records
        .iter()
        .enumerate()
        .all(|(other, record)| other == index || top(record) >= bottom);
    (single_line && above_the_rest).then_some(index)
}

pub(super) fn reorder_structured_document_for_reading(
    pages: StructuredDocumentRecord,
) -> StructuredDocumentRecord {
    pages
        .into_par_iter()
        .map(reorder_structured_page_for_reading)
        .collect()
}

pub(super) fn extract_native_document_from_pdf_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: &oximd_core::Options,
) -> Result<NativeDocument, Error> {
    let limit = if options.preview_only { 3 } else { usize::MAX };
    let phase = std::time::Instant::now();
    let mut document = oximd_document::extract_native_document(input_pdf, pdf_password, limit)?;
    log_phase_timing("extract.native_pages", phase);
    let pages = std::mem::take(&mut document.pages)
        .into_iter()
        .map(reorder_structured_page_for_reading)
        .collect();
    document.pages = if options.remove_headers_footers {
        page_furniture::remove_repeated_page_furniture(pages)
    } else {
        pages
    };
    if options.remove_headers_footers && !is_fast_profile(options) {
        let phase = std::time::Instant::now();
        seen_edges::mark_edges_seen_on_pages(
            input_pdf,
            pdf_password,
            &mut document.pages,
            &document.page_signals,
        );
        log_phase_timing("extract.seen_edges", phase);
    }
    Ok(document)
}
