use std::collections::HashSet;

use oximd_core::{
    BlockKind, BlockRole, DEFAULT_BODY_SIZE, HeadingSource, StructuredBlockRecord,
    StructuredPageRecord, body_size_at, weighted_median,
};
use rayon::prelude::*;

use super::block_semantics::bold_titles::promote_standalone_bold_titles;
use super::block_semantics::code::{
    annotate_code_related_semantics, apply_materialized_semantic_role,
    document_sets_code_in_monospace,
};
use super::block_semantics::document_title::{
    title_a_document_without_headings, title_the_first_page,
};
use super::block_semantics::heading_levels::{
    HeadingStyleSignature, normalize_document_heading_levels, promote_repeated_heading_style,
    rank_sections_under_the_title, rank_titles_in_their_section, repeated_heading_styles,
};
use super::block_semantics::headings::{PageHeadingScale, reads_like_a_title};
use super::block_semantics::labels::{demote_callout_labels, demote_chart_label_headings};
use super::block_semantics::page_context::{
    PageDocumentContext, normalize_page_semantics_for_document_context, page_document_context,
};
use super::block_semantics::{
    BlockClassificationInput, BlockSemantics, annotate_table_related_semantics, classify_block,
};
use super::size_profile::{SizeProfile, size_profile};
use super::structural_toc::structured_block_is_toc_heading;
use super::{outline_hierarchy, tagged_roles};
use crate::pipeline::prepare::text_normalization::squeeze_spaces;
use crate::pipeline::scans::pictures;

pub(crate) fn estimate_body_sizes_from_structured_document_records(
    pages: &[StructuredPageRecord],
) -> Vec<f64> {
    let sized = |page: &StructuredPageRecord| -> Vec<(f64, usize)> {
        page.iter()
            .flat_map(|block| {
                block
                    .line_sizes
                    .iter()
                    .zip(&block.raw_lines)
                    .map(|(size, line)| {
                        (*size, line.chars().filter(|ch| !ch.is_whitespace()).count())
                    })
            })
            .filter(|&(size, chars)| size.is_finite() && size > 0.0 && chars > 0)
            .collect()
    };
    let per_page: Vec<Vec<(f64, usize)>> = pages.iter().map(sized).collect();
    let document = weighted_median(per_page.iter().flatten().copied());
    per_page
        .into_iter()
        .map(|sizes| match (weighted_median(sizes), document) {
            (Some(page), Some(document)) => page.max(document),
            (page, document) => page.or(document).unwrap_or(DEFAULT_BODY_SIZE),
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PlannedBlock {
    pub(crate) kind: BlockKind,
    pub(crate) heading_level: Option<usize>,
    pub(crate) heading_text: Option<String>,
    pub(crate) heading_line_count: usize,
    pub(crate) section_path: Vec<String>,
    pub(crate) section_title: Option<String>,
    pub(crate) section_level: Option<usize>,
    pub(crate) heading_source: Option<HeadingSource>,
}

pub(crate) type DocumentPlan = Vec<Vec<PlannedBlock>>;

pub(super) const TITLE_LINE_SIZE: f64 = 12.0;

const MAX_HEADING_LEVELS: usize = 4;

pub(crate) fn classify_pages(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
) -> (Vec<Vec<BlockSemantics>>, Vec<PageDocumentContext>) {
    let SizeProfile {
        body_size: profile_body_size,
        heading_sizes: profile_heading_sizes,
    } = size_profile(pages, page_body_sizes, MAX_HEADING_LEVELS);

    let mut all_page_semantics: Vec<Vec<BlockSemantics>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let scale = PageHeadingScale {
                page_body_size: body_size_at(page_body_sizes, page_index),
                profile_body_size,
                profile_heading_sizes: &profile_heading_sizes,
                page_index,
            };
            classify_page_blocks(page, scale)
        })
        .collect();

    let mut page_contexts = page_contexts_of(pages, &all_page_semantics);
    let repeated_styles = repeated_heading_styles(
        pages,
        page_body_sizes,
        all_page_semantics.as_slice(),
        page_contexts.as_slice(),
    );
    if !repeated_styles.is_empty() {
        promote_repeated_heading_styles(
            pages,
            page_body_sizes,
            &mut all_page_semantics,
            &page_contexts,
            &profile_heading_sizes,
            &repeated_styles,
        );
        page_contexts = page_contexts_of(pages, &all_page_semantics);
    }

    (all_page_semantics, page_contexts)
}

fn classify_page_blocks(
    page: &StructuredPageRecord,
    scale: PageHeadingScale,
) -> Vec<BlockSemantics> {
    let mut page_semantics: Vec<BlockSemantics> = page
        .iter()
        .map(|block| {
            let mut semantics = classify_block(BlockClassificationInput {
                text: block.text.as_str(),
                raw_lines: block.raw_lines.as_slice(),
                line_sizes: block.line_sizes.as_slice(),
                is_structural_table: block
                    .table_grid
                    .as_ref()
                    .map(|grid| !grid.is_empty())
                    .unwrap_or(false),
                page_body_size: scale.page_body_size,
                profile_body_size: scale.profile_body_size,
                profile_heading_sizes: scale.profile_heading_sizes,
                page_index: scale.page_index,
            });
            apply_materialized_semantic_role(block, &mut semantics);
            semantics
        })
        .collect();
    normalize_page_semantics_for_document_context(page, page_semantics.as_mut_slice(), scale);
    page_semantics
}

fn page_contexts_of(
    pages: &[StructuredPageRecord],
    all_page_semantics: &[Vec<BlockSemantics>],
) -> Vec<PageDocumentContext> {
    pages
        .iter()
        .enumerate()
        .map(|(page_index, page)| {
            page_document_context(page_index, page, all_page_semantics[page_index].as_slice())
        })
        .collect()
}

fn promote_repeated_heading_styles(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
    profile_heading_sizes: &[f64],
    repeated_heading_styles: &HashSet<HeadingStyleSignature>,
) {
    for (page_index, (page, page_semantics)) in
        pages.iter().zip(all_page_semantics.iter_mut()).enumerate()
    {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        let page_body_size = body_size_at(page_body_sizes, page_index);
        for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
            if let Some(promoted) = promote_repeated_heading_style(
                block,
                semantics,
                page_body_size,
                profile_heading_sizes,
                repeated_heading_styles,
            ) {
                *semantics = promoted;
            }
        }
    }
}

pub(crate) fn structured_plan_from_records_with_flags(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> (DocumentPlan, bool) {
    let (mut all_page_semantics, page_contexts) = classify_pages(pages, page_body_sizes);

    let outline_applied = settle_document_semantics(
        pages,
        &mut all_page_semantics,
        &page_contexts,
        page_body_sizes,
        pdf_outline,
    );
    (
        plan_pages(pages, &all_page_semantics, &page_contexts),
        outline_applied,
    )
}

fn settle_document_semantics(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
    page_body_sizes: &[f64],
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> bool {
    promote_standalone_bold_titles(pages, all_page_semantics, page_contexts);
    demote_chart_label_headings(pages, all_page_semantics);
    demote_callout_labels(pages, all_page_semantics);
    title_the_first_page(pages, all_page_semantics);
    title_a_document_without_headings(pages, all_page_semantics);
    normalize_document_heading_levels(all_page_semantics, page_contexts);
    let outline_applied_count =
        outline_hierarchy::apply_pdf_outline_heading_levels(pages, all_page_semantics, pdf_outline);
    rank_sections_under_the_title(pages, all_page_semantics, page_contexts);
    rank_titles_in_their_section(pages, all_page_semantics);
    tagged_roles::apply_tagged_heading_roles(pages, all_page_semantics);
    outline_hierarchy::late_demote_unanchored_prose_headings(
        pages,
        all_page_semantics,
        page_body_sizes,
    );
    outline_hierarchy::late_demote_numbering_covered_by_bookmarks(pages, all_page_semantics);
    pictures::keep_figure_text_out_of_headings(pages, all_page_semantics);
    if let Some((page, kinds)) = pages.first().zip(all_page_semantics.first_mut()) {
        for (block, kind) in page.iter().zip(kinds) {
            if matches!(block.role, Some(BlockRole::Byline | BlockRole::Affiliation)) {
                *kind = BlockSemantics::default();
            }
        }
    }

    let code_font_known = document_sets_code_in_monospace(pages);
    for (page, page_semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        annotate_table_related_semantics(page, page_semantics.as_mut_slice());
        annotate_code_related_semantics(page, page_semantics.as_mut_slice(), code_font_known);
        for (block, kind) in page.iter().zip(page_semantics.iter_mut()) {
            if block.role == Some(BlockRole::ListingSource) {
                *kind = BlockSemantics::of_kind(BlockKind::Caption);
            }
        }
    }
    super::block_semantics::document_title::confirm_cover_title(
        pages,
        all_page_semantics,
        page_body_sizes,
    );
    outline_applied_count > 0
}

fn plan_pages(
    pages: &[StructuredPageRecord],
    all_page_semantics: &[Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) -> DocumentPlan {
    let mut section_stack: Vec<(usize, String)> = Vec::new();
    let mut planned_pages = Vec::with_capacity(pages.len());

    for (page_index, page) in pages.iter().enumerate() {
        let mut planned_page = Vec::with_capacity(page.len());
        let page_semantics = all_page_semantics
            .get(page_index)
            .cloned()
            .unwrap_or_default();
        let page_context = page_contexts.get(page_index).copied().unwrap_or_default();
        for (block, mut semantics) in page.iter().zip(page_semantics) {
            if semantics.kind != BlockKind::Furniture {
                make_a_contents_title(block, &mut semantics);
            }

            let contents_entry = page_context.probable_toc
                && oximd_markdown::ends_with_page_number(block.text.as_str());
            if (page_context.probable_front_matter || contents_entry)
                && semantics.kind == BlockKind::Heading
            {
                semantics = BlockSemantics::default();
            }
            if semantics.kind == BlockKind::Heading
                && let Some(level) = semantics.heading_level
                && let Some(title) = semantics.heading_text.clone()
            {
                outline_hierarchy::push_section(&mut section_stack, level, title);
            }

            let section_path: Vec<String> = section_stack
                .iter()
                .map(|(_, title)| title.clone())
                .collect();
            let section_title = section_stack.last().map(|(_, title)| title.clone());
            let section_level = section_stack.last().map(|(level, _)| *level);

            planned_page.push(PlannedBlock {
                kind: semantics.kind,
                heading_level: semantics.heading_level,
                heading_text: semantics.heading_text,
                heading_line_count: semantics.heading_line_count,
                section_path,
                section_title,
                section_level,
                heading_source: semantics.heading_source,
            });
        }

        planned_pages.push(planned_page);
    }

    planned_pages
}

fn make_a_contents_title(block: &StructuredBlockRecord, semantics: &mut BlockSemantics) {
    if structured_block_is_toc_heading(block) {
        let title = squeeze_spaces(&block.text);
        if reads_like_a_title(&title) {
            *semantics = BlockSemantics::heading(2, title, 1, HeadingSource::Style);
        }
    }
}
