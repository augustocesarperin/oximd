use crate::extract::WordGaps;
use crate::tables::NativeTable;
use oximd_core::{SCRIPT_MAX_SIZE_RATIO, opens_a_caption};

pub(crate) type Bbox = (f64, f64, f64, f64);
type Point = (f64, f64);

const AXIS_TOLERANCE: f64 = 1.0;
const MIN_RULING_LENGTH: f64 = 3.0;
const THIN_FILL: f64 = 3.0;
const SNAP: f64 = 2.0;
const JOIN_GAP: f64 = 2.0;
const TOUCH: f64 = 2.5;
const TEXT_MARGIN: f64 = 2.0;
const MAX_CLOSING_BLANK: f64 = 6.0;
const MAX_SEGMENTS: usize = 20_000;
const MAX_INTERSECTION_TESTS: usize = 4_000_000;
const MIN_BOUNDARIES: usize = 3;
const MIN_OCCUPANCY: f64 = 0.4;
const MAX_SHADED_CELL_WORDS: usize = 12;
const MIN_TABLE_TEXT_RATIO: f64 = 0.6;
const MIN_RULE_BOUNDED_TEXT_RATIO: f64 = 0.5;
const MIN_READABLE_SIZE: f64 = 4.0;
const MAX_CROSSING_SHARE: f64 = 0.1;
const PAGE_MARGIN: f64 = 18.0;
const BAND_EXTENT_TOLERANCE: f64 = 3.0;
const MIN_BAND_PIECES: usize = 4;
const MIN_GUTTER_EM: f64 = 1.0;
const MIN_ALIGNED_GUTTER_EM: f64 = 0.3;
const MIN_ALIGNED_ROWS: usize = 3;
const MIN_ALIGNED_ROW_SHARE: f64 = 0.6;
const MAX_BAND_CODE_SHARE: f64 = 0.5;
const MAX_BAND_MEAN_CELL_WORDS: f64 = 5.0;
const MAX_BAND_CELL_WORDS: usize = 16;
const MIN_COMPLETE_ROW_SHARE: f64 = 0.75;
const MIN_BAND_OCCUPANCY: f64 = 0.5;
const MAX_BAND_PAGE_SHARE: f64 = 0.6;
const MAX_BAND_VERTICAL_EDGES: usize = 4;
const MIN_PAGE_REFERENCES: usize = 3;
const MAX_SPANNING_HEADER_WORDS: usize = 10;
const MAX_PAGE_NUMBER_DIGITS: usize = 4;
const MIN_INDEX_ENTRY_SHARE: f64 = 0.6;
const MAX_BAND_TESTS: usize = 4_000;
const MAX_BAND_RULE_SCAN: usize = 4_000_000;
const MAX_NARROW_BAND_SHARE: f64 = 0.5;
const MIN_ALIGNED_TABLE_ROWS: usize = 4;
const MIN_ALIGNED_TABLE_CELLS: usize = 3;
const MAX_ALIGNED_ROW_GAP_EM: f64 = 1.5;
const MAX_ALIGNED_MEAN_CELL_WORDS: f64 = 3.0;
const ALIGNED_TABLE_SCORE: f64 = 0.7;
const MAX_STACKED_GAP_ROWS: usize = 2;
const MAX_TRAILING_ROWS: usize = 2;
const MAX_PADDING_SHARE: f64 = 0.25;
const MAX_HEADER_ROWS: usize = 3;
const MAX_HEADER_OVERHANG_EM: f64 = 3.0;
const MIN_ROWS_TO_JOIN_COLUMNS: usize = 5;
const MIN_ROW_RULES: usize = 3;
const MIN_ROW_END_GAP_EM: f64 = 0.5;
const MAX_STRAY_DIVIDER_SHARE: f64 = 0.25;
const MIN_LIST_ROWS: usize = 3;
const MIN_ANCHORED_COLUMNS: usize = 3;
const MIN_ANCHORED_ROWS: usize = 2;
const MAX_LIST_CELL_WORDS: usize = 12;
const MAX_FORM_LABEL_WORDS: usize = 4;
const MIN_FORM_GUTTER_EM: f64 = 0.6;
const INTERLOCKED_LINE_SHARE: f64 = 0.25;
const SCRIPT_SIZE_SHARE: f64 = 0.9;
const MAX_CENTRING_OFFSET: f64 = 0.2;
const MAX_CELL_SIZE_DIFFERENCE: f64 = 0.05;
const MAX_DOT_SIZE: f64 = 8.0;
const MAX_DOT_ASPECT: f64 = 1.3;
const MAX_DOTS: usize = 512;
const CROSSING_SLACK: f64 = 0.5;

#[derive(Clone, Copy)]
pub(crate) struct Segment {
    from: Point,
    to: Point,
}

struct Subpath {
    points: Vec<Point>,
    closed: bool,
}

#[derive(Default)]
pub(crate) struct PathCollector {
    subpaths: Vec<Subpath>,
    segments: Vec<Segment>,
    fills: Vec<(Bbox, Vec<Segment>)>,
    fill_edges: usize,
    curved: bool,
    dots: Vec<Bbox>,
    dots_overflowed: bool,
}

impl PathCollector {
    pub(crate) fn move_to(&mut self, point: Point) {
        self.subpaths.push(Subpath {
            points: vec![point],
            closed: false,
        });
    }

    pub(crate) fn line_to(&mut self, point: Point) {
        match self.subpaths.last_mut() {
            Some(subpath) if !subpath.closed => subpath.points.push(point),
            Some(subpath) => {
                let start = subpath.points[0];
                self.subpaths.push(Subpath {
                    points: vec![start, point],
                    closed: false,
                });
            }
            None => self.move_to(point),
        }
    }

    pub(crate) fn curve_to(&mut self, end: Point) {
        self.curved = true;
        self.move_to(end);
    }

    pub(crate) fn bullet_candidates(&self) -> &[Bbox] {
        &self.dots
    }

    pub(crate) fn crosses(&self, (x0, y0, x1, y1): Bbox) -> bool {
        let center = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let reach = (x1 - x0).max(y1 - y0) / 2.0 + CROSSING_SLACK;
        let inside = |(x, y): Point| {
            (x0 - CROSSING_SLACK..=x1 + CROSSING_SLACK).contains(&x)
                && (y0 - CROSSING_SLACK..=y1 + CROSSING_SLACK).contains(&y)
        };
        self.segments.iter().any(|segment| {
            !(inside(segment.from) && inside(segment.to))
                && distance_to_segment(center, segment) <= reach
        })
    }

    pub(crate) fn take_dot(&mut self) {
        if !std::mem::take(&mut self.curved) || self.dots_overflowed {
            return;
        }
        let Some((x0, y0, x1, y1)) = self
            .subpaths
            .iter()
            .flat_map(|subpath| &subpath.points)
            .map(|&(x, y)| (x, y, x, y))
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        else {
            return;
        };
        let (width, height) = (x1 - x0, y1 - y0);
        let round =
            width.min(height) > 0.0 && width.max(height) <= width.min(height) * MAX_DOT_ASPECT;
        if !round || width.max(height) > MAX_DOT_SIZE {
            return;
        }
        if self.dots.len() == MAX_DOTS {
            self.dots_overflowed = true;
            self.dots = Vec::new();
        } else {
            self.dots.push((x0, y0, x1, y1));
        }
    }

    pub(crate) fn rectangle(&mut self, corners: [Point; 4]) {
        self.subpaths.push(Subpath {
            points: corners.to_vec(),
            closed: true,
        });
    }

    pub(crate) fn close(&mut self) {
        if let Some(subpath) = self.subpaths.last_mut() {
            subpath.closed = true;
        }
    }

    pub(crate) fn stroke(&mut self) {
        self.curved = false;
        for subpath in std::mem::take(&mut self.subpaths) {
            self.push_edges(&subpath);
        }
    }

    pub(crate) fn fill(&mut self) {
        self.take_dot();
        for mut subpath in std::mem::take(&mut self.subpaths) {
            let (x0, y0, x1, y1) = subpath.points.iter().fold(
                (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
                |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            );
            let (width, height) = (x1 - x0, y1 - y0);
            if height <= THIN_FILL && width >= MIN_RULING_LENGTH {
                let y = (y0 + y1) / 2.0;
                self.push(Segment {
                    from: (x0, y),
                    to: (x1, y),
                });
            } else if width <= THIN_FILL && height >= MIN_RULING_LENGTH {
                let x = (x0 + x1) / 2.0;
                self.push(Segment {
                    from: (x, y0),
                    to: (x, y1),
                });
            } else if self.fill_edges < MAX_SEGMENTS {
                subpath.closed = true;
                let outline: Vec<Segment> = edges(&subpath).collect();
                self.fill_edges += outline.len();
                self.fills.push(((x0, y0, x1, y1), outline));
            }
        }
    }

    fn shading_edges(&self) -> impl Iterator<Item = &Segment> {
        let checked = self.fills.len().pow(2) <= MAX_INTERSECTION_TESTS;
        self.fills
            .iter()
            .enumerate()
            .filter(move |&(index, (bbox, _))| {
                !checked
                    || !self.fills.iter().enumerate().any(|(other, (outer, _))| {
                        other != index
                            && pads(*bbox, *outer)
                            && (area(*outer) > area(*bbox)
                                || (area(*outer) == area(*bbox) && other < index))
                    })
            })
            .flat_map(|(_, (_, outline))| outline)
    }

    fn push_edges(&mut self, subpath: &Subpath) {
        for segment in edges(subpath) {
            self.push(segment);
        }
    }

    pub(crate) fn discard(&mut self) {
        self.curved = false;
        self.subpaths.clear();
    }

    fn push(&mut self, segment: Segment) {
        if self.segments.len() < MAX_SEGMENTS {
            self.segments.push(segment);
        }
    }
}

fn distance_to_segment((px, py): Point, segment: &Segment) -> f64 {
    let ((ax, ay), (bx, by)) = (segment.from, segment.to);
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

fn area(bbox: Bbox) -> f64 {
    (bbox.2 - bbox.0) * (bbox.3 - bbox.1)
}

fn pads(inner: Bbox, outer: Bbox) -> bool {
    let (width, height) = (outer.2 - outer.0, outer.3 - outer.1);
    let insets = [
        (inner.0 - outer.0, width),
        (outer.2 - inner.2, width),
        (inner.1 - outer.1, height),
        (outer.3 - inner.3, height),
    ];
    insets
        .iter()
        .all(|&(inset, extent)| inset >= -SNAP && inset <= extent * MAX_PADDING_SHARE)
}

fn edges(subpath: &Subpath) -> impl Iterator<Item = Segment> + '_ {
    let points = &subpath.points;
    let closing = subpath
        .closed
        .then(|| (points[points.len() - 1], points[0]));
    points
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .chain(closing)
        .map(|(from, to)| Segment { from, to })
}

pub(crate) struct TextPiece<'a> {
    pub bbox: Bbox,
    pub text: &'a str,
    pub size: f64,
    pub monospace: bool,
}

#[derive(Clone, Copy)]
struct Ruling {
    pos: f64,
    start: f64,
    end: f64,
}

impl Ruling {
    fn covers(&self, at: f64) -> bool {
        self.start - TOUCH <= at && at <= self.end + TOUCH
    }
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

fn join_stacked_tables(mut tables: Vec<NativeTable>, pieces: &[TextPiece]) -> Vec<NativeTable> {
    if tables.is_empty() {
        return tables;
    }
    let rows = text_rows(pieces.iter().filter(|piece| is_visible(piece)).collect());
    tables.sort_by(|a, b| table_top(a).total_cmp(&table_top(b)));
    let mut joined: Vec<NativeTable> = Vec::new();
    for table in tables {
        if let Some(upper) = joined.last_mut() {
            if let Some(gap_rows) = rows_joining(upper, &table, &rows) {
                let mut cells = upper.cells.clone();
                cells.extend(gap_rows);
                cells.extend(table.cells.iter().cloned());
                if !lists_page_numbers(&cells) {
                    upper.cells = cells;
                    upper.bbox = upper.bbox.zip(table.bbox).map(|(a, b)| union(a, b));
                    continue;
                }
            }
        }
        joined.push(table);
    }
    for table in &mut joined {
        split_merged_rows(table, &rows);
        extend_with_trailing_rows(table, &rows);
        extend_with_header_above(table, &rows);
    }
    joined
}

fn extend_with_header_above(table: &mut NativeTable, rows: &[Vec<&TextPiece>]) {
    let Some(mut bbox) = table.bbox else {
        return;
    };
    let Some(gutters) = table_gutters(table, rows) else {
        return;
    };
    let mut above = rows
        .iter()
        .filter(|row| row_extent(row).1 <= bbox.1 + SNAP)
        .map(|row| -> Vec<&TextPiece> {
            let over_the_table =
                |piece: &&&TextPiece| piece.bbox.0 < bbox.2 && bbox.0 < piece.bbox.2;
            row.iter().filter(over_the_table).copied().collect()
        })
        .filter(|row| !row.is_empty())
        .rev();
    let Some(row) = above.next() else {
        return;
    };
    let (top, bottom) = row_extent(&row);
    let size = text_size(row.iter().copied()).unwrap_or_default();
    let alone = above.next().is_none_or(|earlier| {
        top - row_extent(&earlier).1 > size * MAX_ALIGNED_ROW_GAP_EM
            || is_numbered_caption(&earlier, size)
    });
    if bbox.1 - bottom > size * MAX_ALIGNED_ROW_GAP_EM || !alone {
        return;
    }
    if table.table_type != "ruled" {
        let overhang = size * MAX_HEADER_OVERHANG_EM;
        let (left, right) = row.iter().fold((bbox.0, bbox.2), |(left, right), piece| {
            (left.min(piece.bbox.0), right.max(piece.bbox.2))
        });
        bbox.0 = left.max(bbox.0 - overhang);
        bbox.2 = right.min(bbox.2 + overhang);
    }
    let Some(cells) = row_cells(&row, bbox, &gutters) else {
        return;
    };
    let mut pieces: Vec<&&TextPiece> = row.iter().filter(|piece| is_visible(piece)).collect();
    pieces.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    let cells_apart = pieces.windows(2).all(|pair| {
        let gutter_between = gutters
            .iter()
            .any(|&gutter| pair[0].bbox.2 <= gutter && gutter <= pair[1].bbox.0);
        !gutter_between || pair[1].bbox.0 - pair[0].bbox.2 >= size * MIN_GUTTER_EM
    });
    if !cells_apart || cells.iter().any(|cell| is_numeric_cell(cell)) {
        return;
    }
    table.cells.insert(0, cells);
    bbox.1 = top;
    table.bbox = Some(bbox);
}

fn split_merged_rows(table: &mut NativeTable, rows: &[Vec<&TextPiece>]) {
    let (Some(bbox), Some(gutters)) = (table.bbox, table_gutters(table, rows)) else {
        return;
    };
    let splits: Vec<Vec<String>> = rows_within(rows, bbox)
        .filter_map(|row| row_cells(row, bbox, &gutters))
        .collect();
    for index in 0..table.cells.len() {
        let current = &table.cells[index];
        let Some(split) = splits.iter().find(|split| {
            split.len() == current.len()
                && filled(split) > filled(current)
                && words(split).eq(words(current))
        }) else {
            continue;
        };
        let others: Vec<Vec<String>> = table
            .cells
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index)
            .map(|(_, cells)| cells.clone())
            .collect();
        if keeps_column_kinds(&others, split) {
            table.cells[index] = split.clone();
        }
    }
}

fn filled(cells: &[String]) -> usize {
    cells.iter().filter(|cell| !cell.is_empty()).count()
}

fn words(cells: &[String]) -> impl Iterator<Item = &str> {
    cells.iter().flat_map(|cell| cell.split_whitespace())
}

fn table_top(table: &NativeTable) -> f64 {
    table.bbox.map_or(f64::INFINITY, |bbox| bbox.1)
}

fn union(a: Bbox, b: Bbox) -> Bbox {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

fn columns(table: &NativeTable) -> usize {
    table.cells.first().map_or(0, Vec::len)
}

fn rows_within<'r, 'p>(
    rows: &'r [Vec<&'p TextPiece<'p>>],
    bbox: Bbox,
) -> impl Iterator<Item = &'r Vec<&'p TextPiece<'p>>> {
    rows.iter().filter(move |row| {
        let (top, bottom) = row_extent(row);
        let middle = (top + bottom) / 2.0;
        bbox.1 <= middle && middle <= bbox.3
    })
}

fn table_gutters(table: &NativeTable, rows: &[Vec<&TextPiece>]) -> Option<Vec<f64>> {
    let bbox = table.bbox?;
    let inside: Vec<Vec<&TextPiece>> = rows_within(rows, bbox).cloned().collect();
    let size = text_size(inside.iter().flatten().copied())?;
    (0..inside.len().saturating_sub(1)).find_map(|header_rows| {
        column_gutters(&inside[header_rows..], size)
            .filter(|gutters| gutters.len() + 1 == columns(table))
    })
}

fn row_cells(row: &[&TextPiece], bbox: Bbox, gutters: &[f64]) -> Option<Vec<String>> {
    let fits = row.iter().all(|piece| {
        piece.bbox.0 >= bbox.0 - SNAP
            && piece.bbox.2 <= bbox.2 + SNAP
            && !gutters
                .iter()
                .any(|&gutter| piece.bbox.0 < gutter && gutter < piece.bbox.2)
    });
    if !fits {
        return None;
    }
    let mut cells: Vec<Vec<&TextPiece>> = vec![Vec::new(); gutters.len() + 1];
    for &piece in row {
        cells[gutters.partition_point(|&gutter| gutter < center(piece.bbox).0)].push(piece);
    }
    let cells: Vec<String> = cells.into_iter().map(cell_text).collect();
    (cells.iter().filter(|cell| !cell.is_empty()).count() >= 2).then_some(cells)
}

fn rows_joining(
    upper: &NativeTable,
    lower: &NativeTable,
    rows: &[Vec<&TextPiece>],
) -> Option<Vec<Vec<String>>> {
    let (above, below) = (upper.bbox?, lower.bbox?);
    let same_sides = (above.0 - below.0).abs() <= BAND_EXTENT_TOLERANCE
        && (above.2 - below.2).abs() <= BAND_EXTENT_TOLERANCE;
    if !same_sides || columns(upper) != columns(lower) || columns(upper) < 2 || below.1 < above.3 {
        return None;
    }
    let gutters = table_gutters(lower, rows).or_else(|| table_gutters(upper, rows))?;
    let gap = (above.0, above.3, above.2, below.1);
    let gap_rows: Vec<&Vec<&TextPiece>> = rows_within(rows, gap).collect();
    if gap_rows.len() > MAX_STACKED_GAP_ROWS {
        return None;
    }
    gap_rows
        .into_iter()
        .map(|row| {
            row_cells(row, above, &gutters).filter(|cells| keeps_labels(&upper.cells, cells))
        })
        .collect()
}

fn keeps_column_kinds(table: &[Vec<String>], row: &[String]) -> bool {
    row.iter().enumerate().all(|(column, cell)| {
        let mut above = table
            .iter()
            .skip(1)
            .filter_map(|cells| cells.get(column))
            .filter(|cell| !cell.is_empty())
            .peekable();
        cell.is_empty()
            || above.peek().is_none()
            || is_numeric_cell(cell)
            || !above.all(|cell| is_numeric_cell(cell))
    })
}

fn is_numeric_cell(cell: &str) -> bool {
    cell.chars().any(|c| c.is_ascii_digit())
        && cell
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace() || ".,%+-−–()$€£¥*".contains(c))
}

fn keeps_labels(table: &[Vec<String>], row: &[String]) -> bool {
    let labelled = table
        .iter()
        .filter(|cells| cells.first().is_some_and(|cell| !cell.is_empty()))
        .count();
    row.first().is_some_and(|cell| !cell.is_empty()) || labelled * 2 < table.len()
}

fn extend_with_trailing_rows(table: &mut NativeTable, rows: &[Vec<&TextPiece>]) {
    let Some(mut bbox) = table.bbox else {
        return;
    };
    let Some(gutters) = table_gutters(table, rows) else {
        return;
    };
    let table_bottom = bbox.3;
    let below: Vec<&Vec<&TextPiece>> = rows
        .iter()
        .filter(|row| row_extent(row).0 >= table_bottom - SNAP)
        .collect();
    for (index, &row) in below.iter().enumerate().take(MAX_TRAILING_ROWS) {
        let (top, bottom) = row_extent(row);
        let size = text_size(row.iter().copied()).unwrap_or_default();
        if top - bbox.3 > size * MAX_ALIGNED_ROW_GAP_EM {
            return;
        }
        let continued = below.get(index + 1).is_some_and(|next| {
            row_extent(next).0 - bottom <= size * MAX_ALIGNED_ROW_GAP_EM
                && next.iter().all(|piece| piece.bbox.0 > gutters[0])
        });
        let crowded = rows.iter().any(|other| {
            let (other_top, other_bottom) = row_extent(other);
            let middle = (other_top + other_bottom) / 2.0;
            !std::ptr::eq(other, row)
                && bbox.3 < middle
                && middle <= bottom
                && other
                    .iter()
                    .any(|piece| piece.bbox.0 < bbox.2 && bbox.0 < piece.bbox.2)
        });
        if continued || crowded {
            return;
        }
        let Some(cells) = row_cells(row, bbox, &gutters) else {
            return;
        };
        let mut extended = table.cells.clone();
        extended.push(cells);
        let row = &extended[extended.len() - 1];
        if !keeps_labels(&table.cells, row)
            || !keeps_column_kinds(&table.cells, row)
            || lists_page_numbers(&extended)
        {
            return;
        }
        table.cells = extended;
        bbox.3 = bottom;
        table.bbox = Some(bbox);
    }
}

fn add_where_free(tables: &mut Vec<NativeTable>, found: Vec<NativeTable>) {
    let taken: Vec<Bbox> = tables.iter().filter_map(|table| table.bbox).collect();
    tables.extend(found.into_iter().filter(|table| {
        table
            .bbox
            .is_some_and(|bbox| !taken.iter().any(|other| overlaps(bbox, *other)))
    }));
}

fn add_widening(tables: &mut Vec<NativeTable>, found: Vec<NativeTable>) {
    for table in found {
        let Some(outer) = table.bbox else {
            continue;
        };
        let overlapping: Vec<usize> = (0..tables.len())
            .filter(|&index| tables[index].bbox.is_some_and(|bbox| overlaps(bbox, outer)))
            .collect();
        let widens = overlapping.iter().all(|&index| {
            let inner = &tables[index];
            inner.bbox.is_some_and(|bbox| contains(outer, bbox))
                && columns(inner) <= columns(&table)
                && inner.cells.len() < table.cells.len()
        });
        if !widens {
            continue;
        }
        for index in overlapping.into_iter().rev() {
            tables.remove(index);
        }
        tables.push(table);
    }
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

fn rule_bounded_tables(
    horizontal: &[Ruling],
    vertical: &[Ruling],
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    let page_pieces = pieces
        .iter()
        .filter(|piece| !piece.text.trim().is_empty())
        .count();
    let text_width = pieces
        .iter()
        .filter(|piece| is_visible(piece))
        .fold(None, |extent: Option<(f64, f64)>, piece| {
            Some(
                extent.map_or((piece.bbox.0, piece.bbox.2), |(left, right)| {
                    (left.min(piece.bbox.0), right.max(piece.bbox.2))
                }),
            )
        })
        .map_or(0.0, |(left, right)| right - left);
    let mut rules: Vec<&Ruling> = horizontal.iter().collect();
    rules.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut tables: Vec<NativeTable> = Vec::new();
    let mut tests = 0usize;
    let mut scanned = 0usize;
    for (index, top) in rules.iter().enumerate() {
        let inside_a_table = tables.iter().any(|table| {
            table.bbox.is_some_and(|bbox| {
                bbox.1 - SNAP <= top.pos
                    && top.pos <= bbox.3 + SNAP
                    && bbox.0 < top.end
                    && top.start < bbox.2
            })
        });
        if inside_a_table {
            continue;
        }
        scanned += rules.len() - index;
        if scanned > MAX_BAND_RULE_SCAN {
            return tables;
        }
        let same_width: Vec<&Ruling> = rules[index + 1..]
            .iter()
            .copied()
            .filter(|rule| {
                (rule.start - top.start).abs() <= BAND_EXTENT_TOLERANCE
                    && (rule.end - top.end).abs() <= BAND_EXTENT_TOLERANCE
            })
            .collect();
        for (inner_rules, bottom) in same_width.iter().enumerate().rev() {
            tests += 1;
            if tests > MAX_BAND_TESTS {
                return tables;
            }
            if vertical_edges_within(vertical, top, bottom) >= MAX_BAND_VERTICAL_EDGES {
                continue;
            }
            let narrow = top.end - top.start <= text_width * MAX_NARROW_BAND_SHARE;
            let header_ruled_off = inner_rules > 0 || narrow;
            let find = |top: &Ruling, bottom: &Ruling| {
                band_table(top, bottom, header_ruled_off, pieces, page_pieces)
            };
            if let Some(table) = find(top, bottom) {
                let row_rules: Vec<f64> = std::iter::once(top.pos)
                    .chain(same_width[..=inner_rules].iter().map(|rule| rule.pos))
                    .collect();
                tables
                    .push(with_outer_rows(&table, &row_rules, top, pieces, find).unwrap_or(table));
                break;
            }
        }
    }
    tables
}

fn with_outer_rows(
    table: &NativeTable,
    rules: &[f64],
    rule: &Ruling,
    pieces: &[TextPiece],
    find: impl Fn(&Ruling, &Ruling) -> Option<NativeTable>,
) -> Option<NativeTable> {
    let (&top, &bottom) = (rules.first()?, rules.last()?);
    let pitch = (bottom - top) / (rules.len() - 1) as f64;
    let one_row_apart = rules.len() >= MIN_ROW_RULES
        && table.cells.len() == rules.len() - 1
        && rules
            .windows(2)
            .all(|pair| (pair[1] - pair[0] - pitch).abs() <= SNAP);
    if !one_row_apart {
        return None;
    }
    let bbox = table.bbox?;
    let table_size = text_size(pieces.iter().filter(|piece| overlaps(piece.bbox, bbox)))?;
    let at = |pos: f64| Ruling { pos, ..*rule };
    let beside_the_rule = |piece: &&TextPiece| {
        is_visible(piece) && piece.bbox.0 < rule.end && rule.start < piece.bbox.2
    };
    let ends_at = |edge: f64| {
        let (before, after): (Vec<&TextPiece>, Vec<&TextPiece>) = pieces
            .iter()
            .filter(beside_the_rule)
            .partition(|piece| center(piece.bbox).1 < edge);
        let reach = before.iter().map(|piece| piece.bbox.3);
        let next = after.iter().map(|piece| piece.bbox.1);
        let gap = next.fold(f64::INFINITY, f64::min) - reach.fold(f64::NEG_INFINITY, f64::max);
        gap >= table_size * MIN_ROW_END_GAP_EM
    };
    [(1, 1), (1, 0), (0, 1)]
        .into_iter()
        .find_map(|(above, below)| {
            let (top, bottom) = (top - pitch * above as f64, bottom + pitch * below as f64);
            if above > 0 && !ends_at(top) || below > 0 && !ends_at(bottom) {
                return None;
            }
            let wider = find(&at(top), &at(bottom))?;
            let full = |row: &Vec<String>| filled(row) * 2 > row.len();
            let fits = columns(&wider) == columns(table)
                && wider.cells.len() == table.cells.len() + above + below
                && wider.cells.first().is_some_and(full)
                && wider.cells.last().is_some_and(full);
            fits.then_some(wider)
        })
}

fn vertical_edges_within(vertical: &[Ruling], top: &Ruling, bottom: &Ruling) -> usize {
    let mut xs: Vec<f64> = vertical
        .iter()
        .filter(|edge| {
            top.start - SNAP <= edge.pos
                && edge.pos <= top.end + SNAP
                && edge.start < bottom.pos
                && edge.end > top.pos
        })
        .map(|edge| edge.pos)
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|next, kept| *next - *kept <= SNAP);
    xs.len()
}

fn is_book_index(grid: &[Vec<String>]) -> bool {
    let entries: Vec<&str> = grid
        .iter()
        .flatten()
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .collect();
    let indexed = entries
        .iter()
        .filter(|entry| ends_in_page_numbers(entry))
        .count();
    entries.len() >= MIN_PAGE_REFERENCES
        && indexed as f64 >= entries.len() as f64 * MIN_INDEX_ENTRY_SHARE
}

fn ends_in_page_numbers(entry: &str) -> bool {
    let term_end = entry
        .char_indices()
        .rfind(|&(_, ch)| !(ch.is_ascii_digit() || matches!(ch, ',' | ' ' | '-' | '–')))
        .map_or(0, |(at, ch)| at + ch.len_utf8());
    let pages = &entry[term_end..];
    term_end > 0
        && entry[..term_end].chars().any(char::is_alphabetic)
        && pages.split([',', ' ']).any(|page| {
            let page = page.trim_matches(['-', '–']);
            !page.is_empty() && page.len() <= MAX_PAGE_NUMBER_DIGITS && page.parse::<u32>().is_ok()
        })
}

fn lists_page_numbers(grid: &[Vec<String>]) -> bool {
    let columns = grid.first().map_or(0, Vec::len);
    let entries = |col: usize| {
        grid.iter()
            .map(move |row| row[col].trim())
            .filter(|cell| !cell.is_empty())
    };
    let counts_pages = |col: usize| {
        let pages: Option<Vec<u32>> = entries(col)
            .map(|cell| {
                (cell.len() <= MAX_PAGE_NUMBER_DIGITS)
                    .then(|| cell.parse().ok())
                    .flatten()
            })
            .collect();
        pages.is_some_and(|pages| {
            pages.len() >= MIN_PAGE_REFERENCES
                && pages.first() < pages.last()
                && pages.windows(2).all(|pair| pair[0] <= pair[1])
        })
    };
    let holds_titles = |col: usize| !entries(col).any(is_numeric_cell);
    let titles_beside_pages = columns > 0
        && columns.is_multiple_of(2)
        && (0..columns)
            .step_by(2)
            .all(|col| holds_titles(col) && counts_pages(col + 1));
    titles_beside_pages
        || columns == 2 && counts_pages(0) && holds_titles(1)
        || columns > 2 && counts_pages(columns - 1) && (1..columns - 1).all(holds_titles)
}

fn band_table(
    top: &Ruling,
    bottom: &Ruling,
    header_ruled_off: bool,
    pieces: &[TextPiece],
    page_pieces: usize,
) -> Option<NativeTable> {
    let bbox = (
        top.start - TEXT_MARGIN,
        top.pos,
        top.end + TEXT_MARGIN,
        bottom.pos,
    );
    table_in(
        bbox,
        header_ruled_off,
        pieces,
        page_pieces,
        MAX_BAND_MEAN_CELL_WORDS,
        "rule_bounded",
    )
}

fn is_labelled(grid: &[Vec<String>]) -> bool {
    let has_word = |cell: &String| {
        cell.split(|ch: char| !ch.is_alphabetic())
            .any(|run| run.chars().count() >= 2)
    };
    let header = grid
        .first()
        .is_some_and(|row| row.iter().filter(|cell| has_word(cell)).count() * 2 >= row.len());
    let columns = grid.first().map_or(0, Vec::len);
    let label_column = (0..columns)
        .any(|col| grid.iter().filter(|row| has_word(&row[col])).count() * 2 >= grid.len());
    header || label_column
}

fn aligned_tables(pieces: &[TextPiece]) -> Vec<NativeTable> {
    let page_pieces = pieces.iter().filter(|piece| is_visible(piece)).count();
    let rows = text_rows(pieces.iter().filter(|piece| is_visible(piece)).collect());
    let sized: Vec<(f64, Vec<f64>)> = rows
        .iter()
        .map(|row| {
            let size = text_size(row.iter().copied()).unwrap_or_default();
            (size, cell_starts(row, size))
        })
        .collect();
    let splits = |index: usize| sized[index].1.len() >= MIN_ALIGNED_TABLE_CELLS;
    let follows = |index: usize| {
        index > 0
            && row_extent(&rows[index]).0 - row_extent(&rows[index - 1]).1
                <= sized[index].0 * MAX_ALIGNED_ROW_GAP_EM
    };
    let mut tables = Vec::new();
    let mut index = 0;
    while index < rows.len() {
        if !splits(index) {
            index += 1;
            continue;
        }
        let start = index;
        while index + 1 < rows.len() && splits(index + 1) && follows(index + 1) {
            index += 1;
        }
        let end = index + 1;
        index = end;
        if end - start < MIN_ALIGNED_TABLE_ROWS
            || shares_a_page_gutter(&rows, &sized, start, end, follows)
        {
            continue;
        }
        let bbox = rows[start..end].iter().flatten().fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, piece| {
                (
                    b.0.min(piece.bbox.0 - TEXT_MARGIN),
                    b.1.min(piece.bbox.1 - TEXT_MARGIN),
                    b.2.max(piece.bbox.2 + TEXT_MARGIN),
                    b.3.max(piece.bbox.3 + TEXT_MARGIN),
                )
            },
        );
        let bbox = with_closing_blanks(bbox, pieces);
        tables.extend(
            table_in(
                bbox,
                false,
                pieces,
                page_pieces,
                MAX_ALIGNED_MEAN_CELL_WORDS,
                "aligned",
            )
            .filter(|table| is_labelled(&table.cells) && !is_book_index(&table.cells))
            .map(|table| NativeTable {
                score: ALIGNED_TABLE_SCORE,
                ..table
            }),
        );
    }
    tables
}

fn with_closing_blanks(bbox: Bbox, pieces: &[TextPiece]) -> Bbox {
    let right = pieces
        .iter()
        .filter(|piece| !is_visible(piece) && overlaps(piece.bbox, bbox))
        .map(|piece| piece.bbox.2)
        .fold(bbox.2, f64::max);
    (
        bbox.0,
        bbox.1,
        right.min(bbox.2 + MAX_CLOSING_BLANK),
        bbox.3,
    )
}

fn shares_a_page_gutter(
    rows: &[Vec<&TextPiece>],
    sized: &[(f64, Vec<f64>)],
    start: usize,
    end: usize,
    follows: impl Fn(usize) -> bool,
) -> bool {
    let inner_starts: Vec<f64> = sized[start..end]
        .iter()
        .flat_map(|(_, starts)| starts.iter().skip(1).copied())
        .collect();
    let neighbours = [
        start.checked_sub(1).filter(|_| follows(start)),
        Some(end).filter(|&next| next < sized.len() && follows(next)),
    ];
    neighbours.into_iter().flatten().any(|neighbour| {
        let starts = &sized[neighbour].1;
        starts.len() == 2
            && !is_pair_of_titles(&rows[neighbour], starts)
            && inner_starts
                .iter()
                .any(|&inner| (inner - starts[1]).abs() <= SNAP)
    })
}

fn is_pair_of_titles(row: &[&TextPiece], starts: &[f64]) -> bool {
    let text = cell_text(row.to_vec());
    let opens_lowercase = |piece: &&TextPiece| {
        let opening = piece.text.trim_start().chars().next();
        starts.contains(&piece.bbox.0) && opening.is_some_and(char::is_lowercase)
    };
    text.split_whitespace().count() as f64 <= 2.0 * MAX_ALIGNED_MEAN_CELL_WORDS
        && !text.contains(|ch: char| ch == ',' || ch.is_ascii_digit())
        && !row.iter().any(opens_lowercase)
}

fn cell_starts(row: &[&TextPiece], size: f64) -> Vec<f64> {
    let mut spans: Vec<(f64, f64)> = row
        .iter()
        .filter(|piece| !piece.monospace)
        .map(|piece| (piece.bbox.0, piece.bbox.2))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(&(first_start, first_end)) = spans.first() else {
        return Vec::new();
    };
    let mut starts = vec![first_start];
    let mut reach = first_end;
    for &(start, end) in &spans[1..] {
        if start - reach >= size * MIN_GUTTER_EM {
            starts.push(start);
        }
        reach = reach.max(end);
    }
    starts
}

fn row_extent(row: &[&TextPiece]) -> (f64, f64) {
    row.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(top, bottom), piece| (top.min(piece.bbox.1), bottom.max(piece.bbox.3)),
    )
}

fn table_in(
    bbox: Bbox,
    header_ruled_off: bool,
    pieces: &[TextPiece],
    page_pieces: usize,
    max_mean_words: f64,
    table_type: &'static str,
) -> Option<NativeTable> {
    let inside: Vec<&TextPiece> = pieces
        .iter()
        .filter(|piece| {
            let (x, y) = center(piece.bbox);
            bbox.0 <= x && x <= bbox.2 && bbox.1 <= y && y <= bbox.3
        })
        .collect();
    let visible = inside.iter().filter(|piece| is_visible(piece)).count();
    if visible < MIN_BAND_PIECES || visible as f64 > page_pieces as f64 * MAX_BAND_PAGE_SHARE {
        return None;
    }
    let chars = |piece: &&TextPiece| piece.text.chars().filter(|ch| !ch.is_whitespace()).count();
    let code_chars: usize = inside
        .iter()
        .filter(|piece| piece.monospace)
        .map(chars)
        .sum();
    let all_chars: usize = inside.iter().map(chars).sum();
    if code_chars as f64 > all_chars as f64 * MAX_BAND_CODE_SHARE {
        return None;
    }
    let rows: Vec<Vec<&TextPiece>> = text_rows(inside)
        .into_iter()
        .filter(|row| row.iter().any(|piece| is_visible(piece)))
        .collect();
    if rows.len() < 2 {
        return None;
    }
    let size = text_size(rows.iter().flatten().copied())?;
    if rows[1..].iter().any(|row| is_numbered_caption(row, size)) {
        return None;
    }
    let gutters = body_gutters(&rows, size).or_else(|| {
        header_ruled_off
            .then(|| form_gutters(&rows, size))
            .flatten()
    })?;
    let mut grid: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let mut cells: Vec<Vec<&TextPiece>> = vec![Vec::new(); gutters.len() + 1];
            for run in unbroken_runs(row, size) {
                let left = run
                    .iter()
                    .map(|piece| piece.bbox.0)
                    .fold(f64::MAX, f64::min);
                let right = run
                    .iter()
                    .map(|piece| piece.bbox.2)
                    .fold(f64::MIN, f64::max);
                let middle = (left + right) / 2.0;
                cells[gutters.partition_point(|&gutter| gutter < middle)].extend(run);
            }
            cells.into_iter().map(cell_text).collect()
        })
        .collect();
    put_titles_over_their_values(&mut grid);
    let filled: Vec<usize> = grid
        .iter()
        .flatten()
        .filter(|cell| !cell.is_empty())
        .map(|cell| cell.split_whitespace().count())
        .collect();
    let columns = grid[0].len();
    let mean_words = filled.iter().sum::<usize>() as f64 / filled.len().max(1) as f64;
    let every_column_used = (0..columns).all(|col| grid.iter().any(|row| !row[col].is_empty()));
    let complete_rows = grid
        .iter()
        .filter(|row| row.iter().filter(|cell| !cell.is_empty()).count() >= 2)
        .count();
    let rows_fill_columns = complete_rows as f64 >= grid.len() as f64 * MIN_COMPLETE_ROW_SHARE
        && filled.len() as f64 >= (grid.len() * columns) as f64 * MIN_BAND_OCCUPANCY;
    let blank_form = header_ruled_off
        && grid.len() > MIN_ALIGNED_ROWS
        && grid[0].iter().all(|cell| !cell.is_empty())
        && grid[1..].iter().all(|row| {
            row.iter().filter(|cell| !cell.is_empty()).count() == 1
                && row[0].split_whitespace().count() <= MAX_FORM_LABEL_WORDS
        });
    (every_column_used
        && (rows_fill_columns || blank_form)
        && (columns > 2 || header_ruled_off)
        && !lists_page_numbers(&grid)
        && mean_words <= max_mean_words
        && filled.iter().all(|&words| words <= MAX_BAND_CELL_WORDS))
    .then(|| NativeTable {
        bbox: Some(bbox),
        cells: join_wrapped_rows(grid),
        score: 1.0,
        table_type,
    })
}

fn put_titles_over_their_values(grid: &mut [Vec<String>]) {
    if grid[0].len() <= 2 || grid[0].iter().any(|cell| is_numeric_cell(cell)) {
        return;
    }
    let mut col = 0;
    while col + 1 < grid[0].len() {
        let heads = |title: usize, values: usize| {
            grid.iter().enumerate().all(|(row, cells)| {
                cells[title].is_empty() == (row > 0) && cells[values].is_empty() == (row == 0)
            })
        };
        if heads(col, col + 1) || heads(col + 1, col) {
            for row in grid.iter_mut() {
                let beside = row.remove(col + 1);
                row[col].push_str(&beside);
            }
        }
        col += 1;
    }
}

fn unbroken_runs<'p>(row: &[&'p TextPiece<'p>], size: f64) -> Vec<Vec<&'p TextPiece<'p>>> {
    let mut pieces = row.to_vec();
    pieces.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    let mut runs: Vec<Vec<&TextPiece>> = Vec::new();
    let mut reach = f64::MIN;
    for piece in pieces {
        match runs.last_mut() {
            Some(run) if piece.bbox.0 - reach < size * MIN_ALIGNED_GUTTER_EM => run.push(piece),
            _ => runs.push(vec![piece]),
        }
        reach = reach.max(piece.bbox.2);
    }
    runs
}

fn is_numbered_caption(row: &[&TextPiece], size: f64) -> bool {
    let text = cell_text(row.to_vec());
    let numbered = text
        .split_whitespace()
        .nth(1)
        .is_some_and(|label| label.starts_with(|ch: char| ch.is_ascii_digit()));
    numbered
        && text.starts_with(char::is_uppercase)
        && opens_a_caption(&text)
        && cell_starts(row, size).len() == 1
}

fn join_wrapped_rows(grid: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let labelled = grid
        .iter()
        .filter(|row| row.first().is_some_and(|cell| !cell.is_empty()))
        .count();
    if labelled * 2 <= grid.len() {
        return grid;
    }
    let mut joined: Vec<Vec<String>> = Vec::with_capacity(grid.len());
    for row in grid {
        let wraps = joined.len() > 1
            && joined.last().is_some_and(|above: &Vec<String>| {
                row.first().is_some_and(String::is_empty)
                    && filled(&row) > 0
                    && 2 * filled(&row) <= filled(above)
                    && row
                        .iter()
                        .zip(above)
                        .all(|(cell, above)| cell.is_empty() || !above.is_empty())
            });
        match joined.last_mut() {
            Some(above) if wraps => {
                for (target, cell) in above.iter_mut().zip(row) {
                    if cell.is_empty() {
                        continue;
                    }
                    if !target.ends_with(['-', '\u{2010}']) {
                        target.push(' ');
                    }
                    target.push_str(&cell);
                }
            }
            _ => joined.push(row),
        }
    }
    joined
}

fn text_rows<'p>(mut pieces: Vec<&'p TextPiece<'p>>) -> Vec<Vec<&'p TextPiece<'p>>> {
    pieces.sort_by(|a, b| center(a.bbox).1.total_cmp(&center(b.bbox).1));
    let mut lines: Vec<Vec<&TextPiece>> = Vec::new();
    for piece in pieces {
        match lines.last_mut() {
            Some(line) if same_line(line[0], piece) => line.push(piece),
            _ => lines.push(vec![piece]),
        }
    }
    join_script_lines(&mut lines);
    let mut rows: Vec<Vec<&TextPiece>> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let taken = match &lines[index..] {
            [above, middle, below, ..] if centered_between(above, middle, below) => 3,
            _ => 1,
        };
        rows.push(lines[index..index + taken].concat());
        index += taken;
    }
    rows
}

fn join_script_lines(lines: &mut Vec<Vec<&TextPiece>>) {
    let mut index = 0;
    while index < lines.len() {
        let marks = &lines[index];
        let host = [index.checked_sub(1), Some(index + 1)]
            .into_iter()
            .flatten()
            .filter(|&host| host < lines.len() && marks.iter().any(|mark| is_visible(mark)))
            .find(|&host| {
                marks.iter().filter(|mark| is_visible(mark)).all(|mark| {
                    lines[host]
                        .iter()
                        .any(|text| mark.size < text.size && script_of(mark, text))
                })
            });
        match host {
            Some(host) => {
                let marks = std::mem::take(&mut lines[index]);
                lines[host].extend(marks);
                lines.remove(index);
            }
            None => index += 1,
        }
    }
}

fn centered_between(above: &[&TextPiece], middle: &[&TextPiece], below: &[&TextPiece]) -> bool {
    let middle_of = |line: &[&TextPiece]| {
        let (top, bottom) = row_extent(line);
        (top + bottom) / 2.0
    };
    let height = middle
        .iter()
        .map(|piece| piece.bbox.3 - piece.bbox.1)
        .fold(0.0, f64::max);
    let midway = (middle_of(above) + middle_of(below)) / 2.0;
    let size_of = |line: &[&TextPiece]| line.iter().map(|piece| piece.size).fold(0.0, f64::max);
    let same_size = |line: &[&TextPiece]| {
        (size_of(line) - size_of(middle)).abs() <= size_of(middle) * MAX_CELL_SIZE_DIFFERENCE
    };
    same_size(above)
        && same_size(below)
        && (middle_of(middle) - midway).abs() <= height * MAX_CENTRING_OFFSET
        && interlocks(above, middle)
        && interlocks(middle, below)
        && shares_columns(above, below)
        && !shares_columns(above, middle)
        && !shares_columns(middle, below)
}

fn shares_columns(a: &[&TextPiece], b: &[&TextPiece]) -> bool {
    full_size(a).any(|first| {
        full_size(b).any(|second| first.bbox.0 < second.bbox.2 && second.bbox.0 < first.bbox.2)
    })
}

fn full_size<'l>(line: &'l [&'l TextPiece<'l>]) -> impl Iterator<Item = &'l TextPiece<'l>> {
    let size = line.iter().map(|piece| piece.size).fold(0.0, f64::max);
    line.iter()
        .copied()
        .filter(move |piece| piece.size >= size * SCRIPT_SIZE_SHARE)
}

fn interlocks(above: &[&TextPiece], below: &[&TextPiece]) -> bool {
    let bottom = above
        .iter()
        .map(|piece| piece.bbox.3)
        .fold(f64::MIN, f64::max);
    let top = below
        .iter()
        .map(|piece| piece.bbox.1)
        .fold(f64::MAX, f64::min);
    let height = below
        .iter()
        .map(|piece| piece.bbox.3 - piece.bbox.1)
        .fold(0.0, f64::max);
    bottom - top >= height * INTERLOCKED_LINE_SHARE
}

fn is_visible(piece: &TextPiece) -> bool {
    !piece.text.trim().is_empty()
}

fn form_gutters(rows: &[Vec<&TextPiece>], size: f64) -> Option<Vec<f64>> {
    let (header, body) = rows.split_first()?;
    let mut header: Vec<&TextPiece> = header
        .iter()
        .copied()
        .filter(|piece| is_visible(piece))
        .collect();
    header.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
    let gutters: Vec<f64> = header
        .windows(2)
        .filter(|pair| pair[1].bbox.0 - pair[0].bbox.2 >= size * MIN_FORM_GUTTER_EM)
        .map(|pair| (pair[0].bbox.2 + pair[1].bbox.0) / 2.0)
        .collect();
    let first = *gutters.first()?;
    body.iter()
        .flatten()
        .all(|piece| piece.bbox.2 < first)
        .then_some(gutters)
}

fn body_gutters(rows: &[Vec<&TextPiece>], size: f64) -> Option<Vec<f64>> {
    let mut best = column_gutters(rows, size);
    for header_rows in 1..=MAX_HEADER_ROWS.min(rows.len() - 1) {
        let header = cell_text(rows[header_rows - 1].clone());
        let body = &rows[header_rows..];
        if header.split_whitespace().count() > MAX_SPANNING_HEADER_WORDS
            || (best.is_some() && body.len() < MIN_ALIGNED_ROWS)
        {
            break;
        }
        if let Some(gutters) = column_gutters(body, size) {
            if best.as_ref().is_none_or(|best| gutters.len() > best.len()) {
                best = Some(gutters);
            }
        }
    }
    best
}

fn column_gutters(rows: &[Vec<&TextPiece>], size: f64) -> Option<Vec<f64>> {
    let mut spans: Vec<(f64, f64)> = rows
        .iter()
        .flatten()
        .filter(|piece| is_visible(piece))
        .map(|piece| (piece.bbox.0, piece.bbox.2))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gutters = Vec::new();
    let mut reach = spans.first()?.1;
    for &(start, end) in &spans[1..] {
        let gap = start - reach;
        let wide = gap >= size * MIN_GUTTER_EM;
        if wide || gap >= size * MIN_ALIGNED_GUTTER_EM && starts_a_column(rows, start) {
            gutters.push((reach + start) / 2.0);
        }
        reach = reach.max(end);
    }
    (!gutters.is_empty()).then_some(gutters)
}

fn starts_a_column(rows: &[Vec<&TextPiece>], left: f64) -> bool {
    let first_pieces: Vec<&TextPiece> = rows
        .iter()
        .filter_map(|row| {
            row.iter()
                .copied()
                .filter(|piece| is_visible(piece) && piece.bbox.0 >= left - SNAP)
                .min_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0))
        })
        .filter(|piece| !piece.monospace)
        .collect();
    let figures: Vec<Bbox> = first_pieces
        .iter()
        .filter(|piece| is_numeric_cell(piece.text.trim()))
        .map(|piece| piece.bbox)
        .collect();
    let fills_enough_rows = |aligned: usize| {
        aligned >= MIN_ALIGNED_ROWS && aligned as f64 >= rows.len() as f64 * MIN_ALIGNED_ROW_SHARE
    };
    let starts_here = |start: f64| (start - left).abs() <= SNAP;
    let figures_share = |edge: fn(Bbox) -> f64| {
        let mut edges: Vec<f64> = figures.iter().copied().map(edge).collect();
        edges.sort_by(f64::total_cmp);
        let Some(&median) = edges.get(edges.len() / 2) else {
            return false;
        };
        let aligned: Vec<&Bbox> = figures
            .iter()
            .filter(|&&figure| (edge(figure) - median).abs() <= SNAP)
            .collect();
        fills_enough_rows(aligned.len()) && aligned.iter().any(|figure| starts_here(figure.0))
    };
    let starting_here = first_pieces
        .iter()
        .filter(|piece| starts_here(piece.bbox.0))
        .count();
    fills_enough_rows(starting_here)
        || figures_share(|bbox| bbox.2)
        || figures_share(|bbox| center(bbox).0)
}

fn text_size<'p>(pieces: impl Iterator<Item = &'p TextPiece<'p>>) -> Option<f64> {
    let mut sized: Vec<(f64, usize)> = pieces
        .map(|piece| (piece.size, piece.text.chars().count()))
        .filter(|&(_, chars)| chars > 0)
        .collect();
    sized.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sized.iter().map(|&(_, chars)| chars).sum::<usize>() / 2;
    let mut seen = 0;
    sized
        .into_iter()
        .find(|&(_, chars)| {
            seen += chars;
            seen > half
        })
        .map(|(size, _)| size)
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

fn detect_in<'s>(
    segments: impl IntoIterator<Item = &'s Segment>,
    page_top: f64,
    page_area: Option<Bbox>,
    pieces: &[TextPiece],
    max_cell_words: Option<usize>,
) -> Vec<NativeTable> {
    let (horizontal, vertical) = rulings(segments, page_top);
    let Some(body_size) = text_size(pieces.iter()) else {
        return Vec::new();
    };
    if horizontal.len() < 2
        || vertical.len() < 2
        || horizontal.len() * vertical.len() > MAX_INTERSECTION_TESTS
    {
        return Vec::new();
    }
    grid_tables(&horizontal, &vertical, pieces)
        .into_iter()
        .filter(|table| on_the_page(table, page_area))
        .filter(|table| set_at_reading_size(table, pieces, body_size, MIN_TABLE_TEXT_RATIO))
        .filter(|table| max_cell_words.is_none() || columns(table) >= 2)
        .filter(|table| {
            max_cell_words.is_none_or(|limit| {
                table
                    .cells
                    .iter()
                    .flatten()
                    .all(|cell| cell.split_whitespace().count() <= limit)
            })
        })
        .collect()
}

fn grid_tables(
    horizontal: &[Ruling],
    vertical: &[Ruling],
    pieces: &[TextPiece],
) -> Vec<NativeTable> {
    let extended: Vec<NativeTable> = connected_grids(horizontal, vertical)
        .into_iter()
        .filter_map(|(hs, vs)| grid_table(&hs, &vs, pieces, true))
        .collect();
    let bounds = |table: &NativeTable| table.bbox.unwrap_or_default();
    let crossing: Vec<NativeTable> = grids_of(horizontal, vertical, false)
        .into_iter()
        .filter_map(|(hs, vs)| table_from_grid(&hs, &vs, pieces))
        .filter(|table| {
            !extended
                .iter()
                .any(|kept| overlaps(bounds(kept), bounds(table)))
        })
        .collect();
    extended.into_iter().chain(crossing).collect()
}

fn rulings<'s>(
    segments: impl IntoIterator<Item = &'s Segment>,
    page_top: f64,
) -> (Vec<Ruling>, Vec<Ruling>) {
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for segment in segments {
        let (x0, y0) = (segment.from.0, page_top - segment.from.1);
        let (x1, y1) = (segment.to.0, page_top - segment.to.1);
        let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
        if dy <= AXIS_TOLERANCE && dx >= MIN_RULING_LENGTH {
            horizontal.push(Ruling {
                pos: (y0 + y1) / 2.0,
                start: x0.min(x1),
                end: x0.max(x1),
            });
        } else if dx <= AXIS_TOLERANCE && dy >= MIN_RULING_LENGTH {
            vertical.push(Ruling {
                pos: (x0 + x1) / 2.0,
                start: y0.min(y1),
                end: y0.max(y1),
            });
        }
    }
    (merge_collinear(horizontal), merge_collinear(vertical))
}

fn merge_collinear(mut rulings: Vec<Ruling>) -> Vec<Ruling> {
    rulings.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut merged = Vec::with_capacity(rulings.len());
    let mut rest = rulings.as_mut_slice();
    while let Some(first) = rest.first() {
        let anchor = first.pos;
        let len = rest
            .iter()
            .position(|ruling| ruling.pos - anchor > SNAP)
            .unwrap_or(rest.len());
        let (group, tail) = rest.split_at_mut(len);
        group.sort_by(|a, b| a.start.total_cmp(&b.start));
        let pos = group.iter().map(|ruling| ruling.pos).sum::<f64>() / group.len() as f64;
        let mut current: Option<Ruling> = None;
        for ruling in group.iter() {
            match current.as_mut() {
                Some(open) if ruling.start <= open.end + JOIN_GAP => {
                    open.end = open.end.max(ruling.end);
                }
                _ => {
                    merged.extend(current.take());
                    current = Some(Ruling {
                        pos,
                        start: ruling.start,
                        end: ruling.end,
                    });
                }
            }
        }
        merged.extend(current);
        rest = tail;
    }
    merged
}

fn connected_grids(horizontal: &[Ruling], vertical: &[Ruling]) -> Vec<(Vec<Ruling>, Vec<Ruling>)> {
    grids_of(horizontal, vertical, true)
}

fn grids_of(
    horizontal: &[Ruling],
    vertical: &[Ruling],
    join_column_rules: bool,
) -> Vec<(Vec<Ruling>, Vec<Ruling>)> {
    let mut parent: Vec<usize> = (0..horizontal.len() + vertical.len()).collect();
    let mut crossed = vec![false; vertical.len()];
    for (h_index, h) in horizontal.iter().enumerate() {
        for (v_index, v) in vertical.iter().enumerate() {
            if h.covers(v.pos) && v.covers(h.pos) {
                crossed[v_index] = true;
                let a = root(&mut parent, h_index);
                let b = root(&mut parent, horizontal.len() + v_index);
                parent[a] = b;
            }
        }
    }
    let mut by_extent: Vec<usize> = (0..vertical.len()).collect();
    by_extent.sort_by(|&a, &b| vertical[a].start.total_cmp(&vertical[b].start));
    let mut tests = 0usize;
    for (rank, &a) in by_extent.iter().enumerate().filter(|_| join_column_rules) {
        for &b in &by_extent[rank + 1..] {
            tests += 1;
            if vertical[b].start - vertical[a].start > SNAP || tests > MAX_INTERSECTION_TESTS {
                break;
            }
            if !(crossed[a] && crossed[b]) && (vertical[a].end - vertical[b].end).abs() <= SNAP {
                let ra = root(&mut parent, horizontal.len() + a);
                let rb = root(&mut parent, horizontal.len() + b);
                parent[ra] = rb;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, (Vec<Ruling>, Vec<Ruling>)> =
        std::collections::BTreeMap::new();
    for (index, h) in horizontal.iter().enumerate() {
        let key = root(&mut parent, index);
        groups.entry(key).or_default().0.push(*h);
    }
    for (index, v) in vertical.iter().enumerate() {
        let key = root(&mut parent, horizontal.len() + index);
        groups.entry(key).or_default().1.push(*v);
    }
    groups
        .into_values()
        .filter(|(hs, vs)| hs.len() >= 2 && vs.len() >= 2)
        .collect()
}

fn root(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        parent[node] = parent[parent[node]];
        node = parent[node];
    }
    node
}

fn boundaries(rulings: &[Ruling]) -> Vec<f64> {
    let mut positions: Vec<f64> = rulings.iter().map(|ruling| ruling.pos).collect();
    positions.sort_by(f64::total_cmp);
    positions.dedup_by(|next, kept| *next - *kept <= SNAP);
    positions
}

fn table_from_grid(hs: &[Ruling], vs: &[Ruling], pieces: &[TextPiece]) -> Option<NativeTable> {
    grid_table(hs, vs, pieces, false)
}

fn grid_table(
    hs: &[Ruling],
    vs: &[Ruling],
    pieces: &[TextPiece],
    anchored_only: bool,
) -> Option<NativeTable> {
    let mut xs = boundaries(vs);
    let mut ys = boundaries(hs);
    if xs.len() < 2 || ys.len() < 2 {
        return None;
    }
    extend_to_crossing_rulings(&mut ys, vs);
    extend_to_crossing_rulings(&mut xs, hs);
    let one_column = xs.len() == 2
        && ys.len() > MIN_LIST_ROWS
        && ys
            .iter()
            .all(|&y| has_ruling(hs, y, xs[0] + TOUCH) && has_ruling(hs, y, xs[1] - TOUCH));
    if (xs.len() < MIN_BOUNDARIES && !one_column) || ys.len() < MIN_BOUNDARIES {
        return None;
    }
    let bbox = (
        xs[0] - TEXT_MARGIN,
        ys[0] - TEXT_MARGIN,
        xs[xs.len() - 1] + TEXT_MARGIN,
        ys[ys.len() - 1] + TEXT_MARGIN,
    );
    let rows = ys.len() - 1;
    let cols = xs.len() - 1;
    let label_rules_only = cols >= MIN_ANCHORED_COLUMNS
        && ys[1..ys.len() - 1].iter().all(|&y| {
            has_ruling(hs, y, (xs[0] + xs[1]) / 2.0)
                && !has_ruling(hs, y, (xs[cols - 1] + xs[cols]) / 2.0)
        });
    let mut by_own_line: Vec<(usize, &TextPiece)> = Vec::new();
    let mut cells: Vec<Vec<Vec<&TextPiece>>> = vec![vec![Vec::new(); cols]; rows];
    let mut placed = 0usize;
    let mut crossing = 0usize;
    for piece in pieces {
        let (cx, cy) = center(piece.bbox);
        if cx < bbox.0 || cx > bbox.2 || cy < bbox.1 || cy > bbox.3 {
            continue;
        }
        placed += 1;
        let runs_across_a_border = xs[1..xs.len() - 1].iter().any(|&x| {
            piece.bbox.0 < x - TOUCH && piece.bbox.2 > x + TOUCH && has_ruling(vs, x, cy)
        });
        if runs_across_a_border {
            crossing += 1;
        }
        let mut own_col = band(&xs, cx);
        while own_col > 0 && !has_ruling(vs, xs[own_col], cy) {
            own_col -= 1;
        }
        by_own_line.push((own_col, piece));
        let mut col = band(&xs, cx);
        let mut row = band(&ys, cy);
        let row_mid = (ys[row] + ys[row + 1]) / 2.0;
        while col > 0 && !has_ruling(vs, xs[col], row_mid) {
            col -= 1;
        }
        let col_mid = (xs[col] + xs[col + 1]) / 2.0;
        while row > 0 && !has_ruling(hs, ys[row], col_mid) {
            row -= 1;
        }
        cells[row][col].push(piece);
    }
    let ruled_bands = cells
        .iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .count();
    let single_lines = cells
        .iter()
        .flatten()
        .all(|cell| line_centers(cell).len() <= 1 && cell.iter().all(|piece| !piece.monospace));
    let anchored = label_rules_only
        .then(|| rows_anchored_on_values(&by_own_line, &ys[1..ys.len() - 1], cols))
        .flatten();
    if anchored_only && anchored.is_none() {
        return None;
    }
    let (cells, split_cells): (Cells, Cells) = match anchored {
        Some(rows) => (rows.clone(), rows),
        None => {
            let split = cells
                .iter()
                .cloned()
                .flat_map(|row| split_unruled_rows(row, ruled_bands))
                .collect();
            (cells, split)
        }
    };
    let stray_divider: Vec<bool> = xs[..cols]
        .iter()
        .map(|&x| {
            let ruled_rows = ys
                .windows(2)
                .filter(|row| has_ruling(vs, x, (row[0] + row[1]) / 2.0))
                .count();
            rows >= MIN_ROWS_TO_JOIN_COLUMNS
                && ruled_rows as f64 <= rows as f64 * MAX_STRAY_DIVIDER_SHARE
        })
        .collect();
    let grid = text_grid(cells, &vec![false; cols]);
    let joined = text_grid(split_cells, &stray_divider);
    let columns = grid.first().map_or(0, Vec::len);
    let cells_total = grid.len() * columns;
    let filled = grid
        .iter()
        .flatten()
        .filter(|cell| !cell.is_empty())
        .count();
    let occupied = filled as f64 >= MIN_OCCUPANCY * cells_total as f64;
    let multi_cell_rows = grid
        .iter()
        .filter(|row| row.iter().filter(|cell| !cell.is_empty()).count() >= 2)
        .count();
    let fullest_column = (0..columns)
        .map(|col| grid.iter().filter(|row| !row[col].is_empty()).count())
        .max()
        .unwrap_or(0);
    let columns_are_real = multi_cell_rows * 4 >= grid.len() || fullest_column * 3 > grid.len() * 2;
    let cells_hold_the_text = crossing as f64 <= placed as f64 * MAX_CROSSING_SHARE;
    let lists_short_lines = one_column
        && single_lines
        && grid.len() >= MIN_LIST_ROWS
        && grid
            .iter()
            .flatten()
            .all(|cell| !cell.is_empty() && cell.split_whitespace().count() <= MAX_LIST_CELL_WORDS);
    let shaped = joined.first().is_some_and(|row| row.len() >= 2) || lists_short_lines;
    (cells_hold_the_text && columns_are_real && grid.len() >= 2 && shaped && occupied).then_some(
        NativeTable {
            bbox: Some(bbox),
            cells: joined,
            score: 1.0,
            table_type: "ruled",
        },
    )
}

fn text_grid(cells: Cells, stray_divider: &[bool]) -> Vec<Vec<String>> {
    let grid: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect();
    let never_beside = |left: &[usize], right: &[usize]| {
        let filled =
            |row: &[String], group: &[usize]| group.iter().any(|&col| !row[col].is_empty());
        !grid
            .iter()
            .any(|row| filled(row, left) && filled(row, right))
    };
    let mut columns: Vec<Vec<usize>> = Vec::new();
    let mut ruled_apart = false;
    for (col, &stray_divider) in stray_divider.iter().enumerate() {
        ruled_apart |= !stray_divider;
        if grid.iter().all(|row| row[col].is_empty()) {
            continue;
        }
        let joins = !ruled_apart
            && match columns.as_slice() {
                [.., outer, group] => never_beside(group, &[col]) && !never_beside(outer, group),
                [group] => never_beside(group, &[col]),
                [] => false,
            };
        match columns.last_mut() {
            Some(group) if joins => group.push(col),
            _ => columns.push(vec![col]),
        }
        ruled_apart = false;
    }
    grid.iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .map(|row| {
            columns
                .iter()
                .map(|group| group.iter().map(|&col| row[col].as_str()).collect())
                .collect()
        })
        .collect()
}

type Cells<'p> = Vec<Vec<Vec<&'p TextPiece<'p>>>>;

fn rows_anchored_on_values<'p>(
    pieces: &[(usize, &'p TextPiece<'p>)],
    sections: &[f64],
    cols: usize,
) -> Option<Cells<'p>> {
    let key = pieces.iter().map(|&(col, _)| col).min()?;
    let lines_of = |in_key: bool| {
        let chosen: Vec<&TextPiece> = pieces
            .iter()
            .filter(|&&(col, _)| (col == key) == in_key)
            .map(|&(_, piece)| piece)
            .collect();
        line_centers(&chosen)
    };
    let anchors = lines_of(false);
    let key_lines = lines_of(true);
    if anchors.len() < MIN_ANCHORED_ROWS {
        return None;
    }
    let aligned = |(y, height): (f64, f64), (other, other_height): (f64, f64)| {
        (y - other).abs() <= height.min(other_height) / 2.0
    };
    let section = |y: f64| sections.partition_point(|&rule| rule <= y);
    let mut slot: Vec<Option<usize>> = key_lines
        .iter()
        .map(|&line| anchors.iter().position(|&anchor| aligned(line, anchor)))
        .collect();
    for part in 0..=sections.len() {
        let in_part: Vec<usize> = (0..key_lines.len())
            .filter(|&index| section(key_lines[index].0) == part)
            .collect();
        let Some(&first) = in_part.first() else {
            continue;
        };
        let anchors_in_part = |y: f64, below: bool| {
            anchors.iter().enumerate().filter(move |&(_, &(at, _))| {
                section(at) == part && if below { at > y } else { at < y }
            })
        };
        let bottom_aligned =
            slot[first].is_none() && anchors_in_part(key_lines[first].0, true).next().is_some();
        for &index in &in_part {
            if slot[index].is_none() {
                let y = key_lines[index].0;
                slot[index] = if bottom_aligned {
                    anchors_in_part(y, true).next()
                } else {
                    anchors_in_part(y, false).next_back()
                }
                .map(|(anchor, _)| anchor);
            }
        }
    }
    let keyed: Vec<bool> = (0..anchors.len())
        .map(|anchor| slot.contains(&Some(anchor)))
        .collect();
    let mut target: Vec<usize> = (0..anchors.len()).collect();
    for anchor in 1..anchors.len() {
        if !keyed[anchor] && section(anchors[anchor].0) == section(anchors[anchor - 1].0) {
            target[anchor] = target[anchor - 1];
        }
    }
    let mut row_of_key: Vec<usize> = Vec::with_capacity(key_lines.len());
    let mut rows: Vec<f64> = anchors.iter().map(|&(y, _)| y).collect();
    for (index, assigned) in slot.iter().enumerate() {
        let row = match assigned {
            Some(anchor) => target[*anchor],
            None if index > 0
                && slot[index - 1].is_none()
                && section(key_lines[index].0) == section(key_lines[index - 1].0) =>
            {
                row_of_key[index - 1]
            }
            None => {
                rows.push(key_lines[index].0);
                rows.len() - 1
            }
        };
        row_of_key.push(row);
    }
    let nearest = |lines: &[(f64, f64)], y: f64| {
        (0..lines.len()).min_by(|&a, &b| (lines[a].0 - y).abs().total_cmp(&(lines[b].0 - y).abs()))
    };
    let mut cells: Cells<'p> = vec![vec![Vec::new(); cols]; rows.len()];
    for &(col, piece) in pieces {
        let y = center(piece.bbox).1;
        let row = if col == key {
            row_of_key[nearest(&key_lines, y)?]
        } else {
            target[nearest(&anchors, y)?]
        };
        cells[row][col].push(piece);
    }
    let filled = |row: &Vec<Vec<&TextPiece>>| row.iter().filter(|cell| !cell.is_empty()).count();
    let valued: Vec<usize> = (0..anchors.len())
        .filter(|&anchor| target[anchor] == anchor)
        .map(|anchor| filled(&cells[anchor]))
        .collect();
    let dense = valued
        .iter()
        .filter(|&&count| count >= MIN_ANCHORED_COLUMNS)
        .count();
    if dense < MIN_ANCHORED_ROWS || dense * 2 < valued.len() {
        return None;
    }
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| rows[a].total_cmp(&rows[b]));
    Some(
        order
            .into_iter()
            .map(|row| std::mem::take(&mut cells[row]))
            .filter(|row| row.iter().any(|cell| !cell.is_empty()))
            .collect(),
    )
}

fn split_unruled_rows<'p>(
    row: Vec<Vec<&'p TextPiece<'p>>>,
    ruled_bands: usize,
) -> Vec<Vec<Vec<&'p TextPiece<'p>>>> {
    let Some(key) = row.iter().position(|cell| !cell.is_empty()) else {
        return vec![row];
    };
    let starts = line_centers(&row[key]);
    let other_columns: Vec<Vec<(f64, f64)>> = row
        .iter()
        .enumerate()
        .filter(|&(col, cell)| col != key && !cell.is_empty())
        .map(|(_, cell)| line_centers(cell))
        .collect();
    let each_start_is_shared = !other_columns.is_empty()
        && starts.iter().all(|&(start, height)| {
            other_columns.iter().all(|lines| {
                lines.iter().any(|&(other, other_height)| {
                    (other - start).abs() <= height.min(other_height) / 2.0
                })
            })
        });
    if starts.len() < 2 || starts.len() <= ruled_bands || !each_start_is_shared {
        return vec![row];
    }
    let mut rows = vec![vec![Vec::new(); row.len()]; starts.len()];
    for (col, cell) in row.into_iter().enumerate() {
        for piece in cell {
            let (y, height) = (center(piece.bbox).1, piece_height(piece));
            let index = starts
                .partition_point(|&(start, _)| start <= y + height / 2.0)
                .saturating_sub(1);
            rows[index][col].push(piece);
        }
    }
    rows
}

fn line_centers(pieces: &[&TextPiece]) -> Vec<(f64, f64)> {
    let mut sorted: Vec<&TextPiece> = pieces.to_vec();
    sorted.sort_by(|a, b| center(a.bbox).1.total_cmp(&center(b.bbox).1));
    let mut lines: Vec<&TextPiece> = Vec::new();
    for piece in sorted {
        if lines.last().is_none_or(|first| !same_line(first, piece)) {
            lines.push(piece);
        }
    }
    lines
        .into_iter()
        .map(|piece| (center(piece.bbox).1, piece_height(piece)))
        .collect()
}

fn piece_height(piece: &TextPiece) -> f64 {
    piece.bbox.3 - piece.bbox.1
}

fn extend_to_crossing_rulings(boundaries: &mut Vec<f64>, crossing: &[Ruling]) {
    let first = crossing
        .iter()
        .map(|ruling| ruling.start)
        .fold(f64::MAX, f64::min);
    let last = crossing
        .iter()
        .map(|ruling| ruling.end)
        .fold(f64::MIN, f64::max);
    if first < boundaries[0] - SNAP {
        boundaries.insert(0, first);
    }
    if last > boundaries[boundaries.len() - 1] + SNAP {
        boundaries.push(last);
    }
}

fn band(boundaries: &[f64], at: f64) -> usize {
    boundaries[1..boundaries.len() - 1]
        .partition_point(|&boundary| boundary <= at)
        .min(boundaries.len() - 2)
}

fn has_ruling(rulings: &[Ruling], pos: f64, across: f64) -> bool {
    rulings
        .iter()
        .any(|ruling| (ruling.pos - pos).abs() <= SNAP && ruling.covers(across))
}

fn center(bbox: Bbox) -> Point {
    ((bbox.0 + bbox.2) / 2.0, (bbox.1 + bbox.3) / 2.0)
}

fn cell_text(mut pieces: Vec<&TextPiece>) -> String {
    pieces.sort_by(|a, b| {
        center(a.bbox)
            .1
            .total_cmp(&center(b.bbox).1)
            .then(a.bbox.0.total_cmp(&b.bbox.0))
    });
    let mut lines: Vec<Vec<&TextPiece>> = Vec::new();
    for piece in pieces {
        match lines.last_mut() {
            Some(line)
                if same_line(line[0], piece)
                    || line.iter().any(|other| script_of(other, piece)) =>
            {
                line.push(piece)
            }
            _ => lines.push(vec![piece]),
        }
    }
    let mut text = String::new();
    for mut line in lines {
        line.sort_by(|a, b| a.bbox.0.total_cmp(&b.bbox.0));
        let word_gaps = WordGaps::new(
            line[0].size,
            line.windows(2).map(|pair| pair[1].bbox.0 - pair[0].bbox.2),
        );
        let mut previous: Option<&TextPiece> = None;
        for piece in line {
            let separate = match previous {
                Some(previous) => {
                    word_gaps.separates(piece.bbox.0 - previous.bbox.2, &text, piece.text)
                }
                None if text.ends_with(['-', '\u{2010}', '\u{AD}']) => {
                    text.push('\n');
                    false
                }
                None => !text.is_empty(),
            };
            if separate {
                text.push(' ');
            }
            text.push_str(piece.text);
            previous = Some(piece);
        }
    }
    text.split('\n')
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

fn same_line(a: &TextPiece, b: &TextPiece) -> bool {
    let height = (a.bbox.3 - a.bbox.1).min(b.bbox.3 - b.bbox.1);
    (center(a.bbox).1 - center(b.bbox).1).abs() <= height / 2.0
}

fn script_of(a: &TextPiece, b: &TextPiece) -> bool {
    let (small, large) = if a.size < b.size { (a, b) } else { (b, a) };
    let gap = small.bbox.0 - large.bbox.2;
    small.size <= large.size * SCRIPT_MAX_SIZE_RATIO
        && small.bbox.1 < large.bbox.3
        && small.bbox.3 > large.bbox.1
        && (-SCRIPT_GAP_EM..=SCRIPT_GAP_EM).contains(&(gap / large.size))
}

const SCRIPT_GAP_EM: f64 = 0.15;

#[cfg(test)]
mod tests;
