mod page_text;

use std::collections::{BTreeMap, HashSet};

use oximd_core::{LeftOutLine, LeftOutReason, roman_numeral_value};

use super::*;
use page_text::{PAGE_AFTER_PAGE, PageText};

const MIN_PAGES_FOR_DETECTION: usize = 4;
const BAND_FRACTION: f64 = 0.12;
const MAX_FURNITURE_CHARS: usize = 120;
const MAX_FURNITURE_LINES: usize = 3;
const MIN_FURNITURE_LETTERS: usize = 3;
const RUNNING_HEAD_MIN_PAGES: usize = 3;
const STAMP_MIN_PAGES: usize = 6;
const LARGE_SIZE_RATIO: f64 = 1.35;
const OTHER_PAGES_NUMBERED_ALIKE: usize = 2;
const RUNNING_HEAD_HEIGHT_TOLERANCE_EM: f64 = 0.5;
const RUNNING_HEAD_SIZE_TOLERANCE: f64 = 0.1;
const RUNNING_HEAD_SLOT_PAGE_SHARE: usize = 4;
const RUNNING_HEAD_GAP_EM: f64 = 0.5;
const PAGE_NUMBER_MAX_DIGITS: usize = 4;
const NUMBERED_PAGES_MIN_SHARE: usize = 4;
pub(super) const PAGES_PER_FRAME_EXCEPTION: usize = 10;
const PAGE_NUMBER_STEPS: [u64; 2] = [1, 2];
const CHAPTER_NUMBER_MIN_SIZE: f64 = 1.5;
const LONE_SCRIPT_MAX_SIZE: f64 = 0.76;
const DASHES: [char; 2] = ['-', '\u{2013}'];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PageBand {
    Top,
    Bottom,
    Stamp,
}

type FurnitureKey = (PageBand, String);

struct Sighting {
    page: usize,
    block: usize,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    size: f64,
    is_set_as_title: bool,
    numbers: Vec<u64>,
}

struct RepeatedLine<'a> {
    line: &'a Sighting,
    reason: LeftOutReason,
    is_stamp: bool,
    pages_in_a_row: usize,
    pages_word_for_word: usize,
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
    fn covers(self, sighting: &Sighting) -> bool {
        match self {
            Self::Everywhere => true,
            Self::AtHeight { top, tolerance } => (sighting.top - top).abs() <= tolerance,
        }
    }
}

pub(super) fn mark_repeated_page_furniture(pages: &mut [StructuredPageRecord]) {
    if pages.len() < MIN_PAGES_FOR_DETECTION {
        return;
    }

    let geometries = page_band_geometries(pages);
    let numbers = page_numbers(pages, &geometries);
    set_page_numbers_apart(pages, &geometries, &numbers);
    mark_numbered_page_edges(pages, &geometries, &numbers);

    let lines = furniture_lines(pages, &geometries);
    let candidates = repeated_lines(pages, &lines);
    let text = PageText::without(&candidates, pages);
    for repeated in candidates {
        if repeated.is_stamp || !text.holds(&repeated) {
            let line = repeated.line;
            pages[line.page][line.block].leave_out(repeated.reason);
        }
    }
}

fn furniture_lines(
    pages: &[StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
) -> Vec<(FurnitureKey, Sighting)> {
    let mut lines = Vec::new();
    for (page, (blocks, geometry)) in pages.iter().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        let is_index = super::table_processing::is_index_page(blocks);
        for (block, record) in blocks.iter().enumerate() {
            if super::image_ocr::is_figure_text(record)
                || is_index && super::table_processing::closes_an_index_entry(record)
            {
                continue;
            }
            let (Some(key), Some((left, top, right, bottom))) =
                (furniture_key(record, geometry), record.bbox)
            else {
                continue;
            };
            let size = record.largest_size();
            let line = Sighting {
                page,
                block,
                left,
                top,
                right,
                bottom,
                size,
                is_set_as_title: geometry.is_as_large_as_text(size) && block_is_all_bold(record),
                numbers: numbers_in(&record.text),
            };
            lines.push((key, line));
        }
    }
    lines
}

fn repeated_lines<'a>(
    pages: &[StructuredPageRecord],
    lines: &'a [(FurnitureKey, Sighting)],
) -> Vec<RepeatedLine<'a>> {
    let sightings = sightings_of(lines);
    let rules = RepeatRules::for_pages(pages.len());
    let mut slots: Vec<RunningHeadSlot> = Vec::new();
    let furniture: HashMap<&FurnitureKey, FurnitureReach> = sightings
        .iter()
        .filter(|(_, seen)| !is_numbered_series(seen))
        .filter_map(|(key, seen)| Some((*key, rules.reach(key.0, seen, &mut slots)?)))
        .collect();
    let slots = occupied_slots(
        &slots,
        (pages.len() / RUNNING_HEAD_SLOT_PAGE_SHARE).max(RUNNING_HEAD_MIN_PAGES),
    );
    lines
        .iter()
        .filter(|(_, line)| pages[line.page][line.block].left_out.is_none())
        .filter_map(|(key, line)| {
            let page = &pages[line.page];
            let is_furniture = furniture.get(key).is_some_and(|reach| reach.covers(line));
            let titles_the_page = reads_as_title(&page[line.block].text)
                && slots
                    .iter()
                    .any(|slot| slot.fits(key.0, line.top, line.size))
                && stands_apart_from_text_below(page, line.block, line.size);
            let reason = match (is_furniture, titles_the_page) {
                (true, _) => LeftOutReason::RepeatedLine,
                (_, true) => LeftOutReason::RunningTitle,
                _ => return None,
            };
            let seen = &sightings[key];
            Some(RepeatedLine {
                line,
                reason,
                is_stamp: key.0 == PageBand::Stamp,
                pages_in_a_row: most_pages_in_a_row(seen),
                pages_word_for_word: seen
                    .iter()
                    .filter(|other| other.numbers == line.numbers)
                    .count(),
            })
        })
        .collect()
}

fn sightings_of(lines: &[(FurnitureKey, Sighting)]) -> HashMap<&FurnitureKey, Vec<&Sighting>> {
    let mut sightings: HashMap<&FurnitureKey, Vec<&Sighting>> = HashMap::new();
    for (key, line) in lines {
        let seen = sightings.entry(key).or_default();
        if seen.last().is_none_or(|last| last.page != line.page) {
            seen.push(line);
        }
    }
    sightings
}

fn most_pages_in_a_row(seen: &[&Sighting]) -> usize {
    seen.chunk_by(|line, next| next.page - line.page <= 2)
        .map(<[_]>::len)
        .max()
        .unwrap_or(0)
}

struct RepeatRules {
    everywhere: usize,
    stamps: usize,
}

impl RepeatRules {
    fn for_pages(pages: usize) -> Self {
        RepeatRules {
            everywhere: (pages / 8).max(RUNNING_HEAD_MIN_PAGES),
            stamps: (pages / 2).max(STAMP_MIN_PAGES),
        }
    }

    fn reach(
        &self,
        band: PageBand,
        seen: &[&Sighting],
        slots: &mut Vec<RunningHeadSlot>,
    ) -> Option<FurnitureReach> {
        if band == PageBand::Stamp {
            return steady_height(seen, self.stamps);
        }
        let steady = steady_height(seen, RUNNING_HEAD_MIN_PAGES.max(seen.len().div_ceil(2)));
        if let Some(FurnitureReach::AtHeight { top, tolerance }) = steady {
            slots.push(RunningHeadSlot {
                band,
                top,
                tolerance,
                size: largest_size_seen(seen),
                pages: seen.len(),
            });
        }
        if seen.len() >= self.everywhere && steady.is_some() {
            return Some(FurnitureReach::Everywhere);
        }
        steady
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct PageNumber {
    is_roman: bool,
    value: i64,
}

impl PageNumber {
    fn read(word: &str) -> Option<Self> {
        let all = |is_part: fn(&u8) -> bool| word.bytes().all(|byte| is_part(&byte));
        if word.len() <= PAGE_NUMBER_MAX_DIGITS && all(u8::is_ascii_digit) {
            let value = word.parse().ok()?;
            return Some(Self {
                is_roman: false,
                value,
            });
        }
        let value = roman_numeral_value(word).filter(|_| all(u8::is_ascii_lowercase))?;
        Some(Self {
            is_roman: true,
            value: value.into(),
        })
    }

    fn moved_by(self, pages: i64) -> Self {
        Self {
            value: self.value + pages,
            ..self
        }
    }

    fn min_pages_in_a_row(self) -> usize {
        if self.is_roman {
            MIN_PAGES_FOR_DETECTION
        } else {
            PAGE_AFTER_PAGE
        }
    }
}

struct NumberedLine {
    page: usize,
    block: usize,
    top: f64,
    size: f64,
    words: String,
    is_large: bool,
    has_words: bool,
    is_number_alone: bool,
}

impl NumberedLine {
    fn is_level_with(&self, other: &Self) -> bool {
        let size = self.size.max(other.size).max(1.0);
        (self.top - other.top).abs() <= size * RUNNING_HEAD_HEIGHT_TOLERANCE_EM
    }

    fn numbers_its_page(&self, on_its_page: &[Self], lines: &[Self]) -> bool {
        if self.is_number_alone || !self.has_words {
            return true;
        }
        let numbered_elsewhere = on_its_page
            .iter()
            .any(|other| other.is_number_alone && !self.is_level_with(other));
        let alike = lines
            .iter()
            .filter(|other| other.page != self.page)
            .filter(|other| self.is_level_with(other) || self.words == other.words)
            .take(OTHER_PAGES_NUMBERED_ALIKE)
            .count();
        !self.is_large && !numbered_elsewhere && alike == OTHER_PAGES_NUMBERED_ALIKE
    }
}

fn set_page_numbers_apart(
    pages: &mut [StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
    numbers: &[Option<PageNumber>],
) {
    for ((blocks, geometry), number) in pages.iter_mut().zip(geometries).zip(numbers) {
        let (Some(geometry), Some(number)) = (geometry, number) else {
            continue;
        };
        let closes_with_it =
            |block: &StructuredBlockRecord| closing_number(block, geometry) == Some(*number);
        if let Some(at) = blocks.iter().position(closes_with_it) {
            let text = &mut blocks[at];
            let mut number = text.split_off_lines(text.lines.len() - 1);
            text.semantic_role = number.semantic_role.take();
            blocks.insert(at + 1, number);
        }
    }
}

fn mark_numbered_page_edges(
    pages: &mut [StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
    numbers: &[Option<PageNumber>],
) {
    let lines = numbered_lines(pages, geometries, numbers);
    for on_its_page in lines.chunk_by(|line, next| line.page == next.page) {
        for line in on_its_page {
            if line.numbers_its_page(on_its_page, &lines) {
                pages[line.page][line.block].leave_out(if line.is_number_alone {
                    LeftOutReason::PageNumber
                } else {
                    LeftOutReason::NumberedEdge
                });
            }
        }
    }
}

fn numbered_lines(
    pages: &[StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
    numbers: &[Option<PageNumber>],
) -> Vec<NumberedLine> {
    let mut lines = Vec::new();
    for (page, ((blocks, geometry), number)) in
        pages.iter().zip(geometries).zip(numbers).enumerate()
    {
        let (Some(geometry), Some(number)) = (geometry, number) else {
            continue;
        };
        for (block, record) in blocks.iter().enumerate() {
            let Some((_, top, _, _)) = record.bbox else {
                continue;
            };
            if edge_page_numbers(record, geometry).contains(number) {
                let size = record.largest_size();
                lines.push(NumberedLine {
                    page,
                    block,
                    top,
                    size,
                    words: normalize_furniture_text(&record.text),
                    is_large: geometry.is_large(size),
                    has_words: has_words(&record.text),
                    is_number_alone: looks_standalone_page_number_block(record),
                });
            }
        }
    }
    lines
}

fn page_numbers(
    pages: &[StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
) -> Vec<Option<PageNumber>> {
    let seen = first_numbers_seen(pages, geometries);
    let needed = (pages.len() / NUMBERED_PAGES_MIN_SHARE).max(MIN_PAGES_FOR_DETECTION);
    let throughout = seen
        .iter()
        .filter(|(_, on)| on.len() >= needed)
        .max_by_key(|(first, on)| (on.len(), -first.value.abs()))
        .map(|(first, _)| *first);
    let mut stretches: Vec<(PageNumber, &[usize])> = seen
        .iter()
        .flat_map(|(first, on)| {
            on.chunk_by(|page, next| next - page <= 2)
                .map(move |stretch| (*first, stretch))
        })
        .filter(|(first, stretch)| stretch.len() >= first.min_pages_in_a_row())
        .collect();
    stretches.sort_by_key(|(first, stretch)| (stretch.len(), -first.value.abs()));
    let mut firsts = vec![throughout; pages.len()];
    for (first, stretch) in stretches {
        firsts[stretch[0]..=stretch[stretch.len() - 1]].fill(Some(first));
    }
    firsts
        .into_iter()
        .enumerate()
        .map(|(page, first)| Some(first?.moved_by(page as i64)))
        .collect()
}

fn first_numbers_seen(
    pages: &[StructuredPageRecord],
    geometries: &[Option<PageBandGeometry>],
) -> BTreeMap<PageNumber, Vec<usize>> {
    let mut seen: BTreeMap<PageNumber, Vec<usize>> = BTreeMap::new();
    for (page_index, (page, geometry)) in pages.iter().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        let firsts: HashSet<PageNumber> = page
            .iter()
            .flat_map(|block| {
                let numbers = edge_page_numbers(block, geometry).into_iter();
                numbers.chain(closing_number(block, geometry))
            })
            .map(|number| number.moved_by(-(page_index as i64)))
            .collect();
        for first in firsts {
            seen.entry(first).or_default().push(page_index);
        }
    }
    seen
}

fn edge_page_numbers(
    block: &StructuredBlockRecord,
    geometry: &PageBandGeometry,
) -> Vec<PageNumber> {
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
        .filter_map(|word| PageNumber::read(word))
        .collect()
}

fn closing_number(
    block: &StructuredBlockRecord,
    geometry: &PageBandGeometry,
) -> Option<PageNumber> {
    let is_text = block.table_grid.is_none() && block.lines.len() == block.raw_lines.len();
    let line = block
        .lines
        .last()
        .filter(|_| is_text && block.lines.len() > 1)?;
    let (_, top, _, _) = line.bbox()?;
    PageNumber::read(line.text.trim()).filter(|_| top >= geometry.bottom_limit)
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

fn largest_size_seen(seen: &[&Sighting]) -> f64 {
    seen.iter().map(|line| line.size).fold(0.0, f64::max)
}

fn steady_height(seen: &[&Sighting], min_pages: usize) -> Option<FurnitureReach> {
    if seen.len() < min_pages {
        return None;
    }
    let mut tops: Vec<f64> = seen.iter().map(|line| line.top).collect();
    tops.sort_by(f64::total_cmp);
    let top = tops[tops.len() / 2];
    let tolerance = largest_size_seen(seen).max(1.0) * RUNNING_HEAD_HEIGHT_TOLERANCE_EM;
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

pub(super) fn mark_standalone_page_number_blocks(pages: &mut [StructuredPageRecord]) {
    for page in pages.iter_mut() {
        let Some(geometry) = page_band_geometry(page) else {
            continue;
        };
        for at in 0..page.len() {
            let block = &page[at];
            if is_text_of_its_page(block)
                && looks_standalone_page_number_block(block)
                && geometry.is_at_an_edge(block)
                && geometry.size_of(block) < CHAPTER_NUMBER_MIN_SIZE
                && !is_part_of_an_index_entry(page, at)
            {
                page[at].leave_out(LeftOutReason::PageNumber);
            }
        }
    }
}

pub(super) fn leave_out_detached_scripts(pages: &mut [StructuredPageRecord]) -> Vec<LeftOutLine> {
    let geometries = page_band_geometries(pages);
    let mut taken = Vec::new();
    for (index, (page, geometry)) in pages.iter_mut().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        for at in 0..page.len() {
            if !is_text_of_its_page(&page[at]) || page[at].semantic_role.as_deref() == Some("code")
            {
                continue;
            }
            if is_a_detached_script(page, at, &geometry) {
                page[at].leave_out(LeftOutReason::DetachedScript);
                continue;
            }
            for line in script_lines(&page[at], geometry.text_size)
                .into_iter()
                .rev()
            {
                taken.push(LeftOutLine {
                    page: index + 1,
                    text: page[at].take_line(line),
                    reason: LeftOutReason::DetachedScript,
                });
            }
        }
    }
    taken
}

fn is_a_detached_script(
    page: &[StructuredBlockRecord],
    at: usize,
    geometry: &PageBandGeometry,
) -> bool {
    let size = geometry.size_of(&page[at]);
    looks_page_edge_marker_block(&page[at].text)
        && !geometry.is_at_an_edge(&page[at])
        && (size <= LONE_SCRIPT_MAX_SIZE
            || size < oximd_core::SCRIPT_MAX_SIZE_RATIO && inside_another_block(page, at))
}

fn script_lines(block: &StructuredBlockRecord, text_size: f64) -> Vec<usize> {
    let count = block.lines.len();
    if block.raw_lines.len() != count || block.line_sizes.len() != count {
        return Vec::new();
    }
    let is_number = |at: usize| looks_page_edge_marker_block(&block.raw_lines[at]);
    let words_beside = |at: usize| {
        (0..at)
            .rev()
            .chain(at + 1..count)
            .find(|&other| !is_number(other))
    };
    let is_small = |at: usize, words: f64| block.line_sizes[at] <= words * LONE_SCRIPT_MAX_SIZE;
    (0..count)
        .filter(|&at| {
            is_number(at)
                && is_small(at, text_size)
                && words_beside(at).is_some_and(|words| is_small(at, block.line_sizes[words]))
                && !oximd_markdown::set_in_code_font(&block.lines[at..=at])
        })
        .collect()
}

fn is_text_of_its_page(block: &StructuredBlockRecord) -> bool {
    block.semantic_role.as_deref() != Some("furniture")
        && !super::image_ocr::is_figure_text(block)
        && block.table_grid.is_none()
}

fn inside_another_block(page: &[StructuredBlockRecord], at: usize) -> bool {
    let Some((left, top, right, bottom)) = page[at].bbox else {
        return false;
    };
    let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
    page.iter().enumerate().any(|(other, block)| {
        other != at
            && block
                .bbox
                .is_some_and(|(x0, y0, x1, y1)| x0 < x && x < x1 && y0 < y && y < y1)
    })
}

fn is_part_of_an_index_entry(page: &[StructuredBlockRecord], at: usize) -> bool {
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
    if text.starts_with(DASHES) != text.ends_with(DASHES) {
        return false;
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
                'i' | 'v' | 'x' | 'l' | 'c' | 'I' | 'V' | 'X' | 'L' | 'C'
            )
            || DASHES.contains(&ch)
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
    text_size: f64,
}

impl PageBandGeometry {
    fn is_at_an_edge(&self, block: &StructuredBlockRecord) -> bool {
        block
            .bbox
            .is_some_and(|(_, top, _, bottom)| bottom <= self.top_limit || top >= self.bottom_limit)
    }

    fn size_of(&self, block: &StructuredBlockRecord) -> f64 {
        average_positive_line_size(&block.line_sizes, self.text_size) / self.text_size
    }

    fn is_large(&self, size: f64) -> bool {
        size > self.text_size * LARGE_SIZE_RATIO
    }

    fn is_as_large_as_text(&self, size: f64) -> bool {
        size >= self.text_size * (1.0 - RUNNING_HEAD_SIZE_TOLERANCE)
    }
}

fn page_band_geometries(pages: &[StructuredPageRecord]) -> Vec<Option<PageBandGeometry>> {
    pages
        .iter()
        .zip(estimate_body_sizes_from_structured_document_records(pages))
        .map(|(page, text_size)| {
            let bands = page_band_geometry(page)?;
            Some(PageBandGeometry { text_size, ..bands })
        })
        .collect()
}

pub(super) fn is_a_running_line(
    page: &[StructuredBlockRecord],
    line: &StructuredBlockRecord,
) -> bool {
    let is_repeated = line.left_out.is_some_and(|reason| {
        !matches!(
            reason,
            LeftOutReason::Margin | LeftOutReason::DetachedScript
        )
    });
    is_repeated && page_band_geometry(page).is_some_and(|geometry| geometry.is_at_an_edge(line))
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
    let text_size = if sizes.is_empty() {
        10.0
    } else {
        sizes[sizes.len() / 2]
    };
    Some(PageBandGeometry {
        top_limit: min_y + band,
        bottom_limit: max_y - band,
        text_size,
    })
}

fn furniture_key(
    block: &StructuredBlockRecord,
    geometry: &PageBandGeometry,
) -> Option<FurnitureKey> {
    let (_, top, _, bottom) = block.bbox?;
    let text = block.text.trim();
    if text.chars().count() > MAX_FURNITURE_CHARS
        || block.raw_lines.len() > MAX_FURNITURE_LINES
        || block.table_grid.is_some()
        || oximd_markdown::set_in_code_font(&block.lines)
        || !has_words(text)
    {
        return None;
    }
    if geometry.is_large(block.largest_size()) {
        return Some((PageBand::Stamp, squeeze_spaces(text).to_lowercase()));
    }
    let band = if bottom <= geometry.top_limit {
        PageBand::Top
    } else if top >= geometry.bottom_limit {
        PageBand::Bottom
    } else {
        return None;
    };
    Some((band, normalize_furniture_text(text)))
}

fn has_words(text: &str) -> bool {
    text.chars().filter(|ch| ch.is_alphabetic()).count() >= MIN_FURNITURE_LETTERS
}

fn numbers_in(text: &str) -> Vec<u64> {
    text.split_whitespace()
        .filter(|word| !word.contains("://"))
        .flat_map(|word| word.split(|ch: char| !ch.is_ascii_digit()))
        .filter_map(|digits| digits.parse().ok())
        .collect()
}

fn is_numbered_series(seen: &[&Sighting]) -> bool {
    let width = seen.first().map_or(0, |line| line.numbers.len());
    if width == 0 || seen.iter().any(|line| line.numbers.len() != width) {
        return false;
    }
    let distinct: HashSet<&[u64]> = seen.iter().map(|line| line.numbers.as_slice()).collect();
    distinct.len() == seen.len() && (0..width).all(|position| !follows_the_pages(seen, position))
}

fn follows_the_pages(seen: &[&Sighting], position: usize) -> bool {
    let steps: Vec<(u64, u64)> = seen
        .windows(2)
        .map(|pair| {
            (
                (pair[1].page - pair[0].page) as u64,
                pair[1].numbers[position].wrapping_sub(pair[0].numbers[position]),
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

fn normalize_furniture_text(text: &str) -> String {
    let text = text
        .split_whitespace()
        .map(|token| {
            if roman_numeral_value(token).is_some() {
                "#"
            } else {
                token
            }
        })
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
    fn a_page_number_has_a_dash_on_both_sides_or_on_none() {
        let mut page = body_page();
        for (text, top) in [
            ("\u{2013} CLI", 730.0),
            ("\u{2013} 12 \u{2013}", 745.0),
            ("- xi -", 760.0),
        ] {
            page.push(line_block(text, top, 10.0, false));
        }
        mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
        let reasons: Vec<_> = page.iter().map(|block| block.left_out).collect();
        let number = Some(LeftOutReason::PageNumber);
        assert_eq!(reasons, [None, None, None, number, number]);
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
        leave_out_detached_scripts(std::slice::from_mut(&mut page));
        let reasons: Vec<_> = page.iter().map(|block| block.left_out).collect();
        let script = Some(LeftOutReason::DetachedScript);
        assert_eq!(reasons, [None, None, script, script, None]);
    }

    #[test]
    fn a_number_as_large_as_the_text_is_no_script_even_inside_a_paragraph() {
        let mut page = body_page();
        page[0].bbox = Some((72.0, 120.0, 400.0, 660.0));
        for (text, size, role) in [
            ("19", 10.0, None),
            ("2", 8.1, None),
            ("13", 8.0, Some("code")),
        ] {
            let mut number = line_block(text, 320.0, size, false);
            number.semantic_role = role.map(str::to_string);
            page.push(number);
        }
        mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
        leave_out_detached_scripts(std::slice::from_mut(&mut page));
        let reasons: Vec<_> = page.iter().map(|block| block.left_out).collect();
        let script = Some(LeftOutReason::DetachedScript);
        assert_eq!(reasons, [None, None, None, script, None]);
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
        let numerals = "xiv xv xvi xvii xviii xix xx xxi xxii xxiii xxiv xxv";
        let mut pages: Vec<StructuredPageRecord> = numerals
            .split(' ')
            .enumerate()
            .map(|(number, numeral)| {
                let head = match number % 2 {
                    0 => format!("{numeral} Foreword"),
                    _ => format!("Foreword {numeral}"),
                };
                page(line_block(&head, 40.0, 9.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| *marked));
    }

    fn book_with_front_matter(heads: &[&str]) -> Vec<StructuredPageRecord> {
        let front = heads.iter().map(|head| line_block(head, 58.0, 9.0, false));
        let chapters = (1..=30).map(|number| {
            let head = format!("Chapter Title {number}");
            line_block(&head, 40.0, 9.0, false)
        });
        front
            .chain(chapters)
            .enumerate()
            .map(|(index, head)| page_of_its_own(index, head))
            .collect()
    }

    #[test]
    fn page_numbers_in_small_roman_go_up_with_the_pages_of_the_front_matter() {
        let heads = ["iv Contents", "Contents v", "vi Preface", "Thanks vii"];
        let bracketed = ["[ ii ]", "[ iii ]", "[ iv ]", "[ v ]", "[ vi ]"];
        for front in [&heads[..], &bracketed[..]] {
            let mut pages = book_with_front_matter(front);
            mark_repeated_page_furniture(&mut pages);
            assert!(roles(&pages).iter().all(|marked| *marked), "{front:?}");
        }
    }

    #[test]
    fn roman_numerals_that_do_not_go_up_with_the_pages_are_text() {
        let front = [
            "i. The Field",
            "iii. The River",
            "iv. The Mill",
            "ix. The Road",
        ];
        let mut pages = book_with_front_matter(&front);
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(reasons(&pages)[..4], [None; 4]);
    }

    #[test]
    fn a_numbered_head_that_a_scan_shows_at_many_heights_is_told_by_its_words() {
        let mut pages: Vec<StructuredPageRecord> = (0..8)
            .map(|index| {
                let head = match index % 2 {
                    0 => format!("{} THE MILL", index + 1),
                    _ => format!("THE RIVER {}", index + 1),
                };
                let top = 20.0 + 9.0 * (index * 3 % 8) as f64;
                page_of_its_own(index, line_block(&head, top, 10.0, false))
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(roles(&pages), [true; 8]);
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

    fn page_of_its_own(index: usize, head: StructuredBlockRecord) -> StructuredPageRecord {
        let subject = distinct_line(index);
        let line = |rest: &str, top| line_block(&format!("{subject} {rest}"), top, 10.0, false);
        vec![
            head,
            line("crosses the field before the rain.", 120.0),
            line("rests there until the evening.", 700.0),
        ]
    }

    fn numbered_chapters(title_size: f64) -> Vec<StructuredPageRecord> {
        ["Ground", "Water", "Stone", "Timber", "Tools", "Labour"]
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let title = format!("{} {title}", index + 1);
                page_of_its_own(index, line_block(&title, 40.0, title_size, false))
            })
            .collect()
    }

    #[test]
    fn a_line_with_the_number_of_its_page_at_a_height_of_its_own_stays() {
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|index| {
                let head = format!("The Mill on the River {}", index + 1);
                page_of_its_own(index, line_block(&head, 40.0, 9.0, false))
            })
            .collect();
        pages[9][0] = line_block("Question 10", 58.0, 10.0, false);
        mark_repeated_page_furniture(&mut pages);
        let mut expected = [Some(LeftOutReason::NumberedEdge); 24];
        expected[9] = None;
        assert_eq!(reasons(&pages), expected);
    }

    #[test]
    fn a_numbered_title_stays_where_the_page_has_its_number_elsewhere() {
        let mut pages = numbered_chapters(12.0);
        for (index, page) in pages.iter_mut().enumerate() {
            page.push(line_block(&(index + 1).to_string(), 760.0, 9.0, false));
        }
        mark_repeated_page_furniture(&mut pages);
        let page_numbers = pages.iter().map(|page| page.last().unwrap().left_out);
        assert_eq!(reasons(&pages), [None; 6]);
        assert!(page_numbers.eq([Some(LeftOutReason::PageNumber); 6]));
    }

    #[test]
    fn a_numbered_title_set_large_is_not_the_page_number() {
        let mut pages = numbered_chapters(16.0);
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(reasons(&pages), [None; 6]);
    }

    #[test]
    fn a_code_that_ends_in_the_number_of_its_page_does_not_make_the_footer_a_title() {
        let mut pages: Vec<StructuredPageRecord> = (0..6)
            .map(|index| {
                let footer = format!("The Mill on the River {}", index + 1);
                page_of_its_own(index, line_block(&footer, 760.0, 9.0, false))
            })
            .collect();
        for (index, page) in pages.iter_mut().enumerate() {
            let code = format!("*R022{index}**{}*", index + 1);
            page.push(line_block(&code, 24.0, 9.0, false));
        }
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(reasons(&pages), [Some(LeftOutReason::NumberedEdge); 6]);
    }

    #[test]
    fn the_last_row_of_a_table_is_not_set_apart_as_the_page_number() {
        let mut pages: Vec<StructuredPageRecord> = (0..6)
            .map(|index| {
                let number = line_block(&(index + 41).to_string(), 715.0, 10.0, false);
                let mut table = line_block("Rooms", 700.0, 10.0, false);
                table.table_grid = Some(vec![vec!["Rooms".into()], vec![number.text.clone()]]);
                table.raw_lines.extend(number.raw_lines);
                table.line_sizes.extend(number.line_sizes);
                table.lines.extend(number.lines);
                vec![line_block(&distinct_line(index), 40.0, 10.0, false), table]
            })
            .collect();
        let before = pages.clone();

        mark_repeated_page_furniture(&mut pages);

        assert_eq!(pages, before);
    }

    #[test]
    fn a_book_that_leaves_out_its_blank_pages_is_numbered_in_stretches() {
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|index| {
                let number = index + if index < 12 { 1 } else { 3 };
                let mut page = text_between(index, 40.0, 600.0);
                page.push(line_block(&number.to_string(), 700.0, 10.0, false));
                page
            })
            .collect();

        mark_repeated_page_furniture(&mut pages);

        let numbers: Vec<_> = pages
            .iter()
            .map(|page| page[page.len() - 1].left_out)
            .collect();
        assert_eq!(numbers, [Some(LeftOutReason::PageNumber); 24]);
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
        assert_eq!(page_numbers(&pages, &geometries), [None; 40]);
    }

    #[test]
    fn a_running_head_over_a_page_of_small_type_is_furniture() {
        let head = || line_block("The Mill on the River", 40.0, 9.0, false);
        let mut pages: Vec<StructuredPageRecord> = (0..8).map(|_| page(head())).collect();
        pages[3] = vec![head()];
        pages[3].extend((0..12).map(|row| {
            let entry = format!("{} {}", 1040 + row, 17 * row);
            line_block(&entry, 120.0 + 45.0 * row as f64, 6.0, false)
        }));
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(roles(&pages), [true; 8]);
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

    fn text_between(index: usize, top: f64, bottom: f64) -> StructuredPageRecord {
        (0..)
            .map(|row| top + 15.0 * f64::from(row))
            .take_while(|top| top + 10.0 <= bottom)
            .map(|top| {
                let line = format!("{} passes the gate.", distinct_line(index));
                line_block(&line, top, 10.0, false)
            })
            .collect()
    }

    fn left_out_in<'a>(pages: &'a [StructuredPageRecord], text: &str) -> Vec<&'a str> {
        let blocks = pages.iter().flatten();
        blocks
            .filter(|block| block.left_out.is_some() && block.text.contains(text))
            .map(|block| block.text.as_str())
            .collect()
    }

    #[test]
    fn a_title_that_comes_back_with_text_above_and_below_it_stays() {
        let mut pages: Vec<StructuredPageRecord> = (0..12)
            .map(|index| match index {
                4 | 5 | 9 => {
                    let mut page = text_between(index, 40.0, 70.0);
                    page.push(line_block("Quick Summary", 80.0, 12.0, false));
                    page.extend(text_between(index, 100.0, 700.0));
                    page
                }
                _ => text_between(index, 110.0, 700.0),
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Summary"), Vec::<&str>::new());
    }

    #[test]
    fn a_title_that_comes_back_at_a_height_with_text_on_other_pages_stays() {
        let title_on = |index: usize| match index {
            2 | 6 | 11 => Some("Case History"),
            _ => None,
        };
        let mut pages: Vec<StructuredPageRecord> = (0..16)
            .map(|index| match title_on(index) {
                Some(title) => {
                    let mut page = vec![line_block(title, 60.0, 10.0, false)];
                    page.extend(text_between(index, 80.0, 700.0));
                    page
                }
                None => text_between(index, 60.0, 700.0),
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Case"), Vec::<&str>::new());
    }

    #[test]
    fn a_head_page_after_page_is_furniture_where_other_pages_have_text() {
        let mut pages: Vec<StructuredPageRecord> = (0..20)
            .map(|index| match index {
                0..8 => text_between(index, 40.0, 700.0),
                _ => {
                    let mut page = vec![line_block("The Mill on the River", 40.0, 9.0, false)];
                    page.extend(text_between(index, 80.0, 700.0));
                    page
                }
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Mill").len(), 12);
    }

    fn bold(mut block: StructuredBlockRecord) -> StructuredBlockRecord {
        for span in block.lines.iter_mut().flat_map(|line| &mut line.spans) {
            span.bold = true;
        }
        block
    }

    fn page_titled(index: usize, title: StructuredBlockRecord, gap: f64) -> StructuredPageRecord {
        let text_top = title.bbox.map_or(0.0, |(_, _, _, bottom)| bottom + gap);
        let mut page = vec![title];
        page.extend(text_between(index, text_top, 700.0));
        page
    }

    #[test]
    fn a_question_in_bold_right_above_its_text_stays_on_every_page() {
        let exam_with = |title: fn(StructuredBlockRecord) -> StructuredBlockRecord| {
            let mut pages: Vec<StructuredPageRecord> = (0..24)
                .map(|index| {
                    let question = format!("Question {}", index + 9);
                    let question = title(line_block(&question, 40.0, 10.0, false));
                    let mut page = page_titled(index, question, 6.0);
                    page.push(line_block(&(index + 1).to_string(), 760.0, 9.0, false));
                    page
                })
                .collect();
            mark_repeated_page_furniture(&mut pages);
            left_out_in(&pages, "Question").len()
        };
        assert_eq!(exam_with(bold), 0);
        assert_eq!(exam_with(|question| question), 24);
    }

    #[test]
    fn a_title_in_bold_that_opens_pages_far_apart_stays() {
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|index| match index {
                3 | 9 | 15 | 21 => {
                    let title = bold(line_block("A Talk With", 40.0, 13.0, false));
                    page_titled(index, title, 25.0)
                }
                _ => text_between(index, 90.0, 700.0),
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Talk"), Vec::<&str>::new());
    }

    #[test]
    fn a_head_in_bold_page_after_page_is_furniture_however_close_to_the_text() {
        let head = || bold(line_block("The Mill on the River", 40.0, 10.0, false));
        let mut pages: Vec<StructuredPageRecord> = (0..12)
            .map(|index| page_titled(index, head(), 6.0))
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Mill").len(), 12);
    }

    fn heads_under(
        line_above: impl Fn(usize) -> StructuredBlockRecord,
    ) -> Vec<StructuredPageRecord> {
        (0..12)
            .map(|index| {
                let head = line_block("The Mill on the River", 40.0, 9.0, false);
                let mut page = vec![line_above(index), head];
                page.extend(text_between(index, 80.0, 700.0));
                page
            })
            .collect()
    }

    #[test]
    fn a_line_higher_up_in_another_column_puts_no_head_inside_the_text() {
        let mut pages = heads_under(|index| StructuredBlockRecord {
            bbox: Some((420.0, 20.0, 520.0, 29.0)),
            ..line_block(&distinct_line(index), 20.0, 9.0, false)
        });
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Mill").len(), 12);
    }

    #[test]
    fn a_line_without_words_puts_no_head_inside_the_text() {
        let hour = |index: usize| format!("{}:{:02}", 8 + index / 5, 7 * index % 60);
        let mut pages = heads_under(|index| line_block(&hour(index), 20.0, 9.0, false));
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "Mill").len(), 12);
    }

    #[test]
    fn the_labels_of_a_form_filled_again_on_every_page_stay() {
        let mut pages: Vec<StructuredPageRecord> = (0..14)
            .map(|index| {
                let mut page = text_between(index, 40.0, 300.0);
                page.push(line_block("Work done", 320.0, 10.0, false));
                page.extend(text_between(index + 14, 340.0, 480.0));
                let request = "Please pay within thirty days of the date above.";
                page.push(line_block(request, 500.0, 10.0, false));
                page.extend(text_between(index + 28, 520.0, 700.0));
                page
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, ""), Vec::<&str>::new());
    }

    #[test]
    fn a_line_alone_on_its_page_is_furniture_only_word_for_word() {
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|index| match index {
                3 | 11 | 17 | 23 => {
                    vec![line_block("This page is left blank", 300.0, 10.0, false)]
                }
                5..=8 => {
                    let caption = format!("Figure 3-{}. The mill at work", index - 4);
                    vec![line_block(&caption, 500.0, 10.0, false)]
                }
                _ => text_between(index, 40.0, 700.0),
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        assert_eq!(left_out_in(&pages, "blank").len(), 4);
        assert_eq!(left_out_in(&pages, "Figure"), Vec::<&str>::new());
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
