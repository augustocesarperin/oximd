use super::*;
use oximd_core::median;

const TABLE_TEXT_SIZE: f64 = 10.0;

mod page_fragments;
pub(super) use page_fragments::*;

mod positioned_tables;
pub(super) use positioned_tables::*;

pub(crate) fn median_size(values: Vec<f64>) -> f64 {
    median(
        values
            .into_iter()
            .filter(|value| value.is_finite() && *value > 0.0),
    )
    .unwrap_or(0.0)
}

pub(super) fn apply_basic_table_heuristics(
    pages: &[StructuredPageRecord],
) -> StructuredDocumentRecord {
    let writes_in_monospace = document_writes_in_monospace(pages);
    pages
        .par_iter()
        .map(|page| apply_basic_table_heuristics_to_page(page.as_slice(), writes_in_monospace))
        .collect()
}

pub(super) fn apply_basic_table_heuristics_to_page(
    page: &[StructuredBlockRecord],
    writes_in_monospace: bool,
) -> StructuredPageRecord {
    if !page_may_need_basic_table_heuristics(page) {
        return page.to_vec();
    }

    let mut line_table_patches: Vec<(usize, Vec<Vec<String>>)> = Vec::new();
    for (index, block) in page.iter().enumerate() {
        if let Some(grid) = detect_line_table_grid(block, writes_in_monospace) {
            line_table_patches.push((index, grid));
        }
    }

    let line_ready_storage = if line_table_patches.is_empty() {
        None
    } else {
        Some(apply_line_table_patches(page, line_table_patches))
    };
    let line_ready = line_ready_storage.as_deref().unwrap_or(page);
    normalize_structural_table_metadata_for_page(reindex_page_blocks(line_ready.to_vec()))
}

fn page_may_need_basic_table_heuristics(page: &[StructuredBlockRecord]) -> bool {
    if page.iter().any(|block| block.table_grid.is_some()) {
        return true;
    }
    if page_may_contain_semantic_two_column_table(page) {
        return true;
    }

    let mut positioned_blocks = 0usize;
    let mut short_positioned_blocks = 0usize;
    let mut numeric_blocks = 0usize;
    let mut multiline_tableish_blocks = 0usize;
    for block in page {
        let text = block.text.as_str();
        if block.raw_lines.len() >= 2
            && block.raw_lines.iter().any(|line| {
                line.contains('\t')
                    || line.contains('|')
                    || line.contains("  ")
                    || line.matches(',').count() >= 2
            })
        {
            multiline_tableish_blocks += 1;
        }
        if block.bbox.is_some() {
            positioned_blocks += 1;
            if text.trim().chars().count() <= 128 && block.raw_lines.len() <= 3 {
                short_positioned_blocks += 1;
            }
            if block_is_mostly_numeric(block) {
                numeric_blocks += 1;
            }
        }
    }

    multiline_tableish_blocks > 0
        || (positioned_blocks >= 6 && numeric_blocks >= 2)
        || (short_positioned_blocks >= 6 && numeric_blocks >= 1)
}

fn apply_line_table_patches(
    page: &[StructuredBlockRecord],
    patches: Vec<(usize, Vec<Vec<String>>)>,
) -> StructuredPageRecord {
    let mut updated = page.to_vec();
    for (index, grid) in patches {
        let Some(block) = updated.get_mut(index) else {
            continue;
        };
        block.table_grid = Some(grid);
        block.table_type = Some("gap".to_string());
        block.table_score = block.table_score.max(0.58);
    }
    updated
}

pub(super) fn detect_line_table_grid(
    block: &StructuredBlockRecord,
    writes_in_monospace: bool,
) -> Option<Vec<Vec<String>>> {
    if block.table_grid.is_some() || (writes_in_monospace && block_monospace_ratio(block) >= 0.6) {
        return None;
    }
    let grid = detect_table_grid_from_lines(block.raw_lines.as_slice())?;
    if alphanumeric_count(grid.iter().flatten()) < alphanumeric_count(&block.raw_lines) {
        return None;
    }
    let evidence = table_candidate_block_evidence(block, grid.as_slice());
    if evidence.rejects_table_candidate() {
        None
    } else {
        Some(grid)
    }
}

fn alphanumeric_count<S: AsRef<str>>(texts: impl IntoIterator<Item = S>) -> usize {
    texts
        .into_iter()
        .map(|text| {
            text.as_ref()
                .chars()
                .filter(|ch| ch.is_alphanumeric())
                .count()
        })
        .sum()
}

pub(super) fn table_candidate_block_evidence(
    block: &StructuredBlockRecord,
    grid: &[Vec<String>],
) -> BlockEvidence {
    let joined_raw_lines;
    let text = if block.text.trim().is_empty() {
        joined_raw_lines = block.raw_lines.join(" ");
        joined_raw_lines.as_str()
    } else {
        block.text.as_str()
    };
    let raw_lines: Vec<&str> = if block.raw_lines.is_empty() {
        text.lines().collect()
    } else {
        block.raw_lines.iter().map(String::as_str).collect()
    };
    let cells = CellCounts::of(grid);
    let table_score = grid_table_score(grid, &cells);
    let prose_score = grid_prose_score(text, &raw_lines, &cells);
    let code_score = grid_code_score(&raw_lines);
    let toc_score = toc_like_block_score(raw_lines.as_slice(), text);
    BlockEvidence {
        prose_score: prose_score.min(1.0),
        table_score: table_score.min(1.0),
        code_score: code_score.min(1.0),
        toc_score: toc_score.min(1.0),
    }
}

#[derive(Default)]
struct CellCounts {
    non_empty: usize,
    numeric: usize,
    markers: usize,
    short_labels: usize,
    prose: usize,
    dense: usize,
}

impl CellCounts {
    fn of(grid: &[Vec<String>]) -> Self {
        let mut counts = Self::default();
        for cell in grid.iter().flatten() {
            let trimmed = cell.trim();
            if trimmed.is_empty() {
                continue;
            }
            counts.non_empty += 1;
            if table_cell_has_numeric_signal(trimmed) {
                counts.numeric += 1;
            }
            if is_support_matrix_marker_token(trimmed) || matches!(trimmed, "-" | "—" | "–") {
                counts.markers += 1;
            }
            if looks_short_label_phrase(trimmed) {
                counts.short_labels += 1;
            }
            if cell_has_common_prose_stopword(trimmed) || looks_like_sentence(trimmed) {
                counts.prose += 1;
            }
            if trimmed.split_whitespace().count() >= 6 || trimmed.chars().count() >= 44 {
                counts.dense += 1;
            }
        }
        counts
    }

    fn share(&self, count: usize) -> f64 {
        ratio(count, self.non_empty.max(1))
    }

    fn numeric_ratio(&self) -> f64 {
        self.share(self.numeric + self.markers)
    }
}

fn grid_table_score(grid: &[Vec<String>], cells: &CellCounts) -> f64 {
    let row_count = grid.len();
    let column_count = grid.iter().map(Vec::len).max().unwrap_or(0);
    let regular_rows = grid
        .iter()
        .filter(|row| row.len() == column_count && column_count > 0)
        .count();
    let regularity = ratio(regular_rows, row_count.max(1));
    let mut table_score = 0.0;
    if row_count >= 3 {
        table_score += 0.18;
    }
    if column_count >= 3 {
        table_score += 0.16;
    }
    table_score += regularity * 0.20;
    table_score += cells.numeric_ratio().min(0.45) * 0.90;
    if cells.share(cells.short_labels) >= 0.45 && cells.share(cells.dense) <= 0.35 {
        table_score += 0.12;
    }
    if cells.markers >= 3 {
        table_score += 0.16;
    }
    if row_count >= 4 && column_count >= 4 && regularity >= 0.70 {
        table_score += 0.12;
    }
    table_score
}

fn grid_prose_score(text: &str, raw_lines: &[&str], cells: &CellCounts) -> f64 {
    let mut word_count = 0usize;
    let mut stopwords = 0usize;
    for word in text
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|word| word.chars().count() >= 2)
    {
        word_count += 1;
        let lower_word = word.to_lowercase();
        if is_portuguese_stopword(lower_word.as_str()) || is_english_stopword(lower_word.as_str()) {
            stopwords += 1;
        }
    }
    let stopword_ratio = ratio(stopwords, word_count.max(1));
    let sentence_lines = raw_lines
        .iter()
        .filter(|line| looks_like_sentence(line))
        .count();
    let long_prose_lines = raw_lines
        .iter()
        .filter(|line| line.split_whitespace().count() >= 12 || line.chars().count() >= 96)
        .count();
    let punctuation_count = text
        .chars()
        .filter(|ch| matches!(ch, '.' | ',' | ';' | ':' | '!' | '?'))
        .count();
    let digit_count = text.chars().filter(|ch| ch.is_ascii_digit()).count();
    let alpha_count = text.chars().filter(|ch| ch.is_alphabetic()).count();
    let alpha_ratio = ratio(alpha_count, alpha_count + digit_count);

    let numeric_ratio = cells.numeric_ratio();
    let mut prose_score = 0.0;
    if word_count >= 18 {
        prose_score += 0.18;
    }
    if punctuation_count >= 2 {
        prose_score += 0.14;
    }
    prose_score += stopword_ratio.min(0.32) * 1.15;
    prose_score += ratio(sentence_lines, raw_lines.len().max(1)).min(0.50) * 0.42;
    prose_score += ratio(long_prose_lines, raw_lines.len().max(1)).min(0.50) * 0.30;
    prose_score += cells.share(cells.prose).min(0.65) * 0.30;
    if alpha_ratio >= 0.88 && numeric_ratio < 0.20 {
        prose_score += 0.14;
    }
    if cells.share(cells.dense) >= 0.30 && numeric_ratio < 0.20 {
        prose_score += 0.12;
    }
    prose_score
}

fn grid_code_score(raw_lines: &[&str]) -> f64 {
    let code_lines = raw_lines
        .iter()
        .filter(|line| markdown_line_looks_like_code(line))
        .count();
    let mut code_score = ratio(code_lines, raw_lines.len().max(1)) * 0.85;
    if code_lines >= 2 {
        code_score += 0.18;
    }
    code_score
}

pub(super) fn ratio(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 / total as f64
    }
}

pub(super) fn table_cell_has_numeric_signal(cell: &str) -> bool {
    looks_sticky_numeric_cell(cell)
        || looks_like_time_or_date_cell(cell)
        || cell
            .chars()
            .any(|ch| matches!(ch, '%' | '$' | '€' | '£' | '¥'))
}

pub(super) fn toc_like_block_score(lines: &[&str], text: &str) -> f64 {
    if lines.len() < 3 {
        return 0.0;
    }
    let numbered_or_dotted = lines
        .iter()
        .filter(|line| {
            let trimmed = line.trim();
            trimmed.ends_with(|ch: char| ch.is_ascii_digit())
                || trimmed.contains("...")
                || trimmed.contains(" . . ")
                || starts_with_list_marker(trimmed)
        })
        .count();
    let short_lines = lines
        .iter()
        .filter(|line| line.split_whitespace().count() <= 9)
        .count();
    let sentence_punctuation = text
        .chars()
        .filter(|ch| matches!(ch, '.' | ',' | ';' | ':' | '!' | '?'))
        .count();
    if sentence_punctuation > lines.len() * 2 {
        return 0.0;
    }
    (ratio(numbered_or_dotted, lines.len()) * 0.55 + ratio(short_lines, lines.len()) * 0.35)
        .min(1.0)
}

pub(super) fn detect_table_grid_from_lines(lines: &[String]) -> Option<Vec<Vec<String>>> {
    if lines.len() < 2 {
        return None;
    }

    let normalized_lines: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    if normalized_lines.len() < 2 {
        return None;
    }

    if normalized_lines
        .iter()
        .filter(|line| looks_pipe_table_line(line))
        .count()
        >= 2
    {
        return detect_pipe_table_grid(normalized_lines.as_slice());
    }

    detect_gap_table_grid(normalized_lines.as_slice())
}

pub(super) fn looks_pipe_table_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.matches('|').count() >= 2
}

pub(super) fn detect_pipe_table_grid(lines: &[&str]) -> Option<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let mut expected_cols: Option<usize> = None;

    for line in lines {
        let line = line.trim();
        let inner = line.strip_prefix('|').unwrap_or(line);
        let inner = inner.strip_suffix('|').unwrap_or(inner);
        let cells: Vec<String> = inner
            .split('|')
            .map(|cell| cell.trim().to_string())
            .collect();

        if cells.len() < 2 || cells.iter().all(|cell| is_pipe_separator_cell(cell)) {
            continue;
        }

        match expected_cols {
            Some(cols) if cols != cells.len() => return None,
            None => expected_cols = Some(cells.len()),
            _ => {}
        }
        rows.push(cells);
    }

    if rows.len() >= 2 {
        Some(normalize_table_grid_row_labels(rows))
    } else {
        None
    }
}

fn is_pipe_separator_cell(cell: &str) -> bool {
    cell.contains('-') && cell.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
}

pub(super) fn detect_gap_table_grid(lines: &[&str]) -> Option<Vec<Vec<String>>> {
    let segment_rows: Vec<Vec<GapCellSegment>> = lines
        .iter()
        .map(|line| split_line_into_gap_segments(line))
        .collect();
    let column_starts = recurring_column_starts(segment_rows.as_slice(), lines.len());
    if column_starts.len() >= 2 {
        let rows =
            build_rows_from_column_starts(segment_rows.as_slice(), column_starts.as_slice())?;
        if rows.len() >= 2 && gap_table_rows_are_plausible(rows.as_slice()) {
            return Some(normalize_positioned_table_grid(rows));
        }
    }

    let mut rows = Vec::new();
    let mut expected_cols: Option<usize> = None;
    for trimmed in lines {
        let cells: Vec<String> = TABLE_SPLIT_RE
            .split(trimmed)
            .map(str::trim)
            .filter(|cell| !cell.is_empty())
            .map(str::to_string)
            .collect();

        if cells.len() < 2 {
            continue;
        }
        match expected_cols {
            Some(cols) if cols != cells.len() => return None,
            None => expected_cols = Some(cells.len()),
            _ => {}
        }
        rows.push(cells);
    }

    if rows.len() >= 2 && gap_table_rows_are_plausible(rows.as_slice()) {
        Some(normalize_positioned_table_grid(rows))
    } else {
        detect_loose_token_table_grid(lines)
    }
}

pub(super) fn detect_loose_token_table_grid(lines: &[&str]) -> Option<Vec<Vec<String>>> {
    if lines.len() < 3 {
        return None;
    }

    let header = loose_table_header_tokens(lines.first()?)?;
    let column_count = header.len();
    if !(3..=8).contains(&column_count) {
        return None;
    }

    let mut rows = Vec::with_capacity(lines.len());
    rows.push(header.clone());
    let mut tableish_rows = 0usize;

    for line in &lines[1..] {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < column_count {
            return None;
        }
        if looks_like_loose_table_data_row(tokens.as_slice()) {
            tableish_rows += 1;
        }

        rows.push(build_loose_token_table_row(
            header.as_slice(),
            tokens.as_slice(),
        )?);
    }

    if tableish_rows * 2 < lines.len() - 1 || !has_a_column_of_figures(&rows[1..], column_count) {
        return None;
    }

    if gap_table_rows_are_plausible(rows.as_slice()) {
        Some(normalize_positioned_table_grid(rows))
    } else {
        None
    }
}

pub(super) fn build_loose_token_table_row(
    headers: &[String],
    tokens: &[&str],
) -> Option<Vec<String>> {
    let column_count = headers.len();
    if tokens.len() < column_count {
        return None;
    }

    if let Some(time_column) = loose_time_column_index(headers) {
        if time_column > 0 && time_column + 1 < column_count {
            if let Some(row) =
                build_loose_token_table_row_with_time_anchor(headers, tokens, time_column)
            {
                return Some(row);
            }
        }
    }

    let mut row = Vec::with_capacity(column_count);
    for token in tokens.iter().take(column_count - 1) {
        row.push((*token).to_string());
    }
    row.push(tokens[column_count - 1..].join(" "));
    Some(row)
}

pub(super) fn build_loose_token_table_row_with_time_anchor(
    headers: &[String],
    tokens: &[&str],
    time_column: usize,
) -> Option<Vec<String>> {
    let column_count = headers.len();
    let mut row = vec![String::new(); column_count];
    let mut cursor = 0usize;
    let anchor = tokens[cursor..]
        .iter()
        .position(|token| looks_like_time_or_date_cell(token))
        .map(|offset| cursor + offset);

    for (column, cell) in row.iter_mut().enumerate().take(time_column) {
        if cursor >= tokens.len() {
            return None;
        }

        if column + 1 == time_column {
            if let Some(anchor_index) = anchor {
                if anchor_index > cursor {
                    *cell = tokens[cursor..anchor_index].join(" ");
                    cursor = anchor_index;
                } else {
                    *cell = tokens[cursor].to_string();
                    cursor += 1;
                }
            } else {
                *cell = tokens[cursor].to_string();
                cursor += 1;
            }
        } else {
            *cell = tokens[cursor].to_string();
            cursor += 1;
        }
    }

    if let Some(anchor_index) = anchor {
        if anchor_index >= cursor {
            row[time_column] = tokens[anchor_index].to_string();
            cursor = anchor_index + 1;
        }
    }

    if cursor > tokens.len() {
        return None;
    }

    for (column, cell) in row
        .iter_mut()
        .enumerate()
        .take(column_count)
        .skip(time_column + 1)
    {
        if column + 1 == column_count {
            *cell = tokens[cursor..].join(" ");
            cursor = tokens.len();
        } else {
            if cursor >= tokens.len() {
                return None;
            }
            *cell = tokens[cursor].to_string();
            cursor += 1;
        }
    }

    if row
        .iter()
        .enumerate()
        .filter(|(index, cell)| *index != time_column && !cell.trim().is_empty())
        .count()
        + usize::from(!row[time_column].trim().is_empty())
        < column_count.saturating_sub(1)
    {
        return None;
    }

    Some(row)
}

pub(super) fn loose_time_column_index(headers: &[String]) -> Option<usize> {
    headers
        .iter()
        .position(|header| looks_like_time_header_cell(header))
}

pub(super) fn looks_like_time_header_cell(header: &str) -> bool {
    let normalized = header.trim().to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "eta" | "time" | "date" | "deadline" | "due" | "prazo" | "hora" | "horario"
    )
}

pub(super) fn looks_like_time_or_date_cell(token: &str) -> bool {
    let trimmed = token.trim_matches(|ch: char| matches!(ch, ',' | ';' | ')' | '('));
    if trimmed.is_empty() || !trimmed.chars().any(|ch| ch.is_ascii_digit()) {
        return false;
    }

    trimmed.contains(':')
        || trimmed.contains('/')
        || trimmed.contains('-')
        || trimmed.ends_with('h')
        || trimmed.ends_with('H')
}

pub(super) fn loose_table_header_tokens(line: &str) -> Option<Vec<String>> {
    let mut tokens: Vec<String> = line
        .split_whitespace()
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect();
    if tokens.len() < 3 {
        return None;
    }
    if !tokens
        .iter()
        .all(|token| looks_like_loose_table_header_token(token))
    {
        return None;
    }

    while tokens.len() > 3
        && tokens
            .last()
            .and_then(|token| token.chars().next())
            .is_some_and(|ch| ch.is_ascii_lowercase())
    {
        let suffix = tokens.pop()?;
        if let Some(previous) = tokens.last_mut() {
            previous.push(' ');
            previous.push_str(&suffix);
        }
    }

    Some(tokens)
}

pub(super) fn looks_like_loose_table_header_token(token: &str) -> bool {
    let trimmed = token.trim_matches(|ch: char| matches!(ch, ':' | '/' | '-' | '_'));
    !trimmed.is_empty()
        && trimmed.len() <= 24
        && trimmed.chars().any(|ch| ch.is_ascii_alphabetic())
        && !trimmed
            .chars()
            .any(|ch| matches!(ch, '.' | ',' | ';' | '(' | ')'))
}

fn has_a_column_of_figures(data_rows: &[Vec<String>], column_count: usize) -> bool {
    (0..column_count).any(|column| {
        let figures = data_rows
            .iter()
            .filter(|row| {
                row.get(column)
                    .is_some_and(|cell| cell.chars().any(|ch| ch.is_ascii_digit()))
            })
            .count();
        figures * 4 >= data_rows.len() * 3
    })
}

pub(super) fn looks_like_loose_table_data_row(tokens: &[&str]) -> bool {
    tokens
        .iter()
        .any(|token| looks_like_numeric_or_code_cell(token))
}

pub(super) fn looks_like_numeric_or_code_cell(token: &str) -> bool {
    let trimmed = token.trim_matches(|ch: char| matches!(ch, ',' | ';' | ':' | ')' | '('));
    if trimmed.is_empty() {
        return false;
    }
    let has_digit = trimmed.chars().any(|ch| ch.is_ascii_digit());
    has_digit
        || trimmed.contains('-')
        || trimmed.contains('+')
        || trimmed.contains(':')
        || trimmed.contains('/')
}

pub(crate) fn benchmark_apply_basic_table_heuristics(
    page: &[StructuredBlockRecord],
) -> (usize, usize) {
    let writes_in_monospace = document_writes_in_monospace(&[page.to_vec()]);
    let page = apply_basic_table_heuristics_to_page(page, writes_in_monospace);
    let table_blocks = page
        .iter()
        .filter(|block| block.table_grid.is_some())
        .count();
    let total_table_rows = page
        .iter()
        .filter_map(|block| block.table_grid.as_ref().map(|grid| grid.len()))
        .sum();
    (table_blocks, total_table_rows)
}

pub(super) fn split_line_into_gap_segments(line: &str) -> Vec<GapCellSegment> {
    let mut segments = Vec::new();
    let mut start = 0usize;

    for gap in TABLE_SPLIT_RE.find_iter(line) {
        push_gap_segment(&mut segments, line, start, gap.start());
        start = gap.end();
    }
    push_gap_segment(&mut segments, line, start, line.len());

    segments
}

fn push_gap_segment(segments: &mut Vec<GapCellSegment>, line: &str, start: usize, end: usize) {
    let slice = &line[start..end];
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        return;
    }
    let offset = slice.find(|ch: char| !ch.is_whitespace()).unwrap_or(0);
    segments.push(GapCellSegment {
        start: line[..start + offset].chars().count(),
        text: trimmed.to_string(),
    });
}

pub(super) fn recurring_column_starts(
    segment_rows: &[Vec<GapCellSegment>],
    line_count: usize,
) -> Vec<usize> {
    let min_hits = line_count.max(2).div_ceil(2);
    let mut clusters: Vec<(usize, usize)> = Vec::new();

    for segments in segment_rows {
        for segment in segments {
            if let Some(cluster) = clusters
                .iter_mut()
                .find(|(anchor, _hits)| anchor.abs_diff(segment.start) <= 4)
            {
                cluster.0 = ((cluster.0 * cluster.1) + segment.start) / (cluster.1 + 1);
                cluster.1 += 1;
            } else {
                clusters.push((segment.start, 1));
            }
        }
    }

    let mut anchors: Vec<usize> = clusters
        .into_iter()
        .filter_map(|(anchor, hits)| (hits >= min_hits).then_some(anchor))
        .collect();
    anchors.sort_unstable();
    anchors.dedup_by(|left, right| left.abs_diff(*right) <= 2);
    anchors
}

pub(super) fn build_rows_from_column_starts(
    segment_rows: &[Vec<GapCellSegment>],
    column_starts: &[usize],
) -> Option<Vec<Vec<String>>> {
    if column_starts.len() < 2 {
        return None;
    }

    let mut rows = Vec::new();

    for segments in segment_rows {
        if segments.len() < 2 {
            continue;
        }

        let mut row = vec![String::new(); column_starts.len()];
        let mut filled = 0usize;
        for segment in segments {
            let (index, distance) = column_starts
                .iter()
                .enumerate()
                .map(|(index, anchor)| (index, anchor.abs_diff(segment.start)))
                .min_by_key(|(_, distance)| *distance)?;
            let last_column = index + 1 == row.len();
            if distance > 6 && !(last_column && segment.start >= column_starts[index]) {
                return None;
            }
            if row[index].is_empty() {
                row[index] = segment.text.clone();
                filled += 1;
                continue;
            }
            if last_column {
                row[index].push(' ');
                row[index].push_str(segment.text.as_str());
                continue;
            }
            return None;
        }
        if filled < 2 {
            return None;
        }
        rows.push(row);
    }

    if rows.len() >= 2 { Some(rows) } else { None }
}

pub(super) fn gap_table_rows_are_plausible(rows: &[Vec<String>]) -> bool {
    let column_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if column_count < 2 || rows.len() < 2 {
        return false;
    }

    let mut shapes = Vec::with_capacity(rows.len());
    for row in rows {
        let cells: Vec<&str> = row
            .iter()
            .map(|cell| cell.trim())
            .filter(|cell| !cell.is_empty())
            .collect();
        if cells.len() < 2 {
            return false;
        }
        shapes.push(GapRowShape::of(&cells, column_count));
    }

    let non_empty_cells: usize = shapes.iter().map(|row| row.cells).sum();
    let total_words: usize = shapes.iter().map(|row| row.words).sum();
    let numeric_like_cells: usize = shapes.iter().map(|row| row.numeric_cells).sum();
    let formula_fragment_cells: usize = shapes.iter().map(|row| row.formula_cells).sum();
    let prose_like_rows = shapes.iter().filter(|row| row.prose_like).count();
    let math_like_rows = shapes.iter().filter(|row| row.math_like).count();
    let hierarchical_label_rows = shapes.iter().filter(|row| row.hierarchical_label).count();
    let strongly_formulaic_rows = if column_count <= 4 {
        shapes
            .iter()
            .filter(|row| row.formula_cells * 2 >= row.cells.max(1))
            .count()
    } else {
        0
    };

    let avg_words_per_cell = total_words as f64 / non_empty_cells.max(1) as f64;
    if column_count <= 2 && prose_like_rows * 2 >= rows.len() {
        return false;
    }
    if column_count <= 3 && math_like_rows >= 2 && avg_words_per_cell >= 4.0 {
        return false;
    }
    if column_count <= 4 && strongly_formulaic_rows >= 2 {
        return false;
    }
    if column_count <= 4 && formula_fragment_cells * 10 >= non_empty_cells.max(1) * 6 {
        return false;
    }
    if column_count == 2
        && rows.len() <= 4
        && numeric_like_cells == 0
        && hierarchical_label_rows >= 2
    {
        return false;
    }

    true
}

struct GapRowShape {
    cells: usize,
    words: usize,
    numeric_cells: usize,
    formula_cells: usize,
    prose_like: bool,
    math_like: bool,
    hierarchical_label: bool,
}

impl GapRowShape {
    fn of(cells: &[&str], column_count: usize) -> Self {
        let mut words = 0usize;
        let mut max_cell_words = 0usize;
        let mut max_cell_chars = 0usize;
        let mut numeric_cells = 0usize;
        let mut formula_cells = 0usize;
        let mut has_long_dense_cell = false;

        for cell in cells {
            let cell_words = cell.split_whitespace().count();
            let cell_chars = cell.chars().count();
            words += cell_words;
            max_cell_words = max_cell_words.max(cell_words);
            max_cell_chars = max_cell_chars.max(cell_chars);
            if cell_words >= 6 && cell_chars >= 32 {
                has_long_dense_cell = true;
            }
            if (!looks_hierarchical_marker_cell(cell) && looks_sticky_numeric_cell(cell))
                || matches!(*cell, "-" | "—" | "–")
            {
                numeric_cells += 1;
            }
            if looks_formula_fragment_cell(cell) {
                formula_cells += 1;
            }
        }

        let hierarchical_label = column_count == 2
            && looks_hierarchical_marker_cell(cells[0])
            && cells
                .iter()
                .skip(1)
                .all(|cell| looks_short_label_phrase(cell));
        let prose_like = column_count <= 2
            && (words >= 12 || max_cell_words >= 6 || max_cell_chars >= 32 || has_long_dense_cell);
        let math_like = column_count <= 4 && row_reads_as_math(&cells.join(" "));
        GapRowShape {
            cells: cells.len(),
            words,
            numeric_cells,
            formula_cells,
            prose_like,
            math_like,
            hierarchical_label,
        }
    }
}

fn row_reads_as_math(text: &str) -> bool {
    detect_math_signal(text)
        && (contains_explicit_latex(text)
            || math_density(text) >= 0.28
            || text.contains('(')
            || text.contains('['))
}

pub(super) fn looks_formula_fragment_cell(cell: &str) -> bool {
    let trimmed = cell.trim();
    if trimmed.is_empty() || !trimmed.chars().any(|ch| ch.is_alphabetic()) {
        return false;
    }
    trimmed.chars().any(|ch| {
        matches!(
            ch,
            '=' | '+' | '/' | '*' | '^' | '(' | ')' | '[' | ']' | '|' | '∥' | '∼'
        )
    })
}

pub(super) fn looks_hierarchical_marker_cell(cell: &str) -> bool {
    let trimmed = cell.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 8 || trimmed.contains(' ') {
        return false;
    }
    HIERARCHICAL_MARKER_RE.is_match(trimmed)
}

pub(super) fn looks_short_label_phrase(cell: &str) -> bool {
    let trimmed = cell.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 28
        || trimmed.split_whitespace().count() > 4
        || trimmed.chars().any(|ch| ch.is_ascii_digit())
        || looks_formula_fragment_cell(trimmed)
    {
        return false;
    }

    let alpha_chars = trimmed.chars().filter(|ch| ch.is_alphabetic()).count();
    alpha_chars >= 3
}

pub(super) fn demote_mirrored_diagram_table_blocks(pages: &mut [StructuredPageRecord]) -> usize {
    let mut demotions = 0usize;
    for page in pages.iter_mut() {
        for block in page.iter_mut() {
            let Some(grid) = block.table_grid.as_ref() else {
                continue;
            };
            if !table_grid_is_mirrored_diagram(grid) {
                continue;
            }
            let lines: Vec<String> = grid.iter().filter_map(|row| row_text(row)).collect();
            if lines.len() < 2 {
                continue;
            }
            demote_table_block_to_paragraph(block, lines);
            demotions += 1;
        }
    }
    demotions
}

fn demote_table_block_to_paragraph(block: &mut StructuredBlockRecord, lines: Vec<String>) {
    let default_size = block.line_sizes.first().copied().unwrap_or(TABLE_TEXT_SIZE);
    block.lines = lines
        .iter()
        .map(|line| StructuredLineRecord {
            text: line.clone(),
            spans: vec![StructuredSpanRecord {
                text: line.clone(),
                size: default_size,
                bold: false,
                italic: false,
                is_monospace: false,
                is_math: false,
                bbox: None,
            }],
            ..Default::default()
        })
        .collect();
    block.line_sizes = vec![default_size; lines.len()];
    block.text = lines.join("\n");
    block.raw_lines = lines;
    block.table_grid = None;
    block.table_type = None;
    block.table_score = 0.0;
    block.semantic_role = Some("paragraph".to_string());
}

fn table_grid_is_mirrored_diagram(grid: &[Vec<String>]) -> bool {
    if grid.len() < 2 {
        return false;
    }
    let cols = grid.iter().map(|row| row.len()).max().unwrap_or(0);
    if cols < 2 {
        return false;
    }
    let mut considered = 0usize;
    let mut mirrored = 0usize;
    for row in grid {
        let cells: Vec<String> = row
            .iter()
            .map(|cell| normalize_mirror_cell(cell))
            .filter(|cell| !cell.is_empty())
            .collect();
        if cells.len() < 2 {
            continue;
        }
        considered += 1;
        if cells.iter().all(|cell| cell == &cells[0]) {
            mirrored += 1;
        }
    }
    considered >= 2 && mirrored * 100 >= considered * 66
}

fn normalize_mirror_cell(cell: &str) -> String {
    cell.chars()
        .filter(|ch| !ch.is_whitespace())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn row_text(row: &[String]) -> Option<String> {
    let mut cells: Vec<&str> = row
        .iter()
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .collect();
    if cells
        .iter()
        .all(|cell| normalize_mirror_cell(cell) == normalize_mirror_cell(cells[0]))
    {
        cells.truncate(1);
    }
    (!cells.is_empty()).then(|| cells.join(" "))
}

fn is_support_matrix_marker_token(token: &str) -> bool {
    matches!(
        token.trim(),
        "✓" | "✔" | "✅" | "✗" | "✘" | "x" | "X" | "-" | "—" | "–"
    )
}
