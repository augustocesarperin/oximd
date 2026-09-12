use super::*;

pub(in crate::pipeline) fn page_may_contain_semantic_two_column_table(
    page: &[StructuredBlockRecord],
) -> bool {
    let mut label_count = 0usize;
    let mut description_count = 0usize;

    for block in page {
        let Some((x0, y0, x1, y1)) = block.bbox else {
            continue;
        };
        if block.table_grid.is_some() || x1 <= x0 || y1 < y0 || block.raw_lines.len() > 5 {
            continue;
        }
        let text = normalize_spaces(block.text.as_str());
        if text.is_empty() || text.chars().count() > 220 {
            continue;
        }
        let is_label = semantic_two_column_label_cell(text.as_str());
        let is_description = semantic_two_column_description_cell(text.as_str());
        if !is_label && !is_description {
            continue;
        }
        label_count += usize::from(is_label);
        description_count += usize::from(is_description);
        if label_count >= 3 && description_count >= 3 {
            return true;
        }
    }

    false
}

fn semantic_two_column_label_cell(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let words = normalized.split_whitespace().count();
    !normalized.is_empty()
        && words <= 9
        && normalized.chars().count() <= 96
        && normalized.chars().any(|ch| ch.is_alphabetic())
        && !looks_like_sentence_native(normalized.as_str())
}

fn semantic_two_column_description_cell(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty()
        || STRUCT_URLISH_RE.is_match(normalized.as_str())
        || starts_with_list_marker(normalized.as_str())
        || normalized.contains('|')
    {
        return false;
    }
    normalized.split_whitespace().count() >= 4
        || normalized.chars().count() >= 36
        || looks_like_sentence_native(normalized.as_str())
}

pub(in crate::pipeline) fn block_lines(block: &StructuredBlockRecord) -> Vec<String> {
    if !block.raw_lines.is_empty() {
        block
            .raw_lines
            .iter()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect()
    } else {
        block
            .text
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect()
    }
}

pub(in crate::pipeline) fn rebuild_plain_block_text(
    block: &StructuredBlockRecord,
    text: String,
) -> StructuredBlockRecord {
    let size = block.line_sizes.first().copied().unwrap_or(10.0);
    let lines: Vec<String> = text
        .lines()
        .map(normalize_spaces)
        .filter(|line| !line.is_empty())
        .collect();
    StructuredBlockRecord {
        index: block.index,
        text: lines.join("\n"),
        raw_lines: lines.clone(),
        line_sizes: vec![size; lines.len()],
        lines: lines
            .iter()
            .map(|line| StructuredLineRecord {
                text: line.clone(),
                spans: vec![StructuredSpanRecord {
                    text: line.clone(),
                    size,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    is_math: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        bbox: block.bbox,
        table_grid: None,
        table_type: None,
        table_score: block.table_score,
        semantic_role: None,
    }
}

pub(in crate::pipeline) fn normalize_table_grid_row_labels(
    mut grid: Vec<Vec<String>>,
) -> Vec<Vec<String>> {
    for row in &mut grid {
        if let Some(label) = row.first_mut() {
            *label = normalize_positioned_table_row_label(label.as_str());
        }
    }
    grid
}

pub(in crate::pipeline) fn normalize_positioned_table_grid(
    mut grid: Vec<Vec<String>>,
) -> Vec<Vec<String>> {
    for row in &mut grid {
        for cell in row {
            *cell = repair_split_table_cell_words(cell.as_str());
        }
    }
    grid
}

pub(in crate::pipeline) fn repair_split_table_cell_words(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return String::new();
    }

    if tokens.len() == 2 && looks_like_split_titlecase_table_token(tokens[0], tokens[1]) {
        return format!("{}{}", tokens[0], tokens[1]);
    }

    tokens.join(" ")
}

pub(in crate::pipeline) fn looks_like_split_titlecase_table_token(left: &str, right: &str) -> bool {
    if !(2..=12).contains(&left.chars().count()) || right.chars().count() != 1 {
        return false;
    }

    let mut left_chars = left.chars();
    let Some(first) = left_chars.next() else {
        return false;
    };

    first.is_ascii_uppercase()
        && left_chars.all(|ch| ch.is_ascii_lowercase())
        && right.chars().all(|ch| ch.is_ascii_lowercase())
}

pub(in crate::pipeline) fn normalize_positioned_table_row_label(label: &str) -> String {
    let normalized = normalize_spaces(label);
    if normalized.is_empty() {
        return normalized;
    }

    let filtered_tokens: Vec<&str> = normalized
        .split_whitespace()
        .filter(|token| !matches!(*token, "`" | "´" | "’"))
        .collect();
    let normalized = filtered_tokens.join(" ");
    let normalized = LABEL_PAREN_GAP_RE
        .replace_all(normalized.as_str(), "($1)($2)")
        .to_string();
    let normalized = LABEL_DASH_JOIN_RE
        .replace_all(normalized.as_str(), " - $1")
        .to_string();
    normalize_spaces(normalized.as_str())
}

pub(in crate::pipeline) fn looks_sticky_numeric_cell(text: &str) -> bool {
    let trimmed = text
        .trim()
        .trim_matches(|ch| matches!(ch, '(' | ')' | '[' | ']'));
    if trimmed.is_empty() || trimmed.chars().any(|ch| ch.is_alphabetic()) {
        return false;
    }
    let mut chars = trimmed.chars();
    let first = chars.next().unwrap();
    let rest = if matches!(first, '+' | '-' | '$' | '€' | '£') {
        chars.as_str()
    } else {
        trimmed
    };
    let mut saw_digit = false;
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            continue;
        }
        if !matches!(ch, '.' | ',' | '%' | ':' | '/' | '-') {
            return false;
        }
    }
    saw_digit
}

pub(in crate::pipeline) fn looks_table_like_numeric_row(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || contains_explicit_latex(trimmed) || trimmed.contains('=') {
        return false;
    }
    let cells: Vec<&str> = TABLE_SPLIT_RE
        .split(trimmed)
        .map(str::trim)
        .filter(|cell| !cell.is_empty())
        .collect();
    if cells.len() < 3 {
        return false;
    }

    let numeric_cells = cells
        .iter()
        .filter(|cell| looks_sticky_numeric_cell(cell) || matches!(**cell, "-" | "—" | "–"))
        .count();
    let alpha_cells = cells
        .iter()
        .filter(|cell| cell.chars().any(|ch| ch.is_alphabetic()))
        .count();
    let formulaish_cells = cells
        .iter()
        .filter(|cell| looks_formula_fragment_cell(cell))
        .count();

    numeric_cells >= 2 && alpha_cells >= 1 && formulaish_cells == 0
}

pub(in crate::pipeline) fn reindex_page_blocks(
    mut page: StructuredPageRecord,
) -> StructuredPageRecord {
    for (index, block) in page.iter_mut().enumerate() {
        block.index = index;
    }
    page
}

pub(in crate::pipeline) fn normalize_structural_table_metadata_in_place(
    pages: &mut [StructuredPageRecord],
) {
    for page in pages {
        normalize_structural_table_metadata_for_page_in_place(page);
    }
}

pub(in crate::pipeline) fn normalize_structural_table_metadata_for_page(
    mut page: StructuredPageRecord,
) -> StructuredPageRecord {
    normalize_structural_table_metadata_for_page_in_place(&mut page);
    page
}

pub(in crate::pipeline) fn normalize_structural_table_metadata_for_page_in_place(
    page: &mut StructuredPageRecord,
) {
    for block in page {
        if block
            .table_grid
            .as_ref()
            .is_some_and(|grid| !grid.is_empty())
        {
            block.semantic_role = Some("table".to_string());
            if block.table_score <= 0.0 {
                block.table_score = 0.5;
            }
        }
    }
}
