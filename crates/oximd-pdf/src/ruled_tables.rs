use crate::extract::WordGaps;
use crate::tables::NativeTable;

type Bbox = (f64, f64, f64, f64);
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
const MIN_READABLE_SIZE: f64 = 4.0;
const MAX_CROSSING_SHARE: f64 = 0.1;
const PAGE_MARGIN: f64 = 18.0;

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
    shading_edges: Vec<Segment>,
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
        self.move_to(end);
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
        for subpath in std::mem::take(&mut self.subpaths) {
            self.push_edges(&subpath);
        }
    }

    pub(crate) fn fill(&mut self) {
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
            } else {
                subpath.closed = true;
                for segment in edges(&subpath) {
                    if self.shading_edges.len() < MAX_SEGMENTS {
                        self.shading_edges.push(segment);
                    }
                }
            }
        }
    }

    fn push_edges(&mut self, subpath: &Subpath) {
        for segment in edges(subpath) {
            self.push(segment);
        }
    }

    pub(crate) fn discard(&mut self) {
        self.subpaths.clear();
    }

    fn push(&mut self, segment: Segment) {
        if self.segments.len() < MAX_SEGMENTS {
            self.segments.push(segment);
        }
    }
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
    if paths.shading_edges.is_empty() {
        return tables;
    }
    let mut with_shading: Vec<&Segment> = paths.segments.iter().collect();
    with_shading.extend(&paths.shading_edges);
    let shaded = detect_in(
        with_shading,
        page_top,
        page_area,
        pieces,
        Some(MAX_SHADED_CELL_WORDS),
    );
    let ruled: Vec<Bbox> = tables.iter().filter_map(|table| table.bbox).collect();
    tables.extend(shaded.into_iter().filter(|table| {
        table
            .bbox
            .is_some_and(|bbox| !ruled.iter().any(|other| overlaps(bbox, *other)))
    }));
    tables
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

fn set_at_reading_size(table: &NativeTable, pieces: &[TextPiece], body_size: f64) -> bool {
    let Some(bbox) = table.bbox else {
        return false;
    };
    let inside = pieces.iter().filter(|piece| {
        let (x, y) = center(piece.bbox);
        bbox.0 <= x && x <= bbox.2 && bbox.1 <= y && y <= bbox.3
    });
    text_size(inside)
        .is_some_and(|size| size >= MIN_READABLE_SIZE && size >= body_size * MIN_TABLE_TEXT_RATIO)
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
    let on_the_page = |table: &NativeTable| {
        table.bbox.is_some_and(|bbox| {
            page_area.is_none_or(|page| {
                bbox.0 >= page.0 - PAGE_MARGIN
                    && bbox.1 >= page.1 - PAGE_MARGIN
                    && bbox.2 <= page.2 + PAGE_MARGIN
                    && bbox.3 <= page.3 + PAGE_MARGIN
            })
        })
    };
    if horizontal.len() < 2
        || vertical.len() < 2
        || horizontal.len() * vertical.len() > MAX_INTERSECTION_TESTS
    {
        return Vec::new();
    }
    connected_grids(&horizontal, &vertical)
        .into_iter()
        .filter_map(|(hs, vs)| table_from_grid(&hs, &vs, pieces))
        .filter(on_the_page)
        .filter(|table| set_at_reading_size(table, pieces, body_size))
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
    let mut parent: Vec<usize> = (0..horizontal.len() + vertical.len()).collect();
    for (h_index, h) in horizontal.iter().enumerate() {
        for (v_index, v) in vertical.iter().enumerate() {
            if h.covers(v.pos) && v.covers(h.pos) {
                let a = root(&mut parent, h_index);
                let b = root(&mut parent, horizontal.len() + v_index);
                parent[a] = b;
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
    let mut xs = boundaries(vs);
    let mut ys = boundaries(hs);
    if xs.len() < 2 || ys.len() < 2 {
        return None;
    }
    extend_to_crossing_rulings(&mut ys, vs);
    extend_to_crossing_rulings(&mut xs, hs);
    if xs.len() < MIN_BOUNDARIES || ys.len() < MIN_BOUNDARIES {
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
    let grid: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| row.into_iter().map(cell_text).collect())
        .collect();
    let keep_cols: Vec<usize> = (0..cols)
        .filter(|&col| grid.iter().any(|row| !row[col].is_empty()))
        .collect();
    let grid: Vec<Vec<String>> = grid
        .into_iter()
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .map(|row| keep_cols.iter().map(|&col| row[col].clone()).collect())
        .collect();
    let cells_total = grid.len() * keep_cols.len();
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
    let fullest_column = (0..keep_cols.len())
        .map(|col| grid.iter().filter(|row| !row[col].is_empty()).count())
        .max()
        .unwrap_or(0);
    let columns_are_real = multi_cell_rows * 4 >= grid.len() || fullest_column * 3 > grid.len() * 2;
    let cells_hold_the_text = crossing as f64 <= placed as f64 * MAX_CROSSING_SHARE;
    (cells_hold_the_text && columns_are_real && grid.len() >= 2 && keep_cols.len() >= 2 && occupied)
        .then_some(NativeTable {
            bbox: Some(bbox),
            cells: grid,
            score: 1.0,
            table_type: "ruled",
        })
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
            Some(line) if same_line(line[0], piece) => line.push(piece),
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
