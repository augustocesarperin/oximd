use super::audit::{has_blocking_ocr_need, page_has_blocking_low_confidence};
use oximd_core::{
    DocumentAudit, audit_average_page_confidence, audit_confidence_adjustment_reason,
    audit_low_confidence_pages,
};

const CRITICAL_TEXT_RECALL: f64 = 0.85;

pub(super) fn strict_quality_error(
    audit: Option<&DocumentAudit>,
    options: &oximd_core::Options,
) -> Option<String> {
    if !options.strict_quality {
        return None;
    }
    let audit = audit?;
    if let Some(reason) = audit.no_text_notice() {
        return Some(format!("strict quality gate failed: {reason}"));
    }
    let signals = strict_quality_blocking_signals(audit);
    if signals.is_empty() {
        return None;
    }

    let pages = summarize_attention_pages(audit.pages_requiring_attention.as_slice())
        .unwrap_or_else(|| "none".to_string());
    let action = if has_blocking_ocr_need(audit) && options.ocr_mode.eq_ignore_ascii_case("off") {
        recommended_ocr_action(options)
    } else if has_blocking_ocr_need(audit) {
        "review the OCR output and the flagged pages before publishing or indexing this Markdown"
            .to_string()
    } else {
        "review the audit JSON and source PDF before publishing or indexing this Markdown"
            .to_string()
    };

    Some(format!(
        "strict quality gate failed: confidence {:.2}; blocking signals: {}; pages requiring attention: {pages}; recommended action: {action}",
        audit.confidence,
        signals.join(", ")
    ))
}

pub(super) fn strict_embed_error(
    gate: Option<&oximd_core::EmbedGateOut>,
    options: &oximd_core::Options,
) -> Option<String> {
    if !options.strict_embed {
        return None;
    }
    let Some(gate) = gate else {
        return Some("strict embed gate failed: the chunks carry no embed gate".to_string());
    };
    if gate.ready_to_embed && !gate.refuse_to_embed {
        return None;
    }
    let readiness = gate.readiness_score;
    let reasons = if gate.reason_codes.is_empty() {
        "not_ready_to_embed".to_string()
    } else {
        gate.reason_codes.join(", ")
    };
    Some(format!(
        "strict embed gate failed: readiness {readiness:.2}; reason_codes: {reasons}"
    ))
}

fn strict_quality_blocking_signals(audit: &DocumentAudit) -> Vec<&'static str> {
    let mut signals = Vec::new();
    if audit.has_missing_chapter() {
        signals.push(oximd_core::EPUB_MISSING_CHAPTER);
    }
    if audit.has_unread_table() {
        signals.push(oximd_core::IMAGE_TABLE_UNREAD);
    }
    if audit.has_ocr_code() {
        signals.push(oximd_core::OCR_CODE_REVIEW);
    }
    if audit.confidence < 0.75 {
        signals.push("low_confidence");
    }
    if has_blocking_ocr_need(audit) {
        signals.push("ocr_recommended");
    }
    if audit.suspicious_encoding {
        signals.push("encoding_suspect");
    }
    if audit.suspicious_reading_order {
        signals.push("reading_order_suspect");
    }
    if loses_text(audit) {
        signals.push("text_loss");
    }
    if audit
        .pages
        .iter()
        .any(|page| page_has_blocking_low_confidence(audit, page))
    {
        signals.push("page_confidence_critical");
    }
    if audit
        .pages
        .iter()
        .any(|page| page.spacing.confidence < 0.45)
    {
        signals.push("spacing_confidence_critical");
    }
    signals
}

pub(super) fn prepend_extraction_quality_notice(
    markdown: &str,
    audit: &DocumentAudit,
    options: &oximd_core::Options,
) -> String {
    if let Some(reason) = audit.no_text_notice() {
        let notice = format!("> OxiMD: {reason}");
        return if markdown.trim().is_empty() {
            notice
        } else {
            format!("{notice}\n\n{}", markdown.trim_start())
        };
    }
    let mut notice = String::new();
    let affected_pages = |code: &str| {
        let pages = audit
            .pages
            .iter()
            .filter(|page| page.warnings.iter().any(|w| w.code == code))
            .map(|page| page.page)
            .collect::<Vec<_>>();
        summarize_attention_pages(&pages).map_or(String::new(), |list| format!(" (pages {list})"))
    };
    if audit.has_unread_table() {
        let pages = affected_pages(oximd_core::IMAGE_TABLE_UNREAD);
        let action = if options.ocr_mode.eq_ignore_ascii_case("off") {
            "try --ocr auto or check the original for missing values"
        } else {
            "check the original for missing values"
        };
        notice.push_str(&format!(
            "> Table image without a recovered grid{pages}: {action}.\n\n"
        ));
    }
    if audit.has_ocr_code() {
        let pages = affected_pages(oximd_core::OCR_CODE_REVIEW);
        notice.push_str(&format!("> OCR code{pages}: verify symbols and indentation against the original image before use.\n\n"));
    }
    if !document_is_unreliable(audit)
        || !notice.is_empty() && !options.quality_notice && !has_blocking_ocr_need(audit)
    {
        notice.push_str(markdown);
        return notice;
    }
    let signals = extraction_quality_notice_signals(audit);

    let pages = summarize_attention_pages(audit.pages_requiring_attention.as_slice());
    let needs_ocr = has_blocking_ocr_need(audit);
    let adjustment_reason = audit_confidence_adjustment_reason(audit);
    let title = if needs_ocr {
        "OxiMD OCR-required extraction"
    } else if adjustment_reason.is_some() {
        "OxiMD risk-adjusted extraction"
    } else if audit.confidence < 0.75 || audit.suspicious_encoding {
        "OxiMD low-confidence extraction"
    } else {
        "OxiMD quality review recommended"
    };
    let detail = if needs_ocr {
        "This Markdown may contain OCR/text-extraction garbage."
    } else if audit.suspicious_encoding {
        "This Markdown has localized text-layer or encoding risk flags."
    } else {
        "This Markdown may contain layout, spacing, table, or reading-order errors."
    };
    let recommended_action = if needs_ocr && options.ocr_mode.eq_ignore_ascii_case("off") {
        recommended_ocr_action(options)
    } else if needs_ocr {
        format!(
            "Review the OCR output and flagged pages before using this Markdown for final reading or AI/RAG indexing. Current OCR backend: `{}`. If text language looks wrong, rerun with {}; use `oximd --ocr-doctor` to verify backend and language data.",
            ocr_backend_cli_arg(options),
            ocr_language_guidance(options)
        )
    } else if audit.suspicious_encoding {
        "Compare the flagged pages against the source PDF; consider OCR only if the embedded text layer is corrupted.".to_string()
    } else {
        "Review the flagged pages and audit JSON before using this Markdown for final reading or AI/RAG indexing.".to_string()
    };

    notice.push_str("> [!WARNING]\n");
    notice.push_str(&format!(
        "> {title}: {} {detail}\n",
        confidence_notice(audit)
    ));
    notice.push_str(&format!("> Signals: {}.\n", signals.join(", ")));
    if let Some(pages) = pages {
        notice.push_str(&format!("> Pages requiring attention: {pages}.\n"));
    }
    let low_confidence_pages = audit_low_confidence_pages(audit);
    if let Some(pages) = summarize_attention_pages(low_confidence_pages.as_slice()) {
        notice.push_str(&format!("> Low-confidence pages: {pages}.\n"));
    }
    notice.push_str(&format!("> Recommended action: {recommended_action}\n\n"));

    if markdown.trim().is_empty() {
        notice.trim_end().to_string()
    } else {
        format!("{notice}{}", markdown.trim_start())
    }
}

fn document_is_unreliable(audit: &DocumentAudit) -> bool {
    audit.confidence < 0.75
        || audit.suspicious_encoding
        || has_blocking_ocr_need(audit)
        || loses_text(audit)
}

fn loses_text(audit: &DocumentAudit) -> bool {
    audit
        .text_coverage
        .as_ref()
        .is_some_and(|coverage| coverage.recall < CRITICAL_TEXT_RECALL)
}

fn recommended_ocr_action(options: &oximd_core::Options) -> String {
    format!(
        "Rerun with `--ocr auto {}` and {}; run `oximd --ocr-doctor` first if the backend or language data is missing.",
        ocr_backend_cli_arg(options),
        ocr_language_guidance(options)
    )
}

fn ocr_backend_cli_arg(options: &oximd_core::Options) -> String {
    format!(
        "--ocr-backend {}",
        normalized_cli_value(options.ocr_backend.as_str(), "auto")
    )
}

fn ocr_language_guidance(options: &oximd_core::Options) -> String {
    options
        .ocr_language
        .as_deref()
        .map(str::trim)
        .filter(|language| !language.is_empty())
        .map(|language| format!("`--ocr-lang {language}`"))
        .unwrap_or_else(|| {
            "set `--ocr-lang <lang>` (for Portuguese/English books, use `--ocr-lang por+eng`)"
                .to_string()
        })
}

fn normalized_cli_value<'a>(value: &'a str, default_value: &'a str) -> &'a str {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        default_value
    } else {
        trimmed
    }
}

fn confidence_notice(audit: &DocumentAudit) -> String {
    let Some(reason) = audit_confidence_adjustment_reason(audit) else {
        return format!("confidence {:.2}.", audit.confidence);
    };
    let average = audit_average_page_confidence(audit).unwrap_or(audit.confidence);
    let low_pages = audit_low_confidence_pages(audit).len();
    format!(
        "trust {:.2} (page average {:.2}, adjusted for {reason_label}; low-confidence pages: {low_pages}).",
        audit.confidence,
        average,
        reason_label = confidence_adjustment_reason_label(reason),
    )
}

fn confidence_adjustment_reason_label(reason: &str) -> &'static str {
    match reason {
        "blocking_ocr_or_unusable_text" => "blocking OCR or unusable native text",
        "document_risk_adjustment" => "document risk flags",
        "low_confidence_pages" => "low-confidence pages",
        _ => "risk-adjusted document scoring",
    }
}

pub(super) fn extraction_quality_notice_signals(audit: &DocumentAudit) -> Vec<&'static str> {
    let mut signals = Vec::new();
    if audit.confidence < 0.75 {
        signals.push("low_confidence");
    }
    if has_blocking_ocr_need(audit) {
        signals.push("ocr_recommended");
    }
    if audit.suspicious_encoding {
        signals.push("encoding_suspect");
    }
    if loses_text(audit) {
        signals.push("text_loss");
    }
    if audit.suspicious_reading_order {
        signals.push("reading_order_review");
    }
    if audit.suspicious_tables {
        signals.push("table_review");
    }
    if audit.suspicious_math {
        signals.push("math_review");
    }
    if audit
        .pages
        .iter()
        .any(|page| page.spacing.confidence < 0.70)
    {
        signals.push("spacing_review");
    }
    signals
}

fn summarize_attention_pages(pages: &[usize]) -> Option<String> {
    if pages.is_empty() {
        return None;
    }
    let shown = pages
        .iter()
        .take(12)
        .map(|page| page.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if pages.len() > 12 {
        Some(format!("{shown}, ... (+{} more)", pages.len() - 12))
    } else {
        Some(shown)
    }
}
