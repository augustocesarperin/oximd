use std::collections::HashMap;

use super::column::Column;

const PARAGRAPH_STEP: f64 = 1.25;
const PARAGRAPH_EXTRA_STEP_EM: f64 = 0.15;
const SAME_STEP: f64 = 1.08;
const FULL_MIN_SHARE: f64 = 0.6;
const FULL_MIN_LINES: usize = 3;
const COMMON_MIN_SHARE: f64 = 0.12;

pub(super) struct Step {
    pub(super) size: f64,
    pub(super) ems: f64,
    pub(super) is_inside: bool,
}

pub(super) fn is_wider(step: f64, usual: f64) -> bool {
    step > usual * PARAGRAPH_STEP && step > usual + PARAGRAPH_EXTRA_STEP_EM
}

pub(super) struct UsualSteps(HashMap<i64, Vec<f64>>);

impl UsualSteps {
    pub(super) fn of(columns: &[Column]) -> Self {
        let mut by_size: HashMap<i64, Vec<(f64, bool)>> = HashMap::new();
        for step in columns.iter().flat_map(Column::steps) {
            let alike = by_size.entry(size_key(step.size)).or_default();
            alike.push((step.ems, step.is_inside));
        }
        let usual = by_size
            .into_iter()
            .map(|(size, steps)| (size, inside_paragraphs(steps)));
        Self(usual.collect())
    }

    pub(super) fn nearest(&self, size: f64, step: f64) -> Option<f64> {
        let usual = self.0.get(&size_key(size))?;
        let reached = usual
            .iter()
            .copied()
            .filter(|usual| *usual <= step * SAME_STEP);
        reached.reduce(f64::max).or(usual.first().copied())
    }
}

fn size_key(size: f64) -> i64 {
    (size * 2.0).round() as i64
}

fn inside_paragraphs(mut steps: Vec<(f64, bool)>) -> Vec<f64> {
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let groups = alike(&steps);
    let middle = |group: &&[(f64, bool)]| group[(group.len() - 1) / 2].0;
    let found: Vec<f64> = groups
        .iter()
        .filter(|group| {
            let inside = group.iter().filter(|(_, is_inside)| *is_inside).count();
            inside >= FULL_MIN_LINES && inside as f64 >= group.len() as f64 * FULL_MIN_SHARE
        })
        .map(middle)
        .collect();
    if !found.is_empty() {
        return found;
    }
    let least = (steps.len() as f64 * COMMON_MIN_SHARE).max(2.0);
    groups
        .iter()
        .find(|group| group.len() as f64 >= least)
        .or(groups.first())
        .map(middle)
        .into_iter()
        .collect()
}

fn alike(steps: &[(f64, bool)]) -> Vec<&[(f64, bool)]> {
    let mut groups = Vec::new();
    let mut rest = steps;
    while let Some(&(smallest, _)) = rest.first() {
        let count = rest
            .iter()
            .take_while(|(step, _)| *step <= smallest * SAME_STEP)
            .count();
        let (group, larger) = rest.split_at(count);
        groups.push(group);
        rest = larger;
    }
    groups
}
