use serde::{Deserialize, Serialize};

use crate::{DocumentInfo, LeftOutLine};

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DocumentReport {
    #[serde(flatten)]
    pub info: DocumentInfo,
    pub audit: DocumentAudit,
}
