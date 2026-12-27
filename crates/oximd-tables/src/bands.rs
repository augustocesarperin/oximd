const MORE_LIKELY_THAN_NOT: f32 = 0.5;
const NEVER: f32 = -1e6;
const MIN_SHARED_REACH: f64 = 0.5;

pub(crate) fn grouped(
    members: &[usize],
    together: impl Fn(usize, usize) -> f32,
    apart: impl Fn(usize, usize) -> bool,
) -> Vec<Vec<usize>> {
    let count = members.len();
    let mut sums = vec![0.0; count * count];
    for (a, &one) in members.iter().enumerate() {
        for (b, &other) in members.iter().enumerate().filter(|&(b, _)| b != a) {
            sums[a * count + b] = if apart(one, other) {
                NEVER
            } else {
                together(one, other)
            };
        }
    }
    let mut groups: Vec<Vec<usize>> = members.iter().map(|&member| vec![member]).collect();
    let mut nearest: Vec<Option<(f32, usize)>> = (0..count)
        .map(|a| nearest_group(a, &sums, &groups))
        .collect();
    loop {
        let surest = nearest
            .iter()
            .enumerate()
            .filter_map(|(a, near)| near.map(|(sure, b)| (sure, a, b)))
            .max_by(|x, y| x.0.total_cmp(&y.0));
        let Some((sure, a, b)) = surest.filter(|near| near.0 > MORE_LIKELY_THAN_NOT) else {
            break;
        };
        let joining = std::mem::take(&mut groups[b]);
        groups[a].extend(joining);
        for c in (0..count).filter(|&c| c != a) {
            sums[a * count + c] += sums[b * count + c];
            sums[c * count + a] = sums[a * count + c];
        }
        nearest[b] = None;
        for c in 0..count {
            let Some((best, at)) = nearest[c] else {
                continue;
            };
            if c == a || at == a || at == b {
                nearest[c] = nearest_group(c, &sums, &groups);
            } else {
                let sure = sums[c * count + a] / (groups[c].len() * groups[a].len()) as f32;
                if sure > best {
                    nearest[c] = Some((sure, a));
                }
            }
        }
        debug_assert!(sure.is_finite());
    }
    groups.retain(|group| !group.is_empty());
    groups
}

fn nearest_group(a: usize, sums: &[f32], groups: &[Vec<usize>]) -> Option<(f32, usize)> {
    let count = groups.len();
    (0..count)
        .filter(|&b| b != a && !groups[b].is_empty())
        .map(|b| {
            let pairs = (groups[a].len() * groups[b].len()) as f32;
            (sums[a * count + b] / pairs, b)
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
}

pub(crate) fn without_doubles(
    mut bands: Vec<Vec<usize>>,
    reach: impl Fn(usize) -> (f64, f64),
    apart: impl Fn(usize, usize) -> bool,
) -> Vec<Vec<usize>> {
    let reach_of = |band: &[usize]| {
        band.iter()
            .map(|&text| reach(text))
            .fold((f64::MAX, f64::MIN), |(start, end), (from, to)| {
                (start.min(from), end.max(to))
            })
    };
    loop {
        let mut closest: Option<(f64, usize, usize)> = None;
        for a in 0..bands.len() {
            let one = reach_of(&bands[a]);
            for b in a + 1..bands.len() {
                let other = reach_of(&bands[b]);
                let shared = one.1.min(other.1) - one.0.max(other.0);
                let narrower = (one.1 - one.0).min(other.1 - other.0).max(f64::EPSILON);
                let share = shared / narrower;
                if share > MIN_SHARED_REACH
                    && closest.is_none_or(|(best, _, _)| share > best)
                    && !bands[a]
                        .iter()
                        .any(|&x| bands[b].iter().any(|&y| apart(x, y)))
                {
                    closest = Some((share, a, b));
                }
            }
        }
        let Some((_, a, b)) = closest else {
            return bands;
        };
        let joining = bands.remove(b);
        bands[a].extend(joining);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut groups: Vec<Vec<usize>>) -> Vec<Vec<usize>> {
        for group in &mut groups {
            group.sort_unstable();
        }
        groups.sort();
        groups
    }

    #[test]
    fn a_doubtful_tie_does_not_join_two_sure_groups() {
        let sure = |a: usize, b: usize| match (a.min(b), a.max(b)) {
            (0, 1) | (2, 3) => 0.9,
            (1, 2) => 0.7,
            _ => 0.1,
        };

        let groups = grouped(&[0, 1, 2, 3], sure, |_, _| false);

        assert_eq!(sorted(groups), [vec![0, 1], vec![2, 3]]);
    }

    #[test]
    fn texts_kept_apart_never_meet_in_one_group() {
        let groups = grouped(
            &[4, 5, 6],
            |_, _| 0.9,
            |a, b| a.min(b) == 4 && a.max(b) == 6,
        );

        assert_eq!(groups.len(), 2);
        assert!(
            !groups
                .iter()
                .any(|group| group.contains(&4) && group.contains(&6))
        );
    }

    #[test]
    fn a_band_over_another_joins_it_unless_both_hold_a_text_of_one_line() {
        let reach = |text: usize| [(0.0, 30.0), (5.0, 25.0), (40.0, 60.0)][text];
        let bands = || vec![vec![0], vec![1], vec![2]];

        assert_eq!(
            sorted(without_doubles(bands(), reach, |_, _| false)),
            [vec![0, 1], vec![2]]
        );
        assert_eq!(without_doubles(bands(), reach, |_, _| true).len(), 3);
    }
}
