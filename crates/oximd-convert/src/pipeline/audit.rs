use super::TABLE_SPLIT_RE;
use super::block_semantics::looks_like_sentence;
use super::math::is_explicit_math_line;
use super::reading_order::{TwoColumnPlan, build_two_column_plan};
use super::table_processing::{block_lines, looks_sticky_numeric_cell};
use super::text_normalization::squeeze_spaces;
use super::text_spacing_audit::build_page_text_spacing_audit;
use oximd_core::{
    AuditSeverity, AuditWarning, DocumentAudit, Error, PageAudit, PageClassifierSignals,
    PdfAnalysis, StructuredBlockRecord, StructuredPageRecord, audit_average_page_confidence,
    audit_confidence_adjustment_reason, audit_low_confidence_pages, audit_reliable_page_confidence,
    body_size_at, classify_pages_from_audits, compute_readiness_score,
};
use oximd_document::{detect_document_math_signal, detect_encoding_issues};

pub(super) fn audit_warning(
    code: &str,
    severity: AuditSeverity,
    message: impl Into<String>,
    page: Option<usize>,
) -> AuditWarning {
    AuditWarning {
        code: code.to_string(),
        severity,
        message: message.into(),
        page,
    }
}

fn unread_table_warning(page: Option<usize>) -> AuditWarning {
    audit_warning(
        oximd_core::IMAGE_TABLE_UNREAD,
        AuditSeverity::Warning,
        "A table caption borders an image without a recovered grid. Check the original for missing values.",
        page,
    )
}

fn ocr_listing_warning(page: Option<usize>) -> AuditWarning {
    audit_warning(
        oximd_core::OCR_CODE_REVIEW,
        AuditSeverity::Warning,
        "Code was read from an image. Verify symbols and indentation against the original before use.",
        page,
    )
}

fn grid_has_blank_body_cells(grid: &[Vec<String>]) -> bool {
    grid.iter()
        .skip(1)
        .any(|row| row.iter().any(|cell| cell.trim().is_empty()))
}

fn position_table_needs_numeric_review(grid: &[Vec<String>]) -> bool {
    let column_count = grid.iter().map(Vec::len).max().unwrap_or(0);
    if column_count < 5 || grid.len() < 3 {
        return false;
    }

    let mut filled_by_column = vec![0usize; column_count];
    let mut numeric_by_column = vec![0usize; column_count];

    for row in grid.iter().skip(1) {
        for (column_index, cell) in row.iter().enumerate() {
            let trimmed = cell.trim();
            if trimmed.is_empty() {
                continue;
            }
            filled_by_column[column_index] += 1;
            if looks_sticky_numeric_cell(trimmed) || matches!(trimmed, "-" | "—" | "–") {
                numeric_by_column[column_index] += 1;
            }
        }
    }

    let reliable_numeric_columns = (1..column_count)
        .filter(|&column_index| {
            let filled = filled_by_column[column_index];
            filled >= 2 && numeric_by_column[column_index] * 2 >= filled
        })
        .count();

    reliable_numeric_columns >= 3
}

fn table_risk_profile(page: &[StructuredBlockRecord]) -> (bool, bool) {
    let mut suspicious_tables = false;
    let mut high_risk_table = false;

    for block in page {
        let ambiguous_line = block_has_ambiguous_line_table_signal(block);
        let strong_gap_signal = block_has_strong_gap_table_signal(block);

        if let Some(grid) = block.table_grid.as_ref() {
            suspicious_tables = true;

            let inconsistent_shape = grid
                .first()
                .map(|header| {
                    let expected_cols = header.len();
                    expected_cols < 2
                        || grid.iter().skip(1).any(|row| {
                            row.len() != expected_cols
                                || row.iter().all(|cell| cell.trim().is_empty())
                        })
                })
                .unwrap_or(true);
            let blank_body_cells = grid_has_blank_body_cells(grid.as_slice());
            let inferred_from_alignment = matches!(
                block.table_type.as_deref(),
                Some("position" | "spatial" | "gap" | "aligned")
            );
            let numeric_review_needed =
                inferred_from_alignment && position_table_needs_numeric_review(grid.as_slice());

            let weak_grid = matches!(block.table_type.as_deref(), Some("ruled" | "rule_bounded"))
                && block.table_score < 1.0;
            if inconsistent_shape || blank_body_cells || numeric_review_needed || weak_grid {
                high_risk_table = true;
            }
        } else if block.table_score >= 0.60 || ambiguous_line {
            suspicious_tables = true;
            high_risk_table = true;
        } else if strong_gap_signal {
            suspicious_tables = true;
        }
    }

    (suspicious_tables, high_risk_table)
}

fn block_has_strong_gap_table_signal(block: &StructuredBlockRecord) -> bool {
    let gap_lines = block
        .raw_lines
        .iter()
        .filter(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || looks_like_sentence(trimmed) {
                return false;
            }
            let gap_count = TABLE_SPLIT_RE.find_iter(trimmed).count();
            let tokens = trimmed.split_whitespace().count();
            gap_count >= 2 && (3..=12).contains(&tokens)
        })
        .count();
    gap_lines >= 3
}

fn block_has_ambiguous_line_table_signal(block: &StructuredBlockRecord) -> bool {
    if block.table_grid.is_some() {
        return false;
    }
    let lines: Vec<String> = block_lines(block)
        .into_iter()
        .map(|line| squeeze_spaces(line.as_str()))
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() < 4 {
        return false;
    }

    let header_words = lines[0].split_whitespace().count();
    if !(2..=10).contains(&header_words) || looks_like_sentence(lines[0].as_str()) {
        return false;
    }

    let mut data_like_rows = 0usize;
    let mut compact_id_rows = 0usize;
    let mut numeric_rows = 0usize;
    for line in lines.iter().skip(1) {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 3 || tokens.len() > 14 || looks_like_sentence(line.as_str()) {
            continue;
        }
        let has_numeric = tokens.iter().any(|token| {
            looks_sticky_numeric_cell(token)
                || (token.contains(':') && token.chars().any(|ch| ch.is_ascii_digit()))
        });
        let has_compact_id = tokens
            .first()
            .is_some_and(|token| token.contains('-') && token.chars().any(|ch| ch.is_alphabetic()));
        if has_numeric {
            numeric_rows += 1;
        }
        if has_compact_id {
            compact_id_rows += 1;
        }
        if has_numeric || has_compact_id {
            data_like_rows += 1;
        }
    }

    data_like_rows >= 3 && (numeric_rows >= 2 || compact_id_rows >= 3)
}

fn table_confidence_penalty(suspicious_tables: bool, high_risk_table: bool) -> f64 {
    if !suspicious_tables {
        0.0
    } else if high_risk_table {
        0.22
    } else {
        0.05
    }
}

fn is_trivial_decorative_page_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let normalized = squeeze_spaces(trimmed);
    let char_count = normalized.chars().count();
    if char_count > 32 {
        return false;
    }

    let alpha_chars = normalized.chars().filter(|ch| ch.is_alphabetic()).count();
    let digit_chars = normalized.chars().filter(|ch| ch.is_ascii_digit()).count();
    let decorative_chars = normalized
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_alphanumeric())
        .count();

    alpha_chars == 0 && digit_chars == 0 && decorative_chars > 0
}

pub(super) fn calculate_page_confidence(
    needs_ocr: bool,
    suspicious_encoding: bool,
    suspicious_reading_order: bool,
    table_penalty: f64,
    suspicious_math: bool,
    whitespace_outlier: bool,
    low_text: bool,
) -> f64 {
    let mut confidence = 0.96_f64;
    if needs_ocr {
        confidence -= 0.34;
    }
    if suspicious_encoding {
        confidence -= 0.22;
    }
    if suspicious_reading_order {
        confidence -= 0.18;
    }
    if table_penalty > 0.0 {
        confidence -= table_penalty;
    }
    if suspicious_math {
        confidence -= 0.12;
    }
    if whitespace_outlier {
        confidence -= 0.08;
    }
    if low_text {
        confidence -= 0.10;
    }
    confidence.clamp(0.05, 0.99)
}

const ATTENTION_CONFIDENCE: f64 = 0.75;
const SUSPICIOUS_SPACING_CONFIDENCE: f64 = 0.70;

#[derive(Clone, Copy, Default)]
struct DocumentFlags {
    encoding: bool,
    reading_order: bool,
    tables: bool,
    ocr: bool,
    math: bool,
}

#[derive(Default)]
struct PageCounts {
    ocr: usize,
    encoding: usize,
    reading_order: usize,
    tables: usize,
    high_risk_tables: usize,
    math: usize,
    spacing: usize,
}

impl PageCounts {
    fn tally(pages: &[PageFindings]) -> Self {
        let mut counts = Self::default();
        for PageFindings {
            audit,
            high_risk_table,
            ..
        } in pages
        {
            counts.ocr += usize::from(audit.needs_ocr);
            counts.encoding += usize::from(audit.suspicious_encoding);
            counts.reading_order += usize::from(audit.suspicious_reading_order);
            counts.tables += usize::from(audit.suspicious_tables);
            counts.high_risk_tables += usize::from(audit.suspicious_tables && *high_risk_table);
            counts.math += usize::from(audit.suspicious_math);
            counts.spacing += usize::from(has_suspicious_spacing(audit));
        }
        counts
    }
}

struct PageFindings {
    audit: PageAudit,
    high_risk_table: bool,
    table_search_failed: bool,
}

impl PageFindings {
    fn needs_attention(&self) -> bool {
        let page = &self.audit;
        page.confidence < ATTENTION_CONFIDENCE
            || page.needs_ocr
            || page.suspicious_encoding
            || page.suspicious_reading_order
            || page.suspicious_math
            || has_suspicious_spacing(page)
            || self.high_risk_table
            || self.table_search_failed
            || page.warnings.iter().any(|w| {
                matches!(
                    w.code.as_str(),
                    oximd_core::OCR_CODE_REVIEW | oximd_core::IMAGE_TABLE_UNREAD
                )
            })
    }
}

fn has_suspicious_spacing(page: &PageAudit) -> bool {
    page.spacing.confidence < SUSPICIOUS_SPACING_CONFIDENCE
}

pub(super) fn build_document_audit_records_with_images(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    coarse_analysis: Option<&PdfAnalysis>,
    page_images: &[oximd_core::PageSignals],
) -> DocumentAudit {
    let findings = pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let body_size = body_size_at(page_body_sizes, index).max(1.0);
            audit_page(index + 1, page, body_size, page_images.get(index))
        })
        .collect::<Vec<_>>();
    let counts = PageCounts::tally(&findings);
    let pages_requiring_attention = findings
        .iter()
        .filter(|page| page.needs_attention())
        .map(|page| page.audit.page)
        .collect::<Vec<_>>();
    let page_audits = findings
        .into_iter()
        .map(|page| page.audit)
        .collect::<Vec<_>>();
    let document_text_chars = page_audits
        .iter()
        .map(|page| page.text_chars)
        .sum::<usize>();
    let total_pages = page_audits.len();
    let DocumentRisk {
        flags,
        confidence,
        text_layer_untrusted,
    } = document_risk(&page_audits, &counts, coarse_analysis, document_text_chars);
    let native_text_unusable = !page_audits.is_empty() && document_text_chars < 800;
    let ocr_page_majority = !page_audits.is_empty() && counts.ocr * 2 >= total_pages;
    let needs_ocr =
        flags.ocr && (native_text_unusable || ocr_page_majority || text_layer_untrusted);
    let confidence = apply_document_risk_confidence_adjustments(
        confidence,
        total_pages,
        flags,
        needs_ocr,
        &counts,
        !pages_requiring_attention.is_empty(),
    );
    let (mut warnings, recommendations) =
        document_warnings(flags, text_layer_untrusted, needs_ocr, counts.spacing);
    if page_audits.iter().any(|p| {
        p.warnings
            .iter()
            .any(|w| w.code == oximd_core::IMAGE_TABLE_UNREAD)
    }) {
        warnings.push(unread_table_warning(None));
    }
    if page_images.iter().any(|signals| signals.ocr_listing) {
        warnings.push(ocr_listing_warning(None));
    }
    let furniture_blocks = pages
        .iter()
        .flatten()
        .filter(|block| block.semantic_role.as_deref() == Some("furniture"))
        .count();

    let mut audit = DocumentAudit {
        confidence,
        readiness_score: 0.0,
        furniture_blocks,
        pages_requiring_attention,
        suspicious_encoding: flags.encoding,
        suspicious_reading_order: flags.reading_order,
        suspicious_tables: flags.tables,
        suspicious_math: flags.math,
        ocr_recommended: flags.ocr,
        warnings,
        recommendations,
        pages: page_audits,
        page_router: None,
        table_honesty: None,
        outline_applied: false,
        struct_tree_used: false,
        text_coverage: None,
    };
    audit.page_router = Some(classify_pages_from_audits(audit.pages.as_slice()));
    audit.readiness_score = compute_readiness_score(&audit);
    audit
}

struct DocumentRisk {
    flags: DocumentFlags,
    confidence: f64,
    text_layer_untrusted: bool,
}

fn document_risk(
    page_audits: &[PageAudit],
    counts: &PageCounts,
    coarse_analysis: Option<&PdfAnalysis>,
    document_text_chars: usize,
) -> DocumentRisk {
    let total_pages = page_audits.len();
    let mut flags = DocumentFlags {
        reading_order: counts.reading_order > 0,
        ..DocumentFlags::default()
    };

    let mut confidence = if page_audits.is_empty() {
        coarse_analysis
            .map(|analysis| analysis.confidence)
            .unwrap_or(0.25)
    } else {
        page_audits.iter().map(|page| page.confidence).sum::<f64>() / total_pages as f64
    };
    if counts.encoding > 0
        && counts.encoding as f64 >= DOCUMENT_ENCODING_PAGE_SHARE * total_pages as f64
    {
        flags.encoding = true;
    }
    if let Some(analysis) = coarse_analysis {
        let math_notation = analysis
            .risk_signals
            .iter()
            .any(|signal| signal == "math_notation");
        flags.ocr |= analysis.is_scanned;
        flags.encoding |= analysis.has_encoding_issues;
        flags.tables |= analysis.has_tables && page_audits.is_empty();
        flags.math |= math_notation;
        confidence = (confidence + analysis.confidence) * 0.5;
    }
    if !page_audits.is_empty() {
        flags.tables = counts.high_risk_tables.saturating_mul(16) > total_pages
            || counts.tables.saturating_mul(8) > total_pages;
        flags.math = counts.math.saturating_mul(8) > total_pages;
        flags.ocr |= counts.ocr * 4 > total_pages;
    }
    if front_matter_only_ocr_pages(page_audits, document_text_chars) {
        flags.ocr = false;
        let reliable_pages = page_audits
            .iter()
            .filter(|page| !page.needs_ocr && page.confidence >= ATTENTION_CONFIDENCE)
            .collect::<Vec<_>>();
        if !reliable_pages.is_empty() {
            confidence = reliable_pages
                .iter()
                .map(|page| page.confidence)
                .sum::<f64>()
                / reliable_pages.len() as f64;
        }
    }
    let text_layer_untrusted = text_layer_is_untrusted(page_audits);
    flags.ocr |= text_layer_untrusted;
    if total_pages >= 20 && flags.tables && counts.reading_order * 10 <= total_pages {
        flags.reading_order = false;
    }
    DocumentRisk {
        flags,
        confidence,
        text_layer_untrusted,
    }
}

fn audit_page(
    page_number: usize,
    page: &StructuredPageRecord,
    body_size: f64,
    signals: Option<&oximd_core::PageSignals>,
) -> PageFindings {
    let page_text = page
        .iter()
        .map(|block| block.text.as_str())
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let normalized = squeeze_spaces(page_text.as_str());
    let text = normalized.as_str();
    let TextShares {
        chars: text_chars,
        alpha: alpha_ratio,
        whitespace: whitespace_ratio,
        replacement: replacement_char_ratio,
    } = TextShares::of(text);
    let trivial_decorative_text = text_chars > 0 && is_trivial_decorative_page_text(text);
    let suspicious_encoding = detect_encoding_issues(text);
    let table_error = signals.and_then(|signals| signals.table_error.as_deref());
    let (suspicious_tables, high_risk_table) = table_risk_profile(page.as_slice());
    let suspicious_math = page_is_math_dense(page, text, suspicious_tables);

    let columns = ColumnFindings::of(page, text_chars, suspicious_tables, high_risk_table);
    let suspicious_columns = columns.has_columns;
    let suspicious_reading_order = columns.suspicious_reading_order;
    let columns_explained = columns.explained;

    let whitespace_fragmented = whitespace_fragmentation(
        whitespace_ratio,
        text_chars,
        suspicious_tables,
        high_risk_table,
    ) && !columns_explained;
    let spacing = build_page_text_spacing_audit(page.as_slice());
    let spacing_fragmented =
        spacing.confidence < SUSPICIOUS_SPACING_CONFIDENCE && !columns_explained;

    let low_text = text_chars < 20;
    let needs_ocr = !trivial_decorative_text
        && page_needs_ocr(
            signals,
            text_chars,
            alpha_ratio,
            suspicious_tables,
            page.is_empty(),
        );

    let extraction_error = signals.and_then(|signals| signals.extraction_error.as_deref());
    let confidence = if extraction_error.is_some() {
        0.0
    } else {
        calculate_page_confidence(
            needs_ocr,
            suspicious_encoding,
            suspicious_reading_order,
            table_confidence_penalty(suspicious_tables, high_risk_table),
            suspicious_math,
            whitespace_fragmented || spacing_fragmented,
            low_text,
        )
    };

    let mut audit = PageAudit {
        page: page_number,
        confidence,
        text_chars,
        text_density: text_chars as f64 / body_size,
        alpha_ratio,
        whitespace_ratio,
        suspicious_encoding,
        suspicious_reading_order,
        suspicious_tables,
        suspicious_math,
        suspicious_columns,
        needs_ocr,
        spacing,
        classifier: classifier_signals(needs_ocr, text_chars, replacement_char_ratio, signals),
        warnings: Vec::new(),
        recommendations: Vec::new(),
    };
    (audit.warnings, audit.recommendations) = page_warnings(
        &audit,
        extraction_error,
        table_error,
        high_risk_table,
        columns.multiple_bands,
        whitespace_fragmented,
    );
    if signals.is_some_and(|s| super::image_ocr::has_unread_table(page, s, body_size)) {
        audit.warnings.push(unread_table_warning(Some(page_number)));
    }
    if signals.is_some_and(|s| s.ocr_listing) {
        audit.warnings.push(ocr_listing_warning(Some(page_number)));
    }
    PageFindings {
        audit,
        high_risk_table,
        table_search_failed: table_error.is_some(),
    }
}

fn whitespace_fragmentation(
    whitespace_ratio: f64,
    text_chars: usize,
    suspicious_tables: bool,
    high_risk_table: bool,
) -> bool {
    let whitespace_outlier = !(0.03..=0.40).contains(&whitespace_ratio) && text_chars > 40;
    (whitespace_outlier && (!suspicious_tables || high_risk_table))
        || (high_risk_table && text_chars > 120 && whitespace_ratio > 0.12)
}

fn classifier_signals(
    needs_ocr: bool,
    text_chars: usize,
    replacement_char_ratio: f64,
    signals: Option<&oximd_core::PageSignals>,
) -> PageClassifierSignals {
    PageClassifierSignals {
        text_op_density: if needs_ocr { 0.12 } else { 0.82 },
        image_op_count: signals.map_or(usize::from(needs_ocr && text_chars <= 80), |image| {
            image.image_count
        }),
        invisible_text_ratio: 0.0,
        replacement_char_ratio,
        image_coverage: signals.map(|image| image.image_coverage),
    }
}

struct ColumnFindings {
    has_columns: bool,
    multiple_bands: bool,
    suspicious_reading_order: bool,
    explained: bool,
}

impl ColumnFindings {
    fn of(
        page: &StructuredPageRecord,
        text_chars: usize,
        suspicious_tables: bool,
        high_risk_table: bool,
    ) -> Self {
        let layout_plan = column_plan(page);
        let multiple_bands = layout_plan.as_ref().is_some_and(|plan| plan.band_count > 1);
        let order_disagrees = layout_plan.as_ref().is_some_and(|plan| plan.reordered);
        let has_columns = layout_plan.as_ref().is_some_and(|plan| plan.has_columns);
        let suspicious_reading_order =
            has_columns && !suspicious_tables && order_disagrees && text_chars >= 900;
        ColumnFindings {
            has_columns,
            multiple_bands,
            suspicious_reading_order,
            explained: has_columns && !suspicious_reading_order && !high_risk_table,
        }
    }
}

struct TextShares {
    chars: usize,
    alpha: f64,
    whitespace: f64,
    replacement: f64,
}

impl TextShares {
    fn of(text: &str) -> Self {
        let chars = text.chars().count();
        let alpha_chars = text.chars().filter(|ch| ch.is_alphabetic()).count();
        let whitespace_chars = text.chars().filter(|ch| ch.is_whitespace()).count();
        let non_space_chars = chars - whitespace_chars;
        let alpha = if non_space_chars == 0 {
            0.0
        } else {
            alpha_chars as f64 / non_space_chars as f64
        };
        let whitespace = if chars == 0 {
            1.0
        } else {
            whitespace_chars as f64 / chars as f64
        };
        let replacement = if chars == 0 {
            0.0
        } else {
            text.chars().filter(|ch| *ch == '\u{FFFD}').count() as f64 / chars as f64
        };
        Self {
            chars,
            alpha,
            whitespace,
            replacement,
        }
    }
}

fn column_plan(page: &StructuredPageRecord) -> Option<TwoColumnPlan> {
    let block_layout = page
        .iter()
        .enumerate()
        .filter_map(|(index, block)| block.bbox.map(|(x0, y0, x1, y1)| (index, x0, y0, x1, y1)))
        .collect::<Vec<_>>();
    build_two_column_plan(block_layout.as_slice())
}

fn page_needs_ocr(
    signals: Option<&oximd_core::PageSignals>,
    text_chars: usize,
    alpha_ratio: f64,
    suspicious_tables: bool,
    page_is_empty: bool,
) -> bool {
    let low_text = text_chars < 20;
    match signals {
        Some(image) => {
            let garbled_scrap =
                text_chars > 0 && low_text && alpha_ratio < 0.15 && !suspicious_tables;
            garbled_scrap
                || (text_chars < SCANNED_PAGE_MAX_TEXT_CHARS
                    && image.image_coverage >= SCANNED_IMAGE_COVERAGE)
        }
        None => {
            text_chars == 0
                || (low_text && alpha_ratio < 0.15 && !suspicious_tables)
                || page_is_empty
        }
    }
}

fn page_is_math_dense(page: &StructuredPageRecord, text: &str, has_tables: bool) -> bool {
    let lines = || page.iter().flat_map(|block| block.lines.iter());
    let display = lines()
        .filter(|line| line.math_kind.as_deref() == Some("display"))
        .count();
    let explicit = lines()
        .filter(|line| is_explicit_math_line(line.text.as_str()))
        .count();
    if has_tables {
        return display >= 1 || explicit >= 2;
    }
    let marked = lines()
        .filter(|line| line.math_kind.is_some() || line.math_tex.is_some())
        .count();
    display >= 1
        || explicit >= 1
        || marked >= 2
        || (marked >= 1 && detect_document_math_signal(text))
}

fn page_warnings(
    page: &PageAudit,
    extraction_error: Option<&str>,
    table_error: Option<&str>,
    high_risk_table: bool,
    multiple_bands: bool,
    whitespace_fragmented: bool,
) -> (Vec<AuditWarning>, Vec<String>) {
    let number = Some(page.page);
    let mut warnings = Vec::new();
    let mut recommendations = Vec::new();
    let mut advise = |text: &str| recommendations.push(text.to_string());

    if let Some(error) = extraction_error {
        warnings.push(audit_warning(
            oximd_core::PAGE_EXTRACTION_FAILED,
            AuditSeverity::Critical,
            format!("This page could not be read and was left empty: {error}"),
            number,
        ));
    }
    if let Some(error) = table_error {
        warnings.push(audit_warning(
            "table_detection_failed",
            AuditSeverity::Warning,
            format!("Tables on this page could not be read and were kept as plain text: {error}"),
            number,
        ));
        advise("Compare the tables on this page with the original.");
    }
    if page.needs_ocr {
        warnings.push(audit_warning(
            "ocr_recommended",
            AuditSeverity::Critical,
            "Very little recoverable text was found on this page. OCR is recommended.",
            number,
        ));
        advise("Run OCR or set --ocr force for this document.");
    }
    if page.suspicious_encoding {
        warnings.push(audit_warning(
            "encoding_suspect",
            AuditSeverity::Warning,
            "The extracted text contains replacement, control, or printable-corruption patterns that suggest encoding loss.",
            number,
        ));
        advise("Review original PDF text encoding or compare against the source document.");
    }
    if page.suspicious_reading_order {
        warnings.push(audit_warning(
            "reading_order_suspect",
            AuditSeverity::Warning,
            "The block sequence disagrees with the reading order implied by the columns.",
            number,
        ));
        if multiple_bands {
            advise("Check the column sequence above and below full-width blocks.");
        } else {
            advise("Review this page for column ordering issues.");
        }
    }
    if page.suspicious_tables {
        warnings.push(audit_warning(
            "table_signal",
            AuditSeverity::Info,
            "This page contains tabular structure. Markdown and JSON share the same extracted cells.",
            number,
        ));
        advise("Inspect the structured JSON/table output for this page.");
        if high_risk_table {
            warnings.push(audit_warning(
                "table_structure_review",
                AuditSeverity::Warning,
                "Check table boundaries, blanks and merged values against the source page.",
                number,
            ));
            advise("Compare table headers and values with the original page, not just the JSON.");
        }
    }
    if page.suspicious_math {
        warnings.push(audit_warning(
            "math_dense",
            AuditSeverity::Info,
            "This page contains dense mathematical notation. Review inline and display math formatting carefully.",
            number,
        ));
        advise(
            "Verify display equations and inline math in the Markdown and structured JSON outputs.",
        );
    }
    if whitespace_fragmented {
        warnings.push(audit_warning(
            "whitespace_sanity",
            AuditSeverity::Info,
            "Whitespace distribution is unusual for prose and may indicate layout fragmentation.",
            number,
        ));
    }
    if has_suspicious_spacing(page) {
        warnings.push(audit_warning(
            "spacing_decision_review",
            AuditSeverity::Warning,
            "Text spacing decisions show suspicious split or fused word patterns on this page.",
            number,
        ));
        advise(
            "Inspect spacing samples in the page audit before trusting this page for RAG ingestion.",
        );
    }
    (warnings, recommendations)
}

fn document_warnings(
    flags: DocumentFlags,
    text_layer_untrusted: bool,
    needs_ocr: bool,
    spacing_pages: usize,
) -> (Vec<AuditWarning>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut recommendations = Vec::new();
    let mut flag = |code: &str, severity: AuditSeverity, message: &str, advice: Option<&str>| {
        warnings.push(audit_warning(code, severity, message, None));
        recommendations.extend(advice.map(str::to_string));
    };

    if flags.ocr && text_layer_untrusted {
        flag(
            "document_text_layer_untrusted",
            AuditSeverity::Critical,
            "The embedded PDF text layer appears corrupted or badly fragmented across too many pages for trustworthy Markdown/RAG output.",
            Some(
                "Convert again with --ocr auto before indexing this document; its text layer is not reliable enough for AI/RAG.",
            ),
        );
    } else if flags.ocr {
        flag(
            "document_ocr_recommended",
            AuditSeverity::Critical,
            "The document contains pages with too little text for a trustworthy direct extraction.",
            Some("Prefer OCR-enabled conversion for this file and review the flagged pages first."),
        );
    }
    if needs_ocr {
        flag(
            "needs_ocr",
            AuditSeverity::Critical,
            "Native PDF extraction produced too little recoverable text for reliable Markdown or RAG indexing.",
            Some(
                "Convert again with --ocr auto before indexing or using the Markdown as final output.",
            ),
        );
    }
    if flags.reading_order {
        flag(
            "document_reading_order",
            AuditSeverity::Warning,
            "At least one page has column geometry that can confuse reading order.",
            Some(
                "Check the pages flagged for reading order before trusting the Markdown verbatim.",
            ),
        );
    }
    if flags.tables {
        flag(
            "document_tables",
            AuditSeverity::Info,
            "The document contains strong table signals; verify extracted tables against the original pages.",
            None,
        );
    }
    if flags.math {
        flag(
            "document_math_review",
            AuditSeverity::Info,
            "The document contains dense mathematical notation; review formulas and display equations in the final Markdown.",
            Some(
                "Review math-heavy pages against the structured JSON before trusting the Markdown verbatim.",
            ),
        );
    }
    if flags.encoding {
        flag(
            "document_encoding",
            AuditSeverity::Warning,
            "The extracted text shows signs of encoding damage on at least one page.",
            Some(
                "Do not publish or index the Markdown until the flagged encoding-damaged pages are reviewed.",
            ),
        );
    }
    if spacing_pages > 0 {
        flag(
            "document_spacing_review",
            AuditSeverity::Warning,
            "At least one page has suspicious text spacing decisions that can affect Markdown/RAG quality.",
            Some(
                "Review page spacing audit samples before publishing or indexing the affected Markdown.",
            ),
        );
    }
    (warnings, recommendations)
}

pub(super) fn attach_table_honesty_audit(
    audit: &mut DocumentAudit,
    pages: &[StructuredPageRecord],
    prose_column_demotions: usize,
    large_document_scale: bool,
    markdown: Option<&str>,
) {
    let mut grid_blocks = 0usize;
    let mut grid_rows = 0usize;
    for page in pages {
        for block in page {
            if let Some(grid) = block.table_grid.as_ref() {
                grid_blocks += 1;
                grid_rows += grid.len();
            }
        }
    }
    audit.table_honesty = Some(oximd_core::TableHonestyAuditOut {
        schema_version: oximd_core::TABLE_HONESTY_SCHEMA_VERSION.to_string(),
        grid_blocks,
        grid_rows,
        prose_column_demotions,
        md_pipe_rows: markdown.map(oximd_core::count_markdown_pipe_rows),
        large_document_scale,
    });
}

pub(super) fn flag_empty_pdf(audit: &mut DocumentAudit, ocr_mode: &str) {
    if audit.pages.is_empty() || audit.pages.iter().any(|p| p.text_chars > 0) {
        return;
    }
    let failed = audit
        .pages
        .iter()
        .filter(|p| {
            p.warnings
                .iter()
                .any(|w| w.code == oximd_core::PAGE_EXTRACTION_FAILED)
        })
        .count();
    let read = matches!(ocr_mode, "auto" | "force" | "tesseract");
    let scan = audit.pages.iter().any(|page| page.needs_ocr);
    audit.ocr_recommended = scan && !read && failed == 0;
    let message = if failed > 0 {
        let unit = if failed == 1 { "page" } else { "pages" };
        format!("No text extracted. {failed} {unit} could not be read. Check the source PDF.")
    } else if audit.ocr_recommended {
        "No text extracted. Try `--ocr auto` to read page images.".to_string()
    } else if read {
        "No text recovered with OCR enabled. Check the source PDF.".to_string()
    } else {
        "No text extracted. Check the source PDF.".to_string()
    };
    audit
        .warnings
        .retain(|w| !matches!(w.code.as_str(), "document_ocr_recommended" | "needs_ocr"));
    audit.warnings.push(audit_warning(
        oximd_core::NO_TEXT_EXTRACTED,
        AuditSeverity::Critical,
        &message,
        None,
    ));
    audit.recommendations = vec![message];
}

pub(crate) fn normalize_document_audit_confidence(audit: &mut DocumentAudit) {
    audit.confidence = if audit.no_text_notice().is_some() {
        0.
    } else {
        audit.confidence.clamp(0.05, 0.99)
    };
    audit.pages_requiring_attention.sort_unstable();
    audit.pages_requiring_attention.dedup();
    for page in &mut audit.pages {
        page.confidence = page.confidence.clamp(0.05, 0.99);
    }
}

pub(super) fn serialize_document_audit_json(audit: &DocumentAudit) -> Result<String, Error> {
    let mut value = serde_json::to_value(audit).map_err(|err| err.to_string())?;
    if let serde_json::Value::Object(ref mut object) = value {
        object.insert(
            "confidence".to_string(),
            audit_metric_json_value(audit.confidence),
        );
        if let Some(average) = audit_average_page_confidence(audit) {
            object.insert(
                "average_page_confidence".to_string(),
                audit_metric_json_value(average),
            );
        }
        if let Some(reliable) = audit_reliable_page_confidence(audit) {
            object.insert(
                "reliable_page_confidence".to_string(),
                audit_metric_json_value(reliable),
            );
        }
        object.insert(
            "low_confidence_pages".to_string(),
            serde_json::json!(audit_low_confidence_pages(audit)),
        );
        let adjustment_reason = audit_confidence_adjustment_reason(audit);
        object.insert(
            "confidence_is_adjusted".to_string(),
            serde_json::json!(adjustment_reason.is_some()),
        );
        object.insert("confidence_is_capped".to_string(), serde_json::json!(false));
        if let Some(reason) = adjustment_reason {
            object.insert(
                "confidence_adjustment_reason".to_string(),
                serde_json::json!(reason),
            );
        }
    }
    serde_json::to_string_pretty(&value).map_err(|err| Error::Conversion(err.to_string()))
}

fn audit_metric_json_value(value: f64) -> serde_json::Value {
    let rounded = if value.is_finite() {
        (value * 1_000_000.0).round() / 1_000_000.0
    } else {
        0.0
    };
    serde_json::json!(rounded)
}

pub(super) fn has_damaged_text(page: &PageAudit) -> bool {
    page.suspicious_encoding || has_suspicious_spacing(page)
}

pub(super) fn text_layer_is_untrusted(pages: &[PageAudit]) -> bool {
    let damaged = pages.iter().filter(|page| has_damaged_text(page)).count();
    pages.len() >= UNTRUSTED_TEXT_MIN_PAGES
        && damaged as f64 >= BLOCKING_OCR_PAGE_SHARE * pages.len() as f64
}

fn apply_document_risk_confidence_adjustments(
    confidence: f64,
    total_pages: usize,
    flags: DocumentFlags,
    needs_ocr: bool,
    counts: &PageCounts,
    has_attention_pages: bool,
) -> f64 {
    if total_pages == 0 {
        return confidence.clamp(0.05, 0.99);
    }
    if needs_ocr {
        return confidence.min(0.55).clamp(0.05, 0.99);
    }
    let penalty = |pages, base, scale, max| {
        proportional_document_penalty(pages, total_pages, base, scale, max)
    };
    let mut adjusted = confidence;
    if flags.ocr {
        adjusted -= penalty(counts.ocr, 0.02, 0.22, 0.10);
    }
    if flags.encoding {
        adjusted -= penalty(counts.encoding, 0.02, 0.25, 0.12);
    }
    if flags.reading_order {
        adjusted -= penalty(counts.reading_order, 0.02, 0.18, 0.12);
    }
    if flags.tables && has_attention_pages {
        adjusted -= penalty(counts.high_risk_tables.max(counts.tables), 0.01, 0.10, 0.08);
    }
    if flags.math {
        adjusted -= penalty(counts.math, 0.01, 0.08, 0.07);
    }
    if counts.spacing > 0 {
        adjusted -= penalty(counts.spacing, 0.01, 0.08, 0.06);
    }
    adjusted.clamp(0.05, 0.99)
}

fn proportional_document_penalty(
    affected_pages: usize,
    total_pages: usize,
    base: f64,
    scale: f64,
    max_penalty: f64,
) -> f64 {
    if affected_pages == 0 || total_pages == 0 {
        return 0.0;
    }
    let ratio = affected_pages as f64 / total_pages as f64;
    (base + ratio * scale).min(max_penalty)
}

fn front_matter_only_ocr_pages(pages: &[PageAudit], document_text_chars: usize) -> bool {
    if pages.is_empty() || document_text_chars < 800 {
        return false;
    }
    let ocr_pages = pages
        .iter()
        .filter(|page| page.needs_ocr)
        .collect::<Vec<_>>();
    if ocr_pages.is_empty() || ocr_pages.iter().any(|page| page.page > 3) {
        return false;
    }
    pages
        .iter()
        .any(|page| !page.needs_ocr && page.confidence >= 0.75 && page.text_chars >= 500)
}

const BLOCKING_OCR_PAGE_SHARE: f64 = 0.25;

const UNTRUSTED_TEXT_MIN_PAGES: usize = 8;

const DOCUMENT_ENCODING_PAGE_SHARE: f64 = 0.1;

const SCANNED_PAGE_MAX_TEXT_CHARS: usize = 40;

const SCANNED_IMAGE_COVERAGE: f64 = 0.3;

const MIN_USABLE_NATIVE_TEXT_CHARS: usize = 800;

pub(super) fn has_blocking_ocr_need(audit: &DocumentAudit) -> bool {
    if audit.ocr_recommended {
        return true;
    }
    let document_text_chars = audit
        .pages
        .iter()
        .map(|page| page.text_chars)
        .sum::<usize>();
    let ocr_pages = ocr_page_numbers(audit);
    if ocr_pages.is_empty()
        || front_matter_only_ocr_pages(audit.pages.as_slice(), document_text_chars)
    {
        return false;
    }
    let page_count = audit.pages.len().max(1);
    document_text_chars < MIN_USABLE_NATIVE_TEXT_CHARS
        || ocr_pages.len() as f64 >= BLOCKING_OCR_PAGE_SHARE * page_count as f64
}

fn ocr_page_numbers(audit: &DocumentAudit) -> std::collections::BTreeSet<usize> {
    let routed = audit.page_router.iter().flat_map(|router| {
        router
            .pages
            .iter()
            .filter(|route| {
                route.decision == oximd_core::OcrDecision::ForcePage
                    || route
                        .reasons
                        .iter()
                        .any(|reason| reason == oximd_core::REASON_FORCE_PAGE_UNRESOLVED)
            })
            .map(|route| route.page)
    });
    audit
        .pages
        .iter()
        .filter(|page| page.needs_ocr)
        .map(|page| page.page)
        .chain(routed)
        .collect()
}

pub(super) fn page_has_blocking_low_confidence(audit: &DocumentAudit, page: &PageAudit) -> bool {
    if page.confidence >= 0.55 {
        return false;
    }
    if page.needs_ocr && !has_blocking_ocr_need(audit) {
        return false;
    }
    let document_text_chars = audit
        .pages
        .iter()
        .map(|page| page.text_chars)
        .sum::<usize>();
    !(page.needs_ocr
        && page.page <= 3
        && front_matter_only_ocr_pages(audit.pages.as_slice(), document_text_chars))
}
