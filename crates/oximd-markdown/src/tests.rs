mod code_or_prose;
mod formulas;
mod headings;
mod index_entries;
mod listings;
mod lists;
mod paragraphs;
mod styles;
mod tables;

use oximd_core::StructuredSpanRecord;

use super::*;

fn render_structured_payload_markdown(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    super::render_structured_payload_markdown(
        kind,
        heading_level,
        heading_line_count,
        lines,
        table_grid,
        false,
    )
}

fn finalize(markdown: &str) -> String {
    finalize_markdown_output(markdown, false)
}

fn code_lines(texts: &[&str], monospace: bool) -> Vec<StructuredLineRecord> {
    texts
        .iter()
        .map(|text| StructuredLineRecord {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size: 9.0,
                bold: false,
                italic: false,
                is_monospace: monospace,
                is_math: false,
                bbox: None,
                tex: None,
            }],
            ..Default::default()
        })
        .collect()
}

fn line_of_fonts(parts: &[(&str, bool)]) -> StructuredLineRecord {
    StructuredLineRecord {
        text: parts.iter().map(|(text, _)| *text).collect(),
        spans: parts
            .iter()
            .map(|(text, monospace)| StructuredSpanRecord {
                text: text.to_string(),
                size: 10.0,
                is_monospace: *monospace,
                ..StructuredSpanRecord::default()
            })
            .collect(),
        ..StructuredLineRecord::default()
    }
}

fn math_line(parts: &[(&str, f64, bool, f64)]) -> StructuredLineRecord {
    let mut x = 0.0;
    let spans: Vec<StructuredSpanRecord> = parts
        .iter()
        .map(|&(text, size, is_math, baseline)| {
            let width = text.chars().count() as f64 * size * 0.5;
            let span = StructuredSpanRecord {
                text: text.to_string(),
                size,
                is_math,
                bbox: Some((x, baseline - size, x + width, baseline)),
                ..Default::default()
            };
            x += width;
            span
        })
        .collect();
    StructuredLineRecord {
        text: parts.iter().map(|part| part.0).collect(),
        spans,
        ..Default::default()
    }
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

fn code_block_markdown(texts: &[&str], monospace: bool) -> String {
    render_structured_payload_markdown(
        BlockKind::Code,
        None,
        0,
        &code_lines(texts, monospace),
        None,
    )
    .join("\n")
}
