use std::collections::HashSet;

use super::{
    MARKDOWN_HEADING_PAGE_PREFIX_RE, collapse_markdown_blank_runs, inferred_markdown_heading_level,
    is_markdown_list_item, is_markdown_table_line, is_promotable_bold_heading,
    looks_loose_numbered_heading, looks_numbered_heading, normalize_heading_markdown,
    normalize_spaces, parse_markdown_heading_line, split_leading_bold_heading,
    strip_markdown_probe_chars, tighten_punctuation_spacing, title_key,
};

fn markdown_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        } else if !in_fence && line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(current.join("\n"));
                current.clear();
            }
            continue;
        }
        current.push(line);
    }
    if !current.is_empty() {
        blocks.push(current.join("\n"));
    }
    blocks
}

pub(crate) fn merge_leading_markdown_heading_continuations(text: &str) -> String {
    let mut blocks = markdown_blocks(text);
    if blocks.len() < 2 {
        return text.trim().to_string();
    }
    let Some((first_level, first_body)) = parse_markdown_heading_line(blocks[0].trim()) else {
        return text.trim().to_string();
    };
    let Some((second_level, second_body)) = parse_markdown_heading_line(blocks[1].trim()) else {
        return text.trim().to_string();
    };
    if first_level != second_level {
        return text.trim().to_string();
    }
    let first_body = normalize_heading_markdown(first_body);
    let second_body = normalize_heading_markdown(second_body);
    if !looks_heading_continuation_fragment(first_body.as_str(), second_body.as_str()) {
        return text.trim().to_string();
    }
    blocks[0] = format!(
        "{} {}",
        "#".repeat(first_level),
        normalize_heading_markdown(&format!("{first_body} {second_body}"))
    );
    blocks.remove(1);
    blocks.join("\n\n")
}

pub(crate) fn merge_leading_plain_title_continuation(text: &str) -> String {
    let mut blocks = markdown_blocks(text);
    if blocks.len() < 2 {
        return text.trim().to_string();
    }
    let Some((level, heading_body)) = parse_markdown_heading_line(blocks[0].trim()) else {
        return text.trim().to_string();
    };
    let heading = normalize_heading_markdown(heading_body);
    if !leading_heading_can_take_plain_title_continuation(heading.as_str()) {
        return text.trim().to_string();
    }

    let next = blocks[1].trim();
    if next.lines().count() != 1
        || parse_markdown_heading_line(next).is_some()
        || is_markdown_table_line(next)
        || is_markdown_list_item(next)
        || next.starts_with("```")
    {
        return text.trim().to_string();
    }
    let Some(continuation) = normalize_plain_title_continuation(next) else {
        return text.trim().to_string();
    };

    blocks[0] = format!(
        "{} {}",
        "#".repeat(level),
        normalize_heading_markdown(&format!("{heading} {continuation}"))
    );
    blocks.remove(1);
    blocks.join("\n\n")
}

fn leading_heading_can_take_plain_title_continuation(heading: &str) -> bool {
    if heading.is_empty() || heading.chars().count() > 80 {
        return false;
    }
    if matches!(
        heading.chars().last(),
        Some('.') | Some('!') | Some('?') | Some(';') | Some(':')
    ) {
        return false;
    }
    if heading.split_whitespace().count() > 8 {
        return false;
    }
    let Some(last) = heading.split_whitespace().last() else {
        return false;
    };
    matches!(
        last.to_ascii_lowercase().as_str(),
        "and" | "&" | "de" | "da" | "do" | "dos" | "das" | "for" | "of" | "to" | "with"
    )
}

fn normalize_plain_title_continuation(text: &str) -> Option<String> {
    let cleaned = normalize_heading_markdown(text);
    if cleaned.is_empty() || cleaned.chars().count() > 48 {
        return None;
    }
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 4 {
        return None;
    }
    let title_like = tokens.iter().all(|token| {
        let token = token.trim_matches(|ch: char| ch.is_ascii_punctuation());
        !token.is_empty()
            && token
                .chars()
                .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '&')
            && (token.chars().any(|ch| ch.is_numeric())
                || token
                    .chars()
                    .all(|ch| !ch.is_alphabetic() || ch.is_uppercase())
                || token
                    .chars()
                    .find(|ch| ch.is_alphabetic())
                    .is_some_and(|ch| ch.is_uppercase()))
    });
    if title_like {
        Some(tokens.join(" "))
    } else {
        None
    }
}

pub(crate) fn strip_page_prefix_from_markdown_headings(text: &str) -> String {
    text.lines()
        .map(|line| {
            let trimmed = line.trim();
            let Some(caps) = MARKDOWN_HEADING_PAGE_PREFIX_RE.captures(trimmed) else {
                return line.to_string();
            };
            let hashes = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
            let body = caps.get(2).map(|m| m.as_str()).unwrap_or_default();
            let body = normalize_heading_markdown(body);
            if body.is_empty() {
                String::new()
            } else {
                format!("{hashes} {body}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn normalize_markdown_heading_lines(text: &str) -> String {
    let mut changed = false;
    let mut in_fence = false;
    let lines = text
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("```") {
                in_fence = !in_fence;
                return line.to_string();
            }
            if in_fence {
                return line.to_string();
            }

            let Some((level, body)) = parse_markdown_heading_line(trimmed) else {
                return line.to_string();
            };
            let heading = normalize_heading_markdown(body);
            let normalized = if heading.is_empty() {
                String::new()
            } else {
                format!("{} {}", "#".repeat(level), heading)
            };
            if normalized != trimmed {
                changed = true;
            }
            normalized
        })
        .collect::<Vec<_>>();

    if changed {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

pub(crate) fn merge_adjacent_markdown_heading_label_runs(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut index = 0usize;
    let mut in_fence = false;
    let mut changed = false;

    while index < lines.len() {
        let trimmed = lines[index].trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push(lines[index].to_string());
            index += 1;
            continue;
        }
        if in_fence {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        }

        let Some((level, body)) = parse_markdown_heading_line(trimmed) else {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        };

        let mut next_index = index + 1;
        while next_index < lines.len() && lines[next_index].trim().is_empty() {
            next_index += 1;
        }

        let Some(next_line) = lines.get(next_index).map(|line| line.trim()) else {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        };
        let Some((next_level, next_body)) = parse_markdown_heading_line(next_line) else {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        };
        if next_level != level {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        }

        let first = normalize_heading_markdown(body);
        let second = normalize_heading_markdown(next_body);
        if should_merge_adjacent_heading_label_run(first.as_str(), second.as_str()) {
            out.push(format!(
                "{} {}",
                "#".repeat(level),
                normalize_heading_markdown(&format!("{first} {second}"))
            ));
            changed = true;
            index = next_index + 1;
            continue;
        }

        out.push(lines[index].to_string());
        index += 1;
    }

    if changed {
        collapse_markdown_blank_runs(&out.join("\n"))
    } else {
        text.to_string()
    }
}

fn should_merge_adjacent_heading_label_run(first: &str, second: &str) -> bool {
    let first_numbered = looks_numbered_heading(first) || looks_loose_numbered_heading(first);
    let second_numbered = looks_numbered_heading(second) || looks_loose_numbered_heading(second);

    !first_numbered && second_numbered && looks_short_heading_label(first)
}

fn looks_short_heading_label(text: &str) -> bool {
    let words = text.split_whitespace().count();
    if words == 0 || words > 4 || text.chars().count() > 56 {
        return false;
    }
    let mut letters = text.chars().filter(|ch| ch.is_alphabetic()).peekable();
    letters.peek().is_some() && letters.all(char::is_uppercase)
}

pub(crate) fn repair_markdown_heading_word_continuations(
    text: &str,
    known_titles: &[String],
) -> String {
    let blocks = markdown_blocks(text);
    if blocks.len() < 2 {
        return text.trim().to_string();
    }
    let titles = title_keys(text, known_titles);

    let mut out = Vec::with_capacity(blocks.len());
    let mut index = 0usize;
    while index < blocks.len() {
        let current = blocks[index].trim();
        let Some((level, body)) = parse_markdown_heading_line(current) else {
            out.push(blocks[index].clone());
            index += 1;
            continue;
        };
        if index + 1 >= blocks.len() {
            out.push(blocks[index].clone());
            index += 1;
            continue;
        }

        let next = blocks[index + 1].trim();
        if parse_markdown_heading_line(next).is_some()
            || is_markdown_table_line(next)
            || is_markdown_list_item(next)
        {
            out.push(blocks[index].clone());
            index += 1;
            continue;
        }

        if let Some((word, rest)) = split_heading_continuation_word(body, next, &titles) {
            let heading = normalize_heading_markdown(&format!("{body} {word}"));
            if !heading.is_empty() {
                out.push(format!("{} {}", "#".repeat(level), heading));
            }
            let rest = normalize_spaces(&tighten_punctuation_spacing(rest.as_str()));
            if !rest.is_empty() {
                out.push(rest);
            }
            index += 2;
            continue;
        }

        out.push(blocks[index].clone());
        index += 1;
    }

    out.join("\n\n")
}

fn split_heading_continuation_word(
    heading_body: &str,
    next_block: &str,
    titles: &HashSet<String>,
) -> Option<(String, String)> {
    let heading = normalize_heading_markdown(heading_body);
    if !heading_can_take_word_continuation(heading.as_str()) {
        return None;
    }

    let mut parts = next_block.splitn(2, char::is_whitespace);
    let word = parts.next()?.trim_matches(|ch: char| !ch.is_alphanumeric());
    let rest = parts.next()?.trim();
    if word.is_empty() || rest.is_empty() {
        return None;
    }
    if !looks_like_heading_continuation_word(word) || !looks_like_prose_after_heading_word(rest) {
        return None;
    }
    let named_elsewhere = titles.contains(&title_key(&format!("{heading} {word}")));
    if !named_elsewhere && !ends_open(heading.as_str()) {
        return None;
    }

    Some((word.to_string(), rest.to_string()))
}

fn title_keys(text: &str, known_titles: &[String]) -> HashSet<String> {
    let mut in_fence = false;
    let short_lines = text.lines().filter(|line| {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            return false;
        }
        !in_fence && line.split_whitespace().count() <= 12
    });
    known_titles
        .iter()
        .map(String::as_str)
        .chain(short_lines)
        .map(title_key)
        .filter(|key| key.contains(' '))
        .collect()
}

fn heading_can_take_word_continuation(heading: &str) -> bool {
    if heading.is_empty() || heading.chars().count() > 70 {
        return false;
    }
    if matches!(
        heading.chars().last(),
        Some('.') | Some('!') | Some('?') | Some(';') | Some(':')
    ) {
        return false;
    }
    heading.split_whitespace().count() <= 5
        && (looks_numbered_heading(heading) || looks_loose_numbered_heading(heading))
}

fn ends_open(heading: &str) -> bool {
    heading.ends_with('-')
        || heading.rsplit(' ').next().is_some_and(|last| {
            matches!(
                last.to_ascii_lowercase().as_str(),
                "a" | "an"
                    | "and"
                    | "the"
                    | "of"
                    | "for"
                    | "to"
                    | "with"
                    | "in"
                    | "on"
                    | "e"
                    | "de"
            )
        })
}

fn looks_like_heading_continuation_word(word: &str) -> bool {
    if word.chars().count() > 24 || !word.chars().all(|ch| ch.is_alphabetic()) {
        return false;
    }
    let lower = word.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "a" | "an" | "and" | "as" | "if" | "in" | "it" | "of" | "on" | "or" | "the" | "this"
    ) {
        return false;
    }
    word.chars().next().is_some_and(|ch| ch.is_uppercase())
}

fn looks_like_prose_after_heading_word(rest: &str) -> bool {
    let first_alpha = rest.chars().find(|ch| ch.is_alphabetic());
    if first_alpha.is_some_and(|ch| ch.is_lowercase()) {
        return false;
    }
    let words = rest.split_whitespace().count();
    words >= 4
        && rest.chars().any(|ch| ch.is_lowercase())
        && parse_markdown_heading_line(rest).is_none()
        && !is_markdown_table_line(rest)
}

pub(crate) fn looks_heading_continuation_fragment(previous: &str, current: &str) -> bool {
    if previous.is_empty() || current.is_empty() {
        return false;
    }
    if previous.split_whitespace().count() > 10 || current.split_whitespace().count() > 4 {
        return false;
    }
    let Some(first_token) = current.split_whitespace().next() else {
        return false;
    };
    matches!(
        first_token.to_ascii_lowercase().as_str(),
        "and" | "&" | "e" | "de" | "da" | "do" | "dos" | "das" | "of" | "for" | "to"
    )
}

pub(crate) fn promote_bold_heading_leads(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        let Some((title, rest)) = split_leading_bold_heading(trimmed) else {
            out.push(raw_line.to_string());
            continue;
        };
        let normalized_title = normalize_heading_markdown(&title);
        let rest_starts_a_sentence = rest
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_none_or(char::is_uppercase);
        let numbered = looks_numbered_heading(normalized_title.as_str())
            || looks_loose_numbered_heading(normalized_title.as_str());
        if !rest_starts_a_sentence && !numbered {
            out.push(raw_line.to_string());
            continue;
        }

        if !is_promotable_bold_heading(normalized_title.as_str()) {
            out.push(raw_line.to_string());
            continue;
        }

        let level = inferred_markdown_heading_level(normalized_title.as_str());
        out.push(format!("{} {}", "#".repeat(level), normalized_title));
        out.push(String::new());

        let rest = rest.trim();
        if !rest.is_empty() {
            out.push(rest.to_string());
            out.push(String::new());
        }
    }

    collapse_markdown_blank_runs(&out.join("\n"))
}

pub(crate) fn compact_false_tabular_heading_runs(text: &str) -> String {
    let owned = markdown_blocks(text);
    let blocks: Vec<&str> = owned.iter().map(String::as_str).collect();
    if blocks.len() < 4 {
        return text.trim().to_string();
    }

    let mut out: Vec<String> = Vec::with_capacity(blocks.len());
    let mut index = 0usize;
    while index < blocks.len() {
        let Some((_, body)) = parse_markdown_heading_line(blocks[index]) else {
            out.push(blocks[index].to_string());
            index += 1;
            continue;
        };
        if !is_short_tabular_heading_label(body) {
            out.push(blocks[index].to_string());
            index += 1;
            continue;
        }

        let mut run_labels = vec![normalize_spaces(&strip_markdown_probe_chars(body))];
        let mut cursor = index + 1;
        while cursor < blocks.len() {
            let Some((_, next_body)) = parse_markdown_heading_line(blocks[cursor]) else {
                break;
            };
            if !is_short_tabular_heading_label(next_body) {
                break;
            }
            run_labels.push(normalize_spaces(&strip_markdown_probe_chars(next_body)));
            cursor += 1;
        }

        if run_labels.len() >= 3
            && blocks
                .get(cursor)
                .is_some_and(|block| block_looks_numeric_table_tail(block))
        {
            out.push(run_labels.join(" "));
            index = cursor;
            continue;
        }

        out.push(blocks[index].to_string());
        index += 1;
    }

    out.join("\n\n")
}

pub(crate) fn is_short_tabular_heading_label(text: &str) -> bool {
    let normalized = normalize_spaces(&strip_markdown_probe_chars(text));
    if normalized.is_empty() {
        return false;
    }
    if normalized.split_whitespace().count() > 2 || normalized.chars().count() > 12 {
        return false;
    }
    let mut saw_alpha = false;
    let mut saw_lower = false;
    for ch in normalized.chars() {
        if ch.is_alphabetic() {
            saw_alpha = true;
            if ch.is_lowercase() {
                saw_lower = true;
            }
        } else if !(ch.is_ascii_digit() || matches!(ch, ' ' | '/' | '-' | '&' | '(' | ')' | '.')) {
            return false;
        }
    }
    saw_alpha && !saw_lower
}

fn block_looks_numeric_table_tail(block: &str) -> bool {
    let trimmed = block.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with('|') {
        return true;
    }
    let numeric_tokens = trimmed
        .split_whitespace()
        .filter(|token| {
            let compact = token.trim_matches(|ch: char| {
                matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | ':')
            });
            !compact.is_empty()
                && compact.chars().any(|ch| ch.is_ascii_digit())
                && compact.chars().all(|ch| {
                    ch.is_ascii_digit()
                        || matches!(ch, '.' | ',' | '/' | '-' | '%' | '+' | '=' | '$' | 'R')
                })
        })
        .count();
    numeric_tokens >= 3
}
