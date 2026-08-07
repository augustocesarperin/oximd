use super::*;

#[derive(Clone, Debug)]
pub(in crate::pipeline) struct BlockSemanticsNative {
    pub(in crate::pipeline) kind: BlockKind,
    pub(in crate::pipeline) heading_level: Option<usize>,
    pub(in crate::pipeline) heading_text: Option<String>,
    pub(in crate::pipeline) heading_line_count: usize,
    pub(in crate::pipeline) heading_source: Option<&'static str>,
}

#[derive(Clone, Copy, Default)]
pub(in crate::pipeline) struct PageDocumentContextNative {
    pub(in crate::pipeline) probable_toc: bool,
    pub(in crate::pipeline) probable_front_matter: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::pipeline) struct HeadingStyleSignatureNative {
    pub(in crate::pipeline) half_point_size: i32,
    pub(in crate::pipeline) boldish: bool,
}

pub(in crate::pipeline) fn caps_counts_lines_native(raw_lines: &[String]) -> (usize, usize) {
    let mut letters = 0usize;
    let mut upper = 0usize;
    for line in raw_lines {
        for ch in line.trim().chars() {
            if ch.is_alphabetic() {
                letters += 1;
                if ch.is_uppercase() {
                    upper += 1;
                }
            }
        }
    }
    (letters, upper)
}

pub(in crate::pipeline) fn caps_look_headingish(letters: usize, upper: usize) -> bool {
    letters > 0 && (letters == upper || (upper as f64 / letters as f64) >= 0.7)
}

pub(in crate::pipeline) fn looks_numbered_heading_normalized_native(text: &str) -> bool {
    if !NUMBERED_PREFIX_RE.is_match(text) {
        return false;
    }
    if text.contains('|') || STRUCT_URLISH_RE.is_match(text) || STRUCT_ISBN_RE.is_match(text) {
        return false;
    }
    if text.chars().count() > 90 || text.split_whitespace().count() > 10 {
        return false;
    }
    if matches!(
        text.chars().last(),
        Some('.') | Some('!') | Some('?') | Some(';') | Some(':')
    ) {
        return false;
    }
    let tail = NUMBERED_PREFIX_RE.replace(text, "").trim().to_string();
    !(tail.is_empty() || looks_like_sentence_native(&tail))
}

pub(in crate::pipeline) fn looks_headingish_line_normalized_native(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if looks_numbered_heading_normalized_native(text) {
        return true;
    }
    if matches!(
        text.chars().next(),
        Some('"') | Some('\'') | Some('“') | Some('‘')
    ) {
        return false;
    }
    if STRUCT_LIST_RE.is_match(text) || text.contains('|') {
        return false;
    }
    if STRUCT_ISBN_RE.is_match(text) || STRUCT_URLISH_RE.is_match(text) {
        return false;
    }
    if STRUCT_DATE_LINE_RE.is_match(text) {
        return false;
    }
    if STRUCT_PRICE_RE.is_match(text) {
        return false;
    }
    if text.chars().count() > 120 {
        return false;
    }
    if text.split_whitespace().count() > 14 {
        return false;
    }
    !matches!(
        text.chars().last(),
        Some('.') | Some('!') | Some('?') | Some(';')
    )
}

fn looks_roman_page_label_heading_native(text: &str) -> bool {
    let compact: String = text
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    !compact.is_empty()
        && compact.chars().count() <= 8
        && compact
            .chars()
            .all(|ch| matches!(ch, 'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'))
}

fn looks_sparse_heading_fragment_native(text: &str) -> bool {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return false;
    }
    if tokens.len() == 1 {
        let token = tokens[0];
        return token.chars().count() <= 2
            || (token.chars().count() <= 10
                && token.chars().all(|ch| ch.is_ascii_alphanumeric())
                && token.starts_with(|ch: char| ch.is_ascii_lowercase()));
    }
    tokens.len() <= 4
        && text.chars().count() <= 16
        && tokens
            .iter()
            .all(|token| token.chars().all(|ch| ch.is_ascii_alphanumeric()) && token.len() <= 2)
}

fn looks_captionish_heading_native(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if matches!(
        compact_heading_signal_text_native(lower.as_str()).as_str(),
        "tableofcontents" | "listoffigures" | "listoftables"
    ) {
        return false;
    }
    lower.starts_with("figure ")
        || lower.starts_with("table ")
        || lower.starts_with("listing ")
        || lower.starts_with("diagram ")
}

fn looks_caption_block_native(text: &str, raw_lines: &[String]) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 320 || raw_lines.len() > 4 {
        return false;
    }
    if matches!(
        compact_heading_signal_text_native(normalized.to_ascii_lowercase().as_str()).as_str(),
        "tableofcontents" | "listoffigures" | "listoftables"
    ) {
        return false;
    }
    let word_count = normalized.split_whitespace().count();
    (3..=48).contains(&word_count) && STRUCT_CAPTION_RE.is_match(normalized.as_str())
}

fn looks_footnote_block_native(
    text: &str,
    raw_lines: &[String],
    avg_line_size: f64,
    page_body_size: f64,
) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 320 || raw_lines.len() > 4 {
        return false;
    }
    let small_text = avg_line_size <= page_body_size * 0.92;
    small_text && STRUCT_FOOTNOTE_RE.is_match(normalized.as_str())
}

fn looks_codeish_heading_native(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    let words = text.split_whitespace().count();
    if words == 0 || words > 10 {
        return false;
    }
    if lower.starts_with("chapter ")
        || lower.starts_with("part ")
        || lower.starts_with("appendix ")
        || lower.starts_with("section ")
    {
        return false;
    }

    let explicit_code_marker = text.contains("()")
        || text.contains("::")
        || text.contains("->")
        || text.contains("#include")
        || text.contains('/')
        || text.contains('\\')
        || text.contains('_')
        || text.contains(".c")
        || text.contains(".h")
        || text.contains(".so")
        || text.contains(".o")
        || text.contains('|');
    if explicit_code_marker {
        return true;
    }

    let tokens: Vec<&str> = text.split_whitespace().collect();
    tokens.len() == 1
        && tokens[0].chars().any(|ch| ch.is_ascii_lowercase())
        && tokens[0].chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '_' | '-' | '(' | ')' | '[' | ']' | '.' | '/' | '\\')
        })
}

fn looks_early_front_matter_heading_noise_native(text: &str, page_index: usize) -> bool {
    if page_index > 16 {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    lower == "about the author"
        || lower == "brief contents"
        || lower == "contents in detail"
        || lower.starts_with("covers current ")
        || lower.starts_with("shelve in")
        || STRUCT_ISBN_RE.is_match(text)
        || STRUCT_URLISH_RE.is_match(text)
        || STRUCT_PRICE_RE.is_match(text)
}

fn should_suppress_heading_candidate_native(
    text: &str,
    avg_line_size: f64,
    page_body_size: f64,
    explicit_heading_level: Option<usize>,
    early_page: Option<usize>,
) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return true;
    }
    if explicit_heading_level.is_some() {
        return false;
    }
    if looks_roman_page_label_heading_native(normalized.as_str())
        || looks_sparse_heading_fragment_native(normalized.as_str())
        || early_page.is_some_and(|page_index| {
            looks_early_front_matter_heading_noise_native(normalized.as_str(), page_index)
        })
        || looks_captionish_heading_native(normalized.as_str())
        || looks_like_prose_heading_native(normalized.as_str(), avg_line_size, page_body_size)
    {
        return true;
    }

    let words = normalized.split_whitespace().count();
    if looks_codeish_heading_native(normalized.as_str())
        && words <= 6
        && avg_line_size <= page_body_size * 1.22
    {
        return true;
    }

    normalized
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase())
        && words <= 8
        && avg_line_size <= page_body_size * 1.18
}

pub(in crate::pipeline) fn looks_like_prose_heading_native(
    text: &str,
    avg_line_size: f64,
    page_body_size: f64,
) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    if explicit_heading_level_hint_native(normalized.as_str()).is_some() {
        return false;
    }
    let chars = normalized.chars().count();
    let words = normalized.split_whitespace().count();
    let lower = normalized.to_ascii_lowercase();
    let soft_end = matches!(
        lower.split_whitespace().last().unwrap_or_default(),
        "and" | "the" | "of" | "to" | "a" | "an" | "for" | "in" | "on" | "with" | "or"
    );
    let broken_end = soft_end
        || normalized.ends_with('-')
        || normalized.ends_with(',')
        || normalized.ends_with(';');
    let bodyish = avg_line_size <= page_body_size * 1.18;
    let sentenceish = looks_like_sentence_native(normalized.as_str());
    let oversized = chars > 70 || words > 14;
    let lowercase_lead = normalized
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase());

    if broken_end && (bodyish || chars > 40 || words > 8) {
        return true;
    }
    if oversized && bodyish {
        return true;
    }
    if sentenceish && bodyish && words >= 6 {
        return true;
    }
    if lowercase_lead && bodyish && words <= 12 {
        return true;
    }
    false
}

fn heading_source_for_explicit(level: Option<usize>, text: &str) -> Option<&'static str> {
    if level.is_some() && explicit_heading_level_hint_native(text).is_some() {
        Some("numbering")
    } else if level.is_some() {
        Some("style")
    } else {
        None
    }
}

fn explicit_heading_level_hint_native(text: &str) -> Option<usize> {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 120 {
        return None;
    }
    if looks_like_chapter_prose_reference_native(normalized.as_str()) {
        return None;
    }
    if looks_like_false_heading_payload_native(text) {
        return None;
    }
    let lower = normalized.to_ascii_lowercase();
    if lower.starts_with("part ") || lower.starts_with("chapter ") || lower.starts_with("appendix ")
    {
        return Some(1);
    }
    if let Some(depth) = numbered_heading_depth_native(&normalized) {
        return Some(depth);
    }
    if lower.starts_with("section ") {
        return Some(2);
    }
    None
}

pub(in crate::pipeline) fn looks_like_chapter_prose_reference_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    let chars = normalized.chars().count();
    if numbered_heading_depth_native(normalized.as_str()).is_some()
        && (lower.contains("listing ")
            || (lower.contains(" chapter ") && chars > 60)
            || chars > 100)
    {
        return true;
    }
    if !(lower.starts_with("chapter ")
        || lower.starts_with("appendix ")
        || lower.starts_with("part "))
    {
        return false;
    }
    if chars > 72 {
        return true;
    }
    if normalized.ends_with('-') || normalized.ends_with(',') {
        return true;
    }
    lower.contains(" of [")
        || lower.contains(" where ")
        || lower.contains(" covers ")
        || lower.contains(" summarizes ")
        || lower.contains(", where")
}

pub(in crate::pipeline) fn looks_like_false_heading_payload_native(text: &str) -> bool {
    !reads_like_a_title(text)
}

fn reads_like_a_title(text: &str) -> bool {
    let text = text.trim();
    let words = text.split_whitespace().count();
    let visible = text.chars().filter(|ch| !ch.is_whitespace()).count();
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let first_letter = text.chars().find(|ch| ch.is_alphabetic());
    (1..=14).contains(&words)
        && !text.ends_with(['.', ',', ';', ':', '-'])
        && !text.contains(['{', '}', '=', ';', '<', '>', '$', '|', '`'])
        && first_letter.is_some_and(char::is_uppercase)
        && digits * 5 <= visible * 2
}

fn numbered_heading_depth_native(text: &str) -> Option<usize> {
    let caps = MULTI_NUMBERED_HEADING_RE.captures(text)?;
    let number = caps.get(1).or_else(|| caps.get(2)).map(|m| m.as_str())?;
    let depth = number
        .split('.')
        .filter(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
        .count();
    if depth == 0 { None } else { Some(depth.min(6)) }
}

struct HeadingCandidateNative {
    lines: Vec<String>,
    joined_text: String,
}

fn heading_line_group_native(raw_lines: &[String]) -> Option<HeadingCandidateNative> {
    let mut lines = Vec::with_capacity(raw_lines.len().min(3));
    let mut total_chars = 0usize;
    let mut total_words = 0usize;

    for raw_line in raw_lines {
        let line = normalize_spaces(raw_line);
        if line.is_empty() {
            continue;
        }
        if lines.len() >= 3 || !looks_headingish_line_normalized_native(&line) {
            return None;
        }
        if !lines.is_empty() {
            total_chars += 1;
        }
        total_chars += line.chars().count();
        total_words += line.split_whitespace().count();
        if total_chars > 160 || total_words > 18 {
            return None;
        }
        lines.push(line);
    }

    if lines.is_empty() {
        return None;
    }

    let joined_text = if lines.len() == 1 {
        lines[0].clone()
    } else {
        lines.join(" ")
    };
    Some(HeadingCandidateNative { lines, joined_text })
}

fn leading_heading_line_group_native(raw_lines: &[String]) -> Option<HeadingCandidateNative> {
    let normalized_lines: Vec<String> = raw_lines
        .iter()
        .map(|line| normalize_spaces(line))
        .filter(|line| !line.is_empty())
        .collect();
    if normalized_lines.len() < 2 {
        return None;
    }

    let mut lines = Vec::with_capacity(normalized_lines.len().min(3));
    let mut total_chars = 0usize;
    let mut total_words = 0usize;

    for line in normalized_lines.iter().take(3) {
        if !looks_headingish_line_normalized_native(line) {
            break;
        }
        if !lines.is_empty() {
            total_chars += 1;
        }
        total_chars += line.chars().count();
        total_words += line.split_whitespace().count();
        if total_chars > 160 || total_words > 18 {
            return None;
        }
        lines.push(line.clone());
    }

    if lines.is_empty() || lines.len() >= normalized_lines.len() {
        return None;
    }
    if normalized_lines[lines.len()].starts_with(|ch: char| ch.is_lowercase()) {
        return None;
    }

    let joined_text = if lines.len() == 1 {
        lines[0].clone()
    } else {
        lines.join(" ")
    };
    Some(HeadingCandidateNative { lines, joined_text })
}

pub(in crate::pipeline) fn is_list_block_native(raw_lines: &[String]) -> bool {
    let mut items: Vec<String> = Vec::new();
    for line in raw_lines.iter().map(|line| normalize_spaces(line)) {
        match items.last_mut() {
            Some(item) if !STRUCT_LIST_RE.is_match(&line) => {
                item.push(' ');
                item.push_str(&line);
            }
            None if !STRUCT_LIST_RE.is_match(&line) => return false,
            _ => items.push(line),
        }
    }
    let wraps = items.len() < raw_lines.len();
    let letter_marker = items
        .first()
        .and_then(|item| item.chars().next())
        .is_some_and(char::is_alphabetic);
    !items.is_empty()
        && !(wraps && letter_marker)
        && items
            .iter()
            .all(|item| !looks_numbered_heading_normalized_native(item))
}

pub(in crate::pipeline) fn looks_like_sentence_native(text: &str) -> bool {
    text.split_whitespace().count() >= 8 && text.chars().any(|ch| ".!?;:".contains(ch))
}

fn is_furniture_like_native(text: &str) -> bool {
    looks_page_edge_marker_block(text)
}

pub(in crate::pipeline) fn block_is_all_bold_native(block: &StructuredBlockRecord) -> bool {
    let mut saw_alpha = false;
    for line in &block.lines {
        if line.text.trim().is_empty() {
            continue;
        }
        for span in &line.spans {
            if span.text.chars().any(|ch| ch.is_alphabetic()) {
                saw_alpha = true;
            }
            if span.text.trim().is_empty() {
                continue;
            }
            if !span.bold {
                return false;
            }
        }
    }
    saw_alpha
}

pub(in crate::pipeline) fn block_bold_ratio_native(block: &StructuredBlockRecord) -> f64 {
    let mut total = 0usize;
    let mut bold = 0usize;
    for line in &block.lines {
        for span in &line.spans {
            let span_alpha = span.text.chars().filter(|ch| ch.is_alphabetic()).count();
            total += span_alpha;
            if span.bold {
                bold += span_alpha;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        bold as f64 / total as f64
    }
}

fn tail_looks_like_paragraph_after_heading_native(
    raw_lines: &[String],
    heading_line_count: usize,
) -> bool {
    let tail_lines: Vec<String> = raw_lines
        .iter()
        .skip(heading_line_count)
        .map(|line| normalize_spaces(line))
        .filter(|line| !line.is_empty())
        .collect();
    if tail_lines.is_empty() {
        return false;
    }

    let first = tail_lines[0].as_str();
    if first.split_whitespace().count() >= 8
        && matches!(
            first.chars().last(),
            Some('.') | Some('!') | Some('?') | Some(';')
        )
    {
        return true;
    }
    if first.split_whitespace().count() >= 8 && !looks_headingish_line_normalized_native(first) {
        return true;
    }

    let merged_tail = normalize_spaces(
        &tail_lines
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
    );
    let tail_sentence_endings = tail_lines
        .iter()
        .take(3)
        .filter(|line| {
            matches!(
                line.chars().last(),
                Some('.') | Some('!') | Some('?') | Some(';')
            )
        })
        .count();
    if merged_tail.split_whitespace().count() >= 12
        && tail_sentence_endings > 0
        && looks_like_sentence_native(&merged_tail)
    {
        return true;
    }

    let headingish_tail_lines = tail_lines
        .iter()
        .take(3)
        .filter(|line| looks_headingish_line_normalized_native(line))
        .count();
    let long_tail_lines = tail_lines
        .iter()
        .take(3)
        .filter(|line| line.split_whitespace().count() >= 8 || line.chars().count() >= 64)
        .count();

    long_tail_lines > 0 && headingish_tail_lines == 0
}

fn average_leading_heading_size_native(
    block: &StructuredBlockRecord,
    heading_line_count: usize,
    fallback: f64,
) -> f64 {
    let sizes: Vec<f64> = block
        .lines
        .iter()
        .take(heading_line_count)
        .flat_map(|line| line.spans.iter().map(|span| span.size))
        .filter(|size| size.is_finite() && *size > 0.0)
        .collect();
    if sizes.is_empty() {
        average_positive_line_size(block.line_sizes.as_slice(), fallback)
    } else {
        average_positive_line_size(sizes.as_slice(), fallback)
    }
}

#[derive(Clone, Copy)]
pub(in crate::pipeline) struct PageHeadingScaleNative<'a> {
    pub(in crate::pipeline) page_body_size: f64,
    pub(in crate::pipeline) profile_body_size: f64,
    pub(in crate::pipeline) profile_heading_sizes: &'a [f64],
    pub(in crate::pipeline) heading_size_ratio: f64,
    pub(in crate::pipeline) caps_to_headings: bool,
    pub(in crate::pipeline) page_index: usize,
}

fn normalize_leading_mixed_heading_block_native(
    block: &StructuredBlockRecord,
    semantics: &BlockSemanticsNative,
    scale: PageHeadingScaleNative,
) -> Option<BlockSemanticsNative> {
    let PageHeadingScaleNative {
        page_body_size,
        profile_body_size,
        profile_heading_sizes,
        heading_size_ratio,
        caps_to_headings,
        page_index,
    } = scale;
    if semantics.kind != BlockKind::Paragraph || block.table_grid.is_some() {
        return None;
    }

    let heading_candidate = leading_heading_line_group_native(block.raw_lines.as_slice())?;
    if !tail_looks_like_paragraph_after_heading_native(
        block.raw_lines.as_slice(),
        heading_candidate.lines.len(),
    ) {
        return None;
    }

    let avg_line_size =
        average_leading_heading_size_native(block, heading_candidate.lines.len(), page_body_size);
    let heading_by_size = avg_line_size >= page_body_size * heading_size_ratio
        || avg_line_size >= profile_body_size * heading_size_ratio;
    let (caps_letters, caps_upper) = if caps_to_headings {
        caps_counts_lines_native(heading_candidate.lines.as_slice())
    } else {
        (0usize, 0usize)
    };
    let heading_by_caps = caps_to_headings && caps_look_headingish(caps_letters, caps_upper);
    let explicit_heading_level =
        explicit_heading_level_hint_native(heading_candidate.joined_text.as_str());

    if !heading_by_size && !heading_by_caps && explicit_heading_level.is_none() {
        return None;
    }
    if should_suppress_heading_candidate_native(
        heading_candidate.joined_text.as_str(),
        avg_line_size,
        page_body_size,
        explicit_heading_level,
        Some(page_index),
    ) {
        return None;
    }

    let heading_level = explicit_heading_level.unwrap_or_else(|| {
        resolve_heading_level_native(
            avg_line_size,
            page_body_size,
            profile_body_size,
            profile_heading_sizes,
            heading_by_caps,
        )
    });
    let joined = heading_candidate.joined_text;
    let source =
        heading_source_for_explicit(explicit_heading_level, joined.as_str()).or(Some("style"));
    Some(BlockSemanticsNative {
        kind: BlockKind::Heading,
        heading_level: Some(heading_level),
        heading_text: Some(joined),
        heading_line_count: heading_candidate.lines.len(),
        heading_source: source,
    })
}

pub(in crate::pipeline) fn compact_heading_signal_text_native(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

pub(in crate::pipeline) fn is_explicit_contents_heading_native(text: &str) -> bool {
    matches!(
        compact_heading_signal_text_native(text).as_str(),
        "contents" | "tableofcontents" | "briefcontents" | "contentsindetail"
    )
}

fn count_dot_leader_runs_native(text: &str) -> usize {
    let mut runs = 0usize;
    let mut current = 0usize;
    for ch in text.chars() {
        if ch == '.' {
            current += 1;
        } else {
            if current >= 4 {
                runs += 1;
            }
            current = 0;
        }
    }
    if current >= 4 {
        runs += 1;
    }
    runs
}

pub(in crate::pipeline) fn looks_dense_toc_line_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    let keyword_hits = [
        "chapter ",
        "appendix ",
        "bibliography",
        "index",
        "preface",
        "brief contents",
        "contents in detail",
    ]
    .into_iter()
    .filter(|needle| lower.contains(needle))
    .count();
    let pageish_hits = normalized
        .split_whitespace()
        .filter(|token| {
            let compact: String = token
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric())
                .collect();
            !compact.is_empty()
                && compact.chars().count() <= 8
                && compact.chars().all(|ch| {
                    ch.is_ascii_digit()
                        || matches!(ch.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c')
                })
        })
        .count();
    let dot_runs = count_dot_leader_runs_native(text);
    dot_runs >= 3 || (dot_runs >= 1 && keyword_hits >= 2) || (dot_runs >= 2 && pageish_hits >= 2)
}

pub(in crate::pipeline) fn looks_tocish_line_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    if looks_dense_toc_line_native(normalized.as_str()) {
        return true;
    }
    if normalized.chars().count() > 90 {
        return false;
    }
    if STRUCT_URLISH_RE.is_match(&normalized)
        || STRUCT_ISBN_RE.is_match(&normalized)
        || normalized.contains('|')
    {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    let words = normalized.split_whitespace().count();
    if is_explicit_contents_heading_native(&normalized)
        || lower.starts_with("chapter ")
        || lower.starts_with("part ")
        || lower.starts_with("appendix ")
        || matches!(
            lower.as_str(),
            "forward"
                | "foreword"
                | "preface"
                | "introduction"
                | "afterword"
                | "acknowledgments"
                | "acknowledgements"
        )
        || looks_numbered_heading_normalized_native(&normalized)
    {
        return true;
    }
    if looks_like_sentence_native(&normalized) {
        return false;
    }
    (normalized.chars().any(|ch| ch.is_ascii_digit()) && words <= 14) || words <= 4
}

pub(in crate::pipeline) fn looks_fused_toc_block_native(block: &StructuredBlockRecord) -> bool {
    let lines = block_lines(block);
    if lines.len() < 4 {
        return false;
    }

    let first = normalize_spaces(&lines[0]);
    if !is_explicit_contents_heading_native(&first) {
        return false;
    }

    let tail = &lines[1..];
    let tocish_lines = tail
        .iter()
        .filter(|line| looks_tocish_line_native(line))
        .count();
    let sentence_like_lines = tail
        .iter()
        .filter(|line| !looks_tocish_line_native(line) && looks_like_sentence_native(line))
        .count();
    let short_lines = tail
        .iter()
        .filter(|line| normalize_spaces(line).chars().count() <= 90)
        .count();

    tocish_lines >= 3
        && short_lines * 2 >= tail.len().max(1)
        && sentence_like_lines * 4 <= tail.len().max(1)
}

pub(in crate::pipeline) fn is_numericish_block_native(block: &StructuredBlockRecord) -> bool {
    let text = normalize_spaces(block.text.as_str());
    if text.is_empty() || text.chars().count() > 16 {
        return false;
    }
    let stripped: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    if stripped.is_empty() {
        return false;
    }
    stripped.chars().all(|ch| {
        ch.is_ascii_digit() || matches!(ch, 'i' | 'v' | 'x' | 'I' | 'V' | 'X' | '.' | ')' | '(')
    })
}

const TOC_MIN_ENTRIES: usize = 5;

fn is_probable_toc_page_native(page: &StructuredPageRecord) -> bool {
    let mut lines = 0usize;
    let mut references = Vec::new();
    for line in page.iter().flat_map(|block| &block.raw_lines) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        lines += 1;
        references.extend(oximd_markdown::page_reference(line));
    }
    let climbing = references
        .windows(2)
        .filter(|pair| pair[0] <= pair[1])
        .count();
    references.len() >= TOC_MIN_ENTRIES
        && references.len() * 2 >= lines
        && climbing * 3 >= (references.len() - 1) * 2
}

fn is_probable_front_matter_page_native(
    page_index: usize,
    page: &StructuredPageRecord,
    semantics: &[BlockSemanticsNative],
) -> bool {
    if page_index == 0 || page_index > 10 || page.is_empty() || page.len() != semantics.len() {
        return false;
    }
    if page.len() > 8 {
        return false;
    }
    if semantics.iter().any(|semantics| {
        matches!(
            semantics.kind,
            BlockKind::Table | BlockKind::List | BlockKind::Code
        )
    }) {
        return false;
    }
    let mut total_chars = 0usize;
    let mut short_blocks = 0usize;
    let mut sentence_blocks = 0usize;
    let mut front_heading = false;
    for (block, semantics) in page.iter().zip(semantics.iter()) {
        let text = normalize_spaces(block.text.as_str());
        if text.is_empty() {
            continue;
        }
        let char_count = text.chars().count();
        total_chars += char_count;
        if char_count <= 90 {
            short_blocks += 1;
        }
        if looks_like_sentence_native(text.as_str()) {
            sentence_blocks += 1;
        }
        if semantics.kind == BlockKind::Heading {
            let upper = text.to_uppercase();
            if matches!(
                upper.as_str(),
                "ABOUT"
                    | "PREFACE"
                    | "FOREWORD"
                    | "INTRODUCTION"
                    | "ACKNOWLEDGMENTS"
                    | "ACKNOWLEDGEMENTS"
                    | "CONTENTS"
                    | "INDEX"
                    | "GLOSSARY"
            ) {
                front_heading = true;
            }
        }
    }
    total_chars <= 320
        && short_blocks * 2 >= page.len().max(1)
        && sentence_blocks <= 4
        && (front_heading || total_chars <= 240)
}

pub(in crate::pipeline) fn is_compact_toc_list_block_native(
    block: &StructuredBlockRecord,
    semantics: &BlockSemanticsNative,
) -> bool {
    if semantics.kind != BlockKind::List || block.lines.len() < 3 {
        return false;
    }
    let bullet_lines = block
        .lines
        .iter()
        .filter(|line| line.text.trim_start().starts_with("- "))
        .count();
    let dotted_lines = block
        .lines
        .iter()
        .filter(|line| line.text.contains(" ... "))
        .count();
    bullet_lines >= 3 && dotted_lines >= 2
}

pub(in crate::pipeline) fn normalize_page_semantics_for_document_context_native(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
    scale: PageHeadingScaleNative,
) {
    for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
        if let Some(normalized) =
            normalize_leading_mixed_heading_block_native(block, semantics, scale)
        {
            *semantics = normalized;
        }
    }
}

fn heading_style_signature_native(
    block: &StructuredBlockRecord,
    heading_line_count: usize,
    page_body_size: f64,
) -> Option<HeadingStyleSignatureNative> {
    if heading_line_count == 0 {
        return None;
    }
    let avg_line_size =
        average_leading_heading_size_native(block, heading_line_count, page_body_size);
    if !(avg_line_size.is_finite() && avg_line_size > 0.0) {
        return None;
    }
    let boldish = block_is_all_bold_native(block) || block_bold_ratio_native(block) >= 0.55;
    if !boldish && avg_line_size < page_body_size * 1.08 {
        return None;
    }
    Some(HeadingStyleSignatureNative {
        half_point_size: (avg_line_size * 2.0).round() as i32,
        boldish,
    })
}

pub(in crate::pipeline) fn page_document_context_native(
    page_index: usize,
    page: &StructuredPageRecord,
    page_semantics: &[BlockSemanticsNative],
) -> PageDocumentContextNative {
    PageDocumentContextNative {
        probable_toc: is_probable_toc_page_native(page),
        probable_front_matter: is_probable_front_matter_page_native(
            page_index,
            page,
            page_semantics,
        ),
    }
}

pub(in crate::pipeline) fn page_has_explicit_toc_cluster_native(
    page_index: usize,
    page: &StructuredPageRecord,
) -> bool {
    if page_index > 16 || page.len() < 3 {
        return false;
    }
    let mut seen_heading = false;
    let mut entry_score = 0usize;
    for block in page {
        if structured_block_is_toc_heading(block) {
            seen_heading = true;
            continue;
        }
        if !seen_heading {
            continue;
        }
        let score = structured_block_toc_entry_score(block);
        if score == 0 {
            if entry_score == 0 && structured_block_is_front_matter_page_label(block) {
                continue;
            }
            break;
        }
        entry_score += score;
        if entry_score >= 2 {
            return true;
        }
    }
    false
}

pub(in crate::pipeline) fn collect_repeated_heading_style_counts_native(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    all_page_semantics: &[Vec<BlockSemanticsNative>],
    page_contexts: &[PageDocumentContextNative],
) -> HashMap<HeadingStyleSignatureNative, usize> {
    let mut counts = HashMap::new();

    for (page_index, (page, page_semantics)) in
        pages.iter().zip(all_page_semantics.iter()).enumerate()
    {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
        for (block, semantics) in page.iter().zip(page_semantics.iter()) {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            let Some(signature) = heading_style_signature_native(
                block,
                semantics.heading_line_count.max(1),
                page_body_size,
            ) else {
                continue;
            };
            *counts.entry(signature).or_insert(0) += 1;
        }
    }

    counts.retain(|_, count| *count >= 2);
    counts
}

pub(in crate::pipeline) fn promote_repeated_heading_style_native(
    block: &StructuredBlockRecord,
    semantics: &BlockSemanticsNative,
    page_body_size: f64,
    profile_body_size: f64,
    profile_heading_sizes: &[f64],
    caps_to_headings: bool,
    repeated_heading_styles: &HashMap<HeadingStyleSignatureNative, usize>,
) -> Option<BlockSemanticsNative> {
    if semantics.kind != BlockKind::Paragraph || block.table_grid.is_some() {
        return None;
    }

    let heading_candidate = heading_line_group_native(block.raw_lines.as_slice())?;
    let signature =
        heading_style_signature_native(block, heading_candidate.lines.len(), page_body_size)?;
    if repeated_heading_styles
        .get(&signature)
        .copied()
        .unwrap_or(0)
        < 2
    {
        return None;
    }

    let avg_line_size =
        average_leading_heading_size_native(block, heading_candidate.lines.len(), page_body_size);
    let explicit_heading_level =
        explicit_heading_level_hint_native(heading_candidate.joined_text.as_str());
    if should_suppress_heading_candidate_native(
        heading_candidate.joined_text.as_str(),
        avg_line_size,
        page_body_size,
        explicit_heading_level,
        None,
    ) {
        return None;
    }
    let (caps_letters, caps_upper) = if caps_to_headings {
        caps_counts_lines_native(heading_candidate.lines.as_slice())
    } else {
        (0usize, 0usize)
    };
    let heading_by_caps = caps_to_headings && caps_look_headingish(caps_letters, caps_upper);
    let heading_level = explicit_heading_level.unwrap_or_else(|| {
        resolve_heading_level_native(
            avg_line_size,
            page_body_size,
            profile_body_size,
            profile_heading_sizes,
            heading_by_caps,
        )
    });

    let joined = heading_candidate.joined_text;
    let source =
        heading_source_for_explicit(explicit_heading_level, joined.as_str()).or(Some("style"));
    Some(BlockSemanticsNative {
        kind: BlockKind::Heading,
        heading_level: Some(heading_level),
        heading_text: Some(joined),
        heading_line_count: heading_candidate.lines.len(),
        heading_source: source,
    })
}

const BOLD_TITLE_MAX_LINES: usize = 2;
const BOLD_TITLE_MAX_WORDS: usize = 12;
const BOLD_TITLE_MIN_LETTERS: usize = 3;
const BOLD_TITLE_MAX_SPAN_GAP_EM: f64 = 1.5;

pub(in crate::pipeline) fn promote_standalone_bold_titles_native(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
    page_contexts: &[PageDocumentContextNative],
) {
    let mut candidates: Vec<(usize, usize, String)> = Vec::new();
    let mut body_paragraphs = 0usize;
    for (page_index, (page, semantics)) in pages.iter().zip(all_page_semantics.iter()).enumerate() {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        for (index, (block, block_semantics)) in page.iter().zip(semantics).enumerate() {
            let lone_numbered_item = block_semantics.kind == BlockKind::List
                && block.raw_lines.len() == 1
                && opens_with_section_number(block.text.trim());
            if block_semantics.kind != BlockKind::Paragraph && !lone_numbered_item {
                continue;
            }
            if !block_is_all_bold_native(block) {
                body_paragraphs += usize::from(block_semantics.kind == BlockKind::Paragraph);
                continue;
            }
            let introduces_body = page
                .get(index + 1)
                .zip(semantics.get(index + 1))
                .is_some_and(|(next, next_semantics)| {
                    matches!(next_semantics.kind, BlockKind::Paragraph | BlockKind::List)
                        && !block_is_all_bold_native(next)
                        && !continues_a_sentence(&next.text)
                });
            let breaks_a_word = index
                .checked_sub(1)
                .and_then(|previous| page.get(previous))
                .is_some_and(|previous| previous.text.trim_end().ends_with('-'));
            if breaks_a_word {
                continue;
            }
            if let Some(title) = introduces_body
                .then(|| standalone_bold_title_text(block))
                .flatten()
            {
                candidates.push((page_index, index, title));
            }
        }
    }
    let unnumbered = candidates
        .iter()
        .filter(|(_, _, title)| !opens_with_section_number(title))
        .count();
    if unnumbered * 2 > body_paragraphs {
        candidates.retain(|(_, _, title)| opens_with_section_number(title));
    }
    if candidates.is_empty() {
        return;
    }

    let deepest_level = all_page_semantics
        .iter()
        .flatten()
        .filter(|semantics| semantics.kind == BlockKind::Heading)
        .filter_map(|semantics| semantics.heading_level)
        .max()
        .unwrap_or(1);

    for (page_index, index, title) in candidates {
        let line_count = pages[page_index][index].raw_lines.len();
        all_page_semantics[page_index][index] = BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(
                explicit_heading_level_hint_native(&title).unwrap_or(deepest_level + 1),
            ),
            heading_source: heading_source_for_explicit(Some(deepest_level + 1), &title),
            heading_text: Some(title),
            heading_line_count: line_count,
        };
    }
}

fn opens_with_section_number(title: &str) -> bool {
    let Some((number, rest)) = title.split_once(char::is_whitespace) else {
        return false;
    };
    let number = number.trim_end_matches(['.', ')', ':', '-']);
    let arabic = !number.is_empty()
        && number
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let roman = !number.is_empty() && number.bytes().all(|b| b"IVXLC".contains(&b));
    (arabic || roman)
        && rest
            .trim_start_matches(['-', '\u{2013}', ':', ' '])
            .starts_with(char::is_uppercase)
}

fn continues_a_sentence(text: &str) -> bool {
    let word: String = text
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .chars()
        .take_while(|ch| ch.is_alphabetic())
        .collect();
    word.chars().count() >= 2 && word.starts_with(char::is_lowercase)
}

fn standalone_bold_title_text(block: &StructuredBlockRecord) -> Option<String> {
    if block.table_grid.is_some()
        || block.raw_lines.is_empty()
        || block.raw_lines.len() > BOLD_TITLE_MAX_LINES
        || !spans_run_contiguously(block)
    {
        return None;
    }
    let title = heading_line_group_native(&block.raw_lines)?.joined_text;
    let words = title.split_whitespace().count();
    let letters = title.chars().filter(|ch| ch.is_alphabetic()).count();
    let opens_like_a_title = title
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase() || ch.is_ascii_digit());
    let left_open = title.ends_with(['.', ',', ';', ':']);
    (words <= BOLD_TITLE_MAX_WORDS
        && letters >= BOLD_TITLE_MIN_LETTERS
        && opens_like_a_title
        && !left_open)
        .then_some(title)
}

fn spans_run_contiguously(block: &StructuredBlockRecord) -> bool {
    block.lines.iter().all(|line| {
        line.spans
            .windows(2)
            .all(|pair| match (pair[0].bbox, pair[1].bbox) {
                (Some(left), Some(right)) => {
                    right.0 - left.2 <= pair[0].size.max(1.0) * BOLD_TITLE_MAX_SPAN_GAP_EM
                }
                _ => true,
            })
    })
}

pub(in crate::pipeline) fn normalize_document_heading_levels_native(
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
    page_contexts: &[PageDocumentContextNative],
) {
    let mut raw_levels = Vec::new();

    for (page_index, page_semantics) in all_page_semantics.iter().enumerate() {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        for semantics in page_semantics {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            if let Some(level) = semantics.heading_level {
                raw_levels.push(level.max(1));
            }
        }
    }

    raw_levels.sort_unstable();
    raw_levels.dedup();
    if raw_levels.is_empty() {
        return;
    }

    let level_map: BTreeMap<usize, usize> = raw_levels
        .into_iter()
        .enumerate()
        .map(|(idx, raw)| (raw, idx + 1))
        .collect();

    let mut previous_level = None;
    for (page_index, page_semantics) in all_page_semantics.iter_mut().enumerate() {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        for semantics in page_semantics {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            let Some(raw_level) = semantics.heading_level else {
                continue;
            };
            let explicit_level = semantics
                .heading_text
                .as_deref()
                .and_then(explicit_heading_level_hint_native);
            let mut normalized_level = if let Some(explicit_level) = explicit_level {
                explicit_level.max(1)
            } else {
                let implicit_level = level_map
                    .get(&raw_level.max(1))
                    .copied()
                    .unwrap_or(raw_level.max(1));
                match previous_level {
                    None => 1,
                    Some(previous) if implicit_level > previous + 1 => previous + 1,
                    _ => implicit_level,
                }
            };
            normalized_level = normalized_level.max(1);
            semantics.heading_level = Some(normalized_level);
            previous_level = Some(normalized_level);
        }
    }
}

pub(in crate::pipeline) fn resolve_heading_level_native(
    avg_line_size: f64,
    page_body_size: f64,
    profile_body_size: f64,
    profile_heading_sizes: &[f64],
    heading_by_caps: bool,
) -> usize {
    let rounded = avg_line_size.round();
    for (idx, size) in profile_heading_sizes.iter().enumerate() {
        if rounded >= size * 0.98 {
            return idx + 1;
        }
    }
    if avg_line_size >= page_body_size * 1.6 {
        return 1;
    }
    if avg_line_size >= (page_body_size * 1.25).max(profile_body_size * 1.15) {
        return 2;
    }
    if heading_by_caps {
        return 2;
    }
    2
}

pub(in crate::pipeline) struct BlockClassificationInput<'a> {
    pub(in crate::pipeline) text: &'a str,
    pub(in crate::pipeline) raw_lines: &'a [String],
    pub(in crate::pipeline) line_sizes: &'a [f64],
    pub(in crate::pipeline) is_structural_table: bool,
    pub(in crate::pipeline) page_body_size: f64,
    pub(in crate::pipeline) profile_body_size: f64,
    pub(in crate::pipeline) profile_heading_sizes: &'a [f64],
    pub(in crate::pipeline) heading_size_ratio: f64,
    pub(in crate::pipeline) caps_to_headings: bool,
    pub(in crate::pipeline) page_index: usize,
}

pub(in crate::pipeline) fn classify_block_native(
    input: BlockClassificationInput<'_>,
) -> BlockSemanticsNative {
    let BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table,
        page_body_size,
        profile_body_size,
        profile_heading_sizes,
        heading_size_ratio,
        caps_to_headings,
        page_index,
    } = input;
    if is_structural_table {
        return BlockSemanticsNative {
            kind: BlockKind::Table,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }
    if raw_lines.is_empty() {
        return BlockSemanticsNative {
            kind: BlockKind::Paragraph,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }
    if looks_caption_block_native(text, raw_lines) {
        return BlockSemanticsNative {
            kind: BlockKind::Caption,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }

    let avg_line_size = average_positive_line_size(line_sizes, page_body_size);
    if looks_footnote_block_native(text, raw_lines, avg_line_size, page_body_size) {
        return BlockSemanticsNative {
            kind: BlockKind::Footnote,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }

    let mut caps_counts_cache: Option<(usize, usize)> = None;
    let likely_body_paragraph = page_index > 0
        && raw_lines.len() == 1
        && text.len() > 48
        && !is_list_block_native(raw_lines)
        && avg_line_size <= page_body_size.max(profile_body_size) * 1.08;

    if likely_body_paragraph {
        let text_trimmed = text.trim();
        let sentence_like = text_trimmed.len() > 48 && looks_like_sentence_native(text_trimmed);

        if sentence_like {
            let (caps_letters, caps_upper) = if caps_to_headings {
                *caps_counts_cache.get_or_insert_with(|| caps_counts_lines_native(raw_lines))
            } else {
                (0usize, 0usize)
            };

            let headingish_caps =
                caps_to_headings && caps_look_headingish(caps_letters, caps_upper);
            if !headingish_caps {
                return BlockSemanticsNative {
                    kind: BlockKind::Paragraph,
                    heading_level: None,
                    heading_text: None,
                    heading_line_count: 0,
                    heading_source: None,
                };
            }
        }
    }

    if is_furniture_like_native(text) {
        return BlockSemanticsNative {
            kind: BlockKind::Furniture,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }

    let heading_by_size = avg_line_size >= page_body_size * heading_size_ratio
        || avg_line_size >= profile_body_size * heading_size_ratio;

    let heading_by_caps = if caps_to_headings {
        let (caps_letters, caps_upper) =
            *caps_counts_cache.get_or_insert_with(|| caps_counts_lines_native(raw_lines));
        caps_look_headingish(caps_letters, caps_upper)
    } else {
        false
    };
    let heading_candidate = heading_line_group_native(raw_lines);
    let explicit_heading_level = heading_candidate
        .as_ref()
        .and_then(|candidate| explicit_heading_level_hint_native(candidate.joined_text.as_str()));
    let heading_candidate =
        if heading_by_size || heading_by_caps || explicit_heading_level.is_some() {
            heading_candidate
        } else {
            None
        };
    let heading_candidate = heading_candidate.and_then(|candidate| {
        (!should_suppress_heading_candidate_native(
            candidate.joined_text.as_str(),
            avg_line_size,
            page_body_size,
            explicit_heading_level,
            Some(page_index),
        ))
        .then_some(candidate)
    });
    if is_list_block_native(raw_lines) {
        return BlockSemanticsNative {
            kind: BlockKind::List,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        };
    }
    if let Some(candidate) = heading_candidate {
        let heading_level = explicit_heading_level.unwrap_or_else(|| {
            resolve_heading_level_native(
                avg_line_size,
                page_body_size,
                profile_body_size,
                profile_heading_sizes,
                heading_by_caps,
            )
        });
        let source =
            heading_source_for_explicit(explicit_heading_level, candidate.joined_text.as_str())
                .or(Some("style"));
        return BlockSemanticsNative {
            kind: BlockKind::Heading,
            heading_level: Some(heading_level),
            heading_text: Some(candidate.joined_text),
            heading_line_count: candidate.lines.len(),
            heading_source: source,
        };
    }

    BlockSemanticsNative {
        kind: BlockKind::Paragraph,
        heading_level: None,
        heading_text: None,
        heading_line_count: 0,
        heading_source: None,
    }
}

pub(in crate::pipeline) fn average_positive_line_size(line_sizes: &[f64], fallback: f64) -> f64 {
    let mut first = 0.0f64;
    let mut second = 0.0f64;
    let mut positive_count = 0usize;
    let mut many_sizes: Option<Vec<f64>> = None;

    for &size in line_sizes {
        if !(size.is_finite() && size > 0.0) {
            continue;
        }
        match positive_count {
            0 => first = size,
            1 => second = size,
            2 => {
                many_sizes = Some(vec![first, second, size]);
            }
            _ => {
                if let Some(sizes) = many_sizes.as_mut() {
                    sizes.push(size);
                }
            }
        }
        positive_count += 1;
    }

    match (positive_count, many_sizes) {
        (0, _) => fallback,
        (1, _) => first,
        (2, _) => 0.5 * (first + second),
        (_, Some(sizes)) => median_size(sizes),
        _ => fallback,
    }
}

pub(crate) fn benchmark_classify_block_native(
    text: &str,
    raw_lines: &[String],
    line_sizes: &[f64],
) -> (BlockKind, Option<usize>, usize) {
    let semantics = classify_block_native(BlockClassificationInput {
        text,
        raw_lines,
        line_sizes,
        is_structural_table: false,
        page_body_size: 11.0,
        profile_body_size: 11.0,
        profile_heading_sizes: &[18.0, 14.0],
        heading_size_ratio: 1.18,
        caps_to_headings: true,
        page_index: 1,
    });
    (
        semantics.kind,
        semantics.heading_level,
        semantics.heading_line_count,
    )
}

pub(in crate::pipeline) fn annotate_table_related_semantics_native(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
) {
    if page.len() != page_semantics.len() {
        return;
    }

    for table_index in 0..page.len() {
        if !block_has_structural_table_native(&page[table_index]) {
            continue;
        }
        set_auxiliary_table_semantics(&mut page_semantics[table_index], BlockKind::Table);

        if table_index > 0 {
            let candidate_index = table_index - 1;
            let candidate = &page[candidate_index];
            if is_table_caption_candidate_native(candidate.text.as_str())
                && blocks_are_near_native(candidate, &page[table_index])
            {
                set_auxiliary_table_semantics(
                    &mut page_semantics[candidate_index],
                    BlockKind::Caption,
                );
            }
        }

        let scan_end = (table_index + 3).min(page.len());
        for candidate_index in (table_index + 1)..scan_end {
            let candidate = &page[candidate_index];
            if block_has_structural_table_native(candidate) {
                break;
            }
            if !blocks_are_near_native(&page[table_index], candidate) {
                continue;
            }
            if is_table_footnote_candidate_native(candidate.text.as_str()) {
                set_auxiliary_table_semantics(
                    &mut page_semantics[candidate_index],
                    BlockKind::Footnote,
                );
            } else if is_table_caption_candidate_native(candidate.text.as_str()) {
                set_auxiliary_table_semantics(
                    &mut page_semantics[candidate_index],
                    BlockKind::Caption,
                );
            }
        }
    }
}

pub(in crate::pipeline) fn block_has_structural_table_native(
    block: &StructuredBlockRecord,
) -> bool {
    block
        .table_grid
        .as_ref()
        .map(|grid| !grid.is_empty())
        .unwrap_or(false)
}

fn set_auxiliary_table_semantics(semantics: &mut BlockSemanticsNative, kind: BlockKind) {
    if kind != BlockKind::Table && semantics.kind == BlockKind::Table {
        return;
    }
    semantics.kind = kind;
    semantics.heading_level = None;
    semantics.heading_text = None;
    semantics.heading_line_count = 0;
}

pub(in crate::pipeline) fn annotate_code_related_semantics_native(
    page: &StructuredPageRecord,
    page_semantics: &mut [BlockSemanticsNative],
    code_font_known: bool,
) {
    if page.len() != page_semantics.len() {
        return;
    }
    let code_flags = code_block_flags(page, code_font_known);
    for (semantics, is_code) in page_semantics.iter_mut().zip(code_flags) {
        if is_code && matches!(semantics.kind, BlockKind::Paragraph | BlockKind::Furniture) {
            set_auxiliary_code_semantics(semantics);
        }
    }
}

fn code_block_flags(page: &StructuredPageRecord, code_font_known: bool) -> Vec<bool> {
    let prose_by_font: Vec<bool> = page
        .iter()
        .map(|block| set_in_prose_font(block, code_font_known))
        .collect();
    let primary: Vec<bool> = page
        .iter()
        .zip(&prose_by_font)
        .map(|(block, &prose)| {
            !prose
                && (set_in_code_font(block, code_font_known)
                    || block_is_primary_code_semantic_candidate_native(block))
        })
        .collect();
    (0..page.len())
        .map(|index| {
            !prose_by_font[index]
                && (primary[index]
                    || block_is_code_semantic_continuation_native(page, index, &primary))
        })
        .collect()
}

fn block_is_primary_code_semantic_candidate_native(block: &StructuredBlockRecord) -> bool {
    if block.table_grid.is_some() {
        return false;
    }
    let lines = block_lines_for_code_analysis_native(block);
    if lines.is_empty() {
        return false;
    }
    let stats = block_code_fragment_stats(block, lines.as_slice(), block_monospace_ratio(block));
    if stats.non_empty < 2 || stats.is_obviously_prose() {
        return false;
    }
    (stats.structural_lines >= 2 && (stats.code_lines >= 2 || stats.strong_lines > 0))
        || (stats.is_codeish() && stats.structural_lines > 0 && stats.monospace_ratio >= 0.45)
        || (stats.is_codeish() && stats.continuation_lines > 0 && stats.monospace_ratio >= 0.72)
}

fn block_is_code_semantic_continuation_native(
    page: &StructuredPageRecord,
    index: usize,
    primary_code_flags: &[bool],
) -> bool {
    let Some(block) = page.get(index) else {
        return false;
    };
    let lines = block_lines_for_code_analysis_native(block);
    if lines.is_empty() {
        return false;
    }
    let stats = block_code_fragment_stats(block, lines.as_slice(), block_monospace_ratio(block));
    if stats.is_obviously_prose() {
        return false;
    }

    let continuation_like = stats.code_lines > 0
        || stats.continuation_lines > 0
        || stats.first_line_continuation
        || stats.ends_with_code_joiner
        || (stats.non_empty <= 2 && stats.monospace_ratio >= 0.72);
    if !continuation_like {
        return false;
    }

    let previous_is_code = index
        .checked_sub(1)
        .filter(|neighbor| primary_code_flags.get(*neighbor).copied().unwrap_or(false))
        .is_some_and(|neighbor| blocks_are_near_native(&page[neighbor], block));
    let next_is_code = primary_code_flags.get(index + 1).copied().unwrap_or(false)
        && page
            .get(index + 1)
            .is_some_and(|neighbor| blocks_are_near_native(block, neighbor));

    previous_is_code || next_is_code
}

fn block_lines_for_code_analysis_native(block: &StructuredBlockRecord) -> Vec<String> {
    if block.raw_lines.is_empty() {
        block
            .text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        block.raw_lines.clone()
    }
}

fn set_auxiliary_code_semantics(semantics: &mut BlockSemanticsNative) {
    semantics.kind = BlockKind::Code;
    semantics.heading_level = None;
    semantics.heading_text = None;
    semantics.heading_line_count = 0;
}

#[derive(Clone)]
struct PreRepairLineSourceNative {
    raw: String,
    line: StructuredLineRecord,
    size: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreRepairLineRoleNative {
    Prose,
    Code,
}

#[derive(Clone, Copy)]
struct PreRepairLineClassificationNative {
    role: PreRepairLineRoleNative,
    anchor: bool,
    monospace_ratio: f64,
}

pub(in crate::pipeline) fn annotate_pre_repair_semantic_roles_native(
    pages: &[StructuredPageRecord],
) -> Vec<StructuredPageRecord> {
    let code_font_known = document_sets_code_in_monospace(pages);
    pages
        .par_iter()
        .map(|page| {
            let mut split_page = Vec::with_capacity(page.len());
            for block in page {
                split_page.extend(split_mixed_code_prose_block_native(block, code_font_known));
            }
            annotate_pre_repair_page_semantic_roles_native(&mut split_page, code_font_known);
            for (index, block) in split_page.iter_mut().enumerate() {
                block.index = index;
            }
            split_page
        })
        .collect()
}

pub(in crate::pipeline) fn apply_materialized_semantic_role_native(
    block: &StructuredBlockRecord,
    semantics: &mut BlockSemanticsNative,
) {
    match block.semantic_role.as_deref() {
        Some("furniture") => {
            semantics.kind = BlockKind::Furniture;
            semantics.heading_level = None;
            semantics.heading_text = None;
            semantics.heading_line_count = 0;
            semantics.heading_source = None;
        }
        Some("table") if block_has_structural_table_native(block) => {
            set_auxiliary_table_semantics(semantics, BlockKind::Table);
        }
        Some("code") => set_auxiliary_code_semantics(semantics),
        Some("math") => {
            semantics.kind = BlockKind::Math;
            semantics.heading_level = None;
            semantics.heading_text = None;
            semantics.heading_line_count = 0;
            semantics.heading_source = None;
        }
        _ => {}
    }
}

const MIN_CODE_FONT_CHARS: usize = 200;

fn monospace_char_counts(block: &StructuredBlockRecord) -> (usize, usize) {
    block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .fold((0, 0), |(monospace, total), span| {
            let count = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
            let monospace = monospace + if span.is_monospace { count } else { 0 };
            (monospace, total + count)
        })
}

pub(in crate::pipeline) fn document_sets_code_in_monospace(pages: &[StructuredPageRecord]) -> bool {
    let (monospace, total) = pages
        .iter()
        .flatten()
        .map(monospace_char_counts)
        .fold((0, 0), |sum, counts| (sum.0 + counts.0, sum.1 + counts.1));
    monospace >= MIN_CODE_FONT_CHARS
        && (monospace as f64) < total as f64 * PROSE_MAX_MONOSPACE_RATIO
}

const CODE_FONT_MIN_RATIO: f64 = 0.9;

fn set_in_code_font(block: &StructuredBlockRecord, code_font_known: bool) -> bool {
    let (monospace, total) = monospace_char_counts(block);
    code_font_known
        && block.table_grid.is_none()
        && total > 0
        && monospace as f64 >= total as f64 * CODE_FONT_MIN_RATIO
}

pub(in crate::pipeline) fn set_in_prose_font(
    block: &StructuredBlockRecord,
    code_font_known: bool,
) -> bool {
    let (monospace, total) = monospace_char_counts(block);
    code_font_known && total > 0 && (monospace as f64) < total as f64 * PROSE_MAX_MONOSPACE_RATIO
}

fn annotate_pre_repair_page_semantic_roles_native(
    page: &mut StructuredPageRecord,
    code_font_known: bool,
) {
    let code_flags = code_block_flags(page, code_font_known);

    for index in 0..page.len() {
        if block_has_structural_table_native(&page[index]) {
            page[index].semantic_role = Some("table".to_string());
            continue;
        }
        if block_has_math_semantic_role_native(&page[index]) {
            page[index].semantic_role = Some("math".to_string());
            continue;
        }
        if code_flags[index] {
            page[index].semantic_role = Some("code".to_string());
        }
    }
}

fn block_has_math_semantic_role_native(block: &StructuredBlockRecord) -> bool {
    matches!(block.semantic_role.as_deref(), Some("math"))
        || block
            .lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
}

fn split_mixed_code_prose_block_native(
    block: &StructuredBlockRecord,
    code_font_known: bool,
) -> Vec<StructuredBlockRecord> {
    if block_has_structural_table_native(block)
        || block_has_math_semantic_role_native(block)
        || matches!(
            block.semantic_role.as_deref(),
            Some("code" | "table" | "math")
        )
    {
        return vec![block.clone()];
    }

    let sources = pre_repair_line_sources_native(block);
    if sources.len() < 2 {
        return vec![block.clone()];
    }

    let evidence = if code_font_known {
        CodeFontEvidence::Document
    } else if sources
        .iter()
        .any(|source| source.line.spans.iter().any(|span| span.is_monospace))
    {
        CodeFontEvidence::Block
    } else {
        CodeFontEvidence::None
    };
    let mut classifications: Vec<PreRepairLineClassificationNative> = sources
        .iter()
        .map(|source| classify_pre_repair_line_native(source, evidence))
        .collect();
    promote_adjacent_terminal_output_lines_native(classifications.as_mut_slice(), &sources);
    blank_lines_take_their_neighbours_role(classifications.as_mut_slice(), &sources);

    let code_lines = classifications
        .iter()
        .filter(|classification| classification.role == PreRepairLineRoleNative::Code)
        .count();
    let prose_lines = classifications.len().saturating_sub(code_lines);
    let has_code_anchor = classifications.iter().any(|classification| {
        classification.role == PreRepairLineRoleNative::Code && classification.anchor
    });
    if code_lines == 0 || prose_lines == 0 || !has_code_anchor {
        return vec![block.clone()];
    }

    let mut split = Vec::new();
    let mut run_start = 0usize;
    let mut run_role = classifications[0].role;
    for index in 1..classifications.len() {
        let next_role = classifications[index].role;
        if next_role == run_role {
            continue;
        }
        split.extend(build_pre_repair_split_block_native(
            block,
            &sources[run_start..index],
            run_role,
        ));
        run_start = index;
        run_role = next_role;
    }
    split.extend(build_pre_repair_split_block_native(
        block,
        &sources[run_start..],
        run_role,
    ));

    if split.len() <= 1 {
        vec![block.clone()]
    } else {
        split
    }
}

fn pre_repair_line_sources_native(block: &StructuredBlockRecord) -> Vec<PreRepairLineSourceNative> {
    let fallback_size = average_positive_line_size(block.line_sizes.as_slice(), 11.0);
    if !block.lines.is_empty() && block.lines.len() == block.raw_lines.len() {
        return block
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| PreRepairLineSourceNative {
                raw: block.raw_lines[index].clone(),
                line: line.clone(),
                size: block
                    .line_sizes
                    .get(index)
                    .copied()
                    .unwrap_or(fallback_size),
            })
            .collect();
    }
    if block.lines.len() > 1 {
        return block
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| PreRepairLineSourceNative {
                raw: line.text.clone(),
                line: line.clone(),
                size: block
                    .line_sizes
                    .get(index)
                    .copied()
                    .unwrap_or(fallback_size),
            })
            .collect();
    }

    let raw_lines: Vec<String> = if block.raw_lines.len() > 1 {
        block.raw_lines.clone()
    } else {
        block.text.lines().map(str::to_string).collect()
    };
    raw_lines
        .into_iter()
        .enumerate()
        .map(|(index, raw)| {
            let size = block
                .line_sizes
                .get(index)
                .copied()
                .unwrap_or(fallback_size);
            PreRepairLineSourceNative {
                line: StructuredLineRecord {
                    text: raw.clone(),
                    spans: vec![StructuredSpanRecord {
                        text: raw.clone(),
                        size,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
                raw,
                size,
            }
        })
        .collect()
}

const PROSE_MAX_MONOSPACE_RATIO: f64 = 0.5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeFontEvidence {
    None,
    Block,
    Document,
}

fn classify_pre_repair_line_native(
    source: &PreRepairLineSourceNative,
    evidence: CodeFontEvidence,
) -> PreRepairLineClassificationNative {
    let trimmed = source.raw.trim();
    if trimmed.is_empty() {
        return PreRepairLineClassificationNative {
            role: PreRepairLineRoleNative::Prose,
            anchor: false,
            monospace_ratio: 0.0,
        };
    }

    let monospace_ratio = line_monospace_ratio_native(&source.line);
    let (is_code, is_strong) = code_line_flags_native(source.raw.as_str(), monospace_ratio);
    let structural = has_structural_code_signal_native(trimmed);
    let set_in_prose_font =
        evidence != CodeFontEvidence::None && monospace_ratio < PROSE_MAX_MONOSPACE_RATIO;
    let set_in_code_font =
        evidence != CodeFontEvidence::None && monospace_ratio >= CODE_FONT_MIN_RATIO;
    if (is_code || set_in_code_font) && !set_in_prose_font {
        return PreRepairLineClassificationNative {
            role: PreRepairLineRoleNative::Code,
            anchor: is_strong || structural || monospace_ratio >= 0.6,
            monospace_ratio,
        };
    }

    PreRepairLineClassificationNative {
        role: PreRepairLineRoleNative::Prose,
        anchor: false,
        monospace_ratio,
    }
}

fn promote_adjacent_terminal_output_lines_native(
    classifications: &mut [PreRepairLineClassificationNative],
    sources: &[PreRepairLineSourceNative],
) {
    if classifications.len() != sources.len() {
        return;
    }
    let anchors: Vec<bool> = classifications
        .iter()
        .map(|classification| {
            classification.role == PreRepairLineRoleNative::Code && classification.anchor
        })
        .collect();

    for index in 0..classifications.len() {
        if classifications[index].role == PreRepairLineRoleNative::Code {
            continue;
        }
        if classifications[index].monospace_ratio < 0.72 {
            continue;
        }
        let trimmed = sources[index].raw.trim();
        if trimmed.is_empty() || looks_like_sentence_native(trimmed) {
            continue;
        }
        let adjacent_code_anchor = index
            .checked_sub(1)
            .and_then(|left| anchors.get(left))
            .copied()
            .unwrap_or(false)
            || anchors.get(index + 1).copied().unwrap_or(false);
        if adjacent_code_anchor {
            classifications[index].role = PreRepairLineRoleNative::Code;
        }
    }
}

fn blank_lines_take_their_neighbours_role(
    classifications: &mut [PreRepairLineClassificationNative],
    sources: &[PreRepairLineSourceNative],
) {
    let is_blank = |index: usize| sources[index].raw.trim().is_empty();
    let mut previous = None;
    for index in 0..classifications.len().min(sources.len()) {
        if !is_blank(index) {
            previous = Some(classifications[index].role);
            continue;
        }
        let next = (index + 1..sources.len())
            .find(|&later| !is_blank(later))
            .map(|later| classifications[later].role);
        if let Some(role) = previous.or(next) {
            classifications[index].role = role;
        }
    }
}

fn build_pre_repair_split_block_native(
    original: &StructuredBlockRecord,
    sources: &[PreRepairLineSourceNative],
    role: PreRepairLineRoleNative,
) -> Option<StructuredBlockRecord> {
    let first = sources
        .iter()
        .position(|source| !source.raw.trim().is_empty())?;
    let last = sources
        .iter()
        .rposition(|source| !source.raw.trim().is_empty())?;
    let sources = &sources[first..=last];
    let raw_lines: Vec<String> = sources.iter().map(|source| source.raw.clone()).collect();
    let lines: Vec<StructuredLineRecord> = sources
        .iter()
        .map(|source| {
            let mut line = source.line.clone();
            line.text = source.raw.clone();
            line
        })
        .collect();
    let line_sizes: Vec<f64> = sources.iter().map(|source| source.size).collect();
    let text = raw_lines.join("\n");
    let semantic_role = match role {
        PreRepairLineRoleNative::Code => Some("code".to_string()),
        PreRepairLineRoleNative::Prose => original
            .semantic_role
            .clone()
            .or_else(|| Some("paragraph".to_string())),
    };

    Some(StructuredBlockRecord {
        index: original.index,
        text,
        raw_lines,
        line_sizes,
        lines,
        bbox: original.bbox,
        table_grid: None,
        table_type: None,
        table_score: original.table_score,
        semantic_role,
    })
}

fn is_table_caption_candidate_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let lower = normalized.to_ascii_lowercase();
    let trimmed = lower.trim();
    if !(4..=220).contains(&trimmed.len()) {
        return false;
    }
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(|ch: char| matches!(ch, '.' | ':' | '-' | '#'));
    matches!(
        first,
        "table"
            | "tab"
            | "figure"
            | "fig"
            | "exhibit"
            | "chart"
            | "graph"
            | "tabela"
            | "quadro"
            | "figura"
            | "imagem"
            | "grafico"
    )
}

fn is_table_footnote_candidate_native(text: &str) -> bool {
    let normalized = normalize_spaces(text);
    let lower = normalized.to_ascii_lowercase();
    let trimmed = lower.trim();
    if trimmed.is_empty() || trimmed.len() > 260 {
        return false;
    }
    trimmed.starts_with("note:")
        || trimmed.starts_with("notes:")
        || trimmed.starts_with("source:")
        || trimmed.starts_with("sources:")
        || trimmed.starts_with("legend:")
        || trimmed.starts_with("caption:")
        || trimmed.starts_with("nota:")
        || trimmed.starts_with("notas:")
        || trimmed.starts_with("fonte:")
        || trimmed.starts_with("obs:")
        || trimmed.starts_with("* ")
}

pub(in crate::pipeline) fn blocks_are_near_native(
    left: &StructuredBlockRecord,
    right: &StructuredBlockRecord,
) -> bool {
    let Some((left_x0, left_y0, left_x1, left_y1)) = left.bbox else {
        return true;
    };
    let Some((right_x0, right_y0, right_x1, right_y1)) = right.bbox else {
        return true;
    };
    let vertical_gap = if left_y1 < right_y0 {
        right_y0 - left_y1
    } else if right_y1 < left_y0 {
        left_y0 - right_y1
    } else {
        0.0
    };
    if vertical_gap > 96.0 {
        return false;
    }

    let overlap = left_x1.min(right_x1) - left_x0.max(right_x0);
    let left_width = (left_x1 - left_x0).max(1.0);
    let right_width = (right_x1 - right_x0).max(1.0);
    overlap > 0.0 && overlap / left_width.min(right_width) >= 0.18
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn a_list_item_may_wrap_onto_lines_without_a_marker() {
        assert!(is_list_block_native(&lines(&[
            "• Rust will auto-dereference in some cases, in particular",
            "when invoking methods.",
            "• Explicit referencing is required otherwise.",
        ])));
        assert!(is_list_block_native(&lines(&[
            "2. Run the tests before you push, and fix every",
            "failure you find first.",
        ])));
        assert!(is_list_block_native(&lines(&["a) first", "b) second"])));
        assert!(!is_list_block_native(&lines(&[
            "J. Smith wrote the first version of the",
            "allocator in 1998.",
        ])));
        assert!(!is_list_block_native(&lines(&[
            "The allocator is described below",
            "• as a list of steps",
        ])));
    }

    #[test]
    fn section_numbers_count_their_levels_with_or_without_a_closing_dot() {
        assert_eq!(
            numbered_heading_depth_native("3. Impact on Operations"),
            Some(1)
        );
        assert_eq!(
            numbered_heading_depth_native("3.1 Status of Operations"),
            Some(2)
        );
        assert_eq!(
            numbered_heading_depth_native("3.1. Status of Operations"),
            Some(2)
        );
        assert_eq!(numbered_heading_depth_native("2.4.1. Sampling"), Some(3));
        assert_eq!(numbered_heading_depth_native("3.1.Status"), None);
    }

    fn block(cells: &[&str], bold: bool, gap: f64) -> StructuredBlockRecord {
        let mut x = 72.0;
        let spans: Vec<StructuredSpanRecord> = cells
            .iter()
            .map(|cell| {
                let width = cell.chars().count() as f64 * 5.0;
                let span = StructuredSpanRecord {
                    text: cell.to_string(),
                    size: 10.0,
                    bold,
                    italic: false,
                    is_monospace: false,
                    bbox: Some((x, 100.0, x + width, 110.0)),
                };
                x += width + gap;
                span
            })
            .collect();
        let text = cells.join(" ");
        StructuredBlockRecord {
            index: 0,
            text: text.clone(),
            raw_lines: vec![text.clone()],
            line_sizes: vec![10.0],
            lines: vec![StructuredLineRecord {
                text,
                spans,
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((72.0, 100.0, 400.0, 110.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    fn paragraph() -> BlockSemanticsNative {
        BlockSemanticsNative {
            kind: BlockKind::Paragraph,
            heading_level: None,
            heading_text: None,
            heading_line_count: 0,
            heading_source: None,
        }
    }

    const BODY: &str =
        "The survey asked owners how their operations changed over the year and why.";

    fn promote(pages: Vec<StructuredPageRecord>) -> Vec<Vec<BlockSemanticsNative>> {
        let mut semantics: Vec<Vec<BlockSemanticsNative>> = pages
            .iter()
            .map(|page| page.iter().map(|_| paragraph()).collect())
            .collect();
        let contexts = vec![PageDocumentContextNative::default(); pages.len()];
        promote_standalone_bold_titles_native(&pages, &mut semantics, &contexts);
        semantics
    }

    #[test]
    fn a_bold_line_that_introduces_body_text_becomes_a_title() {
        let page = vec![
            block(&["Status of Business Operations"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        let semantics = promote(vec![page]);
        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
        assert_eq!(
            semantics[0][0].heading_text.as_deref(),
            Some("Status of Business Operations")
        );
        assert_eq!(semantics[0][1].kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_bold_margin_note_inside_a_sentence_stays_a_paragraph() {
        let page = vec![
            block(
                &["This section describes heuristics that reveal responsibili-"],
                false,
                2.0,
            ),
            block(&["Seeing"], true, 2.0),
            block(
                &["ties in existing code, which we only uncover."],
                false,
                2.0,
            ),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert_eq!(promote(vec![page])[0][1].kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_bold_label_before_a_lettered_item_is_a_title() {
        let page = vec![
            block(&["Trash"], true, 2.0),
            block(
                &["m. Waste Segregation and Segregated Bins. The office sorts it."],
                false,
                2.0,
            ),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Heading);
    }

    fn listing(lines: &[&str]) -> StructuredBlockRecord {
        let records: Vec<StructuredLineRecord> = lines
            .iter()
            .map(|line| StructuredLineRecord {
                text: line.to_string(),
                spans: (!line.is_empty())
                    .then(|| StructuredSpanRecord {
                        text: line.to_string(),
                        size: 9.0,
                        bold: false,
                        italic: false,
                        is_monospace: true,
                        bbox: Some((72.0, 100.0, 300.0, 109.0)),
                    })
                    .into_iter()
                    .collect(),
                math_kind: None,
                math_tex: None,
            })
            .collect();
        StructuredBlockRecord {
            index: 0,
            text: lines.join(
                "
",
            ),
            raw_lines: lines.iter().map(|line| line.to_string()).collect(),
            line_sizes: vec![9.0; lines.len()],
            lines: records,
            bbox: Some((72.0, 100.0, 300.0, 200.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }
    }

    #[test]
    fn a_listing_with_blank_lines_stays_one_block() {
        let block = listing(&["void reset(int *n)", "{", "", "    *n = 0;", "}"]);
        let split = split_mixed_code_prose_block_native(&block, true);
        assert_eq!(split.len(), 1);
        assert_eq!(split[0].raw_lines, block.raw_lines);
    }

    #[test]
    fn a_plain_word_line_in_the_listing_font_stays_with_the_listing() {
        let block = listing(&["static void", "reset(int *n)", "{", "    *n = 0;", "}"]);
        assert_eq!(split_mixed_code_prose_block_native(&block, false).len(), 1);
    }

    #[test]
    fn a_bold_table_header_row_stays_a_paragraph() {
        let page = vec![
            block(&["Type", "Description", "Values"], true, 60.0),
            block(&[BODY], false, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert_eq!(promote(vec![page])[0][0].kind, BlockKind::Paragraph);
    }

    #[test]
    fn numbered_bold_lines_are_titles_even_one_paragraph_apart() {
        let page = vec![
            block(&["01 - Find Your Sources"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["02 - Prepare the Content"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["III. Review the Draft"], true, 2.0),
            block(&[BODY], false, 2.0),
        ];
        let semantics = promote(vec![page]);
        assert!(
            semantics[0]
                .iter()
                .step_by(2)
                .all(|semantics| semantics.kind == BlockKind::Heading)
        );
    }

    #[test]
    fn bold_lines_as_the_ordinary_texture_are_not_titles() {
        let page = vec![
            block(&["First Term Here"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["Second Term Here"], true, 2.0),
            block(&[BODY], false, 2.0),
            block(&["Third Term Here"], true, 2.0),
            block(&[BODY], false, 2.0),
        ];
        assert!(
            promote(vec![page])
                .iter()
                .flatten()
                .all(|semantics| semantics.kind == BlockKind::Paragraph)
        );
    }
}
