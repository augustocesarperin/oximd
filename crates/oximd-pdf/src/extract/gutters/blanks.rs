//! Blanks drawn as strings of their own draw nothing, so the columns are found without them. Each
//! goes back to the text it is drawn with, where it parts words and paragraphs.

use super::*;

pub(super) fn put_back<'s>(regions: &mut [Region<'s>], blanks: Vec<&'s TextSpanOut>) {
    if blanks.is_empty() {
        return;
    }
    let mut drawn: Vec<(usize, usize, usize)> = Vec::new();
    for (region, parts) in regions.iter().enumerate() {
        for (row, (_, spans)) in parts.rows.iter().enumerate() {
            drawn.extend(spans.iter().map(|span| (span.seq, region, row)));
        }
    }
    drawn.sort_unstable();
    let extents: Vec<(f64, f64)> = regions.iter().map(Region::extent).collect();
    let mut alone: Vec<(usize, &TextSpanOut)> = Vec::new();
    for blank in blanks {
        let next = drawn.partition_point(|&(seq, ..)| seq < blank.seq);
        let around = || {
            [next.checked_sub(1), Some(next)]
                .into_iter()
                .flatten()
                .filter_map(|at| drawn.get(at))
        };
        let line = around().find(|&&(_, region, row)| {
            (regions[region].rows[row].0 - blank.level).abs() <= blank.size * SAME_BASELINE_EM
        });
        if let Some(&(_, region, row)) = line {
            regions[region].rows[row].1.push(blank);
        } else if let Some(&(_, region, _)) = around().find(|&&(_, region, _)| {
            let (left, right) = extents[region];
            left - blank.size <= blank.x && blank.x <= right + blank.size
        }) {
            alone.push((region, blank));
        }
    }
    for region in regions.iter_mut() {
        for (_, spans) in &mut region.rows {
            spans.sort_by(|a, b| left_to_right(a, b));
        }
    }
    for (region, blank) in alone {
        let rows = &mut regions[region].rows;
        let below = rows.partition_point(|(y, _)| *y >= blank.level);
        rows.insert(below, (blank.level, vec![blank]));
    }
}

impl Region<'_> {
    fn extent(&self) -> (f64, f64) {
        self.rows
            .iter()
            .map(|(_, spans)| side_extent(spans))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |all, row| {
                (all.0.min(row.0), all.1.max(row.1))
            })
    }
}
