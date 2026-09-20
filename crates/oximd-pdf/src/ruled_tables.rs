use crate::extract::WordGaps;
use crate::tables::NativeTable;
use oximd_core::SCRIPT_MAX_SIZE_RATIO;

pub(crate) type Bbox = (f64, f64, f64, f64);
type Point = (f64, f64);

const AXIS_TOLERANCE: f64 = 1.0;
const MIN_RULING_LENGTH: f64 = 3.0;
const THIN_FILL: f64 = 3.0;
const SNAP: f64 = 2.0;
const JOIN_GAP: f64 = 2.0;
const TOUCH: f64 = 2.5;
const TEXT_MARGIN: f64 = 2.0;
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
        if table.table_type == "ruled" {
            extend_with_header_above(table, &rows);
        }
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
        .filter(|row| {
            row.iter()
                .any(|piece| piece.bbox.0 < bbox.2 && bbox.0 < piece.bbox.2)
        })
        .rev();
    let Some(row) = above.next() else {
        return;
    };
    let (top, bottom) = row_extent(row);
    let size = text_size(row.iter().copied()).unwrap_or_default();
    let alone = above
        .next()
        .is_none_or(|earlier| top - row_extent(earlier).1 > size * MAX_ALIGNED_ROW_GAP_EM);
    if bbox.1 - bottom > size * MAX_ALIGNED_ROW_GAP_EM || !alone {
        return;
    }
    let Some(cells) = row_cells(row, bbox, &gutters) else {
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
            table
                .bbox
                .is_some_and(|bbox| bbox.1 - SNAP <= top.pos && top.pos <= bbox.3 + SNAP)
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
            if let Some(table) = band_table(top, bottom, header_ruled_off, pieces, page_pieces) {
                tables.push(table);
                break;
            }
        }
    }
    tables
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
    (0..columns).any(|col| {
        let entries: Vec<&str> = grid
            .iter()
            .map(|row| row[col].trim())
            .filter(|cell| !cell.is_empty())
            .collect();
        let pages: Option<Vec<u32>> = entries
            .iter()
            .map(|cell| {
                (cell.len() <= MAX_PAGE_NUMBER_DIGITS)
                    .then(|| cell.parse().ok())
                    .flatten()
            })
            .collect();
        entries.len() >= MIN_PAGE_REFERENCES
            && pages.is_some_and(|pages| pages.windows(2).all(|pair| pair[0] <= pair[1]))
    })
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
        if end - start < MIN_ALIGNED_TABLE_ROWS || shares_a_page_gutter(&sized, start, end, follows)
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

fn shares_a_page_gutter(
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
            && inner_starts
                .iter()
                .any(|&inner| (inner - starts[1]).abs() <= SNAP)
    })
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
    let gutters = body_gutters(&rows, size).or_else(|| {
        header_ruled_off
            .then(|| form_gutters(&rows, size))
            .flatten()
    })?;
    let grid: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let mut cells: Vec<Vec<&TextPiece>> = vec![Vec::new(); gutters.len() + 1];
            for &piece in row {
                cells[gutters.partition_point(|&gutter| gutter < center(piece.bbox).0)].push(piece);
            }
            cells.into_iter().map(cell_text).collect()
        })
        .collect();
    let filled: Vec<usize> = grid
        .iter()
        .flatten()
        .filter(|cell| !cell.is_empty())
        .map(|cell| cell.split_whitespace().count())
        .collect();
    let columns = gutters.len() + 1;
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
    let aligned = rows
        .iter()
        .filter(|row| {
            row.iter().any(|piece| {
                is_visible(piece) && !piece.monospace && (piece.bbox.0 - left).abs() <= SNAP
            })
        })
        .count();
    aligned >= MIN_ALIGNED_ROWS && aligned as f64 >= rows.len() as f64 * MIN_ALIGNED_ROW_SHARE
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
    let grid = text_grid(cells, cols);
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
    let shaped = columns >= 2 || lists_short_lines;
    (cells_hold_the_text && columns_are_real && grid.len() >= 2 && shaped && occupied).then(|| {
        NativeTable {
            bbox: Some(bbox),
            cells: text_grid(split_cells, cols),
            score: 1.0,
            table_type: "ruled",
        }
    })
}

fn text_grid(cells: Vec<Vec<Vec<&TextPiece>>>, cols: usize) -> Vec<Vec<String>> {
    let grid: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect();
    let keep_cols: Vec<usize> = (0..cols)
        .filter(|&col| grid.iter().any(|row| !row[col].is_empty()))
        .collect();
    grid.into_iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .map(|row| keep_cols.iter().map(|&col| row[col].clone()).collect())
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
mod tests {
    use super::*;

    fn circle(paths: &mut PathCollector, x: f64, y: f64) {
        paths.move_to((x + 2.0, y));
        paths.curve_to((x, y + 2.0));
        paths.curve_to((x - 2.0, y));
        paths.curve_to((x, y - 2.0));
        paths.curve_to((x + 2.0, y));
        paths.fill();
    }

    #[test]
    fn a_page_with_more_dots_than_a_list_could_have_offers_none_as_bullets() {
        let mut list = PathCollector::default();
        for row in 0..3_i32 {
            circle(&mut list, 80.0, 700.0 - 16.0 * f64::from(row));
        }
        assert_eq!(list.bullet_candidates().len(), 3);

        let mut chart = PathCollector::default();
        for point in 0..2000_i32 {
            circle(
                &mut chart,
                f64::from(point % 50) * 6.0,
                f64::from(point / 50) * 6.0,
            );
        }
        assert!(chart.bullet_candidates().is_empty());
    }

    fn sized(text: &str, bbox: Bbox, size: f64) -> TextPiece<'_> {
        TextPiece {
            bbox,
            text,
            size,
            monospace: false,
        }
    }

    #[test]
    fn a_superscript_sorted_before_its_letter_still_joins_it() {
        let pieces = [
            sized("E = mc", (100.0, 100.0, 130.0, 110.0), 10.0),
            sized("2", (130.0, 97.0, 133.0, 103.0), 6.0),
        ];
        assert_eq!(cell_text(pieces.iter().collect()), "E = mc2");
    }

    #[test]
    fn subscripts_in_a_cell_stay_with_their_letters() {
        let pieces = [
            sized("x", (208.5, 158.4, 213.0, 167.4), 9.0),
            sized("00", (213.0, 163.4, 221.0, 170.0), 6.6),
            sized("y", (226.0, 158.4, 230.5, 167.4), 9.0),
            sized("00", (230.5, 163.4, 238.4, 170.0), 6.6),
            sized("New patch", (208.5, 171.5, 250.0, 180.5), 9.0),
        ];
        assert_eq!(cell_text(pieces.iter().collect()), "x00 y00 New patch");
    }

    fn ruling(pos: f64, start: f64, end: f64) -> Ruling {
        Ruling { pos, start, end }
    }

    fn spans(rulings: &[Ruling]) -> Vec<(f64, f64)> {
        rulings.iter().map(|r| (r.start, r.end)).collect()
    }

    #[test]
    fn nearly_collinear_rulings_merge_regardless_of_order() {
        let merged = merge_collinear(vec![
            ruling(100.0, 300.0, 360.0),
            ruling(100.0, 200.0, 230.0),
            ruling(100.4, 150.0, 360.0),
        ]);
        assert_eq!(spans(&merged), vec![(150.0, 360.0)]);
    }

    #[test]
    fn separate_runs_on_one_line_stay_separate() {
        let merged = merge_collinear(vec![ruling(50.0, 0.0, 40.0), ruling(50.0, 80.0, 120.0)]);
        assert_eq!(spans(&merged), vec![(0.0, 40.0), (80.0, 120.0)]);
    }

    fn piece(text: &str, x: f64, y: f64) -> TextPiece<'_> {
        let width = text.chars().count() as f64 * 5.0;
        TextPiece {
            bbox: (x, y, x + width, y + 10.0),
            text,
            size: 10.0,
            monospace: false,
        }
    }

    fn with_prose_below(mut pieces: Vec<TextPiece<'static>>) -> Vec<TextPiece<'static>> {
        for line in 0..24 {
            pieces.push(piece(
                "plain running text of the page",
                50.0,
                220.0 + 14.0 * line as f64,
            ));
        }
        pieces
    }

    fn grid_pieces(rows: &[[&'static str; 4]], top: f64) -> Vec<TextPiece<'static>> {
        rows.iter()
            .enumerate()
            .flat_map(|(row, cells)| {
                let y = top + 14.0 * row as f64;
                cells
                    .iter()
                    .zip([50.0, 120.0, 190.0, 260.0])
                    .map(move |(text, x)| piece(text, x, y))
            })
            .collect()
    }

    #[test]
    fn rows_aligned_in_columns_without_rules_are_a_table() {
        let pieces = with_prose_below(grid_pieces(
            &[
                ["Model", "Alpha", "Beta", "Gamma"],
                ["first", "0.12", "0.54", "1.30"],
                ["second", "0.08", "0.61", "1.12"],
                ["third", "0.15", "0.47", "1.41"],
                ["fourth", "0.11", "0.58", "1.25"],
            ],
            60.0,
        ));
        let tables = aligned_tables(&pieces);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells.len(), 5);
        assert_eq!(tables[0].cells[2], ["second", "0.08", "0.61", "1.12"]);
    }

    #[test]
    fn three_columns_of_running_text_are_not_a_table() {
        let line = "words that keep running on";
        let pieces = with_prose_below(
            (0..6)
                .flat_map(|row| {
                    let y = 60.0 + 14.0 * row as f64;
                    [
                        piece(line, 40.0, y),
                        piece(line, 200.0, y),
                        piece(line, 360.0, y),
                    ]
                })
                .collect(),
        );
        assert!(aligned_tables(&pieces).is_empty());
    }

    #[test]
    fn an_index_set_in_columns_is_not_a_table() {
        let pieces = with_prose_below(grid_pieces(
            &[
                ["alpha term 5, 7", "beta 365", "gamma 19, 21", "delta 179"],
                ["epsilon 309", "zeta 43", "eta 340", "theta 218"],
                ["iota 254", "kappa 220, 222", "lambda 83", "mu 92"],
                ["nu entry 312", "café 161", "xi 88", "omicron 230"],
            ],
            60.0,
        ));
        assert!(aligned_tables(&pieces).is_empty());
    }

    #[test]
    fn a_table_beside_a_column_of_prose_does_not_take_the_prose() {
        let mut pieces = Vec::new();
        for row in 0..8 {
            let y = 60.0 + 14.0 * row as f64;
            pieces.push(piece("right column prose runs on", 300.0, y));
            if row == 0 || row == 7 {
                pieces.push(piece("left column prose", 50.0, y));
                continue;
            }
            let cells = if row == 1 {
                ["Name", "Size", "Cost"]
            } else {
                ["12", "34", "56"]
            };
            for (text, x) in cells.into_iter().zip([50.0, 100.0, 150.0]) {
                pieces.push(piece(text, x, y));
            }
        }
        assert!(aligned_tables(&with_prose_below(pieces)).is_empty());
    }

    #[test]
    fn rows_of_bare_figures_are_chart_labels_not_a_table() {
        let pieces = with_prose_below(grid_pieces(
            &[
                ["9", "9", "0", "0"],
                ["201", "201", "202", "202"],
                ["1/", "3/", "1/", "3/"],
                ["0", "0", "0", "0"],
            ],
            60.0,
        ));
        assert!(aligned_tables(&pieces).is_empty());
    }

    #[test]
    fn three_aligned_rows_are_too_few_for_a_table() {
        let pieces = with_prose_below(grid_pieces(
            &[
                ["Model", "Alpha", "Beta", "Gamma"],
                ["first", "0.12", "0.54", "1.30"],
                ["second", "0.08", "0.61", "1.12"],
            ],
            60.0,
        ));
        assert!(aligned_tables(&pieces).is_empty());
    }

    #[test]
    fn a_table_between_rules_takes_its_columns_from_the_gutters() {
        let rules = [
            ruling(100.0, 50.0, 350.0),
            ruling(115.0, 50.0, 350.0),
            ruling(162.0, 50.0, 350.0),
        ];
        let rows = [
            ["Name", "Size", "Count"],
            ["alpha", "12", "3"],
            ["beta", "40", "7"],
            ["gamma", "8", "1"],
        ];
        let mut pieces = Vec::new();
        for (row, cells) in rows.iter().enumerate() {
            let y = if row == 0 {
                103.0
            } else {
                104.0 + 14.0 * row as f64
            };
            for (cell, x) in cells.iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells[0], ["Name", "Size", "Count"]);
        assert_eq!(tables[0].cells[3], ["gamma", "8", "1"]);
    }

    #[test]
    fn chart_gridlines_with_floating_value_labels_are_not_a_table() {
        let rules: Vec<Ruling> = (0..6)
            .map(|line| ruling(100.0 + 20.0 * line as f64, 50.0, 350.0))
            .collect();
        let labels = [
            ("35", 60.0, 104.0),
            ("31", 120.0, 126.0),
            ("28", 180.0, 146.0),
            ("22", 240.0, 164.0),
            ("Region", 52.0, 166.0),
            ("17", 300.0, 186.0),
        ];
        let pieces = labels
            .iter()
            .map(|&(text, x, y)| piece(text, x, y))
            .collect();
        assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).is_empty());
    }

    #[test]
    fn two_text_columns_between_rules_need_a_ruled_off_header() {
        let mut pieces = Vec::new();
        for row in 0..5 {
            let y = 103.0 + 14.0 * row as f64;
            pieces.push(piece("left entry", 52.0, y));
            pieces.push(piece("right entry", 200.0, y));
        }
        let pieces = with_prose_below(pieces);
        let open = [ruling(100.0, 50.0, 350.0), ruling(175.0, 50.0, 350.0)];
        assert!(rule_bounded_tables(&open, &[], &pieces).is_empty());
        let booktabs = [
            ruling(100.0, 50.0, 350.0),
            ruling(115.0, 50.0, 350.0),
            ruling(175.0, 50.0, 350.0),
        ];
        assert_eq!(rule_bounded_tables(&booktabs, &[], &pieces).len(), 1);
    }

    #[test]
    fn two_columns_between_rules_too_short_to_span_page_columns_are_a_table() {
        let mut pieces = Vec::new();
        for (row, value) in ["31", "7", "19", "4", "22"].into_iter().enumerate() {
            let y = 103.0 + 14.0 * row as f64;
            pieces.push(piece("entry", 52.0, y));
            pieces.push(piece(value, 120.0, y));
        }
        for line in 0..12 {
            pieces.push(piece(
                "running text that fills the full measure of the page from margin to margin, with more",
                50.0,
                220.0 + 14.0 * line as f64,
            ));
        }
        let narrow = [ruling(100.0, 50.0, 160.0), ruling(175.0, 50.0, 160.0)];
        let tables = rule_bounded_tables(&narrow, &[], &pieces);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells[4], ["entry", "22"]);
    }

    #[test]
    fn a_long_cell_close_to_the_next_column_keeps_the_column_apart() {
        let rows = [
            ("Material", "Value"),
            ("first", "10"),
            ("second", "30"),
            ("longlonglonglonglong", "100"),
            ("third", "150"),
        ];
        let mut pieces = Vec::new();
        for (row, (name, value)) in rows.iter().enumerate() {
            let y = if row == 0 {
                103.0
            } else {
                104.0 + 14.0 * row as f64
            };
            pieces.push(piece(name, 52.0, y));
            pieces.push(piece(value, 156.0, y));
        }
        let rules = [
            ruling(100.0, 50.0, 200.0),
            ruling(115.0, 50.0, 200.0),
            ruling(176.0, 50.0, 200.0),
        ];
        let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells[3], ["longlonglonglonglong", "100"]);
    }

    #[test]
    fn aligned_monospaced_code_is_not_split_into_columns() {
        let mut pieces = Vec::new();
        for (row, (name, code)) in [
            ("Add", "b = a + 5"),
            ("Sub", "b = a - 5"),
            ("Mul", "b = a * 5"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 104.0 + 14.0 * row as f64;
            pieces.push(piece(name, 52.0, y));
            for (word, x) in code.split(' ').zip([150.0, 159.0, 168.0, 177.0, 186.0]) {
                pieces.push(TextPiece {
                    bbox: (x, y, x + 5.0, y + 10.0),
                    text: word,
                    size: 10.0,
                    monospace: true,
                });
            }
        }
        let rules = [ruling(100.0, 50.0, 200.0), ruling(150.0, 50.0, 200.0)];
        let columns =
            column_gutters(&text_rows(pieces.iter().collect()), 10.0).map_or(0, |g| g.len());
        assert_eq!(columns, 1);
        assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).len() <= 1);
    }

    #[test]
    fn rules_framing_the_whole_page_are_not_a_table() {
        let mut pieces = Vec::new();
        for row in 0..6 {
            let y = 103.0 + 14.0 * row as f64;
            for (cell, x) in ["term", "12", "note"].iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        let rules = [ruling(100.0, 50.0, 350.0), ruling(190.0, 50.0, 350.0)];
        assert!(rule_bounded_tables(&rules, &[], &pieces).is_empty());
    }

    fn three_column_band(pieces: &mut Vec<TextPiece<'static>>, rows: &[[&'static str; 3]]) {
        for (row, cells) in rows.iter().enumerate() {
            let y = if row == 0 {
                103.0
            } else {
                104.0 + 14.0 * row as f64
            };
            for (cell, x) in cells.iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
    }

    #[test]
    fn shaded_stripes_split_by_plain_rows_make_one_table() {
        let row = |pieces: &mut Vec<TextPiece<'static>>, cells: [&'static str; 3], y: f64| {
            for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        };
        let mut pieces = Vec::new();
        row(&mut pieces, ["Region", "Growth", "Units"], 100.0);
        row(&mut pieces, ["Coast", "7.5%", "12"], 114.0);
        row(&mut pieces, ["North", "4.1%", "20"], 128.0);
        row(&mut pieces, ["East", "9.4%", "31"], 142.0);
        row(&mut pieces, ["South", "2.0%", "8"], 156.0);
        row(&mut pieces, ["West", "1.2%", "17"], 170.0);
        pieces.push(piece("Source: national office", 52.0, 190.0));
        let stripe = |top: f64, bottom: f64, rows: [[&str; 3]; 2]| NativeTable {
            bbox: Some((50.0, top, 300.0, bottom)),
            cells: rows
                .iter()
                .map(|row| row.iter().map(|cell| cell.to_string()).collect())
                .collect(),
            score: 0.8,
            table_type: "ruled",
        };
        let tables = vec![
            stripe(
                140.0,
                168.0,
                [["East", "9.4%", "31"], ["South", "2.0%", "8"]],
            ),
            stripe(
                98.0,
                126.0,
                [["Region", "Growth", "Units"], ["Coast", "7.5%", "12"]],
            ),
        ];

        let joined = join_stacked_tables(tables, &pieces);

        assert_eq!(joined.len(), 1);
        assert_eq!(
            joined[0].cells,
            vec![
                vec!["Region", "Growth", "Units"],
                vec!["Coast", "7.5%", "12"],
                vec!["North", "4.1%", "20"],
                vec!["East", "9.4%", "31"],
                vec!["South", "2.0%", "8"],
                vec!["West", "1.2%", "17"],
            ]
        );
        assert_eq!(joined[0].bbox, Some((50.0, 98.0, 300.0, 180.0)));
    }

    #[test]
    fn a_row_without_a_label_below_a_labelled_table_stays_out() {
        let mut pieces = Vec::new();
        for (y, cells) in [
            (100.0, ["Region", "Growth", "Units"]),
            (114.0, ["Coast", "7.5%", "12"]),
            (128.0, ["North", "4.1%", "20"]),
        ] {
            for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        pieces.push(piece("July", 150.0, 142.0));
        pieces.push(piece("October", 250.0, 142.0));
        let table = NativeTable {
            bbox: Some((50.0, 98.0, 300.0, 140.0)),
            cells: vec![
                vec!["Region".into(), "Growth".into(), "Units".into()],
                vec!["Coast".into(), "7.5%".into(), "12".into()],
                vec!["North".into(), "4.1%".into(), "20".into()],
            ],
            score: 0.8,
            table_type: "ruled",
        };

        let joined = join_stacked_tables(vec![table], &pieces);

        assert_eq!(joined[0].cells.len(), 3);
    }

    #[test]
    fn a_line_of_words_under_a_column_of_numbers_stays_out_of_the_table() {
        let mut pieces = Vec::new();
        for (y, cells) in [
            (100.0, ["North", "32", "22"]),
            (114.0, ["South", "37", "20"]),
            (128.0, ["Note", "Spring", "Autumn"]),
        ] {
            for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        let mut table = NativeTable {
            bbox: Some((50.0, 98.0, 300.0, 126.0)),
            cells: vec![
                vec!["North".into(), "32".into(), "22".into()],
                vec!["South".into(), "37".into(), "20".into()],
            ],
            score: 0.8,
            table_type: "ruled",
        };
        let rows = text_rows(pieces.iter().collect());

        extend_with_trailing_rows(&mut table, &rows);

        assert_eq!(table.cells.len(), 2);
    }

    #[test]
    fn a_table_between_rules_replaces_the_smaller_table_inside_it() {
        let table = |bbox: Bbox, rows: usize, columns: usize| NativeTable {
            bbox: Some(bbox),
            cells: vec![vec!["1".to_string(); columns]; rows],
            score: 0.8,
            table_type: "ruled",
        };
        let mut tables = vec![table((50.0, 120.0, 300.0, 160.0), 3, 4)];

        add_widening(
            &mut tables,
            vec![
                table((50.0, 90.0, 300.0, 200.0), 8, 4),
                table((40.0, 300.0, 200.0, 340.0), 2, 2),
            ],
        );
        add_widening(&mut tables, vec![table((50.0, 140.0, 300.0, 260.0), 9, 4)]);

        let boxes: Vec<Option<Bbox>> = tables.iter().map(|table| table.bbox).collect();
        assert_eq!(
            boxes,
            vec![
                Some((50.0, 90.0, 300.0, 200.0)),
                Some((40.0, 300.0, 200.0, 340.0)),
            ]
        );
    }

    #[test]
    fn a_fill_inset_inside_a_cell_adds_no_column() {
        let mut paths = PathCollector::default();
        for (x0, x1) in [(72.0, 172.0), (172.0, 232.0), (232.0, 302.0)] {
            paths.rectangle([(x0, 200.0), (x1, 200.0), (x1, 215.0), (x0, 215.0)]);
            paths.fill();
            paths.rectangle([
                (x0 + 5.0, 200.5),
                (x1 - 5.0, 200.5),
                (x1 - 5.0, 214.0),
                (x0 + 5.0, 214.0),
            ]);
            paths.fill();
        }
        paths.rectangle([(72.0, 240.0), (302.0, 240.0), (302.0, 270.0), (72.0, 270.0)]);
        paths.fill();
        paths.rectangle([(72.0, 240.0), (302.0, 240.0), (302.0, 255.0), (72.0, 255.0)]);
        paths.fill();

        let mut xs: Vec<i64> = paths
            .shading_edges()
            .filter(|edge| edge.from.0 == edge.to.0)
            .map(|edge| edge.from.0 as i64)
            .collect();
        xs.sort_unstable();
        xs.dedup();
        let horizontal = paths
            .shading_edges()
            .filter(|edge| edge.from.1 == edge.to.1)
            .count();

        assert_eq!(xs, vec![72, 172, 232, 302]);
        assert_eq!(horizontal, 10);
    }

    #[test]
    fn words_on_both_sides_of_a_column_gutter_split_into_two_cells() {
        let mut pieces = Vec::new();
        for (y, cells) in [
            (100.0, ["North", "32", "220"]),
            (114.0, ["South", "37", "205"]),
            (128.0, ["East", "41", "198"]),
        ] {
            for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        let mut table = NativeTable {
            bbox: Some((50.0, 98.0, 300.0, 140.0)),
            cells: vec![
                vec!["North".into(), "32".into(), "220".into()],
                vec!["South".into(), "37 205".into(), "".into()],
                vec!["East".into(), "41".into(), "198".into()],
            ],
            score: 0.8,
            table_type: "ruled",
        };
        let rows = text_rows(pieces.iter().collect());

        split_merged_rows(&mut table, &rows);

        assert_eq!(table.cells[1], vec!["South", "37", "205"]);
    }

    #[test]
    fn a_cell_wrapped_onto_a_second_line_stays_one_row() {
        let row = |cells: [&str; 3]| cells.iter().map(|cell| cell.to_string()).collect();
        let grid = vec![
            row(["Name", "Kind", "Meaning"]),
            row(["", "", "unit"]),
            row(["alpha", "flag", "Set when the value is"]),
            row(["", "", "known in advance"]),
            row(["beta", "flag", "Unset"]),
            row(["", "word", "Kept"]),
            row(["gamma", "flag", "Done"]),
        ];

        let joined = join_wrapped_rows(grid);

        assert_eq!(
            joined,
            vec![
                row(["Name", "Kind", "Meaning"]),
                row(["", "", "unit"]),
                row(["alpha", "flag", "Set when the value is known in advance"]),
                row(["beta", "flag", "Unset"]),
                row(["", "word", "Kept"]),
                row(["gamma", "flag", "Done"]),
            ]
        );
    }

    fn row_texts(pieces: &[TextPiece]) -> Vec<String> {
        text_rows(pieces.iter().collect())
            .into_iter()
            .map(|mut row| {
                row.sort_by(|a, b| {
                    a.bbox
                        .1
                        .total_cmp(&b.bbox.1)
                        .then(a.bbox.0.total_cmp(&b.bbox.0))
                });
                row.iter()
                    .map(|piece| piece.text)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    #[test]
    fn a_cell_centred_beside_two_line_cells_shares_their_row() {
        let pieces = vec![
            piece("Observed", 150.0, 100.0),
            piece("Expected", 250.0, 100.0),
            piece("Period", 52.0, 105.5),
            piece("returns", 150.0, 111.0),
            piece("returns", 250.0, 111.0),
            piece("2012", 52.0, 128.0),
            piece("10%", 150.0, 128.0),
            piece("7%", 250.0, 128.0),
        ];

        assert_eq!(
            row_texts(&pieces),
            vec!["Observed Expected Period returns returns", "2012 10% 7%"]
        );
    }

    #[test]
    fn a_smaller_margin_note_between_two_body_lines_stays_apart() {
        let mut note = piece("See also", 20.0, 106.0);
        note.bbox.3 = note.bbox.1 + 8.0;
        note.size = 8.0;
        let pieces = vec![
            piece("The cache keeps", 150.0, 100.0),
            note,
            piece("recent entries", 150.0, 111.0),
        ];

        assert_eq!(
            row_texts(&pieces),
            vec!["The cache keeps", "See also", "recent entries"]
        );
    }

    #[test]
    fn labels_at_staggered_heights_in_separate_columns_stay_apart() {
        let pieces = vec![
            piece("59", 52.0, 100.0),
            piece("71", 150.0, 105.5),
            piece("55", 250.0, 111.0),
        ];

        assert_eq!(row_texts(&pieces), vec!["59", "71", "55"]);
    }

    #[test]
    fn the_first_line_of_a_wrapped_row_below_a_table_stays_out() {
        let mut pieces = Vec::new();
        for (y, cells) in [
            (100.0, ["North", "7.5%", "Calm"]),
            (114.0, ["South", "4.1%", "Wet"]),
            (128.0, ["West", "9.4%", "Set when"]),
        ] {
            for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        pieces.push(piece("known", 250.0, 142.0));
        let mut table = NativeTable {
            bbox: Some((50.0, 98.0, 300.0, 126.0)),
            cells: vec![
                vec!["North".into(), "7.5%".into(), "Calm".into()],
                vec!["South".into(), "4.1%".into(), "Wet".into()],
            ],
            score: 0.8,
            table_type: "ruled",
        };
        let rows = text_rows(pieces.iter().collect());

        extend_with_trailing_rows(&mut table, &rows);

        assert_eq!(table.cells.len(), 2);
    }

    fn ruled_body(pieces: &mut Vec<TextPiece<'static>>) -> NativeTable {
        for (y, cells) in [
            (100.0, ["North", "Calm", "Wet"]),
            (114.0, ["South", "Dry", "Cold"]),
            (128.0, ["West", "Mild", "Warm"]),
        ] {
            for (cell, x) in cells.into_iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        NativeTable {
            bbox: Some((50.0, 98.0, 300.0, 140.0)),
            cells: vec![
                vec!["North".into(), "Calm".into(), "Wet".into()],
                vec!["South".into(), "Dry".into(), "Cold".into()],
                vec!["West".into(), "Mild".into(), "Warm".into()],
            ],
            score: 1.0,
            table_type: "ruled",
        }
    }

    #[test]
    fn column_titles_just_above_a_ruled_grid_head_it() {
        let mut pieces = vec![piece("Morning", 150.0, 84.0), piece("Evening", 250.0, 84.0)];
        let mut table = ruled_body(&mut pieces);
        let rows = text_rows(pieces.iter().collect());

        extend_with_header_above(&mut table, &rows);

        assert_eq!(table.cells[0], vec!["", "Morning", "Evening"]);
        assert_eq!(table.cells.len(), 4);
    }

    #[test]
    fn a_caption_whose_last_word_passes_a_gutter_does_not_head_the_grid() {
        let mut pieces = vec![
            piece("A caption of the", 126.0, 84.0),
            piece("kinds", 212.0, 84.0),
        ];
        let mut table = ruled_body(&mut pieces);
        let rows = text_rows(pieces.iter().collect());

        extend_with_header_above(&mut table, &rows);

        assert_eq!(table.cells.len(), 3);
    }

    #[test]
    fn the_last_line_of_a_paragraph_above_a_ruled_grid_stays_out() {
        let mut pieces = vec![
            piece("The readings below were", 52.0, 70.0),
            piece("taken at", 150.0, 84.0),
            piece("dawn", 250.0, 84.0),
        ];
        let mut table = ruled_body(&mut pieces);
        let rows = text_rows(pieces.iter().collect());

        extend_with_header_above(&mut table, &rows);

        assert_eq!(table.cells.len(), 3);
    }

    #[test]
    fn columns_come_from_the_body_when_a_long_header_crosses_them() {
        let mut pieces = vec![
            piece("Item", 52.0, 100.0),
            piece("First group name", 120.0, 100.0),
            piece("Second", 230.0, 100.0),
        ];
        for (y, cells) in [
            (114.0, ["Count", "12", "40", "7"]),
            (128.0, ["Used", "10", "38", "5"]),
            (142.0, ["Kept", "9", "31", "2"]),
        ] {
            for (cell, x) in cells.into_iter().zip([52.0, 120.0, 175.0, 230.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        let rows = text_rows(pieces.iter().collect());

        let gutters = body_gutters(&rows, 10.0).unwrap();

        assert_eq!(gutters.len(), 3);
    }

    #[test]
    fn space_glyphs_keep_the_words_of_a_cell_apart() {
        let mut pieces = Vec::new();
        three_column_band(
            &mut pieces,
            &[
                ["Name", "Size", "Count"],
                ["alpha", "12", "3"],
                ["beta", "40", "7"],
            ],
        );
        pieces.push(piece("call", 52.0, 146.0));
        pieces.push(TextPiece {
            bbox: (72.0, 146.0, 73.0, 156.0),
            text: " ",
            size: 10.0,
            monospace: false,
        });
        pieces.push(piece("stack", 73.5, 146.0));
        pieces.push(piece("9", 150.0, 146.0));
        pieces.push(piece("2", 250.0, 146.0));
        let rules = [
            ruling(100.0, 50.0, 350.0),
            ruling(115.0, 50.0, 350.0),
            ruling(162.0, 50.0, 350.0),
        ];
        let tables = rule_bounded_tables(&rules, &[], &with_prose_below(pieces));
        assert_eq!(tables[0].cells[3], ["call stack", "9", "2"]);
    }

    #[test]
    fn a_sentence_running_across_the_columns_is_not_their_header() {
        let mut pieces = vec![piece(
            "Now the first worker is idle again so it steals the oldest task left",
            52.0,
            103.0,
        )];
        for row in 1..5 {
            let y = 104.0 + 14.0 * row as f64;
            for (cell, x) in ["task", "12", "done"].iter().zip([52.0, 150.0, 250.0]) {
                pieces.push(piece(cell, x, y));
            }
        }
        let rules = [ruling(100.0, 50.0, 400.0), ruling(175.0, 50.0, 400.0)];
        assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).is_empty());
    }

    #[test]
    fn a_contents_page_between_rules_is_not_a_table() {
        let mut pieces = Vec::new();
        three_column_band(
            &mut pieces,
            &[
                ["1", "Getting Started", "1"],
                ["2", "Ownership", "14"],
                ["3", "Structs", "29"],
                ["4", "Enums", "41"],
            ],
        );
        let rules = [
            ruling(100.0, 50.0, 350.0),
            ruling(115.0, 50.0, 350.0),
            ruling(162.0, 50.0, 350.0),
        ];
        assert!(rule_bounded_tables(&rules, &[], &with_prose_below(pieces)).is_empty());
    }

    #[test]
    fn boxes_drawn_inside_the_rules_make_a_diagram() {
        let mut pieces = Vec::new();
        three_column_band(
            &mut pieces,
            &[
                ["stack", "queue", "heap"],
                ["frame", "task", "block"],
                ["frame", "task", "block"],
                ["frame", "task", "block"],
            ],
        );
        let pieces = with_prose_below(pieces);
        let rules = [
            ruling(100.0, 50.0, 350.0),
            ruling(115.0, 50.0, 350.0),
            ruling(162.0, 50.0, 350.0),
        ];
        let boxes: Vec<Ruling> = [48.0, 140.0, 240.0, 330.0]
            .iter()
            .map(|&x| ruling(x, 118.0, 158.0))
            .collect();
        assert_eq!(rule_bounded_tables(&rules, &[], &pieces).len(), 1);
        assert!(rule_bounded_tables(&rules, &boxes, &pieces).is_empty());
    }

    fn column_rules_without_row_rules() -> (Vec<Ruling>, Vec<Ruling>) {
        let horizontal = vec![
            ruling(100.0, 40.0, 330.0),
            ruling(118.0, 40.0, 330.0),
            ruling(176.0, 40.0, 330.0),
        ];
        let vertical = vec![
            ruling(40.0, 100.0, 176.0),
            ruling(80.0, 100.0, 176.0),
            ruling(250.0, 100.0, 176.0),
            ruling(330.0, 100.0, 176.0),
        ];
        (horizontal, vertical)
    }

    #[test]
    fn lines_aligned_across_columns_split_a_band_without_row_rules() {
        let (horizontal, vertical) = column_rules_without_row_rules();
        let pieces = vec![
            piece("No.", 45.0, 104.0),
            piece("Member", 85.0, 104.0),
            piece("Votes", 255.0, 104.0),
            piece("1", 45.0, 122.0),
            piece("Northern alliance", 85.0, 122.0),
            piece("410", 255.0, 122.0),
            piece("2", 45.0, 136.0),
            piece("River district", 85.0, 136.0),
            piece("party", 85.0, 150.0),
            piece("385", 255.0, 136.0),
            piece("3", 45.0, 162.0),
            piece("Coastal union", 85.0, 162.0),
            piece("97", 255.0, 162.0),
        ];

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(
            table.cells,
            vec![
                vec!["No.", "Member", "Votes"],
                vec!["1", "Northern alliance", "410"],
                vec!["2", "River district party", "385"],
                vec!["3", "Coastal union", "97"],
            ]
        );
    }

    #[test]
    fn column_rules_of_the_same_height_join_the_grid_their_neighbours_start() {
        let horizontal = vec![ruling(106.0, 40.0, 120.0), ruling(182.0, 40.0, 120.0)];
        let mut vertical: Vec<Ruling> = [40.0, 120.0, 200.0, 260.0, 330.0]
            .into_iter()
            .map(|x| ruling(x, 80.0, 200.0))
            .collect();
        vertical.push(ruling(500.0, 300.0, 400.0));
        let grids = connected_grids(&horizontal, &vertical);
        assert_eq!(grids.len(), 1);
        let positions: Vec<f64> = grids[0].1.iter().map(|ruling| ruling.pos).collect();
        assert_eq!(positions, [40.0, 120.0, 200.0, 260.0, 330.0]);
    }

    #[test]
    fn same_height_lines_of_a_diagram_do_not_extend_a_grid() {
        let horizontal = vec![
            ruling(100.0, 40.0, 120.0),
            ruling(130.0, 40.0, 120.0),
            ruling(160.0, 40.0, 120.0),
        ];
        let vertical: Vec<Ruling> = [40.0, 120.0, 200.0, 280.0]
            .into_iter()
            .map(|x| ruling(x, 100.0, 160.0))
            .collect();
        let pieces = vec![
            piece("Box A", 50.0, 110.0),
            piece("Tunnel", 210.0, 112.0),
            piece("Box C", 50.0, 140.0),
            piece("B", 130.0, 140.0),
            piece("E", 290.0, 140.0),
        ];
        let tables = grid_tables(&horizontal, &vertical, &pieces);
        assert!(
            tables.iter().all(|table| columns(table) < 3),
            "{:?}",
            tables.iter().map(|table| &table.cells).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_ruled_table_beside_another_keeps_its_own_columns() {
        let horizontal = vec![
            ruling(100.0, 40.0, 120.0),
            ruling(200.0, 40.0, 120.0),
            ruling(100.0, 300.0, 400.0),
            ruling(200.0, 300.0, 400.0),
        ];
        let vertical: Vec<Ruling> = [40.0, 120.0, 300.0, 400.0]
            .into_iter()
            .map(|x| ruling(x, 100.0, 200.0))
            .collect();
        assert_eq!(connected_grids(&horizontal, &vertical).len(), 2);
    }

    #[test]
    fn rows_under_section_underlines_follow_the_values_of_their_line() {
        let horizontal = vec![ruling(106.0, 40.0, 120.0), ruling(182.0, 40.0, 120.0)];
        let vertical: Vec<Ruling> = [40.0, 120.0, 200.0, 260.0, 330.0]
            .into_iter()
            .map(|x| ruling(x, 80.0, 200.0))
            .collect();
        let pieces = vec![
            piece("Logic", 45.0, 84.0),
            piece("instructions", 45.0, 94.0),
            piece("PAND PANDN", 45.0, 110.0),
            piece("POR PXOR", 45.0, 122.0),
            piece("v,v", 125.0, 122.0),
            piece("1", 205.0, 122.0),
            piece("p015", 265.0, 122.0),
            piece("PTEST", 45.0, 134.0),
            piece("v,m", 125.0, 134.0),
            piece("2", 205.0, 134.0),
            piece("p0 p5", 265.0, 134.0),
            piece("PSLLW/D/Q", 45.0, 146.0),
            piece("PSRAW/D/Q", 45.0, 158.0),
            piece("mm,mm", 125.0, 158.0),
            piece("1", 205.0, 158.0),
            piece("p0", 265.0, 158.0),
            piece("Strings", 45.0, 170.0),
            piece("PCMPESTRI", 45.0, 186.0),
            piece("x,x,i", 125.0, 186.0),
            piece("8", 205.0, 186.0),
            piece("6p05", 265.0, 186.0),
        ];

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(
            table.cells,
            vec![
                vec!["Logic instructions", "", "", ""],
                vec!["PAND PANDN POR PXOR", "v,v", "1", "p015"],
                vec!["PTEST", "v,m", "2", "p0 p5"],
                vec!["PSLLW/D/Q PSRAW/D/Q", "mm,mm", "1", "p0"],
                vec!["Strings", "", "", ""],
                vec!["PCMPESTRI", "x,x,i", "8", "6p05"],
            ]
        );
    }

    #[test]
    fn cells_that_all_wrap_together_stay_one_row() {
        let (horizontal, vertical) = column_rules_without_row_rules();
        let pieces = vec![
            piece("Source", 45.0, 104.0),
            piece("Description", 85.0, 104.0),
            piece("Year", 255.0, 104.0),
            piece("Green", 45.0, 122.0),
            piece("A program that teaches", 85.0, 122.0),
            piece("2005", 255.0, 122.0),
            piece("schools", 45.0, 136.0),
            piece("children to sort waste", 85.0, 136.0),
            piece("program", 45.0, 150.0),
            piece("and save energy", 85.0, 150.0),
        ];

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(table.cells.len(), 2);
        assert_eq!(table.cells[1][0], "Green schools program");
        assert_eq!(table.cells[1][2], "2005");
    }

    #[test]
    fn a_table_that_rules_off_its_rows_keeps_wrapped_rows_whole() {
        let horizontal: Vec<Ruling> = [100.0, 118.0, 132.0, 146.0, 174.0, 188.0]
            .into_iter()
            .map(|y| ruling(y, 40.0, 330.0))
            .collect();
        let vertical: Vec<Ruling> = [40.0, 160.0, 250.0, 330.0]
            .into_iter()
            .map(|x| ruling(x, 100.0, 188.0))
            .collect();
        let pieces = vec![
            piece("Recipe", 45.0, 104.0),
            piece("Crates", 165.0, 104.0),
            piece("Tags", 255.0, 104.0),
            piece("Sort a list", 45.0, 121.0),
            piece("rayon", 165.0, 121.0),
            piece("parallel", 255.0, 121.0),
            piece("Hash a file", 45.0, 135.0),
            piece("ring", 165.0, 135.0),
            piece("crypto", 255.0, 135.0),
            piece("Draw a fractal", 45.0, 149.0),
            piece("threadpool", 165.0, 149.0),
            piece("science", 255.0, 149.0),
            piece("in parallel", 45.0, 161.0),
            piece("image", 165.0, 161.0),
            piece("render", 255.0, 161.0),
            piece("Walk a tree", 45.0, 177.0),
            piece("walkdir", 165.0, 177.0),
            piece("files", 255.0, 177.0),
        ];

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(table.cells.len(), 5);
        assert_eq!(
            table.cells[3],
            vec![
                "Draw a fractal in parallel",
                "threadpool image",
                "science render"
            ]
        );
    }

    #[test]
    fn a_ruled_column_of_short_lines_is_a_one_column_table() {
        let edges = [100.0, 118.0, 136.0, 154.0, 172.0];
        let horizontal: Vec<Ruling> = edges.iter().map(|&y| ruling(y, 40.0, 330.0)).collect();
        let vertical = vec![ruling(40.0, 100.0, 172.0), ruling(330.0, 100.0, 172.0)];
        let lines = ["Overview", "First area", "Second area", "Third area"];
        let pieces: Vec<TextPiece> = lines
            .iter()
            .zip(edges)
            .map(|(line, y)| piece(line, 45.0, y + 4.0))
            .collect();

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(
            table.cells,
            lines
                .iter()
                .map(|line| vec![line.to_string()])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_ruled_column_of_code_lines_is_no_table() {
        let edges = [100.0, 118.0, 136.0, 154.0, 172.0];
        let horizontal: Vec<Ruling> = edges.iter().map(|&y| ruling(y, 40.0, 330.0)).collect();
        let vertical = vec![ruling(40.0, 100.0, 172.0), ruling(330.0, 100.0, 172.0)];
        let pieces: Vec<TextPiece> = ["fn main() {", "let x = 1;", "run(x);", "}"]
            .iter()
            .zip(edges)
            .map(|(line, y)| TextPiece {
                monospace: true,
                ..piece(line, 45.0, y + 4.0)
            })
            .collect();

        assert!(table_from_grid(&horizontal, &vertical, &pieces).is_none());
    }

    #[test]
    fn a_ruled_box_of_wrapped_prose_is_no_table() {
        let edges = [100.0, 118.0, 172.0, 190.0];
        let horizontal: Vec<Ruling> = edges.iter().map(|&y| ruling(y, 40.0, 330.0)).collect();
        let vertical = vec![ruling(40.0, 100.0, 190.0), ruling(330.0, 100.0, 190.0)];
        let pieces = vec![
            piece("Note", 45.0, 104.0),
            piece("The body of the box runs", 45.0, 122.0),
            piece("over several lines of", 45.0, 136.0),
            piece("ordinary prose", 45.0, 150.0),
            piece("End", 45.0, 176.0),
        ];

        assert!(table_from_grid(&horizontal, &vertical, &pieces).is_none());
    }

    #[test]
    fn a_single_ruled_row_whose_cells_all_wrap_stays_one_row() {
        let (horizontal, vertical) = column_rules_without_row_rules();
        let pieces = vec![
            piece("Recipe", 45.0, 104.0),
            piece("Crates", 85.0, 104.0),
            piece("Tags", 255.0, 104.0),
            piece("Make", 45.0, 122.0),
            piece("bitflags-", 85.0, 122.0),
            piece("no-std-", 255.0, 122.0),
            piece("bits", 45.0, 136.0),
            piece("badge", 85.0, 136.0),
            piece("badge", 255.0, 136.0),
        ];

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(table.cells.len(), 2);
        assert_eq!(table.cells[1][0], "Make bits");
    }

    #[test]
    fn a_cell_that_wraps_alone_stays_one_row() {
        let (horizontal, vertical) = column_rules_without_row_rules();
        let pieces = vec![
            piece("No.", 45.0, 104.0),
            piece("Member", 85.0, 104.0),
            piece("Votes", 255.0, 104.0),
            piece("1", 45.0, 122.0),
            piece("A long member name that", 85.0, 122.0),
            piece("wraps over three lines", 85.0, 136.0),
            piece("inside its own cell", 85.0, 150.0),
            piece("410", 255.0, 122.0),
        ];

        let table = table_from_grid(&horizontal, &vertical, &pieces).expect("table");

        assert_eq!(table.cells.len(), 2);
        assert_eq!(table.cells[1][0], "1");
        assert_eq!(table.cells[1][2], "410");
    }
}
