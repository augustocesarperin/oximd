use oximd_core::{
    AuditSeverity, BlockKind, DocumentAudit, EPUB_MISSING_CHAPTER, HIDDEN_TEXT, HeadingSource,
    LeftOutLine, Options, PageAudit, StructuredBlockOut, StructuredDocumentOut, StructuredLineOut,
    StructuredMetadataOut, StructuredPageOut, StructuredTableOut, TableType,
};
use oximd_markdown::{Block, render_blocks};

use super::structured_output::build_document_outline_from_structured_pages;
use crate::formats::MarkupDocument;
use crate::pipeline::audit::{audit_warning, warnings_of};
use crate::pipeline::text_signals::detect_encoding_issues;

const LITTLE_TEXT_CHARS: usize = 200;

pub(crate) fn structured_document(
    source: MarkupDocument,
    options: &Options,
) -> StructuredDocumentOut {
    let missing = source.incomplete_notice();
    let pages = if source.pages.is_empty() {
        vec![(1, source.chapters.into_iter().flatten().collect())]
    } else {
        source.pages.into_iter().zip(source.chapters).collect()
    };
    structured_pages(pages, missing, source.hidden, options)
}

fn structured_pages(
    source: Vec<(usize, Vec<Block>)>,
    missing: Option<String>,
    hidden: Vec<LeftOutLine>,
    options: &Options,
) -> StructuredDocumentOut {
    let mut sections = Vec::new();
    let mut pages = Vec::with_capacity(source.len());
    for (page, source) in source {
        let mut blocks = Vec::new();
        append_blocks(source, page, &mut sections, &mut blocks, false);
        let texts = blocks
            .iter()
            .map(|block: &StructuredBlockOut| block.text.as_str());
        pages.push(StructuredPageOut {
            images: Vec::new(),
            page,
            body_size: 0.0,
            text: texts.collect::<Vec<_>>().join("\n\n"),
            blocks,
        });
    }
    StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: pages.len(),
            mode: options.mode,
            ocr_mode: options.ocr_mode,
            ocr_backend: options.ocr_backend,
            audit: audit_pages(&pages, missing, hidden),
            table_of_contents: build_document_outline_from_structured_pages(&pages),
        },
        pages,
    }
}

fn audit_pages(
    pages: &[StructuredPageOut],
    missing: Option<String>,
    hidden: Vec<LeftOutLine>,
) -> DocumentAudit {
    let texts = pages.iter().map(|page| page.text.as_str());
    let mut audit = audit_markup_text(&texts.collect::<Vec<_>>().join("\n\n"), missing);
    if pages.len() > 1 {
        audit.pages = pages
            .iter()
            .map(|page| PageAudit {
                page: page.page,
                text_chars: page.text.chars().count(),
                suspicious_encoding: detect_encoding_issues(&page.text),
                ..PageAudit::default()
            })
            .collect();
    }
    audit.warnings.extend(hidden.into_iter().map(|line| {
        let message = format!("Text that a reader cannot see was left out: {}", line.text);
        audit_warning(HIDDEN_TEXT, AuditSeverity::Info, message, Some(line.page))
    }));
    audit
}

fn audit_markup_text(text: &str, missing: Option<String>) -> DocumentAudit {
    let text_chars = text.chars().count();
    let suspicious_encoding = detect_encoding_issues(text);
    let has_unread_code = text.contains("⟦image:");
    let missing = missing
        .map(|message| audit_warning(EPUB_MISSING_CHAPTER, AuditSeverity::Critical, message, None));
    let doubts = warnings_of(
        [
            (
                has_unread_code,
                "code_image_unread",
                AuditSeverity::Warning,
                "Code contains images with no usable text; their positions are marked in the output.",
            ),
            (
                suspicious_encoding,
                "document_encoding",
                AuditSeverity::Warning,
                "Letters were lost: the text holds replacement or control characters.",
            ),
            (
                text_chars < LITTLE_TEXT_CHARS,
                "document_little_text",
                AuditSeverity::Warning,
                "Almost no text was found; a page built by scripts saves without its content.",
            ),
        ],
        None,
    );
    let warnings: Vec<_> = missing.into_iter().chain(doubts).collect();
    DocumentAudit {
        ocr_recommended: has_unread_code,
        pages_requiring_attention: if warnings.is_empty() { vec![] } else { vec![1] },
        warnings,
        pages: vec![PageAudit {
            page: 1,
            text_chars,
            suspicious_encoding,
            ..PageAudit::default()
        }],
        ..DocumentAudit::default()
    }
}

fn block(
    (page, index): (usize, usize),
    kind: BlockKind,
    lines: Vec<String>,
    sections: &[(usize, String)],
) -> StructuredBlockOut {
    let path: Vec<String> = sections.iter().map(|(_, title)| title.clone()).collect();
    StructuredBlockOut {
        id: format!("p{page}-b{index}"),
        continuation_sources: Vec::new(),
        page,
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
    }
}

fn append_blocks(
    source: Vec<Block>,
    page: usize,
    sections: &mut Vec<(usize, String)>,
    blocks: &mut Vec<StructuredBlockOut>,
    nested: bool,
) {
    for item in source {
        let index = (page, blocks.len() + 1);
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
                record.heading_source = Some(HeadingSource::Markup);
                record
            }
            Block::Code { text, .. } => block(index, BlockKind::Code, lines(&text), sections),
            Block::Table(grid) => {
                let rows = grid.iter().map(|row| row.join(" | ")).collect();
                let mut record = block(index, BlockKind::Table, rows, sections);
                record.table = Some(StructuredTableOut {
                    grid,
                    table_type: Some(TableType::Markdown),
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
                append_blocks(inner, page, sections, blocks, true);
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

    use oximd_core::{DEFAULT_CHUNK_MAX_TOKENS, LeftOutReason};

    use crate::formats::html::page_blocks;
    use crate::pipeline::compile::chunks::build_chunks;
    use crate::pipeline::compile::structured_output::export_document_json;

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
        let blocks = page_blocks(html, false, "page.html", false, &mut |_, _| None);
        structured_pages(vec![(1, blocks)], None, Vec::new(), &Options::default())
    }

    #[test]
    fn good_text_cannot_compensate_for_a_missing_chapter() {
        let audit = audit_markup_text(&"A readable sentence. ".repeat(20), Some("c2.xhtml".into()));
        assert!(audit.warns_of(EPUB_MISSING_CHAPTER));
    }

    #[test]
    fn unknown_code_images_are_reported_even_in_long_text() {
        let source = format!(
            "<p>{}</p><pre>f(<img src='a.png'>)</pre>",
            "text ".repeat(300)
        );
        let doc = from_html(&source);
        let audit = doc.metadata.audit;
        assert!(audit.ocr_recommended);
        assert!(audit.warns_of("code_image_unread"));
        assert!(
            !from_html("<pre>a<img alt='∪' src='union.png'>b</pre>")
                .metadata
                .audit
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

    #[test]
    fn a_page_with_lost_letters_or_almost_no_text_is_to_be_reviewed() {
        let damaged = "A programa\u{fffd}\u{fffd}o \u{e9} r\u{fffd}pida. ".repeat(20);
        let warnings = |markdown: &str| from_html(markdown).metadata.audit.warnings;
        assert_eq!(warnings(&damaged)[0].code, "document_encoding");
        assert_eq!(
            warnings("Enable JavaScript.")[0].code,
            "document_little_text"
        );
        assert!(warnings(&BOOK.repeat(3)).is_empty());
    }

    #[test]
    fn slides_are_pages_and_the_sections_go_on_from_one_to_the_next() {
        let slide = |title: &str, text: &str| {
            let heading = Block::Heading {
                level: 2,
                text: title.to_owned(),
            };
            vec![heading, Block::Paragraph(text.to_owned())]
        };
        let hidden = LeftOutLine {
            page: 4,
            text: "secret".to_owned(),
            reason: LeftOutReason::Hidden,
        };
        let source = MarkupDocument {
            chapters: vec![
                slide("Plan", "What we do."),
                vec![Block::Rule],
                slide("End", "Bye."),
            ],
            pages: vec![1, 2, 4],
            hidden: vec![hidden],
            ..MarkupDocument::default()
        };
        let document = structured_document(source, &Options::default());
        assert_eq!(document.metadata.page_count, 3);
        let ids: Vec<&str> = document.pages[2]
            .blocks
            .iter()
            .map(|block| block.id.as_str())
            .collect();
        assert_eq!(ids, ["p4-b1", "p4-b2"]);
        assert_eq!(document.pages[2].page, 4);
        assert_eq!(document.metadata.audit.pages.len(), 3);
        assert!(document.metadata.audit.warns_of(HIDDEN_TEXT));
        assert_eq!(document.metadata.table_of_contents[1].title, "End");
    }

    #[test]
    fn markup_chunks_follow_the_sections_of_the_book() {
        let document = from_html(BOOK);
        let chunks = build_chunks(&document, DEFAULT_CHUNK_MAX_TOKENS).chunks;
        let paths: Vec<String> = chunks
            .iter()
            .map(|chunk| chunk.heading_path.join(" > "))
            .collect();
        assert!(
            paths.iter().any(|path| path.contains("Patterns")),
            "{paths:?}"
        );
        let json = export_document_json(&document).unwrap();
        assert!(json.contains("\"schema_version\":\"oximd.structured.v2\""));
    }
}
