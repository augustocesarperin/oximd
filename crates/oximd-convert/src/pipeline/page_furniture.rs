use std::collections::HashSet;

use oximd_core::LeftOutReason;

use super::*;

const MIN_PAGES_FOR_DETECTION: usize = 4;
const BAND_FRACTION: f64 = 0.12;
const MAX_FURNITURE_CHARS: usize = 120;
const MAX_FURNITURE_LINES: usize = 3;
const MIN_FURNITURE_LETTERS: usize = 3;
const RUNNING_HEAD_MIN_PAGES: usize = 3;
const BODY_FURNITURE_MIN_PAGES: usize = 6;
const BODY_FURNITURE_MIN_WORDS: usize = 5;
const RUNNING_HEAD_HEIGHT_TOLERANCE_EM: f64 = 0.5;
const RUNNING_HEAD_SIZE_TOLERANCE: f64 = 0.1;
const RUNNING_HEAD_SLOT_PAGE_SHARE: usize = 4;
const RUNNING_HEAD_GAP_EM: f64 = 0.5;
const PAGE_NUMBER_MAX_DIGITS: usize = 4;
const NUMBERED_PAGES_MIN_SHARE: usize = 4;
pub(super) const PAGES_PER_FRAME_EXCEPTION: usize = 10;
const PAGE_NUMBER_STEPS: [u64; 2] = [1, 2];
const CHAPTER_NUMBER_MIN_SIZE: f64 = 1.5;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PageBand {
    Top,
    Bottom,
    Body,
    BodyDisplay,
    Mark,
}

type FurnitureKey = (PageBand, String);

struct FurnitureCandidate {
    key: FurnitureKey,
    top: f64,
    size: f64,
    numbers: Vec<u64>,
}

#[derive(Clone, Copy)]
enum FurnitureReach {
    Everywhere,
    AtHeight { top: f64, tolerance: f64 },
}

#[derive(Clone, Copy)]
struct RunningHeadSlot {
    band: PageBand,
    top: f64,
    tolerance: f64,
    size: f64,
    pages: usize,
}

impl RunningHeadSlot {
    fn fits(&self, band: PageBand, top: f64, size: f64) -> bool {
        band == self.band
            && (top - self.top).abs() <= self.tolerance
            && (size - self.size).abs() <= self.size * RUNNING_HEAD_SIZE_TOLERANCE
    }

    fn holds(&self, candidate: &FurnitureCandidate) -> bool {
        self.fits(candidate.key.0, candidate.top, candidate.size)
    }
}

fn occupied_slots(slots: &[RunningHeadSlot], min_pages: usize) -> Vec<RunningHeadSlot> {
    slots
        .iter()
        .filter(|slot| {
            slots
                .iter()
                .filter(|other| slot.fits(other.band, other.top, other.size))
                .map(|other| other.pages)
                .sum::<usize>()
                >= min_pages
        })
        .copied()
        .collect()
}

impl FurnitureReach {
    fn covers(self, candidate: &FurnitureCandidate) -> bool {
        match self {
            Self::Everywhere => true,
            Self::AtHeight { top, tolerance } => (candidate.top - top).abs() <= tolerance,
        }
    }
}

pub(super) fn mark_repeated_page_furniture(pages: &mut [StructuredPageRecord]) -> usize {
    if pages.len() < MIN_PAGES_FOR_DETECTION {
        return 0;
    }

    let geometries: Vec<Option<PageBandGeometry>> =
        pages.iter().map(|page| page_band_geometry(page)).collect();
    let numbered = mark_numbered_page_edges(pages, &geometries);

    let index_pages: Vec<bool> = pages
        .iter()
        .map(|page| super::table_processing::is_index_page(page))
        .collect();
    let (sightings, mut numbers_seen) = furniture_sightings(pages, &geometries, &index_pages);

    let rules = RepeatRules::for_pages(pages.len());
    let mut slots: Vec<RunningHeadSlot> = Vec::new();
    let furniture: HashMap<FurnitureKey, FurnitureReach> = sightings
        .into_iter()
        .filter_map(|(key, seen)| {
            let numbers = numbers_seen.remove(&key).unwrap_or_default();
            if is_numbered_series(&seen, &numbers) {
                return None;
            }
            rules
                .reach(key.0, &seen, &mut slots)
                .map(|reach| (key, reach))
        })
        .collect();
    if furniture.is_empty() {
        return numbered;
    }
    let slots = occupied_slots(
        &slots,
        (pages.len() / RUNNING_HEAD_SLOT_PAGE_SHARE).max(RUNNING_HEAD_MIN_PAGES),
    );
    numbered + mark_found_furniture(pages, &geometries, index_pages, &furniture, &slots)
}

type Sightings = HashMap<FurnitureKey, Vec<(usize, f64, f64)>>;
type NumbersSeen = HashMap<FurnitureKey, Vec<Vec<u64>>>;

fn furniture_sightings(
    pages: &[StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
    index_pages: &[bool],
) -> (Sightings, NumbersSeen) {
    let mut sightings: Sightings = HashMap::new();
    let mut numbers_seen: NumbersSeen = HashMap::new();
    for (page_index, (page, geometry)) in pages.iter().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        for candidate in page
            .iter()
            .filter_map(|block| page_furniture_candidate(block, geometry, index_pages[page_index]))
        {
            let seen = sightings.entry(candidate.key.clone()).or_default();
            if seen.last().map(|sighting| sighting.0) != Some(page_index) {
                seen.push((page_index, candidate.top, candidate.size));
                numbers_seen
                    .entry(candidate.key)
                    .or_default()
                    .push(candidate.numbers);
            }
        }
    }
    (sightings, numbers_seen)
}

fn page_furniture_candidate(
    block: &StructuredBlockRecord,
    geometry: &PageBandGeometry,
    index_page: bool,
) -> Option<FurnitureCandidate> {
    if super::image_ocr::is_figure_text(block)
        || index_page && super::table_processing::closes_an_index_entry(block)
    {
        return None;
    }
    furniture_candidate(block, geometry)
}

struct RepeatRules {
    pages: usize,
    everywhere: usize,
    body_repeats: usize,
}

impl RepeatRules {
    fn for_pages(pages: usize) -> Self {
        RepeatRules {
            pages,
            everywhere: (pages / 8).max(RUNNING_HEAD_MIN_PAGES),
            body_repeats: (pages / 20).max(BODY_FURNITURE_MIN_PAGES),
        }
    }

    fn reach(
        &self,
        band: PageBand,
        seen: &[(usize, f64, f64)],
        slots: &mut Vec<RunningHeadSlot>,
    ) -> Option<FurnitureReach> {
        match band {
            PageBand::Body => {
                return steady_height(seen, self.body_repeats);
            }
            PageBand::Mark => {
                return steady_height(seen, (self.pages / 2).max(BODY_FURNITURE_MIN_PAGES));
            }
            PageBand::BodyDisplay => {
                let reach = steady_height(seen, RUNNING_HEAD_MIN_PAGES)?;
                return (seen.len() >= BODY_FURNITURE_MIN_PAGES).then_some(reach);
            }
            PageBand::Top | PageBand::Bottom => {}
        }
        let steady = steady_height(seen, RUNNING_HEAD_MIN_PAGES.max(seen.len().div_ceil(2)));
        if let Some(FurnitureReach::AtHeight { top, tolerance }) = steady {
            slots.push(RunningHeadSlot {
                band,
                top,
                tolerance,
                size: seen.iter().map(|sighting| sighting.2).fold(0.0, f64::max),
                pages: seen.len(),
            });
        }
        if seen.len() >= self.everywhere && steady.is_some() {
            return Some(FurnitureReach::Everywhere);
        }
        steady
    }
}

fn mark_found_furniture(
    pages: &mut [StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
    index_pages: Vec<bool>,
    furniture: &HashMap<FurnitureKey, FurnitureReach>,
    slots: &[RunningHeadSlot],
) -> usize {
    let mut marked = 0;
    for ((page, geometry), index) in pages.iter_mut().zip(geometries).zip(index_pages) {
        let Some(geometry) = geometry else {
            continue;
        };
        let reasons: Vec<Option<LeftOutReason>> = page
            .iter()
            .enumerate()
            .map(|(at, block)| {
                if block.left_out.is_some() {
                    return None;
                }
                let candidate = page_furniture_candidate(block, geometry, index)?;
                let repeated = furniture
                    .get(&candidate.key)
                    .is_some_and(|reach| reach.covers(&candidate));
                if repeated {
                    return Some(LeftOutReason::RepeatedLine);
                }
                let titles_the_page = reads_as_title(&block.text)
                    && slots.iter().any(|slot| slot.holds(&candidate))
                    && stands_apart_from_text_below(page, at, candidate.size);
                titles_the_page.then_some(LeftOutReason::RunningTitle)
            })
            .collect();
        for (block, reason) in page.iter_mut().zip(reasons) {
            if let Some(reason) = reason {
                block.leave_out(reason);
                marked += 1;
            }
        }
    }
    marked
}

fn mark_numbered_page_edges(
    pages: &mut [StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
) -> usize {
    let Some(offset) = page_number_offset(pages, geometries) else {
        return 0;
    };
    let mut marked = 0;
    for (page_index, (page, geometry)) in pages.iter_mut().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        let number = page_index as i64 + offset;
        for block in page.iter_mut() {
            if edge_page_numbers(block, geometry).contains(&number) {
                block.leave_out(if looks_standalone_page_number_block(block) {
                    LeftOutReason::PageNumber
                } else {
                    LeftOutReason::NumberedEdge
                });
                marked += 1;
            }
        }
    }
    marked
}

fn page_number_offset(
    pages: &[StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
) -> Option<i64> {
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for (page_index, (page, geometry)) in pages.iter().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        let offsets: HashSet<i64> = page
            .iter()
            .flat_map(|block| edge_page_numbers(block, geometry))
            .map(|number| number - page_index as i64)
            .collect();
        for offset in offsets {
            *votes.entry(offset).or_default() += 1;
        }
    }
    let needed = (pages.len() / NUMBERED_PAGES_MIN_SHARE).max(MIN_PAGES_FOR_DETECTION);
    votes
        .into_iter()
        .filter(|&(_, count)| count >= needed)
        .max_by_key(|&(offset, count)| (count, -offset.abs()))
        .map(|(offset, _)| offset)
}

fn edge_page_numbers(block: &StructuredBlockRecord, geometry: &PageBandGeometry) -> Vec<i64> {
    let Some((_, y0, _, y1)) = block.bbox else {
        return Vec::new();
    };
    let text = block.text.trim();
    let at_edge = y1 <= geometry.top_limit || y0 >= geometry.bottom_limit;
    if !at_edge
        || super::image_ocr::is_figure_text(block)
        || text.chars().count() > MAX_FURNITURE_CHARS
        || block.raw_lines.len() != 1
    {
        return Vec::new();
    }
    let words: Vec<&str> = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    [words.first(), words.last()]
        .into_iter()
        .flatten()
        .filter(|word| {
            word.len() <= PAGE_NUMBER_MAX_DIGITS && word.bytes().all(|b| b.is_ascii_digit())
        })
        .filter_map(|word| word.parse().ok())
        .collect()
}

fn reads_as_title(text: &str) -> bool {
    !text.trim_end().ends_with(['.', ',', ';', ':'])
}

fn stands_apart_from_text_below(page: &[StructuredBlockRecord], at: usize, size: f64) -> bool {
    let Some((_, top, _, bottom)) = page[at].bbox else {
        return false;
    };
    page.iter()
        .filter_map(|block| block.bbox)
        .filter(|&(_, other_top, _, _)| other_top > top + size / 2.0)
        .all(|(_, other_top, _, _)| other_top - bottom >= size * RUNNING_HEAD_GAP_EM)
}

fn steady_height(seen: &[(usize, f64, f64)], min_pages: usize) -> Option<FurnitureReach> {
    if seen.len() < min_pages {
        return None;
    }
    let mut tops: Vec<f64> = seen.iter().map(|sighting| sighting.1).collect();
    tops.sort_by(f64::total_cmp);
    let top = tops[tops.len() / 2];
    let size = seen.iter().map(|sighting| sighting.2).fold(0.0, f64::max);
    let tolerance = size.max(1.0) * RUNNING_HEAD_HEIGHT_TOLERANCE_EM;
    let steady = tops
        .iter()
        .filter(|candidate| (**candidate - top).abs() <= tolerance)
        .count();
    (steady >= min_pages).then_some(FurnitureReach::AtHeight { top, tolerance })
}

pub(super) fn settle_page_edges(pages: &mut [StructuredPageRecord], remove: bool) {
    let is_edge = |block: &StructuredBlockRecord| {
        block.semantic_role.as_deref() == Some(oximd_pdf::PAGE_EDGE_ROLE)
    };
    let text_reaches: Vec<(f64, f64)> = pages
        .iter()
        .map(|page| {
            page.iter()
                .filter(|block| block.semantic_role.is_none())
                .filter_map(|block| block.bbox)
                .fold((f64::MAX, f64::MIN), |(top, bottom), bbox| {
                    (top.min(bbox.1), bottom.max(bbox.3))
                })
        })
        .collect();
    let exceptions = pages.len() / PAGES_PER_FRAME_EXCEPTION;
    for block in pages.iter_mut().flat_map(|page| page.iter_mut()) {
        if !is_edge(block) {
            continue;
        }
        let in_margin = block.bbox.is_some_and(|(_, top, _, bottom)| {
            let reached = |&&(first, last): &&(f64, f64)| first < bottom && last > top;
            text_reaches.iter().filter(reached).count() <= exceptions
        });
        block.semantic_role = None;
        if remove && in_margin {
            block.leave_out(LeftOutReason::Margin);
        }
    }
}

pub(super) fn remove_repeated_page_furniture(
    pages: StructuredDocumentRecord,
) -> StructuredDocumentRecord {
    let mut pages = pages;
    mark_repeated_page_furniture(pages.as_mut_slice());
    pages
}

pub(super) fn mark_standalone_page_number_blocks(pages: &mut [StructuredPageRecord]) -> usize {
    let mut marked = 0usize;
    for page in pages.iter_mut() {
        let Some(geometry) = page_band_geometry(page) else {
            continue;
        };
        for at in 0..page.len() {
            let block = &page[at];
            if block.semantic_role.as_deref() == Some("furniture")
                || super::image_ocr::is_figure_text(block)
                || block.table_grid.is_some()
                || !looks_standalone_page_number_block(block)
                || is_part_of_an_index_entry(page, at)
            {
                continue;
            }
            let Some((x0, y0, x1, y1)) = block.bbox else {
                continue;
            };
            let in_band = y1 <= geometry.top_limit || y0 >= geometry.bottom_limit;
            let size = average_positive_line_size(&block.line_sizes, geometry.median_size);
            if size >= geometry.median_size * CHAPTER_NUMBER_MIN_SIZE {
                continue;
            }
            if !in_band {
                let text = block.text.trim();
                if block.raw_lines.len() > 1 || !text.contains(|ch: char| ch.is_ascii_digit()) {
                    continue;
                }
                let body_value = size >= geometry.median_size * oximd_core::SCRIPT_MAX_SIZE_RATIO
                    && text.bytes().all(|ch| ch.is_ascii_digit());
                if body_value && !inside_another_block(page, at, (x0 + x1) / 2.0, (y0 + y1) / 2.0) {
                    continue;
                }
            }
            page[at].leave_out(LeftOutReason::PageNumber);
            marked += 1;
        }
    }
    marked
}

fn inside_another_block(page: &[StructuredBlockRecord], at: usize, x: f64, y: f64) -> bool {
    page.iter().enumerate().any(|(other, block)| {
        other != at
            && block
                .bbox
                .is_some_and(|(x0, y0, x1, y1)| x0 < x && x < x1 && y0 < y && y < y1)
    })
}

pub(in crate::pipeline) fn is_part_of_an_index_entry(
    page: &[StructuredBlockRecord],
    at: usize,
) -> bool {
    let text = page[at].text.trim();
    let mut letters = text.chars();
    if let (Some(letter), None) = (letters.next(), letters.next()) {
        return letter.is_uppercase()
            && page.get(at + 1).is_some_and(|next| {
                !looks_standalone_page_number_block(next)
                    && next
                        .text
                        .chars()
                        .find(|ch| ch.is_alphabetic())
                        .is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
            });
    }
    oximd_core::is_page_reference_list(text)
        && at
            .checked_sub(1)
            .is_some_and(|before| page[before].text.trim_end().ends_with(','))
}

fn looks_standalone_page_number_block(block: &StructuredBlockRecord) -> bool {
    let text = squeeze_spaces(block.text.as_str());
    if text.is_empty() || text.chars().count() > 12 {
        return false;
    }
    if looks_page_edge_marker_block(text.as_str()) {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("page ") {
        let rest = lower.trim_start_matches("page ").trim();
        return !rest.is_empty()
            && rest
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '-' || ch.is_whitespace());
    }
    text.chars().all(|ch| {
        ch.is_ascii_digit()
            || matches!(
                ch,
                'i' | 'v' | 'x' | 'l' | 'c' | 'I' | 'V' | 'X' | 'L' | 'C' | '-' | '–'
            )
            || ch.is_whitespace()
    }) && text.chars().any(|ch| ch.is_ascii_alphanumeric())
        && !text.chars().any(|ch| {
            ch.is_ascii_alphabetic()
                && !matches!(
                    ch,
                    'i' | 'v' | 'x' | 'l' | 'c' | 'I' | 'V' | 'X' | 'L' | 'C'
                )
        })
}

struct PageBandGeometry {
    top_limit: f64,
    bottom_limit: f64,
    median_size: f64,
}

fn page_band_geometry(page: &[StructuredBlockRecord]) -> Option<PageBandGeometry> {
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut sizes: Vec<f64> = Vec::new();
    for block in page {
        let Some((_, y0, _, y1)) = block.bbox else {
            continue;
        };
        min_y = min_y.min(y0);
        max_y = max_y.max(y1);
        sizes.extend(
            block
                .line_sizes
                .iter()
                .copied()
                .filter(|size| size.is_finite() && *size > 0.0),
        );
    }
    let span = max_y - min_y;
    if !span.is_finite() || span <= 1.0 {
        return None;
    }
    let band = (span * BAND_FRACTION).clamp(18.0, 110.0);
    sizes.sort_by(|a, b| a.total_cmp(b));
    let median_size = if sizes.is_empty() {
        10.0
    } else {
        sizes[sizes.len() / 2]
    };
    Some(PageBandGeometry {
        top_limit: min_y + band,
        bottom_limit: max_y - band,
        median_size,
    })
}

fn furniture_candidate(
    block: &StructuredBlockRecord,
    geometry: &PageBandGeometry,
) -> Option<FurnitureCandidate> {
    let (_, y0, _, y1) = block.bbox?;
    let band = if y1 <= geometry.top_limit {
        PageBand::Top
    } else if y0 >= geometry.bottom_limit {
        PageBand::Bottom
    } else {
        PageBand::Body
    };

    let text = block.text.trim();
    if text.is_empty() || text.chars().count() > MAX_FURNITURE_CHARS {
        return None;
    }
    if block.raw_lines.len() > MAX_FURNITURE_LINES {
        return None;
    }

    let block_max_size = block
        .line_sizes
        .iter()
        .copied()
        .filter(|size| size.is_finite())
        .fold(0.0_f64, f64::max);
    let sentence = text.split_whitespace().count() >= BODY_FURNITURE_MIN_WORDS;
    let large = block_max_size > geometry.median_size * 1.35;
    let band = match band {
        PageBand::Body if !sentence => PageBand::Mark,
        _ if large && !sentence => PageBand::Mark,
        PageBand::Body if block_max_size > geometry.median_size * 1.1 => PageBand::BodyDisplay,
        _ if large => PageBand::BodyDisplay,
        band => band,
    };
    if block.table_grid.is_some() || oximd_markdown::set_in_code_font(&block.lines) {
        return None;
    }
    if text.chars().filter(|ch| ch.is_alphabetic()).count() < MIN_FURNITURE_LETTERS {
        return None;
    }

    let key = match band {
        PageBand::Top | PageBand::Bottom => normalize_furniture_text(text),
        _ => squeeze_spaces(text).to_lowercase(),
    };
    Some(FurnitureCandidate {
        key: (band, key),
        top: y0,
        size: block_max_size,
        numbers: numbers_in(text),
    })
}

fn numbers_in(text: &str) -> Vec<u64> {
    text.split_whitespace()
        .filter(|word| !word.contains("://"))
        .flat_map(|word| word.split(|ch: char| !ch.is_ascii_digit()))
        .filter_map(|digits| digits.parse().ok())
        .collect()
}

fn is_numbered_series(seen: &[(usize, f64, f64)], numbers: &[Vec<u64>]) -> bool {
    let Some(width) = numbers.first().map(Vec::len) else {
        return false;
    };
    if width == 0 || numbers.len() != seen.len() || numbers.iter().any(|row| row.len() != width) {
        return false;
    }
    let distinct: HashSet<&[u64]> = numbers.iter().map(Vec::as_slice).collect();
    distinct.len() == numbers.len()
        && (0..width).all(|position| {
            let values: Vec<u64> = numbers.iter().map(|row| row[position]).collect();
            !follows_the_pages(seen, &values)
        })
}

fn follows_the_pages(seen: &[(usize, f64, f64)], values: &[u64]) -> bool {
    let steps: Vec<(u64, u64)> = seen
        .windows(2)
        .zip(values.windows(2))
        .map(|(pages, values)| {
            (
                (pages[1].0 - pages[0].0) as u64,
                values[1].wrapping_sub(values[0]),
            )
        })
        .collect();
    PAGE_NUMBER_STEPS.iter().any(|&step| {
        let in_step = steps
            .iter()
            .filter(|&&(pages, numbers)| numbers == pages * step)
            .count();
        in_step * 4 >= steps.len() * 3
    })
}

const ROMAN_DIGITS: [(u32, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];
const MAX_ROMAN: u32 = 3999;

fn roman(mut value: u32) -> String {
    let mut out = String::new();
    for (step, digits) in ROMAN_DIGITS {
        while value >= step {
            out.push_str(digits);
            value -= step;
        }
    }
    out
}

pub(super) fn is_roman_numeral(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    let one_case = token == lower || token == token.to_ascii_uppercase();
    let digit = |ch: char| match ch {
        'i' => Some(1),
        'v' => Some(5),
        'x' => Some(10),
        'l' => Some(50),
        'c' => Some(100),
        'd' => Some(500),
        'm' => Some(1000),
        _ => None,
    };
    let Some(values) = lower.chars().map(digit).collect::<Option<Vec<u32>>>() else {
        return false;
    };
    let value: u32 = values
        .iter()
        .enumerate()
        .map(|(index, &value)| match values.get(index + 1) {
            Some(&next) if next > value => 0u32.wrapping_sub(value),
            _ => value,
        })
        .fold(0u32, u32::wrapping_add);
    one_case && !values.is_empty() && (1..=MAX_ROMAN).contains(&value) && roman(value) == lower
}

fn normalize_furniture_text(text: &str) -> String {
    let text = text
        .split_whitespace()
        .map(|token| if is_roman_numeral(token) { "#" } else { token })
        .collect::<Vec<_>>()
        .join(" ");
    let mut normalized = String::with_capacity(text.len());
    let mut in_digits = false;
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                normalized.push('#');
                in_digits = true;
            }
            continue;
        }
        in_digits = false;
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space && !normalized.is_empty() {
            normalized.push(' ');
        }
        pending_space = false;
        for lower in ch.to_lowercase() {
            normalized.push(lower);
        }
    }
    normalized
}

pub(in crate::pipeline) fn looks_page_edge_marker_block(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().any(|ch| ch.is_ascii_digit())
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch.is_whitespace() || ch == '|')
}

#[cfg(test)]
mod running_head_tests {
    use super::*;

    fn line_block(text: &str, top: f64, size: f64, monospace: bool) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: text.to_string(),
            raw_lines: vec![text.to_string()],
            line_sizes: vec![size],
            lines: vec![StructuredLineRecord {
                text: text.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: text.to_string(),
                    size,
                    bold: false,
                    italic: false,
                    is_monospace: monospace,
                    is_math: false,
                    bbox: Some((72.0, top, 400.0, top + size)),
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((72.0, top, 400.0, top + size)),
            ..Default::default()
        }
    }

    fn page(head: StructuredBlockRecord) -> StructuredPageRecord {
        vec![
            head,
            line_block(
                "Body text runs down the page in ordinary sentences.",
                120.0,
                10.0,
                false,
            ),
            line_block("More body text closes the page.", 700.0, 10.0, false),
        ]
    }

    fn roles(pages: &[StructuredPageRecord]) -> Vec<bool> {
        pages
            .iter()
            .map(|page| page[0].semantic_role.as_deref() == Some("furniture"))
            .collect()
    }

    fn reasons(pages: &[StructuredPageRecord]) -> Vec<Option<LeftOutReason>> {
        pages.iter().map(|page| page[0].left_out).collect()
    }

    fn body_page() -> StructuredPageRecord {
        page(line_block("", 40.0, 9.0, false)).split_off(1)
    }

    #[test]
    fn a_line_alone_where_other_pages_have_text_is_not_a_page_edge() {
        let edge = |text: &str, top: f64| StructuredBlockRecord {
            semantic_role: Some(oximd_pdf::PAGE_EDGE_ROLE.to_string()),
            ..line_block(text, top, 9.0, false)
        };
        let mut pages = vec![page(edge("We get:", 120.0)), page(edge("42", 40.0))];
        let mut alone = vec![page(edge("Annual Report", 40.0))];
        let mut kept = alone.clone();

        settle_page_edges(&mut pages, true);
        settle_page_edges(&mut alone, true);
        settle_page_edges(&mut kept, false);

        assert_eq!(roles(&pages), [false, true]);
        assert_eq!(roles(&alone), [true]);
        assert_eq!(reasons(&alone), [Some(LeftOutReason::Margin)]);
        assert_eq!(kept[0][0].semantic_role, None);
    }

    #[test]
    fn a_numbered_title_on_neighbouring_pages_is_not_a_page_number() {
        let chapter_on = |page: usize| match page {
            8 => Some(6),
            19 => Some(14),
            20 => Some(15),
            _ => None,
        };
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|number| {
                let mut page = body_page();
                if let Some(chapter) = chapter_on(number) {
                    let title = format!(
                        "Chapter {chapter} | Quotes From Pages {}-{}",
                        35 * chapter,
                        35 * chapter + 29
                    );
                    page.push(line_block(&title, 760.0, 10.0, false));
                }
                page
            })
            .collect();

        mark_repeated_page_furniture(&mut pages);

        let marked: Vec<bool> = pages
            .iter()
            .flatten()
            .filter(|block| block.text.starts_with("Chapter"))
            .map(|block| block.semantic_role.as_deref() == Some("furniture"))
            .collect();
        assert_eq!(marked, [false; 3]);
    }

    #[test]
    fn titles_numbered_one_after_another_at_the_top_of_pages_are_not_furniture() {
        let mut pages: Vec<StructuredPageRecord> = (0..40)
            .map(|number| {
                let mut page = body_page();
                if number % 4 == 0 {
                    let chapter = number / 4 + 1;
                    let title = format!(
                        "Chapter {chapter} | Quotes From Pages {}-{}",
                        37 * chapter,
                        37 * chapter + 30
                    );
                    page.insert(0, line_block(&title, 40.0, 9.0, false));
                }
                page
            })
            .collect();

        mark_repeated_page_furniture(&mut pages);

        let titles: Vec<&StructuredBlockRecord> = pages
            .iter()
            .flatten()
            .filter(|block| block.text.starts_with("Chapter"))
            .collect();
        assert_eq!(titles.len(), 10);
        assert!(
            titles
                .iter()
                .all(|block| block.semantic_role.as_deref() != Some("furniture"))
        );
    }

    #[test]
    fn a_running_head_that_carries_the_page_number_is_still_furniture() {
        let mut pages: Vec<StructuredPageRecord> = (0..40)
            .map(|number| {
                page(line_block(
                    &format!("raywenderlich.com {}", number + 3),
                    40.0,
                    9.0,
                    false,
                ))
            })
            .collect();

        mark_repeated_page_furniture(&mut pages);

        assert!(roles(&pages).iter().all(|marked| *marked));
    }

    #[test]
    fn a_section_running_head_on_a_few_pages_is_furniture() {
        let mut pages: Vec<StructuredPageRecord> = (0..40)
            .map(|number| {
                let head = if (10..13).contains(&number) {
                    format!("Item 3: Tell Bytes From Text {}", 2 * number + 1)
                } else {
                    format!("Other Running Head {number}")
                };
                page(line_block(&head, 40.0, 9.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages[10..13]).iter().all(|marked| *marked));
    }

    #[test]
    fn a_chapter_number_set_large_mid_page_is_not_a_page_number() {
        let mut page = vec![
            line_block("II", 144.0, 24.8, false),
            line_block("Of the book.", 189.0, 17.2, false),
            line_block(
                "Now that I have explained the title, I go on.",
                242.0,
                12.0,
                false,
            ),
            line_block("A small 14", 300.0, 12.0, false),
            line_block("150", 400.0, 12.0, false),
            line_block(
                "The rest of the page runs on in plain prose.",
                700.0,
                12.0,
                false,
            ),
            line_block("14", 760.0, 12.0, false),
        ];
        mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
        let furniture: Vec<&str> = page
            .iter()
            .filter(|block| block.semantic_role.as_deref() == Some("furniture"))
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(furniture, vec!["14"]);
    }

    #[test]
    fn detached_subscripts_do_not_turn_into_footnotes() {
        let mut page = body_page();
        for text in ["1", "0 0 0"] {
            let mut script = line_block(text, 320.0, 7.0, false);
            script.semantic_role = Some("footnote".to_string());
            page.push(script);
        }
        page.push(line_block("2024", 480.0, 10.0, false));
        mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
        assert_eq!(page[2].semantic_role.as_deref(), Some("furniture"));
        assert_eq!(page[3].semantic_role.as_deref(), Some("furniture"));
        assert_eq!(page[4].semantic_role, None);
    }

    #[test]
    fn a_letter_heading_an_index_group_mid_page_is_not_a_page_number() {
        let mut page = vec![
            line_block("bootstrap, 339, 340", 100.0, 9.0, false),
            line_block("C", 380.0, 9.0, false),
            line_block("Cargo, 7, 8, 34, 179, 183", 400.0, 9.0, false),
            line_block("Cart-pole problem, 128", 700.0, 9.0, false),
            line_block("v", 760.0, 9.0, false),
        ];
        mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
        let furniture: Vec<&str> = page
            .iter()
            .filter(|block| block.semantic_role.as_deref() == Some("furniture"))
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(furniture, vec!["v"]);
    }

    #[test]
    fn a_sub_entry_repeated_at_the_foot_of_index_pages_is_not_a_running_footer() {
        let mut pages: Vec<StructuredPageRecord> = (0..6)
            .map(|page| {
                let mut blocks: Vec<StructuredBlockRecord> = (0..10)
                    .map(|row| {
                        let entry = format!("entry {page}-{row}, {}", 100 + row);
                        line_block(&entry, 80.0 + 60.0 * row as f64, 9.0, false)
                    })
                    .collect();
                let reference = [205, 863, 531, 188, 475, 1050][page];
                blocks.push(line_block(
                    &format!("prototype, {reference}"),
                    760.0,
                    9.0,
                    false,
                ));
                blocks
            })
            .collect();
        mark_repeated_page_furniture(pages.as_mut_slice());
        let furniture: Vec<&str> = pages
            .iter()
            .flatten()
            .filter(|block| block.semantic_role.as_deref() == Some("furniture"))
            .map(|block| block.text.as_str())
            .collect();
        assert!(furniture.is_empty(), "{furniture:?}");
    }

    #[test]
    fn index_parts_at_the_page_edge_or_after_an_open_entry_are_not_page_numbers() {
        let mut page = vec![
            line_block("V", 30.0, 9.0, false),
            line_block(
                "visibility, used to check page layout, 131",
                50.0,
                9.0,
                false,
            ),
            line_block("I", 60.0, 9.0, false),
            line_block("\"-ilities\", 4", 75.0, 9.0, false),
            line_block("functional, 32, 49, 62, 75, 108,", 300.0, 9.0, false),
            line_block("110", 312.0, 9.0, false),
            line_block("interface, 75", 324.0, 9.0, false),
            line_block("X", 740.0, 9.0, false),
            line_block("xi", 760.0, 9.0, false),
        ];
        mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
        let furniture: Vec<&str> = page
            .iter()
            .filter(|block| block.semantic_role.as_deref() == Some("furniture"))
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(furniture, vec!["X", "xi"]);
    }

    #[test]
    fn a_front_matter_head_numbered_in_roman_is_furniture() {
        let mut pages: Vec<StructuredPageRecord> = (0..12)
            .map(|number| {
                let numeral = roman(number + 14);
                let head = match number % 2 {
                    0 => format!("{numeral} Foreword"),
                    _ => format!("Foreword {numeral}"),
                };
                page(line_block(&head, 40.0, 9.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| *marked));
        assert!(is_roman_numeral("XXIV") && is_roman_numeral("xiv"));
        assert!(!is_roman_numeral("iiii") && !is_roman_numeral("Mix") && !is_roman_numeral("mid"));
    }

    #[test]
    fn a_head_carrying_the_page_number_is_furniture_whatever_its_title() {
        let mut pages: Vec<StructuredPageRecord> = (0..40)
            .map(|number| {
                let head = match number % 2 {
                    0 => format!("{} | Chapter {}: Shapes", number + 12, number / 10 + 1),
                    _ => format!("Section {number} Title | {}", number + 12),
                };
                page(line_block(&head, 40.0, 9.0, false))
            })
            .collect();
        pages[5] = page(line_block("Shapes in Motion | 17", 40.0, 9.0, false));
        pages[5][1] = line_block("Chapter 17 opens here.", 40.0, 9.0, false);
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| *marked));
        assert_eq!(reasons(&pages)[5], Some(LeftOutReason::NumberedEdge));
        assert_eq!(pages[5][1].semantic_role, None);
    }

    #[test]
    fn numbers_that_do_not_follow_the_pages_give_no_page_offset() {
        let pages: Vec<StructuredPageRecord> = (0..40)
            .map(|number| {
                page(line_block(
                    &format!("Notes | {}", number * 7 % 13),
                    40.0,
                    9.0,
                    false,
                ))
            })
            .collect();
        let geometries: Vec<_> = pages.iter().map(|page| page_band_geometry(page)).collect();
        assert_eq!(page_number_offset(&pages, &geometries), None);
    }

    #[test]
    fn a_line_repeated_at_different_heights_is_kept() {
        let mut pages: Vec<StructuredPageRecord> = (0..40)
            .map(|number| {
                let top = if number < 3 {
                    30.0 + 20.0 * number as f64
                } else {
                    40.0
                };
                let text = if number < 3 {
                    "Source: survey of owners".to_string()
                } else {
                    format!("Distinct head {number}")
                };
                page(line_block(&text, top, 9.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages[..3]).iter().all(|marked| !*marked));
    }

    #[test]
    fn code_at_the_top_of_pages_is_never_furniture() {
        let mut pages: Vec<StructuredPageRecord> = (0..40)
            .map(|_| page(line_block("return result;", 40.0, 9.0, true)))
            .collect();
        pages.extend((0..40).map(|_| page(line_block("}", 40.0, 9.0, false))));
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }

    fn distinct_line(index: usize) -> String {
        let colors = ["red", "green", "blue", "gold", "gray", "pink"];
        let animals = ["fox", "owl", "elk", "bee", "cod", "yak"];
        format!("The {} {}", colors[index % 6], animals[index / 6 % 6])
    }

    fn body_pages(insert: &str, size: f64, count: usize) -> Vec<StructuredPageRecord> {
        (0..count)
            .map(|index| {
                let text = if index % 2 == 0 {
                    insert.to_string()
                } else {
                    distinct_line(index)
                };
                page(line_block(&text, 400.0, size, false))
            })
            .collect()
    }

    #[test]
    fn a_sentence_inserted_mid_page_throughout_the_document_is_furniture() {
        let mut pages = body_pages("Download the companion app to keep reading", 10.0, 16);
        mark_repeated_page_furniture(&mut pages);
        let marked = roles(&pages);
        assert!(marked.iter().step_by(2).all(|marked| *marked));
        assert!(!marked.iter().skip(1).step_by(2).any(|marked| *marked));
    }

    #[test]
    fn a_changing_link_does_not_make_a_repeated_footer_a_series_of_titles() {
        let mut pages: Vec<_> = (0..16)
            .map(|index| {
                let footer = format!("Press 2024 https://example.org/book/{}", 3 * index);
                let mut page = body_page();
                page.push(line_block(&footer, 765.0, 8.0, false));
                page
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(
            pages
                .iter()
                .all(|page| page.last().unwrap().semantic_role.as_deref() == Some("furniture"))
        );
    }

    #[test]
    fn a_year_in_every_title_does_not_hide_a_numbered_series() {
        let mut pages: Vec<_> = (0..16)
            .map(|index| {
                let title = format!("Experiment {} in 2024", 7 * index + 1);
                page(line_block(&title, 40.0, 10.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }

    #[test]
    fn numbered_captions_in_the_body_are_not_running_heads() {
        let mut pages: Vec<_> = (0..16)
            .map(|index| {
                let caption = format!("Figura 4.{} – Medidas da amostra {}", index + 1, index / 2);
                page(line_block(&caption, 400.0, 10.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }

    #[test]
    fn repeated_text_that_moves_with_the_body_stays_in_place() {
        let mut pages: Vec<_> = (0..16)
            .map(|index| {
                page(line_block(
                    "Measurements taken at the end of the trial.",
                    200.0 + index as f64 * 20.0,
                    10.0,
                    false,
                ))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }

    #[test]
    fn a_short_heading_repeated_in_every_chapter_stays() {
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|index| {
                let text = if index % 4 == 0 {
                    "Exercises".to_string()
                } else {
                    distinct_line(index)
                };
                page(line_block(&text, 400.0, 10.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }

    #[test]
    fn a_short_stamp_on_every_page_is_furniture() {
        let mut pages: Vec<StructuredPageRecord> = (0..12)
            .map(|_| page(line_block("Review Copy", 400.0, 24.0, false)))
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| *marked));
    }

    #[test]
    fn a_sentence_repeated_on_a_few_pages_stays() {
        let mut pages = body_pages("Download the companion app to keep reading", 10.0, 8);
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }

    #[test]
    fn a_large_insert_at_the_same_height_is_furniture() {
        let mut pages = body_pages(
            "Install the companion app to unlock the full text",
            24.0,
            16,
        );
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().step_by(2).all(|marked| *marked));
    }

    #[test]
    fn a_large_line_repeated_at_varying_heights_stays() {
        let mut pages: Vec<StructuredPageRecord> = (0..16)
            .map(|index| {
                page(line_block(
                    "Putting the pieces of this chapter together",
                    200.0 + index as f64 * 30.0,
                    24.0,
                    false,
                ))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| !*marked));
    }
}
