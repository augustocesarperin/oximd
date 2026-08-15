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
