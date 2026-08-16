use std::collections::BTreeSet;
use std::fs;

pub mod ast;

mod chunk_text;
mod chunks;

use self::chunk_text::*;
use self::chunks::*;
use oximd_core::{
    AI_CHUNKS_SCHEMA_VERSION, AI_RAG_SCHEMA_VERSION, AiChunkDocumentOut, AiChunkOut, AiRagChunkOut,
    AiRagDocumentOut, AiRagSourceOut, DEFAULT_CHUNK_MAX_CHARS, DEFAULT_CHUNK_MAX_TOKENS,
    EMBED_READY_THRESHOLD, EMBED_REFUSE_THRESHOLD, EmbedGateOut,
    STRUCTURED_DOCUMENT_SCHEMA_VERSION, StructuredBlockOut, StructuredDocumentOut,
    StructuredPageRecord, StructuredTableOut,
};
use oximd_core::{DocumentAstNode, StructuredMetadataOut, StructuredPageOut};
use oximd_markdown::{estimate_table_row_capacity, render_markdown_table};
use serde::Serialize;

pub fn export_structured_document(
    document: &StructuredDocumentOut,
) -> Result<(String, String), String> {
    export_structured_document_with_chunk_options(
        document,
        DEFAULT_CHUNK_MAX_CHARS,
        DEFAULT_CHUNK_MAX_TOKENS,
        false,
    )
}

pub fn export_structured_document_with_chunk_config(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Result<(String, String), String> {
    export_structured_document_with_chunk_options(
        document,
        chunk_max_chars,
        chunk_max_tokens,
        false,
    )
}

pub fn export_structured_document_with_chunk_options(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
    ai_rag: bool,
) -> Result<(String, String), String> {
    export_structured_document_with_chunk_controls(
        document,
        chunk_max_chars,
        chunk_max_tokens,
        ai_rag,
        true,
    )
}

#[derive(Serialize)]
struct StructuredJson<'a> {
    schema_version: &'static str,
    document_type: &'static str,
    metadata: &'a StructuredMetadataOut,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_node: Option<DocumentAstNode>,
    pages: &'a [StructuredPageOut],
}

pub fn export_structured_document_with_chunk_controls(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
    ai_rag: bool,
    merge_peers: bool,
) -> Result<(String, String), String> {
    let json_text = serde_json::to_string(&StructuredJson {
        schema_version: STRUCTURED_DOCUMENT_SCHEMA_VERSION,
        document_type: "structured_document",
        metadata: &document.metadata,
        document_node: crate::ast::build_document_ast(document),
        pages: &document.pages,
    })
    .map_err(|err| err.to_string())?;
    let chunk_document =
        build_ai_chunk_document(document, chunk_max_chars, chunk_max_tokens, merge_peers);
    let chunks_text = if ai_rag {
        serde_json::to_string(&build_ai_rag_document(document, &chunk_document))
    } else {
        serde_json::to_string(&chunk_document)
    }
    .map_err(|err| err.to_string())?;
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

pub const SAME_STYLE_SIZE_RATIO: f64 = 1.05;

struct SizeCluster {
    smallest: f64,
    size: f64,
    weight: usize,
    pages: std::collections::BTreeSet<usize>,
}

pub fn build_document_profile_from_structured_records(
    pages: &[StructuredPageRecord],
    body_sizes: &[f64],
    max_heading_levels: usize,
) -> (f64, Vec<f64>) {
    let mut weighted_sizes: Vec<(f64, usize, usize)> = Vec::new();
    for (page_index, page) in pages.iter().enumerate() {
        for block in page {
            for (line, size) in block.raw_lines.iter().zip(block.line_sizes.iter()) {
                let line = line.trim();
                if !line.is_empty() && *size > 0.0 {
                    weighted_sizes.push((*size, line.chars().count(), page_index));
                }
            }
        }
    }

    let mut fallback_sizes: Vec<f64> = body_sizes
        .iter()
        .copied()
        .filter(|size| *size > 0.0)
        .collect();
    fallback_sizes.sort_by(f64::total_cmp);
    let fallback_body = match fallback_sizes.len() {
        0 => 11.0,
        len if len % 2 == 1 => fallback_sizes[len / 2],
        len => 0.5 * (fallback_sizes[len / 2 - 1] + fallback_sizes[len / 2]),
    };

    let clusters = size_clusters(weighted_sizes);
    let Some(dominant) = clusters
        .iter()
        .max_by(|a, b| a.weight.cmp(&b.weight).then(a.size.total_cmp(&b.size)))
    else {
        return (fallback_body, Vec::new());
    };

    let recurring = pages.len().min(2);
    let body_size = fallback_body.max(dominant.size);
    let mut heading_sizes: Vec<f64> = clusters
        .iter()
        .filter(|cluster| cluster.pages.len() >= recurring)
        .filter(|cluster| cluster.smallest > body_size * SAME_STYLE_SIZE_RATIO)
        .map(|cluster| cluster.size)
        .collect();
    heading_sizes.sort_by(|a, b| b.total_cmp(a));
    heading_sizes.truncate(max_heading_levels);

    (body_size, heading_sizes)
}

fn size_clusters(mut weighted_sizes: Vec<(f64, usize, usize)>) -> Vec<SizeCluster> {
    weighted_sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut clusters: Vec<SizeCluster> = Vec::new();
    let mut weighted_sum = 0.0;
    for (size, weight, page) in weighted_sizes {
        match clusters.last_mut() {
            Some(cluster) if size <= cluster.smallest * SAME_STYLE_SIZE_RATIO => {
                cluster.weight += weight;
                cluster.pages.insert(page);
                weighted_sum += size * weight as f64;
                cluster.size = weighted_sum / cluster.weight.max(1) as f64;
            }
            _ => {
                weighted_sum = size * weight as f64;
                clusters.push(SizeCluster {
                    smallest: size,
                    size,
                    weight,
                    pages: std::collections::BTreeSet::from([page]),
                });
            }
        }
    }
    clusters
}

#[cfg(test)]
mod capacity_tests;
#[cfg(test)]
mod tests;
