mod audit;
mod code_and_math;
mod contents;
mod headings;
mod line_breaks;
mod notes_and_captions;
mod outputs;
mod page_furniture;
mod paragraphs;
mod reading_order;
mod tables;

use super::*;

use oximd_core::{
    LeftOutReason, MathKind, Mode, NoTitle, StructuredBlockOut, StructuredBlockRecord,
    StructuredDocumentRecord, StructuredLineOut, StructuredLineRecord, StructuredPageOut,
    StructuredSpanRecord, TableType,
};
use oximd_markdown::finalize_markdown_output;
use oximd_pdf::PdfOutlineEntry;

use super::audit::build_document_audit_records_with_images;
use super::compile::block_semantics::page_context::{PageDocumentContext, page_document_context};
use super::compile::block_semantics::{BlockClassificationInput, BlockSemantics, classify_block};
use super::compile::compile_prepared_document_outputs;
use super::compile::page_markdown::{PageAssembly, render_planned_markdown};
use super::compile::page_plan::{DocumentPlan, structured_plan_from_records_with_flags};
use super::compile::structural_toc::prepare_render_pages;
use super::prepare::prepare_document_records;

fn apply_structured_pre_render_processors(
    pages: &[StructuredPageRecord],
    preserve_toc: bool,
) -> StructuredDocumentRecord {
    let mut processed = pages.to_vec();
    prepare_render_pages(&mut processed, &[], &[], preserve_toc);
    processed
}

fn render_document_markdown_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    pdf_outline: &[PdfOutlineEntry],
) -> String {
    let plan = structured_plan_from_records(pages, page_body_sizes, pdf_outline);
    let assembly = PageAssembly::new(pages, &plan, false, &[]);
    render_planned_markdown(pages, &plan, &assembly)
}

fn build_document_audit_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
) -> DocumentAudit {
    build_document_audit_records_with_images(pages, page_body_sizes, &[])
}

pub(super) fn pages_of(
    input: &str,
    pdf_password: Option<&str>,
) -> Result<Vec<Vec<StructuredBlockRecord>>, Error> {
    read_pages(input, pdf_password, &Options::default()).map(|document| document.pages)
}

fn structured_plan_from_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    pdf_outline: &[PdfOutlineEntry],
) -> DocumentPlan {
    structured_plan_from_records_with_flags(pages, page_body_sizes, pdf_outline).0
}

fn finalize(markdown: &str) -> String {
    finalize_markdown_output(markdown, false)
}

fn compile_records(
    extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &Options,
) -> Result<CompiledDocumentOutputs, Error> {
    let prepared = prepare_document_records(extracted, options)?;
    compile_prepared_document_outputs(prepared, options, &[], false)
}

pub(super) fn compile_extracted_document_outputs(
    extracted: Vec<Vec<StructuredBlockRecord>>,
    options: &Options,
) -> Result<(String, String, String), Error> {
    let outputs = compile_records(extracted, options)?;
    Ok((
        outputs.markdown,
        outputs.sidecars.json.unwrap_or_default(),
        outputs.sidecars.chunks.unwrap_or_default(),
    ))
}

fn fixture_path(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn record_block(
    index: usize,
    text: &str,
    raw_lines: Vec<&str>,
    bbox: Option<(f64, f64, f64, f64)>,
    table_grid: Option<Vec<Vec<&str>>>,
    table_score: f64,
) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index,
        text: text.to_string(),
        raw_lines: raw_lines.into_iter().map(str::to_string).collect(),
        line_sizes: vec![11.0],
        lines: vec![StructuredLineRecord {
            text: text.to_string(),
            spans: Vec::new(),
            math_kind: None,
            math_tex: None,
        }],
        bbox,
        table_grid: table_grid.map(|rows| {
            rows.into_iter()
                .map(|row| row.into_iter().map(str::to_string).collect())
                .collect()
        }),
        table_score,
        ..Default::default()
    }
}

fn spans_block(index: usize, parts: &[(&str, f64, bool, f64)], top: f64) -> StructuredBlockRecord {
    let mut x = 120.0;
    let spans: Vec<StructuredSpanRecord> = parts
        .iter()
        .map(|&(text, size, is_math, drop)| {
            let width = text.chars().count() as f64 * size * 0.5;
            let span = StructuredSpanRecord {
                text: text.to_string(),
                size,
                is_math,
                bbox: Some((x, top + drop - size, x + width, top + drop)),
                ..Default::default()
            };
            x += width;
            span
        })
        .collect();
    let text: String = parts.iter().map(|part| part.0).collect();
    let mut block = record_block(
        index,
        &text,
        vec![&text],
        Some((120.0, top - 10.0, x, top)),
        None,
        0.0,
    );
    block.line_sizes = vec![spans.iter().map(|span| span.size).fold(0.0, f64::max)];
    block.lines[0].spans = spans;
    block
}

fn multiline_block(
    index: usize,
    raw_lines: Vec<(&str, f64, bool)>,
    bbox: Option<(f64, f64, f64, f64)>,
) -> StructuredBlockRecord {
    let text = raw_lines
        .iter()
        .map(|(line, _, _)| *line)
        .collect::<Vec<_>>()
        .join("\n");
    StructuredBlockRecord {
        index,
        text,
        raw_lines: raw_lines
            .iter()
            .map(|(line, _, _)| (*line).to_string())
            .collect(),
        line_sizes: raw_lines.iter().map(|(_, size, _)| *size).collect(),
        lines: raw_lines
            .into_iter()
            .map(|(line, size, bold)| StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size,
                    bold,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: None,
                    tex: None,
                }],
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        bbox,
        ..Default::default()
    }
}

fn monospace_block(
    index: usize,
    raw_lines: Vec<&str>,
    bbox: Option<(f64, f64, f64, f64)>,
) -> StructuredBlockRecord {
    let text = raw_lines.join("\n");
    StructuredBlockRecord {
        index,
        text,
        raw_lines: raw_lines.iter().map(|line| (*line).to_string()).collect(),
        line_sizes: vec![10.0; raw_lines.len()],
        lines: raw_lines
            .into_iter()
            .map(|line| StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: true,
                    is_math: false,
                    bbox: None,
                    tex: None,
                }],
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        bbox,
        ..Default::default()
    }
}

fn classify_test_block(
    text: &str,
    raw_lines: &[String],
    line_sizes: &[f64],
    body_size: f64,
    page_index: usize,
) -> BlockSemantics {
    classify_block(BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table: false,
        page_body_size: body_size,
        profile_body_size: body_size,
        profile_heading_sizes: &[18.0, 14.0],
        page_index,
    })
}

fn page_of(text: &str) -> Vec<StructuredBlockRecord> {
    vec![record_block(
        0,
        text,
        vec![text],
        Some((10.0, 10.0, 320.0, 48.0)),
        None,
        0.0,
    )]
}

const CLEAN_PROSE: &str = "This is a normal text-heavy page with enough prose to avoid OCR recommendations, and every \
     word of it is spelled in one piece.";
const BROKEN_WORDS: &str =
    "He beg an h is in tern sh ip and com plete d a techn ical Profession al report.";

type PlacedText = (&'static str, (f64, f64, f64, f64));

fn reading_order_of(blocks: &[PlacedText]) -> Vec<String> {
    let page = blocks
        .iter()
        .enumerate()
        .map(|(index, &(text, bbox))| record_block(index, text, vec![text], Some(bbox), None, 0.0))
        .collect();
    reorder_structured_page_for_reading(page)
        .into_iter()
        .map(|block| block.text)
        .collect()
}

fn page_context_for(page: &[StructuredBlockRecord]) -> PageDocumentContext {
    let semantics: Vec<BlockSemantics> = page
        .iter()
        .map(|block| {
            classify_test_block(
                block.text.as_str(),
                block.raw_lines.as_slice(),
                block.line_sizes.as_slice(),
                11.0,
                0,
            )
        })
        .collect();
    page_document_context(0, &page.to_vec(), semantics.as_slice())
}

fn positioned(index: usize, text: &str, bbox: (f64, f64, f64, f64)) -> StructuredBlockRecord {
    record_block(index, text, vec![text], Some(bbox), None, 0.0)
}

fn digital_book_audit(page_count: usize, image_only_pages: &[usize]) -> DocumentAudit {
    let pages = (1..=page_count).map(|page| {
        if image_only_pages.contains(&page) {
            let signals = PageSignals {
                image_count: 1,
                image_coverage: 0.97,
                ..PageSignals::default()
            };
            (Vec::new(), signals)
        } else {
            (page_of(&CLEAN_PROSE.repeat(8)), PageSignals::default())
        }
    });
    let (pages, signals): (Vec<_>, Vec<_>) = pages.unzip();
    build_document_audit_records_with_images(&pages, &vec![11.0; page_count], &signals)
}

fn prose_page(index: usize, text: &str) -> Vec<StructuredBlockRecord> {
    vec![record_block(index, text, vec![text], None, None, 0.0)]
}

fn styled_line(parts: &[(&str, bool)]) -> StructuredLineRecord {
    StructuredLineRecord {
        text: parts.iter().map(|(text, _)| *text).collect(),
        spans: parts
            .iter()
            .map(|&(text, is_monospace)| StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                bold: false,
                italic: false,
                is_monospace,
                is_math: false,
                bbox: None,
                tex: None,
            })
            .collect(),
        math_kind: None,
        math_tex: None,
    }
}

fn block_from_lines(index: usize, lines: Vec<StructuredLineRecord>) -> StructuredBlockRecord {
    let raw_lines: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
    StructuredBlockRecord {
        index,
        text: raw_lines.join("\n"),
        line_sizes: vec![10.0; lines.len()],
        raw_lines,
        lines,
        bbox: None,
        ..Default::default()
    }
}

fn set_lines(
    index: usize,
    lines: &[&str],
    size: f64,
    bold: bool,
    (left, top, right): (f64, f64, f64),
) -> StructuredBlockRecord {
    let leading = size * 1.2;
    let records: Vec<StructuredLineRecord> = lines
        .iter()
        .enumerate()
        .map(|(row, line)| {
            let y = top + row as f64 * leading;
            StructuredLineRecord {
                text: line.to_string(),
                spans: vec![StructuredSpanRecord {
                    text: line.to_string(),
                    size,
                    bold,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: Some((left, y, right, y + size)),
                    tex: None,
                }],
                math_kind: None,
                math_tex: None,
            }
        })
        .collect();
    StructuredBlockRecord {
        index,
        text: lines.join("\n"),
        raw_lines: lines.iter().map(|line| line.to_string()).collect(),
        line_sizes: vec![size; lines.len()],
        lines: records,
        bbox: Some((left, top, right, top + lines.len() as f64 * leading)),
        ..Default::default()
    }
}

const RUNNING_TEXT: [&str; 3] = [
    "Plain running text fills the whole column from one edge",
    "to the other and goes on for a few more lines, so that",
    "the page has a clear body size and column to measure.",
];

fn pdf_with_a_running_head_and_page_numbers(pages: usize) -> Vec<u8> {
    use crate::test_pdf::{Font, pdf_of_pages, text};

    let pages: Vec<_> = (1..=pages)
        .map(|page| {
            let mut runs = vec![text(
                Font::Helvetica,
                9.0,
                72.0,
                32.0,
                "Stream Processing Notes",
            )];
            for line in 0..12 {
                runs.push(text(
                    Font::Helvetica,
                    11.0,
                    72.0,
                    152.0 + 14.0 * line as f64,
                    format!("Line {line} of page {page} carries ordinary prose."),
                ));
            }
            runs.push(text(Font::Helvetica, 9.0, 300.0, 752.0, page.to_string()));
            runs
        })
        .collect();
    pdf_of_pages(&pages)
}

fn markdown_of_pdf(pdf: &[u8], options: Options) -> String {
    let temp_dir = create_temp_dir().unwrap();
    let temp_dir = temp_dir.path();
    let input = temp_dir.join("running.pdf");
    fs::write(&input, pdf).expect("write pdf");
    let output = temp_dir.join("out.md");
    crate::convert_path(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        None,
        options,
    )
    .expect("convert path")
}

fn audit_of_pdf(pdf: &[u8], options: &Options) -> DocumentAudit {
    let temp_dir = create_temp_dir().unwrap();
    let temp_dir = temp_dir.path();
    let input = temp_dir.join("audited.pdf");
    fs::write(&input, pdf).expect("write pdf");
    audit_path(&input.to_string_lossy(), None, options).expect("audit")
}
