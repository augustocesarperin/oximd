use oximd_core::BlockKind;
use std::borrow::Cow;

use super::vocabulary::{JOINING_WORDS, hyphen_hangs_before};
use super::{
    ALPHA_PREFIX_RE, HYPHENATION_RE, INLINE_HYPHENATION_RE, LONE_DASH_RE, MARKDOWN_LIST_RE,
    NUMBERED_PREFIX_RE, SENTENCE_END_RE, SPACED_BRACKETS_RE, STRAY_QUOTE_RE, STRUCT_ISBN_RE,
    STRUCT_PRICE_RE, STRUCT_URLISH_RE, URL_RE, line_has_hard_code_signal_for_reflow,
};
use oximd_core::{
    MathKind, StructuredLineRecord, StructuredSpanRecord, is_item_sign, is_list_marker_glyph,
    needs_space_between, starts_with_list_marker,
};

use crate::code_fences::escape_block_start;
use crate::markdown_cleanup::{
    ends_with_page_reference, is_page_reference_list, starts_display_formula,
};

use crate::markdown_cleanup::plain_markdown_code_fragment_boundary;

pub(crate) fn escape_markdown_text(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let next = chars.peek().copied();
        let escape = match ch {
            '[' => next == Some('^'),
            ']' => matches!(next, Some('(' | '[')),
            _ => "\\`*{}<>|".contains(ch),
        };
        if escape {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn guard_link_brackets(text: String) -> String {
    if !text.contains("](") && !text.contains("][") {
        return text;
    }
    let mut out = String::with_capacity(text.len() + 4);
    let mut quoted: Option<char> = None;
    let mut previous: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let escaped = previous == Some('\\');
        if !escaped && matches!(ch, '`' | '$') {
            quoted = match quoted {
                Some(open) if open == ch => None,
                None => Some(ch),
                other => other,
            };
        }
        if quoted.is_none() && !escaped && ch == ']' && matches!(chars.peek(), Some('(' | '[')) {
            out.push('\\');
        }
        out.push(ch);
        previous = if escaped { None } else { Some(ch) };
    }
    out
}

pub(crate) fn normalize_punctuation_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201c}' | '\u{201d}' => out.push('"'),
            '\u{2026}' => out.push_str("..."),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn linkify_urls_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = unescaped_backtick(rest) {
        let Some(length) = rest[open + 1..].find('`') else {
            break;
        };
        let close = open + 1 + length;
        out.push_str(&linkify_prose_urls(&rest[..open]));
        out.push_str(&rest[open..=close]);
        rest = &rest[close + 1..];
    }
    out.push_str(&linkify_prose_urls(rest));
    out
}

fn unescaped_backtick(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if ch == '`' && !escaped {
            return Some(index);
        }
        escaped = ch == '\\' && !escaped;
    }
    None
}

fn linkify_prose_urls(text: &str) -> String {
    URL_RE
        .replace_all(text, |caps: &regex::Captures| {
            let matched = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let (url, after) = matched.split_at(url_length(matched));
            let url = unescape_markdown_text(url);
            if url.to_lowercase().starts_with("www.") {
                format!("<https://{url}>{after}")
            } else {
                format!("<{url}>{after}")
            }
        })
        .to_string()
}

fn url_length(candidate: &str) -> usize {
    let mut end = candidate.len();
    while let Some(last) = candidate[..end].chars().last() {
        let kept = &candidate[..end];
        let unbalanced_paren = last == ')' && kept.matches('(').count() < kept.matches(')').count();
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '*') || unbalanced_paren
        {
            end -= last.len_utf8();
        } else {
            break;
        }
    }
    end
}

pub(crate) fn unescape_markdown_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let escaped = (ch == '\\')
            .then(|| chars.next_if(|next| "\\`*{[]}<>|".contains(*next)))
            .flatten();
        out.push(escaped.unwrap_or(ch));
    }
    out
}

const BOLD_MARK: &str = "**";
const ITALIC_MARK: &str = "*";

fn wrap_inline_code(code: &str) -> String {
    let runs: Vec<usize> = code.split(|ch| ch != '`').map(str::len).collect();
    let fence = "`".repeat((1..).find(|run| !runs.contains(run)).unwrap_or(1));
    let pad = if code.starts_with('`') || code.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{code}{pad}{fence}")
}

pub(crate) fn safe_join_texts(parts: &[String]) -> String {
    if parts.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        if out.is_empty() || out.ends_with(' ') || part.starts_with(' ') {
            out.push_str(part);
        } else {
            out.push(' ');
            out.push_str(part);
        }
    }
    out
}

pub(crate) fn fix_hyphenation_text(text: &str) -> String {
    let repaired = HYPHENATION_RE
        .replace_all(text, |caps: &regex::Captures| {
            let (left, hyphen, right) = (&caps[1], &caps[2], &caps[3]);
            join_hyphenated_parts(left, hyphen, right).unwrap_or_else(|| {
                let next = caps.get(3).map_or("", |rest| &text[rest.start()..]);
                let gap = if hyphen_hangs_before(next) { " " } else { "" };
                format!("{left}-{gap}{right}")
            })
        })
        .to_string();
    INLINE_HYPHENATION_RE
        .replace_all(repaired.as_str(), |caps: &regex::Captures| {
            let (left, hyphen, right) = (&caps[1], &caps[2], &caps[3]);
            join_hyphenated_parts(left, hyphen, right).unwrap_or_else(|| {
                if JOINING_WORDS.contains(&right.to_lowercase().as_str()) {
                    caps[0].to_string()
                } else {
                    format!("{left}-{right}")
                }
            })
        })
        .to_string()
}

fn join_hyphenated_parts(left: &str, hyphen: &str, right: &str) -> Option<String> {
    (hyphen == "\u{AD}").then(|| format!("{left}{right}"))
}

pub(crate) fn is_list_line_text(text: &str) -> bool {
    MARKDOWN_LIST_RE.is_match(text.trim())
}

const LONE_ITEM_SIGNS: [char; 5] = ['-', '*', '\u{b7}', '\u{2013}', '\u{2014}'];

fn bullet_item_body(line: &str) -> Option<Cow<'_, str>> {
    let behind_the_stars = line.trim_start_matches('*');
    let opens_with_a_star = behind_the_stars.starts_with(char::is_whitespace);
    let unstyled = if opens_with_a_star {
        line
    } else {
        behind_the_stars
    };
    let style = &line[..line.len() - unstyled.len()];
    let escaped_star = unstyled
        .strip_prefix('\\')
        .filter(|line| line.starts_with('*'));
    let mut chars = escaped_star.unwrap_or(unstyled).chars();
    let sign = chars.next()?;
    if !is_list_marker_glyph(sign) && !LONE_ITEM_SIGNS.contains(&sign) {
        return None;
    }
    let rest = chars.as_str();
    let is_styled_alone = !style.is_empty() && rest.starts_with(style);
    let rest = &rest[if is_styled_alone { style.len() } else { 0 }..];
    let body = rest.trim_start();
    if body.len() == rest.len() {
        return None;
    }
    Some(if is_styled_alone || style.is_empty() {
        body.into()
    } else {
        format!("{style}{body}").into()
    })
}

/// A sign that is no bullet, as a tick or a box to tick, says something and stays.
pub(crate) fn first_list_line_text(line: &str) -> String {
    let line = normalize_list_line_text(line);
    let opens_with_a_sign = line
        .trim_start_matches('*')
        .strip_prefix(is_item_sign)
        .map(|text| text.trim_start_matches('*'))
        .is_some_and(|text| text.starts_with(char::is_whitespace) && !text.trim().is_empty());
    if opens_with_a_sign {
        format!("- {line}")
    } else {
        line
    }
}

pub(crate) fn normalize_list_line_text(line: &str) -> String {
    let line = &tighten_item(line);
    let s = line.trim_start();
    if let Some(body) = bullet_item_body(s) {
        return format!("- {body}");
    }
    if let Some(caps) = NUMBERED_PREFIX_RE.captures(s) {
        let num = caps.get(1).map(|m| m.as_str()).unwrap_or("1");
        return NUMBERED_PREFIX_RE
            .replace(s, format!("{}. ", num))
            .to_string();
    }
    if ALPHA_PREFIX_RE.is_match(s) {
        return format!("- {s}");
    }
    line.trim().to_string()
}

fn tighten_item(line: &str) -> Cow<'_, str> {
    if line.contains('`') || SPACED_BRACKETS_RE.is_match(line) {
        line.into()
    } else {
        normalize_spaces(&tighten_punctuation_spacing(line)).into()
    }
}

pub(crate) fn tighten_space_before_punctuation(line: &str) -> Cow<'_, str> {
    let body_start = line.len() - line.trim_start().len();
    let item_start = MARKDOWN_LIST_RE
        .find(&line[body_start..])
        .map(|marker| body_start + marker.end());
    let bytes = line.as_bytes();
    let mut out: Option<String> = None;
    let mut in_inline_code = false;
    let mut index = body_start;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'`' {
            in_inline_code = !in_inline_code;
        } else if !in_inline_code && matches!(byte, b' ' | b'\t') {
            let run_end = index
                + bytes[index..]
                    .iter()
                    .take_while(|b| matches!(b, b' ' | b'\t'))
                    .count();
            if run_end > index
                && item_start != Some(run_end)
                && !ends_at_a_cell_wall(&line[..index])
                && punctuation_closes_word(&line[..index], &line[run_end..])
            {
                let kept = out.get_or_insert_with(|| line[..index].to_string());
                index = run_end;
                kept.push(char::from(bytes[index]));
                index += 1;
                continue;
            }
        }
        if let Some(kept) = out.as_mut() {
            let ch = line[index..].chars().next().unwrap_or_default();
            kept.push(ch);
            index += ch.len_utf8();
        } else {
            index += 1;
        }
    }
    out.map_or(Cow::Borrowed(line), Cow::Owned)
}

fn ends_at_a_cell_wall(text: &str) -> bool {
    text.ends_with('|') && !text.ends_with("\\|")
}

fn punctuation_closes_word(before: &str, rest: &str) -> bool {
    let mut chars = rest.chars();
    matches!(chars.next(), Some(',' | '.' | ';' | ':' | '?' | '!'))
        && chars.next().is_none_or(|next| {
            next.is_whitespace() || matches!(next, ')' | ']' | '"' | '\u{2019}' | '\u{201D}')
        })
        && (before.ends_with('.') || !opens_a_row_of_dots(rest))
}

fn opens_a_row_of_dots(text: &str) -> bool {
    text.strip_prefix('.')
        .is_some_and(|rest| rest.trim_start().starts_with('.'))
}

pub(crate) fn strip_markdown_probe_chars(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, '*' | '_' | '`' | '\\' | '[' | ']'))
        .collect()
}

pub(crate) fn collapse_markdown_blank_runs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut newline_run = 0usize;
    for ch in text.chars() {
        if ch == '\n' {
            newline_run += 1;
            if newline_run <= 2 {
                out.push(ch);
            }
            continue;
        }
        newline_run = 0;
        out.push(ch);
    }
    out.trim().to_string()
}

pub(crate) fn defragment_orphans_text(text: &str, max_len: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0usize;
    let is_page_break = |line: &str| line.trim() == "---";

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if i > 0
            && i + 1 < lines.len()
            && lines[i - 1].trim().is_empty()
            && lines[i + 1].trim().is_empty()
            && !trimmed.is_empty()
            && trimmed.chars().count() <= max_len
            && !trimmed.starts_with('#')
            && !is_page_break(trimmed)
            && !is_list_line_text(trimmed)
            && !starts_with_list_marker(trimmed)
            && !starts_display_formula(trimmed)
        {
            let mut j = out.len();
            while j > 0 && out[j - 1].trim().is_empty() {
                j -= 1;
            }
            if j > 0 {
                let prev = out[j - 1].trim();
                let current = trimmed;
                let probe = strip_markdown_probe_chars(current);
                let continues_sentence = !prev
                    .ends_with(['.', '!', '?', ':', ';', '"', '\u{201D}', ')', ']'])
                    && !current.starts_with(char::is_uppercase);
                if continues_sentence
                    && !(prev.starts_with('#')
                        || starts_display_formula(prev)
                        || is_list_line_text(prev)
                        || prev.starts_with('|')
                        || STRUCT_ISBN_RE.is_match(prev)
                        || STRUCT_ISBN_RE.is_match(current)
                        || STRUCT_URLISH_RE.is_match(prev)
                        || STRUCT_URLISH_RE.is_match(current)
                        || STRUCT_PRICE_RE.is_match(prev)
                        || STRUCT_PRICE_RE.is_match(current)
                        || line_has_hard_code_signal_for_reflow(prev)
                        || line_has_hard_code_signal_for_reflow(current)
                        || plain_markdown_code_fragment_boundary(prev)
                        || plain_markdown_code_fragment_boundary(current)
                        || matches!(
                            current.chars().next(),
                            Some('"') | Some('\'') | Some('“') | Some('‘')
                        )
                        || is_page_break(current)
                        || is_list_line_text(current)
                        || starts_with_list_marker(current)
                        || looks_like_heading_line(probe.as_str()))
                {
                    out[j - 1] = format!("{} {}", out[j - 1].trim_end(), current)
                        .trim()
                        .to_string();
                    i += 2;
                    continue;
                }
            }
        }

        out.push(line.to_string());
        i += 1;
    }

    out.join("\n")
}

pub(crate) fn unwrap_hard_breaks_text(lines: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut buf: Vec<String> = Vec::new();

    let flush = |out: &mut Vec<String>, buf: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let joined = normalize_joined_parts(buf);
        if !joined.is_empty() {
            out.push(joined);
        }
        buf.clear();
    };

    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim_end_matches('\n');
        let trimmed = line.trim();

        if trimmed.is_empty() {
            flush(&mut out, &mut buf);
            out.push(String::new());
            continue;
        }

        if is_list_line_text(trimmed) {
            flush(&mut out, &mut buf);
        }

        if line.ends_with("  ") {
            buf.push(line.trim_end().to_string());
            flush(&mut out, &mut buf);
            continue;
        }

        buf.push(trimmed.to_string());

        if SENTENCE_END_RE.is_match(trimmed) && !is_list_line_text(&buf[0]) {
            if let Some(next_line) = lines.get(i + 1).map(|line| line.trim())
                && !next_line.is_empty()
                && next_line
                    .chars()
                    .next()
                    .map(|ch| !ch.is_uppercase())
                    .unwrap_or(false)
            {
                continue;
            }
            flush(&mut out, &mut buf);
        }
    }

    flush(&mut out, &mut buf);
    out.join("\n")
}

pub(crate) fn normalize_rendered_lines_text(rendered_lines: &[String], kind: BlockKind) -> String {
    let para_text = fix_hyphenation_text(&rendered_lines.join("\n"));
    let mut lines: Vec<String> = Vec::new();

    for line in para_text.lines() {
        if line.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        if LONE_DASH_RE.is_match(line.trim()) {
            continue;
        }
        if kind == BlockKind::List {
            lines.push(if lines.is_empty() {
                first_list_line_text(line)
            } else {
                normalize_list_line_text(line)
            });
        } else {
            lines.push(normalize_spaces(&tighten_punctuation_spacing(line.trim())));
        }
    }

    let entries: Vec<&String> = lines.iter().filter(|line| !line.is_empty()).collect();
    let indexed = entries
        .iter()
        .enumerate()
        .filter(|(at, line)| {
            ends_with_page_reference(line)
                || (is_page_reference_list(line)
                    && at
                        .checked_sub(1)
                        .is_some_and(|before| entries[before].ends_with(',')))
        })
        .count();
    if kind == BlockKind::Paragraph
        && entries.len() >= MIN_INDEX_BLOCK_ENTRIES
        && indexed * 5 >= entries.len() * 3
    {
        let mut joined: Vec<String> = Vec::new();
        let mut open = String::new();
        for entry in entries {
            if !open.is_empty() {
                open.push(' ');
            }
            open.push_str(entry.trim());
            if ends_with_page_reference(&open) {
                joined.push(finish_index_entry(&std::mem::take(&mut open)));
            }
        }
        if !open.is_empty() {
            joined.push(finish_index_entry(&open));
        }
        return joined.join("\n\n");
    }
    let para = unwrap_hard_breaks_text(&lines);
    if kind == BlockKind::List {
        return para
            .lines()
            .map(|line| {
                if line.trim().is_empty() {
                    String::new()
                } else {
                    linkify_urls_text(&normalize_punctuation_text(line.trim()))
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    let para_lines: Vec<&str> = para.lines().collect();
    let list_start = (1..para_lines.len()).find(|&index| {
        is_list_line_text(para_lines[index])
            && para_lines[index - 1]
                .trim_end()
                .ends_with(['.', '!', '?', ':'])
    });
    match list_start {
        Some(start) => {
            let prose = finish_paragraph_text(&para_lines[..start].join(" "));
            let mut items: Vec<String> = Vec::new();
            for line in &para_lines[start..] {
                match items.last_mut() {
                    Some(item) if !is_list_line_text(line) => {
                        item.push(' ');
                        item.push_str(line.trim());
                    }
                    _ => items.push(line.trim().to_string()),
                }
            }
            let list: Vec<String> = items
                .iter()
                .map(|item| finish_paragraph_text(item))
                .collect();
            format!("{}\n\n{}", escape_heading_start(prose), list.join("\n"))
        }
        None => escape_heading_start(finish_paragraph_text(&para)),
    }
}

const MIN_INDEX_BLOCK_ENTRIES: usize = 3;

fn escape_heading_start(text: String) -> String {
    if crate::heading_markdown::would_open_a_heading(&text) {
        format!("\\{text}")
    } else {
        text
    }
}

fn finish_index_entry(text: &str) -> String {
    escape_block_start(&finish_paragraph_text(text))
}

fn finish_paragraph_text(text: &str) -> String {
    linkify_urls_text(&normalize_punctuation_text(&normalize_spaces(text)))
}

pub(crate) fn heading_markdown_from_text(text: &str) -> String {
    finish_heading(&escape_markdown_text(&prepare_heading(text)))
}

pub(crate) fn normalize_heading_markdown(markdown: &str) -> String {
    finish_heading(&prepare_heading(markdown))
}

fn prepare_heading(text: &str) -> String {
    normalize_spaces(&tighten_punctuation_spacing(text))
        .trim()
        .to_string()
}

fn finish_heading(text: &str) -> String {
    let collapsed = normalize_spaces(text);
    let trimmed = collapsed.trim_matches(|ch| matches!(ch, ' ' | '-' | ':' | '–' | '—'));
    normalize_punctuation_text(trimmed)
}

pub(crate) fn render_structured_line_record(line: &StructuredLineRecord) -> String {
    render_line(line, false)
}

pub(crate) fn render_line(line: &StructuredLineRecord, among_prose: bool) -> String {
    if let Some(math) = math_line(line) {
        return math;
    }

    let exact_spacing = line
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
        .trim()
        == line.text.trim();
    let with_math = crate::inline_math::with_inline_math(line);
    let line = with_math.as_ref().unwrap_or(line);
    let has_prose_text = among_prose
        || line
            .spans
            .iter()
            .any(|span| !span.is_monospace && span.text.chars().any(char::is_alphabetic));
    let mut parts: Vec<StyledText> = Vec::new();
    let mut run = StyleRun {
        texts: Vec::new(),
        style: None,
        exact_spacing,
    };

    let opening = opening_mark(&line.spans);
    for (at, span) in line.spans.iter().enumerate() {
        if with_math.is_some() && span.is_math {
            run.flush_into(&mut parts);
            parts.push(StyledText::plain(span.text.clone()));
            continue;
        }
        let mut text = span.text.as_str();
        if let Some((_, mark, item)) = opening.filter(|&(first, ..)| first == at) {
            run.push(PLAIN, escape_markdown_text(mark), &mut parts);
            text = item;
        }
        let code = span.is_monospace && has_prose_text;
        let escaped = if code {
            text.to_string()
        } else {
            escape_markdown_text(text)
        };
        let style = if code {
            (false, false, true)
        } else {
            (span.bold, span.italic, false)
        };
        run.push(style, escaped, &mut parts);
    }
    run.flush_into(&mut parts);
    if exact_spacing {
        unstyle_attached_punctuation(&mut parts);
    }
    guard_link_brackets(if exact_spacing {
        parts
            .chunk_by(|left, right| left.runs_into(right))
            .map(nested_emphasis)
            .collect()
    } else {
        let parts: Vec<String> = parts.chunks(1).map(nested_emphasis).collect();
        safe_join_texts(&parts)
    })
}

pub(crate) fn open_with_a_bullet_of_the_text_font(lines: &[StructuredLineRecord]) -> bool {
    lines.first().is_some_and(|line| {
        opening_mark(&line.spans).is_some_and(|(at, ..)| !line.spans[at].is_monospace)
    })
}

fn opening_mark(spans: &[StructuredSpanRecord]) -> Option<(usize, &str, &str)> {
    let first = spans.iter().position(|span| !span.text.trim().is_empty())?;
    let text = spans[first].text.as_str();
    let item = text
        .trim_start()
        .strip_prefix(is_list_marker_glyph)?
        .trim_start();
    let (mark, item) = text.split_at(text.len() - item.len());
    Some((first, mark, item))
}

fn math_line(line: &StructuredLineRecord) -> Option<String> {
    let math_spans = line.spans.iter().any(|span| span.is_math);
    let kind = line
        .math_kind
        .filter(|&kind| kind == MathKind::Display || !math_spans)?;
    let tex = line
        .math_tex
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .to_string();
    if kind == MathKind::Display {
        if tex.starts_with("$$") && tex.ends_with("$$") {
            return Some(tex);
        }
        return Some(format!("$${tex}$$"));
    }
    Some(tex)
}

type Style = (bool, bool, bool);
const PLAIN: Style = (false, false, false);

struct StyleRun {
    texts: Vec<String>,
    style: Option<Style>,
    exact_spacing: bool,
}

impl StyleRun {
    fn push(&mut self, style: Style, text: String, parts: &mut Vec<StyledText>) {
        if self.style.is_some_and(|active| active != style) {
            self.flush_into(parts);
        }
        self.style = Some(style);
        self.texts.push(text);
    }

    fn flush_into(&mut self, parts: &mut Vec<StyledText>) {
        let Some((bold, italic, code)) = self.style.take() else {
            return;
        };
        let merged = if self.exact_spacing {
            self.texts.concat()
        } else {
            safe_join_texts(&self.texts)
        };
        if !merged.is_empty() {
            let body = merged.trim();
            parts.push(if code && crate::code_detection::is_address(body) {
                StyledText::plain(escape_markdown_text(&merged))
            } else if code && !body.is_empty() {
                let (before, after) = outer_spaces(&merged);
                StyledText::plain(if self.exact_spacing {
                    format!("{before}{}{after}", wrap_inline_code(body))
                } else {
                    wrap_inline_code(body)
                })
            } else {
                StyledText {
                    bold: bold && !body.is_empty(),
                    italic: italic && !body.is_empty(),
                    text: merged,
                }
            });
        }
        self.texts.clear();
    }
}

struct StyledText {
    text: String,
    bold: bool,
    italic: bool,
}

impl StyledText {
    fn plain(text: String) -> Self {
        Self {
            text,
            bold: false,
            italic: false,
        }
    }

    fn has(&self, mark: &str) -> bool {
        if mark == BOLD_MARK {
            self.bold
        } else {
            self.italic
        }
    }

    fn runs_into(&self, next: &Self) -> bool {
        ((self.bold && next.bold) || (self.italic && next.italic))
            && !self.text.ends_with(char::is_whitespace)
            && !next.text.starts_with(char::is_whitespace)
    }
}

fn unstyle_attached_punctuation(parts: &mut [StyledText]) {
    for index in 0..parts.len() {
        let text = &parts[index].text;
        let after_text = index > 0
            && !text.starts_with(char::is_whitespace)
            && !parts[index - 1].text.ends_with(char::is_whitespace);
        let before_text = index + 1 < parts.len()
            && !text.ends_with(char::is_whitespace)
            && !parts[index + 1].text.starts_with(char::is_whitespace);
        if (after_text || before_text) && !text.contains(char::is_alphanumeric) {
            let shares = |other: &StyledText| {
                (other.bold && parts[index].bold) || (other.italic && parts[index].italic)
            };
            let nests = (after_text && shares(&parts[index - 1]))
                || (before_text && shares(&parts[index + 1]));
            if !nests {
                parts[index].bold = false;
                parts[index].italic = false;
            }
        }
    }
}

fn outer_spaces(text: &str) -> (&str, &str) {
    let start = text.len() - text.trim_start().len();
    (&text[..start], &text[text.trim_end().len().max(start)..])
}

fn nested_emphasis(parts: &[StyledText]) -> String {
    let mut out = String::new();
    let mut open: Vec<&str> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let (before, after) = outer_spaces(&part.text);
        if let Some(at) = open.iter().position(|mark| !part.has(mark)) {
            out.extend(open.drain(at..).rev());
        }
        out.push_str(before);
        let lasts = |mark: &str| {
            parts[index..]
                .iter()
                .take_while(|next| next.has(mark))
                .count()
        };
        let mut marks = [BOLD_MARK, ITALIC_MARK];
        marks.sort_by_key(|mark| std::cmp::Reverse(lasts(mark)));
        for mark in marks {
            if part.has(mark) && !open.contains(&mark) {
                out.push_str(mark);
                open.push(mark);
            }
        }
        out.push_str(part.text.trim());
        if index + 1 == parts.len() {
            out.extend(open.drain(..).rev());
        }
        out.push_str(after);
    }
    out
}

pub(crate) fn is_plain_line_record(line: &StructuredLineRecord) -> bool {
    if line.math_kind.is_some() || line.math_tex.is_some() {
        return false;
    }
    match line.spans.as_slice() {
        [] => line.text.trim().bytes().all(|ch| ch.is_ascii_digit()),
        [span] => !span.bold && !span.italic && line.text.trim() == span.text.trim(),
        _ => false,
    }
}

pub(crate) fn normalize_simple_rendered_line_text(text: &str, kind: BlockKind) -> String {
    let trimmed = text.trim();
    let stray_quote = STRAY_QUOTE_RE.is_match(trimmed) && !trimmed.starts_with("```");
    if trimmed.is_empty() || LONE_DASH_RE.is_match(trimmed) || stray_quote {
        return String::new();
    }
    let para = if kind == BlockKind::List {
        first_list_line_text(trimmed)
    } else {
        let para = normalize_spaces(&tighten_punctuation_spacing(trimmed));
        escape_heading_start(linkify_urls_text(&normalize_punctuation_text(&para)))
    };
    escape_fence_marker(para)
}

fn escape_fence_marker(line: String) -> String {
    let body = line.trim_start();
    if body.starts_with("```") || body.starts_with("~~~") {
        let indent = &line[..line.len() - body.len()];
        format!("{indent}\\{body}")
    } else {
        line
    }
}

pub(crate) fn heading_text_from_structured_line_records(
    lines: &[StructuredLineRecord],
    heading_line_count: usize,
) -> String {
    let count = if heading_line_count > 0 {
        heading_line_count.min(lines.len())
    } else {
        lines.len()
    };
    let heading = &lines[..count];
    let holds_code = heading
        .iter()
        .flat_map(|line| &line.spans)
        .any(|span| span.is_monospace);
    if holds_code {
        let marked: Vec<String> = heading.iter().map(render_title_line).collect();
        return normalize_heading_markdown(&marked.join(" "));
    }
    let raw = heading
        .iter()
        .map(|line| line.text.as_str())
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<&str>>()
        .join(" ");
    heading_markdown_from_text(&raw)
}

fn render_title_line(line: &StructuredLineRecord) -> String {
    let mut line = line.clone();
    for span in &mut line.spans {
        (span.bold, span.italic) = (false, false);
    }
    render_structured_line_record(&line)
}

pub(crate) fn normalize_spaces(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut normalized = String::with_capacity(trimmed.len());
    push_normalized_fragment(&mut normalized, trimmed);
    crate::tidy_prose_spacing(normalize_punctuation_text(&normalized))
}

pub(crate) fn looks_numbered_heading(text: &str) -> bool {
    let text = normalize_spaces(&tighten_punctuation_spacing(text))
        .trim()
        .to_string();
    if !NUMBERED_PREFIX_RE.is_match(&text) {
        return false;
    }
    if text.contains('|') || STRUCT_URLISH_RE.is_match(&text) || STRUCT_ISBN_RE.is_match(&text) {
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
    true
}

pub(crate) fn looks_like_heading_line(text: &str) -> bool {
    let text = normalize_spaces(&tighten_punctuation_spacing(text))
        .trim()
        .to_string();
    if text.is_empty() {
        return false;
    }
    if looks_numbered_heading(&text) {
        return true;
    }
    if matches!(
        text.chars().next(),
        Some('"') | Some('\'') | Some('“') | Some('‘')
    ) {
        return false;
    }
    if starts_with_list_marker(&text) || text.contains('|') {
        return false;
    }
    if STRUCT_ISBN_RE.is_match(&text) || STRUCT_URLISH_RE.is_match(&text) {
        return false;
    }
    if STRUCT_PRICE_RE.is_match(&text) {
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

pub(crate) fn fused_alpha_boundary_stopword(text: &str) -> bool {
    matches!(
        text,
        "a" | "an"
            | "and"
            | "as"
            | "at"
            | "by"
            | "go"
            | "for"
            | "from"
            | "if"
            | "in"
            | "into"
            | "is"
            | "it"
            | "of"
            | "on"
            | "or"
            | "so"
            | "that"
            | "the"
            | "then"
            | "they"
            | "to"
            | "used"
            | "we"
            | "what"
            | "with"
            | "you"
    )
}

pub(crate) fn normalize_joined_parts(parts: &[String]) -> String {
    let mut normalized = String::new();
    for part in parts {
        if part.trim().is_empty() {
            continue;
        }
        if !normalized.is_empty() {
            let run = continued_emphasis(&normalized, part);
            normalized.truncate(normalized.len() - run);
            let rest = &part.trim_start()[run..];
            if needs_space_between(&normalized, rest) {
                normalized.push(' ');
            }
            push_normalized_fragment(&mut normalized, rest);
            continue;
        }
        push_normalized_fragment(&mut normalized, part);
    }
    normalized
}

fn continued_emphasis(text: &str, next: &str) -> usize {
    let next = next.trim_start();
    let closing = text.len() - text.trim_end_matches('*').len();
    let opening = next.len() - next.trim_start_matches('*').len();
    let closes_a_run = text[..text.len() - closing]
        .chars()
        .last()
        .is_some_and(|ch| !ch.is_whitespace() && ch != '\\');
    let opens_a_run = next[opening..]
        .chars()
        .next()
        .is_some_and(|ch| !ch.is_whitespace());
    if (1..=3).contains(&closing) && closing == opening && closes_a_run && opens_a_run {
        closing
    } else {
        0
    }
}

pub(crate) fn tighten_punctuation_spacing(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    const CLOSING: &[char] = &[')', ']', '}', ',', '.', ';', ':'];
    const TRAILING: &[char] = &[
        ')', ']', '}', ',', '.', ';', ':', '\'', '"', '\u{2019}', '\u{201D}',
    ];
    let mut tokens = text.split_whitespace().peekable();
    while let Some(token) = tokens.next() {
        let mut chars = token.chars();
        let opens_dots = !out.ends_with('.')
            && token.starts_with('.')
            && (token[1..].starts_with('.')
                || token == "." && tokens.peek().is_some_and(|next| next.starts_with('.')));
        let closes_previous = !opens_dots
            && chars.next().is_some_and(|first| CLOSING.contains(&first))
            && chars.all(|ch| TRAILING.contains(&ch));
        if !out.is_empty() && !closes_previous && !out.ends_with(['(', '[', '{']) {
            out.push(' ');
        }
        out.push_str(token);
    }
    out
}

pub(crate) fn push_normalized_fragment(out: &mut String, text: &str) {
    let mut last_was_space = out.ends_with(' ');
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
            }
        } else {
            out.push(ch);
            last_was_space = false;
        }
    }
}
