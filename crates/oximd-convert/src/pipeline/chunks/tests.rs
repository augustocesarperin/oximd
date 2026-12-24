use super::*;
use crate::pipeline::structured_output::export_document_json;
use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, ContinuationSource, DEFAULT_CHUNK_MAX_TOKENS,
    DocumentAudit, MathKind, Mode, OcrBackend, OcrMode, PageAudit, StructuredBlockOut,
    StructuredImageOut, StructuredLineOut, StructuredMetadataOut, StructuredPageOut,
    StructuredTableOut, TableType,
};
use serde_json::{Value, json};

fn paragraph(id: &str, page: usize, path: &[&str], text: &str) -> StructuredBlockOut {
    StructuredBlockOut {
        id: id.to_string(),
        page,
        block: 1,
        kind: BlockKind::Paragraph,
        text: text.to_string(),
        lines: vec![],
        heading_level: None,
        heading_line_count: 0,
        bbox: None,
        table: None,
        section_path: Some(path.iter().map(|title| title.to_string()).collect()),
        section_title: path.last().map(|title| title.to_string()),
        section_level: Some(path.len()),
        semantic_role: None,
        heading_source: None,
        continuation_sources: Vec::new(),
    }
}

fn block(kind: BlockKind, id: &str, path: &[&str], text: &str) -> StructuredBlockOut {
    StructuredBlockOut {
        kind,
        ..paragraph(id, 1, path, text)
    }
}

fn heading(id: &str, path: &[&str]) -> StructuredBlockOut {
    StructuredBlockOut {
        heading_level: Some(path.len()),
        heading_line_count: 1,
        ..block(
            BlockKind::Heading,
            id,
            path,
            path.last().copied().unwrap_or_default(),
        )
    }
}

fn table_at(id: &str, page: usize, bbox: [f64; 4], rows: &[&[&str]]) -> StructuredBlockOut {
    let cells = |row: &&[&str]| row.iter().map(|cell| cell.to_string()).collect();
    StructuredBlockOut {
        kind: BlockKind::Table,
        bbox: Some(bbox.to_vec()),
        table: Some(StructuredTableOut {
            grid: rows.iter().map(cells).collect(),
            table_type: Some(TableType::Ruled),
            score: 0.95,
        }),
        ..paragraph(id, page, &["Instruction Timings"], "table")
    }
}

fn page_of(page: usize, blocks: Vec<StructuredBlockOut>) -> StructuredPageOut {
    StructuredPageOut {
        images: Vec::new(),
        page,
        body_size: 11.0,
        text: String::new(),
        blocks,
    }
}

fn document_of(blocks: Vec<StructuredBlockOut>) -> StructuredDocumentOut {
    StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            mode: Mode::Standard,
            ocr_mode: OcrMode::Off,
            ocr_backend: OcrBackend::Auto,
            audit: DocumentAudit::default(),
            table_of_contents: Vec::new(),
        },
        pages: vec![page_of(1, blocks)],
    }
}

fn chunks_within(max_tokens: usize, blocks: Vec<StructuredBlockOut>) -> Vec<Value> {
    chunks_of(&document_of(blocks), max_tokens)
}

fn chunks_of(document: &StructuredDocumentOut, max_tokens: usize) -> Vec<Value> {
    let chunks = serde_json::to_value(build_chunks(document, max_tokens)).expect("json");
    chunks["chunks"].as_array().expect("chunks").clone()
}

fn chunks_by_default(blocks: Vec<StructuredBlockOut>) -> Vec<Value> {
    chunks_within(DEFAULT_CHUNK_MAX_TOKENS, blocks)
}

fn text_of(chunk: &Value) -> &str {
    chunk["text"].as_str().expect("text")
}

fn tokens_of(chunk: &Value) -> u64 {
    chunk["token_estimate"].as_u64().expect("tokens")
}

#[test]
fn a_picture_is_named_in_the_json_and_in_the_chunk_of_its_caption() {
    let mut document = document_of(vec![block(
        BlockKind::Caption,
        "p1-b1",
        &[],
        "Figure 1. A plot.",
    )]);
    document.pages[0].images = vec![StructuredImageOut {
        path: "plot.png".into(),
        bbox: (5., 10., 50., 60.),
        caption_id: Some("p1-b1".into()),
    }];
    let exported = export_document_json(&document).expect("json");
    let exported: Value = serde_json::from_str(&exported).expect("json");
    assert_eq!(exported["schema_version"], "oximd.structured.v2");
    assert_eq!(exported["metadata"]["page_count"], 1);
    assert_eq!(exported["pages"][0]["images"][0]["path"], "plot.png");
    assert_eq!(exported["pages"][0]["blocks"][0]["id"], "p1-b1");

    let chunks = build_chunks(&document, DEFAULT_CHUNK_MAX_TOKENS);
    assert_eq!(chunks.schema_version, "oximd.chunks.v2");
    assert_eq!(chunks.chunks[0].chunk_id, "chunk-0001");
    assert_eq!(chunks.chunks[0].text, "*Figure 1. A plot.*");
    assert_eq!(chunks.chunks[0].image_paths, ["plot.png"]);
}

#[test]
fn a_chunk_carries_the_warnings_of_its_pages_but_not_the_notes() {
    let warning = |code: &str, severity| AuditWarning {
        code: code.to_string(),
        severity,
        message: String::new(),
        page: Some(1),
    };
    let mut document = document_of(vec![paragraph("p1-b1", 1, &["Alpha"], "Some text.")]);
    document.pages.push(page_of(
        2,
        vec![paragraph("p2-b1", 2, &["Beta"], "More text.")],
    ));
    document.metadata.audit.pages = vec![
        PageAudit {
            page: 1,
            warnings: vec![
                warning("navigation_omitted", AuditSeverity::Info),
                warning("encoding_suspect", AuditSeverity::Warning),
            ],
            ..Default::default()
        },
        PageAudit {
            page: 2,
            ..Default::default()
        },
    ];
    let chunks = chunks_of(&document, DEFAULT_CHUNK_MAX_TOKENS);
    assert_eq!(chunks[0]["warnings"], json!(["encoding_suspect"]));
    assert!(chunks[1].get("warnings").is_none());
}

#[test]
fn text_a_table_and_a_heading_become_markdown_chunks() {
    let chunks = chunks_by_default(vec![
        heading("p1-b1", &["Chapter 1"]),
        paragraph("p1-b2", 1, &["Chapter 1"], "Hello world"),
        table_at(
            "p1-b3",
            1,
            [10., 20., 50., 80.],
            &[&["Name", "Value"], &["Latency", "Fast"]],
        ),
    ]);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0]["kind"], "section_text");
    assert_eq!(chunks[0]["heading_path"], json!(["Chapter 1"]));
    assert_eq!(chunks[0]["block_ids"], json!(["p1-b1", "p1-b2"]));
    assert_eq!(text_of(&chunks[0]), "# Chapter 1\n\nHello world");
    assert_eq!(chunks[1]["kind"], "table");
    assert!(text_of(&chunks[1]).starts_with("| Name | Value |\n"));
}

#[test]
fn small_pieces_join_the_text_beside_them() {
    let body = "Body prose for the section that should hold its caption and a tiny command.";
    let chunks = chunks_by_default(vec![
        paragraph("p1-b1", 1, &["Host"], "Short."),
        paragraph("p1-b2", 1, &["Host", "Inner"], body),
        block(
            BlockKind::Caption,
            "p1-b3",
            &["Host", "Inner"],
            "Figure 1. Tiny",
        ),
        block(BlockKind::Code, "p1-b4", &["Host", "Inner"], "ssh"),
    ]);
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        text_of(&chunks[0]),
        format!("Short.\n\n{body}\n\n*Figure 1. Tiny*\n\n```\nssh\n```")
    );
}

#[test]
fn paragraphs_that_do_not_fit_together_stay_apart_and_long_ones_are_split() {
    let sentence = "Alpha beta gamma delta epsilon zeta eta theta iota kappa.";
    let chunks = chunks_within(
        6,
        vec![
            paragraph("p1-b1", 1, &["Section"], "One two three four"),
            paragraph("p1-b2", 1, &["Section"], "Five six seven eight"),
            paragraph("p1-b3", 1, &["Section"], sentence),
        ],
    );
    let texts: Vec<&str> = chunks.iter().map(text_of).collect();
    assert_eq!(
        texts,
        [
            "One two three four",
            "Five six seven eight",
            "Alpha beta gamma delta",
            "epsilon zeta eta theta iota",
            "kappa."
        ]
    );
    assert!(chunks.iter().all(|chunk| tokens_of(chunk) <= 6));
    assert_eq!(chunks[4]["block_ids"], json!(["p1-b3"]));
}

#[test]
fn an_overlong_sentence_is_cut_between_words() {
    let text = format!("Short one. {}end.", "word ".repeat(60));
    let chunks = chunks_within(20, vec![paragraph("p1-b1", 1, &["Only"], &text)]);
    assert!(chunks.len() > 2);
    assert!(chunks.iter().all(|chunk| tokens_of(chunk) <= 20));
    let joined: Vec<&str> = chunks.iter().map(text_of).collect();
    assert_eq!(joined.join(" "), text);
}

#[test]
fn a_script_without_spaces_is_counted_by_letter_and_cut_at_its_full_stops() {
    let sentence = "\u{6587}\u{5b57}".repeat(10) + "\u{3002}";
    let chunks = chunks_within(50, vec![paragraph("p1-b1", 1, &[], &sentence.repeat(5))]);
    let texts: Vec<&str> = chunks.iter().map(text_of).collect();
    assert_eq!(
        texts,
        [sentence.repeat(2), sentence.repeat(2), sentence.clone()]
    );
    assert_eq!(tokens_of(&chunks[0]), 42);
}

#[test]
fn a_long_table_repeats_its_header_in_every_chunk() {
    let rows: Vec<[String; 2]> = (0..40)
        .map(|row| [format!("row{row}"), format!("val{row}")])
        .collect();
    let rows: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| row.iter().map(String::as_str).collect())
        .collect();
    let mut grid: Vec<&[&str]> = vec![&["ColA", "ColB"]];
    grid.extend(rows.iter().map(Vec::as_slice));
    let chunks = chunks_within(40, vec![table_at("p1-t1", 1, [10., 20., 50., 80.], &grid)]);
    assert!(chunks.len() > 2);
    let mut seen = Vec::new();
    for chunk in &chunks {
        let lines: Vec<&str> = text_of(chunk).lines().collect();
        assert_eq!(lines[0], "| ColA | ColB |");
        assert!(tokens_of(chunk) <= 40, "{chunk}");
        seen.extend(lines[2..].iter().map(|line| line.to_string()));
    }
    let expected: Vec<String> = (0..40)
        .map(|row| format!("| row{row} | val{row} |"))
        .collect();
    assert_eq!(seen, expected);
}

#[test]
fn a_long_listing_is_cut_between_lines_and_a_longer_line_is_flagged() {
    let source: Vec<String> = (0..23)
        .map(|row| format!("    print({row}, 'value')"))
        .collect();
    let source = source.join("\n");
    let chunks = chunks_within(
        48,
        vec![block(BlockKind::Code, "p1-b1", &["Code"], &source)],
    );
    assert!(chunks.len() > 1);
    let parts: Vec<&str> = chunks
        .iter()
        .map(|chunk| {
            assert!(tokens_of(chunk) <= 48, "{chunk}");
            let text = text_of(chunk).strip_prefix("```\n").expect("open");
            text.strip_suffix("\n```").expect("closed")
        })
        .collect();
    assert_eq!(parts.join("\n"), source);

    let line = "x".repeat(400);
    let chunks = chunks_within(48, vec![block(BlockKind::Code, "p1-b1", &["Code"], &line)]);
    assert_eq!(text_of(&chunks[0]), format!("```\n{line}\n```"));
    assert_eq!(chunks[0]["warnings"], json!(["chunk_over_budget"]));
}

#[test]
fn code_with_backtick_fences_inside_gets_a_longer_fence() {
    let source = "Write\n```\nfn main() {}\n```\nin a doc.";
    let chunks = chunks_by_default(vec![block(BlockKind::Code, "p1-b1", &["Code"], source)]);
    assert_eq!(text_of(&chunks[0]), format!("````\n{source}\n````"));
}

#[test]
fn a_chunk_shows_the_formula_instead_of_its_flattened_indices() {
    let mut formula = block(
        BlockKind::Math,
        "p1-b1",
        &[],
        "The result is\nA=\u{222b}0u f(x)dx\nas required.",
    );
    formula.lines = formula
        .text
        .lines()
        .map(|text| StructuredLineOut {
            text: text.into(),
            spans: Vec::new(),
            math_kind: text.starts_with("A=").then_some(MathKind::Display),
            math_tex: text
                .starts_with("A=")
                .then(|| r"A=\int_{0}^{u}f(x)dx".into()),
        })
        .collect();
    let chunks = chunks_by_default(vec![formula.clone()]);
    assert_eq!(
        text_of(&chunks[0]),
        "The result is\n$$A=\\int_{0}^{u}f(x)dx$$\nas required."
    );
    formula.text.push_str(" Additional text.");
    let chunks = chunks_by_default(vec![formula]);
    assert!(text_of(&chunks[0]).ends_with("Additional text."));
}

#[test]
fn a_passage_joined_over_a_page_break_cites_both_pages_once() {
    let mut first = paragraph("p6-b17", 6, &[], "The end of a sentence on the next page.");
    first.continuation_sources.push(ContinuationSource {
        page: 7,
        block_id: "p7-b3".into(),
    });
    first.bbox = Some(vec![45., 650., 514., 705.]);
    let note = StructuredBlockOut {
        kind: BlockKind::Footnote,
        ..paragraph("note", 6, &[], "1. Reference.")
    };
    let mut tail = paragraph("p7-b3", 7, &[], "More text from the same block.");
    tail.bbox = Some(vec![32., 50., 270., 86.]);
    let mut document = document_of(vec![first, note]);
    document.pages.push(page_of(7, vec![tail]));

    let chunks = chunks_of(&document, DEFAULT_CHUNK_MAX_TOKENS);
    assert_eq!(chunks[0]["page_start"], 6);
    assert_eq!(chunks[0]["page_end"], 7);
    for chunk in &chunks {
        let ids = chunk["block_ids"].as_array().expect("ids");
        assert!(ids.iter().filter(|id| **id == "p7-b3").count() <= 1);
    }
    assert_eq!(
        chunks[0]["page_bboxes"],
        json!([
            {"page": 6, "bbox": [45.0, 650.0, 514.0, 705.0]},
            {"page": 7, "bbox": [32.0, 50.0, 270.0, 86.0]}
        ])
    );
}

#[test]
fn a_long_list_is_cut_between_items_and_keeps_its_continuation() {
    let list = "- First step.\n- Send the data to the server for validation.";
    let chunks = chunks_within(11, vec![block(BlockKind::List, "p1-b1", &[], list)]);
    let texts: Vec<&str> = chunks.iter().map(text_of).collect();
    assert_eq!(texts.join("\n"), list);
    assert_eq!(texts.len(), 2);
}

#[test]
fn a_chapter_label_and_title_travel_with_the_text_below_them() {
    let body = "Channels pass values between goroutines that run at once. ".repeat(12);
    let chunks = chunks_by_default(vec![
        heading("p1-b1", &["CHAPTER 2"]),
        heading("p1-b2", &["Modeling Your Code"]),
        paragraph("p1-b3", 1, &["Modeling Your Code"], &body),
    ]);
    assert_eq!(chunks.len(), 1);
    assert!(text_of(&chunks[0]).starts_with("# CHAPTER 2\n\n# Modeling Your Code\n\nChannels"));
}

#[test]
fn a_short_paragraph_is_not_filed_as_code() {
    let code = "let total = items.iter().sum::<u32>();\n".repeat(6);
    let chunks = chunks_by_default(vec![
        paragraph("p1-b1", 1, &["Alpha"], "A short note before the listing."),
        block(BlockKind::Code, "p1-b2", &["Alpha"], &code),
    ]);
    let kinds: Vec<&Value> = chunks.iter().map(|chunk| &chunk["kind"]).collect();
    assert_eq!(kinds, ["section_text", "code"]);
}

#[test]
fn a_short_section_tail_is_not_filed_under_the_next_sibling_section() {
    let long_body = "Measured words fill this section so it stands alone. ".repeat(30);
    let chunks = chunks_within(
        400,
        vec![
            paragraph("p1-b1", 1, &["Alpha"], &long_body),
            paragraph("p1-b2", 1, &["Alpha"], "A short closing remark."),
            paragraph("p1-b3", 1, &["Beta"], &long_body),
        ],
    );
    let of_the_tail = chunks
        .iter()
        .find(|chunk| text_of(chunk).contains("A short closing remark."))
        .expect("the tail");
    assert_eq!(of_the_tail["heading_path"], json!(["Alpha"]));
}

#[test]
fn a_long_section_does_not_end_in_a_tiny_chunk() {
    let text = "Measured words fill this paragraph to a steady size for packing. ".repeat(8);
    let mut blocks: Vec<StructuredBlockOut> = (1..=7)
        .map(|index| paragraph(&format!("p1-b{index}"), 1, &["Long"], &text))
        .collect();
    blocks.push(paragraph("p1-b8", 1, &["Long"], "A short closing remark."));
    let chunks = chunks_within(700, blocks);
    assert!(chunks.len() >= 2);
    for chunk in &chunks {
        assert!((100..=700).contains(&tokens_of(chunk)), "{chunk}");
    }
}

#[test]
fn contents_entries_are_left_out_of_chunks() {
    for text in [
        "1 Getting Started . . . . . . . . . . 15",
        "Preface ........ xi 1 Getting Started ........ 1 1.1 Installing the Tools ........ 4",
        "Part II\nMemory . . . . . . . 120\nThreads . . . . . . . 161",
        "........................ 23",
        "Chapter 4\u{2026}\u{2026}\u{2026} 88",
        "D case analysis. . . . .22 cell. . . . .422 data. . . . .83, 115 derived. . . . .19, 20",
    ] {
        let chunks = chunks_by_default(vec![paragraph("p1-b1", 1, &["Contents"], text)]);
        assert!(chunks.is_empty(), "{text}: {chunks:?}");
    }
}

#[test]
fn a_row_of_dots_inside_a_paragraph_does_not_hide_it_from_the_chunks() {
    for text in [
        "The scale runs from 7 .... 12 and every step doubles the load.",
        "Pick a value from 7 .... 12",
        "He paused.... then, in 1998, he left.",
        "Enter the amount you paid for the home improvement . . . . . . . . 1. ______",
        "In 2019 the team moved. It grew. It hired. It shipped. It learned. It slowed. It settled.",
    ] {
        let chunks = chunks_by_default(vec![paragraph("p1-b1", 1, &["Body"], text)]);
        assert_eq!(chunks.len(), 1, "{text}");
    }
}

const TIMINGS_HEAD: &[&str] = &["Instruction", "Operands", "Latency"];
const FOOT_OF_PAGE: [f64; 4] = [72.0, 500.0, 540.0, 760.0];
const TOP_OF_PAGE: [f64; 4] = [72.0, 60.0, 540.0, 200.0];

fn table_heads(blocks: Vec<StructuredBlockOut>) -> Vec<String> {
    chunks_by_default(blocks)
        .iter()
        .filter(|chunk| chunk["kind"] == "table")
        .flat_map(|chunk| text_of(chunk).split("\n\n"))
        .filter_map(|part| part.lines().next())
        .map(str::to_string)
        .collect()
}

#[test]
fn a_table_continued_on_the_next_page_keeps_its_header_in_the_chunks() {
    let first = table_at(
        "p1-t1",
        1,
        FOOT_OF_PAGE,
        &[TIMINGS_HEAD, &["ADD", "r,r", "1"], &["SUB", "r,r", "1"]],
    );
    let bare = table_at(
        "p2-t1",
        2,
        TOP_OF_PAGE,
        &[&["MUL", "r,r", "3"], &["DIV", "r,r", "20"]],
    );
    let repeated = table_at(
        "p2-t1",
        2,
        TOP_OF_PAGE,
        &[TIMINGS_HEAD, &["MUL", "r,r", "3"]],
    );
    for next in [bare, repeated] {
        assert_eq!(
            table_heads(vec![first.clone(), next]),
            ["| Instruction | Operands | Latency |"; 2]
        );
    }
}

#[test]
fn a_new_table_on_the_next_page_keeps_its_own_header() {
    let first = table_at(
        "p1-t1",
        1,
        FOOT_OF_PAGE,
        &[TIMINGS_HEAD, &["ADD", "r,r", "1"], &["SUB", "r,r", "1"]],
    );
    let new = table_at(
        "p2-t1",
        2,
        TOP_OF_PAGE,
        &[&["Register", "Width", "Bits"], &["RAX", "full", "64"]],
    );
    assert_eq!(
        table_heads(vec![first.clone(), new]),
        [
            "| Instruction | Operands | Latency |",
            "| Register | Width | Bits |"
        ]
    );

    let text = "The next table lists the memory operands, which take longer.";
    let after_text = table_at(
        "p2-t1",
        2,
        [72.0, 160.0, 540.0, 300.0],
        &[&["MOV", "r,m", "4"], &["LEA", "r,m", "1"]],
    );
    let between = paragraph("p2-b1", 2, &["Instruction Timings"], text);
    assert_eq!(
        table_heads(vec![first, between, after_text]),
        ["| Instruction | Operands | Latency |", "| MOV | r,m | 4 |"]
    );
}

#[test]
fn a_first_row_of_figures_is_not_carried_over_as_a_header() {
    let heads = table_heads(vec![
        table_at(
            "p1-t1",
            1,
            FOOT_OF_PAGE,
            &[&["RCL", "r,1", "1"], &["RCR", "r,1", "1"]],
        ),
        table_at(
            "p2-t1",
            2,
            TOP_OF_PAGE,
            &[&["ROL", "r,1", "1"], &["ROR", "r,1", "1"]],
        ),
    ]);
    assert_eq!(heads, ["| RCL | r,1 | 1 |", "| ROL | r,1 | 1 |"]);
}
