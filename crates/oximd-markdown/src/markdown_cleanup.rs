use super::*;

pub(super) fn compact_markdown_for_ai(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut fences = CodeFences::default();

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        match fences.classify(line) {
            FenceLine::Opening | FenceLine::Closing => {
                out.push(trimmed.to_string());
                continue;
            }
            FenceLine::Code => {
                out.push(line.to_string());
                continue;
            }
            FenceLine::Text => {}
        }
        if trimmed.is_empty() {
            let previous = out
                .iter()
                .rev()
                .find(|candidate| !candidate.trim().is_empty())
                .map(|candidate| candidate.trim());
            let mut following = lines
                .iter()
                .skip(index + 1)
                .map(|candidate| candidate.trim())
                .filter(|candidate| !candidate.is_empty());
            let next = following.next();
            let starts_a_table = following.next().is_some_and(is_markdown_table_separator);
            if !starts_a_table && should_drop_compact_ai_blank(previous, next) {
                continue;
            }
            if !out
                .last()
                .is_some_and(|candidate| candidate.trim().is_empty())
            {
                out.push(String::new());
            }
            continue;
        }
        out.push(line.trim_end().to_string());
    }

    out.join("\n")
}

fn should_drop_compact_ai_blank(previous: Option<&str>, next: Option<&str>) -> bool {
    let (Some(previous), Some(next)) = (previous, next) else {
        return true;
    };
    (is_markdown_list_item(previous) && is_markdown_list_item(next))
        || (previous.ends_with(':') && is_markdown_list_item(next))
        || (is_markdown_table_line(previous) && is_markdown_table_line(next))
        || (is_markdown_heading_line(previous)
            && !next.starts_with("```")
            && !is_markdown_heading_line(next))
}

fn is_markdown_table_separator(line: &str) -> bool {
    is_markdown_table_line(line)
        && line.chars().all(|ch| matches!(ch, '|' | '-' | ':' | ' '))
        && line.contains('-')
}

pub(super) fn is_markdown_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    MARKDOWN_LIST_RE.is_match(trimmed)
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
}

pub(super) fn is_markdown_bullet_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ")
}

pub(super) fn line_looks_like_sparse_prose_spacing(line: &str) -> bool {
    if line.contains('{')
        || line.contains('}')
        || line.contains("=>")
        || line.contains("->")
        || line.contains(":=")
    {
        return false;
    }
    line.contains("    ")
        && line.split_whitespace().count() >= 5
        && line.chars().any(|ch| ch.is_ascii_lowercase())
}

pub(super) fn is_markdown_table_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|') && trimmed.ends_with('|')
}

pub(super) fn is_markdown_heading_line(line: &str) -> bool {
    parse_markdown_heading_line(line.trim()).is_some()
}

pub(super) fn normalize_plain_markdown_lines(text: &str) -> String {
    let mut out = Vec::new();
    let mut fences = CodeFences::default();

    for line in text.lines() {
        let trimmed = line.trim();
        let kind = fences.classify(line);
        if kind.is_delimiter() {
            out.push(line.to_string());
            continue;
        }

        if !kind.is_code() {
            if let Some(normalized) = normalize_fused_markdown_bullet_line(line) {
                out.push(normalized);
                continue;
            }
        }

        if kind.is_code()
            || trimmed.is_empty()
            || trimmed.starts_with('|')
            || trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || is_markdown_bullet_list_item(trimmed)
            || trimmed.contains('`')
            || (line_has_hard_code_signal_for_reflow(trimmed)
                && !line_looks_like_sparse_prose_spacing(trimmed))
        {
            out.push(line.to_string());
            continue;
        }

        let normalized = normalize_spaces(&tighten_punctuation_spacing(line));
        if MARKDOWN_LIST_RE.is_match(trimmed) {
            let indent = &line[..line.len() - line.trim_start().len()];
            out.push(format!("{indent}{normalized}"));
        } else {
            out.push(normalized);
        }
    }

    out.join("\n")
}

fn normalize_fused_markdown_bullet_line(line: &str) -> Option<String> {
    let leading_len = line.len() - line.trim_start().len();
    let (leading, trimmed) = line.split_at(leading_len);
    let rest = trimmed.strip_prefix('-')?;
    if rest.is_empty()
        || rest.starts_with(char::is_whitespace)
        || rest.starts_with('-')
        || rest.starts_with('>')
    {
        return None;
    }
    let first_word = rest
        .trim_start_matches(['\'', '"', '`'])
        .split(|ch: char| !ch.is_alphabetic())
        .next()
        .unwrap_or_default();
    let digits = rest.len()
        - rest
            .trim_start_matches(|ch: char| ch.is_ascii_digit() || ch == '.')
            .len();
    let numbered_entry = digits > 0
        && rest[digits..]
            .strip_prefix(' ')
            .is_some_and(|title| title.starts_with(char::is_uppercase));
    if first_word.chars().count() < 2 && !numbered_entry {
        return None;
    }
    if line_has_hard_code_signal_for_reflow(trimmed)
        && !line_looks_like_sparse_prose_spacing(trimmed)
    {
        return None;
    }

    let body = normalize_spaces(&tighten_punctuation_spacing(rest));
    (!body.is_empty()).then(|| format!("{leading}- {body}"))
}

pub(super) fn clean_up_book_markdown_artifacts(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut after_page_marker = false;
    let mut index = 0usize;

    let mut fences = CodeFences::default();

    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        if fences.classify(line).is_code() {
            after_page_marker = false;
            out.push(line.to_string());
            index += 1;
            continue;
        }
        if FOOTER_PAGE_LABEL_RE.is_match(trimmed) {
            after_page_marker = true;
            index += 1;
            continue;
        }
        if is_isolated_front_matter_page_marker_line(trimmed) {
            after_page_marker = true;
            index += 1;
            continue;
        }

        if FRONT_MATTER_HEADER_PAGE_LINE_RE.is_match(trimmed) {
            after_page_marker = true;
            index += 1;
            continue;
        }

        if after_page_marker && trimmed.is_empty() {
            index += 1;
            continue;
        }

        if trimmed.is_empty() {
            if !out.last().is_some_and(|line: &String| line.is_empty()) {
                out.push(String::new());
            }
            index += 1;
            continue;
        }

        if after_page_marker && is_front_matter_running_header_line(trimmed) {
            index += 1;
            continue;
        }

        if let Some(next_index) = running_header_copy_end(lines.as_slice(), index) {
            index = next_index;
            continue;
        }

        if after_page_marker && is_short_running_heading_fragment(trimmed) {
            index += 1;
            continue;
        }

        if should_drop_duplicate_heading_fragment(lines.as_slice(), index) {
            index += 1;
            continue;
        }

        after_page_marker = false;

        if let Some((heading, body)) = split_decorative_heading_line(trimmed) {
            out.push(format!("# {heading}"));
            out.push(String::new());
            out.push(body);
            index += 1;
            continue;
        }

        let cleaned = strip_inline_front_matter_page_header(line);
        if cleaned.trim().is_empty() {
            after_page_marker = true;
            index += 1;
            continue;
        }

        out.push(cleaned);
        index += 1;
    }

    out.join("\n")
}

pub(super) fn is_isolated_front_matter_page_marker_line(line: &str) -> bool {
    let body = strip_markdown_probe_chars(line).trim().to_string();
    if body.is_empty() || body.contains(char::is_whitespace) {
        return false;
    }
    body.chars().count() >= 2 && is_page_roman_numeral(body.as_str())
}

fn is_page_roman_numeral(token: &str) -> bool {
    let single_case = token.chars().all(|ch| ch.is_ascii_lowercase())
        || token.chars().all(|ch| ch.is_ascii_uppercase());
    single_case && crate::is_canonical_roman(&token.to_ascii_lowercase())
}

fn is_page_numeral(token: &str) -> bool {
    let token = token.trim_matches('*');
    (1..=4).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_digit())
        || is_page_roman_numeral(token)
}

pub(super) fn is_front_matter_running_header_line(line: &str) -> bool {
    let body = strip_markdown_probe_chars(line).trim().to_ascii_lowercase();
    matches!(
        body.as_str(),
        "preface" | "foreword" | "contents" | "acknowledgment" | "acknowledgments" | "index"
    )
}

fn strip_inline_front_matter_page_header(line: &str) -> String {
    let mut text = line;
    if let Some(found) = FRONT_MATTER_PAGE_HEADER_PREFIX_RE.find(text) {
        let numeral = found.as_str().split_whitespace().next().unwrap_or_default();
        let rest = &text[found.end()..];
        let rest_opens_a_sentence = rest
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_none_or(char::is_uppercase);
        if is_page_numeral(numeral) && rest_opens_a_sentence {
            text = rest;
        }
    }
    if let Some(found) = FRONT_MATTER_PAGE_HEADER_SUFFIX_RE.find(text) {
        let numeral = found.as_str().split_whitespace().next().unwrap_or_default();
        if is_page_numeral(numeral) {
            text = &text[..found.start()];
        }
    }
    if text == line {
        line.to_string()
    } else {
        text.trim().to_string()
    }
}

pub(super) fn is_short_running_heading_fragment(line: &str) -> bool {
    let Some((_, body)) = parse_markdown_heading_line(line) else {
        return false;
    };
    let normalized_owned = strip_markdown_probe_chars(body);
    let normalized = normalized_owned.trim();
    if normalized.is_empty() || normalized.chars().count() > 28 {
        return false;
    }

    let alpha_count = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .count();
    let uppercase_count = normalized
        .chars()
        .filter(|ch| ch.is_ascii_uppercase())
        .count();
    alpha_count > 0
        && uppercase_count * 10 >= alpha_count * 8
        && normalized.chars().all(|ch| {
            ch.is_ascii_uppercase() || ch.is_ascii_digit() || matches!(ch, ' ' | '.' | ':' | '-')
        })
}

fn running_header_copy_end(lines: &[&str], start: usize) -> Option<usize> {
    let mut cursor = start;
    let mut fragments = Vec::new();
    while let Some(line) = lines.get(cursor) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            if !is_short_running_heading_fragment(trimmed) {
                break;
            }
            if let Some((_, body)) = parse_markdown_heading_line(trimmed) {
                fragments.push(strip_markdown_probe_chars(body));
            }
        }
        cursor += 1;
    }
    let run = title_key(&fragments.join(" "));
    if run.len() < 4 {
        return None;
    }
    let copies_a_recent_heading = lines[start.saturating_sub(400)..start]
        .iter()
        .rev()
        .filter_map(|line| parse_markdown_heading_line(line.trim()))
        .take(20)
        .any(|(_, body)| {
            body.chars().any(char::is_lowercase)
                && title_key(&strip_markdown_probe_chars(body)) == run
        });
    copies_a_recent_heading.then_some(cursor)
}

pub(crate) fn title_key(text: &str) -> String {
    let words: Vec<String> = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let is_number = |word: &String| word.chars().all(|ch| ch.is_ascii_digit());
    let start = words
        .iter()
        .position(|word| !is_number(word))
        .unwrap_or(words.len());
    let end = words
        .iter()
        .rposition(|word| !is_number(word))
        .map_or(start, |last| last + 1);
    words[start..end.max(start)].join(" ")
}

fn should_drop_duplicate_heading_fragment(lines: &[&str], index: usize) -> bool {
    if !is_short_running_heading_fragment(lines[index]) {
        return false;
    }
    let Some((level, body)) = parse_markdown_heading_line(lines[index]) else {
        return false;
    };
    let normalized_owned = strip_markdown_probe_chars(body);
    let normalized = normalized_owned.trim();
    if normalized.is_empty() || normalized.chars().count() > 28 {
        return false;
    }

    let compact = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.len() < 4 {
        return false;
    }

    let mut lookahead = 0usize;
    for candidate in lines.iter().skip(index + 1) {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            continue;
        }
        lookahead += 1;
        if lookahead > 4 {
            break;
        }
        let Some((next_level, next_body)) = parse_markdown_heading_line(trimmed) else {
            continue;
        };
        if next_level != level {
            continue;
        }
        let next_compact = strip_markdown_probe_chars(next_body)
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if next_compact.len() > compact.len() && next_compact.contains(compact.as_str()) {
            return true;
        }
    }

    false
}

fn split_decorative_heading_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    let matched = DECORATIVE_RULE_RE.find(trimmed)?;
    let heading = trimmed[..matched.start()].trim();
    let body = trimmed[matched.end()..]
        .trim_matches(|ch: char| matches!(ch, ' ' | '\t' | '─' | '-'))
        .trim();
    if heading.is_empty()
        || body.is_empty()
        || !body.chars().any(|ch| matches!(ch, '.' | '!' | '?'))
        || body.split_whitespace().count() < 8
    {
        return None;
    }

    let heading = normalize_spaces(heading);
    let body = normalize_spaces(body);
    (!heading.is_empty() && !body.is_empty()).then_some((heading, body))
}

pub fn join_paragraph_continuation(
    previous: &str,
    current: &str,
    vocabulary: &Vocabulary,
) -> Option<String> {
    let previous = previous.trim();
    let current = current.trim();
    if previous.is_empty()
        || current.is_empty()
        || is_markdown_horizontal_rule(previous)
        || is_markdown_horizontal_rule(current)
        || !is_plain_markdown_reflow_candidate(previous)
        || !is_plain_markdown_reflow_candidate(current)
        || is_row_of_figures(previous)
        || (ends_with_page_reference(previous) && ends_with_page_reference(current))
    {
        return None;
    }

    if let Some(merged) = merge_split_word_across_markdown_break(previous, current, vocabulary) {
        return Some(merged);
    }
    if let Some(cut) = vocabulary
        .cut_word(previous, current)
        .filter(|cut| !cut.doubtful)
    {
        let start = if cut.keeps_hyphen {
            previous
        } else {
            previous.trim_end_matches(HYPHENS)
        };
        return Some(normalize_spaces(&format!("{start}{current}")));
    }

    let first = current.chars().next();
    let caseless =
        first.is_some_and(|ch| ch.is_alphabetic() && !ch.is_lowercase() && !ch.is_uppercase());
    let current_starts_continuation = first
        .is_some_and(|ch| ch.is_lowercase() || matches!(ch, '$' | '#' | '\'' | '"' | ')' | ','))
        || (caseless && previous.chars().count() >= CASELESS_CONTINUATION_MIN_CHARS);
    let previous_open = trim_closing_marks(previous)
        .chars()
        .last()
        .is_some_and(|ch| !is_full_stop(ch) && !matches!(ch, ':' | '\u{ff1b}' | '\u{ff1a}'));
    let continues_citation = current.split_at_checked(4).is_some_and(|(year, rest)| {
        year.bytes().all(|ch| ch.is_ascii_digit())
            && rest.starts_with([')', ';', ','])
            && previous.rsplit_once('(').is_some_and(|(_, author)| {
                !author.contains(')') && author.contains(char::is_alphabetic)
            })
            && rest
                .split_once(')')
                .is_some_and(|(tail, _)| !tail.contains('('))
    });
    (previous_open && current_starts_continuation || previous.ends_with(',') || continues_citation)
        .then(|| {
            let separator = if needs_space_between(previous, current) {
                " "
            } else {
                ""
            };
            normalize_spaces(&format!("{previous}{separator}{current}"))
        })
}

const CASELESS_CONTINUATION_MIN_CHARS: usize = 20;

pub(crate) use oximd_core::{ends_with_page_reference, is_page_reference_list};

fn is_row_of_figures(line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let figures = tokens
        .iter()
        .filter(|token| {
            token.chars().any(|ch| ch.is_ascii_digit())
                && token.chars().all(|ch| {
                    ch.is_ascii_digit() || matches!(ch, '.' | ',' | '-' | '\u{2013}' | '%' | '+')
                })
        })
        .count();
    figures * 2 > tokens.len()
}

pub(super) fn plain_markdown_code_fragment_boundary(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 180 {
        return false;
    }
    markdown_import_literal_run(trimmed)
        || short_spaced_dotted_call_fragment(trimmed)
        || short_raw_literal_or_assignment_fragment(trimmed)
}

fn markdown_import_literal_run(line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    !tokens.is_empty()
        && tokens.len() <= 12
        && tokens
            .iter()
            .all(|token| markdown_import_literal_token(token.trim_matches(',')))
}

fn markdown_import_literal_token(token: &str) -> bool {
    let Some(inner) = token.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return false;
    };
    !inner.is_empty()
        && inner
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.'))
}

fn short_spaced_dotted_call_fragment(line: &str) -> bool {
    if line.split_whitespace().count() > 8 || !line.contains('.') || !line.contains('(') {
        return false;
    }
    let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
    DOTTED_CALL_RE.is_match(compact.as_str())
}

fn short_raw_literal_or_assignment_fragment(line: &str) -> bool {
    line.split_whitespace().count() <= 8
        && (line.contains(":=")
            || line.contains('`')
            || line.starts_with(')')
            || line.starts_with('}'))
}

fn merge_split_word_across_markdown_break(
    previous: &str,
    current: &str,
    vocabulary: &Vocabulary,
) -> Option<String> {
    let previous_token = trailing_alpha_token(previous)?;
    if previous_token.len() > 3 || fused_alpha_boundary_stopword(previous_token) {
        return None;
    }
    let current_token = leading_alpha_token(current)?;
    if current_token.len() < 2 {
        return None;
    }
    let previous_last = previous.chars().last()?;
    let current_first = current.chars().next()?;
    if !previous_last.is_ascii_lowercase() || !current_first.is_ascii_lowercase() {
        return None;
    }

    let combined = format!("{previous_token}{current_token}").to_ascii_lowercase();
    if combined.len() < 4
        || fused_alpha_boundary_stopword(combined.as_str())
        || !vocabulary.is_word(&combined)
    {
        return None;
    }

    let split_at = previous.len() - previous_token.len();
    if previous[..split_at]
        .chars()
        .last()
        .is_some_and(|ch| matches!(ch, '\'' | '’' | '`'))
    {
        return None;
    }
    let mut merged = String::with_capacity(previous.len() + current.len());
    merged.push_str(&previous[..split_at]);
    merged.push_str(previous_token);
    merged.push_str(current);
    Some(normalize_spaces(&tighten_punctuation_spacing(
        merged.as_str(),
    )))
}

fn trailing_alpha_token(text: &str) -> Option<&str> {
    let trimmed = text.trim_end();
    let start = trimmed
        .char_indices()
        .rev()
        .find_map(|(index, ch)| (!ch.is_ascii_alphabetic()).then_some(index + ch.len_utf8()))
        .unwrap_or(0);
    let token = &trimmed[start..];
    (!token.is_empty() && token.chars().all(|ch| ch.is_ascii_alphabetic())).then_some(token)
}

fn leading_alpha_token(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    let end = trimmed
        .char_indices()
        .find_map(|(index, ch)| (!ch.is_ascii_alphabetic()).then_some(index))
        .unwrap_or(trimmed.len());
    let token = &trimmed[..end];
    (!token.is_empty() && token.chars().all(|ch| ch.is_ascii_alphabetic())).then_some(token)
}

fn without_inline_spans(line: &str) -> std::borrow::Cow<'_, str> {
    if line.contains(['$', '`']) {
        std::borrow::Cow::Owned(
            INLINE_CODE_RE
                .replace_all(&INLINE_MATH_RE.replace_all(line, "x"), "x")
                .into_owned(),
        )
    } else {
        std::borrow::Cow::Borrowed(line)
    }
}

static INLINE_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`]+`").expect("valid inline code regex"));

static INLINE_MATH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$[^\s$][^$]*?\$").expect("valid inline math regex"));

pub(crate) fn starts_display_formula(line: &str) -> bool {
    line.trim_start().starts_with("$$")
}

pub(super) fn is_plain_markdown_reflow_candidate(line: &str) -> bool {
    if starts_display_formula(line) {
        return false;
    }
    let prose = without_inline_spans(line.trim());
    let trimmed = prose.as_ref();
    if trimmed.is_empty()
        || is_markdown_horizontal_rule(trimmed)
        || trimmed.starts_with('#')
        || trimmed.starts_with('|')
        || trimmed.starts_with('>')
        || trimmed.starts_with("```")
        || trimmed.starts_with("![")
        || trimmed.starts_with("[Image")
        || trimmed.starts_with("*Page ")
        || MARKDOWN_LIST_RE.is_match(trimmed)
        || starts_with_list_marker(trimmed)
        || ((line_has_hard_code_signal_for_reflow(trimmed)
            || plain_markdown_code_fragment_boundary(trimmed))
            && !ends_with_a_full_stop(trimmed)
            && !reads_as_prose(trimmed))
    {
        return false;
    }

    if trimmed.starts_with("**") && trimmed.contains("**") {
        let Some((_, rest)) = split_leading_bold_heading(trimmed) else {
            return false;
        };
        if rest.trim().is_empty() {
            return false;
        }
    }

    true
}

fn is_markdown_horizontal_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact.len() >= 3
        && compact
            .chars()
            .all(|ch| matches!(ch, '-' | '_' | '*' | '─' | '–' | '—'))
}

pub(super) fn line_has_hard_code_signal_for_reflow(line: &str) -> bool {
    starts_like_code(line) || has_code_punctuation(line)
}

fn starts_like_code(line: &str) -> bool {
    (CODE_PROMPT_RE.is_match(line) && !prompt_marker_looks_like_plain_prose(line))
        || starts_with_code_keyword(line)
        || CODE_LINE_STARTS.iter().any(|start| line.starts_with(start))
        || (opens_with_a_word_of_code(line) && prose_words(line) < PROSE_MIN_WORDS_IN_DOUBT)
}

fn opens_with_a_word_of_code(line: &str) -> bool {
    WORDS_CODE_STARTS_WITH_TOO
        .iter()
        .any(|start| line.starts_with(start))
}

fn prose_words(line: &str) -> usize {
    line.split_whitespace()
        .filter(|token| PROSE_WORD_RE.is_match(token))
        .count()
}

fn has_code_punctuation(line: &str) -> bool {
    line.contains(['{', '}'])
        || line.ends_with(';')
        || ["::", ":=", "=>"].iter().any(|mark| line.contains(mark))
        || DOTTED_CALL_RE.is_match(line)
}

/// A sentence may end in a call or a name of code, but no statement of code ends in a full stop.
fn ends_with_a_full_stop(line: &str) -> bool {
    line.ends_with('.') && !line.ends_with("..")
}

pub(super) fn reads_as_prose(line: &str) -> bool {
    let line = line.trim();
    let clause = line.strip_suffix(';').unwrap_or(line);
    if starts_like_code(clause)
        || CODE_STATEMENT_START_RE.is_match(line)
        || line.ends_with(['{', '}'])
    {
        return false;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let code = tokens
        .iter()
        .filter(|token| CODE_TOKEN_RE.is_match(token))
        .count();
    let enough = if line.ends_with(';') {
        PROSE_MIN_WORDS_IN_DOUBT
    } else {
        PROSE_MIN_WORDS
    };
    prose_words(line) >= enough && code as f64 <= tokens.len() as f64 * PROSE_MAX_CODE_SHARE
}

const CODE_LINE_STARTS: [&str; 5] = ["func ", "fn ", "impl ", "pub ", "def "];
const WORDS_CODE_STARTS_WITH_TOO: [&str; 5] = ["package ", "import ", "let ", "use ", "class "];
const PROSE_MIN_WORDS: usize = 4;
const PROSE_MIN_WORDS_IN_DOUBT: usize = 6;
const PROSE_MAX_CODE_SHARE: f64 = 0.25;

static CODE_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"::|=>|:=|->|[{}=<>]|;\S|\w\(|[A-Za-z_]\.[A-Za-z_]{2,}|[A-Za-z_]{2,}\.[A-Za-z_]|[a-z]_[a-z]|[a-z][A-Z]")
        .expect("valid code token regex")
});
static CODE_STATEMENT_START_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?://|/\*|#|[A-Za-z_][\w.:]*\(|[A-Za-z_][\w.\[\]]*\s*[-+*/%]?=\s)")
        .expect("valid code statement regex")
});
static PROSE_WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\W*\p{L}\p{Ll}+\W*$").expect("valid prose word regex"));

fn prompt_marker_looks_like_plain_prose(line: &str) -> bool {
    let trimmed = line.trim_start();
    let Some(rest) = trimmed.strip_prefix('$') else {
        return false;
    };

    let rest = rest.trim_start();
    let word_count = rest.split_whitespace().count();
    let first = rest.split_whitespace().next().unwrap_or_default();
    rest.contains(',')
        && word_count >= 4
        && first.chars().filter(|ch| ch.is_ascii_alphabetic()).count() <= 2
}

pub(super) fn sanitize_c1_control_text(text: &str) -> String {
    if !text.chars().any(|ch| matches!(ch as u32, 0x80..=0x9F)) {
        return text.to_string();
    }

    let mut sanitized = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(replacement) = oximd_core::control_char_text(ch) {
            sanitized.push_str(replacement);
        } else {
            sanitized.push(ch);
        }
    }
    sanitized
}

pub(super) fn unwrap_plain_hard_break_runs(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut buf: Vec<String> = Vec::new();
    let mut fences = CodeFences::default();

    let flush = |out: &mut Vec<String>, buf: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        if buf.len() == 1 {
            out.push(buf.pop().unwrap_or_default());
        } else {
            out.push(normalize_spaces(&buf.join(" ")));
            buf.clear();
        }
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if fences.classify(line).is_code()
            || trimmed.is_empty()
            || !is_plain_markdown_reflow_candidate(trimmed)
        {
            flush(&mut out, &mut buf);
            out.push(line.to_string());
            continue;
        }
        buf.push(trimmed.to_string());
    }

    flush(&mut out, &mut buf);
    out.join("\n")
}
