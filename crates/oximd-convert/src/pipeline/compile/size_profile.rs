use std::collections::BTreeSet;

use oximd_core::{BlockRole, DEFAULT_BODY_SIZE, StructuredPageRecord, median};

const SAME_STYLE_SIZE_RATIO: f64 = 1.05;
const PAGES_PER_RECURRENCE: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SizeProfile {
    pub(crate) body_size: f64,
    pub(crate) heading_sizes: Vec<f64>,
}

struct SizedLine {
    size: f64,
    chars: usize,
    page: usize,
}

struct SizeCluster {
    smallest: f64,
    size: f64,
    weight: usize,
    pages: BTreeSet<usize>,
}

pub(crate) fn size_profile(
    pages: &[StructuredPageRecord],
    body_sizes: &[f64],
    max_heading_levels: usize,
) -> SizeProfile {
    let lines: Vec<SizedLine> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, blocks)| blocks.iter().map(move |block| (page, block)))
        .filter(|(_, block)| block.role != Some(BlockRole::Furniture))
        .flat_map(|(page, block)| {
            block
                .raw_lines
                .iter()
                .zip(&block.line_sizes)
                .map(move |(line, &size)| SizedLine {
                    size,
                    chars: line.trim().chars().count(),
                    page,
                })
        })
        .filter(|line| line.chars > 0 && line.size > 0.0)
        .collect();

    let fallback_body =
        median(body_sizes.iter().copied().filter(|size| *size > 0.0)).unwrap_or(DEFAULT_BODY_SIZE);
    let clusters = size_clusters(lines);
    let Some(dominant) = clusters
        .iter()
        .max_by(|a, b| a.weight.cmp(&b.weight).then(a.size.total_cmp(&b.size)))
    else {
        return SizeProfile {
            body_size: fallback_body,
            heading_sizes: Vec::new(),
        };
    };

    let recurring = (pages.len() / PAGES_PER_RECURRENCE).max(pages.len().min(2));
    let body_size = fallback_body.max(dominant.size);
    let mut heading_sizes: Vec<f64> = clusters
        .iter()
        .filter(|cluster| cluster.pages.len() >= recurring)
        .filter(|cluster| cluster.smallest > body_size * SAME_STYLE_SIZE_RATIO)
        .map(|cluster| cluster.smallest)
        .collect();
    heading_sizes.sort_by(|a, b| b.total_cmp(a));
    heading_sizes.truncate(max_heading_levels);

    SizeProfile {
        body_size,
        heading_sizes,
    }
}

fn size_clusters(mut lines: Vec<SizedLine>) -> Vec<SizeCluster> {
    lines.sort_by(|a, b| a.size.total_cmp(&b.size));
    let mut clusters: Vec<SizeCluster> = Vec::new();
    let mut weighted_sum = 0.0;
    for line in lines {
        match clusters.last_mut() {
            Some(cluster) if line.size <= cluster.smallest * SAME_STYLE_SIZE_RATIO => {
                cluster.weight += line.chars;
                cluster.pages.insert(line.page);
                weighted_sum += line.size * line.chars as f64;
                cluster.size = weighted_sum / cluster.weight as f64;
            }
            _ => {
                weighted_sum = line.size * line.chars as f64;
                clusters.push(SizeCluster {
                    smallest: line.size,
                    size: line.size,
                    weight: line.chars,
                    pages: BTreeSet::from([line.page]),
                });
            }
        }
    }
    clusters
}

#[cfg(test)]
mod tests;
