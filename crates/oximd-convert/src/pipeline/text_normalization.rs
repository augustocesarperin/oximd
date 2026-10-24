pub(crate) fn squeeze_spaces(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if is_plain_spaced_ascii(trimmed) {
        return trimmed.to_string();
    }
    let mut normalized = String::with_capacity(trimmed.len());
    let mut last_was_space = false;
    for ch in trimmed.chars() {
        push_normalized_text_char(&mut normalized, &mut last_was_space, ch);
    }
    let kept = normalized.trim();
    if kept.len() != normalized.len() {
        normalized = kept.to_string();
    }
    normalized
}

pub(super) fn repair_spaced_apostrophe_suffixes(text: &str) -> String {
    let mut repaired = text.to_string();
    for apostrophe in ["'", "’", "‘", "ʼ", "`"] {
        for suffix in ["s", "t", "d", "m", "re", "ll", "ve"] {
            let from = format!(" {apostrophe} {suffix}");
            if repaired.contains(from.as_str()) {
                repaired = repaired.replace(from.as_str(), format!("'{suffix}").as_str());
            }
        }
    }
    repaired
}

pub(super) fn repair_bare_apostrophe_suffixes(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() < 2 {
        return text.to_string();
    }

    let mut repaired = Vec::with_capacity(tokens.len());
    let mut changed = false;
    let mut index = 0usize;
    while index < tokens.len() {
        if index + 1 < tokens.len() {
            let (prefix, core, suffix) = split_around_alphanumerics(tokens[index]);
            let (next_prefix, next_core, next_suffix) =
                split_around_alphanumerics(tokens[index + 1]);
            if suffix.is_empty()
                && next_prefix.is_empty()
                && !core.is_empty()
                && should_repair_bare_apostrophe_suffix(core, next_core)
            {
                repaired.push(format!("{prefix}{core}'{next_core}{next_suffix}"));
                changed = true;
                index += 2;
                continue;
            }
        }
        repaired.push(tokens[index].to_string());
        index += 1;
    }

    if changed {
        repaired.join(" ")
    } else {
        text.to_string()
    }
}

pub(super) fn should_repair_bare_apostrophe_suffix(left: &str, suffix: &str) -> bool {
    if suffix.is_empty()
        || !suffix.chars().all(|ch| ch.is_ascii_alphabetic())
        || !left.chars().all(|ch| ch.is_ascii_alphabetic())
    {
        return false;
    }

    let left_lower = left.to_ascii_lowercase();
    let suffix_lower = suffix.to_ascii_lowercase();
    match suffix_lower.as_str() {
        "m" => left_lower == "i",
        "re" | "ve" | "ll" | "d" => matches!(
            left_lower.as_str(),
            "i" | "you"
                | "we"
                | "they"
                | "there"
                | "here"
                | "what"
                | "who"
                | "that"
                | "he"
                | "she"
                | "it"
        ),
        "t" => matches!(
            left_lower.as_str(),
            "aren"
                | "can"
                | "couldn"
                | "didn"
                | "doesn"
                | "don"
                | "hadn"
                | "hasn"
                | "haven"
                | "isn"
                | "mustn"
                | "needn"
                | "shouldn"
                | "wasn"
                | "weren"
                | "won"
                | "wouldn"
        ),
        "s" => {
            matches!(
                left_lower.as_str(),
                "he" | "she"
                    | "it"
                    | "that"
                    | "there"
                    | "here"
                    | "what"
                    | "who"
                    | "how"
                    | "where"
                    | "let"
            ) || looks_like_possessive_proper_token(left)
        }
        _ => false,
    }
}

fn looks_like_possessive_proper_token(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    text.chars().count() >= 2
        && first.is_ascii_uppercase()
        && chars.any(|ch| ch.is_ascii_lowercase())
        && !text.chars().all(|ch| ch.is_ascii_uppercase())
}

fn split_around_alphanumerics(token: &str) -> (&str, &str, &str) {
    let mut start = 0usize;
    let mut end = token.len();

    for (index, ch) in token.char_indices() {
        if ch.is_ascii_alphanumeric() {
            start = index;
            break;
        }
    }

    for (index, ch) in token.char_indices().rev() {
        if ch.is_ascii_alphanumeric() {
            end = index + ch.len_utf8();
            break;
        }
    }

    if start >= end {
        return (token, "", "");
    }

    (&token[..start], &token[start..end], &token[end..])
}

fn is_plain_spaced_ascii(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii() && !(0x09..=0x0D).contains(&byte))
        && !text.contains("  ")
}

fn push_normalized_text_char(normalized: &mut String, last_was_space: &mut bool, ch: char) {
    if let Some(replacement) = oximd_core::control_char_text(ch) {
        for replacement_ch in replacement.chars() {
            push_normalized_text_char(normalized, last_was_space, replacement_ch);
        }
        return;
    }

    if ch.is_whitespace() {
        if !*last_was_space {
            normalized.push(' ');
            *last_was_space = true;
        }
    } else {
        normalized.push(ch);
        *last_was_space = false;
    }
}
