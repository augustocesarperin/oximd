use super::reading_order::{LayoutBlock, build_two_column_plan};
use super::*;

fn has_two_columns(page: &[StructuredBlockRecord]) -> bool {
    let printed: Vec<LayoutBlock> = page
        .iter()
        .filter(|block| !block.text.trim().is_empty())
        .filter_map(|block| Some(LayoutBlock::new(block.index, block.bbox?)))
        .collect();
    build_two_column_plan(&printed).is_some()
}

pub(super) fn block_looks_like_code_for_routing(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_none()
        && block_code_stats(block)
            .is_some_and(|stats| stats.looks_like_code() && !stats.is_obviously_prose())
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

const MIN_CODE_BLOCKS: usize = 2;

pub(super) fn classify_page_routing_records(
    pages: &[StructuredPageRecord],
    audit: &DocumentAudit,
) -> Vec<PageRoutingProfileOut> {
    let mut routing = page_routing_from_document_audit(audit);
    for (profile, page) in routing.iter_mut().zip(pages) {
        let code_blocks = page
            .iter()
            .filter(|block| block_looks_like_code_for_routing(block))
            .count();
        profile.code_heavy = code_blocks >= MIN_CODE_BLOCKS;
        profile.table_heavy |= page.iter().any(|block| block.table_grid.is_some());
        profile.multi_column |= has_two_columns(page);
    }
    routing
}
