use oximd_core::StructuredPageRecord;

use super::structural_toc::{
    structural_text_has_substantial_prose, structured_block_is_toc_heading,
};
use super::table_processing::block_lines;

const MIN_BOOK_PAGES: usize = 20;
const MIN_FRONT_PAGES: usize = 24;
const FRONT_SHARE: usize = 8;
const BACK_STARTS_AT: f64 = 0.7;
const MIN_CONTENTS_ENTRIES: usize = 5;
const MIN_TITLED_CONTENTS_ENTRIES: usize = 2;
const MIN_INDEX_ENTRIES: usize = 8;
const MAX_PAGE_DIGITS: usize = 4;
const IN_ORDER: f64 = 0.8;

struct Entry {
    initial: char,
    page: u32,
}

pub(super) fn clear_navigation_pages(pages: &mut [StructuredPageRecord]) -> usize {
    let count = pages.len();
    let front = (count / FRONT_SHARE).max(MIN_FRONT_PAGES).min(count);
    let back = (count as f64 * BACK_STARTS_AT) as usize;
    let mut navigation: Vec<usize> = (0..front)
        .filter(|&at| lists_the_contents(&pages[at], count))
        .collect();
    let index_pages: Vec<usize> = (back..count)
        .filter(|&at| count >= MIN_BOOK_PAGES && lists_terms(&pages[at]))
        .collect();
    if let (Some(&first), Some(&last)) = (index_pages.first(), index_pages.last()) {
        if index_pages.len() * 2 > last - first + 1 {
            navigation.extend((first..=last).filter(|&at| !holds_prose(&pages[at])));
        }
    }
    for &at in &navigation {
        pages[at].clear();
    }
    navigation.len()
}

fn lists_the_contents(page: &StructuredPageRecord, page_count: usize) -> bool {
    let titled = page.iter().any(structured_block_is_toc_heading);
    if !titled && page_count < MIN_BOOK_PAGES {
        return false;
    }
    let at_least = if titled {
        MIN_TITLED_CONTENTS_ENTRIES
    } else {
        MIN_CONTENTS_ENTRIES
    };
    let entries = entries_of(page, at_least);
    in_order(&entries, |a, b| a.page <= b.page)
}

fn lists_terms(page: &StructuredPageRecord) -> bool {
    let entries = entries_of(page, MIN_INDEX_ENTRIES);
    in_order(&entries, |a, b| a.initial <= b.initial)
}

fn in_order(entries: &[Entry], ordered: impl Fn(&Entry, &Entry) -> bool) -> bool {
    let steps = entries.len().saturating_sub(1);
    let kept = entries
        .windows(2)
        .filter(|pair| ordered(&pair[0], &pair[1]))
        .count();
    steps > 0 && kept as f64 >= steps as f64 * IN_ORDER
}

fn entries_of(page: &StructuredPageRecord, at_least: usize) -> Vec<Entry> {
    let lines: Vec<String> = page.iter().flat_map(block_lines).collect();
    let entries: Vec<Entry> = lines.iter().filter_map(|line| entry_of(line)).collect();
    if entries.len() < at_least || entries.len() * 2 < lines.len() || holds_prose(page) {
        return Vec::new();
    }
    entries
}

fn entry_of(line: &str) -> Option<Entry> {
    let (term, reference) = line
        .trim_end_matches('.')
        .rsplit_once(char::is_whitespace)?;
    let page = reference.split(['-', '\u{2013}']).next()?;
    if page.is_empty()
        || page.len() > MAX_PAGE_DIGITS
        || !reference
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '-' | '\u{2013}'))
    {
        return None;
    }
    let initial = term.chars().find(|ch| ch.is_alphabetic())?;
    Some(Entry {
        initial: initial.to_lowercase().next()?,
        page: page.parse().ok()?,
    })
}

fn holds_prose(page: &StructuredPageRecord) -> bool {
    page.iter()
        .filter(|block| {
            block_lines(block)
                .iter()
                .all(|line| entry_of(line).is_none())
        })
        .any(|block| structural_text_has_substantial_prose(&block.text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::StructuredBlockRecord;

    fn page(lines: &[String]) -> StructuredPageRecord {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| StructuredBlockRecord {
                index,
                text: line.clone(),
                raw_lines: vec![line.clone()],
                ..Default::default()
            })
            .collect()
    }

    fn prose(number: usize) -> StructuredPageRecord {
        page(&[
            format!("Section {number}"),
            "The service reads every message once and writes the answer to the log.".to_string(),
            "A second paragraph explains why the order of the messages matters here.".to_string(),
        ])
    }

    fn book(
        front: Vec<StructuredPageRecord>,
        back: Vec<StructuredPageRecord>,
    ) -> Vec<StructuredPageRecord> {
        front
            .into_iter()
            .chain((0..40).map(prose))
            .chain(back)
            .collect()
    }

    fn cleared(pages: &mut [StructuredPageRecord]) -> Vec<usize> {
        clear_navigation_pages(pages);
        (0..pages.len())
            .filter(|&at| pages[at].is_empty())
            .collect()
    }

    fn index_page(letters: &str) -> StructuredPageRecord {
        let entries: Vec<String> = letters
            .chars()
            .flat_map(|letter| {
                [
                    format!("{letter}bstract types, 12, 45"),
                    format!("{letter}rrays, 30\u{2013}32"),
                    format!("{letter}syncio module, 7, 190"),
                ]
            })
            .collect();
        page(&entries)
    }

    #[test]
    fn the_index_at_the_back_of_a_book_is_cleared() {
        let mut pages = book(
            Vec::new(),
            vec![index_page("abcd"), index_page("efgh"), index_page("stuz")],
        );

        assert_eq!(cleared(&mut pages), [40, 41, 42]);
    }

    #[test]
    fn contents_pages_at_the_front_are_cleared_after_a_cover() {
        let contents: Vec<String> =
            std::iter::once("Contents".to_string())
                .chain((1..=9).map(|chapter| {
                    format!("{chapter}. How to Build Part {chapter} {}", 11 * chapter)
                }))
                .collect();
        let cover = page(&[
            "Streams in Practice".to_string(),
            "Second Edition".to_string(),
        ]);
        let mut pages = book(vec![cover, page(&contents)], Vec::new());

        assert_eq!(cleared(&mut pages), [1]);
    }

    #[test]
    fn figures_in_no_order_and_prose_beside_an_index_stay() {
        let figures: Vec<String> = [
            "Revenue, net of returns 120",
            "Cost of sales 80",
            "Wages and benefits 61",
            "Amortization 9",
            "Taxes 14",
            "Depreciation 7",
            "Other income 3",
            "Equity 210",
            "Debt 95",
        ]
        .map(str::to_string)
        .to_vec();
        let mut last = index_page("abcd");
        last.push(prose(0).remove(1));
        let mut pages = book(vec![page(&figures)], vec![page(&figures), last]);

        assert!(cleared(&mut pages).is_empty());
    }
}
