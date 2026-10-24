use super::structured_output::{MaterializedRoles, classify_pages};
use super::*;
use oximd_core::{
    is_back_matter_title, is_contents_title, is_front_matter_title, opening_division,
};

fn routing_probe_text(text: &str) -> String {
    squeeze_spaces(text)
}

fn routing_is_book_heading_text(text: &str) -> bool {
    is_front_matter_title(text)
        || is_contents_title(text)
        || is_back_matter_title(text)
        || opening_division(text).is_some()
}

fn routing_is_cover_signal_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    routing_is_book_heading_text(text)
        || STRUCT_COPYRIGHT_RE.is_match(text)
        || STRUCT_ISBN_RE.is_match(text)
        || STRUCT_PRICE_RE.is_match(text)
        || lower.contains("about this e-book")
        || lower.contains("about the author")
        || lower.contains("all rights reserved")
        || lower.contains("library of congress")
        || lower.contains("cover design")
        || lower.contains("copyeditor")
        || lower.contains("proofreader")
        || lower.contains("production editor")
        || lower.contains("corporate sales department")
}

fn routing_is_back_matter_signal_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "about the author" | "updates" | "colophon" | "email" | "web" | "index"
    ) || lower.starts_with("phone ")
        || lower.starts_with("mail:")
        || lower.contains("sales@")
        || lower.contains("follow ")
        || lower.contains("newsletter")
        || lower.contains("community")
        || lower.contains("bibliography")
        || lower.contains("references")
}

pub(super) fn page_looks_multi_column_for_routing(page: &[StructuredBlockRecord]) -> bool {
    let positioned_blocks: Vec<(usize, f64, f64, f64, f64)> = page
        .iter()
        .filter_map(|block| {
            let bbox = block.bbox?;
            (!routing_probe_text(block.text.as_str()).is_empty()).then_some((
                block.index,
                bbox.0,
                bbox.1,
                bbox.2,
                bbox.3,
            ))
        })
        .collect();
    build_two_column_plan(positioned_blocks.as_slice())
        .is_some_and(|plan| plan.has_columns && plan.ordered_indices.len() >= 4)
}

pub(super) fn block_looks_like_code_for_routing(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none()
        && block_code_stats(block)
            .is_some_and(|stats| stats.looks_like_code() && !stats.is_obviously_prose())
}

pub(super) fn classify_document_routing_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
) -> DocumentRoutingProfileOut {
    if pages.is_empty() {
        return DocumentRoutingProfileOut {
            document_kind: "document".to_string(),
            front_matter_likely: false,
            back_matter_likely: false,
            multi_column: false,
            table_heavy: false,
            code_heavy: false,
            aggressive_cleanup: false,
        };
    }

    let (all_page_semantics, page_contexts) = classify_pages(
        pages,
        page_body_sizes,
        max_heading_levels,
        heading_size_ratio,
        caps_to_headings,
        MaterializedRoles::Skip,
    );

    let early_page_limit = pages.len().min(12);
    let late_page_start = pages.len().saturating_sub(8).max(early_page_limit);
    let front_context_pages = page_contexts
        .iter()
        .take(early_page_limit)
        .filter(|context| context.probable_toc || context.probable_front_matter)
        .count();
    let signals = MatterSignals::count(
        pages,
        &all_page_semantics,
        early_page_limit,
        late_page_start,
    );
    let layout = LayoutPages::count(pages);

    let page_count = pages.len();
    let front_matter_likely =
        front_context_pages > 0 || signals.early_cover >= 3 || signals.early_book_headings >= 2;
    let back_matter_likely = signals.late >= 3 || signals.late_back_headings >= 1;
    let multi_column = layout.multi_column >= 2
        || (page_count >= 6 && layout.multi_column * 3 >= page_count.max(1));
    let table_heavy =
        layout.tables >= 2 && (layout.tables * 4 >= page_count.max(1) || layout.tables >= 6);
    let code_heavy = layout.code >= 2 && (layout.code * 3 >= page_count.max(1) || layout.code >= 6);

    let document_kind = if front_matter_likely
        && (signals.early_book_headings >= 1 || page_count >= 24 || back_matter_likely)
    {
        "book"
    } else if code_heavy && !front_matter_likely {
        "manual"
    } else if page_count <= 12 && !front_matter_likely && !back_matter_likely {
        "article"
    } else {
        "document"
    };

    DocumentRoutingProfileOut {
        document_kind: document_kind.to_string(),
        front_matter_likely,
        back_matter_likely,
        multi_column,
        table_heavy,
        code_heavy,
        aggressive_cleanup: document_kind == "book"
            || signals.early_cover >= 4
            || signals.late >= 4,
    }
}

struct MatterSignals {
    early_cover: usize,
    early_book_headings: usize,
    late: usize,
    late_back_headings: usize,
}

impl MatterSignals {
    fn count(
        pages: &[StructuredPageRecord],
        semantics: &[Vec<BlockSemantics>],
        early_page_limit: usize,
        late_page_start: usize,
    ) -> Self {
        let mut signals = MatterSignals {
            early_cover: 0,
            early_book_headings: 0,
            late: 0,
            late_back_headings: 0,
        };
        for (page_index, page) in pages.iter().enumerate() {
            let page_semantics = semantics.get(page_index);
            let is_early = page_index < early_page_limit;
            let is_late = page_index >= late_page_start;
            for (block_index, block) in page.iter().enumerate() {
                let text = routing_probe_text(block.text.as_str());
                if text.is_empty() {
                    continue;
                }
                let is_heading = page_semantics
                    .and_then(|page_semantics| page_semantics.get(block_index))
                    .is_some_and(|semantics| semantics.kind == BlockKind::Heading);
                if is_early && routing_is_cover_signal_text(text.as_str()) {
                    signals.early_cover += 1;
                }
                if is_early && is_heading && routing_is_book_heading_text(text.as_str()) {
                    signals.early_book_headings += 1;
                }
                if is_late && routing_is_back_matter_signal_text(text.as_str()) {
                    signals.late += 1;
                }
                if is_late && is_heading && is_back_matter_title(text.as_str()) {
                    signals.late_back_headings += 1;
                }
            }
        }
        signals
    }
}

struct LayoutPages {
    multi_column: usize,
    tables: usize,
    code: usize,
}

impl LayoutPages {
    fn count(pages: &[StructuredPageRecord]) -> Self {
        let pages_where = |test: fn(&StructuredPageRecord) -> bool| {
            pages.iter().filter(|page| test(page)).count()
        };
        LayoutPages {
            multi_column: pages_where(|page| page_looks_multi_column_for_routing(page)),
            tables: pages_where(|page| page.iter().any(|block| block.table_grid.is_some())),
            code: pages_where(|page| {
                page.iter()
                    .filter(|block| block_looks_like_code_for_routing(block))
                    .count()
                    >= 2
            }),
        }
    }
}

pub(crate) fn page_routing_from_document_audit(
    audit: &DocumentAudit,
) -> Vec<PageRoutingProfileOut> {
    audit
        .pages
        .iter()
        .map(|page| PageRoutingProfileOut {
            page: page.page,
            kind: page_routing_kind_from_page_audit(page),
            garbled_text: page.suspicious_encoding,
            multi_column: page.suspicious_columns,
            table_heavy: page.suspicious_tables,
            code_heavy: false,
            likely_needs_ocr: page.needs_ocr || page.suspicious_encoding,
        })
        .collect()
}

fn page_routing_kind_from_page_audit(page: &PageAudit) -> PageRoutingKindOut {
    if page.needs_ocr && page.text_chars <= 80 {
        PageRoutingKindOut::ScannedPage
    } else if page.needs_ocr || page.suspicious_encoding {
        PageRoutingKindOut::HybridPage
    } else {
        PageRoutingKindOut::NativeText
    }
}

pub(super) fn classify_page_routing_records(
    pages: &[StructuredPageRecord],
    audit: Option<&DocumentAudit>,
) -> Vec<PageRoutingProfileOut> {
    let mut routing = audit
        .map(page_routing_from_document_audit)
        .unwrap_or_else(|| {
            (0..pages.len())
                .map(|page_index| PageRoutingProfileOut {
                    page: page_index + 1,
                    kind: PageRoutingKindOut::NativeText,
                    garbled_text: false,
                    multi_column: false,
                    table_heavy: false,
                    code_heavy: false,
                    likely_needs_ocr: false,
                })
                .collect()
        });

    if routing.len() < pages.len() {
        routing.extend(
            (routing.len()..pages.len()).map(|page_index| PageRoutingProfileOut {
                page: page_index + 1,
                kind: PageRoutingKindOut::NativeText,
                garbled_text: false,
                multi_column: false,
                table_heavy: false,
                code_heavy: false,
                likely_needs_ocr: false,
            }),
        );
    }

    for (page_index, page) in pages.iter().enumerate() {
        let Some(profile) = routing.get_mut(page_index) else {
            continue;
        };
        let code_blocks = page
            .iter()
            .filter(|block| block_looks_like_code_for_routing(block))
            .count();
        profile.code_heavy = profile.code_heavy || code_blocks >= 2;
        profile.table_heavy =
            profile.table_heavy || page.iter().any(|block| block.table_grid.is_some());
        profile.multi_column = profile.multi_column || page_looks_multi_column_for_routing(page);
        if profile.garbled_text && matches!(profile.kind, PageRoutingKindOut::NativeText) {
            profile.kind = PageRoutingKindOut::HybridPage;
            profile.likely_needs_ocr = true;
        }
    }

    routing
}
