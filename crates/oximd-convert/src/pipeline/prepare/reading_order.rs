use oximd_core::{
    Bbox, StructuredBlockRecord, StructuredDocumentRecord, StructuredPageRecord, number_blocks,
};
use rayon::prelude::*;

use crate::layout::{LayoutSpan, XYCutStrategy};

#[derive(Clone)]
pub(crate) struct LayoutBlock {
    index: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl LayoutBlock {
    pub(crate) fn new(index: usize, (x0, y0, x1, y1): Bbox) -> Self {
        Self {
            index,
            x0,
            y0,
            x1,
            y1,
        }
    }

    fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    fn x_center(&self) -> f64 {
        (self.x0 + self.x1) * 0.5
    }

    fn y_center(&self) -> f64 {
        (self.y0 + self.y1) * 0.5
    }
}

pub(crate) fn layout_of(page: &[StructuredBlockRecord]) -> Vec<LayoutBlock> {
    page.iter()
        .enumerate()
        .filter_map(|(index, block)| Some(LayoutBlock::new(index, block.bbox?)))
        .collect()
}

pub(crate) struct TwoColumnPlan {
    pub(crate) ordered_indices: Vec<usize>,
    pub(crate) reordered: bool,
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
const COLUMN_MIN_TEXT_SHARE: f64 = 0.2;

pub(crate) fn build_two_column_plan(blocks: &[LayoutBlock]) -> Option<TwoColumnPlan> {
    plan_columns(blocks.to_vec(), None)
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
    let ordered = order_bands(&left, &right, &full_width, column_width)?;
    if ordered.len() != block_count {
        return None;
    }
    Some(TwoColumnPlan {
        reordered: ordered != current_order,
        ordered_indices: ordered,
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
        .filter(|block| block.width() < page_width * FULL_WIDTH_SHARE)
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
        let is_wide_full_width =
            block.width() >= page_width * FULL_WIDTH_SHARE && block.x0 < split_x - tolerance;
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

pub(crate) fn holds_two_columns_of_text(page: &[StructuredBlockRecord]) -> bool {
    let layout = layout_of(page);
    let (x0, x1) = horizontal_extent(&layout);
    let Some(split_x) = column_split(&layout, x0, x1) else {
        return false;
    };
    let (left, right, _) = sides_of(layout, split_x, x1 - x0);
    let letters_of = |side: Vec<LayoutBlock>| -> usize {
        side.iter().map(|block| page[block.index].text.len()).sum()
    };
    let letters: usize = page.iter().map(|block| block.text.len()).sum();
    let fewer = letters_of(left).min(letters_of(right));
    fewer as f64 >= letters as f64 * COLUMN_MIN_TEXT_SHARE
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
) -> Option<Vec<usize>> {
    let mut ordered = Vec::with_capacity(left.len() + right.len() + full_width.len());
    let (mut left_next, mut right_next) = (0, 0);
    let mut band_top = f64::NEG_INFINITY;
    for separator in full_width.iter().map(Some).chain(std::iter::once(None)) {
        let band_bottom = separator.map_or(f64::INFINITY, |separator| separator.y0);
        let left_band = take_band(left, &mut left_next, band_top, band_bottom)?;
        let right_band = take_band(right, &mut right_next, band_top, band_bottom)?;
        ordered.extend(order_column_band(left_band, right_band, column_width));
        if let Some(separator) = separator {
            ordered.push(separator.index);
            band_top = separator.y1;
        }
    }
    Some(ordered)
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
    let (left, right) = horizontal_extent(blocks);
    right - left
}

fn typical_width<'a>(blocks: impl Iterator<Item = &'a LayoutBlock>) -> f64 {
    let mut sized: Vec<(f64, f64)> = blocks
        .map(|block| (block.width(), block.height()))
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

fn build_xycut_reading_order(blocks: &[LayoutBlock]) -> Vec<usize> {
    let spans: Vec<LayoutSpan> = blocks
        .iter()
        .map(|block| {
            LayoutSpan::new(
                block.index,
                block.x0 as f32,
                block.y0 as f32,
                block.x1 as f32,
                block.y1 as f32,
            )
        })
        .collect();
    XYCutStrategy::new()
        .partition_region(&spans)
        .into_iter()
        .flatten()
        .map(|span| span.sequence)
        .collect()
}

const MIN_BLOCKS_IN_COLUMNS: usize = 6;
const MIN_COLUMNS: usize = 3;
const MAX_BLOCKS_ON_A_ROW: usize = 3;
const COLUMN_CENTER_TOLERANCE_SHARE: f64 = 0.08;
const COLUMN_CENTER_MIN_TOLERANCE: f64 = 24.0;

pub(crate) fn stands_in_columns(blocks: &[LayoutBlock]) -> bool {
    if blocks.len() < MIN_BLOCKS_IN_COLUMNS {
        return false;
    }
    let mut blocks = blocks.to_vec();
    sort_by_reading_position(&mut blocks);
    let page_width = extent_width(&blocks);
    if page_width <= 1e-6 || most_blocks_on_a_row(&blocks) > MAX_BLOCKS_ON_A_ROW {
        return false;
    }
    let tolerance = (page_width * COLUMN_CENTER_TOLERANCE_SHARE).max(COLUMN_CENTER_MIN_TOLERANCE);
    let mut column_centers: Vec<f64> = Vec::new();
    for center in blocks.iter().map(LayoutBlock::x_center) {
        match column_centers
            .iter_mut()
            .find(|column| (center - **column).abs() <= tolerance)
        {
            Some(column) => *column = (*column + center) * 0.5,
            None => column_centers.push(center),
        }
    }
    column_centers.len() >= MIN_COLUMNS
}

const MIN_ROW_HEIGHT: f64 = 8.0;

fn on_one_row(block: &LayoutBlock, other: &LayoutBlock, share: f64, at_least: f64) -> bool {
    let row_height = block.height().abs().max(MIN_ROW_HEIGHT);
    (other.y_center() - block.y_center()).abs() <= (row_height * share).max(at_least)
}

fn most_blocks_on_a_row(blocks: &[LayoutBlock]) -> usize {
    let mut max_count = 0;
    let mut rest = blocks;
    while let [first, others @ ..] = rest {
        let count = 1 + others
            .iter()
            .take_while(|other| on_one_row(first, other, 0.75, 6.0))
            .count();
        max_count = max_count.max(count);
        rest = &rest[count..];
    }
    max_count
}

const SIDE_BY_SIDE_OVERLAP: f64 = 0.5;
const COLUMN_MIN_LINES: usize = 3;

const INDENT_SHARE: f64 = 0.28;
const MIN_INDENT: f64 = 56.0;
const MAX_INDENT: f64 = 160.0;
const MAX_BLOCKS_PAST_THE_INDENT: usize = 2;

fn build_single_column_visual_order(
    records: &[StructuredBlockRecord],
    blocks: &[LayoutBlock],
) -> Option<Vec<usize>> {
    let (page_x0, page_x1) = horizontal_extent(blocks);
    let page_width = page_x1 - page_x0;
    if page_width <= 1e-6 {
        return None;
    }
    let indent = page_x0 + (page_width * INDENT_SHARE).clamp(MIN_INDENT, MAX_INDENT);
    let is_past_the_indent = |block: &&LayoutBlock| block.x0 > indent;
    if blocks.iter().filter(is_past_the_indent).count() > MAX_BLOCKS_PAST_THE_INDENT {
        return None;
    }
    let is_a_column =
        |block: &LayoutBlock| records[block.index].raw_lines.len() >= COLUMN_MIN_LINES;
    for block in blocks.iter().filter(is_past_the_indent) {
        let mut others = blocks.iter().filter(|other| other.index != block.index);
        let has_a_row = others
            .clone()
            .any(|other| other.x0 <= indent && on_one_row(block, other, 0.85, 7.0));
        let beside_a_column = others.any(|other| {
            let overlap = block.y1.min(other.y1) - block.y0.max(other.y0);
            other.x1 <= block.x0
                && overlap >= block.height().min(other.height()) * SIDE_BY_SIDE_OVERLAP
                && is_a_column(other)
                && is_a_column(block)
        });
        if !has_a_row || beside_a_column {
            return None;
        }
    }
    let mut sorted = blocks.to_vec();
    sort_by_reading_position(&mut sorted);
    let order: Vec<usize> = sorted.into_iter().map(|block| block.index).collect();
    (!order.is_sorted()).then_some(order)
}

const MIN_BLOCKS_TO_REORDER: usize = 4;

fn reading_order(records: &[StructuredBlockRecord]) -> Option<Vec<usize>> {
    let layout = layout_of(records);
    let order = if let Some(plan) = build_two_column_plan(&layout) {
        plan.ordered_indices
    } else if let Some(order) = build_single_column_visual_order(records, &layout) {
        order
    } else if stands_in_columns(&layout) {
        build_xycut_reading_order(&layout)
    } else {
        return None;
    };
    (is_a_permutation(&order, records.len()) && !order.is_sorted()).then_some(order)
}

fn is_a_permutation(order: &[usize], count: usize) -> bool {
    let mut seen = vec![false; count];
    order.len() == count
        && order
            .iter()
            .all(|&index| index < count && !std::mem::replace(&mut seen[index], true))
}

pub(crate) fn reorder_structured_page_for_reading(
    records: StructuredPageRecord,
) -> StructuredPageRecord {
    let has_a_place =
        |block: &StructuredBlockRecord| block.bbox.is_some() && !block.text.trim().is_empty();
    if records.len() < MIN_BLOCKS_TO_REORDER || !records.iter().all(has_a_place) {
        return records;
    }
    let Some(mut order) = reading_order(&records) else {
        return records;
    };
    if let Some(title) = single_line_block_above_the_rest(&records) {
        order.retain(|&index| index != title);
        order.insert(0, title);
    }
    let mut slots: Vec<Option<StructuredBlockRecord>> = records.into_iter().map(Some).collect();
    let mut ordered: StructuredPageRecord = order
        .into_iter()
        .filter_map(|index| slots[index].take())
        .collect();
    number_blocks(&mut ordered);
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

pub(crate) fn reorder_structured_document_for_reading(
    pages: StructuredDocumentRecord,
) -> StructuredDocumentRecord {
    pages
        .into_par_iter()
        .map(reorder_structured_page_for_reading)
        .collect()
}
