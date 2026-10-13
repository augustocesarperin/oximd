use oximd_core::{StructuredBlockRecord, StructuredSpanRecord};

use crate::ruled_tables::Bbox;

pub const PAGE_EDGE_ROLE: &str = "page_edge";
const BAND_SHARE: f64 = 0.1;
const GAP_EM: f64 = 1.0;
const MAX_CHARS: usize = 200;
const MAX_LINES: usize = 3;
const MAX_SIZE_RATIO: f64 = 1.2;
const MAX_BOLD_TOP_RATIO: f64 = 1.05;
const MIN_BODY_CHARS: usize = 200;
const NOTE_MARK_RATIO: f64 = 0.85;
const PROSE_WORDS: usize = 5;

pub fn mark_page_edges(blocks: &mut [StructuredBlockRecord], sheet: Bbox) {
    let Some(size) = page_body_size(blocks) else {
        return;
    };
    let band = (sheet.3 - sheet.1) * BAND_SHARE;
    let from_top = |bbox: Bbox| (bbox.1 - sheet.1, bbox.3 - sheet.1);
    let from_bottom = |bbox: Bbox| (sheet.3 - bbox.3, sheet.3 - bbox.1);
    let mut edges = standing_alone(blocks, size, band, MAX_BOLD_TOP_RATIO, from_top);
    edges.extend(standing_alone(
        blocks,
        size,
        band,
        MAX_SIZE_RATIO,
        from_bottom,
    ));
    let body_chars: usize = blocks
        .iter()
        .enumerate()
        .filter(|(at, _)| !edges.contains(at))
        .map(|(_, block)| block.text.chars().count())
        .sum();
    if body_chars < MIN_BODY_CHARS {
        return;
    }
    for at in edges {
        blocks[at]
            .semantic_role
            .get_or_insert_with(|| PAGE_EDGE_ROLE.to_string());
    }
}

fn standing_alone(
    blocks: &[StructuredBlockRecord],
    size: f64,
    band: f64,
    max_bold_ratio: f64,
    from_edge: impl Fn(Bbox) -> (f64, f64),
) -> Vec<usize> {
    let mut inward: Vec<(usize, f64, f64)> = blocks
        .iter()
        .enumerate()
        .filter_map(|(at, block)| {
            let bbox = block.bbox?;
            let (near, far) = from_edge(bbox);
            (far - near <= 3.0 * (bbox.2 - bbox.0)).then_some((at, near, far))
        })
        .collect();
    inward.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut alone = 0;
    let mut reached = f64::NEG_INFINITY;
    for (count, &(at, near, far)) in inward.iter().enumerate() {
        if count > 0 && near - reached >= size * GAP_EM {
            alone = count;
        }
        if far > band || !may_stand_at_the_edge(&blocks[at], size, max_bold_ratio) {
            break;
        }
        reached = reached.max(far);
    }
    inward[..alone].iter().map(|&(at, _, _)| at).collect()
}

fn may_stand_at_the_edge(block: &StructuredBlockRecord, size: f64, max_bold_ratio: f64) -> bool {
    let largest = block.line_sizes.iter().copied().fold(0.0, f64::max);
    let mut spans = block.lines.iter().flat_map(|line| &line.spans);
    let all =
        |set: fn(&StructuredSpanRecord) -> bool| !block.lines.is_empty() && spans.clone().all(set);
    let code = all(|span| span.is_monospace);
    let max_size_ratio = if all(|span| span.bold) {
        max_bold_ratio
    } else {
        MAX_SIZE_RATIO
    };
    let note = spans
        .next()
        .is_some_and(|first| first.size < largest * NOTE_MARK_RATIO);
    let text = block.text.trim_end();
    block.table_grid.is_none()
        && block.raw_lines.len() <= MAX_LINES
        && block.text.chars().count() <= MAX_CHARS
        && largest <= size * max_size_ratio
        && !code
        && !note
        && !reads_as_a_sentence(text)
        && !oximd_core::opens_a_caption(text)
}

pub fn reads_as_a_sentence(text: &str) -> bool {
    let text = text.trim_end();
    text.ends_with(':') || text.ends_with('.') && text.split_whitespace().count() >= PROSE_WORDS
}

pub fn page_body_size(blocks: &[StructuredBlockRecord]) -> Option<f64> {
    let mut sizes: Vec<(f64, usize)> = blocks
        .iter()
        .flat_map(|block| block.line_sizes.iter().copied().zip(&block.raw_lines))
        .filter(|(size, _)| size.is_finite() && *size > 0.0)
        .map(|(size, line)| (size, line.chars().count()))
        .collect();
    sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sizes.iter().map(|(_, chars)| chars).sum::<usize>() / 2;
    let mut seen = 0;
    sizes.into_iter().find_map(|(size, chars)| {
        seen += chars;
        (seen > half).then_some(size)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::StructuredLineRecord;

    const SHEET: Bbox = (0.0, 0.0, 600.0, 800.0);

    fn line(text: &str, top: f64, size: f64) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: text.to_string(),
            raw_lines: vec![text.to_string()],
            line_sizes: vec![size],
            lines: Vec::new(),
            bbox: Some((72.0, top, 400.0, top + size)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    fn body() -> StructuredBlockRecord {
        StructuredBlockRecord {
            bbox: Some((72.0, 90.0, 520.0, 700.0)),
            ..line(&"Words of the body run on. ".repeat(20), 90.0, 10.0)
        }
    }

    fn marked(mut blocks: Vec<StructuredBlockRecord>) -> Vec<bool> {
        mark_page_edges(&mut blocks, SHEET);
        blocks
            .iter()
            .map(|block| block.semantic_role.is_some())
            .collect()
    }

    #[test]
    fn a_title_and_a_number_alone_in_the_margins_are_page_edges() {
        let blocks = vec![
            line("Journal of Applied Things", 30.0, 8.0),
            line("98", 42.0, 8.0),
            body(),
            line("Page 3 of 6", 760.0, 8.0),
        ];

        assert_eq!(marked(blocks), [true, true, false, true]);
    }

    #[test]
    fn a_line_that_belongs_to_the_text_stays() {
        let close_to_the_text = vec![line("A short first line", 76.0, 10.0), body()];
        let large_title = vec![line("Chapter One", 30.0, 18.0), body()];
        let sentence = vec![
            body(),
            line(
                "This closing sentence stands alone at the foot of the page.",
                760.0,
                10.0,
            ),
        ];

        let caption = vec![body(), line("Figure 1.4 Access networks", 760.0, 10.0)];

        assert_eq!(marked(caption), [false, false]);
        assert_eq!(marked(close_to_the_text), [false, false]);
        assert_eq!(marked(large_title), [false, false]);
        assert_eq!(marked(sentence), [false, false]);
    }

    #[test]
    fn a_bold_line_a_little_larger_than_the_text_is_a_heading_below_the_running_title() {
        let set_in_bold = |text: &str, top: f64, size: f64| StructuredBlockRecord {
            lines: vec![StructuredLineRecord {
                text: text.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: text.to_string(),
                    size,
                    bold: true,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..line(text, top, size)
        };
        let blocks = vec![
            line("Combined Methods", 19.0, 9.0),
            set_in_bold("5. The dynamics", 53.0, 11.0),
            body(),
            set_in_bold("The dynamics | 333", 760.0, 11.0),
        ];
        let running_title = vec![set_in_bold("Combined Methods", 30.0, 10.0), body()];

        assert_eq!(marked(blocks), [true, false, false, true]);
        assert_eq!(marked(running_title), [true, false]);
    }

    #[test]
    fn a_sheet_with_hardly_any_text_keeps_all_of_it() {
        let cover = vec![line("Annual report", 30.0, 10.0), line("2026", 400.0, 10.0)];

        assert_eq!(marked(cover), [false, false]);
    }
}
