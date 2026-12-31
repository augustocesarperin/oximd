use oximd_core::{
    Bbox, BlockRole, PageSignals, StructuredPageRecord, TableType, ends_with_page_reference,
};
use oximd_pdf::PdfOutlineEntry;

use super::structural_toc::{
    extract_toc_entry_parts, structural_text_has_substantial_prose, structured_block_is_toc_heading,
};

const MIN_BOOK_PAGES: usize = 20;
const MIN_FRONT_PAGES: usize = 24;
const FRONT_SHARE: usize = 8;
const BACK_STARTS_AT: f64 = 0.7;
const MIN_CONTENTS_ENTRIES: usize = 5;
const MIN_TITLED_CONTENTS_ENTRIES: usize = 2;
const MIN_INDEX_ENTRIES: usize = 8;
const IN_ORDER: f64 = 0.8;

struct Entry {
    initial: char,
    page: u32,
}

/// Only omit pages with their own navigation evidence. An intervening page
/// can be a plate, a table or a listing, even between two index pages.
pub(crate) fn take_navigation_pages(
    pages: &mut [StructuredPageRecord],
    signals: &[PageSignals],
    outline: &[PdfOutlineEntry],
) -> Vec<(usize, StructuredPageRecord)> {
    let count = pages.len();
    let front = (count / FRONT_SHARE).max(MIN_FRONT_PAGES).min(count);
    let back = (count as f64 * BACK_STARTS_AT) as usize;
    let mut navigation = Vec::new();
    let index = pages_under_the_index_bookmark(outline, count);
    for (at, page) in pages.iter_mut().enumerate() {
        let check_index = count >= MIN_BOOK_PAGES && at >= back;
        if at >= front && !check_index {
            continue;
        }
        let links = signals
            .get(at)
            .map_or(&[][..], |s| s.internal_links.as_slice());
        let in_index = check_index && index.contains(&(at + 1));
        if (at < front || in_index) && linked_navigation(page, links, count, in_index) {
            navigation.push((at, std::mem::take(page)));
            continue;
        }
        if page.iter().any(|block| {
            block.table_grid.is_some()
                || matches!(
                    block.role,
                    Some(BlockRole::Table | BlockRole::Code | BlockRole::Math | BlockRole::Caption)
                )
        }) {
            continue;
        }
        let contents =
            at < front && (lists_the_contents(page, count) || linked_directory(page, links, count));
        if contents || (check_index && lists_terms(page)) {
            navigation.push((at, std::mem::take(page)));
        }
    }
    navigation
}

fn pages_under_the_index_bookmark(
    outline: &[PdfOutlineEntry],
    count: usize,
) -> std::ops::Range<usize> {
    let mut entries = outline.iter();
    let Some(index) =
        entries.find(|entry| entry.page.is_some() && oximd_core::is_index_title(&entry.title))
    else {
        return 0..0;
    };
    let end = entries
        .find(|entry| entry.level <= index.level)
        .map_or(count + 1, |entry| entry.page.unwrap_or(0));
    index.page.unwrap_or(end)..end
}

fn linked_navigation(
    page: &StructuredPageRecord,
    links: &[Bbox],
    count: usize,
    index: bool,
) -> bool {
    if count < MIN_BOOK_PAGES || links.len() < MIN_CONTENTS_ENTRIES {
        return false;
    }
    let mut by_line: Vec<_> = links
        .iter()
        .map(|&(x, y, r, b)| ((y + b) * 0.5, x, r))
        .collect();
    by_line.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let annotated = |(x, y, r, b): Bbox| {
        let start = by_line.partition_point(|&(cy, ..)| cy < y);
        by_line[start..]
            .iter()
            .take_while(|&&(cy, ..)| cy <= b)
            .any(|&(_, left, right)| left < r && x < right)
    };
    let mut lines = 0;
    let mut references = 0;
    let mut numbered = 0;
    let mut previous = 0;
    for block in page {
        if matches!(block.role, Some(BlockRole::Math | BlockRole::Caption))
            || (block.lines.is_empty() && !block.text.trim().is_empty())
            || block.table_grid.as_ref().is_some_and(|grid| {
                index
                    || grid.len() != block.lines.len()
                    || block.table_type != Some(TableType::Spatial)
            })
        {
            return false;
        }
        for line in &block.lines {
            let text = line.text.trim();
            if text.is_empty() {
                continue;
            }
            let linked = line
                .spans
                .iter()
                .any(|s| !s.text.trim().is_empty() && s.bbox.is_some_and(annotated));
            if !linked && !index {
                if text.split_whitespace().all(|word| {
                    oximd_core::is_contents_title(word)
                        || oximd_core::roman_numeral_value(word).is_some()
                }) {
                    continue;
                }
                return false;
            }
            lines += 1;
            if index {
                if linked && text.ends_with(|c: char| c.is_ascii_digit()) {
                    references += 1;
                } else if structural_text_has_substantial_prose(text) {
                    return false;
                }
                continue;
            }
            let mut words = text.split_whitespace();
            let Some(section) = words.next() else {
                continue;
            };
            if section.contains('.') && section.split('.').all(|part| part.parse::<u32>().is_ok()) {
                numbered += 1;
            }
            if let Some(number) = words
                .next_back()
                .and_then(|word| word.parse::<usize>().ok())
            {
                if !(1..=count).contains(&number) || number < previous {
                    return false;
                }
                previous = number;
                references += 1;
            }
        }
    }
    if index {
        references >= MIN_INDEX_ENTRIES && references * 2 >= lines
    } else {
        references >= MIN_CONTENTS_ENTRIES
            && numbered * 2 >= lines
            && references as f64 >= lines as f64 * IN_ORDER
    }
}

fn linked_directory(page: &StructuredPageRecord, links: &[Bbox], page_count: usize) -> bool {
    if links.len() < MIN_CONTENTS_ENTRIES || page_count < MIN_BOOK_PAGES {
        return false;
    }
    let mut previous = 0usize;
    let mut entries = 0;
    let mut linked = 0;
    for block in page {
        if block.lines.is_empty() && !block.text.trim().is_empty() {
            return false;
        }
        for line in &block.lines {
            let text = line.text.trim();
            if text.is_empty() {
                continue;
            }
            if entries == 0
                && linked == 0
                && (oximd_core::is_contents_title(text)
                    || text.eq_ignore_ascii_case("list of figures")
                    || text.eq_ignore_ascii_case("list of tables"))
            {
                continue;
            }
            let prefix = text.trim_end_matches(|ch: char| ch.is_ascii_digit());
            let leaders = prefix
                .chars()
                .rev()
                .filter(|c| !c.is_whitespace())
                .take(3)
                .filter(|&c| c == '.')
                .count();
            let reference = text[prefix.len()..]
                .parse::<usize>()
                .ok()
                .filter(|_| leaders == 3);
            if let Some(number) = reference {
                if number == 0 || number > page_count || number < previous {
                    return false;
                }
                previous = number;
                entries += 1;
                if linked >= MIN_CONTENTS_ENTRIES {
                    continue;
                }
            }
            let annotated = line.spans.iter().any(|span| {
                span.text.chars().any(char::is_alphabetic)
                    && span.bbox.is_some_and(|(left, top, right, bottom)| {
                        let x = (left + right) * 0.5;
                        let y = (top + bottom) * 0.5;
                        links
                            .iter()
                            .any(|&(x0, y0, x1, y1)| y0 <= y && y <= y1 && x0 <= x && x <= x1)
                    })
            });
            if annotated {
                linked += 1;
            } else if reference.is_none() {
                return false;
            }
        }
    }
    entries >= MIN_CONTENTS_ENTRIES && linked >= MIN_CONTENTS_ENTRIES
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
    let entries = entries_of(page, at_least, |line| {
        titled || extract_toc_entry_parts(line).is_some()
    });
    in_order(&entries, |a, b| a.page <= b.page)
}

fn lists_terms(page: &StructuredPageRecord) -> bool {
    let entries = entries_of(page, MIN_INDEX_ENTRIES, ends_with_page_reference);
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

fn entries_of(
    page: &StructuredPageRecord,
    at_least: usize,
    matches: impl Fn(&str) -> bool,
) -> Vec<Entry> {
    let mut lines = 0;
    let mut entries = Vec::new();
    for block in page {
        let before = entries.len();
        for line in block
            .text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            lines += 1;
            if let Some(entry) = entry_of(line).filter(|_| matches(line)) {
                entries.push(entry);
            } else if line.len() < block.text.len() && structural_text_has_substantial_prose(line) {
                return Vec::new();
            }
        }
        if entries.len() == before && structural_text_has_substantial_prose(&block.text) {
            return Vec::new();
        }
    }
    if entries.len() < at_least || entries.len() * 2 < lines {
        return Vec::new();
    }
    entries
}

fn entry_of(line: &str) -> Option<Entry> {
    let (term, reference) = line
        .trim_end_matches('.')
        .rsplit_once(char::is_whitespace)?;
    if !oximd_core::is_page_reference_list(reference) {
        return None;
    }
    let page = reference.split(['-', '\u{2013}']).next()?;
    let initial = term.chars().find(|ch| ch.is_alphabetic())?;
    Some(Entry {
        initial: initial.to_lowercase().next()?,
        page: page.parse().ok()?,
    })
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
        take_navigation_pages(pages, &[], &[]);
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
    fn wrapped_titles_need_link_geometry_not_just_a_link_count() {
        use oximd_core::{StructuredLineRecord, StructuredSpanRecord};
        let mut records = Vec::new();
        let mut links = Vec::new();
        for n in 1..=6 {
            let title = format!("{n}.1 A longer title that spans two physical lines");
            let y = n as f64 * 30.0;
            let bbox = (20.0, y, 250.0, y + 12.0);
            links.push(bbox);
            let mut block = page(&[format!("{title}\ncontinued . . . . {n}")]).remove(0);
            block.lines = block
                .text
                .lines()
                .map(|text| StructuredLineRecord {
                    text: text.into(),
                    spans: vec![StructuredSpanRecord {
                        text: text.into(),
                        bbox: Some(bbox),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect();
            records.push(block);
        }
        assert!(linked_directory(&records, &links, 80));
        links[1].0 = 400.0;
        assert!(!linked_directory(&records, &links, 80));
    }

    #[test]
    fn linked_entries_need_both_page_evidence_and_structure() {
        use oximd_core::{StructuredLineRecord, StructuredSpanRecord};
        let mut links = Vec::new();
        let mut records = Vec::new();
        for n in 1..=10 {
            let y = n as f64 * 14.;
            links.push((30., y, 62., y + 8.));
            let text = format!("3.{n} Methods {}", 2 * n);
            let mut block = page(std::slice::from_ref(&text)).remove(0);
            block.lines.push(StructuredLineRecord {
                spans: vec![StructuredSpanRecord {
                    text: text.clone(),
                    bbox: Some((25., y, 390., y + 9.)),
                    ..Default::default()
                }],
                text,
                ..Default::default()
            });
            records.push(block);
        }
        assert!(linked_navigation(&records, &links, 80, false));
        let spans = &mut records[0].lines[0].spans;
        let mut right = spans[0].clone();
        spans[0].bbox = Some((30., 14., 37., 23.));
        right.bbox = Some((56., 14., 87., 23.));
        spans.push(right);
        assert!(linked_navigation(&records, &links, 80, false));
        assert!(!linked_navigation(&records, &links[1..], 80, false));
        for block in &mut records {
            block.lines[0].text = "Entry, 12".into();
        }
        assert!(!linked_navigation(&records, &links, 80, false));
        let outline = [("Index", 68), ("Colophon", 79)].map(|(title, page)| PdfOutlineEntry {
            title: title.into(),
            level: 1,
            page: Some(page),
        });
        assert_eq!(pages_under_the_index_bookmark(&outline, 80), 68..79);
        assert!(linked_navigation(&records, &links, 80, true));
        records.extend(prose(0));
        assert!(!linked_navigation(&records, &links, 80, true));
    }

    #[test]
    fn sorted_measurements_are_not_navigation_even_between_index_pages() {
        let data = page(
            &[
                "Annual yield",
                "Apples 2",
                "Beans 3",
                "Carrots 5",
                "Dates 6",
                "Figs 7",
                "Limes 8",
                "Oranges 9",
                "Pears 11",
            ]
            .map(str::to_owned),
        );
        let mut pages = book(
            vec![data.clone()],
            vec![index_page("abcd"), data, index_page("stuz")],
        );
        assert_eq!(cleared(&mut pages), [41, 43]);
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
