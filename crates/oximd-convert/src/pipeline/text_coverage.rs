use std::collections::HashMap;
use std::sync::LazyLock;

use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, CodeFences, DocumentAudit, LeftOutLine, LeftOutReason,
    StructuredPageRecord, TextCoverageAudit,
};
use regex::Regex;

use super::page_furniture::looks_page_edge_marker_block;
use super::structured_output::{DocumentPlan, PlannedBlock};
use super::text_normalization::squeeze_spaces;

const MIN_RECALL: f64 = 0.97;
const MIN_PRECISION: f64 = 0.9;
const MIN_PAGE_RECALL: f64 = 0.85;
const MIN_PAGE_WORDS: usize = 30;
const VERIFIED: f64 = 0.99;
const REVIEW_FLOOR: f64 = 0.72;

static LINK_TARGET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\]\([^)\s]*\)").expect("valid link target regex"));

fn source_words(text: &str) -> Vec<String> {
    let mut joined = String::with_capacity(text.len());
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let line = line.trim_end();
        let next_starts_lowercase = lines
            .peek()
            .and_then(|next| next.trim_start().chars().next())
            .is_some_and(char::is_lowercase);
        match line.strip_suffix(['-', '\u{2010}', '\u{AD}']) {
            Some(head) if next_starts_lowercase && head.ends_with(char::is_alphabetic) => {
                joined.push_str(head);
            }
            _ => {
                joined.push_str(line);
                joined.push('\n');
            }
        }
    }
    words(&joined).collect()
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

fn markdown_words(markdown: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    let mut fences = CodeFences::default();
    for line in markdown.lines() {
        if fences.classify(line).is_delimiter() {
            continue;
        }
        let without_targets = LINK_TARGET_RE.replace_all(line, "]");
        for word in words(without_targets.as_ref()) {
            *counts.entry(word).or_insert(0) += 1;
        }
    }
    counts
}

pub(super) fn lines_left_out(
    pages: &[StructuredPageRecord],
    plan: &DocumentPlan,
    taken_from_edges: Vec<LeftOutLine>,
) -> Vec<LeftOutLine> {
    let mut lines = taken_from_edges;
    for (index, (page, planned)) in pages.iter().zip(plan).enumerate() {
        let furniture = page
            .iter()
            .zip(planned)
            .filter(|(_, item)| item.kind == BlockKind::Furniture);
        lines.extend(furniture.filter_map(|(block, _)| {
            let text = squeeze_spaces(&block.text);
            let reason = match block.left_out {
                Some(reason) => reason,
                None if is_part_of_a_title(&text, planned) => return None,
                None if looks_page_edge_marker_block(&text) => LeftOutReason::PageNumber,
                None => LeftOutReason::RepeatedLine,
            };
            Some(LeftOutLine {
                page: index + 1,
                text,
                reason,
            })
        }));
    }
    lines.sort_by_key(|line| line.page);
    lines
}

fn is_part_of_a_title(text: &str, planned: &[PlannedBlock]) -> bool {
    planned
        .iter()
        .filter_map(|item| item.heading_text.as_deref())
        .any(|title| title.contains(text))
}

fn take_one(counts: &mut HashMap<String, usize>, word: &str) -> bool {
    match counts.get_mut(word) {
        Some(count) if *count > 0 => {
            *count -= 1;
            true
        }
        _ => false,
    }
}

pub(super) fn measure_text_coverage(
    source_pages: &[Vec<String>],
    omitted_indexes: &[usize],
    left_out: Vec<LeftOutLine>,
    markdown: &str,
) -> Option<TextCoverageAudit> {
    let mut left_out_words: HashMap<usize, HashMap<String, usize>> = HashMap::new();
    for line in &left_out {
        let on_page = left_out_words.entry(line.page).or_default();
        for word in words(&line.text) {
            *on_page.entry(word).or_insert(0) += 1;
        }
    }
    let mut remaining = markdown_words(markdown);
    let output_total: usize = remaining.values().sum();
    let mut source_total = 0usize;
    let mut matched = 0usize;
    let mut pages_with_loss = Vec::new();
    for (index, page) in source_pages.iter().enumerate() {
        if omitted_indexes.binary_search(&index).is_ok() {
            continue;
        }
        let mut left_out_here = left_out_words.remove(&(index + 1)).unwrap_or_default();
        let mut page_words = 0usize;
        let mut page_matched = 0usize;
        for word in page.iter().flat_map(|text| source_words(text)) {
            if take_one(&mut left_out_here, &word) {
                continue;
            }
            page_words += 1;
            page_matched += usize::from(take_one(&mut remaining, &word));
        }
        source_total += page_words;
        matched += page_matched;
        if page_words >= MIN_PAGE_WORDS
            && (page_matched as f64) < page_words as f64 * MIN_PAGE_RECALL
        {
            pages_with_loss.push(index + 1);
        }
    }
    if source_total == 0 && left_out.is_empty() {
        return None;
    }
    Some(TextCoverageAudit {
        recall: matched as f64 / source_total.max(1) as f64,
        precision: matched as f64 / output_total.max(1) as f64,
        pages_with_loss,
        left_out,
    })
}

pub(super) fn apply_text_coverage(audit: &mut DocumentAudit, coverage: TextCoverageAudit) {
    if coverage.recall < MIN_RECALL {
        audit.warnings.push(AuditWarning {
            code: "text_loss".to_string(),
            severity: if coverage.recall < 0.85 {
                AuditSeverity::Critical
            } else {
                AuditSeverity::Warning
            },
            message: format!(
                "{:.0}% of the extracted text is missing from the Markdown",
                (1.0 - coverage.recall) * 100.0
            ),
            page: None,
        });
        audit.confidence = audit.confidence.min(coverage.recall);
    }
    if coverage.precision < MIN_PRECISION {
        audit.warnings.push(AuditWarning {
            code: "text_duplication".to_string(),
            severity: AuditSeverity::Warning,
            message: format!(
                "{:.0}% of the Markdown text does not come from the page text",
                (1.0 - coverage.precision) * 100.0
            ),
            page: None,
        });
        audit.confidence = audit.confidence.min(coverage.precision);
    }
    let text_verified = coverage.recall >= VERIFIED && coverage.precision >= VERIFIED;
    let text_trustworthy =
        !audit.suspicious_encoding && !audit.ocr_recommended && !audit.suspicious_reading_order;
    if text_verified && text_trustworthy {
        audit.confidence = audit.confidence.max(REVIEW_FLOOR);
    }
    for &page in &coverage.pages_with_loss {
        if !audit.pages_requiring_attention.contains(&page) {
            audit.pages_requiring_attention.push(page);
        }
    }
    audit.text_coverage = Some(coverage);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(texts: &[&[&str]]) -> Vec<Vec<String>> {
        texts
            .iter()
            .map(|page| page.iter().map(|text| text.to_string()).collect())
            .collect()
    }

    fn left_out(page: usize, text: &str) -> LeftOutLine {
        LeftOutLine {
            page,
            text: text.to_string(),
            reason: LeftOutReason::RepeatedLine,
        }
    }

    const PARAGRAPH: &str = "The quick brown fox jumps over the lazy dog while the farmer \
        watches from the porch and counts the sheep that wander through the open gate \
        before the evening rain begins to fall on the quiet valley below";

    #[test]
    fn a_faithful_conversion_covers_all_the_text() {
        let source = pages(&[&["Chapter One", PARAGRAPH]]);
        let markdown = format!("# Chapter One\n\n{PARAGRAPH}\n");
        let coverage = measure_text_coverage(&source, &[], Vec::new(), &markdown).unwrap();
        assert_eq!(coverage.recall, 1.0);
        assert_eq!(coverage.precision, 1.0);
        assert!(coverage.pages_with_loss.is_empty());
    }

    #[test]
    fn a_dropped_page_is_named_and_lowers_recall() {
        let source = pages(&[
            &[PARAGRAPH],
            &["A different page about rivers and mountains, \
            with lakes, forests, bridges, towns, roads, farms, mills, ports, ships, \
            harbours, lighthouses, cliffs, beaches, dunes, marshes and meadows full of birds \n            singing at dawn above orchards, vineyards, canals and stone walls"],
        ]);
        let coverage = measure_text_coverage(&source, &[], Vec::new(), PARAGRAPH).unwrap();
        assert!(coverage.recall < 0.7, "{coverage:?}");
        assert_eq!(coverage.pages_with_loss, vec![2]);
    }

    #[test]
    fn repeated_output_lowers_precision_and_link_targets_do_not_count() {
        let source = pages(&[&["See the guide for details"]]);
        let markdown = "See the [guide](https://example.com/guide/details) for details\n\
            ## noise noise noise noise noise noise\n";
        let coverage = measure_text_coverage(&source, &[], Vec::new(), markdown).unwrap();
        assert_eq!(coverage.recall, 1.0);
        assert!(coverage.precision < 0.5, "{coverage:?}");
    }

    #[test]
    fn verified_text_keeps_a_structural_doubt_in_the_review_band() {
        let mut audit = DocumentAudit {
            confidence: 0.58,
            ..DocumentAudit::default()
        };
        let complete = TextCoverageAudit {
            recall: 1.0,
            precision: 1.0,
            ..TextCoverageAudit::default()
        };
        apply_text_coverage(&mut audit, complete.clone());
        assert_eq!(audit.confidence, REVIEW_FLOOR);

        let mut garbled = DocumentAudit {
            confidence: 0.4,
            suspicious_encoding: true,
            ..DocumentAudit::default()
        };
        apply_text_coverage(&mut garbled, complete);
        assert_eq!(garbled.confidence, 0.4);
    }

    #[test]
    fn a_line_left_out_is_no_loss_on_its_own_page_and_a_loss_on_any_other() {
        let head = "Field Guide Volume Two";
        let source = pages(&[&[head, PARAGRAPH], &[head, PARAGRAPH]]);
        let markdown = format!("{PARAGRAPH}\n\n{PARAGRAPH}");
        let recall = |left_out_of: &[usize]| {
            let lines = left_out_of.iter().map(|&page| left_out(page, head));
            measure_text_coverage(&source, &[], lines.collect(), &markdown)
                .unwrap()
                .recall
        };
        assert_eq!(recall(&[1, 2]), 1.0);
        assert!(recall(&[1]) < 1.0);
    }

    #[test]
    fn a_document_left_out_whole_is_reported_as_lost() {
        let source = pages(&[&["Hello World"]]);
        let coverage =
            measure_text_coverage(&source, &[], vec![left_out(1, "Hello World")], "").unwrap();
        assert_eq!(coverage.recall, 0.0);
        assert_eq!(coverage.left_out.len(), 1);
        assert!(measure_text_coverage(&pages(&[&[]]), &[], Vec::new(), "").is_none());
    }

    #[test]
    fn missing_text_caps_the_confidence_and_warns() {
        let mut audit = DocumentAudit {
            confidence: 0.9,
            ..DocumentAudit::default()
        };
        apply_text_coverage(
            &mut audit,
            TextCoverageAudit {
                recall: 0.56,
                precision: 1.0,
                pages_with_loss: vec![3],
                ..TextCoverageAudit::default()
            },
        );
        assert_eq!(audit.confidence, 0.56);
        assert_eq!(audit.pages_requiring_attention, vec![3]);
        assert!(
            audit
                .warnings
                .iter()
                .any(|w| w.code == "text_loss" && w.severity == AuditSeverity::Critical)
        );
    }
}
