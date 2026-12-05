use super::sides::{Piece, usual_size};
use super::*;

const GUTTER_MIN_EM: f64 = 0.5;
const GUTTER_MIN_PT: f64 = 1.0;
const CLEAR_MIN_SHARE: f64 = 0.6;
const TOUCHING_PT: f64 = 0.1;
const DRIFT_ROWS: usize = 8;
const STRAY_MIN_ROWS: usize = 5;
const DRIFT_MAX_SLOPE: f64 = 0.03;
const CROSSING_REACH: f64 = 2.0;

#[derive(Clone, Copy)]
pub(in crate::extract) struct Band {
    pub(super) left: f64,
    pub(super) right: f64,
}

impl Band {
    pub(super) fn width(self) -> f64 {
        self.right - self.left
    }

    fn center(self) -> f64 {
        (self.left + self.right) * 0.5
    }

    fn shared_with(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            right: self.right.min(other.right),
        }
    }
}

pub(super) struct Gutter {
    start: usize,
    gaps: Vec<Band>,
}

impl Gutter {
    pub(super) fn rows(&self) -> std::ops::Range<usize> {
        self.start..self.start + self.gaps.len()
    }

    pub(super) fn gaps(&self) -> &[Band] {
        &self.gaps
    }

    pub(super) fn cut<'r, 's>(
        &self,
        rows: &'r [Row<'s>],
        at: usize,
    ) -> (Piece<'r, 's>, Piece<'r, 's>) {
        let center = self.gaps[at - self.start].center();
        let spans = rows[at].1.as_slice();
        spans.split_at(spans.partition_point(|span| span.ink_x < center))
    }

    pub(super) fn part(&self, rows: std::ops::Range<usize>) -> Self {
        Self {
            start: rows.start,
            gaps: self.gaps[rows.start - self.start..rows.end - self.start].to_vec(),
        }
    }
}

pub(super) fn gaps_between_spans<'a>(
    spans: Piece<'a, 'a>,
    min_gap: f64,
) -> impl Iterator<Item = (usize, Band)> + 'a {
    let mut reach = spans
        .first()
        .map_or(f64::NEG_INFINITY, |span| ink_end(span));
    spans
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(move |(index, span)| {
            let band = Band {
                left: reach,
                right: span.ink_x,
            };
            reach = reach.max(ink_end(span));
            (band.width() >= min_gap).then_some((index, band))
        })
}

/// Every gutter of a region. They start in the gaps of a row, or of two rows at most an em apart
/// taken together, since lines of two columns seldom share a baseline.
pub(super) fn gutters(rows: &[Row], body: f64, drawn: &DrawnLines) -> Vec<Gutter> {
    let trail = Trail {
        rows,
        drawn,
        least: (body * GUTTER_MIN_EM).max(GUTTER_MIN_PT),
    };
    let mut found: Vec<Gutter> = Vec::new();
    let mut taken: Vec<Vec<Band>> = vec![Vec::new(); rows.len()];
    for (at, (_, spans)) in rows.iter().enumerate() {
        let seeds = with_the_row_beside(rows, at);
        for (_, gap) in gaps_between_spans(&seeds, usual_size(&seeds) * GUTTER_MIN_EM) {
            if clear_stretch(spans, gap).shared_with(gap).width() < trail.least {
                continue;
            }
            let mut from = gap.left;
            while from < gap.right {
                let next = first_between(&taken[at], from, gap.right);
                let part = Band {
                    left: from,
                    right: next.map_or(gap.right, |band| band.left.min(gap.right)),
                };
                if part.width() >= trail.least {
                    let gutter = trail.follow(at, part);
                    for (row, &band) in gutter.rows().zip(&gutter.gaps) {
                        taken[row].push(band);
                    }
                    found.push(gutter);
                    from = part.right;
                } else {
                    from = next.map_or(gap.right, |band| band.right);
                }
            }
        }
    }
    found
}

fn with_the_row_beside<'s>(rows: &[Row<'s>], at: usize) -> Vec<&'s TextSpanOut> {
    let (y, spans) = &rows[at];
    let mut seeds = spans.clone();
    if let Some((below, others)) = rows.get(at + 1) {
        if y - below <= usual_size(spans) * NEIGHBOUR_MAX_EM {
            seeds.extend(others);
            seeds.sort_by(|a, b| compare_f64_asc(a.ink_x, b.ink_x));
        }
    }
    seeds
}

fn first_between(taken: &[Band], from: f64, to: f64) -> Option<Band> {
    taken
        .iter()
        .copied()
        .filter(|band| band.right > from + TOUCHING_PT && band.left < to - TOUCHING_PT)
        .min_by(|a, b| a.left.total_cmp(&b.left).then(a.right.total_cmp(&b.right)))
}

fn clear_stretch(spans: &[&TextSpanOut], band: Band) -> Band {
    let shared = |stretch: Band| stretch.shared_with(band).width();
    let mut reach = f64::NEG_INFINITY;
    let mut widest: Option<Band> = None;
    let mut weigh = |stretch: Band| {
        if widest.is_none_or(|widest| shared(stretch) > shared(widest)) {
            widest = Some(stretch);
        }
    };
    for span in spans {
        if span.ink_x > reach {
            weigh(Band {
                left: reach,
                right: span.ink_x,
            });
        }
        reach = reach.max(ink_end(span));
    }
    let after = Band {
        left: reach,
        right: f64::INFINITY,
    };
    weigh(after);
    widest.unwrap_or(after)
}

struct Trail<'a, 's> {
    rows: &'a [Row<'s>],
    drawn: &'a DrawnLines,
    least: f64,
}

impl Trail<'_, '_> {
    fn follow(&self, seed: usize, band: Band) -> Gutter {
        let below = self.walk(seed, seed + 1..self.rows.len(), band);
        let near = &below[..below.len().min(DRIFT_ROWS)];
        let shared = near.iter().copied().fold(band, Band::shared_with);
        let upward = if shared.width() >= self.least {
            shared
        } else {
            near.last().copied().unwrap_or(band)
        };
        let beside_the_seed = upward.left < band.right && upward.right > band.left;
        let mut gaps = self.walk(
            seed,
            (0..seed).rev(),
            if beside_the_seed { upward } else { band },
        );
        gaps.reverse();
        let start = seed - gaps.len();
        gaps.push(band);
        gaps.extend(below);
        Gutter { start, gaps }
    }

    fn walk(&self, seed: usize, rows: impl Iterator<Item = usize>, mut band: Band) -> Vec<Band> {
        let mut settled = self.rows[seed].0;
        let mut previous = settled;
        let (mut ends, mut starts) = (Vec::new(), Vec::new());
        let mut gaps = Vec::new();
        for at in rows {
            let (y, spans) = &self.rows[at];
            let heights = (previous.min(*y), previous.max(*y));
            if self.drawn.cross(heights, band, self.least * CROSSING_REACH) {
                break;
            }
            let own = clear_stretch(spans, band);
            let mut narrowed = band.shared_with(own);
            if narrowed.width() <= 0.0 {
                break;
            }
            if own.left.is_finite() {
                ends.push(own.left);
            }
            if own.right.is_finite() {
                starts.push(-own.right);
            }
            if narrowed.width() < self.least {
                narrowed = Band {
                    left: farthest_of_the_last(&ends).unwrap_or(band.left),
                    right: farthest_of_the_last(&starts).map_or(band.right, |start| -start),
                };
                let drift = (narrowed.center() - band.center()).abs();
                let allowed = DRIFT_MAX_SLOPE * (y - settled).abs() + 0.5 * self.least;
                if narrowed.width() < self.least
                    || drift > allowed
                    || own.width() < CLEAR_MIN_SHARE * self.least
                {
                    break;
                }
                settled = *y;
            }
            band = narrowed;
            previous = *y;
            gaps.push(band.shared_with(own));
        }
        gaps
    }
}

fn farthest_of_the_last(reached: &[f64]) -> Option<f64> {
    let mut last = reached[reached.len().saturating_sub(DRIFT_ROWS)..].to_vec();
    last.sort_unstable_by(|a, b| b.total_cmp(a));
    last.get(usize::from(last.len() >= STRAY_MIN_ROWS)).copied()
}
