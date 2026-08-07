use oximd_core::{
    DocumentAudit, OcrDecision, REASON_FORCE_PAGE_UNRESOLVED, classify_pages_from_audits,
    compute_readiness_score,
};

pub(super) fn ensure_page_router_audit(audit: &mut DocumentAudit) {
    audit.page_router = Some(classify_pages_from_audits(&audit.pages));
}

pub(super) fn ocr_page_indexes_from_router(audit: &DocumentAudit) -> Vec<usize> {
    audit
        .page_router
        .as_ref()
        .map(|router| router.ocr_page_indexes_zero_based())
        .unwrap_or_default()
}

pub(super) fn page_router_force_unresolved(audit: &DocumentAudit, include_redo_like: bool) -> bool {
    audit.page_router.as_ref().is_some_and(|router| {
        router.pages.iter().any(|route| {
            route.decision == OcrDecision::ForcePage
                || (include_redo_like && route.decision == OcrDecision::RedoLike)
        })
    })
}

pub(super) fn append_force_page_unresolved_reasons(audit: &mut DocumentAudit) {
    let Some(router) = audit.page_router.as_mut() else {
        return;
    };
    let mut unresolved_pages = Vec::new();
    for route in &mut router.pages {
        if route.decision == OcrDecision::ForcePage {
            if !route
                .reasons
                .iter()
                .any(|reason| reason == REASON_FORCE_PAGE_UNRESOLVED)
            {
                route.reasons.push(REASON_FORCE_PAGE_UNRESOLVED.to_string());
            }
            unresolved_pages.push(route.page);
        }
    }
    if !unresolved_pages.is_empty() {
        for page in unresolved_pages {
            if !audit.pages_requiring_attention.contains(&page) {
                audit.pages_requiring_attention.push(page);
            }
        }
        audit.readiness_score = compute_readiness_score(audit);
    }
}
