use std::sync::LazyLock;

use oximd_core::{
    BlockKind, Division, HeadingSource, StructuredBlockRecord, StructuredLineRecord,
    goes_on_as_a_sentence, opening_division, opens_a_caption,
};
use oximd_markdown::{NUMBERED_PREFIX_RE, may_be_a_numbered_title, may_be_a_title};
use regex::Regex;

use super::heading_levels::resolve_heading_level;
use super::{
    BlockSemantics, HEADING_SIZE_RATIO, is_list_block, looks_like_sentence, median_line_size,
};
use crate::pipeline::prepare::text_normalization::squeeze_spaces;

static MULTI_NUMBERED_HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(\d+(?:\.\d+){1,5})\.?|(\d+)[\.\:\)])\s+\S").unwrap());

static STRUCT_DATE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\s+\d{1,2},?\s+\d{4}|\d{4}-\d{2}-\d{2})$",
    )
    .unwrap()
});

pub(crate) fn caps_counts_lines(raw_lines: &[String]) -> (usize, usize) {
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

pub(crate) fn capitals_look_like_a_heading(letters: usize, upper: usize) -> bool {
    letters > 0 && (letters == upper || (upper as f64 / letters as f64) >= 0.7)
}

pub(crate) fn looks_numbered_heading_normalized(text: &str) -> bool {
    NUMBERED_PREFIX_RE.find(text).is_some_and(|number| {
        let title = text[number.end()..].trim();
        may_be_a_numbered_title(text) && !title.is_empty() && !looks_like_sentence(title)
    })
}

pub(crate) fn looks_like_heading_line_normalized(text: &str) -> bool {
    looks_numbered_heading_normalized(text)
        || may_be_a_title(text) && !STRUCT_DATE_LINE_RE.is_match(text)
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
        heading_key(lower.as_str()).as_str(),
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

pub(super) fn should_suppress_heading_candidate(
    text: &str,
    avg_line_size: f64,
    page_body_size: f64,
    explicit_heading_level: Option<usize>,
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

pub(crate) fn looks_like_prose_heading(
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

const NUMBERED_TITLE_MAX_CHARS: usize = 100;
const DIVISION_TITLE_MAX_CHARS: usize = 72;

pub(super) fn explicit_heading_level_hint(text: &str) -> Option<usize> {
    let title = squeeze_spaces(text);
    let chars = title.chars().count();
    if chars > NUMBERED_TITLE_MAX_CHARS || !reads_like_a_title(&title) {
        return None;
    }
    let Some(division) = opening_division(&title) else {
        return numbered_heading_depth(&title);
    };
    let from_the_number = title.split_once(' ').map_or("", |(_, rest)| rest);
    let is_a_title = chars <= DIVISION_TITLE_MAX_CHARS && !goes_on_as_a_sentence(from_the_number);
    is_a_title.then_some(if division == Division::Section { 2 } else { 1 })
}

pub(crate) fn reads_like_a_title(text: &str) -> bool {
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

const MAX_HEADING_LINES: usize = 3;

pub(super) struct HeadingCandidate {
    pub(super) lines: Vec<String>,
    pub(super) joined_text: String,
}

fn first_lines(raw_lines: &[String]) -> Vec<String> {
    raw_lines
        .iter()
        .map(|line| squeeze_spaces(line))
        .filter(|line| !line.is_empty())
        .take(MAX_HEADING_LINES + 1)
        .collect()
}

fn short_heading(lines: Vec<String>) -> Option<HeadingCandidate> {
    let joined_text = lines.join(" ");
    let fits = joined_text.chars().count() <= 160 && joined_text.split_whitespace().count() <= 18;
    (!lines.is_empty() && fits).then_some(HeadingCandidate { lines, joined_text })
}

pub(super) fn heading_line_group(raw_lines: &[String]) -> Option<HeadingCandidate> {
    let lines = first_lines(raw_lines);
    let is_title = lines.len() <= MAX_HEADING_LINES
        && lines
            .iter()
            .all(|line| looks_like_heading_line_normalized(line));
    if is_title { short_heading(lines) } else { None }
}

fn leading_heading_line_group(raw_lines: &[String]) -> Option<HeadingCandidate> {
    let mut lines = first_lines(raw_lines);
    let titles = lines
        .iter()
        .take(MAX_HEADING_LINES)
        .take_while(|line| looks_like_heading_line_normalized(line))
        .count();
    if lines.get(titles)?.starts_with(|ch: char| ch.is_lowercase()) {
        return None;
    }
    lines.truncate(titles);
    short_heading(lines)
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

pub(crate) fn may_be_led_by_a_title(block: &StructuredBlockRecord) -> bool {
    !is_list_block(&block.raw_lines) && title_over_its_text(block).is_some()
}

pub(super) fn average_leading_heading_size(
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
        median_line_size(block.line_sizes.as_slice(), fallback)
    } else {
        median_line_size(sizes.as_slice(), fallback)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PageHeadingScale<'a> {
    pub(crate) page_body_size: f64,
    pub(crate) profile_body_size: f64,
    pub(crate) profile_heading_sizes: &'a [f64],
    pub(crate) page_index: usize,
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
        ..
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
    let heading_by_size = avg_line_size >= page_body_size * HEADING_SIZE_RATIO
        || avg_line_size >= profile_body_size * HEADING_SIZE_RATIO;
    let (caps_letters, caps_upper) = caps_counts_lines(heading_candidate.lines.as_slice());
    let heading_by_caps = capitals_look_like_a_heading(caps_letters, caps_upper);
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

pub(crate) fn heading_signal_chars(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .map(oximd_core::unstyled_char)
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
}

pub(crate) fn heading_key(text: &str) -> String {
    heading_signal_chars(text).collect()
}
