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

#[test]
fn nearly_collinear_rulings_merge_regardless_of_order() {
    let merged = merge_collinear(vec![
        ruling(100.0, 300.0, 360.0),
        ruling(100.0, 200.0, 230.0),
        ruling(100.4, 150.0, 360.0),
    ]);
    assert_eq!(spans(&merged), vec![(150.0, 360.0)]);
}

fn covered_by_trying_every_pair(fills: &[(Bbox, Vec<Segment>)]) -> Vec<bool> {
    use super::paths::{area, pads};
    fills
        .iter()
        .enumerate()
        .map(|(index, (bbox, _))| {
            fills.iter().enumerate().any(|(other, (outer, _))| {
                other != index
                    && pads(*bbox, *outer)
                    && (area(*outer) > area(*bbox)
                        || (area(*outer) == area(*bbox) && other < index))
            })
        })
        .collect()
}

#[test]
fn covering_fills_tried_from_the_left_agree_with_trying_every_pair() {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |range: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % range
    };
    for _ in 0..5_000 {
        let mut boxes: Vec<Bbox> = Vec::new();
        for _ in 0..(1 + next(12)) {
            let bbox = match (boxes.last().copied(), next(4)) {
                (Some((x0, y0, x1, y1)), 0 | 1) => {
                    let inset = |extent: f64, step: u64| -2.5 + extent * step as f64 / 40.0;
                    let (w, h) = (x1 - x0, y1 - y0);
                    (
                        x0 + inset(w, next(14)),
                        y0 + inset(h, next(14)),
                        x1 - inset(w, next(14)),
                        y1 - inset(h, next(14)),
                    )
                }
                (Some(bbox), 2) => bbox,
                _ => {
                    let (x0, y0) = (next(40) as f64 * 2.5, next(40) as f64 * 2.5);
                    (
                        x0,
                        y0,
                        x0 + 8.0 + next(30) as f64 * 2.5,
                        y0 + 8.0 + next(30) as f64 * 2.5,
                    )
                }
            };
            boxes.push(if next(50) == 0 {
                (f64::NAN, bbox.1, bbox.2, bbox.3)
            } else {
                bbox
            });
        }
        let paths = PathCollector {
            fills: boxes
                .iter()
                .enumerate()
                .map(|(index, &bbox)| {
                    let mark = index as f64;
                    (
                        bbox,
                        vec![Segment {
                            from: (mark, 0.0),
                            to: (mark, 1.0),
                        }],
                    )
                })
                .collect(),
            ..PathCollector::default()
        };
        let kept: Vec<f64> = paths
            .shading_edges()
            .map(|segment| segment.from.0)
            .collect();
        let expected: Vec<f64> = covered_by_trying_every_pair(&paths.fills)
            .into_iter()
            .enumerate()
            .filter(|&(_, covered)| !covered)
            .map(|(index, _)| index as f64)
            .collect();
        assert_eq!(kept, expected, "{boxes:?}");
    }
}
