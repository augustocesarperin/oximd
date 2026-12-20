use super::paths::{CROSSING_SLACK, MAX_SEGMENTS, Subpath};
use super::*;
use oximd_core::bbox_union;

pub(super) fn node_box(paths: &[Subpath], sides: &[Segment]) -> Option<Bbox> {
    let drawn_with_rounded_corners = sides.len() <= 1
        && (5..=6).contains(&paths.len())
        && paths[..5].iter().all(|p| p.points.len() == 1);
    if drawn_with_rounded_corners {
        let [a, b, c, d, e] = std::array::from_fn(|i| paths[i].points[0]);
        let close = |v: f64| v.abs() <= CROSSING_SLACK;
        if close(a.0 - e.0)
            && close(a.1 - e.1)
            && close(a.0 + c.0 - b.0 - d.0)
            && close(a.1 + c.1 - b.1 - d.1)
            && (close(a.0 - c.0) && close(b.1 - d.1) || close(a.1 - c.1) && close(b.0 - d.0))
        {
            let bounds = [a, b, c, d]
                .into_iter()
                .map(|(x, y)| (x, y, x, y))
                .reduce(bbox_union)?;
            return ((bounds.2 - bounds.0).min(bounds.3 - bounds.1) >= MIN_READABLE_SIZE)
                .then_some(bounds);
        }
    }
    if !(4..=5).contains(&sides.len()) || paths.len() > 6 {
        return None;
    }
    let &(x, y) = paths.first()?.points.first()?;
    let end = paths.iter().rfind(|p| p.closed || p.points.len() > 1)?;
    let &(u, v) = end.points.last()?;
    if !paths[0].closed && (x - u).abs().max((y - v).abs()) > CROSSING_SLACK {
        return None;
    }
    let mut xs = [0.; 2];
    let mut ys = [0.; 2];
    let (mut nx, mut ny) = (0, 0);
    for s in sides.iter().filter(|s| s.from != s.to) {
        let ((x, y), (u, v)) = (s.from, s.to);
        if x == u && y != v && nx < 2 {
            xs[nx] = x;
            nx += 1;
        } else if y == v && x != u && ny < 2 {
            ys[ny] = y;
            ny += 1;
        } else {
            return None;
        }
    }
    if nx != 2 || ny != 2 {
        return None;
    }
    let b = (
        xs[0].min(xs[1]),
        ys[0].min(ys[1]),
        xs[0].max(xs[1]),
        ys[0].max(ys[1]),
    );
    ((b.2 - b.0).min(b.3 - b.1) >= MIN_READABLE_SIZE).then_some(b)
}

fn endpoint(nodes: &[Bbox], (x, y): Point, (u, v): Point) -> Option<(usize, f64)> {
    nodes
        .iter()
        .enumerate()
        .filter_map(|(i, &(l, b, r, t))| {
            let is_behind_the_arrow = (l + r - 2. * x) * (u - x) + (b + t - 2. * y) * (v - y) < 0.;
            if !is_behind_the_arrow {
                return None;
            }
            let gap = (l - x).max(x - r).max(b - y).max(y - t);
            let arrowhead = (t - b).min(r - l) / 3.;
            (-CROSSING_SLACK..=arrowhead)
                .contains(&gap)
                .then_some((i, gap.abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

impl PathCollector {
    pub(crate) fn node_frames(&self) -> &[Bbox] {
        &self.node_boxes
    }

    pub(crate) fn node_diagrams(&self) -> Vec<Bbox> {
        let nodes = &self.node_boxes;
        if nodes.len() < 3
            || self.segments.len() == MAX_SEGMENTS
            || nodes.len() * self.segments.len() > MAX_INTERSECTION_TESTS
        {
            return Vec::new();
        }
        let mut parent: Vec<_> = (0..nodes.len()).collect();
        for edge in &self.segments {
            let Some((i, a)) = endpoint(nodes, edge.from, edge.to) else {
                continue;
            };
            let Some((j, b)) = endpoint(nodes, edge.to, edge.from) else {
                continue;
            };
            let (p, q) = (nodes[i], nodes[j]);
            if i == j
                || a.min(b) > CROSSING_SLACK
                || (p.2.min(q.2) + SNAP >= p.0.max(q.0) && p.3.min(q.3) + SNAP >= p.1.max(q.1))
            {
                continue;
            }
            let group = root(&mut parent, i);
            let other = root(&mut parent, j);
            parent[other] = group;
        }
        let mut groups: Vec<_> = nodes.iter().map(|&b| (b, 0)).collect();
        for (i, &b) in nodes.iter().enumerate() {
            let (bounds, count) = &mut groups[root(&mut parent, i)];
            *bounds = bbox_union(*bounds, b);
            *count += 1;
        }
        groups
            .into_iter()
            .filter(|&(_, n)| n >= 3)
            .map(|((l, b, r, t), _)| (l - SNAP, b - SNAP, r + SNAP, t + SNAP))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_needs_connectors_between_separate_nodes() {
        let mut paths = PathCollector::default();
        for x in [10., 50., 90.] {
            if x == 50. {
                paths.move_to((x + 2., 10.));
                paths.line_to((x + 18., 10.));
                paths.curve_to((x + 20., 12.));
                paths.line_to((x + 20., 23.));
                paths.curve_to((x + 18., 25.));
                paths.line_to((x + 2., 25.));
                paths.curve_to((x, 23.));
                paths.line_to((x, 12.));
                paths.curve_to((x + 2., 10.));
                paths.close();
                paths.move_to((x, 10.));
            } else if x == 90. {
                paths.move_to((x, 17.5));
                for end in [(x + 10., 10.), (x + 20., 17.5), (x + 10., 25.), (x, 17.5)] {
                    paths.curve_to(end);
                }
                paths.close();
            } else {
                paths.rectangle([(x, 10.), (x + 20., 10.), (x + 20., 25.), (x, 25.)]);
            }
            paths.stroke();
        }
        assert!(paths.node_diagrams().is_empty());
        for x in [30., 70.] {
            paths.move_to((x, 17.));
            paths.line_to((x + 16., 17.));
            paths.stroke();
        }
        assert_eq!(paths.node_diagrams(), [(8., 8., 112., 27.)]);
    }

    #[test]
    fn a_short_arrow_points_away_from_its_source() {
        let nodes = [(0., 0., 20., 20.), (29., 0., 49., 20.)];
        assert_eq!(endpoint(&nodes, (24., 10.), (20., 10.)), Some((1, 5.)));
    }
}
