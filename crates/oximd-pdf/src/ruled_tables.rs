use crate::extract::{SidewaysText, WordGaps};
use crate::tables::NativeTable;
use oximd_core::{
    SCRIPT_MAX_SIZE_RATIO, TableType, is_bullet_glyph, opens_a_caption, weighted_median,
};

mod aligned;
mod bands;
mod diagrams;
mod grids;
mod headed;
mod joining;
mod learned;
mod measures;
mod paths;
mod text;
mod unruled_rows;

pub(crate) use learned::with_learned_tables;
pub(crate) use paths::{PathCollector, Segment, curve_extent};

use aligned::*;
use bands::*;
use grids::*;
use headed::*;
use joining::*;
use text::*;
use unruled_rows::split_unruled_rows;

pub(crate) use oximd_core::Bbox;
type Point = (f64, f64);

const MIN_RULING_LENGTH: f64 = 3.0;
const SNAP: f64 = 2.0;
const TEXT_MARGIN: f64 = 2.0;
const MAX_INTERSECTION_TESTS: usize = 4_000_000;
const MAX_SHADED_CELL_WORDS: usize = 12;
const MIN_TABLE_TEXT_RATIO: f64 = 0.6;
const MIN_RULE_BOUNDED_TEXT_RATIO: f64 = 0.5;
const MIN_READABLE_SIZE: f64 = 4.0;
const PAGE_MARGIN: f64 = 18.0;
const BAND_EXTENT_TOLERANCE: f64 = 3.0;
const MIN_GUTTER_EM: f64 = 1.0;
const MAX_ALIGNED_ROW_GAP_EM: f64 = 1.5;
pub(crate) struct TextPiece<'a> {
    pub bbox: Bbox,
    pub text: &'a str,
    pub size: f64,
    pub monospace: bool,
    pub math: bool,
    pub sideways: Option<SidewaysText>,
}

pub(crate) fn detect(
    paths: &PathCollector,
    page_top: f64,
    page_area: Option<Bbox>,
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    let mut tables = detect_in(&paths.segments, page_top, page_area, pieces, None);
    if !paths.fills.is_empty() {
        let mut with_shading: Vec<&Segment> = paths.segments.iter().collect();
        with_shading.extend(paths.shading_edges());
        let shaded = detect_in(
            with_shading,
            page_top,
            page_area,
            pieces,
            Some(MAX_SHADED_CELL_WORDS),
        );
        add_where_free(&mut tables, shaded);
    }
    let Some(body_size) = text_size(pieces.iter()) else {
        return tables;
    };
    let (horizontal, vertical) = rulings(&paths.segments, page_top);
    let headed = headed_tables(paths, page_top, &horizontal, pieces)
        .into_iter()
        .filter(|table| on_the_page(table, page_area))
        .filter(|table| set_at_reading_size(table, pieces, body_size, MIN_TABLE_TEXT_RATIO))
        .collect();
    add_widening(&mut tables, headed);
    let banded = rule_bounded_tables(&horizontal, &vertical, pieces)
        .into_iter()
        .filter(|table| on_the_page(table, page_area))
        .filter(|table| set_at_reading_size(table, pieces, body_size, MIN_RULE_BOUNDED_TEXT_RATIO))
        .collect();
    add_widening(&mut tables, banded);
    let aligned = aligned_tables(pieces)
        .into_iter()
        .filter(|table| on_the_page(table, page_area))
        .filter(|table| set_at_reading_size(table, pieces, body_size, MIN_TABLE_TEXT_RATIO))
        .collect();
    add_where_free(&mut tables, aligned);
    join_stacked_tables(tables, pieces)
}

fn contains(outer: Bbox, inner: Bbox) -> bool {
    inner.0 >= outer.0 - SNAP
        && inner.1 >= outer.1 - SNAP
        && inner.2 <= outer.2 + SNAP
        && inner.3 <= outer.3 + SNAP
}

fn on_the_page(table: &NativeTable, page_area: Option<Bbox>) -> bool {
    table.bbox.is_some_and(|bbox| {
        page_area.is_none_or(|page| {
            bbox.0 >= page.0 - PAGE_MARGIN
                && bbox.1 >= page.1 - PAGE_MARGIN
                && bbox.2 <= page.2 + PAGE_MARGIN
                && bbox.3 <= page.3 + PAGE_MARGIN
        })
    })
}

fn set_at_reading_size(
    table: &NativeTable,
    pieces: &[TextPiece],
    body_size: f64,
    min_ratio: f64,
) -> bool {
    let Some(bbox) = table.bbox else {
        return false;
    };
    let inside = pieces.iter().filter(|piece| {
        let (x, y) = center(piece.bbox);
        bbox.0 <= x && x <= bbox.2 && bbox.1 <= y && y <= bbox.3
    });
    text_size(inside).is_some_and(|size| size >= MIN_READABLE_SIZE && size >= body_size * min_ratio)
}

fn overlaps(a: Bbox, b: Bbox) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn center(bbox: Bbox) -> Point {
    ((bbox.0 + bbox.2) / 2.0, (bbox.1 + bbox.3) / 2.0)
}

#[cfg(test)]
mod tests;
