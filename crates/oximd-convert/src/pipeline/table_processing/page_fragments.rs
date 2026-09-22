use std::borrow::Cow;

use super::*;

#[derive(Clone, Copy)]
struct FragmentMergeContext<'a> {
    left: &'a StructuredBlockRecord,
    right: &'a StructuredBlockRecord,
    left_lines: &'a [String],
    right_lines: &'a [String],
    left_monospace_ratio: f64,
    right_monospace_ratio: f64,
    vertical_gap: f64,
    left_edge_delta: f64,
    overlap_ratio: f64,
    left_size: f64,
    right_size: f64,
}

const MIN_INDEX_PAGE_ENTRIES: usize = 8;

pub(in crate::pipeline) fn closes_an_index_entry(block: &StructuredBlockRecord) -> bool {
    block_lines(block)
        .last()
        .is_some_and(|line| oximd_core::ends_with_page_reference(line))
}

fn heads_an_index_group(block: &StructuredBlockRecord) -> bool {
    let mut letters = block.text.trim().chars();
    letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none()
}

pub(in crate::pipeline) fn is_index_page(page: &[StructuredBlockRecord]) -> bool {
    let entries = page
        .iter()
        .filter(|block| closes_an_index_entry(block))
        .count();
    entries >= MIN_INDEX_PAGE_ENTRIES && entries * 5 >= page.len() * 3
}

pub(in crate::pipeline) fn assemble_document_page_fragments(
    pages: &[StructuredPageRecord],
) -> StructuredDocumentRecord {
    pages
        .par_iter()
        .cloned()
        .map(assemble_adjacent_page_fragments)
        .collect()
}

pub(in crate::pipeline) fn assemble_adjacent_page_fragments(
    page: StructuredPageRecord,
) -> StructuredPageRecord {
    if page.len() < 2 {
        return reindex_page_blocks(page);
    }

    let index_page = is_index_page(&page);

    let mut merged = Vec::with_capacity(page.len());
    let mut index = 0usize;

    while index < page.len() {
        let mut current = page[index].clone();
        while index + 1 < page.len() {
            if index_page && (closes_an_index_entry(&current) || heads_an_index_group(&current)) {
                break;
            }
            let Some(kind) = classify_adjacent_fragment_merge(&current, &page[index + 1]) else {
                break;
            };
            current = merge_adjacent_plain_blocks(&current, &page[index + 1], kind);
            index += 1;
        }
        merged.push(current);
        index += 1;
    }

    reindex_page_blocks(merged)
}

pub(in crate::pipeline) fn classify_adjacent_fragment_merge(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
) -> Option<AdjacentFragmentMergeKind> {
    let furniture =
        |block: &StructuredBlockRecord| block.semantic_role.as_deref() == Some("furniture");
    if left.table_grid.is_some()
        || right.table_grid.is_some()
        || left.table_type.is_some()
        || right.table_type.is_some()
        || furniture(left)
        || furniture(right)
    {
        return None;
    }

    let (vertical_gap, left_edge_delta, overlap_ratio) = adjacent_fragment_geometry(left, right)?;

    let left_size = average_positive_line_size(left.line_sizes.as_slice(), 10.0);
    let right_size = average_positive_line_size(right.line_sizes.as_slice(), left_size);
    let size_ratio = left_size.min(right_size) / left_size.max(right_size).max(1.0);
    if size_ratio < 0.78 {
        return None;
    }

    let hard_gap_limit = (left_size.max(right_size) * 1.45).clamp(10.0, 30.0);
    if vertical_gap > hard_gap_limit {
        return None;
    }
    if overlap_ratio < 0.28 && left_edge_delta > 32.0 {
        return None;
    }

    let left_lines = block_lines(left);
    let right_lines = block_lines(right);
    if left_lines.is_empty() || right_lines.is_empty() {
        return None;
    }

    let standard_gap_limit = (left_size.max(right_size) * 0.9).clamp(8.0, 22.0);
    let left_monospace_ratio = block_monospace_ratio(left);
    let right_monospace_ratio = block_monospace_ratio(right);
    let merge_context = FragmentMergeContext {
        left,
        right,
        left_lines: left_lines.as_slice(),
        right_lines: right_lines.as_slice(),
        left_monospace_ratio,
        right_monospace_ratio,
        vertical_gap,
        left_edge_delta,
        overlap_ratio,
        left_size,
        right_size,
    };
    if vertical_gap <= standard_gap_limit && should_merge_code_fragments(&merge_context) {
        return Some(AdjacentFragmentMergeKind::Code);
    }
    if left_monospace_ratio >= 0.55 || right_monospace_ratio >= 0.55 {
        return None;
    }

    if vertical_gap <= standard_gap_limit
        && should_merge_heading_fragments(
            left,
            right,
            left_lines.as_slice(),
            right_lines.as_slice(),
        )
    {
        return Some(AdjacentFragmentMergeKind::Heading);
    }
    if should_merge_block_continuation_fragments(&merge_context) {
        return Some(AdjacentFragmentMergeKind::Continuation);
    }
    if vertical_gap <= standard_gap_limit
        && should_merge_prose_fragments(left_lines.as_slice(), right_lines.as_slice())
    {
        return Some(AdjacentFragmentMergeKind::Prose);
    }
    None
}

pub(in crate::pipeline) fn adjacent_fragment_geometry(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
) -> Option<(f64, f64, f64)> {
    let (left_x0, _left_y0, left_x1, left_y1) = left.bbox?;
    let (right_x0, right_y0, right_x1, right_y1) = right.bbox?;
    let raw_vertical_gap = right_y0 - left_y1;
    let same_row_overlap = left_y1.min(right_y1) - _left_y0.max(right_y0);
    if raw_vertical_gap < -4.0 && same_row_overlap < -4.0 {
        return None;
    }
    let vertical_gap = raw_vertical_gap.max(0.0);

    let left_width = (left_x1 - left_x0).max(1.0);
    let right_width = (right_x1 - right_x0).max(1.0);
    let overlap = (left_x1.min(right_x1) - left_x0.max(right_x0)).max(0.0);
    let overlap_ratio = overlap / left_width.min(right_width);
    Some((vertical_gap, (left_x0 - right_x0).abs(), overlap_ratio))
}

pub(in crate::pipeline) fn block_monospace_ratio(block: &StructuredBlockRecord) -> f64 {
    let mut total = 0usize;
    let mut monospace = 0usize;
    for line in &block.lines {
        for span in &line.spans {
            total += 1;
            if span.is_monospace {
                monospace += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        monospace as f64 / total as f64
    }
}

struct CodeMarks {
    keyword: bool,
    prompt: bool,
    operator: bool,
    preprocessor: bool,
    shebang: bool,
    c_family: bool,
    shell: bool,
    braces: bool,
    call_shape: bool,
    assignment: bool,
    comment: bool,
}

impl CodeMarks {
    fn of(stripped: &str) -> Self {
        Self {
            keyword: oximd_markdown::starts_with_code_keyword(stripped),
            prompt: CODE_PROMPT_RE.is_match(stripped),
            operator: CODE_OPERATOR_RE.is_match(stripped),
            preprocessor: oximd_markdown::looks_like_c_preprocessor_line(stripped),
            shebang: oximd_markdown::looks_like_shebang_line(stripped),
            c_family: oximd_markdown::looks_like_c_family_code_line(stripped),
            shell: oximd_markdown::looks_like_shell_command_signal(stripped),
            braces: stripped.contains('{') || stripped.contains('}'),
            call_shape: stripped.contains('(') && stripped.contains(')'),
            assignment: stripped.contains('='),
            comment: stripped.starts_with("//") || stripped.starts_with("/*"),
        }
    }

    fn structural(&self) -> bool {
        self.keyword
            || self.prompt
            || self.operator
            || self.preprocessor
            || self.shebang
            || self.c_family
            || self.shell
            || self.braces
            || self.assignment
            || self.call_shape
            || self.comment
    }
}

pub(in crate::pipeline) struct CodeLineSignals {
    pub(in crate::pipeline) is_code: bool,
    pub(in crate::pipeline) is_strong: bool,
    pub(in crate::pipeline) structural: bool,
}

pub(in crate::pipeline) fn code_line_signals(line: &str, mono_ratio: f64) -> CodeLineSignals {
    let stripped = line.trim();
    let marks = CodeMarks::of(stripped);
    let structural = marks.structural();
    let prose = CodeLineSignals {
        is_code: false,
        is_strong: false,
        structural,
    };
    if stripped.is_empty() {
        return prose;
    }
    let has_rust_attribute =
        (stripped.starts_with("#[") || stripped.starts_with("#![")) && stripped.contains(']');
    if stripped.starts_with("```")
        || stripped.starts_with('|')
        || (stripped.starts_with('#')
            && !marks.preprocessor
            && !marks.shebang
            && !has_rust_attribute)
        || starts_with_list_marker(stripped)
    {
        return prose;
    }

    let leading_ws = line.chars().take_while(|ch| ch.is_whitespace()).count();
    let token_count = stripped.split_whitespace().count();
    if !structural && leading_ws == 0 && token_count >= 4 {
        return prose;
    }

    let mut score = 0i32;
    let mut strong = false;
    if marks.preprocessor || marks.shebang || has_rust_attribute {
        score += 3;
        strong = true;
    }
    if marks.c_family {
        score += 3;
        strong = true;
    }
    if leading_ws >= 4 {
        score += 2;
        strong = true;
    }
    if mono_ratio >= 0.6 {
        score += 1;
        if structural || leading_ws >= 4 {
            score += 2;
            strong = true;
        }
    } else if mono_ratio >= 0.35 {
        score += 1;
    }
    if marks.keyword {
        score += 3;
        strong = true;
    }
    if marks.prompt {
        score += 2;
        strong = true;
    }
    if marks.operator {
        score += 2;
    }
    if marks.braces {
        score += 2;
    }
    if marks.call_shape {
        score += 1;
    }
    if marks.assignment {
        score += 1;
    }
    if marks.comment {
        score += 2;
        strong = true;
    }
    if marks.shell {
        score += 3;
        strong = true;
    }

    let mut alpha = 0usize;
    let mut other = 0usize;
    for ch in stripped.chars() {
        if ch.is_alphanumeric() {
            alpha += 1;
        } else if !ch.is_whitespace() {
            other += 1;
        }
    }
    let denom = alpha + other;
    if denom > 0 {
        let ratio = other as f64 / denom as f64;
        if ratio >= 0.35 && stripped.chars().count() <= 120 {
            score += 1;
        }
    }

    let total_token_len = stripped.split_whitespace().map(str::len).sum::<usize>();
    let avg_token_len = if token_count == 0 {
        0.0
    } else {
        total_token_len as f64 / token_count as f64
    };
    let looks_like_spaced_prose = mono_ratio >= 0.6
        && !structural
        && leading_ws == 0
        && token_count >= 4
        && avg_token_len <= 2.4;
    if looks_like_spaced_prose {
        return prose;
    }

    CodeLineSignals {
        is_code: score >= 2 && (structural || leading_ws >= 4 || mono_ratio >= 0.6),
        is_strong: strong || score >= 4,
        structural,
    }
}

pub(in crate::pipeline) fn line_ends_with_code_joiner(text: &str) -> bool {
    let trimmed = text.trim_end();
    trimmed.ends_with('(')
        || trimmed.ends_with('[')
        || trimmed.ends_with('{')
        || trimmed.ends_with(',')
        || trimmed.ends_with('\\')
        || trimmed.ends_with("::")
        || trimmed.ends_with("=>")
        || trimmed.ends_with("->")
}

pub(in crate::pipeline) fn block_code_stats(
    block: &StructuredBlockRecord,
) -> Option<CodeFragmentStats> {
    let lines: Cow<'_, [String]> = if block.raw_lines.is_empty() {
        Cow::Owned(
            block
                .text
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect(),
        )
    } else {
        Cow::Borrowed(block.raw_lines.as_slice())
    };
    (!lines.is_empty())
        .then(|| block_code_fragment_stats(block, &lines, block_monospace_ratio(block)))
}

pub(in crate::pipeline) fn block_code_fragment_stats(
    block: &StructuredBlockRecord,
    lines: &[String],
    monospace_ratio: f64,
) -> CodeFragmentStats {
    let mut stats = CodeFragmentStats {
        monospace_ratio,
        ..CodeFragmentStats::default()
    };
    let mut first_indent = None;
    let mut last_non_empty = None::<&str>;

    for (index, line) in lines.iter().enumerate() {
        let raw = line.as_str();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        stats.non_empty += 1;
        if first_indent.is_none() {
            stats.first_line_continuation =
                oximd_markdown::looks_like_code_continuation_line(trimmed);
            first_indent = Some(raw.chars().take_while(|ch| ch.is_whitespace()).count());
        }

        let line_mono_ratio = block
            .lines
            .get(index)
            .map(oximd_markdown::line_monospace_ratio)
            .filter(|ratio| *ratio > 0.0)
            .unwrap_or(monospace_ratio);
        let signals = code_line_signals(raw, line_mono_ratio);
        let continuation = oximd_markdown::looks_like_code_continuation_line(raw);
        if signals.is_code {
            stats.code_lines += 1;
        }
        if signals.is_strong {
            stats.strong_lines += 1;
        }
        if signals.structural {
            stats.structural_lines += 1;
        }
        if continuation {
            stats.continuation_lines += 1;
        }
        if !signals.is_code && !continuation && looks_like_sentence(trimmed) {
            stats.prose_lines += 1;
        }
        last_non_empty = Some(trimmed);
    }

    stats.first_indent = first_indent.unwrap_or(0);
    stats.ends_with_code_joiner = last_non_empty
        .map(line_ends_with_code_joiner)
        .unwrap_or(false);
    stats
}

pub(in crate::pipeline) fn normalized_block_joined_text(lines: &[String]) -> String {
    normalize_spaces(&lines.join(" "))
}

pub(in crate::pipeline) fn looks_short_heading_fragment(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 64 || normalized.contains('.') {
        return false;
    }
    let words = normalized.split_whitespace().count();
    if words == 0 || words > 8 {
        return false;
    }
    looks_like_heading_line_normalized(&normalized)
        || looks_numbered_heading_normalized(&normalized)
}

pub(in crate::pipeline) fn should_merge_heading_fragments(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
    left_lines: &[String],
    right_lines: &[String],
) -> bool {
    if left_lines.len() + right_lines.len() > 3 {
        return false;
    }

    let left_joined = normalized_block_joined_text(left_lines);
    let right_joined = normalized_block_joined_text(right_lines);
    let merged = normalize_spaces(&format!("{left_joined} {right_joined}"));
    if merged.is_empty() || merged.chars().count() > 120 {
        return false;
    }

    let left_sentence_like = looks_like_sentence(left.text.trim());
    let right_sentence_like = looks_like_sentence(right.text.trim());
    if left_sentence_like || right_sentence_like {
        return false;
    }

    if looks_letter_spaced_heading_run(merged.as_str())
        || looks_letter_spaced_heading_run(right_joined.as_str())
    {
        let collapsed = collapse_spaced_letter_tokens(merged.as_str());
        return reads_as_heading(collapsed.as_str())
            || looks_numbered_heading_normalized(collapsed.as_str())
            || reads_as_heading(merged.as_str());
    }

    if !looks_short_heading_fragment(&left_joined) || !looks_short_heading_fragment(&right_joined) {
        return false;
    }

    looks_like_heading_line_normalized(&merged) || looks_numbered_heading_normalized(&merged)
}

pub(in crate::pipeline) fn looks_letter_spaced_heading_run(text: &str) -> bool {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() < 2 {
        return false;
    }
    let single_letter = tokens
        .iter()
        .filter(|token| {
            let mut chars = token.chars();
            matches!(chars.next(), Some(ch) if ch.is_alphabetic()) && chars.next().is_none()
        })
        .count();
    single_letter >= 2 && single_letter * 2 >= tokens.len()
}

pub(in crate::pipeline) fn collapse_spaced_letter_tokens(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let token = tokens[index];
        let is_single_alpha = {
            let mut chars = token.chars();
            matches!(chars.next(), Some(ch) if ch.is_alphabetic()) && chars.next().is_none()
        };
        if is_single_alpha {
            let mut run = String::new();
            while index < tokens.len() {
                let current = tokens[index];
                let current_single = {
                    let mut chars = current.chars();
                    matches!(chars.next(), Some(ch) if ch.is_alphabetic()) && chars.next().is_none()
                };
                if !current_single {
                    break;
                }
                run.push_str(current);
                index += 1;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(run.as_str());
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(token);
        index += 1;
    }
    out
}

pub(in crate::pipeline) fn starts_sentence_continuation(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    let stripped = strip_leading_continuation_wrappers(normalized.as_str());
    let mut chars = stripped.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first.is_lowercase() || matches!(first, ',' | ';' | ':' | ')' | ']' | '"' | '\'') {
        return true;
    }
    let lower = stripped.to_ascii_lowercase();
    [
        "and ", "or ", "to ", "of ", "for ", "with ", "in ", "on ", "the ", "a ",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

pub(in crate::pipeline) fn strip_leading_continuation_wrappers(text: &str) -> &str {
    let trimmed = text.trim_start();
    let mut start = 0usize;
    for (index, ch) in trimmed.char_indices() {
        if matches!(ch, '(' | '[' | '{' | '"' | '“' | '‘') {
            start = index + ch.len_utf8();
            continue;
        }
        break;
    }
    &trimmed[start..]
}

pub(in crate::pipeline) fn text_has_unclosed_delimiters(text: &str) -> bool {
    let mut paren_balance = 0i32;
    let mut bracket_balance = 0i32;
    let mut brace_balance = 0i32;
    let mut ascii_quotes = 0usize;
    let mut curly_open_quotes = 0usize;
    let mut curly_close_quotes = 0usize;
    let mut curly_open_single_quotes = 0usize;
    let mut curly_close_single_quotes = 0usize;

    for ch in text.chars() {
        match ch {
            '(' => paren_balance += 1,
            ')' => paren_balance -= 1,
            '[' => bracket_balance += 1,
            ']' => bracket_balance -= 1,
            '{' => brace_balance += 1,
            '}' => brace_balance -= 1,
            '"' => ascii_quotes += 1,
            '“' => curly_open_quotes += 1,
            '”' => curly_close_quotes += 1,
            '‘' => curly_open_single_quotes += 1,
            '’' => curly_close_single_quotes += 1,
            _ => {}
        }
    }

    paren_balance > 0
        || bracket_balance > 0
        || brace_balance > 0
        || ascii_quotes % 2 == 1
        || curly_open_quotes > curly_close_quotes
        || curly_open_single_quotes > curly_close_single_quotes
}

pub(in crate::pipeline) fn ends_with_open_clause(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let trimmed = normalized.trim_end();
    let Some(last) = trimmed.chars().last() else {
        return false;
    };
    matches!(last, '-' | '/' | '(' | '[' | '{' | ':' | ',') || text_has_unclosed_delimiters(trimmed)
}

pub(in crate::pipeline) fn starts_word_continuation_fragment(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let stripped = strip_leading_continuation_wrappers(normalized.as_str());
    stripped
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric() && ch.is_lowercase())
}

pub(in crate::pipeline) fn trailing_hyphen_starts_lexical_continuation(
    left: &str,
    right: &str,
) -> bool {
    let left_trimmed = left.trim_end();
    if !left_trimmed.ends_with('-') {
        return false;
    }
    right
        .trim_start()
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase())
}

pub(in crate::pipeline) fn starts_hyphen_boundary_fragment(text: &str) -> bool {
    text.trim_start()
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric())
}

pub(in crate::pipeline) fn join_adjacent_fragment_lines(left: &str, right: &str) -> String {
    let left_norm = normalize_spaces(left);
    let right_norm = normalize_spaces(right);
    if left_norm.is_empty() {
        return right_norm;
    }
    if right_norm.is_empty() {
        return left_norm;
    }

    let stripped_right = strip_leading_continuation_wrappers(right_norm.as_str());
    if trailing_hyphen_starts_lexical_continuation(left_norm.as_str(), right_norm.as_str()) {
        let mut merged = left_norm.trim_end().to_string();
        merged.pop();
        merged.push_str(stripped_right);
        return normalize_spaces(merged.as_str());
    }

    let left_last = left_norm.trim_end().chars().last();
    let right_first = stripped_right.chars().next();
    let join_without_space = matches!(left_last, Some('-' | '/' | '(' | '[' | '{'))
        || right_first.is_some_and(is_adjacent_continuation_punctuation);

    if join_without_space {
        normalize_spaces(format!("{left_norm}{right_norm}").as_str())
    } else {
        normalize_spaces(format!("{left_norm} {right_norm}").as_str())
    }
}

pub(in crate::pipeline) fn is_adjacent_continuation_punctuation(ch: char) -> bool {
    matches!(ch, ',' | ';' | ':' | ')' | ']' | '}' | '%' | '"' | '\'')
}

fn should_merge_code_fragments(context: &FragmentMergeContext<'_>) -> bool {
    let FragmentMergeContext {
        left,
        right,
        left_lines,
        right_lines,
        left_monospace_ratio,
        right_monospace_ratio,
        vertical_gap,
        left_edge_delta,
        overlap_ratio,
        left_size,
        right_size,
    } = *context;
    let left_stats = block_code_fragment_stats(left, left_lines, left_monospace_ratio);
    let right_stats = block_code_fragment_stats(right, right_lines, right_monospace_ratio);
    if left_stats.non_empty == 0 || right_stats.non_empty == 0 {
        return false;
    }
    if left_stats.is_obviously_prose() || right_stats.is_obviously_prose() {
        return false;
    }

    let code_signal_present = left_monospace_ratio >= 0.35
        || right_monospace_ratio >= 0.35
        || left_stats.strong_lines > 0
        || right_stats.strong_lines > 0
        || left_stats.structural_lines > 0
        || right_stats.structural_lines > 0;
    if !code_signal_present {
        return false;
    }

    let max_gap = (left_size.max(right_size) * 1.15).clamp(8.0, 24.0);
    if vertical_gap > max_gap {
        return false;
    }

    let indent_delta = left_stats.first_indent.abs_diff(right_stats.first_indent);
    let left_x0 = left.bbox.map(|bbox| bbox.0).unwrap_or(0.0);
    let right_x0 = right.bbox.map(|bbox| bbox.0).unwrap_or(left_x0);
    let same_code_region = overlap_ratio >= 0.45
        || left_edge_delta <= 30.0
        || (indent_delta <= 8 && right_x0 + 2.0 >= left_x0 - 24.0);
    if !same_code_region {
        return false;
    }

    let left_code_like = left_stats.looks_like_code();
    let right_code_like = right_stats.looks_like_code();
    let right_continuation =
        right_stats.first_line_continuation || right_stats.continuation_lines > 0;
    if !(left_code_like && (right_code_like || right_continuation || right_monospace_ratio >= 0.75)
        || (left_stats.ends_with_code_joiner && (right_code_like || right_continuation)))
    {
        return false;
    }

    let merged = normalize_spaces(&format!(
        "{} {}",
        normalized_block_joined_text(left_lines),
        normalized_block_joined_text(right_lines)
    ));
    !merged.is_empty() && !looks_numbered_heading_normalized(&merged) && !is_list_block(&[merged])
}

pub(in crate::pipeline) fn should_merge_prose_fragments(
    left_lines: &[String],
    right_lines: &[String],
) -> bool {
    if left_lines.len() > 2 || right_lines.len() > 2 {
        return false;
    }

    let left_joined = normalized_block_joined_text(left_lines);
    let right_joined = normalized_block_joined_text(right_lines);
    if left_joined.is_empty() || right_joined.is_empty() {
        return false;
    }
    if looks_short_heading_fragment(&left_joined) && looks_short_heading_fragment(&right_joined) {
        return false;
    }

    let Some(last_char) = trim_closing_marks(&left_joined).chars().last() else {
        return false;
    };
    if matches!(last_char, '.' | '!' | '?' | ';' | ':') {
        return false;
    }
    if !starts_sentence_continuation(&right_joined) {
        return false;
    }

    let merged = normalize_spaces(&format!("{left_joined} {right_joined}"));
    looks_like_sentence(&merged)
        && !reads_as_heading(&merged)
        && !looks_numbered_heading_normalized(&merged)
}

fn should_merge_block_continuation_fragments(context: &FragmentMergeContext<'_>) -> bool {
    let FragmentMergeContext {
        left,
        right,
        left_lines,
        right_lines,
        vertical_gap,
        left_edge_delta,
        overlap_ratio,
        left_size,
        right_size,
        ..
    } = *context;
    if left_lines.len() > 3 || right_lines.len() > 3 {
        return false;
    }

    let left_joined = normalized_block_joined_text(left_lines);
    let right_joined = normalized_block_joined_text(right_lines);
    if left_joined.is_empty() || right_joined.is_empty() {
        return false;
    }
    if looks_short_heading_fragment(&left_joined) && looks_short_heading_fragment(&right_joined) {
        return false;
    }
    if reads_as_heading(&right_joined)
        || looks_numbered_heading_normalized(&right_joined)
        || looks_table_like_numeric_row(right_joined.as_str())
        || is_list_block(std::slice::from_ref(&right_joined))
    {
        return false;
    }

    let continuation_gap_limit = (left_size.max(right_size) * 1.45).clamp(10.0, 30.0);
    if vertical_gap > continuation_gap_limit {
        return false;
    }
    if overlap_ratio < 0.28 && left_edge_delta > 32.0 {
        return false;
    }

    let hyphen_boundary = left_joined.trim_end().ends_with('-')
        && starts_hyphen_boundary_fragment(right_joined.as_str());
    let open_clause = ends_with_open_clause(left_joined.as_str())
        && (starts_sentence_continuation(right_joined.as_str())
            || starts_word_continuation_fragment(right_joined.as_str()));
    let incomplete_sentence = !matches!(
        trim_closing_marks(&left_joined).chars().last(),
        Some('.' | '!' | '?' | ';')
    ) && starts_sentence_continuation(right_joined.as_str());
    let math_continuation = block_has_math_annotations(left) || block_has_math_annotations(right);

    if !(hyphen_boundary || open_clause || incomplete_sentence) {
        return false;
    }

    let merged = join_adjacent_fragment_lines(left_joined.as_str(), right_joined.as_str());
    !merged.is_empty()
        && merged.chars().count() <= 240
        && !reads_as_heading(&merged)
        && !looks_numbered_heading_normalized(&merged)
        && !is_list_block(std::slice::from_ref(&merged))
        && (looks_like_sentence(&merged) || hyphen_boundary || open_clause || math_continuation)
        && !block_is_all_bold(left)
        && !block_is_all_bold(right)
}

pub(in crate::pipeline) fn block_has_math_annotations(block: &StructuredBlockRecord) -> bool {
    block
        .lines
        .iter()
        .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
}

#[derive(Clone)]
pub(in crate::pipeline) struct MergedPlainLineStyle {
    size: f64,
    bold: bool,
    italic: bool,
    is_monospace: bool,
    math_kind: Option<String>,
    math_tex: Option<String>,
}

pub(in crate::pipeline) fn synthetic_line_record(
    text: String,
    style: MergedPlainLineStyle,
) -> StructuredLineRecord {
    StructuredLineRecord {
        text: text.clone(),
        spans: vec![StructuredSpanRecord {
            text,
            size: style.size,
            bold: style.bold,
            italic: style.italic,
            is_monospace: style.is_monospace,
            is_math: false,
            bbox: None,
        }],
        math_kind: style.math_kind,
        math_tex: style.math_tex,
    }
}

pub(in crate::pipeline) fn merged_bbox(
    left: Option<(f64, f64, f64, f64)>,
    right: Option<(f64, f64, f64, f64)>,
) -> Option<(f64, f64, f64, f64)> {
    match (left, right) {
        (Some((lx0, ly0, lx1, ly1)), Some((rx0, ry0, rx1, ry1))) => {
            Some((lx0.min(rx0), ly0.min(ry0), lx1.max(rx1), ly1.max(ry1)))
        }
        (Some(bbox), None) | (None, Some(bbox)) => Some(bbox),
        (None, None) => None,
    }
}

pub(in crate::pipeline) fn block_line_sizes_for_merge(
    block: &StructuredBlockRecord,
    line_count: usize,
) -> Vec<f64> {
    if line_count == 0 {
        return Vec::new();
    }
    if block.line_sizes.len() == line_count {
        return block.line_sizes.clone();
    }
    let size = average_positive_line_size(block.line_sizes.as_slice(), 10.0);
    vec![size; line_count]
}

pub(in crate::pipeline) fn merge_adjacent_plain_blocks(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
    kind: AdjacentFragmentMergeKind,
) -> StructuredBlockRecord {
    let left_lines = block_lines(left);
    let right_lines = block_lines(right);
    if matches!(kind, AdjacentFragmentMergeKind::Heading)
        && left_lines.len() <= 1
        && right_lines.len() <= 1
    {
        let merged_text = normalize_spaces(&format!(
            "{} {}",
            left_lines.first().map(String::as_str).unwrap_or_default(),
            right_lines.first().map(String::as_str).unwrap_or_default()
        ));
        let fused = if looks_letter_spaced_heading_run(merged_text.as_str()) {
            collapse_spaced_letter_tokens(merged_text.as_str())
        } else {
            merged_text
        };
        let size = average_positive_line_size(
            &[
                average_positive_line_size(left.line_sizes.as_slice(), 10.0),
                average_positive_line_size(right.line_sizes.as_slice(), 10.0),
            ],
            10.0,
        );
        let mut block = rebuild_plain_block_text(left, fused);
        block.line_sizes = vec![size];
        if let Some(bbox) = merged_bbox(left.bbox, right.bbox) {
            block.bbox = Some(bbox);
        }
        return block;
    }
    let mut raw_lines = left_lines.clone();
    raw_lines.extend(right_lines.clone());

    let mut line_sizes = block_line_sizes_for_merge(left, left_lines.len());
    line_sizes.extend(block_line_sizes_for_merge(right, right_lines.len()));

    let mut lines = left.lines.clone();
    lines.extend(right.lines.clone());
    if lines.is_empty() {
        let fallback_size = average_positive_line_size(line_sizes.as_slice(), 10.0);
        lines = raw_lines
            .iter()
            .map(|line| {
                synthetic_line_record(
                    line.clone(),
                    MergedPlainLineStyle {
                        size: fallback_size,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        math_kind: None,
                        math_tex: None,
                    },
                )
            })
            .collect();
    }

    StructuredBlockRecord {
        index: left.index,
        text: raw_lines.join("\n"),
        raw_lines,
        line_sizes,
        lines,
        bbox: merged_bbox(left.bbox, right.bbox),
        table_grid: None,
        table_type: None,
        table_score: left.table_score.max(right.table_score),
        semantic_role: None,
    }
}

fn reads_as_heading(text: &str) -> bool {
    let unquoted = text.trim_end_matches(['"', '\'', '”', '’', ')', ']', '*']);
    !unquoted.ends_with(['?', '？']) && looks_like_heading_line_normalized(text)
}
