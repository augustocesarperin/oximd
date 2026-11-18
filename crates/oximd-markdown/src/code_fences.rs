use std::borrow::Cow;

use super::code_detection::{
    CodeLineSignals, code_line_signals, has_structural_code_signal, looks_like_c_family_code_line,
    looks_like_c_preprocessor_line, looks_like_code_continuation_line, looks_like_shebang_line,
    take_in_notation_beside_code,
};
use super::markdown_cleanup::{reads_as_prose, starts_display_formula};
use super::text_repair::unescape_markdown_text;
use super::{
    CODE_OPERATOR_RE, CODE_PROMPT_RE, CodeFences, FenceLine, INDEX_PAGE_REF_RE, backtick_run,
    closing_fence, code_fence_open, parse_markdown_heading_line, strip_markdown_probe_chars,
};

pub(crate) fn map_prose_lines(
    text: &str,
    mut repair: impl for<'a> FnMut(&'a str) -> Cow<'a, str>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fences = CodeFences::default();
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if fences.classify(line).is_code() {
            out.push_str(line);
        } else {
            out.push_str(&repair(line));
        }
    }
    out
}

pub(crate) fn remove_empty_code_fence_blocks(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut fences = CodeFences::default();
    let mut open_fence = String::new();
    let mut fence_body: Vec<String> = Vec::new();

    for line in text.lines() {
        match fences.classify(line) {
            FenceLine::Opening => {
                open_fence = line.to_string();
                fence_body.clear();
            }
            FenceLine::Closing => {
                if fence_body.iter().any(|body| !body.trim().is_empty()) {
                    out.push(open_fence.clone());
                    out.append(&mut fence_body);
                    out.push(line.to_string());
                } else {
                    fence_body.clear();
                }
            }
            FenceLine::Code => fence_body.push(line.to_string()),
            FenceLine::Text => out.push(line.to_string()),
        }
    }

    if fences.is_open() && fence_body.iter().any(|body| !body.trim().is_empty()) {
        let close = closing_fence(&open_fence);
        out.push(open_fence);
        out.append(&mut fence_body);
        out.push(close);
    }

    out.join("\n")
}

pub(crate) fn fence_code_blocks(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut signals: Vec<CodeLineSignals> =
        lines.iter().map(|line| guessed_signals(line)).collect();
    take_in_notation_beside_code(&mut signals);
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 8);
    let mut run = GuessedRun::default();
    let mut fences = CodeFences::default();
    for (at, &line) in lines.iter().enumerate() {
        let trimmed = line.trim_end();
        let kind = fences.classify(line);
        if kind.is_delimiter() {
            if kind == FenceLine::Opening && run.can_open_the_next_fence() {
                let code = run.take_code();
                out.push(if trimmed.trim() == "```" {
                    code_fence_open(&code)
                } else {
                    line.to_string()
                });
                out.extend(code);
            } else {
                run.flush_into(&mut out);
                out.push(line.to_string());
            }
            continue;
        }
        if kind == FenceLine::Code {
            out.push(line.to_string());
            continue;
        }
        let CodeLineSignals {
            is_code, is_strong, ..
        } = signals[at];
        let is_continuation =
            !run.is_empty() && !is_code && looks_like_code_continuation_line(trimmed);
        let blank_inside = !run.is_empty()
            && trimmed.trim().is_empty()
            && next_non_blank_is_code(&lines, &signals, at + 1);
        if is_code || is_continuation || blank_inside {
            run.push(line, is_code || is_continuation, is_strong);
        } else {
            run.flush_into(&mut out);
            out.push(line.to_string());
        }
    }
    run.flush_into(&mut out);
    out.join("\n")
}

fn guessed_signals(line: &str) -> CodeLineSignals {
    if line.trim_start().starts_with('>')
        || starts_display_formula(line)
        || reads_as_prose(line)
        || quotes_inline_code(line)
    {
        CodeLineSignals::default()
    } else {
        code_line_signals(line, 0.0)
    }
}

fn quotes_inline_code(line: &str) -> bool {
    let parts: Vec<&str> = line.split('`').collect();
    parts.len() >= 3
        && parts.len() % 2 == 1
        && parts
            .iter()
            .step_by(2)
            .flat_map(|part| part.split_whitespace())
            .filter(|word| word.chars().filter(char::is_ascii_alphabetic).count() >= 2)
            .count()
            >= PROSE_WORDS_AROUND_INLINE_CODE
}

const PROSE_WORDS_AROUND_INLINE_CODE: usize = 6;

fn next_non_blank_is_code(lines: &[&str], signals: &[CodeLineSignals], start: usize) -> bool {
    lines
        .iter()
        .zip(signals)
        .skip(start)
        .find(|(line, _)| !line.trim().is_empty())
        .is_some_and(|(_, signals)| signals.is_code)
}

#[derive(Default)]
struct GuessedRun {
    lines: Vec<String>,
    code_lines: usize,
    strong_lines: usize,
    structural_lines: usize,
}

impl GuessedRun {
    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    fn push(&mut self, line: &str, counts_as_code: bool, strong: bool) {
        self.lines.push(line.to_string());
        self.code_lines += usize::from(counts_as_code);
        self.strong_lines += usize::from(strong);
        self.structural_lines += usize::from(has_structural_code_signal(line.trim()));
    }

    fn flush_into(&mut self, out: &mut Vec<String>) {
        if self.lines.is_empty() {
            return;
        }
        let non_empty = self
            .lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .count();
        let prose_like = buffer_looks_like_wrapped_prose(&self.lines);
        let has_hard_code_anchor = self.lines.iter().any(|line| {
            let stripped = line.trim_start();
            looks_like_c_preprocessor_line(stripped)
                || looks_like_shebang_line(stripped)
                || looks_like_c_family_code_line(stripped)
        });
        let structured = self.structural_lines > 0;
        let is_code_block = self.code_lines >= 2 && non_empty >= 2 && structured;
        let is_short_hard_code_block =
            self.code_lines >= 1 && non_empty >= 1 && structured && has_hard_code_anchor;
        let is_strong_block = self.strong_lines >= 2 && non_empty >= 2 && structured;
        if !prose_like && (is_code_block || is_short_hard_code_block || is_strong_block) {
            push_guessed_fence(out, &mut self.lines);
        } else {
            out.append(&mut self.lines);
        }
        self.reset_counts();
    }

    fn can_open_the_next_fence(&self) -> bool {
        let non_empty: Vec<&str> = self
            .lines
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect();
        if non_empty.is_empty()
            || non_empty.len() > 2
            || self.code_lines == 0
            || self.structural_lines == 0
        {
            return false;
        }
        non_empty.iter().all(|line| {
            looks_like_c_preprocessor_line(line)
                || looks_like_shebang_line(line)
                || looks_like_c_family_code_line(line)
                || looks_like_code_continuation_line(line)
        })
    }

    fn take_code(&mut self) -> Vec<String> {
        self.reset_counts();
        self.lines
            .drain(..)
            .map(|line| unescape_code(&line))
            .collect()
    }

    fn reset_counts(&mut self) {
        self.code_lines = 0;
        self.strong_lines = 0;
        self.structural_lines = 0;
    }
}

fn push_guessed_fence(out: &mut Vec<String>, buf: &mut Vec<String>) {
    let code: Vec<String> = buf.iter().map(|line| unescape_code(line)).collect();
    let open = code_fence_open(&code);
    if open.trim() == "```" && short_fenced_body_looks_like_prose(buf.as_slice()) {
        out.append(buf);
        return;
    }
    let close = closing_fence(&open);
    if let Some(split) =
        split_mixed_fenced_code_and_prose(&Some(open.clone()), buf.as_slice(), &close)
    {
        let mut fences = CodeFences::default();
        out.extend(split.into_iter().map(|line| match fences.classify(&line) {
            FenceLine::Code => unescape_code(&line),
            _ => line,
        }));
        buf.clear();
        return;
    }
    out.push(open);
    out.extend(code);
    out.push(close);
    buf.clear();
}

fn unescape_code(line: &str) -> String {
    let body = line.trim_start();
    let opens_block = body
        .strip_prefix('\\')
        .filter(|rest| rest.starts_with(['#', '>', '-', '+', '*', '~', '`']));
    match opens_block {
        Some(rest) => {
            unescape_markdown_text(&format!("{}{rest}", &line[..line.len() - body.len()]))
        }
        None => unescape_markdown_text(line),
    }
}

pub(crate) fn escape_block_start(line: &str) -> String {
    let body = line.trim_start();
    let indent = &line[..line.len() - body.len()];
    let opens_block = crate::heading_markdown::would_open_a_heading(body)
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
    let mut fences = CodeFences::default();
    for line in rendered {
        match fences.classify(&line) {
            FenceLine::Text => {
                out.push(line);
                continue;
            }
            FenceLine::Code => {
                body.push(line);
                continue;
            }
            FenceLine::Opening => {
                open = Some(line);
                continue;
            }
            FenceLine::Closing => {}
        }
        let fence = open.take().unwrap_or_default();
        let reads_as_prose = (fence.trim() == "```"
            && short_fenced_body_looks_like_prose(&body)
            && !(set_in_code_font && body.iter().any(|line| monospaced_expression(line.trim()))))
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
    let mut fences = CodeFences::default();

    for line in text.lines() {
        let inside_longer_fence = fence_open
            .as_deref()
            .is_some_and(|open| backtick_run(line) < backtick_run(open));
        if let Some(payload) = malformed_fence_payload(line.trim()).filter(|_| !inside_longer_fence)
        {
            if fence_open.is_some() {
                buf.push(payload);
            } else {
                out.push(payload);
            }
            continue;
        }

        match fences.classify(line) {
            FenceLine::Opening => {
                fence_open = Some(line.to_string());
                buf.clear();
            }
            FenceLine::Closing => {
                out.push(fence_open.take().unwrap_or_default());
                out.append(&mut buf);
                out.push(line.to_string());
            }
            FenceLine::Code => buf.push(line.to_string()),
            FenceLine::Text => out.push(line.to_string()),
        }
    }

    if let Some(open) = fence_open {
        if buffer_looks_like_wrapped_prose(buf.as_slice()) {
            out.extend(buf);
        } else {
            let close = closing_fence(&open);
            out.push(open);
            out.extend(buf);
            out.push(close);
        }
    }

    out.join("\n")
}

fn monospaced_expression(line: &str) -> bool {
    CODE_OPERATOR_RE.is_match(line)
        || line
            .strip_prefix('(')
            .and_then(|inner| inner.strip_suffix(')'))
            .and_then(|inner| inner.split_once(char::is_whitespace))
            .is_some_and(|(head, args)| {
                !head.is_empty() && args.trim_start().starts_with('(') && args.contains(')')
            })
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
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut margin = usize::MAX;
    for split_at in 1..lines.len() {
        let trimmed = lines[split_at - 1].trim();
        if !trimmed.is_empty() {
            margin = margin.min(indent(&lines[split_at - 1]));
        }
        if fenced_mixed_block_code_signal(trimmed) {
            code_score_before += 1;
        }
        if CODE_PROMPT_RE.is_match(trimmed) {
            saw_prompt = true;
        }
        let enough_code = code_score_before >= 2 || (code_score_before >= 1 && saw_prompt);
        if !enough_code
            || indent(&lines[split_at]) > margin
            || !line_looks_like_wrapped_prose(lines[split_at].trim())
        {
            continue;
        }

        if lines[split_at + 1..]
            .iter()
            .take(5)
            .any(|line| line_looks_like_wrapped_prose(line.trim()))
        {
            return Some(split_at);
        }
    }

    None
}

fn fenced_mixed_block_code_signal(line: &str) -> bool {
    if line.is_empty() {
        return false;
    }
    let signals = code_line_signals(line, 0.0);
    signals.is_code || signals.is_strong || has_structural_code_signal(line)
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
    let mut fences = CodeFences::default();

    for (position, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let kind = fences.classify(line);
        if kind.is_delimiter() {
            if index_level.is_none() {
                out.push(line.to_string());
            }
            continue;
        }
        if !kind.is_code() {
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
