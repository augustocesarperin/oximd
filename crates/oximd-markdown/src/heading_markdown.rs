use crate::text_repair::{normalize_repair_connector_spacing, tighten_punctuation_spacing};
use crate::{
    LOOSE_NUMBERED_PREFIX_RE, STRUCT_ISBN_RE, STRUCT_URLISH_RE, looks_numbered_heading,
    normalize_spaces, strip_markdown_probe_chars,
};

pub(crate) fn parse_markdown_heading_line(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim();
    let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
    if !(1..=6).contains(&hashes) || hashes == trimmed.chars().count() {
        return None;
    }
    let after_hashes = &trimmed[hashes..];
    let first = after_hashes.chars().next()?;
    if !first.is_whitespace() {
        return None;
    }
    let body = after_hashes.trim_start();
    if body.is_empty() || looks_like_false_atx_code_directive(body) {
        return None;
    }
    Some((hashes, body))
}

fn looks_like_false_atx_code_directive(body: &str) -> bool {
    let directive = body
        .split(|ch: char| ch.is_whitespace() || ch == '<' || ch == '"' || ch == '(')
        .next()
        .unwrap_or_default();
    matches!(
        directive,
        "include"
            | "define"
            | "undef"
            | "if"
            | "ifdef"
            | "ifndef"
            | "elif"
            | "else"
            | "endif"
            | "pragma"
            | "error"
            | "warning"
            | "line"
            | "import"
    )
}

pub(crate) fn split_leading_bold_heading(line: &str) -> Option<(String, &str)> {
    let mut rest = line.trim_start();
    let mut parts = Vec::new();

    while let Some(after_open) = rest.strip_prefix("**") {
        let end = after_open.find("**")?;
        let part = after_open[..end].trim();
        if part.is_empty() {
            break;
        }
        parts.push(strip_markdown_probe_chars(part).trim().to_string());
        rest = after_open[end + 2..].trim_start();
    }

    if parts.is_empty() {
        return None;
    }

    Some((parts.join(" "), rest))
}

pub(crate) fn is_promotable_bold_heading(title: &str) -> bool {
    let chapter = title
        .strip_prefix("Chapter ")
        .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()));
    !crate::ends_with_page_number(title)
        && (chapter || looks_numbered_heading(title) || looks_loose_numbered_heading(title))
}

pub(crate) fn inferred_markdown_heading_level(title: &str) -> usize {
    let number = if let Some(rest) = title.strip_prefix("Chapter ") {
        rest.split(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
            .find(|segment| !segment.is_empty())
            .unwrap_or_default()
    } else {
        title
            .split_whitespace()
            .next()
            .filter(|segment| segment.chars().all(|ch| ch.is_ascii_digit() || ch == '.'))
            .unwrap_or_default()
    };
    let depth = number
        .split('.')
        .filter(|segment| !segment.is_empty())
        .count();
    match depth {
        0 | 1 => 1,
        2 => 2,
        _ => 3,
    }
}

pub(crate) fn looks_loose_numbered_heading(text: &str) -> bool {
    let text = repair_heading_prefix_text(&normalize_spaces(&tighten_punctuation_spacing(text)));
    if !LOOSE_NUMBERED_PREFIX_RE.is_match(&text) {
        return false;
    }
    if text.contains('|') || STRUCT_URLISH_RE.is_match(&text) || STRUCT_ISBN_RE.is_match(&text) {
        return false;
    }
    if text.chars().count() > 90 || text.split_whitespace().count() > 10 {
        return false;
    }
    if matches!(
        text.chars().last(),
        Some('.') | Some('!') | Some('?') | Some(';') | Some(':')
    ) {
        return false;
    }
    true
}

pub(crate) fn should_merge_markdown_heading_fragments(previous: &str, current: &str) -> bool {
    let previous_probe = strip_markdown_probe_chars(previous);
    let current_probe = strip_markdown_probe_chars(current);
    let previous = previous_probe.trim();
    let current = current_probe.trim();
    if previous.is_empty() || current.is_empty() {
        return false;
    }

    let prev_score = heading_fragmentation_score(previous);
    let current_score = heading_fragmentation_score(current);
    prev_score > 0 || current_score > 0
}

pub(crate) fn heading_fragmentation_score(text: &str) -> usize {
    let prepared = normalize_repair_connector_spacing(text);
    prepared
        .split_whitespace()
        .filter(|token| {
            token.chars().all(|ch| ch.is_ascii_alphabetic()) && token.chars().count() <= 2
        })
        .count()
}

pub(crate) fn repair_heading_prefix_text(text: &str) -> String {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() >= 3
        && tokens[0].eq_ignore_ascii_case("apte")
        && tokens[1].eq_ignore_ascii_case("r")
        && tokens[2]
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit())
    {
        return format!("Chapter {}", tokens[2..].join(" "));
    }
    if let Some(rest) = lower.strip_prefix("apter ") {
        if rest.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
            return format!("Chapter {}", trimmed[6..].trim_start());
        }
    }
    trimmed.to_string()
}
