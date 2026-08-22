use std::sync::LazyLock;

use oximd_core::{StructuredDocumentRecord, StructuredPageRecord};
use oximd_document::detect_math_signal as detect_math_signal_crate;
use rayon::prelude::*;
use regex::Regex;

use super::document_routing::block_is_codeish_for_routing;
use super::table_processing::{
    code_line_flags_native, line_monospace_ratio_native, looks_table_like_numeric_row,
};

static ACCOUNTING_REF_FORMULA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[A-Za-z ]+)\([A-Z]\)\s*=\s*\([A-Z]\)\(\d+\)(?:\s*[+/-]\s*\([A-Z]\)\(\d+\))+",
    )
    .unwrap()
});

pub(super) fn contains_explicit_latex(text: &str) -> bool {
    has_paired_latex_dollar_delimiters(text)
        || text.contains("\\(")
        || text.contains("\\)")
        || text.contains("\\[")
        || text.contains("\\]")
        || (text.contains("\\begin{") && text.contains('}'))
}

fn has_paired_latex_dollar_delimiters(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut dollar_positions = Vec::new();

    for (index, ch) in chars.iter().enumerate() {
        if *ch == '$' && (index == 0 || chars[index - 1] != '\\') {
            dollar_positions.push(index);
        }
    }

    dollar_positions.windows(2).any(|pair| {
        let (start, end) = (pair[0], pair[1]);
        if end == start + 1 {
            return true;
        }
        let opens = !chars[start + 1].is_whitespace() && !chars[start + 1].is_ascii_digit();
        let closes = !chars[end - 1].is_whitespace()
            && chars.get(end + 1).is_none_or(|ch| !ch.is_ascii_digit());
        opens && closes
    })
}

fn has_explicit_math_markers(text: &str) -> bool {
    contains_explicit_latex(text)
        || text.contains('=')
        || text.contains('^')
        || text.contains('∫')
        || text.contains('∑')
        || text.contains('√')
        || text.contains('≤')
        || text.contains('≥')
}

pub(super) fn is_explicit_math_line(text: &str) -> bool {
    if ACCOUNTING_REF_FORMULA_RE.is_match(text.trim()) {
        return false;
    }
    if contains_explicit_latex(text) {
        return true;
    }
    if text.contains('∫')
        || text.contains('∑')
        || text.contains('√')
        || text.contains('≤')
        || text.contains('≥')
    {
        return true;
    }
    has_explicit_math_markers(text) && math_density(text) >= 0.25
}

pub(super) fn math_density(text: &str) -> f64 {
    let mut non_space = 0usize;
    let mut math_chars = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        non_space += 1;
        if ch.is_ascii_digit()
            || matches!(
                ch,
                '=' | '+'
                    | '-'
                    | '*'
                    | '/'
                    | '<'
                    | '>'
                    | '^'
                    | '_'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '±'
                    | '×'
                    | '÷'
            )
        {
            math_chars += 1;
        }
    }
    if non_space == 0 {
        0.0
    } else {
        math_chars as f64 / non_space as f64
    }
}

fn looks_math_heavy_inline(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && detect_math_signal_crate(trimmed)
        && (contains_explicit_latex(trimmed) || math_density(trimmed) >= 0.30)
}

fn is_display_candidate(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("$$") && trimmed.ends_with("$$") {
        return true;
    }
    contains_explicit_latex(trimmed) && math_density(trimmed) >= 0.35 && trimmed.len() <= 120
}

pub(super) fn annotate_math_document_records(
    pages: &[StructuredPageRecord],
) -> StructuredDocumentRecord {
    pages
        .par_iter()
        .map(|page| {
            let mut page = page.clone();
            for block in &mut page {
                if block.table_grid.is_some() || block_is_codeish_for_routing(block) {
                    continue;
                }
                for line in &mut block.lines {
                    let raw = line.text.trim();
                    if raw.is_empty() {
                        continue;
                    }
                    let line_mono_ratio = line_monospace_ratio_native(line);
                    let (is_code_line, is_strong_code_line) =
                        code_line_flags_native(raw, line_mono_ratio);
                    if is_code_line || is_strong_code_line {
                        continue;
                    }
                    if looks_table_like_numeric_row(raw) {
                        continue;
                    }
                    if contains_explicit_latex(raw) {
                        line.math_kind = Some(if is_display_candidate(raw) {
                            "display".to_string()
                        } else {
                            "inline".to_string()
                        });
                        line.math_tex = Some(raw.to_string());
                    } else if is_display_candidate(raw) {
                        line.math_kind = Some("display".to_string());
                        line.math_tex = Some(raw.to_string());
                    } else if looks_math_heavy_inline(raw) {
                        line.math_kind = Some("inline".to_string());
                        line.math_tex = Some(raw.to_string());
                    }
                }
            }
            page
        })
        .collect()
}

#[cfg(test)]
mod dollar_tests {
    use super::contains_explicit_latex;

    #[test]
    fn prices_and_shell_variables_are_not_math() {
        assert!(!contains_explicit_latex(
            "Prices rose from $5 to $10 last year"
        ));
        assert!(!contains_explicit_latex("Set $PATH and $HOME first"));
        assert!(contains_explicit_latex("where $x^2$ grows"));
        assert!(contains_explicit_latex("$$a + b$$"));
    }
}
