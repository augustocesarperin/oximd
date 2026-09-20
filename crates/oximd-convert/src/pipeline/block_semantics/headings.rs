use super::*;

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
    if starts_with_list_marker(text) || text.contains('|') {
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
    !matches!(text.chars().last(), Some('.' | '!' | ';'))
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
    let text: String = text.chars().map(oximd_core::unstyled_char).collect();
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
        || text.contains('\\')
        || text.contains('_')
        || text.contains('|')
        || text
            .split_whitespace()
            .any(|token| is_path(token) || names_a_source_file(token));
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

fn is_path(token: &str) -> bool {
    let file = token.rsplit('/').next().unwrap_or_default();
    token.contains('/')
        && (token.starts_with(['/', '.', '~'])
            || token.matches('/').count() >= 2
            || (file.contains('.') && !file.ends_with('.')))
}

fn names_a_source_file(token: &str) -> bool {
    let token = token.trim_end_matches([',', ';', ':', ')']);
    token.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && stem
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
            && matches!(extension, "c" | "h" | "so" | "o")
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

pub(super) fn should_suppress_heading_candidate_native(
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
        || oximd_core::ends_with_page_reference(normalized.trim_end_matches(','))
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

pub(super) fn heading_source_for_explicit(
    level: Option<usize>,
    text: &str,
) -> Option<&'static str> {
    if level.is_some() && explicit_heading_level_hint_native(text).is_some() {
        Some("numbering")
    } else if level.is_some() {
        Some("style")
    } else {
        None
    }
}

pub(super) fn explicit_heading_level_hint_native(text: &str) -> Option<usize> {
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
        && first_letter.is_some_and(|ch| !ch.is_lowercase())
        && digits * 5 <= visible * 2
}

pub(super) fn numbered_heading_depth_native(text: &str) -> Option<usize> {
    let caps = MULTI_NUMBERED_HEADING_RE.captures(text)?;
    let number = caps.get(1).or_else(|| caps.get(2)).map(|m| m.as_str())?;
    let depth = number
        .split('.')
        .filter(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
        .count();
    if depth == 0 { None } else { Some(depth.min(6)) }
}

pub(super) struct HeadingCandidateNative {
    pub(super) lines: Vec<String>,
    pub(super) joined_text: String,
}

pub(super) fn heading_line_group_native(raw_lines: &[String]) -> Option<HeadingCandidateNative> {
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

fn numbered_title_over_wrapped_prose_native(
    raw_lines: &[String],
) -> Option<HeadingCandidateNative> {
    let mut lines = raw_lines
        .iter()
        .map(|line| normalize_spaces(line))
        .filter(|line| !line.is_empty());
    let title = lines.next()?;
    let opening = lines.next()?;
    let continuation = lines.next()?;
    let wraps_into_prose = opening.starts_with(char::is_uppercase)
        && continuation.starts_with(char::is_lowercase)
        && !looks_numbered_heading_normalized_native(&opening);
    (wraps_into_prose
        && looks_headingish_line_normalized_native(&title)
        && numbered_heading_depth_native(&title).is_some())
    .then(|| HeadingCandidateNative {
        lines: vec![title.clone()],
        joined_text: title,
    })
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

pub(super) fn normalize_leading_mixed_heading_block_native(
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

    let heading_candidate = leading_heading_line_group_native(block.raw_lines.as_slice())
        .filter(|candidate| {
            tail_looks_like_paragraph_after_heading_native(
                block.raw_lines.as_slice(),
                candidate.lines.len(),
            )
        })
        .or_else(|| numbered_title_over_wrapped_prose_native(block.raw_lines.as_slice()))?;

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
        resolve_heading_level_native(avg_line_size, page_body_size, profile_heading_sizes)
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
        .map(oximd_core::unstyled_char)
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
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
    profile_heading_sizes: &[f64],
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
    let heading_level = explicit_heading_level.unwrap_or_else(|| {
        resolve_heading_level_native(avg_line_size, page_body_size, profile_heading_sizes)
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

const SIZE_ROUNDING: f64 = 0.01;
const MAX_HEADING_LEVEL: usize = 6;
const BOLD_TITLE_MAX_LINES: usize = 2;

const BOLD_TITLE_MAX_WORDS: usize = 12;

const BOLD_LABEL_MAX_WORDS: usize = 6;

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
            let all_bold = block_is_all_bold_native(block);
            if !all_bold && matches!(block_semantics.kind, BlockKind::Paragraph | BlockKind::List) {
                body_paragraphs += 1;
            }
            if (block_semantics.kind != BlockKind::Paragraph && !lone_numbered_item) || !all_bold {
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
            let introduces_a_list = semantics
                .get(index + 1)
                .is_some_and(|next| next.kind == BlockKind::List);
            if let Some(title) = introduces_body
                .then(|| standalone_bold_title_text(block, introduces_a_list))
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
            heading_source: Some(if explicit_heading_level_hint_native(&title).is_some() {
                "numbering"
            } else {
                "style"
            }),
            heading_text: Some(title),
            heading_line_count: line_count,
        };
    }
}

fn opens_with_section_number(title: &str) -> bool {
    let Some((token, rest)) = title.split_once(char::is_whitespace) else {
        return false;
    };
    let number = token.trim_end_matches(['.', ')', ':', '-']);
    let arabic = !number.is_empty()
        && number
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let lettered = number.len() == 1 && number.bytes().all(|b| b.is_ascii_uppercase());
    let roman = token.ends_with(['.', ')']) && (lettered || is_roman_numeral(number));
    (arabic || roman)
        && rest
            .trim_start_matches(['-', '\u{2013}', ':', ' '])
            .starts_with(char::is_uppercase)
}

fn is_roman_numeral(text: &str) -> bool {
    const NUMERALS: [(usize, &str); 9] = [
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut value = 0usize;
    let mut rest = text;
    for (amount, numeral) in NUMERALS {
        while let Some(tail) = rest.strip_prefix(numeral) {
            value += amount;
            rest = tail;
        }
    }
    let mut canonical = String::new();
    let mut left = value;
    for (amount, numeral) in NUMERALS {
        while left >= amount {
            canonical.push_str(numeral);
            left -= amount;
        }
    }
    value > 0 && rest.is_empty() && canonical == text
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

fn standalone_bold_title_text(
    block: &StructuredBlockRecord,
    introduces_a_list: bool,
) -> Option<String> {
    if block.table_grid.is_some()
        || block.raw_lines.is_empty()
        || block.raw_lines.len() > BOLD_TITLE_MAX_LINES
        || !spans_run_contiguously(block)
    {
        return None;
    }
    let title = match heading_line_group_native(&block.raw_lines) {
        Some(group) => group.joined_text,
        None => numbered_title_line(block)?,
    };
    let words = title.split_whitespace().count();
    let letters = title.chars().filter(|ch| ch.is_alphabetic()).count();
    let opens_like_a_title = title
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase() || ch.is_ascii_digit());
    let labels_a_list = introduces_a_list && words <= BOLD_LABEL_MAX_WORDS;
    let left_open = title.ends_with(['.', ',', ';']) || (title.ends_with(':') && !labels_a_list);
    (words <= BOLD_TITLE_MAX_WORDS
        && letters >= BOLD_TITLE_MIN_LETTERS
        && opens_like_a_title
        && !left_open)
        .then_some(title)
}

fn numbered_title_line(block: &StructuredBlockRecord) -> Option<String> {
    let [line] = block.raw_lines.as_slice() else {
        return None;
    };
    let line = normalize_spaces(line);
    let plain_title = !line.ends_with(['?', '!'])
        && !line.contains('|')
        && line.split_whitespace().count() <= 14
        && !STRUCT_ISBN_RE.is_match(&line)
        && !STRUCT_URLISH_RE.is_match(&line)
        && !STRUCT_PRICE_RE.is_match(&line);
    (opens_with_section_number(&line) && plain_title).then_some(line)
}

pub(in crate::pipeline) fn demote_chart_label_headings_native(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) {
    let short_document = pages.len() < MAX_PAGES_WITHOUT_REPEATS;
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let edges = page_edges(page).filter(|_| short_document);
        for (block, block_semantics) in page.iter().zip(semantics.iter_mut()) {
            if block_semantics.kind != BlockKind::Heading
                || block_semantics.heading_source == Some("outline")
            {
                continue;
            }
            let text = block_semantics
                .heading_text
                .as_deref()
                .unwrap_or(block.text.as_str());
            let numbered = numbered_heading_depth_native(text).is_some();
            let small_at_the_edge = !numbered
                && edges.is_some_and(|(top, bottom, body_size)| {
                    let largest = block.line_sizes.iter().copied().fold(0.0, f64::max);
                    largest < body_size * SMALLER_THAN_BODY
                        && block
                            .bbox
                            .is_some_and(|bbox| bbox.3 <= top || bbox.1 >= bottom)
                });
            if small_at_the_edge
                || reads_as_figures(text)
                || (!numbered
                    && !heading_lines_run_contiguously(block, block_semantics.heading_line_count))
            {
                *block_semantics = BlockSemanticsNative::default();
            }
        }
    }
}

pub(in crate::pipeline) fn demote_callout_labels_native(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) {
    let largest_heading = pages
        .iter()
        .zip(all_page_semantics.iter())
        .flat_map(|(page, semantics)| page.iter().zip(semantics))
        .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
        .map(|(block, _)| largest_size(block))
        .fold(0.0, f64::max);
    let mut labels: Vec<(usize, usize, Option<String>)> = Vec::new();
    for (page_index, (page, semantics)) in pages.iter().zip(all_page_semantics.iter()).enumerate() {
        let Some(column) = TextColumn::measure(page) else {
            continue;
        };
        for (index, (block, candidate)) in page.iter().zip(semantics).enumerate() {
            let text = candidate
                .heading_text
                .as_deref()
                .unwrap_or(block.text.as_str());
            if candidate.kind != BlockKind::Heading
                || candidate.heading_source == Some("outline")
                || numbered_heading_depth_native(text).is_some()
            {
                continue;
            }
            if column.sets_beside(block) {
                labels.push((
                    page_index,
                    index,
                    Some(normalize_spaces(text).to_lowercase()),
                ));
            } else if largest_size(block) < largest_heading
                && column.titles_a_box(page, semantics, index)
            {
                labels.push((page_index, index, None));
            }
        }
    }
    let mut pages_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for (page_index, _, side) in &labels {
        if let Some(text) = side {
            pages_of.entry(text).or_default().push(*page_index);
        }
    }
    let running: std::collections::HashSet<&str> = pages_of
        .into_iter()
        .filter(|(_, pages)| runs_page_after_page(pages))
        .map(|(text, _)| text)
        .collect();
    for (page_index, index, side) in &labels {
        let furniture = side.as_deref().is_some_and(|text| running.contains(text));
        all_page_semantics[*page_index][*index] = BlockSemanticsNative {
            kind: if furniture {
                BlockKind::Furniture
            } else {
                BlockKind::Paragraph
            },
            ..BlockSemanticsNative::default()
        };
    }
}

const MIN_RUNNING_TITLE_PAGES: usize = 3;

fn runs_page_after_page(pages: &[usize]) -> bool {
    let (Some(first), Some(last)) = (pages.iter().min(), pages.iter().max()) else {
        return false;
    };
    pages.len() >= MIN_RUNNING_TITLE_PAGES && pages.len() * 2 > last - first
}

const BODY_SIZE_TOLERANCE: f64 = 0.05;
const COLUMN_MIN_SPANS: usize = 3;
const COLUMN_SPAN_MIN_CHARS: usize = 4;
const BOX_ENTRY_EM: f64 = 0.25;
const BOX_MIN_INSET_EM: f64 = 0.5;

fn largest_size(block: &StructuredBlockRecord) -> f64 {
    block.line_sizes.iter().copied().fold(0.0, f64::max)
}

struct TextColumn {
    left: f64,
    right: f64,
    body_size: f64,
}

impl TextColumn {
    fn measure(page: &[StructuredBlockRecord]) -> Option<Self> {
        let (_, _, body_size) = page_edges(page)?;
        let (mut lefts, mut rights): (Vec<f64>, Vec<f64>) = page
            .iter()
            .flat_map(|block| block.lines.iter().flat_map(|line| &line.spans))
            .filter(|span| {
                (span.size - body_size).abs() <= body_size * BODY_SIZE_TOLERANCE
                    && span.text.trim().chars().count() >= COLUMN_SPAN_MIN_CHARS
            })
            .filter_map(|span| span.bbox.map(|bbox| (bbox.0, bbox.2)))
            .unzip();
        if lefts.len() < COLUMN_MIN_SPANS {
            return None;
        }
        lefts.sort_by(f64::total_cmp);
        rights.sort_by(f64::total_cmp);
        let decile = lefts.len() / 10;
        Some(Self {
            left: lefts[decile],
            right: rights[rights.len() - 1 - decile],
            body_size,
        })
    }

    fn sets_beside(&self, block: &StructuredBlockRecord) -> bool {
        largest_size(block) < self.body_size * SMALLER_THAN_BODY
            && block
                .bbox
                .is_some_and(|(x0, _, x1, _)| x1 <= self.left || x0 >= self.right)
    }

    fn titles_a_box(
        &self,
        page: &[StructuredBlockRecord],
        semantics: &[BlockSemanticsNative],
        index: usize,
    ) -> bool {
        let Some((x0, _, x1, _)) = page[index].bbox else {
            return false;
        };
        let centred = ((x0 + x1) / 2.0 - (self.left + self.right) / 2.0).abs() <= self.body_size
            && x0 >= self.left + self.body_size;
        if !centred {
            return false;
        }
        let framed: Vec<(f64, f64)> = page
            .iter()
            .zip(semantics)
            .skip(index + 1)
            .map_while(|(block, semantics)| {
                let (x0, _, x1, _) = block.bbox.filter(|_| {
                    !matches!(semantics.kind, BlockKind::Heading | BlockKind::Furniture)
                })?;
                (x0 > self.left + self.body_size * BOX_ENTRY_EM).then_some((x0, x1))
            })
            .collect();
        if framed.is_empty() {
            return false;
        }
        let inner_left = framed
            .iter()
            .map(|&(x0, _)| x0)
            .fold(f64::INFINITY, f64::min);
        let inner_right = framed.iter().map(|&(_, x1)| x1).fold(0.0, f64::max);
        let (left_inset, right_inset) = (inner_left - self.left, self.right - inner_right);
        let inset = self.body_size * BOX_MIN_INSET_EM;
        left_inset >= inset
            && right_inset >= inset
            && (left_inset - right_inset).abs() <= self.body_size
    }
}

pub(in crate::pipeline) fn title_a_document_without_headings_native(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) {
    if all_page_semantics
        .iter()
        .flatten()
        .any(|semantics| semantics.kind == BlockKind::Heading)
    {
        return;
    }
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let body_size = page_edges(page).map(|(_, _, body_size)| body_size);
        let words_after = |index: usize| -> Vec<usize> {
            page.iter()
                .skip(index + 1)
                .take(FALLBACK_LOOKAHEAD_BLOCKS)
                .map(|block| block.text.split_whitespace().count())
                .collect()
        };
        for (index, block) in page.iter().enumerate() {
            if !matches!(
                semantics[index].kind,
                BlockKind::Paragraph | BlockKind::List
            ) || block.raw_lines.len() > FALLBACK_MAX_LINES
                || crate::pipeline::image_ocr::is_figure_text(block)
            {
                continue;
            }
            let largest = block.line_sizes.iter().copied().fold(0.0, f64::max);
            let smaller_than_body =
                body_size.is_some_and(|body_size| largest < body_size * SMALLER_THAN_BODY);
            let larger_than_body =
                body_size.is_some_and(|body_size| largest >= body_size * FALLBACK_LARGER_THAN_BODY);
            let title = normalize_spaces(&block.text);
            if smaller_than_body
                || !spans_run_contiguously(block)
                || !fallback_title(&title, &words_after(index), larger_than_body)
            {
                continue;
            }
            semantics[index] = BlockSemanticsNative {
                kind: BlockKind::Heading,
                heading_level: Some(1),
                heading_text: Some(title),
                heading_line_count: block.raw_lines.len(),
                heading_source: Some("fallback"),
            };
            return;
        }
    }
}

const FALLBACK_LOOKAHEAD_BLOCKS: usize = 4;
const FALLBACK_MAX_LINES: usize = 2;
const FALLBACK_NUMBERED_MAX_CHARS: usize = 100;
const FALLBACK_NUMBERED_MAX_WORDS: usize = 16;
const FALLBACK_LARGER_THAN_BODY: f64 = 1.2;
const FALLBACK_CAPS_MAX_WORDS: usize = 8;
const FALLBACK_CAPS_MIN_WORDS_AFTER: usize = 6;
const FALLBACK_TITLE_MAX_WORDS: usize = 6;
const FALLBACK_TITLE_MIN_WORDS_AFTER: usize = 15;
const FALLBACK_TITLE_WORDS_RATIO: usize = 3;
const FALLBACK_MIN_WORD_LETTERS: usize = 4;

fn fallback_title(title: &str, words_after: &[usize], larger_than_body: bool) -> bool {
    let words: Vec<&str> = title.split_whitespace().collect();
    let opens_like_a_title = title
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase() || ch.is_ascii_digit());
    let math = title
        .chars()
        .any(|ch| ('\u{2200}'..='\u{22FF}').contains(&ch) || "=<>+".contains(ch));
    let equation_number = title
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .is_some_and(|(_, number)| {
            !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit())
        });
    if words.is_empty()
        || !opens_like_a_title
        || title.contains('|')
        || title.ends_with([',', ';', ':', '-'])
        || math
        || equation_number
        || reads_as_figures(title)
    {
        return false;
    }
    let followed_by_text = words_after
        .iter()
        .any(|&count| count > FALLBACK_TITLE_MIN_WORDS_AFTER);
    if larger_than_body && followed_by_text && !title.ends_with(['!', '?']) {
        return title.chars().count() <= FALLBACK_NUMBERED_MAX_CHARS
            && words.len() <= FALLBACK_NUMBERED_MAX_WORDS;
    }
    let marked_number = words[0].ends_with(['.', ')']) && opens_with_section_number(title);
    if marked_number || explicit_heading_level_hint_native(title).is_some() {
        return title.chars().count() <= FALLBACK_NUMBERED_MAX_CHARS
            && words.len() <= FALLBACK_NUMBERED_MAX_WORDS
            && !title.ends_with(['.', '!', '?']);
    }
    if title.contains(':') {
        return false;
    }
    if words
        .last()
        .is_some_and(|word| word.chars().all(|ch| ch.is_ascii_digit()))
    {
        return false;
    }
    let letters = title.chars().filter(|ch| ch.is_alphabetic()).count();
    let upper = title.chars().filter(|ch| ch.is_uppercase()).count();
    if letters > 0 && upper == letters && words.len() <= FALLBACK_CAPS_MAX_WORDS {
        return words_after
            .iter()
            .any(|&count| count > FALLBACK_CAPS_MIN_WORDS_AFTER);
    }
    let title_case = words.iter().all(|word| {
        word.chars().filter(|ch| ch.is_alphabetic()).count() < FALLBACK_MIN_WORD_LETTERS
            || word.chars().next().is_some_and(|ch| !ch.is_lowercase())
    });
    title_case
        && words.len() <= FALLBACK_TITLE_MAX_WORDS
        && !title.ends_with(['!', '?'])
        && words_after.iter().any(|&count| {
            count > FALLBACK_TITLE_MIN_WORDS_AFTER
                || count >= words.len() * FALLBACK_TITLE_WORDS_RATIO
        })
}

const SMALLER_THAN_BODY: f64 = 0.95;
const MAX_PAGES_WITHOUT_REPEATS: usize = 4;
const EDGE_BAND_SHARE: f64 = 0.08;

fn page_edges(page: &[StructuredBlockRecord]) -> Option<(f64, f64, f64)> {
    let boxes: Vec<(f64, f64, f64, f64)> = page.iter().filter_map(|block| block.bbox).collect();
    let top = boxes
        .iter()
        .map(|bbox| bbox.1)
        .fold(f64::INFINITY, f64::min);
    let bottom = boxes
        .iter()
        .map(|bbox| bbox.3)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut sizes: Vec<(f64, usize)> = page
        .iter()
        .flat_map(|block| block.lines.iter().flat_map(|line| &line.spans))
        .map(|span| (span.size, span.text.chars().count()))
        .filter(|&(size, chars)| size > 0.0 && chars > 0)
        .collect();
    if boxes.is_empty() || sizes.is_empty() || bottom <= top {
        return None;
    }
    sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = sizes.iter().map(|&(_, chars)| chars).sum::<usize>() / 2;
    let mut seen = 0;
    let body_size = sizes
        .iter()
        .find(|&&(_, chars)| {
            seen += chars;
            seen > half
        })
        .map(|&(size, _)| size)?;
    let band = (bottom - top) * EDGE_BAND_SHARE;
    Some((top + band, bottom - band, body_size))
}

fn reads_as_figures(text: &str) -> bool {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if numbered_heading_depth_native(text).is_some() && words.len() > 1 {
        words.remove(0);
    }
    let figure = |word: &str| {
        word.chars().any(|ch| ch.is_ascii_digit())
            && word
                .chars()
                .all(|ch| !ch.is_alphabetic() || matches!(ch, 'x' | 'X'))
    };
    let whole = |word: &str| word.chars().all(|ch| ch.is_ascii_digit());
    let fractions = words
        .iter()
        .filter(|word| figure(word) && !whole(word))
        .count();
    let wholes = words.iter().filter(|word| whole(word)).count();
    let figures = fractions + if wholes >= 2 { wholes } else { 0 };
    words.iter().any(|word| word.contains('%')) || (figures > 0 && figures * 2 >= words.len())
}

fn spans_run_contiguously(block: &StructuredBlockRecord) -> bool {
    heading_lines_run_contiguously(block, block.lines.len())
}

fn heading_lines_run_contiguously(block: &StructuredBlockRecord, heading_lines: usize) -> bool {
    block.lines.iter().take(heading_lines.max(1)).all(|line| {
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
    profile_heading_sizes: &[f64],
) -> usize {
    if let Some(level) = profile_heading_sizes
        .iter()
        .position(|&smallest| avg_line_size + SIZE_ROUNDING >= smallest)
    {
        return level + 1;
    }
    if !profile_heading_sizes.is_empty() {
        return (profile_heading_sizes.len() + 1).min(MAX_HEADING_LEVEL);
    }
    if avg_line_size >= page_body_size * 1.6 {
        1
    } else {
        2
    }
}
