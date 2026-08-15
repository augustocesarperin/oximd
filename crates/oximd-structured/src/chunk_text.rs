use super::*;

pub(super) fn clean_ai_rag_text(kind: &str, section_path: &[String], text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match kind {
        "table" | "code" => trimmed.to_string(),
        "list" => clean_ai_rag_list_text(trimmed),
        _ => clean_ai_rag_prose_text(trimmed, section_path),
    }
}

fn clean_ai_rag_list_text(text: &str) -> String {
    let mut items = Vec::new();
    for line in text.lines() {
        let normalized = normalize_inline_whitespace(line);
        if normalized.is_empty() {
            continue;
        }
        if items
            .last()
            .is_some_and(|last: &String| *last == normalized && normalized.len() > 12)
        {
            continue;
        }
        items.push(normalized);
    }
    items.join("\n")
}

fn clean_ai_rag_prose_text(text: &str, section_path: &[String]) -> String {
    let mut paragraphs = Vec::new();
    let mut current_lines = Vec::new();

    for line in text.lines() {
        let normalized = normalize_inline_whitespace(line);
        if normalized.is_empty() {
            if !current_lines.is_empty() {
                paragraphs.push(current_lines.join(" "));
                current_lines.clear();
            }
            continue;
        }
        current_lines.push(normalized);
    }
    if !current_lines.is_empty() {
        paragraphs.push(current_lines.join(" "));
    }

    if let Some(section_title) = section_path.last() {
        if paragraphs.len() > 1 && same_normalized_text(paragraphs[0].as_str(), section_title) {
            paragraphs.remove(0);
        }
    }

    let mut compact = Vec::new();
    for paragraph in paragraphs {
        if compact
            .last()
            .is_some_and(|last: &String| *last == paragraph && paragraph.len() > 24)
        {
            continue;
        }
        compact.push(paragraph);
    }

    compact.join("\n\n")
}

fn normalize_inline_whitespace(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut last_was_space = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !last_was_space {
                normalized.push(' ');
                last_was_space = true;
            }
        } else {
            normalized.push(ch);
            last_was_space = false;
        }
    }
    normalized
}

fn same_normalized_text(left: &str, right: &str) -> bool {
    normalize_inline_whitespace(left).to_lowercase()
        == normalize_inline_whitespace(right).to_lowercase()
}

pub(super) fn build_textual_chunk_pieces(
    block: &StructuredBlockOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<BlockChunkPiece> {
    let heading_path = block_heading_path(block);
    let kind = block_group_kind(block).to_string();
    let text = block_text_for_chunk(block);
    if text.is_empty() {
        return Vec::new();
    }

    let piece = |text: String, markdown: String| BlockChunkPiece {
        block_id: block.id.clone(),
        page: block.page,
        kind: kind.clone(),
        heading_path: heading_path.clone(),
        text,
        markdown,
        heading_source: block.heading_source.clone(),
        bbox: block.bbox.clone(),
    };
    if block.kind == "heading" || text_within_chunk_budget(&text, chunk_max_chars, chunk_max_tokens)
    {
        return vec![piece(text.clone(), block_markdown_for_chunk(block))];
    }

    let segments = if block.kind == "list" {
        split_list_text_for_budget(block, chunk_max_chars, chunk_max_tokens)
    } else {
        split_plain_text_for_budget(&text, chunk_max_chars, chunk_max_tokens)
    };

    segments
        .into_iter()
        .filter(|segment| !segment.trim().is_empty())
        .map(|segment| piece(segment.clone(), segment))
        .collect()
}

fn split_list_text_for_budget(
    block: &StructuredBlockOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<String> {
    let mut units: Vec<String> = block
        .lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    if units.is_empty() {
        units = block_text_for_chunk(block)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
    }
    pack_units_into_segments(units, "\n", chunk_max_chars, chunk_max_tokens)
}

fn split_plain_text_for_budget(
    text: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<String> {
    let sentence_units = sentence_like_units(text);
    if sentence_units.len() > 1 {
        return pack_units_into_segments(sentence_units, " ", chunk_max_chars, chunk_max_tokens);
    }

    let word_units: Vec<String> = text
        .split_whitespace()
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    if word_units.is_empty() {
        return vec![text.trim().to_string()];
    }
    pack_units_into_segments(word_units, " ", chunk_max_chars, chunk_max_tokens)
}

fn sentence_like_units(text: &str) -> Vec<String> {
    let mut units = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        current.push(*ch);
        let next = chars.get(idx + 1);
        let boundary = matches!(ch, '.' | '!' | '?' | ';' | ':')
            && next.is_none_or(|next| next.is_whitespace());
        if boundary {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                units.push(trimmed.to_string());
            }
            current.clear();
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        units.push(trimmed.to_string());
    }
    units
}

fn pack_units_into_segments(
    units: Vec<String>,
    separator: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();

    for unit in units {
        let candidate = if current.is_empty() {
            unit.clone()
        } else {
            format!("{current}{separator}{unit}")
        };

        if !current.is_empty()
            && !text_within_chunk_budget(&candidate, chunk_max_chars, chunk_max_tokens)
        {
            segments.push(current);
            current = unit;
        } else {
            current = candidate;
        }
    }

    if !current.is_empty() {
        segments.push(current);
    }
    if segments.is_empty() {
        vec![String::new()]
    } else {
        segments
    }
}

pub(super) fn split_table_grid_for_budget(
    grid: &[Vec<String>],
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<Vec<Vec<String>>> {
    if grid.is_empty() {
        return Vec::new();
    }
    if grid.len() == 1 {
        return vec![grid.to_vec()];
    }
    let full_table_text = table_text_from_grid(grid);
    if text_within_chunk_budget(&full_table_text, chunk_max_chars, chunk_max_tokens) {
        return vec![grid.to_vec()];
    }

    let header = grid[0].clone();
    let data_rows = &grid[1..];
    let header_text = table_text_from_grid(std::slice::from_ref(&header));
    let header_fits = text_within_chunk_budget(&header_text, chunk_max_chars, chunk_max_tokens);
    let mut groups: Vec<Vec<Vec<String>>> = Vec::new();
    let mut current: Vec<Vec<String>> = if header_fits {
        vec![header.clone()]
    } else {
        Vec::new()
    };

    for row in data_rows {
        let row_owned = row.clone();
        let mut candidate = current.clone();
        candidate.push(row_owned.clone());
        let candidate_text = table_text_from_grid(candidate.as_slice());
        if text_within_chunk_budget(&candidate_text, chunk_max_chars, chunk_max_tokens) {
            current = candidate;
            continue;
        }

        let current_has_data = current.len() > usize::from(header_fits);
        if current_has_data {
            groups.push(current);
        }

        let mut fresh = if header_fits {
            vec![header.clone(), row_owned.clone()]
        } else {
            vec![row_owned.clone()]
        };
        let fresh_text = table_text_from_grid(fresh.as_slice());
        if !text_within_chunk_budget(&fresh_text, chunk_max_chars, chunk_max_tokens) {
            fresh = vec![row_owned];
        }
        current = fresh;
    }

    if !current.is_empty() {
        if current.len() == 1 && header_fits && current[0] == header {
            return groups;
        }
        groups.push(current);
    }

    if groups.is_empty() {
        vec![grid.to_vec()]
    } else {
        groups
    }
}

pub(super) fn text_within_chunk_budget(
    text: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> bool {
    (chunk_max_chars == 0 || text.len() <= chunk_max_chars)
        && (chunk_max_tokens == 0 || estimate_token_count(text) <= chunk_max_tokens)
}

pub(super) fn estimate_token_count(text: &str) -> usize {
    let word_count = text.split_whitespace().count();
    let char_count = text.chars().filter(|ch| !ch.is_whitespace()).count();
    word_count.max(char_count.div_ceil(4))
}
