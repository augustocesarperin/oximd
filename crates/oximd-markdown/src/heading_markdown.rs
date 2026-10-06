use oximd_core::{Division, opening_division};

use crate::text_repair::tighten_punctuation_spacing;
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

pub(crate) fn would_open_a_heading(line: &str) -> bool {
    let trimmed = line.trim();
    parse_markdown_heading_line(trimmed).is_some()
        || (1..=6).contains(&trimmed.len()) && trimmed.bytes().all(|byte| byte == b'#')
}

fn looks_like_false_atx_code_directive(body: &str) -> bool {
    let mut tokens = body.split_whitespace();
    let first = tokens.next().unwrap_or_default();
    let directive = first.split(['<', '"', '(']).next().unwrap_or_default();
    if !is_preprocessor_directive(directive) {
        return false;
    }
    let attached_syntax = directive.len() < first.len();
    attached_syntax
        || directive == "pragma"
        || tokens.next().is_none_or(|next| {
            next.starts_with(['<', '"', '('])
                || next.contains('(')
                || next.starts_with(|ch: char| {
                    ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_'
                })
        })
}

fn is_preprocessor_directive(directive: &str) -> bool {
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
    let chapter = chapter_label(title).is_some_and(|label| {
        let mut words = label.split_whitespace();
        let numbered = words
            .next()
            .is_some_and(|number| number.starts_with(|ch: char| ch.is_ascii_digit()));
        let rest: Vec<&str> = words.collect();
        numbered && (rest.is_empty() || rest.iter().any(|word| word.contains(char::is_alphabetic)))
    });
    let titled_loose_number = looks_loose_numbered_heading(title)
        && title
            .split_whitespace()
            .nth(1)
            .and_then(|word| word.chars().next())
            .is_some_and(char::is_uppercase);
    !crate::ends_with_page_number(title)
        && (chapter || looks_numbered_heading(title) || titled_loose_number)
}

fn chapter_label(title: &str) -> Option<&str> {
    let (name, label) = title.split_once(' ')?;
    (name.starts_with(char::is_uppercase) && opening_division(title) == Some(Division::Chapter))
        .then_some(label)
}

pub(crate) fn inferred_markdown_heading_level(title: &str) -> usize {
    let number = if let Some(label) = chapter_label(title) {
        label
            .split(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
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
    let text = normalize_spaces(&tighten_punctuation_spacing(text))
        .trim()
        .to_string();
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
