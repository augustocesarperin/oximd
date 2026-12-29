use super::audit::unreadable_pages;
use oximd_core::{
    AuditSeverity, DocumentAudit, IMAGE_TABLE_UNREAD, LeftOutReason, NO_TEXT_EXTRACTED,
    OCR_CODE_REVIEW, OcrMode, writes_without_spaces,
};

const PAGES_NAMED: usize = 12;
const MIN_WORDS_OF_A_SENTENCE: usize = 5;
const RERUN_WITH_OCR: &str = "Rerun with `--ocr auto`.";
const READER_LANGUAGES: &str = "The built-in reader knows the Latin script and Chinese; for any \
    other language install Tesseract and name it, as in `--ocr-lang rus`.";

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
    let mut warnings = audit.warnings.iter();
    if let Some(warning) = warnings.find(|warning| warning.code == NO_TEXT_EXTRACTED) {
        return vec![format!("> OxiMD: {}", warning.message)];
    }
    let pages_that_warn_of = |code| {
        let pages = audit.pages.iter().filter(|page| page.warns_of(code));
        list_of_pages(&pages.map(|page| page.page).collect::<Vec<_>>())
    };
    let mut notices = Vec::new();
    if audit.warns_of(IMAGE_TABLE_UNREAD) {
        let pages = pages_that_warn_of(IMAGE_TABLE_UNREAD);
        let action = if ocr_mode.reads_pages() {
            "check the original for missing values"
        } else {
            "try --ocr auto or check the original for missing values"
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
    let hiding = pages_that_hide_a_sentence(audit);
    if !hiding.is_empty() {
        let pages = list_of_pages(&hiding);
        notices.push(format!(
            "> Text that a reader cannot see was left out ({pages})."
        ));
    }
    if audit.ocr_recommended {
        let pages = list_of_pages(&unreadable_pages(&audit.pages));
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
        .filter(|line| line.reason == LeftOutReason::Hidden && is_a_sentence(&line.text))
        .map(|line| line.page)
        .collect();
    pages.dedup();
    pages
}

fn is_a_sentence(text: &str) -> bool {
    let is_a_word = |word: &&str| word.chars().filter(|ch| ch.is_alphabetic()).count() > 1;
    let words = text.split_whitespace().filter(is_a_word).count();
    let signs = text.chars().filter(|&ch| writes_without_spaces(ch)).count();
    words.max(signs) >= MIN_WORDS_OF_A_SENTENCE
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
