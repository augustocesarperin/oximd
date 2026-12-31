use std::collections::BTreeMap;

use oximd_core::Bbox;

const EDGE_STEP: f64 = 3.0;
const MARGIN_MAX_TEXT_SHARE: f64 = 0.2;

#[derive(Clone, Copy)]
pub(crate) struct TextFrame {
    left: f64,
    right: f64,
}

impl TextFrame {
    pub(crate) fn of_spread(pages: &[Vec<(Bbox, usize)>]) -> [Option<Self>; 2] {
        [0, 1].map(|side| {
            let placed: Vec<(Bbox, usize)> = pages
                .iter()
                .skip(side)
                .step_by(2)
                .flatten()
                .copied()
                .collect();
            Self::of(&placed)
        })
    }

    pub(crate) fn of(placed: &[(Bbox, usize)]) -> Option<Self> {
        let usual_edge = |edge_of: fn(Bbox) -> f64| {
            let mut chars_at: BTreeMap<i64, usize> = BTreeMap::new();
            for &(bbox, chars) in placed {
                *chars_at
                    .entry((edge_of(bbox) / EDGE_STEP).round() as i64)
                    .or_default() += chars;
            }
            chars_at
                .into_iter()
                .max_by_key(|&(_, chars)| chars)
                .map(|(step, _)| step as f64 * EDGE_STEP)
        };
        let frame = Self {
            left: usual_edge(|bbox| bbox.0)?,
            right: usual_edge(|bbox| bbox.2)?,
        };
        let total: usize = placed.iter().map(|(_, chars)| chars).sum();
        let outside: usize = placed
            .iter()
            .filter(|(bbox, _)| frame.leaves_out(*bbox))
            .map(|(_, chars)| chars)
            .sum();
        (outside as f64 <= total as f64 * MARGIN_MAX_TEXT_SHARE).then_some(frame)
    }

    pub(crate) fn leaves_out(&self, (left, _, right, _): Bbox) -> bool {
        right <= self.left || left >= self.right
    }

    pub(crate) fn is_left_of_text(&self, (_, _, right, _): Bbox) -> bool {
        right <= self.left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_as_full_as_its_neighbour_is_no_margin() {
        let column = |left: f64| ((left, 100.0, left + 230.0, 400.0), 900);

        assert!(TextFrame::of(&[column(40.0), column(300.0)]).is_none());
    }
}
