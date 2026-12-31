use serde::{Deserialize, Serialize};

use crate::{Bbox, BlockKind, DocumentAudit, MathKind, Mode, OcrBackend, OcrMode, TableType};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredSpanOut {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_coords"
    )]
    pub bbox: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineOut {
    pub text: String,
    pub spans: Vec<StructuredSpanOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub math_kind: Option<MathKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub math_tex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredTableOut {
    pub grid: Vec<Vec<String>>,
    #[serde(rename = "type")]
    pub table_type: Option<TableType>,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContinuationSource {
    pub page: usize,
    pub block_id: String,
}

/// What told that a block is a heading, the least certain first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadingSource {
    Fallback,
    Style,
    Title,
    Numbering,
    Markup,
    Tag,
    Outline,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredBlockOut {
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub continuation_sources: Vec<ContinuationSource>,
    pub page: usize,
    pub block: usize,
    pub kind: BlockKind,
    pub text: String,
    pub lines: Vec<StructuredLineOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_level: Option<usize>,
    pub heading_line_count: usize,
    #[serde(serialize_with = "serialize_coords")]
    pub bbox: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<StructuredTableOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_path: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_level: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub semantic_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_source: Option<HeadingSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredImageOut {
    pub path: String,
    pub bbox: Bbox,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredPageOut {
    pub page: usize,
    pub body_size: f64,
    pub text: String,
    pub blocks: Vec<StructuredBlockOut>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<StructuredImageOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredOutlineEntryOut {
    pub id: String,
    pub title: String,
    pub heading_level: usize,
    pub page: usize,
    pub block: usize,
    #[serde(serialize_with = "serialize_coords")]
    pub bbox: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredMetadataOut {
    pub page_count: usize,
    pub mode: Mode,
    pub ocr_mode: OcrMode,
    pub ocr_backend: OcrBackend,
    pub audit: DocumentAudit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_of_contents: Vec<StructuredOutlineEntryOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredDocumentOut {
    pub metadata: StructuredMetadataOut,
    pub pages: Vec<StructuredPageOut>,
}

fn serialize_coords<S: serde::Serializer>(
    coords: &Option<Vec<f64>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let rounded = coords.as_ref().map(|values| {
        values
            .iter()
            .map(|value| (value * 1_000_000.0).round() / 1_000_000.0)
            .collect::<Vec<_>>()
    });
    rounded.serialize(serializer)
}

pub const STRUCTURED_DOCUMENT_SCHEMA_VERSION: &str = "oximd.structured.v2";
