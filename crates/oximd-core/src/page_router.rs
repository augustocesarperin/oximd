use serde::{Deserialize, Serialize};

const PAGE_ROUTER_SCHEMA_VERSION: &str = "oximd.page_router.v1";

const REASON_BLANK_PAGE: &str = "blank_page";
const REASON_HAS_IMAGES_NO_TEXT: &str = "has_images_no_text";
const REASON_LOW_DENSITY: &str = "low_density";
const REASON_REPLACEMENT_CHARS: &str = "replacement_chars";
const REASON_SUSPICIOUS_ENCODING: &str = "suspicious_encoding";
const REASON_NEEDS_OCR_HINT: &str = "needs_ocr_hint";
const REASON_TABLEY_SKIP: &str = "tabley_skip_ocr";
const REASON_NATIVE_CLEAN: &str = "native_clean";
const REASON_MIXED_CONTENT: &str = "mixed_content";
const REASON_LOW_CONFIDENCE: &str = "low_confidence";
pub const REASON_FORCE_PAGE_UNRESOLVED: &str = "force_page_unresolved";

const BLANK_TEXT_CHARS: usize = 0;
const SCANNED_MAX_TEXT_CHARS: usize = 80;
const SCANNED_IMAGE_COVERAGE: f64 = 0.3;
const GARBLE_REPLACEMENT_RATIO: f64 = 0.02;
const LOW_DENSITY: f64 = 0.12;
const MOSTLY_INVISIBLE_TEXT: f64 = 0.35;
const LOW_CONFIDENCE: f64 = 0.70;
const TABLEY_MIN_TEXT_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PageClass {
    NativeClean,
    Garbled,
    Scanned,
    Mixed,
    Tabley,
    Blank,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OcrDecision {
    Skip,
    RedoLike,
    ForcePage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PageRouteSignals {
    #[serde(default)]
    pub text_chars: usize,
    #[serde(default)]
    pub text_density: f64,
    #[serde(default)]
    pub replacement_char_ratio: f64,
    #[serde(default)]
    pub image_op_count: usize,
    #[serde(default)]
    pub needs_ocr_hint: bool,
    #[serde(default)]
    pub suspicious_encoding: bool,
    #[serde(default)]
    pub suspicious_tables: bool,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub invisible_text_ratio: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_coverage: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageRouteOut {
    pub page: usize,
    pub class: PageClass,
    pub decision: OcrDecision,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    pub signals: PageRouteSignals,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageRouterAuditOut {
    pub schema_version: String,
    pub pages: Vec<PageRouteOut>,
    #[serde(default)]
    pub force_page_count: usize,
    #[serde(default)]
    pub redo_like_count: usize,
    #[serde(default)]
    pub skip_count: usize,
}

impl PageRouterAuditOut {
    pub fn from_routes(pages: Vec<PageRouteOut>) -> Self {
        let force_page_count = pages
            .iter()
            .filter(|route| route.decision == OcrDecision::ForcePage)
            .count();
        let redo_like_count = pages
            .iter()
            .filter(|route| route.decision == OcrDecision::RedoLike)
            .count();
        let skip_count = pages
            .iter()
            .filter(|route| route.decision == OcrDecision::Skip)
            .count();
        Self {
            schema_version: PAGE_ROUTER_SCHEMA_VERSION.to_string(),
            pages,
            force_page_count,
            redo_like_count,
            skip_count,
        }
    }

    pub fn ocr_page_indexes_zero_based(&self) -> Vec<usize> {
        self.pages
            .iter()
            .filter(|route| {
                matches!(
                    route.decision,
                    OcrDecision::ForcePage | OcrDecision::RedoLike
                )
            })
            .filter_map(|route| route.page.checked_sub(1))
            .collect()
    }
}

fn classify_page(page: usize, signals: &PageRouteSignals) -> PageRouteOut {
    let (class, decision, reasons) = textless_route(signals)
        .or_else(|| tabley_route(signals))
        .or_else(|| garbled_route(signals))
        .or_else(|| mixed_route(signals))
        .unwrap_or_else(|| text_route(signals));
    route(page, class, decision, reasons, signals)
}

type Route = (PageClass, OcrDecision, Vec<String>);

fn reasons(reasons: &[&str]) -> Vec<String> {
    reasons.iter().map(|reason| reason.to_string()).collect()
}

fn textless_route(signals: &PageRouteSignals) -> Option<Route> {
    if signals.text_chars == BLANK_TEXT_CHARS && signals.image_op_count == 0 {
        if signals.needs_ocr_hint {
            return Some((
                PageClass::Scanned,
                OcrDecision::ForcePage,
                reasons(&[REASON_NEEDS_OCR_HINT, REASON_HAS_IMAGES_NO_TEXT]),
            ));
        }
        return Some((
            PageClass::Blank,
            OcrDecision::Skip,
            reasons(&[REASON_BLANK_PAGE]),
        ));
    }
    if signals.text_chars > SCANNED_MAX_TEXT_CHARS {
        return None;
    }
    if shows_page_sized_images(signals) {
        return Some((
            PageClass::Scanned,
            OcrDecision::ForcePage,
            reasons(&[REASON_HAS_IMAGES_NO_TEXT]),
        ));
    }
    if !signals.needs_ocr_hint {
        return None;
    }
    let mut found = reasons(&[REASON_NEEDS_OCR_HINT]);
    if signals.text_chars == BLANK_TEXT_CHARS {
        found.push(REASON_BLANK_PAGE.to_string());
    }
    Some((PageClass::Garbled, OcrDecision::RedoLike, found))
}

fn tabley_route(signals: &PageRouteSignals) -> Option<Route> {
    (signals.suspicious_tables
        && signals.text_chars >= TABLEY_MIN_TEXT_CHARS
        && signals.replacement_char_ratio < GARBLE_REPLACEMENT_RATIO
        && !signals.needs_ocr_hint)
        .then(|| {
            (
                PageClass::Tabley,
                OcrDecision::Skip,
                reasons(&[REASON_TABLEY_SKIP]),
            )
        })
}

fn garbled_route(signals: &PageRouteSignals) -> Option<Route> {
    let mut found: Vec<String> = Vec::new();
    if signals.replacement_char_ratio >= GARBLE_REPLACEMENT_RATIO {
        found.push(REASON_REPLACEMENT_CHARS.to_string());
    }
    if signals.suspicious_encoding {
        found.push(REASON_SUSPICIOUS_ENCODING.to_string());
    }
    if signals.confidence > 0.0 && signals.confidence < LOW_CONFIDENCE {
        found.push(REASON_LOW_CONFIDENCE.to_string());
    }
    let garbled = signals.replacement_char_ratio >= GARBLE_REPLACEMENT_RATIO
        || (signals.suspicious_encoding && signals.confidence < LOW_CONFIDENCE);
    (!found.is_empty() && garbled).then_some((PageClass::Garbled, OcrDecision::RedoLike, found))
}

fn mixed_route(signals: &PageRouteSignals) -> Option<Route> {
    let sparse = signals.text_density < LOW_DENSITY;
    let hidden = signals.invisible_text_ratio >= MOSTLY_INVISIBLE_TEXT;
    if signals.image_op_count == 0
        || signals.text_chars <= SCANNED_MAX_TEXT_CHARS
        || !(signals.needs_ocr_hint || sparse || hidden)
    {
        return None;
    }
    let mut found = reasons(&[REASON_MIXED_CONTENT]);
    if sparse {
        found.push(REASON_LOW_DENSITY.to_string());
    }
    if signals.needs_ocr_hint {
        found.push(REASON_NEEDS_OCR_HINT.to_string());
    }
    let decision = if sparse || hidden {
        OcrDecision::ForcePage
    } else {
        OcrDecision::RedoLike
    };
    Some((PageClass::Mixed, decision, found))
}

fn text_route(signals: &PageRouteSignals) -> Route {
    if signals.needs_ocr_hint {
        (
            PageClass::Garbled,
            OcrDecision::RedoLike,
            reasons(&[REASON_NEEDS_OCR_HINT]),
        )
    } else {
        (
            PageClass::NativeClean,
            OcrDecision::Skip,
            reasons(&[REASON_NATIVE_CLEAN]),
        )
    }
}

pub fn classify_pages_from_audits(pages: &[crate::PageAudit]) -> PageRouterAuditOut {
    let routes = pages
        .iter()
        .map(|page| {
            let signals = signals_from_page_audit(page);
            if page.text_chars == 0
                && page
                    .warnings
                    .iter()
                    .any(|w| w.code == crate::PAGE_EXTRACTION_FAILED)
            {
                return route(
                    page.page,
                    PageClass::Garbled,
                    OcrDecision::Skip,
                    vec![crate::PAGE_EXTRACTION_FAILED],
                    &signals,
                );
            }
            classify_page(page.page, &signals)
        })
        .collect();
    PageRouterAuditOut::from_routes(routes)
}

fn shows_page_sized_images(signals: &PageRouteSignals) -> bool {
    match signals.image_coverage {
        Some(coverage) => coverage >= SCANNED_IMAGE_COVERAGE,
        None => signals.image_op_count > 0,
    }
}

fn signals_from_page_audit(page: &crate::PageAudit) -> PageRouteSignals {
    PageRouteSignals {
        text_chars: page.text_chars,
        text_density: page.text_density,
        replacement_char_ratio: page.classifier.replacement_char_ratio,
        image_op_count: page.classifier.image_op_count,
        needs_ocr_hint: page.needs_ocr,
        suspicious_encoding: page.suspicious_encoding,
        suspicious_tables: page.suspicious_tables,
        confidence: page.confidence,
        invisible_text_ratio: page.classifier.invisible_text_ratio,
        image_coverage: page.classifier.image_coverage,
    }
}

fn route(
    page: usize,
    class: PageClass,
    decision: OcrDecision,
    reasons: Vec<impl Into<String>>,
    signals: &PageRouteSignals,
) -> PageRouteOut {
    PageRouteOut {
        page,
        class,
        decision,
        reasons: reasons.into_iter().map(Into::into).collect(),
        signals: signals.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_clean_skips_ocr() {
        let signals = PageRouteSignals {
            text_chars: 2_400,
            text_density: 0.82,
            replacement_char_ratio: 0.0,
            image_op_count: 0,
            needs_ocr_hint: false,
            suspicious_encoding: false,
            suspicious_tables: false,
            confidence: 0.94,
            invisible_text_ratio: 0.0,
            image_coverage: None,
        };
        let route = classify_page(1, &signals);
        assert_eq!(route.class, PageClass::NativeClean);
        assert_eq!(route.decision, OcrDecision::Skip);
        assert!(route.reasons.iter().any(|r| r == REASON_NATIVE_CLEAN));
    }

    #[test]
    fn scanned_forces_page() {
        let signals = PageRouteSignals {
            text_chars: 12,
            text_density: 0.05,
            replacement_char_ratio: 0.0,
            image_op_count: 3,
            needs_ocr_hint: true,
            suspicious_encoding: false,
            suspicious_tables: false,
            confidence: 0.40,
            invisible_text_ratio: 0.0,
            image_coverage: None,
        };
        let route = classify_page(4, &signals);
        assert_eq!(route.class, PageClass::Scanned);
        assert_eq!(route.decision, OcrDecision::ForcePage);
        assert!(route.reasons.iter().any(|r| r == REASON_HAS_IMAGES_NO_TEXT));
    }

    #[test]
    fn blank_without_images_skips() {
        let signals = PageRouteSignals::default();
        let route = classify_page(2, &signals);
        assert_eq!(route.class, PageClass::Blank);
        assert_eq!(route.decision, OcrDecision::Skip);
    }

    #[test]
    fn empty_needs_ocr_forces_scanned() {
        let signals = PageRouteSignals {
            needs_ocr_hint: true,
            ..PageRouteSignals::default()
        };
        let route = classify_page(2, &signals);
        assert_eq!(route.class, PageClass::Scanned);
        assert_eq!(route.decision, OcrDecision::ForcePage);
    }

    #[test]
    fn garbled_replacement_chars_redo_like() {
        let signals = PageRouteSignals {
            text_chars: 900,
            text_density: 0.55,
            replacement_char_ratio: 0.08,
            image_op_count: 0,
            needs_ocr_hint: false,
            suspicious_encoding: true,
            suspicious_tables: false,
            confidence: 0.55,
            invisible_text_ratio: 0.0,
            image_coverage: None,
        };
        let route = classify_page(3, &signals);
        assert_eq!(route.class, PageClass::Garbled);
        assert_eq!(route.decision, OcrDecision::RedoLike);
        assert!(route.reasons.iter().any(|r| r == REASON_REPLACEMENT_CHARS));
    }

    #[test]
    fn tabley_skips_ocr() {
        let signals = PageRouteSignals {
            text_chars: 1_200,
            text_density: 0.70,
            replacement_char_ratio: 0.0,
            image_op_count: 0,
            needs_ocr_hint: false,
            suspicious_encoding: false,
            suspicious_tables: true,
            confidence: 0.88,
            invisible_text_ratio: 0.0,
            image_coverage: None,
        };
        let route = classify_page(7, &signals);
        assert_eq!(route.class, PageClass::Tabley);
        assert_eq!(route.decision, OcrDecision::Skip);
    }

    #[test]
    fn router_audit_counts_and_indexes() {
        let routes = vec![
            classify_page(
                1,
                &PageRouteSignals {
                    text_chars: 2_000,
                    text_density: 0.8,
                    confidence: 0.9,
                    ..PageRouteSignals::default()
                },
            ),
            classify_page(
                2,
                &PageRouteSignals {
                    text_chars: 10,
                    image_op_count: 2,
                    needs_ocr_hint: true,
                    confidence: 0.3,
                    ..PageRouteSignals::default()
                },
            ),
        ];
        let audit = PageRouterAuditOut::from_routes(routes);
        assert_eq!(audit.schema_version, PAGE_ROUTER_SCHEMA_VERSION);
        assert_eq!(audit.skip_count, 1);
        assert_eq!(audit.force_page_count, 1);
        assert_eq!(audit.ocr_page_indexes_zero_based(), vec![1usize]);
    }

    #[test]
    fn a_small_logo_beside_little_text_is_not_a_scan() {
        let signals = PageRouteSignals {
            text_chars: 30,
            image_op_count: 1,
            image_coverage: Some(0.02),
            confidence: 0.9,
            ..PageRouteSignals::default()
        };
        assert_ne!(classify_page(1, &signals).decision, OcrDecision::ForcePage);
    }

    #[test]
    fn a_page_sized_image_with_little_text_is_a_scan() {
        let signals = PageRouteSignals {
            text_chars: 12,
            image_op_count: 1,
            image_coverage: Some(0.95),
            confidence: 0.5,
            ..PageRouteSignals::default()
        };
        assert_eq!(classify_page(1, &signals).decision, OcrDecision::ForcePage);
    }
}
