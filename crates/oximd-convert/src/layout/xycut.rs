use super::LayoutSpan;

const MAX_PROJECTION_SIZE: usize = 100_000;

pub struct XYCutStrategy {
    pub min_spans_for_split: usize,
    pub min_valley_width: f32,
}

impl Default for XYCutStrategy {
    fn default() -> Self {
        Self {
            min_spans_for_split: 5,
            min_valley_width: 15.0,
        }
    }
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
}

impl Axis {
    fn extent(self, span: &LayoutSpan) -> (f32, f32) {
        match self {
            Self::X => (span.x0, span.x1),
            Self::Y => (span.y0, span.y1),
        }
    }

    fn weight(self, span: &LayoutSpan) -> f32 {
        match self {
            Self::X => span.height(),
            Self::Y => span.width(),
        }
    }

    fn lies_before(self, span: &LayoutSpan, cut: f32) -> bool {
        match self {
            Self::X => span.x1 <= cut,
            Self::Y => span.y0 <= cut,
        }
    }
}

impl XYCutStrategy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn partition_region(&self, spans: &[LayoutSpan]) -> Vec<Vec<LayoutSpan>> {
        let mut groups = Vec::new();
        let mut pending = vec![(0..spans.len()).collect::<Vec<usize>>()];
        while let Some(indices) = pending.pop() {
            if indices.is_empty() {
                continue;
            }
            let (first, second) = if indices.len() >= self.min_spans_for_split {
                (Axis::X, Axis::Y)
            } else {
                (Axis::Y, Axis::X)
            };
            let split = (indices.len() >= 2)
                .then(|| {
                    self.split(spans, &indices, first)
                        .or_else(|| self.split(spans, &indices, second))
                })
                .flatten();
            match split {
                Some((before, after)) => {
                    pending.push(after);
                    pending.push(before);
                }
                None => groups.push(sorted(spans, indices)),
            }
        }
        groups
    }

    fn split(
        &self,
        spans: &[LayoutSpan],
        indices: &[usize],
        axis: Axis,
    ) -> Option<(Vec<usize>, Vec<usize>)> {
        let (origin, density) = projection(spans, indices, axis)?;
        let (start, end) = widest_empty_run(&density)?;
        if ((end - start) as f32) < self.min_valley_width {
            return None;
        }
        let cut = origin + (start + end) as f32 / 2.0;
        let (before, after): (Vec<usize>, Vec<usize>) = indices
            .iter()
            .partition(|&&index| axis.lies_before(&spans[index], cut));
        (!before.is_empty() && !after.is_empty()).then_some((before, after))
    }
}

fn projection(spans: &[LayoutSpan], indices: &[usize], axis: Axis) -> Option<(f32, Vec<f32>)> {
    let (low, high) = indices
        .iter()
        .map(|&index| axis.extent(&spans[index]))
        .fold((f32::MAX, f32::MIN), |(low, high), (start, end)| {
            (low.min(start), high.max(end))
        });
    let size = (high - low).ceil() as usize;
    if size == 0 || size > MAX_PROJECTION_SIZE {
        return None;
    }
    let mut density = vec![0.0f32; size];
    for &index in indices {
        let span = &spans[index];
        let (start, end) = axis.extent(span);
        let first = (start - low).max(0.0).ceil() as usize;
        let last = ((end - low).ceil() as usize).min(size);
        for bin in density.iter_mut().take(last).skip(first) {
            *bin += axis.weight(span);
        }
    }
    Some((low, density))
}

fn widest_empty_run(density: &[f32]) -> Option<(usize, usize)> {
    let mut runs = Vec::new();
    let mut start = None;
    for (index, &value) in density.iter().enumerate() {
        match (value == 0.0, start) {
            (true, None) => start = Some(index),
            (false, Some(run_start)) => {
                runs.push((run_start, index));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(run_start) = start {
        runs.push((run_start, density.len()));
    }
    runs.into_iter().max_by_key(|(start, end)| end - start)
}

fn sorted(spans: &[LayoutSpan], mut indices: Vec<usize>) -> Vec<LayoutSpan> {
    indices.sort_by(|&a, &b| {
        let (a, b) = (&spans[a], &spans[b]);
        a.y0.total_cmp(&b.y0)
            .then(a.x0.total_cmp(&b.x0))
            .then(a.sequence.cmp(&b.sequence))
    });
    indices.into_iter().map(|index| spans[index]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(index: usize, x: f32, y: f32, w: f32, h: f32) -> LayoutSpan {
        LayoutSpan::new(index, x, y, x + w, y + h)
    }

    fn order(strategy: &XYCutStrategy, spans: &[LayoutSpan]) -> Vec<usize> {
        strategy
            .partition_region(spans)
            .into_iter()
            .flatten()
            .map(|span| span.sequence)
            .collect()
    }

    #[test]
    fn single_column_stays_one_group() {
        let spans = vec![
            span(0, 10.0, 10.0, 50.0, 10.0),
            span(1, 10.0, 25.0, 50.0, 10.0),
            span(2, 10.0, 40.0, 50.0, 10.0),
        ];
        let groups = XYCutStrategy::new().partition_region(&spans);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 3);
    }

    #[test]
    fn two_columns_read_left_column_first() {
        let strategy = XYCutStrategy {
            min_spans_for_split: 2,
            ..XYCutStrategy::default()
        };
        let spans = vec![
            span(0, 100.0, 10.0, 50.0, 10.0),
            span(1, 10.0, 10.0, 50.0, 10.0),
            span(2, 100.0, 25.0, 50.0, 10.0),
            span(3, 10.0, 25.0, 50.0, 10.0),
        ];
        assert_eq!(order(&strategy, &spans), vec![1, 3, 0, 2]);
    }

    #[test]
    fn unsplit_groups_read_top_then_left() {
        let spans = vec![
            span(0, 100.0, 40.0, 50.0, 10.0),
            span(1, 10.0, 10.0, 50.0, 10.0),
            span(2, 100.0, 10.0, 50.0, 10.0),
            span(3, 10.0, 40.0, 50.0, 10.0),
        ];
        assert_eq!(order(&XYCutStrategy::new(), &spans), vec![1, 2, 3, 0]);
    }

    #[test]
    fn a_few_blocks_side_by_side_read_left_first_below_a_title() {
        let spans = vec![
            span(0, 10.0, 10.0, 60.0, 10.0),
            span(1, 100.0, 45.0, 80.0, 90.0),
            span(2, 20.0, 60.0, 40.0, 200.0),
            span(3, 100.0, 140.0, 80.0, 100.0),
        ];
        assert_eq!(order(&XYCutStrategy::new(), &spans), vec![0, 2, 1, 3]);
    }

    #[test]
    fn narrow_gap_is_not_a_column_boundary() {
        let spans = vec![
            span(0, 10.0, 10.0, 30.0, 10.0),
            span(1, 45.0, 10.0, 30.0, 10.0),
        ];
        assert_eq!(XYCutStrategy::new().partition_region(&spans).len(), 1);
    }

    #[test]
    fn ragged_lines_of_one_column_keep_their_order() {
        let spans = vec![
            span(0, 148.0, 42.0, 259.0, 61.0),
            span(1, 148.0, 116.0, 191.0, 8.0),
            span(2, 148.0, 137.0, 242.0, 61.0),
            span(3, 148.0, 231.0, 302.0, 51.0),
            span(4, 148.0, 294.0, 132.0, 51.0),
            span(5, 148.0, 357.0, 259.0, 9.0),
            span(6, 395.0, 628.0, 114.0, 9.0),
        ];
        assert_eq!(
            order(&XYCutStrategy::new(), &spans),
            vec![0, 1, 2, 3, 4, 5, 6]
        );
    }

    #[test]
    fn degenerate_ctm_does_not_abort() {
        let degenerate: f32 = 99_992_777_785_344.0;
        let mut spans: Vec<LayoutSpan> = (0..5)
            .map(|index| span(index, 10.0, 10.0 + 15.0 * index as f32, 30.0, 10.0))
            .collect();
        spans.push(span(5, degenerate, 10.0, 30.0, 10.0));
        let total: usize = XYCutStrategy::new()
            .partition_region(&spans)
            .iter()
            .map(Vec::len)
            .sum();
        assert_eq!(total, spans.len());
    }

    #[test]
    fn a_staircase_of_many_spans_does_not_exhaust_the_stack() {
        let spans: Vec<LayoutSpan> = (0..2_000)
            .map(|index| span(index, 0.0, 26.0 * index as f32, 10.0, 10.0))
            .collect();
        let strategy = XYCutStrategy {
            min_spans_for_split: 2,
            ..XYCutStrategy::default()
        };
        let order = std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || order(&strategy, &spans))
            .unwrap()
            .join()
            .unwrap();
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
