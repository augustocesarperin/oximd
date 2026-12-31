use std::borrow::Cow;

use oximd_core::{
    Bbox, BlockKind, BlockRole, DocumentAudit, Error, MathKind, NoTitle, Options,
    STRUCTURED_DOCUMENT_SCHEMA_VERSION, StructuredBlockOut, StructuredBlockRecord,
    StructuredDocumentOut, StructuredLineOut, StructuredLineRecord, StructuredMetadataOut,
    StructuredOutlineEntryOut, StructuredPageOut, StructuredPageRecord, StructuredSpanOut,
    StructuredTableOut, body_size_at, opens_a_figure_caption,
};
use oximd_pdf::ExportedImage;
use serde::Serialize;

use super::joined_paragraphs::{
    RenderedBlock, join_with_sources, placed_spans, style_runs, type_sizes,
};
use super::page_markdown::{PageAssembly, order_images};
use super::page_plan::{DocumentPlan, PlannedBlock, TITLE_LINE_SIZE};
use crate::pipeline::prepare::text_normalization::squeeze_spaces;
use crate::pipeline::scans::pictures;

pub(crate) struct StructuredCompileRequest<'a> {
    pub(crate) pages: &'a [StructuredPageRecord],
    pub(crate) page_body_sizes: &'a [f64],
    pub(crate) options: &'a Options,
    pub(crate) plan: &'a DocumentPlan,
    pub(crate) assembly: &'a PageAssembly<'a>,
    pub(crate) audit: DocumentAudit,
}

#[derive(Serialize)]
struct StructuredJson<'a> {
    schema_version: &'static str,
    #[serde(flatten)]
    document: &'a StructuredDocumentOut,
}

pub(crate) fn export_document_json(document: &StructuredDocumentOut) -> serde_json::Result<String> {
    serde_json::to_string(&StructuredJson {
        schema_version: STRUCTURED_DOCUMENT_SCHEMA_VERSION,
        document,
    })
}

pub(crate) fn build_structured_block_output_records(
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
            let rows: Vec<String> = grid.iter().map(|row| row.join(" | ")).collect();
            rows.join("\n")
        } else if line_outputs.is_empty() {
            block.text.clone()
        } else {
            line_outputs
                .iter()
                .map(|line| line_with_tex(line, *kind))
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

pub(super) fn is_in_a_figure(block: &StructuredBlockRecord, kind: BlockKind) -> bool {
    let is_a_label = block.no_title == Some(NoTitle::DrawingLabel)
        && matches!(
            kind,
            BlockKind::Paragraph
                | BlockKind::List
                | BlockKind::Code
                | BlockKind::Table
                | BlockKind::Math
        );
    is_a_label || pictures::is_figure_text(block)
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
    if let Some(tex) = tex_among_the_words(line, kind) {
        output.math_kind = Some(MathKind::Inline);
        output.math_tex = Some(tex);
    } else if line.math_kind == Some(MathKind::Inline) {
        output.math_tex = Some(line.text.trim().to_string());
    }
    output.spans = style_runs(std::mem::take(&mut output.spans).into_iter());
    output
}

fn tex_among_the_words(line: &StructuredLineRecord, kind: BlockKind) -> Option<String> {
    let holds_a_formula = line.spans.iter().any(|span| span.tex.is_some());
    let may_hold_a_fraction = line.text.contains('⁄') && line.math_kind.is_none();
    if line.math_kind == Some(MathKind::Display)
        || !(holds_a_formula || may_hold_a_fraction)
        || !shows_formulas(kind)
        || !line.has_exact_positioned_text()
    {
        return None;
    }
    oximd_markdown::inline_tex(line).filter(|tex| holds_a_formula || tex.contains("\\frac{"))
}

fn line_with_tex(line: &StructuredLineOut, kind: BlockKind) -> Cow<'_, str> {
    let tex = line.math_tex.as_deref().map_or("", str::trim);
    match line.math_kind {
        _ if tex.is_empty() || !shows_formulas(kind) => Cow::Borrowed(&line.text),
        Some(MathKind::Display) if !tex.starts_with('$') => Cow::Owned(format!("$${tex}$$")),
        Some(MathKind::Inline) => Cow::Borrowed(tex),
        _ => Cow::Borrowed(&line.text),
    }
}

fn shows_formulas(kind: BlockKind) -> bool {
    !matches!(
        kind,
        BlockKind::Heading | BlockKind::Table | BlockKind::Code | BlockKind::Furniture
    )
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

pub(crate) fn build_document_outline_from_structured_pages(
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

pub(crate) fn compile_structured_document_records(
    request: StructuredCompileRequest<'_>,
) -> Result<StructuredDocumentOut, Error> {
    let StructuredCompileRequest {
        pages,
        page_body_sizes,
        options,
        plan,
        assembly,
        audit,
    } = request;
    let page_outputs = structured_page_outputs(pages, page_body_sizes, plan, assembly)?;

    Ok(StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: page_outputs.len(),
            mode: options.mode,
            ocr_mode: options.ocr_mode,
            ocr_backend: options.ocr_backend,
            audit,
            table_of_contents: build_document_outline_from_structured_pages(&page_outputs),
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
    join_structured_continuations(&mut page_outputs);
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

fn join_structured_continuations(pages: &mut [StructuredPageOut]) {
    let mut rendered: Vec<Vec<RenderedBlock>> = pages
        .iter()
        .map(|page| page.blocks.iter().map(reading_block).collect())
        .collect();
    join_with_sources(&mut rendered, |(to, at), (from, index)| {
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

pub(super) fn append_joined_line(out: &mut String, first: &mut bool, line: &str) {
    if !*first {
        out.push('\n');
    }
    *first = false;
    out.push_str(line);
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

#[cfg(test)]
mod tests;
