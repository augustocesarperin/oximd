use super::*;

#[derive(Debug, Clone, Copy)]
struct TextSpacingToken<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

pub(super) fn build_page_text_spacing_audit(page: &[StructuredBlockRecord]) -> TextSpacingAudit {
    let lines: Vec<&str> = page
        .iter()
        .filter(|block| !should_skip_text_spacing_audit_block(block))
        .flat_map(|block| &block.lines)
        .filter_map(|line| {
            let text = line.text.trim();
            (!text.is_empty() && !should_skip_text_spacing_audit_line(line, text)).then_some(text)
        })
        .collect();
    let english = reads_as_english(&lines);
    let mut audit = TextSpacingAudit {
        line_count: lines.len(),
        ..TextSpacingAudit::default()
    };
    for line in lines {
        add_line_text_spacing_audit(&mut audit, line, english);
    }

    if audit.boundary_count == 0 {
        audit.confidence = 1.0;
        return audit;
    }

    let risky = audit.suspicious_split_count + audit.suspicious_fused_count;
    let risk_ratio = risky as f64 / audit.boundary_count.max(1) as f64;
    let penalty = (risk_ratio * 4.5).min(0.55);
    audit.confidence = (1.0 - penalty).clamp(0.05, 1.0);
    audit
}

fn should_skip_text_spacing_audit_block(block: &StructuredBlockRecord) -> bool {
    block.table_grid.is_some()
        || matches!(
            block.role,
            Some(BlockRole::Table | BlockRole::Code | BlockRole::Math)
        )
        || block_looks_like_code_for_routing(block)
}

fn should_skip_text_spacing_audit_line(line: &StructuredLineRecord, line_text: &str) -> bool {
    if line.math_kind.is_some() || line.math_tex.is_some() {
        return true;
    }

    let mono_ratio = oximd_markdown::line_monospace_ratio(line);
    let code = oximd_markdown::code_line_signals(line_text, mono_ratio);
    code.is_code
        || code.is_strong
        || oximd_markdown::looks_like_code_continuation_line(line_text)
        || looks_table_like_numeric_row(line_text)
}

const COMMON_ENGLISH_WORDS: [&str; 11] = [
    "and", "are", "for", "from", "is", "of", "that", "the", "this", "to", "with",
];
const ENGLISH_MIN_COMMON_SHARE: f64 = 0.0625;

fn reads_as_english(lines: &[&str]) -> bool {
    let words: Vec<&str> = lines
        .iter()
        .flat_map(|line| text_spacing_tokens(line))
        .map(|token| token.text)
        .filter(|word| word.chars().all(char::is_alphabetic))
        .collect();
    let common = words
        .iter()
        .filter(|word| {
            COMMON_ENGLISH_WORDS
                .iter()
                .any(|common| word.eq_ignore_ascii_case(common))
        })
        .count();
    common as f64 >= ENGLISH_MIN_COMMON_SHARE * words.len() as f64
}

fn add_line_text_spacing_audit(audit: &mut TextSpacingAudit, line_text: &str, english: bool) {
    let repaired_line_text = repair_spaced_apostrophe_suffixes(line_text);
    let repaired_line_text = repair_bare_apostrophe_suffixes(repaired_line_text.as_str());
    let line_text = repaired_line_text.as_str();
    let tokens = text_spacing_tokens(line_text);
    for token in &tokens {
        if suspicious_lowercase_to_titlecase_fusion(token.text)
            && !is_inline_identifier(line_text, token)
        {
            audit.suspicious_fused_count += 1;
            push_spacing_sample(audit, format!("fused:'{}'", token.text));
        }
    }

    for pair in tokens.windows(2) {
        let left = pair[0];
        let right = pair[1];
        audit.boundary_count += 1;
        let separator = &line_text[left.end..right.start];
        if separator.chars().any(char::is_whitespace) {
            audit.inserted_space_count += 1;
            if english && suspicious_alpha_split_pair(left.text, right.text) {
                audit.suspicious_split_count += 1;
                push_spacing_sample(audit, format!("split:'{} {}'", left.text, right.text));
            }
        } else {
            audit.tight_join_count += 1;
        }
    }
}

fn text_spacing_tokens(text: &str) -> Vec<TextSpacingToken<'_>> {
    let mut tokens = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0usize;

    for (idx, ch) in text.char_indices() {
        if ch.is_alphanumeric() || (start.is_some() && is_word_apostrophe_char(ch)) {
            if start.is_none() {
                start = Some(idx);
            }
            end = idx + ch.len_utf8();
        } else if let Some(token_start) = start.take() {
            tokens.push(TextSpacingToken {
                text: &text[token_start..end],
                start: token_start,
                end,
            });
        }
    }

    if let Some(token_start) = start {
        tokens.push(TextSpacingToken {
            text: &text[token_start..end],
            start: token_start,
            end,
        });
    }

    tokens
}

fn is_word_apostrophe_char(ch: char) -> bool {
    matches!(ch, '\'' | '’' | '‘' | 'ʼ' | '`')
}

fn is_inline_identifier(line: &str, token: &TextSpacingToken<'_>) -> bool {
    line[token.end..].starts_with('(')
        || line[..token.start]
            .strip_suffix(['.', '_'])
            .and_then(|prefix| prefix.chars().next_back())
            .is_some_and(char::is_alphanumeric)
}

fn suspicious_lowercase_to_titlecase_fusion(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }

    let mut previous_is_lower = first.is_ascii_lowercase();
    for (idx, ch) in token.chars().enumerate().skip(1) {
        if idx < 3 {
            previous_is_lower = ch.is_ascii_lowercase();
            continue;
        }
        if previous_is_lower && ch.is_ascii_uppercase() {
            return true;
        }
        previous_is_lower = ch.is_ascii_lowercase();
    }
    false
}

fn suspicious_alpha_split_pair(left: &str, right: &str) -> bool {
    if !left.chars().all(char::is_alphabetic) || !right.chars().all(char::is_alphabetic) {
        return false;
    }

    let right_lower = right.to_ascii_lowercase();
    let left_len = left.chars().count();
    let right_len = right.chars().count();
    let compact_len = left_len + right_len;
    if compact_len < 4 && !(left_len == 1 && right_len >= 2) {
        return false;
    }

    let apostrophe_suffix_fragment =
        left_len >= 2 && should_repair_bare_apostrophe_suffix(left, right);
    let morphological_suffix_fragment = (2..=4).contains(&right_len)
        && alpha_suffix_fragment(right_lower.as_str())
        && left_len >= 5;
    let one_char_suffix_fragment =
        right_len == 1 && alpha_suffix_fragment(right_lower.as_str()) && left_len >= 3;
    let short_syllable_fragment = left_len >= 3
        && right_len == 2
        && alpha_short_syllable_fragment(right_lower.as_str())
        && (right_lower != "an" || left_len <= 4)
        && !common_split_phrase_boundary(left, right_lower.as_str());
    let prefix_fragment = (2..=4).contains(&left_len)
        && alpha_prefix_fragment(left.to_ascii_lowercase().as_str())
        && right_len >= 3
        && !common_split_phrase_boundary(left, right_lower.as_str());

    apostrophe_suffix_fragment
        || morphological_suffix_fragment
        || one_char_suffix_fragment
        || short_syllable_fragment
        || prefix_fragment
}

fn alpha_suffix_fragment(text: &str) -> bool {
    matches!(
        text,
        "e" | "p"
            | "r"
            | "s"
            | "al"
            | "ance"
            | "ce"
            | "ed"
            | "ence"
            | "er"
            | "es"
            | "ible"
            | "ic"
            | "ing"
            | "ion"
            | "ions"
            | "ly"
            | "ment"
            | "ness"
            | "ous"
            | "sion"
            | "tion"
            | "ture"
            | "ures"
    )
}

fn alpha_short_syllable_fragment(text: &str) -> bool {
    matches!(
        text,
        "an" | "ce"
            | "ct"
            | "ed"
            | "el"
            | "en"
            | "er"
            | "ic"
            | "ip"
            | "le"
            | "ly"
            | "nt"
            | "re"
            | "se"
            | "sh"
            | "st"
            | "te"
            | "ty"
    )
}

fn alpha_prefix_fragment(text: &str) -> bool {
    matches!(
        text,
        "ad" | "com"
            | "con"
            | "de"
            | "dis"
            | "en"
            | "ex"
            | "inter"
            | "per"
            | "pre"
            | "pro"
            | "re"
            | "sec"
            | "sub"
            | "syn"
            | "tech"
            | "trans"
            | "un"
    )
}

fn common_split_phrase_boundary(left: &str, right: &str) -> bool {
    let left_lower = left.to_ascii_lowercase();
    matches!(
        (left_lower.as_str(), right),
        ("first", "in")
            | ("look", "in")
            | ("run", "in")
            | ("step", "in")
            | ("went", "on")
            | ("work", "on")
            | ("works", "on")
            | ("turn", "on")
            | ("turned", "on")
    )
}

fn push_spacing_sample(audit: &mut TextSpacingAudit, sample: String) {
    if audit.samples.len() >= 8 || audit.samples.iter().any(|existing| existing == &sample) {
        return;
    }
    audit.samples.push(sample);
}
