use super::StructuredCompileRequest;
use super::block_semantics::{
    BlockClassificationInput, BlockSemanticsNative, PageDocumentContextNative,
    PageHeadingScaleNative, annotate_code_related_semantics_native,
    annotate_table_related_semantics_native, apply_materialized_semantic_role_native,
    classify_block_native, collect_repeated_heading_style_counts_native,
    document_sets_code_in_monospace, is_compact_toc_list_block_native,
    looks_like_false_heading_payload_native, normalize_document_heading_levels_native,
    normalize_page_semantics_for_document_context_native, page_document_context_native,
    promote_repeated_heading_style_native, promote_standalone_bold_titles_native,
};
use super::markdown_finalization::{
    compact_non_whitespace, rebuild_structured_line_text_from_spans,
    repair_residual_literal_splits_for_structured_text,
    should_insert_space_between_structured_span_text,
};
use super::page_router::{
    append_force_page_unresolved_reasons, ensure_page_router_audit, page_router_force_unresolved,
};
use super::structural_toc::structured_block_is_toc_heading;
use super::text_normalization::normalize_spaces;
use super::{outline_hierarchy, tagged_roles};
use oximd_core::{
    BlockKind, CompiledStructuredArtifacts, Error, StructuredBlockOut, StructuredBlockRecord,
    StructuredDocumentOut, StructuredLineOut, StructuredLineRecord, StructuredMetadataOut,
    StructuredOutlineEntryOut, StructuredPageOut, StructuredPageRecord, StructuredPlanItem,
    StructuredPlanPages, StructuredSpanOut, StructuredSpanRecord, StructuredTableOut,
    compute_readiness_score,
};
use oximd_markdown::render_structured_payload_markdown as render_structured_payload_markdown_crate;
use oximd_structured::build_document_profile_from_structured_records as build_document_profile_from_structured_records_crate;
use rayon::prelude::*;

const DEFAULT_BODY_SIZE: f64 = 11.0;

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
    let document = weighted_median_size(per_page.iter().flatten().copied().collect());
    per_page
        .into_iter()
        .map(|sizes| match (weighted_median_size(sizes), document) {
            (Some(page), Some(document)) => page.max(document),
            (page, document) => page.or(document).unwrap_or(DEFAULT_BODY_SIZE),
        })
        .collect()
}

fn weighted_median_size(mut sized: Vec<(f64, usize)>) -> Option<f64> {
    sized.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sized.iter().map(|&(_, chars)| chars).sum::<usize>() / 2;
    let mut seen = 0;
    sized
        .into_iter()
        .find(|&(_, chars)| {
            seen += chars;
            seen > half
        })
        .map(|(size, _)| size)
}

pub(super) fn structured_plan_from_records_with_flags(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> (StructuredPlanPages, bool) {
    let (profile_body_size, profile_heading_sizes) =
        build_document_profile_from_structured_records_crate(
            pages,
            page_body_sizes,
            max_heading_levels,
        );

    let mut all_page_semantics: Vec<Vec<BlockSemanticsNative>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
            let mut page_semantics: Vec<BlockSemanticsNative> = page
                .iter()
                .map(|block| {
                    let mut semantics = classify_block_native(BlockClassificationInput {
                        text: block.text.as_str(),
                        raw_lines: block.raw_lines.as_slice(),
                        line_sizes: block.line_sizes.as_slice(),
                        is_structural_table: block
                            .table_grid
                            .as_ref()
                            .map(|grid| !grid.is_empty())
                            .unwrap_or(false),
                        page_body_size,
                        profile_body_size,
                        profile_heading_sizes: &profile_heading_sizes,
                        heading_size_ratio,
                        caps_to_headings,
                        page_index,
                    });
                    apply_materialized_semantic_role_native(block, &mut semantics);
                    semantics
                })
                .collect();
            normalize_page_semantics_for_document_context_native(
                page,
                page_semantics.as_mut_slice(),
                PageHeadingScaleNative {
                    page_body_size,
                    profile_body_size,
                    profile_heading_sizes: &profile_heading_sizes,
                    heading_size_ratio,
                    caps_to_headings,
                    page_index,
                },
            );
            page_semantics
        })
        .collect();

    let mut page_contexts: Vec<PageDocumentContextNative> = pages
        .iter()
        .enumerate()
        .map(|(page_index, page)| {
            page_document_context_native(
                page_index,
                page,
                all_page_semantics[page_index].as_slice(),
            )
        })
        .collect();

    let repeated_heading_styles = collect_repeated_heading_style_counts_native(
        pages,
        page_body_sizes,
        all_page_semantics.as_slice(),
        page_contexts.as_slice(),
    );

    if !repeated_heading_styles.is_empty() {
        for (page_index, (page, page_semantics)) in
            pages.iter().zip(all_page_semantics.iter_mut()).enumerate()
        {
            let context = page_contexts.get(page_index).copied().unwrap_or_default();
            if context.probable_toc || context.probable_front_matter {
                continue;
            }
            let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
            for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
                if let Some(promoted) = promote_repeated_heading_style_native(
                    block,
                    semantics,
                    page_body_size,
                    profile_body_size,
                    &profile_heading_sizes,
                    caps_to_headings,
                    &repeated_heading_styles,
                ) {
                    *semantics = promoted;
                }
            }
        }
        page_contexts = pages
            .iter()
            .enumerate()
            .map(|(page_index, page)| {
                page_document_context_native(
                    page_index,
                    page,
                    all_page_semantics[page_index].as_slice(),
                )
            })
            .collect();
    }

    promote_standalone_bold_titles_native(
        pages,
        all_page_semantics.as_mut_slice(),
        page_contexts.as_slice(),
    );
    normalize_document_heading_levels_native(
        all_page_semantics.as_mut_slice(),
        page_contexts.as_slice(),
    );
    let outline_applied_count = outline_hierarchy::apply_pdf_outline_heading_levels(
        pages,
        &mut all_page_semantics,
        pdf_outline,
    );
    tagged_roles::apply_tagged_heading_roles(pages, &mut all_page_semantics);
    let outline_applied = outline_applied_count > 0;
    let _prose_demoted = outline_hierarchy::late_demote_unanchored_prose_headings(
        pages,
        &mut all_page_semantics,
        page_body_sizes,
    );
    let _redundant_numbering_demoted =
        outline_hierarchy::late_demote_numbering_covered_by_bookmarks(
            pages,
            &mut all_page_semantics,
        );
    let _furniture_demoted =
        outline_hierarchy::late_demote_furniture_style_headings(pages, &mut all_page_semantics);

    let code_font_known = document_sets_code_in_monospace(pages);
    for (page, page_semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        annotate_table_related_semantics_native(page, page_semantics.as_mut_slice());
        annotate_code_related_semantics_native(
            page,
            page_semantics.as_mut_slice(),
            code_font_known,
        );
    }

    let mut section_stack: Vec<(usize, String, Option<String>)> = Vec::new();
    let mut planned_pages = Vec::with_capacity(pages.len());

    for (page_index, page) in pages.iter().enumerate() {
        let mut planned_page = Vec::with_capacity(page.len());
        let page_semantics = all_page_semantics
            .get(page_index)
            .cloned()
            .unwrap_or_default();
        let page_context = page_contexts.get(page_index).copied().unwrap_or_default();
        for (block, mut semantics) in page.iter().zip(page_semantics) {
            if structured_block_is_toc_heading(block) {
                let toc_text = normalize_spaces(block.text.as_str());
                if !looks_like_false_heading_payload_native(toc_text.as_str()) {
                    semantics.kind = BlockKind::Heading;
                    semantics.heading_level = Some(2);
                    semantics.heading_text = Some(toc_text);
                    semantics.heading_line_count = 1;
                    semantics.heading_source = Some("style");
                }
            } else if is_compact_toc_list_block_native(block, &semantics) {
                semantics.kind = BlockKind::List;
                semantics.heading_level = None;
                semantics.heading_text = None;
                semantics.heading_line_count = 0;
                semantics.heading_source = None;
            }

            let contents_entry = page_context.probable_toc
                && oximd_markdown::ends_with_page_number(block.text.as_str());
            if (page_context.probable_front_matter || contents_entry)
                && semantics.kind == BlockKind::Heading
            {
                semantics.kind = BlockKind::Paragraph;
                semantics.heading_level = None;
                semantics.heading_text = None;
                semantics.heading_line_count = 0;
                semantics.heading_source = None;
            }
            if semantics.kind == BlockKind::Heading {
                if let Some(level) = semantics.heading_level {
                    if let Some(title) = semantics.heading_text.clone() {
                        outline_hierarchy::push_numbered_aware_section(
                            &mut section_stack,
                            level,
                            title,
                            pdf_outline,
                        );
                    }
                }
            }

            let section_path: Vec<String> = section_stack
                .iter()
                .map(|(_, title, _)| title.clone())
                .collect();
            let section_title = section_stack.last().map(|(_, title, _)| title.clone());
            let section_level = section_stack.last().map(|(level, _, _)| *level);

            planned_page.push((
                block.index,
                semantics.kind,
                semantics.heading_level,
                semantics.heading_text,
                semantics.heading_line_count,
                section_path,
                section_title,
                section_level,
                semantics.heading_source.map(|source| source.to_string()),
                Some(region_for_semantics_kind(semantics.kind).to_string()),
            ));
        }

        planned_pages.push(planned_page);
    }

    (planned_pages, outline_applied)
}

pub(super) fn build_structured_block_output_records(
    page_index: usize,
    block: &StructuredBlockRecord,
    plan_item: &StructuredPlanItem,
) -> Result<StructuredBlockOut, Error> {
    let (
        _,
        kind,
        heading_level,
        heading_text,
        heading_line_count,
        section_path,
        section_title,
        section_level,
        heading_source,
        region,
    ) = plan_item;

    let mut line_outputs: Vec<StructuredLineOut> = block
        .lines
        .iter()
        .map(|line| {
            let exact_positioned_text = line.has_exact_positioned_text();
            let mut output = StructuredLineOut {
                text: if exact_positioned_text {
                    line.text.clone()
                } else {
                    repair_residual_literal_splits_for_structured_text(line.text.as_str())
                },
                spans: line
                    .spans
                    .iter()
                    .map(|span| StructuredSpanOut {
                        text: if exact_positioned_text {
                            span.text.clone()
                        } else {
                            repair_residual_literal_splits_for_structured_text(span.text.as_str())
                        },
                        size: span.size,
                        bold: span.bold,
                        italic: span.italic,
                        bbox: span.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
                    })
                    .collect(),
                math_kind: line.math_kind.clone(),
                math_tex: line.math_tex.clone(),
            };
            if let Some(rebuilt) = rebuild_structured_output_line_text(&output, *kind) {
                output.text = rebuilt;
            }
            output.spans = style_runs(std::mem::take(&mut output.spans).into_iter());
            output
        })
        .collect();

    let mut export_text = if line_outputs.is_empty() {
        repair_residual_literal_splits_for_structured_text(block.text.as_str())
    } else {
        line_outputs
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut export_heading_line_count = *heading_line_count;
    if *kind == BlockKind::Heading {
        if let Some(title) = heading_text.as_ref() {
            let cleaned = repair_residual_literal_splits_for_structured_text(title.as_str());
            if !cleaned.is_empty()
                && (cleaned.chars().count() + 24 < export_text.chars().count()
                    || export_text.contains('\n')
                    || cleaned != export_text)
            {
                let size = block.line_sizes.first().copied().unwrap_or(12.0);
                let heading_lines = match *heading_line_count {
                    0 => line_outputs.len(),
                    count => count.min(line_outputs.len()),
                };
                let tail = line_outputs.split_off(heading_lines);
                export_text = std::iter::once(cleaned.as_str())
                    .chain(tail.iter().map(|line| line.text.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n");
                export_heading_line_count = 1;
                line_outputs = std::iter::once(StructuredLineOut {
                    text: cleaned.clone(),
                    spans: vec![StructuredSpanOut {
                        text: cleaned,
                        size,
                        bold: false,
                        italic: false,
                        bbox: block.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
                    }],
                    math_kind: None,
                    math_tex: None,
                })
                .chain(tail)
                .collect();
            }
        }
    }

    let region = region
        .clone()
        .unwrap_or_else(|| region_for_semantics_kind(*kind).to_string());

    Ok(StructuredBlockOut {
        id: format!("p{}-b{}", page_index + 1, block.index + 1),
        page: page_index + 1,
        block: block.index + 1,
        kind: kind.as_str().to_string(),
        text: export_text,
        lines: line_outputs,
        heading_level: *heading_level,
        heading_line_count: export_heading_line_count,
        bbox: block.bbox.map(|(x0, y0, x1, y1)| vec![x0, y0, x1, y1]),
        table: block.table_grid.as_ref().map(|grid| StructuredTableOut {
            grid: repair_structured_table_grid_records(grid),
            table_type: block.table_type.clone(),
            score: block.table_score,
        }),
        section_path: if section_path.is_empty() {
            None
        } else {
            Some(section_path.clone())
        },
        section_title: section_title.clone(),
        section_level: *section_level,
        semantic_role: Some(kind.as_str().to_string()),
        heading_source: heading_source.clone(),
        region: Some(region),
    })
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
    let rebuilt = normalize_spaces(rebuilt.as_str());
    let current = normalize_spaces(line.text.as_str());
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

fn repair_structured_table_grid_records(grid: &[Vec<String>]) -> Vec<Vec<String>> {
    grid.iter()
        .map(|row| {
            row.iter()
                .map(|cell| repair_residual_literal_splits_for_structured_text(cell.as_str()))
                .collect()
        })
        .collect()
}

pub(super) fn build_document_outline_from_structured_pages(
    pages: &[StructuredPageOut],
) -> Vec<StructuredOutlineEntryOut> {
    let mut outline = Vec::new();

    for page in pages {
        for block in &page.blocks {
            if block.kind != BlockKind::Heading.as_str() {
                continue;
            }
            if block.region.as_deref() == Some("furniture")
                || block.kind == BlockKind::Furniture.as_str()
            {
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
    let mut title = normalize_spaces(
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
            .map(normalize_spaces)
            .unwrap_or_default();
    }
    if title.is_empty() {
        title = normalize_spaces(block.text.as_str());
    }
    title
}

pub(super) fn compile_structured_document_records(
    request: StructuredCompileRequest<'_>,
) -> Result<CompiledStructuredArtifacts, Error> {
    let StructuredCompileRequest {
        pages,
        page_body_sizes,
        header,
        footer,
        profile,
        ocr_mode,
        ocr_backend,
        preview_only,
        routing_profile,
        page_routing,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        audit,
        pdf_outline,
    } = request;
    let (plan, outline_applied) = structured_plan_from_records_with_flags(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        pdf_outline,
    );

    let mut page_outputs: Vec<StructuredPageOut> = Vec::new();
    for (page_index, page) in pages.iter().enumerate() {
        let body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
        let page_plan = plan.get(page_index);
        let mut blocks: Vec<StructuredBlockOut> = Vec::new();

        for (item_index, block) in page.iter().enumerate() {
            let Some(plan_item) = page_plan.and_then(|items| items.get(item_index)) else {
                continue;
            };

            let block = build_structured_block_output_records(page_index, block, plan_item)?;
            blocks.push(block);
        }

        let page_text = blocks
            .iter()
            .filter_map(|block| (!block.text.trim().is_empty()).then_some(block.text.as_str()))
            .collect::<Vec<_>>()
            .join("\n\n");

        page_outputs.push(StructuredPageOut {
            page: page_index + 1,
            body_size,
            text: page_text,
            blocks,
        });
    }

    let furniture_blocks = page_outputs
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| {
            block.region.as_deref() == Some("furniture")
                || block.kind == BlockKind::Furniture.as_str()
        })
        .count();
    let mut audit = audit;
    if let Some(audit) = audit.as_mut() {
        audit.furniture_blocks = furniture_blocks;
        audit.outline_applied = outline_applied || audit.outline_applied;
        ensure_page_router_audit(audit);
        let mode = ocr_mode.to_ascii_lowercase();
        if (mode == "off" || mode == "skip") && page_router_force_unresolved(audit, false) {
            append_force_page_unresolved_reasons(audit);
            audit.readiness_score = compute_readiness_score(audit);
        }
    }
    let page_router = audit.as_ref().and_then(|a| a.page_router.clone());

    Ok(CompiledStructuredArtifacts {
        document: StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: page_outputs.len(),
                header: header.map(str::to_string),
                footer: footer.map(str::to_string),
                profile: profile.to_string(),
                ocr_mode: ocr_mode.to_string(),
                ocr_backend: ocr_backend.to_string(),
                preview_only,
                audit,
                document_routing: Some(routing_profile),
                table_of_contents: build_document_outline_from_structured_pages(
                    page_outputs.as_slice(),
                ),
                page_routing,
                page_router,
            },
            pages: page_outputs,
        },
    })
}

fn append_joined_line(out: &mut String, first: &mut bool, line: &str) {
    if !*first {
        out.push('\n');
    }
    *first = false;
    out.push_str(line);
}

pub(super) fn render_document_markdown_records_with_flags(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
    insert_page_breaks: bool,
    pdf_outline: &[oximd_pdf::PdfOutlineEntry],
) -> (String, bool) {
    let (plan, outline_applied) = structured_plan_from_records_with_flags(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        pdf_outline,
    );

    let total_pages = pages.len();
    let rendered_pages: Vec<Vec<String>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let page_plan = plan.get(page_index);
            let mut lines = Vec::new();
            for (item_index, block) in page.iter().enumerate() {
                let Some(plan_item) = page_plan.and_then(|items| items.get(item_index)) else {
                    continue;
                };
                let heading_override = if plan_item.1 == BlockKind::Heading {
                    plan_item.3.as_ref().map(|title| {
                        let size = block.line_sizes.first().copied().unwrap_or(12.0);
                        let tail_start = match plan_item.4 {
                            0 => block.lines.len(),
                            count => count.min(block.lines.len()),
                        };
                        std::iter::once(StructuredLineRecord {
                            text: title.clone(),
                            spans: vec![StructuredSpanRecord {
                                text: title.clone(),
                                size,
                                bold: false,
                                italic: false,
                                is_monospace: false,
                                bbox: None,
                            }],
                            math_kind: None,
                            math_tex: None,
                        })
                        .chain(block.lines[tail_start..].iter().cloned())
                        .collect::<Vec<_>>()
                    })
                } else {
                    None
                };
                let render_lines = heading_override
                    .as_deref()
                    .unwrap_or(block.lines.as_slice());
                let reconciled_lines = if heading_override.is_none() {
                    reconcile_structured_lines_for_render(render_lines, plan_item.1)
                } else {
                    None
                };
                let render_lines = reconciled_lines.as_deref().unwrap_or(render_lines);
                lines.extend(render_structured_payload_markdown_crate(
                    plan_item.1,
                    plan_item.2,
                    if heading_override.is_some() {
                        1
                    } else {
                        plan_item.4
                    },
                    render_lines,
                    block.table_grid.as_ref(),
                ));
            }
            lines
        })
        .collect();

    let mut markdown = String::new();
    let mut markdown_first = true;
    for (page_index, page_lines) in rendered_pages.into_iter().enumerate() {
        for line in page_lines {
            append_joined_line(&mut markdown, &mut markdown_first, &line);
        }
        if insert_page_breaks && page_index + 1 < total_pages {
            append_joined_line(&mut markdown, &mut markdown_first, "---");
            append_joined_line(&mut markdown, &mut markdown_first, "");
        }
    }

    (markdown, outline_applied)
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
