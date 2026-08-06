use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod block_kind;
mod error;
pub use block_kind::BlockKind;
pub use error::Error;

mod page_router;
pub use page_router::{
    OcrDecision, PAGE_ROUTER_SCHEMA_VERSION, PageClass, PageRouteOut, PageRouteSignals,
    PageRouterAuditOut, REASON_BLANK_PAGE, REASON_FORCE_PAGE_UNRESOLVED, REASON_HAS_IMAGES_NO_TEXT,
    REASON_LOW_CONFIDENCE, REASON_LOW_DENSITY, REASON_MIXED_CONTENT, REASON_NATIVE_CLEAN,
    REASON_NEEDS_OCR_HINT, REASON_REPLACEMENT_CHARS, REASON_SUSPICIOUS_ENCODING,
    REASON_TABLEY_SKIP, classify_page, classify_pages_from_audits, signals_from_page_audit,
};

mod table_honesty;
pub use table_honesty::{
    TABLE_HONESTY_SCHEMA_VERSION, TableHonestyAuditOut, count_markdown_pipe_rows,
    empty_table_honesty_audit,
};

pub const LARGE_DOCUMENT_PAGE_THRESHOLD: usize = 500;

pub fn is_large_document(page_count: usize) -> bool {
    page_count >= LARGE_DOCUMENT_PAGE_THRESHOLD
}

pub const PUBLIC_MODE_CHOICES: &[&str] = &["clean", "fast"];
pub const DEFAULT_CHUNK_MAX_CHARS: usize = 3_200;
pub const DEFAULT_CHUNK_MAX_TOKENS: usize = 700;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PdfAnalysis {
    pub page_count: usize,
    pub has_images: bool,
    pub is_scanned: bool,
    pub has_tables: bool,
    pub has_encoding_issues: bool,
    pub avg_chars_per_page: usize,
    pub recommended_processing: String,
    pub risk_signals: Vec<String>,
    pub confidence: f64,
    pub audit: Option<DocumentAudit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_routing: Vec<PageRoutingProfileOut>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PageRoutingKindOut {
    NativeText,
    ScannedPage,
    HybridPage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageRoutingProfileOut {
    pub page: usize,
    pub kind: PageRoutingKindOut,
    pub garbled_text: bool,
    pub multi_column: bool,
    pub table_heavy: bool,
    pub code_heavy: bool,
    pub likely_needs_ocr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuditSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuditWarning {
    pub code: String,
    pub severity: AuditSeverity,
    pub message: String,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextSpacingAudit {
    pub line_count: usize,
    pub boundary_count: usize,
    pub inserted_space_count: usize,
    pub tight_join_count: usize,
    pub suspicious_split_count: usize,
    pub suspicious_fused_count: usize,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<String>,
}

impl Default for TextSpacingAudit {
    fn default() -> Self {
        Self {
            line_count: 0,
            boundary_count: 0,
            inserted_space_count: 0,
            tight_join_count: 0,
            suspicious_split_count: 0,
            suspicious_fused_count: 0,
            confidence: 1.0,
            samples: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PageClassifierSignals {
    #[serde(default)]
    pub text_op_density: f64,
    #[serde(default)]
    pub image_op_count: usize,
    #[serde(default)]
    pub invisible_text_ratio: f64,
    #[serde(default)]
    pub replacement_char_ratio: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_coverage: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PageSignals {
    pub image_count: usize,
    pub image_coverage: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageAudit {
    pub page: usize,
    pub confidence: f64,
    pub text_chars: usize,
    pub text_density: f64,
    pub alpha_ratio: f64,
    pub whitespace_ratio: f64,
    pub suspicious_encoding: bool,
    pub suspicious_reading_order: bool,
    pub suspicious_tables: bool,
    pub suspicious_math: bool,
    pub suspicious_columns: bool,
    pub needs_ocr: bool,
    #[serde(default)]
    pub spacing: TextSpacingAudit,
    #[serde(default)]
    pub classifier: PageClassifierSignals,
    pub warnings: Vec<AuditWarning>,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TextCoverageAudit {
    pub recall: f64,
    pub precision: f64,
    pub pages_with_loss: Vec<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DocumentAudit {
    pub confidence: f64,
    #[serde(default)]
    pub readiness_score: f64,
    #[serde(default)]
    pub furniture_blocks: usize,
    pub pages_requiring_attention: Vec<usize>,
    pub suspicious_encoding: bool,
    pub suspicious_reading_order: bool,
    pub suspicious_tables: bool,
    pub suspicious_math: bool,
    pub ocr_recommended: bool,
    pub warnings: Vec<AuditWarning>,
    pub recommendations: Vec<String>,
    pub pages: Vec<PageAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_router: Option<PageRouterAuditOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_honesty: Option<TableHonestyAuditOut>,
    #[serde(default)]
    pub outline_applied: bool,
    #[serde(default)]
    pub struct_tree_used: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_coverage: Option<TextCoverageAudit>,
}

pub fn compute_readiness_score(audit: &DocumentAudit) -> f64 {
    let mut score = audit.confidence;
    if audit.ocr_recommended {
        score -= 0.25;
    }
    if audit.suspicious_encoding {
        score -= 0.12;
    }
    if audit.suspicious_reading_order {
        score -= 0.08;
    }
    if audit.suspicious_tables {
        score -= 0.06;
    }
    if !audit.pages_requiring_attention.is_empty() {
        let ratio = audit.pages_requiring_attention.len() as f64 / audit.pages.len().max(1) as f64;
        score -= ratio * 0.15;
    }
    let replacement = audit
        .pages
        .iter()
        .map(|page| page.classifier.replacement_char_ratio)
        .sum::<f64>()
        / audit.pages.len().max(1) as f64;
    score -= replacement * 0.20;
    if let Some(router) = audit.page_router.as_ref() {
        if router.force_page_count > 0 {
            let ratio = router.force_page_count as f64 / router.pages.len().max(1) as f64;
            score -= ratio * 0.20;
        }
        if router.pages.iter().any(|route| {
            route
                .reasons
                .iter()
                .any(|reason| reason == REASON_FORCE_PAGE_UNRESOLVED)
        }) {
            score -= 0.15;
        }
    }
    score.clamp(0.0, 1.0)
}

pub fn audit_average_page_confidence(audit: &DocumentAudit) -> Option<f64> {
    if audit.pages.is_empty() {
        return None;
    }
    Some(audit.pages.iter().map(|page| page.confidence).sum::<f64>() / audit.pages.len() as f64)
}

pub fn audit_reliable_page_confidence(audit: &DocumentAudit) -> Option<f64> {
    let mut sum = 0.0;
    let mut count = 0usize;
    for page in &audit.pages {
        if page.confidence >= 0.75 {
            sum += page.confidence;
            count += 1;
        }
    }
    if count == 0 {
        None
    } else {
        Some(sum / count as f64)
    }
}

pub fn audit_low_confidence_pages(audit: &DocumentAudit) -> Vec<usize> {
    audit
        .pages
        .iter()
        .filter(|page| page.confidence < 0.75)
        .map(|page| page.page)
        .collect()
}

pub fn audit_confidence_adjustment_reason(audit: &DocumentAudit) -> Option<&'static str> {
    let average = audit_average_page_confidence(audit)?;
    if average <= audit.confidence + 0.01 {
        return None;
    }

    if audit.ocr_recommended && audit.confidence <= 0.650_001 {
        return Some("blocking_ocr_or_unusable_text");
    }

    if audit.suspicious_encoding
        || audit.suspicious_math
        || audit.suspicious_reading_order
        || audit.suspicious_tables
    {
        return Some("document_risk_adjustment");
    }

    if !audit.pages_requiring_attention.is_empty()
        && audit.pages.iter().any(|page| page.confidence < 0.75)
    {
        return Some("low_confidence_pages");
    }

    Some("risk_adjusted_document_confidence")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DocumentInfo {
    pub filename: String,
    pub path: String,
    pub size_bytes: u64,
    pub size_mb: f64,
    pub extension: String,
    pub file_hash: String,
    pub native_capabilities: Vec<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    pub keywords: Option<String>,
    pub format: Option<String>,
    pub encryption: Option<String>,
    pub creation_date: Option<String>,
    pub mod_date: Option<String>,
    pub analysis: Option<PdfAnalysis>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CacheStats {
    pub entries: usize,
    pub total_size_bytes: u64,
    pub total_size_mb: f64,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConvertPaths {
    pub output_md: String,
    pub output_json: Option<String>,
    pub output_chunks: Option<String>,
    #[serde(default)]
    pub output_audit: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConvertRequest {
    pub input_pdf: String,
    pub pdf_password: Option<String>,
    pub paths: ConvertPaths,
    pub options: Options,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReadRequest {
    pub input_pdf: String,
    pub pdf_password: Option<String>,
    pub options: Options,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Options {
    pub ocr_mode: String,
    pub ocr_backend: String,
    #[serde(default)]
    pub ocr_language: Option<String>,
    #[serde(default)]
    pub tesseract_data_dir: Option<String>,
    pub profile: String,
    pub content_mode: String,
    pub preview_only: bool,
    pub caps_to_headings: bool,
    pub defragment_short: bool,
    pub heading_size_ratio: f64,
    pub orphan_max_len: usize,
    pub remove_headers_footers: bool,
    pub insert_page_breaks: bool,
    pub export_images: bool,
    pub export_json: bool,
    pub export_chunks: bool,
    #[serde(default)]
    pub export_audit: bool,
    #[serde(default)]
    pub strict_quality: bool,
    pub chunk_max_chars: usize,
    pub chunk_max_tokens: usize,
    #[serde(default = "default_chunk_merge_peers")]
    pub chunk_merge_peers: bool,
    #[serde(default)]
    pub ai_rag: bool,
    #[serde(default)]
    pub strict_embed: bool,
}

fn default_chunk_merge_peers() -> bool {
    true
}

pub type RenderSpanInput = (String, f64, bool, bool, bool, Option<(f64, f64, f64, f64)>);
pub type TransformSpanInput = (String, f64);
pub type TransformLineInput = Vec<TransformSpanInput>;
pub type TransformBlockInput = (Vec<TransformLineInput>, Option<(f64, f64, f64, f64)>, bool);
pub type TransformDropBlockPlan = Vec<Vec<usize>>;
pub type TransformBulletBlockPlan = Vec<(usize, bool, String)>;
pub type TransformLineKeepBlockPlan = Vec<usize>;
pub type TransformPagePlan = (
    Vec<TransformDropBlockPlan>,
    Vec<TransformBulletBlockPlan>,
    Vec<TransformLineKeepBlockPlan>,
    Vec<usize>,
);
pub type StructuredLinePayload = (String, Vec<RenderSpanInput>, Option<String>, Option<String>);
pub type StructuredBlockInput = (
    usize,
    String,
    Vec<String>,
    Vec<f64>,
    Vec<StructuredLinePayload>,
    Option<(f64, f64, f64, f64)>,
    Option<Vec<Vec<String>>>,
    Option<String>,
    f64,
    Option<String>,
);
pub type StructuredPageRecord = Vec<StructuredBlockRecord>;
pub type StructuredDocumentRecord = Vec<StructuredPageRecord>;
pub type StructuredPlanItem = (
    usize,
    BlockKind,
    Option<usize>,
    Option<String>,
    usize,
    Vec<String>,
    Option<String>,
    Option<usize>,
    Option<String>,
    Option<String>,
);
pub type StructuredPlanPages = Vec<Vec<StructuredPlanItem>>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredSpanRecord {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub is_monospace: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<(f64, f64, f64, f64)>,
}

impl StructuredSpanRecord {
    pub fn to_wire(self) -> RenderSpanInput {
        (
            self.text,
            self.size,
            self.bold,
            self.italic,
            self.is_monospace,
            self.bbox,
        )
    }

    pub fn from_wire(value: &RenderSpanInput) -> Self {
        Self {
            text: value.0.clone(),
            size: value.1,
            bold: value.2,
            italic: value.3,
            is_monospace: value.4,
            bbox: value.5,
        }
    }

    pub fn from_wire_owned(value: RenderSpanInput) -> Self {
        Self {
            text: value.0,
            size: value.1,
            bold: value.2,
            italic: value.3,
            is_monospace: value.4,
            bbox: value.5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineRecord {
    pub text: String,
    pub spans: Vec<StructuredSpanRecord>,
    pub math_kind: Option<String>,
    pub math_tex: Option<String>,
}

impl StructuredLineRecord {
    pub fn has_exact_positioned_text(&self) -> bool {
        !self.spans.is_empty()
            && self.spans.iter().all(|span| span.bbox.is_some())
            && self
                .spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
                .trim()
                == self.text.trim()
    }

    pub fn to_wire(self) -> StructuredLinePayload {
        (
            self.text,
            self.spans
                .into_iter()
                .map(StructuredSpanRecord::to_wire)
                .collect(),
            self.math_kind,
            self.math_tex,
        )
    }

    pub fn from_wire(value: &StructuredLinePayload) -> Self {
        Self {
            text: value.0.clone(),
            spans: value
                .1
                .iter()
                .map(StructuredSpanRecord::from_wire)
                .collect(),
            math_kind: value.2.clone(),
            math_tex: value.3.clone(),
        }
    }

    pub fn from_wire_owned(value: StructuredLinePayload) -> Self {
        Self {
            text: value.0,
            spans: value
                .1
                .into_iter()
                .map(StructuredSpanRecord::from_wire_owned)
                .collect(),
            math_kind: value.2,
            math_tex: value.3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredBlockRecord {
    pub index: usize,
    pub text: String,
    pub raw_lines: Vec<String>,
    pub line_sizes: Vec<f64>,
    pub lines: Vec<StructuredLineRecord>,
    pub bbox: Option<(f64, f64, f64, f64)>,
    pub table_grid: Option<Vec<Vec<String>>>,
    pub table_type: Option<String>,
    pub table_score: f64,
    pub semantic_role: Option<String>,
}

impl StructuredBlockRecord {
    pub fn from_wire(value: &StructuredBlockInput) -> Self {
        Self {
            index: value.0,
            text: value.1.clone(),
            raw_lines: value.2.clone(),
            line_sizes: value.3.clone(),
            lines: value
                .4
                .iter()
                .map(StructuredLineRecord::from_wire)
                .collect(),
            bbox: value.5,
            table_grid: value.6.clone(),
            table_type: value.7.clone(),
            table_score: value.8,
            semantic_role: value.9.clone(),
        }
    }

    pub fn from_wire_owned(value: StructuredBlockInput) -> Self {
        Self {
            index: value.0,
            text: value.1,
            raw_lines: value.2,
            line_sizes: value.3,
            lines: value
                .4
                .into_iter()
                .map(StructuredLineRecord::from_wire_owned)
                .collect(),
            bbox: value.5,
            table_grid: value.6,
            table_type: value.7,
            table_score: value.8,
            semantic_role: value.9,
        }
    }

    pub fn to_wire(self) -> StructuredBlockInput {
        (
            self.index,
            self.text,
            self.raw_lines,
            self.line_sizes,
            self.lines
                .into_iter()
                .map(StructuredLineRecord::to_wire)
                .collect(),
            self.bbox,
            self.table_grid,
            self.table_type,
            self.table_score,
            self.semantic_role,
        )
    }
}

pub fn structured_page_from_wire(page: &[StructuredBlockInput]) -> StructuredPageRecord {
    page.iter().map(StructuredBlockRecord::from_wire).collect()
}

pub fn structured_page_from_wire_owned(page: Vec<StructuredBlockInput>) -> StructuredPageRecord {
    page.into_iter()
        .map(StructuredBlockRecord::from_wire_owned)
        .collect()
}

pub fn structured_page_to_wire(page: &[StructuredBlockRecord]) -> Vec<StructuredBlockInput> {
    page.iter()
        .cloned()
        .map(StructuredBlockRecord::to_wire)
        .collect()
}

pub fn structured_document_from_wire(
    pages: &[Vec<StructuredBlockInput>],
) -> StructuredDocumentRecord {
    pages
        .iter()
        .map(|page| structured_page_from_wire(page.as_slice()))
        .collect()
}

pub fn structured_document_from_wire_owned(
    pages: Vec<Vec<StructuredBlockInput>>,
) -> StructuredDocumentRecord {
    pages
        .into_iter()
        .map(structured_page_from_wire_owned)
        .collect()
}

pub fn structured_document_to_wire(
    pages: &[StructuredPageRecord],
) -> Vec<Vec<StructuredBlockInput>> {
    pages
        .iter()
        .map(|page| structured_page_to_wire(page.as_slice()))
        .collect()
}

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
    pub math_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub math_tex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredTableOut {
    pub grid: Vec<Vec<String>>,
    #[serde(rename = "type")]
    pub table_type: Option<String>,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredBlockOut {
    pub id: String,
    pub page: usize,
    pub block: usize,
    pub kind: String,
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
    pub heading_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredPageOut {
    pub page: usize,
    pub body_size: f64,
    pub text: String,
    pub blocks: Vec<StructuredBlockOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DocumentRoutingProfileOut {
    pub document_kind: String,
    pub front_matter_likely: bool,
    pub back_matter_likely: bool,
    pub multi_column: bool,
    pub table_heavy: bool,
    pub code_heavy: bool,
    pub aggressive_cleanup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DocumentAstNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_coords"
    )]
    pub bbox: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<StructuredTableOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_ref: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub children: Vec<DocumentAstNode>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
    pub profile: String,
    pub ocr_mode: String,
    pub ocr_backend: String,
    pub preview_only: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_audit_summary"
    )]
    pub audit: Option<DocumentAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_routing: Option<DocumentRoutingProfileOut>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_of_contents: Vec<StructuredOutlineEntryOut>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_routing: Vec<PageRoutingProfileOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_router: Option<PageRouterAuditOut>,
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

#[derive(Serialize)]
struct AuditSummary<'a> {
    #[serde(flatten)]
    audit: &'a DocumentAudit,
    #[serde(skip_serializing_if = "Option::is_none")]
    average_page_confidence: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reliable_page_confidence: Option<f64>,
    low_confidence_pages: Vec<usize>,
    confidence_is_adjusted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    confidence_adjustment_reason: Option<&'static str>,
}

fn serialize_audit_summary<S: serde::Serializer>(
    audit: &Option<DocumentAudit>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    audit
        .as_ref()
        .map(|audit| {
            let reason = audit_confidence_adjustment_reason(audit);
            AuditSummary {
                audit,
                average_page_confidence: audit_average_page_confidence(audit),
                reliable_page_confidence: audit_reliable_page_confidence(audit),
                low_confidence_pages: audit_low_confidence_pages(audit),
                confidence_is_adjusted: reason.is_some(),
                confidence_adjustment_reason: reason,
            }
        })
        .serialize(serializer)
}

pub const STRUCTURED_DOCUMENT_SCHEMA_VERSION: &str = "oximd.structured.v2";
pub const AI_CHUNKS_SCHEMA_VERSION: &str = "oximd.chunks.v2";
pub const AI_RAG_SCHEMA_VERSION: &str = "oximd.ai_rag.v2";
pub const EMBED_READY_THRESHOLD: f64 = 0.70;
pub const EMBED_REFUSE_THRESHOLD: f64 = 0.35;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredDocumentEnvelopeOut {
    pub schema_version: String,
    pub document_type: String,
    pub metadata: StructuredMetadataOut,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_node: Option<DocumentAstNode>,
    pub pages: Vec<StructuredPageOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CompiledStructuredArtifacts {
    pub document: StructuredDocumentOut,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EmbedGateOut {
    pub readiness_score: f64,
    pub ready_to_embed: bool,
    pub refuse_to_embed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reason_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiChunkOut {
    pub chunk_id: String,
    pub heading_path: Vec<String>,
    pub page_start: usize,
    pub page_end: usize,
    pub block_ids: Vec<String>,
    pub kind: String,
    pub text: String,
    pub markdown: String,
    pub full_text: String,
    pub token_estimate: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_source: Option<String>,
    #[serde(default = "default_chunk_region")]
    pub region: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_coords"
    )]
    pub bbox: Option<Vec<f64>>,
    pub confidence: f64,
    pub warnings: Vec<String>,
}

fn default_chunk_region() -> String {
    "body".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChunkQualityOut {
    pub size_compliance: f64,
    pub table_intact: bool,
    pub chunk_count: usize,
    pub in_budget_count: usize,
    pub table_chunk_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiChunkDocumentOut {
    pub schema_version: String,
    pub document_type: String,
    pub metadata: StructuredMetadataOut,
    pub chunk_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embed_gate: Option<EmbedGateOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_quality: Option<ChunkQualityOut>,
    pub chunks: Vec<AiChunkOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiRagSourceOut {
    pub page_count: usize,
    pub profile: String,
    pub ocr_mode: String,
    pub ocr_backend: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processing_state: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recommended_next_steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refuse_to_embed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embed_gate: Option<EmbedGateOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiRagChunkOut {
    pub chunk_id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub block_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub section_path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    pub page_start: usize,
    pub page_end: usize,
    pub answer_text: String,
    pub dense_text: String,
    pub answer_token_estimate: usize,
    pub dense_token_estimate: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_source: Option<String>,
    #[serde(default = "default_chunk_region")]
    pub region: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_coords"
    )]
    pub bbox: Option<Vec<f64>>,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiRagDocumentOut {
    pub schema_version: String,
    pub document_type: String,
    pub source: AiRagSourceOut,
    pub chunk_count: usize,
    pub chunks: Vec<AiRagChunkOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayoutInspectBlock {
    pub id: String,
    pub page: usize,
    pub block: usize,
    pub kind: String,
    pub text: String,
    pub text_chars: usize,
    pub raw_lines: Vec<String>,
    pub line_sizes: Vec<f64>,
    pub lines: Vec<StructuredLineOut>,
    pub heading_level: Option<usize>,
    pub heading_line_count: usize,
    #[serde(serialize_with = "serialize_coords")]
    pub bbox: Option<Vec<f64>>,
    pub table: Option<StructuredTableOut>,
    pub section_path: Option<Vec<String>>,
    pub section_title: Option<String>,
    pub section_level: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayoutInspectPage {
    pub page: usize,
    pub body_size: f64,
    pub text_chars: usize,
    pub block_count: usize,
    pub audit: PageAudit,
    pub blocks: Vec<LayoutInspectBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayoutInspectMetadata {
    pub page_count: usize,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub profile: String,
    pub ocr_mode: String,
    pub ocr_backend: String,
    pub content_mode: String,
    pub preview_only: bool,
    pub caps_to_headings: bool,
    pub remove_headers_footers: bool,
    pub insert_page_breaks: bool,
    pub audit: DocumentAudit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_routing: Vec<PageRoutingProfileOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayoutInspectDocument {
    pub path: String,
    pub filename: String,
    pub metadata: LayoutInspectMetadata,
    pub pages: Vec<LayoutInspectPage>,
}

pub type StructuredSpanWire = (String, f64, bool, bool);
pub type StructuredLineWire = (
    String,
    Vec<StructuredSpanWire>,
    Option<String>,
    Option<String>,
);
pub type StructuredTableWire = (Vec<Vec<String>>, Option<String>, f64);
pub type StructuredBlockWire = (
    (String, usize, usize, String, String),
    Vec<StructuredLineWire>,
    Option<usize>,
    usize,
    Option<Vec<f64>>,
    Option<StructuredTableWire>,
    Option<Vec<String>>,
    Option<String>,
    Option<usize>,
);
pub type StructuredPageWire = (usize, f64, String, Vec<StructuredBlockWire>);
pub type StructuredMetadataWire = (
    usize,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    bool,
    Option<DocumentAudit>,
    Option<DocumentRoutingProfileOut>,
    Vec<PageRoutingProfileOut>,
);
pub type StructuredDocumentWire = (StructuredMetadataWire, Vec<StructuredPageWire>);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredSpanData {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
}

impl StructuredSpanData {
    pub fn into_wire(self) -> StructuredSpanWire {
        (self.text, self.size, self.bold, self.italic)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineData {
    pub text: String,
    pub spans: Vec<StructuredSpanData>,
    pub math_kind: Option<String>,
    pub math_tex: Option<String>,
}

impl StructuredLineData {
    pub fn into_wire(self) -> StructuredLineWire {
        (
            self.text,
            self.spans
                .into_iter()
                .map(StructuredSpanData::into_wire)
                .collect(),
            self.math_kind,
            self.math_tex,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredTableData {
    pub grid: Vec<Vec<String>>,
    pub table_type: Option<String>,
    pub score: f64,
}

impl StructuredTableData {
    pub fn into_wire(self) -> StructuredTableWire {
        (self.grid, self.table_type, self.score)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredBlockData {
    pub id: String,
    pub page: usize,
    pub block: usize,
    pub kind: String,
    pub text: String,
    pub lines: Vec<StructuredLineData>,
    pub heading_level: Option<usize>,
    pub heading_line_count: usize,
    pub bbox: Option<Vec<f64>>,
    pub table: Option<StructuredTableData>,
    pub section_path: Option<Vec<String>>,
    pub section_title: Option<String>,
    pub section_level: Option<usize>,
}

impl StructuredBlockData {
    pub fn into_wire(self) -> StructuredBlockWire {
        (
            (self.id, self.page, self.block, self.kind, self.text),
            self.lines
                .into_iter()
                .map(StructuredLineData::into_wire)
                .collect(),
            self.heading_level,
            self.heading_line_count,
            self.bbox,
            self.table.map(StructuredTableData::into_wire),
            self.section_path,
            self.section_title,
            self.section_level,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredPageData {
    pub page: usize,
    pub body_size: f64,
    pub text: String,
    pub blocks: Vec<StructuredBlockData>,
}

impl StructuredPageData {
    pub fn into_wire(self) -> StructuredPageWire {
        (
            self.page,
            self.body_size,
            self.text,
            self.blocks
                .into_iter()
                .map(StructuredBlockData::into_wire)
                .collect(),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredMetadataData {
    pub page_count: usize,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub profile: String,
    pub ocr_mode: String,
    pub ocr_backend: String,
    pub preview_only: bool,
    pub audit: Option<DocumentAudit>,
    pub document_routing: Option<DocumentRoutingProfileOut>,
    pub page_routing: Vec<PageRoutingProfileOut>,
}

impl StructuredMetadataData {
    pub fn into_wire(self) -> StructuredMetadataWire {
        (
            self.page_count,
            self.header,
            self.footer,
            self.profile,
            self.ocr_mode,
            self.ocr_backend,
            self.preview_only,
            self.audit,
            self.document_routing,
            self.page_routing,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredDocumentData {
    pub metadata: StructuredMetadataData,
    pub pages: Vec<StructuredPageData>,
}

impl StructuredDocumentData {
    pub fn into_wire(self) -> StructuredDocumentWire {
        (
            self.metadata.into_wire(),
            self.pages
                .into_iter()
                .map(StructuredPageData::into_wire)
                .collect(),
        )
    }
}

pub fn structured_document_to_data(document: StructuredDocumentOut) -> StructuredDocumentWire {
    StructuredDocumentData {
        metadata: StructuredMetadataData {
            page_count: document.metadata.page_count,
            header: document.metadata.header,
            footer: document.metadata.footer,
            profile: document.metadata.profile,
            ocr_mode: document.metadata.ocr_mode,
            ocr_backend: document.metadata.ocr_backend,
            preview_only: document.metadata.preview_only,
            audit: document.metadata.audit,
            document_routing: document.metadata.document_routing,
            page_routing: document.metadata.page_routing,
        },
        pages: document
            .pages
            .into_iter()
            .map(|page| StructuredPageData {
                page: page.page,
                body_size: page.body_size,
                text: page.text,
                blocks: page
                    .blocks
                    .into_iter()
                    .map(|block| StructuredBlockData {
                        id: block.id,
                        page: block.page,
                        block: block.block,
                        kind: block.kind,
                        text: block.text,
                        lines: block
                            .lines
                            .into_iter()
                            .map(|line| StructuredLineData {
                                text: line.text,
                                spans: line
                                    .spans
                                    .into_iter()
                                    .map(|span| StructuredSpanData {
                                        text: span.text,
                                        size: span.size,
                                        bold: span.bold,
                                        italic: span.italic,
                                    })
                                    .collect(),
                                math_kind: line.math_kind,
                                math_tex: line.math_tex,
                            })
                            .collect(),
                        heading_level: block.heading_level,
                        heading_line_count: block.heading_line_count,
                        bbox: block.bbox,
                        table: block.table.map(|table| StructuredTableData {
                            grid: table.grid,
                            table_type: table.table_type,
                            score: table.score,
                        }),
                        section_path: block.section_path,
                        section_title: block.section_title,
                        section_level: block.section_level,
                    })
                    .collect(),
            })
            .collect(),
    }
    .into_wire()
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ocr_mode: "off".to_string(),
            ocr_backend: "auto".to_string(),
            ocr_language: None,
            tesseract_data_dir: None,
            profile: "quality".to_string(),
            content_mode: "preserve".to_string(),
            preview_only: false,
            caps_to_headings: true,
            defragment_short: true,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            export_audit: false,
            strict_quality: false,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            chunk_merge_peers: true,
            ai_rag: false,
            strict_embed: false,
        }
    }
}

impl Options {
    pub fn cache_key(&self) -> Result<String, String> {
        let payload = serde_json::json!({
            "ocr_mode": self.ocr_mode,
            "ocr_backend": self.ocr_backend,
            "ocr_language": self.ocr_language,
            "tesseract_data_dir": self.tesseract_data_dir,
            "profile": self.profile,
            "content_mode": self.content_mode,
            "preview_only": self.preview_only,
            "caps_to_headings": self.caps_to_headings,
            "defragment_short": self.defragment_short,
            "heading_size_ratio": self.heading_size_ratio,
            "orphan_max_len": self.orphan_max_len,
            "remove_headers_footers": self.remove_headers_footers,
            "insert_page_breaks": self.insert_page_breaks,
            "export_images": self.export_images,
            "export_json": self.export_json,
            "export_chunks": self.export_chunks,
            "export_audit": self.export_audit,
            "strict_quality": self.strict_quality,
            "chunk_max_chars": self.chunk_max_chars,
            "chunk_max_tokens": self.chunk_max_tokens,
            "chunk_merge_peers": self.chunk_merge_peers,
            "ai_rag": self.ai_rag,
            "strict_embed": self.strict_embed,
        });
        let encoded = serde_json::to_vec(&payload).map_err(|err| err.to_string())?;
        let mut hasher = Sha256::new();
        hasher.update(&encoded);
        let digest = format!("{:x}", hasher.finalize());
        Ok(digest[..16].to_string())
    }
}

pub fn normalize_mode(mode: Option<&str>) -> Result<&'static str, String> {
    let normalized = match mode.map(|value| value.trim().to_ascii_lowercase()) {
        None => "standard".to_string(),
        Some(value) if value.is_empty() => "standard".to_string(),
        Some(value) => match value.as_str() {
            "faithful" | "normal" | "default" => "standard".to_string(),
            "ai" => "clean".to_string(),
            other => other.to_string(),
        },
    };
    match normalized.as_str() {
        "standard" => Ok("standard"),
        "clean" => Ok("clean"),
        "fast" => Ok("fast"),
        _ => Err(mode.unwrap_or_default().to_string()),
    }
}

pub fn resolve_mode(
    mode: Option<&str>,
    profile: Option<&str>,
    content_mode: Option<&str>,
) -> Result<(String, String), String> {
    let normalized = normalize_mode(mode)?;
    let (default_profile, default_content_mode) = match normalized {
        "standard" => ("quality", "preserve"),
        "clean" => ("quality", "smart"),
        "fast" => ("fast", "preserve"),
        _ => unreachable!(),
    };
    Ok((
        profile.unwrap_or(default_profile).to_string(),
        content_mode.unwrap_or(default_content_mode).to_string(),
    ))
}

fn normalize_ocr_mode(ocr_mode: Option<&str>) -> Result<String, String> {
    let normalized = match ocr_mode.map(|value| value.trim().to_ascii_lowercase()) {
        None => "off".to_string(),
        Some(value) if value.is_empty() => "off".to_string(),
        Some(value) => value,
    };
    match normalized.as_str() {
        "off" | "auto" | "force" => Ok(normalized),
        _ => Err(ocr_mode.unwrap_or_default().to_string()),
    }
}

fn normalize_ocr_backend(ocr_backend: Option<&str>) -> Result<String, String> {
    let normalized = match ocr_backend.map(|value| value.trim().to_ascii_lowercase()) {
        None => "auto".to_string(),
        Some(value) if value.is_empty() => "auto".to_string(),
        Some(value) => value,
    };
    match normalized.as_str() {
        "auto" | "tesseract" => Ok(normalized),
        _ => Err(ocr_backend.unwrap_or_default().to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_options(
    mode: Option<&str>,
    ocr_mode: Option<&str>,
    ocr_backend: Option<&str>,
    profile: Option<&str>,
    content_mode: Option<&str>,
    export_images: bool,
    export_json: bool,
    export_chunks: bool,
) -> Result<Options, String> {
    let (resolved_profile, resolved_content_mode) = resolve_mode(mode, profile, content_mode)?;
    let resolved_ocr_mode = normalize_ocr_mode(ocr_mode)
        .map_err(|value| format!("invalid ocr_mode '{value}' (choose from: off, auto, force)"))?;
    let resolved_ocr_backend = normalize_ocr_backend(ocr_backend)
        .map_err(|value| format!("invalid ocr_backend '{value}' (choose from: auto, tesseract)"))?;
    Ok(Options {
        ocr_mode: resolved_ocr_mode,
        ocr_backend: resolved_ocr_backend,
        profile: resolved_profile,
        content_mode: resolved_content_mode,
        export_images,
        export_json,
        export_chunks,
        ..Options::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_aliases_normalize() {
        assert_eq!(normalize_mode(Some("ai")).unwrap(), "clean");
        assert_eq!(normalize_mode(Some("default")).unwrap(), "standard");
    }

    #[test]
    fn build_options_uses_mode_defaults() {
        let options = build_options(Some("fast"), None, None, None, None, false, false, false)
            .expect("options");
        assert_eq!(options.profile, "fast");
        assert_eq!(options.content_mode, "preserve");
        assert_eq!(options.ocr_mode, "off");
        assert_eq!(options.ocr_backend, "auto");
        assert_eq!(options.chunk_max_chars, DEFAULT_CHUNK_MAX_CHARS);
        assert_eq!(options.chunk_max_tokens, DEFAULT_CHUNK_MAX_TOKENS);
    }

    #[test]
    fn build_options_normalizes_ocr_inputs() {
        let options = build_options(
            None,
            Some(" Force "),
            Some(" TESSERACT "),
            None,
            None,
            false,
            false,
            false,
        )
        .expect("options");
        assert_eq!(options.ocr_mode, "force");
        assert_eq!(options.ocr_backend, "tesseract");
    }

    #[test]
    fn build_options_rejects_unavailable_ocr_backend() {
        let err = build_options(None, None, Some("rust"), None, None, false, false, false)
            .expect_err("unavailable backend should fail");
        assert!(err.contains("invalid ocr_backend 'rust'"));
    }

    #[test]
    fn build_options_rejects_invalid_ocr_mode() {
        let err = build_options(None, Some("weird"), None, None, None, false, false, false)
            .expect_err("invalid ocr_mode should fail");
        assert!(err.contains("invalid ocr_mode 'weird'"));
    }

    #[test]
    fn build_options_rejects_invalid_ocr_backend() {
        let err = build_options(None, None, Some("custom"), None, None, false, false, false)
            .expect_err("invalid ocr_backend should fail");
        assert!(err.contains("invalid ocr_backend 'custom'"));
    }

    #[test]
    fn build_options_rejects_removed_legacy_ocr_backend() {
        let err = build_options(
            None,
            None,
            Some("legacy_ocr"),
            None,
            None,
            false,
            false,
            false,
        )
        .expect_err("removed backend should fail");
        assert!(err.contains("invalid ocr_backend 'legacy_ocr'"));
    }

    #[test]
    fn cache_key_changes_with_exports() {
        let base = Options::default();
        let mut variant = base.clone();
        variant.export_json = true;
        assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
        let mut audit_variant = base.clone();
        audit_variant.export_audit = true;
        assert_ne!(
            base.cache_key().unwrap(),
            audit_variant.cache_key().unwrap()
        );
    }

    #[test]
    fn cache_key_changes_with_chunk_limits() {
        let base = Options::default();
        let mut variant = base.clone();
        variant.chunk_max_chars += 256;
        variant.chunk_max_tokens += 64;
        assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
    }

    #[test]
    fn cache_key_changes_with_tesseract_language_options() {
        let base = Options::default();
        let mut variant = base.clone();
        variant.ocr_language = Some("chi_sim+eng".to_string());
        variant.tesseract_data_dir = Some("D:\\tessdata".to_string());
        assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
    }
}
