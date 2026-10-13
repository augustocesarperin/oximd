use super::code_fences::remove_empty_code_fence_blocks;
use super::{
    is_markdown_bullet_list_item, is_markdown_heading_line, is_markdown_table_line,
    line_has_hard_code_signal_for_reflow, line_looks_like_sparse_prose_spacing, normalize_spaces,
    normalize_table_cell_spacing, tighten_punctuation_spacing,
};

pub(crate) fn polish_markdown_for_ai_readability(text: &str) -> String {
    let text = remove_empty_code_fence_blocks(text);
    repair_non_code_readability_artifacts(text.as_str())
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
