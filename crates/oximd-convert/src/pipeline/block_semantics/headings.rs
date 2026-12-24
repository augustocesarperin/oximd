use super::*;
use oximd_core::{
    Bbox, Division, body_size_at, opening_division, opens_a_caption, weighted_median,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::pipeline) struct HeadingStyleSignature {
    pub(in crate::pipeline) half_point_size: i32,
    pub(in crate::pipeline) boldish: bool,
}

pub(in crate::pipeline) fn caps_counts_lines(raw_lines: &[String]) -> (usize, usize) {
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

pub(in crate::pipeline) fn capitals_look_like_a_heading(letters: usize, upper: usize) -> bool {
    letters > 0 && (letters == upper || (upper as f64 / letters as f64) >= 0.7)
}

pub(in crate::pipeline) fn looks_numbered_heading_normalized(text: &str) -> bool {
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
    !(tail.is_empty() || looks_like_sentence(&tail))
}

pub(in crate::pipeline) fn looks_like_heading_line_normalized(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if looks_numbered_heading_normalized(text) {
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

fn looks_roman_page_label_heading(text: &str) -> bool {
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

fn looks_sparse_heading_fragment(text: &str) -> bool {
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
        && tokens.iter().all(|token| {
            let symbol = token.trim_start_matches(['-', '+', '\u{2212}']);
            (1..=2).contains(&symbol.len()) && symbol.chars().all(|ch| ch.is_ascii_alphanumeric())
        })
}

fn heading_looks_like_a_caption(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if matches!(
        compact_heading_signal_text(lower.as_str()).as_str(),
        "tableofcontents" | "listoffigures" | "listoftables"
    ) {
        return false;
    }
    opens_a_caption(text)
}

fn heading_looks_like_code(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let words = text.split_whitespace().count();
    if words == 0 || words > 10 {
        return false;
    }
    if opening_division(text).is_some() {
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

fn looks_early_front_matter_heading_noise(text: &str, page_index: usize) -> bool {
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

pub(super) fn should_suppress_heading_candidate(
    text: &str,
    avg_line_size: f64,
    page_body_size: f64,
    explicit_heading_level: Option<usize>,
    early_page: Option<usize>,
) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() {
        return true;
    }
    if explicit_heading_level.is_some() {
        return false;
    }
    if looks_roman_page_label_heading(normalized.as_str())
        || oximd_core::ends_with_page_reference(normalized.trim_end_matches(','))
        || looks_sparse_heading_fragment(normalized.as_str())
        || early_page.is_some_and(|page_index| {
            looks_early_front_matter_heading_noise(normalized.as_str(), page_index)
        })
        || heading_looks_like_a_caption(normalized.as_str())
        || looks_like_prose_heading(normalized.as_str(), avg_line_size, page_body_size)
    {
        return true;
    }

    let words = normalized.split_whitespace().count();
    if heading_looks_like_code(normalized.as_str())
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

pub(in crate::pipeline) fn looks_like_prose_heading(
    text: &str,
    avg_line_size: f64,
    page_body_size: f64,
) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    if explicit_heading_level_hint(normalized.as_str()).is_some() {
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
    let sentenceish = looks_like_sentence(normalized.as_str());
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

pub(super) fn explicit_heading_level_hint(text: &str) -> Option<usize> {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() || normalized.chars().count() > 120 {
        return None;
    }
    if looks_like_chapter_prose_reference(normalized.as_str()) {
        return None;
    }
    if looks_like_false_heading_payload(text) {
        return None;
    }
    match opening_division(&normalized) {
        Some(Division::Section) => numbered_heading_depth(&normalized).or(Some(2)),
        Some(_) => Some(1),
        None => numbered_heading_depth(&normalized),
    }
}

pub(in crate::pipeline) fn looks_like_chapter_prose_reference(text: &str) -> bool {
    let normalized = squeeze_spaces(text);
    if normalized.is_empty() {
        return false;
    }
    let lower = normalized.to_ascii_lowercase();
    let chars = normalized.chars().count();
    if numbered_heading_depth(normalized.as_str()).is_some()
        && (lower.contains("listing ")
            || (lower.contains(" chapter ") && chars > 60)
            || chars > 100)
    {
        return true;
    }
    if opening_division(&normalized).is_none_or(|division| division == Division::Section) {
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

pub(in crate::pipeline) fn looks_like_false_heading_payload(text: &str) -> bool {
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

pub(super) fn numbered_heading_depth(text: &str) -> Option<usize> {
    let caps = MULTI_NUMBERED_HEADING_RE.captures(text)?;
    let number = caps.get(1).or_else(|| caps.get(2)).map(|m| m.as_str())?;
    let depth = number
        .split('.')
        .filter(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
        .count();
    if depth == 0 { None } else { Some(depth.min(6)) }
}

pub(super) struct HeadingCandidate {
    pub(super) lines: Vec<String>,
    pub(super) joined_text: String,
}

pub(super) fn heading_line_group(raw_lines: &[String]) -> Option<HeadingCandidate> {
    let mut lines = Vec::with_capacity(raw_lines.len().min(3));
    let mut total_chars = 0usize;
    let mut total_words = 0usize;

    for raw_line in raw_lines {
        let line = squeeze_spaces(raw_line);
        if line.is_empty() {
            continue;
        }
        if lines.len() >= 3 || !looks_like_heading_line_normalized(&line) {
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
    Some(HeadingCandidate { lines, joined_text })
}

fn leading_heading_line_group(raw_lines: &[String]) -> Option<HeadingCandidate> {
    let normalized_lines: Vec<String> = raw_lines
        .iter()
        .map(|line| squeeze_spaces(line))
        .filter(|line| !line.is_empty())
        .collect();
    if normalized_lines.len() < 2 {
        return None;
    }

    let mut lines = Vec::with_capacity(normalized_lines.len().min(3));
    let mut total_chars = 0usize;
    let mut total_words = 0usize;

    for line in normalized_lines.iter().take(3) {
        if !looks_like_heading_line_normalized(line) {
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
    Some(HeadingCandidate { lines, joined_text })
}

fn has_hanging_number(block: &StructuredBlockRecord) -> bool {
    let [first, next, third, ..] = block.lines.as_slice() else {
        return false;
    };
    if numbered_heading_depth(&squeeze_spaces(&first.text)).is_none() {
        return false;
    }
    let bounds = |line: &StructuredLineRecord| {
        line.spans
            .iter()
            .filter_map(|span| span.bbox)
            .reduce(oximd_core::bbox_union)
    };
    let (Some(a), Some(b), Some(c)) = (bounds(first), bounds(next), bounds(third)) else {
        return false;
    };
    let size = b.3 - b.1;
    size > 0.0
        && b.0.min(c.0) - a.0 >= size
        && (a.2 - b.2).abs() < size * 0.5
        && (b.1 - a.3 - (c.1 - b.3)).abs() < size * 0.25
}

fn numbered_title_over_wrapped_prose(raw_lines: &[String]) -> Option<HeadingCandidate> {
    let mut lines = raw_lines
        .iter()
        .map(|line| squeeze_spaces(line))
        .filter(|line| !line.is_empty());
    let title = lines.next()?;
    let opening = lines.next()?;
    let continuation = lines.next()?;
    let wraps_into_prose = opening.starts_with(char::is_uppercase)
        && continuation.starts_with(char::is_lowercase)
        && !looks_numbered_heading_normalized(&opening);
    (wraps_into_prose
        && looks_like_heading_line_normalized(&title)
        && numbered_heading_depth(&title).is_some())
    .then(|| HeadingCandidate {
        lines: vec![title.clone()],
        joined_text: title,
    })
}

fn tail_looks_like_paragraph_after_heading(
    raw_lines: &[String],
    heading_line_count: usize,
) -> bool {
    let tail_lines: Vec<String> = raw_lines
        .iter()
        .skip(heading_line_count)
        .map(|line| squeeze_spaces(line))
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
    if first.split_whitespace().count() >= 8 && !looks_like_heading_line_normalized(first) {
        return true;
    }

    let merged_tail = squeeze_spaces(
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
        && looks_like_sentence(&merged_tail)
    {
        return true;
    }

    let heading_like_tail_lines = tail_lines
        .iter()
        .take(3)
        .filter(|line| looks_like_heading_line_normalized(line))
        .count();
    let long_tail_lines = tail_lines
        .iter()
        .take(3)
        .filter(|line| line.split_whitespace().count() >= 8 || line.chars().count() >= 64)
        .count();

    long_tail_lines > 0 && heading_like_tail_lines == 0
}

fn title_over_its_text(block: &StructuredBlockRecord) -> Option<HeadingCandidate> {
    let lines = block.raw_lines.as_slice();
    leading_heading_line_group(lines)
        .filter(|title| tail_looks_like_paragraph_after_heading(lines, title.lines.len()))
        .or_else(|| numbered_title_over_wrapped_prose(lines))
        .filter(|_| !has_hanging_number(block))
}

pub(in crate::pipeline) fn may_be_led_by_a_title(block: &StructuredBlockRecord) -> bool {
    !is_list_block(&block.raw_lines) && title_over_its_text(block).is_some()
}

fn average_leading_heading_size(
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
pub(in crate::pipeline) struct PageHeadingScale<'a> {
    pub(in crate::pipeline) page_body_size: f64,
    pub(in crate::pipeline) profile_body_size: f64,
    pub(in crate::pipeline) profile_heading_sizes: &'a [f64],
    pub(in crate::pipeline) heading_size_ratio: f64,
    pub(in crate::pipeline) caps_to_headings: bool,
    pub(in crate::pipeline) page_index: usize,
}

pub(super) fn heading_of(
    title: HeadingCandidate,
    explicit_level: Option<usize>,
    line_size: f64,
    body_size: f64,
    heading_sizes: &[f64],
) -> BlockSemantics {
    let (level, source) = match explicit_level {
        Some(level) => (level, HeadingSource::Numbering),
        None => (
            resolve_heading_level(line_size, body_size, heading_sizes),
            HeadingSource::Style,
        ),
    };
    BlockSemantics::heading(level, title.joined_text, title.lines.len(), source)
}

pub(super) fn normalize_leading_mixed_heading_block(
    block: &StructuredBlockRecord,
    semantics: &BlockSemantics,
    scale: PageHeadingScale,
) -> Option<BlockSemantics> {
    let PageHeadingScale {
        page_body_size,
        profile_body_size,
        profile_heading_sizes,
        heading_size_ratio,
        caps_to_headings,
        page_index,
    } = scale;
    if semantics.kind != BlockKind::Paragraph
        || block.table_grid.is_some()
        || block.no_title.is_some()
    {
        return None;
    }

    let heading_candidate = title_over_its_text(block)?;
    let avg_line_size =
        average_leading_heading_size(block, heading_candidate.lines.len(), page_body_size);
    let heading_by_size = avg_line_size >= page_body_size * heading_size_ratio
        || avg_line_size >= profile_body_size * heading_size_ratio;
    let (caps_letters, caps_upper) = if caps_to_headings {
        caps_counts_lines(heading_candidate.lines.as_slice())
    } else {
        (0usize, 0usize)
    };
    let heading_by_caps =
        caps_to_headings && capitals_look_like_a_heading(caps_letters, caps_upper);
    let explicit_heading_level =
        explicit_heading_level_hint(heading_candidate.joined_text.as_str());

    if !heading_by_size && !heading_by_caps && explicit_heading_level.is_none() {
        return None;
    }
    if should_suppress_heading_candidate(
        heading_candidate.joined_text.as_str(),
        avg_line_size,
        page_body_size,
        explicit_heading_level,
        Some(page_index),
    ) {
        return None;
    }

    Some(heading_of(
        heading_candidate,
        explicit_heading_level,
        avg_line_size,
        page_body_size,
        profile_heading_sizes,
    ))
}

pub(in crate::pipeline) fn heading_signal_chars(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .map(oximd_core::unstyled_char)
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
}

pub(in crate::pipeline) fn compact_heading_signal_text(text: &str) -> String {
    heading_signal_chars(text).collect()
}

fn heading_style_signature(
    block: &StructuredBlockRecord,
    heading_line_count: usize,
    page_body_size: f64,
) -> Option<HeadingStyleSignature> {
    if heading_line_count == 0 {
        return None;
    }
    let avg_line_size = average_leading_heading_size(block, heading_line_count, page_body_size);
    if !(avg_line_size.is_finite() && avg_line_size > 0.0) {
        return None;
    }
    let boldish = block_is_all_bold(block) || block.bold_share() >= 0.55;
    if !boldish && avg_line_size < page_body_size * 1.08 {
        return None;
    }
    Some(HeadingStyleSignature {
        half_point_size: (avg_line_size * 2.0).round() as i32,
        boldish,
    })
}

pub(in crate::pipeline) fn collect_repeated_heading_style_counts(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    all_page_semantics: &[Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) -> HashMap<HeadingStyleSignature, usize> {
    let mut counts = HashMap::new();

    for (page_index, (page, page_semantics)) in
        pages.iter().zip(all_page_semantics.iter()).enumerate()
    {
        let context = page_contexts.get(page_index).copied().unwrap_or_default();
        if context.probable_toc || context.probable_front_matter {
            continue;
        }
        let page_body_size = body_size_at(page_body_sizes, page_index);
        for (block, semantics) in page.iter().zip(page_semantics.iter()) {
            if semantics.kind != BlockKind::Heading {
                continue;
            }
            let Some(signature) =
                heading_style_signature(block, semantics.heading_line_count.max(1), page_body_size)
            else {
                continue;
            };
            *counts.entry(signature).or_insert(0) += 1;
        }
    }

    counts.retain(|_, count| *count >= 2);
    counts
}

pub(in crate::pipeline) fn promote_repeated_heading_style(
    block: &StructuredBlockRecord,
    semantics: &BlockSemantics,
    page_body_size: f64,
    profile_heading_sizes: &[f64],
    repeated_heading_styles: &HashMap<HeadingStyleSignature, usize>,
) -> Option<BlockSemantics> {
    if semantics.kind != BlockKind::Paragraph
        || block.table_grid.is_some()
        || block.no_title.is_some()
    {
        return None;
    }

    let heading_candidate = heading_line_group(block.raw_lines.as_slice())?;
    let signature = heading_style_signature(block, heading_candidate.lines.len(), page_body_size)?;
    if repeated_heading_styles
        .get(&signature)
        .copied()
        .unwrap_or(0)
        < 2
    {
        return None;
    }

    let avg_line_size =
        average_leading_heading_size(block, heading_candidate.lines.len(), page_body_size);
    let explicit_heading_level =
        explicit_heading_level_hint(heading_candidate.joined_text.as_str());
    if should_suppress_heading_candidate(
        heading_candidate.joined_text.as_str(),
        avg_line_size,
        page_body_size,
        explicit_heading_level,
        None,
    ) {
        return None;
    }
    Some(heading_of(
        heading_candidate,
        explicit_heading_level,
        avg_line_size,
        page_body_size,
        profile_heading_sizes,
    ))
}

const SIZE_ROUNDING: f64 = 0.01;
const MAX_HEADING_LEVEL: usize = 6;
const MIN_TEXT_LINES: usize = 3;
const BOLD_TITLE_MAX_LINES: usize = 2;

const BOLD_TITLE_MAX_WORDS: usize = 12;

const BOLD_LABEL_MAX_WORDS: usize = 6;

const BOLD_TITLE_MIN_LETTERS: usize = 3;

const BOLD_TITLE_MAX_SPAN_GAP_EM: f64 = 1.5;

pub(in crate::pipeline) fn promote_standalone_bold_titles(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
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
                && !crate::pipeline::list_items::is_an_item(block)
                && block.raw_lines.len() == 1
                && opens_with_section_number(block.text.trim());
            let all_bold = block_is_all_bold(block);
            if !all_bold && matches!(block_semantics.kind, BlockKind::Paragraph | BlockKind::List) {
                body_paragraphs += 1;
            }
            if (block_semantics.kind != BlockKind::Paragraph && !lone_numbered_item)
                || !all_bold
                || block.no_title.is_some()
            {
                continue;
            }
            let introduces_body = page
                .get(index + 1)
                .zip(semantics.get(index + 1))
                .is_some_and(|(next, next_semantics)| {
                    matches!(next_semantics.kind, BlockKind::Paragraph | BlockKind::List)
                        && !block_is_all_bold(next)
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
        let (level, source) = match explicit_heading_level_hint(&title) {
            Some(level) => (level, HeadingSource::Numbering),
            None => (deepest_level + 1, HeadingSource::Style),
        };
        all_page_semantics[page_index][index] =
            BlockSemantics::heading(level, title, line_count, source);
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
    let roman = token.ends_with(['.', ')']) && (lettered || is_section_numeral(number));
    (arabic || roman)
        && rest
            .trim_start_matches(['-', '\u{2013}', ':', ' '])
            .starts_with(char::is_uppercase)
}

const LAST_ROMAN_SECTION: u32 = 399;

fn is_section_numeral(number: &str) -> bool {
    number.bytes().all(|b| b.is_ascii_uppercase())
        && oximd_core::roman_numeral_value(number).is_some_and(|value| value <= LAST_ROMAN_SECTION)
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
    let title = match heading_line_group(&block.raw_lines) {
        Some(group) => group.joined_text,
        None => numbered_title_line(block)?,
    };
    let words = title
        .split_whitespace()
        .filter(|word| word.contains(char::is_alphanumeric))
        .count();
    let letters = title.chars().filter(|ch| ch.is_alphabetic()).count();
    let labels_a_list = introduces_a_list && words <= BOLD_LABEL_MAX_WORDS;
    let left_open = title.ends_with(['.', ',', ';']) || (title.ends_with(':') && !labels_a_list);
    (words <= BOLD_TITLE_MAX_WORDS
        && letters >= BOLD_TITLE_MIN_LETTERS
        && (opens_like_a_title(&title) || opens_with_code(block))
        && !left_open)
        .then_some(title)
}

fn opens_like_a_title(title: &str) -> bool {
    title
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase() || ch.is_ascii_digit())
}

fn opens_with_code(block: &StructuredBlockRecord) -> bool {
    let mut spans = block.lines.iter().flat_map(|line| &line.spans);
    spans
        .find(|span| !span.text.trim().is_empty())
        .is_some_and(|span| span.is_monospace)
}

fn numbered_title_line(block: &StructuredBlockRecord) -> Option<String> {
    let [line] = block.raw_lines.as_slice() else {
        return None;
    };
    let line = squeeze_spaces(line);
    let plain_title = !line.ends_with(['?', '!'])
        && !line.contains('|')
        && line.split_whitespace().count() <= 14
        && !STRUCT_ISBN_RE.is_match(&line)
        && !STRUCT_URLISH_RE.is_match(&line)
        && !STRUCT_PRICE_RE.is_match(&line);
    (opens_with_section_number(&line) && plain_title).then_some(line)
}

pub(in crate::pipeline) fn demote_chart_label_headings(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let short_document = pages.len() < MAX_PAGES_WITHOUT_REPEATS;
    for (page, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        let edges = page_edges(page).filter(|_| short_document);
        for (block, block_semantics) in page.iter().zip(semantics.iter_mut()) {
            if block_semantics.kind != BlockKind::Heading
                || block_semantics.heading_source == Some(HeadingSource::Outline)
            {
                continue;
            }
            let text = block_semantics
                .heading_text
                .as_deref()
                .unwrap_or(block.text.as_str());
            let numbered = numbered_heading_depth(text).is_some();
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
                *block_semantics = BlockSemantics::default();
            }
        }
    }
}

pub(in crate::pipeline) fn demote_callout_labels(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let largest_heading = pages
        .iter()
        .zip(all_page_semantics.iter())
        .flat_map(|(page, semantics)| page.iter().zip(semantics))
        .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
        .map(|(block, _)| block.largest_size())
        .fold(0.0, f64::max);
    let mut labels: Vec<Label> = Vec::new();
    for (page_index, (page, semantics)) in pages.iter().zip(all_page_semantics.iter()).enumerate() {
        let Some(column) = TextColumn::measure(page) else {
            continue;
        };
        for (index, (block, candidate)) in page.iter().zip(semantics).enumerate() {
            let text = candidate
                .heading_text
                .as_deref()
                .unwrap_or(block.text.as_str());
            let is_a_title = candidate.kind == BlockKind::Heading;
            if !(is_a_title || block.no_title.is_some())
                || candidate.heading_source == Some(HeadingSource::Outline)
                || numbered_heading_depth(text).is_some()
            {
                continue;
            }
            let beside_the_text = column
                .sets_beside(block)
                .then(|| squeeze_spaces(text).to_lowercase());
            let titles_a_box = || {
                is_a_title
                    && block.largest_size() < largest_heading
                    && column.titles_a_box(page, semantics, index)
            };
            if beside_the_text.is_some() || titles_a_box() {
                labels.push(Label {
                    page: page_index,
                    index,
                    is_a_title,
                    beside_the_text,
                });
            }
        }
    }
    let mut pages_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for label in labels.iter().filter(|label| label.is_a_title) {
        if let Some(text) = &label.beside_the_text {
            pages_of.entry(text).or_default().push(label.page);
        }
    }
    let running: std::collections::HashSet<&str> = pages_of
        .into_iter()
        .filter(|(_, pages)| runs_page_after_page(pages))
        .map(|(text, _)| text)
        .collect();
    for label in &labels {
        let text = label.beside_the_text.as_deref();
        let kind = if text.is_some_and(|text| running.contains(text)) {
            BlockKind::Furniture
        } else if label.is_a_title {
            BlockKind::Paragraph
        } else {
            continue;
        };
        all_page_semantics[label.page][label.index] = BlockSemantics::of_kind(kind);
    }
}

struct Label {
    page: usize,
    index: usize,
    is_a_title: bool,
    beside_the_text: Option<String>,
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
        block.largest_size() < self.body_size * SMALLER_THAN_BODY
            && block
                .bbox
                .is_some_and(|(x0, _, x1, _)| x1 <= self.left || x0 >= self.right)
    }

    fn titles_a_box(
        &self,
        page: &[StructuredBlockRecord],
        semantics: &[BlockSemantics],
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

pub(in crate::pipeline) fn title_a_document_without_headings(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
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
                || crate::pipeline::list_items::is_an_item(block)
                || block.no_title.is_some()
            {
                continue;
            }
            let largest = block.line_sizes.iter().copied().fold(0.0, f64::max);
            let smaller_than_body =
                body_size.is_some_and(|body_size| largest < body_size * SMALLER_THAN_BODY);
            let larger_than_body =
                body_size.is_some_and(|body_size| largest >= body_size * FALLBACK_LARGER_THAN_BODY);
            let title = squeeze_spaces(&block.text);
            if smaller_than_body
                || !spans_run_contiguously(block)
                || !fallback_title(&title, &words_after(index), larger_than_body)
            {
                continue;
            }
            semantics[index] =
                BlockSemantics::heading(1, title, block.raw_lines.len(), HeadingSource::Fallback);
            return;
        }
    }
}

const TITLE_MAX_LINES: usize = 5;
const TITLE_MAX_WORDS: usize = 40;
const TITLE_MIN_LETTERS: usize = 4;
const TITLE_LARGER_THAN_BODY: f64 = 1.15;
const TITLE_BOLD_SHARE: f64 = 0.8;
const TITLE_SIZE_MATCH: f64 = 0.3;
const TITLE_TOP_SHARE: f64 = 0.5;

/// A cover can use the very same typewriter face as the listings inside.
/// The largest display on a sparse cover can be confirmed by the same
/// title printed again on the following title page, even with other line breaks.
pub(in crate::pipeline) fn confirm_cover_title(
    pages: &[StructuredPageRecord],
    kinds: &mut [Vec<BlockSemantics>],
    body_sizes: &[f64],
) {
    let Some(front) = pages.iter().position(|page| !page.is_empty()) else {
        return;
    };
    let cover = &pages[front];
    if cover
        .iter()
        .flat_map(|b| b.text.split_whitespace())
        .take(TITLE_MAX_WORDS + 1)
        .count()
        > TITLE_MAX_WORDS
    {
        return;
    }
    let Some((at, block)) = cover
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.largest_size().total_cmp(&b.largest_size()))
    else {
        return;
    };
    let size = block.largest_size();
    let title = squeeze_spaces(&block.text);
    if !reads_like_a_title(&title)
        || title.chars().filter(|c| c.is_alphabetic()).count() < TITLE_MIN_LETTERS
        || size < body_sizes.get(front).copied().unwrap_or_default() * TITLE_LARGER_THAN_BODY
        || cover
            .iter()
            .enumerate()
            .any(|(i, b)| i != at && b.largest_size() >= size)
        || !matches!(
            kinds[front][at].kind,
            BlockKind::Paragraph | BlockKind::Heading | BlockKind::Code
        )
        || kinds[front].iter().any(|s| {
            matches!(
                s.heading_source,
                Some(HeadingSource::Tag | HeadingSource::Outline)
            )
        })
    {
        return;
    }
    let Some((inner, repeated)) =
        pages
            .iter()
            .enumerate()
            .skip(front + 1)
            .take(2)
            .find_map(|(p, page)| {
                let body = body_sizes.get(p).copied().unwrap_or_default();
                page.iter()
                    .take(2)
                    .position(|b| {
                        b.largest_size() > body
                            && b.text.split_whitespace().eq(title.split_whitespace())
                    })
                    .map(|index| (p, index))
            })
    else {
        return;
    };
    if kinds[inner][repeated].kind == BlockKind::Code {
        kinds[inner][repeated] = BlockSemantics::default();
    }
    for other in &mut kinds[front] {
        if other.kind == BlockKind::Heading {
            *other = BlockSemantics::default();
        }
    }
    kinds[front][at] =
        BlockSemantics::heading(1, title, block.raw_lines.len(), HeadingSource::Title);
}

pub(in crate::pipeline) fn title_the_first_page(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let Some(page_index) = pages
        .iter()
        .position(|page| page.iter().any(|block| !block.text.trim().is_empty()))
    else {
        return;
    };
    let (page, semantics) = (&pages[page_index], &mut all_page_semantics[page_index]);
    let Some((_, _, body_size)) = page_edges(page) else {
        return;
    };
    let furniture = |index: usize| {
        semantics[index].kind == BlockKind::Furniture
            || page[index].role == Some(BlockRole::Furniture)
    };
    let mut front = Vec::new();
    for (index, block) in page.iter().enumerate() {
        let text = squeeze_spaces(&block.text);
        if text.is_empty() || furniture(index) {
            continue;
        }
        if opens_the_text(&text, semantics[index].kind) {
            break;
        }
        front.push(index);
    }
    let (top, bottom) = (0..page.len())
        .filter(|&index| !furniture(index))
        .filter_map(|index| page[index].bbox)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(top, bottom), bbox| {
            (top.min(bbox.1), bottom.max(bbox.3))
        });
    let heads_the_page = |block: &StructuredBlockRecord| {
        block
            .bbox
            .is_some_and(|bbox| bbox.1 <= top + (bottom - top) * TITLE_TOP_SHARE)
    };
    let mut title: Option<(usize, f64)> = None;
    for (at, &index) in front.iter().enumerate() {
        let block = &page[index];
        let size = block.largest_size();
        let lines = block
            .raw_lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .count();
        let letters = block.text.chars().filter(|ch| ch.is_alphabetic()).count();
        let set_apart =
            block.bold_share() >= TITLE_BOLD_SHARE || size >= body_size * TITLE_LARGER_THAN_BODY;
        let fits = matches!(
            semantics[index].kind,
            BlockKind::Paragraph | BlockKind::Heading
        ) && (1..=TITLE_MAX_LINES).contains(&lines)
            && letters >= TITLE_MIN_LETTERS
            && size >= body_size * SMALLER_THAN_BODY
            && set_apart
            && heads_the_page(block);
        if fits && title.is_none_or(|(_, largest)| size > largest + TITLE_SIZE_MATCH) {
            title = Some((at, size));
        }
    }
    let Some((at, size)) = title else {
        return;
    };
    let index = front[at];
    let bold = page[index].bold_share() >= TITLE_BOLD_SHARE;
    let mut parts = vec![index];
    for &next in &front[at + 1..] {
        let block = &page[next];
        let lines: usize = parts
            .iter()
            .chain([&next])
            .map(|&part| page[part].raw_lines.len())
            .sum();
        let words: usize = parts
            .iter()
            .chain([&next])
            .map(|&part| page[part].text.split_whitespace().count())
            .sum();
        let alike = (block.largest_size() - size).abs() <= TITLE_SIZE_MATCH
            && (block.bold_share() >= TITLE_BOLD_SHARE) == bold;
        let before = &page[parts[parts.len() - 1]];
        if !alike
            || lines > TITLE_MAX_LINES
            || words > TITLE_MAX_WORDS
            || !reads_unfinished(&before.text)
        {
            break;
        }
        parts.push(next);
    }
    let last = parts[parts.len() - 1];
    let running: usize = page
        .iter()
        .zip(semantics.iter())
        .skip(last + 1)
        .filter(|(_, semantics)| semantics.kind == BlockKind::Paragraph)
        .map(|(block, _)| block.text.split_whitespace().count())
        .sum();
    if running < TITLE_MAX_WORDS {
        return;
    }
    let heading_text = parts
        .iter()
        .map(|&part| squeeze_spaces(&page[part].text))
        .collect::<Vec<_>>()
        .join(" ");
    semantics[index] = BlockSemantics::heading(
        1,
        heading_text,
        page[index].raw_lines.len(),
        HeadingSource::Title,
    );
    for &part in &parts[1..] {
        semantics[part] = BlockSemantics::of_kind(BlockKind::Furniture);
    }
    for &other in front.iter().filter(|&&other| other > last) {
        let block = &page[other];
        let (letters, upper) = caps_counts_lines(&block.raw_lines);
        if semantics[other].kind == BlockKind::Heading
            && block.largest_size() < body_size * SMALLER_THAN_BODY
            && capitals_look_like_a_heading(letters, upper)
            && block.text.split_whitespace().count() > 1
        {
            semantics[other] = BlockSemantics::default();
        }
    }
}

const TEXT_OPENERS: [&str; 5] = [
    "abstract",
    "summary",
    "introduction",
    "keywords",
    "contents",
];

fn opens_the_text(text: &str, kind: BlockKind) -> bool {
    let words = text.split_whitespace().count();
    let first = text.split_whitespace().next().unwrap_or_default();
    let label = first.trim_end_matches(['.', ':']);
    let run_in = label.len() < first.len() || words == 1;
    words > TITLE_MAX_WORDS
        || kind == BlockKind::Heading && opens_with_section_number(text)
        || run_in && TEXT_OPENERS.contains(&label.to_lowercase().as_str())
}

fn reads_unfinished(text: &str) -> bool {
    let text = text.trim_end();
    text.ends_with([',', ';', ':', '-', '\u{2013}', '\u{2014}'])
        || text
            .split_whitespace()
            .last()
            .is_some_and(|word| word.starts_with(char::is_lowercase))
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
        || !opens_like_a_title(title)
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
    if marked_number || explicit_heading_level_hint(title).is_some() {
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
    let boxes: Vec<Bbox> = page.iter().filter_map(|block| block.bbox).collect();
    let top = boxes
        .iter()
        .map(|bbox| bbox.1)
        .fold(f64::INFINITY, f64::min);
    let bottom = boxes
        .iter()
        .map(|bbox| bbox.3)
        .fold(f64::NEG_INFINITY, f64::max);
    let sizes: Vec<(f64, usize)> = page
        .iter()
        .flat_map(|block| block.lines.iter().flat_map(|line| &line.spans))
        .map(|span| (span.size, span.text.chars().count()))
        .filter(|&(size, chars)| size > 0.0 && chars > 0)
        .collect();
    if boxes.is_empty() || sizes.is_empty() || bottom <= top {
        return None;
    }
    let body_size = weighted_median(sizes)?;
    let band = (bottom - top) * EDGE_BAND_SHARE;
    Some((top + band, bottom - band, body_size))
}

fn reads_as_figures(text: &str) -> bool {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if numbered_heading_depth(text).is_some() && words.len() > 1 {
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

fn level_by_number(title: &BlockSemantics) -> Option<usize> {
    let text = title.heading_text.as_deref()?;
    explicit_heading_level_hint(text)
}

#[derive(Default)]
struct OpenTitles(Vec<(usize, usize)>);

impl OpenTitles {
    fn place(&mut self, rank: usize) -> usize {
        let mut room = self.0.last().map_or(1, |(_, level)| level + 1);
        while let Some((_, level)) = self.0.pop_if(|(its_rank, _)| *its_rank >= rank) {
            room = level;
        }
        self.0.push((rank, rank.min(room)));
        rank.min(room)
    }

    fn place_at(&mut self, level: usize) -> usize {
        while self.0.pop_if(|title| title.1 >= level).is_some() {}
        let rank = self.0.last().map_or(level, |(above, _)| level.max(*above));
        self.0.push((rank, level));
        level
    }
}

pub(in crate::pipeline) fn normalize_document_heading_levels(
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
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

    let mut open = OpenTitles::default();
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
            semantics.heading_level = Some(match level_by_number(semantics) {
                Some(level) => open.place_at(level.max(1)),
                None => open.place(
                    level_map
                        .get(&raw_level.max(1))
                        .copied()
                        .unwrap_or(raw_level),
                ),
            });
        }
    }
}

/// Numbers and bookmarks count from the first section. Where a title opens the text, without a
/// number and set larger or heavier than every section, the sections rank one level under it.
pub(in crate::pipeline) fn rank_sections_under_the_title(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
    page_contexts: &[PageDocumentContext],
) {
    let headings: Vec<(usize, usize)> = all_page_semantics
        .iter()
        .zip(page_contexts)
        .enumerate()
        .filter(|(_, (_, context))| !context.probable_toc && !context.probable_front_matter)
        .flat_map(|(page, (semantics, _))| {
            let headings = semantics.iter().enumerate();
            headings
                .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
                .map(move |(index, _)| (page, index))
        })
        .collect();
    let Some((&title, sections)) = headings.split_first() else {
        return;
    };
    let semantics_of = |(page, index): (usize, usize)| &all_page_semantics[page][index];
    let is_counted = |at| {
        let title = semantics_of(at);
        title.heading_source == Some(HeadingSource::Outline) || level_by_number(title).is_some()
    };
    let weight = |(page, index): (usize, usize)| {
        let block = &pages[page][index];
        (
            (block.largest_size() * 2.0).round() as i32,
            block_is_all_bold(block),
        )
    };
    let opens_the_text =
        pages[title.0]
            .iter()
            .zip(&all_page_semantics[title.0])
            .any(|(block, semantics)| {
                semantics.kind == BlockKind::Paragraph && block.raw_lines.len() >= MIN_TEXT_LINES
            });
    let carries_a_number = semantics_of(title)
        .heading_text
        .as_deref()
        .is_some_and(opens_with_section_number);
    let shares_its_level =
        |at| is_counted(at) || semantics_of(at).heading_level == semantics_of(title).heading_level;
    if !opens_the_text
        || carries_a_number
        || is_counted(title)
        || sections
            .iter()
            .any(|&at| shares_its_level(at) && weight(at) >= weight(title))
    {
        return;
    }
    let counted: Vec<bool> = sections.iter().map(|&at| is_counted(at)).collect();
    for (&(page, index), counted) in sections.iter().zip(counted) {
        let semantics = &mut all_page_semantics[page][index];
        semantics.heading_level = semantics
            .heading_level
            .map(|level| (level + usize::from(counted)).clamp(2, MAX_HEADING_LEVEL));
    }
}

type TitlePrint = (i32, bool);

fn print_of_title(block: &StructuredBlockRecord, title: &BlockSemantics) -> TitlePrint {
    let count = title.heading_line_count.max(1);
    let lines = &block.lines[..count.min(block.lines.len())];
    let spans = lines.iter().flat_map(|line| &line.spans);
    let size = spans
        .filter(|span| span.text.chars().any(char::is_alphabetic))
        .map(|span| span.size)
        .chain(block.line_sizes.iter().take(count).copied())
        .filter(|size| size.is_finite())
        .fold(0.0, f64::max);
    ((size * 2.0).round() as i32, have_bold_letters(lines))
}

struct Section {
    print: TitlePrint,
    level: usize,
    number: Option<usize>,
}

pub(in crate::pipeline) fn rank_titles_in_their_section(
    pages: &[StructuredPageRecord],
    all_page_semantics: &mut [Vec<BlockSemantics>],
) {
    let mut titles: Vec<(TitlePrint, &mut BlockSemantics)> = pages
        .iter()
        .zip(all_page_semantics)
        .flat_map(|(page, semantics)| page.iter().zip(semantics))
        .filter(|(_, semantics)| semantics.kind == BlockKind::Heading)
        .map(|(block, title)| (print_of_title(block, title), title))
        .collect();
    let has_a_bookmark =
        |title: &BlockSemantics| title.heading_source == Some(HeadingSource::Outline);
    let mut open: Vec<Section> = Vec::new();
    for titles in
        titles.chunk_by_mut(|(_, title), (_, next)| has_a_bookmark(title) == has_a_bookmark(next))
    {
        if has_a_bookmark(titles[0].1) {
            for (print, title) in titles {
                let level = title.heading_level.unwrap_or(1);
                open.retain(|section| section.level < level);
                open.push(Section {
                    print: *print,
                    level,
                    number: level_by_number(title),
                });
            }
            continue;
        }
        let mut rest = titles;
        while let Some(section) = open.last() {
            let end = rest.iter().position(|(print, _)| *print > section.print);
            let (inside, after) = rest.split_at_mut(end.unwrap_or(rest.len()));
            rank_titles_under(section, inside);
            if after.is_empty() {
                break;
            }
            rest = after;
            open.pop();
        }
    }
}

fn rank_titles_under(section: &Section, titles: &mut [(TitlePrint, &mut BlockSemantics)]) {
    let level = section.level;
    let is_smaller = |print: &TitlePrint| *print < section.print;
    let floors = levels_under(level, titles.iter().filter(|(print, _)| is_smaller(print)));
    let mut open = OpenTitles::default();
    open.place_at(level);
    for (print, title) in titles {
        let number = level_by_number(title);
        let by_number = number
            .zip(section.number)
            .map(|(number, of_section)| (level + number).saturating_sub(of_section).max(1));
        let rank = if is_smaller(print) {
            let floor = floors.get(&print.0).copied();
            by_number.or(title.heading_level).max(floor)
        } else if number.is_some() {
            by_number.or(title.heading_level)
        } else {
            Some(level)
        };
        title.heading_level = rank.map(|rank| open.place(rank).min(MAX_HEADING_LEVEL));
    }
}

fn levels_under<'a>(
    section: usize,
    titles: impl Iterator<Item = &'a (TitlePrint, &'a mut BlockSemantics)>,
) -> BTreeMap<i32, usize> {
    let mut sizes: BTreeMap<i32, (usize, bool)> = BTreeMap::new();
    for ((size, _), title) in titles {
        let (highest, are_numbered) = sizes.entry(*size).or_insert((usize::MAX, true));
        *highest = title
            .heading_level
            .map_or(*highest, |level| level.min(*highest));
        *are_numbered &= title.heading_source == Some(HeadingSource::Numbering);
    }
    let (mut floor, mut above) = (section, 0);
    let floors = sizes
        .into_iter()
        .rev()
        .map(|(size, (level, are_numbered))| {
            floor += usize::from(are_numbered || level > above);
            above = above.max(level);
            (size, floor)
        });
    floors.collect()
}

pub(in crate::pipeline) fn resolve_heading_level(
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
