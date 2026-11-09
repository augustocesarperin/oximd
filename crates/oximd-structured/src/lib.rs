use std::collections::BTreeSet;
use std::sync::LazyLock;

pub mod ast;

mod chunk_text;
mod chunks;

use self::chunk_text::*;
use self::chunks::*;
pub use self::chunks::{build_chunks, table_text_from_grid};
use oximd_core::{
    AI_CHUNKS_SCHEMA_VERSION, AI_RAG_SCHEMA_VERSION, AiChunkDocumentOut, AiChunkOut, AiRagChunkOut,
    AiRagDocumentOut, AiRagSourceOut, BlockKind, ChunkKind, ChunkQualityOut, DEFAULT_BODY_SIZE,
    DEFAULT_CHUNK_MAX_CHARS, DEFAULT_CHUNK_MAX_TOKENS, DocumentAstNode, EMBED_READY_THRESHOLD,
    EMBED_REFUSE_THRESHOLD, EmbedGateOut, STRUCTURED_DOCUMENT_SCHEMA_VERSION, StructuredBlockOut,
    StructuredDocumentOut, StructuredMetadataOut, StructuredPageOut, StructuredPageRecord, median,
};
use oximd_markdown::render_markdown_table;
use regex::Regex;
use serde::Serialize;

#[derive(Clone, Copy, Debug)]
pub struct ChunkOptions {
    pub max_chars: usize,
    pub max_tokens: usize,
    pub rag: bool,
    pub merge_peers: bool,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_chars: DEFAULT_CHUNK_MAX_CHARS,
            max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            rag: false,
            merge_peers: true,
        }
    }
}

impl ChunkOptions {
    fn budget(&self) -> ChunkBudget {
        ChunkBudget::new(self.max_chars, self.max_tokens, self.rag)
    }
}

#[derive(Debug)]
pub struct StructuredExport {
    pub json: String,
    pub chunks: String,
}

#[derive(Serialize)]
struct StructuredJson<'a> {
    schema_version: &'static str,
    document_type: &'static str,
    metadata: &'a StructuredMetadataOut,
    document_node: DocumentAstNode,
    pages: &'a [StructuredPageOut],
}

pub fn export_structured_document(
    document: &StructuredDocumentOut,
    options: &ChunkOptions,
) -> serde_json::Result<StructuredExport> {
    Ok(StructuredExport {
        json: export_document_json(document)?,
        chunks: export_chunks_json(document, options)?,
    })
}

pub fn export_document_json(document: &StructuredDocumentOut) -> serde_json::Result<String> {
    serde_json::to_string(&StructuredJson {
        schema_version: STRUCTURED_DOCUMENT_SCHEMA_VERSION,
        document_type: "structured_document",
        metadata: &document.metadata,
        document_node: ast::build_document_ast(document),
        pages: &document.pages,
    })
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ChunkExport {
    Standard(Box<AiChunkDocumentOut>),
    Rag(Box<AiRagDocumentOut>),
}

impl ChunkExport {
    pub fn embed_gate(&self) -> Option<&EmbedGateOut> {
        match self {
            Self::Standard(chunks) => chunks.embed_gate.as_ref(),
            Self::Rag(chunks) => chunks.source.embed_gate.as_ref(),
        }
    }
}

pub fn export_chunks_json(
    document: &StructuredDocumentOut,
    options: &ChunkOptions,
) -> serde_json::Result<String> {
    serde_json::to_string(&build_chunks(document, options))
}

const SAME_STYLE_SIZE_RATIO: f64 = 1.05;
const PAGES_PER_RECURRENCE: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub struct SizeProfile {
    pub body_size: f64,
    pub heading_sizes: Vec<f64>,
}

struct SizedLine {
    size: f64,
    chars: usize,
    page: usize,
}

struct SizeCluster {
    smallest: f64,
    size: f64,
    weight: usize,
    pages: BTreeSet<usize>,
}

pub fn build_document_profile_from_structured_records(
    pages: &[StructuredPageRecord],
    body_sizes: &[f64],
    max_heading_levels: usize,
) -> SizeProfile {
    let lines: Vec<SizedLine> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, blocks)| blocks.iter().map(move |block| (page, block)))
        .filter(|(_, block)| block.semantic_role.as_deref() != Some("furniture"))
        .flat_map(|(page, block)| {
            block
                .raw_lines
                .iter()
                .zip(&block.line_sizes)
                .map(move |(line, &size)| SizedLine {
                    size,
                    chars: line.trim().chars().count(),
                    page,
                })
        })
        .filter(|line| line.chars > 0 && line.size > 0.0)
        .collect();

    let fallback_body =
        median(body_sizes.iter().copied().filter(|size| *size > 0.0)).unwrap_or(DEFAULT_BODY_SIZE);
    let clusters = size_clusters(lines);
    let Some(dominant) = clusters
        .iter()
        .max_by(|a, b| a.weight.cmp(&b.weight).then(a.size.total_cmp(&b.size)))
    else {
        return SizeProfile {
            body_size: fallback_body,
            heading_sizes: Vec::new(),
        };
    };

    let recurring = (pages.len() / PAGES_PER_RECURRENCE).max(pages.len().min(2));
    let body_size = fallback_body.max(dominant.size);
    let mut heading_sizes: Vec<f64> = clusters
        .iter()
        .filter(|cluster| cluster.pages.len() >= recurring)
        .filter(|cluster| cluster.smallest > body_size * SAME_STYLE_SIZE_RATIO)
        .map(|cluster| cluster.smallest)
        .collect();
    heading_sizes.sort_by(|a, b| b.total_cmp(a));
    heading_sizes.truncate(max_heading_levels);

    SizeProfile {
        body_size,
        heading_sizes,
    }
}

fn size_clusters(mut lines: Vec<SizedLine>) -> Vec<SizeCluster> {
    lines.sort_by(|a, b| a.size.total_cmp(&b.size));
    let mut clusters: Vec<SizeCluster> = Vec::new();
    let mut weighted_sum = 0.0;
    for line in lines {
        match clusters.last_mut() {
            Some(cluster) if line.size <= cluster.smallest * SAME_STYLE_SIZE_RATIO => {
                cluster.weight += line.chars;
                cluster.pages.insert(line.page);
                weighted_sum += line.size * line.chars as f64;
                cluster.size = weighted_sum / cluster.weight as f64;
            }
            _ => {
                weighted_sum = line.size * line.chars as f64;
                clusters.push(SizeCluster {
                    smallest: line.size,
                    size: line.size,
                    weight: line.chars,
                    pages: BTreeSet::from([line.page]),
                });
            }
        }
    }
    clusters
}

#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod tests;
