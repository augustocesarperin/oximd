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
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        }],
        bbox: None,
        table_grid: Some(vec![vec!["A".to_string(), "B".to_string()]]),
        table_type: Some("grid".to_string()),
        table_score: 0.95,
        semantic_role: None,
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
            semantic_role: None,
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
            semantic_role: None,
        },
    ]];

    let (body, headings) = build_document_profile_from_structured_records(&pages, &[11.0], 3);
    assert_eq!(body, 18.0);
    assert!(headings.is_empty());
}

fn sized_block(text: &str, size: f64) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index: 0,
        text: text.to_string(),
        raw_lines: vec![text.to_string()],
        line_sizes: vec![size],
        lines: Vec::new(),
        bbox: None,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

fn page(heading: (&str, f64)) -> Vec<StructuredBlockRecord> {
    vec![
        sized_block(heading.0, heading.1),
        sized_block(&"body text ".repeat(40), 10.0),
    ]
}

#[test]
fn nearby_sizes_are_one_heading_style() {
    let pages = vec![
        page(("Chapter One", 18.0)),
        page(("First section", 13.5)),
        page(("Chapter Two", 18.0)),
        page(("Second section", 14.0)),
    ];
    let (body, headings) = build_document_profile_from_structured_records(&pages, &[10.0], 3);
    assert_eq!(body, 10.0);
    assert_eq!(headings.len(), 2);
    assert_eq!(headings[0], 18.0);
    assert!((13.5..=14.0).contains(&headings[1]));
}

#[test]
fn a_size_used_on_one_page_ranks_no_heading_level() {
    let pages = vec![
        page(("The Book Title", 40.0)),
        page(("Chapter One", 30.0)),
        page(("Chapter Two", 30.0)),
    ];
    let (_, headings) = build_document_profile_from_structured_records(&pages, &[10.0], 3);
    assert_eq!(headings, vec![30.0]);
}
