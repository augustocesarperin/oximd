use serde::{Deserialize, Serialize};

mod block_kind;
mod block_role;
mod chunk_kind;
mod code_fences;
mod error;
mod geometry;
mod left_out;
mod math_alphabet;
mod math_tex;
mod options;
mod page_marks;
mod process;
mod progress;
mod roman_numerals;
mod sign_shape;
mod sizes;
mod structure_words;
mod timings;
mod typography;
pub use block_kind::BlockKind;
pub use block_role::{BlockRole, NoTitle};
pub use chunk_kind::ChunkKind;
pub use code_fences::{
    CodeFences, FenceLine, backtick_run, closing_fence, fence_enclosing, is_numbered_algorithm,
};
pub use error::Error;
pub use geometry::{Bbox, bbox_intersection, bbox_union};
pub use left_out::{LeftOutLine, LeftOutReason};
pub use math_alphabet::{MathAlphabet, math_letter_latex, unstyled_char};
pub use math_tex::{
    OPERATOR_NAMES, escaped_text, first_relation, first_sign, is_binary_operator, is_relation,
    last_sign, letters_shown, raised_digit, tex_accent, tex_of_text, tex_symbol,
    with_plain_fractions, without_nested_small_fractions,
};
pub use options::{DEFAULT_CHUNK_MAX_TOKENS, Mode, OcrBackend, OcrMode, Options, UnknownChoice};
pub use page_marks::{marked_page, page_mark};
pub use process::{full_path, run_bounded};
pub use progress::{listen_to_progress, tell_progress};
pub use roman_numerals::roman_numeral_value;
pub use sign_shape::SignShape;
pub use sizes::{DEFAULT_BODY_SIZE, body_size_at, median, weighted_median};
pub use structure_words::{
    Division, goes_on_as_a_sentence, has_caption_label, has_table_caption_label,
    is_back_matter_title, is_contents_title, is_front_matter_title, is_index_title,
    is_short_for_a_division, opening_division, opens_a_caption, opens_a_figure_caption,
    opens_a_numbered_caption, plain_letters,
};
pub use timings::{PhaseTiming, phase_timings_are_shown, show_phase_timings};
pub use typography::{
    BULLET_GLYPHS, SCRIPT_MAX_SIZE_RATIO, control_char_text, ends_with_page_reference,
    is_bullet_glyph, is_full_stop, is_item_sign, is_list_marker_glyph, is_page_reference,
    is_page_reference_list, needs_space_between, split_list_marker, starts_with_list_marker,
    trim_closing_marks, writes_without_spaces,
};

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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TextSpacingAudit {
    pub boundary_count: usize,
    pub suspicious_split_count: usize,
    pub suspicious_fused_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<String>,
}

const TRUSTED_WORD_GAPS_FOR_EACH_SUSPICIOUS: usize = 15;

impl TextSpacingAudit {
    pub fn is_suspicious(&self) -> bool {
        let suspicious = self.suspicious_split_count + self.suspicious_fused_count;
        self.boundary_count > 0
            && suspicious * TRUSTED_WORD_GAPS_FOR_EACH_SUSPICIOUS > self.boundary_count
    }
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
    pub text_behind_a_picture: bool,
    #[serde(skip)]
    pub unread_text: bool,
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
    #[serde(skip)]
    pub hidden_text: Vec<String>,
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
    pub text_chars: usize,
    pub needs_ocr: bool,
    pub garbled_text: bool,
    pub suspicious_encoding: bool,
    pub suspicious_reading_order: bool,
    pub suspicious_tables: bool,
    pub suspicious_math: bool,
    pub spacing: TextSpacingAudit,
    pub warnings: Vec<AuditWarning>,
}

impl PageAudit {
    pub fn warns_of(&self, code: &str) -> bool {
        self.warnings.iter().any(|warning| warning.code == code)
    }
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
    pub ocr_recommended: bool,
    pub pages_requiring_attention: Vec<usize>,
    pub warnings: Vec<AuditWarning>,
    pub outline_applied: bool,
    pub struct_tree_used: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_coverage: Option<TextCoverageAudit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<PageAudit>,
}

pub const IMAGE_TABLE_UNREAD: &str = "image_table_unread";
pub const OCR_CODE_REVIEW: &str = "ocr_code_review";
pub const HIDDEN_TEXT: &str = "hidden_text";
pub const TEXT_UNREAD: &str = "text_unread";
pub const EPUB_MISSING_CHAPTER: &str = "epub_missing_chapter";
pub const PAGE_EXTRACTION_FAILED: &str = "page_extraction_failed";
pub const NO_TEXT_EXTRACTED: &str = "no_text_extracted";

impl DocumentAudit {
    pub fn warns_of(&self, code: &str) -> bool {
        self.warnings.iter().any(|warning| warning.code == code)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DocumentInfo {
    pub filename: String,
    pub path: String,
    pub size_bytes: u64,
    pub page_count: usize,
    pub pdf_version: String,
    pub encrypted: bool,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    pub creation_date: Option<String>,
    pub mod_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DocumentReport {
    #[serde(flatten)]
    pub info: DocumentInfo,
    pub audit: DocumentAudit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertPaths {
    pub output_md: String,
    pub output_json: Option<String>,
    pub output_chunks: Option<String>,
    pub output_audit: Option<String>,
    pub output_compare: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConvertRequest {
    pub input_pdf: String,
    pub pdf_password: Option<String>,
    pub paths: ConvertPaths,
    pub options: Options,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tex: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MathKind {
    Inline,
    Display,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineRecord {
    pub text: String,
    pub spans: Vec<StructuredSpanRecord>,
    pub math_kind: Option<MathKind>,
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

    pub fn open_with(&mut self, mark: &str) {
        self.text = format!("{mark}{}", self.text.trim_start());
        let Some(first) = self.spans.first_mut() else {
            return;
        };
        if first.tex.is_some() {
            let mark = StructuredSpanRecord {
                text: mark.to_string(),
                is_math: false,
                tex: None,
                ..first.clone()
            };
            self.spans.insert(0, mark);
        } else {
            first.text = format!("{mark}{}", first.text.trim_start());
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableType {
    Ruled,
    RuleBounded,
    Headed,
    Aligned,
    Learned,
    Spatial,
    Gap,
    Markdown,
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
    pub table_type: Option<TableType>,
    pub table_score: f64,
    pub role: Option<BlockRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOutReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_title: Option<NoTitle>,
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
        self.role = Some(BlockRole::Furniture);
        self.left_out = Some(reason);
    }

    pub fn split_off_lines(&mut self, at: usize) -> Self {
        let mut tail = Self {
            index: self.index,
            raw_lines: self.raw_lines.split_off(at),
            line_sizes: self.line_sizes.split_off(at.min(self.line_sizes.len())),
            lines: self.lines.split_off(at.min(self.lines.len())),
            bbox: self.bbox,
            role: self.role.take(),
            left_out: self.left_out.take(),
            no_title: self.no_title,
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
pub const CHUNKS_SCHEMA_VERSION: &str = "oximd.chunks.v2";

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

#[cfg(test)]
mod tests;
