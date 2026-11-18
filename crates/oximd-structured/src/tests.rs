use super::*;
use oximd_core::{
    AuditSeverity, AuditWarning, DocumentAudit, PageAudit, PageRoutingKindOut,
    PageRoutingProfileOut, StructuredBlockOut, StructuredDocumentOut, StructuredLineOut,
    StructuredMetadataOut, StructuredOutlineEntryOut, StructuredPageOut, StructuredSpanOut,
    StructuredTableOut, TextSpacingAudit,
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
            images: vec![oximd_core::StructuredImageOut {
                path: "plot.png".into(),
                bbox: (5., 10., 50., 60.),
                caption_id: Some("p1-b1".into()),
            }],
            page: 1,
            body_size: 11.0,
            text: "Hello".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b1".to_string(),
                page: 1,
                block: 1,
                kind: BlockKind::Paragraph,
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
                continuation_sources: Vec::new(),
                region: None,
            }],
        }],
    };

    let StructuredExport {
        json: json_text,
        chunks: chunks_text,
    } = export_structured_document(&document, &ChunkOptions::default()).expect("export");
    let json_value: Value = serde_json::from_str(&json_text).expect("json value");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    assert_eq!(
        json_value["schema_version"].as_str(),
        Some(STRUCTURED_DOCUMENT_SCHEMA_VERSION)
    );
    assert_eq!(json_value["metadata"]["page_count"].as_u64(), Some(1));
    assert_eq!(json_value["pages"][0]["images"][0]["path"], "plot.png");
    assert_eq!(chunk_value["chunks"][0]["image_paths"][0], "plot.png");
    assert_eq!(chunk_value["chunks"][0]["text"], "Hello");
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "Chapter 1\n\nHello world".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: BlockKind::Heading,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
            ],
        }],
    };

    let StructuredExport {
        json: json_text,
        chunks: chunks_text,
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 4096,
            max_tokens: 700,
            rag: true,
            merge_peers: true,
        },
    )
    .expect("export");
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
                        message: "Needs OCR.".to_string(),
                        page: None,
                    },
                ],
                recommendations: vec!["Convert again with OCR before indexing.".to_string()],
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: String::new(),
            blocks: Vec::new(),
        }],
    };

    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 4096,
            max_tokens: 700,
            rag: true,
            merge_peers: true,
        },
    )
    .expect("export");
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
            .any(|step| step.as_str().unwrap_or_default().contains("--ocr auto"))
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

    let StructuredExport {
        json: json_text, ..
    } = export_structured_document(&document, &ChunkOptions::default()).expect("export");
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "Chapter 1\n\nHello world".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: BlockKind::Heading,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b3".to_string(),
                    page: 1,
                    block: 3,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
            ],
        }],
    };

    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(&document, &ChunkOptions::default()).expect("export");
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
    assert_eq!(chunks[0]["page_warnings"][0], "table_signal");
    assert!(chunks[0]["warnings"].as_array().unwrap().is_empty());
    let rag = chunks_of(
        &document,
        &ChunkOptions {
            rag: true,
            ..Default::default()
        },
    );
    assert!(rag[0].get("warnings").is_none());
    assert_eq!(rag[0]["page_warnings"][0], "table_signal");
    assert_eq!(rag[1]["warnings"][0], "table_signal");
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "table".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-t1".to_string(),
                page: 1,
                block: 1,
                kind: BlockKind::Table,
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
                continuation_sources: Vec::new(),
                region: Some("body".to_string()),
            }],
        }],
    };
    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 180,
            max_tokens: 40,
            rag: false,
            merge_peers: true,
        },
    )
    .expect("export");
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
                images: Vec::new(),
                page: 1,
                body_size: 11.0,
                text: "Short.\n\nLong body text that should absorb the short neighbor chunk into a healthier size.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: BlockKind::Paragraph,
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
                        continuation_sources: Vec::new(),
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: BlockKind::Paragraph,
                        text: "Long body text that should absorb the short neighbor chunk into a healthier size. Repeat enough tokens for a meaningful section body after absorption of the tiny sibling.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["A".to_string(), "B".to_string()]),
                        section_title: Some("B".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        continuation_sources: Vec::new(),
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 3200,
            max_tokens: 700,
            rag: false,
            merge_peers: true,
        },
    )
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
                images: Vec::new(),
                page: 1,
                body_size: 11.0,
                text: "Body prose for the section that should host satellites.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: BlockKind::Paragraph,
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
                        continuation_sources: Vec::new(),
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: BlockKind::Caption,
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
                        continuation_sources: Vec::new(),
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b3".to_string(),
                        page: 1,
                        block: 3,
                        kind: BlockKind::Code,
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
                        continuation_sources: Vec::new(),
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 3200,
            max_tokens: 700,
            rag: false,
            merge_peers: true,
        },
    )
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "One two three four\n\nFive six seven eight".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: None,
                },
            ],
        }],
    };

    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 4096,
            max_tokens: 4,
            rag: false,
            merge_peers: true,
        },
    )
    .expect("export");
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
        assert!(ChunkBudget::new(4096, 4, false).fits(text));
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "Alpha beta gamma delta epsilon zeta eta theta iota kappa.".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b1".to_string(),
                page: 1,
                block: 1,
                kind: BlockKind::Paragraph,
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
                continuation_sources: Vec::new(),
                region: None,
            }],
        }],
    };

    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 18,
            max_tokens: 4,
            rag: false,
            merge_peers: true,
        },
    )
    .expect("export");
    let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
    let chunks = chunk_value["chunks"].as_array().expect("chunks array");
    assert!(chunks.len() >= 2);
    for chunk in chunks {
        let text = chunk["text"].as_str().expect("chunk text");
        assert!(ChunkBudget::new(18, 4, false).fits(text));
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "Metrics table".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b7".to_string(),
                page: 1,
                block: 7,
                kind: BlockKind::Paragraph,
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
                continuation_sources: Vec::new(),
                region: None,
            }],
        }],
    };

    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 4096,
            max_tokens: 6,
            rag: false,
            merge_peers: true,
        },
    )
    .expect("export");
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "Alpha.\n\nBeta.".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: Some("body".to_string()),
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: Some("body".to_string()),
                },
            ],
        }],
    };
    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 4096,
            max_tokens: 700,
            rag: false,
            merge_peers: true,
        },
    )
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
fn a_contents_title_joins_the_text_after_it() {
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "BRIEF CONTENTS\n\nKeep me.".to_string(),
            blocks: vec![
                StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: Some("body".to_string()),
                },
                StructuredBlockOut {
                    id: "p1-b2".to_string(),
                    page: 1,
                    block: 2,
                    kind: BlockKind::Paragraph,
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
                    continuation_sources: Vec::new(),
                    region: Some("body".to_string()),
                },
            ],
        }],
    };
    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(&document, &ChunkOptions::default()).expect("export");
    let value: Value = serde_json::from_str(&chunks_text).expect("json");
    let chunks = value["chunks"].as_array().expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0]["text"].as_str().unwrap().contains("Keep me."));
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: "x".to_string(),
            blocks: vec![StructuredBlockOut {
                id: "p1-b1".to_string(),
                page: 1,
                block: 1,
                kind: BlockKind::Paragraph,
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
                continuation_sources: Vec::new(),
                region: Some("body".to_string()),
            }],
        }],
    };
    let StructuredExport {
        chunks: chunks_text,
        ..
    } = export_structured_document(&document, &ChunkOptions::default()).expect("export");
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
        region: None,
    }
}

#[test]
fn merging_chunks_deduplicates_sources_across_a_note() {
    let mut text = paragraph("p1", 1, &[], "The first clause continues after the note.");
    text.continuation_sources
        .push(oximd_core::ContinuationSource {
            page: 2,
            block_id: "p2".into(),
        });
    let mut note = paragraph("note", 1, &[], "1. Reference.");
    note.kind = BlockKind::Footnote;
    let tail = paragraph("p2", 2, &[], "More text from the same block.");
    let chunks = chunks_of(
        &document_of(vec![text, note, tail]),
        &ChunkOptions::default(),
    );
    for c in chunks {
        let ids = c["block_ids"].as_array().unwrap();
        assert!(ids.iter().filter(|id| **id == "p2").count() <= 1);
    }
}

#[test]
fn a_joined_passage_cites_both_physical_pages() {
    let mut block = paragraph(
        "p6-b17",
        6,
        &[],
        "The end of a sentence on the following page.",
    );
    block
        .continuation_sources
        .push(oximd_core::ContinuationSource {
            page: 7,
            block_id: "p7-b3".into(),
        });
    block.bbox = Some(vec![45., 650., 514., 705.]);
    let mut tail = paragraph("p7-b3", 7, &[], "");
    tail.bbox = Some(vec![32., 50., 270., 86.]);
    let mut doc = document_of(vec![block]);
    doc.pages.push(StructuredPageOut {
        images: Vec::new(),
        page: 7,
        body_size: 11.,
        text: String::new(),
        blocks: vec![tail],
    });
    for rag in [false, true] {
        let chunks = chunks_of(
            &doc,
            &ChunkOptions {
                rag,
                ..ChunkOptions::default()
            },
        );
        let first = &chunks[0];
        assert_eq!(first["page_start"], 6);
        assert_eq!(first["page_end"], 7);
        assert_eq!(first["block_ids"], serde_json::json!(["p6-b17", "p7-b3"]));
        assert!(first.get("bbox").is_none());
        assert_eq!(
            first["page_bboxes"],
            serde_json::json!([
                {"page":6,"bbox":[45.0,650.0,514.0,705.0]},
                {"page":7,"bbox":[32.0,50.0,270.0,86.0]}
            ])
        );
    }
}

#[test]
fn splitting_a_long_list_keeps_the_continuation() {
    let head = "- First step.\n- Send the data to the server";
    let mut block = paragraph("p1-b1", 1, &[], &format!("{head} for validation."));
    block.kind = BlockKind::List;
    block.lines.push(oximd_core::StructuredLineOut {
        text: head.to_string(),
        spans: vec![],
        math_kind: None,
        math_tex: None,
    });
    let chunks = chunks_of(
        &document_of(vec![block]),
        &ChunkOptions {
            max_chars: 36,
            ..ChunkOptions::default()
        },
    );
    for field in ["text", "markdown"] {
        assert!(
            chunks
                .iter()
                .any(|c| c[field].as_str().unwrap().contains("validation."))
        );
    }
}

fn document_of(blocks: Vec<StructuredBlockOut>) -> StructuredDocumentOut {
    StructuredDocumentOut {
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
            images: Vec::new(),
            page: 1,
            body_size: 11.0,
            text: String::new(),
            blocks,
        }],
    }
}

fn chunks_of(document: &StructuredDocumentOut, options: &ChunkOptions) -> Vec<Value> {
    let export = export_structured_document(document, options).expect("export");
    let value: Value = serde_json::from_str(&export.chunks).expect("chunks json");
    value["chunks"].as_array().expect("chunks array").clone()
}

fn heading(id: &str, path: &[&str]) -> StructuredBlockOut {
    let mut block = paragraph(id, 1, path, path.last().copied().unwrap_or_default());
    block.kind = BlockKind::Heading;
    block.heading_level = Some(path.len());
    block.heading_line_count = 1;
    block
}

#[test]
fn a_chapter_label_and_title_travel_with_the_text_below_them() {
    let body = "Channels pass values between goroutines that run at once. ".repeat(12);
    let document = document_of(vec![
        heading("p1-b1", &["CHAPTER 2"]),
        heading("p1-b2", &["Modeling Your Code"]),
        paragraph("p1-b3", 1, &["Modeling Your Code"], &body),
    ]);
    let chunks = chunks_of(&document, &ChunkOptions::default());
    let texts: Vec<&str> = chunks
        .iter()
        .filter_map(|chunk| chunk["text"].as_str())
        .collect();
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(texts[0].starts_with("CHAPTER 2"), "{}", texts[0]);
    assert!(texts[0].contains("Channels pass values"));
}

#[test]
fn a_short_paragraph_is_not_filed_as_code() {
    let mut code = paragraph(
        "p1-b2",
        1,
        &["Alpha"],
        &"let total = items.iter().sum::<u32>();\n".repeat(6),
    );
    code.lines = code
        .text
        .lines()
        .map(|line| StructuredLineOut {
            text: line.to_string(),
            spans: Vec::new(),
            math_kind: None,
            math_tex: None,
        })
        .collect();
    code.kind = BlockKind::Code;
    let document = document_of(vec![
        paragraph("p1-b1", 1, &["Alpha"], "A short note before the listing."),
        code,
    ]);
    for chunk in chunks_of(&document, &ChunkOptions::default()) {
        if chunk["kind"] == "code" {
            assert!(
                !chunk["text"].as_str().unwrap().contains("short note"),
                "{chunk}"
            );
        }
    }
}

#[test]
fn a_short_section_tail_is_not_filed_under_the_next_sibling_section() {
    let long_body = "Measured words fill this section so it stands alone. ".repeat(30);
    let document = document_of(vec![
        paragraph("p1-b1", 1, &["Alpha"], &long_body),
        paragraph("p1-b2", 1, &["Alpha"], "A short closing remark."),
        paragraph("p1-b3", 1, &["Beta"], &long_body),
    ]);
    let options = ChunkOptions {
        max_chars: 1700,
        max_tokens: 0,
        ..ChunkOptions::default()
    };
    for chunk in chunks_of(&document, &options) {
        let ids: Vec<&str> = chunk["block_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        if ids.contains(&"p1-b2") {
            assert_eq!(chunk["heading_path"][0], "Alpha", "{chunk}");
        }
    }
}

#[test]
fn an_overlong_sentence_is_split_to_fit_the_budget() {
    let sentence = format!("{} end.", "word ".repeat(60));
    let document = document_of(vec![paragraph(
        "p1-b1",
        1,
        &["Only"],
        &format!("Short one. {sentence}"),
    )]);
    let options = ChunkOptions {
        max_chars: 0,
        max_tokens: 20,
        ..ChunkOptions::default()
    };
    let chunks = chunks_of(&document, &options);
    assert!(chunks.len() > 2);
    for chunk in &chunks {
        assert!(chunk["token_estimate"].as_u64().unwrap() <= 20, "{chunk}");
    }
}

#[test]
fn rag_uses_real_token_counts_even_with_no_limit() {
    let text = "ação e avaliação (x² ≤ 7) — 世界";
    let chunks = chunks_of(
        &document_of(vec![paragraph("p1-b1", 1, &["Estimativas"], text)]),
        &ChunkOptions {
            rag: true,
            max_tokens: 0,
            ..Default::default()
        },
    );
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0]["answer_token_estimate"], 12);
    assert_eq!(chunks[0]["dense_token_estimate"], 18);
}

#[test]
fn rag_flags_impossible_limits_rather_than_corrupting_a_character() {
    let chunks = chunks_of(
        &document_of(vec![paragraph("p1-b1", 1, &[], "🍀")]),
        &ChunkOptions {
            rag: true,
            max_tokens: 1,
            ..Default::default()
        },
    );
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0]["answer_text"], "🍀");
    assert_eq!(chunks[0]["dense_token_estimate"], 2);
    assert_eq!(chunks[0]["warnings"][0], "token_budget_below_one_character");
}

#[test]
fn rows_larger_than_the_budget_never_discard_data_or_the_original_header() {
    for header in ["ID", "An unusually wide header containing several words"] {
        let rows: &[&[&str]] = &[
            &[header, "Name"],
            &["101", "A deliberately long first value"],
            &["102", "A deliberately long second value"],
            &["103", "OK"],
        ];
        for rag in [false, true] {
            let chunks = chunks_of(
                &document_of(vec![table_at("p1-t1", 1, [10., 20., 50., 80.], rows)]),
                &ChunkOptions {
                    rag,
                    max_tokens: 0,
                    max_chars: 24,
                    ..Default::default()
                },
            );
            let field = if rag { "answer_text" } else { "text" };
            let all: Vec<_> = chunks
                .iter()
                .flat_map(|c| c[field].as_str().unwrap().lines())
                .collect();
            assert_eq!(all[0], rows[0].join(" | "));
            for row in &rows[1..] {
                assert_eq!(
                    all.iter().filter(|&&line| line == row.join(" | ")).count(),
                    1,
                    "{all:?}"
                );
            }
        }
    }
}

#[test]
fn retrieval_keeps_the_display_equation_instead_of_flattening_its_indices() {
    let mut block = paragraph("p1-b1", 1, &[], "The result is\nA=∫0u f(x)dx\nas required.");
    block.kind = BlockKind::Math;
    block.lines = block
        .text
        .lines()
        .map(|text| oximd_core::StructuredLineOut {
            text: text.into(),
            spans: Vec::new(),
            math_kind: text.starts_with("A=").then(|| "display".into()),
            math_tex: text
                .starts_with("A=")
                .then(|| r"A=\int_{0}^{u}f(x)dx".into()),
        })
        .collect();
    let options = ChunkOptions {
        rag: true,
        ..Default::default()
    };
    let chunks = chunks_of(&document_of(vec![block.clone()]), &options);
    let text = chunks[0]["answer_text"].as_str().unwrap();
    assert!(text.contains(r"$$A=\int_{0}^{u}f(x)dx$$"), "{text}");
    assert!(!text.contains("∫0u"));
    assert!(text.starts_with("The result is") && text.ends_with("as required."));
    block.text.push_str(" Additional text.");
    let chunks = chunks_of(&document_of(vec![block]), &options);
    assert!(
        chunks[0]["answer_text"]
            .as_str()
            .unwrap()
            .ends_with("Additional text.")
    );
}

#[test]
fn character_limits_are_not_utf8_byte_limits() {
    let budget = ChunkBudget::new(6, 0, false);
    assert!(budget.fits("ação 水"));
    assert!(budget.admits(TextSize::of("ação").joined(" ", TextSize::of("水"))));
    assert!(!budget.fits("ação 水水"));
}

#[test]
fn rag_tables_repeat_the_header_but_not_any_data_row() {
    let rows: &[&[&str]] = &[
        &["Field", "Value"],
        &["A", "一二三四五六七八九"],
        &["B", "一二三四五六七八九"],
        &["C", "一二三四五六七八九"],
    ];
    let chunks = chunks_of(
        &document_of(vec![table_at("p1-t1", 1, [10., 20., 50., 80.], rows)]),
        &ChunkOptions {
            rag: true,
            max_tokens: 20,
            ..Default::default()
        },
    );
    let mut lines = Vec::new();
    assert!(chunks.len() > 1);
    for chunk in &chunks {
        let mut body = chunk["answer_text"].as_str().unwrap().lines();
        assert_eq!(body.next(), Some("Field | Value"));
        assert!(chunk["dense_token_estimate"].as_u64().unwrap() <= 20);
        lines.extend(body);
    }
    assert_eq!(
        lines,
        rows[1..]
            .iter()
            .map(|row| row.join(" | "))
            .collect::<Vec<_>>()
    );
}

#[test]
fn rag_avoids_a_one_token_tail_when_splitting_a_long_unbroken_word() {
    let body = "星".repeat(81);
    let chunks = chunks_of(
        &document_of(vec![paragraph("p1-b1", 1, &[], &body)]),
        &ChunkOptions {
            rag: true,
            max_tokens: 80,
            ..Default::default()
        },
    );
    assert_eq!(chunks.len(), 2);
    for chunk in chunks {
        assert!(
            chunk["answer_token_estimate"].as_u64().unwrap() >= 40,
            "{chunk}"
        );
    }
}

#[test]
fn rag_embeds_link_labels_but_keeps_the_answer_and_code_intact() {
    let text = "See [Details](#details-2), [manual](https://example.org/manual) and `[x](#test)`.";
    let path = &["[Guide](https://example.org/)"];
    let mut example = paragraph("p1-b2", 1, path, text);
    example.kind = BlockKind::Code;
    let chunks = chunks_of(
        &document_of(vec![paragraph("p1-b1", 1, path, text), example]),
        &ChunkOptions {
            rag: true,
            ..Default::default()
        },
    );
    assert_eq!(chunks[0]["answer_text"], text);
    assert_eq!(chunks[0]["section_path"], serde_json::json!(path));
    assert_eq!(
        chunks[0]["dense_text"],
        "Section: Guide\n\nSee Details, manual and `[x](#test)`."
    );
    assert_eq!(
        chunks[1]["dense_text"],
        format!("Section: Guide\n\n```\n{text}\n```")
    );
}

#[test]
fn rag_embeds_only_the_nearest_section_once_and_keeps_the_full_path() {
    let path = &["Title of the entire volume", "Examples", "Repetition"];
    let document = document_of(vec![
        heading("p1-b1", path),
        paragraph("p1-b2", 1, path, "Repeat once."),
    ]);
    let chunks = chunks_of(
        &document,
        &ChunkOptions {
            rag: true,
            ..Default::default()
        },
    );
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0]["section_path"], serde_json::json!(path));
    assert_eq!(
        chunks[0]["dense_text"],
        "Section: Repetition\n\nRepeat once."
    );
    let standalone = chunks_of(
        &document_of(vec![heading("p1-b1", path)]),
        &ChunkOptions {
            rag: true,
            ..Default::default()
        },
    );
    assert_eq!(standalone[0]["dense_text"], "Repetition");

    for (text, repeated) in [
        ("Repetition\n- Example", true),
        ("Repetitions are counted.", false),
    ] {
        let mut list = paragraph("p1-b1", 1, path, text);
        list.kind = BlockKind::List;
        let chunks = chunks_of(
            &document_of(vec![list]),
            &ChunkOptions {
                rag: true,
                ..Default::default()
            },
        );
        assert_eq!(chunks[0]["answer_text"], text);
        assert_eq!(chunks[0]["dense_text"] == text, repeated);
        assert_eq!(chunks[0]["section_path"], serde_json::json!(path));
    }
}

#[test]
fn rag_never_flattens_short_code_into_a_paragraph() {
    let mut code = paragraph("p1-b2", 1, &["Examples"], "if ready:\n    read()");
    code.kind = BlockKind::Code;
    let doc = document_of(vec![
        paragraph("p1-b1", 1, &["Examples"], "An example follows."),
        code,
        paragraph("p1-b3", 1, &["Examples"], "This function reads a record."),
    ]);
    let chunks = chunks_of(
        &doc,
        &ChunkOptions {
            rag: true,
            ..Default::default()
        },
    );
    let listing = chunks
        .iter()
        .find(|chunk| chunk["kind"] == "code")
        .expect("code");
    assert_eq!(listing["answer_text"], "```\nif ready:\n    read()\n```");
    assert_eq!(listing["block_ids"], serde_json::json!(["p1-b2"]));
}

#[test]
fn rag_keeps_distinct_table_headers_with_their_own_rows() {
    let bbox = [12., 20., 50., 80.];
    let doc = document_of(vec![
        table_at("p1-t1", 1, bbox, &[&["Town", "Area"], &["A", "12"]]),
        table_at("p1-t2", 1, bbox, &[&["River", "Volume"], &["B", "25"]]),
    ]);
    let chunks = chunks_of(
        &doc,
        &ChunkOptions {
            rag: true,
            ..Default::default()
        },
    );
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0]["answer_text"], "Town | Area\nA | 12");
    assert_eq!(chunks[1]["answer_text"], "River | Volume\nB | 25");
}

#[test]
fn rag_keeps_the_next_procedure_with_its_comment_and_body() {
    let first = "1 Main(s):\n2   value := h(s)\n3   return Search(value)";
    let second = "  // Recursion\n4 Search(s):\n5   best := h(s)\n6   if best > 0 then\n7     visit(s)\n8   return best";
    let mut code = paragraph("p1-b1", 1, &[], &format!("{first}\n{second}"));
    code.kind = BlockKind::Code;
    let chunks = chunks_of(
        &document_of(vec![code]),
        &ChunkOptions {
            rag: true,
            max_tokens: 48,
            ..Default::default()
        },
    );
    assert_eq!(chunks.len(), 2);
    for (chunk, part) in chunks.iter().zip([first, second]) {
        assert_eq!(chunk["answer_text"], format!("```\n{part}\n```"));
        assert!(chunk["dense_token_estimate"].as_u64().unwrap() <= 48);
    }
}

#[test]
fn rag_budget_covers_context_fences_and_indented_source() {
    let mut code = paragraph("p1-b1", 1, &["Readers", "Examples"], "");
    code.kind = BlockKind::Code;
    let source = (0..23)
        .map(|n| format!("    print(λ_{n}, 'áé世界')"))
        .collect::<Vec<_>>()
        .join("\n");
    code.text = source.clone();
    let chunks = chunks_of(
        &document_of(vec![code]),
        &ChunkOptions {
            rag: true,
            max_tokens: 48,
            ..Default::default()
        },
    );
    assert!(chunks.len() > 1);
    let mut recovered = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk["chunk_id"], format!("chunk-{:04}", i + 1));
        assert_eq!(chunk["block_ids"][0], "p1-b1");
        assert!(chunk["dense_token_estimate"].as_u64().unwrap() <= 48);
        let answer = chunk["answer_text"].as_str().unwrap();
        recovered.push(
            answer
                .strip_prefix("```\n")
                .unwrap()
                .strip_suffix("\n```")
                .unwrap(),
        );
    }
    assert_eq!(recovered.join("\n"), source);
}

#[test]
fn rag_budget_handles_an_unbroken_multilingual_run_without_losing_characters() {
    let text = "中文字符🌳ação".repeat(36);
    let doc = document_of(vec![paragraph(
        "p1-b1",
        1,
        &["A very long section title that still belongs in the path"],
        &text,
    )]);
    let chunks = chunks_of(
        &doc,
        &ChunkOptions {
            max_tokens: 17,
            rag: true,
            ..Default::default()
        },
    );
    let mut joined = String::new();
    for chunk in chunks {
        assert!(
            chunk["dense_token_estimate"].as_u64().unwrap() <= 17,
            "{chunk}"
        );
        assert_eq!(chunk["section_path"].as_array().unwrap().len(), 1);
        joined.push_str(chunk["answer_text"].as_str().unwrap());
    }
    assert_eq!(joined, text);
}

#[test]
fn code_with_backtick_fences_inside_gets_a_longer_fence() {
    let mut block = paragraph(
        "p1-b1",
        1,
        &["Code"],
        "Write\n```\nfn main() {}\n```\nin a doc.",
    );
    block.kind = BlockKind::Code;
    let markdown = chunks_of(&document_of(vec![block]), &ChunkOptions::default())[0]["markdown"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(markdown.starts_with("````\n"), "{markdown}");
    assert!(markdown.ends_with("\n````"), "{markdown}");
}

#[test]
fn headings_nest_sections_by_level_in_the_document_tree() {
    let mut chapter = paragraph("p1-b1", 1, &[], "1 Chapter");
    chapter.kind = BlockKind::Heading;
    chapter.heading_level = Some(1);
    let mut section = paragraph("p1-b2", 1, &[], "1.1 Section");
    section.kind = BlockKind::Heading;
    section.heading_level = Some(2);
    let body = paragraph("p1-b3", 1, &[], "Body text.");
    let mut next_chapter = paragraph("p1-b4", 1, &[], "2 Chapter");
    next_chapter.kind = BlockKind::Heading;
    next_chapter.heading_level = Some(1);

    let root = ast::build_document_ast(&document_of(vec![chapter, section, body, next_chapter]));
    let chapters: Vec<&DocumentAstNode> = root
        .children
        .iter()
        .filter(|child| child.node_type == "section")
        .collect();
    assert_eq!(chapters.len(), 2);
    let nested = &chapters[0].children;
    assert_eq!(nested[0].id, "p1-b1");
    assert_eq!(nested[1].node_type, "section");
    assert_eq!(nested[1].children[1].text.as_deref(), Some("Body text."));
}

#[test]
fn a_paragraph_of_many_sentences_with_a_number_stays_in_the_chunks() {
    let prose = "In 2019 the team moved. It grew. It hired. It shipped. It learned. It slowed. It sped up. It settled.";
    let document = document_of(vec![paragraph("p1-b1", 1, &["History"], prose)]);
    let chunks = chunks_of(&document, &ChunkOptions::default());
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0]["text"].as_str().unwrap().contains("It settled."));
}

#[test]
fn dot_leader_contents_lines_are_left_out_of_chunks() {
    let document = document_of(vec![
        paragraph(
            "p1-b1",
            1,
            &["Contents"],
            "1 Getting Started . . . . . . . . . . 15",
        ),
        paragraph(
            "p1-b2",
            1,
            &["Contents"],
            "Body text that belongs in a chunk.",
        ),
    ]);
    let chunks = chunks_of(&document, &ChunkOptions::default());
    let text: Vec<&str> = chunks
        .iter()
        .filter_map(|chunk| chunk["text"].as_str())
        .collect();
    assert_eq!(text, ["Body text that belongs in a chunk."]);
}

#[test]
fn a_row_of_dots_inside_a_paragraph_does_not_hide_it_from_the_chunks() {
    for text in [
        "The scale runs from 7 .... 12 and every step doubles the load.",
        "Pick a value from 7 .... 12",
        "He paused.... then, in 1998, he left.",
        "Enter the amount you paid for the home improvement . . . . . . . . 1. ______",
    ] {
        let chunks = chunks_of(
            &document_of(vec![paragraph("p1-b1", 1, &["Body"], text)]),
            &ChunkOptions::default(),
        );
        assert_eq!(chunks.len(), 1, "{text}");
    }
}

#[test]
fn contents_entries_run_together_in_one_block_are_left_out_of_chunks() {
    for text in [
        "Preface ........ xi 1 Getting Started ........ 1 1.1 Installing the Tools ........ 4",
        "Part II\nMemory . . . . . . . 120\nThreads . . . . . . . 161",
        "........................ 23",
        "Chapter 4……… 88",
        "D case analysis. . . . .22 cell. . . . .422 data. . . . .83, 115 derived. . . . .19, 20",
    ] {
        let chunks = chunks_of(
            &document_of(vec![paragraph("p1-b1", 1, &["Contents"], text)]),
            &ChunkOptions::default(),
        );
        assert!(chunks.is_empty(), "{text}: {chunks:?}");
    }
}

#[test]
fn a_long_section_does_not_end_in_a_tiny_chunk() {
    let paragraph_text =
        "Measured words fill this paragraph to a steady size for packing. ".repeat(8);
    let mut blocks: Vec<StructuredBlockOut> = (1..=7)
        .map(|index| paragraph(&format!("p1-b{index}"), 1, &["Long"], &paragraph_text))
        .collect();
    blocks.push(paragraph("p1-b8", 1, &["Long"], "A short closing remark."));
    let options = ChunkOptions {
        max_chars: 0,
        max_tokens: 700,
        ..ChunkOptions::default()
    };
    let chunks = chunks_of(&document_of(blocks), &options);
    assert!(chunks.len() >= 2);
    for chunk in &chunks {
        assert!(chunk["token_estimate"].as_u64().unwrap() >= 100, "{chunk}");
        assert!(chunk["token_estimate"].as_u64().unwrap() <= 700, "{chunk}");
    }
}

fn table_at(id: &str, page: usize, bbox: [f64; 4], rows: &[&[&str]]) -> StructuredBlockOut {
    StructuredBlockOut {
        kind: BlockKind::Table,
        bbox: Some(bbox.to_vec()),
        table: Some(StructuredTableOut {
            grid: rows
                .iter()
                .map(|row| row.iter().map(|cell| cell.to_string()).collect())
                .collect(),
            table_type: Some("table".to_string()),
            score: 0.95,
        }),
        ..paragraph(id, page, &["Instruction Timings"], "table")
    }
}

fn table_heads(chunks: &[Value]) -> Vec<String> {
    chunks
        .iter()
        .filter(|chunk| chunk["kind"] == "table")
        .flat_map(|chunk| {
            chunk["markdown"]
                .as_str()
                .unwrap_or_default()
                .split("\n\n")
                .filter_map(|part| part.lines().next())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

const TIMINGS_HEAD: &[&str] = &["Instruction", "Operands", "Latency"];

#[test]
fn a_table_continued_on_the_next_page_keeps_its_header_in_the_chunks() {
    let document = document_of(vec![
        table_at(
            "p1-t1",
            1,
            [72.0, 500.0, 540.0, 760.0],
            &[TIMINGS_HEAD, &["ADD", "r,r", "1"], &["SUB", "r,r", "1"]],
        ),
        table_at(
            "p2-t1",
            2,
            [72.0, 60.0, 540.0, 200.0],
            &[&["MUL", "r,r", "3"], &["DIV", "r,r", "20"]],
        ),
    ]);

    let chunks = chunks_of(&document, &ChunkOptions::default());

    let heads = table_heads(&chunks);
    assert_eq!(heads.len(), 2, "{heads:?}");
    assert!(
        heads
            .iter()
            .all(|head| head == "| Instruction | Operands | Latency |"),
        "{heads:?}"
    );
    let all_markdown: String = chunks
        .iter()
        .map(|chunk| chunk["markdown"].as_str().unwrap_or_default())
        .collect();
    assert!(all_markdown.contains("| MUL | r,r | 3 |"), "{all_markdown}");
}

#[test]
fn a_header_repeated_on_the_next_page_is_not_doubled() {
    let document = document_of(vec![
        table_at(
            "p1-t1",
            1,
            [72.0, 500.0, 540.0, 760.0],
            &[TIMINGS_HEAD, &["ADD", "r,r", "1"]],
        ),
        table_at(
            "p2-t1",
            2,
            [72.0, 60.0, 540.0, 200.0],
            &[TIMINGS_HEAD, &["MUL", "r,r", "3"]],
        ),
    ]);

    let chunks = chunks_of(&document, &ChunkOptions::default());

    let markdown: String = chunks
        .iter()
        .map(|chunk| chunk["markdown"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(markdown.matches("| Instruction |").count(), 2, "{markdown}");
    assert_eq!(table_heads(&chunks).len(), 2);
}

#[test]
fn a_new_table_at_the_top_of_the_next_page_keeps_its_own_header() {
    let document = document_of(vec![
        table_at(
            "p1-t1",
            1,
            [72.0, 500.0, 540.0, 760.0],
            &[TIMINGS_HEAD, &["ADD", "r,r", "1"], &["SUB", "r,r", "1"]],
        ),
        table_at(
            "p2-t1",
            2,
            [72.0, 60.0, 540.0, 200.0],
            &[&["Register", "Width", "Bits"], &["RAX", "full", "64"]],
        ),
    ]);

    let heads = table_heads(&chunks_of(&document, &ChunkOptions::default()));

    assert_eq!(
        heads,
        [
            "| Instruction | Operands | Latency |",
            "| Register | Width | Bits |"
        ]
    );
}

#[test]
fn a_table_after_text_on_the_next_page_starts_afresh() {
    let document = document_of(vec![
        table_at(
            "p1-t1",
            1,
            [72.0, 500.0, 540.0, 760.0],
            &[TIMINGS_HEAD, &["ADD", "r,r", "1"]],
        ),
        paragraph(
            "p2-b1",
            2,
            &["Instruction Timings"],
            "The next table lists the memory operands, which take longer.",
        ),
        table_at(
            "p2-t1",
            2,
            [72.0, 160.0, 540.0, 300.0],
            &[&["MOV", "r,m", "4"], &["LEA", "r,m", "1"]],
        ),
    ]);

    let heads = table_heads(&chunks_of(&document, &ChunkOptions::default()));

    assert_eq!(
        heads,
        ["| Instruction | Operands | Latency |", "| MOV | r,m | 4 |"]
    );
}

#[test]
fn table_intact_reports_pieces_that_lost_their_header() {
    let mut rows: Vec<Vec<String>> = vec![vec![
        "A column title long enough to fill the whole chunk budget".to_string(),
        "Another title".to_string(),
    ]];
    rows.extend((0..12).map(|row| vec![format!("r{row}"), format!("v{row}")]));
    let rows: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| row.iter().map(String::as_str).collect())
        .collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let document = document_of(vec![table_at(
        "p1-t1",
        1,
        [72.0, 100.0, 540.0, 700.0],
        &rows,
    )]);

    let export = export_structured_document(
        &document,
        &ChunkOptions {
            max_chars: 60,
            max_tokens: 40,
            rag: false,
            merge_peers: false,
        },
    )
    .expect("export");
    let value: Value = serde_json::from_str(&export.chunks).expect("chunks json");

    assert!(
        value["chunk_quality"]["table_chunk_count"]
            .as_u64()
            .unwrap_or(0)
            >= 2
    );
    assert_eq!(
        value["chunk_quality"]["table_intact"].as_bool(),
        Some(false)
    );
}

#[test]
fn a_first_row_of_figures_is_not_carried_over_as_a_header() {
    let document = document_of(vec![
        table_at(
            "p1-t1",
            1,
            [72.0, 500.0, 540.0, 760.0],
            &[&["RCL", "r,1", "1"], &["RCR", "r,1", "1"]],
        ),
        table_at(
            "p2-t1",
            2,
            [72.0, 60.0, 540.0, 200.0],
            &[&["ROL", "r,1", "1"], &["ROR", "r,1", "1"]],
        ),
    ]);

    let heads = table_heads(&chunks_of(&document, &ChunkOptions::default()));

    assert_eq!(heads, ["| RCL | r,1 | 1 |", "| ROL | r,1 | 1 |"]);
}

fn audited_document(readiness: f64) -> StructuredDocumentOut {
    let mut document = document_of(vec![paragraph(
        "p1-b1",
        1,
        &["Introduction"],
        "The extracted text of this page reads well enough to be indexed by a retrieval system.",
    )]);
    document.metadata.audit = Some(DocumentAudit {
        confidence: readiness,
        readiness_score: readiness,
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
    });
    document
}

#[test]
fn standard_chunk_budget_checks_intact_code_and_short_prose() {
    let mut document = audited_document(0.96);
    let export = |doc: &StructuredDocumentOut, max_chars, max_tokens| {
        let opts = ChunkOptions {
            max_chars,
            max_tokens,
            ..ChunkOptions::default()
        };
        let ChunkExport::Standard(chunks) = build_chunks(doc, &opts) else {
            panic!("expected standard chunks");
        };
        chunks
    };
    let prose = export(&document, 0, 64);
    assert_eq!(prose.chunk_quality.unwrap().in_budget_count, 1);
    assert!(prose.embed_gate.unwrap().ready_to_embed);

    let code = "let preço = 12345;\n".repeat(32);
    let mut block = paragraph("p1-b1", 1, &[], &code);
    block.kind = BlockKind::Code;
    document.pages[0].blocks = vec![block];
    let full = export(&document, 0, 0);
    let chars = full.chunks[0].text.chars().count();
    let tokens = full.chunks[0].token_estimate;
    assert!(
        export(&document, chars, tokens)
            .embed_gate
            .unwrap()
            .ready_to_embed
    );
    for (max_chars, max_tokens) in [(chars - 1, 0), (0, tokens - 1)] {
        let result = export(&document, max_chars, max_tokens);
        assert_eq!(result.chunks.len(), 1);
        assert_eq!(result.chunks[0].text, code.trim());
        assert_eq!(result.chunks[0].warnings, ["chunk_over_budget"]);
        assert_eq!(result.chunk_quality.unwrap().in_budget_count, 0);
        let gate = result.embed_gate.unwrap();
        assert!(!gate.ready_to_embed);
        assert!(!gate.refuse_to_embed);
        assert_eq!(gate.reason_codes, ["chunk_over_budget"]);
    }
}

fn exported(document: &StructuredDocumentOut, rag: bool) -> Value {
    let options = ChunkOptions {
        rag,
        ..ChunkOptions::default()
    };
    let export = export_structured_document(document, &options).expect("export");
    serde_json::from_str(&export.chunks).expect("chunks json")
}

#[test]
fn strong_prose_does_not_certify_ocr_code_or_missing_image_tables() {
    for reason in ["ocr_code_review", "image_table_unread"] {
        for score in [0.2, 0.95] {
            let mut document = audited_document(score);
            document
                .metadata
                .audit
                .as_mut()
                .unwrap()
                .warnings
                .push(AuditWarning {
                    code: reason.into(),
                    severity: AuditSeverity::Warning,
                    message: "Check the original image.".into(),
                    page: None,
                });
            let value = exported(&document, true);
            let source = &value["source"];
            if score > 0.9 {
                assert_eq!(source["processing_state"], "partial_needs_ocr_review");
            }
            assert_eq!(source["embed_gate"]["ready_to_embed"], false);
            assert_eq!(source["embed_gate"]["refuse_to_embed"], score < 0.3);
            let chunks = exported(&document, false);
            assert_eq!(chunks["embed_gate"]["ready_to_embed"], false);
            assert!(
                chunks["embed_gate"]["reason_codes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c == reason)
            );
        }
    }
}

#[test]
fn a_middling_readiness_is_not_reported_as_ready_for_rag() {
    let value = exported(&audited_document(0.5), true);

    let source = &value["source"];
    assert_eq!(source["processing_state"], "needs_review");
    assert_eq!(source["embed_gate"]["ready_to_embed"], false);
    assert_eq!(source["embed_gate"]["refuse_to_embed"], false);
    assert!(
        source["embed_gate"]["reason_codes"]
            .as_array()
            .expect("codes")
            .iter()
            .any(|code| code == "below_ready_threshold")
    );
}

#[test]
fn the_embed_gate_names_a_reason_whenever_it_is_not_ready() {
    for readiness in [0.2, 0.5, 0.9] {
        for rag in [false, true] {
            let value = exported(&audited_document(readiness), rag);
            let gate = if rag {
                &value["source"]["embed_gate"]
            } else {
                &value["embed_gate"]
            };
            let ready = gate["ready_to_embed"].as_bool().expect("ready");
            let reasons = gate["reason_codes"].as_array().map_or(0, Vec::len);
            assert_eq!(ready, reasons == 0, "{readiness} {rag} {gate}");
            if rag {
                assert_eq!(
                    value["source"]["processing_state"] == "ready_for_rag",
                    ready,
                    "{readiness} {value}"
                );
            }
        }
    }
}
