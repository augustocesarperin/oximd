use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod block_kind;
mod chunk_kind;
mod code_fences;
mod error;
mod geometry;
mod left_out;
mod math_alphabet;
mod process;
mod roman_numerals;
mod sizes;
mod structure_words;
mod timings;
mod typography;
pub use block_kind::BlockKind;
pub use chunk_kind::ChunkKind;
pub use code_fences::{
    CodeFences, FenceLine, backtick_run, closing_fence, fence_enclosing, is_numbered_algorithm,
};
pub use error::Error;
pub use geometry::{Bbox, bbox_intersection, bbox_union};
pub use left_out::{LeftOutLine, LeftOutReason};
pub use math_alphabet::{MathAlphabet, math_letter_latex, unstyled_char};
pub use process::{full_path, path_operand, run_bounded};
pub use roman_numerals::roman_numeral_value;
pub use sizes::{DEFAULT_BODY_SIZE, body_size_at, median, weighted_median};
pub use structure_words::{
    Division, has_caption_label, has_table_caption_label, is_back_matter_title, is_contents_title,
    is_front_matter_title, is_index_title, opening_division, opens_a_caption,
    opens_a_figure_caption, opens_a_numbered_caption,
};
pub use timings::{PhaseTiming, phase_timings_are_shown, show_phase_timings};
pub use typography::{
    BULLET_GLYPHS, SCRIPT_MAX_SIZE_RATIO, control_char_text, ends_with_page_reference,
    is_bullet_glyph, is_full_stop, is_item_sign, is_list_marker_glyph, is_page_reference,
    is_page_reference_list, needs_space_between, split_list_marker, starts_with_list_marker,
    trim_closing_marks, writes_without_spaces,
};

mod page_router;
pub use page_router::{
    OcrDecision, PageClass, PageRouteOut, PageRouteSignals, PageRouterAuditOut,
    REASON_FORCE_PAGE_UNRESOLVED, classify_pages_from_audits,
};

mod table_honesty;
pub use table_honesty::{
    TABLE_HONESTY_SCHEMA_VERSION, TableHonestyAuditOut, count_markdown_pipe_rows,
};

pub const LARGE_DOCUMENT_PAGE_THRESHOLD: usize = 500;

pub fn is_large_document(page_count: usize) -> bool {
    page_count >= LARGE_DOCUMENT_PAGE_THRESHOLD
}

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
    pub image_op_count: usize,
    #[serde(default)]
    pub replacement_char_ratio: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_coverage: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct PlacedImage {
    pub object: (u32, u16),
    pub bbox: Bbox,
    pub upright: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PageSignals {
    pub image_count: usize,
    pub image_coverage: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PlacedImage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_error: Option<String>,
    #[serde(skip)]
    pub sheet: Option<Bbox>,
    #[serde(skip)]
    pub turn: u32,
    #[serde(skip)]
    pub internal_links: Vec<Bbox>,
    #[serde(skip)]
    pub text_from_ocr: bool,
    #[serde(skip)]
    pub ocr_listing: bool,
    #[serde(skip)]
    pub unmapped_runs: Vec<(Bbox, (u32, u16))>,
    #[serde(skip)]
    pub vector_forms: Vec<Bbox>,
    #[serde(skip)]
    pub node_diagrams: Vec<Bbox>,
    #[serde(skip)]
    pub node_frames: Vec<Bbox>,
    #[serde(skip)]
    pub composite_figures: Vec<Bbox>,
    #[serde(skip)]
    pub marks: Vec<Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub bbox: Bbox,
    pub kind: MarkKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Straight,
    Oblique,
    Picture,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOutLine>,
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

pub const IMAGE_TABLE_UNREAD: &str = "image_table_unread";
pub const OCR_CODE_REVIEW: &str = "ocr_code_review";
pub const EPUB_MISSING_CHAPTER: &str = "epub_missing_chapter";
pub const PAGE_EXTRACTION_FAILED: &str = "page_extraction_failed";
pub const NO_TEXT_EXTRACTED: &str = "no_text_extracted";

impl DocumentAudit {
    pub fn no_text_notice(&self) -> Option<&str> {
        self.warnings
            .iter()
            .find(|w| w.code == NO_TEXT_EXTRACTED)
            .map(|w| w.message.as_str())
    }

    pub fn has_missing_chapter(&self) -> bool {
        self.warnings.iter().any(|w| w.code == EPUB_MISSING_CHAPTER)
    }

    pub fn has_unread_table(&self) -> bool {
        self.warnings.iter().any(|w| w.code == IMAGE_TABLE_UNREAD)
    }

    pub fn has_ocr_code(&self) -> bool {
        self.warnings.iter().any(|w| w.code == OCR_CODE_REVIEW)
    }
}

const RELIABLE_PAGE_CONFIDENCE: f64 = 0.75;

pub fn compute_readiness_score(audit: &DocumentAudit) -> f64 {
    if audit.has_missing_chapter() || audit.no_text_notice().is_some() {
        return 0.0;
    }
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
        if page.confidence >= RELIABLE_PAGE_CONFIDENCE {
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
        .filter(|page| page.confidence < RELIABLE_PAGE_CONFIDENCE)
        .map(|page| page.page)
        .collect()
}

pub fn audit_confidence_adjustment_reason(audit: &DocumentAudit) -> Option<&'static str> {
    if audit.no_text_notice().is_some() {
        return Some(NO_TEXT_EXTRACTED);
    }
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
        && audit
            .pages
            .iter()
            .any(|page| page.confidence < RELIABLE_PAGE_CONFIDENCE)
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
    #[serde(default)]
    pub quality_notice: bool,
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

pub const DIAGRAM_LABELS_ROLE: &str = "diagram_labels";
pub const FIGURE_TEXT_ROLE: &str = "figure_text";

pub fn bbox_contains(a: Bbox, b: Bbox) -> bool {
    a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3
}

pub type StructuredPageRecord = Vec<StructuredBlockRecord>;
pub type StructuredDocumentRecord = Vec<StructuredPageRecord>;

pub fn number_blocks(page: &mut [StructuredBlockRecord]) {
    for (index, block) in page.iter_mut().enumerate() {
        block.index = index;
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredSpanRecord {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub is_monospace: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_math: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<Bbox>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineRecord {
    pub text: String,
    pub spans: Vec<StructuredSpanRecord>,
    pub math_kind: Option<String>,
    pub math_tex: Option<String>,
}

impl StructuredLineRecord {
    pub fn plain(text: &str, size: f64) -> Self {
        Self {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    pub fn bbox(&self) -> Option<Bbox> {
        self.spans
            .iter()
            .filter_map(|span| span.bbox)
            .reduce(bbox_union)
    }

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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredBlockRecord {
    pub index: usize,
    pub text: String,
    pub raw_lines: Vec<String>,
    pub line_sizes: Vec<f64>,
    pub lines: Vec<StructuredLineRecord>,
    pub bbox: Option<Bbox>,
    pub table_grid: Option<Vec<Vec<String>>>,
    pub table_type: Option<String>,
    pub table_score: f64,
    pub semantic_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOutReason>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_part_of_a_text: bool,
}

impl StructuredBlockRecord {
    pub fn largest_size(&self) -> f64 {
        let sizes = self.line_sizes.iter().copied();
        sizes.filter(|size| size.is_finite()).fold(0.0, f64::max)
    }

    pub fn bold_share(&self) -> f64 {
        let (mut bold, mut all) = (0usize, 0usize);
        for span in self.lines.iter().flat_map(|line| &line.spans) {
            let letters = span.text.chars().filter(|ch| ch.is_alphabetic()).count();
            all += letters;
            bold += if span.bold { letters } else { 0 };
        }
        bold as f64 / all.max(1) as f64
    }

    pub fn of_plain_lines(lines: Vec<String>, size: f64) -> Self {
        Self {
            text: lines.join("\n"),
            line_sizes: vec![size; lines.len()],
            lines: lines
                .iter()
                .map(|line| StructuredLineRecord::plain(line, size))
                .collect(),
            raw_lines: lines,
            ..Default::default()
        }
    }

    pub fn leave_out(&mut self, reason: LeftOutReason) {
        self.semantic_role = Some("furniture".to_string());
        self.left_out = Some(reason);
    }

    pub fn split_off_lines(&mut self, at: usize) -> Self {
        let mut tail = Self {
            index: self.index,
            raw_lines: self.raw_lines.split_off(at),
            line_sizes: self.line_sizes.split_off(at.min(self.line_sizes.len())),
            lines: self.lines.split_off(at.min(self.lines.len())),
            bbox: self.bbox,
            semantic_role: self.semantic_role.take(),
            left_out: self.left_out.take(),
            is_part_of_a_text: self.is_part_of_a_text,
            ..Default::default()
        };
        for part in [&mut *self, &mut tail] {
            part.text = part.raw_lines.join("\n");
            part.bbox = part
                .lines
                .iter()
                .flat_map(|line| &line.spans)
                .filter_map(|span| span.bbox)
                .reduce(bbox_union)
                .or(part.bbox);
        }
        tail
    }

    pub fn take_line(&mut self, at: usize) -> String {
        self.lines.remove(at);
        self.line_sizes.remove(at);
        let taken = self.raw_lines.remove(at);
        self.text = self.raw_lines.join("\n");
        taken
    }

    pub fn lines_in_step(&self) -> bool {
        if self.table_grid.is_some() {
            return true;
        }
        !self.lines.iter().any(|line| line.text.contains('\n'))
            && (self.lines.len() != self.raw_lines.len()
                || (self.text == self.raw_lines.join("\n")
                    && self
                        .raw_lines
                        .iter()
                        .zip(&self.lines)
                        .all(|(raw, line)| raw.trim() == line.text.trim())))
    }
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
pub struct ContinuationSource {
    pub page: usize,
    pub block_id: String,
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
    pub heading_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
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
pub struct AuditSummary<'a> {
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

impl<'a> AuditSummary<'a> {
    pub fn of(audit: &'a DocumentAudit) -> Self {
        let reason = audit_confidence_adjustment_reason(audit);
        Self {
            audit,
            average_page_confidence: audit_average_page_confidence(audit),
            reliable_page_confidence: audit_reliable_page_confidence(audit),
            low_confidence_pages: audit_low_confidence_pages(audit),
            confidence_is_adjusted: reason.is_some(),
            confidence_adjustment_reason: reason,
        }
    }
}

fn serialize_audit_summary<S: serde::Serializer>(
    audit: &Option<DocumentAudit>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    audit.as_ref().map(AuditSummary::of).serialize(serializer)
}

pub const STRUCTURED_DOCUMENT_SCHEMA_VERSION: &str = "oximd.structured.v2";
pub const AI_CHUNKS_SCHEMA_VERSION: &str = "oximd.chunks.v2";
pub const AI_RAG_SCHEMA_VERSION: &str = "oximd.ai_rag.v2";
pub const EMBED_READY_THRESHOLD: f64 = 0.70;
pub const EMBED_REFUSE_THRESHOLD: f64 = 0.35;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EmbedGateOut {
    pub readiness_score: f64,
    pub ready_to_embed: bool,
    pub refuse_to_embed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reason_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChunkPageBox {
    pub page: usize,
    pub bbox: Bbox,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiChunkOut {
    pub chunk_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_paths: Vec<String>,
    pub heading_path: Vec<String>,
    pub page_start: usize,
    pub page_end: usize,
    pub block_ids: Vec<String>,
    pub kind: ChunkKind,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_bboxes: Vec<ChunkPageBox>,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_warnings: Vec<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokenizer: Option<String>,
    pub profile: String,
    pub ocr_mode: String,
    pub ocr_backend: String,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_paths: Vec<String>,
    pub kind: ChunkKind,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_bboxes: Vec<ChunkPageBox>,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_warnings: Vec<String>,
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
    pub kind: BlockKind,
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
            quality_notice: false,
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
        let encoded = serde_json::to_vec(self).map_err(|err| err.to_string())?;
        let digest = Sha256::digest(&encoded);
        Ok(digest[..8]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    }
}

fn mode_defaults(mode: Option<&str>) -> Option<(&'static str, &'static str)> {
    match mode
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "" | "standard" | "faithful" | "normal" | "default" => Some(("quality", "preserve")),
        "clean" | "ai" => Some(("quality", "smart")),
        "fast" => Some(("fast", "preserve")),
        _ => None,
    }
}

fn choice(value: Option<&str>, default: &str, allowed: &[&str]) -> Option<String> {
    let value = value.unwrap_or_default().trim().to_ascii_lowercase();
    let value = if value.is_empty() {
        default.to_string()
    } else {
        value
    };
    allowed.contains(&value.as_str()).then_some(value)
}

pub fn build_options(
    mode: Option<&str>,
    ocr_mode: Option<&str>,
    ocr_backend: Option<&str>,
    profile: Option<&str>,
    content_mode: Option<&str>,
) -> Result<Options, String> {
    let invalid = |name: &str, value: Option<&str>, choices: &str| {
        format!(
            "invalid {name} '{}' (choose from: {choices})",
            value.unwrap_or_default()
        )
    };
    let (default_profile, default_content_mode) =
        mode_defaults(mode).ok_or_else(|| invalid("mode", mode, "standard, clean, ai, fast"))?;
    let ocr_mode = choice(ocr_mode, "off", &["off", "glyphs", "auto", "force"])
        .ok_or_else(|| invalid("ocr_mode", ocr_mode, "off, glyphs, auto, force"))?;
    let ocr_backend = choice(ocr_backend, "auto", &["auto", "tesseract"])
        .ok_or_else(|| invalid("ocr_backend", ocr_backend, "auto, tesseract"))?;
    Ok(Options {
        ocr_mode,
        ocr_backend,
        profile: profile.unwrap_or(default_profile).to_string(),
        content_mode: content_mode.unwrap_or(default_content_mode).to_string(),
        ..Options::default()
    })
}

#[cfg(test)]
mod tests;
