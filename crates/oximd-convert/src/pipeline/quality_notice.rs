use super::audit::unreadable_pages;
use oximd_core::{
    AuditSeverity, DocumentAudit, IMAGE_TABLE_UNREAD, LeftOutReason, NO_TEXT_EXTRACTED,
    OCR_CODE_REVIEW, OcrMode, TEXT_UNREAD,
};

const PAGES_NAMED: usize = 12;
const RERUN_WITH_OCR: &str = "Rerun with `--ocr auto`.";
const READER_LANGUAGES: &str = "The built-in reader knows Latin letters; \
    for others install Tesseract and name the language, as in `--ocr-lang ara`.";

pub(super) fn strict_quality_error(audit: &DocumentAudit, ocr_mode: OcrMode) -> Option<String> {
    let problems = audit.warnings.iter();
    let problems: Vec<&str> = problems
        .filter(|warning| warning.severity != AuditSeverity::Info)
        .map(|warning| warning.message.as_str())
        .collect();
    if problems.is_empty() {
        return None;
    }
    let mut error = format!("strict quality gate failed: {}", problems.join(" "));
    if audit.ocr_recommended && !ocr_mode.reads_pages() {
        error.push_str(&format!(" {RERUN_WITH_OCR} {READER_LANGUAGES}"));
    }
    if !audit.pages_requiring_attention.is_empty() {
        let pages = list_of_pages(&audit.pages_requiring_attention);
        error.push_str(&format!(" Review {pages}."));
    }
    Some(error)
}

pub(super) fn put_notices_on_top(
    markdown: String,
    audit: &DocumentAudit,
    ocr_mode: OcrMode,
) -> String {
    let mut parts = notices(audit, ocr_mode);
    if parts.is_empty() {
        return markdown;
    }
    if !markdown.trim().is_empty() {
        parts.push(markdown.trim_start().to_string());
    }
    parts.join("\n\n")
}

fn notices(audit: &DocumentAudit, ocr_mode: OcrMode) -> Vec<String> {
    let warned = |code| -> Vec<usize> {
        let pages = audit.pages.iter().filter(|page| page.warns_of(code));
        pages.map(|page| page.page).collect()
    };
    let unread = warned(TEXT_UNREAD);
    let mut warnings = audit.warnings.iter();
    let no_text = warnings.find(|warning| warning.code == NO_TEXT_EXTRACTED);
    if let Some(warning) = no_text.filter(|_| unread.is_empty()) {
        return vec![format!("> OxiMD: {}", warning.message)];
    }
    let pages_that_warn_of = |code| list_of_pages(&warned(code));
    let mut notices = Vec::new();
    if audit.warns_of(IMAGE_TABLE_UNREAD) {
        let pages = pages_that_warn_of(IMAGE_TABLE_UNREAD);
        let action = if ocr_mode.reads_pictures() {
            "check the original for missing values"
        } else {
            "try --ocr pictures or check the original for missing values"
        };
        notices.push(format!(
            "> Table image without a recovered grid ({pages}): {action}."
        ));
    }
    if audit.warns_of(OCR_CODE_REVIEW) {
        let pages = pages_that_warn_of(OCR_CODE_REVIEW);
        notices.push(format!(
            "> OCR code ({pages}): verify symbols and indentation against the original image before use."
        ));
    }
    if !unread.is_empty() {
        let pages = list_of_pages(&unread);
        notices.push(format!(
            "> Handwriting or text in other letters was not read ({pages}). {READER_LANGUAGES}"
        ));
    }
    let hiding = pages_that_hide_a_sentence(audit);
    if !hiding.is_empty() {
        let pages = list_of_pages(&hiding);
        notices.push(format!(
            "> Text that a reader cannot see was left out ({pages})."
        ));
    }
    let mut damaged = unreadable_pages(&audit.pages);
    damaged.retain(|page| !unread.contains(page));
    if audit.ocr_recommended && !damaged.is_empty() {
        let pages = list_of_pages(&damaged);
        let action = if ocr_mode.reads_pages() {
            "Review the OCR output of these pages."
        } else {
            RERUN_WITH_OCR
        };
        notices.push(format!(
            "> [!WARNING]\n> The text of {pages} is missing or damaged. {action} {READER_LANGUAGES}"
        ));
    }
    notices
}

fn pages_that_hide_a_sentence(audit: &DocumentAudit) -> Vec<usize> {
    let left_out = audit.text_coverage.iter().flat_map(|text| &text.left_out);
    let mut pages: Vec<usize> = left_out
        .filter(|line| line.reason == LeftOutReason::Hidden && line.is_a_sentence())
        .map(|line| line.page)
        .collect();
    pages.dedup();
    pages
}

fn list_of_pages(pages: &[usize]) -> String {
    let named = pages.iter().take(PAGES_NAMED).map(usize::to_string);
    let named = named.collect::<Vec<_>>().join(", ");
    match pages.len().saturating_sub(PAGES_NAMED) {
        0 if pages.len() == 1 => format!("page {named}"),
        0 => format!("pages {named}"),
        more => format!("pages {named}, ... (+{more} more)"),
    }
}
