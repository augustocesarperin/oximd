use std::borrow::Cow;

use super::code_detection::{
    code_line_flags, has_structural_code_signal, looks_like_c_family_code_line,
    looks_like_c_preprocessor_line, looks_like_code_continuation_line, looks_like_shebang_line,
};
use super::{
    CODE_OPERATOR_RE, CODE_PROMPT_RE, INDEX_PAGE_REF_RE, code_fence_open, is_markdown_table_line,
    parse_markdown_heading_line, strip_markdown_probe_chars,
};

pub(crate) fn map_prose_lines(
    text: &str,
    mut repair: impl for<'a> FnMut(&'a str) -> Cow<'a, str>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open_fence: Option<usize> = None;
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        let ticks = trimmed.bytes().take_while(|&byte| byte == b'`').count();
        let in_code = match open_fence {
            Some(open) => {
                if ticks >= open && trimmed[ticks..].trim().is_empty() {
                    open_fence = None;
                }
                true
            }
            None if ticks >= 3 => {
                open_fence = Some(ticks);
                true
            }
            None => false,
        };
        if in_code {
            out.push_str(line);
        } else {
            out.push_str(&repair(line));
        }
    }
    out
}

pub(crate) fn repair_unbalanced_code_fences(text: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(ToString::to_string).collect();
    let mut in_fence = false;
    let mut last_open = None;

    for (index, line) in lines.iter().enumerate() {
        if line.trim().starts_with("```") {
            in_fence = !in_fence;
            if in_fence {
                last_open = Some(index);
            }
        }
    }

    if !in_fence {
        return text.to_string();
    }

    let Some(open_index) = last_open else {
        return text.to_string();
    };
    let tail: Vec<String> = lines.iter().skip(open_index + 1).cloned().collect();
    if tail_looks_like_unclosed_prose_or_markup(tail.as_slice()) {
        lines.remove(open_index);
    } else {
        lines.push("```".to_string());
    }
    lines.join("\n")
}

pub(crate) fn remove_empty_code_fence_blocks(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut open_fence = String::new();
    let mut fence_body: Vec<String> = Vec::new();

    for line in text.lines() {
        if line.trim().starts_with("```") {
            if in_fence {
                if fence_body.iter().any(|body| !body.trim().is_empty()) {
                    out.push(open_fence.clone());
                    out.append(&mut fence_body);
                    out.push(line.to_string());
                } else {
                    fence_body.clear();
                }
                in_fence = false;
            } else {
                in_fence = true;
                open_fence = line.to_string();
                fence_body.clear();
            }
            continue;
        }

        if in_fence {
            fence_body.push(line.to_string());
        } else {
            out.push(line.to_string());
        }
    }

    if in_fence && fence_body.iter().any(|body| !body.trim().is_empty()) {
        out.push(open_fence);
        out.append(&mut fence_body);
        out.push("```".to_string());
    }

    out.join("\n")
}

pub(crate) fn fence_code_blocks(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let flags: Vec<(bool, bool)> = lines
        .iter()
        .map(|line| {
            if line.trim_start().starts_with('>') {
                (false, false)
            } else {
                code_line_flags(line, 0.0)
            }
        })
        .collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 8);
    let mut buf: Vec<String> = Vec::new();
    let mut code_lines = 0usize;
    let mut strong_lines = 0usize;
    let mut structural_lines = 0usize;
    let mut in_fence = false;

    let flush = |out: &mut Vec<String>,
                 buf: &mut Vec<String>,
                 code_lines: &mut usize,
                 strong_lines: &mut usize,
                 structural_lines: &mut usize| {
        if buf.is_empty() {
            return;
        }
        let non_empty = buf.iter().filter(|line| !line.trim().is_empty()).count();
        let prose_like = buffer_looks_like_wrapped_prose(buf.as_slice());
        let has_hard_code_anchor = buf.iter().any(|line| {
            let stripped = line.trim_start();
            looks_like_c_preprocessor_line(stripped)
                || looks_like_shebang_line(stripped)
                || looks_like_c_family_code_line(stripped)
        });
        let is_code_block = *code_lines >= 2 && non_empty >= 2 && *structural_lines > 0;
        let is_short_hard_code_block =
            *code_lines >= 1 && non_empty >= 1 && *structural_lines > 0 && has_hard_code_anchor;
        if !prose_like
            && (is_code_block
                || is_short_hard_code_block
                || (*strong_lines >= 2 && non_empty >= 2 && *structural_lines > 0))
        {
            push_guessed_fence(out, buf);
        } else {
            out.append(buf);
        }
        *code_lines = 0;
        *strong_lines = 0;
        *structural_lines = 0;
    };

    let next_code_candidate = |lines: &[&str], flags: &[(bool, bool)], start: usize| -> bool {
        let mut idx = start;
        while idx < lines.len() {
            if !lines[idx].trim().is_empty() {
                return flags[idx].0;
            }
            idx += 1;
        }
        false
    };

    let buffer_can_prefix_following_fence = |buf: &[String],
                                             code_lines: usize,
                                             structural_lines: usize|
     -> bool {
        let non_empty: Vec<&str> = buf
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect();
        if non_empty.is_empty() || non_empty.len() > 2 || code_lines == 0 || structural_lines == 0 {
            return false;
        }
        non_empty.iter().all(|line| {
            looks_like_c_preprocessor_line(line)
                || looks_like_shebang_line(line)
                || looks_like_c_family_code_line(line)
                || looks_like_code_continuation_line(line)
        })
    };

    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_end();

        if trimmed.trim_start().starts_with("```") {
            if !in_fence && buffer_can_prefix_following_fence(&buf, code_lines, structural_lines) {
                let open = if trimmed.trim() == "```" {
                    code_fence_open(buf.as_slice())
                } else {
                    line.to_string()
                };
                out.push(open);
                out.append(&mut buf);
                code_lines = 0;
                strong_lines = 0;
                structural_lines = 0;
                in_fence = true;
                i += 1;
                continue;
            }
            flush(
                &mut out,
                &mut buf,
                &mut code_lines,
                &mut strong_lines,
                &mut structural_lines,
            );
            out.push(line.to_string());
            in_fence = !in_fence;
            i += 1;
            continue;
        }
        if in_fence {
            out.push(line.to_string());
            i += 1;
            continue;
        }

        let (is_code, is_strong) = flags[i];
        let is_code_continuation =
            !buf.is_empty() && !is_code && looks_like_code_continuation_line(trimmed);
        let is_blank = trimmed.trim().is_empty();
        if is_code
            || is_code_continuation
            || (!buf.is_empty() && is_blank && next_code_candidate(&lines, &flags, i + 1))
        {
            buf.push(line.to_string());
            if is_code || is_code_continuation {
                code_lines += 1;
            }
            if is_strong {
                strong_lines += 1;
            }
            if has_structural_code_signal(trimmed.trim_start()) {
                structural_lines += 1;
            }
            i += 1;
            continue;
        }

        flush(
            &mut out,
            &mut buf,
            &mut code_lines,
            &mut strong_lines,
            &mut structural_lines,
        );
        out.push(line.to_string());
        i += 1;
    }

    flush(
        &mut out,
        &mut buf,
        &mut code_lines,
        &mut strong_lines,
        &mut structural_lines,
    );
    out.join("\n")
}

fn push_guessed_fence(out: &mut Vec<String>, buf: &mut Vec<String>) {
    let open = code_fence_open(buf.as_slice());
    if open.trim() == "```" && short_fenced_body_looks_like_prose(buf.as_slice()) {
        out.append(buf);
        return;
    }
    let close = "```";
    if let Some(split) =
        split_mixed_fenced_code_and_prose(&Some(open.clone()), buf.as_slice(), close)
    {
        out.extend(split);
        buf.clear();
        return;
    }
    out.push(open);
    out.append(buf);
    out.push(close.to_string());
}

fn escape_block_start(line: &str) -> String {
    let body = line.trim_start();
    let indent = &line[..line.len() - body.len()];
    let opens_block = parse_markdown_heading_line(body).is_some()
        || body.starts_with('>')
        || ["- ", "* ", "+ "]
            .iter()
            .any(|marker| body.starts_with(marker));
    if opens_block {
        format!("{indent}\\{body}")
    } else {
        line.to_string()
    }
}

fn code_before_trailing_comment(line: &str) -> &str {
    [" //", " /*", " # "]
        .iter()
        .filter_map(|marker| line.find(marker))
        .min()
        .map(|at| line[..at].trim_end())
        .filter(|code| !code.is_empty())
        .unwrap_or(line)
}

pub(crate) fn vet_rendered_fences(rendered: Vec<String>, set_in_code_font: bool) -> Vec<String> {
    let mut out = Vec::with_capacity(rendered.len());
    let mut body: Vec<String> = Vec::new();
    let mut open: Option<String> = None;
    for line in rendered {
        if !line.trim_start().starts_with("```") {
            match open {
                Some(_) => body.push(line),
                None => out.push(line),
            }
            continue;
        }
        let Some(fence) = open.take() else {
            open = Some(line);
            continue;
        };
        let reads_as_prose = (fence.trim() == "```" && short_fenced_body_looks_like_prose(&body))
            || (!set_in_code_font && buffer_looks_like_wrapped_prose(&body));
        if reads_as_prose {
            out.extend(body.drain(..).map(|line| escape_block_start(&line)));
        } else if let Some(split) = (!set_in_code_font)
            .then(|| split_mixed_fenced_code_and_prose(&Some(fence.clone()), &body, &line))
            .flatten()
        {
            out.extend(split);
            body.clear();
        } else {
            out.push(fence);
            out.append(&mut body);
            out.push(line);
        }
    }
    if let Some(fence) = open {
        out.push(fence);
        out.append(&mut body);
    }
    out
}

pub(crate) fn tidy_fenced_blocks(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut buf: Vec<String> = Vec::new();
    let mut fence_open: Option<String> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(payload) = malformed_fence_payload(trimmed) {
            if fence_open.is_some() {
                buf.push(payload);
            } else {
                out.push(payload);
            }
            continue;
        }

        if trimmed.starts_with("```") {
            if fence_open.is_none() {
                fence_open = Some(line.to_string());
                buf.clear();
            } else {
                out.push(fence_open.take().unwrap_or_else(|| "```".to_string()));
                out.append(&mut buf);
                out.push(line.to_string());
            }
            continue;
        }

        if fence_open.is_some() {
            buf.push(line.to_string());
        } else {
            out.push(line.to_string());
        }
    }

    if let Some(open) = fence_open {
        if buffer_looks_like_wrapped_prose(buf.as_slice()) {
            out.extend(buf);
        } else {
            out.push(open);
            out.extend(buf);
            out.push("```".to_string());
        }
    }

    out.join("\n")
}

fn short_fenced_body_looks_like_prose(lines: &[String]) -> bool {
    let non_empty: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    if non_empty.is_empty() || non_empty.len() > 3 {
        return false;
    }
    if non_empty
        .iter()
        .any(|line| short_line_has_strong_code_signal(line))
    {
        return false;
    }

    let joined = strip_markdown_probe_chars(&non_empty.join(" "));
    let alpha_words = joined
        .split_whitespace()
        .filter(|token| token.chars().filter(|ch| ch.is_ascii_alphabetic()).count() >= 2)
        .count();
    if alpha_words >= 3
        && non_empty
            .iter()
            .all(|line| line_looks_like_wrapped_prose(line))
    {
        return true;
    }
    if alpha_words < 3 {
        return short_fenced_body_looks_like_title_label(non_empty.as_slice())
            || short_fenced_body_looks_like_subtitle_label(non_empty.as_slice())
            || short_fenced_body_looks_like_sentence_fragment(non_empty.as_slice());
    }

    let lower = joined.to_ascii_lowercase();
    lower.contains(" the ")
        || lower.contains(" and ")
        || lower.contains(" with ")
        || joined.ends_with('.')
        || joined.ends_with(',')
        || joined.ends_with(':')
        || joined.ends_with('?')
        || joined.ends_with('!')
}

fn short_fenced_body_looks_like_sentence_fragment(lines: &[&str]) -> bool {
    if lines.len() != 1 {
        return false;
    }
    let line = strip_markdown_probe_chars(lines[0]);
    if line
        .chars()
        .any(|ch| matches!(ch, '=' | '{' | '}' | ';' | '<' | '>' | '`' | '|'))
    {
        return false;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    !tokens.is_empty()
        && tokens.len() <= 4
        && matches!(
            line.chars().last(),
            Some('.') | Some(',') | Some(':') | Some('?') | Some('!')
        )
        && line.chars().filter(|ch| ch.is_ascii_alphabetic()).count() >= 4
}

fn short_fenced_body_looks_like_title_label(lines: &[&str]) -> bool {
    if lines.len() != 1 {
        return false;
    }
    let line = strip_markdown_probe_chars(lines[0]);
    if line
        .chars()
        .any(|ch| matches!(ch, '=' | '{' | '}' | ';' | '<' | '>' | '`'))
    {
        return false;
    }

    let tokens: Vec<&str> = line.split_whitespace().collect();
    if !(2..=4).contains(&tokens.len()) {
        return false;
    }
    tokens.iter().all(|token| {
        let clean = token.trim_matches(|ch: char| ch.is_ascii_punctuation());
        !clean.is_empty()
            && clean.chars().all(|ch| ch.is_ascii_alphabetic())
            && (clean.chars().all(|ch| ch.is_ascii_uppercase())
                || clean
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_uppercase()))
    })
}

fn short_fenced_body_looks_like_subtitle_label(lines: &[&str]) -> bool {
    if lines.len() != 1 {
        return false;
    }
    let line = strip_markdown_probe_chars(lines[0]);
    if line
        .chars()
        .any(|ch| matches!(ch, '=' | '{' | '}' | ';' | '<' | '>' | '`' | '|' | ':'))
    {
        return false;
    }

    let tokens: Vec<&str> = line.split_whitespace().collect();
    if !(2..=5).contains(&tokens.len()) {
        return false;
    }
    if !tokens.iter().all(|token| {
        let clean = token.trim_matches(|ch: char| ch.is_ascii_punctuation());
        !clean.is_empty() && clean.chars().all(|ch| ch.is_ascii_alphabetic())
    }) {
        return false;
    }

    let lower = line.to_ascii_lowercase();
    lower.starts_with("for ")
        || lower.starts_with("with ")
        || lower.starts_with("without ")
        || lower.starts_with("from ")
        || lower.starts_with("to ")
}

fn short_line_has_strong_code_signal(line: &str) -> bool {
    let stripped = line.trim();
    if line_looks_like_wrapped_prose(stripped) {
        return false;
    }
    let code = code_before_trailing_comment(stripped);
    let comment = stripped[code.len()..].trim_start();
    let commented_code = code.len() < stripped.len() && comment.starts_with(['/', '*']);

    commented_code
        || CODE_OPERATOR_RE.is_match(stripped)
        || CODE_PROMPT_RE.is_match(stripped)
        || stripped.starts_with("//")
        || stripped.starts_with("/*")
        || code.ends_with(';')
        || stripped.contains("::")
        || stripped.contains(":=")
        || stripped.contains('=')
        || stripped.contains('<')
        || stripped.contains('>')
        || stripped.contains('|')
}

fn split_mixed_fenced_code_and_prose(
    fence_open: &Option<String>,
    lines: &[String],
    fence_close: &str,
) -> Option<Vec<String>> {
    if let Some(split_at) = find_fenced_prose_head_end(lines) {
        let mut prose_lines = lines[..split_at].to_vec();
        let mut code_lines = lines[split_at..].to_vec();
        trim_blank_edges(&mut prose_lines);
        trim_blank_edges(&mut code_lines);
        if prose_lines.is_empty() || code_lines.is_empty() {
            return None;
        }

        let mut out = Vec::with_capacity(lines.len() + 4);
        out.extend(prose_lines);
        out.push(String::new());
        out.push(fence_open.clone().unwrap_or_else(|| "```".to_string()));
        out.extend(code_lines);
        out.push(fence_close.to_string());
        return Some(out);
    }

    let split_at = find_fenced_prose_tail_start(lines)?;
    let mut code_lines = lines[..split_at].to_vec();
    let mut prose_lines = lines[split_at..].to_vec();
    trim_blank_edges(&mut code_lines);
    trim_blank_edges(&mut prose_lines);
    if code_lines.is_empty() || prose_lines.is_empty() {
        return None;
    }

    let mut out = Vec::with_capacity(lines.len() + 4);
    out.push(fence_open.clone().unwrap_or_else(|| "```".to_string()));
    out.extend(code_lines);
    out.push(fence_close.to_string());
    out.push(String::new());
    out.extend(prose_lines);
    Some(out)
}

fn find_fenced_prose_head_end(lines: &[String]) -> Option<usize> {
    if lines.len() < 3 {
        return None;
    }

    let max_head = lines.len().min(4);
    for split_at in 1..max_head {
        let head_non_empty: Vec<&str> = lines[..split_at]
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect();
        if head_non_empty.is_empty()
            || !head_non_empty
                .iter()
                .all(|line| line_looks_like_wrapped_prose(line))
        {
            continue;
        }

        let code_signals = lines[split_at..]
            .iter()
            .take(8)
            .filter(|line| fenced_mixed_block_code_signal(line.trim()))
            .count();
        if code_signals >= 2 {
            return Some(split_at);
        }
    }

    None
}

fn find_fenced_prose_tail_start(lines: &[String]) -> Option<usize> {
    if lines.len() < 4 {
        return None;
    }

    let mut code_score_before = 0usize;
    let mut saw_prompt = false;
    for split_at in 1..lines.len() {
        let trimmed = lines[split_at - 1].trim();
        if fenced_mixed_block_code_signal(trimmed) {
            code_score_before += 1;
        }
        if CODE_PROMPT_RE.is_match(trimmed) {
            saw_prompt = true;
        }
        if code_score_before == 0 {
            continue;
        }

        let prose_lines = lines[split_at..]
            .iter()
            .take(6)
            .filter(|line| line_looks_like_wrapped_prose(line.trim()))
            .count();
        let enough_code = code_score_before >= 2 || (code_score_before >= 1 && saw_prompt);
        if enough_code && prose_lines >= 2 {
            return Some(split_at);
        }
    }

    None
}

fn fenced_mixed_block_code_signal(line: &str) -> bool {
    if line.is_empty() {
        return false;
    }
    let (is_code, is_strong) = code_line_flags(line, 0.0);
    is_code
        || is_strong
        || has_structural_code_signal(line)
        || CODE_PROMPT_RE.is_match(line)
        || line.starts_with("//")
}

fn trim_blank_edges(lines: &mut Vec<String>) {
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
}

fn malformed_fence_payload(line: &str) -> Option<String> {
    let rest = line.strip_prefix("```")?.trim_start();
    if rest.is_empty()
        || rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ',' | '+' | '.'))
    {
        return None;
    }

    let payload = if let Some((_, tail)) = rest.split_once(',') {
        tail.trim()
    } else if let Some((_, tail)) = rest.split_once(char::is_whitespace) {
        tail.trim()
    } else {
        return None;
    };
    (!payload.is_empty()).then(|| payload.to_string())
}

const UNTITLED_INDEX_LEVEL: usize = 2;

pub(crate) fn drop_code_fences_in_backmatter_index(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut index_level: Option<usize> = None;
    let mut in_code = false;

    for (position, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            if index_level.is_none() {
                out.push(line.to_string());
            }
            continue;
        }
        if !in_code {
            let enter_at = |level: usize| Some(index_level.map_or(level, |open| open.min(level)));
            if let Some((level, body)) = parse_markdown_heading_line(trimmed) {
                let body_lower = strip_markdown_probe_chars(body).to_ascii_lowercase();
                if opens_backmatter(body_lower.as_str(), &lines[position + 1..]) {
                    index_level = enter_at(level);
                } else if index_level.is_some_and(|index| level <= index) {
                    index_level = None;
                }
            } else if is_backmatter_title(&strip_markdown_probe_chars(trimmed).to_ascii_lowercase())
            {
                index_level = enter_at(UNTITLED_INDEX_LEVEL);
            }
        }
        out.push(line.to_string());
    }

    out.join("\n")
}

fn opens_backmatter(heading: &str, following: &[&str]) -> bool {
    let heading = heading.trim().trim_end_matches(':');
    if matches!(heading, "index" | "glossary")
        || heading
            .strip_prefix("index ")
            .is_some_and(|letter| letter.chars().count() == 1)
    {
        return true;
    }
    let names_a_back_section = heading.starts_with("index of ")
        || heading.starts_with("glossary of ")
        || heading.ends_with(" index");
    if !names_a_back_section {
        return false;
    }
    let entries: Vec<&str> = following
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && !line.starts_with("```"))
        .take_while(|line| parse_markdown_heading_line(line).is_none())
        .take(12)
        .collect();
    buffer_looks_like_backmatter_index(&entries)
}

fn tail_looks_like_unclosed_prose_or_markup(lines: &[String]) -> bool {
    let non_empty: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    if non_empty.is_empty() {
        return true;
    }
    if buffer_looks_like_wrapped_prose(lines) {
        return true;
    }

    let mut prose_lines = 0usize;
    let mut markup_lines = 0usize;
    for line in &non_empty {
        let stripped = strip_markdown_probe_chars(line).to_ascii_lowercase();
        if parse_markdown_heading_line(line).is_some()
            || is_markdown_table_line(line)
            || is_backmatter_title(stripped.as_str())
        {
            markup_lines += 1;
        }
        if line_looks_like_wrapped_prose(line) {
            prose_lines += 1;
        }
    }

    markup_lines > 0 || prose_lines >= 2
}

fn is_backmatter_title(text: &str) -> bool {
    matches!(text.trim().trim_end_matches(':'), "index" | "glossary")
}

fn buffer_looks_like_wrapped_prose(lines: &[String]) -> bool {
    let non_empty: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    if non_empty.len() < 2 {
        return false;
    }
    if buffer_looks_like_backmatter_index(non_empty.as_slice()) {
        return true;
    }

    let prose_lines = non_empty
        .iter()
        .filter(|line| line_looks_like_wrapped_prose(line))
        .count();
    prose_lines * 2 >= non_empty.len()
}

fn buffer_looks_like_backmatter_index(lines: &[&str]) -> bool {
    if lines.len() < 2 {
        return false;
    }

    let mut page_ref_hits = 0usize;
    let mut indexish_lines = 0usize;
    let mut alpha_chars = 0usize;
    let mut structural_code_lines = 0usize;
    for line in lines {
        let trimmed = line.trim();
        let refs = INDEX_PAGE_REF_RE.find_iter(trimmed).count();
        page_ref_hits += refs;
        alpha_chars += trimmed
            .chars()
            .filter(|ch| ch.is_ascii_alphabetic())
            .count();
        if refs >= 2
            || trimmed.starts_with("INDEX ")
            || trimmed == "INDEX"
            || trimmed.starts_with("# Index")
        {
            indexish_lines += 1;
        }
        if trimmed.contains('{') || trimmed.contains('}') || trimmed.ends_with(';') {
            structural_code_lines += 1;
        }
    }

    alpha_chars >= 40
        && page_ref_hits >= 4
        && indexish_lines * 2 >= lines.len().min(6)
        && structural_code_lines * 3 <= lines.len()
}

fn line_looks_like_wrapped_prose(line: &str) -> bool {
    let line = code_before_trailing_comment(line);
    if line.starts_with('$') || line.starts_with('>') || line.starts_with("//") {
        return false;
    }
    if line.contains('{') || line.contains('}') || line.ends_with(';') || line.contains("=>") {
        return false;
    }
    let token_count = line.split_whitespace().count();
    if token_count < 5 {
        return false;
    }
    let alpha_count = line.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
    let punct_count = line
        .chars()
        .filter(|ch| matches!(ch, '.' | ',' | ':' | ';' | '!' | '?' | '’' | '\'' | '"'))
        .count();
    alpha_count >= 18 && punct_count <= 8
}
