use std::collections::{BTreeMap, HashMap, HashSet};

use oximd_core::{
    BlockKind, HeadingSource, StructuredBlockRecord, StructuredPageRecord, body_size_at,
};

use super::bold_titles::opens_with_section_number;
use super::headings::{
    average_leading_heading_size, explicit_heading_level_hint, heading_line_group, heading_of,
    should_suppress_heading_candidate,
};
use super::page_context::PageDocumentContext;
use super::{BlockSemantics, block_is_all_bold, have_bold_letters};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct HeadingStyleSignature {
    pub(crate) half_point_size: i32,
    pub(crate) boldish: bool,
}

fn heading_style_signature(
    block: &StructuredBlockRecord,
    heading_line_count: usize,
    page_body_size: f64,
) -> Option<HeadingStyleSignature> {
    if heading_line_count == 0 {
        return None;
    }
    let avg_line_size = average_leading_heading_size(block, heading_line_count, page_body_size);
    if !(avg_line_size.is_finite() && avg_line_size > 0.0) {
        return None;
    }
    let boldish = block_is_all_bold(block) || block.bold_share() >= 0.55;
    if !boldish && avg_line_size < page_body_size * 1.08 {
        return None;
    }
    Some(HeadingStyleSignature {
        half_point_size: (avg_line_size * 2.0).round() as i32,
        boldish,
    })
}

pub(crate) fn repeated_heading_styles(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    all_page_semantics: &[Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) -> HashSet<HeadingStyleSignature> {
    let mut counts: HashMap<HeadingStyleSignature, usize> = HashMap::new();

    for (page_index, (page, page_semantics)) in
        pages.iter().zip(all_page_semantics.iter()).enumerate()
    {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        let page_body_size = body_size_at(page_body_sizes, page_index);
        for (block, semantics) in page.iter().zip(page_semantics.iter()) {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            let Some(signature) =
                heading_style_signature(block, semantics.heading_line_count.max(1), page_body_size)
            else {
                continue;
            };
            *counts.entry(signature).or_insert(0) += 1;
        }
    }

    counts
        .into_iter()
        .filter(|&(_, count)| count >= 2)
        .map(|(style, _)| style)
        .collect()
}

pub(crate) fn promote_repeated_heading_style(
    block: &StructuredBlockRecord,
    semantics: &BlockSemantics,
    page_body_size: f64,
    profile_heading_sizes: &[f64],
    repeated_heading_styles: &HashSet<HeadingStyleSignature>,
) -> Option<BlockSemantics> {
    if semantics.kind != BlockKind::Paragraph
        || block.table_grid.is_some()
        || block.no_title.is_some()
    {
        return None;
    }

    let heading_candidate = heading_line_group(block.raw_lines.as_slice())?;
    let signature = heading_style_signature(block, heading_candidate.lines.len(), page_body_size)?;
    if !repeated_heading_styles.contains(&signature) {
        return None;
    }

    let avg_line_size =
        average_leading_heading_size(block, heading_candidate.lines.len(), page_body_size);
    let explicit_heading_level =
        explicit_heading_level_hint(heading_candidate.joined_text.as_str());
    if should_suppress_heading_candidate(
        heading_candidate.joined_text.as_str(),
        avg_line_size,
        page_body_size,
        explicit_heading_level,
    ) {
        return None;
    }
    Some(heading_of(
        heading_candidate,
        explicit_heading_level,
        avg_line_size,
        page_body_size,
        profile_heading_sizes,
    ))
}

const SIZE_ROUNDING: f64 = 0.01;
const MAX_HEADING_LEVEL: usize = 6;
const MIN_TEXT_LINES: usize = 3;

fn level_by_number(title: &BlockSemantics) -> Option<usize> {
    let text = title.heading_text.as_deref()?;
    explicit_heading_level_hint(text)
}

#[derive(Default)]
struct OpenTitles(Vec<(usize, usize)>);

impl OpenTitles {
    fn place(&mut self, rank: usize) -> usize {
        let mut room = self.0.last().map_or(1, |(_, level)| level + 1);
        while let Some((_, level)) = self.0.pop_if(|(its_rank, _)| *its_rank >= rank) {
            room = level;
        }
        self.0.push((rank, rank.min(room)));
        rank.min(room)
    }

    fn place_at(&mut self, level: usize) -> usize {
        while self.0.pop_if(|title| title.1 >= level).is_some() {}
        let rank = self.0.last().map_or(level, |(above, _)| level.max(*above));
        self.0.push((rank, level));
        level
    }
}

pub(crate) fn normalize_document_heading_levels(
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) {
    let mut raw_levels = Vec::new();

    for (page_index, page_semantics) in all_page_semantics.iter().enumerate() {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        for semantics in page_semantics {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            if let Some(level) = semantics.heading_level {
                raw_levels.push(level.max(1));
            }
        }
    }

    raw_levels.sort_unstable();
    raw_levels.dedup();
    if raw_levels.is_empty() {
        return;
    }

    let level_map: BTreeMap<usize, usize> = raw_levels
        .into_iter()
        .enumerate()
        .map(|(idx, raw)| (raw, idx + 1))
        .collect();

    let mut open = OpenTitles::default();
    for (page_index, page_semantics) in all_page_semantics.iter_mut().enumerate() {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        for semantics in page_semantics {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            let Some(raw_level) = semantics.heading_level else {
                continue;
            };
            semantics.heading_level = Some(match level_by_number(semantics) {
                Some(level) => open.place_at(level.max(1)),
                None => open.place(
                    level_map
                        .get(&raw_level.max(1))
                        .copied()
                        .unwrap_or(raw_level),
                ),
            });
        }
    }
}

/// Numbers and bookmarks count from the first section. Where a title opens the text, without a
/// number and set larger or heavier than every section, the sections rank one level under it.
pub(crate) fn rank_sections_under_the_title(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) {
    let headings: Vec<(usize, usize)> = all_page_semantics
        .iter()
        .zip(page_contexts)
        .enumerate()
        .filter(|(_, (_, context))| !context.probable_toc && !context.probable_front_matter)
        .flat_map(|(page, (semantics, _))| {
            let headings = semantics.iter().enumerate();
            headings
                .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
                .map(move |(index, _)| (page, index))
        })
        .collect();
    let Some((&title, sections)) = headings.split_first() else {
        return;
    };
    let semantics_of = |(page, index): (usize, usize)| &all_page_semantics[page][index];
    let is_counted = |at| {
        let title = semantics_of(at);
        title.heading_source == Some(HeadingSource::Outline) || level_by_number(title).is_some()
    };
    let weight = |(page, index): (usize, usize)| {
        let block = &pages[page][index];
        (
            (block.largest_size() * 2.0).round() as i32,
            block_is_all_bold(block),
        )
    };
    let opens_the_text =
        pages[title.0]
            .iter()
            .zip(&all_page_semantics[title.0])
            .any(|(block, semantics)| {
                semantics.kind == BlockKind::Paragraph && block.raw_lines.len() >= MIN_TEXT_LINES
            });
    let carries_a_number = semantics_of(title)
        .heading_text
        .as_deref()
        .is_some_and(opens_with_section_number);
    let shares_its_level =
        |at| is_counted(at) || semantics_of(at).heading_level == semantics_of(title).heading_level;
    if !opens_the_text
        || carries_a_number
        || is_counted(title)
        || sections
            .iter()
            .any(|&at| shares_its_level(at) && weight(at) >= weight(title))
    {
        return;
    }
    let counted: Vec<bool> = sections.iter().map(|&at| is_counted(at)).collect();
    for (&(page, index), counted) in sections.iter().zip(counted) {
        let semantics = &mut all_page_semantics[page][index];
        semantics.heading_level = semantics
            .heading_level
            .map(|level| (level + usize::from(counted)).clamp(2, MAX_HEADING_LEVEL));
    }
}

type TitlePrint = (i32, bool);

fn print_of_title(block: &StructuredBlockRecord, title: &BlockSemantics) -> TitlePrint {
    let count = title.heading_line_count.max(1);
    let lines = &block.lines[..count.min(block.lines.len())];
    let spans = lines.iter().flat_map(|line| &line.spans);
    let size = spans
        .filter(|span| span.text.chars().any(char::is_alphabetic))
        .map(|span| span.size)
        .chain(block.line_sizes.iter().take(count).copied())
        .filter(|size| size.is_finite())
        .fold(0.0, f64::max);
    ((size * 2.0).round() as i32, have_bold_letters(lines))
}

struct Section {
    print: TitlePrint,
    level: usize,
    number: Option<usize>,
}

pub(crate) fn rank_titles_in_their_section(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let mut titles: Vec<(TitlePrint, &mut BlockSemantics)> = pages
        .iter()
        .zip(all_page_semantics)
        .flat_map(|(page, semantics)| page.iter().zip(semantics))
        .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
        .map(|(block, title)| (print_of_title(block, title), title))
        .collect();
    let has_a_bookmark =
        |title: &BlockSemantics| title.heading_source == Some(HeadingSource::Outline);
    let mut open: Vec<Section> = Vec::new();
    for titles in
        titles.chunk_by_mut(|(_, title), (_, next)| has_a_bookmark(title) == has_a_bookmark(next))
    {
        if has_a_bookmark(titles[0].1) {
            for (print, title) in titles {
                let level = title.heading_level.unwrap_or(1);
                open.retain(|section| section.level < level);
                open.push(Section {
                    print: *print,
                    level,
                    number: level_by_number(title),
                });
            }
            continue;
        }
        let mut rest = titles;
        while let Some(section) = open.last() {
            let end = rest.iter().position(|(print, _)| *print > section.print);
            let (inside, after) = rest.split_at_mut(end.unwrap_or(rest.len()));
            rank_titles_under(section, inside);
            if after.is_empty() {
                break;
            }
            rest = after;
            open.pop();
        }
    }
}

fn rank_titles_under(section: &Section, titles: &mut [(TitlePrint, &mut BlockSemantics)]) {
    let level = section.level;
    let is_smaller = |print: &TitlePrint| *print < section.print;
    let floors = levels_under(level, titles.iter().filter(|(print, _)| is_smaller(print)));
    let mut open = OpenTitles::default();
    open.place_at(level);
    for (print, title) in titles {
        let number = level_by_number(title);
        let by_number = number
            .zip(section.number)
            .map(|(number, of_section)| (level + number).saturating_sub(of_section).max(1));
        let rank = if is_smaller(print) {
            let floor = floors.get(&print.0).copied();
            by_number.or(title.heading_level).max(floor)
        } else if number.is_some() {
            by_number.or(title.heading_level)
        } else {
            Some(level)
        };
        title.heading_level = rank.map(|rank| open.place(rank).min(MAX_HEADING_LEVEL));
    }
}

fn levels_under<'a>(
    section: usize,
    titles: impl Iterator<Item = &'a (TitlePrint, &'a mut BlockSemantics)>,
) -> BTreeMap<i32, usize> {
    let mut sizes: BTreeMap<i32, (usize, bool)> = BTreeMap::new();
    for ((size, _), title) in titles {
        let (highest, are_numbered) = sizes.entry(*size).or_insert((usize::MAX, true));
        *highest = title
            .heading_level
            .map_or(*highest, |level| level.min(*highest));
        *are_numbered &= title.heading_source == Some(HeadingSource::Numbering);
    }
    let (mut floor, mut above) = (section, 0);
    let floors = sizes
        .into_iter()
        .rev()
        .map(|(size, (level, are_numbered))| {
            floor += usize::from(are_numbered || level > above);
            above = above.max(level);
            (size, floor)
        });
    floors.collect()
}

pub(crate) fn resolve_heading_level(
    avg_line_size: f64,
    page_body_size: f64,
    profile_heading_sizes: &[f64],
) -> usize {
    if let Some(level) = profile_heading_sizes
        .iter()
        .position(|&smallest| avg_line_size + SIZE_ROUNDING >= smallest)
    {
        return level + 1;
    }
    if !profile_heading_sizes.is_empty() {
        return (profile_heading_sizes.len() + 1).min(MAX_HEADING_LEVEL);
    }
    if avg_line_size >= page_body_size * 1.6 {
        1
    } else {
        2
    }
}
