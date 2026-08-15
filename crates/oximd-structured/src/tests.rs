use super::*;
use oximd_core::{
    AuditSeverity, AuditWarning, DocumentAudit, PageAudit, PageRoutingKindOut,
    PageRoutingProfileOut, StructuredBlockOut, StructuredDocumentOut, StructuredLineOut,
    StructuredMetadataOut, StructuredOutlineEntryOut, StructuredPageOut, StructuredSpanOut,
    TextSpacingAudit,
};
use serde_json::Value;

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
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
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
                        bbox: None,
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
                semantic_role: Some("body".to_string()),
                heading_source: None,
                region: None,
            }],
        }],
    };

    let (json_text, chunks_text) = export_structured_document(&document).expect("export");
    let json_value: Value = serde_json::from_str(&json_text).expect("json value");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    assert_eq!(
        json_value["schema_version"].as_str(),
        Some(STRUCTURED_DOCUMENT_SCHEMA_VERSION)
    );
    assert_eq!(json_value["metadata"]["page_count"].as_u64(), Some(1));
    assert!(json_value["pages"][0]["blocks"].is_array());
    assert_eq!(
        json_value["pages"][0]["blocks"][0]["semantic_role"].as_str(),
        Some("body")
    );
    assert_eq!(
        chunk_value["schema_version"].as_str(),
        Some(AI_CHUNKS_SCHEMA_VERSION)
    );
    assert_eq!(chunk_value["chunk_count"].as_u64(), Some(1));
    assert_eq!(
        chunk_value["chunks"][0]["block_ids"][0].as_str(),
        Some("p1-b1")
    );
}

#[test]
fn export_structured_document_ai_rag_mode_compacts_payload() {
    let document = StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            header: None,
            footer: None,
            profile: "quality".to_string(),
            ocr_mode: "off".to_string(),
            ocr_backend: "auto".to_string(),
            preview_only: false,
            audit: Some(DocumentAudit {
                confidence: 0.91,
                readiness_score: 0.0,
                furniture_blocks: 0,
                pages_requiring_attention: vec![],
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                ocr_recommended: false,
                warnings: vec![AuditWarning {
                    code: "heading_recovered".to_string(),
                    severity: AuditSeverity::Info,
                    message: "Recovered heading context.".to_string(),
                    page: Some(1),
                }],
                recommendations: vec![],
                pages: vec![],
                page_router: None,
                table_honesty: None,
                outline_applied: false,
                struct_tree_used: false,
                text_coverage: None,
            }),
            document_routing: None,
            table_of_contents: vec![StructuredOutlineEntryOut {
                id: "p1-b1".to_string(),
                title: "Chapter 1".to_string(),
                heading_level: 1,
                page: 1,
                block: 1,
                bbox: None,
            }],
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "Chapter 1\n\nHello world".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "heading".to_string(),
                    text: "Chapter 1".to_string(),
                    lines: vec![],
                    heading_level: Some(1),
                    heading_line_count: 1,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Chapter 1".to_string()]),
                    section_title: Some("Chapter 1".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: "paragraph".to_string(),
                    text: "Hello world".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Chapter 1".to_string()]),
                    section_title: Some("Chapter 1".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
            ],
        }],
    };

    let (json_text, chunks_text) =
        export_structured_document_with_chunk_options(&document, 4096, 700, true).expect("export");
    let json_value: Value = serde_json::from_str(&json_text).expect("json value");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    assert_eq!(
        json_value["metadata"]["table_of_contents"][0]["title"].as_str(),
        Some("Chapter 1")
    );
    assert_eq!(
        chunk_value["schema_version"].as_str(),
        Some(AI_RAG_SCHEMA_VERSION)
    );
    assert_eq!(chunk_value["document_type"].as_str(), Some("ai_rag_chunks"));
    assert_eq!(chunk_value["source"]["page_count"].as_u64(), Some(1));
    assert_eq!(
        chunk_value["source"]["processing_state"].as_str(),
        Some("ready_for_rag")
    );
    assert_eq!(
        chunk_value["chunks"][0]["context"].as_str(),
        Some("Section: Chapter 1")
    );
    assert_eq!(
        chunk_value["chunks"][0]["block_ids"][0].as_str(),
        Some("p1-b1")
    );
    assert_eq!(
        chunk_value["chunks"][0]["block_ids"][1].as_str(),
        Some("p1-b2")
    );
    assert_eq!(
        chunk_value["chunks"][0]["answer_text"].as_str(),
        Some("Hello world")
    );
    assert_eq!(
        chunk_value["chunks"][0]["dense_text"].as_str(),
        Some("Section: Chapter 1\n\nHello world")
    );
    assert!(chunk_value["chunks"][0].get("markdown").is_none());
    assert!(
        chunk_value["chunks"][0]["answer_token_estimate"]
            .as_u64()
            .is_some()
    );
    assert!(
        chunk_value["chunks"][0]["dense_token_estimate"]
            .as_u64()
            .is_some()
    );
}

#[test]
fn export_structured_document_ai_rag_marks_ocr_only_payload() {
    let document = StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            header: None,
            footer: None,
            profile: "quality".to_string(),
            ocr_mode: "off".to_string(),
            ocr_backend: "auto".to_string(),
            preview_only: false,
            audit: Some(DocumentAudit {
                confidence: 0.31,
                readiness_score: 0.0,
                furniture_blocks: 0,
                pages_requiring_attention: vec![1],
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                ocr_recommended: true,
                warnings: vec![
                    AuditWarning {
                        code: "document_ocr_recommended".to_string(),
                        severity: AuditSeverity::Critical,
                        message: "OCR recommended.".to_string(),
                        page: None,
                    },
                    AuditWarning {
                        code: "needs_ocr".to_string(),
                        severity: AuditSeverity::Critical,
                        message: "Needs OCR fallback.".to_string(),
                        page: None,
                    },
                ],
                recommendations: vec!["Route through OCR before indexing.".to_string()],
                pages: vec![PageAudit {
                    page: 1,
                    confidence: 0.31,
                    text_chars: 0,
                    text_density: 0.0,
                    alpha_ratio: 0.0,
                    whitespace_ratio: 1.0,
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    suspicious_columns: false,
                    needs_ocr: true,
                    spacing: TextSpacingAudit::default(),
                    classifier: oximd_core::PageClassifierSignals::default(),
                    warnings: Vec::new(),
                    recommendations: Vec::new(),
                }],
                page_router: None,
                table_honesty: None,
                outline_applied: false,
                struct_tree_used: false,
                text_coverage: None,
            }),
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: String::new(),
            blocks: Vec::new(),
        }],
    };

    let (_json_text, chunks_text) =
        export_structured_document_with_chunk_options(&document, 4096, 700, true).expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");

    assert_eq!(chunk_value["chunk_count"].as_u64(), Some(0));
    assert_eq!(
        chunk_value["source"]["processing_state"].as_str(),
        Some("needs_ocr")
    );
    assert!(
        chunk_value["source"]["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .any(|code| code.as_str() == Some("needs_ocr"))
    );
    assert!(
        chunk_value["source"]["recommended_next_steps"]
            .as_array()
            .expect("steps")
            .iter()
            .any(|step| step.as_str().unwrap_or_default().contains("OCR or route"))
    );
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
                readiness_score: 0.0,
                furniture_blocks: 0,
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
                    spacing: TextSpacingAudit::default(),
                    classifier: oximd_core::PageClassifierSignals::default(),
                    warnings: vec![AuditWarning {
                        code: "table_signal".to_string(),
                        severity: AuditSeverity::Info,
                        message: "Possible table".to_string(),
                        page: Some(1),
                    }],
                    recommendations: vec!["Inspect structured output.".to_string()],
                }],
                page_router: None,
                table_honesty: None,
                outline_applied: false,
                struct_tree_used: false,
                text_coverage: None,
            }),
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: vec![PageRoutingProfileOut {
                page: 1,
                kind: PageRoutingKindOut::NativeText,
                garbled_text: false,
                multi_column: false,
                table_heavy: true,
                code_heavy: false,
                likely_needs_ocr: false,
            }],
            page_router: None,
        },
        pages: vec![],
    };

    let (json_text, _chunks_text) = export_structured_document(&document).expect("export");
    assert!(json_text.contains("\"audit\":{"));
    assert!(json_text.contains("\"page_routing\":["));
    assert!(json_text.contains("\"confidence\":0.73"));
    assert!(json_text.contains("\"pages_requiring_attention\":[1]"));
    assert!(json_text.contains("\"suspicious_math\":true"));
    assert!(json_text.contains("\"spacing\":{"));
    assert!(json_text.contains("\"encoding_suspect\""));
    assert!(json_text.contains("\"Inspect structured output.\""));
}

#[test]
fn export_structured_document_groups_semantic_chunks() {
    let document = StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            header: None,
            footer: None,
            profile: "quality".to_string(),
            ocr_mode: "off".to_string(),
            ocr_backend: "auto".to_string(),
            preview_only: false,
            audit: Some(DocumentAudit {
                confidence: 0.88,
                readiness_score: 0.0,
                furniture_blocks: 0,
                pages_requiring_attention: vec![],
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                ocr_recommended: false,
                warnings: vec![],
                recommendations: vec![],
                pages: vec![PageAudit {
                    page: 1,
                    confidence: 0.88,
                    text_chars: 42,
                    text_density: 3.0,
                    alpha_ratio: 0.9,
                    whitespace_ratio: 0.1,
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    suspicious_columns: false,
                    needs_ocr: false,
                    spacing: TextSpacingAudit::default(),
                    classifier: oximd_core::PageClassifierSignals::default(),
                    warnings: vec![AuditWarning {
                        code: "table_signal".to_string(),
                        severity: AuditSeverity::Info,
                        message: "Possible table".to_string(),
                        page: Some(1),
                    }],
                    recommendations: vec![],
                }],
                page_router: None,
                table_honesty: None,
                outline_applied: false,
                struct_tree_used: false,
                text_coverage: None,
            }),
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "Chapter 1\n\nHello world".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "heading".to_string(),
                    text: "Chapter 1".to_string(),
                    lines: vec![StructuredLineOut {
                        text: "Chapter 1".to_string(),
                        spans: vec![StructuredSpanOut {
                            text: "Chapter 1".to_string(),
                            size: 16.0,
                            bold: true,
                            italic: false,
                            bbox: None,
                        }],
                        math_kind: None,
                        math_tex: None,
                    }],
                    heading_level: Some(1),
                    heading_line_count: 1,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Chapter 1".to_string()]),
                    section_title: Some("Chapter 1".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: "paragraph".to_string(),
                    text: "Hello world".to_string(),
                    lines: vec![StructuredLineOut {
                        text: "Hello world".to_string(),
                        spans: vec![StructuredSpanOut {
                            text: "Hello world".to_string(),
                            size: 11.0,
                            bold: false,
                            italic: false,
                            bbox: None,
                        }],
                        math_kind: None,
                        math_tex: None,
                    }],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Chapter 1".to_string()]),
                    section_title: Some("Chapter 1".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b3".to_string(),
                    page: 1,
                    block: 3,
                    kind: "paragraph".to_string(),
                    text: "Name Value".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: Some(StructuredTableOut {
                        grid: vec![
                            vec!["Name".to_string(), "Value".to_string()],
                            vec!["Latency".to_string(), "Fast".to_string()],
                        ],
                        table_type: Some("table".to_string()),
                        score: 0.93,
                    }),
                    section_path: Some(vec!["Chapter 1".to_string()]),
                    section_title: Some("Chapter 1".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
            ],
        }],
    };

    let (_json_text, chunks_text) = export_structured_document(&document).expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    let chunks = chunk_value["chunks"].as_array().expect("chunks array");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0]["kind"].as_str(), Some("section_text"));
    assert_eq!(chunks[0]["heading_path"][0].as_str(), Some("Chapter 1"));
    assert_eq!(
        chunks[0]["block_ids"].as_array().map(|ids| ids.len()),
        Some(2)
    );
    assert_eq!(chunks[1]["kind"].as_str(), Some("table"));
    assert_eq!(chunks[1]["warnings"][0].as_str(), Some("table_signal"));
    assert!(chunk_value["chunk_quality"].is_object());
    assert_eq!(
        chunk_value["chunk_quality"]["table_intact"].as_bool(),
        Some(true)
    );
    assert!(
        chunk_value["chunk_quality"]["size_compliance"]
            .as_f64()
            .is_some()
    );
}

#[test]
fn table_chunk_split_repeats_header_and_reports_quality() {
    let mut grid = vec![vec!["ColA".to_string(), "ColB".to_string()]];
    for i in 0..40 {
        grid.push(vec![format!("row{i}"), format!("val{i}")]);
    }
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
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "table".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-t1".to_string(),
                page: 1,
                block: 1,
                kind: "table".to_string(),
                text: "table".to_string(),
                lines: vec![],
                heading_level: None,
                heading_line_count: 0,
                bbox: None,
                table: Some(StructuredTableOut {
                    grid,
                    table_type: Some("table".to_string()),
                    score: 0.95,
                }),
                section_path: None,
                section_title: None,
                section_level: None,
                semantic_role: Some("body".to_string()),
                heading_source: None,
                region: Some("body".to_string()),
            }],
        }],
    };
    let (_json, chunks_text) =
        export_structured_document_with_chunk_options(&document, 180, 40, false).expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk json");
    let chunks = chunk_value["chunks"].as_array().expect("chunks");
    assert!(chunks.len() >= 2);
    for chunk in chunks {
        assert_eq!(chunk["kind"].as_str(), Some("table"));
        let md = chunk["markdown"].as_str().unwrap_or("");
        assert!(md.contains("| ColA | ColB |") || md.starts_with("| ColA"));
    }
    assert_eq!(
        chunk_value["chunk_quality"]["table_intact"].as_bool(),
        Some(true)
    );
    assert!(
        chunk_value["chunk_quality"]["table_chunk_count"]
            .as_u64()
            .unwrap_or(0)
            >= 2
    );
}

#[test]
fn absorb_undersized_section_text_into_neighbors() {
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
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Short.\n\nLong body text that should absorb the short neighbor chunk into a healthier size.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "Short.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["A".to_string()]),
                        section_title: Some("A".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Long body text that should absorb the short neighbor chunk into a healthier size. Repeat enough tokens for a meaningful section body after absorption of the tiny sibling.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["B".to_string()]),
                        section_title: Some("B".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
    let (_json, chunks_text) =
        export_structured_document_with_chunk_controls(&document, 3200, 700, false, true)
            .expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("json");
    let chunks = chunk_value["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 1);
    let text = chunks[0]["full_text"].as_str().unwrap_or("");
    assert!(text.contains("Short."));
    assert!(text.contains("Long body text"));
}

#[test]
fn fold_caption_and_micro_code_into_neighbors() {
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
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Body prose for the section that should host satellites.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "Body prose for the section that should host satellites and remain a healthy chunk after folding nearby caption and tiny code stubs into it for retrieval quality.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Host".to_string()]),
                        section_title: Some("Host".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "caption".to_string(),
                        text: "Figure 1. Tiny caption".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Host".to_string()]),
                        section_title: Some("Host".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("caption".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b3".to_string(),
                        page: 1,
                        block: 3,
                        kind: "code".to_string(),
                        text: "ssh".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Host".to_string()]),
                        section_title: Some("Host".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("code".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
    let (_json, chunks_text) =
        export_structured_document_with_chunk_controls(&document, 3200, 700, false, true)
            .expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("json");
    let chunks = chunk_value["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 1);
    let text = chunks[0]["full_text"].as_str().unwrap_or("");
    assert!(text.contains("Body prose"));
    assert!(text.contains("Figure 1"));
    assert!(text.contains("ssh"));
    assert!(
        chunk_value["chunk_quality"]["size_compliance"]
            .as_f64()
            .unwrap_or(0.0)
            >= 0.99
    );
}

#[test]
fn export_structured_document_respects_token_budget() {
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
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "One two three four\n\nFive six seven eight".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "One two three four".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Section".to_string()]),
                    section_title: Some("Section".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: "paragraph".to_string(),
                    text: "Five six seven eight".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Section".to_string()]),
                    section_title: Some("Section".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                },
            ],
        }],
    };

    let (_json_text, chunks_text) =
        export_structured_document_with_chunk_config(&document, 4096, 4).expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    let chunks = chunk_value["chunks"].as_array().expect("chunks array");
    assert!(chunks.len() >= 2);
    let block_ids: Vec<&str> = chunks
        .iter()
        .filter_map(|chunk| chunk["block_ids"][0].as_str())
        .collect();
    assert!(block_ids.contains(&"p1-b1"));
    assert!(block_ids.contains(&"p1-b2"));
    for chunk in chunks {
        let text = chunk["text"].as_str().expect("chunk text");
        assert!(text_within_chunk_budget(text, 4096, 4));
    }
}

#[test]
fn export_structured_document_splits_single_oversized_block() {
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
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "Alpha beta gamma delta epsilon zeta eta theta iota kappa.".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b1".to_string(),
                page: 1,
                block: 1,
                kind: "paragraph".to_string(),
                text: "Alpha beta gamma delta epsilon zeta eta theta iota kappa.".to_string(),
                lines: vec![],
                heading_level: None,
                heading_line_count: 0,
                bbox: None,
                table: None,
                section_path: Some(vec!["Section".to_string()]),
                section_title: Some("Section".to_string()),
                section_level: Some(1),
                semantic_role: None,
                heading_source: None,
                region: None,
            }],
        }],
    };

    let (_json_text, chunks_text) =
        export_structured_document_with_chunk_config(&document, 18, 4).expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    let chunks = chunk_value["chunks"].as_array().expect("chunks array");
    assert!(chunks.len() >= 2);
    for chunk in chunks {
        let text = chunk["text"].as_str().expect("chunk text");
        assert!(text_within_chunk_budget(text, 18, 4));
        assert_eq!(chunk["block_ids"][0].as_str(), Some("p1-b1"));
    }
}

#[test]
fn export_structured_document_splits_large_tables_and_repeats_header() {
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
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "Metrics table".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b7".to_string(),
                page: 1,
                block: 7,
                kind: "paragraph".to_string(),
                text: "Metrics table".to_string(),
                lines: vec![],
                heading_level: None,
                heading_line_count: 0,
                bbox: None,
                table: Some(StructuredTableOut {
                    grid: vec![
                        vec!["Metric".to_string(), "Value".to_string()],
                        vec!["Latency".to_string(), "Fast".to_string()],
                        vec!["Memory".to_string(), "Low".to_string()],
                    ],
                    table_type: Some("table".to_string()),
                    score: 0.97,
                }),
                section_path: Some(vec!["Benchmarks".to_string()]),
                section_title: Some("Benchmarks".to_string()),
                section_level: Some(1),
                semantic_role: None,
                heading_source: None,
                region: None,
            }],
        }],
    };

    let (_json_text, chunks_text) =
        export_structured_document_with_chunk_config(&document, 4096, 6).expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    let chunks = chunk_value["chunks"].as_array().expect("chunks array");
    assert_eq!(chunks.len(), 2);
    for chunk in chunks {
        assert_eq!(chunk["kind"].as_str(), Some("table"));
        assert_eq!(chunk["block_ids"][0].as_str(), Some("p1-b7"));
        let markdown = chunk["markdown"].as_str().expect("chunk markdown");
        assert!(markdown.contains("| Metric | Value |"));
    }
}

#[test]
fn merge_peers_combines_undersized_same_path_chunks() {
    let document = StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            header: None,
            footer: None,
            profile: "quality".to_string(),
            ocr_mode: "off".to_string(),
            ocr_backend: "auto".to_string(),
            preview_only: false,
            audit: Some(DocumentAudit {
                confidence: 0.9,
                readiness_score: 0.88,
                furniture_blocks: 0,
                pages_requiring_attention: Vec::new(),
                suspicious_encoding: false,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                ocr_recommended: false,
                warnings: Vec::new(),
                recommendations: Vec::new(),
                pages: Vec::new(),
                page_router: None,
                table_honesty: None,
                outline_applied: false,
                struct_tree_used: false,
                text_coverage: None,
            }),
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "Alpha.\n\nBeta.".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "Alpha.".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: Some(vec![0.0, 0.0, 10.0, 10.0]),
                    table: None,
                    section_path: Some(vec!["Chapter".to_string()]),
                    section_title: Some("Chapter".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: Some("bookmark".to_string()),
                    region: Some("body".to_string()),
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: "paragraph".to_string(),
                    text: "Beta.".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: Some(vec![0.0, 20.0, 10.0, 30.0]),
                    table: None,
                    section_path: Some(vec!["Chapter".to_string()]),
                    section_title: Some("Chapter".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: Some("bookmark".to_string()),
                    region: Some("body".to_string()),
                },
            ],
        }],
    };
    let (_json, chunks_text) =
        export_structured_document_with_chunk_controls(&document, 4096, 700, false, true)
            .expect("export");
    let value: Value = serde_json::from_str(&chunks_text).expect("json");
    assert_eq!(value["schema_version"].as_str(), Some("oximd.chunks.v2"));
    assert_eq!(value["chunk_count"].as_u64(), Some(1));
    assert_eq!(
        value["chunks"][0]["full_text"].as_str(),
        Some("Chapter\n\nAlpha.\n\nBeta.")
    );
    assert!(value["chunks"][0]["token_estimate"].as_u64().unwrap() > 0);
    assert_eq!(value["embed_gate"]["ready_to_embed"].as_bool(), Some(true));
    assert_eq!(
        value["embed_gate"]["refuse_to_embed"].as_bool(),
        Some(false)
    );
}

#[test]
fn toc_residue_and_brief_contents_skipped_from_chunks() {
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
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "BRIEF CONTENTS\n\nKeep me.".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "BRIEF CONTENTS".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: None,
                    section_title: None,
                    section_level: None,
                    semantic_role: None,
                    heading_source: None,
                    region: Some("body".to_string()),
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: "paragraph".to_string(),
                    text: "Keep me.".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Body".to_string()]),
                    section_title: Some("Body".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: Some("body".to_string()),
                },
            ],
        }],
    };
    let (_json, chunks_text) = export_structured_document(&document).expect("export");
    let value: Value = serde_json::from_str(&chunks_text).expect("json");
    let chunks = value["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0]["text"].as_str().unwrap().contains("Keep me."));
    assert!(!chunks_text.contains("BRIEF CONTENTS"));
}

#[test]
fn embed_gate_refuses_zero_readiness_document() {
    let document = StructuredDocumentOut {
        metadata: StructuredMetadataOut {
            page_count: 1,
            header: None,
            footer: None,
            profile: "quality".to_string(),
            ocr_mode: "off".to_string(),
            ocr_backend: "auto".to_string(),
            preview_only: false,
            audit: Some(DocumentAudit {
                confidence: 0.1,
                readiness_score: 0.1,
                furniture_blocks: 0,
                pages_requiring_attention: vec![1],
                suspicious_encoding: true,
                suspicious_reading_order: false,
                suspicious_tables: false,
                suspicious_math: false,
                ocr_recommended: true,
                warnings: Vec::new(),
                recommendations: Vec::new(),
                pages: Vec::new(),
                page_router: None,
                table_honesty: None,
                outline_applied: false,
                struct_tree_used: false,
                text_coverage: None,
            }),
            document_routing: None,
            table_of_contents: Vec::new(),
            page_routing: Vec::new(),
            page_router: None,
        },
        pages: vec![StructuredPageOut {
            page: 1,
            body_size: 11.0,
            text: "x".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b1".to_string(),
                page: 1,
                block: 1,
                kind: "paragraph".to_string(),
                text: "x".to_string(),
                lines: vec![],
                heading_level: None,
                heading_line_count: 0,
                bbox: None,
                table: None,
                section_path: None,
                section_title: None,
                section_level: None,
                semantic_role: None,
                heading_source: None,
                region: Some("body".to_string()),
            }],
        }],
    };
    let (_json, chunks_text) = export_structured_document(&document).expect("export");
    let value: Value = serde_json::from_str(&chunks_text).expect("json");
    assert_eq!(value["embed_gate"]["refuse_to_embed"].as_bool(), Some(true));
    assert_eq!(value["embed_gate"]["ready_to_embed"].as_bool(), Some(false));
    let reasons = value["embed_gate"]["reason_codes"]
        .as_array()
        .expect("codes");
    assert!(
        reasons
            .iter()
            .any(|code| code.as_str() == Some("low_readiness"))
    );
}
