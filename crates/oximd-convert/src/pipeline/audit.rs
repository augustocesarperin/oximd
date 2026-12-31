pub(super) mod compare_page;
pub(super) mod quality_notice;
pub(super) mod text_coverage;
mod text_spacing;

use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, DocumentAudit, HIDDEN_TEXT, IMAGE_TABLE_UNREAD,
    MathKind, NO_TEXT_EXTRACTED, OCR_CODE_REVIEW, OcrMode, PAGE_EXTRACTION_FAILED, PageAudit,
    PageSignals, StructuredBlockRecord, StructuredPageRecord, TEXT_UNREAD, TableType, body_size_at,
};

use super::compile::block_semantics::looks_like_sentence;
use super::compile::page_plan::DocumentPlan;
use super::prepare::math::is_explicit_math_line;
use super::prepare::reading_order::{build_two_column_plan, holds_two_columns_of_text, layout_of};
use super::prepare::tables::TABLE_SPLIT_RE;
use super::prepare::tables::positioned_tables::{block_lines, looks_sticky_numeric_cell};
use super::prepare::text_normalization::squeeze_spaces;
use super::text_signals::{detect_document_math_signal, detect_encoding_issues};
use text_spacing::build_page_text_spacing_audit;

const OCR_RECOMMENDED: &str = "document_ocr_recommended";
const TABLE_STRUCTURE_REVIEW: &str = "table_structure_review";
const READING_ORDER_SUSPECT: &str = "reading_order_suspect";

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
        IMAGE_TABLE_UNREAD,
        AuditSeverity::Warning,
        "A table caption borders an image without a recovered grid. Check the original for missing values.",
        page,
    )
}

fn ocr_listing_warning(page: Option<usize>) -> AuditWarning {
    audit_warning(
        OCR_CODE_REVIEW,
        AuditSeverity::Warning,
        "Code was read from an image. Verify symbols and indentation against the original before use.",
        page,
    )
}

fn hidden_text_warning(page: Option<usize>) -> AuditWarning {
    audit_warning(
        HIDDEN_TEXT,
        AuditSeverity::Info,
        "Text that a reader cannot see was left out.",
        page,
    )
}

fn unread_text_warning(page: Option<usize>) -> AuditWarning {
    audit_warning(
        TEXT_UNREAD,
        AuditSeverity::Warning,
        "Handwriting or text in letters that the reader does not know was not read.",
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

fn table_risk_profile<'a>(
    blocks: impl IntoIterator<Item = &'a StructuredBlockRecord>,
) -> (bool, bool) {
    let mut suspicious_tables = false;
    let mut high_risk_table = false;

    for block in blocks {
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
                block.table_type,
                Some(TableType::Spatial | TableType::Gap | TableType::Aligned | TableType::Learned)
            );
            let numeric_review_needed =
                inferred_from_alignment && position_table_needs_numeric_review(grid.as_slice());

            let weak_grid = matches!(
                block.table_type,
                Some(TableType::Ruled | TableType::RuleBounded)
            ) && block.table_score < 1.0;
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

pub(super) fn build_document_audit_records_with_images(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    page_images: &[PageSignals],
) -> DocumentAudit {
    audit_of_pages(audit_pages(pages, page_body_sizes, page_images))
}

pub(super) fn audit_pages(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    page_images: &[PageSignals],
) -> Vec<PageAudit> {
    let audit = |(index, page)| {
        let body_size = body_size_at(page_body_sizes, index).max(1.0);
        audit_page(index + 1, page, body_size, page_images.get(index))
    };
    pages.iter().enumerate().map(audit).collect()
}

/// A listing can look like a table, and a page with a few short lines like two columns.
pub(super) fn drop_settled_doubts(
    audits: &mut [PageAudit],
    pages: &[StructuredPageRecord],
    plan: &DocumentPlan,
) {
    for ((audit, page), planned) in audits.iter_mut().zip(pages).zip(plan) {
        let is_open = |kind| !matches!(kind, BlockKind::Code | BlockKind::List);
        let open = page.iter().zip(planned).filter(|(_, it)| is_open(it.kind));
        let (_, high_risk_table) = table_risk_profile(open.map(|(block, _)| block));
        audit.suspicious_reading_order &= holds_two_columns_of_text(page);
        let is_out_of_order = audit.suspicious_reading_order;
        audit
            .warnings
            .retain(|warning| match warning.code.as_str() {
                TABLE_STRUCTURE_REVIEW => high_risk_table,
                READING_ORDER_SUSPECT => is_out_of_order,
                _ => true,
            });
    }
}

pub(super) fn audit_of_pages(pages: Vec<PageAudit>) -> DocumentAudit {
    let mut warnings = document_warnings(&pages);
    for warning in [
        unread_table_warning(None),
        ocr_listing_warning(None),
        hidden_text_warning(None),
        unread_text_warning(None),
    ] {
        if pages.iter().any(|page| page.warns_of(&warning.code)) {
            warnings.push(warning);
        }
    }
    let needs_review = pages.iter().filter(|page| !page.warnings.is_empty());
    DocumentAudit {
        ocr_recommended: text_is_missing(&pages) || text_layer_is_untrusted(&pages),
        pages_requiring_attention: needs_review.map(|page| page.page).collect(),
        warnings,
        pages,
        ..DocumentAudit::default()
    }
}

pub(super) type Finding<'a> = (bool, &'a str, AuditSeverity, &'a str);

pub(super) fn warnings_of<const N: usize>(
    findings: [Finding<'_>; N],
    page: Option<usize>,
) -> impl Iterator<Item = AuditWarning> {
    let found = findings.into_iter().filter(|(found, ..)| *found);
    found.map(move |(_, code, severity, message)| audit_warning(code, severity, message, page))
}

fn document_warnings(pages: &[PageAudit]) -> Vec<AuditWarning> {
    let total = pages.len();
    let count = |found: fn(&PageAudit) -> bool| pages.iter().filter(|page| found(page)).count();
    let damaged = count(|page| page.suspicious_encoding);
    let out_of_order = count(|page| page.suspicious_reading_order);
    let is_full_of_tables = count(|page| page.suspicious_tables) * 8 > total
        || count(|page| page.warns_of(TABLE_STRUCTURE_REVIEW)) * 16 > total;
    let only_tables_look_out_of_order =
        total >= 20 && is_full_of_tables && out_of_order * 10 <= total;
    let is_untrusted = text_layer_is_untrusted(pages);
    warnings_of(
        [
            (
                is_untrusted,
                "document_text_layer_untrusted",
                AuditSeverity::Critical,
                "The text layer is damaged on too many pages to be trusted.",
            ),
            (
                text_is_missing(pages) && !is_untrusted,
                OCR_RECOMMENDED,
                AuditSeverity::Critical,
                "Too many pages hold little or no text.",
            ),
            (
                out_of_order > 0 && !only_tables_look_out_of_order,
                "document_reading_order",
                AuditSeverity::Warning,
                "The columns of some pages may have been read in the wrong order.",
            ),
            (
                is_full_of_tables,
                "document_tables",
                AuditSeverity::Info,
                "The document has many tables. Compare them with the original.",
            ),
            (
                count(|page| page.suspicious_math) * 8 > total,
                "document_math_review",
                AuditSeverity::Info,
                "The document has many formulas. Compare them with the original.",
            ),
            (
                damaged > 0 && damaged * 10 >= total,
                "document_encoding",
                AuditSeverity::Warning,
                "Letters were lost on some pages.",
            ),
            (
                count(|page| page.spacing.is_suspicious()) > 0,
                "document_spacing_review",
                AuditSeverity::Warning,
                "Words are split or joined on some pages.",
            ),
        ],
        None,
    )
    .collect()
}

fn audit_page(
    number: usize,
    page: &StructuredPageRecord,
    body_size: f64,
    signals: Option<&PageSignals>,
) -> PageAudit {
    let text = page
        .iter()
        .map(|block| block.text.as_str())
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let text = squeeze_spaces(&text);
    let shares = TextShares::of(&text);
    let extraction_error = signals.and_then(|signals| signals.extraction_error.as_deref());
    let table_error = signals.and_then(|signals| signals.table_error.as_deref());
    let (suspicious_tables, high_risk_table) = table_risk_profile(page);
    let columns = build_two_column_plan(&layout_of(page));
    let mut audit = PageAudit {
        page: number,
        text_chars: shares.chars,
        needs_ocr: extraction_error.is_none()
            && page_needs_ocr(&text, &shares, signals, suspicious_tables),
        garbled_text: false,
        suspicious_encoding: detect_encoding_issues(&text),
        suspicious_reading_order: !suspicious_tables
            && shares.chars >= FULL_PAGE_CHARS
            && columns.as_ref().is_some_and(|plan| plan.reordered),
        suspicious_tables,
        suspicious_math: page_is_math_dense(page, &text, suspicious_tables),
        spacing: build_page_text_spacing_audit(page),
        warnings: Vec::new(),
    };
    audit.garbled_text = text_is_garbled(&audit, &shares, columns.is_some());
    audit.warnings = page_warnings(&audit, high_risk_table, extraction_error, table_error);
    if signals.is_some_and(|s| super::scans::pictures::has_unread_table(page, s, body_size)) {
        audit.warnings.push(unread_table_warning(Some(number)));
    }
    if signals.is_some_and(|s| s.ocr_listing) {
        audit.warnings.push(ocr_listing_warning(Some(number)));
    }
    if signals.is_some_and(|s| !s.hidden_text.is_empty()) {
        audit.warnings.push(hidden_text_warning(Some(number)));
    }
    if signals.is_some_and(|s| s.unread_text) {
        audit.warnings.push(unread_text_warning(Some(number)));
    }
    audit
}

fn page_warnings(
    page: &PageAudit,
    high_risk_table: bool,
    extraction_error: Option<&str>,
    table_error: Option<&str>,
) -> Vec<AuditWarning> {
    let number = Some(page.page);
    let failures = [
        extraction_error.map(|error| {
            audit_warning(
                PAGE_EXTRACTION_FAILED,
                AuditSeverity::Critical,
                format!("This page could not be read and was left empty: {error}"),
                number,
            )
        }),
        table_error.map(|error| {
            audit_warning(
                "table_detection_failed",
                AuditSeverity::Warning,
                format!("The tables of this page were kept as plain text: {error}"),
                number,
            )
        }),
    ];
    let doubts = warnings_of(
        [
            (
                page.needs_ocr,
                "ocr_recommended",
                AuditSeverity::Critical,
                "Little or no text was found on this page. OCR is recommended.",
            ),
            (
                page.suspicious_encoding,
                "encoding_suspect",
                AuditSeverity::Warning,
                "Letters of this page were lost.",
            ),
            (
                page.suspicious_reading_order,
                READING_ORDER_SUSPECT,
                AuditSeverity::Warning,
                "The columns of this page may have been read in the wrong order.",
            ),
            (
                high_risk_table,
                TABLE_STRUCTURE_REVIEW,
                AuditSeverity::Warning,
                "Compare the borders, blanks and values of the table with the original.",
            ),
            (
                page.spacing.is_suspicious(),
                "spacing_decision_review",
                AuditSeverity::Warning,
                "Words are split or joined on this page.",
            ),
        ],
        number,
    );
    failures.into_iter().flatten().chain(doubts).collect()
}

const FULL_PAGE_CHARS: usize = 900;
const LONE_WORD_CHARS: usize = 20;
const PICTURE_PAGE_MAX_CHARS: usize = 80;
const PICTURE_PAGE_MIN_COVERAGE: f64 = 0.3;
const GARBLED_MIN_LOST_SHARE: f64 = 0.02;
const GOOD_TABLE_PAGE_CHARS: usize = 200;

struct TextShares {
    chars: usize,
    alpha: f64,
    whitespace: f64,
    lost: f64,
}

impl TextShares {
    fn of(text: &str) -> Self {
        let chars = text.chars().count();
        let count = |is: fn(char) -> bool| text.chars().filter(|&ch| is(ch)).count() as f64;
        let whitespace = count(char::is_whitespace);
        Self {
            chars,
            alpha: count(char::is_alphabetic) / (chars as f64 - whitespace).max(1.0),
            whitespace: whitespace / chars.max(1) as f64,
            lost: count(|ch| ch == '\u{FFFD}') / chars.max(1) as f64,
        }
    }
}

fn page_needs_ocr(
    text: &str,
    shares: &TextShares,
    signals: Option<&PageSignals>,
    has_tables: bool,
) -> bool {
    let is_a_picture = signals.map_or(shares.chars == 0, |page| {
        shares.chars <= PICTURE_PAGE_MAX_CHARS && page.image_coverage >= PICTURE_PAGE_MIN_COVERAGE
    });
    let is_a_scrap = (1..LONE_WORD_CHARS).contains(&shares.chars)
        && shares.alpha < 0.15
        && !has_tables
        && !is_trivial_decorative_page_text(text);
    is_a_picture || is_a_scrap
}

fn text_is_garbled(page: &PageAudit, shares: &TextShares, is_in_columns: bool) -> bool {
    let has_odd_gaps = page.spacing.is_suspicious()
        || shares.chars > 40 && !(0.03..=0.40).contains(&shares.whitespace);
    let has_another_doubt = if page.suspicious_tables {
        shares.chars < GOOD_TABLE_PAGE_CHARS
    } else {
        page.suspicious_reading_order
            || page.suspicious_math
            || shares.chars < LONE_WORD_CHARS
            || has_odd_gaps && !is_in_columns
    };
    shares.lost >= GARBLED_MIN_LOST_SHARE || page.suspicious_encoding && has_another_doubt
}

fn page_is_math_dense(page: &StructuredPageRecord, text: &str, has_tables: bool) -> bool {
    let lines = || page.iter().flat_map(|block| block.lines.iter());
    let display = lines()
        .filter(|line| line.math_kind == Some(MathKind::Display))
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

pub(super) fn flag_empty_pdf(audit: &mut DocumentAudit, ocr_mode: OcrMode) {
    if audit.pages.is_empty() || audit.pages.iter().any(|page| page.text_chars > 0) {
        return;
    }
    let pages = audit.pages.iter();
    let failed = pages
        .filter(|page| page.warns_of(PAGE_EXTRACTION_FAILED))
        .count();
    let read = ocr_mode.reads_pages();
    audit.ocr_recommended = failed == 0 && !read && audit.pages.iter().any(|page| page.needs_ocr);
    let message = match failed {
        0 if audit.ocr_recommended => {
            "No text extracted. Try `--ocr auto` to read page images.".to_string()
        }
        0 if read => "No text recovered with OCR enabled. Check the source PDF.".to_string(),
        0 => "No text extracted. Check the source PDF.".to_string(),
        1 => "No text extracted. 1 page could not be read. Check the source PDF.".to_string(),
        _ => format!("No text extracted. {failed} pages could not be read. Check the source PDF."),
    };
    audit
        .warnings
        .retain(|warning| warning.code != OCR_RECOMMENDED);
    audit.warnings.push(audit_warning(
        NO_TEXT_EXTRACTED,
        AuditSeverity::Critical,
        message,
        None,
    ));
}

const LITTLE_TEXT_CHARS: usize = 800;
const FRONT_PAGES: usize = 3;
const GOOD_PAGE_CHARS: usize = 500;
const UNTRUSTED_TEXT_MIN_PAGES: usize = 8;

fn has_damaged_text(page: &PageAudit) -> bool {
    page.suspicious_encoding || page.spacing.is_suspicious()
}

fn text_layer_is_untrusted(pages: &[PageAudit]) -> bool {
    let damaged = pages.iter().filter(|page| has_damaged_text(page)).count();
    pages.len() >= UNTRUSTED_TEXT_MIN_PAGES && damaged * 4 >= pages.len()
}

fn text_is_missing(pages: &[PageAudit]) -> bool {
    let unread = pages.iter().filter(|page| page.needs_ocr).count();
    let has_little_text =
        pages.iter().map(|page| page.text_chars).sum::<usize>() < LITTLE_TEXT_CHARS;
    let is_good = |page: &PageAudit| {
        !page.needs_ocr && page.text_chars >= GOOD_PAGE_CHARS && !has_damaged_text(page)
    };
    let only_the_front_is_unread =
        pages.iter().skip(FRONT_PAGES).all(|page| !page.needs_ocr) && pages.iter().any(is_good);
    unread > 0 && (has_little_text || unread * 4 >= pages.len() && !only_the_front_is_unread)
}

pub(super) fn unreadable_pages(pages: &[PageAudit]) -> Vec<usize> {
    let is_untrusted = text_layer_is_untrusted(pages);
    let unreadable = pages.iter().filter(|page| {
        page.needs_ocr || page.garbled_text || is_untrusted && has_damaged_text(page)
    });
    unreadable.map(|page| page.page).collect()
}
