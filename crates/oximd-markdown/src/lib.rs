mod code_detection;
mod code_fences;
mod code_language;
mod heading_markdown;
mod heading_repair;
mod markdown_readability;
mod prose_spacing;
mod table_rendering;
mod text_repair;

mod block_rendering;
mod finalize;
mod markdown_cleanup;

use std::sync::LazyLock;

use oximd_core::BlockKind;
use oximd_core::StructuredLineRecord;
use regex::Regex;

use self::block_rendering::*;
use self::markdown_cleanup::*;
use code_detection::{
    code_line_flags, has_structural_code_signal, line_monospace_ratio,
    looks_like_code_continuation_line, looks_like_shell_command_signal,
};
use code_fences::{
    drop_code_fences_in_backmatter_index, fence_code_blocks, repair_unbalanced_code_fences,
    tidy_fenced_blocks,
};
use heading_repair::{
    compact_false_tabular_heading_runs, is_short_tabular_heading_label,
    looks_heading_continuation_fragment, merge_adjacent_markdown_heading_label_runs,
    merge_leading_markdown_heading_continuations, merge_leading_plain_title_continuation,
    normalize_markdown_heading_lines, promote_bold_heading_leads,
    repair_markdown_heading_word_continuations, strip_page_prefix_from_markdown_headings,
};
use markdown_readability::polish_markdown_for_ai_readability;

pub use self::block_rendering::render_structured_payload_markdown;
pub use self::finalize::{
    FinalizeMarkdownOptions, finalize_markdown_output, finalize_markdown_output_with_options,
    finalize_markdown_output_with_titles, repair_plain_text_for_structured_output,
};
pub use code_detection::set_in_code_font;
pub use code_language::label_code_fences;
pub(crate) use heading_markdown::*;
pub use prose_spacing::tidy_prose_spacing;
pub(crate) use table_rendering::normalize_table_cell_spacing;
pub use table_rendering::{estimate_table_row_capacity, render_markdown_table};
pub(crate) use text_repair::*;

static SENTENCE_END_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.!?]+$").unwrap());

static STRUCT_LIST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*+•○◦·]\s+|\d+[\.\)]\s+|[A-Za-z][\.\)]\s+)").unwrap());

static STRUCT_ISBN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bisbn(?:-1[03])?:?\s*(?:97[89][\s-]?)?[\dXx][\dXx\s-]*").unwrap()
});

static STRUCT_URLISH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:https?://|www\.|[\w.+-]+@[\w.-]+\.\w+)").unwrap());

static STRUCT_PRICE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:US|CAN|EUR|GBP|R\$)?\s*[$€£]\s*\d").unwrap());

static URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(https?://[^\s<>]+|www\.[^\s<>]+)").unwrap());

static FOOTER_DASH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[-–—]\s*[-–—]?\s*\d*\s*$").unwrap());

static FOOTER_PAGENUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\s*$").unwrap());

static FOOTER_PAGE_LABEL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*#{0,6}\s*\*?\s*Page\s+\d+\s*\*?\s*$").unwrap());

static MARKDOWN_HEADING_PAGE_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(#{1,6})\s+Page\s+\d+\s+(.+)$").unwrap());

static FRONT_MATTER_PAGE_HEADER_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*\*{0,2}(?:[ivxlcdm]{2,8}|\d{1,4})\*{0,2}\s+(?:preface|foreword|contents|acknowledgments?|index)\b\s*").unwrap()
});

static FRONT_MATTER_HEADER_PAGE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:preface|foreword|contents|acknowledgments?|index)\s+\*{0,2}(?:[ivxlcdm]{2,8}|\d{1,4})\*{0,2}\s*$").unwrap()
});

static FRONT_MATTER_PAGE_HEADER_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+\*{0,2}(?:[ivxlcdm]{2,8}|\d{1,4})\*{0,2}\s+(?:preface|foreword|contents|acknowledgments?|index)\s*$").unwrap()
});

static FINALIZE_FOOTER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-+\s*-+\s*\d*$").unwrap());

static STRAY_QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^["'`“”‘’]+$"#).unwrap());

static MARKDOWN_LIST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*+]\s+|\d+\.\s+)").unwrap());

static HYHENATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\p{Alphabetic}{2,})([-\x{2010}\x{AD}])\n\s*(\p{Alphabetic}{2,})\b").unwrap()
});

static INLINE_HYPHENATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\p{Alphabetic}{2,})([-\x{2010}\x{AD}])\s+(\p{Alphabetic}{2,})\b").unwrap()
});

static DECORATIVE_RULE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[─-](?:\s*[─-]){5,}").unwrap());

static BULLET_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[•○◦·\-–—]\s+").unwrap());

static NUMBERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+)[\.\)]\s+").unwrap());

static LOOSE_NUMBERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+(?:\.\d+)*\.?\s+[A-Za-z]").unwrap());

static ALPHA_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][\.\)]\s+").unwrap());

static INDEX_PAGE_REF_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",\s*\d{1,4}\b").unwrap());

static CODE_KEYWORD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:fn|func|def|class|struct|enum|impl|interface|package|import|use|mod|let|const|var|type|pub|if|for|while|match|switch|case|return|break|continue|go|async|await)\b",
    )
    .unwrap()
});

pub fn starts_with_code_keyword(line: &str) -> bool {
    if !CODE_KEYWORD_RE.is_match(line) {
        return false;
    }
    let tokens = line.split_whitespace().count();
    let calls_something = line
        .as_bytes()
        .windows(2)
        .any(|pair| pair[1] == b'(' && (pair[0].is_ascii_alphanumeric() || pair[0] == b'_'));
    tokens <= 3
        || line.contains(['{', '}', '=', ';'])
        || line.contains("::")
        || line.contains("->")
        || (line.trim_end().ends_with(':') && tokens <= 8)
        || (calls_something && tokens <= 6)
}

static CODE_OPERATOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:==|!=|<=|>=|->|=>|::|:=|\+=|-=|\*=|/=|&&|\|\|)").unwrap());

static CODE_PROMPT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\$(?:\s|$)|>\s|PS>\s|C:\\|[\w.-]+@[\w.-]+[:$#])").unwrap());

static DOTTED_CALL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[A-Za-z_][\w:]*\.[A-Za-z_][\w:]*\s*\(").unwrap());

pub fn is_footer_noise(text: &str) -> bool {
    let s = text.trim();
    !s.is_empty()
        && (FOOTER_DASH_RE.is_match(s)
            || FOOTER_PAGENUM_RE.is_match(s)
            || FOOTER_PAGE_LABEL_RE.is_match(s))
}

fn split_page_numeral(text: &str) -> (&str, &str) {
    let text = text.trim_end();
    let head = text.trim_end_matches(|ch: char| {
        ch.is_ascii_digit() || matches!(ch, 'i' | 'v' | 'x' | 'l' | 'c')
    });
    (head, &text[head.len()..])
}

fn page_numeral_value(numeral: &str) -> Option<u32> {
    if (1..=4).contains(&numeral.len()) && numeral.bytes().all(|b| b.is_ascii_digit()) {
        return numeral.parse().ok();
    }
    is_canonical_roman(numeral).then_some(0)
}

pub(crate) fn is_canonical_roman(numeral: &str) -> bool {
    const PARTS: [(u32, &str); 9] = [
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let digit = |ch: char| match ch {
        'i' => Some(1),
        'v' => Some(5),
        'x' => Some(10),
        'l' => Some(50),
        'c' => Some(100),
        _ => None,
    };
    let Some(values) = numeral.chars().map(digit).collect::<Option<Vec<u32>>>() else {
        return false;
    };
    if values.is_empty() || values.len() > 7 {
        return false;
    }
    let mut total = 0;
    for (index, value) in values.iter().enumerate() {
        if values.get(index + 1).is_some_and(|next| next > value) {
            total -= *value as i64;
        } else {
            total += *value as i64;
        }
    }
    let mut remaining = u32::try_from(total).unwrap_or(0);
    let mut canonical = String::new();
    for (value, letters) in PARTS {
        while remaining >= value {
            canonical.push_str(letters);
            remaining -= value;
        }
    }
    canonical == numeral
}

fn closes_an_entry(head: &str) -> bool {
    head.ends_with([' ', '.', '\u{2026}', '\u{b7}']) && head.chars().any(char::is_alphabetic)
}

pub fn page_reference(text: &str) -> Option<u32> {
    let (head, numeral) = split_page_numeral(text);
    let value = page_numeral_value(numeral)?;
    (head.trim().is_empty() || closes_an_entry(head)).then_some(value)
}

pub fn ends_with_page_number(text: &str) -> bool {
    let (head, numeral) = split_page_numeral(text);
    page_numeral_value(numeral).is_some() && closes_an_entry(head)
}

#[cfg(test)]
mod tests;
