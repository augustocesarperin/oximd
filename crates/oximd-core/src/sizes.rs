pub const DEFAULT_BODY_SIZE: f64 = 11.0;

pub fn body_size_at(page_body_sizes: &[f64], page_index: usize) -> f64 {
    page_body_sizes
        .get(page_index)
        .copied()
        .unwrap_or(DEFAULT_BODY_SIZE)
}

pub fn median(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    let mut values: Vec<f64> = values.into_iter().collect();
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => None,
        len if len % 2 == 1 => Some(values[middle]),
        _ => Some(0.5 * (values[middle - 1] + values[middle])),
    }
}

pub fn weighted_median(weighted: impl IntoIterator<Item = (f64, usize)>) -> Option<f64> {
    let mut weighted: Vec<(f64, usize)> = weighted
        .into_iter()
        .filter(|&(_, weight)| weight > 0)
        .collect();
    weighted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = weighted.iter().map(|&(_, weight)| weight).sum::<usize>() / 2;
    let mut seen = 0;
    weighted.into_iter().find_map(|(value, weight)| {
        seen += weight;
        (seen > half).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_of_an_even_count_is_the_mean_of_the_middle_two() {
        assert_eq!(median([3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median([4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(std::iter::empty()), None);
    }

    #[test]
    fn the_size_most_text_is_set_in_outweighs_a_few_large_titles() {
        assert_eq!(
            weighted_median([(18.0, 20), (10.0, 900), (8.0, 100), (12.0, 0)]),
            Some(10.0)
        );
        assert_eq!(weighted_median([(9.0, 0)]), None);
    }
}
