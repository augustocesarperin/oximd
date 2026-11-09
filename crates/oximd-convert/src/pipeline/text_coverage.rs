use std::collections::HashMap;
use std::sync::LazyLock;

use oximd_core::{AuditSeverity, AuditWarning, CodeFences, DocumentAudit, TextCoverageAudit};
use regex::Regex;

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

pub(super) fn measure_text_coverage(
    source_pages: &[Vec<String>],
    omitted_indexes: &[usize],
    furniture: &[&str],
    markdown: &str,
) -> Option<TextCoverageAudit> {
    let removed_on_purpose: std::collections::HashSet<String> =
        furniture.iter().flat_map(|text| words(text)).collect();
    let mut remaining = markdown_words(markdown);
    let output_total: usize = remaining.values().sum();
    let mut source_total = 0usize;
    let mut matched = 0usize;
    let mut pages_with_loss = Vec::new();
    for (index, page) in source_pages.iter().enumerate() {
        if omitted_indexes.binary_search(&index).is_ok() {
            continue;
        }
        let mut page_words = 0usize;
        let mut page_matched = 0usize;
        for text in page {
            for word in source_words(text) {
                let left_in_output = remaining.get(&word).is_some_and(|count| *count > 0);
                if removed_on_purpose.contains(&word) && !left_in_output {
                    continue;
                }
                page_words += 1;
                if let Some(count) = remaining.get_mut(&word).filter(|count| **count > 0) {
                    *count -= 1;
                    page_matched += 1;
                }
            }
        }
        source_total += page_words;
        matched += page_matched;
        if page_words >= MIN_PAGE_WORDS
            && (page_matched as f64) < page_words as f64 * MIN_PAGE_RECALL
        {
            pages_with_loss.push(index + 1);
        }
    }
    if source_total == 0 {
        return None;
    }
    Some(TextCoverageAudit {
        recall: matched as f64 / source_total as f64,
        precision: matched as f64 / output_total.max(1) as f64,
        pages_with_loss,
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

    const PARAGRAPH: &str = "The quick brown fox jumps over the lazy dog while the farmer \
        watches from the porch and counts the sheep that wander through the open gate \
        before the evening rain begins to fall on the quiet valley below";

    #[test]
    fn a_faithful_conversion_covers_all_the_text() {
        let source = pages(&[&["Chapter One", PARAGRAPH]]);
        let markdown = format!("# Chapter One\n\n{PARAGRAPH}\n");
        let coverage = measure_text_coverage(&source, &[], &[], &markdown).unwrap();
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
        let coverage = measure_text_coverage(&source, &[], &[], PARAGRAPH).unwrap();
        assert!(coverage.recall < 0.7, "{coverage:?}");
        assert_eq!(coverage.pages_with_loss, vec![2]);
    }

    #[test]
    fn repeated_output_lowers_precision_and_link_targets_do_not_count() {
        let source = pages(&[&["See the guide for details"]]);
        let markdown = "See the [guide](https://example.com/guide/details) for details\n\
            ## noise noise noise noise noise noise\n";
        let coverage = measure_text_coverage(&source, &[], &[], markdown).unwrap();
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
            pages_with_loss: Vec::new(),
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
    fn running_heads_removed_on_purpose_are_not_a_loss() {
        let source = pages(&[&["Field Guide Volume Two", PARAGRAPH]]);
        let coverage =
            measure_text_coverage(&source, &[], &["Field Guide Volume Two"], PARAGRAPH).unwrap();
        assert_eq!(coverage.recall, 1.0);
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
