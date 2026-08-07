use super::*;

pub(super) fn finalize_options_for_routing_profile_scaled(
    content_mode: &str,
    large_document_scale: bool,
) -> FinalizeMarkdownOptions {
    FinalizeMarkdownOptions {
        compact_for_ai: matches!(content_mode.trim(), "smart" | "llm"),
        large_document_scale,
    }
}

pub(super) fn should_preserve_book_context_for_content_mode(content_mode: &str) -> bool {
    matches!(content_mode.trim(), "preserve" | "smart")
}

pub(super) fn apply_structured_pre_render_processors(
    pages: &[StructuredPageRecord],
    routing: &DocumentRoutingProfileOut,
    preserve_toc: bool,
) -> StructuredDocumentRecord {
    let mut processed = pages.to_vec();
    if !preserve_toc && should_select_structural_document_start_native(routing) {
        processed = drop_leading_structural_toc_pages(processed.as_slice());
    }
    if !preserve_toc && (routing.front_matter_likely || routing.document_kind != "article") {
        suppress_early_toc_records(processed.as_mut_slice());
    }
    normalize_remaining_toc_records(processed.as_mut_slice());
    if !preserve_toc && should_select_structural_document_start_native(routing) {
        processed = drop_leading_structural_toc_pages(processed.as_slice());
    }
    processed
}

fn should_select_structural_document_start_native(routing: &DocumentRoutingProfileOut) -> bool {
    routing.front_matter_likely || routing.aggressive_cleanup || routing.document_kind != "article"
}

fn drop_leading_structural_toc_pages(pages: &[StructuredPageRecord]) -> StructuredDocumentRecord {
    let scan_page_limit = pages.len().min(20);
    let mut start_page = 0usize;
    while start_page < scan_page_limit
        && structural_page_is_toc_only(start_page, &pages[start_page])
    {
        start_page += 1;
    }
    if start_page == 0 || start_page >= pages.len() {
        return pages.to_vec();
    }
    pages.iter().skip(start_page).cloned().collect()
}

fn structural_page_is_toc_only(page_index: usize, page: &StructuredPageRecord) -> bool {
    if !page_has_explicit_toc_cluster_native(page_index, page)
        && !structured_page_has_dense_toc_signals_native(page)
    {
        return false;
    }

    let mut tocish_lines = 0usize;
    let mut content_lines = 0usize;
    let mut has_contents_heading = false;
    for block in page {
        if block_has_structural_table_native(block)
            && !structural_block_has_explicit_toc_markers(block)
        {
            content_lines += 2;
            continue;
        }
        for line in block_lines(block) {
            let normalized = normalize_spaces(line.as_str());
            if normalized.is_empty()
                || structured_text_is_front_matter_page_label(normalized.as_str())
                || structured_text_is_printed_page_label_native(normalized.as_str())
            {
                continue;
            }
            if is_explicit_contents_heading_native(normalized.as_str()) {
                has_contents_heading = true;
                tocish_lines += 1;
                continue;
            }
            if structural_line_is_toc_catalog_line(normalized.as_str()) {
                tocish_lines += 1;
                continue;
            }
            if structural_text_has_substantial_prose(normalized.as_str())
                || looks_like_sentence_native(normalized.as_str())
            {
                content_lines += 2;
            } else {
                content_lines += 1;
            }
        }
    }

    tocish_lines >= 3 && content_lines <= 2 && (has_contents_heading || tocish_lines >= 6)
}

fn structural_line_is_toc_catalog_line(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let stripped = strip_structural_list_marker(normalized.as_str());
    if stripped.is_empty() {
        return false;
    }
    if extract_toc_entry_parts_native(stripped).is_some()
        || looks_dense_toc_line_native(stripped)
        || (looks_tocish_line_native(stripped)
            && (!looks_like_sentence_native(stripped) || structural_line_has_page_suffix(stripped)))
    {
        return true;
    }
    structural_line_starts_with_section_number(stripped) && stripped.chars().count() <= 120
}

fn strip_structural_list_marker(text: &str) -> &str {
    let trimmed = text.trim_start();
    for marker in ["- ", "* ", "+ ", "• ", "○ ", "◦ ", "· "] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            return rest.trim_start();
        }
    }
    trimmed
}

fn structural_line_has_page_suffix(text: &str) -> bool {
    let Some(last) = text.split_whitespace().last() else {
        return false;
    };
    let token = last.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
    !token.is_empty()
        && token.chars().count() <= 6
        && token.chars().all(|ch| {
            ch.is_ascii_digit() || matches!(ch.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c')
        })
}

fn structural_line_starts_with_section_number(text: &str) -> bool {
    let Some(first) = text.split_whitespace().next() else {
        return false;
    };
    let token = first.trim_matches(|ch: char| matches!(ch, '#' | '*' | '_' | ':' | ')' | '('));
    let token = token.trim_end_matches('.');
    let mut saw_digit = false;
    for part in token.split('.') {
        if part.is_empty() || !part.chars().all(|ch| ch.is_ascii_digit()) {
            return false;
        }
        saw_digit = true;
    }
    saw_digit
}

fn structural_block_has_explicit_toc_markers(block: &StructuredBlockRecord) -> bool {
    block_lines(block).iter().any(|line| {
        extract_toc_entry_parts_native(line.as_str()).is_some()
            || looks_dense_toc_line_native(line.as_str())
    })
}

fn structural_text_has_substantial_prose(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let words = normalized.split_whitespace().count();
    words >= 12
        && looks_like_sentence_native(normalized.as_str())
        && !looks_dense_toc_line_native(normalized.as_str())
        && !STRUCT_URLISH_RE.is_match(normalized.as_str())
}

pub(super) fn normalize_remaining_toc_records(pages: &mut [StructuredPageRecord]) {
    let page_count = pages.len();
    let scan_page_limit = page_count.min(20);
    for page_index in 0..scan_page_limit {
        let Some(page) = pages.get(page_index) else {
            continue;
        };
        if page_has_substantive_financial_table(page) {
            continue;
        }
        if !page_has_explicit_toc_cluster_native(page_index, page)
            && !structured_page_has_dense_toc_signals_native(page)
        {
            continue;
        }
        let Some(normalized) = rebuild_structured_toc_page_native(page, page_count) else {
            continue;
        };
        pages[page_index] = normalized;
    }
}

fn page_has_substantive_financial_table(page: &StructuredPageRecord) -> bool {
    page.iter().any(|block| {
        let Some(grid) = block.table_grid.as_ref() else {
            return false;
        };
        structured_grid_has_financial_numeric_shape(grid.as_slice())
    })
}

fn structured_grid_has_financial_numeric_shape(grid: &[Vec<String>]) -> bool {
    let max_cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    if max_cols < 6 {
        return false;
    }
    let joined = grid
        .iter()
        .flat_map(|row| row.iter())
        .map(|cell| normalize_spaces(cell).to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let label_hits = [
        "shareholding",
        "share holding",
        "promoter",
        "sub-total",
        "grand total",
        "public",
        "custodian",
    ]
    .iter()
    .filter(|needle| joined.contains(**needle))
    .count();
    if label_hits < 2 {
        return false;
    }

    let numeric_dense_rows = grid
        .iter()
        .filter(|row| {
            row.iter()
                .filter(|cell| markdown_table_cell_looks_numeric_like(cell))
                .count()
                >= 4
        })
        .count();
    numeric_dense_rows >= 2
}

fn structured_page_has_dense_toc_signals_native(page: &StructuredPageRecord) -> bool {
    let mut entry_like = 0usize;
    let mut heading_like = 0usize;
    for block in page {
        let lines = block_lines(block);
        for line in &lines {
            let normalized = normalize_spaces(line);
            if normalized.is_empty() || structured_text_is_printed_page_label_native(&normalized) {
                continue;
            }
            if is_explicit_contents_heading_native(&normalized) {
                heading_like += 1;
                continue;
            }
            if extract_toc_entry_parts_native(line).is_some() {
                entry_like += 1;
                continue;
            }
            if looks_tocish_line_native(&normalized) {
                heading_like += 1;
            }
        }
    }
    entry_like >= 4 && (heading_like >= 1 || entry_like >= 6)
}

#[derive(Debug, Clone)]
pub(super) struct TocListEntryNative {
    pub(super) text: String,
    pub(super) page: Option<String>,
}

fn rebuild_structured_toc_page_native(
    page: &StructuredPageRecord,
    page_count: usize,
) -> Option<StructuredPageRecord> {
    let mut toc_heading: Option<String> = None;
    let mut toc_entries: Vec<TocListEntryNative> = Vec::new();
    let mut passthrough_blocks: Vec<StructuredBlockRecord> = Vec::new();
    let mut pending_heading: Option<String> = None;
    let mut saw_toc_signal = false;

    let mut ordered_blocks: Vec<&StructuredBlockRecord> = page.iter().collect();
    ordered_blocks.sort_by(|left, right| {
        let left_top = left.bbox.map(|bbox| bbox.1).unwrap_or(f64::MAX);
        let right_top = right.bbox.map(|bbox| bbox.1).unwrap_or(f64::MAX);
        left_top
            .partial_cmp(&right_top)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let left_x = left.bbox.map(|bbox| bbox.0).unwrap_or(f64::MAX);
                let right_x = right.bbox.map(|bbox| bbox.0).unwrap_or(f64::MAX);
                left_x
                    .partial_cmp(&right_x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.index.cmp(&right.index))
    });

    for block in ordered_blocks {
        let mut block_had_toc = false;
        for line in &block.lines {
            let normalized = normalize_spaces(line.text.as_str());
            if normalized.is_empty() || structured_text_is_printed_page_label_native(&normalized) {
                continue;
            }

            if is_explicit_contents_heading_native(&normalized) {
                if toc_heading.is_none() {
                    toc_heading = Some(normalized);
                }
                saw_toc_signal = true;
                block_had_toc = true;
                continue;
            }

            if is_standalone_toc_page_number_native(&normalized) {
                if let Some(heading_text) = pending_heading.take() {
                    toc_entries.push(TocListEntryNative {
                        text: heading_text,
                        page: Some(normalized),
                    });
                    saw_toc_signal = true;
                    block_had_toc = true;
                    continue;
                }
            }

            if structured_text_is_front_matter_page_label(&normalized) {
                continue;
            }

            if let Some((entry_text, entry_page)) =
                extract_toc_entry_parts_native(line.text.as_str())
            {
                if let Some(pending_text) = pending_heading.take() {
                    toc_entries.push(TocListEntryNative {
                        text: pending_text,
                        page: None,
                    });
                }
                toc_entries.push(TocListEntryNative {
                    text: entry_text,
                    page: Some(entry_page),
                });
                saw_toc_signal = true;
                block_had_toc = true;
                continue;
            }

            if looks_tocish_line_native(&normalized) && !looks_like_sentence_native(&normalized) {
                if let Some(pending_text) = pending_heading.replace(normalized.clone()) {
                    toc_entries.push(TocListEntryNative {
                        text: pending_text,
                        page: None,
                    });
                }
                saw_toc_signal = true;
                block_had_toc = true;
                continue;
            }
        }

        if !block_had_toc
            && !structured_block_is_front_matter_page_label(block)
            && !structured_text_is_printed_page_label_native(
                normalize_spaces(block.text.as_str()).as_str(),
            )
        {
            passthrough_blocks.push(block.clone());
        }
    }

    if let Some(pending_text) = pending_heading.take() {
        toc_entries.push(TocListEntryNative {
            text: pending_text,
            page: None,
        });
    }
    toc_entries = repair_structured_toc_entries_native(toc_entries);

    if !saw_toc_signal
        || toc_entries.len() < 3
        || (toc_heading.is_none() && !page_numbers_read_as_contents(&toc_entries, page_count))
    {
        return None;
    }

    let mut normalized_page = Vec::new();
    let mut next_index = 0usize;

    if let Some(heading) = toc_heading {
        normalized_page.push(build_structured_toc_heading_block_native(
            next_index,
            heading.as_str(),
        ));
        next_index += 1;
    }

    if !toc_entries.is_empty() {
        normalized_page.push(build_structured_toc_list_block_native(
            next_index,
            &toc_entries,
        ));
        next_index += 1;
    }

    for mut block in passthrough_blocks {
        block.index = next_index;
        next_index += 1;
        normalized_page.push(block);
    }

    Some(normalized_page)
}

fn page_numbers_read_as_contents(entries: &[TocListEntryNative], page_count: usize) -> bool {
    let numbers: Vec<usize> = entries
        .iter()
        .filter_map(|entry| entry.page.as_deref()?.trim().parse().ok())
        .collect();
    if numbers.len() < 3 {
        return true;
    }
    let bound = page_count.saturating_mul(2).max(page_count + 60);
    let in_bounds = numbers.iter().filter(|&&number| number <= bound).count();
    let climbing = numbers.windows(2).filter(|pair| pair[0] <= pair[1]).count();
    in_bounds * 10 >= numbers.len() * 9 && climbing * 4 >= (numbers.len() - 1) * 3
}

fn build_structured_toc_heading_block_native(index: usize, heading: &str) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index,
        text: heading.to_string(),
        raw_lines: vec![heading.to_string()],
        line_sizes: vec![16.0],
        lines: vec![StructuredLineRecord {
            text: heading.to_string(),
            spans: vec![StructuredSpanRecord {
                text: heading.to_string(),
                size: 16.0,
                bold: true,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        }],
        bbox: None,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

fn build_structured_toc_list_block_native(
    index: usize,
    entries: &[TocListEntryNative],
) -> StructuredBlockRecord {
    let lines: Vec<String> = entries.iter().map(render_toc_list_entry_native).collect();
    StructuredBlockRecord {
        index,
        text: lines.join("\n"),
        raw_lines: lines.clone(),
        line_sizes: vec![11.0; lines.len()],
        lines: lines
            .into_iter()
            .map(|line| StructuredLineRecord {
                text: line.clone(),
                spans: vec![StructuredSpanRecord {
                    text: line,
                    size: 11.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            })
            .collect(),
        bbox: None,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

pub(super) fn render_toc_list_entry_native(entry: &TocListEntryNative) -> String {
    let text = normalize_spaces(entry.text.as_str());
    if let Some(page) = entry.page.as_deref() {
        format!("- {} ... {}", text, normalize_spaces(page))
    } else {
        format!("- {}", text)
    }
}

pub(super) fn repair_structured_toc_entries_native(
    entries: Vec<TocListEntryNative>,
) -> Vec<TocListEntryNative> {
    let mut repaired = Vec::with_capacity(entries.len());
    let mut index = 0usize;
    while index < entries.len() {
        let entry = &entries[index];
        let text = normalize_spaces(entry.text.as_str());

        if text.eq_ignore_ascii_case("part") {
            if let Some(next) = entries.get(index + 1) {
                if let Some(part_number) = parse_toc_part_number_fragment(next.text.as_str()) {
                    repaired.push(TocListEntryNative {
                        text: format!("PART {}", part_number),
                        page: None,
                    });
                    index += 2;
                    index = skip_toc_decorative_part_fragments(entries.as_slice(), index);
                    continue;
                }
            }
            index += 1;
            continue;
        }

        if let Some(part_number) = parse_toc_part_number_fragment(text.as_str()) {
            repaired.push(TocListEntryNative {
                text: format!("PART {}", part_number),
                page: entry.page.clone(),
            });
            index += 1;
            index = skip_toc_decorative_part_fragments(entries.as_slice(), index);
            continue;
        }

        repaired.push(TocListEntryNative {
            text,
            page: entry.page.clone(),
        });
        index += 1;
    }

    repaired
}

fn skip_toc_decorative_part_fragments(entries: &[TocListEntryNative], mut index: usize) -> usize {
    while let Some(entry) = entries.get(index) {
        let text = normalize_spaces(entry.text.as_str());
        if text.eq_ignore_ascii_case("part")
            || parse_toc_part_number_fragment(text.as_str()).is_some()
            || looks_numbered_toc_chapter_entry_native(text.as_str())
            || !looks_decorative_toc_part_fragment_native(text.as_str())
        {
            break;
        }
        index += 1;
    }
    index
}

fn parse_toc_part_number_fragment(text: &str) -> Option<String> {
    let normalized = normalize_spaces(text);
    let (number, suffix) = normalized.split_once(':')?;
    let number = number.trim();
    if number.is_empty()
        || number.chars().count() > 3
        || !number.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let suffix = suffix.trim();
    if suffix.is_empty() || looks_numbered_toc_chapter_entry_native(normalized.as_str()) {
        return None;
    }
    let letters = suffix.chars().filter(|ch| ch.is_alphabetic()).count();
    let uppercase = suffix.chars().filter(|ch| ch.is_uppercase()).count();
    if letters >= 2 && uppercase * 2 >= letters {
        Some(number.to_string())
    } else {
        None
    }
}

fn looks_numbered_toc_chapter_entry_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let mut parts = normalized.split_whitespace();
    let Some(first) = parts.next() else {
        return false;
    };
    first
        .trim_matches(|ch: char| matches!(ch, '.' | ')'))
        .chars()
        .all(|ch| ch.is_ascii_digit())
        && !first.contains(':')
        && parts.next().is_some()
}

fn looks_decorative_toc_part_fragment_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty()
        || normalized.chars().any(|ch| ch.is_ascii_digit())
        || looks_like_sentence_native(normalized.as_str())
    {
        return false;
    }
    let letters = normalized.chars().filter(|ch| ch.is_alphabetic()).count();
    let uppercase = normalized.chars().filter(|ch| ch.is_uppercase()).count();
    if letters == 1 && uppercase == 1 && normalized.chars().count() <= 3 {
        return true;
    }
    if letters < 2 || normalized.split_whitespace().count() > 5 {
        return false;
    }
    uppercase * 4 >= letters * 3
}

fn structured_text_is_front_matter_page_label(text: &str) -> bool {
    let compact: String = normalize_spaces(text)
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    !compact.is_empty()
        && compact.chars().count() <= 8
        && compact.chars().all(|ch| {
            ch.is_ascii_digit() || matches!(ch.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c')
        })
}

pub(super) fn structured_text_is_printed_page_label_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let lower = normalized.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("page ") else {
        return false;
    };
    let compact: String = rest.chars().filter(|ch| !ch.is_whitespace()).collect();
    !compact.is_empty()
        && compact.chars().count() <= 8
        && compact.chars().all(|ch| {
            ch.is_ascii_digit() || matches!(ch.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c')
        })
}

fn is_standalone_toc_page_number_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let compact: String = normalized
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    !compact.is_empty()
        && compact.chars().count() <= 6
        && compact.chars().all(|ch| {
            ch.is_ascii_digit() || matches!(ch.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c')
        })
}

fn is_dot_like_native(ch: char) -> bool {
    matches!(ch, '.' | '•' | '․' | '‥' | '…')
}

fn extract_toc_entry_parts_native(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    if trimmed.chars().filter(|ch| is_dot_like_native(*ch)).count() < 3 {
        return None;
    }

    let is_leader_char = |ch: char| ch.is_whitespace() || is_dot_like_native(ch);
    let compact = trimmed.trim_end_matches(is_leader_char);
    let page_start = compact
        .char_indices()
        .rev()
        .find(|&(_, ch)| is_leader_char(ch))
        .map_or(0, |(index, ch)| index + ch.len_utf8());
    let (before_page, page) = compact.split_at(page_start);
    if !looks_like_page_reference(page) || is_tail_of_dotted_number(before_page) {
        return None;
    }

    let title = before_page.trim_end_matches(is_leader_char).trim();
    (!title.is_empty()).then(|| (normalize_spaces(title), normalize_spaces(page)))
}

const MAX_PAGE_NUMBER_DIGITS: usize = 4;
const MAX_ROMAN_PAGE_LEN: usize = 8;

fn looks_like_page_reference(page: &str) -> bool {
    let made_of = |alphabet: &[u8]| page.bytes().all(|byte| alphabet.contains(&byte));
    if page.is_empty() {
        return false;
    }
    if page.bytes().all(|byte| byte.is_ascii_digit()) {
        return page.len() <= MAX_PAGE_NUMBER_DIGITS;
    }
    (made_of(b"ivxlc") || made_of(b"IVXLC")) && page.len() <= MAX_ROMAN_PAGE_LEN
}

fn is_tail_of_dotted_number(before_page: &str) -> bool {
    let mut tail = before_page.chars().rev();
    matches!(
        (tail.next(), tail.next()),
        (Some('.' | ','), Some(digit)) if digit.is_ascii_digit()
    )
}

fn suppress_early_toc_records(pages: &mut [StructuredPageRecord]) {
    let scan_page_limit = pages.len().min(12);
    if scan_page_limit == 0 {
        return;
    }

    let mut flat_positions = Vec::new();
    for (page_index, page) in pages.iter().take(scan_page_limit).enumerate() {
        for block_index in 0..page.len() {
            flat_positions.push((page_index, block_index));
        }
    }

    let Some(start_index) = find_structured_toc_cluster_start(pages, flat_positions.as_slice())
    else {
        return;
    };

    let mut end_index = start_index;
    let mut toc_entry_score = 0usize;
    for (flat_index, (page_index, block_index)) in
        flat_positions.iter().enumerate().skip(start_index)
    {
        let Some(block) = pages
            .get(*page_index)
            .and_then(|page| page.get(*block_index))
        else {
            break;
        };

        if flat_index == start_index && structured_block_is_toc_heading(block) {
            end_index = flat_index + 1;
            continue;
        }

        let block_score = structured_block_toc_entry_score(block);
        if block_score > 0 {
            toc_entry_score += block_score;
            end_index = flat_index + 1;
            continue;
        }

        if toc_entry_score == 0 && structured_block_is_front_matter_page_label(block) {
            end_index = flat_index + 1;
            continue;
        }

        break;
    }

    if toc_entry_score < 2 || end_index <= start_index {
        return;
    }

    let mut drop_by_page = vec![Vec::<usize>::new(); scan_page_limit];
    for (page_index, block_index) in flat_positions[start_index..end_index].iter().copied() {
        if let Some(indices) = drop_by_page.get_mut(page_index) {
            indices.push(block_index);
        }
    }

    for (page_index, drop_indices) in drop_by_page.into_iter().enumerate() {
        if drop_indices.is_empty() {
            continue;
        }
        let mut drop_indices = drop_indices;
        drop_indices.sort_unstable();
        let mut next_index = 0usize;
        let mut kept =
            Vec::with_capacity(pages[page_index].len().saturating_sub(drop_indices.len()));
        for (block_index, mut block) in pages[page_index].drain(..).enumerate() {
            if drop_indices.binary_search(&block_index).is_ok() {
                continue;
            }
            block.index = next_index;
            next_index += 1;
            kept.push(block);
        }
        pages[page_index] = kept;
    }
}

fn find_structured_toc_cluster_start(
    pages: &[StructuredPageRecord],
    flat_positions: &[(usize, usize)],
) -> Option<usize> {
    if let Some(index) = flat_positions.iter().position(|(page_index, block_index)| {
        pages
            .get(*page_index)
            .and_then(|page| page.get(*block_index))
            .is_some_and(structured_block_is_toc_heading)
    }) {
        return Some(index);
    }

    let mut run_start = None;
    let mut run_score = 0usize;
    for (flat_index, (page_index, block_index)) in flat_positions.iter().enumerate() {
        let score = pages
            .get(*page_index)
            .and_then(|page| page.get(*block_index))
            .map(structured_block_toc_entry_score)
            .unwrap_or(0);
        if score > 0 {
            run_start.get_or_insert(flat_index);
            run_score += score;
            if run_score >= 3 {
                return run_start;
            }
        } else {
            run_start = None;
            run_score = 0;
        }
    }
    None
}

pub(super) fn structured_block_is_toc_heading(block: &StructuredBlockRecord) -> bool {
    if block.table_grid.is_some() {
        return false;
    }
    let text = normalize_spaces(block.text.as_str());
    if is_explicit_contents_heading_native(text.as_str()) {
        return true;
    }
    block_lines(block)
        .first()
        .map(|line| is_explicit_contents_heading_native(normalize_spaces(line).as_str()))
        .unwrap_or(false)
}

pub(super) fn structured_block_toc_entry_score(block: &StructuredBlockRecord) -> usize {
    if block.table_grid.is_some() {
        return 0;
    }
    if looks_fused_toc_block_native(block) {
        return block_lines(block)
            .into_iter()
            .skip(1)
            .filter(|line| looks_tocish_line_native(line))
            .count()
            .max(1);
    }

    let lines = block_lines(block);
    if lines.is_empty() {
        return 0;
    }
    if lines.len() == 1 {
        let text = normalize_spaces(lines[0].as_str());
        if structured_block_is_front_matter_page_label(block)
            || is_explicit_contents_heading_native(text.as_str())
        {
            return 0;
        }
        return usize::from(looks_tocish_line_native(text.as_str()));
    }

    let tocish = lines
        .iter()
        .filter(|line| looks_tocish_line_native(line))
        .count();
    if tocish >= 2 && tocish * 2 >= lines.len().max(1) {
        tocish
    } else {
        0
    }
}

pub(super) fn structured_block_is_front_matter_page_label(block: &StructuredBlockRecord) -> bool {
    let text = normalize_spaces(block.text.as_str());
    if text.is_empty() || text.chars().count() > 12 {
        return false;
    }
    let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    !compact.is_empty()
        && compact
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, 'i' | 'v' | 'x' | 'I' | 'V' | 'X'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toc_entry(text: &str) -> Option<(String, String)> {
        extract_toc_entry_parts_native(text)
    }

    fn page_of_lines(lines: &[&str]) -> StructuredPageRecord {
        vec![StructuredBlockRecord {
            index: 0,
            text: lines.join(
                "
",
            ),
            raw_lines: lines.iter().map(|line| line.to_string()).collect(),
            line_sizes: vec![10.0; lines.len()],
            lines: lines
                .iter()
                .map(|line| StructuredLineRecord {
                    text: line.to_string(),
                    spans: Vec::new(),
                    math_kind: None,
                    math_tex: None,
                })
                .collect(),
            bbox: Some((72.0, 72.0, 520.0, 400.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }]
    }

    const REFERENCES: [&str; 4] = [
        "Alpha, B. and Gamma, D. Learning to rank scanned pages. In Proceedings of ACL, 2019",
        "Delta, E. Visual retrieval at scale. arXiv preprint arXiv:2301.00001, 2023",
        "Epsilon, F. and Eta, H. A survey of layout models. In CVPR, 2021",
        "Zeta, G. and Theta, K. Contrastive pretraining for pages. In ICLR, 2020",
    ];

    #[test]
    fn a_reference_list_is_not_rebuilt_as_contents() {
        assert!(REFERENCES.iter().all(|line| toc_entry(line).is_some()));
        assert!(rebuild_structured_toc_page_native(&page_of_lines(&REFERENCES), 16).is_none());
    }

    #[test]
    fn climbing_page_numbers_rebuild_an_untitled_contents_page() {
        let page = page_of_lines(&[
            "Getting started .......... 1",
            "Ownership and borrowing .......... 14",
            "Error handling .......... 37",
            "Concurrency .......... 52",
        ]);
        let rebuilt = rebuild_structured_toc_page_native(&page, 120).expect("contents page");
        assert!(rebuilt[0].text.contains("Ownership and borrowing"));
    }

    #[test]
    fn toc_entry_parser_reads_dot_leader_entries() {
        assert_eq!(
            toc_entry("Introduction .......... 3"),
            Some(("Introduction".to_string(), "3".to_string()))
        );
        assert_eq!(
            toc_entry("2.1 Getting started . . . . . 15"),
            Some(("2.1 Getting started".to_string(), "15".to_string()))
        );
        assert_eq!(
            toc_entry("Preface ......... xi"),
            Some(("Preface".to_string(), "xi".to_string()))
        );
    }

    #[test]
    fn toc_entry_parser_rejects_a_number_that_is_not_the_last_token() {
        assert_eq!(
            toc_entry("Elm Street 10, Bl. C, Ap. 6, holder of identity card series AB no. 998877,"),
            None
        );
        assert_eq!(
            toc_entry("1. Jane Roe, citizen, born on 30.09.1989, living at 3 Oak Street, Ap."),
            None
        );
    }

    #[test]
    fn toc_entry_parser_rejects_identifiers_dates_and_decimals_as_page_numbers() {
        assert_eq!(
            toc_entry(
                "issued on 05.05.2020, valid until 05.05.2030, personal number 1900101123456"
            ),
            None
        );
        assert_eq!(
            toc_entry("issued by the city office in Elm St. on 15.08.2019"),
            None
        );
        assert_eq!(toc_entry("Interest expense 512.40 498.10 530.75"), None);
    }
}
