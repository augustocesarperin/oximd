use std::collections::{HashMap, HashSet};

use oximd_core::{BlockKind, HeadingSource, StructuredBlockRecord, StructuredPageRecord};

use super::BlockSemantics;
use super::document_title::{
    MAX_PAGES_WITHOUT_REPEATS, SMALLER_THAN_BODY, heading_lines_run_contiguously, page_edges,
    reads_as_figures,
};
use super::headings::numbered_heading_depth;
use crate::pipeline::prepare::text_normalization::squeeze_spaces;

pub(crate) fn demote_chart_label_headings(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let short_document = pages.len() < MAX_PAGES_WITHOUT_REPEATS;
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let edges = page_edges(page).filter(|_| short_document);
        for (block, block_semantics) in page.iter().zip(semantics.iter_mut()) {
            if block_semantics.kind != BlockKind::Heading
                || block_semantics.heading_source == Some(HeadingSource::Outline)
            {
                continue;
            }
            let text = block_semantics
                .heading_text
                .as_deref()
                .unwrap_or(block.text.as_str());
            let numbered = numbered_heading_depth(text).is_some();
            let small_at_the_edge = !numbered
                && edges.is_some_and(|(top, bottom, body_size)| {
                    let largest = block.line_sizes.iter().copied().fold(0.0, f64::max);
                    largest < body_size * SMALLER_THAN_BODY
                        && block
                            .bbox
                            .is_some_and(|bbox| bbox.3 <= top || bbox.1 >= bottom)
                });
            if small_at_the_edge
                || reads_as_figures(text)
                || (!numbered
                    && !heading_lines_run_contiguously(block, block_semantics.heading_line_count))
            {
                *block_semantics = BlockSemantics::default();
            }
        }
    }
}

pub(crate) fn demote_callout_labels(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let largest_heading = pages
        .iter()
        .zip(all_page_semantics.iter())
        .flat_map(|(page, semantics)| page.iter().zip(semantics))
        .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
        .map(|(block, _)| block.largest_size())
        .fold(0.0, f64::max);
    let mut labels: Vec<Label> = Vec::new();
    for (page_index, (page, semantics)) in pages.iter().zip(all_page_semantics.iter()).enumerate() {
        let Some(column) = TextColumn::measure(page) else {
            continue;
        };
        for (index, (block, candidate)) in page.iter().zip(semantics).enumerate() {
            let text = candidate
                .heading_text
                .as_deref()
                .unwrap_or(block.text.as_str());
            let is_a_title = candidate.kind == BlockKind::Heading;
            if !(is_a_title || block.no_title.is_some())
                || candidate.heading_source == Some(HeadingSource::Outline)
                || numbered_heading_depth(text).is_some()
            {
                continue;
            }
            let beside_the_text = column
                .sets_beside(block)
                .then(|| squeeze_spaces(text).to_lowercase());
            let titles_a_box = || {
                is_a_title
                    && block.largest_size() < largest_heading
                    && column.titles_a_box(page, semantics, index)
            };
            if beside_the_text.is_some() || titles_a_box() {
                labels.push(Label {
                    page: page_index,
                    index,
                    is_a_title,
                    beside_the_text,
                });
            }
        }
    }
    let mut pages_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for label in labels.iter().filter(|label| label.is_a_title) {
        if let Some(text) = &label.beside_the_text {
            pages_of.entry(text).or_default().push(label.page);
        }
    }
    let running: HashSet<&str> = pages_of
        .into_iter()
        .filter(|(_, pages)| runs_page_after_page(pages))
        .map(|(text, _)| text)
        .collect();
    for label in &labels {
        let text = label.beside_the_text.as_deref();
        let kind = if text.is_some_and(|text| running.contains(text)) {
            BlockKind::Furniture
        } else if label.is_a_title {
            BlockKind::Paragraph
        } else {
            continue;
        };
        all_page_semantics[label.page][label.index] = BlockSemantics::of_kind(kind);
    }
}

struct Label {
    page: usize,
    index: usize,
    is_a_title: bool,
    beside_the_text: Option<String>,
}

const MIN_RUNNING_TITLE_PAGES: usize = 3;

fn runs_page_after_page(pages: &[usize]) -> bool {
    let (Some(first), Some(last)) = (pages.iter().min(), pages.iter().max()) else {
        return false;
    };
    pages.len() >= MIN_RUNNING_TITLE_PAGES && pages.len() * 2 > last - first
}

const BODY_SIZE_TOLERANCE: f64 = 0.05;
const COLUMN_MIN_SPANS: usize = 3;
const COLUMN_SPAN_MIN_CHARS: usize = 4;
const BOX_ENTRY_EM: f64 = 0.25;
const BOX_MIN_INSET_EM: f64 = 0.5;

struct TextColumn {
    left: f64,
    right: f64,
    body_size: f64,
}

impl TextColumn {
    fn measure(page: &[StructuredBlockRecord]) -> Option<Self> {
        let (_, _, body_size) = page_edges(page)?;
        let (mut lefts, mut rights): (Vec<f64>, Vec<f64>) = page
            .iter()
            .flat_map(|block| block.lines.iter().flat_map(|line| &line.spans))
            .filter(|span| {
                (span.size - body_size).abs() <= body_size * BODY_SIZE_TOLERANCE
                    && span.text.trim().chars().count() >= COLUMN_SPAN_MIN_CHARS
            })
            .filter_map(|span| span.bbox.map(|bbox| (bbox.0, bbox.2)))
            .unzip();
        if lefts.len() < COLUMN_MIN_SPANS {
            return None;
        }
        lefts.sort_by(f64::total_cmp);
        rights.sort_by(f64::total_cmp);
        let decile = lefts.len() / 10;
        Some(Self {
            left: lefts[decile],
            right: rights[rights.len() - 1 - decile],
            body_size,
        })
    }

    fn sets_beside(&self, block: &StructuredBlockRecord) -> bool {
        block.largest_size() < self.body_size * SMALLER_THAN_BODY
            && block
                .bbox
                .is_some_and(|(x0, _, x1, _)| x1 <= self.left || x0 >= self.right)
    }

    fn titles_a_box(
        &self,
        page: &[StructuredBlockRecord],
        semantics: &[BlockSemantics],
        index: usize,
    ) -> bool {
        let Some((x0, _, x1, _)) = page[index].bbox else {
            return false;
        };
        let centred = ((x0 + x1) / 2.0 - (self.left + self.right) / 2.0).abs() <= self.body_size
            && x0 >= self.left + self.body_size;
        if !centred {
            return false;
        }
        let framed: Vec<(f64, f64)> = page
            .iter()
            .zip(semantics)
            .skip(index + 1)
            .map_while(|(block, semantics)| {
                let (x0, _, x1, _) = block.bbox.filter(|_| {
                    !matches!(semantics.kind, BlockKind::Heading | BlockKind::Furniture)
                })?;
                (x0 > self.left + self.body_size * BOX_ENTRY_EM).then_some((x0, x1))
            })
            .collect();
        if framed.is_empty() {
            return false;
        }
        let inner_left = framed
            .iter()
            .map(|&(x0, _)| x0)
            .fold(f64::INFINITY, f64::min);
        let inner_right = framed.iter().map(|&(_, x1)| x1).fold(0.0, f64::max);
        let (left_inset, right_inset) = (inner_left - self.left, self.right - inner_right);
        let inset = self.body_size * BOX_MIN_INSET_EM;
        left_inset >= inset
            && right_inset >= inset
            && (left_inset - right_inset).abs() <= self.body_size
    }
}
