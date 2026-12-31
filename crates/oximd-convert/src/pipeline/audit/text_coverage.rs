use std::collections::HashMap;
use std::sync::LazyLock;

use oximd_core::{
    AuditSeverity, AuditWarning, BlockKind, CodeFences, DocumentAudit, LeftOutLine, LeftOutReason,
    PageSignals, StructuredBlockRecord, StructuredPageRecord, TextCoverageAudit, letters_shown,
    marked_page,
};
use regex::Regex;
use unicode_normalization::char::{decompose_compatible, is_combining_mark};

use crate::pipeline::compile::page_plan::{DocumentPlan, PlannedBlock};
use crate::pipeline::prepare::text_normalization::squeeze_spaces;

const MIN_RECALL: f64 = 0.97;
const MIN_PRECISION: f64 = 0.9;
const MIN_PAGE_RECALL: f64 = 0.85;
const MIN_PAGE_WORDS: usize = 30;

static LINK_TARGET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\]\([^)\s]*\)").expect("valid link target regex"));
static FORMULA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\$.+?\$\$|\$(?:\\.|[^\\$\s])(?:(?:\\.|[^\\$])*(?:\\.|[^\\$\s]))?\$")
        .expect("valid formula regex")
});
static COMMAND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\([A-Za-z]+)").expect("valid command regex"));

#[derive(Default)]
pub(crate) struct SourceText {
    prose: String,
    formulas: String,
}

impl SourceText {
    pub(crate) fn of(block: &StructuredBlockRecord) -> Self {
        let mut spans = block.lines.iter().flat_map(|line| &line.spans);
        if spans.all(|span| span.tex.is_none()) {
            return Self::from(block.text.as_str());
        }
        let mut source = Self::default();
        for line in &block.lines {
            for span in &line.spans {
                if span.tex.is_some() {
                    source.formulas.push_str(&span.text);
                    source.formulas.push('\n');
                    source.prose.push(' ');
                } else {
                    source.prose.push_str(&span.text);
                }
            }
            source.prose.push('\n');
        }
        source
    }
}

impl From<&str> for SourceText {
    fn from(prose: &str) -> Self {
        Self {
            prose: prose.to_string(),
            formulas: String::new(),
        }
    }
}

fn commands_typed(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines()
        .flat_map(|line| FORMULA_RE.find_iter(line))
        .flat_map(|formula| COMMAND_RE.captures_iter(formula.as_str()))
        .map(|command| folded(&command[1]))
}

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
    words(&joined)
}

fn words(text: &str) -> Vec<String> {
    folded(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

fn folded(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for ch in text.chars() {
        let letter = if ch == '\u{2206}' { '\u{0394}' } else { ch };
        decompose_compatible(letter, |part| {
            if !is_combining_mark(part) {
                folded.extend(part.to_lowercase());
            }
        });
    }
    folded
}

#[derive(Default)]
struct ShownText {
    words: HashMap<String, usize>,
    letters_of_formulas: HashMap<char, usize>,
    total: usize,
}

impl ShownText {
    fn in_markdown(markdown: &str) -> Self {
        let mut shown = Self::default();
        let mut fences = CodeFences::default();
        for line in markdown.lines() {
            let fence = fences.classify(line);
            if fence.is_delimiter() || marked_page(line).is_some() {
                continue;
            }
            let mut prose = LINK_TARGET_RE.replace_all(line, "]").into_owned();
            if !fence.is_code() && prose.contains('$') {
                for formula in FORMULA_RE.find_iter(&prose) {
                    let letters = folded(&letters_shown(formula.as_str()));
                    for letter in letters.chars().filter(|ch| ch.is_alphanumeric()) {
                        *shown.letters_of_formulas.entry(letter).or_insert(0) += 1;
                    }
                }
                prose = FORMULA_RE.replace_all(&prose, " ").into_owned();
            }
            for word in words(&prose) {
                *shown.words.entry(word).or_insert(0) += 1;
                shown.total += 1;
            }
        }
        shown
    }

    fn take_letters(&mut self, word: &str) -> bool {
        let mut wanted: HashMap<char, usize> = HashMap::new();
        for letter in word.chars() {
            *wanted.entry(letter).or_insert(0) += 1;
        }
        let is_shown = wanted
            .iter()
            .all(|(letter, count)| self.letters_of_formulas.get(letter) >= Some(count));
        if is_shown {
            for (letter, count) in wanted {
                *self.letters_of_formulas.entry(letter).or_insert(0) -= count;
            }
            self.total += 1;
        }
        is_shown
    }

    fn total(&self) -> usize {
        self.total + self.letters_of_formulas.values().sum::<usize>()
    }
}

pub(crate) fn lines_left_out(
    pages: &[StructuredPageRecord],
    plan: &DocumentPlan,
    signals: &[PageSignals],
    taken_from_blocks: Vec<LeftOutLine>,
) -> Vec<LeftOutLine> {
    let mut lines = taken_from_blocks;
    for (index, signals) in signals.iter().enumerate() {
        lines.extend(signals.hidden_text.iter().map(|text| LeftOutLine {
            page: index + 1,
            text: text.clone(),
            reason: LeftOutReason::Hidden,
        }));
    }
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

pub(crate) fn measure_text_coverage(
    source_pages: &[Vec<SourceText>],
    omitted_indexes: &[usize],
    left_out: Vec<LeftOutLine>,
    markdown: &str,
) -> Option<TextCoverageAudit> {
    let mut left_out_words: HashMap<usize, HashMap<String, usize>> = HashMap::new();
    let left_out_on_purpose = left_out
        .iter()
        .filter(|line| line.reason.explains_missing_words());
    for line in left_out_on_purpose {
        let on_page = left_out_words.entry(line.page).or_default();
        for word in words(&line.text) {
            *on_page.entry(word).or_insert(0) += 1;
        }
    }
    let mut shown = ShownText::in_markdown(markdown);
    let of_the_document = |index: &usize| omitted_indexes.binary_search(index).is_err();
    let mut of_formulas = vec![(0usize, 0usize); source_pages.len()];
    for index in (0..source_pages.len()).filter(of_the_document) {
        let (count, matched) = &mut of_formulas[index];
        let texts = source_pages[index].iter();
        for word in texts.flat_map(|text| words(&text.formulas)) {
            *count += 1;
            *matched += usize::from(shown.take_letters(&word) || take_one(&mut shown.words, &word));
        }
    }
    let mut source_total = 0usize;
    let mut matched = 0usize;
    let mut pages_with_loss = Vec::new();
    for index in (0..source_pages.len()).filter(of_the_document) {
        let mut left_out_here = left_out_words.remove(&(index + 1)).unwrap_or_default();
        let (mut page_words, mut page_matched) = of_formulas[index];
        let texts = source_pages[index].iter();
        let mut commands: HashMap<String, usize> = HashMap::new();
        for command in texts.clone().flat_map(|text| commands_typed(&text.prose)) {
            *commands.entry(command).or_insert(0) += 1;
        }
        for word in texts.flat_map(|text| source_words(&text.prose)) {
            if take_one(&mut left_out_here, &word) {
                continue;
            }
            if take_one(&mut shown.words, &word) || shown.take_letters(&word) {
                page_matched += 1;
            } else if take_one(&mut commands, &word) {
                continue;
            }
            page_words += 1;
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
        precision: matched as f64 / shown.total().max(1) as f64,
        pages_with_loss,
        left_out,
    })
}

pub(crate) fn apply_text_coverage(audit: &mut DocumentAudit, coverage: TextCoverageAudit) {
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
    }
    let attention = &mut audit.pages_requiring_attention;
    attention.extend(&coverage.pages_with_loss);
    attention.sort_unstable();
    attention.dedup();
    audit.text_coverage = Some(coverage);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(texts: &[&[&str]]) -> Vec<Vec<SourceText>> {
        texts
            .iter()
            .map(|page| page.iter().map(|&text| SourceText::from(text)).collect())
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
    fn a_formula_is_found_by_its_letters() {
        let source = [vec![SourceText {
            prose: "The mean  falls for every  above".to_string(),
            formulas: "\u{1D465}\u{305}\u{1D456}\n\u{3D5}2 \u{2264} 10\n".to_string(),
        }]];
        let cover = |markdown: &str| {
            let coverage = measure_text_coverage(&source, &[], Vec::new(), markdown).unwrap();
            (coverage.recall, coverage.precision)
        };
        let whole = "The mean $\\bar{x}_{i}$ falls for every $\\phi^{2}\\leq 10$ above";
        assert_eq!(cover(whole), (1.0, 1.0));
        let plain = "The mean xi falls for every \u{3C6}2 \u{2264} 10 above";
        assert_eq!(cover(plain), (1.0, 1.0));
        let (recall, precision) = cover("The mean $\\bar{x}_{i}$ falls for every above");
        assert!(recall < 0.8 && precision == 1.0, "{recall} {precision}");
        let (recall, precision) = cover(&format!("{whole} $a+b+c+d$"));
        assert!(recall == 1.0 && precision < 0.7, "{recall} {precision}");
    }

    #[test]
    fn the_commands_of_a_formula_typed_as_text_are_no_lost_words() {
        let recall = |typed: &str, markdown: &str| {
            let source = pages(&[&[typed]]);
            let coverage = measure_text_coverage(&source, &[], Vec::new(), markdown).unwrap();
            coverage.recall
        };
        let typed = "It is $\\sum_{i} i = 1$ here";
        assert_eq!(recall(typed, typed), 1.0);
        assert_eq!(recall(typed, &format!("```\n{typed}\n```")), 1.0);
        assert!(recall(typed, "It is $\\sum_{i} i$ here") < 1.0);
        assert!(recall("The sum is $1$ here", "The is $1$ here") < 1.0);
    }

    #[test]
    fn hidden_words_do_not_make_up_for_lost_words_that_are_the_same() {
        let source = pages(&[&[PARAGRAPH]]);
        let hidden = LeftOutLine {
            reason: LeftOutReason::Hidden,
            ..left_out(1, PARAGRAPH)
        };

        let coverage = measure_text_coverage(&source, &[], vec![hidden], "").unwrap();

        assert_eq!(coverage.recall, 0.0);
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
    fn missing_text_warns_and_names_the_page() {
        let mut audit = DocumentAudit::default();
        apply_text_coverage(
            &mut audit,
            TextCoverageAudit {
                recall: 0.56,
                precision: 1.0,
                pages_with_loss: vec![3],
                ..TextCoverageAudit::default()
            },
        );
        assert_eq!(audit.pages_requiring_attention, vec![3]);
        assert!(
            audit
                .warnings
                .iter()
                .any(|w| w.code == "text_loss" && w.severity == AuditSeverity::Critical)
        );
    }
}
