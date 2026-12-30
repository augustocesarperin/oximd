use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Bar {
    pub(super) x0: f64,
    pub(super) x1: f64,
    pub(super) y: f64,
    pub(super) is_seen: bool,
}

impl Bar {
    pub(super) fn covers(&self, x0: f64, x1: f64) -> bool {
        self.x0 <= x0 && self.x1 >= x1
    }

    fn is_the_same_as(&self, other: &Bar) -> bool {
        [self.y - other.y, self.x0 - other.x0, self.x1 - other.x1]
            .iter()
            .all(|gap| gap.abs() <= SAME_BAR)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Wall {
    pub(super) x: f64,
    pub(super) y0: f64,
    pub(super) y1: f64,
}

pub(in crate::extract) struct Rules {
    pub(super) bars: Vec<Bar>,
    walls: Vec<Wall>,
}

const SAME_BAR: f64 = 0.5;
const CORNER: f64 = 1.0;
const WALL_MIN_EM: f64 = 1.1;
const IMAGE_BAR_MAX_HEIGHT: f64 = 1.5;

impl Rules {
    pub(in crate::extract) fn drawn(paths: &PathCollector, marks: &[Mark]) -> Self {
        let images = marks
            .iter()
            .filter(|mark| mark.kind == MarkKind::Picture)
            .map(|mark| mark.bbox)
            .filter(|(x0, y0, x1, y1)| y1 - y0 <= IMAGE_BAR_MAX_HEIGHT && x1 - x0 > y1 - y0)
            .map(|(x0, y0, x1, y1)| ((y0 + y1) / 2.0, x0, x1));
        let bars = paths.formula_bars().chain(images);
        let walls = paths.vertical_strokes();
        Self::new(
            bars.map(|(y, x0, x1)| Bar {
                x0,
                x1,
                y,
                is_seen: false,
            })
            .collect(),
            walls.map(|(x, y0, y1)| Wall { x, y0, y1 }).collect(),
        )
    }

    pub(in crate::extract) fn seen(
        bars: impl Iterator<Item = (f64, f64, f64)>,
        walls: impl Iterator<Item = (f64, f64, f64)>,
    ) -> Self {
        Self::new(
            bars.map(|(x0, x1, y)| Bar {
                x0,
                x1,
                y,
                is_seen: true,
            })
            .collect(),
            walls.map(|(x, y0, y1)| Wall { x, y0, y1 }).collect(),
        )
    }

    pub(super) fn new(mut bars: Vec<Bar>, mut walls: Vec<Wall>) -> Self {
        bars.retain(|bar| bar.y.is_finite() && (bar.x1 - bar.x0).is_finite());
        bars.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
        bars.dedup_by(|a, b| a.is_the_same_as(b));
        walls.retain(|wall| wall.x.is_finite() && (wall.y1 - wall.y0).is_finite());
        walls.sort_by(|a, b| a.x.total_cmp(&b.x));
        Self { bars, walls }
    }

    pub(super) fn without_frames(&self) -> Vec<Bar> {
        let is_a_corner = |x: f64, y: f64| {
            self.walls_between(x - CORNER, x + CORNER)
                .any(|wall| (wall.y0 - CORNER..=wall.y1 + CORNER).contains(&y))
        };
        self.bars
            .iter()
            .copied()
            .filter(|bar| !(is_a_corner(bar.x0, bar.y) && is_a_corner(bar.x1, bar.y)))
            .collect()
    }

    pub(super) fn part(&self, (left, right): (f64, f64), base: f64, size: f64) -> bool {
        self.walls_between(left, right).any(|wall| {
            wall.y1 - wall.y0 >= WALL_MIN_EM * size
                && wall.y0 <= base
                && wall.y1 >= base + AXIS_HEIGHT_EM * size
        })
    }

    fn walls_between(&self, left: f64, right: f64) -> impl Iterator<Item = &Wall> {
        let from = self.walls.partition_point(|wall| wall.x < left);
        self.walls[from..]
            .iter()
            .take_while(move |wall| wall.x <= right)
    }
}
