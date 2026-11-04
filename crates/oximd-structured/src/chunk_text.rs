use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ChunkBudget {
    max_chars: usize,
    max_tokens: usize,
    pub(super) rag: bool,
}

impl ChunkBudget {
    pub(crate) fn new(max_chars: usize, max_tokens: usize, rag: bool) -> Self {
        Self {
            max_chars,
            max_tokens,
            rag,
        }
    }

    pub(crate) fn admits(self, size: TextSize) -> bool {
        (self.max_chars == 0 || size.bytes <= self.max_chars)
            && (self.max_tokens == 0 || size.tokens() <= self.max_tokens)
    }

    pub(crate) fn fits(self, text: &str) -> bool {
        self.admits(TextSize::of(text))
    }

    pub(crate) fn max_tokens(self) -> Option<usize> {
        (self.max_tokens > 0).then_some(self.max_tokens)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TextSize {
    bytes: usize,
    words: usize,
    visible_chars: usize,
}

impl TextSize {
    pub(crate) fn of(text: &str) -> Self {
        Self {
            bytes: text.len(),
            words: text.split_whitespace().count(),
            visible_chars: text.chars().filter(|ch| !ch.is_whitespace()).count(),
        }
    }

    pub(crate) fn joined(self, whitespace: &str, next: Self) -> Self {
        if self.bytes == 0 {
            return next;
        }
        if next.bytes == 0 {
            return self;
        }
        Self {
            bytes: self.bytes + whitespace.len() + next.bytes,
            words: self.words + next.words,
            visible_chars: self.visible_chars + next.visible_chars,
        }
    }

    pub(crate) fn tokens(self) -> usize {
        self.words.max(self.visible_chars.div_ceil(4))
    }
}

pub(super) fn estimate_token_count(text: &str) -> usize {
    TextSize::of(text).tokens()
}

pub(super) fn clean_ai_rag_text(kind: ChunkKind, section_path: &[String], text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match kind {
        ChunkKind::Table | ChunkKind::Code => trimmed.to_string(),
        ChunkKind::List => clean_ai_rag_list_text(trimmed),
        _ => clean_ai_rag_prose_text(trimmed, section_path),
    }
}

fn clean_ai_rag_list_text(text: &str) -> String {
    let mut items: Vec<String> = Vec::new();
    for item in text.lines().map(normalize_inline_whitespace) {
        let repeated = items
            .last()
            .is_some_and(|last| *last == item && item.len() > 12);
        if !item.is_empty() && !repeated {
            items.push(item);
        }
    }
    items.join("\n")
}

fn clean_ai_rag_prose_text(text: &str, section_path: &[String]) -> String {
    let mut paragraphs: Vec<String> = text
        .split("\n")
        .map(normalize_inline_whitespace)
        .collect::<Vec<_>>()
        .split(String::is_empty)
        .filter(|lines| !lines.is_empty())
        .map(|lines| lines.join(" "))
        .collect();

    let repeats_title = section_path
        .last()
        .is_some_and(|title| same_normalized_text(&paragraphs[0], title));
    if paragraphs.len() > 1 && repeats_title {
        paragraphs.remove(0);
    }
    paragraphs.dedup_by(|next, kept| *next == *kept && next.len() > 24);
    paragraphs.join("\n\n")
}

fn normalize_inline_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same_normalized_text(left: &str, right: &str) -> bool {
    normalize_inline_whitespace(left).to_lowercase()
        == normalize_inline_whitespace(right).to_lowercase()
}

pub(super) fn build_textual_chunk_pieces(
    block: &StructuredBlockOut,
    budget: ChunkBudget,
) -> Vec<BlockChunkPiece> {
    let text = block_text_for_chunk(block);
    if text.is_empty() {
        return Vec::new();
    }

    let heading_path = block_heading_path(block);
    let kind = block_group_kind(block);
    let piece = |text: String, markdown: String| BlockChunkPiece {
        block_id: block.id.clone(),
        page: block.page,
        kind,
        heading_path: heading_path.clone(),
        text,
        markdown,
        heading_source: block.heading_source.clone(),
        bbox: block.bbox.clone(),
    };
    if block.kind == BlockKind::Heading || budget.fits(&text) {
        return vec![piece(text, block_markdown_for_chunk(block))];
    }

    let segments = if block.kind == BlockKind::List {
        split_list_text_for_budget(block, &text, budget)
    } else {
        split_plain_text_for_budget(&text, budget)
    };
    segments
        .into_iter()
        .filter(|segment| !segment.trim().is_empty())
        .map(|segment| piece(segment.clone(), segment))
        .collect()
}

fn split_list_text_for_budget(
    block: &StructuredBlockOut,
    text: &str,
    budget: ChunkBudget,
) -> Vec<String> {
    let mut items: Vec<&str> = block
        .lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|line| !line.is_empty())
        .collect();
    if items.is_empty() {
        items = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
    }
    pack_units(items, "\n", budget)
}

fn split_plain_text_for_budget(text: &str, budget: ChunkBudget) -> Vec<String> {
    let units: Vec<&str> = sentence_like_units(text)
        .into_iter()
        .flat_map(|sentence| {
            if budget.fits(sentence) {
                vec![sentence]
            } else {
                sentence.split_whitespace().collect()
            }
        })
        .collect();
    pack_units(units, " ", budget)
}

fn sentence_like_units(text: &str) -> Vec<&str> {
    let mut units = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        let at_boundary = matches!(ch, '.' | '!' | '?' | ';' | ':')
            && chars.peek().is_none_or(|(_, next)| next.is_whitespace());
        if at_boundary {
            let end = index + ch.len_utf8();
            units.push(text[start..end].trim());
            start = end;
        }
    }
    units.push(text[start..].trim());
    units.retain(|unit| !unit.is_empty());
    units
}

fn pack_units(units: Vec<&str>, separator: &str, budget: ChunkBudget) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut size = TextSize::default();
    for unit in units {
        let unit_size = TextSize::of(unit);
        if !current.is_empty() && !budget.admits(size.joined(separator, unit_size)) {
            segments.push(std::mem::take(&mut current));
            size = TextSize::default();
        }
        if !current.is_empty() {
            current.push_str(separator);
        }
        current.push_str(unit);
        size = size.joined(separator, unit_size);
    }
    if !current.is_empty() || segments.is_empty() {
        segments.push(current);
    }
    segments
}

pub(super) fn split_table_grid_for_budget(
    grid: &[Vec<String>],
    budget: ChunkBudget,
) -> Vec<Vec<Vec<String>>> {
    let Some((header, rows)) = grid.split_first() else {
        return Vec::new();
    };
    if rows.is_empty() || budget.fits(&table_text_from_grid(grid)) {
        return vec![grid.to_vec()];
    }

    let header_size = TextSize::of(&header.join(" | "));
    let repeat_header = budget.admits(header_size);
    let mut groups = Vec::new();
    let mut group: Vec<Vec<String>> = Vec::new();
    let mut size = TextSize::default();
    if repeat_header {
        group.push(header.clone());
        size = header_size;
    }
    for row in rows {
        let row_size = TextSize::of(&row.join(" | "));
        if !budget.admits(size.joined("\n", row_size)) {
            if group.len() > usize::from(repeat_header) {
                groups.push(std::mem::take(&mut group));
            }
            group.clear();
            size = TextSize::default();
            if repeat_header && budget.admits(header_size.joined("\n", row_size)) {
                group.push(header.clone());
                size = header_size;
            }
        }
        group.push(row.clone());
        size = size.joined("\n", row_size);
    }
    groups.push(group);
    groups
}
