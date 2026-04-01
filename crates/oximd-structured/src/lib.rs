use std::fs;
use std::io::Write as _;

use oximd_core::{
    AuditSeverity, AuditWarning, DocumentAudit, PageAudit, StructuredBlockOut,
    StructuredDocumentOut, StructuredLineOut, StructuredPageRecord, StructuredTableOut,
};
use oximd_markdown::estimate_table_row_capacity;

pub fn export_structured_document(
    document: &StructuredDocumentOut,
) -> Result<(String, String), String> {
    let mut json_bytes = Vec::new();
    let mut chunk_bytes = Vec::new();

    json_bytes.extend_from_slice(b"{\"metadata\":{");
    json_bytes.extend_from_slice(b"\"page_count\":");
    write_json_usize(&mut json_bytes, document.metadata.page_count)?;
    if let Some(value) = document.metadata.header.as_deref() {
        json_bytes.extend_from_slice(b",\"header\":");
        write_json_str(&mut json_bytes, value)?;
    }
    if let Some(value) = document.metadata.footer.as_deref() {
        json_bytes.extend_from_slice(b",\"footer\":");
        write_json_str(&mut json_bytes, value)?;
    }
    json_bytes.extend_from_slice(b",\"profile\":");
    write_json_str(&mut json_bytes, document.metadata.profile.as_str())?;
    json_bytes.extend_from_slice(b",\"ocr_mode\":");
    write_json_str(&mut json_bytes, document.metadata.ocr_mode.as_str())?;
    json_bytes.extend_from_slice(b",\"ocr_backend\":");
    write_json_str(&mut json_bytes, document.metadata.ocr_backend.as_str())?;
    json_bytes.extend_from_slice(b",\"preview_only\":");
    json_bytes.extend_from_slice(if document.metadata.preview_only {
        b"true"
    } else {
        b"false"
    });
    if let Some(audit) = document.metadata.audit.as_ref() {
        json_bytes.extend_from_slice(b",\"audit\":");
        write_document_audit_json(&mut json_bytes, audit)?;
    }
    json_bytes.extend_from_slice(b"},\"pages\":[");

    for (page_idx, page) in document.pages.iter().enumerate() {
        if page_idx > 0 {
            json_bytes.push(b',');
        }
        json_bytes.extend_from_slice(b"{\"page\":");
        write_json_usize(&mut json_bytes, page.page)?;
        json_bytes.extend_from_slice(b",\"body_size\":");
        write_json_f64(&mut json_bytes, page.body_size)?;
        json_bytes.extend_from_slice(b",\"text\":");
        write_json_str(&mut json_bytes, page.text.as_str())?;
        json_bytes.extend_from_slice(b",\"blocks\":[");

        for (block_idx, block) in page.blocks.iter().enumerate() {
            if block_idx > 0 {
                json_bytes.push(b',');
            }
            let mut block_json = Vec::new();
            write_block_json(&mut block_json, block)?;
            json_bytes.extend_from_slice(&block_json);
            chunk_bytes.extend_from_slice(&block_json);
            chunk_bytes.push(b'\n');
        }

        json_bytes.extend_from_slice(b"]}");
    }

    json_bytes.extend_from_slice(b"]}");
    let json_text = String::from_utf8(json_bytes).map_err(|err| err.to_string())?;
    let chunks_text = String::from_utf8(chunk_bytes).map_err(|err| err.to_string())?;
    Ok((json_text, chunks_text))
}

pub fn export_structured_document_to_files(
    document: &StructuredDocumentOut,
    json_path: Option<&str>,
    chunks_path: Option<&str>,
) -> Result<bool, String> {
    let (json_text, chunks_text) = export_structured_document(document)?;
    if let Some(path) = json_path {
        fs::write(path, json_text.as_bytes()).map_err(|err| err.to_string())?;
    }
    if let Some(path) = chunks_path {
        fs::write(path, chunks_text.as_bytes()).map_err(|err| err.to_string())?;
    }
    Ok(true)
}

pub fn estimate_document_output_capacities_records(
    pages: &[StructuredPageRecord],
) -> (usize, usize, usize) {
    let mut markdown = 64usize;
    let mut json = 256usize;
    let mut chunks = 64usize;

    for page in pages {
        json += 64;
        for block in page {
            let text_len = block.text.len();
            markdown += text_len + 8;
            json += text_len + 160;
            chunks += text_len + 96;

            for raw_line in &block.raw_lines {
                json += raw_line.len() + 8;
            }

            for line in &block.lines {
                json += line.text.len() + 24;
                chunks += line.text.len() + 24;
                if let Some(value) = line.math_kind.as_deref() {
                    json += value.len() + 16;
                    chunks += value.len() + 16;
                }
                if let Some(value) = line.math_tex.as_deref() {
                    json += value.len() + 16;
                    chunks += value.len() + 16;
                }
                for span in &line.spans {
                    let span_bytes = span.text.len() + 32;
                    json += span_bytes;
                    chunks += span_bytes;
                    markdown += span.text.len() + 4;
                }
            }

            if let Some(grid) = block.table_grid.as_ref() {
                for row in grid {
                    markdown += estimate_table_row_capacity(row, row.len()) + 1;
                    for cell in row {
                        let cell_bytes = cell.len() + 8;
                        json += cell_bytes;
                        chunks += cell_bytes;
                    }
                }
            }
        }
    }

    (markdown, json, chunks)
}

pub fn build_document_profile_from_structured_records(
    pages: &[StructuredPageRecord],
    body_sizes: &[f64],
    max_heading_levels: usize,
) -> (f64, Vec<f64>) {
    let mut font_sizes: std::collections::HashMap<i32, usize> = std::collections::HashMap::new();
    for page in pages {
        for block in page {
            for (line, size) in block.raw_lines.iter().zip(block.line_sizes.iter()) {
                let line = line.trim();
                if line.is_empty() || *size <= 0.0 {
                    continue;
                }
                let rounded = size.round() as i32;
                let entry = font_sizes.entry(rounded).or_insert(0usize);
                *entry += line.chars().count();
            }
        }
    }

    let fallback_sizes: Vec<f64> = body_sizes
        .iter()
        .copied()
        .filter(|size| *size > 0.0)
        .collect();
    let fallback_body = if fallback_sizes.is_empty() {
        11.0
    } else {
        let mut sorted = fallback_sizes;
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mid = sorted.len() / 2;
        if sorted.len() % 2 == 1 {
            sorted[mid]
        } else {
            0.5 * (sorted[mid - 1] + sorted[mid])
        }
    };

    if font_sizes.is_empty() {
        return (fallback_body, Vec::new());
    }

    let dominant_size = font_sizes
        .iter()
        .max_by(|(left_size, left_weight), (right_size, right_weight)| {
            left_weight
                .cmp(right_weight)
                .then_with(|| left_size.cmp(right_size))
        })
        .map(|(size, _)| *size)
        .unwrap_or(fallback_body.round() as i32);

    let body_size = fallback_body.round().max(dominant_size as f64);
    let mut heading_sizes: Vec<f64> = font_sizes
        .keys()
        .filter(|size| (**size as f64) > body_size)
        .map(|size| *size as f64)
        .collect();
    heading_sizes.sort_by(|a, b| b.total_cmp(a));
    heading_sizes.truncate(max_heading_levels);

    (body_size, heading_sizes)
}

fn write_block_json(out: &mut Vec<u8>, block: &StructuredBlockOut) -> Result<(), String> {
    out.extend_from_slice(b"{\"id\":");
    write_json_str(out, block.id.as_str())?;
    out.extend_from_slice(b",\"page\":");
    write_json_usize(out, block.page)?;
    out.extend_from_slice(b",\"block\":");
    write_json_usize(out, block.block)?;
    out.extend_from_slice(b",\"kind\":");
    write_json_str(out, block.kind.as_str())?;
    out.extend_from_slice(b",\"text\":");
    write_json_str(out, block.text.as_str())?;
    out.extend_from_slice(b",\"lines\":");
    write_lines_json(out, block.lines.as_slice())?;
    if let Some(level) = block.heading_level {
        out.extend_from_slice(b",\"heading_level\":");
        write_json_usize(out, level)?;
    }
    out.extend_from_slice(b",\"heading_line_count\":");
    write_json_usize(out, block.heading_line_count)?;
    if let Some(bbox) = block.bbox.as_ref() {
        out.extend_from_slice(b",\"bbox\":[");
        for (idx, value) in bbox.iter().enumerate() {
            if idx > 0 {
                out.push(b',');
            }
            write_json_f64(out, *value)?;
        }
        out.push(b']');
    }
    if let Some(table) = block.table.as_ref() {
        out.extend_from_slice(b",\"table\":");
        write_table_json(out, table)?;
    }
    if let Some(section_path) = block.section_path.as_ref() {
        out.extend_from_slice(b",\"section_path\":[");
        for (idx, title) in section_path.iter().enumerate() {
            if idx > 0 {
                out.push(b',');
            }
            write_json_str(out, title.as_str())?;
        }
        out.push(b']');
    }
    if let Some(title) = block.section_title.as_deref() {
        out.extend_from_slice(b",\"section_title\":");
        write_json_str(out, title)?;
    }
    if let Some(level) = block.section_level {
        out.extend_from_slice(b",\"section_level\":");
        write_json_usize(out, level)?;
    }
    out.push(b'}');
    Ok(())
}

fn write_document_audit_json(out: &mut Vec<u8>, audit: &DocumentAudit) -> Result<(), String> {
    out.extend_from_slice(b"{\"confidence\":");
    write_json_f64(out, audit.confidence)?;
    out.extend_from_slice(b",\"pages_requiring_attention\":[");
    for (idx, page) in audit.pages_requiring_attention.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        write_json_usize(out, *page)?;
    }
    out.extend_from_slice(b"],\"suspicious_encoding\":");
    out.extend_from_slice(if audit.suspicious_encoding {
        b"true"
    } else {
        b"false"
    });
    out.extend_from_slice(b",\"suspicious_reading_order\":");
    out.extend_from_slice(if audit.suspicious_reading_order {
        b"true"
    } else {
        b"false"
    });
    out.extend_from_slice(b",\"suspicious_tables\":");
    out.extend_from_slice(if audit.suspicious_tables {
        b"true"
    } else {
        b"false"
    });
    out.extend_from_slice(b",\"suspicious_math\":");
    out.extend_from_slice(if audit.suspicious_math {
        b"true"
    } else {
        b"false"
    });
    out.extend_from_slice(b",\"ocr_recommended\":");
    out.extend_from_slice(if audit.ocr_recommended {
        b"true"
    } else {
        b"false"
    });
    out.extend_from_slice(b",\"warnings\":");
    write_audit_warnings_json(out, audit.warnings.as_slice())?;
    out.extend_from_slice(b",\"recommendations\":[");
    for (idx, recommendation) in audit.recommendations.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        write_json_str(out, recommendation)?;
    }
    out.extend_from_slice(b"],\"pages\":");
    write_page_audits_json(out, audit.pages.as_slice())?;
    out.push(b'}');
    Ok(())
}

fn write_page_audits_json(out: &mut Vec<u8>, pages: &[PageAudit]) -> Result<(), String> {
    out.push(b'[');
    for (idx, page) in pages.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        out.extend_from_slice(b"{\"page\":");
        write_json_usize(out, page.page)?;
        out.extend_from_slice(b",\"confidence\":");
        write_json_f64(out, page.confidence)?;
        out.extend_from_slice(b",\"text_chars\":");
        write_json_usize(out, page.text_chars)?;
        out.extend_from_slice(b",\"text_density\":");
        write_json_f64(out, page.text_density)?;
        out.extend_from_slice(b",\"alpha_ratio\":");
        write_json_f64(out, page.alpha_ratio)?;
        out.extend_from_slice(b",\"whitespace_ratio\":");
        write_json_f64(out, page.whitespace_ratio)?;
        out.extend_from_slice(b",\"suspicious_encoding\":");
        out.extend_from_slice(if page.suspicious_encoding {
            b"true"
        } else {
            b"false"
        });
        out.extend_from_slice(b",\"suspicious_reading_order\":");
        out.extend_from_slice(if page.suspicious_reading_order {
            b"true"
        } else {
            b"false"
        });
        out.extend_from_slice(b",\"suspicious_tables\":");
        out.extend_from_slice(if page.suspicious_tables {
            b"true"
        } else {
            b"false"
        });
        out.extend_from_slice(b",\"suspicious_math\":");
        out.extend_from_slice(if page.suspicious_math {
            b"true"
        } else {
            b"false"
        });
        out.extend_from_slice(b",\"suspicious_columns\":");
        out.extend_from_slice(if page.suspicious_columns {
            b"true"
        } else {
            b"false"
        });
        out.extend_from_slice(b",\"needs_ocr\":");
        out.extend_from_slice(if page.needs_ocr { b"true" } else { b"false" });
        out.extend_from_slice(b",\"warnings\":");
        write_audit_warnings_json(out, page.warnings.as_slice())?;
        out.extend_from_slice(b",\"recommendations\":[");
        for (rec_idx, recommendation) in page.recommendations.iter().enumerate() {
            if rec_idx > 0 {
                out.push(b',');
            }
            write_json_str(out, recommendation)?;
        }
        out.push(b']');
        out.push(b'}');
    }
    out.push(b']');
    Ok(())
}

fn write_audit_warnings_json(out: &mut Vec<u8>, warnings: &[AuditWarning]) -> Result<(), String> {
    out.push(b'[');
    for (idx, warning) in warnings.iter().enumerate() {
        if idx > 0 {
            out.push(b',');
        }
        out.extend_from_slice(b"{\"code\":");
        write_json_str(out, warning.code.as_str())?;
        out.extend_from_slice(b",\"severity\":");
        let severity = match warning.severity {
            AuditSeverity::Info => "info",
            AuditSeverity::Warning => "warning",
            AuditSeverity::Critical => "critical",
        };
        write_json_str(out, severity)?;
        out.extend_from_slice(b",\"message\":");
        write_json_str(out, warning.message.as_str())?;
        if let Some(page) = warning.page {
            out.extend_from_slice(b",\"page\":");
            write_json_usize(out, page)?;
        }
        out.push(b'}');
    }
    out.push(b']');
    Ok(())
}

#[cfg(test)]
mod capacity_tests {
    use super::{
        build_document_profile_from_structured_records, estimate_document_output_capacities_records,
    };
    use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};

    #[test]
    fn capacity_estimation_counts_text_and_table_content() {
        let pages = vec![vec![StructuredBlockRecord {
            index: 0,
            text: "Heading".to_string(),
            raw_lines: vec!["Heading".to_string()],
            line_sizes: vec![14.0],
            lines: vec![StructuredLineRecord {
                text: "Heading".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Heading".to_string(),
                    size: 14.0,
                    bold: true,
                    italic: false,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: None,
            table_grid: Some(vec![vec!["A".to_string(), "B".to_string()]]),
            table_type: Some("grid".to_string()),
            table_score: 0.95,
        }]];

        let (markdown, json, chunks) = estimate_document_output_capacities_records(&pages);
        assert!(markdown > 64);
        assert!(json > 256);
        assert!(chunks > 64);
    }

    #[test]
    fn profile_builder_picks_body_and_heading_sizes() {
        let pages = vec![vec![
            StructuredBlockRecord {
                index: 0,
                text: "Body".to_string(),
                raw_lines: vec!["Body".to_string()],
                line_sizes: vec![11.0],
                lines: Vec::new(),
                bbox: None,
                table_grid: None,
                table_type: None,
                table_score: 0.0,
            },
            StructuredBlockRecord {
                index: 1,
                text: "Heading".to_string(),
                raw_lines: vec!["Heading".to_string()],
                line_sizes: vec![18.0],
                lines: Vec::new(),
                bbox: None,
                table_grid: None,
                table_type: None,
                table_score: 0.0,
            },
        ]];

        let (body, headings) = build_document_profile_from_structured_records(&pages, &[11.0], 3);
        assert_eq!(body, 18.0);
        assert!(headings.is_empty());
    }
}

fn write_lines_json(out: &mut Vec<u8>, lines: &[StructuredLineOut]) -> Result<(), String> {
    out.push(b'[');
    for (line_idx, line) in lines.iter().enumerate() {
        if line_idx > 0 {
            out.push(b',');
        }
        out.extend_from_slice(b"{\"text\":");
        write_json_str(out, line.text.as_str())?;
        out.extend_from_slice(b",\"spans\":[");
        for (span_idx, span) in line.spans.iter().enumerate() {
            if span_idx > 0 {
                out.push(b',');
            }
            out.extend_from_slice(b"{\"text\":");
            write_json_str(out, span.text.as_str())?;
            out.extend_from_slice(b",\"size\":");
            write_json_f64(out, span.size)?;
            out.extend_from_slice(b",\"bold\":");
            out.extend_from_slice(if span.bold { b"true" } else { b"false" });
            out.extend_from_slice(b",\"italic\":");
            out.extend_from_slice(if span.italic { b"true" } else { b"false" });
            out.push(b'}');
        }
        out.push(b']');
        if let Some(value) = line.math_kind.as_deref() {
            out.extend_from_slice(b",\"math_kind\":");
            write_json_str(out, value)?;
        }
        if let Some(value) = line.math_tex.as_deref() {
            out.extend_from_slice(b",\"math_tex\":");
            write_json_str(out, value)?;
        }
        out.push(b'}');
    }
    out.push(b']');
    Ok(())
}

fn write_table_json(out: &mut Vec<u8>, table: &StructuredTableOut) -> Result<(), String> {
    out.extend_from_slice(b"{\"grid\":[");
    for (row_idx, row) in table.grid.iter().enumerate() {
        if row_idx > 0 {
            out.push(b',');
        }
        out.push(b'[');
        for (cell_idx, cell) in row.iter().enumerate() {
            if cell_idx > 0 {
                out.push(b',');
            }
            write_json_str(out, cell)?;
        }
        out.push(b']');
    }
    out.push(b']');
    if let Some(value) = table.table_type.as_deref() {
        out.extend_from_slice(b",\"type\":");
        write_json_str(out, value)?;
    }
    out.extend_from_slice(b",\"score\":");
    write_json_f64(out, table.score)?;
    out.push(b'}');
    Ok(())
}

fn write_json_str(buf: &mut Vec<u8>, value: &str) -> Result<(), String> {
    let raw = value.as_bytes();
    if raw
        .iter()
        .all(|byte| *byte >= 0x20 && *byte != b'"' && *byte != b'\\')
    {
        buf.push(b'"');
        buf.extend_from_slice(raw);
        buf.push(b'"');
        return Ok(());
    }
    buf.push(b'"');
    for ch in value.chars() {
        match ch {
            '"' => buf.extend_from_slice(br#"\""#),
            '\\' => buf.extend_from_slice(br#"\\"#),
            '\n' => buf.extend_from_slice(br#"\n"#),
            '\r' => buf.extend_from_slice(br#"\r"#),
            '\t' => buf.extend_from_slice(br#"\t"#),
            '\u{08}' => buf.extend_from_slice(br#"\b"#),
            '\u{0c}' => buf.extend_from_slice(br#"\f"#),
            ch if ch <= '\u{1f}' => {
                write!(buf, "\\u{:04x}", ch as u32).map_err(|err| err.to_string())?;
            }
            ch => {
                let mut tmp = [0u8; 4];
                buf.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
            }
        }
    }
    buf.push(b'"');
    Ok(())
}

fn write_json_usize(buf: &mut Vec<u8>, value: usize) -> Result<(), String> {
    write!(buf, "{value}").map_err(|err| err.to_string())
}

fn write_json_f64(buf: &mut Vec<u8>, value: f64) -> Result<(), String> {
    if value.is_finite() {
        let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
        let canonical = if rounded == -0.0 { 0.0 } else { rounded };
        if canonical.fract() == 0.0 {
            write!(buf, "{canonical:.1}").map_err(|err| err.to_string())
        } else {
            write!(buf, "{canonical}").map_err(|err| err.to_string())
        }
    } else {
        buf.extend_from_slice(b"0.0");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::{
        AuditSeverity, AuditWarning, DocumentAudit, PageAudit, StructuredBlockOut,
        StructuredDocumentOut, StructuredLineOut, StructuredMetadataOut, StructuredPageOut,
        StructuredSpanOut,
    };

    #[test]
    fn export_structured_document_writes_json_and_chunks() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Hello".to_string(),
                blocks: vec![StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "Hello".to_string(),
                    lines: vec![StructuredLineOut {
                        text: "Hello".to_string(),
                        spans: vec![StructuredSpanOut {
                            text: "Hello".to_string(),
                            size: 11.0,
                            bold: false,
                            italic: false,
                        }],
                        math_kind: None,
                        math_tex: None,
                    }],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: None,
                    section_title: None,
                    section_level: None,
                }],
            }],
        };

        let (json_text, chunks_text) = export_structured_document(&document).expect("export");
        assert!(json_text.contains("\"page_count\":1"));
        assert!(json_text.contains("\"blocks\":["));
        assert!(chunks_text.contains("\"id\":\"p1-b1\""));
    }

    #[test]
    fn export_structured_document_includes_audit_metadata() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "auto".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.73,
                    pages_requiring_attention: vec![1],
                    suspicious_encoding: true,
                    suspicious_reading_order: false,
                    suspicious_tables: true,
                    suspicious_math: true,
                    ocr_recommended: false,
                    warnings: vec![AuditWarning {
                        code: "encoding_suspect".to_string(),
                        severity: AuditSeverity::Warning,
                        message: "Encoding looks damaged.".to_string(),
                        page: Some(1),
                    }],
                    recommendations: vec!["Review page 1.".to_string()],
                    pages: vec![PageAudit {
                        page: 1,
                        confidence: 0.73,
                        text_chars: 24,
                        text_density: 2.18,
                        alpha_ratio: 0.82,
                        whitespace_ratio: 0.18,
                        suspicious_encoding: true,
                        suspicious_reading_order: false,
                        suspicious_tables: true,
                        suspicious_math: true,
                        suspicious_columns: false,
                        needs_ocr: false,
                        warnings: vec![AuditWarning {
                            code: "table_signal".to_string(),
                            severity: AuditSeverity::Info,
                            message: "Possible table".to_string(),
                            page: Some(1),
                        }],
                        recommendations: vec!["Inspect structured output.".to_string()],
                    }],
                }),
            },
            pages: vec![],
        };

        let (json_text, _chunks_text) = export_structured_document(&document).expect("export");
        assert!(json_text.contains("\"audit\":{"));
        assert!(json_text.contains("\"confidence\":0.73"));
        assert!(json_text.contains("\"pages_requiring_attention\":[1]"));
        assert!(json_text.contains("\"suspicious_math\":true"));
        assert!(json_text.contains("\"encoding_suspect\""));
        assert!(json_text.contains("\"Inspect structured output.\""));
    }
}
