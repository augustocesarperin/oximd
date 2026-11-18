use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, DocumentAudit, PageAudit, PageClassifierSignals,
    StructuredBlockOut, StructuredDocumentOut, StructuredLineOut, StructuredMetadataOut,
    StructuredPageOut, StructuredTableOut, compute_readiness_score,
};

use oximd_document::detect_encoding_issues;
use oximd_markdown::{Block, render_blocks};

use super::audit::{audit_warning, calculate_page_confidence};
use super::structured_output::build_document_outline_from_structured_pages;

const LITTLE_TEXT_CHARS: usize = 200;
const LITTLE_TEXT_CONFIDENCE: f64 = 0.60;

pub(super) fn structured_document_from_blocks(
    source: impl IntoIterator<Item = Block>,
    missing: Option<String>,
    options: &oximd_core::Options,
) -> StructuredDocumentOut {
    let mut sections = Vec::new();
    let mut blocks = Vec::new();
    append_blocks(source, &mut sections, &mut blocks, false);
    let text = blocks
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let audit = audit_markup_text(&text, missing);
    let pages = vec![StructuredPageOut {
        images: Vec::new(),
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
            profile: options.profile.clone(),
            ocr_mode: options.ocr_mode.clone(),
            ocr_backend: options.ocr_backend.clone(),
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

fn audit_markup_text(text: &str, missing: Option<String>) -> DocumentAudit {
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
    if let Some(message) = missing {
        warnings.push(audit_warning(
            oximd_core::EPUB_MISSING_CHAPTER,
            AuditSeverity::Critical,
            message,
            None,
        ));
        recommendations.push("Obtain a complete EPUB before indexing this book.".to_string());
    }
    let unread_code_image = text.contains("⟦image:");
    if unread_code_image {
        warnings.push(audit_warning(
            "code_image_unread",
            AuditSeverity::Warning,
            "Code contains images with no usable text; their positions are marked in the output.",
            None,
        ));
        recommendations.push("Check the marked code against the original images.".to_string());
    }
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
        ocr_recommended: unread_code_image,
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
        continuation_sources: Vec::new(),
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
        heading_source: None,
        region: Some("body".to_string()),
    }
}

fn append_blocks(
    source: impl IntoIterator<Item = Block>,
    sections: &mut Vec<(usize, String)>,
    blocks: &mut Vec<StructuredBlockOut>,
    nested: bool,
) {
    for item in source {
        let index = blocks.len() + 1;
        let record = match item {
            Block::Heading { text, .. } if nested => {
                block(index, BlockKind::Paragraph, vec![text], sections)
            }
            Block::Heading { level, text } => {
                while sections.last().is_some_and(|(open, _)| *open >= level) {
                    sections.pop();
                }
                sections.push((level, text.clone()));
                let mut record = block(index, BlockKind::Heading, vec![text], sections);
                record.heading_level = Some(level);
                record.heading_line_count = 1;
                record.heading_source = Some("markup".to_string());
                record
            }
            Block::Code { text, .. } => block(index, BlockKind::Code, lines(&text), sections),
            Block::Table(grid) => {
                let rows = grid.iter().map(|row| row.join(" | ")).collect();
                let mut record = block(index, BlockKind::Table, rows, sections);
                record.table = Some(StructuredTableOut {
                    grid,
                    table_type: Some("markdown".to_string()),
                    score: 1.0,
                });
                record
            }
            Block::Note { label, text } => block(
                index,
                BlockKind::Footnote,
                lines(&format!("[^{label}]: {text}")),
                sections,
            ),
            Block::List { .. } => block(
                index,
                BlockKind::List,
                lines(&render_blocks(&[item])),
                sections,
            ),
            Block::Quote(inner) | Block::Detail(inner) => {
                append_blocks(inner, sections, blocks, true);
                continue;
            }
            Block::Paragraph(text) | Block::Term(text) => {
                if image_only(&text) || text.trim().is_empty() {
                    continue;
                }
                block(index, BlockKind::Paragraph, lines(&text), sections)
            }
            Block::Rule => continue,
        };
        blocks.push(record);
    }
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

fn image_only(line: &str) -> bool {
    let Some((alt, target)) = line
        .trim()
        .strip_prefix("![")
        .and_then(|image| image.strip_suffix(')'))
        .and_then(|image| image.split_once("]("))
    else {
        return false;
    };
    !alt.contains(['[', ']']) && !target.contains(['(', ')'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_followed_by_measurement_is_not_a_decoration() {
        assert!(image_only("![Rain](plot%281%29.png)"));
        assert!(!image_only("![Rain](plot.png) Rainfall: 448 mm (record)"));
    }

    const BOOK: &str = "<h1>Concurrency</h1><p>Goroutines are cheap. They run at once.</p>
        <h2>Channels</h2><ul><li>send</li><li>receive</li></ul><pre>ch &lt;- 1</pre>
        <table><tr><th>Op</th><th>Blocks</th></tr><tr><td>send</td><td>yes</td></tr></table>
        <img alt='Figure' src='a.png'><h1>Patterns</h1><p>Pipelines chain stages.</p>";

    fn from_html(html: &str) -> StructuredDocumentOut {
        let blocks =
            crate::extraction::html::page_blocks(html, false, "page.html", false, &mut |_, _| None);
        structured_document_from_blocks(blocks, None, &oximd_core::Options::default())
    }

    #[test]
    fn good_text_cannot_compensate_for_a_missing_chapter() {
        let audit = audit_markup_text(&"A readable sentence. ".repeat(20), Some("c2.xhtml".into()));
        assert!(audit.has_missing_chapter());
        assert_eq!(audit.readiness_score, 0.0);
    }

    #[test]
    fn unknown_code_images_are_reported_even_in_long_text() {
        let source = format!(
            "<p>{}</p><pre>f(<img src='a.png'>)</pre>",
            "text ".repeat(300)
        );
        let doc = from_html(&source);
        let audit = doc.metadata.audit.unwrap();
        assert!(audit.ocr_recommended);
        assert!(
            audit
                .warnings
                .iter()
                .any(|warning| warning.code == "code_image_unread")
        );
        assert!(
            !from_html("<pre>a<img alt='∪' src='union.png'>b</pre>")
                .metadata
                .audit
                .unwrap()
                .ocr_recommended
        );
    }

    #[test]
    fn quoted_headings_are_content_not_document_sections() {
        let doc = from_html(
            "<h1>Chapter</h1><blockquote><h1>Quoted</h1><p>Inside</p></blockquote><p>After</p>",
        );
        let blocks = &doc.pages[0].blocks;
        assert_eq!(blocks[1].text, "Quoted");
        assert_eq!(blocks[3].text, "After");
        assert!(
            blocks
                .iter()
                .all(|b| b.section_title.as_deref() == Some("Chapter"))
        );
        assert_eq!(doc.metadata.table_of_contents.len(), 1);
    }

    #[test]
    fn markup_blocks_carry_their_kind_and_section_path() {
        let document = from_html(BOOK);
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
        let document = from_html(markdown);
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
            let document = from_html(markdown);
            let audit = document.metadata.audit.unwrap();
            audit.warnings[0].code.clone()
        };
        assert_eq!(warnings(damaged.as_str()), "document_encoding");
        assert_eq!(warnings("Enable JavaScript."), "document_little_text");
    }

    #[test]
    fn markup_chunks_follow_the_sections_of_the_book() {
        let document = from_html(BOOK);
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
