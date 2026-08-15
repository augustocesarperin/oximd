use super::*;

pub(super) fn compact_markdown_for_ai(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_code_fence = false;

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push(trimmed.to_string());
            continue;
        }
        if in_code_fence {
            out.push(line.to_string());
            continue;
        }
        if trimmed.is_empty() {
            let previous = out
                .iter()
                .rev()
                .find(|candidate| !candidate.trim().is_empty())
                .map(|candidate| candidate.trim());
            let next = lines
                .iter()
                .skip(index + 1)
                .map(|candidate| candidate.trim())
                .find(|candidate| !candidate.is_empty());
            if should_drop_compact_ai_blank(previous, next) {
                continue;
            }
            if !out
                .last()
                .is_some_and(|candidate| candidate.trim().is_empty())
            {
                out.push(String::new());
            }
            continue;
        }
        out.push(line.trim_end().to_string());
    }

    out.join("\n")
}

fn should_drop_compact_ai_blank(previous: Option<&str>, next: Option<&str>) -> bool {
    let (Some(previous), Some(next)) = (previous, next) else {
        return true;
    };
    (is_markdown_list_item(previous) && is_markdown_list_item(next))
        || (previous.ends_with(':') && is_markdown_list_item(next))
        || (is_markdown_table_line(previous) && is_markdown_table_line(next))
        || (is_markdown_heading_line(previous)
            && !next.starts_with("```")
            && !is_markdown_heading_line(next))
}

pub(super) fn is_markdown_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    MARKDOWN_LIST_RE.is_match(trimmed)
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
}

pub(super) fn is_markdown_bullet_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ")
}

pub(super) fn line_looks_like_sparse_prose_spacing(line: &str) -> bool {
    if line.contains('{')
        || line.contains('}')
        || line.contains("=>")
        || line.contains("->")
        || line.contains(":=")
    {
        return false;
    }
    line.contains("    ")
        && line.split_whitespace().count() >= 5
        && line.chars().any(|ch| ch.is_ascii_lowercase())
}

pub(super) fn is_markdown_table_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|') && trimmed.ends_with('|')
}

pub(super) fn is_markdown_heading_line(line: &str) -> bool {
    parse_markdown_heading_line(line.trim()).is_some()
}

pub(super) fn normalize_plain_markdown_lines(text: &str) -> String {
    let mut out = Vec::new();
    let mut in_code_fence = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }

        if !in_code_fence {
            if let Some(normalized) = normalize_fused_markdown_bullet_line(line) {
                out.push(normalized);
                continue;
            }
        }

        if in_code_fence
            || trimmed.is_empty()
            || trimmed.starts_with('|')
            || trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || is_markdown_bullet_list_item(trimmed)
            || (line_has_hard_code_signal_for_reflow(trimmed)
                && !line_looks_like_sparse_prose_spacing(trimmed))
        {
            out.push(line.to_string());
            continue;
        }

        out.push(normalize_spaces(&tighten_punctuation_spacing(line)));
    }

    out.join("\n")
}

fn normalize_fused_markdown_bullet_line(line: &str) -> Option<String> {
    let leading_len = line.len() - line.trim_start().len();
    let (leading, trimmed) = line.split_at(leading_len);
    let rest = trimmed.strip_prefix('-')?;
    if rest.is_empty()
        || rest.starts_with(char::is_whitespace)
        || rest.starts_with('-')
        || rest.starts_with('>')
    {
        return None;
    }
    let first = rest.chars().next()?;
    if !(first.is_ascii_alphanumeric() || first == '\'' || first == '"' || first == '`') {
        return None;
    }
    if line_has_hard_code_signal_for_reflow(trimmed)
        && !line_looks_like_sparse_prose_spacing(trimmed)
    {
        return None;
    }

    let body = normalize_spaces(&tighten_punctuation_spacing(rest));
    (!body.is_empty()).then(|| format!("{leading}- {body}"))
}

pub(super) fn normalize_fused_markdown_bullet_lines(text: &str) -> String {
    let mut changed = false;
    let mut in_code_fence = false;
    let lines = text
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("```") {
                in_code_fence = !in_code_fence;
                return line.to_string();
            }
            if in_code_fence {
                return line.to_string();
            }
            if let Some(normalized) = normalize_fused_markdown_bullet_line(line) {
                changed = true;
                normalized
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>();
    if changed {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

pub(super) fn cleanup_bookish_markdown_artifacts(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut after_page_marker = false;
    let mut index = 0usize;

    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        if FOOTER_PAGE_LABEL_RE.is_match(trimmed) {
            after_page_marker = true;
            index += 1;
            continue;
        }
        if is_isolated_front_matter_page_marker_line(trimmed) {
            after_page_marker = true;
            index += 1;
            continue;
        }

        if FRONT_MATTER_HEADER_PAGE_LINE_RE.is_match(trimmed) {
            after_page_marker = true;
            index += 1;
            continue;
        }

        if after_page_marker && trimmed.is_empty() {
            index += 1;
            continue;
        }

        if trimmed.is_empty() {
            if !out.last().is_some_and(|line: &String| line.is_empty()) {
                out.push(String::new());
            }
            index += 1;
            continue;
        }

        if after_page_marker && is_front_matter_running_header_line(trimmed) {
            index += 1;
            continue;
        }

        if let Some((next_index, compact)) =
            short_running_heading_fragment_run(lines.as_slice(), index)
        {
            if after_page_marker || has_recent_matching_heading(lines.as_slice(), index, &compact) {
                index = next_index;
                continue;
            }
        }

        if after_page_marker && is_short_running_heading_fragment(trimmed) {
            index += 1;
            continue;
        }

        if should_drop_duplicate_heading_fragment(lines.as_slice(), index) {
            index += 1;
            continue;
        }

        after_page_marker = false;

        if let Some((heading, body)) = split_decorative_heading_line(trimmed) {
            out.push(format!("# {heading}"));
            out.push(String::new());
            out.push(body);
            index += 1;
            continue;
        }

        let cleaned = strip_inline_front_matter_page_header(line);
        if cleaned.trim().is_empty() {
            after_page_marker = true;
            index += 1;
            continue;
        }

        out.push(cleaned);
        index += 1;
    }

    out.join("\n")
}

pub(super) fn is_isolated_front_matter_page_marker_line(line: &str) -> bool {
    let body = strip_markdown_probe_chars(line).trim().to_string();
    if body.is_empty() {
        return false;
    }
    if body.chars().all(|ch| ch.is_ascii_digit()) {
        return body.chars().count() <= 4;
    }
    looks_roman_page_label(body.as_str()) && body.chars().count() >= 2
}

pub(super) fn is_front_matter_running_header_line(line: &str) -> bool {
    let body = strip_markdown_probe_chars(line).trim().to_ascii_lowercase();
    matches!(
        body.as_str(),
        "preface" | "foreword" | "contents" | "acknowledgment" | "acknowledgments" | "index"
    )
}

fn strip_inline_front_matter_page_header(line: &str) -> String {
    let without_prefix = FRONT_MATTER_PAGE_HEADER_PREFIX_RE
        .replace(line, "")
        .to_string();
    let without_suffix = FRONT_MATTER_PAGE_HEADER_SUFFIX_RE
        .replace(without_prefix.as_str(), "")
        .to_string();
    if without_suffix == line {
        line.to_string()
    } else {
        without_suffix.trim().to_string()
    }
}

pub(super) fn collapse_sparse_markdown_fragment_runs(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut run: Vec<(String, String)> = Vec::new();
    let mut in_code_fence = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush_sparse_markdown_fragment_run(&mut out, &mut run, None);
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }

        if in_code_fence {
            flush_sparse_markdown_fragment_run(&mut out, &mut run, None);
            out.push(line.to_string());
            continue;
        }

        if trimmed.is_empty() {
            if run.is_empty() && !out.last().is_some_and(|candidate| candidate.is_empty()) {
                out.push(String::new());
            }
            continue;
        }

        if let Some(fragment) = sparse_markdown_fragment_text(trimmed) {
            run.push((line.to_string(), fragment));
            continue;
        }

        if flush_sparse_markdown_fragment_run(&mut out, &mut run, Some(trimmed)) {
            continue;
        }
        out.push(line.to_string());
    }

    let _ = flush_sparse_markdown_fragment_run(&mut out, &mut run, None);
    out.join("\n")
}

fn flush_sparse_markdown_fragment_run(
    out: &mut Vec<String>,
    run: &mut Vec<(String, String)>,
    next_line: Option<&str>,
) -> bool {
    if run.is_empty() {
        return false;
    }

    if run.len() == 1 {
        out.push(run.pop().map(|(original, _)| original).unwrap_or_default());
        return false;
    }

    let joined = normalize_spaces(
        &run.iter()
            .map(|(_, normalized)| normalized.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    );
    run.clear();

    if let Some(next_line) = next_line {
        if let Some(merged) = merge_plain_markdown_fragments(&joined, next_line) {
            out.push(merged);
            return true;
        }
    }

    out.push(joined);
    false
}

pub(super) fn merge_fragmented_plain_markdown_blocks(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut pending_blank = false;
    let mut in_code_fence = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            if pending_blank && !out.last().is_some_and(|line| line.is_empty()) {
                out.push(String::new());
            }
            pending_blank = false;
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }

        if trimmed.is_empty() {
            pending_blank = true;
            continue;
        }

        if !in_code_fence && pending_blank {
            if let Some(previous) = out.last_mut() {
                if let Some(merged) = merge_plain_markdown_fragments(previous, trimmed) {
                    *previous = merged;
                    pending_blank = false;
                    continue;
                }
            }
        }

        if pending_blank && !out.last().is_some_and(|line| line.is_empty()) {
            out.push(String::new());
        }
        pending_blank = false;
        out.push(line.to_string());
    }

    out.join("\n")
}

pub(super) fn is_short_running_heading_fragment(line: &str) -> bool {
    let Some((_, body)) = parse_markdown_heading_line(line) else {
        return false;
    };
    let normalized_owned = strip_markdown_probe_chars(body);
    let normalized = normalized_owned.trim();
    if normalized.is_empty() || normalized.chars().count() > 28 {
        return false;
    }

    let alpha_count = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .count();
    let uppercase_count = normalized
        .chars()
        .filter(|ch| ch.is_ascii_uppercase())
        .count();
    alpha_count > 0
        && uppercase_count * 10 >= alpha_count * 8
        && normalized.chars().all(|ch| {
            ch.is_ascii_uppercase() || ch.is_ascii_digit() || matches!(ch, ' ' | '.' | ':' | '-')
        })
}

fn should_drop_duplicate_heading_fragment(lines: &[&str], index: usize) -> bool {
    let Some((_, body)) = parse_markdown_heading_line(lines[index]) else {
        return false;
    };
    let normalized_owned = strip_markdown_probe_chars(body);
    let normalized = normalized_owned.trim();
    if normalized.is_empty() || normalized.chars().count() > 28 {
        return false;
    }

    let compact = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.len() < 4 {
        return false;
    }

    let mut lookahead = 0usize;
    for candidate in lines.iter().skip(index + 1) {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            continue;
        }
        lookahead += 1;
        if lookahead > 4 {
            break;
        }
        let Some((_, next_body)) = parse_markdown_heading_line(trimmed) else {
            continue;
        };
        let next_compact = strip_markdown_probe_chars(next_body)
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if next_compact.len() > compact.len() && next_compact.contains(compact.as_str()) {
            return true;
        }
    }

    false
}

fn split_decorative_heading_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    let matched = DECORATIVE_RULE_RE.find(trimmed)?;
    let heading = trimmed[..matched.start()].trim();
    let body = trimmed[matched.end()..]
        .trim_matches(|ch: char| matches!(ch, ' ' | '\t' | '─' | '-'))
        .trim();
    if heading.is_empty()
        || body.is_empty()
        || !body.chars().any(|ch| matches!(ch, '.' | '!' | '?'))
        || body.split_whitespace().count() < 8
    {
        return None;
    }

    let heading = normalize_spaces(heading);
    let body = normalize_spaces(body);
    (!heading.is_empty() && !body.is_empty()).then_some((heading, body))
}

fn short_running_heading_fragment_run(lines: &[&str], start: usize) -> Option<(usize, String)> {
    if start >= lines.len() || !is_short_running_heading_fragment(lines[start].trim()) {
        return None;
    }

    let mut cursor = start;
    let mut fragments = Vec::new();

    while cursor < lines.len() {
        let trimmed = lines[cursor].trim();
        if trimmed.is_empty() {
            cursor += 1;
            continue;
        }
        if !is_short_running_heading_fragment(trimmed) {
            break;
        }
        if let Some((_, body)) = parse_markdown_heading_line(trimmed) {
            let compact = compact_markdown_probe_text(body);
            if !compact.is_empty() {
                fragments.push(compact);
            }
        }
        cursor += 1;
    }

    if fragments.is_empty() {
        return None;
    }

    let compact = fragments.join("");
    (compact.len() >= 4).then_some((cursor, compact))
}

fn has_recent_matching_heading(lines: &[&str], index: usize, compact: &str) -> bool {
    if compact.len() < 4 || index == 0 {
        return false;
    }

    let start = index.saturating_sub(400);
    let mut heading_hits = 0usize;
    for candidate in lines[start..index].iter().rev() {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((_, body)) = parse_markdown_heading_line(trimmed) else {
            continue;
        };
        heading_hits += 1;
        if heading_hits > 20 {
            break;
        }

        let candidate_compact = compact_markdown_probe_text(body);
        if candidate_compact.len() < 4 {
            continue;
        }
        if candidate_compact == compact
            || candidate_compact.contains(compact)
            || compact.contains(candidate_compact.as_str())
        {
            return true;
        }
    }

    false
}

fn compact_markdown_probe_text(text: &str) -> String {
    strip_markdown_probe_chars(text)
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

pub(super) fn sparse_markdown_fragment_text(line: &str) -> Option<String> {
    short_bold_markdown_fragment_text(line).or_else(|| false_markdown_heading_fragment_text(line))
}

fn short_bold_markdown_fragment_text(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("**") || !trimmed.ends_with("**") {
        return None;
    }

    let normalized = normalize_spaces(&strip_markdown_probe_chars(trimmed));
    sparse_fragment_text_is_compactable(&normalized).then_some(normalized)
}

fn false_markdown_heading_fragment_text(line: &str) -> Option<String> {
    let (_, body) = parse_markdown_heading_line(line.trim())?;

    let normalized = normalize_spaces(&strip_markdown_probe_chars(body));
    if !sparse_fragment_text_is_compactable(&normalized) {
        return None;
    }

    let upper = normalized
        .chars()
        .filter(|ch| ch.is_ascii_uppercase())
        .count();
    let alpha = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .count();
    let sqlish = normalized.contains("NOT NULL")
        || normalized.contains("DOUBLE PRECISION")
        || normalized.contains("VARCHAR")
        || normalized.contains("CHAR")
        || normalized.contains("INTEGER")
        || normalized.contains("BOOLEAN")
        || normalized.contains("PRIMARY KEY")
        || normalized.contains("FOREIGN KEY");
    let codeish = line_has_hard_code_signal_for_reflow(normalized.as_str())
        || normalized.contains('/')
        || normalized.contains('\\')
        || normalized.contains('_')
        || normalized.contains("::")
        || normalized.contains("->")
        || normalized.contains("//")
        || normalized.ends_with(',')
        || normalized.ends_with(';')
        || normalized.ends_with(')')
        || normalized.ends_with('}');
    let uppercase_heavy = alpha >= 4 && upper * 100 >= alpha * 55;

    (sqlish || codeish || uppercase_heavy).then_some(normalized)
}

fn sparse_fragment_text_is_compactable(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let word_count = trimmed.split_whitespace().count();
    let char_count = trimmed.chars().count();
    (1..=8).contains(&word_count)
        && char_count <= 64
        && !trimmed.chars().any(|ch| matches!(ch, '.' | '!' | '?'))
}

pub(super) fn merge_plain_markdown_fragments(previous: &str, current: &str) -> Option<String> {
    let previous = previous.trim();
    let current = current.trim();
    if previous.is_empty()
        || current.is_empty()
        || is_markdown_horizontal_rule(previous)
        || is_markdown_horizontal_rule(current)
        || !is_plain_markdown_reflow_candidate(previous)
        || !is_plain_markdown_reflow_candidate(current)
        || plain_markdown_code_fragment_boundary(previous)
        || plain_markdown_code_fragment_boundary(current)
        || plain_markdown_front_matter_label_boundary(current)
    {
        return None;
    }

    let previous_len = previous.chars().count();
    let current_len = current.chars().count();
    if let Some(merged) = merge_split_word_across_markdown_break(previous, current) {
        return Some(merged);
    }
    if previous_len + current_len > 1200 {
        return None;
    }

    let current_starts_continuation = current.chars().next().is_some_and(|ch| {
        ch.is_ascii_lowercase() || matches!(ch, '$' | '#' | '\'' | '"' | ')' | ',')
    });
    let previous_open = previous
        .chars()
        .last()
        .is_some_and(|ch| !matches!(ch, '.' | '!' | '?' | ';' | ':'));
    (previous_open && current_starts_continuation || previous.ends_with(','))
        .then(|| normalize_spaces(&format!("{previous} {current}")))
}

fn plain_markdown_front_matter_label_boundary(line: &str) -> bool {
    let Some((label, _rest)) = split_leading_bold_heading(line.trim()) else {
        return false;
    };
    let normalized = normalize_spaces(&strip_markdown_probe_chars(&label)).to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "about the book" | "about the author" | "about the authors" | "summary content list"
    )
}

fn plain_markdown_code_fragment_boundary(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 180 {
        return false;
    }
    markdown_import_literal_run(trimmed)
        || short_spaced_dotted_call_fragment(trimmed)
        || short_raw_literal_or_assignment_fragment(trimmed)
}

fn markdown_import_literal_run(line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    !tokens.is_empty()
        && tokens.len() <= 12
        && tokens
            .iter()
            .all(|token| markdown_import_literal_token(token.trim_matches(',')))
}

fn markdown_import_literal_token(token: &str) -> bool {
    let Some(inner) = token.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return false;
    };
    !inner.is_empty()
        && inner
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.'))
}

pub(super) fn short_spaced_dotted_call_fragment(line: &str) -> bool {
    if line.split_whitespace().count() > 8 || !line.contains('.') || !line.contains('(') {
        return false;
    }
    let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
    DOTTED_CALL_RE.is_match(compact.as_str())
}

pub(super) fn short_raw_literal_or_assignment_fragment(line: &str) -> bool {
    line.split_whitespace().count() <= 8
        && (line.contains(":=")
            || line.contains('`')
            || line.starts_with(')')
            || line.starts_with('}'))
}

fn merge_split_word_across_markdown_break(previous: &str, current: &str) -> Option<String> {
    let previous_token = trailing_alpha_token(previous)?;
    if previous_token.len() > 3 || fused_alpha_boundary_stopword(previous_token) {
        return None;
    }
    let current_token = leading_alpha_token(current)?;
    if current_token.len() < 2 {
        return None;
    }
    let previous_last = previous.chars().last()?;
    let current_first = current.chars().next()?;
    if !previous_last.is_ascii_lowercase() || !current_first.is_ascii_lowercase() {
        return None;
    }

    let combined = format!("{previous_token}{current_token}").to_ascii_lowercase();
    if combined.len() < 4 || fused_alpha_boundary_stopword(combined.as_str()) {
        return None;
    }

    let split_at = previous.len() - previous_token.len();
    if previous[..split_at]
        .chars()
        .last()
        .is_some_and(|ch| matches!(ch, '\'' | '’' | '`'))
    {
        return None;
    }
    let mut merged = String::with_capacity(previous.len() + current.len());
    merged.push_str(previous[..split_at].trim_end());
    if !merged.is_empty() && !merged.ends_with(char::is_whitespace) {
        merged.push(' ');
    }
    merged.push_str(previous_token);
    merged.push_str(current);
    Some(normalize_spaces(&tighten_punctuation_spacing(
        merged.as_str(),
    )))
}

fn trailing_alpha_token(text: &str) -> Option<&str> {
    let trimmed = text.trim_end();
    let start = trimmed
        .char_indices()
        .rev()
        .find_map(|(index, ch)| (!ch.is_ascii_alphabetic()).then_some(index + ch.len_utf8()))
        .unwrap_or(0);
    let token = &trimmed[start..];
    (!token.is_empty() && token.chars().all(|ch| ch.is_ascii_alphabetic())).then_some(token)
}

fn leading_alpha_token(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    let end = trimmed
        .char_indices()
        .find_map(|(index, ch)| (!ch.is_ascii_alphabetic()).then_some(index))
        .unwrap_or(trimmed.len());
    let token = &trimmed[..end];
    (!token.is_empty() && token.chars().all(|ch| ch.is_ascii_alphabetic())).then_some(token)
}

pub(super) fn is_plain_markdown_reflow_candidate(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || is_markdown_horizontal_rule(trimmed)
        || trimmed.starts_with('#')
        || trimmed.starts_with('|')
        || trimmed.starts_with('>')
        || trimmed.starts_with("```")
        || trimmed.starts_with("![")
        || trimmed.starts_with("[Image")
        || trimmed.starts_with("*Page ")
        || MARKDOWN_LIST_RE.is_match(trimmed)
        || STRUCT_LIST_RE.is_match(trimmed)
        || line_has_hard_code_signal_for_reflow(trimmed)
        || plain_markdown_code_fragment_boundary(trimmed)
    {
        return false;
    }

    if trimmed.starts_with("**") && trimmed.contains("**") {
        let Some((_, rest)) = split_leading_bold_heading(trimmed) else {
            return false;
        };
        if rest.trim().is_empty() {
            return false;
        }
    }

    true
}

fn is_markdown_horizontal_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact.len() >= 3
        && compact
            .chars()
            .all(|ch| matches!(ch, '-' | '_' | '*' | '─' | '–' | '—'))
}

pub(super) fn line_has_hard_code_signal_for_reflow(line: &str) -> bool {
    (CODE_PROMPT_RE.is_match(line) && !prompt_marker_looks_like_plain_prose(line))
        || starts_with_code_keyword(line)
        || line.starts_with("package ")
        || line.starts_with("import ")
        || line.starts_with("func ")
        || line.starts_with("fn ")
        || line.starts_with("let ")
        || line.starts_with("use ")
        || line.starts_with("impl ")
        || line.starts_with("pub ")
        || line.starts_with("def ")
        || line.starts_with("class ")
        || line.contains('{')
        || line.contains('}')
        || line.ends_with(';')
        || line.contains("::")
        || line.contains(":=")
        || line.contains("=>")
        || DOTTED_CALL_RE.is_match(line)
}

fn prompt_marker_looks_like_plain_prose(line: &str) -> bool {
    let trimmed = line.trim_start();
    let Some(rest) = trimmed.strip_prefix('$') else {
        return false;
    };

    let rest = rest.trim_start();
    let word_count = rest.split_whitespace().count();
    let first = rest.split_whitespace().next().unwrap_or_default();
    rest.contains(',')
        && word_count >= 4
        && first.chars().filter(|ch| ch.is_ascii_alphabetic()).count() <= 2
}

pub(super) fn sanitize_c1_control_text(text: &str) -> String {
    if !text.chars().any(|ch| matches!(ch as u32, 0x80..=0x9F)) {
        return text.to_string();
    }

    let mut sanitized = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(replacement) = c1_control_text_replacement(ch) {
            sanitized.push_str(replacement);
        } else {
            sanitized.push(ch);
        }
    }
    sanitized
}

fn c1_control_text_replacement(ch: char) -> Option<&'static str> {
    match ch as u32 {
        0x81 => Some(" "),
        0x83 | 0x85 => Some("..."),
        0x84 | 0x97 => Some("\u{2014}"),
        0x96 => Some("\u{2013}"),
        0x8B => Some("<"),
        0x8D | 0x8E | 0x93 | 0x94 => Some("\""),
        0x90..=0x92 => Some("'"),
        0x95 => Some("-"),
        0x9B => Some(">"),
        0x80..=0x9F => Some(" "),
        _ => None,
    }
}

pub(super) fn unwrap_plain_hard_break_runs(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut buf: Vec<String> = Vec::new();
    let mut in_code_fence = false;

    let flush = |out: &mut Vec<String>, buf: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        if buf.len() == 1 {
            out.push(buf.pop().unwrap_or_default());
        } else {
            out.push(normalize_spaces(&buf.join(" ")));
            buf.clear();
        }
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush(&mut out, &mut buf);
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }
        if in_code_fence || trimmed.is_empty() || !is_plain_markdown_reflow_candidate(trimmed) {
            flush(&mut out, &mut buf);
            out.push(line.to_string());
            continue;
        }
        buf.push(trimmed.to_string());
    }

    flush(&mut out, &mut buf);
    out.join("\n")
}
