use crate::LayoutSpan;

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

impl XYCutStrategy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn partition_region(&self, spans: &[LayoutSpan]) -> Vec<Vec<LayoutSpan>> {
        let indices: Vec<usize> = (0..spans.len()).collect();
        let index_groups = self.partition_indexed(spans, &indices);
        index_groups
            .into_iter()
            .map(|group| group.into_iter().map(|i| spans[i]).collect())
            .collect()
    }

    fn partition_indexed(&self, all_spans: &[LayoutSpan], indices: &[usize]) -> Vec<Vec<usize>> {
        if indices.is_empty() {
            return Vec::new();
        }

        if indices.len() < self.min_spans_for_split {
            return vec![self.sort_indices(all_spans, indices)];
        }

        if let Some((left, right)) = self.find_horizontal_split_indexed(all_spans, indices) {
            let mut result = self.partition_indexed(all_spans, &left);
            result.extend(self.partition_indexed(all_spans, &right));
            return result;
        }

        if let Some((top, bottom)) = self.find_vertical_split_indexed(all_spans, indices) {
            let mut result = self.partition_indexed(all_spans, &top);
            result.extend(self.partition_indexed(all_spans, &bottom));
            return result;
        }

        vec![self.sort_indices(all_spans, indices)]
    }

    fn find_horizontal_split_indexed(
        &self,
        all_spans: &[LayoutSpan],
        indices: &[usize],
    ) -> Option<(Vec<usize>, Vec<usize>)> {
        let profile = self.horizontal_projection_indexed(all_spans, indices)?;
        let (valley_start, valley_end, valley_width) = self.find_valley(&profile)?;

        if valley_width < self.min_valley_width {
            return None;
        }

        let split_x = profile.origin + (valley_start + valley_end) as f32 / 2.0;

        let (left, right): (Vec<usize>, Vec<usize>) = indices
            .iter()
            .partition(|&&i| all_spans[i].right() <= split_x);

        if left.is_empty() || right.is_empty() {
            return None;
        }

        Some((left, right))
    }

    fn find_vertical_split_indexed(
        &self,
        all_spans: &[LayoutSpan],
        indices: &[usize],
    ) -> Option<(Vec<usize>, Vec<usize>)> {
        let profile = self.vertical_projection_indexed(all_spans, indices)?;
        let (valley_start, valley_end, valley_width) = self.find_valley(&profile)?;

        if valley_width < self.min_valley_width {
            return None;
        }

        let split_y = profile.origin + (valley_start + valley_end) as f32 / 2.0;

        let (top, bottom): (Vec<usize>, Vec<usize>) = indices
            .iter()
            .partition(|&&i| all_spans[i].top() <= split_y);

        if top.is_empty() || bottom.is_empty() {
            return None;
        }

        Some((top, bottom))
    }

    fn horizontal_projection_indexed(
        &self,
        all_spans: &[LayoutSpan],
        indices: &[usize],
    ) -> Option<ProjectionProfile> {
        let (x_min, x_max, _, _) = bounds(all_spans, indices)?;

        let width = (x_max - x_min).ceil() as usize;
        if width == 0 || width > MAX_PROJECTION_SIZE {
            return None;
        }
        let mut density = vec![0.0f32; width];

        for &i in indices {
            let span = &all_spans[i];
            let x_start = (span.left() - x_min).max(0.0).ceil() as usize;
            let x_end = (span.right() - x_min).ceil() as usize;
            let height = span.height();

            for bin in density.iter_mut().take(x_end.min(width)).skip(x_start) {
                *bin += height;
            }
        }

        Some(ProjectionProfile {
            density,
            origin: x_min,
        })
    }

    fn vertical_projection_indexed(
        &self,
        all_spans: &[LayoutSpan],
        indices: &[usize],
    ) -> Option<ProjectionProfile> {
        let (_, _, y_min, y_max) = bounds(all_spans, indices)?;

        let height = (y_max - y_min).ceil() as usize;
        if height == 0 || height > MAX_PROJECTION_SIZE {
            return None;
        }
        let mut density = vec![0.0f32; height];

        for &i in indices {
            let span = &all_spans[i];
            let y_start = (span.top() - y_min).max(0.0).ceil() as usize;
            let y_end = (span.bottom() - y_min).ceil() as usize;
            let width = span.width();

            for bin in density.iter_mut().take(y_end.min(height)).skip(y_start) {
                *bin += width;
            }
        }

        Some(ProjectionProfile {
            density,
            origin: y_min,
        })
    }

    fn find_valley(&self, profile: &ProjectionProfile) -> Option<(usize, usize, f32)> {
        if profile.density.is_empty() {
            return None;
        }

        let mut valleys = Vec::new();
        let mut in_valley = false;
        let mut valley_start = 0;

        for (i, &density) in profile.density.iter().enumerate() {
            if density == 0.0 {
                if !in_valley {
                    valley_start = i;
                    in_valley = true;
                }
            } else if in_valley {
                valleys.push((valley_start, i));
                in_valley = false;
            }
        }
        if in_valley {
            valleys.push((valley_start, profile.density.len()));
        }

        valleys
            .into_iter()
            .map(|(start, end)| (start, end, (end - start) as f32))
            .max_by(|a, b| a.2.total_cmp(&b.2))
    }

    fn sort_indices(&self, all_spans: &[LayoutSpan], indices: &[usize]) -> Vec<usize> {
        let mut sorted: Vec<usize> = indices.to_vec();
        sorted.sort_by(|&a, &b| {
            all_spans[a]
                .top()
                .total_cmp(&all_spans[b].top())
                .then(all_spans[a].left().total_cmp(&all_spans[b].left()))
                .then(all_spans[a].sequence.cmp(&all_spans[b].sequence))
        });
        sorted
    }
}

fn bounds(all_spans: &[LayoutSpan], indices: &[usize]) -> Option<(f32, f32, f32, f32)> {
    if indices.is_empty() {
        return None;
    }

    let mut x_min = f32::MAX;
    let mut x_max = f32::MIN;
    let mut y_min = f32::MAX;
    let mut y_max = f32::MIN;

    for &i in indices {
        let span = &all_spans[i];
        x_min = x_min.min(span.left());
        x_max = x_max.max(span.right());
        y_min = y_min.min(span.top());
        y_max = y_max.max(span.bottom());
    }

    Some((x_min, x_max, y_min, y_max))
}

struct ProjectionProfile {
    density: Vec<f32>,
    origin: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_span_from_points;

    fn span(index: usize, x: f32, y: f32, w: f32, h: f32) -> LayoutSpan {
        layout_span_from_points(index, x, y, x + w, y + h)
    }

    #[test]
    fn single_column_stays_one_group() {
        let strategy = XYCutStrategy::new();
        let spans = vec![
            span(0, 10.0, 10.0, 50.0, 10.0),
            span(1, 10.0, 25.0, 50.0, 10.0),
            span(2, 10.0, 40.0, 50.0, 10.0),
        ];
        let groups = strategy.partition_region(&spans);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 3);
    }

    #[test]
    fn two_columns_split_and_preserve_all_spans() {
        let mut strategy = XYCutStrategy::new();
        strategy.min_spans_for_split = 2;
        let spans = vec![
            span(0, 10.0, 10.0, 50.0, 10.0),
            span(1, 10.0, 25.0, 50.0, 10.0),
            span(2, 100.0, 10.0, 50.0, 10.0),
            span(3, 100.0, 25.0, 50.0, 10.0),
        ];
        let groups = strategy.partition_region(&spans);
        let total: usize = groups.iter().map(|g| g.len()).sum();
        assert_eq!(total, 4);
    }

    #[test]
    fn reading_order_is_top_then_left() {
        let strategy = XYCutStrategy::new();
        let spans = vec![
            span(0, 100.0, 40.0, 50.0, 10.0),
            span(1, 10.0, 10.0, 50.0, 10.0),
            span(2, 100.0, 10.0, 50.0, 10.0),
            span(3, 10.0, 40.0, 50.0, 10.0),
        ];
        let ordered = strategy.sort_indices(&spans, &[0, 1, 2, 3]);
        assert_eq!(ordered, vec![1, 2, 3, 0]);
    }

    #[test]
    fn narrow_gap_is_not_a_column_boundary() {
        let strategy = XYCutStrategy::new();
        let spans = vec![
            span(0, 10.0, 10.0, 30.0, 10.0),
            span(1, 45.0, 10.0, 30.0, 10.0),
        ];
        let groups = strategy.partition_region(&spans);
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn ragged_lines_of_one_column_keep_their_order() {
        let strategy = XYCutStrategy::new();
        let spans = vec![
            span(0, 148.0, 42.0, 259.0, 61.0),
            span(1, 148.0, 116.0, 191.0, 8.0),
            span(2, 148.0, 137.0, 242.0, 61.0),
            span(3, 148.0, 231.0, 302.0, 51.0),
            span(4, 148.0, 294.0, 132.0, 51.0),
            span(5, 148.0, 357.0, 259.0, 9.0),
            span(6, 395.0, 628.0, 114.0, 9.0),
        ];
        let order: Vec<usize> = strategy
            .partition_region(&spans)
            .into_iter()
            .flatten()
            .map(|span| span.sequence)
            .collect();
        assert_eq!(order, vec![0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn degenerate_ctm_does_not_abort() {
        let strategy = XYCutStrategy::new();
        let degenerate: f32 = 99_992_777_785_344.0;
        let spans = vec![
            span(0, 10.0, 10.0, 30.0, 10.0),
            span(1, 10.0, 25.0, 30.0, 10.0),
            span(2, 10.0, 40.0, 30.0, 10.0),
            span(3, 10.0, 55.0, 30.0, 10.0),
            span(4, 10.0, 70.0, 30.0, 10.0),
            span(5, degenerate, 10.0, 30.0, 10.0),
        ];
        let groups = strategy.partition_region(&spans);
        let total: usize = groups.iter().map(|g| g.len()).sum();
        assert_eq!(total, spans.len());
    }
}
