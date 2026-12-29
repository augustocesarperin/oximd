use super::*;
use oximd_core::bbox_union;

pub(super) const THIN_FILL: f64 = 3.0;
pub(super) const MAX_SEGMENTS: usize = 20_000;
pub(super) const MAX_PADDING_SHARE: f64 = 0.25;
pub(super) const MAX_DOT_SIZE: f64 = 8.0;
pub(super) const MAX_DOT_ASPECT: f64 = 1.3;
pub(super) const MAX_DOTS: usize = 512;
pub(super) const CROSSING_SLACK: f64 = 0.5;
const SHORT_BAR_MAX_HEIGHT: f64 = 1.5;
const MIN_SLANT: f64 = 3.0;
const MIN_ROUND: f64 = 10.0;

#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub(super) from: Point,
    pub(super) to: Point,
}

impl Segment {
    fn horizontal(&self) -> Option<(f64, f64, f64)> {
        let ((x, y), (u, v)) = (self.from, self.to);
        ((y - v).abs() < 0.1 && x != u).then(|| ((y + v) * 0.5, x.min(u), x.max(u)))
    }

    fn vertical(&self) -> Option<(f64, f64, f64)> {
        let ((x, y), (u, v)) = (self.from, self.to);
        ((x - u).abs() < 0.1 && y != v).then(|| ((x + u) * 0.5, y.min(v), y.max(v)))
    }
}

pub(super) struct Subpath {
    pub(super) points: Vec<Point>,
    pub(super) closed: bool,
}

#[derive(Default)]
pub(super) struct Directions {
    straight: bool,
    slanted: bool,
    round: bool,
}

#[derive(Default)]
pub(crate) struct PathCollector {
    pub(super) subpaths: Vec<Subpath>,
    pub(super) segments: Vec<Segment>,
    pub(super) grounds: Vec<std::ops::Range<usize>>,
    pub(super) fills: Vec<(Bbox, Vec<Segment>)>,
    pub(super) fill_edges: usize,
    pub(super) curved: bool,
    pub(super) directions: Directions,
    pub(super) node_boxes: Vec<Bbox>,
    pub(super) dots: Vec<Bbox>,
    pub(super) dots_overflowed: bool,
}

impl PathCollector {
    pub(crate) fn stroke_count(&self) -> usize {
        self.segments.len()
    }

    pub(crate) fn diagram_inside(&self, start: usize, labels: Bbox, em: f64) -> bool {
        let Some(strokes) = self.segments.get(start..) else {
            return false;
        };
        if strokes.len() > MAX_SEGMENTS || !em.is_finite() || em <= 0. {
            return false;
        }
        let mut oblique = 0;
        let mut ink = None;
        for segment in strokes {
            let ((x, y), (u, v)) = (segment.from, segment.to);
            let b = (x.min(u), y.min(v), x.max(u), y.max(v));
            if b.2 - b.0 < em && b.3 - b.1 < em {
                continue;
            }
            if b.0 < labels.0 - em
                || b.1 < labels.1 - em
                || b.2 > labels.2 + em
                || b.3 > labels.3 + em
            {
                return false;
            }
            if b.2 - b.0 > em && b.3 - b.1 > em {
                oblique += 1;
            }
            ink = Some(ink.map_or(b, |a| bbox_union(a, b)));
        }
        oblique >= 2
            && ink.is_some_and(|b| {
                b.2 - b.0 >= (labels.2 - labels.0) * 0.5 && b.3 - b.1 >= (labels.3 - labels.1) * 0.5
            })
    }

    pub(crate) fn edge_count(&self) -> usize {
        self.segments.len() + self.fill_edges
    }

    pub(crate) fn move_to(&mut self, point: Point) {
        self.subpaths.push(Subpath {
            points: vec![point],
            closed: false,
        });
    }

    pub(crate) fn line_to(&mut self, point: Point) {
        if self.runs_askew_to(point, MIN_SLANT) {
            self.directions.slanted = true;
        } else {
            self.directions.straight = true;
        }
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
        self.directions.round |= self.runs_askew_to(end, MIN_ROUND);
        self.move_to(end);
    }

    pub(crate) fn last_point(&self) -> Option<Point> {
        self.subpaths.last()?.points.last().copied()
    }

    fn runs_askew_to(&self, (x, y): Point, min: f64) -> bool {
        self.last_point()
            .is_some_and(|(u, v)| (x - u).abs() > min && (y - v).abs() > min)
    }

    pub(crate) fn take_oblique(&mut self) -> bool {
        let Directions {
            straight,
            slanted,
            round,
        } = std::mem::take(&mut self.directions);
        slanted || round && !straight
    }

    pub(crate) fn bullet_candidates(&self) -> &[Bbox] {
        &self.dots
    }

    pub(crate) fn horizontal_strokes(&self) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
        self.segments.iter().filter_map(Segment::horizontal)
    }

    pub(crate) fn vertical_strokes(&self) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
        self.segments.iter().filter_map(Segment::vertical)
    }

    pub(crate) fn formula_bars(&self) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
        let short_fills = self
            .fills
            .iter()
            .map(|(bbox, _)| *bbox)
            .filter(|(x0, y0, x1, y1)| y1 - y0 <= SHORT_BAR_MAX_HEIGHT && x1 - x0 > y1 - y0)
            .map(|(x0, y0, x1, y1)| ((y0 + y1) / 2.0, x0, x1));
        self.horizontal_strokes().chain(short_fills)
    }

    pub(crate) fn rules_across(&self) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
        let mut grounds = self.grounds.iter().peekable();
        self.segments
            .iter()
            .enumerate()
            .filter(move |(at, _)| {
                while grounds.next_if(|ground| ground.end <= *at).is_some() {}
                !grounds.peek().is_some_and(|ground| ground.contains(at))
            })
            .filter_map(|(_, segment)| segment.horizontal())
    }

    pub(crate) fn last_horizontal_stroke(&self) -> Option<(f64, f64, f64)> {
        self.segments.last()?.horizontal()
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

    pub(crate) fn extent(&self) -> Option<Bbox> {
        self.subpaths
            .iter()
            .flat_map(|subpath| &subpath.points)
            .map(|&(x, y)| (x, y, x, y))
            .reduce(bbox_union)
    }

    pub(crate) fn is_one_box(&self) -> bool {
        let [path] = self.subpaths.as_slice() else {
            return false;
        };
        let (x0, y0, x1, y1) = extent(path);
        let at_a_corner = |&(x, y): &Point| (x == x0 || x == x1) && (y == y0 || y == y1);
        let next = path.points.iter().cycle().skip(1);
        let turns = path
            .points
            .iter()
            .zip(next)
            .map(|((x, y), (u, v))| x * v - u * y);
        let doubled = turns.sum::<f64>().abs();
        path.points.iter().all(at_a_corner)
            && (doubled - 2.0 * (x1 - x0) * (y1 - y0)).abs() <= 0.01 * doubled
    }

    pub(crate) fn straight_runs(&self) -> impl Iterator<Item = Bbox> + '_ {
        self.subpaths.iter().flat_map(edges).map(|run| {
            let ((x, y), (u, v)) = (run.from, run.to);
            (x.min(u), y.min(v), x.max(u), y.max(v))
        })
    }

    pub(crate) fn take_dot(&mut self) {
        if !std::mem::take(&mut self.curved) || self.dots_overflowed {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.extent() else {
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

    pub(crate) fn fill_and_stroke(&mut self) {
        self.take_dot();
        let mut at = self.segments.len();
        for subpath in &self.subpaths {
            let end = at + edges(subpath).count();
            if is_box(subpath) {
                self.grounds.push(at..end);
            }
            at = end;
        }
        self.stroke();
    }

    pub(crate) fn stroke(&mut self) {
        self.curved = false;
        let start = self.segments.len();
        let paths = std::mem::take(&mut self.subpaths);
        for subpath in &paths {
            self.push_edges(subpath);
        }
        if self.node_boxes.len() < MAX_SEGMENTS / 4
            && let Some(b) = diagrams::node_box(&paths, &self.segments[start..])
        {
            self.node_boxes.push(b);
        }
    }

    pub(crate) fn fill(&mut self) {
        self.take_dot();
        for mut subpath in std::mem::take(&mut self.subpaths) {
            let (x0, y0, x1, y1) = extent(&subpath);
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

    pub(super) fn shading_edges(&self) -> impl Iterator<Item = &Segment> {
        self.fills
            .iter()
            .zip(self.covered_fills())
            .filter(|(_, covered)| !covered)
            .flat_map(|((_, outline), _)| outline)
    }

    fn covered_fills(&self) -> Vec<bool> {
        if self.fills.len().pow(2) > MAX_INTERSECTION_TESTS {
            return vec![false; self.fills.len()];
        }
        let left = |index: usize| self.fills[index].0.0;
        let mut by_left: Vec<usize> = (0..self.fills.len())
            .filter(|&index| !left(index).is_nan())
            .collect();
        by_left.sort_by(|&a, &b| left(a).total_cmp(&left(b)));
        self.fills
            .iter()
            .enumerate()
            .map(|(index, (bbox, _))| {
                let reach = by_left.partition_point(|&other| left(other) <= bbox.0 + 2.0 * SNAP);
                by_left[..reach].iter().any(|&other| {
                    let outer = self.fills[other].0;
                    other != index
                        && pads(*bbox, outer)
                        && (area(outer) > area(*bbox)
                            || (area(outer) == area(*bbox) && other < index))
                })
            })
            .collect()
    }

    pub(super) fn push_edges(&mut self, subpath: &Subpath) {
        for segment in edges(subpath) {
            self.push(segment);
        }
    }

    pub(crate) fn discard(&mut self) {
        self.curved = false;
        self.subpaths.clear();
    }

    pub(super) fn push(&mut self, segment: Segment) {
        if self.segments.len() < MAX_SEGMENTS {
            self.segments.push(segment);
        }
    }
}

pub(super) fn distance_to_segment((px, py): Point, segment: &Segment) -> f64 {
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

pub(crate) fn curve_extent(points: [Point; 4]) -> Bbox {
    let (left, right) = curve_reach(points.map(|(x, _)| x));
    let (bottom, top) = curve_reach(points.map(|(_, y)| y));
    (left, bottom, right, top)
}

fn curve_reach([start, leaving, arriving, end]: [f64; 4]) -> (f64, f64) {
    let at = |t: f64| {
        let u = 1.0 - t;
        let ends = u * u * u * start + t * t * t * end;
        ends + 3.0 * u * t * (u * leaving + t * arriving)
    };
    let a = end - start + 3.0 * (leaving - arriving);
    let b = 2.0 * (start - 2.0 * leaving + arriving);
    let c = leaving - start;
    let root = (b * b - 4.0 * a * c).sqrt();
    let turns = [(-b - root) / (2.0 * a), (root - b) / (2.0 * a), -c / b];
    turns
        .into_iter()
        .filter(|t| (0.0..=1.0).contains(t))
        .map(at)
        .fold((start.min(end), start.max(end)), |(low, high), value| {
            (low.min(value), high.max(value))
        })
}

fn extent(subpath: &Subpath) -> Bbox {
    subpath.points.iter().fold(
        (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
        |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
    )
}

fn is_box(subpath: &Subpath) -> bool {
    let (x0, y0, x1, y1) = extent(subpath);
    let on_an_edge = |at: f64, low: f64, high: f64| (at - low).min(high - at) < 0.1;
    subpath.points.len() >= 4
        && y1 - y0 > THIN_FILL
        && subpath
            .points
            .iter()
            .all(|&(x, y)| on_an_edge(x, x0, x1) && on_an_edge(y, y0, y1))
}

pub(super) fn area(bbox: Bbox) -> f64 {
    (bbox.2 - bbox.0) * (bbox.3 - bbox.1)
}

pub(super) fn pads(inner: Bbox, outer: Bbox) -> bool {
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

pub(super) fn edges(subpath: &Subpath) -> impl Iterator<Item = Segment> + '_ {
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
