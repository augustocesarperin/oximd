use std::collections::HashSet;

use oximd_core::{BlockRole, StructuredBlockRecord, StructuredPageRecord};

use super::{RUNNING_HEAD_MIN_PAGES, RepeatedLine, Sighting, has_words};

const TEXT_OVERLAP_EM: f64 = 0.3;
const PAGES_WITH_TEXT_SHARE: f64 = 0.2;
const MIN_PAGES_WITH_TEXT: usize = 2;
pub(super) const PAGE_AFTER_PAGE: usize = 10;
const TITLE_ROOM_EM: f64 = 2.0;

pub(super) struct PageText {
    pages: Vec<Vec<(f64, f64, f64, f64)>>,
}

impl PageText {
    pub(super) fn without(repeated: &[RepeatedLine], pages: &[StructuredPageRecord]) -> Self {
        let repeated: HashSet<(usize, usize)> = repeated
            .iter()
            .map(|repeated| (repeated.line.page, repeated.line.block))
            .collect();
        let text_of = |(page, blocks): (usize, &StructuredPageRecord)| {
            let text = blocks.iter().enumerate().filter(|&(block, record)| {
                !repeated.contains(&(page, block)) && is_text_of_the_page(record)
            });
            text.filter_map(|(_, record)| record.bbox).collect()
        };
        Self {
            pages: pages.iter().enumerate().map(text_of).collect(),
        }
    }

    pub(super) fn holds(&self, repeated: &RepeatedLine) -> bool {
        let RepeatedLine { line, .. } = repeated;
        let own = &self.pages[line.page];
        if own.is_empty() && repeated.pages_word_for_word >= RUNNING_HEAD_MIN_PAGES {
            return false;
        }
        let slack = line.size * TEXT_OVERLAP_EM;
        let column = own
            .iter()
            .filter(|&&(left, _, right, _)| left < line.right && right > line.left);
        let has_text_above = column
            .clone()
            .any(|&(_, _, _, bottom)| bottom <= line.top + slack);
        let room_below = column
            .map(|&(_, top, _, _)| top - line.bottom)
            .filter(|&room| room >= -slack)
            .min_by(f64::total_cmp);
        let heads_page_after_page = repeated.pages_in_a_row >= PAGE_AFTER_PAGE;
        let is_title = line.is_set_as_title
            && room_below.is_some_and(|room| room <= line.size * TITLE_ROOM_EM)
            && (!heads_page_after_page || repeated.pages_word_for_word <= 1);
        has_text_above && room_below.is_some()
            || is_title
            || !heads_page_after_page && self.reach(line, slack)
    }

    fn reach(&self, line: &Sighting, slack: f64) -> bool {
        let overlaps = |&(_, top, _, bottom): &(f64, f64, f64, f64)| {
            top < line.bottom - slack && bottom > line.top + slack
        };
        let others = self.pages.iter().enumerate();
        let reached = others
            .filter(|&(page, text)| page != line.page && text.iter().any(overlaps))
            .count();
        reached >= MIN_PAGES_WITH_TEXT
            && reached as f64 > (self.pages.len() - 1) as f64 * PAGES_WITH_TEXT_SHARE
    }
}

fn is_text_of_the_page(block: &StructuredBlockRecord) -> bool {
    block.left_out.is_none()
        && block.role != Some(BlockRole::PageEdge)
        && (has_words(&block.text) || block.table_grid.is_some())
}
