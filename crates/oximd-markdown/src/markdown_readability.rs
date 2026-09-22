use super::code_fences::remove_empty_code_fence_blocks;
use super::{
    collapse_markdown_blank_runs, is_markdown_bullet_list_item, is_markdown_heading_line,
    is_markdown_table_line, line_has_hard_code_signal_for_reflow,
    line_looks_like_sparse_prose_spacing, looks_like_heading_line, normalize_heading_markdown,
    normalize_spaces, normalize_table_cell_spacing, split_leading_bold_heading,
    strip_markdown_probe_chars, tighten_punctuation_spacing,
};

pub(crate) fn polish_markdown_for_ai_readability(text: &str) -> String {
    let text = remove_empty_code_fence_blocks(text);
    let text = promote_inline_bold_title_block(text.as_str());
    repair_non_code_readability_artifacts(text.as_str())
}

fn promote_inline_bold_title_block(text: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(ToString::to_string).collect();
    let Some(first_index) = lines.iter().position(|line| !line.trim().is_empty()) else {
        return text.to_string();
    };
    if first_index > 2 {
        return text.to_string();
    }

    let first = lines[first_index].trim();
    if first.starts_with('#') {
        return text.to_string();
    }
    let Some((title, rest)) = split_leading_bold_heading(first) else {
        return text.to_string();
    };
    let Some((before, subtitle, after)) = split_first_inline_bold_segment(rest) else {
        return text.to_string();
    };

    let title = normalize_heading_markdown(&title);
    let subtitle = normalize_heading_markdown(&subtitle);
    let before = before.trim();
    let after = after.trim();
    if !looks_like_document_title(title.as_str())
        || !looks_like_heading_line(subtitle.as_str())
        || before.split_whitespace().count() < 8
    {
        return text.to_string();
    }

    let mut intro = before.to_string();
    if !after.is_empty() && after.chars().count() <= 60 {
        if !intro.ends_with(char::is_whitespace) {
            intro.push(' ');
        }
        intro.push_str(after);
    }
    let intro = normalize_spaces(intro.as_str());

    let mut replacement = vec![format!("# {title}"), String::new()];
    if !intro.is_empty() {
        replacement.push(intro);
        replacement.push(String::new());
    }
    replacement.push(format!("## {subtitle}"));

    lines.splice(first_index..=first_index, replacement);
    collapse_markdown_blank_runs(&lines.join("\n"))
}

fn split_first_inline_bold_segment(line: &str) -> Option<(&str, String, &str)> {
    let start = line.find("**")?;
    let after_open = &line[start + 2..];
    let end = after_open.find("**")?;
    let title = after_open[..end].trim();
    if title.is_empty() {
        return None;
    }
    let before = &line[..start];
    let after = &after_open[end + 2..];
    Some((before, strip_markdown_probe_chars(title), after))
}

fn looks_like_document_title(title: &str) -> bool {
    let words = title.split_whitespace().count();
    (1..=8).contains(&words)
        && title.chars().count() <= 80
        && !matches!(
            title.chars().last(),
            Some('.') | Some('!') | Some('?') | Some(';')
        )
}

fn repair_non_code_readability_artifacts(text: &str) -> String {
    super::code_fences::map_prose_lines(text, |line| {
        std::borrow::Cow::Owned(repair_readability_artifacts_line(line))
    })
}

fn repair_readability_artifacts_line(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.is_empty() || is_markdown_heading_line(trimmed) {
        return line.to_string();
    }
    if is_markdown_table_line(trimmed) {
        return repair_existing_markdown_table_line(line);
    }
    if is_markdown_bullet_list_item(trimmed) {
        return repair_bullet_list_prose_line(line);
    }
    if line_has_hard_code_signal_for_reflow(trimmed)
        && !line_looks_like_sparse_prose_spacing(trimmed)
    {
        return line.to_string();
    }

    crate::tidy_prose_spacing(line.to_string())
}

fn repair_bullet_list_prose_line(line: &str) -> String {
    let leading_len = line.len() - line.trim_start().len();
    let (leading, trimmed) = line.split_at(leading_len);
    let Some(marker) = trimmed.chars().next() else {
        return line.to_string();
    };
    let body = trimmed[marker.len_utf8()..].trim_start();
    if body.is_empty()
        || (line_has_hard_code_signal_for_reflow(body)
            && !line_looks_like_sparse_prose_spacing(body))
    {
        return line.to_string();
    }

    if body.contains('`') {
        return line.to_string();
    }
    let (task, body) = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .find_map(|task| body.strip_prefix(task).map(|rest| (*task, rest)))
        .unwrap_or(("", body));
    let body = normalize_spaces(&tighten_punctuation_spacing(body));
    format!("{leading}{marker} {task}{body}")
}

fn unescaped_pipe_cells(row: &str) -> Vec<&str> {
    let mut cells = Vec::new();
    let mut start = 0;
    let mut escaped = false;
    for (index, ch) in row.char_indices() {
        if ch == '|' && !escaped {
            cells.push(&row[start..index]);
            start = index + 1;
        }
        escaped = ch == '\\' && !escaped;
    }
    cells.push(&row[start..]);
    cells
}

fn repair_existing_markdown_table_line(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed
        .chars()
        .all(|ch| matches!(ch, '|' | ':' | '-' | ' '))
    {
        return line.to_string();
    }

    let leading_pipe = trimmed.starts_with('|');
    let trailing_pipe = trimmed.ends_with('|');
    let core = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let core = core.strip_suffix('|').unwrap_or(core);
    let cells: Vec<String> = unescaped_pipe_cells(core)
        .into_iter()
        .map(|cell| {
            normalize_table_cell_spacing(
                normalize_spaces(&tighten_punctuation_spacing(cell.trim())).as_str(),
            )
        })
        .collect();

    let mut repaired = String::new();
    if leading_pipe {
        repaired.push('|');
    }
    for (index, cell) in cells.iter().enumerate() {
        if index > 0 {
            repaired.push('|');
        }
        repaired.push(' ');
        repaired.push_str(cell);
        repaired.push(' ');
    }
    if trailing_pipe {
        repaired.push('|');
    }
    repaired
}
