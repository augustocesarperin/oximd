use serde::{Deserialize, Serialize};

use crate::Bbox;

pub const CHUNKS_SCHEMA_VERSION: &str = "oximd.chunks.v2";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChunkKind {
    #[default]
    SectionText,
    List,
    Caption,
    Footnote,
    Code,
    Table,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChunkPageBox {
    pub page: usize,
    pub bbox: Bbox,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChunkOut {
    pub chunk_id: String,
    pub kind: ChunkKind,
    pub heading_path: Vec<String>,
    pub page_start: usize,
    pub page_end: usize,
    pub text: String,
    pub token_estimate: usize,
    pub block_ids: Vec<String>,
    pub page_bboxes: Vec<ChunkPageBox>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChunkDocumentOut {
    pub schema_version: String,
    pub page_count: usize,
    pub chunks: Vec<ChunkOut>,
}
