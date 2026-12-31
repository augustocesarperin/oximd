mod page_text;

use std::collections::{BTreeMap, HashMap, HashSet};

use oximd_core::{
    BlockRole, LeftOutLine, LeftOutReason, StructuredBlockRecord, StructuredPageRecord,
    roman_numeral_value,
};

use super::text_normalization::squeeze_spaces;
use crate::pipeline::compile::block_semantics::{block_is_all_bold, median_line_size};
use crate::pipeline::compile::page_plan::estimate_body_sizes_from_structured_document_records;
use crate::pipeline::scans::pictures;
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
pub(crate) const PAGES_PER_FRAME_EXCEPTION: usize = 10;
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

pub(crate) fn mark_repeated_page_furniture(pages: &mut [StructuredPageRecord]) {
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
        let is_index = super::tables::page_fragments::is_index_page(blocks);
        for (block, record) in blocks.iter().enumerate() {
            if pictures::is_figure_text(record)
                || is_index && super::tables::page_fragments::closes_an_index_entry(record)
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
            text.role = number.role.take();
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
        || pictures::is_figure_text(block)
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

pub(crate) fn settle_page_edges(pages: &mut [StructuredPageRecord], remove: bool) {
    let is_edge = |block: &StructuredBlockRecord| block.role == Some(BlockRole::PageEdge);
    let text_reaches: Vec<(f64, f64)> = pages
        .iter()
        .map(|page| {
            page.iter()
                .filter(|block| block.role.is_none())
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
        block.role = None;
        if remove && in_margin {
            block.leave_out(LeftOutReason::Margin);
        }
    }
}

pub(crate) fn mark_standalone_page_number_blocks(pages: &mut [StructuredPageRecord]) {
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

pub(crate) fn leave_out_detached_scripts(pages: &mut [StructuredPageRecord]) -> Vec<LeftOutLine> {
    let geometries = page_band_geometries(pages);
    let mut taken = Vec::new();
    for (index, (page, geometry)) in pages.iter_mut().zip(geometries).enumerate() {
        let Some(geometry) = geometry else {
            continue;
        };
        for at in 0..page.len() {
            if !is_text_of_its_page(&page[at]) || page[at].role == Some(BlockRole::Code) {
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
    block.role != Some(BlockRole::Furniture)
        && !pictures::is_figure_text(block)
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
    let is_numeral = |ch: char| ch.is_ascii_digit() || "ivxlcIVXLC".contains(ch);
    text.chars().any(is_numeral)
        && text
            .chars()
            .all(|ch| is_numeral(ch) || DASHES.contains(&ch) || ch.is_whitespace())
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
        median_line_size(&block.line_sizes, self.text_size) / self.text_size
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

pub(crate) fn is_a_running_line(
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

pub(crate) fn looks_page_edge_marker_block(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().any(|ch| ch.is_ascii_digit())
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch.is_whitespace() || ch == '|')
}

#[cfg(test)]
mod tests;
