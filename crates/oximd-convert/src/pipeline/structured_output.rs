use std::collections::{HashMap, HashSet};

use oximd_core::{
    Bbox, BlockKind, BlockRole, DEFAULT_BODY_SIZE, DocumentAudit, Error, HeadingSource, MathKind,
    NoTitle, OcrMode, StructuredBlockOut, StructuredBlockRecord, StructuredDocumentOut,
    StructuredLineOut, StructuredLineRecord, StructuredMetadataOut, StructuredOutlineEntryOut,
    StructuredPageOut, StructuredPageRecord, StructuredSpanOut, StructuredSpanRecord,
    StructuredTableOut, body_size_at, compute_readiness_score, opens_a_figure_caption,
    weighted_median,
};
use oximd_document::ExportedImage;
use oximd_markdown::{Vocabulary, render_structured_payload_markdown};
use oximd_structured::build_document_profile_from_structured_records;
use rayon::prelude::*;

use super::StructuredCompileRequest;
use super::block_semantics::{
    BlockClassificationInput, BlockSemantics, HeadingStyleSignature, PageDocumentContext,
    PageHeadingScale, annotate_code_related_semantics, annotate_table_related_semantics,
    apply_materialized_semantic_role, classify_block, collect_repeated_heading_style_counts,
    demote_callout_labels, demote_chart_label_headings, document_sets_code_in_monospace,
    looks_like_false_heading_payload, normalize_document_heading_levels,
    normalize_page_semantics_for_document_context, page_document_context,
    promote_repeated_heading_style, promote_standalone_bold_titles, rank_sections_under_the_title,
    rank_titles_in_their_section, title_a_document_without_headings, title_the_first_page,
};
use super::footnote_links::{PageNoteLinks, find_note_links, rewritten_note};
use super::listings::{ListingTurn, listings_over_page_breaks};
use super::markdown_finalization::{
    compact_non_whitespace, rebuild_structured_line_text_from_spans,
    should_insert_space_between_structured_span_text,
};
use super::page_router::{append_force_page_unresolved_reasons, page_router_force_unresolved};
use super::structural_toc::structured_block_is_toc_heading;
use super::text_frame::TextFrame;
use super::text_normalization::squeeze_spaces;
use super::{image_ocr, outline_hierarchy, tagged_roles};

pub(super) fn estimate_body_sizes_from_structured_document_records(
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

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PlannedBlock {
    pub(super) kind: BlockKind,
    pub(super) heading_level: Option<usize>,
    pub(super) heading_text: Option<String>,
    pub(super) heading_line_count: usize,
    pub(super) section_path: Vec<String>,
    pub(super) section_title: Option<String>,
    pub(super) section_level: Option<usize>,
    pub(super) heading_source: Option<HeadingSource>,
}

pub(super) type DocumentPlan = Vec<Vec<PlannedBlock>>;

const TITLE_LINE_SIZE: f64 = 12.0;

#[derive(Clone, Copy)]
pub(super) struct HeadingRules {
    pub(super) max_levels: usize,
    pub(super) size_ratio: f64,
    pub(super) caps_to_headings: bool,
}

const MAX_HEADING_LEVELS: usize = 4;

impl HeadingRules {
    pub(super) fn of(options: &oximd_core::Options) -> Self {
        HeadingRules {
            max_levels: MAX_HEADING_LEVELS,
            size_ratio: options.heading_size_ratio,
            caps_to_headings: options.caps_to_headings,
        }
    }
}

pub(super) fn classify_pages(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    headings: HeadingRules,
) -> (Vec<Vec<BlockSemantics>>, Vec<PageDocumentContext>) {
    let oximd_structured::SizeProfile {
        body_size: profile_body_size,
        heading_sizes: profile_heading_sizes,
    } = build_document_profile_from_structured_records(pages, page_body_sizes, headings.max_levels);

    let mut all_page_semantics: Vec<Vec<BlockSemantics>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let scale = PageHeadingScale {
                page_body_size: body_size_at(page_body_sizes, page_index),
                profile_body_size,
                profile_heading_sizes: &profile_heading_sizes,
                heading_size_ratio: headings.size_ratio,
                caps_to_headings: headings.caps_to_headings,
                page_index,
            };
            classify_page_blocks(page, scale)
        })
        .collect();

    let mut page_contexts = page_contexts_of(pages, &all_page_semantics);
    let repeated_heading_styles = collect_repeated_heading_style_counts(
        pages,
        page_body_sizes,
        all_page_semantics.as_slice(),
        page_contexts.as_slice(),
    );
    if !repeated_heading_styles.is_empty() {
        promote_repeated_heading_styles(
            pages,
            page_body_sizes,
            &mut all_page_semantics,
            &page_contexts,
            &profile_heading_sizes,
            &repeated_heading_styles,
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
                heading_size_ratio: scale.heading_size_ratio,
                caps_to_headings: scale.caps_to_headings,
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
    repeated_heading_styles: &HashMap<HeadingStyleSignature, usize>,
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

pub(super) fn structured_plan_from_records_with_flags(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    headings: HeadingRules,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> (DocumentPlan, bool) {
    let (mut all_page_semantics, page_contexts) = classify_pages(pages, page_body_sizes, headings);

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
    image_ocr::keep_figure_text_out_of_headings(pages, all_page_semantics);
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
    super::block_semantics::confirm_cover_title(pages, all_page_semantics, page_body_sizes);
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
        if !looks_like_false_heading_payload(&title) {
            *semantics = BlockSemantics::heading(2, title, 1, HeadingSource::Style);
        }
    }
}

pub(super) fn build_structured_block_output_records(
    page_index: usize,
    block: &StructuredBlockRecord,
    plan_item: &PlannedBlock,
    indents: &[usize],
) -> Result<StructuredBlockOut, Error> {
    let PlannedBlock {
        kind,
        heading_level,
        heading_text,
        heading_line_count,
        section_path,
        section_title,
        section_level,
        heading_source,
    } = plan_item;

    let mut line_outputs: Vec<StructuredLineOut> = block
        .lines
        .iter()
        .map(|line| line_output(line, *kind))
        .collect();
    for (line, &indent) in line_outputs.iter_mut().zip(indents) {
        if indent > 0 && !line.text.is_empty() {
            line.text.insert_str(0, &" ".repeat(indent));
        }
    }

    let mut export_text =
        if let Some(grid) = block.table_grid.as_ref().filter(|grid| !grid.is_empty()) {
            oximd_structured::table_text_from_grid(grid)
        } else if line_outputs.is_empty() {
            block.text.clone()
        } else {
            line_outputs
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
    let mut export_heading_line_count = *heading_line_count;
    if *kind == BlockKind::Heading
        && let Some(title) = heading_text
            .as_ref()
            .filter(|title| !title.is_empty() && **title != export_text)
    {
        (export_text, line_outputs) =
            retitled_heading_lines(block, title, *heading_line_count, line_outputs);
        export_heading_line_count = 1;
    }

    let region = region_for_semantics_kind(*kind).to_string();

    Ok(StructuredBlockOut {
        id: format!("p{}-b{}", page_index + 1, block.index + 1),
        continuation_sources: Vec::new(),
        page: page_index + 1,
        block: block.index + 1,
        kind: *kind,
        text: export_text,
        lines: line_outputs,
        heading_level: *heading_level,
        heading_line_count: export_heading_line_count,
        bbox: bbox_out(block.bbox),
        table: block.table_grid.as_ref().map(|grid| StructuredTableOut {
            grid: grid.clone(),
            table_type: block.table_type,
            score: block.table_score,
        }),
        section_path: if section_path.is_empty() {
            None
        } else {
            Some(section_path.clone())
        },
        section_title: section_title.clone(),
        section_level: *section_level,
        semantic_role: Some(semantic_role(block, *kind).to_string()),
        heading_source: *heading_source,
        region: Some(region),
    })
}

const FIGURE_TEXT: &str = "figure_text";

fn semantic_role(block: &StructuredBlockRecord, kind: BlockKind) -> &'static str {
    match block.role {
        Some(BlockRole::Byline) => "byline",
        Some(BlockRole::Affiliation) => "affiliation",
        _ if is_in_a_figure(block, kind) => FIGURE_TEXT,
        _ => kind.as_str(),
    }
}

fn is_in_a_figure(block: &StructuredBlockRecord, kind: BlockKind) -> bool {
    let is_a_label = block.no_title == Some(NoTitle::DrawingLabel)
        && matches!(
            kind,
            BlockKind::Paragraph
                | BlockKind::List
                | BlockKind::Code
                | BlockKind::Table
                | BlockKind::Math
        );
    is_a_label || image_ocr::is_figure_text(block)
}

fn line_output(line: &StructuredLineRecord, kind: BlockKind) -> StructuredLineOut {
    let mut output = StructuredLineOut {
        text: line.text.clone(),
        spans: line
            .spans
            .iter()
            .map(|span| StructuredSpanOut {
                text: span.text.clone(),
                size: span.size,
                bold: span.bold,
                italic: span.italic,
                bbox: bbox_out(span.bbox),
            })
            .collect(),
        math_kind: line.math_kind,
        math_tex: line.math_tex.clone(),
    };
    if let Some(rebuilt) = rebuild_structured_output_line_text(&output, kind) {
        output.text = rebuilt;
    }
    if matches!(
        kind,
        BlockKind::Math | BlockKind::Paragraph | BlockKind::List
    ) && line.text.contains('⁄')
        && line.math_kind.is_none()
        && line.has_exact_positioned_text()
        && let Some(tex) = oximd_markdown::inline_tex(line).filter(|s| s.contains("\\frac{"))
    {
        output.math_kind = Some(MathKind::Inline);
        output.math_tex = Some(tex);
    }
    output.spans = style_runs(std::mem::take(&mut output.spans).into_iter());
    output
}

fn bbox_out(bbox: Option<Bbox>) -> Option<Vec<f64>> {
    bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1])
}

fn retitled_heading_lines(
    block: &StructuredBlockRecord,
    title: &str,
    heading_line_count: usize,
    mut line_outputs: Vec<StructuredLineOut>,
) -> (String, Vec<StructuredLineOut>) {
    let size = block.line_sizes.first().copied().unwrap_or(TITLE_LINE_SIZE);
    let heading_lines = match heading_line_count {
        0 => line_outputs.len(),
        count => count.min(line_outputs.len()),
    };
    let tail = line_outputs.split_off(heading_lines);
    let export_text = std::iter::once(title)
        .chain(tail.iter().map(|line| line.text.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    let lines = std::iter::once(StructuredLineOut {
        text: title.to_string(),
        spans: vec![StructuredSpanOut {
            text: title.to_string(),
            size,
            bold: false,
            italic: false,
            bbox: bbox_out(block.bbox),
        }],
        math_kind: None,
        math_tex: None,
    })
    .chain(tail)
    .collect();
    (export_text, lines)
}

fn rebuild_structured_output_line_text(
    line: &StructuredLineOut,
    kind: BlockKind,
) -> Option<String> {
    if line
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
        .trim()
        == line.text.trim()
    {
        return None;
    }
    if matches!(kind, BlockKind::Code | BlockKind::Table | BlockKind::Math) || line.spans.len() < 2
    {
        return None;
    }
    let mut rebuilt = String::new();
    for span in &line.spans {
        let text = span.text.trim();
        if text.is_empty() {
            continue;
        }
        if !rebuilt.is_empty()
            && should_insert_space_between_structured_span_text(rebuilt.as_str(), text)
        {
            rebuilt.push(' ');
        }
        rebuilt.push_str(text);
    }
    let rebuilt = squeeze_spaces(rebuilt.as_str());
    let current = squeeze_spaces(line.text.as_str());
    if rebuilt.is_empty()
        || rebuilt == current
        || compact_non_whitespace(rebuilt.as_str()) != compact_non_whitespace(current.as_str())
    {
        return None;
    }
    Some(rebuilt)
}

fn region_for_semantics_kind(kind: BlockKind) -> &'static str {
    if kind == BlockKind::Furniture {
        "furniture"
    } else {
        "body"
    }
}

pub(super) fn build_document_outline_from_structured_pages(
    pages: &[StructuredPageOut],
) -> Vec<StructuredOutlineEntryOut> {
    let mut outline = Vec::new();

    for page in pages {
        for block in &page.blocks {
            if block.kind != BlockKind::Heading {
                continue;
            }
            let heading_level = block
                .heading_level
                .or(block.section_level)
                .unwrap_or(1)
                .max(1);
            let title = structured_heading_title_from_block(block);
            if title.is_empty() {
                continue;
            }
            outline.push(StructuredOutlineEntryOut {
                id: block.id.clone(),
                title,
                heading_level,
                page: block.page,
                block: block.block,
                bbox: block.bbox.clone(),
            });
        }
    }

    outline
}

fn structured_heading_title_from_block(block: &StructuredBlockOut) -> String {
    let preferred_lines = block.heading_line_count.max(1);
    let mut title = squeeze_spaces(
        &block
            .lines
            .iter()
            .take(preferred_lines)
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    );
    if title.is_empty() {
        title = block
            .section_title
            .as_deref()
            .map(squeeze_spaces)
            .unwrap_or_default();
    }
    if title.is_empty() {
        title = squeeze_spaces(block.text.as_str());
    }
    title
}

pub(super) fn compile_structured_document_records(
    request: StructuredCompileRequest<'_>,
) -> Result<StructuredDocumentOut, Error> {
    let StructuredCompileRequest {
        pages,
        page_body_sizes,
        header,
        footer,
        options,
        page_routing,
        plan,
        assembly,
        audit,
    } = request;
    let page_outputs = structured_page_outputs(pages, page_body_sizes, plan, assembly)?;
    let page_router = audit.page_router.clone();

    Ok(StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: page_outputs.len(),
            header: header.map(str::to_string),
            footer: footer.map(str::to_string),
            profile: options.profile,
            ocr_mode: options.ocr_mode,
            ocr_backend: options.ocr_backend,
            preview_only: options.preview_only,
            audit: Some(audit),
            table_of_contents: build_document_outline_from_structured_pages(&page_outputs),
            page_routing,
            page_router,
        },
        pages: page_outputs,
    })
}

fn structured_page_outputs(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    plan: &DocumentPlan,
    assembly: &PageAssembly<'_>,
) -> Result<Vec<StructuredPageOut>, Error> {
    let mut indents = Vec::new();
    let mut offset = 0;
    let mut page_outputs: Vec<StructuredPageOut> = Vec::new();
    for (page_index, page) in pages.iter().enumerate() {
        let body_size = body_size_at(page_body_sizes, page_index);
        let page_plan = plan.get(page_index);
        let mut blocks: Vec<StructuredBlockOut> = Vec::new();

        for (item_index, block) in page.iter().enumerate() {
            let Some(plan_item) = page_plan.and_then(|items| items.get(item_index)) else {
                continue;
            };

            let block_indents = if plan_item.kind == BlockKind::Code {
                let turn = &assembly.turns[page_index];
                if turn.taken != Some(item_index) {
                    indents = oximd_markdown::listing_indents(turn.lines(item_index, block));
                    offset = 0;
                }
                let start = offset;
                offset += block.lines.len();
                &indents[start..offset]
            } else {
                &[][..]
            };
            let block =
                build_structured_block_output_records(page_index, block, plan_item, block_indents)?;
            blocks.push(block);
        }

        page_outputs.push(StructuredPageOut {
            page: page_index + 1,
            images: assembly
                .images
                .get(page_index)
                .map(|images| structured_images(&blocks, images))
                .unwrap_or_default(),
            body_size,
            text: String::new(),
            blocks,
        });
    }
    join_structured_continuations(&mut page_outputs, assembly.page_breaks);
    for page in &mut page_outputs {
        page.text = page
            .blocks
            .iter()
            .filter_map(|block| (!block.text.trim().is_empty()).then_some(block.text.as_str()))
            .collect::<Vec<_>>()
            .join("\n\n");
    }
    Ok(page_outputs)
}

pub(super) fn finish_document_audit(
    audit: &mut DocumentAudit,
    plan: &DocumentPlan,
    outline_applied: bool,
    ocr_mode: OcrMode,
) {
    audit.furniture_blocks = plan
        .iter()
        .flatten()
        .filter(|block| block.kind == BlockKind::Furniture)
        .count();
    audit.outline_applied = outline_applied;
    if !ocr_mode.reads_pages() && page_router_force_unresolved(audit, false) {
        append_force_page_unresolved_reasons(audit);
    }
    super::audit::flag_empty_pdf(audit, ocr_mode);
    super::normalize_document_audit_confidence(audit);
    audit.readiness_score = compute_readiness_score(audit);
}

fn join_structured_continuations(pages: &mut [StructuredPageOut], page_breaks: bool) {
    let mut rendered: Vec<Vec<RenderedBlock>> = pages
        .iter()
        .map(|page| page.blocks.iter().map(reading_block).collect())
        .collect();
    join_with_sources(&mut rendered, page_breaks, |(to, at), (from, index)| {
        let source = oximd_core::ContinuationSource {
            page: pages[from].page,
            block_id: pages[from].blocks[index].id.clone(),
        };
        pages[to].blocks[at].continuation_sources.push(source);
    });
    for (page, rendered) in pages.iter_mut().zip(rendered) {
        for (block, rendered) in page.blocks.iter_mut().zip(rendered) {
            if matches!(
                block.kind,
                BlockKind::Paragraph | BlockKind::List | BlockKind::Caption | BlockKind::Footnote
            ) {
                block.text = rendered
                    .lines
                    .iter()
                    .filter(|line| !line.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
    }
}

fn reading_block(block: &StructuredBlockOut) -> RenderedBlock {
    let lines: Vec<String> = match block.kind {
        BlockKind::Furniture => Vec::new(),
        BlockKind::Paragraph => block
            .text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .flat_map(|line| [line.to_string(), String::new()])
            .collect(),
        BlockKind::Code => ["```", &block.text, "```", ""].map(str::to_string).into(),
        _ => vec![block.text.clone(), String::new()],
    };
    let reading_kind = match block.kind {
        BlockKind::Paragraph
            if block.text.contains('⁄')
                && block.text.contains('=')
                && block.lines.iter().any(|l| l.math_tex.is_some()) =>
        {
            BlockKind::Math
        }
        BlockKind::Paragraph
        | BlockKind::List
        | BlockKind::Caption
        | BlockKind::Footnote
        | BlockKind::Code => block.kind,
        _ => BlockKind::Table,
    };
    RenderedBlock {
        kind: reading_kind,
        figure_text: block.semantic_role.as_deref() == Some(FIGURE_TEXT),
        opens_a_caption: opens_a_figure_caption(&block.text),
        source: None,
        bbox: match block.bbox.as_deref() {
            Some(&[x0, y0, x1, y1]) => Some((x0, y0, x1, y1)),
            _ => None,
        },
        type_sizes: type_sizes(block.lines.iter().map(placed_spans)),
        lines,
    }
}

fn append_joined_line(out: &mut String, first: &mut bool, line: &str) {
    if !*first {
        out.push('\n');
    }
    *first = false;
    out.push_str(line);
}

pub(super) fn render_planned_markdown(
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
    join_paragraph_continuations(&mut rendered_pages, assembly.page_breaks);
    for (page_blocks, page_images) in rendered_pages.iter_mut().zip(assembly.images) {
        place_images(page_blocks, page_images);
    }

    join_rendered_pages(&rendered_pages, assembly.page_breaks)
}

fn numeric_figure_rows(block: &StructuredBlockRecord, kind: BlockKind) -> Option<Vec<String>> {
    if kind != BlockKind::Paragraph || !image_ocr::is_figure_text(block) || block.lines.len() < 3 {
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

fn render_page_blocks(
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
        let reconciled_lines = if heading_override.is_none() {
            reconcile_structured_lines_for_render(render_lines, plan_item.kind)
        } else {
            None
        };
        let render_lines = reconciled_lines.as_deref().unwrap_or(render_lines);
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

fn join_rendered_pages(rendered_pages: &[Vec<RenderedBlock>], page_breaks: bool) -> String {
    let total_pages = rendered_pages.len();
    let mut markdown = String::new();
    let mut markdown_first = true;
    let mut above: Option<&RenderedBlock> = None;
    for (page_index, page_blocks) in rendered_pages.iter().enumerate() {
        for block in page_blocks {
            if above.is_some_and(|above| block.is_an_item_under(above)) {
                markdown.truncate(markdown.trim_end_matches('\n').len());
            }
            for line in &block.lines {
                append_joined_line(&mut markdown, &mut markdown_first, line);
            }
            if block.has_text() {
                above = Some(block);
            }
        }
        if page_breaks && page_index + 1 < total_pages {
            append_joined_line(&mut markdown, &mut markdown_first, "---");
            append_joined_line(&mut markdown, &mut markdown_first, "");
            above = None;
        }
    }
    markdown
}

const MARGIN_LINE_MAX_CHARS: usize = 80;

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

pub(super) struct PageAssembly<'a> {
    page_breaks: bool,
    images: &'a [Vec<ExportedImage>],
    kinds: Vec<Vec<BlockKind>>,
    turns: Vec<ListingTurn>,
    code_font_known: bool,
}

impl<'a> PageAssembly<'a> {
    pub(super) fn new(
        pages: &[StructuredPageRecord],
        plan: &DocumentPlan,
        page_breaks: bool,
        images: &'a [Vec<ExportedImage>],
    ) -> Self {
        let kinds: Vec<Vec<BlockKind>> = plan
            .iter()
            .map(|items| items.iter().map(|item| item.kind).collect())
            .collect();
        let turns = if page_breaks {
            pages.iter().map(|_| ListingTurn::default()).collect()
        } else {
            listings_over_page_breaks(pages, &kinds)
        };
        Self {
            page_breaks,
            images,
            kinds,
            turns,
            code_font_known: document_sets_code_in_monospace(pages),
        }
    }
}

fn place_images(blocks: &mut Vec<RenderedBlock>, images: &[ExportedImage]) {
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

fn order_images(placed: &mut [(usize, &ExportedImage)]) {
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

fn structured_images(
    blocks: &[StructuredBlockOut],
    images: &[ExportedImage],
) -> Vec<oximd_core::StructuredImageOut> {
    let mut placed: Vec<_> = images
        .iter()
        .map(|image| {
            let (left, _, right, bottom) = image.bbox;
            let at = blocks
                .iter()
                .enumerate()
                .filter_map(|(index, block)| {
                    if block.kind != BlockKind::Caption
                        || !block
                            .text
                            .trim_start()
                            .get(..3)?
                            .eq_ignore_ascii_case("fig")
                    {
                        return None;
                    }
                    let &[x0, y0, x1, _] = block.bbox.as_deref()? else {
                        return None;
                    };
                    let gap = y0 - bottom;
                    (left < x1 && x0 < right && (-1.0..64.).contains(&gap)).then_some((index, gap))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(blocks.len(), |(index, _)| index);
            (at, image)
        })
        .collect();
    order_images(&mut placed);
    placed
        .into_iter()
        .map(|(at, image)| oximd_core::StructuredImageOut {
            path: image.path.clone(),
            bbox: image.bbox,
            caption_id: blocks.get(at).map(|block| block.id.clone()),
        })
        .collect()
}

struct RenderedBlock {
    kind: BlockKind,
    figure_text: bool,
    opens_a_caption: bool,
    source: Option<usize>,
    bbox: Option<Bbox>,
    type_sizes: Option<(f64, f64)>,
    lines: Vec<String>,
}

const NOTE_MAX_SIZE_RATIO: f64 = 0.85;
const RUN_OF_TEXT_MIN_LETTERS: usize = 25;
const SAME_SIZE_TOLERANCE: f64 = 0.05;
const COMMON_SIZE_MIN_SHARE: f64 = 0.3;

fn type_sizes<'a, L>(lines: impl IntoIterator<Item = L>) -> Option<(f64, f64)>
where
    L: Iterator<Item = (f64, &'a str)>,
{
    let mut runs: Vec<(f64, usize)> = Vec::new();
    for (size, text) in lines.into_iter().flatten() {
        let letters = text.chars().filter(|ch| ch.is_alphabetic()).count();
        match runs.last_mut() {
            Some((run, count)) if (*run - size).abs() <= SAME_SIZE_TOLERANCE => *count += letters,
            _ => runs.push((size, letters)),
        }
    }
    let of_runs = |min_letters: usize| {
        runs.iter()
            .filter(move |&&(_, letters)| letters >= min_letters)
            .map(|&(size, _)| size)
    };
    let largest = of_runs(2).reduce(f64::max)?;
    let smallest = of_runs(RUN_OF_TEXT_MIN_LETTERS).reduce(f64::min);
    Some((smallest.unwrap_or(largest), largest))
}

fn placed_spans(line: &StructuredLineOut) -> impl Iterator<Item = (f64, &str)> {
    let spans = line.spans.iter().filter(|span| span.bbox.is_some());
    spans.map(|span| (span.size, span.text.as_str()))
}

fn placed_record_spans(line: &StructuredLineRecord) -> impl Iterator<Item = (f64, &str)> {
    let spans = line.spans.iter().filter(|span| span.bbox.is_some());
    spans.map(|span| (span.size, span.text.as_str()))
}

fn has_a_common_size(pages: &[Vec<RenderedBlock>]) -> bool {
    let mut letters_by_size: HashMap<i64, usize> = HashMap::new();
    for block in pages.iter().flatten() {
        if let Some((_, size)) = block.type_sizes {
            let letters: usize = block.lines.iter().map(|line| line.chars().count()).sum();
            *letters_by_size
                .entry((size / (2.0 * SAME_SIZE_TOLERANCE)).round() as i64)
                .or_default() += letters;
        }
    }
    let all: usize = letters_by_size.values().sum();
    let commonest = letters_by_size.values().max().copied().unwrap_or_default();
    commonest as f64 >= all as f64 * COMMON_SIZE_MIN_SHARE
}

impl RenderedBlock {
    fn image(image: &ExportedImage) -> Self {
        Self {
            kind: BlockKind::Paragraph,
            figure_text: false,
            opens_a_caption: false,
            source: None,
            bbox: Some(image.bbox),
            type_sizes: None,
            lines: vec![
                format!("![]({})", crate::extraction::asset_destination(&image.path)),
                String::new(),
            ],
        }
    }

    fn follows_image(&self, (left, top, right, _): Bbox) -> bool {
        self.bbox
            .is_some_and(|(x0, y0, x1, y1)| (y0 + y1) / 2.0 > top && x0 < right && x1 > left)
    }

    fn sits_beside(&self, other: &Self) -> bool {
        matches!(
            (self.bbox, other.bbox),
            (Some((x0, _, x1, _)), Some((left, _, right, _))) if x1 <= left || x0 >= right
        )
    }

    fn is_a_listing_between(&self, above: &Self, below: &Self) -> bool {
        let (Some((_, _, _, end)), Some((_, top, _, bottom)), Some((_, start, _, _))) =
            (above.bbox, self.bbox, below.bbox)
        else {
            return false;
        };
        let middle = (top + bottom) / 2.0;
        self.kind == BlockKind::Code
            && self.has_text()
            && (end..=start).contains(&middle)
            && !self.sits_beside(above)
            && !self.sits_beside(below)
    }

    fn is_a_note_to(&self, text: &Self) -> bool {
        let (Some((_, note)), Some((body, _))) = (self.type_sizes, text.type_sizes) else {
            return false;
        };
        let mut words = self.lines.iter().flat_map(|line| line.split_whitespace());
        note < body
            && words.nth(1).is_some()
            && (note < body * NOTE_MAX_SIZE_RATIO || self.is_rights_notice())
    }

    fn is_in_other_type_than(&self, text: &Self) -> bool {
        let is_below = |(_, largest): (f64, f64), (smallest, _): (f64, f64)| {
            largest < smallest * (1.0 - SAME_SIZE_TOLERANCE)
        };
        matches!(
            (self.type_sizes, text.type_sizes),
            (Some(own), Some(other)) if is_below(own, other) || is_below(other, own)
        )
    }

    fn is_an_item_smaller_than(&self, text: &Self) -> bool {
        let (Some((_, item)), Some((body, _))) = (self.type_sizes, text.type_sizes) else {
            return false;
        };
        self.kind == BlockKind::List && item < body * (1.0 - SAME_SIZE_TOLERANCE)
    }

    fn is_an_item_under(&self, above: &Self) -> bool {
        let is_item = |line: &str| !split_item_marker(line).0.is_empty();
        self.kind == BlockKind::List
            && above.kind == BlockKind::List
            && self.written_lines().next().is_some_and(is_item)
            && above.written_lines().next_back().is_some_and(is_item)
    }

    fn written_lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.lines
            .iter()
            .flat_map(|line| line.split('\n'))
            .filter(|line| !line.is_empty())
    }

    fn is_rights_notice(&self) -> bool {
        self.lines.first().is_some_and(|line| {
            let start = line.trim_start_matches([' ', '*', '_']);
            start.starts_with('©')
                || start
                    .split_once('©')
                    .is_some_and(|(label, _)| label.trim_end().eq_ignore_ascii_case("copyright"))
        })
    }

    fn holds_prose(&self) -> bool {
        !matches!(self.kind, BlockKind::Table | BlockKind::Math)
            && !self.figure_text
            && !self
                .lines
                .first()
                .is_some_and(|line| oximd_markdown::is_email_line(line))
    }

    fn has_text(&self) -> bool {
        self.lines
            .iter()
            .any(|line| !line.trim().is_empty() && !line.starts_with("```"))
    }

    fn is_single_short_line(&self) -> bool {
        let mut text = self.lines.iter().filter(|line| !line.is_empty());
        matches!(
            (text.next(), text.next()),
            (Some(line), None) if line.chars().count() <= MARGIN_LINE_MAX_CHARS
        )
    }

    fn opening_line(&self) -> Option<usize> {
        if !self.holds_prose() {
            return None;
        }
        self.lines
            .iter()
            .position(|line| !line.is_empty())
            .filter(|&index| !self.lines[index].starts_with("```"))
    }

    fn join_own_lines(&mut self, vocabulary: &Vocabulary) {
        if !self.holds_prose() || self.lines.iter().any(|line| line.starts_with("```")) {
            return;
        }
        let mut joined: Vec<String> = Vec::with_capacity(self.lines.len());
        for line in self.lines.drain(..) {
            let after_blank = joined.last().is_some_and(String::is_empty);
            let previous = joined.iter_mut().rev().find(|line| !line.is_empty());
            if let (true, false, Some(previous)) = (after_blank, line.is_empty(), previous)
                && append_continuation(previous, &line, vocabulary)
            {
                while joined.last().is_some_and(String::is_empty) {
                    joined.pop();
                }
                continue;
            }
            joined.push(line);
        }
        self.lines = joined;
    }

    fn take_continuation(&mut self, tail: &str, vocabulary: &Vocabulary) -> bool {
        self.holds_prose()
            && self
                .lines
                .iter_mut()
                .rev()
                .find(|line| !line.is_empty())
                .is_some_and(|line| append_continuation(line, tail, vocabulary))
    }
}

fn append_continuation(line: &mut String, tail: &str, vocabulary: &Vocabulary) -> bool {
    let (earlier, last) = line.rsplit_once('\n').unwrap_or(("", line.as_str()));
    let (marker, body) = split_item_marker(last);
    if is_short_item(marker, body) {
        return false;
    }
    let Some(joined) = oximd_markdown::join_paragraph_continuation(body, tail, vocabulary) else {
        return false;
    };
    *line = if earlier.is_empty() {
        format!("{marker}{joined}")
    } else {
        format!("{earlier}\n{marker}{joined}")
    };
    true
}

fn split_item_marker(line: &str) -> (&str, &str) {
    let indent = line.len() - line.trim_start().len();
    match oximd_core::split_list_marker(&line[indent..]) {
        Some((marker, _)) => line.split_at(indent + marker.len()),
        None => ("", line),
    }
}

fn is_short_item(marker: &str, body: &str) -> bool {
    let numbered = marker
        .trim_start()
        .starts_with(|ch: char| ch.is_ascii_digit());
    !marker.is_empty() && !numbered && body.chars().count() < OPEN_ITEM_MIN_CHARS
}

const OPEN_ITEM_MIN_CHARS: usize = 35;

fn join_paragraph_continuations(pages: &mut [Vec<RenderedBlock>], page_breaks: bool) {
    join_with_sources(pages, page_breaks, |_, _| {});
}

fn join_with_sources(
    pages: &mut [Vec<RenderedBlock>],
    page_breaks: bool,
    mut on_join: impl FnMut((usize, usize), (usize, usize)),
) {
    let placed: Vec<Vec<(Bbox, usize)>> = pages
        .iter()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|block| block.kind == BlockKind::Paragraph)
                .filter_map(|block| {
                    let chars = block.lines.iter().map(|line| line.chars().count()).sum();
                    Some((block.bbox?, chars))
                })
                .collect()
        })
        .collect();
    let frames = TextFrame::of_spread(&placed);
    let vocabulary = Vocabulary::of_lines(
        pages
            .iter()
            .flatten()
            .filter(|block| block.kind == BlockKind::Paragraph)
            .flat_map(|block| &block.lines)
            .map(String::as_str),
    );
    pages
        .iter_mut()
        .flatten()
        .for_each(|block| block.join_own_lines(&vocabulary));
    if !has_a_common_size(pages) {
        for block in pages.iter_mut().flatten() {
            block.type_sizes = None;
        }
    }
    let positions: Vec<(usize, usize)> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, blocks)| {
            blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| block.has_text())
                .map(move |(index, _)| (page, index))
        })
        .collect();
    let mut waiting: Vec<(usize, usize)> = Vec::new();
    for (slot, &(page, index)) in positions.iter().enumerate() {
        if page_breaks && waiting.last().is_some_and(|&(from, _)| from != page) {
            waiting.clear();
        }
        let at_page_edge = [slot.wrapping_sub(1), slot + 1]
            .into_iter()
            .any(|neighbour| {
                positions
                    .get(neighbour)
                    .is_none_or(|&(other, _)| other != page)
            });
        let block = &pages[page][index];
        if block.kind == BlockKind::Table
            && slot > 0
            && positions[slot - 1].0 + 1 == page
            && waiting.last().is_some_and(|&(from, at)| {
                from + 1 == page
                    && pages[from][at]
                        .lines
                        .iter()
                        .rev()
                        .find(|l| !l.is_empty())
                        .is_some_and(|l| l.ends_with('-'))
            })
            && positions.get(slot + 1).is_some_and(|&(p, i)| {
                p == page
                    && pages[p][i].kind == BlockKind::Caption
                    && pages[p][i].lines.first().is_some_and(|s| {
                        oximd_core::has_table_caption_label(s.trim_start_matches('*'))
                    })
            })
        {
            continue;
        }
        let label_beside_text = block.is_single_short_line()
            && waiting.last().is_some_and(|&(from, at)| {
                let earlier = &pages[from][at];
                from == page
                    && block.sits_beside(earlier)
                    && matches!((block.bbox, earlier.bbox),
                        (Some((_, _, _, bottom)), Some((_, top, _, _))) if bottom >= top)
            })
            && positions
                .get(slot + 1)
                .is_none_or(|&(next, at)| page != next || block.sits_beside(&pages[page][at]));
        let in_the_margin = matches!(
            (&frames[page % 2], block.bbox),
            (Some(frame), Some(bbox)) if frame.leaves_out(bbox)
        );
        if matches!(block.kind, BlockKind::Caption | BlockKind::Footnote)
            || block.figure_text
            || label_beside_text
            || in_the_margin
        {
            continue;
        }
        let follows_a_caption = slot.checked_sub(1).is_some_and(|above| {
            let (above_page, at) = positions[above];
            above_page == page && pages[page][at].kind == BlockKind::Caption
        });
        let is_of_a_caption = |block: &RenderedBlock, earlier: &RenderedBlock| {
            block.opens_a_caption || follows_a_caption && block.is_in_other_type_than(earlier)
        };
        let margin_line = at_page_edge && block.is_single_short_line();
        let still_waiting: Vec<(usize, usize)> = waiting
            .iter()
            .copied()
            .filter(|&(from, at)| {
                let earlier = &pages[from][at];
                let cut_note = page > from && earlier.is_a_note_to(block);
                page <= from + 1
                    && (margin_line
                        || cut_note
                        || is_of_a_caption(block, earlier)
                        || block.is_a_note_to(earlier))
            })
            .collect();
        if let Some(opening) = block.opening_line() {
            let tail = block.lines[opening].clone();
            let joined = waiting
                .iter()
                .rev()
                .copied()
                .find(|&(target_page, target_index)| {
                    let (block, earlier) = (&pages[page][index], &pages[target_page][target_index]);
                    let leads_to_a_listing = target_page == page
                        && pages[page][target_index..index]
                            .iter()
                            .any(|listing| listing.is_a_listing_between(earlier, block));
                    !leads_to_a_listing
                        && !is_of_a_caption(block, earlier)
                        && !block.is_a_note_to(earlier)
                        && !earlier.is_a_note_to(block)
                        && !earlier.is_an_item_smaller_than(block)
                        && pages[target_page][target_index].take_continuation(&tail, &vocabulary)
                });
            if let Some(target) = joined {
                on_join(target, (page, index));
                let block = &mut pages[page][index];
                block.lines.drain(..=opening);
                if block.lines.iter().all(String::is_empty) {
                    block.lines.clear();
                    continue;
                }
            }
        }
        waiting = still_waiting;
        waiting.push((page, index));
    }
}

fn reconcile_structured_lines_for_render(
    lines: &[StructuredLineRecord],
    kind: BlockKind,
) -> Option<Vec<StructuredLineRecord>> {
    let mut reconciled: Option<Vec<StructuredLineRecord>> = None;
    for (index, line) in lines.iter().enumerate() {
        let Some(text) = rebuild_structured_line_text_from_spans(line, kind) else {
            continue;
        };
        let output = reconciled.get_or_insert_with(|| lines.to_vec());
        output[index].text = text;
    }
    reconciled
}

fn style_runs(spans: impl Iterator<Item = StructuredSpanOut>) -> Vec<StructuredSpanOut> {
    let mut runs: Vec<StructuredSpanOut> = Vec::new();
    for span in spans {
        match runs.last_mut() {
            Some(run)
                if run.size == span.size && run.bold == span.bold && run.italic == span.italic =>
            {
                run.text.push_str(&span.text);
                run.bbox = match (run.bbox.take(), span.bbox) {
                    (Some(a), Some(b)) => Some(vec![
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ]),
                    (a, b) => a.or(b),
                };
            }
            _ => runs.push(span),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: BlockKind, lines: &[&str]) -> RenderedBlock {
        RenderedBlock {
            kind,
            figure_text: false,
            opens_a_caption: false,
            source: None,
            bbox: None,
            type_sizes: None,
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        }
    }

    fn placed(kind: BlockKind, text: &str, bbox: Bbox) -> RenderedBlock {
        RenderedBlock {
            bbox: Some(bbox),
            ..block(kind, &[text, ""])
        }
    }

    fn image(path: &str, bbox: Bbox) -> ExportedImage {
        ExportedImage {
            bbox,
            path: path.to_owned(),
        }
    }

    #[test]
    fn the_items_of_a_list_stand_under_each_other() {
        let first = vec![
            block(BlockKind::Paragraph, &["It needs:", ""]),
            block(BlockKind::List, &["- a compiler", ""]),
            block(BlockKind::Paragraph, &[""]),
            block(BlockKind::List, &["- a linker", ""]),
        ];
        let second = vec![
            block(BlockKind::List, &["- a debugger", ""]),
            block(BlockKind::Paragraph, &["Then run it.", ""]),
        ];
        assert_eq!(
            join_rendered_pages(&[first, second], false).trim_end(),
            "It needs:\n\n- a compiler\n- a linker\n- a debugger\n\nThen run it."
        );
    }

    #[test]
    fn a_blank_line_parts_an_item_from_text_that_is_none() {
        let page = vec![
            block(
                BlockKind::List,
                &["1. Unpack it.\n\nThis takes a while.", ""],
            ),
            block(BlockKind::List, &["2. Build it.", ""]),
        ];
        assert_eq!(
            join_rendered_pages(&[page], false).trim_end(),
            "1. Unpack it.\n\nThis takes a while.\n\n2. Build it."
        );
    }

    #[test]
    fn exported_image_links_encode_file_names_not_url_syntax() {
        let mut page = Vec::new();
        let path = "Livro #2 (50%)_assets/img_001_01.png";
        place_images(&mut page, &[image(path, (10., 10., 20., 20.))]);
        assert_eq!(
            markdown(&[page]),
            ["![](Livro%20%232%20%2850%25%29_assets/img_001_01.png)"]
        );
    }

    #[test]
    fn image_rows_read_left_to_right_despite_vertical_jitter() {
        let mut page = Vec::new();
        place_images(
            &mut page,
            &[
                image("D", (80., 79., 130., 130.)),
                image("B", (80., 19.996, 130., 71.)),
                image("C", (20., 80., 70., 130.)),
                image("A", (20., 20., 70., 70.)),
            ],
        );
        assert_eq!(markdown(&[page]), ["![](A)", "![](B)", "![](C)", "![](D)"]);
    }

    #[test]
    fn an_image_goes_before_the_first_block_below_it_in_its_column() {
        let mut page = vec![
            placed(
                BlockKind::Paragraph,
                "Left above.",
                (50.0, 100.0, 290.0, 140.0),
            ),
            placed(BlockKind::Caption, "Figure 1.", (50.0, 400.0, 290.0, 420.0)),
            placed(
                BlockKind::Paragraph,
                "Right column.",
                (310.0, 100.0, 550.0, 600.0),
            ),
        ];
        let figure = image("doc_assets/img_001_01.png", (60.0, 160.0, 280.0, 390.0));
        let wide = image("doc_assets/img_001_02.png", (50.0, 650.0, 550.0, 750.0));
        place_images(&mut page, &[wide, figure]);
        assert_eq!(
            markdown(&[page]),
            [
                "Left above.",
                "![](doc_assets/img_001_01.png)",
                "Figure 1.",
                "Right column.",
                "![](doc_assets/img_001_02.png)",
            ]
        );
    }

    fn markdown(pages: &[Vec<RenderedBlock>]) -> Vec<String> {
        pages
            .iter()
            .flatten()
            .flat_map(|block| block.lines.clone())
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn paragraph_plan() -> PlannedBlock {
        PlannedBlock {
            kind: BlockKind::Paragraph,
            heading_level: None,
            heading_line_count: 0,
            heading_text: None,
            heading_source: None,
            section_path: Vec::new(),
            section_title: None,
            section_level: None,
        }
    }

    #[test]
    fn rows_of_numbers_in_an_image_do_not_become_one_sentence() {
        let lines = ["2 × 5=10", "2 × 6=12", "2 × 7=14"];
        let mut page = vec![StructuredBlockRecord {
            text: lines.join("\n"),
            lines: lines
                .iter()
                .map(|s| StructuredLineRecord {
                    text: s.to_string(),
                    ..Default::default()
                })
                .collect(),
            role: Some(BlockRole::FigureText),
            ..Default::default()
        }];
        let plan = vec![paragraph_plan()];
        let rendered = |page: &StructuredPageRecord| {
            markdown(&[render_page_blocks(
                page,
                Some(&plan),
                &ListingTurn::default(),
                false,
            )])
        };
        assert_eq!(
            rendered(&page),
            ["```text", lines[0], lines[1], lines[2], "```"]
        );
        page[0].role = None;
        assert!(!rendered(&page).iter().any(|line| line.starts_with("```")));
    }

    #[test]
    fn figure_labels_keep_their_role_in_search_and_export() {
        let label = StructuredBlockRecord {
            role: Some(BlockRole::FigureText),
            text: "Temperature: 10, 20, 30".into(),
            ..Default::default()
        };
        let plan = paragraph_plan();
        let out = build_structured_block_output_records(0, &label, &plan, &[]).unwrap();
        assert_eq!(out.semantic_role.as_deref(), Some("figure_text"));
        assert!(reading_block(&out).figure_text);
    }

    #[test]
    fn text_read_from_a_picture_neither_takes_nor_gives_a_continuation() {
        let mut pages = vec![vec![
            block(BlockKind::Paragraph, &["The model has", ""]),
            RenderedBlock {
                figure_text: true,
                ..block(BlockKind::Paragraph, &["Output layers", ""])
            },
            block(BlockKind::Paragraph, &["stacked blocks of attention.", ""]),
        ]];

        join_paragraph_continuations(&mut pages, false);

        assert_eq!(
            markdown(&pages),
            vec![
                "The model has stacked blocks of attention.",
                "Output layers"
            ]
        );
    }

    fn out_block(page: usize, kind: BlockKind, text: &str) -> StructuredBlockOut {
        StructuredBlockOut {
            id: format!("p{page}-{text}"),
            continuation_sources: Vec::new(),
            page,
            block: 1,
            kind,
            text: text.to_string(),
            lines: Vec::new(),
            heading_level: None,
            heading_line_count: 0,
            bbox: None,
            table: None,
            section_path: None,
            section_title: None,
            section_level: None,
            semantic_role: None,
            heading_source: None,
            region: None,
        }
    }

    fn out_page(page: usize, blocks: Vec<StructuredBlockOut>) -> StructuredPageOut {
        StructuredPageOut {
            images: Vec::new(),
            page,
            body_size: 10.0,
            text: String::new(),
            blocks,
        }
    }

    #[test]
    fn a_sentence_goes_on_past_the_labels_of_a_drawing() {
        let whole = "The sender puts a segment into the network and waits for an answer.";
        let (start, end) = whole.split_at(whole.find("and").unwrap());
        let page: StructuredPageRecord = [
            (start.trim_end(), None),
            ("RTT", Some(NoTitle::DrawingLabel)),
            (end, None),
        ]
        .into_iter()
        .map(|(text, no_title)| StructuredBlockRecord {
            no_title,
            ..StructuredBlockRecord::of_plain_lines(vec![text.to_owned()], 10.0)
        })
        .collect();
        let plan = vec![paragraph_plan(), paragraph_plan(), paragraph_plan()];
        let blocks = page
            .iter()
            .zip(&plan)
            .map(|(block, plan)| {
                build_structured_block_output_records(0, block, plan, &[]).unwrap()
            })
            .collect();

        let mut rendered = [render_page_blocks(
            &page,
            Some(&plan),
            &ListingTurn::default(),
            false,
        )];
        join_paragraph_continuations(&mut rendered, false);
        let mut json = [out_page(1, blocks)];
        join_structured_continuations(&mut json, false);

        assert_eq!(markdown(&rendered), [whole, "RTT"]);
        assert_eq!(json[0].blocks[0].text, whole);
    }

    #[test]
    fn the_json_reads_a_paragraph_across_the_page_as_the_markdown_does() {
        let mut pages = vec![
            out_page(
                1,
                vec![out_block(
                    1,
                    BlockKind::Paragraph,
                    "The cache keeps the\nmost",
                )],
            ),
            out_page(
                2,
                vec![
                    out_block(2, BlockKind::Furniture, "Chapter 2 Caching 41"),
                    out_block(2, BlockKind::Paragraph, "recent entries in memory."),
                    out_block(2, BlockKind::Heading, "Eviction"),
                ],
            ),
        ];

        join_structured_continuations(&mut pages, false);

        assert_eq!(
            pages[0].blocks[0].text,
            "The cache keeps the most recent entries in memory."
        );
        assert_eq!(pages[1].blocks[1].text, "");
        let sources = &pages[0].blocks[0].continuation_sources;
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].page, 2);
        assert_eq!(sources[0].block_id, pages[1].blocks[1].id);
        assert_eq!(pages[1].blocks[2].text, "Eviction");
        assert_eq!(pages[1].blocks[0].text, "Chapter 2 Caching 41");
    }

    #[test]
    fn the_json_keeps_a_listing_between_the_halves_of_its_sentence() {
        let at = |kind, text: &str, size: f64, top: f64| {
            let bbox = Some(vec![50.0, top, 290.0, top + 20.0]);
            let span = StructuredSpanOut {
                text: text.to_string(),
                size,
                bold: false,
                italic: false,
                bbox: bbox.clone(),
            };
            StructuredBlockOut {
                bbox,
                lines: vec![StructuredLineOut {
                    text: text.to_string(),
                    spans: vec![span],
                    math_kind: None,
                    math_tex: None,
                }],
                ..out_block(1, kind, text)
            }
        };
        let texts = [
            "The shortest form of the call is",
            "cache.read(key, None)",
            "which returns nothing for a missing key.",
        ];
        let blocks = vec![
            at(BlockKind::Paragraph, texts[0], 11.0, 600.0),
            at(BlockKind::Code, texts[1], 9.0, 630.0),
            at(BlockKind::Paragraph, texts[2], 11.0, 660.0),
        ];
        let mut pages = vec![out_page(1, blocks)];
        join_structured_continuations(&mut pages, false);
        let read: Vec<&str> = pages[0].blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(read, texts);
    }

    #[test]
    fn a_captioned_float_at_the_page_turn_can_interrupt_a_word() {
        let mut pages = vec![
            vec![block(
                BlockKind::Paragraph,
                &["Readers interact and writers also in-", ""],
            )],
            vec![
                block(BlockKind::Table, &["| A | B |", ""]),
                block(BlockKind::Caption, &["Table 2: Events", ""]),
                block(BlockKind::Paragraph, &["teract with the host.", ""]),
            ],
        ];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            [
                "Readers interact and writers also interact with the host.",
                "| A | B |",
                "Table 2: Events"
            ]
        );
    }

    #[test]
    fn a_paragraph_continues_past_a_figure_on_the_next_page() {
        let mut pages = vec![
            vec![
                block(BlockKind::Paragraph, &["The cache keeps the", ""]),
                block(BlockKind::Caption, &["*Figure 1. Cache layout.*", ""]),
            ],
            vec![block(
                BlockKind::Paragraph,
                &["most recent entries in memory.", ""],
            )],
        ];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            [
                "The cache keeps the most recent entries in memory.",
                "*Figure 1. Cache layout.*"
            ]
        );
    }

    #[test]
    fn a_paragraph_continues_past_the_footnotes_of_its_page() {
        let mut pages = vec![
            vec![
                block(BlockKind::Paragraph, &["The cache keeps the", ""]),
                block(
                    BlockKind::Footnote,
                    &[
                        "> 1 Entries expire after an hour",
                        "> unless a writer renews them",
                        "",
                    ],
                ),
            ],
            vec![block(
                BlockKind::Paragraph,
                &["most recent entries in memory.", ""],
            )],
        ];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            [
                "The cache keeps the most recent entries in memory.",
                "> 1 Entries expire after an hour",
                "> unless a writer renews them"
            ]
        );
    }

    fn sized(text: &str, size: f64) -> RenderedBlock {
        RenderedBlock {
            type_sizes: Some((size, size)),
            ..block(BlockKind::Paragraph, &[text, ""])
        }
    }

    #[test]
    fn a_rights_notice_does_not_cut_a_parenthetical_reference_across_columns() {
        let mut left = sized("This result is reproduced in later work (Doe et al.", 10.);
        left.bbox = Some((50., 600., 290., 660.));
        let mut notice = sized("Copyright © 2001. All rights reserved.", 9.);
        notice.bbox = Some((50., 675., 290., 696.));
        let mut right = sized("2000; Lee 2001). The next sentence follows.", 10.);
        right.bbox = Some((320., 100., 550., 150.));
        let mut pages = vec![vec![left, notice, right]];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            [
                "This result is reproduced in later work (Doe et al. 2000; Lee 2001). The next sentence follows.",
                "Copyright © 2001. All rights reserved."
            ]
        );

        let mut separate = vec![vec![
            sized("This result was confirmed by Doe et al.", 10.),
            sized("Copyright © 2001. All rights reserved.", 9.),
            sized("2000; Lee 2001). The next sentence follows.", 10.),
        ]];
        join_paragraph_continuations(&mut separate, false);
        assert_eq!(markdown(&separate).len(), 3);
    }

    #[test]
    fn a_paragraph_continues_past_notes_set_in_smaller_type() {
        let mut pages = vec![
            vec![
                sized("The cache keeps the", 11.0),
                sized("3 An entry is a row and its", 9.0),
            ],
            vec![
                sized("most recent entries in memory until", 11.0),
                sized("more rows need their place, and then", 11.0),
                sized("key, kept side by side.", 9.0),
            ],
            vec![sized("it drops the oldest.", 11.0)],
        ];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            [
                "The cache keeps the most recent entries in memory until more rows need their \
                 place, and then it drops the oldest.",
                "3 An entry is a row and its key, kept side by side.",
            ]
        );
    }

    #[test]
    fn a_sentence_goes_on_past_all_of_a_caption() {
        let caption = RenderedBlock {
            kind: BlockKind::Caption,
            ..sized("*Figure 3 The time between the*", 10.0)
        };
        let whole_caption = RenderedBlock {
            opens_a_caption: true,
            ..sized("**Figure 4** The time of an answer.", 10.0)
        };
        let mut pages = vec![vec![
            sized("When the sender puts a segment into the network,", 11.0),
            whole_caption,
            caption,
            sized("first segment and its answer.", 10.0),
            sized("it waits for an answer.", 11.0),
        ]];

        join_paragraph_continuations(&mut pages, false);

        assert_eq!(
            markdown(&pages),
            [
                "When the sender puts a segment into the network, it waits for an answer.",
                "**Figure 4** The time of an answer.",
                "*Figure 3 The time between the*",
                "first segment and its answer.",
            ]
        );
    }

    #[test]
    fn text_does_not_go_on_from_an_item_set_smaller_than_it() {
        let item = |size| RenderedBlock {
            kind: BlockKind::List,
            ..sized("1. Outline of the talk", size)
        };
        for (size, blocks) in [(9.0, 2), (10.0, 1)] {
            let mut pages = vec![vec![item(size), sized("and of the questions to it", 10.0)]];
            join_paragraph_continuations(&mut pages, false);
            assert_eq!(markdown(&pages).len(), blocks, "{size}");
        }
    }

    #[test]
    fn a_sentence_stops_for_the_listing_set_between_its_halves() {
        let at = |kind, text, size: f64, left: f64, top: f64| RenderedBlock {
            type_sizes: Some((size, size)),
            ..placed(kind, text, (left, top, left + 240.0, top + 20.0))
        };
        let blocks_with_the_second_half_at = |left: f64, top: f64| {
            let first = "The shortest form of the call is";
            let second = "which returns nothing for a missing key.";
            let mut pages = vec![vec![
                at(BlockKind::Paragraph, first, 11.0, 50.0, 600.0),
                at(BlockKind::Code, "cache.read(key, None)", 9.0, 50.0, 630.0),
                at(BlockKind::Paragraph, second, 11.0, left, top),
            ]];
            join_paragraph_continuations(&mut pages, false);
            markdown(&pages).len()
        };
        let (below_the_listing, atop_the_next_column) = ((50.0, 660.0), (320.0, 60.0));
        assert_eq!(
            blocks_with_the_second_half_at(below_the_listing.0, below_the_listing.1),
            3
        );
        assert_eq!(
            blocks_with_the_second_half_at(atop_the_next_column.0, atop_the_next_column.1),
            2
        );
    }

    #[test]
    fn text_below_a_large_title_is_no_note_of_it() {
        let mut title = sized("### Keeping entries", 18.0);
        title.kind = BlockKind::Heading;
        let mut pages = vec![
            vec![title, sized("The cache keeps the", 11.0), sized("27", 18.0)],
            vec![sized("most recent entries in memory.", 11.0)],
        ];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages)[1],
            "The cache keeps the most recent entries in memory."
        );
    }

    #[test]
    fn a_small_word_alone_belongs_to_the_text_before_it() {
        let mut pages = vec![vec![
            sized("which would look like the smaller number", 11.0),
            sized("ten", 7.0),
        ]];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            ["which would look like the smaller number ten"]
        );
    }

    #[test]
    fn the_sizes_of_a_scan_tell_no_note_from_the_text() {
        let mut pages = vec![vec![
            sized("The cache keeps the most recent", 11.3),
            sized("entries in memory, and a reader", 8.7),
            sized("that asks for one of them finds", 12.1),
            sized("it there without a second call.", 9.4),
        ]];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(markdown(&pages).len(), 1);
    }

    #[test]
    fn the_sizes_of_a_block_leave_out_code_and_marks() {
        let line: &[(f64, &str)] = &[
            (18.0, "Interface"),
            (11.0, "The text of the block opens "),
            (11.0, "with a word of"),
            (9.5, "code"),
            (6.0, "3"),
            (24.0, "+"),
        ];
        assert_eq!(type_sizes([line.iter().copied()]), Some((11.0, 18.0)));
        assert_eq!(type_sizes([line[3..].iter().copied()]), Some((9.5, 9.5)));
        assert_eq!(type_sizes([line[4..].iter().copied()]), None);
    }

    #[test]
    fn a_line_set_again_without_its_place_tells_no_size() {
        let sizes = |bbox: Option<Vec<f64>>| {
            let text = "Interface Modern machines issue several calls";
            let line = StructuredLineOut {
                text: text.to_string(),
                spans: vec![StructuredSpanOut {
                    text: text.to_string(),
                    size: 18.0,
                    bold: false,
                    italic: false,
                    bbox,
                }],
                math_kind: None,
                math_tex: None,
            };
            let block = StructuredBlockOut {
                lines: vec![line],
                ..out_block(1, BlockKind::Paragraph, text)
            };
            reading_block(&block).type_sizes
        };
        assert_eq!(sizes(None), None);
        assert_eq!(
            sizes(Some(vec![72.0, 700.0, 400.0, 718.0])),
            Some((18.0, 18.0))
        );
    }

    #[test]
    fn a_note_of_several_lines_in_the_margin_does_not_split_the_paragraph() {
        let note = "**Cross-Reference** For details on testing,\nsee Chapter 22.";
        let mut pages = vec![vec![
            placed(
                BlockKind::Paragraph,
                "A routine that hides a decision keeps the rest of the program from knowing it, and a change to that decision stays in one place. The ideal project goes through careful testing and",
                (138.0, 400.0, 536.0, 440.0),
            ),
            placed(BlockKind::Paragraph, note, (36.0, 430.0, 120.0, 460.0)),
            placed(
                BlockKind::Paragraph,
                "review before anyone writes code.",
                (138.0, 446.0, 536.0, 470.0),
            ),
        ]];

        join_paragraph_continuations(&mut pages, false);

        let text = markdown(&pages);
        assert!(text[0].ends_with("careful testing and review before anyone writes code."));
        assert_eq!(text[1..].join("\n"), note);
    }

    #[test]
    fn a_label_set_beside_the_column_does_not_split_the_paragraph_it_flags() {
        let mut pages = vec![vec![
            placed(
                BlockKind::Paragraph,
                "The ideal project goes through careful testing and",
                (178.0, 400.0, 536.0, 440.0),
            ),
            placed(
                BlockKind::Paragraph,
                "**KEY POINT**",
                (133.0, 444.0, 163.0, 450.0),
            ),
            placed(
                BlockKind::Paragraph,
                "review before anyone writes code.",
                (178.0, 446.0, 536.0, 470.0),
            ),
            placed(
                BlockKind::Paragraph,
                "A new paragraph starts here.",
                (178.0, 480.0, 536.0, 500.0),
            ),
        ]];

        join_paragraph_continuations(&mut pages, false);

        assert_eq!(
            markdown(&pages),
            [
                "The ideal project goes through careful testing and review before anyone writes code.",
                "**KEY POINT**",
                "A new paragraph starts here."
            ]
        );
    }

    #[test]
    fn a_short_line_atop_the_next_column_still_carries_the_sentence() {
        let mut pages = vec![vec![
            placed(
                BlockKind::Paragraph,
                "The values are kept in the",
                (50.0, 600.0, 290.0, 700.0),
            ),
            placed(
                BlockKind::Paragraph,
                "cache and",
                (310.0, 100.0, 360.0, 112.0),
            ),
            placed(
                BlockKind::Paragraph,
                "reused on the next request.",
                (310.0, 114.0, 550.0, 160.0),
            ),
            placed(
                BlockKind::Paragraph,
                "A new paragraph starts here.",
                (310.0, 170.0, 550.0, 200.0),
            ),
        ]];

        join_paragraph_continuations(&mut pages, false);

        assert_eq!(
            markdown(&pages),
            [
                "The values are kept in the cache and reused on the next request.",
                "A new paragraph starts here."
            ]
        );
    }

    #[test]
    fn the_json_reads_a_paragraph_past_a_label_beside_it() {
        let at = |text: &str, bbox: [f64; 4]| StructuredBlockOut {
            bbox: Some(bbox.to_vec()),
            ..out_block(1, BlockKind::Paragraph, text)
        };
        let mut pages = vec![out_page(
            1,
            vec![
                at(
                    "The ideal project goes through careful testing and",
                    [178.0, 400.0, 536.0, 440.0],
                ),
                at("KEY POINT", [133.0, 444.0, 163.0, 450.0]),
                at(
                    "review before anyone writes code.",
                    [178.0, 446.0, 536.0, 470.0],
                ),
            ],
        )];

        join_structured_continuations(&mut pages, false);

        assert_eq!(
            pages[0].blocks[0].text,
            "The ideal project goes through careful testing and review before anyone writes code."
        );
        assert_eq!(pages[0].blocks[1].text, "KEY POINT");
        assert_eq!(pages[0].blocks[2].text, "");
    }

    #[test]
    fn a_structured_list_takes_its_continuation_but_not_the_next_item() {
        let item = "3) For the next step, the reader sends the\nremaining data to the remote";
        let tail = "server for validation.";
        let mut pages = vec![
            out_page(
                1,
                vec![
                    out_block(1, BlockKind::List, item),
                    out_block(1, BlockKind::Footnote, "3 Source reference"),
                ],
            ),
            out_page(
                2,
                vec![
                    out_block(2, BlockKind::Paragraph, tail),
                    out_block(2, BlockKind::List, "4) Check the reply."),
                ],
            ),
        ];
        join_structured_continuations(&mut pages, true);
        assert_eq!(pages[0].blocks[0].text, item);
        assert_eq!(pages[1].blocks[0].text, tail);
        join_structured_continuations(&mut pages, false);
        assert_eq!(pages[0].blocks[0].text, format!("{item} {tail}"));
        assert_eq!(pages[0].blocks[1].text, "3 Source reference");
        assert_eq!(pages[1].blocks[0].text, "");
        assert_eq!(pages[1].blocks[1].text, "4) Check the reply.");
    }

    #[test]
    fn an_item_cut_by_the_end_of_the_page_goes_on_in_the_next_one() {
        for marker in ["- ", "* ", "12. ", "3) ", "b. ", "c) ", "  - "] {
            let item = format!("{marker}When a reader sends a row to the remote");
            let mut pages = vec![
                vec![block(BlockKind::Paragraph, &[&item, ""])],
                vec![block(
                    BlockKind::Paragraph,
                    &["server, the row is checked twice.", ""],
                )],
            ];
            join_paragraph_continuations(&mut pages, false);
            assert_eq!(
                markdown(&pages),
                [format!("{item} server, the row is checked twice.")]
            );
        }
    }

    #[test]
    fn a_short_item_or_the_next_item_takes_no_continuation() {
        for (item, next) in [
            ("- Only the reader", "and the writer after it."),
            (
                "c. The cache holds the rows that the first reader asked for",
                "d. It holds nothing",
            ),
        ] {
            let mut pages = vec![
                vec![block(BlockKind::Paragraph, &[item, ""])],
                vec![block(BlockKind::Paragraph, &[next, ""])],
            ];
            join_paragraph_continuations(&mut pages, false);
            assert_eq!(markdown(&pages), [item, next]);
        }
    }

    #[test]
    fn a_block_split_at_a_blank_line_is_joined_but_code_is_not_a_target() {
        let mut pages = vec![vec![
            block(
                BlockKind::Paragraph,
                &["P1. Describe how the", "", "server answers a request.", ""],
            ),
            block(BlockKind::Code, &["```", "run(server)", "```", ""]),
            block(BlockKind::Paragraph, &["then it stops.", ""]),
        ]];
        join_paragraph_continuations(&mut pages, false);
        assert_eq!(
            markdown(&pages),
            [
                "P1. Describe how the server answers a request.",
                "```",
                "run(server)",
                "```",
                "then it stops."
            ]
        );
    }
}
