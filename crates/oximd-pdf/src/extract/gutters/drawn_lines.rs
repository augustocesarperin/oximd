use super::Band;
use crate::ruled_tables::PathCollector;

const MIN_LINE_PT: f64 = 20.0;
const SAME_HEIGHT_PT: f64 = 1.0;
const MAX_BREAK_PT: f64 = 2.0;
const FRAME_MIN_SHARE: f64 = 0.5;
const FRAME_HEIGHT_PT: f64 = 3.0;

struct DrawnLine {
    y: f64,
    left: f64,
    right: f64,
}

pub(in crate::extract) struct DrawnLines(Vec<DrawnLine>);

impl DrawnLines {
    pub(in crate::extract) fn of(paths: &PathCollector) -> Self {
        let mut pieces: Vec<DrawnLine> = paths
            .rules_across()
            .filter(|(_, left, right)| right - left >= MIN_LINE_PT)
            .map(|(y, left, right)| DrawnLine { y, left, right })
            .collect();
        let height = |line: &DrawnLine| line.y.round_ties_even();
        pieces.sort_by(|a, b| {
            height(a)
                .total_cmp(&height(b))
                .then(a.left.total_cmp(&b.left))
        });
        let mut lines: Vec<DrawnLine> = Vec::new();
        for piece in pieces {
            match lines.last_mut() {
                Some(line)
                    if (line.y - piece.y).abs() <= SAME_HEIGHT_PT
                        && piece.left <= line.right + MAX_BREAK_PT =>
                {
                    line.right = line.right.max(piece.right);
                }
                _ => lines.push(piece),
            }
        }
        lines.sort_by(|a, b| a.y.total_cmp(&b.y));
        Self(lines)
    }

    fn between(&self, (bottom, top): (f64, f64)) -> impl Iterator<Item = &DrawnLine> {
        let from = self.0.partition_point(|line| line.y < bottom);
        self.0[from..].iter().take_while(move |line| line.y <= top)
    }

    pub(super) fn cross(&self, heights: (f64, f64), gutter: Band, reach: f64) -> bool {
        self.between(heights)
            .any(|line| line.left < gutter.left - reach && line.right > gutter.right + reach)
    }

    pub(super) fn framing(&self, heights: (f64, f64), side: Band, slack: f64) -> usize {
        let mut framed: Vec<f64> = self
            .between(heights)
            .filter(|line| {
                line.left >= side.left - slack
                    && line.right <= side.right + slack
                    && line.right - line.left >= side.width() * FRAME_MIN_SHARE
            })
            .map(|line| (line.y / FRAME_HEIGHT_PT).round_ties_even())
            .collect();
        framed.dedup();
        framed.len()
    }
}
