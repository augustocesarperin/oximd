use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const PUBLIC_MODE_CHOICES: &[&str] = &["clean", "fast"];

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
    pub error: Option<String>,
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
    pub warnings: Vec<AuditWarning>,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DocumentAudit {
    pub confidence: f64,
    pub pages_requiring_attention: Vec<usize>,
    pub suspicious_encoding: bool,
    pub suspicious_reading_order: bool,
    pub suspicious_tables: bool,
    pub suspicious_math: bool,
    pub ocr_recommended: bool,
    pub warnings: Vec<AuditWarning>,
    pub recommendations: Vec<String>,
    pub pages: Vec<PageAudit>,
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
}

pub type RenderSpanInput = (String, f64, bool, bool);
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
);
pub type StructuredPageRecord = Vec<StructuredBlockRecord>;
pub type StructuredDocumentRecord = Vec<StructuredPageRecord>;
pub type StructuredPlanItem = (
    usize,
    String,
    Option<usize>,
    Option<String>,
    usize,
    Vec<String>,
    Option<String>,
    Option<usize>,
);
pub type StructuredPlanPages = Vec<Vec<StructuredPlanItem>>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredSpanRecord {
    pub text: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
}

impl StructuredSpanRecord {
    pub fn to_wire(self) -> RenderSpanInput {
        (self.text, self.size, self.bold, self.italic)
    }

    pub fn from_wire(value: &RenderSpanInput) -> Self {
        Self {
            text: value.0.clone(),
            size: value.1,
            bold: value.2,
            italic: value.3,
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
        )
    }
}

pub fn structured_page_from_wire(page: &[StructuredBlockInput]) -> StructuredPageRecord {
    page.iter().map(StructuredBlockRecord::from_wire).collect()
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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredLineOut {
    pub text: String,
    pub spans: Vec<StructuredSpanOut>,
    pub math_kind: Option<String>,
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
    pub heading_level: Option<usize>,
    pub heading_line_count: usize,
    pub bbox: Option<Vec<f64>>,
    pub table: Option<StructuredTableOut>,
    pub section_path: Option<Vec<String>>,
    pub section_title: Option<String>,
    pub section_level: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredPageOut {
    pub page: usize,
    pub body_size: f64,
    pub text: String,
    pub blocks: Vec<StructuredBlockOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredMetadataOut {
    pub page_count: usize,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub profile: String,
    pub ocr_mode: String,
    pub ocr_backend: String,
    pub preview_only: bool,
    pub audit: Option<DocumentAudit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredDocumentOut {
    pub metadata: StructuredMetadataOut,
    pub pages: Vec<StructuredPageOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CompiledStructuredArtifacts {
    pub document: StructuredDocumentOut,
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
        }
    }
}

impl Options {
    pub fn cache_key(&self) -> Result<String, String> {
        let payload = serde_json::json!({
            "ocr_mode": self.ocr_mode,
            "ocr_backend": self.ocr_backend,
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
    Ok(Options {
        ocr_mode: ocr_mode.unwrap_or("auto").to_string(),
        ocr_backend: ocr_backend.unwrap_or("auto").to_string(),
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
    }

    #[test]
    fn cache_key_changes_with_exports() {
        let base = Options::default();
        let mut variant = base.clone();
        variant.export_json = true;
        assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
    }
}
