use lopdf::{Document as LoDocument, Object as LoObject};
use oximd_core::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastPdfKind {
    TextBased,
    Scanned,
    ImageBased,
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastPdfScanStrategy {
    EarlyExit,
    Full,
    Sample(usize),
    Pages(Vec<usize>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FastPdfDetectionConfig {
    pub strategy: FastPdfScanStrategy,
    pub min_text_ops_per_page: u32,
    pub text_page_ratio_threshold: f64,
}

impl Default for FastPdfDetectionConfig {
    fn default() -> Self {
        Self {
            strategy: FastPdfScanStrategy::Sample(8),
            min_text_ops_per_page: 3,
            text_page_ratio_threshold: 0.60,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastPdfPageSignal {
    pub page: usize,
    pub text_ops: u32,
    pub image_ops: u32,
    pub image_count: usize,
    pub has_text: bool,
    pub has_images: bool,
    pub likely_needs_ocr: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FastPdfDetection {
    pub kind: FastPdfKind,
    pub page_count: usize,
    pub pages_sampled: usize,
    pub pages_with_text: usize,
    pub pages_with_images: usize,
    pub total_text_ops: u32,
    pub total_image_ops: u32,
    pub confidence: f64,
    pub ocr_recommended: bool,
    pub pages_needing_ocr: Vec<usize>,
    pub sampled_pages: Vec<FastPdfPageSignal>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ContentOperatorStats {
    text_ops: u32,
    image_ops: u32,
    path_ops: u32,
    font_ops: u32,
}

pub fn detect_pdf_kind(
    input_pdf: &str,
    pdf_password: Option<&str>,
    config: &FastPdfDetectionConfig,
) -> Result<FastPdfDetection, Error> {
    let doc = super::load_lopdf_document(input_pdf, pdf_password)?;
    detect_pdf_kind_from_document(&doc, config)
}

pub fn detect_pdf_kind_from_document(
    doc: &LoDocument,
    config: &FastPdfDetectionConfig,
) -> Result<FastPdfDetection, Error> {
    let pages = doc.get_pages();
    let page_count = pages.len();
    if page_count == 0 {
        return Ok(FastPdfDetection {
            kind: FastPdfKind::TextBased,
            page_count: 0,
            pages_sampled: 0,
            pages_with_text: 0,
            pages_with_images: 0,
            total_text_ops: 0,
            total_image_ops: 0,
            confidence: 0.25,
            ocr_recommended: false,
            pages_needing_ocr: Vec::new(),
            sampled_pages: Vec::new(),
        });
    }

    let ordered_pages: Vec<(u32, lopdf::ObjectId)> = pages.into_iter().collect();
    let (sample_indexes, allow_early_exit) = selected_sample_indexes(page_count, &config.strategy);
    let mut signals = Vec::with_capacity(sample_indexes.len());

    for sample_index in sample_indexes {
        let Some((page_number, page_id)) = ordered_pages.get(sample_index).copied() else {
            continue;
        };
        let stats = analyze_page_content_operators(doc, page_id);
        let image_count =
            super::count_lopdf_page_images(doc, page_id).max(stats.image_ops as usize);
        let has_images = image_count > 0;
        let has_text = stats.text_ops >= config.min_text_ops_per_page;
        let likely_needs_ocr = has_images && !has_text;

        signals.push(FastPdfPageSignal {
            page: page_number as usize,
            text_ops: stats.text_ops,
            image_ops: stats.image_ops,
            image_count,
            has_text,
            has_images,
            likely_needs_ocr,
        });

        if allow_early_exit && likely_needs_ocr {
            break;
        }
    }

    Ok(classify_page_signals(page_count, config, signals))
}

fn selected_sample_indexes(
    page_count: usize,
    strategy: &FastPdfScanStrategy,
) -> (Vec<usize>, bool) {
    match strategy {
        FastPdfScanStrategy::EarlyExit => ((0..page_count).collect(), true),
        FastPdfScanStrategy::Full => ((0..page_count).collect(), false),
        FastPdfScanStrategy::Sample(max_pages) => (
            distributed_sample_indexes(page_count, (*max_pages).max(1)),
            false,
        ),
        FastPdfScanStrategy::Pages(pages) => {
            let mut indexes: Vec<usize> = pages
                .iter()
                .filter_map(|page| page.checked_sub(1))
                .filter(|index| *index < page_count)
                .collect();
            indexes.sort_unstable();
            indexes.dedup();
            (indexes, false)
        }
    }
}

fn classify_page_signals(
    page_count: usize,
    config: &FastPdfDetectionConfig,
    signals: Vec<FastPdfPageSignal>,
) -> FastPdfDetection {
    let pages_sampled = signals.len();
    let pages_with_text = signals.iter().filter(|page| page.has_text).count();
    let pages_with_images = signals.iter().filter(|page| page.has_images).count();
    let total_text_ops = signals.iter().map(|page| page.text_ops).sum();
    let total_image_ops = signals.iter().map(|page| page.image_ops).sum();
    let text_ratio = if pages_sampled == 0 {
        0.0
    } else {
        pages_with_text as f64 / pages_sampled as f64
    };
    let image_ratio = if pages_sampled == 0 {
        0.0
    } else {
        pages_with_images as f64 / pages_sampled as f64
    };
    let sampled_ocr_pages: Vec<usize> = signals
        .iter()
        .filter(|page| page.likely_needs_ocr)
        .map(|page| page.page)
        .collect();

    let kind = if pages_sampled == 0 {
        FastPdfKind::TextBased
    } else if pages_with_text == 0 && pages_with_images > 0 {
        if image_ratio >= 0.85 {
            FastPdfKind::Scanned
        } else {
            FastPdfKind::ImageBased
        }
    } else if !sampled_ocr_pages.is_empty()
        || (pages_with_text > 0
            && pages_with_images > 0
            && text_ratio < config.text_page_ratio_threshold)
    {
        FastPdfKind::Mixed
    } else if text_ratio >= config.text_page_ratio_threshold {
        FastPdfKind::TextBased
    } else if pages_with_images > 0 {
        FastPdfKind::Mixed
    } else {
        FastPdfKind::TextBased
    };

    let pages_needing_ocr = match kind {
        FastPdfKind::TextBased => Vec::new(),
        FastPdfKind::Scanned | FastPdfKind::ImageBased => (1..=page_count).collect(),
        FastPdfKind::Mixed => sampled_ocr_pages,
    };
    let confidence = detection_confidence(kind, text_ratio, image_ratio, pages_sampled, page_count);
    let ocr_recommended = !matches!(kind, FastPdfKind::TextBased) || !pages_needing_ocr.is_empty();

    FastPdfDetection {
        kind,
        page_count,
        pages_sampled,
        pages_with_text,
        pages_with_images,
        total_text_ops,
        total_image_ops,
        confidence,
        ocr_recommended,
        pages_needing_ocr,
        sampled_pages: signals,
    }
}

fn detection_confidence(
    kind: FastPdfKind,
    text_ratio: f64,
    image_ratio: f64,
    pages_sampled: usize,
    page_count: usize,
) -> f64 {
    let sample_coverage = if page_count == 0 {
        1.0
    } else {
        (pages_sampled as f64 / page_count as f64).clamp(0.0, 1.0)
    };
    let base = match kind {
        FastPdfKind::TextBased => text_ratio.max(0.55),
        FastPdfKind::Scanned | FastPdfKind::ImageBased => image_ratio.max(0.70),
        FastPdfKind::Mixed => 0.72,
    };
    (base * 0.80 + sample_coverage * 0.20).clamp(0.05, 0.99)
}

fn analyze_page_content_operators(
    doc: &LoDocument,
    page_id: lopdf::ObjectId,
) -> ContentOperatorStats {
    let mut merged = ContentOperatorStats::default();
    for content_id in doc.get_page_contents(page_id) {
        let Ok(LoObject::Stream(stream)) = doc.get_object(content_id) else {
            continue;
        };
        let content = oximd_pdf::decoded_stream_bytes(stream);
        let stats = scan_content_stream_operators(content.as_slice());
        merged.text_ops += stats.text_ops;
        merged.image_ops += stats.image_ops;
        merged.path_ops += stats.path_ops;
        merged.font_ops += stats.font_ops;
    }
    merged
}

fn scan_content_stream_operators(content: &[u8]) -> ContentOperatorStats {
    let mut stats = ContentOperatorStats::default();
    let mut token = Vec::with_capacity(8);
    let mut index = 0usize;
    let mut in_literal = false;
    let mut literal_depth = 0usize;
    let mut escaped = false;
    let mut in_hex = false;
    let mut in_comment = false;

    while index < content.len() {
        let byte = content[index];
        if in_comment {
            if matches!(byte, b'\n' | b'\r') {
                in_comment = false;
            }
            index += 1;
            continue;
        }
        if in_literal {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'(' {
                literal_depth += 1;
            } else if byte == b')' {
                literal_depth = literal_depth.saturating_sub(1);
                if literal_depth == 0 {
                    in_literal = false;
                }
            }
            index += 1;
            continue;
        }
        if in_hex {
            if byte == b'>' {
                in_hex = false;
            }
            index += 1;
            continue;
        }

        if byte == b'%' {
            flush_operator_token(token.as_slice(), &mut stats);
            token.clear();
            in_comment = true;
            index += 1;
            continue;
        }
        if byte == b'(' {
            flush_operator_token(token.as_slice(), &mut stats);
            token.clear();
            in_literal = true;
            literal_depth = 1;
            index += 1;
            continue;
        }
        if byte == b'<' && content.get(index + 1).copied() != Some(b'<') {
            flush_operator_token(token.as_slice(), &mut stats);
            token.clear();
            in_hex = true;
            index += 1;
            continue;
        }

        if is_pdf_token_boundary(byte) {
            flush_operator_token(token.as_slice(), &mut stats);
            token.clear();
        } else {
            token.push(byte);
        }
        index += 1;
    }
    flush_operator_token(token.as_slice(), &mut stats);
    stats
}

fn is_pdf_token_boundary(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(
            byte,
            b'[' | b']' | b'{' | b'}' | b'/' | b'<' | b'>' | b'(' | b')'
        )
}

fn flush_operator_token(token: &[u8], stats: &mut ContentOperatorStats) {
    match token {
        b"Tj" | b"TJ" | b"'" | b"\"" => stats.text_ops += 1,
        b"Do" | b"BI" => stats.image_ops += 1,
        b"Tf" => stats.font_ops += 1,
        b"m" | b"l" | b"c" | b"v" | b"y" | b"h" | b"re" | b"S" | b"s" | b"f" | b"F" | b"f*"
        | b"B" | b"B*" | b"b" | b"b*" | b"n" | b"W" | b"W*" => stats.path_ops += 1,
        _ => {}
    }
}

fn distributed_sample_indexes(total_pages: usize, sample_pages: usize) -> Vec<usize> {
    let total_pages = total_pages.max(1);
    let sample_pages = sample_pages.min(total_pages).max(1);
    if sample_pages == total_pages {
        return (0..total_pages).collect();
    }
    if sample_pages == 1 {
        return vec![0];
    }

    let last = total_pages - 1;
    let denominator = sample_pages - 1;
    let mut indexes = Vec::with_capacity(sample_pages);
    for step in 0..sample_pages {
        let index = (step * last + denominator / 2) / denominator;
        if indexes.last().copied() != Some(index) {
            indexes.push(index);
        }
    }
    indexes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_path(name: &str) -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn content_operator_scan_ignores_strings_and_counts_real_ops() {
        let content = br#"BT (Tj Do ignored) Tj [(A) -120 (B)] TJ /Im0 Do ET"#;
        let stats = scan_content_stream_operators(content);
        assert_eq!(stats.text_ops, 2);
        assert_eq!(stats.image_ops, 1);
    }

    #[test]
    fn fast_detector_classifies_text_fixture_without_ocr() {
        let detection = detect_pdf_kind(
            fixture_path("dummy.pdf").as_str(),
            None,
            &FastPdfDetectionConfig {
                strategy: FastPdfScanStrategy::Full,
                ..FastPdfDetectionConfig::default()
            },
        )
        .expect("detect fixture");

        assert_eq!(detection.kind, FastPdfKind::TextBased);
        assert!(!detection.ocr_recommended);
        assert!(detection.pages_with_text >= 1);
    }

    #[test]
    fn fast_detector_reports_image_signal_for_fixture() {
        let detection = detect_pdf_kind(
            fixture_path("multiple-images.pdf").as_str(),
            None,
            &FastPdfDetectionConfig {
                strategy: FastPdfScanStrategy::Full,
                ..FastPdfDetectionConfig::default()
            },
        )
        .expect("detect image fixture");

        assert!(detection.page_count > 0);
        assert!(detection.pages_with_images > 0);
        assert!(detection.confidence > 0.0);
    }
}
