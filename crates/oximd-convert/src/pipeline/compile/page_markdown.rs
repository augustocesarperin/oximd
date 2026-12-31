use std::collections::{HashMap, HashSet};

use oximd_core::{
    BlockKind, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord, opens_a_figure_caption, page_mark,
};
use oximd_markdown::render_structured_payload_markdown;
use oximd_pdf::ExportedImage;
use rayon::prelude::*;

use super::block_semantics::code::document_sets_code_in_monospace;
use super::footnote_links::{PageNoteLinks, find_note_links, rewritten_note};
use super::joined_paragraphs::{
    RenderedBlock, join_paragraph_continuations, placed_record_spans, type_sizes,
};
use super::listings::{ListingTurn, listings_over_page_breaks};
use super::page_plan::{DocumentPlan, PlannedBlock, TITLE_LINE_SIZE};
use super::structured_output::{append_joined_line, is_in_a_figure};
use crate::pipeline::scans::pictures;

pub(crate) fn render_planned_markdown(
    pages: &[StructuredPageRecord],
    plan: &DocumentPlan,
    assembly: &PageAssembly<'_>,
) -> String {
    let note_links = find_note_links(pages, &assembly.kinds);
    let mut rendered_pages: Vec<Vec<RenderedBlock>> = pages
        .par_iter()
        .zip(&assembly.turns)
        .enumerate()
        .map(|(page_index, (page, turn))| {
            render_page_blocks(page, plan.get(page_index), turn, assembly.code_font_known)
        })
        .collect();
    for (page_blocks, links) in rendered_pages.iter_mut().zip(&note_links) {
        link_page_notes(page_blocks, links);
    }
    join_paragraph_continuations(&mut rendered_pages);
    for (page_blocks, page_images) in rendered_pages.iter_mut().zip(assembly.images) {
        place_images(page_blocks, page_images);
    }

    join_rendered_pages(&rendered_pages, assembly.mark_pages)
}

fn numeric_figure_rows(block: &StructuredBlockRecord, kind: BlockKind) -> Option<Vec<String>> {
    if kind != BlockKind::Paragraph || !pictures::is_figure_text(block) || block.lines.len() < 3 {
        return None;
    }
    if !block.lines.iter().all(|line| {
        let mut numbers = line
            .text
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty());
        numbers.nth(1).is_some()
            && line
                .text
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_whitespace() || "+−-×*/÷=.,:()%".contains(c))
    }) {
        return None;
    }
    let mut rows = Vec::with_capacity(block.lines.len() + 3);
    rows.push("```text".into());
    rows.extend(block.lines.iter().map(|line| line.text.clone()));
    rows.extend(["```".into(), String::new()]);
    Some(rows)
}

pub(super) fn render_page_blocks(
    page: &StructuredPageRecord,
    page_plan: Option<&Vec<PlannedBlock>>,
    turn: &ListingTurn,
    code_font_known: bool,
) -> Vec<RenderedBlock> {
    let mut rendered = Vec::new();
    for (item_index, block) in page.iter().enumerate() {
        let Some(plan_item) = page_plan.and_then(|items| items.get(item_index)) else {
            continue;
        };
        if turn.taken == Some(item_index)
            || block.table_grid.is_none() && !has_readable_text(&block.text)
        {
            continue;
        }
        let heading_override = if plan_item.kind == BlockKind::Heading {
            plan_item
                .heading_text
                .as_ref()
                .map(|title| lines_led_by_title(block, title, plan_item.heading_line_count))
        } else {
            None
        };
        let render_lines = heading_override
            .as_deref()
            .unwrap_or_else(|| turn.lines(item_index, block));
        rendered.push(RenderedBlock {
            kind: plan_item.kind,
            figure_text: is_in_a_figure(block, plan_item.kind),
            opens_a_caption: opens_a_figure_caption(&block.text),
            source: Some(item_index),
            bbox: block.bbox,
            type_sizes: type_sizes(block.lines.iter().map(placed_record_spans)),
            lines: numeric_figure_rows(block, plan_item.kind).unwrap_or_else(|| {
                render_structured_payload_markdown(
                    plan_item.kind,
                    plan_item.heading_level,
                    if heading_override.is_some() {
                        1
                    } else {
                        plan_item.heading_line_count
                    },
                    render_lines,
                    block.table_grid.as_ref(),
                    code_font_known,
                )
            }),
        });
    }
    rendered
}

fn lines_led_by_title(
    block: &StructuredBlockRecord,
    title: &str,
    heading_line_count: usize,
) -> Vec<StructuredLineRecord> {
    let size = block.line_sizes.first().copied().unwrap_or(TITLE_LINE_SIZE);
    let tail_start = match heading_line_count {
        0 => block.lines.len(),
        count => count.min(block.lines.len()),
    };
    let (heading, tail) = block.lines.split_at(tail_start);
    std::iter::once(StructuredLineRecord {
        text: title.to_string(),
        spans: title_spans(title, heading, size),
        ..Default::default()
    })
    .chain(tail.iter().cloned())
    .collect()
}

fn title_spans(
    title: &str,
    heading: &[StructuredLineRecord],
    size: f64,
) -> Vec<StructuredSpanRecord> {
    let printed: Vec<(char, bool)> = heading
        .iter()
        .flat_map(|line| &line.spans)
        .flat_map(|span| span.text.chars().map(|ch| (ch, span.is_monospace)))
        .filter(|(ch, _)| !ch.is_whitespace())
        .collect();
    let letters = title.chars().filter(|ch| !ch.is_whitespace());
    let as_printed = letters.eq(printed.iter().map(|&(ch, _)| ch));
    let mut fonts = printed.iter().map(|&(_, is_code)| is_code && as_printed);
    let mut is_code = false;
    let set: Vec<(char, bool)> = title
        .chars()
        .map(|ch| {
            if !ch.is_whitespace() {
                is_code = fonts.next().unwrap_or(false);
            }
            (ch, is_code)
        })
        .collect();
    set.chunk_by(|left, right| left.1 == right.1)
        .map(|run| StructuredSpanRecord {
            text: run.iter().map(|&(ch, _)| ch).collect(),
            size,
            is_monospace: run[0].1,
            ..Default::default()
        })
        .collect()
}

pub(super) fn join_rendered_pages(
    rendered_pages: &[Vec<RenderedBlock>],
    mark_pages: bool,
) -> String {
    let mut markdown = String::new();
    let mut markdown_first = true;
    let mut above: Option<&RenderedBlock> = None;
    for (page, page_blocks) in (1..).zip(rendered_pages) {
        let mut mark = mark_pages.then(|| page_mark(page));
        for block in page_blocks {
            if above.is_some_and(|above| block.is_an_item_under(above)) {
                markdown.truncate(markdown.trim_end_matches('\n').len());
            }
            if let Some(mark) = mark.take_if(|_| block.has_text()) {
                append_joined_line(&mut markdown, &mut markdown_first, &mark);
            }
            for line in &block.lines {
                append_joined_line(&mut markdown, &mut markdown_first, line);
            }
            if block.has_text() {
                above = Some(block);
            }
        }
    }
    markdown
}

pub(super) const MARGIN_LINE_MAX_CHARS: usize = 80;

fn link_page_notes(blocks: &mut [RenderedBlock], links: &PageNoteLinks) {
    let rewritten: HashMap<String, (usize, Vec<String>)> = blocks
        .iter()
        .enumerate()
        .filter_map(|(position, block)| {
            let (number, label) = links.note_label(block.source?)?;
            let lines = rewritten_note(&block.lines, number, label)?;
            Some((label.to_string(), (position, lines)))
        })
        .collect();
    if rewritten.is_empty() {
        return;
    }
    let notes: HashSet<String> = rewritten.keys().cloned().collect();
    let linked: Vec<String> = blocks
        .iter_mut()
        .filter_map(|block| Some((block.source?, block)))
        .flat_map(|(source, block)| links.link_marks(source, &mut block.lines, &notes))
        .collect();
    let mut rewritten = rewritten;
    for label in linked {
        if let Some((position, lines)) = rewritten.remove(&label) {
            blocks[position].lines = lines;
        }
    }
}

fn has_readable_text(text: &str) -> bool {
    text.chars().any(|ch| {
        !ch.is_whitespace() && !matches!(ch, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10ffff}')
    })
}

pub(crate) struct PageAssembly<'a> {
    pub(super) mark_pages: bool,
    pub(super) images: &'a [Vec<ExportedImage>],
    pub(super) kinds: Vec<Vec<BlockKind>>,
    pub(super) turns: Vec<ListingTurn>,
    pub(super) code_font_known: bool,
}

impl<'a> PageAssembly<'a> {
    pub(crate) fn new(
        pages: &[StructuredPageRecord],
        plan: &DocumentPlan,
        mark_pages: bool,
        images: &'a [Vec<ExportedImage>],
    ) -> Self {
        let kinds: Vec<Vec<BlockKind>> = plan
            .iter()
            .map(|items| items.iter().map(|item| item.kind).collect())
            .collect();
        let turns = listings_over_page_breaks(pages, &kinds);
        Self {
            mark_pages,
            images,
            kinds,
            turns,
            code_font_known: document_sets_code_in_monospace(pages),
        }
    }
}

pub(super) fn place_images(blocks: &mut Vec<RenderedBlock>, images: &[ExportedImage]) {
    let mut placed: Vec<(usize, &ExportedImage)> = images
        .iter()
        .map(|image| {
            let at = blocks
                .iter()
                .position(|block| block.follows_image(image.bbox))
                .unwrap_or(blocks.len());
            (at, image)
        })
        .collect();
    order_images(&mut placed);
    for (offset, (at, image)) in placed.into_iter().enumerate() {
        blocks.insert(at + offset, RenderedBlock::image(image));
    }
}

pub(super) fn order_images(placed: &mut [(usize, &ExportedImage)]) {
    placed.sort_by(|(a, first), (b, second)| a.cmp(b).then(first.bbox.1.total_cmp(&second.bbox.1)));
    let mut start = 0;
    while start < placed.len() {
        let (slot, first) = placed[start];
        let mut middle = (first.bbox.1 + first.bbox.3) / 2.;
        let mut end = start + 1;
        while let Some(&(at, next)) = placed.get(end) {
            if at != slot || next.bbox.1 >= middle {
                break;
            }
            middle = middle.min((next.bbox.1 + next.bbox.3) / 2.);
            end += 1;
        }
        placed[start..end].sort_by(|(_, a), (_, b)| a.bbox.0.total_cmp(&b.bbox.0));
        start = end;
    }
}
