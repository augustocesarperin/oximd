use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, DocumentAudit, PageAudit, PageClassifierSignals,
    StructuredBlockOut, StructuredDocumentOut, StructuredLineOut, StructuredMetadataOut,
    StructuredPageOut, StructuredTableOut, compute_readiness_score,
};

use oximd_document::detect_encoding_issues;

use super::audit::{audit_warning, calculate_page_confidence};
use super::structured_output::build_document_outline_from_structured_pages;

const LITTLE_TEXT_CHARS: usize = 200;
const LITTLE_TEXT_CONFIDENCE: f64 = 0.60;

#[derive(Debug, PartialEq)]
enum Piece {
    Heading(usize, String),
    Text(BlockKind, Vec<String>),
    Table(Vec<Vec<String>>),
}

pub(super) fn structured_document_from_markdown(
    markdown: &str,
    profile: &str,
    ocr_backend: &str,
) -> StructuredDocumentOut {
    let mut sections: Vec<(usize, String)> = Vec::new();
    let mut blocks = Vec::new();
    for piece in pieces(markdown) {
        let index = blocks.len() + 1;
        let block = match piece {
            Piece::Heading(level, text) => {
                while sections.last().is_some_and(|(open, _)| *open >= level) {
                    sections.pop();
                }
                sections.push((level, text.clone()));
                let mut block = block(index, BlockKind::Heading, vec![text], &sections);
                block.heading_level = Some(level);
                block.heading_line_count = 1;
                block
            }
            Piece::Text(kind, lines) => block(index, kind, lines, &sections),
            Piece::Table(grid) => {
                let lines = grid.iter().map(|row| row.join(" | ")).collect();
                let mut block = block(index, BlockKind::Table, lines, &sections);
                block.table = Some(StructuredTableOut {
                    grid,
                    table_type: Some("markdown".to_string()),
                    score: 1.0,
                });
                block
            }
        };
        blocks.push(block);
    }
    let text = blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let audit = audit_markup_text(&text);
    let pages = vec![StructuredPageOut {
        page: 1,
        body_size: 0.0,
        text,
        blocks,
    }];
    StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            header: None,
            footer: None,
            profile: profile.to_string(),
            ocr_mode: "off".to_string(),
            ocr_backend: ocr_backend.to_string(),
            preview_only: false,
            audit: Some(audit),
            document_routing: None,
            table_of_contents: build_document_outline_from_structured_pages(&pages),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages,
    }
}

fn audit_markup_text(text: &str) -> DocumentAudit {
    let chars = text.chars().count();
    let share = |matches: fn(char) -> bool| {
        text.chars().filter(|&ch| matches(ch)).count() as f64 / chars.max(1) as f64
    };
    let whitespace_ratio = share(char::is_whitespace);
    let suspicious_encoding = detect_encoding_issues(text);
    let little_text = chars < LITTLE_TEXT_CHARS;
    let mut confidence =
        calculate_page_confidence(false, suspicious_encoding, false, 0.0, false, false, false);
    if little_text {
        confidence = confidence.min(LITTLE_TEXT_CONFIDENCE);
    }
    let mut warnings: Vec<AuditWarning> = Vec::new();
    let mut recommendations = Vec::new();
    if suspicious_encoding {
        warnings.push(audit_warning(
            "document_encoding",
            AuditSeverity::Warning,
            "Letters were lost: the text holds replacement or control characters.",
            None,
        ));
        recommendations
            .push("Save the source again as UTF-8 and convert it once more.".to_string());
    }
    if little_text {
        warnings.push(audit_warning(
            "document_little_text",
            AuditSeverity::Warning,
            "Almost no text was found; a page built by scripts saves without its content.",
            None,
        ));
        recommendations
            .push("Check that the saved file holds the text you see in the browser.".to_string());
    }
    let mut audit = DocumentAudit {
        confidence,
        pages_requiring_attention: if warnings.is_empty() { vec![] } else { vec![1] },
        suspicious_encoding,
        warnings,
        recommendations,
        pages: vec![PageAudit {
            page: 1,
            confidence,
            text_chars: chars,
            text_density: 0.0,
            alpha_ratio: share(char::is_alphabetic) / (1.0 - whitespace_ratio).max(f64::EPSILON),
            whitespace_ratio,
            suspicious_encoding,
            classifier: PageClassifierSignals {
                replacement_char_ratio: share(|ch| ch == '\u{fffd}'),
                ..PageClassifierSignals::default()
            },
            ..PageAudit::default()
        }],
        ..DocumentAudit::default()
    };
    audit.readiness_score = compute_readiness_score(&audit);
    audit
}

fn block(
    index: usize,
    kind: BlockKind,
    lines: Vec<String>,
    sections: &[(usize, String)],
) -> StructuredBlockOut {
    let path: Vec<String> = sections.iter().map(|(_, title)| title.clone()).collect();
    StructuredBlockOut {
        id: format!("p1-b{index}"),
        page: 1,
        block: index,
        kind,
        text: lines.join("\n"),
        lines: lines
            .into_iter()
            .map(|text| StructuredLineOut {
                text,
                spans: Vec::new(),
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        heading_level: None,
        heading_line_count: 0,
        bbox: None,
        table: None,
        section_title: path.last().cloned(),
        section_level: sections.last().map(|(level, _)| *level),
        section_path: (!path.is_empty()).then_some(path),
        semantic_role: None,
        heading_source: Some("markup".to_string()),
        region: Some("body".to_string()),
    }
}

fn pieces(markdown: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut lines = markdown.lines().peekable();
    let mut paragraph: Vec<String> = Vec::new();
    let flush = |paragraph: &mut Vec<String>, pieces: &mut Vec<Piece>| {
        if !paragraph.is_empty() {
            let kind = if paragraph
                .iter()
                .all(|line| list_item(line) || line.starts_with(' '))
            {
                BlockKind::List
            } else if paragraph[0].starts_with("[^") {
                BlockKind::Footnote
            } else {
                BlockKind::Paragraph
            };
            pieces.push(Piece::Text(kind, std::mem::take(paragraph)));
        }
    };
    while let Some(line) = lines.next() {
        let trimmed = line.trim_end();
        if let Some(fence) = fence(trimmed) {
            flush(&mut paragraph, &mut pieces);
            let mut code = Vec::new();
            for inner in lines.by_ref() {
                if inner.trim_start().starts_with(fence)
                    && inner
                        .trim()
                        .chars()
                        .all(|ch| ch == fence.chars().next().unwrap_or('`'))
                {
                    break;
                }
                code.push(inner.to_string());
            }
            pieces.push(Piece::Text(BlockKind::Code, code));
            continue;
        }
        if trimmed.trim().is_empty() {
            flush(&mut paragraph, &mut pieces);
            continue;
        }
        if let Some((level, text)) = heading(trimmed) {
            flush(&mut paragraph, &mut pieces);
            pieces.push(Piece::Heading(level, text));
            continue;
        }
        if trimmed.starts_with('|') {
            flush(&mut paragraph, &mut pieces);
            let mut rows = vec![table_row(trimmed)];
            while let Some(next) = lines.next_if(|next| next.trim_start().starts_with('|')) {
                rows.push(table_row(next.trim()));
            }
            rows.retain(|row| !row.iter().all(|cell| separator_cell(cell)));
            pieces.push(Piece::Table(rows));
            continue;
        }
        if image_only(trimmed) {
            continue;
        }
        let text = trimmed
            .strip_prefix("> ")
            .unwrap_or(trimmed)
            .replace("**", "");
        paragraph.push(text);
    }
    flush(&mut paragraph, &mut pieces);
    pieces
}

fn fence(line: &str) -> Option<&'static str> {
    let line = line.trim_start();
    if line.starts_with("```") {
        Some("```")
    } else if line.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

fn heading(line: &str) -> Option<(usize, String)> {
    let level = line.chars().take_while(|&ch| ch == '#').count();
    let rest = line.get(level..)?;
    ((1..=6).contains(&level) && rest.starts_with(' ')).then(|| {
        let text = rest.trim().trim_matches(|ch| ch == '*' || ch == '_').trim();
        (level, text.to_string())
    })
}

fn list_item(line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ") {
        return true;
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && (line[digits..].starts_with(". ") || line[digits..].starts_with(") "))
}

fn table_row(line: &str) -> Vec<String> {
    let inner = line.trim().trim_start_matches('|').trim_end_matches('|');
    inner
        .split('|')
        .map(|cell| cell.trim().replace("\\|", "|"))
        .collect()
}

fn separator_cell(cell: &str) -> bool {
    let cell = cell.trim();
    !cell.is_empty() && cell.chars().all(|ch| matches!(ch, '-' | ':'))
}

fn image_only(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("![") && line.ends_with(')') && !line[2..].contains("![")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOK: &str = "# Concurrency\n\nGoroutines are cheap. They run at once.\n\n## Channels\n\n- send\n- receive\n\n```go\nch <- 1\n```\n\n| Op | Blocks |\n| :--- | :--- |\n| send | yes |\n\n![Figure](a.png)\n\n# Patterns\n\nPipelines chain stages.";

    #[test]
    fn markup_blocks_carry_their_kind_and_section_path() {
        let document = structured_document_from_markdown(BOOK, "quality", "auto");
        let blocks = &document.pages[0].blocks;
        let summary: Vec<(BlockKind, &str, Vec<String>)> = blocks
            .iter()
            .map(|block| {
                (
                    block.kind,
                    block.text.as_str(),
                    block.section_path.clone().unwrap_or_default(),
                )
            })
            .collect();
        let path = |titles: &[&str]| -> Vec<String> {
            titles.iter().map(|title| title.to_string()).collect()
        };
        assert_eq!(
            summary,
            vec![
                (BlockKind::Heading, "Concurrency", path(&["Concurrency"])),
                (
                    BlockKind::Paragraph,
                    "Goroutines are cheap. They run at once.",
                    path(&["Concurrency"])
                ),
                (
                    BlockKind::Heading,
                    "Channels",
                    path(&["Concurrency", "Channels"])
                ),
                (
                    BlockKind::List,
                    "- send\n- receive",
                    path(&["Concurrency", "Channels"])
                ),
                (
                    BlockKind::Code,
                    "ch <- 1",
                    path(&["Concurrency", "Channels"])
                ),
                (
                    BlockKind::Table,
                    "Op | Blocks\nsend | yes",
                    path(&["Concurrency", "Channels"])
                ),
                (BlockKind::Heading, "Patterns", path(&["Patterns"])),
                (
                    BlockKind::Paragraph,
                    "Pipelines chain stages.",
                    path(&["Patterns"])
                ),
            ]
        );
        assert_eq!(
            blocks[5].table.as_ref().unwrap().grid,
            vec![vec!["Op", "Blocks"], vec!["send", "yes"]]
        );
        assert_eq!(document.metadata.table_of_contents.len(), 3);
    }

    fn embed_gate_of(markdown: &str) -> serde_json::Value {
        let document = structured_document_from_markdown(markdown, "quality", "auto");
        let export = oximd_structured::export_structured_document(
            &document,
            &oximd_structured::ChunkOptions::default(),
        )
        .unwrap();
        let chunks: serde_json::Value = serde_json::from_str(&export.chunks).unwrap();
        chunks["embed_gate"].clone()
    }

    #[test]
    fn a_readable_book_is_ready_to_embed() {
        let gate = embed_gate_of(&BOOK.repeat(3));
        assert_eq!(gate["ready_to_embed"], true, "{gate}");
        assert_eq!(gate["refuse_to_embed"], false, "{gate}");
        assert!(gate["reason_codes"].is_null(), "{gate}");
    }

    #[test]
    fn a_page_with_lost_letters_or_almost_no_text_is_not_ready_to_embed() {
        let damaged = "A programa\u{fffd}\u{fffd}o \u{e9} r\u{fffd}pida. ".repeat(20);
        for markdown in [
            damaged.as_str(),
            "Please enable JavaScript to run this app.",
        ] {
            let gate = embed_gate_of(markdown);
            assert_eq!(gate["ready_to_embed"], false, "{gate}");
            assert_eq!(
                gate["reason_codes"],
                serde_json::json!(["below_ready_threshold"]),
                "{gate}"
            );
        }
        let warnings = |markdown| {
            let document = structured_document_from_markdown(markdown, "quality", "auto");
            let audit = document.metadata.audit.unwrap();
            audit.warnings[0].code.clone()
        };
        assert_eq!(warnings(damaged.as_str()), "document_encoding");
        assert_eq!(warnings("Enable JavaScript."), "document_little_text");
    }

    #[test]
    fn markup_chunks_follow_the_sections_of_the_book() {
        let document = structured_document_from_markdown(BOOK, "quality", "auto");
        let export = oximd_structured::export_structured_document(
            &document,
            &oximd_structured::ChunkOptions::default(),
        )
        .unwrap();
        let chunks: serde_json::Value = serde_json::from_str(&export.chunks).unwrap();
        let paths: Vec<String> = chunks["chunks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|chunk| chunk["heading_path"].to_string())
            .collect();
        assert!(
            paths.iter().any(|path| path.contains("Patterns")),
            "{paths:?}"
        );
        assert!(
            export
                .json
                .contains("\"document_type\":\"structured_document\"")
        );
    }
}
